//! JSON bodies of the agent routes. Field names are `snake_case` on the wire.
//! Unknown fields are ignored on both sides, so adding optional fields is a
//! compatible change (see `CONTRACT.md`).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Shared values
// ---------------------------------------------------------------------------

/// Whether a host port is published on every interface or on 127.0.0.1 only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Exposure {
    #[default]
    Public,
    Private,
}

/// Minecraft server software for the itzg image's built-in downloader.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Software {
    #[default]
    Vanilla,
    Paper,
    Purpur,
    Fabric,
    Forge,
    NeoForge,
}

/// Lifecycle action for a container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PowerAction {
    Start,
    Stop,
    Restart,
}

/// Resource limits; `0` means the container runtime's default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    /// Memory in MiB (`--memory <n>m`).
    #[serde(default)]
    pub memory_mb: u32,
    /// Number of CPUs (`--cpus <n>`).
    #[serde(default)]
    pub cpu_cores: u32,
    /// Maximum number of processes (`--pids-limit <n>`).
    #[serde(default)]
    pub pids_limit: u32,
}

/// Container settings that come from a service template.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateSettings {
    /// Extra `KEY=value` environment variables.
    #[serde(default)]
    pub env: Vec<String>,
    /// Startup command for image-based services, run with `sh -c`.
    #[serde(default)]
    pub command: Option<String>,
    /// Base URL of a JAR API; the Minecraft image then runs `TYPE=CUSTOM`.
    #[serde(default)]
    pub jar_api: Option<String>,
    /// Software key used with `jar_api` (e.g. `velocity`).
    #[serde(default)]
    pub software_name: Option<String>,
    /// Container port of an image-based service (default 25565).
    #[serde(default)]
    pub container_port: Option<u16>,
    #[serde(default)]
    pub exposure: Exposure,
    /// Alias on the node's shared `lodestone` network.
    #[serde(default)]
    pub network_alias: Option<String>,
}

/// One container's live resource usage.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ContainerStats {
    /// Percent of one CPU core (can exceed 100).
    pub cpu_percent: f64,
    pub memory_bytes: u64,
    /// The container's memory limit, or the node's memory when unlimited.
    pub memory_limit_bytes: u64,
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Machine-readable error kind. Unknown codes must be treated as `internal`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// `401`: missing, malformed, expired, replayed or wrong signature.
    Unauthorized,
    /// `400`: invalid path, query or body.
    BadRequest,
    /// `404`: unknown route.
    NotFound,
    /// `409`: another power action or exposure change for the container runs.
    Busy,
    /// `502`: the container runtime reported an error; `message` has its text.
    RuntimeFailed,
    /// `500`: anything else.
    Internal,
    #[serde(other)]
    Unknown,
}

impl ErrorCode {
    /// The HTTP status an agent answers with for this code.
    pub fn status(self) -> u16 {
        match self {
            Self::Unauthorized => 401,
            Self::BadRequest => 400,
            Self::NotFound => 404,
            Self::Busy => 409,
            Self::RuntimeFailed => 502,
            Self::Internal | Self::Unknown => 500,
        }
    }
}

/// Body of every error response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub code: ErrorCode,
    /// Human-readable; runtime errors carry the runtime's (truncated) stderr,
    /// which the panel may show to users.
    pub message: String,
}

// ---------------------------------------------------------------------------
// Requests and responses
// ---------------------------------------------------------------------------

/// `GET /v1/health`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthResponse {
    /// Always `"ok"` when the agent answers.
    pub status: String,
    /// [`crate::PROTOCOL_VERSION`] the agent implements.
    pub protocol_version: u32,
    /// Agent build version (free-form, e.g. a crate version or git sha).
    pub agent_version: String,
    /// Container CLI in use (`podman` or `docker`).
    pub runtime: String,
    /// Whether the container CLI answered `--version`.
    pub runtime_available: bool,
    /// Lowest host port the panel should allocate on this node.
    pub port_base: u16,
}

/// `POST /v1/ports/check`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortCheckRequest {
    /// At most 256 ports.
    pub ports: Vec<u16>,
}

/// `POST /v1/ports/check`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortCheckResponse {
    /// The requested ports that are free, in request order.
    pub free: Vec<u16>,
}

/// `GET /v1/containers/states`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatesResponse {
    /// Container name → lowercase state. Empty if the runtime is unavailable.
    pub states: HashMap<String, String>,
}

/// `POST /v1/containers/stats`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatsRequest {
    pub containers: Vec<String>,
}

/// `POST /v1/containers/stats`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StatsResponse {
    /// Containers the runtime did not report (stopped, missing) are absent.
    pub stats: HashMap<String, ContainerStats>,
}

/// `GET /v1/volumes/sizes`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeSizesResponse {
    /// Volume name → bytes. Empty if the runtime cannot report it.
    pub sizes: HashMap<String, u64>,
}

/// `POST /v1/containers/minecraft`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateMinecraftRequest {
    pub container: String,
    pub host_port: u16,
    pub motd: String,
    #[serde(default)]
    pub software: Software,
    pub server_id: i64,
    #[serde(default)]
    pub limits: Limits,
    #[serde(default)]
    pub template: TemplateSettings,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub build: Option<String>,
}

/// `POST /v1/containers/image`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateImageRequest {
    pub container: String,
    pub host_port: u16,
    pub image: String,
    pub server_id: i64,
    #[serde(default)]
    pub limits: Limits,
    #[serde(default)]
    pub template: TemplateSettings,
}

/// `POST /v1/containers/blank`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateBlankRequest {
    pub container: String,
    pub server_id: i64,
    #[serde(default)]
    pub limits: Limits,
}

/// `GET /v1/containers/{container}/state`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateResponse {
    pub state: Option<String>,
}

/// `POST /v1/containers/{container}/power`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerRequest {
    pub action: PowerAction,
}

/// `POST /v1/containers/{container}/exposure`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeExposureRequest {
    pub server_id: i64,
    pub host_port: u16,
    #[serde(default)]
    pub limits: Limits,
    pub exposure: Exposure,
    #[serde(default)]
    pub network_alias: Option<String>,
}

/// `GET /v1/containers/{container}/logs`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogsResponse {
    pub logs: Option<String>,
}

/// Which output stream a followed log line came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogStream {
    Stdout,
    Stderr,
}

/// One WebSocket text message on `GET /v1/containers/{container}/logs/follow`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LogMessage {
    /// One log line without its line ending, exactly as the runtime printed
    /// it (ANSI codes included; invalid UTF-8 replaced with U+FFFD).
    Line { stream: LogStream, line: String },
    /// Both streams ended (the container stopped or was removed). Last message.
    End,
    /// Following could not start or broke. Last message.
    Error { message: String },
}

/// `POST /v1/containers/{container}/rcon`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RconRequest {
    pub command: String,
}

/// `POST /v1/containers/{container}/rcon`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RconResponse {
    /// The response with trailing whitespace removed.
    pub output: String,
}

/// Payload of the final `exit` frame of
/// `POST /v1/containers/{container}/files/exec`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExitStatus {
    /// `true` exactly when the program exited with code 0.
    pub success: bool,
    /// The exit code; `null` if the program was killed by a signal.
    pub code: Option<i32>,
}

/// Payload of a final `error` frame: the program could not be run to
/// completion (spawn failure, I/O error). Its output so far was sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecError {
    pub message: String,
}

/// `POST /v1/containers/{container}/files/seed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeedFileRequest {
    /// File name directly below `/data` (no `/`, not `.` or `..`).
    pub name: String,
    pub content: String,
}

/// `POST /v1/containers/{container}/sftp`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateSftpRequest {
    pub server_id: i64,
    pub host_port: u16,
    pub exposure: Exposure,
    /// SFTP login name (the panel account's username).
    pub user: String,
    /// SFTP password; never logged or stored by the agent.
    pub password: String,
}

// ---------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------

/// Path segments under `/v1/containers/` that are routes, not containers.
pub const RESERVED_CONTAINER_NAMES: [&str; 5] = ["states", "stats", "minecraft", "image", "blank"];

/// Whether `name` is acceptable as `{container}`: 1-128 characters of
/// `[A-Za-z0-9_.-]`, starting with a letter or digit, and not a reserved
/// route segment.
pub fn valid_container_name(name: &str) -> bool {
    let mut chars = name.chars();
    let starts_well = chars.next().is_some_and(|ch| ch.is_ascii_alphanumeric());
    starts_well
        && name.len() <= 128
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
        && !RESERVED_CONTAINER_NAMES.contains(&name)
}

/// Name of a container's SFTP sidecar.
pub fn sftp_container(container: &str) -> String {
    format!("{container}-sftp")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_container_names() {
        assert!(valid_container_name("lodestone-mc-0123456789abcdef"));
        assert!(valid_container_name("granite-mc-1.old_2"));
        assert!(!valid_container_name(""));
        assert!(!valid_container_name("-rf"));
        assert!(!valid_container_name("a/b"));
        assert!(!valid_container_name("a b"));
        assert!(!valid_container_name("states"));
        assert!(!valid_container_name(&"a".repeat(129)));
    }

    #[test]
    fn serializes_wire_shapes() {
        let line = LogMessage::Line {
            stream: LogStream::Stderr,
            line: "hi".into(),
        };
        assert_eq!(
            serde_json::to_string(&line).unwrap(),
            r#"{"type":"line","stream":"stderr","line":"hi"}"#
        );
        assert_eq!(
            serde_json::to_string(&LogMessage::End).unwrap(),
            r#"{"type":"end"}"#
        );
        let error: ErrorBody =
            serde_json::from_str(r#"{"code":"something_new","message":"x"}"#).unwrap();
        assert_eq!(error.code, ErrorCode::Unknown);
        let power: PowerRequest = serde_json::from_str(r#"{"action":"restart"}"#).unwrap();
        assert_eq!(power.action, PowerAction::Restart);
        let blank: CreateBlankRequest =
            serde_json::from_str(r#"{"container":"c","server_id":3,"extra":1}"#).unwrap();
        assert_eq!(blank.limits, Limits::default());
        assert_eq!(
            serde_json::to_string(&Software::NeoForge).unwrap(),
            r#""neoforge""#
        );
    }
}
