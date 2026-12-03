//! File manager for a server's `/data` directory (world, configs, mods, …).
//!
//! Every operation runs a coreutils program in a short-lived helper container
//! that mounts the server's `/data` volume, as the user the server runs as.
//! That means files can be browsed and edited while the game is stopped, and
//! the API needs no access to the container runtime's storage. Paths from the
//! client are always relative to `/data`; `..` is rejected. Symlinks inside the
//! volume point only at this server's own, unprivileged container.
//!
//! Viewers may list, read and download files. Owners and admins may also write.

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use axum_extra::extract::cookie::CookieJar;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::{process::Stdio, time::Duration};
use tokio::{io::AsyncWriteExt, process::Command};
use tokio_util::io::ReaderStream;

use crate::{
    AppState,
    auth::{ApiError, bad_request, conflict, current_user, forbidden, internal, not_found},
    permissions::Permission,
    servers::{ready_container_access, require_permission},
};

const DATA_ROOT: &str = "/data";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
/// Largest file the text editor opens.
const MAX_EDIT_BYTES: u64 = 2 * 1024 * 1024;
/// Largest upload; mod packs and world archives can be big.
const MAX_UPLOAD_BYTES: u64 = 512 * 1024 * 1024;
const MAX_PATH_LENGTH: usize = 1024;
/// Earlier versions of edited files live here (see [`snapshot`]).
const HISTORY_ROOT: &str = "/data/.lodestone/history";
/// Panel-internal folder in the data volume, hidden from the file manager.
const INTERNAL_DIR: &str = ".lodestone";
/// Files larger than this are not versioned (worlds, jars, archives).
const MAX_HISTORY_BYTES: u64 = 1024 * 1024;
/// Versions kept per file.
const HISTORY_VERSIONS: usize = 10;
/// Largest .zip/.jar that can be browsed (it is read into memory).
const MAX_ARCHIVE_BYTES: u64 = 128 * 1024 * 1024;
/// Entries listed from one archive.
const MAX_ARCHIVE_ENTRIES: usize = 10_000;
/// Largest file inside an archive that can be viewed as text.
const MAX_ARCHIVE_TEXT_BYTES: u64 = 1024 * 1024;
const MAX_NAME_LENGTH: usize = 255;

/// A validated path below `/data`, stored without leading or trailing slashes.
#[derive(Debug, PartialEq)]
struct DataPath(String);

impl DataPath {
    fn parse(input: &str) -> Result<Self, ApiError> {
        if input.len() > MAX_PATH_LENGTH {
            return Err(bad_request("That path is too long."));
        }
        let mut parts = Vec::new();
        for part in input.split('/') {
            match part {
                "" | "." => {}
                ".." => return Err(bad_request("Paths cannot contain '..'.")),
                _ if part.chars().any(char::is_control) => {
                    return Err(bad_request("Names cannot contain control characters."));
                }
                _ if part.len() > MAX_NAME_LENGTH => {
                    return Err(bad_request("That name is too long."));
                }
                _ => parts.push(part),
            }
        }
        Ok(Self(parts.join("/")))
    }

    /// Like [`DataPath::parse`], but the data directory itself is not allowed.
    fn parse_entry(input: &str) -> Result<Self, ApiError> {
        let path = Self::parse(input)?;
        if path.is_root() {
            return Err(bad_request("Choose a file or folder inside the server."));
        }
        Ok(path)
    }

    fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    fn absolute(&self) -> String {
        if self.is_root() {
            DATA_ROOT.to_string()
        } else {
            format!("{DATA_ROOT}/{}", self.0)
        }
    }

    fn name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or_default()
    }

    fn parent_absolute(&self) -> String {
        match self.0.rsplit_once('/') {
            Some((parent, _)) => format!("{DATA_ROOT}/{parent}"),
            None => DATA_ROOT.to_string(),
        }
    }
}

/// Translate coreutils/runtime error output into a response for the user.
fn exec_error(stderr: &str) -> ApiError {
    let message = stderr.trim();
    let lower = message.to_lowercase();

    if lower.contains("is not running") || lower.contains("state improper") {
        conflict("Start the server to manage its files.")
    } else if lower.contains("no such container") {
        not_found("The server's container does not exist anymore.")
    } else if lower.contains("no such file or directory") {
        not_found("That file or folder does not exist (anymore).")
    } else if lower.contains("not a directory") {
        bad_request("That is a file, not a folder.")
    } else if lower.contains("is a directory") || lower.contains("cannot overwrite directory") {
        bad_request("That is a folder, not a file.")
    } else if lower.contains("file exists") || lower.contains("directory not empty") {
        conflict("Something with that name already exists.")
    } else if lower.contains("permission denied") || lower.contains("operation not permitted") {
        forbidden("The server is not allowed to change that file.")
    } else if lower.contains("file name too long") {
        bad_request("That name is too long.")
    } else if lower.contains("subdirectory of itself") {
        bad_request("A folder cannot be moved into itself.")
    } else if message.is_empty() {
        internal("The file operation failed.")
    } else {
        eprintln!("File operation failed: {message}");
        internal("The file operation failed.")
    }
}

/// Run a program in the container and return its stdout.
async fn run(command: &mut Command) -> Result<Vec<u8>, ApiError> {
    let output = tokio::time::timeout(COMMAND_TIMEOUT, command.output())
        .await
        .map_err(|_| internal("The server took too long to respond."))?
        .map_err(|_| internal("Could not reach the container runtime."))?;

    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(exec_error(&String::from_utf8_lossy(&output.stderr)))
    }
}

async fn exists(state: &AppState, container: &str, path: &str) -> Result<bool, ApiError> {
    let output = tokio::time::timeout(
        COMMAND_TIMEOUT,
        state
            .runtime
            .file_command(container, false)
            .args(["test", "-e", path])
            .output(),
    )
    .await
    .map_err(|_| internal("The server took too long to respond."))?
    .map_err(|_| internal("Could not reach the container runtime."))?;

    match (output.status.success(), output.stderr.is_empty()) {
        (true, _) => Ok(true),
        // `test` fails silently when the path is missing; anything on stderr is
        // an error from the runtime itself.
        (false, true) => Ok(false),
        (false, false) => Err(exec_error(&String::from_utf8_lossy(&output.stderr))),
    }
}

enum Kind {
    File(u64),
    Directory,
    Other,
}

async fn stat(state: &AppState, container: &str, path: &str) -> Result<Kind, ApiError> {
    let output = run(state.runtime.file_command(container, false).args([
        "stat",
        "--dereference",
        "--format",
        "%F/%s",
        "--",
        path,
    ]))
    .await?;
    let output = String::from_utf8_lossy(&output);
    let (kind, size) = output.trim().rsplit_once('/').unwrap_or_default();

    Ok(match kind {
        "regular file" | "regular empty file" => Kind::File(size.parse().unwrap_or(0)),
        "directory" => Kind::Directory,
        _ => Kind::Other,
    })
}

#[derive(Debug, Deserialize)]
pub struct PathQuery {
    #[serde(default)]
    path: String,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum EntryKind {
    Directory,
    File,
    Other,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Entry {
    name: String,
    kind: EntryKind,
    size: u64,
    /// Unix timestamp in seconds.
    modified: i64,
}

#[derive(Serialize)]
pub struct ListResponse {
    path: String,
    entries: Vec<Entry>,
}

/// Parse `find -printf '%Y/%s/%T@/%f\0'` output. Names cannot contain `/`, so
/// it is a safe separator; entries are NUL-terminated.
fn parse_listing(output: &[u8]) -> Vec<Entry> {
    let mut entries: Vec<Entry> = output
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
        .filter_map(|record| {
            let record = String::from_utf8_lossy(record);
            let mut fields = record.splitn(4, '/');
            let kind = match fields.next()? {
                "d" => EntryKind::Directory,
                "f" => EntryKind::File,
                _ => EntryKind::Other,
            };
            let size = fields.next()?.parse().unwrap_or(0);
            let modified = fields
                .next()?
                .split('.')
                .next()
                .and_then(|seconds| seconds.parse().ok())
                .unwrap_or(0);
            let name = fields.next()?.to_string();
            Some(Entry {
                name,
                kind,
                size,
                modified,
            })
        })
        .collect();

    entries.sort_by(|a, b| {
        (a.kind != EntryKind::Directory)
            .cmp(&(b.kind != EntryKind::Directory))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    entries
}

pub async fn list(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Query(query): Query<PathQuery>,
) -> Result<Json<ListResponse>, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    let (container, access) = ready_container_access(&state, id, &user).await?;
    require_permission(&access, Permission::FileRead)?;
    let path = DataPath::parse(&query.path)?;

    // The trailing slash makes `find` fail with "Not a directory" for files.
    let directory = format!("{}/", path.absolute());
    let output = run(state.runtime.file_command(&container, false).args([
        "find",
        &directory,
        "-mindepth",
        "1",
        "-maxdepth",
        "1",
        "-printf",
        "%Y/%s/%T@/%f\\0",
    ]))
    .await?;

    let mut entries = parse_listing(&output);
    if path.is_root() {
        entries.retain(|entry| entry.name != INTERNAL_DIR);
    }
    Ok(Json(ListResponse {
        path: path.0,
        entries,
    }))
}

#[derive(Serialize)]
pub struct ContentResponse {
    path: String,
    content: String,
}

/// Open a text file for the editor.
pub async fn read(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Query(query): Query<PathQuery>,
) -> Result<Json<ContentResponse>, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    let (container, access) = ready_container_access(&state, id, &user).await?;
    require_permission(&access, Permission::FileRead)?;
    let path = DataPath::parse_entry(&query.path)?;
    let absolute = path.absolute();

    match stat(&state, &container, &absolute).await? {
        Kind::File(size) if size > MAX_EDIT_BYTES => {
            return Err(ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "This file is too large to edit here. Download it instead.",
            ));
        }
        Kind::File(_) => {}
        _ => return Err(bad_request("Only files can be opened.")),
    }

    let bytes = run(state
        .runtime
        .file_command(&container, false)
        .args(["cat", "--", &absolute]))
    .await?;
    let content = String::from_utf8(bytes)
        .ok()
        .filter(|text| !text.contains('\0'))
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "This is not a text file. Download it instead.",
            )
        })?;

    Ok(Json(ContentResponse {
        path: path.0,
        content,
    }))
}

#[derive(Debug, Deserialize)]
pub struct WriteQuery {
    path: String,
    /// Replace an existing file; otherwise an existing name is a conflict.
    #[serde(default)]
    overwrite: bool,
}

/// Save the request body as a file (editor saves and uploads). The body is
/// streamed into a temporary file that replaces the target only once it is
/// complete, so an interrupted upload never leaves a truncated file behind.
pub async fn write(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Query(query): Query<WriteQuery>,
    body: Body,
) -> Result<StatusCode, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    let (container, access) = ready_container_access(&state, id, &user).await?;
    require_permission(&access, Permission::FileWrite)?;
    let path = DataPath::parse_entry(&query.path)?;
    let absolute = path.absolute();

    if !query.overwrite && exists(&state, &container, &absolute).await? {
        return Err(conflict(format!("“{}” already exists.", path.name())));
    }

    // Names may already be up to 255 bytes, the usual file name limit, so the
    // temporary name only keeps a prefix of the original.
    let mut prefix_end = path.name().len().min(MAX_NAME_LENGTH - 40);
    while !path.name().is_char_boundary(prefix_end) {
        prefix_end -= 1;
    }
    let temporary = format!(
        "{}/.{}.lodestone-{:016x}.part",
        path.parent_absolute(),
        &path.name()[..prefix_end],
        rand::random::<u64>()
    );
    let mut child = state
        .runtime
        .file_command(&container, true)
        .args(["tee", "--", &temporary])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| internal("Could not reach the container runtime."))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| internal("Could not write the file."))?;

    let mut stream = body.into_data_stream();
    let mut received: u64 = 0;
    let mut upload_error = None;
    while let Some(chunk) = stream.next().await {
        let Ok(chunk) = chunk else {
            upload_error = Some(bad_request("The upload was interrupted."));
            break;
        };
        received += chunk.len() as u64;
        if received > MAX_UPLOAD_BYTES {
            upload_error = Some(ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Files can be at most 512 MiB.",
            ));
            break;
        }
        // A failed write means `tee` exited; its stderr explains why.
        if stdin.write_all(&chunk).await.is_err() {
            break;
        }
    }
    drop(stdin);

    let output = child
        .wait_with_output()
        .await
        .map_err(|_| internal("Could not write the file."))?;
    // Finish in a task of its own: if the browser disconnects now, keeping
    // the old version, moving the new file into place and cleaning up still
    // happen, so a save never stops halfway or leaves a `.part` file behind.
    let finish = {
        let state = state.clone();
        let container = container.clone();
        let path = DataPath(path.0.clone());
        let overwrite = query.overwrite;
        tokio::spawn(async move {
            if upload_error.is_none() && output.status.success() && overwrite {
                // A failed snapshot never blocks the save itself.
                if let Err(error) = snapshot(&state, &container, &path).await {
                    eprintln!(
                        "Could not keep a version of {}: {}",
                        path.0,
                        error.message()
                    );
                }
            }
            let result = match upload_error {
                Some(error) => Err(error),
                None if !output.status.success() => {
                    Err(exec_error(&String::from_utf8_lossy(&output.stderr)))
                }
                None => run(state.runtime.file_command(&container, false).args([
                    "mv",
                    "--force",
                    "--no-target-directory",
                    "--",
                    &temporary,
                    &absolute,
                ]))
                .await
                .map(|_| ()),
            };
            if result.is_err() {
                let _ = run(state
                    .runtime
                    .file_command(&container, false)
                    .args(["rm", "-f", "--", &temporary]))
                .await;
            }
            result
        })
    };
    finish
        .await
        .map_err(|_| internal("Could not write the file."))??;
    crate::activity::record(&state.db, id, user.id, "file_written", Some(&path.0)).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Folder holding the versions of `path`. The `.versions` suffix keeps it
/// apart from history folders of files inside a folder named like `path`.
fn history_dir(path: &DataPath) -> String {
    format!("{HISTORY_ROOT}/{}.versions", path.0)
}

/// Copy the current content of `path` into its history before it is
/// replaced, and keep only the newest [`HISTORY_VERSIONS`] versions. Missing
/// files, folders, large files and the history itself are skipped.
async fn snapshot(state: &AppState, container: &str, path: &DataPath) -> Result<(), ApiError> {
    if path.0 == INTERNAL_DIR || path.0.starts_with(&format!("{INTERNAL_DIR}/")) {
        return Ok(());
    }
    let absolute = path.absolute();
    if !exists(state, container, &absolute).await? {
        return Ok(());
    }
    match stat(state, container, &absolute).await? {
        Kind::File(size) if size <= MAX_HISTORY_BYTES => {}
        _ => return Ok(()),
    }
    let version = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis())
        .to_string();
    // Paths are passed as arguments, never spliced into the script.
    let script = r#"mkdir -p -- "$1" && cp -- "$2" "$1/$3" && ls -1 -- "$1" | sort -rn | tail -n +$(( $4 + 1 )) | while IFS= read -r old; do rm -f -- "$1/$old"; done"#;
    run(state.runtime.file_command(container, false).args([
        "sh",
        "-c",
        script,
        "sh",
        &history_dir(path),
        &absolute,
        &version,
        &HISTORY_VERSIONS.to_string(),
    ]))
    .await
    .map(|_| ())
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileVersion {
    /// Opaque id: the save time in Unix milliseconds.
    id: String,
    /// When this content was replaced, Unix milliseconds.
    saved_at: i64,
    size: u64,
}

#[derive(Serialize)]
pub struct HistoryResponse {
    path: String,
    versions: Vec<FileVersion>,
}

/// Parse `find -printf '%f/%s\0'` of a history folder, newest first.
fn parse_versions(output: &[u8]) -> Vec<FileVersion> {
    let mut versions: Vec<FileVersion> = output
        .split(|byte| *byte == 0)
        .filter_map(|record| {
            let record = String::from_utf8_lossy(record);
            let (id, size) = record.split_once('/')?;
            let saved_at = id.parse().ok()?;
            Some(FileVersion {
                id: id.to_string(),
                saved_at,
                size: size.parse().unwrap_or(0),
            })
        })
        .collect();
    versions.sort_by_key(|version| std::cmp::Reverse(version.saved_at));
    versions
}

/// `GET /v0/servers/{id}/files/history?path=` — earlier versions of a file.
pub async fn history(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Query(query): Query<PathQuery>,
) -> Result<Json<HistoryResponse>, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    let (container, access) = ready_container_access(&state, id, &user).await?;
    require_permission(&access, Permission::FileRead)?;
    let path = DataPath::parse_entry(&query.path)?;
    let directory = history_dir(&path);
    if !exists(&state, &container, &directory).await? {
        return Ok(Json(HistoryResponse {
            path: path.0,
            versions: Vec::new(),
        }));
    }
    let output = run(state.runtime.file_command(&container, false).args([
        "find",
        &format!("{directory}/"),
        "-mindepth",
        "1",
        "-maxdepth",
        "1",
        "-type",
        "f",
        "-printf",
        "%f/%s\\0",
    ]))
    .await?;
    Ok(Json(HistoryResponse {
        path: path.0,
        versions: parse_versions(&output),
    }))
}

#[derive(Debug, Deserialize)]
pub struct VersionQuery {
    path: String,
    version: String,
}

/// `GET /v0/servers/{id}/files/history/content?path=&version=`
pub async fn history_content(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Query(query): Query<VersionQuery>,
) -> Result<Json<ContentResponse>, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    let (container, access) = ready_container_access(&state, id, &user).await?;
    require_permission(&access, Permission::FileRead)?;
    let path = DataPath::parse_entry(&query.path)?;
    if query.version.is_empty()
        || query.version.len() > 20
        || !query.version.chars().all(|ch| ch.is_ascii_digit())
    {
        return Err(bad_request("Unknown version."));
    }
    let file = format!("{}/{}", history_dir(&path), query.version);
    if !exists(&state, &container, &file).await? {
        return Err(not_found("That version does not exist (anymore)."));
    }
    let bytes = run(state
        .runtime
        .file_command(&container, false)
        .args(["cat", "--", &file]))
    .await?;
    let content = String::from_utf8(bytes)
        .ok()
        .filter(|text| !text.contains('\0'))
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "This version is not a text file.",
            )
        })?;
    Ok(Json(ContentResponse {
        path: path.0,
        content,
    }))
}

#[derive(Debug, PartialEq, Serialize)]
pub struct ArchiveEntry {
    /// Full name inside the archive, `/`-separated; folders end in `/`.
    name: String,
    size: u64,
    directory: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveResponse {
    path: String,
    entries: Vec<ArchiveEntry>,
    /// More entries exist than were listed.
    truncated: bool,
}

/// Read a .zip/.jar from the volume into memory.
async fn read_archive(
    state: &AppState,
    container: &str,
    path: &DataPath,
) -> Result<Vec<u8>, ApiError> {
    let lower = path.name().to_ascii_lowercase();
    if !(lower.ends_with(".zip") || lower.ends_with(".jar")) {
        return Err(bad_request("Only .zip and .jar files can be opened."));
    }
    let absolute = path.absolute();
    match stat(state, container, &absolute).await? {
        Kind::File(size) if size > MAX_ARCHIVE_BYTES => Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "This archive is too large to browse here. Download it instead.",
        )),
        Kind::File(_) => {
            run(state
                .runtime
                .file_command(container, false)
                .args(["cat", "--", &absolute]))
            .await
        }
        _ => Err(bad_request("Only files can be opened.")),
    }
}

fn open_zip(bytes: Vec<u8>) -> Result<zip::ZipArchive<std::io::Cursor<Vec<u8>>>, ApiError> {
    zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|_| bad_request("This file is not a valid .zip or .jar archive."))
}

/// List an archive's entries (at most [`MAX_ARCHIVE_ENTRIES`]).
fn list_zip(bytes: Vec<u8>) -> Result<(Vec<ArchiveEntry>, bool), ApiError> {
    let mut archive = open_zip(bytes)?;
    let total = archive.len();
    let mut entries = Vec::with_capacity(total.min(MAX_ARCHIVE_ENTRIES));
    for index in 0..total.min(MAX_ARCHIVE_ENTRIES) {
        let Ok(file) = archive.by_index_raw(index) else {
            continue;
        };
        let Ok(name) = file.name() else {
            continue;
        };
        entries.push(ArchiveEntry {
            name: name.to_string(),
            size: file.size(),
            directory: file.is_dir(),
        });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok((entries, total > MAX_ARCHIVE_ENTRIES))
}

/// The text of one archive entry.
fn read_zip_entry(bytes: Vec<u8>, entry: &str) -> Result<String, ApiError> {
    use std::io::Read;
    let mut archive = open_zip(bytes)?;
    let file = archive
        .by_name(entry)
        .map_err(|_| not_found("That file is not in the archive."))?;
    if file.is_dir() {
        return Err(bad_request("That is a folder, not a file."));
    }
    if file.size() > MAX_ARCHIVE_TEXT_BYTES {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "This file is too large to view here.",
        ));
    }
    let mut content = Vec::new();
    // Bounded even if the stored size is wrong (zip bombs).
    file.take(MAX_ARCHIVE_TEXT_BYTES + 1)
        .read_to_end(&mut content)
        .map_err(|_| bad_request("This file in the archive could not be read."))?;
    if content.len() as u64 > MAX_ARCHIVE_TEXT_BYTES {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "This file is too large to view here.",
        ));
    }
    String::from_utf8(content)
        .ok()
        .filter(|text| !text.contains('\0'))
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "This is not a text file.",
            )
        })
}

/// `GET /v0/servers/{id}/files/archive?path=` — entries of a .zip or .jar.
pub async fn archive(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Query(query): Query<PathQuery>,
) -> Result<Json<ArchiveResponse>, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    let (container, access) = ready_container_access(&state, id, &user).await?;
    require_permission(&access, Permission::FileRead)?;
    let path = DataPath::parse_entry(&query.path)?;
    let bytes = read_archive(&state, &container, &path).await?;
    let (entries, truncated) = tokio::task::spawn_blocking(move || list_zip(bytes))
        .await
        .map_err(|_| internal("Could not read the archive."))??;
    Ok(Json(ArchiveResponse {
        path: path.0,
        entries,
        truncated,
    }))
}

#[derive(Debug, Deserialize)]
pub struct ArchiveEntryQuery {
    path: String,
    entry: String,
}

#[derive(Serialize)]
pub struct ArchiveContentResponse {
    path: String,
    entry: String,
    content: String,
}

/// `GET /v0/servers/{id}/files/archive/entry?path=&entry=` — view a text file
/// inside a .zip or .jar (read-only).
pub async fn archive_entry(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Query(query): Query<ArchiveEntryQuery>,
) -> Result<Json<ArchiveContentResponse>, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    let (container, access) = ready_container_access(&state, id, &user).await?;
    require_permission(&access, Permission::FileRead)?;
    let path = DataPath::parse_entry(&query.path)?;
    if query.entry.is_empty() || query.entry.len() > MAX_PATH_LENGTH {
        return Err(bad_request("Choose a file inside the archive."));
    }
    let bytes = read_archive(&state, &container, &path).await?;
    let entry = query.entry.clone();
    let content = tokio::task::spawn_blocking(move || read_zip_entry(bytes, &entry))
        .await
        .map_err(|_| internal("Could not read the archive."))??;
    Ok(Json(ArchiveContentResponse {
        path: path.0,
        entry: query.entry,
        content,
    }))
}

/// `attachment` header with an ASCII fallback and the UTF-8 name (RFC 6266).
fn content_disposition(name: &str) -> HeaderValue {
    let fallback: String = name
        .chars()
        .map(|ch| {
            if (ch.is_ascii_graphic() && ch != '"' && ch != '\\') || ch == ' ' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let encoded: String = name
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect();

    HeaderValue::from_str(&format!(
        "attachment; filename=\"{fallback}\"; filename*=UTF-8''{encoded}"
    ))
    .unwrap_or_else(|_| HeaderValue::from_static("attachment"))
}

/// Download a file, or a folder as `.tar.gz`.
pub async fn download(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Query(query): Query<PathQuery>,
) -> Result<Response, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    let (container, access) = ready_container_access(&state, id, &user).await?;
    require_permission(&access, Permission::FileRead)?;
    let path = DataPath::parse(&query.path)?;
    let absolute = path.absolute();

    let (mut command, file_name, content_type, length) =
        match stat(&state, &container, &absolute).await? {
            Kind::File(size) if !path.is_root() => {
                let mut command = state.runtime.file_command(&container, false);
                command.args(["cat", "--", &absolute]);
                (
                    command,
                    path.name().to_string(),
                    "application/octet-stream",
                    Some(size),
                )
            }
            Kind::Directory => {
                let (parent, name) = if path.is_root() {
                    ("/".to_string(), "data")
                } else {
                    (path.parent_absolute(), path.name())
                };
                let mut command = state.runtime.file_command(&container, false);
                command.args(["tar", "-czf", "-", "-C", &parent, "--", name]);
                (command, format!("{name}.tar.gz"), "application/gzip", None)
            }
            _ => return Err(bad_request("This entry cannot be downloaded.")),
        };

    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| internal("Could not reach the container runtime."))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| internal("Could not read the file."))?;
    // The child is killed on drop; keep it alive until it finishes streaming.
    // If the client disconnects, the closed pipe ends it.
    tokio::spawn(async move {
        let _ = child.wait().await;
    });

    let mut response = Body::from_stream(ReaderStream::new(stdout)).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(header::CONTENT_DISPOSITION, content_disposition(&file_name));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Some(length) = length {
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    }
    Ok(response)
}

#[derive(Debug, Deserialize)]
pub struct FolderInput {
    path: String,
}

pub async fn create_folder(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(input): Json<FolderInput>,
) -> Result<StatusCode, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    let (container, access) = ready_container_access(&state, id, &user).await?;
    require_permission(&access, Permission::FileWrite)?;
    let path = DataPath::parse_entry(&input.path)?;

    run(state
        .runtime
        .file_command(&container, false)
        .args(["mkdir", "--", &path.absolute()]))
    .await?;
    crate::activity::record(&state.db, id, user.id, "folder_created", Some(&path.0)).await;
    Ok(StatusCode::CREATED)
}

#[derive(Debug, Deserialize)]
pub struct MoveInput {
    from: String,
    to: String,
}

/// Rename or move an entry. Never replaces an existing entry.
pub async fn rename(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(input): Json<MoveInput>,
) -> Result<StatusCode, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    let (container, access) = ready_container_access(&state, id, &user).await?;
    require_permission(&access, Permission::FileWrite)?;
    let from = DataPath::parse_entry(&input.from)?;
    let to = DataPath::parse_entry(&input.to)?;
    if from == to {
        return Ok(StatusCode::NO_CONTENT);
    }

    let target = to.absolute();
    if exists(&state, &container, &target).await? {
        return Err(conflict(format!("“{}” already exists.", to.name())));
    }
    run(state.runtime.file_command(&container, false).args([
        "mv",
        "--no-target-directory",
        "--",
        &from.absolute(),
        &target,
    ]))
    .await?;
    let detail = format!("{} → {}", from.0, to.0);
    crate::activity::record(&state.db, id, user.id, "file_renamed", Some(&detail)).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Delete a file or a folder with everything in it.
pub async fn remove(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Query(query): Query<PathQuery>,
) -> Result<StatusCode, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    let (container, access) = ready_container_access(&state, id, &user).await?;
    require_permission(&access, Permission::FileWrite)?;
    let path = DataPath::parse_entry(&query.path)?;
    let absolute = path.absolute();

    if !exists(&state, &container, &absolute).await? {
        return Err(not_found("That file or folder does not exist (anymore)."));
    }
    run(state
        .runtime
        .file_command(&container, false)
        .args(["rm", "-rf", "--", &absolute]))
    .await?;
    crate::activity::record(&state.db, id, user.id, "file_deleted", Some(&path.0)).await;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_zip() -> Vec<u8> {
        use std::io::Write;
        let mut buffer = std::io::Cursor::new(Vec::new());
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options = zip::write::SimpleFileOptions::default();
        writer.add_directory("com/", options).unwrap();
        writer.start_file("plugin.yml", options).unwrap();
        writer.write_all(b"name: Demo\nversion: 1.0\n").unwrap();
        writer.start_file("com/Main.class", options).unwrap();
        writer.write_all(&[0xca, 0xfe, 0x00, 0xba, 0xbe]).unwrap();
        writer.finish().unwrap();
        buffer.into_inner()
    }

    #[test]
    fn lists_and_reads_archives() {
        let (entries, truncated) = list_zip(sample_zip()).unwrap();
        assert!(!truncated);
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["com/", "com/Main.class", "plugin.yml"]);
        assert!(entries[0].directory);
        assert_eq!(
            read_zip_entry(sample_zip(), "plugin.yml").unwrap(),
            "name: Demo\nversion: 1.0\n"
        );
        assert!(read_zip_entry(sample_zip(), "com/Main.class").is_err());
        assert!(read_zip_entry(sample_zip(), "missing.yml").is_err());
        assert!(list_zip(b"not a zip".to_vec()).is_err());
    }

    #[test]
    fn parses_history_versions_newest_first() {
        let versions = parse_versions(b"1700000000000/12\x001700000005000/30\x00junk\x00");
        assert_eq!(versions.len(), 2);
        assert_eq!(versions[0].id, "1700000005000");
        assert_eq!(versions[0].size, 30);
        assert_eq!(versions[1].saved_at, 1_700_000_000_000);
    }

    #[test]
    fn normalizes_paths() {
        assert_eq!(DataPath::parse("").unwrap().absolute(), "/data");
        assert_eq!(DataPath::parse("/").unwrap().absolute(), "/data");
        assert_eq!(
            DataPath::parse("/world//region/./r.0.0.mca/")
                .unwrap()
                .absolute(),
            "/data/world/region/r.0.0.mca"
        );
        assert_eq!(DataPath::parse("-rf").unwrap().absolute(), "/data/-rf");
    }

    #[test]
    fn rejects_escaping_paths() {
        assert!(DataPath::parse("../etc/passwd").is_err());
        assert!(DataPath::parse("world/../../etc").is_err());
        assert!(DataPath::parse("bad\nname").is_err());
        assert!(DataPath::parse_entry("/").is_err());
    }

    #[test]
    fn splits_names_and_parents() {
        let path = DataPath::parse("world/level.dat").unwrap();
        assert_eq!(path.name(), "level.dat");
        assert_eq!(path.parent_absolute(), "/data/world");
        let top = DataPath::parse("server.properties").unwrap();
        assert_eq!(top.parent_absolute(), "/data");
    }

    #[test]
    fn parses_find_output_directories_first() {
        let output = b"f/1024/1700000000.5/server.properties\0d/4096/1700000001.0/world\0f/0/1700000002.25/a b.txt\0";
        let entries = parse_listing(output);
        assert_eq!(entries[0].name, "world");
        assert_eq!(entries[0].kind, EntryKind::Directory);
        assert_eq!(entries[1].name, "a b.txt");
        assert_eq!(entries[1].modified, 1700000002);
        assert_eq!(entries[2].size, 1024);
    }

    #[test]
    fn encodes_download_names() {
        assert_eq!(
            content_disposition("Welt ä.zip").to_str().unwrap(),
            "attachment; filename=\"Welt _.zip\"; filename*=UTF-8''Welt%20%C3%A4.zip"
        );
    }
}
