//! Thin wrapper around the Podman CLI used to run itzg/minecraft-server containers.
//!
//! Every call passes arguments directly to the binary (never through a shell), so
//! user-provided values such as the server name cannot inject extra arguments.
//! The binary is configurable via `CONTAINER_RUNTIME` (default `podman`); the
//! Docker CLI is argument-compatible for everything used here.
//!
//! The panel uses this crate directly for the local machine, and the node
//! agent uses it on remote machines (see `lodestone-protocol`).

use std::{
    collections::HashMap,
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, Command};

const DEFAULT_IMAGE: &str = "docker.io/itzg/minecraft-server:latest";
/// Server data is mounted here in both the game and file-helper containers.
const DATA_ROOT: &str = "/data";
const DEFAULT_PORT_BASE: u16 = 25565;
const DEFAULT_MEMORY: &str = "2G";
/// The itzg image runs the server as UID/GID 1000, so files are managed as that
/// user to keep them writable for the server.
const DEFAULT_FILE_USER: &str = "1000:1000";
/// OpenSSH configured for chrooted SFTP-only users.
const DEFAULT_SFTP_IMAGE: &str = "docker.io/atmoz/sftp:alpine";
const RCON_TIMEOUT: Duration = Duration::from_secs(10);
/// Seconds the server gets to save the world after SIGTERM before it is killed.
/// The runtime default of 10 s can cut off saving large worlds.
const STOP_TIMEOUT_SECS: &str = "60";
const MAX_ERROR_LENGTH: usize = 1000;
/// Environment the panel sets on Minecraft containers; kept when one is
/// re-created. The itzg image writes every set property variable (such as
/// `MOTD`) into server.properties on each start, so none are set here: the
/// first MOTD is seeded into server.properties instead and edits in the
/// panel are kept.
const PANEL_ENV: [&str; 3] = ["EULA=", "MEMORY=", "TYPE="];
/// Older containers carry these; they are re-created without them.
const OUTDATED_ENV: [&str; 2] = ["MOTD=", "OVERRIDE_SERVER_PROPERTIES="];

/// Container port of an image-based service when its template names none.
pub const DEFAULT_CONTAINER_PORT: u16 = 25565;

/// Whether a server's host port is reachable from other machines.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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

/// Build the download URL for a server JAR from the service's API base.
/// `version` selects the JAR; a build is recorded with the server but is not
/// part of the MC Utils URL scheme (the version already identifies the build).
pub fn jar_download_url(jar_api: &str, software: &str, version: &str) -> String {
    format!("{jar_api}/{software}/{version}/download")
}

#[derive(Debug)]
pub struct Runtime {
    binary: String,
    image: String,
    /// Image used for short-lived file-management containers. Defaults to the
    /// server image, which already has the needed coreutils, findutils and tar.
    file_image: String,
    /// Image of the per-server SFTP containers.
    sftp_image: String,
    memory: String,
    file_user: String,
    pub port_base: u16,
    /// Minecraft collects RCON output in one buffer shared by all connections,
    /// so concurrent commands can receive each other's responses. Commands are
    /// therefore serialized per container.
    rcon_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// One start/stop/restart at a time per container.
    power_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

/// Lifecycle actions for a server container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PowerAction {
    Start,
    Stop,
    Restart,
}

/// Server software, passed to the itzg image as `TYPE`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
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

impl Software {
    /// Value stored in the database and returned by the API.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Vanilla => "vanilla",
            Self::Paper => "paper",
            Self::Purpur => "purpur",
            Self::Fabric => "fabric",
            Self::Forge => "forge",
            Self::NeoForge => "neoforge",
        }
    }

    /// Parse a free-form software key into a known enum for the image's
    /// built-in downloader; unknown names return `None`.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "vanilla" => Some(Self::Vanilla),
            "paper" => Some(Self::Paper),
            "purpur" => Some(Self::Purpur),
            "fabric" => Some(Self::Fabric),
            "forge" => Some(Self::Forge),
            "neoforge" => Some(Self::NeoForge),
            _ => None,
        }
    }

    /// The image's `TYPE` value.
    fn image_type(self) -> &'static str {
        match self {
            Self::Vanilla => "VANILLA",
            Self::Paper => "PAPER",
            Self::Purpur => "PURPUR",
            Self::Fabric => "FABRIC",
            Self::Forge => "FORGE",
            Self::NeoForge => "NEOFORGE",
        }
    }
}

/// What kind of workload a service runs. Returned to the UI so it can show the
/// right tabs and hide Minecraft-only controls.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerKind {
    #[default]
    Minecraft,
    Docker,
    Blank,
    /// A database engine (PostgreSQL, Redis, ...), see `databases.rs`.
    Database,
}

impl ServerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Minecraft => "minecraft",
            Self::Docker => "docker",
            Self::Blank => "blank",
            Self::Database => "database",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "docker" => Self::Docker,
            "blank" => Self::Blank,
            "database" => Self::Database,
            _ => Self::Minecraft,
        }
    }
}

/// Container settings that come from a service template (see `services.rs`).
#[derive(Debug, Clone, Default)]
pub struct TemplateSettings {
    /// Extra `KEY=value` environment variables.
    pub env: Vec<String>,
    /// Startup command for image-based services, run with `sh -c`.
    pub command: Option<String>,
    /// Base URL of a JAR API. When set, the itzg image runs `TYPE=CUSTOM`
    /// with `CUSTOM_SERVER` pointing at the chosen JAR.
    pub jar_api: Option<String>,
    /// Free-form software key used with `jar_api` (e.g. "velocity").
    pub software_name: Option<String>,
    /// Container port of an image-based service (default 25565).
    pub container_port: Option<u16>,
    /// Public: host port on every interface. Private: 127.0.0.1 only.
    pub exposure: Exposure,
    /// Name other servers use to reach this one on the shared network.
    pub network_alias: Option<String>,
}

/// Label every server container carries, with the server's id as value.
pub const SERVER_LABEL: &str = "lodestone.server-id";
/// The same label on containers created before the rename to Lodestone.
pub const LEGACY_SERVER_LABEL: &str = "granite.server-id";

/// One container's live resource usage.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContainerStats {
    /// Percent of one CPU core (can exceed 100 on several cores).
    pub cpu_percent: f64,
    pub memory_bytes: u64,
    /// The container's memory limit, or the host's memory when unlimited.
    pub memory_limit_bytes: u64,
}

/// Parse `name<TAB>12.34%<TAB>120.5MiB / 1GiB` from `stats --format`.
pub fn parse_stats_line(line: &str) -> Option<(String, ContainerStats)> {
    let mut fields = line.split('\t');
    let name = fields.next()?.trim().trim_start_matches('/').to_string();
    let cpu = fields.next()?.trim().trim_end_matches('%').trim();
    let (used, limit) = fields.next()?.split_once('/')?;
    if name.is_empty() {
        return None;
    }
    Some((
        name,
        ContainerStats {
            cpu_percent: cpu.parse().unwrap_or(0.0),
            memory_bytes: parse_size(used)?,
            memory_limit_bytes: parse_size(limit)?,
        },
    ))
}

/// Parse sizes such as `120.5MiB`, `1.2GB` or `512kB` into bytes.
pub fn parse_size(value: &str) -> Option<u64> {
    let value = value.trim();
    let split = value
        .find(|ch: char| !(ch.is_ascii_digit() || ch == '.'))
        .unwrap_or(value.len());
    let (number, unit) = value.split_at(split);
    let number: f64 = number.parse().ok()?;
    let factor: f64 = match unit.trim().to_ascii_lowercase().as_str() {
        "" | "b" => 1.0,
        "kib" => 1024.0,
        "mib" => 1024.0 * 1024.0,
        "gib" => 1024.0 * 1024.0 * 1024.0,
        "tib" => 1024.0_f64.powi(4),
        "kb" => 1e3,
        "mb" => 1e6,
        "gb" => 1e9,
        "tb" => 1e12,
        _ => return None,
    };
    Some((number * factor).round() as u64)
}

/// Shared network every new server joins, so servers can reach each other by
/// their network alias (e.g. an app server connecting to `server-12:5432`).
pub const SHARED_NETWORK: &str = "lodestone";

/// `--publish` value for a host port, honouring the server's exposure.
pub fn publish_arg(exposure: Exposure, host_port: u16, container_port: u16) -> String {
    match exposure {
        Exposure::Public => format!("{host_port}:{container_port}"),
        Exposure::Private => {
            format!("127.0.0.1:{host_port}:{container_port}")
        }
    }
}

/// Whether nothing on this machine listens on `port` on any interface.
pub fn host_port_is_free(port: u16) -> bool {
    std::net::TcpListener::bind(("0.0.0.0", port)).is_ok()
}

/// Per-service resource limits applied when a container is created. A value of
/// `0` means "use the container runtime's default" for that resource.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Limits {
    /// Memory in MiB, passed to the runtime as `--memory <mb>m`.
    pub memory_mb: u32,
    /// Number of CPUs, passed to the runtime as `--cpus <n>`.
    pub cpu_cores: u32,
    /// Maximum number of processes, passed as `--pids-limit <n>`.
    pub pids_limit: u32,
}

/// Returned when another power action on the same container is still running.
#[derive(Debug, PartialEq, Eq)]
pub enum PowerError {
    Busy,
    Failed(String),
}

/// Owned values for the resource-limit flags. The `run` argument vector borrows
/// from these, so they must live at least as long as that vector.
#[derive(Default)]
struct LimitArgs {
    memory: Option<String>,
    cpus: Option<String>,
    pids: Option<String>,
}

impl LimitArgs {
    fn new(limits: Limits) -> Self {
        Self {
            memory: (limits.memory_mb > 0).then(|| format!("{}m", limits.memory_mb)),
            cpus: (limits.cpu_cores > 0).then(|| limits.cpu_cores.to_string()),
            pids: (limits.pids_limit > 0).then(|| limits.pids_limit.to_string()),
        }
    }

    /// Append only the flags whose limit is non-zero.
    fn append_to<'a>(&'a self, args: &mut Vec<&'a str>) {
        if let Some(memory) = self.memory.as_deref() {
            args.extend(["--memory", memory]);
        }
        if let Some(cpus) = self.cpus.as_deref() {
            args.extend(["--cpus", cpus]);
        }
        if let Some(pids) = self.pids.as_deref() {
            args.extend(["--pids-limit", pids]);
        }
    }
}

impl Runtime {
    pub fn from_env() -> Self {
        let env = |key: &str, default: &str| {
            std::env::var(key)
                .ok()
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| default.to_string())
        };

        Self {
            binary: env("CONTAINER_RUNTIME", "podman"),
            image: env("MC_IMAGE", DEFAULT_IMAGE),
            file_image: env("MC_FILE_IMAGE", &env("MC_IMAGE", DEFAULT_IMAGE)),
            sftp_image: env("SFTP_IMAGE", DEFAULT_SFTP_IMAGE),
            memory: env("MC_MEMORY", DEFAULT_MEMORY),
            file_user: env("MC_FILE_USER", DEFAULT_FILE_USER),
            port_base: std::env::var("MC_PORT_BASE")
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(DEFAULT_PORT_BASE),
            rcon_locks: Mutex::default(),
            power_locks: Mutex::default(),
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.binary);
        command.stdin(Stdio::null()).kill_on_drop(true);
        command
    }

    /// A command that runs inside `container` as the server's file owner; append
    /// the program and its arguments. With `stdin`, the request body can be piped
    /// into the program.
    pub fn exec(&self, container: &str, stdin: bool) -> Command {
        let mut command = self.command();
        command.arg("exec");
        if stdin {
            command.arg("--interactive").stdin(Stdio::piped());
        }
        command.args(["--user", &self.file_user, container]);
        command
    }

    /// A command that runs a coreutils program against a server's `/data`
    /// volume in a short-lived helper container. Unlike `exec`, this works
    /// whether the game container is running or stopped, and keeps files owned
    /// by the same UID:GID the server uses.
    pub fn file_command(&self, container: &str, stdin: bool) -> Command {
        let mut command = self.command();
        command.args(["run", "--rm"]);
        if stdin {
            command.arg("--interactive").stdin(Stdio::piped());
        }
        command.args([
            "--user",
            &self.file_user,
            "--volume",
            &format!("{container}-data:/data"),
            "--entrypoint",
            "",
        ]);
        command.args(["--workdir", DATA_ROOT, &self.file_image]);
        command
    }

    /// Make a fresh service volume's `/data` owned by the file user, so the
    /// file manager (and `seed_file`) can write to it. Images other than the
    /// Minecraft image would otherwise leave it owned by root or by their own
    /// user. Running this creates the named volume if it does not exist.
    ///
    /// The volume is made non-empty first (a `.lodestone` directory): while a
    /// volume is empty the runtime may copy ownership onto it again from the
    /// image it is mounted into (e.g. with `--workdir /data`), undoing the
    /// `chown`.
    pub async fn prepare_volume(&self, container: &str) -> Result<(), String> {
        let volume = format!("{container}-data:/data");
        let marker = format!("{DATA_ROOT}/.lodestone");
        let as_root = |command: &'static [&'static str]| {
            let mut args = vec![
                "run",
                "--rm",
                "--user",
                "0:0",
                "--volume",
                volume.as_str(),
                "--entrypoint",
                "",
                self.file_image.as_str(),
            ];
            args.extend_from_slice(command);
            args
        };
        let mut mkdir = as_root(&["mkdir", "-p"]);
        mkdir.push(&marker);
        self.run_checked(&mkdir).await?;
        let mut chown = as_root(&["chown"]);
        chown.extend([self.file_user.as_str(), DATA_ROOT, marker.as_str()]);
        self.run_checked(&chown).await.map(|_| ())
    }

    /// Run the runtime with `args`, returning stdout on success and a readable
    /// error (stderr, or the spawn error) on failure.
    async fn run_checked(&self, args: &[&str]) -> Result<String, String> {
        let output = self
            .command()
            .args(args)
            .output()
            .await
            .map_err(|error| format!("Could not run `{}`: {error}", self.binary))?;

        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let message = stderr.trim();
            Err(truncate(if message.is_empty() {
                "The container runtime exited with an error."
            } else {
                message
            }))
        }
    }

    /// Create and start a Minecraft server container (pulling the image if needed).
    /// World data lives in a named volume so it survives container re-creation.
    #[allow(clippy::too_many_arguments)]
    pub async fn create_minecraft(
        &self,
        container: &str,
        host_port: u16,
        motd: &str,
        software: Software,
        server_id: i64,
        limits: Limits,
        template: &TemplateSettings,
        version: Option<&str>,
        build: Option<&str>,
    ) -> Result<(), String> {
        // Written before the first start, so the image keeps it and only adds
        // its own settings (such as RCON) around it.
        self.seed_file(
            container,
            "server.properties",
            &format!("motd={}\n", properties_value(motd)),
        )
        .await?;
        let publish = publish_arg(template.exposure, host_port, 25565);
        // Match the JVM heap to a per-server container limit; otherwise the
        // image's global default could exceed the new container's memory.
        let memory = if limits.memory_mb > 0 {
            format!("{}M", limits.memory_mb)
        } else {
            self.memory.clone()
        };
        // Template variables come first; the panel's own settings follow and
        // win if a key is repeated (service validation already rejects that).
        let mut env = template.env.clone();
        env.extend(["EULA=TRUE".to_string(), format!("MEMORY={memory}")]);

        // A JAR-based service downloads its software from the configured API.
        // Everything else keeps using the image's built-in `TYPE` downloader.
        if let Some(api) = template.jar_api.as_deref() {
            let platform = template
                .software_name
                .as_deref()
                .unwrap_or_else(|| software.as_str());
            let jar_url = jar_download_url(api, platform, version.unwrap_or("latest"));
            env.push("TYPE=CUSTOM".to_string());
            env.push(format!("CUSTOM_SERVER={jar_url}"));
        } else {
            env.push(format!("TYPE={}", software.image_type()));
        }
        if let Some(version) = version.filter(|value| !value.is_empty()) {
            env.push(format!("VERSION={version}"));
        }
        if let Some(build) = build.filter(|value| !value.is_empty()) {
            env.push(format!("BUILD={build}"));
        }

        let network = self.network_args(template.network_alias.as_deref()).await;
        self.run_minecraft(container, &publish, &env, server_id, limits, &network)
            .await
    }

    /// Join the shared network under `alias`, creating the network first if
    /// needed. Returns no arguments (the runtime's default network) when
    /// there is no alias or the network cannot be created, so a server is
    /// never left uncreated because of it.
    async fn network_args(&self, alias: Option<&str>) -> Vec<String> {
        let Some(alias) = alias else {
            return Vec::new();
        };
        let exists = self
            .run_checked(&["network", "inspect", SHARED_NETWORK])
            .await
            .is_ok();
        if !exists
            && let Err(error) = self.run_checked(&["network", "create", SHARED_NETWORK]).await
            // A concurrent creation is fine; anything else falls back.
            && self
                .run_checked(&["network", "inspect", SHARED_NETWORK])
                .await
                .is_err()
        {
            eprintln!("Could not create the {SHARED_NETWORK} network: {error}");
            return Vec::new();
        }
        vec![
            "--network".to_string(),
            SHARED_NETWORK.to_string(),
            "--network-alias".to_string(),
            alias.to_string(),
        ]
    }

    async fn run_minecraft(
        &self,
        container: &str,
        publish: &str,
        env: &[String],
        server_id: i64,
        limits: Limits,
        network: &[String],
    ) -> Result<(), String> {
        let label = format!("{SERVER_LABEL}={server_id}");
        let volume = format!("{container}-data:/data");
        let limit_args = LimitArgs::new(limits);
        let mut args = vec![
            "run",
            "--detach",
            "--pull=missing",
            "--name",
            container,
            "--label",
            &label,
            "--restart",
            "unless-stopped",
            "--publish",
            publish,
            "--volume",
            &volume,
        ];
        limit_args.append_to(&mut args);
        args.extend(network.iter().map(String::as_str));
        for value in env {
            args.extend(["--env", value.as_str()]);
        }
        args.push(&self.image);
        self.run_checked(&args).await.map(|_| ())
    }

    /// Older Minecraft containers carry `OUTDATED_ENV`: `MOTD` reset the
    /// MOTD on every start, and `OVERRIDE_SERVER_PROPERTIES=false` left a new
    /// RCON password out of server.properties, which broke RCON and with it
    /// a clean shutdown. Re-create such a container with the same port, label
    /// and remaining environment; the world and all files live in the volume
    /// and are kept. Returns `true` if the container was re-created, which
    /// also starts it.
    async fn migrate_environment(&self, container: &str) -> Result<bool, String> {
        let raw = self.run_checked(&["inspect", container]).await?;
        let info: serde_json::Value =
            serde_json::from_str(&raw).map_err(|error| error.to_string())?;
        let info = &info[0];
        if info["Config"]["Image"].as_str() != Some(self.image.as_str()) {
            return Ok(false);
        }
        let env: Vec<&str> = info["Config"]["Env"]
            .as_array()
            .map(|values| values.iter().filter_map(|value| value.as_str()).collect())
            .unwrap_or_default();
        if !env
            .iter()
            .any(|value| OUTDATED_ENV.iter().any(|key| value.starts_with(key)))
        {
            return Ok(false);
        }
        let labels = &info["Config"]["Labels"];
        let Some(server_id) = labels[SERVER_LABEL]
            .as_str()
            .or_else(|| labels[LEGACY_SERVER_LABEL].as_str())
            .and_then(|value| value.parse::<i64>().ok())
        else {
            return Ok(false);
        };
        let Some(host_port) = info["HostConfig"]["PortBindings"]["25565/tcp"][0]["HostPort"]
            .as_str()
            .filter(|port| !port.is_empty())
        else {
            return Ok(false);
        };
        let publish = format!("{host_port}:25565");
        let kept: Vec<String> = env
            .iter()
            .filter(|value| PANEL_ENV.iter().any(|key| value.starts_with(key)))
            .map(|value| (*value).to_string())
            .collect();

        // Keep the old container until the new one runs, so a failure can be
        // rolled back instead of leaving the server without a container.
        let backup = format!("{container}-old");
        // RCON may be broken in such a container, and the image stops the
        // server through RCON. Ask the server to save and stop with the
        // password it actually uses, so it is not killed after the timeout.
        let _ = self
            .run_checked(&[
                "exec",
                container,
                "sh",
                "-c",
                "rcon-cli --password \"$(sed -n 's/^rcon\\.password=//p' /data/server.properties)\" stop",
            ])
            .await;
        self.run_checked(&["stop", "--time", STOP_TIMEOUT_SECS, container])
            .await?;
        self.run_checked(&["rename", container, &backup]).await?;
        // This path only re-creates older containers: keep their environment
        // (including MEMORY) and their original, unbounded runtime settings.
        if let Err(error) = self
            .run_minecraft(
                container,
                &publish,
                &kept,
                server_id,
                Limits::default(),
                &[],
            )
            .await
        {
            let _ = self.run_checked(&["rm", "--force", container]).await;
            let _ = self.run_checked(&["rename", &backup, container]).await;
            return Err(error);
        }
        let _ = self.run_checked(&["rm", &backup]).await;
        Ok(true)
    }

    /// Create a service from an arbitrary container image. The named volume is
    /// still mounted at /data so the file manager and the helper container work
    /// exactly as they do for Minecraft servers.
    pub async fn create_image(
        &self,
        container: &str,
        host_port: u16,
        image: &str,
        server_id: i64,
        limits: Limits,
        template: &TemplateSettings,
    ) -> Result<(), String> {
        let label = format!("{SERVER_LABEL}={server_id}");
        let container_port = template.container_port.unwrap_or(DEFAULT_CONTAINER_PORT);
        let publish = publish_arg(template.exposure, host_port, container_port);
        let network = self.network_args(template.network_alias.as_deref()).await;
        let volume = format!("{container}-data:/data");
        let limit_args = LimitArgs::new(limits);
        let mut args = vec![
            "run",
            "--detach",
            "--pull=missing",
            "--name",
            container,
            "--label",
            &label,
            "--restart",
            "unless-stopped",
            "--publish",
            &publish,
            "--volume",
            &volume,
        ];
        limit_args.append_to(&mut args);
        args.extend(network.iter().map(String::as_str));
        for value in &template.env {
            args.extend(["--env", value.as_str()]);
        }
        args.push(image);
        if let Some(command) = template.command.as_deref() {
            args.extend(["sh", "-c", command]);
        }
        self.run_checked(&args).await.map(|_| ())
    }

    /// A blank project keeps a long-lived, idle container. It owns the data
    /// volume and the service label but runs no game process; the workload is
    /// described by the project's own compose.yaml instead.
    pub async fn create_blank(
        &self,
        container: &str,
        server_id: i64,
        limits: Limits,
    ) -> Result<(), String> {
        let label = format!("{SERVER_LABEL}={server_id}");
        let volume = format!("{container}-data:/data");
        let limit_args = LimitArgs::new(limits);
        let mut args = vec![
            "run",
            "--detach",
            "--pull=missing",
            "--name",
            container,
            "--label",
            &label,
            "--restart",
            "unless-stopped",
            "--volume",
            &volume,
        ];
        limit_args.append_to(&mut args);
        args.extend(["--entrypoint", "sleep", &self.file_image, "infinity"]);
        self.run_checked(&args).await.map(|_| ())
    }

    /// Write an initial file into a service's data volume using the same
    /// helper container as the file manager, so ownership stays consistent.
    pub async fn seed_file(
        &self,
        container: &str,
        name: &str,
        content: &str,
    ) -> Result<(), String> {
        let temporary = format!("/data/.{name}.lodestone-seed");
        let target = format!("/data/{name}");
        let mut child = self
            .file_command(container, true)
            .args(["tee", "--", &temporary])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("Could not seed {name}: {error}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(content.as_bytes())
                .await
                .map_err(|error| format!("Could not seed {name}: {error}"))?;
        }
        let output = child
            .wait_with_output()
            .await
            .map_err(|error| format!("Could not seed {name}: {error}"))?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        let mut command = self.file_command(container, false);
        command.args([
            "mv",
            "--force",
            "--no-target-directory",
            "--",
            &temporary,
            &target,
        ]);
        let output = command
            .output()
            .await
            .map_err(|error| format!("Could not seed {name}: {error}"))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
        }
    }

    /// Remove a service's container and its named data volume. A failure here
    /// is logged by the caller; the database row is removed either way so an
    /// unreachable runtime cannot strand services in the panel.
    /// Name of a server's SFTP container (see `sftp.rs`).
    pub fn sftp_container(container: &str) -> String {
        format!("{container}-sftp")
    }

    /// Start an SFTP-only SSH container for a server: OpenSSH from the
    /// `SFTP_IMAGE` image (default `atmoz/sftp`), the data volume mounted at
    /// `/home/<user>/data` inside a chroot, and files owned by the same
    /// user and group as the file manager uses. Replaces an existing one.
    pub async fn create_sftp(
        &self,
        container: &str,
        server_id: i64,
        host_port: u16,
        exposure: Exposure,
        user: &str,
        password: &str,
    ) -> Result<(), String> {
        let name = Self::sftp_container(container);
        let _ = self.run_checked(&["rm", "--force", &name]).await;
        let (uid, gid) = self
            .file_user
            .split_once(':')
            .unwrap_or((self.file_user.as_str(), self.file_user.as_str()));
        let label = format!("{SERVER_LABEL}.sftp={server_id}");
        let publish = publish_arg(exposure, host_port, 22);
        let volume = format!("{container}-data:/home/{user}/data");
        // Host keys live in their own volume, so clients do not see a new
        // key after a password change or a re-created container.
        let keys = format!("{name}-keys:/etc/ssh/lodestone-keys");
        let account = format!("{user}:{password}:{uid}:{gid}");
        let script = "set -e; cd /etc/ssh/lodestone-keys; \
            [ -f ssh_host_ed25519_key ] || ssh-keygen -q -t ed25519 -f ssh_host_ed25519_key -N ''; \
            [ -f ssh_host_rsa_key ] || ssh-keygen -q -t rsa -b 4096 -f ssh_host_rsa_key -N ''; \
            cp ssh_host_ed25519_key* ssh_host_rsa_key* /etc/ssh/; \
            exec /entrypoint \"$@\"";
        self.run_checked(&[
            "run",
            "--detach",
            "--pull=missing",
            "--name",
            &name,
            "--label",
            &label,
            "--restart",
            "unless-stopped",
            "--publish",
            &publish,
            "--volume",
            &volume,
            "--volume",
            &keys,
            "--memory",
            "64m",
            "--pids-limit",
            "64",
            "--entrypoint",
            "sh",
            &self.sftp_image,
            "-c",
            script,
            "sh",
            &account,
        ])
        .await
        .map(|_| ())
    }

    /// Stop and delete a server's SFTP container, if it has one.
    pub async fn remove_sftp(&self, container: &str) -> Result<(), String> {
        let name = Self::sftp_container(container);
        match self.run_checked(&["rm", "--force", &name]).await {
            Ok(_) => Ok(()),
            Err(error) if error.to_lowercase().contains("no such container") => Ok(()),
            Err(error) => Err(error),
        }
    }

    pub async fn remove_service(&self, container: &str) -> Result<(), String> {
        // The SFTP container mounts the data volume; it has to go first.
        let _ = self.remove_sftp(container).await;
        let keys = format!("{}-keys", Self::sftp_container(container));
        let _ = self.run_checked(&["volume", "rm", "-f", &keys]).await;
        let removed = self
            .run_checked(&["rm", "-f", "--volumes", container])
            .await;
        let volume = format!("{container}-data");
        let _ = self.run_checked(&["volume", "rm", "-f", &volume]).await;
        removed.map(|_| ())
    }

    /// The container's current state (`running`, `exited`, …), or `None` if it
    /// does not exist or the runtime is unavailable.
    pub async fn state(&self, container: &str) -> Option<String> {
        self.run_checked(&["inspect", "--format", "{{.State.Status}}", container])
            .await
            .ok()
            .map(|output| output.trim().to_string())
            .filter(|state| !state.is_empty())
    }

    /// States of all Lodestone containers by name, from a single `ps` call.
    /// Empty if the runtime is unavailable.
    pub async fn states(&self) -> HashMap<String, String> {
        // Containers created before the rename carry the legacy label; label
        // filters combine with AND, so ask once per label.
        let mut states = HashMap::new();
        for label in [SERVER_LABEL, LEGACY_SERVER_LABEL] {
            let filter = format!("label={label}");
            let output = self
                .run_checked(&[
                    "ps",
                    "--all",
                    "--filter",
                    &filter,
                    "--format",
                    "{{.Names}}\t{{.State}}",
                ])
                .await
                .unwrap_or_default();
            states.extend(
                output
                    .lines()
                    .filter_map(|line| line.split_once('\t'))
                    .map(|(name, state)| (name.trim().to_string(), state.trim().to_lowercase())),
            );
        }
        states
    }

    /// Live CPU and memory usage of the given running containers, from a
    /// single `stats --no-stream` call. Containers the runtime does not
    /// report (stopped, missing) are absent from the map.
    pub async fn stats(&self, containers: &[String]) -> HashMap<String, ContainerStats> {
        if containers.is_empty() {
            return HashMap::new();
        }
        let mut args = vec![
            "stats",
            "--no-stream",
            "--format",
            "{{.Name}}\t{{.CPUPerc}}\t{{.MemUsage}}",
        ];
        args.extend(containers.iter().map(String::as_str));
        let Ok(output) = self.run_checked(&args).await else {
            return HashMap::new();
        };
        output.lines().filter_map(parse_stats_line).collect()
    }

    /// Start, stop or restart a container. Stopping sends SIGTERM so the server
    /// saves the world; it is killed only after [`STOP_TIMEOUT_SECS`]. A stopped
    /// container stays stopped (`unless-stopped`) until it is started again.
    pub async fn power(&self, container: &str, action: PowerAction) -> Result<(), PowerError> {
        let lock = self
            .power_locks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry(container.to_string())
            .or_default()
            .clone();
        let Ok(_guard) = lock.try_lock() else {
            return Err(PowerError::Busy);
        };

        if action != PowerAction::Stop {
            match self.migrate_environment(container).await {
                Ok(true) => return Ok(()),
                Ok(false) => {}
                Err(error) => {
                    eprintln!("Could not switch {container} to manual server.properties: {error}")
                }
            }
        }

        let args: &[&str] = match action {
            PowerAction::Start => &["start", container],
            PowerAction::Stop => &["stop", "--time", STOP_TIMEOUT_SECS, container],
            PowerAction::Restart => &["restart", "--time", STOP_TIMEOUT_SECS, container],
        };
        self.run_checked(args)
            .await
            .map(|_| ())
            .map_err(PowerError::Failed)
    }

    /// Re-create a server's container with a new host-port binding (public or
    /// private) and on the shared network, keeping everything else: image,
    /// environment, command, data volume, label and resource limits. The
    /// container keeps its running/stopped state. The old container is only
    /// removed once the new one was created, and restored on failure.
    #[allow(clippy::too_many_arguments)]
    pub async fn change_exposure(
        &self,
        container: &str,
        server_id: i64,
        host_port: u16,
        limits: Limits,
        exposure: Exposure,
        network_alias: Option<&str>,
    ) -> Result<(), PowerError> {
        let lock = self
            .power_locks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry(container.to_string())
            .or_default()
            .clone();
        let Ok(_guard) = lock.try_lock() else {
            return Err(PowerError::Busy);
        };
        self.recreate(
            container,
            server_id,
            host_port,
            limits,
            exposure,
            network_alias,
        )
        .await
        .map_err(PowerError::Failed)
    }

    async fn recreate(
        &self,
        container: &str,
        server_id: i64,
        host_port: u16,
        limits: Limits,
        exposure: Exposure,
        network_alias: Option<&str>,
    ) -> Result<(), String> {
        let raw = self.run_checked(&["inspect", container]).await?;
        let info: serde_json::Value =
            serde_json::from_str(&raw).map_err(|error| error.to_string())?;
        let info = &info[0];
        let image = info["Config"]["Image"]
            .as_str()
            .filter(|image| !image.is_empty())
            .ok_or("The container has no image.")?
            .to_string();
        let strings = |value: &serde_json::Value| -> Vec<String> {
            value
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        let container_env = strings(&info["Config"]["Env"]);
        let container_cmd = strings(&info["Config"]["Cmd"]);
        let container_port = info["HostConfig"]["PortBindings"]
            .as_object()
            .and_then(|bindings| bindings.keys().next().cloned())
            .and_then(|key| key.split('/').next()?.parse::<u16>().ok())
            .ok_or("The container does not publish a port.")?;
        let running = info["State"]["Running"].as_bool().unwrap_or(false);

        // Variables and the command that only repeat the image's defaults are
        // left to the image, so they follow it if the image is updated.
        let (image_env, image_cmd) = match self
            .run_checked(&["image", "inspect", &image])
            .await
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        {
            Some(image_info) => (
                strings(&image_info[0]["Config"]["Env"]),
                strings(&image_info[0]["Config"]["Cmd"]),
            ),
            None => (Vec::new(), Vec::new()),
        };
        let env: Vec<String> = container_env
            .into_iter()
            .filter(|value| !image_env.contains(value))
            .collect();
        let cmd = if container_cmd == image_cmd {
            Vec::new()
        } else {
            container_cmd
        };

        let label = format!("{SERVER_LABEL}={server_id}");
        let publish = publish_arg(exposure, host_port, container_port);
        let volume = format!("{container}-data:/data");
        let network = self.network_args(network_alias).await;
        let limit_args = LimitArgs::new(limits);
        let mut args = vec![
            "run",
            "--detach",
            "--pull=missing",
            "--name",
            container,
            "--label",
            &label,
            "--restart",
            "unless-stopped",
            "--publish",
            &publish,
            "--volume",
            &volume,
        ];
        limit_args.append_to(&mut args);
        args.extend(network.iter().map(String::as_str));
        for value in &env {
            args.extend(["--env", value.as_str()]);
        }
        args.push(&image);
        args.extend(cmd.iter().map(String::as_str));

        let backup = format!("{container}-old");
        if running {
            self.run_checked(&["stop", "--time", STOP_TIMEOUT_SECS, container])
                .await?;
        }
        self.run_checked(&["rename", container, &backup]).await?;
        let created = match self.run_checked(&args).await {
            Ok(_) if !running => self
                .run_checked(&["stop", "--time", STOP_TIMEOUT_SECS, container])
                .await
                .map(|_| ()),
            Ok(_) => Ok(()),
            Err(error) => Err(error),
        };
        if let Err(error) = created {
            let _ = self.run_checked(&["rm", "--force", container]).await;
            let _ = self.run_checked(&["rename", &backup, container]).await;
            if running {
                let _ = self.run_checked(&["start", container]).await;
            }
            return Err(error);
        }
        let _ = self.run_checked(&["rm", &backup]).await;
        Ok(())
    }

    /// The most recent log lines as a single string, or `None` when the runtime
    /// is unavailable. Used to detect when a Minecraft server finishes installing.
    pub async fn logs(&self, container: &str) -> Option<String> {
        self.run_checked(&["logs", "--tail", "500", container])
            .await
            .ok()
    }

    /// Log lines written since `unix_seconds`, or `None` when the runtime is
    /// unavailable.
    pub async fn logs_since(&self, container: &str, unix_seconds: i64) -> Option<String> {
        self.run_checked(&["logs", "--since", &unix_seconds.to_string(), container])
            .await
            .ok()
    }

    /// Follow the container log, starting with the last `tail` lines. The child is
    /// killed when dropped, so the stream ends with the console connection.
    pub fn follow_logs(&self, container: &str, tail: u32) -> std::io::Result<Child> {
        self.command()
            .args(["logs", "--follow", "--tail", &tail.to_string(), container])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
    }

    /// Send a console command through the image's bundled `rcon-cli` and return
    /// its response.
    pub async fn rcon(&self, container: &str, command: &str) -> Result<String, String> {
        let lock = self
            .rcon_locks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry(container.to_string())
            .or_default()
            .clone();
        let _guard = lock.lock().await;

        let args = ["exec", container, "rcon-cli", command];
        match tokio::time::timeout(RCON_TIMEOUT, self.run_checked(&args)).await {
            Ok(result) => result.map(|output| output.trim_end().to_string()),
            Err(_) => Err("The server did not answer in time.".to_string()),
        }
    }
}

/// `value` escaped for a .properties file: backslashes and line breaks are
/// escaped, and anything outside printable ASCII becomes `\uXXXX`.
fn properties_value(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for char in value.chars() {
        match char {
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            ' '..='~' => escaped.push(char),
            _ => {
                let mut units = [0; 2];
                for unit in char.encode_utf16(&mut units) {
                    escaped.push_str(&format!("\\u{unit:04X}"));
                }
            }
        }
    }
    escaped
}

fn truncate(message: &str) -> String {
    if message.chars().count() <= MAX_ERROR_LENGTH {
        message.to_string()
    } else {
        let mut short: String = message.chars().take(MAX_ERROR_LENGTH).collect();
        short.push('…');
        short
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_stats_lines() {
        let (name, stats) =
            super::parse_stats_line("lodestone-1\t12.50%\t120.5MiB / 1GiB").unwrap();
        assert_eq!(name, "lodestone-1");
        assert!((stats.cpu_percent - 12.5).abs() < f64::EPSILON);
        assert_eq!(stats.memory_bytes, 126_353_408);
        assert_eq!(stats.memory_limit_bytes, 1_073_741_824);
        // Podman reports decimal units.
        let (_, podman) = super::parse_stats_line("x\t0.00%\t1.5MB / 2GB").unwrap();
        assert_eq!(podman.memory_bytes, 1_500_000);
        assert!(super::parse_stats_line("broken").is_none());
        assert!(super::parse_stats_line("x\t--\t-- / --").is_none());
    }

    use super::*;

    #[test]
    fn parses_power_actions() {
        let parse = |json| serde_json::from_str::<PowerAction>(json);
        assert_eq!(parse("\"start\"").unwrap(), PowerAction::Start);
        assert_eq!(parse("\"stop\"").unwrap(), PowerAction::Stop);
        assert_eq!(parse("\"restart\"").unwrap(), PowerAction::Restart);
        assert!(parse("\"kill\"").is_err());
    }

    #[test]
    fn parses_software() {
        fn parse(json: &str) -> serde_json::Result<Software> {
            serde_json::from_str(json)
        }
        assert_eq!(parse("\"paper\"").unwrap(), Software::Paper);
        assert_eq!(parse("\"neoforge\"").unwrap(), Software::NeoForge);
        assert!(parse("\"PAPER\"").is_err());
        assert!(parse("\"bukkit\"").is_err());
        for software in [
            Software::Vanilla,
            Software::Paper,
            Software::Purpur,
            Software::Fabric,
            Software::Forge,
            Software::NeoForge,
        ] {
            let json = format!("\"{}\"", software.as_str());
            assert_eq!(parse(&json).unwrap(), software);
        }
    }

    #[test]
    fn truncates_long_errors() {
        let long = "x".repeat(MAX_ERROR_LENGTH + 10);
        assert_eq!(truncate(&long).chars().count(), MAX_ERROR_LENGTH + 1);
    }

    #[test]
    fn escapes_properties_values() {
        assert_eq!(properties_value("A Server"), "A Server");
        assert_eq!(
            properties_value("§6Gold\nZwei Zeilen ä \\"),
            "\\u00A76Gold\\nZwei Zeilen \\u00E4 \\\\"
        );
        assert_eq!(properties_value("tab\there"), "tab\\u0009here");
    }

    #[test]
    fn builds_resource_limit_flags() {
        let limits = LimitArgs::new(Limits {
            memory_mb: 512,
            cpu_cores: 2,
            pids_limit: 128,
        });
        let mut args: Vec<&str> = Vec::new();
        limits.append_to(&mut args);
        assert_eq!(
            args,
            vec!["--memory", "512m", "--cpus", "2", "--pids-limit", "128"]
        );

        let defaults = LimitArgs::new(Limits::default());
        let mut args: Vec<&str> = Vec::new();
        defaults.append_to(&mut args);
        assert!(args.is_empty());
    }
}
