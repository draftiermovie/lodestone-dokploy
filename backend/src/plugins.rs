//! Minecraft plugin installer for a server's `/data/plugins` directory.
//!
//! Plugins are discovered by listing `*.jar` files in the volume and merging
//! that list with `.ls.plugins.yaml` in the server data root. The manifest is a
//! deliberately tiny, hand-written YAML list of maps so no additional crate is
//! needed; a malformed or missing manifest is simply treated as empty.
//!
//! Registry lookups use Modrinth's v2 API and Spiget (the Spigot resource API).
//! Both are best-effort: a failed lookup returns no results rather than
//! breaking the whole request.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use axum_extra::extract::cookie::CookieJar;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{process::Stdio, time::Duration};
use tokio::{io::AsyncWriteExt, process::Command};

use crate::{
    AppState,
    auth::{ApiError, User, bad_request, conflict, current_user, internal, not_found},
    permissions::Permission,
    servers::{ready_container_access, require_permission},
};

const DATA_ROOT: &str = "/data";
const PLUGINS_DIR: &str = "/data/plugins";
const MANIFEST: &str = "/data/.ls.plugins.yaml";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);
const USER_AGENT: &str = "lodestone-panel/1.0 (Minecraft server plugin manager)";
/// Jars are larger than text files but still need a hard upper bound.
const MAX_JAR_BYTES: u64 = 64 * 1024 * 1024;

const DEFAULT_MODRINTH: &str = "https://api.modrinth.com/v2";
const DEFAULT_SPIGET: &str = "https://api.spiget.org/v2";

/// Registry base URL: `MODRINTH_API_URL` / `SPIGET_API_URL` override the
/// public APIs (a mirror, or a local stand-in for tests).
fn registry_url(variable: &str, default: &str) -> String {
    std::env::var(variable)
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| value.starts_with("http"))
        .unwrap_or_else(|| default.to_string())
}

fn modrinth() -> String {
    registry_url("MODRINTH_API_URL", DEFAULT_MODRINTH)
}

fn spiget() -> String {
    registry_url("SPIGET_API_URL", DEFAULT_SPIGET)
}

// ---------------------------------------------------------------------------
// Wire types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum PluginSource {
    Modrinth,
    Spigot,
    External,
}

impl PluginSource {
    fn as_str(self) -> &'static str {
        match self {
            Self::Modrinth => "modrinth",
            Self::Spigot => "spigot",
            Self::External => "external",
        }
    }

    fn parse(value: Option<&str>) -> Option<Self> {
        match value.unwrap_or_default() {
            "modrinth" => Some(Self::Modrinth),
            "spigot" => Some(Self::Spigot),
            "external" => Some(Self::External),
            _ => None,
        }
    }
}

/// A plugin that actually exists in the server's plugin folder.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedPlugin {
    file: String,
    name: String,
    slug: Option<String>,
    source: PluginSource,
    version: Option<String>,
    author: Option<String>,
    icon: Option<String>,
    downloads: Option<u64>,
    managed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginListResponse {
    plugins: Vec<ManagedPlugin>,
}

/// A registry hit, normalized across Modrinth and Spiget.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginResult {
    id: String,
    source: PluginSource,
    name: String,
    slug: String,
    icon: Option<String>,
    author: String,
    description: String,
    downloads: u64,
    game_versions: Vec<String>,
    loaders: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResponse {
    results: Vec<PluginResult>,
    total: u32,
    /// Upstream problems are reported but never fail the search.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    errors: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct InstallInput {
    source: String,
    id: String,
    version: Option<String>,
    #[serde(default)]
    replace: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallResponse {
    plugin: ManagedPlugin,
}

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    query: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    page: u32,
}

// ---------------------------------------------------------------------------
// Manifest (minimal hand-written YAML)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct ManifestEntry {
    file: String,
    slug: Option<String>,
    source: Option<String>,
    name: Option<String>,
    version: Option<String>,
    author: Option<String>,
    icon: Option<String>,
    downloads: Option<u64>,
}

/// Unquote a YAML scalar. Returns `None` for empty/null values.
fn yaml_unquote(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw == "null" || raw == "~" {
        return None;
    }
    if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
        let inner = &raw[1..raw.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') => out.push('\r'),
                    Some('\\') => out.push('\\'),
                    Some('"') => out.push('"'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(ch);
            }
        }
        return Some(out);
    }
    if raw.len() >= 2 && raw.starts_with('\'') && raw.ends_with('\'') {
        return Some(raw[1..raw.len() - 1].replace("''", "'"));
    }
    Some(raw.to_string())
}

fn yaml_quote(value: &str) -> String {
    let needs_quotes = value.is_empty()
        || value.trim() != value
        || value.contains(':')
        || value.contains('#')
        || value.contains('"')
        || value.contains('\\')
        || value.chars().any(char::is_control)
        || matches!(
            value,
            "null" | "~" | "true" | "false" | "yes" | "no" | "on" | "off"
        );
    if !needs_quotes {
        return value.to_string();
    }

    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// Parse a list of simple maps (`- file: …` / indented keys). Bad lines are
/// skipped so a partially written manifest can never break the API.
fn parse_manifest(text: &str) -> Vec<ManifestEntry> {
    let mut entries: Vec<ManifestEntry> = Vec::new();
    let mut current: Option<ManifestEntry> = None;

    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        if trimmed.starts_with("- ") {
            if let Some(entry) = current.take()
                && !entry.file.is_empty()
            {
                entries.push(entry);
            }
            current = Some(ManifestEntry::default());
        }

        let Some(entry) = current.as_mut() else {
            continue;
        };
        let line = trimmed.strip_prefix("- ").unwrap_or(trimmed);
        let Some((key, raw_value)) = line.split_once(':') else {
            continue;
        };
        let value = yaml_unquote(raw_value);
        match key.trim() {
            "file" => entry.file = value.unwrap_or_default(),
            "slug" => entry.slug = value,
            "source" => entry.source = value,
            "name" => entry.name = value,
            "version" => entry.version = value,
            "author" => entry.author = value,
            "icon" => entry.icon = value,
            "downloads" => entry.downloads = value.and_then(|v| v.parse().ok()),
            _ => {}
        }
    }

    if let Some(entry) = current
        && !entry.file.is_empty()
    {
        entries.push(entry);
    }
    entries
}

fn manifest_yaml(entries: &[ManifestEntry]) -> String {
    let mut out = String::new();
    for entry in entries {
        if entry.file.is_empty() {
            continue;
        }
        out.push_str("- file: ");
        out.push_str(&yaml_quote(&entry.file));
        out.push('\n');
        for (key, value) in [
            ("slug", &entry.slug),
            ("source", &entry.source),
            ("name", &entry.name),
            ("version", &entry.version),
            ("author", &entry.author),
            ("icon", &entry.icon),
        ] {
            if let Some(value) = value {
                out.push_str("  ");
                out.push_str(key);
                out.push_str(": ");
                out.push_str(&yaml_quote(value));
                out.push('\n');
            }
        }
        if let Some(downloads) = entry.downloads {
            out.push_str("  downloads: ");
            out.push_str(&downloads.to_string());
            out.push('\n');
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Helpers shared by the handlers
// ---------------------------------------------------------------------------

/// Authorize a Minecraft server and return its data container, the caller and
/// its software value. Every plugin endpoint needs `FileWrite`.
async fn authorize(
    state: &AppState,
    id: i64,
    jar: &CookieJar,
) -> Result<(String, User, String), ApiError> {
    let user = current_user(&state.db, jar).await?;
    let (container, access) = ready_container_access(state, id, &user).await?;
    require_permission(&access, Permission::FileWrite)?;

    let details: Option<(String, String)> =
        sqlx::query_as("SELECT kind, software FROM servers WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.db)
            .await
            .map_err(|_| internal("Could not look up the server."))?;
    let Some((kind, software)) = details else {
        return Err(not_found("Server not found."));
    };
    if kind != "minecraft" {
        return Err(bad_request(
            "Plugins can only be managed on Minecraft servers.",
        ));
    }
    Ok((container, user, software))
}

async fn command_output(command: &mut Command) -> Result<std::process::Output, ApiError> {
    tokio::time::timeout(COMMAND_TIMEOUT, command.output())
        .await
        .map_err(|_| internal("The server took too long to respond."))?
        .map_err(|_| internal("Could not reach the container runtime."))
}

async fn run(command: &mut Command) -> Result<Vec<u8>, ApiError> {
    let output = command_output(command).await?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(internal("The plugin file operation failed."))
    }
}

/// Read a file when it exists; missing files and runtime hiccups are ignored.
async fn read_optional(state: &AppState, container: &str, path: &str) -> Option<Vec<u8>> {
    command_output(
        state
            .runtime
            .file_command(container, false)
            .args(["cat", "--", path]),
    )
    .await
    .ok()
    .filter(|output| output.status.success())
    .map(|output| output.stdout)
}

async fn exists(state: &AppState, container: &str, path: &str) -> bool {
    command_output(
        state
            .runtime
            .file_command(container, false)
            .args(["test", "-e", path]),
    )
    .await
    .is_ok_and(|output| output.status.success())
}

/// Stream bytes into the volume through a temporary file, then move it into
/// place — the same atomic pattern used by the file manager.
async fn write_file(
    state: &AppState,
    container: &str,
    path: &str,
    bytes: &[u8],
) -> Result<(), ApiError> {
    let parent = path
        .rsplit_once('/')
        .map_or(DATA_ROOT, |(parent, _)| parent);
    let name = path.rsplit('/').next().unwrap_or("plugin");
    let temporary = format!(
        "{parent}/.{name}.lodestone-{:016x}.part",
        rand::random::<u64>()
    );

    let mut child = state
        .runtime
        .file_command(container, true)
        .args(["tee", "--", &temporary])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| internal("Could not reach the container runtime."))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| internal("Could not write the plugin file."))?;
    let write_result = stdin.write_all(bytes).await;
    drop(stdin);

    let output = child
        .wait_with_output()
        .await
        .map_err(|_| internal("Could not write the plugin file."))?;
    let result = match write_result {
        Err(_) => Err(internal("Could not write the plugin file.")),
        Ok(()) if !output.status.success() => Err(internal("Could not write the plugin file.")),
        Ok(()) => run(state.runtime.file_command(container, false).args([
            "mv",
            "--force",
            "--no-target-directory",
            "--",
            &temporary,
            path,
        ]))
        .await
        .map(|_| ()),
    };

    if result.is_err() {
        let _ = run(state
            .runtime
            .file_command(container, false)
            .args(["rm", "-f", "--", &temporary]))
        .await;
    }
    result
}

async fn manifest(state: &AppState, container: &str) -> Vec<ManifestEntry> {
    match read_optional(state, container, MANIFEST).await {
        Some(bytes) => parse_manifest(&String::from_utf8_lossy(&bytes)),
        None => Vec::new(),
    }
}

async fn save_manifest(
    state: &AppState,
    container: &str,
    entries: &[ManifestEntry],
) -> Result<(), ApiError> {
    write_file(
        state,
        container,
        MANIFEST,
        manifest_yaml(entries).as_bytes(),
    )
    .await
}

async fn jar_names(state: &AppState, container: &str) -> Vec<String> {
    let output = command_output(state.runtime.file_command(container, false).args([
        "find",
        PLUGINS_DIR,
        "-mindepth",
        "1",
        "-maxdepth",
        "1",
        "-type",
        "f",
        "-name",
        "*.jar",
        "-printf",
        "%f\\n",
    ]))
    .await;
    let Ok(output) = output else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let mut names: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty() && name.to_ascii_lowercase().ends_with(".jar"))
        .map(str::to_string)
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

fn name_from_file(file: &str) -> String {
    let base = file
        .strip_suffix(".jar")
        .or_else(|| file.strip_suffix(".JAR"))
        .unwrap_or(file);
    let collapsed: String = base
        .replace(['_', '-'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if collapsed.is_empty() {
        file.to_string()
    } else {
        collapsed
    }
}

fn managed_plugin(entry: &ManifestEntry) -> ManagedPlugin {
    let name = entry
        .name
        .clone()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| name_from_file(&entry.file));
    ManagedPlugin {
        file: entry.file.clone(),
        name,
        slug: entry.slug.clone(),
        source: PluginSource::parse(entry.source.as_deref()).unwrap_or(PluginSource::External),
        version: entry.version.clone(),
        author: entry.author.clone(),
        icon: entry.icon.clone(),
        downloads: entry.downloads,
        managed: true,
    }
}

fn external_plugin(file: &str) -> ManagedPlugin {
    ManagedPlugin {
        file: file.to_string(),
        name: name_from_file(file),
        slug: None,
        source: PluginSource::External,
        version: None,
        author: None,
        icon: None,
        downloads: None,
        managed: false,
    }
}

// ---------------------------------------------------------------------------
// Minimal HTTP helper (no serde_json feature needed on reqwest)
// ---------------------------------------------------------------------------

fn http_client() -> Result<reqwest::Client, ApiError> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(HTTP_TIMEOUT)
        .build()
        .map_err(|_| internal("Could not initialize the plugin registry client."))
}

async fn get_text(client: &reqwest::Client, url: &str) -> Result<String, String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| format!("Request failed: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("Registry returned HTTP {status}."));
    }
    response
        .text()
        .await
        .map_err(|error| format!("Could not read the response: {error}"))
}

fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn json_str(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

fn json_u64(value: &Value, key: &str) -> Option<u64> {
    value.get(key).and_then(Value::as_u64)
}

fn string_array(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// GET /v0/servers/{id}/plugins
// ---------------------------------------------------------------------------

pub async fn list(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> Result<Json<PluginListResponse>, ApiError> {
    let (container, _, _) = authorize(&state, id, &jar).await?;

    let manifest = manifest(&state, &container).await;
    let files = jar_names(&state, &container).await;

    // Iterating the real jars drops stale manifest rows automatically.
    let plugins = files
        .into_iter()
        .map(|file| {
            manifest
                .iter()
                .find(|entry| entry.file == file)
                .map(managed_plugin)
                .unwrap_or_else(|| external_plugin(&file))
        })
        .collect();

    Ok(Json(PluginListResponse { plugins }))
}

// ---------------------------------------------------------------------------
// GET /v0/servers/{id}/plugins/search
// ---------------------------------------------------------------------------

fn modrinth_search_url(query: &str, page: u32) -> String {
    let facets = "[[\"project_type:plugin\"]]";
    let modrinth = modrinth();
    format!(
        "{modrinth}/search?query={}&facets={}&limit=20&offset={}",
        url_encode(query),
        url_encode(facets),
        page.saturating_mul(20)
    )
}

pub async fn search(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<SearchResponse>, ApiError> {
    let (container, _, _) = authorize(&state, id, &jar).await?;
    let detected = detect_version(&state, &container).await;
    let client = http_client()?;

    let want_modrinth = matches!(query.source.as_str(), "" | "all" | "modrinth");
    let want_spigot = matches!(query.source.as_str(), "" | "all" | "spigot");
    if !want_modrinth && !want_spigot {
        return Err(bad_request("Unknown plugin source."));
    }

    let mut results = Vec::new();
    let mut errors = Vec::new();

    if want_modrinth {
        let url = modrinth_search_url(&query.query, query.page);
        match get_text(&client, &url).await {
            Ok(body) => match serde_json::from_str::<Value>(&body) {
                Ok(value) => results.extend(parse_modrinth_hits(&value)),
                Err(_) => errors.push("Modrinth returned an invalid response.".to_string()),
            },
            Err(error) => errors.push(error),
        }
    }
    if want_spigot {
        let spiget = spiget();
        let url = format!(
            "{spiget}/search/resources/{}?size=20&page={}",
            url_encode(&query.query),
            query.page.saturating_add(1)
        );
        match get_text(&client, &url).await {
            Ok(body) => match serde_json::from_str::<Value>(&body) {
                Ok(value) => results.extend(parse_spiget_resources(&value)),
                Err(_) => errors.push("Spiget returned an invalid response.".to_string()),
            },
            Err(error) => errors.push(error),
        }
    }

    // Hide plugins that cannot run on this server's Minecraft version. Spiget
    // has no version metadata, so those results stay visible.
    if let Some(detected) = &detected {
        results.retain(|result| {
            result.source == PluginSource::Spigot
                || result.game_versions.is_empty()
                || result
                    .game_versions
                    .iter()
                    .any(|candidate| version_compatible(detected, candidate))
        });
    }

    let total = results.len() as u32;
    Ok(Json(SearchResponse {
        results,
        total,
        errors,
    }))
}

fn parse_modrinth_hits(value: &Value) -> Vec<PluginResult> {
    value
        .get("hits")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|hit| {
            let project_id = json_str(hit, "project_id")
                .or_else(|| json_str(hit, "id"))
                .unwrap_or_default();
            let slug = json_str(hit, "slug").unwrap_or_else(|| project_id.clone());
            PluginResult {
                id: project_id,
                source: PluginSource::Modrinth,
                name: json_str(hit, "title")
                    .or_else(|| json_str(hit, "name"))
                    .unwrap_or_else(|| slug.clone()),
                slug,
                icon: json_str(hit, "icon_url"),
                author: json_str(hit, "author").unwrap_or_default(),
                description: json_str(hit, "description").unwrap_or_default(),
                downloads: json_u64(hit, "downloads").unwrap_or(0),
                game_versions: string_array(hit.get("versions")),
                loaders: Vec::new(),
            }
        })
        .filter(|result| !result.id.is_empty())
        .collect()
}

fn parse_spiget_resources(value: &Value) -> Vec<PluginResult> {
    value
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|resource| {
            let id = resource
                .get("id")
                .and_then(|id| {
                    id.as_u64()
                        .map(|id| id.to_string())
                        .or_else(|| id.as_str().map(str::to_string))
                })
                .unwrap_or_default();
            let name = json_str(resource, "name").unwrap_or_else(|| id.clone());
            PluginResult {
                id: id.clone(),
                source: PluginSource::Spigot,
                name,
                slug: id,
                icon: resource.get("icon").and_then(|icon| json_str(icon, "url")),
                author: resource
                    .get("author")
                    .and_then(|author| json_str(author, "name"))
                    .unwrap_or_default(),
                description: json_str(resource, "shortDescription")
                    .or_else(|| json_str(resource, "tag"))
                    .unwrap_or_default(),
                downloads: json_u64(resource, "downloads").unwrap_or(0),
                game_versions: Vec::new(),
                loaders: Vec::new(),
            }
        })
        .filter(|result| !result.id.is_empty())
        .collect()
}

// ---------------------------------------------------------------------------
// POST /v0/servers/{id}/plugins/install
// ---------------------------------------------------------------------------

fn loaders_for(software: &str) -> Vec<&'static str> {
    match software {
        "paper" => vec!["paper", "spigot", "bukkit"],
        "purpur" => vec!["purpur", "paper", "spigot", "bukkit"],
        "spigot" | "bukkit" => vec!["spigot", "bukkit"],
        // Modrinth's plugin loaders are Bukkit-derived; these other server
        // types get the broadest compatible filter.
        _ => vec!["paper", "spigot", "purpur", "bukkit"],
    }
}

/// Look for a version string in `server.properties`, the latest log or a
/// `versions/` folder. Anything not shaped like `1.x` or `1.x.y` is ignored.
fn parse_version_at(text: &str, index: usize) -> Option<String> {
    let bytes = text.as_bytes();
    if bytes.get(index) != Some(&b'1') || bytes.get(index + 1) != Some(&b'.') {
        return None;
    }
    let minor_start = index + 2;
    let mut end = minor_start;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end == minor_start {
        return None;
    }
    let mut version = text[index..end].to_string();
    if bytes.get(end) == Some(&b'.') {
        let patch_start = end + 1;
        let mut patch_end = patch_start;
        while patch_end < bytes.len() && bytes[patch_end].is_ascii_digit() {
            patch_end += 1;
        }
        if patch_end > patch_start {
            version = text[index..patch_end].to_string();
        }
    }
    Some(version)
}

fn extract_version(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let mut start = 0;
    while let Some(offset) = lower[start..].find("version") {
        let mut index = start + offset + "version".len();
        // Accept `version 1.21`, `version: 1.21` and `minecraft-version=1.21`.
        while lower.as_bytes().get(index) == Some(&b' ')
            || lower.as_bytes().get(index) == Some(&b':')
            || lower.as_bytes().get(index) == Some(&b'=')
            || lower.as_bytes().get(index) == Some(&b'v')
        {
            index += 1;
        }
        if let Some(version) = parse_version_at(text, index) {
            return Some(version);
        }
        start += offset + "version".len();
    }
    None
}

async fn detect_version(state: &AppState, container: &str) -> Option<String> {
    if let Some(bytes) = read_optional(state, container, "/data/server.properties").await
        && let Some(version) = extract_version(&String::from_utf8_lossy(&bytes))
    {
        return Some(version);
    }
    if let Some(bytes) = read_optional(state, container, "/data/logs/latest.log").await
        && let Some(version) = extract_version(&String::from_utf8_lossy(&bytes))
    {
        return Some(version);
    }
    let output = command_output(state.runtime.file_command(container, false).args([
        "find",
        "/data/versions",
        "-mindepth",
        "1",
        "-maxdepth",
        "1",
        "-type",
        "d",
        "-printf",
        "%f\\n",
    ]))
    .await
    .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| parse_version_at(line.trim(), 0))
}

/// MC versions are not strictly comparable (1.21.8 vs 1.21.10, 26.1 vs 26.3).
/// Treat the major/minor family as compatible; for modern "26.x" releases the
/// major family is enough. This keeps older plugins usable on newer patches.
fn version_compatible(detected: &str, candidate: &str) -> bool {
    if detected == candidate {
        return true;
    }
    let detected: Vec<&str> = detected.split('.').collect();
    let candidate: Vec<&str> = candidate.split('.').collect();
    if detected.len() < 2 || candidate.len() < 2 || detected[0] != candidate[0] {
        return false;
    }
    if detected[0] == "1" {
        detected[1] == candidate[1]
    } else {
        true
    }
}

fn pick_jar(version: &Value) -> Option<String> {
    let files = version.get("files")?.as_array()?;
    let is_jar = |file: &Value| {
        file.get("filename")
            .or_else(|| file.get("name"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase()
            .ends_with(".jar")
            && file.get("url").and_then(Value::as_str).is_some()
    };
    let primary = files.iter().find(|file| {
        file.get("primary")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            && is_jar(file)
    });
    let chosen = primary.or_else(|| files.iter().find(|file| is_jar(file)))?;
    json_str(chosen, "url").or_else(|| json_str(version, "url"))
}

async fn modrinth_archive(
    client: &reqwest::Client,
    id: &str,
    loaders: &[&str],
    versions: &[String],
) -> Result<(String, Option<String>), String> {
    let mut url = format!("{}/project/{}/version", modrinth(), url_encode(id));
    if !versions.is_empty() {
        let loaders_json = serde_json::to_string(loaders).unwrap_or_else(|_| "[]".to_string());
        let versions_json = serde_json::to_string(versions).unwrap_or_else(|_| "[]".to_string());
        url.push_str(&format!(
            "?loaders={}&game_versions={}",
            url_encode(&loaders_json),
            url_encode(&versions_json)
        ));
    }

    let body = get_text(client, &url).await?;
    let mut list: Vec<Value> = serde_json::from_str(&body)
        .map_err(|_| "Modrinth returned an invalid version list.".to_string())?;
    if list.is_empty() && !versions.is_empty() {
        // Version detection may be wrong; retry without the version filter.
        let fallback = format!("{}/project/{}/version", modrinth(), url_encode(id));
        let body = get_text(client, &fallback).await?;
        list = serde_json::from_str(&body).unwrap_or_default();
    }

    for version in &list {
        let loaders_ok = version
            .get("loaders")
            .and_then(Value::as_array)
            .is_none_or(|items| {
                items.iter().any(|item| {
                    item.as_str()
                        .is_some_and(|loader| loaders.contains(&loader))
                })
            });
        let versions_ok = versions.is_empty()
            || version
                .get("game_versions")
                .and_then(Value::as_array)
                .is_none_or(|items| {
                    items.is_empty()
                        || items.iter().any(|item| {
                            item.as_str().is_some_and(|game| {
                                versions
                                    .iter()
                                    .any(|detected| version_compatible(detected, game))
                            })
                        })
                });
        if !loaders_ok || !versions_ok {
            continue;
        }
        if let Some(file_url) = pick_jar(version) {
            let version_name =
                json_str(version, "version_number").or_else(|| json_str(version, "name"));
            return Ok((file_url, version_name));
        }
    }
    // No version in the detected family: fall back to the newest available jar
    // so an explicit install still works and the panel can show what it chose.
    for version in &list {
        if let Some(file_url) = pick_jar(version) {
            let version_name =
                json_str(version, "version_number").or_else(|| json_str(version, "name"));
            return Ok((file_url, version_name));
        }
    }
    Err("No downloadable plugin version was found on Modrinth.".to_string())
}

async fn spiget_archive(
    client: &reqwest::Client,
    id: &str,
) -> Result<(String, Option<String>), String> {
    let latest = format!("{}/resources/{id}/versions/latest", spiget());
    let mut version_name = None;
    let mut url = None;
    if let Ok(body) = get_text(client, &latest).await
        && let Ok(value) = serde_json::from_str::<Value>(&body)
    {
        url = value
            .get("file")
            .and_then(|file| json_str(file, "url"))
            .filter(|url| !url.is_empty());
        version_name = json_str(&value, "name").or_else(|| json_str(&value, "version_number"));
    }

    let url = match url {
        Some(url) if url.starts_with("http") => url,
        Some(url) => format!("{}/{}", spiget(), url.trim_start_matches('/')),
        // The download endpoint redirects to the latest jar.
        None => format!("{}/resources/{id}/download", spiget()),
    };
    Ok((url, version_name))
}

#[derive(Default)]
struct PluginMeta {
    name: Option<String>,
    slug: Option<String>,
    author: Option<String>,
    icon: Option<String>,
    downloads: Option<u64>,
}

async fn modrinth_meta(client: &reqwest::Client, id: &str) -> PluginMeta {
    let url = format!("{}/project/{}", modrinth(), url_encode(id));
    let Ok(body) = get_text(client, &url).await else {
        return PluginMeta::default();
    };
    let Ok(value) = serde_json::from_str::<Value>(&body) else {
        return PluginMeta::default();
    };
    PluginMeta {
        name: json_str(&value, "title").or_else(|| json_str(&value, "name")),
        slug: json_str(&value, "slug"),
        author: json_str(&value, "author"),
        icon: json_str(&value, "icon_url"),
        downloads: json_u64(&value, "downloads"),
    }
}

async fn spiget_meta(client: &reqwest::Client, id: &str) -> PluginMeta {
    let url = format!("{}/resources/{id}", spiget());
    let Ok(body) = get_text(client, &url).await else {
        return PluginMeta::default();
    };
    let Ok(value) = serde_json::from_str::<Value>(&body) else {
        return PluginMeta::default();
    };
    PluginMeta {
        name: json_str(&value, "name"),
        slug: Some(id.to_string()),
        author: value
            .get("author")
            .and_then(|author| json_str(author, "name")),
        icon: value.get("icon").and_then(|icon| json_str(icon, "url")),
        downloads: json_u64(&value, "downloads"),
    }
}

/// Keep only safe filename characters; always end in `.jar`.
fn safe_jar_name(url: &str, fallback: Option<&str>) -> String {
    let path = url.split('?').next().unwrap_or(url);
    let from_url = path.rsplit('/').next().unwrap_or("");
    let candidate = if from_url.len() > 5 && from_url.to_ascii_lowercase().ends_with(".jar") {
        from_url
    } else {
        fallback.unwrap_or("plugin")
    };
    let mut safe: String = candidate
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    while safe.starts_with('.') || safe.starts_with('_') {
        safe.remove(0);
    }
    if safe.is_empty() {
        safe = "plugin".to_string();
    }
    if safe.len() > 180 {
        safe.truncate(180);
    }
    if !safe.to_ascii_lowercase().ends_with(".jar") {
        safe.push_str(".jar");
    }
    safe
}

/// The newest downloadable jar of a plugin that suits the server.
#[derive(Debug, Clone)]
struct Release {
    url: String,
    version: Option<String>,
    /// File name to use when the URL does not end in a jar name (Spiget).
    fallback_name: Option<String>,
}

impl Release {
    fn file_name(&self) -> String {
        safe_jar_name(&self.url, self.fallback_name.as_deref())
    }
}

/// Look up the release `install` would pick: for Modrinth the newest version
/// for the server's loader and Minecraft version, for Spigot the latest.
async fn latest_release(
    client: &reqwest::Client,
    source: PluginSource,
    id: &str,
    software: &str,
    game_versions: &[String],
) -> Result<Release, String> {
    match source {
        PluginSource::Modrinth => {
            let loaders = loaders_for(software);
            let (url, version) = modrinth_archive(client, id, &loaders, game_versions).await?;
            Ok(Release {
                url,
                version,
                fallback_name: None,
            })
        }
        PluginSource::Spigot => {
            let (url, version) = spiget_archive(client, id).await?;
            Ok(Release {
                url,
                version,
                fallback_name: Some(format!("{id}.jar")),
            })
        }
        PluginSource::External => Err("External plugins have no registry.".to_string()),
    }
}

/// Download a plugin jar, refusing anything over [`MAX_JAR_BYTES`].
async fn download_jar(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, ApiError> {
    let too_large = || {
        ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "That plugin is larger than 64 MiB.",
        )
    };
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|_| internal("Could not download the plugin."))?;
    let status = response.status();
    if !status.is_success() {
        return Err(internal(format!("Plugin download failed (HTTP {status}).")));
    }
    if response
        .content_length()
        .is_some_and(|len| len > MAX_JAR_BYTES)
    {
        return Err(too_large());
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|_| internal("Could not download the plugin."))?;
    if bytes.len() as u64 > MAX_JAR_BYTES {
        return Err(too_large());
    }
    Ok(bytes.to_vec())
}

/// Numeric parts of a version (`v5.4.102-SNAPSHOT` → [5, 4, 102]).
fn version_numbers(version: &str) -> Vec<u64> {
    version
        .split(|ch: char| !ch.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse().ok())
        .collect()
}

/// Whether `latest` is an update over `current`. Versions are free-form, so
/// numbers are compared when both have them; otherwise any difference counts.
fn is_newer(current: &str, latest: &str) -> bool {
    let (current, latest) = (current.trim(), latest.trim());
    if current.eq_ignore_ascii_case(latest) {
        return false;
    }
    let (a, b) = (version_numbers(current), version_numbers(latest));
    if a.is_empty() || b.is_empty() || a == b {
        return true;
    }
    b > a
}

pub async fn install(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(input): Json<InstallInput>,
) -> Result<(StatusCode, Json<InstallResponse>), ApiError> {
    let (container, user, software) = authorize(&state, id, &jar).await?;

    let source = match input.source.as_str() {
        "modrinth" => PluginSource::Modrinth,
        "spigot" => PluginSource::Spigot,
        _ => return Err(bad_request("Unknown plugin source.")),
    };
    let plugin_id = input.id.trim();
    if plugin_id.is_empty()
        || plugin_id.len() > 128
        || !plugin_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
    {
        return Err(bad_request("Enter a valid plugin id."));
    }

    let client = http_client()?;
    let game_versions: Vec<String> =
        match input.version.filter(|version| !version.trim().is_empty()) {
            Some(version) => vec![version.trim().to_string()],
            None => detect_version(&state, &container)
                .await
                .map(|version| vec![version])
                .unwrap_or_default(),
        };

    let release = latest_release(&client, source, plugin_id, &software, &game_versions)
        .await
        .map_err(internal)?;
    let file = release.file_name();
    let version_name = release.version.clone();
    let bytes = download_jar(&client, &release.url).await?;

    run(state
        .runtime
        .file_command(&container, false)
        .args(["mkdir", "-p", "--", PLUGINS_DIR]))
    .await?;
    let target = format!("{PLUGINS_DIR}/{file}");
    if !input.replace && exists(&state, &container, &target).await {
        return Err(conflict(format!("“{file}” is already installed.")));
    }
    write_file(&state, &container, &target, &bytes).await?;

    let meta = match source {
        PluginSource::Modrinth => modrinth_meta(&client, plugin_id).await,
        PluginSource::Spigot => spiget_meta(&client, plugin_id).await,
        PluginSource::External => PluginMeta::default(),
    };
    let name = meta
        .name
        .clone()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| name_from_file(&file));

    let mut entries = manifest(&state, &container).await;
    entries.retain(|entry| entry.file != file);
    let entry = ManifestEntry {
        file: file.clone(),
        slug: meta.slug.clone().or_else(|| Some(plugin_id.to_string())),
        source: Some(source.as_str().to_string()),
        name: Some(name.clone()),
        version: version_name,
        author: meta.author.clone(),
        icon: meta.icon.clone(),
        downloads: meta.downloads,
    };
    entries.push(entry.clone());
    save_manifest(&state, &container, &entries).await?;

    crate::activity::record(&state.db, id, user.id, "plugin_installed", Some(&name)).await;

    Ok((
        StatusCode::CREATED,
        Json(InstallResponse {
            plugin: managed_plugin(&entry),
        }),
    ))
}

// ---------------------------------------------------------------------------
// DELETE /v0/servers/{id}/plugins/{file}
// ---------------------------------------------------------------------------

/// A plugin file must be a plain name inside `/data/plugins`.
fn entry_name(value: &str) -> Result<String, ApiError> {
    if value.is_empty()
        || value.len() > 255
        || value.contains('/')
        || value.contains('\\')
        || value == "."
        || value == ".."
        || value.chars().any(char::is_control)
    {
        return Err(bad_request("Invalid plugin file name."));
    }
    Ok(value.to_string())
}

pub async fn remove(
    State(state): State<AppState>,
    jar: CookieJar,
    Path((id, file)): Path<(i64, String)>,
) -> Result<StatusCode, ApiError> {
    let (container, user, _) = authorize(&state, id, &jar).await?;
    let file = entry_name(&file)?;
    let target = format!("{PLUGINS_DIR}/{file}");
    if !exists(&state, &container, &target).await {
        return Err(not_found("That plugin is not installed."));
    }

    run(state
        .runtime
        .file_command(&container, false)
        .args(["rm", "-f", "--", &target]))
    .await?;

    let mut entries = manifest(&state, &container).await;
    let before = entries.len();
    entries.retain(|entry| entry.file != file);
    if entries.len() != before {
        save_manifest(&state, &container, &entries).await?;
    }

    crate::activity::record(&state.db, id, user.id, "plugin_removed", Some(&file)).await;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// GET /v0/servers/{id}/plugins/updates, POST /v0/servers/{id}/plugins/{file}/update
// ---------------------------------------------------------------------------

/// Most registry lookups one update check runs at a time.
const UPDATE_CHECK_CONCURRENCY: usize = 6;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUpdate {
    file: String,
    name: String,
    source: PluginSource,
    current: Option<String>,
    latest: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatesResponse {
    /// Plugins with a newer release.
    updates: Vec<PluginUpdate>,
    /// How many managed plugins were checked.
    checked: usize,
    /// Plugins whose registry could not be reached, by name.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    errors: Vec<String>,
}

/// Managed Modrinth/Spigot plugins whose jar is still on disk.
async fn updatable_entries(
    state: &AppState,
    container: &str,
) -> Vec<(ManifestEntry, PluginSource)> {
    let files = jar_names(state, container).await;
    manifest(state, container)
        .await
        .into_iter()
        .filter(|entry| files.contains(&entry.file))
        .filter_map(|entry| {
            let source = PluginSource::parse(entry.source.as_deref())?;
            (source != PluginSource::External && entry.slug.is_some()).then_some((entry, source))
        })
        .collect()
}

/// Check every managed plugin against its registry.
pub async fn updates(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> Result<Json<UpdatesResponse>, ApiError> {
    use futures_util::{StreamExt, stream};

    let (container, _, software) = authorize(&state, id, &jar).await?;
    let entries = updatable_entries(&state, &container).await;
    let client = http_client()?;
    let game_versions: Vec<String> = detect_version(&state, &container)
        .await
        .into_iter()
        .collect();

    let checked = entries.len();
    let results: Vec<(ManifestEntry, PluginSource, Result<Release, String>)> =
        stream::iter(entries)
            .map(|(entry, source)| {
                let client = client.clone();
                let software = software.clone();
                let game_versions = game_versions.clone();
                async move {
                    let slug = entry.slug.clone().unwrap_or_default();
                    let release =
                        latest_release(&client, source, &slug, &software, &game_versions).await;
                    (entry, source, release)
                }
            })
            .buffer_unordered(UPDATE_CHECK_CONCURRENCY)
            .collect()
            .await;

    let mut updates = Vec::new();
    let mut errors = Vec::new();
    for (entry, source, release) in results {
        let name = entry
            .name
            .clone()
            .unwrap_or_else(|| name_from_file(&entry.file));
        match release {
            Ok(release) => {
                let newer = match (&entry.version, &release.version) {
                    (Some(current), Some(latest)) => is_newer(current, latest),
                    // Unknown versions: a different jar means a different release.
                    _ => release.file_name() != entry.file,
                };
                if newer {
                    updates.push(PluginUpdate {
                        file: entry.file,
                        name,
                        source,
                        current: entry.version,
                        latest: release.version,
                    });
                }
            }
            Err(error) => {
                eprintln!("Update check for {name} failed: {error}");
                errors.push(name);
            }
        }
    }
    updates.sort_by_key(|update| update.name.to_lowercase());
    errors.sort();
    Ok(Json(UpdatesResponse {
        updates,
        checked,
        errors,
    }))
}

/// Replace a managed plugin with its newest release. The old jar is removed
/// when the new one has a different name; the server loads the new version on
/// its next restart.
pub async fn update(
    State(state): State<AppState>,
    jar: CookieJar,
    Path((id, file)): Path<(i64, String)>,
) -> Result<Json<InstallResponse>, ApiError> {
    let (container, user, software) = authorize(&state, id, &jar).await?;
    let file = entry_name(&file)?;
    let mut entries = manifest(&state, &container).await;
    let Some(index) = entries.iter().position(|entry| entry.file == file) else {
        return Err(not_found("That plugin is not managed by the panel."));
    };
    let entry = entries[index].clone();
    let Some(source) = PluginSource::parse(entry.source.as_deref())
        .filter(|source| *source != PluginSource::External)
    else {
        return Err(bad_request(
            "Only Modrinth and Spigot plugins can be updated.",
        ));
    };
    let Some(slug) = entry.slug.clone() else {
        return Err(bad_request("This plugin has no registry id."));
    };
    let old_path = format!("{PLUGINS_DIR}/{file}");
    if !exists(&state, &container, &old_path).await {
        return Err(not_found("That plugin is not installed."));
    }

    let client = http_client()?;
    let game_versions: Vec<String> = detect_version(&state, &container)
        .await
        .into_iter()
        .collect();
    let release = latest_release(&client, source, &slug, &software, &game_versions)
        .await
        .map_err(internal)?;
    let new_file = release.file_name();
    if let (Some(current), Some(latest)) = (&entry.version, &release.version)
        && !is_newer(current, latest)
        && new_file == file
    {
        return Err(conflict(format!(
            "{} is already up to date.",
            entry.name.as_deref().unwrap_or(&file)
        )));
    }
    // Never overwrite a different plugin that happens to use the new name.
    let new_path = format!("{PLUGINS_DIR}/{new_file}");
    if new_file != file && exists(&state, &container, &new_path).await {
        return Err(conflict(format!(
            "“{new_file}” already exists in the plugins folder; remove it first."
        )));
    }

    let bytes = download_jar(&client, &release.url).await?;
    write_file(&state, &container, &new_path, &bytes).await?;
    if new_file != file {
        run(state
            .runtime
            .file_command(&container, false)
            .args(["rm", "-f", "--", &old_path]))
        .await?;
    }

    let previous = entry.version.clone();
    let updated = ManifestEntry {
        file: new_file,
        version: release.version.clone(),
        ..entry
    };
    entries[index] = updated.clone();
    save_manifest(&state, &container, &entries).await?;

    let name = updated
        .name
        .clone()
        .unwrap_or_else(|| name_from_file(&updated.file));
    let detail = format!(
        "{name} {} → {}",
        previous.as_deref().unwrap_or("?"),
        updated.version.as_deref().unwrap_or("?")
    );
    crate::activity::record(&state.db, id, user.id, "plugin_updated", Some(&detail)).await;

    Ok(Json(InstallResponse {
        plugin: managed_plugin(&updated),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_manifest() {
        let yaml = manifest_yaml(&[ManifestEntry {
            file: "foo.jar".to_string(),
            slug: Some("foo:bar".to_string()),
            source: Some("modrinth".to_string()),
            name: Some("Foo #1".to_string()),
            version: Some("1.0".to_string()),
            author: None,
            icon: Some("https://example.test/a.png".to_string()),
            downloads: Some(42),
        }]);
        let entries = parse_manifest(&yaml);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].file, "foo.jar");
        assert_eq!(entries[0].slug.as_deref(), Some("foo:bar"));
        assert_eq!(entries[0].name.as_deref(), Some("Foo #1"));
        assert_eq!(entries[0].downloads, Some(42));
    }

    #[test]
    fn ignores_broken_manifest_lines() {
        let entries = parse_manifest("- file: a.jar\n  name: ok\n: broken\n- nope\n");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].file, "a.jar");
    }

    #[test]
    fn detects_minecraft_versions() {
        assert_eq!(
            extract_version("[Server] Running version 1.21.1 on paper"),
            Some("1.21.1".to_string())
        );
        assert_eq!(
            extract_version("minecraft-version=1.20.4"),
            Some("1.20.4".to_string())
        );
        assert_eq!(extract_version("nothing here"), None);
        assert_eq!(parse_version_at("1.21", 0), Some("1.21".to_string()));
    }

    #[test]
    fn compares_plugin_versions() {
        assert!(is_newer("5.4.101", "5.4.102"));
        assert!(is_newer("v1.9", "1.10"));
        assert!(!is_newer("2.0.0", "1.9.9"));
        assert!(!is_newer("1.2.3", "1.2.3"));
        assert!(!is_newer("1.2.3", " 1.2.3 "));
        // Same numbers, different labels (e.g. a rebuild): still an update.
        assert!(is_newer("1.0-beta", "1.0"));
        // Unparsable names: any change counts.
        assert!(is_newer("latest", "stable"));
    }

    #[test]
    fn sanitizes_jar_names() {
        assert_eq!(
            safe_jar_name("https://example.test/files/My%20Plugin.jar", None),
            "My_20Plugin.jar"
        );
        assert_eq!(
            safe_jar_name(
                "https://api.spiget.org/v2/resources/123/download",
                Some("123.jar")
            ),
            "123.jar"
        );
    }
}
