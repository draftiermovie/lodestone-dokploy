//! Database servers: a first-class kind of server, like Minecraft.
//!
//! Each engine is built in (image, port, startup command, how its password is
//! set and how to connect), so creating a database only asks for an engine and
//! a version. Every server gets its own generated password; connection details
//! are stored with the server and shown on its Database tab.

use axum::{Json, extract::State};
use axum_extra::extract::cookie::CookieJar;
use serde::Serialize;

use crate::{
    AppState,
    auth::{ApiError, require_any_permission},
    containers::Limits,
    roles::Permission,
    services::ConnectionScheme,
};

/// A database engine the panel can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Engine {
    /// Stable identifier, stored as the server's `software`.
    pub key: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// Supported versions, newest (the default) first.
    pub versions: &'static [&'static str],
    /// Port the engine listens on inside its container.
    pub container_port: u16,
    pub scheme: ConnectionScheme,
    /// User the connection details name; empty when the engine has none.
    pub user: &'static str,
    /// Database created on first start; empty when not applicable.
    pub database: &'static str,
    /// Default memory limit in MiB.
    pub memory_mb: u32,
    #[serde(skip)]
    image: &'static str,
    #[serde(skip)]
    tag_suffix: &'static str,
    /// Command run with `sh -c`; `None` keeps the image's own command.
    #[serde(skip)]
    command: Option<&'static str>,
    /// Environment variables; `{password}` is replaced per server.
    #[serde(skip)]
    env: &'static [(&'static str, &'static str)],
}

const PASSWORD: &str = "{password}";

/// Every supported engine, in the order the create page shows them.
pub const ENGINES: [Engine; 6] = [
    Engine {
        key: "postgresql",
        name: "PostgreSQL",
        description: "Relational database with strong SQL support.",
        versions: &["17", "16", "15"],
        container_port: 5432,
        scheme: ConnectionScheme::Postgresql,
        user: "lodestone",
        database: "lodestone",
        memory_mb: 1024,
        image: "docker.io/library/postgres",
        tag_suffix: "-alpine",
        command: None,
        // PGDATA keeps the cluster inside the panel-managed /data volume.
        env: &[
            ("POSTGRES_USER", "lodestone"),
            ("POSTGRES_PASSWORD", PASSWORD),
            ("POSTGRES_DB", "lodestone"),
            ("PGDATA", "/data/pgdata"),
        ],
    },
    Engine {
        key: "mysql",
        name: "MySQL",
        description: "The classic open-source relational database.",
        versions: &["8.4", "8.0"],
        container_port: 3306,
        scheme: ConnectionScheme::Mysql,
        user: "lodestone",
        database: "lodestone",
        memory_mb: 1024,
        image: "docker.io/library/mysql",
        tag_suffix: "",
        command: Some("exec docker-entrypoint.sh mysqld --datadir=/data/mysql"),
        env: &[
            ("MYSQL_ROOT_PASSWORD", PASSWORD),
            ("MYSQL_DATABASE", "lodestone"),
            ("MYSQL_USER", "lodestone"),
            ("MYSQL_PASSWORD", PASSWORD),
        ],
    },
    Engine {
        key: "mariadb",
        name: "MariaDB",
        description: "Community-developed, MySQL-compatible database.",
        versions: &["11.4", "10.11"],
        container_port: 3306,
        scheme: ConnectionScheme::Mysql,
        user: "lodestone",
        database: "lodestone",
        memory_mb: 1024,
        image: "docker.io/library/mariadb",
        tag_suffix: "",
        command: Some("exec docker-entrypoint.sh mariadbd --datadir=/data/mysql"),
        env: &[
            ("MARIADB_ROOT_PASSWORD", PASSWORD),
            ("MARIADB_DATABASE", "lodestone"),
            ("MARIADB_USER", "lodestone"),
            ("MARIADB_PASSWORD", PASSWORD),
        ],
    },
    Engine {
        key: "mongodb",
        name: "MongoDB",
        description: "Document database for JSON-like data.",
        versions: &["8.0", "7.0"],
        container_port: 27017,
        scheme: ConnectionScheme::Mongodb,
        user: "lodestone",
        database: "",
        memory_mb: 1024,
        image: "docker.io/library/mongo",
        tag_suffix: "",
        // The image declares /data/db as its own volume, which would hide the
        // data from the panel's /data volume, so it lives in /data/mongo.
        command: Some(
            "mkdir -p /data/mongo && chown -R mongodb:mongodb /data/mongo && exec docker-entrypoint.sh mongod --dbpath /data/mongo",
        ),
        env: &[
            ("MONGO_INITDB_ROOT_USERNAME", "lodestone"),
            ("MONGO_INITDB_ROOT_PASSWORD", PASSWORD),
        ],
    },
    Engine {
        key: "redis",
        name: "Redis",
        description: "In-memory key-value store with persistence.",
        versions: &["7.4", "7.2"],
        container_port: 6379,
        scheme: ConnectionScheme::Redis,
        user: "",
        database: "",
        memory_mb: 512,
        image: "docker.io/library/redis",
        tag_suffix: "-alpine",
        command: Some(
            "exec docker-entrypoint.sh redis-server --requirepass \"$REDIS_PASSWORD\" --dir /data --appendonly yes",
        ),
        env: &[("REDIS_PASSWORD", PASSWORD)],
    },
    Engine {
        key: "valkey",
        name: "Valkey",
        description: "Open-source fork of Redis, compatible with its clients.",
        versions: &["8", "7.2"],
        container_port: 6379,
        scheme: ConnectionScheme::Redis,
        user: "",
        database: "",
        memory_mb: 512,
        image: "docker.io/valkey/valkey",
        tag_suffix: "-alpine",
        command: Some(
            "exec docker-entrypoint.sh valkey-server --requirepass \"$VALKEY_PASSWORD\" --dir /data --appendonly yes",
        ),
        env: &[("VALKEY_PASSWORD", PASSWORD)],
    },
];

impl Engine {
    pub fn find(key: &str) -> Option<&'static Engine> {
        ENGINES.iter().find(|engine| engine.key == key)
    }

    /// The requested version, or the newest one when none was given.
    pub fn version(&self, requested: Option<&str>) -> Option<&'static str> {
        match requested {
            None => self.versions.first().copied(),
            Some(version) => self.versions.iter().copied().find(|v| *v == version),
        }
    }

    pub fn image(&self, version: &str) -> String {
        format!("{}:{version}{}", self.image, self.tag_suffix)
    }

    pub fn command(&self) -> Option<String> {
        self.command.map(str::to_string)
    }

    /// `KEY=value` pairs with the server's password filled in.
    pub fn env(&self, password: &str) -> Vec<String> {
        self.env
            .iter()
            .map(|(key, value)| format!("{key}={}", value.replace(PASSWORD, password)))
            .collect()
    }

    /// The pairs that carry the generated password, for the credentials file.
    pub fn generated_env(&self, password: &str) -> Vec<String> {
        self.env
            .iter()
            .filter(|(_, value)| value.contains(PASSWORD))
            .map(|(key, value)| format!("{key}={}", value.replace(PASSWORD, password)))
            .collect()
    }

    pub fn default_limits(&self) -> Limits {
        Limits {
            memory_mb: self.memory_mb,
            cpu_cores: 0,
            pids_limit: 0,
        }
    }
}

#[derive(Serialize)]
pub struct EnginesResponse {
    engines: &'static [Engine],
}

/// `GET /v0/databases/engines` — engines and versions offered when creating a
/// database server.
pub async fn engines(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<EnginesResponse>, ApiError> {
    require_any_permission(
        &state.db,
        &jar,
        &[Permission::ServersCreate],
        "You are not allowed to create servers.",
    )
    .await?;
    Ok(Json(EnginesResponse { engines: &ENGINES }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engines_are_consistent() {
        for engine in &ENGINES {
            assert!(!engine.versions.is_empty(), "{}", engine.key);
            assert_eq!(Engine::find(engine.key), Some(engine));
            assert!(
                engine.env.iter().any(|(_, value)| value.contains(PASSWORD)),
                "{} sets no password",
                engine.key
            );
            let version = engine.version(None).unwrap();
            crate::servers::validate_image(&engine.image(version)).unwrap();
        }
    }

    #[test]
    fn builds_images_and_env() {
        let postgres = Engine::find("postgresql").unwrap();
        assert_eq!(postgres.image("16"), "docker.io/library/postgres:16-alpine");
        assert_eq!(postgres.version(Some("15")), Some("15"));
        assert_eq!(postgres.version(Some("9")), None);
        assert!(
            postgres
                .env("pw")
                .contains(&"POSTGRES_PASSWORD=pw".to_string())
        );
        assert_eq!(postgres.generated_env("pw"), vec!["POSTGRES_PASSWORD=pw"]);
        let mysql = Engine::find("mysql").unwrap();
        assert_eq!(mysql.generated_env("pw").len(), 2);
        assert!(Engine::find("oracle").is_none());
    }
}
