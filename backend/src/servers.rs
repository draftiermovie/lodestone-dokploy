//! Minecraft server management: create servers backed by itzg/minecraft-server
//! containers and expose their console over a WebSocket.

use axum::{
    Json,
    extract::{
        Path, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use axum_extra::extract::cookie::CookieJar;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use std::{collections::HashSet, net::TcpListener, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    sync::mpsc,
    time::Instant,
};

use crate::{
    AppState,
    auth::{
        ApiError, User, UserSummary, bad_request, conflict, current_user, forbidden, internal,
        not_found,
    },
    containers::{
        Limits, PowerAction, PowerError, ServerKind, Software, TemplateSettings, strip_formatting,
    },
    permissions::{self, Permission},
    roles,
    services::{ConnectionScheme, Exposure},
};

const MAX_NAME_LENGTH: usize = 64;
const MAX_DESCRIPTION_LENGTH: usize = 500;
const MAX_COMMAND_LENGTH: usize = 256;
const LOG_TAIL_LINES: u32 = 500;
const STATUS_POLL_INTERVAL: Duration = Duration::from_secs(1);
/// How often an open console re-checks the session and permissions.
const CONSOLE_RECHECK_INTERVAL: Duration = Duration::from_secs(15);
const ACCESS_ENDED: &str = "Your session ended or your access to this server was removed.";
/// Ports below this need root on most hosts.
const MIN_PORT: u16 = 1024;

/// Base query for [`ServerRow`]; the argument is appended at compile time so the
/// SQL stays a static string.
macro_rules! select_server {
    ($tail:literal) => {
        concat!(
            "SELECT s.id, s.name, s.description, s.owner_id, o.username AS owner_username,
                    s.created_by, s.container_name, s.port, s.software, s.kind, s.image,
                    s.status, s.error, s.icon, s.created_at, s.installing,
                    s.avatar_key, s.memory_mb, s.cpu_cores, s.pids_limit,
                    s.service_key, s.service_name, s.service_collection,
                    s.version, s.build, s.exposure, s.network_alias, s.connection
               FROM servers s
               JOIN users o ON o.id = s.owner_id ",
            $tail
        )
    };
}

#[derive(Debug, FromRow)]
pub(crate) struct ServerRow {
    id: i64,
    name: String,
    description: String,
    owner_id: i64,
    owner_username: String,
    created_by: i64,
    container_name: String,
    port: i64,
    software: String,
    kind: String,
    image: String,
    status: String,
    error: Option<String>,
    icon: String,
    created_at: i64,
    installing: i64,
    avatar_key: String,
    memory_mb: i64,
    cpu_cores: i64,
    pids_limit: i64,
    service_key: String,
    service_name: String,
    service_collection: String,
    version: String,
    build: String,
    exposure: String,
    network_alias: String,
    connection: String,
}

/// A server together with the caller's permissions on it.
pub(crate) struct ServerAccess {
    pub row: ServerRow,
    /// `None` for the owner or creator, who have full access.
    pub permissions: Option<Vec<Permission>>,
}

impl ServerAccess {
    /// The server's kind as stored (`minecraft`, `docker`, …).
    pub fn kind(&self) -> &str {
        &self.row.kind
    }

    pub fn has(&self, permission: Permission) -> bool {
        self.permissions
            .as_ref()
            .is_none_or(|granted| granted.contains(&permission))
    }

    /// Only the owner (or creator) may manage who has access.
    pub fn can_manage(&self) -> bool {
        self.permissions.is_none()
    }
}

pub(crate) fn require_permission(
    access: &ServerAccess,
    permission: Permission,
) -> Result<(), ApiError> {
    if access.has(permission) {
        Ok(())
    } else {
        Err(forbidden("You do not have permission to do that."))
    }
}

pub(crate) fn require_manage(access: &ServerAccess) -> Result<(), ApiError> {
    if access.can_manage() {
        Ok(())
    } else {
        Err(forbidden("Only the owner can manage sub-users."))
    }
}

#[derive(Debug, Serialize)]
pub struct Server {
    id: i64,
    name: String,
    description: String,
    owner: UserSummary,
    port: i64,
    software: String,
    kind: ServerKind,
    #[serde(skip_serializing_if = "String::is_empty")]
    image: String,
    status: String,
    error: Option<String>,
    /// `letter` for an initial tile, `logo` for the Lodestone mark.
    icon: String,
    created_at: i64,
    /// True while a Minecraft server is still on its first start.
    installing: bool,
    /// Object key of the service's profile picture in S3 storage.
    avatar_key: String,
    /// Resource limits in MiB / cores / processes; 0 means runtime default.
    #[serde(rename = "memoryMb")]
    memory_mb: u32,
    #[serde(rename = "cpuCores")]
    cpu_cores: u32,
    #[serde(rename = "pidsLimit")]
    pids_limit: u32,
    /// The service template the server was created from, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    service: Option<ServiceOrigin>,
    /// Minecraft version and optional build chosen at creation time.
    #[serde(skip_serializing_if = "String::is_empty")]
    version: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    build: String,
    /// `public` or `private` (host port bound to 127.0.0.1 only).
    exposure: Exposure,
    /// Name other servers reach this one by on the shared network.
    #[serde(skip_serializing_if = "String::is_empty")]
    network_alias: String,
    /// Connection scheme when the server is a database; the credentials
    /// themselves are only served by `GET /v0/servers/{id}/connection`.
    #[serde(skip_serializing_if = "Option::is_none")]
    database: Option<ConnectionScheme>,
}

/// Connection details stored with a database server (JSON in
/// `servers.connection`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct StoredConnection {
    scheme: ConnectionScheme,
    #[serde(default)]
    user: String,
    password: String,
    #[serde(default)]
    database: String,
    /// Port inside the container; 0 for the engine's standard port.
    #[serde(default)]
    container_port: u16,
}

impl ServerRow {
    fn stored_connection(&self) -> Option<StoredConnection> {
        (!self.connection.is_empty())
            .then(|| serde_json::from_str(&self.connection).ok())
            .flatten()
    }
}

/// Which service template a server was created from. The name and collection
/// are copies taken at creation time, so they survive later edits to or the
/// deletion of the template.
#[derive(Debug, Serialize)]
pub struct ServiceOrigin {
    key: String,
    name: String,
    /// Collection the template was picked from; empty when unknown.
    #[serde(skip_serializing_if = "String::is_empty")]
    collection: String,
    /// Whether the template still exists and is valid. Only reported for a
    /// single server (`GET /v0/servers/{id}`), not in lists.
    #[serde(skip_serializing_if = "Option::is_none")]
    available: Option<bool>,
}

impl Server {
    /// Check whether the server's template still exists, and use its current
    /// name when none was recorded (servers backfilled by migration 0020 only
    /// know the key).
    async fn resolve_service(&mut self) {
        let Some(origin) = self.service.as_mut() else {
            return;
        };
        match crate::services::find_definition(&origin.key).await {
            Ok(definition) => {
                if origin.name == origin.key {
                    origin.name = definition.name;
                }
                origin.available = Some(true);
            }
            Err(_) => origin.available = Some(false),
        }
    }
}

impl ServerRow {
    pub(crate) fn container_name(&self) -> &str {
        &self.container_name
    }

    pub(crate) fn owner(&self) -> UserSummary {
        UserSummary {
            id: self.owner_id,
            username: self.owner_username.clone(),
        }
    }
}

impl From<ServerRow> for Server {
    fn from(row: ServerRow) -> Self {
        let database = row.stored_connection().map(|connection| connection.scheme);
        Self {
            id: row.id,
            name: row.name,
            description: row.description,
            owner: UserSummary {
                id: row.owner_id,
                username: row.owner_username,
            },
            port: row.port,
            software: row.software,
            kind: ServerKind::parse(&row.kind),
            image: row.image,
            status: row.status,
            error: row.error,
            icon: row.icon,
            created_at: row.created_at,
            installing: row.installing != 0,
            avatar_key: row.avatar_key,
            memory_mb: row.memory_mb as u32,
            cpu_cores: row.cpu_cores as u32,
            pids_limit: row.pids_limit as u32,
            service: (!row.service_key.is_empty()).then(|| ServiceOrigin {
                name: if row.service_name.is_empty() {
                    row.service_key.clone()
                } else {
                    row.service_name
                },
                key: row.service_key,
                collection: row.service_collection,
                available: None,
            }),
            database,
            exposure: Exposure::parse(&row.exposure),
            network_alias: row.network_alias,
            version: row.version,
            build: row.build,
        }
    }
}

#[derive(Serialize)]
pub struct ServerListItem {
    #[serde(flatten)]
    server: Server,
    /// Live container state (`running`, `exited`, …) when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    container_state: Option<String>,
}

#[derive(Serialize)]
pub struct ServersResponse {
    servers: Vec<ServerListItem>,
}

#[derive(Serialize)]
pub struct ServerResponse {
    server: Server,
    /// Live container state (`running`, `exited`, …) when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    container_state: Option<String>,
    /// Effective permissions for the caller. `None` means full access (owner
    /// or creator); sub-users get the grants stored in the database.
    #[serde(skip_serializing_if = "Option::is_none")]
    permissions: Option<Vec<Permission>>,
}

#[derive(Debug, Deserialize)]
pub struct CreateServerInput {
    name: String,
    #[serde(default)]
    description: String,
    /// Defaults to the signed-in user.
    owner_id: Option<i64>,
    /// Host port for the game; the lowest free one when omitted.
    port: Option<u16>,
    #[serde(default)]
    software: Software,
    /// Minecraft keeps the itzg image; Docker runs a user-supplied image;
    /// Blank creates a project whose workload lives in compose.yaml.
    #[serde(default)]
    kind: ServerKind,
    /// Container image for `kind: "docker"`.
    #[serde(default)]
    image: String,
    /// The itzg image refuses to start unless the Minecraft EULA is accepted.
    #[serde(default)]
    accept_eula: bool,
    /// Memory limit in MiB; 0 or omitted uses the runtime default.
    #[serde(default, rename = "memoryMb")]
    memory_mb: Option<u32>,
    /// CPU limit in cores; 0 or omitted uses the runtime default.
    #[serde(default, rename = "cpuCores")]
    cpu_cores: Option<u32>,
    /// Process limit; 0 or omitted uses the runtime default.
    #[serde(default, rename = "pidsLimit")]
    pids_limit: Option<u32>,
    /// Key of a service definition (see `services.rs`). When set, the
    /// template decides kind, software, image, environment and startup
    /// command; omitted resource limits fall back to the template's.
    #[serde(default)]
    service: Option<String>,
    /// Collection the template was picked from. Optional; when given, the
    /// service must belong to it. Its name is stored with the server.
    #[serde(default)]
    collection: Option<i64>,
    /// Minecraft version to run. Required for JAR-based service templates.
    #[serde(default)]
    version: Option<String>,
    /// Optional build of the selected version.
    #[serde(default)]
    build: Option<String>,
    /// Database engine for `kind: "database"` (see `databases.rs`); its
    /// version is taken from `version`, defaulting to the newest.
    #[serde(default)]
    engine: Option<String>,
    /// Whether the host port is reachable from other machines. Defaults to
    /// the template's exposure (database templates are private).
    #[serde(default)]
    exposure: Option<Exposure>,
}

#[derive(Serialize)]
pub struct PortSuggestion {
    port: u16,
}

/// The two server marks offered in settings.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ServerIcon {
    Letter,
    Logo,
}

impl ServerIcon {
    fn as_str(self) -> &'static str {
        match self {
            Self::Letter => "letter",
            Self::Logo => "logo",
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateServerInput {
    name: String,
    description: String,
    port: u16,
    owner_id: i64,
    icon: ServerIcon,
}

fn validate_server(name: &str, description: &str) -> Result<(), ApiError> {
    let name_length = name.chars().count();
    if name_length == 0 || name_length > MAX_NAME_LENGTH {
        return Err(bad_request(format!(
            "Server name must be 1-{MAX_NAME_LENGTH} characters."
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(bad_request(
            "Server name cannot contain control characters.",
        ));
    }
    if description.chars().count() > MAX_DESCRIPTION_LENGTH {
        return Err(bad_request(format!(
            "Description can be at most {MAX_DESCRIPTION_LENGTH} characters."
        )));
    }
    Ok(())
}

/// Resource limits are optional: 0 leaves the runtime default in place. Any
/// other value must fall inside the range accepted by the container runtime.
/// Name a server is reachable by on the shared container network.
fn network_alias(id: i64) -> String {
    format!("server-{id}")
}

/// File in a server's data volume that lists generated credentials.
const CREDENTIALS_FILE: &str = "lodestone-credentials.txt";

/// A random 32-character password (128 bits, lowercase hex). Hex keeps it
/// safe in connection strings, shell commands and env files without quoting.
pub(crate) fn generate_password() -> String {
    format!("{:032x}", rand::random::<u128>())
}

/// Body of the credentials file written next to a new service's data.
fn credentials_file(service: &str, generated: &[String]) -> String {
    let mut content = format!(
        "# Generated by Lodestone when this {service} server was created.\n\
         # Changing these values here does not change the running service.\n\n"
    );
    for pair in generated {
        content.push_str(pair);
        content.push('\n');
    }
    content
}

/// Validate a user-supplied version or build label. It is placed in a URL
/// path segment and the container environment, so only allow characters that
/// version strings actually use and never a bare `.`/`..` segment.
fn validate_version_label(value: &str, field: &str) -> Result<(), ApiError> {
    let valid = value.len() <= 64
        && !value.starts_with('.')
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | '+'));
    if valid {
        Ok(())
    } else {
        Err(bad_request(format!(
            "Enter a valid {field} (up to 64 letters, digits, '.', '-', '_' or '+')."
        )))
    }
}

pub(crate) fn validate_limits(limits: Limits) -> Result<(), ApiError> {
    if limits.memory_mb != 0 && !(128..=16384).contains(&limits.memory_mb) {
        return Err(bad_request(
            "memoryMb must be 0 (runtime default) or between 128 and 16384 MiB.",
        ));
    }
    if limits.cpu_cores != 0 && !(1..=32).contains(&limits.cpu_cores) {
        return Err(bad_request(
            "cpuCores must be 0 (runtime default) or between 1 and 32.",
        ));
    }
    if limits.pids_limit != 0 && !(64..=4096).contains(&limits.pids_limit) {
        return Err(bad_request(
            "pidsLimit must be 0 (runtime default) or between 64 and 4096.",
        ));
    }
    Ok(())
}

/// Validate a user-supplied container image reference. It is passed as a single
/// CLI argument, but a leading dash could still be read as a runtime option.
pub(crate) fn validate_image(image: &str) -> Result<(), ApiError> {
    let image = image.trim();
    if image.is_empty() {
        return Err(bad_request("Enter a container image."));
    }
    if image.chars().count() > 256 {
        return Err(bad_request("The image name is too long."));
    }
    if image.starts_with('-')
        || image
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(bad_request("Enter a valid container image name."));
    }
    let registry_blocked = std::env::var("ALLOWED_IMAGE_PREFIXES")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .is_some_and(|allowlist| {
            !allowlist
                .split(',')
                .map(str::trim)
                .any(|prefix| image.starts_with(prefix))
        });
    if registry_blocked {
        return Err(bad_request("That image registry is not allowed."));
    }
    Ok(())
}

/// Normalize a console command (optional leading `/` removed) and reject input
/// that `rcon-cli` or the server could misinterpret.
fn normalize_command(input: &str) -> Result<String, &'static str> {
    let trimmed = input.trim();
    let command = trimmed.strip_prefix('/').unwrap_or(trimmed).trim();

    if command.is_empty() {
        return Err("Enter a command.");
    }
    if command.chars().count() > MAX_COMMAND_LENGTH {
        return Err("Commands can be at most 256 characters.");
    }
    if command.chars().any(char::is_control) {
        return Err("Commands cannot contain control characters.");
    }
    if command.starts_with('-') {
        return Err("Commands cannot start with '-'.");
    }
    Ok(command.to_string())
}

pub(crate) fn host_port_is_free(port: u16) -> bool {
    TcpListener::bind(("0.0.0.0", port)).is_ok()
}

/// Lowest port at or above the configured base that no Lodestone server uses and
/// nothing else on the host is currently listening on.
async fn next_free_port(state: &AppState) -> Result<u16, ApiError> {
    let used: HashSet<i64> = sqlx::query_as::<_, (i64, i64)>("SELECT port, sftp_port FROM servers")
        .fetch_all(&state.db)
        .await
        .map_err(|_| internal("Could not allocate a port."))?
        .into_iter()
        .flat_map(|(port, sftp)| [port, sftp])
        .collect();

    (state.runtime.port_base..=u16::MAX)
        .find(|port| !used.contains(&i64::from(*port)) && host_port_is_free(*port))
        .ok_or_else(|| internal("No free port is available for a new server."))
}

/// Check a port the user picked: in range, not taken by another Lodestone server
/// and not in use by anything else on the host.
async fn check_requested_port(state: &AppState, port: u16) -> Result<(), ApiError> {
    if port < MIN_PORT {
        return Err(bad_request(format!(
            "Choose a port between {MIN_PORT} and 65535."
        )));
    }
    let taken =
        sqlx::query_scalar::<_, i64>("SELECT id FROM servers WHERE port = $1 OR sftp_port = $1")
            .bind(i64::from(port))
            .fetch_optional(&state.db)
            .await
            .map_err(|_| internal("Could not check the port."))?
            .is_some();
    if taken {
        return Err(conflict(format!(
            "Port {port} is already used by another server."
        )));
    }
    if !host_port_is_free(port) {
        return Err(conflict(format!(
            "Port {port} is already in use on this machine."
        )));
    }
    Ok(())
}

/// The port a new server gets when none is chosen.
pub async fn suggest_port(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<PortSuggestion>, ApiError> {
    current_user(&state.db, &jar).await?;
    let port = next_free_port(&state).await?;
    Ok(Json(PortSuggestion { port }))
}

async fn fetch_server(state: &AppState, id: i64) -> Result<Option<ServerRow>, ApiError> {
    sqlx::query_as::<_, ServerRow>(select_server!("WHERE s.id = $1"))
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| internal("Could not look up the server."))
}

/// Resolve a server the user may access, with their permissions on it. Owners
/// and creators have full access; sub-users get the grants stored in the
/// database. Servers the user cannot access are reported as missing, not
/// forbidden, so their existence is not leaked.
pub(crate) async fn server_access(
    state: &AppState,
    id: i64,
    user: &User,
) -> Result<ServerAccess, ApiError> {
    let Some(row) = fetch_server(state, id).await? else {
        return Err(not_found("Server not found."));
    };

    if row.owner_id == user.id || row.created_by == user.id {
        return Ok(ServerAccess {
            row,
            permissions: None,
        });
    }

    let stored: Option<String> = sqlx::query_scalar(
        "SELECT permissions FROM server_subusers WHERE server_id = $1 AND user_id = $2",
    )
    .bind(id)
    .bind(user.id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| internal("Could not check server access."))?;

    stored
        .map(|value| ServerAccess {
            row,
            permissions: Some(permissions::decode(&value)),
        })
        .ok_or_else(|| not_found("Server not found."))
}

async fn find_server(state: &AppState, id: i64, user: &User) -> Result<ServerRow, ApiError> {
    server_access(state, id, user)
        .await
        .map(|access| access.row)
}

fn container_for(access: &ServerAccess) -> Result<String, ApiError> {
    match access.row.status.as_str() {
        "ready" => Ok(access.row.container_name.clone()),
        "failed" => Err(conflict("This server could not be created.")),
        _ => Err(conflict("The server is still being created.")),
    }
}

/// Container and role of a server the user may access, once it has been created.
#[derive(Debug, Deserialize)]
pub struct ExposureInput {
    exposure: Exposure,
}

/// `PUT /v0/servers/{id}/exposure` — make a server public or private. The
/// container is re-created with the new port binding (and joins the shared
/// network if it was not on it yet); data, settings and its running state
/// are kept. Only the owner (or creator) may change it.
pub async fn update_exposure(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(input): Json<ExposureInput>,
) -> Result<Json<ServerResponse>, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    let access = server_access(&state, id, &user).await?;
    if !access.can_manage() {
        return Err(forbidden("Only the owner can change network access."));
    }
    if ServerKind::parse(&access.row.kind) == ServerKind::Blank {
        return Err(bad_request("Blank projects do not publish a port."));
    }
    let container = container_for(&access)?;
    let row = &access.row;
    let alias = if row.network_alias.is_empty() {
        network_alias(id)
    } else {
        row.network_alias.clone()
    };
    let unchanged =
        Exposure::parse(&row.exposure) == input.exposure && !row.network_alias.is_empty();

    if !unchanged {
        let port = u16::try_from(row.port).map_err(|_| internal("Invalid server port."))?;
        let limits = Limits {
            memory_mb: row.memory_mb as u32,
            cpu_cores: row.cpu_cores as u32,
            pids_limit: row.pids_limit as u32,
        };
        match state
            .runtime
            .change_exposure(&container, id, port, limits, input.exposure, Some(&alias))
            .await
        {
            Ok(()) => {}
            Err(PowerError::Busy) => {
                return Err(conflict(
                    "The server is starting or stopping. Try again in a moment.",
                ));
            }
            Err(PowerError::Failed(error)) => {
                eprintln!("Changing the exposure of {container} failed: {error}");
                return Err(internal(format!(
                    "Could not re-create the container: {error}"
                )));
            }
        }
        sqlx::query("UPDATE servers SET exposure = $1, network_alias = $2 WHERE id = $3")
            .bind(input.exposure.as_str())
            .bind(&alias)
            .bind(id)
            .execute(&state.db)
            .await
            .map_err(|_| internal("The container was updated, but saving failed."))?;
        crate::activity::record(
            &state.db,
            id,
            user.id,
            "exposure_changed",
            Some(input.exposure.as_str()),
        )
        .await;
    }

    let row = find_server(&state, id, &user).await?;
    let container_state = state.runtime.state(&container).await;
    let mut server: Server = row.into();
    server.resolve_service().await;
    Ok(Json(ServerResponse {
        server,
        container_state,
        permissions: access.permissions,
    }))
}

/// Connection details of a database server, for the Database tab.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionResponse {
    scheme: ConnectionScheme,
    user: String,
    password: String,
    database: String,
    /// Host port the database is published on.
    port: i64,
    exposure: Exposure,
    /// Name on the shared network; empty for servers created before it.
    network_alias: String,
    /// Shared network other servers must be on to use `network_alias`.
    network: &'static str,
    /// Port to use together with `network_alias`.
    container_port: u16,
}

/// `GET /v0/servers/{id}/connection` — credentials of a database server.
/// Anyone who may read the server's files can already read them from
/// `lodestone-credentials.txt`, so the same permission applies.
pub async fn connection(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> Result<Json<ConnectionResponse>, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    let access = server_access(&state, id, &user).await?;
    require_permission(&access, Permission::FileRead)?;
    let row = access.row;
    let Some(stored) = row.stored_connection() else {
        return Err(not_found("This server has no connection details."));
    };
    Ok(Json(ConnectionResponse {
        container_port: if stored.container_port == 0 {
            default_container_port(stored.scheme)
        } else {
            stored.container_port
        },
        scheme: stored.scheme,
        user: stored.user,
        password: stored.password,
        database: stored.database,
        port: row.port,
        exposure: Exposure::parse(&row.exposure),
        network_alias: row.network_alias,
        network: crate::containers::SHARED_NETWORK,
    }))
}

/// Port a database listens on inside its container (the bundled templates
/// use each engine's standard port).
fn default_container_port(scheme: ConnectionScheme) -> u16 {
    match scheme {
        ConnectionScheme::Postgresql => 5432,
        ConnectionScheme::Mysql => 3306,
        ConnectionScheme::Mongodb => 27017,
        ConnectionScheme::Redis => 6379,
    }
}

pub(crate) async fn ready_container_access(
    state: &AppState,
    id: i64,
    user: &User,
) -> Result<(String, ServerAccess), ApiError> {
    let access = server_access(state, id, user).await?;
    let container = container_for(&access)?;
    Ok((container, access))
}

pub async fn list_servers(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<ServersResponse>, ApiError> {
    let user = current_user(&state.db, &jar).await?;

    let rows: Vec<ServerRow> = if user.can(roles::Permission::ServersViewAll) {
        // Roles with this permission see every service on the panel.
        sqlx::query_as::<_, ServerRow>(select_server!("ORDER BY s.id DESC"))
            .fetch_all(&state.db)
            .await
            .map_err(|_| internal("Could not list servers."))?
    } else {
        sqlx::query_as::<_, ServerRow>(select_server!(
            "WHERE s.owner_id = $1 OR s.created_by = $2
                OR EXISTS (SELECT 1 FROM server_subusers su
                            WHERE su.server_id = s.id AND su.user_id = $3)
               ORDER BY s.id DESC"
        ))
        .bind(user.id)
        .bind(user.id)
        .bind(user.id)
        .fetch_all(&state.db)
        .await
        .map_err(|_| internal("Could not list servers."))?
    };

    let mut states = if rows.iter().any(|row| row.status == "ready") {
        state.runtime.states().await
    } else {
        Default::default()
    };
    let servers = rows
        .into_iter()
        .map(|row| ServerListItem {
            container_state: (row.status == "ready")
                .then(|| states.remove(&row.container_name))
                .flatten(),
            server: row.into(),
        })
        .collect();

    Ok(Json(ServersResponse { servers }))
}

pub async fn get_server(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> Result<Json<ServerResponse>, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    let access = server_access(&state, id, &user).await?;
    let row = access.row;

    let container_state = if row.status == "ready" {
        state.runtime.state(&row.container_name).await
    } else {
        None
    };

    let mut server = Server::from(row);
    server.resolve_service().await;

    Ok(Json(ServerResponse {
        server,
        container_state,
        permissions: access.permissions,
    }))
}

/// Update the editable details of a server. Owner/creator only.
pub async fn update_server(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(input): Json<UpdateServerInput>,
) -> Result<Json<ServerResponse>, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    let access = server_access(&state, id, &user).await?;
    if !access.can_manage() {
        return Err(forbidden("Only the owner can change server settings."));
    }
    // A creator who is no longer the owner must not be able to reassign the
    // service to themselves.
    if input.owner_id != access.row.owner_id && access.row.owner_id != user.id {
        return Err(forbidden("Only the owner can transfer this service."));
    }

    let name = input.name.trim().to_string();
    let description = input.description.trim().to_string();
    validate_server(&name, &description)?;

    let owner_exists = sqlx::query_scalar::<_, i64>("SELECT id FROM users WHERE id = $1")
        .bind(input.owner_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| internal("Could not look up the owner."))?
        .is_some();
    if !owner_exists {
        return Err(bad_request("The selected owner does not exist."));
    }
    if i64::from(input.port) != access.row.port {
        // The current server still publishes its own port, so only an actually
        // changed port needs a uniqueness and availability check.
        check_requested_port(&state, input.port).await?;
    }

    sqlx::query(
        "UPDATE servers
            SET name = $1, description = $2, port = $3, owner_id = $4, icon = $5
          WHERE id = $6",
    )
    .bind(&name)
    .bind(&description)
    .bind(i64::from(input.port))
    .bind(input.owner_id)
    .bind(input.icon.as_str())
    .bind(id)
    .execute(&state.db)
    .await
    .map_err(|error| match error {
        // Another server took the port between the check and the update.
        sqlx::Error::Database(error) if error.is_unique_violation() => conflict(format!(
            "Port {} is already used by another server.",
            input.port
        )),
        _ => internal("Could not save the server settings."),
    })?;

    // The new owner has full access anyway; a leftover sub-user grant would
    // list them twice and come back into force if ownership moves on again.
    if input.owner_id != access.row.owner_id {
        let _ = sqlx::query("DELETE FROM server_subusers WHERE server_id = $1 AND user_id = $2")
            .bind(id)
            .bind(input.owner_id)
            .execute(&state.db)
            .await;
    }

    crate::activity::record(&state.db, id, user.id, "server_updated", Some(&name)).await;

    let row = fetch_server(&state, id)
        .await?
        .ok_or_else(|| not_found("Server not found."))?;
    let container_state = if row.status == "ready" {
        state.runtime.state(&row.container_name).await
    } else {
        None
    };

    Ok(Json(ServerResponse {
        server: row.into(),
        container_state,
        permissions: None,
    }))
}

/// Delete a service and its data. Only the owner (or creator) may do this.
async fn remove_server(state: &AppState, id: i64, jar: &CookieJar) -> Result<(), ApiError> {
    let user = current_user(&state.db, jar).await?;
    let access = server_access(state, id, &user).await?;
    if !access.can_manage() {
        return Err(forbidden("Only the owner can delete this service."));
    }

    if let Err(error) = state
        .runtime
        .remove_service(&access.row.container_name)
        .await
    {
        eprintln!("Failed to remove container for server {id}: {error}");
    }

    // Activity and sub-user rows cascade with the server row.
    sqlx::query("DELETE FROM servers WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|_| internal("Could not delete the service."))?;

    Ok(())
}

pub async fn delete_server(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    remove_server(&state, id, &jar).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Native form variant used by the Settings danger zone. The 303 sends the
/// browser back to the dashboard after the service is gone.
pub async fn delete_server_form(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> Result<Response, ApiError> {
    remove_server(&state, id, &jar).await?;
    Ok((StatusCode::SEE_OTHER, [("Location", "/dashboard")]).into_response())
}

#[derive(Debug, Deserialize)]
pub struct PowerInput {
    action: PowerAction,
}

/// Live state and resource usage of one server, for the admin overview.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerUsage {
    id: i64,
    /// Live container state (`running`, `exited`, …) when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    container_state: Option<String>,
    /// CPU and memory; only for running containers.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    stats: Option<crate::containers::ContainerStats>,
}

#[derive(Serialize)]
pub struct UsageResponse {
    servers: Vec<ServerUsage>,
}

/// `GET /v0/admin/servers/usage` — live state, CPU and memory of every
/// server, from one `stats` call to the container runtime.
pub async fn usage(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<UsageResponse>, ApiError> {
    crate::auth::require_permission(
        &state.db,
        &jar,
        roles::Permission::ServersViewAll,
        "You are not allowed to see all servers.",
    )
    .await?;
    let rows: Vec<(i64, String)> = sqlx::query_as("SELECT id, container_name FROM servers")
        .fetch_all(&state.db)
        .await
        .map_err(|_| internal("Could not list the servers."))?;
    let states = state.runtime.states().await;
    let running: Vec<String> = rows
        .iter()
        .filter(|(_, container)| states.get(container).is_some_and(|s| s == "running"))
        .map(|(_, container)| container.clone())
        .collect();
    let mut stats = state.runtime.stats(&running).await;
    let servers = rows
        .into_iter()
        .map(|(id, container)| ServerUsage {
            id,
            stats: stats.remove(&container),
            container_state: states.get(&container).cloned(),
        })
        .collect();
    Ok(Json(UsageResponse { servers }))
}

/// Most servers one bulk action may touch.
const MAX_BULK_SERVERS: usize = 100;

#[derive(Debug, Deserialize)]
pub struct BulkPowerInput {
    ids: Vec<i64>,
    action: PowerAction,
}

#[derive(Serialize)]
pub struct BulkPowerResult {
    id: i64,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Serialize)]
pub struct BulkPowerResponse {
    results: Vec<BulkPowerResult>,
}

/// `POST /v0/admin/servers/power` — start, stop or restart several servers
/// at once. They run in parallel; each result reports its own outcome, and
/// every successful action is recorded in that server's activity log.
pub async fn bulk_power(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(input): Json<BulkPowerInput>,
) -> Result<Json<BulkPowerResponse>, ApiError> {
    let admin = crate::auth::require_permission(
        &state.db,
        &jar,
        roles::Permission::ServersPowerAll,
        "You are not allowed to control all servers.",
    )
    .await?;
    let mut ids = input.ids;
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() || ids.len() > MAX_BULK_SERVERS {
        return Err(bad_request(format!(
            "Choose between 1 and {MAX_BULK_SERVERS} servers."
        )));
    }

    let action = input.action;
    let tasks: Vec<_> = ids
        .into_iter()
        .map(|id| {
            let state = state.clone();
            let actor = admin.id;
            tokio::spawn(async move {
                let error = match fetch_server(&state, id).await {
                    Ok(Some(row)) if row.status == "ready" => {
                        match state.runtime.power(&row.container_name, action).await {
                            Ok(()) => {
                                let key = match action {
                                    PowerAction::Start => "power_start",
                                    PowerAction::Stop => "power_stop",
                                    PowerAction::Restart => "power_restart",
                                };
                                crate::activity::record(&state.db, id, actor, key, None).await;
                                None
                            }
                            Err(PowerError::Busy) => {
                                Some("Already starting or stopping.".to_string())
                            }
                            Err(PowerError::Failed(error)) => {
                                eprintln!("Bulk {action:?} on server {id} failed: {error}");
                                Some("The container runtime reported an error.".to_string())
                            }
                        }
                    }
                    Ok(Some(_)) => Some("The server is not ready.".to_string()),
                    Ok(None) => Some("Server not found.".to_string()),
                    Err(_) => Some("Could not look up the server.".to_string()),
                };
                BulkPowerResult {
                    id,
                    ok: error.is_none(),
                    error,
                }
            })
        })
        .collect();

    let mut results = Vec::with_capacity(tasks.len());
    for task in tasks {
        results.push(
            task.await
                .map_err(|_| internal("A power action panicked."))?,
        );
    }
    Ok(Json(BulkPowerResponse { results }))
}

/// Start, stop or restart a server. Waits until the runtime is done (stopping
/// lets the server save first) and returns the server with its new state.
pub async fn power(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(input): Json<PowerInput>,
) -> Result<Json<ServerResponse>, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    let (container, access) = ready_container_access(&state, id, &user).await?;
    let permission = match input.action {
        PowerAction::Start => Permission::PowerStart,
        PowerAction::Stop => Permission::PowerStop,
        PowerAction::Restart => Permission::PowerRestart,
    };
    require_permission(&access, permission)?;

    match state.runtime.power(&container, input.action).await {
        Ok(()) => {}
        Err(PowerError::Busy) => {
            return Err(conflict(
                "The server is already starting or stopping. Try again in a moment.",
            ));
        }
        Err(PowerError::Failed(error)) => {
            eprintln!(
                "Power action {:?} on {container} failed: {error}",
                input.action
            );
            return Err(internal(match input.action {
                PowerAction::Start => "The server could not be started.",
                PowerAction::Stop => "The server could not be stopped.",
                PowerAction::Restart => "The server could not be restarted.",
            }));
        }
    }

    let action = match input.action {
        PowerAction::Start => "power_start",
        PowerAction::Stop => "power_stop",
        PowerAction::Restart => "power_restart",
    };
    crate::activity::record(&state.db, id, user.id, action, None).await;

    let container_state = state.runtime.state(&container).await;
    Ok(Json(ServerResponse {
        server: access.row.into(),
        container_state,
        permissions: access.permissions,
    }))
}

pub async fn create_server(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(input): Json<CreateServerInput>,
) -> Result<(StatusCode, Json<ServerResponse>), ApiError> {
    let user = current_user(&state.db, &jar).await?;
    if !user.can(roles::Permission::ServersCreate) {
        return Err(forbidden("You are not allowed to create services."));
    }

    let name = input.name.trim().to_string();
    let description = input.description.trim().to_string();
    validate_server(&name, &description)?;

    // A service template is authoritative for what runs in the container.
    let template = match input.service.as_deref().map(str::trim) {
        Some(key) if !key.is_empty() => Some(crate::services::find_definition(key).await?),
        _ => None,
    };
    let collection = match (&template, input.collection) {
        (Some(service), Some(collection)) => {
            crate::collections::member_collection_name(&state.db, collection, &service.key).await?
        }
        (None, Some(_)) => return Err(bad_request("Choose a service from the collection.")),
        _ => String::new(),
    };
    let defaults = template
        .as_ref()
        .map(|service| service.resources.limits())
        .unwrap_or_default();
    let kind = template.as_ref().map_or(input.kind, |service| service.kind);
    // A service's software key is free-form (e.g. "velocity"). The image's
    // built-in TYPE still needs a known enum, so unknown names fall back to
    // vanilla for legacy services; JAR services use CUSTOM_SERVER instead.
    let software_name = template
        .as_ref()
        .and_then(|service| service.software.clone())
        .or_else(|| {
            (input.software != Software::Vanilla).then(|| input.software.as_str().to_string())
        });
    let software = software_name
        .as_deref()
        .and_then(Software::parse)
        .unwrap_or(input.software);
    let image = template
        .as_ref()
        .map_or(input.image.trim(), |service| service.image.as_str())
        .to_string();
    let jar_api = template
        .as_ref()
        .map(|service| service.jar_api.clone())
        .filter(|api| !api.is_empty());
    let version = input
        .version
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let build = input
        .build
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    // Both end up in the JAR download URL path and the container environment.
    if let Some(version) = version {
        validate_version_label(version, "version")?;
    }
    if let Some(build) = build {
        validate_version_label(build, "build")?;
    }
    if jar_api.is_some() && version.is_none() {
        return Err(bad_request(
            "Choose a Minecraft version for this service template.",
        ));
    }
    // Templates such as databases ask for a password with `{{password}}`; it
    // is generated once per server and written to a credentials file.
    let mut credentials = None;
    let mut connection = String::new();
    // Databases are private unless asked otherwise.
    let exposure = input.exposure.unwrap_or_else(|| {
        if kind == ServerKind::Database {
            return Exposure::Private;
        }
        template
            .as_ref()
            .map_or(Exposure::Public, |service| service.exposure)
    });
    let settings = template
        .as_ref()
        .map(|service| {
            let env = if service.uses_password() {
                let password = generate_password();
                let (env, generated) = service.env_pairs_with_password(&password);
                credentials = Some(credentials_file(&service.name, &generated));
                if let Some(template) = &service.connection {
                    connection = serde_json::to_string(&StoredConnection {
                        scheme: template.scheme,
                        user: template.user.clone(),
                        password: password.clone(),
                        database: template.database.clone(),
                        container_port: service.container_port,
                    })
                    .unwrap_or_default();
                }
                env
            } else {
                service.env_pairs()
            };
            TemplateSettings {
                env,
                command: Some(service.startup_command.clone())
                    .filter(|command| !command.is_empty()),
                jar_api: jar_api.clone(),
                software_name: service.software.clone(),
                container_port: Some(service.container_port),
                exposure,
                network_alias: None,
            }
        })
        .unwrap_or_else(|| TemplateSettings {
            exposure,
            ..TemplateSettings::default()
        });
    let mut settings = settings;
    let mut image = image;
    let mut defaults = defaults;
    let mut software_key = software.as_str().to_string();
    let mut stored_version = version.map(str::to_string);

    // Database servers come from a built-in engine instead of a template.
    if kind == ServerKind::Database {
        if template.is_some() {
            return Err(bad_request(
                "Database servers are not created from service templates.",
            ));
        }
        let engine = input
            .engine
            .as_deref()
            .map(str::trim)
            .and_then(crate::databases::Engine::find)
            .ok_or_else(|| bad_request("Choose a database engine."))?;
        let chosen = engine.version(version).ok_or_else(|| {
            bad_request(format!(
                "{} {} is not available. Choose one of: {}.",
                engine.name,
                version.unwrap_or_default(),
                engine.versions.join(", ")
            ))
        })?;
        let password = generate_password();
        image = engine.image(chosen);
        settings = TemplateSettings {
            env: engine.env(&password),
            command: engine.command(),
            jar_api: None,
            software_name: None,
            container_port: Some(engine.container_port),
            exposure,
            network_alias: None,
        };
        credentials = Some(credentials_file(
            &format!("{} {chosen}", engine.name),
            &engine.generated_env(&password),
        ));
        connection = serde_json::to_string(&StoredConnection {
            scheme: engine.scheme,
            user: engine.user.to_string(),
            password,
            database: engine.database.to_string(),
            container_port: engine.container_port,
        })
        .unwrap_or_default();
        defaults = engine.default_limits();
        software_key = engine.key.to_string();
        stored_version = Some(chosen.to_string());
    }

    let limits = Limits {
        memory_mb: input.memory_mb.unwrap_or(defaults.memory_mb),
        cpu_cores: input.cpu_cores.unwrap_or(defaults.cpu_cores),
        pids_limit: input.pids_limit.unwrap_or(defaults.pids_limit),
    };
    validate_limits(limits)?;

    if kind == ServerKind::Minecraft && !input.accept_eula {
        return Err(bad_request(
            "You must accept the Minecraft EULA to create a server.",
        ));
    }
    if kind == ServerKind::Docker {
        validate_image(&image)?;
    }

    // Services are always created for the caller. Assigning one to somebody
    // else would let any signup fill another account with containers.
    if input.owner_id.is_some_and(|owner| owner != user.id) {
        return Err(forbidden("You can only create services you own."));
    }
    let owner_id = input.owner_id.unwrap_or(user.id);
    let owner_exists = sqlx::query_scalar::<_, i64>("SELECT id FROM users WHERE id = $1")
        .bind(owner_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| internal("Could not look up the owner."))?
        .is_some();
    if !owner_exists {
        return Err(bad_request("The selected owner does not exist."));
    }

    if let Some(port) = input.port {
        check_requested_port(&state, port).await?;
    }

    // Two concurrent creations can pick the same port; the UNIQUE constraint
    // catches that and we simply try the next one (or report a chosen port).
    let mut created = None;
    for _ in 0..5 {
        let port = match input.port {
            Some(port) => port,
            None => next_free_port(&state).await?,
        };
        // Servers created before the rename keep their `granite-mc-…` names.
        let container = format!("lodestone-{:016x}", rand::random::<u64>());

        match sqlx::query_scalar::<_, i64>(
            "INSERT INTO servers
                 (name, description, owner_id, created_by, container_name, port, software,
                  kind, image, installing, memory_mb, cpu_cores, pids_limit,
                  service_key, service_name, service_collection, version, build,
                  exposure, network_alias, connection)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18,
                     $19, $20, $21)
             RETURNING id",
        )
        .bind(&name)
        .bind(&description)
        .bind(owner_id)
        .bind(user.id)
        .bind(&container)
        .bind(i64::from(port))
        .bind(&software_key)
        .bind(kind.as_str())
        .bind(&image)
        .bind(i64::from(kind == ServerKind::Minecraft))
        .bind(i64::from(limits.memory_mb))
        .bind(i64::from(limits.cpu_cores))
        .bind(i64::from(limits.pids_limit))
        .bind(template.as_ref().map_or("", |service| service.key.as_str()))
        .bind(
            template
                .as_ref()
                .map_or("", |service| service.name.as_str()),
        )
        .bind(&collection)
        .bind(stored_version.as_deref().unwrap_or(""))
        .bind(build.unwrap_or(""))
        .bind(exposure.as_str())
        // Filled in below once the id is known.
        .bind("")
        .bind(&connection)
        .fetch_one(&state.db)
        .await
        {
            Ok(id) => {
                created = Some((id, container, port));
                break;
            }
            Err(sqlx::Error::Database(error)) if error.is_unique_violation() => {
                if input.port.is_some() {
                    return Err(conflict(format!(
                        "Port {port} is already used by another server."
                    )));
                }
            }
            Err(_) => return Err(internal("Could not create the server.")),
        }
    }

    let Some((id, container, port)) = created else {
        return Err(internal("Could not allocate a port for the server."));
    };

    // Every new server with a workload joins the shared network as
    // `server-<id>`, so e.g. an app server can reach its database by name.
    if kind != ServerKind::Blank {
        let alias = network_alias(id);
        sqlx::query("UPDATE servers SET network_alias = $1 WHERE id = $2")
            .bind(&alias)
            .bind(id)
            .execute(&state.db)
            .await
            .map_err(|_| internal("Could not create the server."))?;
        settings.network_alias = Some(alias);
    }

    let detail = match (&template, kind) {
        (Some(service), _) => format!("{name} (from service {})", service.key),
        (None, ServerKind::Database) => format!(
            "{name} ({} {})",
            software_key,
            stored_version.as_deref().unwrap_or_default()
        ),
        (None, _) => name.clone(),
    };
    crate::activity::record(&state.db, id, user.id, "server_created", Some(&detail)).await;

    // Pulling the image can take minutes, so the container is created in the
    // background; the console reports progress via the server status.
    tokio::spawn(provision(
        state.clone(),
        Provision {
            id,
            container,
            port,
            motd: name,
            software,
            kind,
            image,
            limits,
            settings,
            credentials,
            version: version.map(str::to_string),
            build: build.map(str::to_string),
        },
    ));

    let row = find_server(&state, id, &user).await?;
    Ok((
        StatusCode::CREATED,
        Json(ServerResponse {
            server: row.into(),
            container_state: None,
            permissions: None,
        }),
    ))
}

struct Provision {
    id: i64,
    container: String,
    port: u16,
    motd: String,
    software: Software,
    kind: ServerKind,
    image: String,
    limits: Limits,
    settings: TemplateSettings,
    /// Content of `lodestone-credentials.txt`, when the template generated a
    /// password.
    credentials: Option<String>,
    version: Option<String>,
    build: Option<String>,
}

async fn provision(state: AppState, job: Provision) {
    let Provision {
        id,
        container,
        port,
        motd,
        software,
        kind,
        image,
        limits,
        settings,
        credentials,
        version,
        build,
    } = job;
    let result = match kind {
        ServerKind::Minecraft => {
            state
                .runtime
                .create_minecraft(
                    &container,
                    port,
                    &motd,
                    software,
                    id,
                    limits,
                    &settings,
                    version.as_deref(),
                    build.as_deref(),
                )
                .await
        }
        ServerKind::Docker | ServerKind::Database => {
            // The volume is prepared and the credentials are written before
            // the service starts: some images (Redis, Valkey) take ownership
            // of /data on their first start.
            let prepared = state.runtime.prepare_volume(&container).await;
            let seeded = match (prepared, credentials) {
                (Ok(()), Some(content)) => {
                    state
                        .runtime
                        .seed_file(&container, CREDENTIALS_FILE, &content)
                        .await
                }
                (result, _) => result,
            };
            match seeded {
                Ok(()) => {
                    state
                        .runtime
                        .create_image(&container, port, &image, id, limits, &settings)
                        .await
                }
                Err(error) => Err(error),
            }
        }
        ServerKind::Blank => {
            let created = state.runtime.create_blank(&container, id, limits).await;
            match created {
                Ok(()) => {
                    state
                        .runtime
                        .seed_file(&container, "compose.yaml", "services: {}\n")
                        .await
                }
                Err(error) => Err(error),
            }
        }
    };

    let (status, error, installing) = match result {
        Ok(()) => ("ready", None, kind == ServerKind::Minecraft),
        Err(error) => {
            eprintln!("Failed to create container {container}: {error}");
            ("failed", Some(error), false)
        }
    };

    if let Err(error) =
        sqlx::query("UPDATE servers SET status = $1, error = $2, installing = $3 WHERE id = $4")
            .bind(status)
            .bind(error)
            .bind(i64::from(installing))
            .bind(id)
            .execute(&state.db)
            .await
    {
        eprintln!("Failed to store status of server {id}: {error}");
    }

    if installing {
        tokio::spawn(watch_install(state, id, container));
    }
}

/// Poll the log of a freshly created Minecraft container until the game prints
/// its "Done (...)" startup line. Until then the container is already running,
/// but the server is still installing its jar and world.
async fn watch_install(state: AppState, id: i64, container: String) {
    const POLL: Duration = Duration::from_secs(3);
    const MAX_WAIT: Duration = Duration::from_secs(15 * 60);
    let started = Instant::now();

    loop {
        tokio::time::sleep(POLL).await;

        let done = state.runtime.logs(&container).await.is_some_and(|output| {
            output.lines().any(|line| {
                let line = strip_formatting(line);
                line.contains("Done (") && line.contains("For help, type")
            })
        });

        // The container may have been stopped while installing; there is no
        // point in waiting for a startup line in that case.
        let running = state.runtime.state(&container).await.as_deref() == Some("running");

        if done || !running || started.elapsed() >= MAX_WAIT {
            if let Err(error) = sqlx::query("UPDATE servers SET installing = 0 WHERE id = $1")
                .bind(id)
                .execute(&state.db)
                .await
            {
                eprintln!("Failed to clear install flag of server {id}: {error}");
            }
            return;
        }
    }
}

/// Provisioning runs in background tasks, so servers still marked as in progress
/// at startup were interrupted. Keep the ones whose container exists anyway.
pub async fn recover_interrupted(state: &AppState) -> Result<(), sqlx::Error> {
    let pending: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, container_name FROM servers WHERE status = 'provisioning'")
            .fetch_all(&state.db)
            .await?;

    for (id, container) in pending {
        let (status, error) = match state.runtime.state(&container).await {
            Some(_) => ("ready", None),
            None => ("failed", Some("Interrupted by an API restart.")),
        };
        sqlx::query("UPDATE servers SET status = $1, error = $2, installing = 0 WHERE id = $3")
            .bind(status)
            .bind(error)
            .bind(id)
            .execute(&state.db)
            .await?;
    }

    // A restart may have interrupted the first-start watcher. Resume it.
    let installing: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, container_name FROM servers WHERE status = 'ready' AND installing = 1",
    )
    .fetch_all(&state.db)
    .await?;
    for (id, container) in installing {
        tokio::spawn(watch_install(state.clone(), id, container));
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Console
// ---------------------------------------------------------------------------

/// Messages sent to the browser.
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ConsoleEvent {
    Status {
        status: String,
        error: Option<String>,
    },
    Log {
        line: String,
    },
    Response {
        command: String,
        output: String,
        ok: bool,
    },
    Closed {
        reason: String,
    },
}

/// Messages received from the browser.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ConsoleRequest {
    Command { command: String },
}

/// Reject WebSocket handshakes started by other sites. Browsers always send
/// `Origin`; it must match the host the page was served from (the Next.js
/// rewrite forwards that as `X-Forwarded-Host`).
pub(crate) fn origin_allowed(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        // Non-browser clients; they still need a valid session cookie.
        return true;
    };
    let origin_host = origin
        .split_once("://")
        .map_or(origin, |(_, rest)| rest)
        .trim_end_matches('/');

    ["x-forwarded-host", "host"]
        .iter()
        .filter_map(|name| headers.get(*name).and_then(|v| v.to_str().ok()))
        .any(|host| host.eq_ignore_ascii_case(origin_host))
}

pub async fn console(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Path(id): Path<i64>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    if !origin_allowed(&headers) {
        return Err(forbidden("Cross-origin console access is not allowed."));
    }

    let user = current_user(&state.db, &jar).await?;
    let access = server_access(&state, id, &user).await?;
    let can_command = access.has(Permission::ConsoleCommand);

    Ok(ws.on_upgrade(move |socket| {
        run_console(
            state,
            jar,
            access.row.id,
            access.row.container_name,
            ServerKind::parse(&access.row.kind),
            can_command,
            socket,
        )
    }))
}

async fn send(socket: &mut WebSocket, event: ConsoleEvent) -> bool {
    match serde_json::to_string(&event) {
        Ok(text) => socket.send(Message::Text(text.into())).await.is_ok(),
        Err(_) => false,
    }
}

/// Re-check the session behind an open console. `None` when the user signed
/// out or lost access to the server; otherwise whether they may still run
/// commands.
async fn console_access(state: &AppState, jar: &CookieJar, id: i64) -> Option<bool> {
    let user = current_user(&state.db, jar).await.ok()?;
    let access = server_access(state, id, &user).await.ok()?;
    Some(access.has(Permission::ConsoleCommand))
}

async fn run_console(
    state: AppState,
    jar: CookieJar,
    id: i64,
    container: String,
    kind: ServerKind,
    can_command: bool,
    mut socket: WebSocket,
) {
    if !wait_until_ready(&state, id, can_command, &mut socket).await {
        let _ = socket.send(Message::Close(None)).await;
        return;
    }

    let mut child = match state.runtime.follow_logs(&container, LOG_TAIL_LINES) {
        Ok(child) => child,
        Err(error) => {
            send(
                &mut socket,
                ConsoleEvent::Closed {
                    reason: format!("Could not read the server log: {error}"),
                },
            )
            .await;
            return;
        }
    };

    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return;
    };
    let mut stdout = BufReader::new(stdout).lines();
    let mut stderr = BufReader::new(stderr).lines();
    let (mut stdout_open, mut stderr_open) = (true, true);

    // Command responses arrive from spawned tasks so a slow command never
    // blocks the log stream.
    let (responses_tx, mut responses) = mpsc::channel::<ConsoleEvent>(16);

    // A logout or revoked access must also end an open console, not only
    // new connections.
    let mut recheck = tokio::time::interval(CONSOLE_RECHECK_INTERVAL);
    recheck.reset();

    while stdout_open || stderr_open {
        let event = tokio::select! {
            line = stdout.next_line(), if stdout_open => match line {
                Ok(Some(line)) => Some(ConsoleEvent::Log { line: strip_formatting(&line) }),
                _ => { stdout_open = false; None }
            },
            line = stderr.next_line(), if stderr_open => match line {
                Ok(Some(line)) => Some(ConsoleEvent::Log { line: strip_formatting(&line) }),
                _ => { stderr_open = false; None }
            },
            Some(response) = responses.recv() => Some(response),
            _ = recheck.tick() => match console_access(&state, &jar, id).await {
                Some(_) => None,
                None => Some(ConsoleEvent::Closed { reason: ACCESS_ENDED.to_string() }),
            },
            message = socket.recv() => match message {
                Some(Ok(Message::Text(text))) => {
                    // Check right before running a command so revoking the
                    // permission takes effect immediately.
                    let Some(allowed) = console_access(&state, &jar, id).await else {
                        send(&mut socket, ConsoleEvent::Closed { reason: ACCESS_ENDED.to_string() }).await;
                        return;
                    };
                    handle_request(
                        &state,
                        &container,
                        &text,
                        kind,
                        allowed,
                        &responses_tx,
                    );
                    None
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(_)) => None,
            },
        };

        if let Some(event) = event {
            let closing = matches!(event, ConsoleEvent::Closed { .. });
            if !send(&mut socket, event).await || closing {
                return;
            }
        }
    }

    let reason = match state.runtime.state(&container).await.as_deref() {
        Some("running") => "The log stream ended. Reconnect to continue.",
        _ => "The server is stopped. Start it to use the console.",
    };
    send(
        &mut socket,
        ConsoleEvent::Closed {
            reason: reason.to_string(),
        },
    )
    .await;
}

/// Report the provisioning status until the container exists. Returns `false`
/// if the console should close (creation failed or the client left).
async fn wait_until_ready(
    state: &AppState,
    id: i64,
    can_command: bool,
    socket: &mut WebSocket,
) -> bool {
    let mut last_status: Option<String> = None;

    loop {
        let row: Option<(String, Option<String>)> =
            match sqlx::query_as("SELECT status, error FROM servers WHERE id = $1")
                .bind(id)
                .fetch_optional(&state.db)
                .await
            {
                Ok(row) => row,
                Err(_) => return false,
            };

        let Some((status, error)) = row else {
            send(
                socket,
                ConsoleEvent::Closed {
                    reason: "The server no longer exists.".to_string(),
                },
            )
            .await;
            return false;
        };

        if last_status.as_deref() != Some(status.as_str()) {
            let event = ConsoleEvent::Status {
                status: status.clone(),
                error,
            };
            if !send(socket, event).await {
                return false;
            }
        }

        match status.as_str() {
            "ready" => return true,
            "provisioning" => {}
            _ => return false,
        }
        last_status = Some(status);

        tokio::select! {
            () = tokio::time::sleep(STATUS_POLL_INTERVAL) => {}
            message = socket.recv() => match message {
                Some(Ok(Message::Text(_))) => {
                    let event = ConsoleEvent::Response {
                        command: String::new(),
                        output: if can_command {
                            "The server is still being created. Try again in a moment.".to_string()
                        } else {
                            "You do not have permission to run console commands.".to_string()
                        },
                        ok: false,
                    };
                    if !send(socket, event).await {
                        return false;
                    }
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => return false,
                Some(Ok(_)) => {}
            },
        }
    }
}

fn handle_request(
    state: &AppState,
    container: &str,
    text: &str,
    kind: ServerKind,
    can_command: bool,
    responses: &mpsc::Sender<ConsoleEvent>,
) {
    let responses = responses.clone();

    if kind != ServerKind::Minecraft {
        let _ = responses.try_send(ConsoleEvent::Response {
            command: String::new(),
            output: "Console commands are only available for Minecraft servers.".to_string(),
            ok: false,
        });
        return;
    }

    if !can_command {
        let _ = responses.try_send(ConsoleEvent::Response {
            command: String::new(),
            output: "You do not have permission to run console commands.".to_string(),
            ok: false,
        });
        return;
    }

    let command = match serde_json::from_str::<ConsoleRequest>(text) {
        Ok(ConsoleRequest::Command { command }) => command,
        Err(_) => {
            let _ = responses.try_send(ConsoleEvent::Response {
                command: String::new(),
                output: "Malformed console message.".to_string(),
                ok: false,
            });
            return;
        }
    };

    let command = match normalize_command(&command) {
        Ok(command) => command,
        Err(message) => {
            let _ = responses.try_send(ConsoleEvent::Response {
                command,
                output: message.to_string(),
                ok: false,
            });
            return;
        }
    };

    let runtime = state.runtime.clone();
    let container = container.to_string();
    tokio::spawn(async move {
        let event = match runtime.rcon(&container, &command).await {
            Ok(output) => ConsoleEvent::Response {
                command,
                output: strip_formatting(&output),
                ok: true,
            },
            Err(error) => ConsoleEvent::Response {
                command,
                output: strip_formatting(&error),
                ok: false,
            },
        };
        let _ = responses.send(event).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn validates_version_labels() {
        for ok in [
            "1.21.4",
            "1.20.1-pre2",
            "3.4.0-SNAPSHOT",
            "1.7.10_pre4",
            "0.15+build.1",
        ] {
            assert!(validate_version_label(ok, "version").is_ok(), "{ok}");
        }
        for bad in [
            "..",
            "../paper",
            "1.21/../x",
            "1.21?x=1",
            ".hidden",
            "1 21",
            &"9".repeat(65),
        ] {
            assert!(validate_version_label(bad, "version").is_err(), "{bad}");
        }
    }

    #[test]
    fn normalizes_commands() {
        assert_eq!(normalize_command("  /list "), Ok("list".to_string()));
        assert_eq!(normalize_command("say hello"), Ok("say hello".to_string()));
        assert!(normalize_command("   ").is_err());
        assert!(normalize_command("/").is_err());
        assert!(normalize_command("say a\nstop").is_err());
        assert!(normalize_command("--help").is_err());
        assert!(normalize_command(&"a".repeat(MAX_COMMAND_LENGTH + 1)).is_err());
    }

    #[test]
    fn validates_servers() {
        assert!(validate_server("Survival", "").is_ok());
        assert!(validate_server("", "").is_err());
        assert!(validate_server(&"a".repeat(MAX_NAME_LENGTH + 1), "").is_err());
        assert!(validate_server("Bad\u{0}name", "").is_err());
        assert!(validate_server("ok", &"a".repeat(MAX_DESCRIPTION_LENGTH + 1)).is_err());
    }

    #[test]
    fn validates_resource_limits() {
        let limits = |memory_mb, cpu_cores, pids_limit| Limits {
            memory_mb,
            cpu_cores,
            pids_limit,
        };
        assert!(validate_limits(limits(0, 0, 0)).is_ok());
        assert!(validate_limits(limits(128, 1, 64)).is_ok());
        assert!(validate_limits(limits(16384, 32, 4096)).is_ok());
        assert!(validate_limits(limits(127, 0, 0)).is_err());
        assert!(validate_limits(limits(16385, 0, 0)).is_err());
        assert!(validate_limits(limits(0, 33, 0)).is_err());
        assert!(validate_limits(limits(0, 0, 63)).is_err());
        assert!(validate_limits(limits(0, 0, 4097)).is_err());
    }

    #[test]
    fn parses_camel_case_limits() {
        let input: CreateServerInput = serde_json::from_str(
            r#"{"name":"x","accept_eula":true,"memoryMb":512,"cpuCores":2,"pidsLimit":128}"#,
        )
        .unwrap();
        assert_eq!(input.memory_mb, Some(512));
        assert_eq!(input.cpu_cores, Some(2));
        assert_eq!(input.pids_limit, Some(128));

        let omitted: CreateServerInput = serde_json::from_str(r#"{"name":"x"}"#).unwrap();
        assert_eq!(omitted.memory_mb, None);
        assert_eq!(omitted.cpu_cores, None);
        assert_eq!(omitted.pids_limit, None);
    }

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(*name, HeaderValue::from_static(value));
        }
        map
    }

    #[test]
    fn checks_websocket_origin() {
        assert!(origin_allowed(&headers(&[("host", "localhost:3001")])));
        assert!(origin_allowed(&headers(&[
            ("origin", "http://localhost:3000"),
            ("host", "localhost:3001"),
            ("x-forwarded-host", "localhost:3000"),
        ])));
        assert!(!origin_allowed(&headers(&[
            ("origin", "https://evil.example"),
            ("host", "localhost:3001"),
            ("x-forwarded-host", "localhost:3000"),
        ])));
    }
}
