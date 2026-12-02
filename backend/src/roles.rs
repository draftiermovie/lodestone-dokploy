//! Panel-wide roles and the permissions they grant.
//!
//! Every account has exactly one role. A role is a named set of panel
//! permissions (the catalogue below); per-server access for sub-users is a
//! separate concept (see `permissions.rs`). Two roles are built in:
//!
//! * `admin` always holds every permission, including ones added in later
//!   versions. It cannot be renamed, edited or deleted, and at least one
//!   account always keeps it, so the panel can never lock itself out.
//! * `user` is the default for new accounts. Its permissions may be edited,
//!   but it cannot be renamed or deleted.
//!
//! Nobody can hand out more than they hold: creating, editing, assigning or
//! deleting a role, and inviting or deleting an account, all require the
//! caller to hold every permission involved.

use std::collections::BTreeSet;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use axum_extra::extract::cookie::CookieJar;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::{
    AppState, audit,
    auth::{
        ApiError, User, bad_request, conflict, current_user, forbidden, internal, not_found,
        require_permission,
    },
    db::Db,
};

/// The built-in administrator role.
pub const ADMIN_ROLE_ID: i64 = 1;
/// The built-in default role for new accounts.
pub const USER_ROLE_ID: i64 = 2;

const MAX_NAME_LENGTH: usize = 32;
const MAX_DESCRIPTION_LENGTH: usize = 200;

/// A panel-level capability. Stored as its dotted key, e.g. `users.view`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Permission {
    /// See every account with its email address and role.
    #[serde(rename = "users.view")]
    UsersView,
    /// Create accounts with single-use invite links and set their picture.
    #[serde(rename = "users.invite")]
    UsersInvite,
    /// Change which role another account has.
    #[serde(rename = "users.assign_roles")]
    UsersAssignRoles,
    /// Delete other accounts.
    #[serde(rename = "users.delete")]
    UsersDelete,
    /// Create, edit and delete roles.
    #[serde(rename = "roles.manage")]
    RolesManage,
    /// Create new servers.
    #[serde(rename = "servers.create")]
    ServersCreate,
    /// List every server on the panel, not only one's own.
    #[serde(rename = "servers.view_all")]
    ServersViewAll,
    /// Start, stop and restart any server from the admin area.
    #[serde(rename = "servers.power_all")]
    ServersPowerAll,
    /// Create, edit and delete collections of service templates.
    #[serde(rename = "collections.manage")]
    CollectionsManage,
    /// Add, edit and delete TOML service definitions.
    #[serde(rename = "services.manage")]
    ServicesManage,
}

/// Every permission, in catalogue order.
pub const ALL: [Permission; 10] = [
    Permission::UsersView,
    Permission::UsersInvite,
    Permission::UsersAssignRoles,
    Permission::UsersDelete,
    Permission::RolesManage,
    Permission::ServersCreate,
    Permission::ServersViewAll,
    Permission::ServersPowerAll,
    Permission::CollectionsManage,
    Permission::ServicesManage,
];

impl Permission {
    pub fn key(self) -> &'static str {
        match self {
            Self::UsersView => "users.view",
            Self::UsersInvite => "users.invite",
            Self::UsersAssignRoles => "users.assign_roles",
            Self::UsersDelete => "users.delete",
            Self::RolesManage => "roles.manage",
            Self::ServersCreate => "servers.create",
            Self::ServersViewAll => "servers.view_all",
            Self::ServersPowerAll => "servers.power_all",
            Self::CollectionsManage => "collections.manage",
            Self::ServicesManage => "services.manage",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        ALL.into_iter().find(|permission| permission.key() == key)
    }

    fn group(self) -> &'static str {
        match self {
            Self::UsersView | Self::UsersInvite | Self::UsersAssignRoles | Self::UsersDelete => {
                "users"
            }
            Self::RolesManage => "roles",
            Self::ServersCreate | Self::ServersViewAll | Self::ServersPowerAll => "servers",
            Self::CollectionsManage | Self::ServicesManage => "templates",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::UsersView => "View users",
            Self::UsersInvite => "Invite users",
            Self::UsersAssignRoles => "Assign roles",
            Self::UsersDelete => "Delete users",
            Self::RolesManage => "Manage roles",
            Self::ServersCreate => "Create servers",
            Self::ServersViewAll => "See all servers",
            Self::ServersPowerAll => "Control all servers",
            Self::CollectionsManage => "Manage collections",
            Self::ServicesManage => "Manage service templates",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::UsersView => "See every account with its email address and role.",
            Self::UsersInvite => "Create accounts with single-use invite links.",
            Self::UsersAssignRoles => "Change which role another account has.",
            Self::UsersDelete => "Delete other accounts that own no servers.",
            Self::RolesManage => "Create, edit and delete roles.",
            Self::ServersCreate => "Create new servers from templates or images.",
            Self::ServersViewAll => "List every server on the panel, not only their own.",
            Self::ServersPowerAll => {
                "Start, stop and restart any server from the admin area, and see its usage."
            }
            Self::CollectionsManage => "Group service templates into collections.",
            Self::ServicesManage => "Add, edit and delete TOML service definitions.",
        }
    }

    /// Permissions that only make sense together with others: acting on
    /// accounts requires seeing them.
    fn implies(self) -> &'static [Permission] {
        match self {
            Self::UsersAssignRoles | Self::UsersDelete => &[Self::UsersView],
            Self::ServersPowerAll => &[Self::ServersViewAll],
            _ => &[],
        }
    }
}

/// Add implied permissions and order a set like the catalogue.
pub fn normalize(permissions: impl IntoIterator<Item = Permission>) -> Vec<Permission> {
    let mut set = BTreeSet::new();
    for permission in permissions {
        set.insert(permission);
        set.extend(permission.implies().iter().copied());
    }
    set.into_iter().collect()
}

/// Parse a stored JSON list. Unknown keys (e.g. written by a newer version)
/// are ignored rather than failing every request of the role's members.
pub fn decode(stored: &str) -> Vec<Permission> {
    let keys: Vec<String> = serde_json::from_str(stored).unwrap_or_default();
    normalize(keys.iter().filter_map(|key| Permission::from_key(key)))
}

pub fn encode(permissions: &[Permission]) -> String {
    serde_json::to_string(permissions).unwrap_or_else(|_| "[]".to_string())
}

/// What a role actually grants: the admin role always has everything.
pub fn effective(role_id: i64, stored: &str) -> Vec<Permission> {
    if role_id == ADMIN_ROLE_ID {
        ALL.to_vec()
    } else {
        decode(stored)
    }
}

fn parse_keys(keys: &[String]) -> Result<Vec<Permission>, ApiError> {
    let mut permissions = Vec::with_capacity(keys.len());
    for key in keys {
        permissions.push(
            Permission::from_key(key.trim())
                .ok_or_else(|| bad_request(format!("Unknown permission {key:?}.")))?,
        );
    }
    Ok(normalize(permissions))
}

/// True when `granted` holds every permission in `wanted`.
pub fn covers(granted: &[Permission], wanted: &[Permission]) -> bool {
    wanted.iter().all(|permission| granted.contains(permission))
}

/// Refuse when the caller would hand out (or act on) more than they hold.
pub fn ensure_covers(caller: &User, wanted: &[Permission], message: &str) -> Result<(), ApiError> {
    if covers(&caller.permissions, wanted) {
        Ok(())
    } else {
        Err(forbidden(message))
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct RoleRow {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub builtin: i64,
    pub permissions: String,
}

impl RoleRow {
    pub fn effective(&self) -> Vec<Permission> {
        effective(self.id, &self.permissions)
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Role {
    id: i64,
    name: String,
    description: String,
    builtin: bool,
    permissions: Vec<Permission>,
    member_count: i64,
    created_at: i64,
}

#[derive(Debug, FromRow)]
struct RoleWithCount {
    id: i64,
    name: String,
    description: String,
    builtin: i64,
    permissions: String,
    created_at: i64,
    member_count: i64,
}

impl From<RoleWithCount> for Role {
    fn from(row: RoleWithCount) -> Self {
        Self {
            permissions: effective(row.id, &row.permissions),
            id: row.id,
            name: row.name,
            description: row.description,
            builtin: row.builtin != 0,
            member_count: row.member_count,
            created_at: row.created_at,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct PermissionInfo {
    key: Permission,
    group: &'static str,
    label: &'static str,
    description: &'static str,
    implies: &'static [Permission],
}

#[derive(Debug, Serialize)]
pub struct RolesResponse {
    roles: Vec<Role>,
    /// The permission catalogue, so the UI does not duplicate its texts.
    permissions: Vec<PermissionInfo>,
}

#[derive(Debug, Deserialize)]
pub struct CreateRoleInput {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    permissions: Vec<String>,
}

/// Omitted fields keep their value; `permissions` replaces the whole set.
#[derive(Debug, Deserialize)]
pub struct UpdateRoleInput {
    name: Option<String>,
    description: Option<String>,
    permissions: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
pub struct DeleteRoleQuery {
    /// Role that takes over the deleted role's members.
    #[serde(rename = "reassignTo")]
    reassign_to: Option<i64>,
}

const SELECT_ROLE: &str =
    "SELECT id, name, description, builtin, permissions FROM roles WHERE id = $1";

pub async fn find_role(db: &Db, id: i64) -> Result<RoleRow, ApiError> {
    sqlx::query_as::<_, RoleRow>(SELECT_ROLE)
        .bind(id)
        .fetch_optional(db)
        .await
        .map_err(|_| internal("Could not look up that role."))?
        .ok_or_else(|| not_found("That role does not exist."))
}

/// Resolve a role from an id or, for older clients, a name such as "admin".
pub async fn resolve_role(
    db: &Db,
    id: Option<i64>,
    name: Option<&str>,
) -> Result<RoleRow, ApiError> {
    if let Some(id) = id {
        return sqlx::query_as::<_, RoleRow>(SELECT_ROLE)
            .bind(id)
            .fetch_optional(db)
            .await
            .map_err(|_| internal("Could not look up that role."))?
            .ok_or_else(|| bad_request("That role does not exist."));
    }
    let name = name.map(str::trim).unwrap_or_default();
    if name.is_empty() {
        return Err(bad_request("Choose a role."));
    }
    sqlx::query_as::<_, RoleRow>(
        "SELECT id, name, description, builtin, permissions
           FROM roles WHERE LOWER(name) = LOWER($1)",
    )
    .bind(name)
    .fetch_optional(db)
    .await
    .map_err(|_| internal("Could not look up that role."))?
    .ok_or_else(|| bad_request("That role does not exist."))
}

async fn load_role(db: &Db, id: i64) -> Result<Role, ApiError> {
    sqlx::query_as::<_, RoleWithCount>(
        "SELECT r.id, r.name, r.description, r.builtin, r.permissions, r.created_at,
                (SELECT COUNT(*) FROM users u WHERE u.role_id = r.id) AS member_count
           FROM roles r
          WHERE r.id = $1",
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .map_err(|_| internal("Could not load the role."))?
    .map(Role::from)
    .ok_or_else(|| not_found("That role does not exist."))
}

fn validate_name(name: &str) -> Result<(), ApiError> {
    let length = name.chars().count();
    if length == 0 {
        return Err(bad_request("Enter a role name."));
    }
    if length > MAX_NAME_LENGTH {
        return Err(bad_request(format!(
            "Role names can be at most {MAX_NAME_LENGTH} characters."
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(bad_request("Role names cannot contain control characters."));
    }
    Ok(())
}

fn validate_description(description: &str) -> Result<(), ApiError> {
    if description.chars().count() > MAX_DESCRIPTION_LENGTH {
        return Err(bad_request(format!(
            "Descriptions can be at most {MAX_DESCRIPTION_LENGTH} characters."
        )));
    }
    Ok(())
}

fn name_taken(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(error) if error.is_unique_violation())
}

fn keys(permissions: &[Permission]) -> String {
    if permissions.is_empty() {
        "none".to_string()
    } else {
        permissions
            .iter()
            .map(|permission| permission.key())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Lock every administrator row for the rest of the transaction.
///
/// Last-admin checks count administrators inside the statement that changes
/// one. SQLite runs one writer at a time, but PostgreSQL evaluates the count
/// against a snapshot, so two transactions demoting two different admins
/// would both see two and leave none. Touching the admin rows first makes a
/// concurrent change wait here and then re-count the committed state.
pub async fn lock_admins(tx: &mut sqlx::Transaction<'_, sqlx::Any>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET role_id = role_id WHERE role_id = $1")
        .bind(ADMIN_ROLE_ID)
        .execute(&mut **tx)
        .await
        .map(|_| ())
}

/// `GET /v0/admin/roles` — every role with its member count, plus the
/// permission catalogue. Needed to manage roles and to pick one for a user.
pub async fn list(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<RolesResponse>, ApiError> {
    let caller = current_user(&state.db, &jar).await?;
    if !caller.can_any(&[
        Permission::RolesManage,
        Permission::UsersView,
        Permission::UsersInvite,
    ]) {
        return Err(forbidden("You are not allowed to view roles."));
    }

    let roles = sqlx::query_as::<_, RoleWithCount>(
        "SELECT r.id, r.name, r.description, r.builtin, r.permissions, r.created_at,
                (SELECT COUNT(*) FROM users u WHERE u.role_id = r.id) AS member_count
           FROM roles r
       ORDER BY r.builtin DESC, r.id",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|_| internal("Could not list roles."))?
    .into_iter()
    .map(Role::from)
    .collect();

    let permissions = ALL
        .into_iter()
        .map(|permission| PermissionInfo {
            key: permission,
            group: permission.group(),
            label: permission.label(),
            description: permission.description(),
            implies: permission.implies(),
        })
        .collect();

    Ok(Json(RolesResponse { roles, permissions }))
}

/// `POST /v0/admin/roles` — create a custom role.
pub async fn create(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(input): Json<CreateRoleInput>,
) -> Result<(StatusCode, Json<Role>), ApiError> {
    let caller = require_permission(
        &state.db,
        &jar,
        Permission::RolesManage,
        "You are not allowed to manage roles.",
    )
    .await?;
    let name = input.name.trim().to_string();
    validate_name(&name)?;
    let description = input.description.trim().to_string();
    validate_description(&description)?;
    let permissions = parse_keys(&input.permissions)?;
    ensure_covers(
        &caller,
        &permissions,
        "You can only grant permissions you hold yourself.",
    )?;

    let id = match sqlx::query_scalar::<_, i64>(
        "INSERT INTO roles (name, description, builtin, permissions, created_at)
         VALUES ($1, $2, 0, $3, $4)
         RETURNING id",
    )
    .bind(&name)
    .bind(&description)
    .bind(encode(&permissions))
    .bind(audit::unix_now())
    .fetch_one(&state.db)
    .await
    {
        Ok(id) => id,
        Err(error) if name_taken(&error) => {
            return Err(conflict("A role with that name already exists."));
        }
        Err(_) => return Err(internal("Could not create the role.")),
    };

    audit::record(
        &state.db,
        &caller,
        "role_created",
        &format!("role:{id}"),
        Some(&format!("{name}: {}", keys(&permissions))),
    )
    .await;

    Ok((StatusCode::CREATED, Json(load_role(&state.db, id).await?)))
}

/// `PATCH /v0/admin/roles/{id}` — rename, re-describe or change permissions.
///
/// Built-in roles keep their names and the admin role keeps every
/// permission. Members who lose a permission are signed out everywhere, as
/// with a demotion; the caller's own sessions are kept.
pub async fn update(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(input): Json<UpdateRoleInput>,
) -> Result<Json<Role>, ApiError> {
    let caller = require_permission(
        &state.db,
        &jar,
        Permission::RolesManage,
        "You are not allowed to manage roles.",
    )
    .await?;
    let role = find_role(&state.db, id).await?;
    let before = role.effective();
    ensure_covers(
        &caller,
        &before,
        "You cannot edit a role with permissions you do not hold.",
    )?;

    let name = match input.name.map(|value| value.trim().to_string()) {
        Some(name) if name != role.name => {
            if role.builtin != 0 {
                return Err(bad_request("Built-in roles cannot be renamed."));
            }
            validate_name(&name)?;
            name
        }
        _ => role.name.clone(),
    };
    let description = match input.description.map(|value| value.trim().to_string()) {
        Some(description) => {
            validate_description(&description)?;
            description
        }
        None => role.description.clone(),
    };
    let after = match &input.permissions {
        Some(keys) => {
            let permissions = parse_keys(keys)?;
            if id == ADMIN_ROLE_ID && permissions != before {
                return Err(bad_request("The admin role always has every permission."));
            }
            ensure_covers(
                &caller,
                &permissions,
                "You can only grant permissions you hold yourself.",
            )?;
            permissions
        }
        None => before.clone(),
    };
    let lost: Vec<Permission> = before
        .iter()
        .copied()
        .filter(|permission| !after.contains(permission))
        .collect();
    let gained: Vec<Permission> = after
        .iter()
        .copied()
        .filter(|permission| !before.contains(permission))
        .collect();

    let failed = || internal("Could not save the role.");
    let mut tx = state.db.begin().await.map_err(|_| failed())?;
    // The admin role's stored list is ignored; keep it as it was.
    let stored = if id == ADMIN_ROLE_ID {
        role.permissions.clone()
    } else {
        encode(&after)
    };
    match sqlx::query(
        "UPDATE roles SET name = $1, description = $2, permissions = $3 WHERE id = $4",
    )
    .bind(&name)
    .bind(&description)
    .bind(&stored)
    .bind(id)
    .execute(&mut *tx)
    .await
    {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return Err(not_found("That role does not exist.")),
        Err(error) if name_taken(&error) => {
            return Err(conflict("A role with that name already exists."));
        }
        Err(_) => return Err(failed()),
    }
    if !lost.is_empty() {
        sqlx::query(
            "DELETE FROM sessions
              WHERE user_id IN (SELECT id FROM users WHERE role_id = $1)
                AND user_id <> $2",
        )
        .bind(id)
        .bind(caller.id)
        .execute(&mut *tx)
        .await
        .map_err(|_| failed())?;
    }
    tx.commit().await.map_err(|_| failed())?;

    let mut changes = Vec::new();
    if name != role.name {
        changes.push(format!("renamed from {}", role.name));
    }
    if description != role.description {
        changes.push("description changed".to_string());
    }
    if !gained.is_empty() {
        changes.push(format!("+{}", keys(&gained)));
    }
    if !lost.is_empty() {
        changes.push(format!("-{}", keys(&lost)));
    }
    if !changes.is_empty() {
        audit::record(
            &state.db,
            &caller,
            "role_updated",
            &format!("role:{id}"),
            Some(&format!("{name}: {}", changes.join("; "))),
        )
        .await;
    }

    Ok(Json(load_role(&state.db, id).await?))
}

/// `DELETE /v0/admin/roles/{id}?reassignTo={roleId}` — delete a custom role.
///
/// A role that still has members is only deleted together with moving them
/// to `reassignTo`; without it the request is refused. Members who lose a
/// permission by the move are signed out everywhere.
pub async fn delete(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Query(query): Query<DeleteRoleQuery>,
) -> Result<StatusCode, ApiError> {
    let caller = require_permission(
        &state.db,
        &jar,
        Permission::RolesManage,
        "You are not allowed to manage roles.",
    )
    .await?;
    let role = find_role(&state.db, id).await?;
    if role.builtin != 0 {
        return Err(bad_request("Built-in roles cannot be deleted."));
    }
    let before = role.effective();
    ensure_covers(
        &caller,
        &before,
        "You cannot delete a role with permissions you do not hold.",
    )?;

    let target = match query.reassign_to {
        Some(target_id) if target_id == id => {
            return Err(bad_request("Choose a different role for its members."));
        }
        Some(target_id) => {
            let target = resolve_role(&state.db, Some(target_id), None).await?;
            ensure_covers(
                &caller,
                &target.effective(),
                "You can only move members to a role whose permissions you hold.",
            )?;
            Some(target)
        }
        None => None,
    };

    let failed = || internal("Could not delete the role.");
    let mut tx = state.db.begin().await.map_err(|_| failed())?;
    let mut moved = 0;
    if let Some(target) = &target {
        if !covers(&target.effective(), &before) {
            sqlx::query(
                "DELETE FROM sessions
                  WHERE user_id IN (SELECT id FROM users WHERE role_id = $1)
                    AND user_id <> $2",
            )
            .bind(id)
            .bind(caller.id)
            .execute(&mut *tx)
            .await
            .map_err(|_| failed())?;
        }
        moved = sqlx::query("UPDATE users SET role_id = $1 WHERE role_id = $2")
            .bind(target.id)
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(|_| failed())?
            .rows_affected();
    }
    // Members are checked in the same statement, so an account assigned to
    // this role concurrently blocks the deletion instead of being orphaned.
    let deleted = sqlx::query(
        "DELETE FROM roles
          WHERE id = $1 AND builtin = 0
            AND NOT EXISTS (SELECT 1 FROM users WHERE role_id = $2)",
    )
    .bind(id)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|_| failed())?;
    if deleted.rows_affected() == 0 {
        let members: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role_id = $1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| failed())?;
        return Err(conflict(format!(
            "{members} account{} still {} this role. Choose a role to move them to.",
            if members == 1 { "" } else { "s" },
            if members == 1 { "has" } else { "have" },
        )));
    }
    tx.commit().await.map_err(|_| failed())?;

    let detail = match &target {
        Some(target) if moved > 0 => {
            format!("{}: {moved} member(s) moved to {}", role.name, target.name)
        }
        _ => role.name.clone(),
    };
    audit::record(
        &state.db,
        &caller,
        "role_deleted",
        &format!("role:{id}"),
        Some(&detail),
    )
    .await;

    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip() {
        for permission in ALL {
            assert_eq!(Permission::from_key(permission.key()), Some(permission));
            assert_eq!(
                serde_json::to_string(&permission).unwrap(),
                format!("\"{}\"", permission.key())
            );
        }
        assert_eq!(Permission::from_key("admin"), None);
    }

    #[test]
    fn decode_ignores_unknown_keys_and_adds_implied() {
        assert_eq!(
            decode(r#"["users.delete","from.the.future"]"#),
            vec![Permission::UsersView, Permission::UsersDelete]
        );
        assert!(decode("not json").is_empty());
        assert_eq!(decode(&encode(&ALL)), ALL.to_vec());
    }

    #[test]
    fn admin_role_always_has_everything() {
        assert_eq!(effective(ADMIN_ROLE_ID, "[]"), ALL.to_vec());
        assert!(effective(USER_ROLE_ID, "[]").is_empty());
    }

    #[test]
    fn rejects_unknown_permissions() {
        assert!(parse_keys(&["roles.manage".into(), "nope".into()]).is_err());
        assert_eq!(
            parse_keys(&["roles.manage".into(), "roles.manage".into()]).unwrap(),
            vec![Permission::RolesManage]
        );
    }

    #[test]
    fn covers_checks_subsets() {
        let granted = [Permission::UsersView, Permission::RolesManage];
        assert!(covers(&granted, &[Permission::UsersView]));
        assert!(covers(&granted, &[]));
        assert!(!covers(&granted, &[Permission::ServersCreate]));
    }
}
