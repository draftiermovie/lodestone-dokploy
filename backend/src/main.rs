mod activity;
mod admin;
mod audit;
mod auth;
mod avatars;
mod collections;
mod containers;
mod databases;
mod db;
mod files;
mod invites;
mod permissions;
mod players;
mod plugins;
mod ratelimit;
mod roles;
mod s3;
mod servers;
mod services;
mod sftp;
mod skript;
mod subusers;
mod usage;
mod worlds;

use axum::{
    Json, Router,
    extract::Request,
    http::{HeaderValue, Method},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post, put},
};
use serde::Serialize;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub db: db::Db,
    pub runtime: Arc<containers::Runtime>,
    pub storage: Arc<s3::Storage>,
    pub login_limit: Arc<ratelimit::RateLimiter>,
    pub register_limit: Arc<ratelimit::RateLimiter>,
}

const DEFAULT_PORT: u16 = 3001;

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
}

#[tokio::main]
async fn main() {
    let db = db::connect().await.expect("failed to initialize database");
    let state = AppState {
        db,
        runtime: Arc::new(containers::Runtime::from_env()),
        storage: Arc::new(s3::Storage::from_env().expect("failed to configure S3 credentials")),
        login_limit: Arc::new(ratelimit::RateLimiter::new(
            5,
            std::time::Duration::from_secs(15 * 60),
        )),
        register_limit: Arc::new(ratelimit::RateLimiter::new(
            20,
            std::time::Duration::from_secs(10 * 60),
        )),
    };
    usage::spawn_sampler(state.clone());
    servers::recover_interrupted(&state)
        .await
        .expect("failed to recover interrupted servers");

    let app = Router::new()
        .route("/", get(root))
        .route("/health", get(health))
        .route("/v0/health", get(health))
        .route("/v0/auth/register", post(auth::register))
        .route("/v0/auth/login", post(auth::login))
        .route("/v0/auth/logout", post(auth::logout))
        .route("/v0/auth/me", get(auth::me).patch(auth::update_profile))
        .route("/v0/auth/password", post(auth::change_password))
        .route(
            "/v0/me/avatar",
            post(avatars::upload_me).delete(avatars::remove_me),
        )
        .route("/v0/avatars/users/{id}", get(avatars::get_user))
        .route("/v0/avatars/servers/{id}", get(avatars::get_server))
        .route("/v0/users", get(auth::list_users))
        .route("/v0/admin/users", post(admin::create_user))
        .route(
            "/v0/admin/users/{id}/avatar",
            post(admin::upload_user_avatar),
        )
        .route("/v0/admin/users/{id}/role", patch(admin::update_user_role))
        .route("/v0/admin/users/{id}", delete(admin::delete_user))
        .route("/v0/admin/roles", get(roles::list).post(roles::create))
        .route("/v0/admin/servers/usage", get(servers::usage))
        .route("/v0/admin/servers/power", post(servers::bulk_power))
        .route(
            "/v0/admin/roles/{id}",
            patch(roles::update).delete(roles::delete),
        )
        .route(
            "/v0/admin/services",
            get(services::list).post(services::create),
        )
        .route(
            "/v0/admin/services/{key}",
            get(services::get)
                .put(services::update)
                .delete(services::delete),
        )
        .route("/v0/services/{key}/versions", get(services::versions))
        .route("/v0/databases/engines", get(databases::engines))
        .route(
            "/v0/admin/collections",
            get(collections::list).post(collections::create),
        )
        .route(
            "/v0/admin/collections/{id}",
            get(collections::get)
                .patch(collections::update)
                .delete(collections::delete),
        )
        .route(
            "/v0/admin/collections/{id}/services",
            post(collections::add_service),
        )
        .route(
            "/v0/admin/collections/{id}/services/{key}",
            delete(collections::remove_service),
        )
        .route("/v0/invites/{token}", get(invites::view))
        .route("/v0/invites/{token}/accept", post(invites::accept))
        .route(
            "/v0/servers",
            get(servers::list_servers).post(servers::create_server),
        )
        .route("/v0/servers/next-port", get(servers::suggest_port))
        .route(
            "/v0/servers/{id}",
            get(servers::get_server)
                .patch(servers::update_server)
                .delete(servers::delete_server),
        )
        .route("/v0/servers/{id}/delete", post(servers::delete_server_form))
        .route(
            "/v0/servers/{id}/worlds",
            get(worlds::list).post(worlds::create),
        )
        .route("/v0/servers/{id}/console", get(servers::console))
        .route("/v0/servers/{id}/activity", get(activity::list))
        .route("/v0/servers/{id}/connection", get(servers::connection))
        .route("/v0/servers/{id}/sftp", get(sftp::get).put(sftp::set))
        .route(
            "/v0/servers/{id}/sftp/password",
            post(sftp::rotate_password),
        )
        .route("/v0/servers/{id}/skript/reload", post(skript::reload))
        .route("/v0/servers/{id}/usage", get(usage::history))
        .route("/v0/servers/{id}/exposure", put(servers::update_exposure))
        .route("/v0/servers/{id}/players", get(players::list))
        .route("/v0/servers/{id}/players/live", get(players::live))
        .route("/v0/servers/{id}/players/{name}/op", post(players::op))
        .route("/v0/servers/{id}/players/{name}/deop", post(players::deop))
        .route("/v0/servers/{id}/players/{name}/ban", post(players::ban))
        .route(
            "/v0/servers/{id}/players/{name}/unban",
            post(players::unban),
        )
        .route("/v0/servers/{id}/players/{name}/kick", post(players::kick))
        .route(
            "/v0/servers/{id}/players/{name}/whitelist",
            post(players::whitelist),
        )
        .route(
            "/v0/servers/{id}/players/{name}/unwhitelist",
            post(players::unwhitelist),
        )
        .route(
            "/v0/servers/{id}/players/{name}/gamemode",
            post(players::gamemode),
        )
        .route("/v0/servers/{id}/power", post(servers::power))
        .route(
            "/v0/servers/{id}/avatar",
            post(avatars::upload_server).delete(avatars::remove_server),
        )
        .route(
            "/v0/servers/{id}/subusers",
            get(subusers::list).post(subusers::add),
        )
        .route(
            "/v0/servers/{id}/subusers/{user_id}",
            patch(subusers::update).delete(subusers::remove),
        )
        .route(
            "/v0/servers/{id}/files",
            get(files::list).delete(files::remove),
        )
        .route(
            "/v0/servers/{id}/files/content",
            get(files::read).put(files::write),
        )
        .route("/v0/servers/{id}/files/download", get(files::download))
        .route("/v0/servers/{id}/files/archive", get(files::archive))
        .route(
            "/v0/servers/{id}/files/archive/entry",
            get(files::archive_entry),
        )
        .route("/v0/servers/{id}/files/history", get(files::history))
        .route(
            "/v0/servers/{id}/files/history/content",
            get(files::history_content),
        )
        .route("/v0/servers/{id}/files/folders", post(files::create_folder))
        .route("/v0/servers/{id}/files/move", post(files::rename))
        .route("/v0/servers/{id}/plugins", get(plugins::list))
        .route("/v0/servers/{id}/plugins/search", get(plugins::search))
        .route("/v0/servers/{id}/plugins/install", post(plugins::install))
        .route("/v0/servers/{id}/plugins/updates", get(plugins::updates))
        .route("/v0/servers/{id}/plugins/{file}", delete(plugins::remove))
        .route(
            "/v0/servers/{id}/plugins/{file}/update",
            post(plugins::update),
        )
        .layer(middleware::from_fn(same_origin_writes))
        .layer(middleware::from_fn(security_headers))
        .with_state(state);

    let port = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(DEFAULT_PORT);

    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port))
        .await
        .expect("failed to bind listener");

    println!(
        "Lodestone API listening on http://{}",
        listener.local_addr().unwrap()
    );

    axum::serve(listener, app).await.expect("server failed");
}

/// Reject state-changing requests that a browser sent from another origin.
///
/// The session cookie is `SameSite=Lax`, which still lets *same-site* pages
/// (another app on the same host or a sibling subdomain) send plain form
/// POSTs with it, e.g. to OP or ban a player. Browsers always attach `Origin`
/// to such requests, so a mismatch is refused. Non-browser clients without
/// `Origin` still need a valid session.
async fn same_origin_writes(request: Request, next: Next) -> Response {
    let safe = matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    );
    if !safe && !servers::origin_allowed(request.headers()) {
        return auth::forbidden("Cross-origin requests are not allowed.").into_response();
    }
    next.run(request).await
}

/// Headers that apply to every response, including JSON errors.
async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        axum::http::header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        axum::http::header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.insert(
        axum::http::header::X_FRAME_OPTIONS,
        HeaderValue::from_static("DENY"),
    );
    response
}

async fn root() -> &'static str {
    "Lodestone API is running. See /v0/auth/* and /v0/servers/* for endpoints."
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}
