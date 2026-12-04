//! Agent routes. Every route requires the `Authorization` header described in
//! [`crate::auth`], answers errors with a JSON [`crate::ErrorBody`], and takes
//! and returns `application/json` unless noted otherwise.
//!
//! `{container}` is a container name as created by the panel; agents reject
//! names that fail [`crate::types::valid_container_name`] with `400`.
//! Success without a body is `204 No Content`.
//!
//! Build concrete paths with [`path`], which substitutes `{container}`.

/// `GET` — liveness and identity of the agent.
///
/// Body: none. Response: [`crate::HealthResponse`].
pub const HEALTH: &str = "/v1/health";

/// `POST` — which of the given host ports are free on the node (nothing is
/// listening on them on any interface).
///
/// Body: [`crate::PortCheckRequest`]. Response: [`crate::PortCheckResponse`].
pub const PORTS_CHECK: &str = "/v1/ports/check";

/// `GET` — state of every Lodestone container on the node, by name.
///
/// Body: none. Response: [`crate::StatesResponse`].
pub const CONTAINER_STATES: &str = "/v1/containers/states";

/// `POST` — live CPU and memory usage of the given running containers.
///
/// Body: [`crate::StatsRequest`]. Response: [`crate::StatsResponse`].
pub const CONTAINER_STATS: &str = "/v1/containers/stats";

/// `GET` — disk usage of every volume on the node, by volume name.
///
/// Body: none. Response: [`crate::VolumeSizesResponse`].
pub const VOLUME_SIZES: &str = "/v1/volumes/sizes";

/// `POST` — create and start a Minecraft server container (seeds
/// `server.properties` with the MOTD first).
///
/// Body: [`crate::CreateMinecraftRequest`]. Response: `204`.
pub const CREATE_MINECRAFT: &str = "/v1/containers/minecraft";

/// `POST` — create and start a container from an arbitrary image.
///
/// Body: [`crate::CreateImageRequest`]. Response: `204`.
pub const CREATE_IMAGE: &str = "/v1/containers/image";

/// `POST` — create an idle container for a blank project.
///
/// Body: [`crate::CreateBlankRequest`]. Response: `204`.
pub const CREATE_BLANK: &str = "/v1/containers/blank";

/// `DELETE` — remove a service: its SFTP container, the SFTP host-key volume,
/// the container and its data volume. Missing pieces are not an error.
///
/// Body: none. Response: `204`.
pub const CONTAINER: &str = "/v1/containers/{container}";

/// `GET` — the container's state (`running`, `exited`, …).
///
/// Body: none. Response: [`crate::StateResponse`]; `state` is `null` when the
/// container does not exist or the runtime is unavailable (never `404`).
pub const CONTAINER_STATE: &str = "/v1/containers/{container}/state";

/// `POST` — start, stop (SIGTERM, 60 s grace) or restart a container. Returns
/// when the runtime is done.
///
/// Body: [`crate::PowerRequest`]. Response: `204`, or `409` with code `busy`
/// while another power or exposure change runs for the same container.
pub const CONTAINER_POWER: &str = "/v1/containers/{container}/power";

/// `POST` — re-create the container with a new host-port binding and network
/// alias, keeping image, environment, command, volume and running state.
///
/// Body: [`crate::ChangeExposureRequest`]. Response: `204`, or `409` `busy`.
pub const CONTAINER_EXPOSURE: &str = "/v1/containers/{container}/exposure";

/// `GET` — recent log output as one string.
///
/// Query: optional `since=<unix seconds>`; without it, the last 500 lines.
/// Body: none. Response: [`crate::LogsResponse`]; `logs` is `null` when the
/// runtime is unavailable or the container does not exist.
pub const CONTAINER_LOGS: &str = "/v1/containers/{container}/logs";

/// `GET`, upgraded to a WebSocket — follow the container log.
///
/// Query: `tail=<lines>` (default 0): how many past lines to send first.
/// The agent sends one JSON text message per [`crate::LogMessage`] and closes
/// the socket after `end` or `error`. The panel sends nothing; closing the
/// socket stops following. Signed like any `GET` with an empty body. The
/// agent pings at least every 30 s; either side may drop a socket silent for
/// 90 s.
pub const CONTAINER_LOGS_FOLLOW: &str = "/v1/containers/{container}/logs/follow";

/// `POST` — run a console command through the image's `rcon-cli`. Commands
/// for the same container are serialized; the agent times out after 10 s.
///
/// Body: [`crate::RconRequest`]. Response: [`crate::RconResponse`], or `502`
/// with code `runtime_failed` and the error text as `message`.
pub const CONTAINER_RCON: &str = "/v1/containers/{container}/rcon";

/// `POST` — run one program against the container's `/data` volume in a
/// short-lived helper container, as the file user, working directory `/data`.
///
/// Query: one `arg=<value>` per argument, in order; the first is the program
/// (e.g. `arg=tar&arg=-czf&arg=-`). Optional `stdin=1` makes the request body
/// the program's stdin; without it the body must be empty and stdin is closed.
/// The request body is streamed and signed as `UNSIGNED-PAYLOAD`.
///
/// Response: `200` with content type [`crate::frames::CONTENT_TYPE`] and a
/// stream of frames (see [`crate::frames`]): stdout and stderr chunks, then
/// exactly one final `exit` or `error` frame. A program that exits non-zero
/// is still a `200`; only failures before the program starts (auth, bad
/// input) use error status codes. Closing the connection kills the program.
pub const CONTAINER_FILES_EXEC: &str = "/v1/containers/{container}/files/exec";

/// `POST` — write an initial file into the data volume (atomically, owned by
/// the file user).
///
/// Body: [`crate::SeedFileRequest`]. Response: `204`.
pub const CONTAINER_FILES_SEED: &str = "/v1/containers/{container}/files/seed";

/// `POST` — create the data volume if needed and make `/data` owned by the
/// file user.
///
/// Body: none. Response: `204`.
pub const CONTAINER_VOLUME_PREPARE: &str = "/v1/containers/{container}/volume/prepare";

/// `POST` — (re)create the container's SFTP sidecar, `{container}-sftp`.
/// `DELETE` — remove it; a missing sidecar is not an error.
///
/// `POST` body: [`crate::CreateSftpRequest`]. Response: `204`. Its state is
/// read with [`CONTAINER_STATE`] using [`crate::types::sftp_container`].
pub const CONTAINER_SFTP: &str = "/v1/containers/{container}/sftp";

/// `route` with `{container}` replaced. The name is inserted verbatim, so
/// validate it with [`crate::types::valid_container_name`] first.
pub fn path(route: &str, container: &str) -> String {
    route.replace("{container}", container)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitutes_container() {
        assert_eq!(
            path(CONTAINER_POWER, "lodestone-mc-1"),
            "/v1/containers/lodestone-mc-1/power"
        );
        assert_eq!(path(HEALTH, "x"), HEALTH);
    }

    #[test]
    fn all_routes_are_versioned() {
        for route in [
            HEALTH,
            PORTS_CHECK,
            CONTAINER_STATES,
            CONTAINER_STATS,
            VOLUME_SIZES,
            CREATE_MINECRAFT,
            CREATE_IMAGE,
            CREATE_BLANK,
            CONTAINER,
            CONTAINER_STATE,
            CONTAINER_POWER,
            CONTAINER_EXPOSURE,
            CONTAINER_LOGS,
            CONTAINER_LOGS_FOLLOW,
            CONTAINER_RCON,
            CONTAINER_FILES_EXEC,
            CONTAINER_FILES_SEED,
            CONTAINER_VOLUME_PREPARE,
            CONTAINER_SFTP,
        ] {
            assert!(route.starts_with("/v1/"), "{route}");
        }
    }
}
