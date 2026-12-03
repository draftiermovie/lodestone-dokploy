//! SFTP access to a server's files.
//!
//! Each server can get its own SFTP-only SSH container (see
//! `Runtime::create_sftp`): it mounts nothing but the server's data volume,
//! chrooted, with files owned by the same user as the file manager. It has its
//! own host port (from `SFTP_PORT_BASE`, default 2022) and a generated
//! password, follows the server's public/private exposure, and is removed
//! together with the server.

use std::collections::HashSet;

use axum::{
    Json,
    extract::{Path, State},
};
use axum_extra::extract::cookie::CookieJar;
use serde::{Deserialize, Serialize};

use crate::{
    AppState,
    auth::{ApiError, conflict, current_user, forbidden, internal},
    containers::Runtime,
    permissions::Permission,
    servers::{ServerAccess, generate_password, host_port_is_free, ready_container_access},
    services::Exposure,
};

/// Account name inside every SFTP container.
pub const SFTP_USER: &str = "lodestone";
const DEFAULT_SFTP_PORT_BASE: u16 = 2022;

fn sftp_port_base() -> u16 {
    std::env::var("SFTP_PORT_BASE")
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .filter(|port: &u16| *port >= 1024)
        .unwrap_or(DEFAULT_SFTP_PORT_BASE)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SftpResponse {
    enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    port: Option<u16>,
    username: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    password: Option<String>,
    exposure: Exposure,
    /// Live state of the SFTP container (`running`, …) when enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<String>,
    /// The folder SFTP clients open; the server's files are inside it.
    folder: &'static str,
}

#[derive(Debug, Deserialize)]
pub struct SftpInput {
    enabled: bool,
}

async fn stored(state: &AppState, id: i64) -> Result<(u16, String, String), ApiError> {
    let (port, password, exposure): (i64, String, String) =
        sqlx::query_as("SELECT sftp_port, sftp_password, exposure FROM servers WHERE id = $1")
            .bind(id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| internal("Could not load the SFTP settings."))?;
    Ok((u16::try_from(port).unwrap_or(0), password, exposure))
}

async fn response(
    state: &AppState,
    id: i64,
    container: &str,
) -> Result<Json<SftpResponse>, ApiError> {
    let (port, password, exposure) = stored(state, id).await?;
    let enabled = port > 0;
    let live = if enabled {
        state
            .runtime
            .state(&Runtime::sftp_container(container))
            .await
    } else {
        None
    };
    Ok(Json(SftpResponse {
        enabled,
        port: enabled.then_some(port),
        username: SFTP_USER,
        password: enabled.then_some(password),
        exposure: Exposure::parse(&exposure),
        state: live,
        folder: "/data",
    }))
}

/// Anyone who may change files may see the SFTP login; only the owner (or
/// creator) may turn it on or off or change the password.
async fn access(
    state: &AppState,
    id: i64,
    jar: &CookieJar,
    manage: bool,
) -> Result<(String, ServerAccess), ApiError> {
    let user = current_user(&state.db, jar).await?;
    let (container, access) = ready_container_access(state, id, &user).await?;
    if !access.has(Permission::FileWrite) {
        return Err(forbidden("You do not have permission to edit files."));
    }
    if manage && !access.can_manage() {
        return Err(forbidden("Only the owner can change SFTP access."));
    }
    Ok((container, access))
}

/// The lowest free SFTP port: not a server's port, not another server's
/// SFTP port, and free on this machine.
async fn next_sftp_port(state: &AppState) -> Result<u16, ApiError> {
    let rows: Vec<(i64, i64)> = sqlx::query_as("SELECT port, sftp_port FROM servers")
        .fetch_all(&state.db)
        .await
        .map_err(|_| internal("Could not allocate an SFTP port."))?;
    let used: HashSet<i64> = rows
        .into_iter()
        .flat_map(|(port, sftp)| [port, sftp])
        .collect();
    (sftp_port_base()..=u16::MAX)
        .find(|port| !used.contains(&i64::from(*port)) && host_port_is_free(*port))
        .ok_or_else(|| internal("No free port is available for SFTP."))
}

/// (Re)create the SFTP container with `password` on `port`.
async fn start(
    state: &AppState,
    id: i64,
    container: &str,
    port: u16,
    exposure: Exposure,
    password: &str,
) -> Result<(), ApiError> {
    state
        .runtime
        .create_sftp(container, id, port, exposure, SFTP_USER, password)
        .await
        .map_err(|error| {
            eprintln!("Could not start SFTP for server {id}: {error}");
            internal("Could not start the SFTP container.")
        })
}

/// `GET /v0/servers/{id}/sftp`
pub async fn get(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> Result<Json<SftpResponse>, ApiError> {
    let (container, _) = access(&state, id, &jar, false).await?;
    response(&state, id, &container).await
}

/// `PUT /v0/servers/{id}/sftp` `{ "enabled": bool }`
pub async fn set(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(input): Json<SftpInput>,
) -> Result<Json<SftpResponse>, ApiError> {
    let (container, _) = access(&state, id, &jar, true).await?;
    let user = current_user(&state.db, &jar).await?;
    let (current_port, current_password, exposure) = stored(&state, id).await?;

    if input.enabled {
        let port = if current_port > 0 {
            current_port
        } else {
            next_sftp_port(&state).await?
        };
        let password = if current_password.is_empty() {
            generate_password()
        } else {
            current_password
        };
        // Reserve the port first; the UNIQUE-free check above can race, so a
        // failed start releases it again.
        sqlx::query("UPDATE servers SET sftp_port = $1, sftp_password = $2 WHERE id = $3")
            .bind(i64::from(port))
            .bind(&password)
            .bind(id)
            .execute(&state.db)
            .await
            .map_err(|_| internal("Could not save the SFTP settings."))?;
        if let Err(error) = start(
            &state,
            id,
            &container,
            port,
            Exposure::parse(&exposure),
            &password,
        )
        .await
        {
            let _ = sqlx::query("UPDATE servers SET sftp_port = 0 WHERE id = $1")
                .bind(id)
                .execute(&state.db)
                .await;
            return Err(error);
        }
        crate::activity::record(
            &state.db,
            id,
            user.id,
            "sftp_enabled",
            Some(&port.to_string()),
        )
        .await;
    } else if current_port > 0 {
        state
            .runtime
            .remove_sftp(&container)
            .await
            .map_err(|error| {
                eprintln!("Could not stop SFTP for server {id}: {error}");
                internal("Could not stop the SFTP container.")
            })?;
        sqlx::query("UPDATE servers SET sftp_port = 0 WHERE id = $1")
            .bind(id)
            .execute(&state.db)
            .await
            .map_err(|_| internal("Could not save the SFTP settings."))?;
        crate::activity::record(&state.db, id, user.id, "sftp_disabled", None).await;
    }
    response(&state, id, &container).await
}

/// `POST /v0/servers/{id}/sftp/password` — generate a new password. Open
/// SFTP sessions are disconnected.
pub async fn rotate_password(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> Result<Json<SftpResponse>, ApiError> {
    let (container, _) = access(&state, id, &jar, true).await?;
    let user = current_user(&state.db, &jar).await?;
    let (port, _, exposure) = stored(&state, id).await?;
    if port == 0 {
        return Err(conflict("Turn SFTP on first."));
    }
    let password = generate_password();
    start(
        &state,
        id,
        &container,
        port,
        Exposure::parse(&exposure),
        &password,
    )
    .await?;
    sqlx::query("UPDATE servers SET sftp_password = $1 WHERE id = $2")
        .bind(&password)
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|_| internal("Could not save the SFTP settings."))?;
    crate::activity::record(&state.db, id, user.id, "sftp_password_changed", None).await;
    response(&state, id, &container).await
}
