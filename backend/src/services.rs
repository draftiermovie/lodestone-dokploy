//! Service definitions ("eggs").
//!
//! Each service is a Pterodactyl-style template defined by a TOML file under
//! the `services/` directory (configurable with `LODESTONE_SERVICES_DIR`). The
//! file stem is the service key, e.g. `services/minecraft-paper.toml` is the
//! service `minecraft-paper`. Collections (see `collections.rs`) group several
//! services so administrators can offer curated template sets when creating
//! servers.
//!
//! ```toml
//! name = "Minecraft Paper"            # required
//! description = "Fast Paper server."  # optional
//! kind = "minecraft"                  # required: minecraft | docker | blank
//! software = "paper"                  # minecraft only (vanilla, paper, ...)
//! image = "nginx:latest"              # docker only, required there
//! startup_command = "nginx -g 'daemon off;'"  # docker only, run with `sh -c`
//! container_port = 80                 # docker only; default 25565
//! exposure = "private"                # public (default) | private (127.0.0.1)
//!
//! [resources]                         # optional; 0 = runtime default
//! memory_mb = 2048
//! cpu_cores = 2
//! pids_limit = 512
//!
//! [env]                               # optional extra container variables
//! DIFFICULTY = "hard"
//! DB_PASSWORD = "{{password}}"        # replaced per server, see below
//! ```
//!
//! `{{password}}` in an env value is replaced with a random password generated
//! once per server. Every generated value is also written to
//! `lodestone-credentials.txt` in the server's files so the owner can read it.
//!
//! Database templates add a `[connection]` table so the panel can show
//! connection details and ready-made connection strings:
//!
//! ```toml
//! [connection]
//! scheme = "postgresql"   # postgresql | mysql | mongodb | redis
//! user = "lodestone"      # optional
//! database = "lodestone"  # optional
//! ```

use std::{
    collections::BTreeMap,
    io::ErrorKind,
    path::{Path as FsPath, PathBuf},
};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use axum_extra::extract::cookie::CookieJar;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    AppState, audit,
    auth::{
        ApiError, bad_request, conflict, internal, not_found, require_any_permission,
        require_permission,
    },
    containers::{Limits, ServerKind},
    roles::Permission,
    servers::{validate_image, validate_limits},
};

const DEFAULT_SERVICES_DIR: &str = "services";
const MANAGE_FORBIDDEN: &str = "You are not allowed to manage services.";
/// Default source of server JARs. A service using this API needs only a
/// `software` key (e.g. "paper", "velocity"); versions and builds are chosen
/// when the server is created.
pub const DEFAULT_JAR_API: &str = "https://mcutils.com/api/server-jars";
const MAX_JAR_API_LENGTH: usize = 512;
const JAR_API_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
const MAX_JAR_API_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const MAX_SOFTWARE_LENGTH: usize = 64;
const MAX_KEY_LENGTH: usize = 64;
const MAX_SOURCE_BYTES: usize = 64 * 1024;
const MAX_NAME_LENGTH: usize = 100;
const MAX_DESCRIPTION_LENGTH: usize = 500;
const MAX_COMMAND_LENGTH: usize = 1024;
const MAX_ENV_ENTRIES: usize = 64;
/// Placeholder in env values replaced with a per-server random password.
pub const PASSWORD_PLACEHOLDER: &str = "{{password}}";
/// Container port the host port is published to when a service sets none.
pub const DEFAULT_CONTAINER_PORT: u16 = 25565;
const MAX_ENV_KEY_LENGTH: usize = 128;
const MAX_ENV_VALUE_LENGTH: usize = 4096;
/// Variables the panel itself sets on Minecraft containers. A template must not
/// override them, or the console, port mapping, or memory sizing would break.
const RESERVED_MINECRAFT_ENV: [&str; 7] = [
    "EULA",
    "MEMORY",
    "TYPE",
    "ENABLE_RCON",
    "RCON_PASSWORD",
    "RCON_PORT",
    "SERVER_PORT",
];

/// Where service TOML files live. Defaults to `services/` relative to the
/// working directory; override with `LODESTONE_SERVICES_DIR`.
pub fn services_dir() -> PathBuf {
    std::env::var("LODESTONE_SERVICES_DIR")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_SERVICES_DIR))
}

/// One parsed and validated service definition.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceDefinition {
    /// File stem of the TOML file; stable identifier used by collections.
    pub key: String,
    pub name: String,
    pub description: String,
    pub kind: ServerKind,
    /// Free-form software/platform key. For JAR services this is the path
    /// segment of the JAR API (e.g. "paper" or "velocity"). Legacy enum
    /// values such as "fabric" are accepted too.
    pub software: Option<String>,
    /// Base URL of an API that serves server JARs (default: MC Utils).
    /// Empty for Docker and blank services.
    pub jar_api: String,
    /// Container image; only set when `kind == "docker"`.
    pub image: String,
    /// Command run with `sh -c` inside a Docker service; empty keeps the
    /// image's own entrypoint.
    pub startup_command: String,
    /// Port inside a Docker service's container that the server's host port
    /// is published to.
    pub container_port: u16,
    /// Default exposure of servers created from this template.
    pub exposure: Exposure,
    /// How to connect to a database template; `None` for other services.
    pub connection: Option<ConnectionTemplate>,
    pub resources: ServiceResources,
    /// Extra environment variables injected into the container.
    pub env: BTreeMap<String, String>,
}

impl ServiceDefinition {
    /// `KEY=value` pairs as passed to the container runtime.
    pub fn env_pairs(&self) -> Vec<String> {
        self.env
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect()
    }

    /// Whether any env value asks for a generated password.
    pub fn uses_password(&self) -> bool {
        self.env
            .values()
            .any(|value| value.contains(PASSWORD_PLACEHOLDER))
    }

    /// `KEY=value` pairs with `{{password}}` replaced by `password`, plus the
    /// pairs that contained the placeholder (for the credentials file).
    pub fn env_pairs_with_password(&self, password: &str) -> (Vec<String>, Vec<String>) {
        let mut all = Vec::with_capacity(self.env.len());
        let mut generated = Vec::new();
        for (key, value) in &self.env {
            let pair = format!("{key}={}", value.replace(PASSWORD_PLACEHOLDER, password));
            if value.contains(PASSWORD_PLACEHOLDER) {
                generated.push(pair.clone());
            }
            all.push(pair);
        }
        (all, generated)
    }
}

/// Whether a server's host port is reachable from other machines.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Exposure {
    /// Published on every interface (the historical behaviour).
    #[default]
    Public,
    /// Published on 127.0.0.1 only: reachable from the panel host and from
    /// other servers on the shared network, not from the internet.
    Private,
}

impl Exposure {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Private => "private",
        }
    }

    pub fn parse(value: &str) -> Self {
        if value == "private" {
            Self::Private
        } else {
            Self::Public
        }
    }
}

/// Connection-string scheme of a database template.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionScheme {
    Postgresql,
    Mysql,
    Mongodb,
    Redis,
}

/// The `[connection]` table of a database template. The password is always
/// the server's generated `{{password}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionTemplate {
    pub scheme: ConnectionScheme,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub user: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub database: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceResources {
    pub memory_mb: u32,
    pub cpu_cores: u32,
    pub pids_limit: u32,
}

impl ServiceResources {
    pub fn limits(self) -> Limits {
        Limits {
            memory_mb: self.memory_mb,
            cpu_cores: self.cpu_cores,
            pids_limit: self.pids_limit,
        }
    }
}

/// A TOML file that exists on disk but does not describe a valid service.
#[derive(Debug, Clone, Serialize)]
pub struct InvalidService {
    pub key: String,
    pub error: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ServiceToml {
    name: String,
    #[serde(default)]
    description: String,
    /// Optional: templates without an image are JAR (Minecraft) services.
    #[serde(default)]
    kind: ServerKind,
    #[serde(default)]
    software: Option<String>,
    /// Base URL of the JAR API; JAR services default to MC Utils.
    #[serde(default)]
    jar_api: Option<String>,
    #[serde(default)]
    image: String,
    #[serde(default)]
    startup_command: String,
    #[serde(default)]
    container_port: Option<u16>,
    #[serde(default)]
    exposure: Exposure,
    #[serde(default)]
    connection: Option<ConnectionTemplate>,
    #[serde(default)]
    resources: ResourcesToml,
    #[serde(default)]
    env: BTreeMap<String, toml::Value>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResourcesToml {
    #[serde(default)]
    memory_mb: u32,
    #[serde(default)]
    cpu_cores: u32,
    #[serde(default)]
    pids_limit: u32,
}

/// Keys become file names, so only a conservative character set is allowed.
pub fn validate_key(key: &str) -> Result<(), ApiError> {
    let valid = !key.is_empty()
        && key.len() <= MAX_KEY_LENGTH
        && key
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && key
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_');
    if valid {
        Ok(())
    } else {
        Err(bad_request(format!(
            "Service keys must be 1-{MAX_KEY_LENGTH} lowercase letters, digits, '-' or '_', starting with a letter or digit."
        )))
    }
}

fn has_control(value: &str) -> bool {
    value.chars().any(char::is_control)
}

fn env_value(key: &str, value: toml::Value) -> Result<String, String> {
    match value {
        toml::Value::String(text) => Ok(text),
        toml::Value::Integer(number) => Ok(number.to_string()),
        toml::Value::Float(number) => Ok(number.to_string()),
        toml::Value::Boolean(flag) => Ok(flag.to_string()),
        _ => Err(format!("env.{key} must be a string, number, or boolean.")),
    }
}

/// Normalize a JAR API base URL: HTTPS only, no query or fragment, trailing
/// slash removed. Anything else would be injected into the itzg container
/// environment, so keep the accepted syntax deliberately narrow.
fn clean_jar_api(value: Option<String>, software: Option<&str>) -> Result<String, String> {
    let api = value
        .unwrap_or_else(|| DEFAULT_JAR_API.to_string())
        .trim()
        .trim_end_matches('/')
        .to_string();
    if api.is_empty() || api.chars().count() > MAX_JAR_API_LENGTH {
        return Err(format!(
            "jar_api must be 1-{MAX_JAR_API_LENGTH} characters."
        ));
    }
    if !api.starts_with("https://") {
        return Err("jar_api must be an https:// URL.".into());
    }
    if api.contains('?') || api.contains('#') || api.contains(char::is_whitespace) {
        return Err("jar_api cannot contain a query, fragment or whitespace.".into());
    }
    if software.is_none() {
        return Err("JAR services need a software key (e.g. \"paper\").".into());
    }
    Ok(api)
}

/// Validate a free-form software/platform key, e.g. `paper` or `velocity`.
fn clean_software(value: Option<String>) -> Result<Option<String>, String> {
    match value {
        None => Ok(None),
        Some(software) => {
            let software = software.trim().to_lowercase();
            if software.is_empty() || software.chars().count() > MAX_SOFTWARE_LENGTH {
                return Err(format!(
                    "software must be 1-{MAX_SOFTWARE_LENGTH} characters."
                ));
            }
            if !software
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.')
            {
                return Err("software can only contain letters, digits, '-', '_' and '.'.".into());
            }
            // It becomes a URL path segment of the JAR API; "." or ".." would
            // point the download somewhere else on that host.
            if software.starts_with('.') {
                return Err("software cannot start with '.'.".into());
            }
            Ok(Some(software))
        }
    }
}

/// Build the download URL for a server JAR from the service's API base.
/// `version` selects the JAR; a build is recorded with the server but is not
/// part of the MC Utils URL scheme (the version already identifies the build).
pub fn jar_download_url(jar_api: &str, software: &str, version: &str) -> String {
    format!("{jar_api}/{software}/{version}/download")
}

/// URL used to list the versions offered by a service's JAR API.
pub fn jar_versions_url(jar_api: &str, software: &str) -> String {
    format!("{jar_api}/{software}")
}

/// Parse and validate the TOML source of one service definition.
pub fn parse_service(key: &str, source: &str) -> Result<ServiceDefinition, String> {
    let raw: ServiceToml = toml::from_str(source).map_err(|error| error.to_string())?;

    let name = raw.name.trim().to_string();
    if name.is_empty() || name.chars().count() > MAX_NAME_LENGTH {
        return Err(format!("name must be 1-{MAX_NAME_LENGTH} characters."));
    }
    if has_control(&name) {
        return Err("name cannot contain control characters.".into());
    }
    let description = raw.description.trim().to_string();
    if description.chars().count() > MAX_DESCRIPTION_LENGTH {
        return Err(format!(
            "description can be at most {MAX_DESCRIPTION_LENGTH} characters."
        ));
    }

    let image = raw.image.trim().to_string();
    let startup_command = raw.startup_command.trim().to_string();
    let software = clean_software(raw.software)?;
    if raw.kind != ServerKind::Docker && raw.container_port.is_some() {
        return Err("container_port only applies to docker services.".into());
    }
    if raw.container_port == Some(0) {
        return Err("container_port must be between 1 and 65535.".into());
    }
    let container_port = raw.container_port.unwrap_or(DEFAULT_CONTAINER_PORT);
    if raw.kind == ServerKind::Blank && raw.exposure != Exposure::Public {
        return Err("Blank services publish no port, so exposure does not apply.".into());
    }
    if let Some(connection) = &raw.connection {
        if raw.kind != ServerKind::Docker {
            return Err("connection only applies to docker services.".into());
        }
        for (field, value) in [
            ("user", &connection.user),
            ("database", &connection.database),
        ] {
            let valid = value.len() <= 64
                && value
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-');
            if !valid {
                return Err(format!(
                    "connection.{field} can only contain up to 64 letters, digits, '_' and '-'."
                ));
            }
        }
        if !raw.env.values().any(|value| {
            value
                .as_str()
                .is_some_and(|text| text.contains(PASSWORD_PLACEHOLDER))
        }) {
            return Err(format!(
                "connection needs an env value with {PASSWORD_PLACEHOLDER} for its password."
            ));
        }
    }
    let jar_api = match raw.kind {
        ServerKind::Database => {
            return Err(
                "Databases are created with the Database option when creating a server, not from service templates."
                    .into(),
            );
        }
        ServerKind::Minecraft => {
            if !image.is_empty() {
                return Err(
                    "image only applies to docker services; JAR services download their software."
                        .into(),
                );
            }
            if !startup_command.is_empty() {
                return Err(
                    "startup_command only applies to docker services; the Minecraft image starts the server itself."
                        .into(),
                );
            }
            // Any software key is accepted: "paper", "velocity", "purpur",
            // etc. The JAR API in `jar_api` decides where it comes from.
            clean_jar_api(raw.jar_api, software.as_deref())?
        }
        ServerKind::Docker => {
            if software.is_some() {
                return Err("software only applies to JAR (Minecraft) services.".into());
            }
            if raw.jar_api.is_some() {
                return Err("jar_api only applies to JAR (Minecraft) services.".into());
            }
            if image.is_empty() {
                return Err("Docker services need an image.".into());
            }
            validate_image(&image).map_err(|error| error.message().to_string())?;
            if startup_command.chars().count() > MAX_COMMAND_LENGTH {
                return Err(format!(
                    "startup_command can be at most {MAX_COMMAND_LENGTH} characters."
                ));
            }
            if has_control(&startup_command) {
                return Err("startup_command cannot contain control characters.".into());
            }
            String::new()
        }
        ServerKind::Blank => {
            if software.is_some()
                || raw.jar_api.is_some()
                || !image.is_empty()
                || !startup_command.is_empty()
            {
                return Err(
                    "Blank services only take name, description and resources; their workload lives in compose.yaml."
                        .into(),
                );
            }
            if !raw.env.is_empty() {
                return Err("Blank services cannot set env; use compose.yaml instead.".into());
            }
            String::new()
        }
    };

    let resources = ServiceResources {
        memory_mb: raw.resources.memory_mb,
        cpu_cores: raw.resources.cpu_cores,
        pids_limit: raw.resources.pids_limit,
    };
    validate_limits(resources.limits()).map_err(|error| {
        // The shared validator speaks in API field names; translate them to
        // the TOML keys used in service files.
        error
            .message()
            .replace("memoryMb", "resources.memory_mb")
            .replace("cpuCores", "resources.cpu_cores")
            .replace("pidsLimit", "resources.pids_limit")
    })?;

    if raw.env.len() > MAX_ENV_ENTRIES {
        return Err(format!(
            "A service can set at most {MAX_ENV_ENTRIES} env variables."
        ));
    }
    let mut env = BTreeMap::new();
    for (env_key, value) in raw.env {
        let valid_key = !env_key.is_empty()
            && env_key.len() <= MAX_ENV_KEY_LENGTH
            && env_key
                .chars()
                .next()
                .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
            && env_key
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_');
        if !valid_key {
            return Err(format!(
                "env.{env_key} is not a valid variable name (letters, digits and '_', not starting with a digit)."
            ));
        }
        if raw.kind == ServerKind::Minecraft
            && RESERVED_MINECRAFT_ENV.contains(&env_key.to_ascii_uppercase().as_str())
        {
            return Err(format!(
                "env.{env_key} is managed by the panel and cannot be set."
            ));
        }
        let value = env_value(&env_key, value)?;
        if value.chars().count() > MAX_ENV_VALUE_LENGTH || value.contains('\0') {
            return Err(format!("env.{env_key} is too long or contains a NUL byte."));
        }
        env.insert(env_key, value);
    }

    Ok(ServiceDefinition {
        key: key.to_string(),
        name,
        description,
        kind: raw.kind,
        software,
        jar_api,
        image,
        startup_command,
        container_port,
        exposure: raw.exposure,
        connection: raw.connection,
        resources,
        env,
    })
}

/// The key for a directory entry, if it looks like a service file.
fn key_for_path(path: &FsPath) -> Option<String> {
    if path.extension().and_then(|ext| ext.to_str()) != Some("toml") {
        return None;
    }
    let stem = path.file_stem()?.to_str()?;
    validate_key(stem).ok()?;
    Some(stem.to_string())
}

/// Every service file in `dir`, split into valid and invalid definitions.
pub(crate) async fn load_all_in(
    dir: &FsPath,
) -> std::io::Result<(Vec<ServiceDefinition>, Vec<InvalidService>)> {
    let mut entries = match tokio::fs::read_dir(dir).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Ok((Vec::new(), Vec::new()));
        }
        Err(error) => return Err(error),
    };

    let mut services = Vec::new();
    let mut invalid = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        let Some(key) = key_for_path(&path) else {
            continue;
        };
        let result = match tokio::fs::read_to_string(&path).await {
            Ok(source) => parse_service(&key, &source),
            Err(error) => Err(format!("Could not read the file: {error}")),
        };
        match result {
            Ok(service) => services.push(service),
            Err(error) => invalid.push(InvalidService { key, error }),
        }
    }

    services.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.key.cmp(&b.key))
    });
    invalid.sort_by(|a, b| a.key.cmp(&b.key));
    Ok((services, invalid))
}

pub(crate) async fn load_all() -> Result<(Vec<ServiceDefinition>, Vec<InvalidService>), ApiError> {
    load_all_in(&services_dir()).await.map_err(|error| {
        eprintln!("Could not read the services directory: {error}");
        internal("Could not read the service definitions.")
    })
}

/// Raw TOML of one service, or `None` when no such file exists.
async fn read_source(key: &str) -> Result<Option<String>, ApiError> {
    validate_key(key)?;
    match tokio::fs::read_to_string(services_dir().join(format!("{key}.toml"))).await {
        Ok(source) => Ok(Some(source)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => {
            eprintln!("Could not read service {key}: {error}");
            Err(internal("Could not read that service definition."))
        }
    }
}

/// A valid service definition by key. Missing files are 404, broken ones 400.
pub(crate) async fn find_definition(key: &str) -> Result<ServiceDefinition, ApiError> {
    let source = read_source(key)
        .await?
        .ok_or_else(|| not_found(format!("The service \"{key}\" does not exist.")))?;
    parse_service(key, &source)
        .map_err(|error| bad_request(format!("The service \"{key}\" is invalid: {error}")))
}

async fn write_source(key: &str, source: &str, create: bool) -> Result<(), ApiError> {
    let dir = services_dir();
    tokio::fs::create_dir_all(&dir).await.map_err(|error| {
        eprintln!("Could not create the services directory: {error}");
        internal("Could not create the services directory.")
    })?;
    let path = dir.join(format!("{key}.toml"));

    if create {
        // `create_new` makes two concurrent creations of the same key safe.
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .await
            .map_err(|error| {
                if error.kind() == ErrorKind::AlreadyExists {
                    conflict(format!("A service with the key \"{key}\" already exists."))
                } else {
                    eprintln!("Could not create service {key}: {error}");
                    internal("Could not save the service definition.")
                }
            })?;
        use tokio::io::AsyncWriteExt;
        let written = async {
            file.write_all(source.as_bytes()).await?;
            file.sync_all().await
        }
        .await;
        if let Err(error) = written {
            let _ = tokio::fs::remove_file(&path).await;
            eprintln!("Could not write service {key}: {error}");
            return Err(internal("Could not save the service definition."));
        }
        return Ok(());
    }

    // Replace atomically so readers never see a half-written definition.
    let temporary = dir.join(format!(".{key}.{:016x}.tmp", rand::random::<u64>()));
    let result = async {
        tokio::fs::write(&temporary, source.as_bytes()).await?;
        tokio::fs::rename(&temporary, &path).await
    }
    .await;
    if let Err(error) = result {
        let _ = tokio::fs::remove_file(&temporary).await;
        eprintln!("Could not write service {key}: {error}");
        return Err(internal("Could not save the service definition."));
    }
    Ok(())
}

fn check_source_size(source: &str) -> Result<(), ApiError> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(bad_request("Service definitions can be at most 64 KiB."));
    }
    Ok(())
}

#[derive(Serialize)]
pub struct ServicesResponse {
    services: Vec<ServiceDefinition>,
    /// Files that exist but fail to parse or validate, so admins can fix them.
    invalid: Vec<InvalidService>,
}

#[derive(Serialize)]
pub struct ServiceSourceResponse {
    key: String,
    source: String,
    /// Present when the source is valid.
    #[serde(skip_serializing_if = "Option::is_none")]
    service: Option<ServiceDefinition>,
    /// Present when the source is invalid.
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateServiceInput {
    key: String,
    source: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateServiceInput {
    source: String,
}

/// `GET /v0/admin/services` — every service definition on disk.
pub async fn list(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<ServicesResponse>, ApiError> {
    // Collections and the create-server page pick from this list too.
    require_any_permission(
        &state.db,
        &jar,
        &[
            Permission::ServicesManage,
            Permission::CollectionsManage,
            Permission::ServersCreate,
        ],
        "You are not allowed to view services.",
    )
    .await?;
    let (services, invalid) = load_all().await?;
    Ok(Json(ServicesResponse { services, invalid }))
}

/// `GET /v0/admin/services/{key}` — the raw TOML of one service, for editing.
pub async fn get(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(key): Path<String>,
) -> Result<Json<ServiceSourceResponse>, ApiError> {
    require_permission(
        &state.db,
        &jar,
        Permission::ServicesManage,
        "You are not allowed to view service definitions.",
    )
    .await?;
    let source = read_source(&key)
        .await?
        .ok_or_else(|| not_found("That service does not exist."))?;
    let (service, error) = match parse_service(&key, &source) {
        Ok(service) => (Some(service), None),
        Err(error) => (None, Some(error)),
    };
    Ok(Json(ServiceSourceResponse {
        key,
        source,
        service,
        error,
    }))
}

/// `POST /v0/admin/services` — add a new service definition from TOML.
pub async fn create(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(input): Json<CreateServiceInput>,
) -> Result<(StatusCode, Json<ServiceDefinition>), ApiError> {
    let admin = require_permission(
        &state.db,
        &jar,
        Permission::ServicesManage,
        MANAGE_FORBIDDEN,
    )
    .await?;
    let key = input.key.trim().to_string();
    validate_key(&key)?;
    check_source_size(&input.source)?;
    let service = parse_service(&key, &input.source).map_err(bad_request)?;
    write_source(&key, &input.source, true).await?;
    audit::record(
        &state.db,
        &admin,
        "service_created",
        &key,
        Some(&service.name),
    )
    .await;
    Ok((StatusCode::CREATED, Json(service)))
}

/// `PUT /v0/admin/services/{key}` — replace the TOML of an existing service.
pub async fn update(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(key): Path<String>,
    Json(input): Json<UpdateServiceInput>,
) -> Result<Json<ServiceDefinition>, ApiError> {
    let admin = require_permission(
        &state.db,
        &jar,
        Permission::ServicesManage,
        MANAGE_FORBIDDEN,
    )
    .await?;
    if read_source(&key).await?.is_none() {
        return Err(not_found("That service does not exist."));
    }
    check_source_size(&input.source)?;
    let service = parse_service(&key, &input.source).map_err(bad_request)?;
    write_source(&key, &input.source, false).await?;
    audit::record(
        &state.db,
        &admin,
        "service_updated",
        &key,
        Some(&service.name),
    )
    .await;
    Ok(Json(service))
}

/// `GET /v0/services/{key}/versions` — versions and builds offered by the
/// service's JAR API. Proxied so the browser never needs a cross-origin call.
pub async fn versions(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(key): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_any_permission(
        &state.db,
        &jar,
        &[
            Permission::ServicesManage,
            Permission::CollectionsManage,
            Permission::ServersCreate,
        ],
        "You are not allowed to view service versions.",
    )
    .await?;

    let service = find_definition(&key).await?;
    if service.kind != ServerKind::Minecraft || service.jar_api.is_empty() {
        return Err(bad_request("This service does not use a JAR API."));
    }
    let software = service
        .software
        .clone()
        .unwrap_or_else(|| service.key.clone());
    let url = jar_versions_url(&service.jar_api, &software);

    // Bounded in time and size: a slow or huge response must not tie up the
    // request (or memory) indefinitely.
    let client = reqwest::Client::builder()
        .timeout(JAR_API_TIMEOUT)
        .build()
        .map_err(|_| internal("Could not initialize the JAR API client."))?;
    let mut response = client
        .get(&url)
        .send()
        .await
        .map_err(|error| internal(format!("Could not reach the JAR API: {error}")))?;
    if !response.status().is_success() {
        return Err(internal(format!(
            "The JAR API returned {}.",
            response.status()
        )));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| internal(format!("Could not read the JAR API response: {error}")))?
    {
        if body.len() + chunk.len() > MAX_JAR_API_RESPONSE_BYTES {
            return Err(internal("The JAR API response is too large."));
        }
        body.extend_from_slice(&chunk);
    }
    let value: serde_json::Value = serde_json::from_slice(&body)
        .map_err(|error| internal(format!("The JAR API returned invalid JSON: {error}")))?;

    Ok(Json(json!({
        "software": software,
        "versions": value,
    })))
}

/// `DELETE /v0/admin/services/{key}` — delete a service file and drop it from
/// every collection. Servers created from it are not affected.
pub async fn delete(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(key): Path<String>,
) -> Result<StatusCode, ApiError> {
    let admin = require_permission(
        &state.db,
        &jar,
        Permission::ServicesManage,
        MANAGE_FORBIDDEN,
    )
    .await?;
    validate_key(&key)?;
    match tokio::fs::remove_file(services_dir().join(format!("{key}.toml"))).await {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err(not_found("That service does not exist."));
        }
        Err(error) => {
            eprintln!("Could not delete service {key}: {error}");
            return Err(internal("Could not delete the service definition."));
        }
    }
    if let Err(error) = sqlx::query("DELETE FROM collection_members WHERE service_id = $1")
        .bind(&key)
        .execute(&state.db)
        .await
    {
        eprintln!("Could not remove service {key} from collections: {error}");
    }
    audit::record(&state.db, &admin, "service_deleted", &key, None).await;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAPER: &str = r#"
name = "Demo Paper"
description = "A demo template."
kind = "minecraft"
software = "paper"

[resources]
memory_mb = 2048
cpu_cores = 2
pids_limit = 512

[env]
DIFFICULTY = "hard"
MAX_PLAYERS = 20
ONLINE_MODE = true
"#;

    #[test]
    fn parses_a_minecraft_service() {
        let service = parse_service("demo", PAPER).unwrap();
        assert_eq!(service.name, "Demo Paper");
        assert_eq!(service.kind, ServerKind::Minecraft);
        assert_eq!(service.software.as_deref(), Some("paper"));
        assert_eq!(service.resources.memory_mb, 2048);
        assert_eq!(
            service.env.get("MAX_PLAYERS").map(String::as_str),
            Some("20")
        );
        assert_eq!(
            service.env.get("ONLINE_MODE").map(String::as_str),
            Some("true")
        );
        assert!(service.env_pairs().contains(&"DIFFICULTY=hard".to_string()));
    }

    #[test]
    fn accepts_arbitrary_jar_platforms() {
        let service = parse_service(
            "velocity-proxy",
            "name = \"Velocity\"\nkind = \"minecraft\"\nsoftware = \"velocity\"\n",
        )
        .unwrap();
        assert_eq!(service.software.as_deref(), Some("velocity"));
        assert_eq!(service.jar_api, DEFAULT_JAR_API);
        assert_eq!(
            jar_download_url(&service.jar_api, "velocity", "3.4.0"),
            format!("{DEFAULT_JAR_API}/velocity/3.4.0/download")
        );
    }

    #[test]
    fn database_services_get_a_port_and_generated_password() {
        let service = parse_service(
            "db",
            "name = \"DB\"\nkind = \"docker\"\nimage = \"docker.io/library/redis:7\"\ncontainer_port = 6379\n[env]\nREDIS_PASSWORD = \"{{password}}\"\nOTHER = \"x\"\n",
        )
        .unwrap();
        assert_eq!(service.container_port, 6379);
        assert!(service.uses_password());
        let (all, generated) = service.env_pairs_with_password("s3cret");
        assert!(all.contains(&"REDIS_PASSWORD=s3cret".to_string()));
        assert!(all.contains(&"OTHER=x".to_string()));
        assert_eq!(generated, vec!["REDIS_PASSWORD=s3cret".to_string()]);

        let nginx = parse_service(
            "web",
            "name = \"x\"\nkind = \"docker\"\nimage = \"docker.io/library/nginx\"",
        )
        .unwrap();
        assert_eq!(nginx.container_port, DEFAULT_CONTAINER_PORT);
        assert!(!nginx.uses_password());
        assert_eq!(nginx.exposure, Exposure::Public);
        assert!(nginx.connection.is_none());
    }

    #[test]
    fn parses_connection_and_exposure() {
        let service = parse_service(
            "pg",
            "name = \"PG\"\nkind = \"docker\"\nimage = \"postgres\"\nexposure = \"private\"\n[connection]\nscheme = \"postgresql\"\nuser = \"app\"\ndatabase = \"app\"\n[env]\nPOSTGRES_PASSWORD = \"{{password}}\"\n",
        )
        .unwrap();
        assert_eq!(service.exposure, Exposure::Private);
        let connection = service.connection.unwrap();
        assert_eq!(connection.scheme, ConnectionScheme::Postgresql);
        assert_eq!(connection.user, "app");
        assert_eq!(connection.database, "app");
    }

    #[test]
    fn parses_a_minimal_docker_service() {
        let service = parse_service(
            "web",
            "name = \"Web\"\nkind = \"docker\"\nimage = \"nginx:latest\"\n",
        )
        .unwrap();
        assert_eq!(service.kind, ServerKind::Docker);
        assert_eq!(service.image, "nginx:latest");
        assert_eq!(service.resources, ServiceResources::default());
        assert!(service.env.is_empty());
    }

    #[test]
    fn rejects_invalid_definitions() {
        let cases = [
            ("not toml", "name ="),
            ("unknown kind", "name = \"x\"\nkind = \"vm\""),
            (
                "unknown field",
                "name = \"x\"\nkind = \"blank\"\nflavour = 1",
            ),
            ("missing software", "name = \"x\"\nkind = \"minecraft\""),
            (
                "dot software",
                "name = \"x\"\nkind = \"minecraft\"\nsoftware = \"..\"",
            ),
            ("database kind", "name = \"x\"\nkind = \"database\""),
            ("docker without image", "name = \"x\"\nkind = \"docker\""),
            (
                "port on minecraft",
                "name = \"x\"\nsoftware = \"paper\"\ncontainer_port = 80",
            ),
            (
                "connection without password",
                "name = \"x\"\nkind = \"docker\"\nimage = \"redis\"\n[connection]\nscheme = \"redis\"",
            ),
            (
                "connection on minecraft",
                "name = \"x\"\nsoftware = \"paper\"\n[connection]\nscheme = \"redis\"\n[env]\nP = \"{{password}}\"",
            ),
            (
                "unknown scheme",
                "name = \"x\"\nkind = \"docker\"\nimage = \"redis\"\n[connection]\nscheme = \"oracle\"\n[env]\nP = \"{{password}}\"",
            ),
            (
                "bad exposure",
                "name = \"x\"\nkind = \"docker\"\nimage = \"redis\"\nexposure = \"lan\"",
            ),
            (
                "zero port",
                "name = \"x\"\nkind = \"docker\"\nimage = \"nginx\"\ncontainer_port = 0",
            ),
            (
                "bad image",
                "name = \"x\"\nkind = \"docker\"\nimage = \"-v /:/host\"",
            ),
            (
                "image on minecraft",
                "name = \"x\"\nkind = \"minecraft\"\nsoftware = \"paper\"\nimage = \"a\"",
            ),
            ("empty name", "name = \"  \"\nkind = \"blank\""),
            (
                "memory out of range",
                "name = \"x\"\nkind = \"blank\"\n[resources]\nmemory_mb = 64",
            ),
            (
                "reserved env",
                "name = \"x\"\nkind = \"minecraft\"\nsoftware = \"paper\"\n[env]\nEULA = \"true\"",
            ),
            (
                "bad env key",
                "name = \"x\"\nkind = \"docker\"\nimage = \"a\"\n[env]\n\"1X\" = \"y\"",
            ),
            (
                "table env value",
                "name = \"x\"\nkind = \"docker\"\nimage = \"a\"\n[env.X]\ny = 1",
            ),
            (
                "env on blank",
                "name = \"x\"\nkind = \"blank\"\n[env]\nA = \"b\"",
            ),
        ];
        for (label, source) in cases {
            assert!(
                parse_service("x", source).is_err(),
                "{label} should be rejected"
            );
        }
    }

    #[test]
    fn validates_keys() {
        assert!(validate_key("minecraft-paper").is_ok());
        assert!(validate_key("web_2").is_ok());
        for key in [
            "",
            "../etc",
            "Upper",
            "-dash",
            "a/b",
            "a.b",
            &"x".repeat(65),
        ] {
            assert!(validate_key(key).is_err(), "{key:?} should be rejected");
        }
    }

    #[tokio::test]
    async fn lists_valid_and_invalid_files() {
        let dir = std::env::temp_dir().join(format!(
            "lodestone-services-test-{:016x}",
            rand::random::<u64>()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("paper.toml"), PAPER).unwrap();
        std::fs::write(dir.join("broken.toml"), "name = \"x\"").unwrap();
        std::fs::write(dir.join("README.md"), "# not a service").unwrap();
        std::fs::write(dir.join(".paper.0000.tmp"), PAPER).unwrap();
        std::fs::write(dir.join("Bad Key.toml"), PAPER).unwrap();

        let (services, invalid) = load_all_in(&dir).await.unwrap();
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(services.len(), 1);
        assert_eq!(services[0].key, "paper");
        assert_eq!(invalid.len(), 1);
        assert_eq!(invalid[0].key, "broken");

        let (none, _) = load_all_in(&dir).await.unwrap();
        assert!(none.is_empty());
    }

    #[test]
    fn bundled_services_are_valid() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("services");
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let Some(key) = key_for_path(&path) else {
                continue;
            };
            let source = std::fs::read_to_string(&path).unwrap();
            if let Err(error) = parse_service(&key, &source) {
                panic!("{key} is invalid: {error}");
            }
        }
    }
}
