# TODO / future ideas

A wishlist of possible next steps, grouped by area. These are ideas, not commitments — pick whatever is useful.

Notes reflect the code at commit `0655614`: API `/v0`, single-node Rust/axum + Podman backend, Next.js 16 frontend, `admin`/`user` global roles plus six per-server sub-user permissions (since extended to custom roles, see below), admin-created accounts with single-use invite links, server resource limits, Modrinth/Spiget plugin installation, and a structured `server.properties` editor.

**Status legend:** `[x]` shipped · `[~]` partly implemented (details say what is left) · `[ ]` not started.
**Priority:** **P0** production blocker · **P1** parity/quality · **P2** nice-to-have.

## Recently shipped

Reference for what is already done — new work should not re-do these.

- [x] **RBAC and admin dashboard.** First signup becomes `admin`, later signups are `user`; `/admin?tab=users|servers`; roles chosen when an admin creates an account. (`backend/src/auth.rs`, `admin.rs`, `frontend/src/components/admin-dashboard.tsx`)
- [x] **Role management.** Admins promote/demote and delete accounts from the Users tab via guarded `PATCH /v0/admin/users/{id}/role` and `DELETE /v0/admin/users/{id}`: never your own account, never the last admin, sessions revoked on demotion, created-by records handed to the acting admin, and every change written to the `admin_audit` table. (`backend/src/admin.rs`, `audit.rs`, `frontend/src/components/admin/users-panel.tsx`)
- [x] **Custom roles with assignable permissions.** `roles` table (migration 0019) with a built-in `admin` role (every permission, immutable, at least one member) and the default `user` role; custom roles combine panel permissions (`users.view|invite|assign_roles|delete`, `roles.manage`, `servers.create|view_all`, `collections.manage`, `services.manage`). `/admin?tab=roles` creates/edits/deletes roles (members are moved on delete), the user dialog picks any role, and nav/tabs/buttons follow `user.permissions` from `/v0/auth/me`. Nobody can grant more than they hold. (`backend/src/roles.rs`, `frontend/src/components/admin/roles-panel.tsx`, `role-editor-dialog.tsx`)
- [x] **Collections and TOML service templates.** `/admin?tab=collections` manages collections of services; services are validated TOML files under `backend/services/` (kind, software, image, startup command, resources, env) editable in the panel, and `/create` can start from a template (`service` key on `POST /v0/servers`). (`backend/src/services.rs`, `collections.rs`, `frontend/src/components/admin/collections-panel.tsx`)
- [x] **SQLite or PostgreSQL.** `DATABASE_URL` selects the database by scheme (`sqlite://` default, `postgres://`); queries run through sqlx `Any` in portable SQL, with per-database migrations in `backend/migrations/{sqlite,postgres}/`. (`backend/src/db.rs`, `deploy/postgres/compose.yaml`)
- [x] **Single-use invite links.** Admin-generated `/invite/<token>` links, SHA-256 hashed, 7-day expiry, session set on accept, then `/setup` asks only for details that are actually missing. (`backend/src/invites.rs`, `migrations/sqlite/0016_invites.sql`, `frontend/src/components/setup-flow.tsx`)
- [x] **Admin-only server creation with limits.** Full-page `/create` form; RAM 128–16384 MiB, CPU 1–32, PIDs 64–4096 (`0` = runtime default), validated on both sides and applied as Podman `--memory` / `--cpus` / `--pids-limit`. (`create-server-form.tsx`, `servers.rs`, `containers.rs`)
- [x] **Plugin management.** Modrinth + Spiget search with loader/version filtering, install, uninstall, manifest sync, and detection of JARs found on disk. (`backend/src/plugins.rs`, `frontend/src/components/plugins/`)
- [x] **Structured properties editor.** 19 known keys including `hardcore`, `level-seed`, `level-type`, `simulation-distance`, spawn settings, MOTD preview, and a raw section for unknown keys. (`frontend/src/components/properties-editor.tsx`)
- [x] **Upload modal.** Click or drag-drop, multiple files, per-file progress list with done/failed states. (`frontend/src/components/file-manager.tsx`)
- [x] **Loading and error states.** Shared `loading.tsx`, `error.tsx`, `global-error.tsx`, `not-found.tsx`, `state-views.tsx`, plus inline API-error banners on dashboard/admin. (`frontend/src/components/state-views.tsx`)
- [x] **Dark mode.** Persisted theme toggle with pre-paint script; toaster and Monaco follow the active theme. (`theme-provider.tsx`, `theme-toggle.tsx`, `ui/sonner.tsx`)
- [x] **Avatars, activity log, players, worlds.** Crop/encode/WebP avatar upload, per-server activity timeline, whitelist/ban/OP player actions, and world discovery/detail views. (`avatar-picker.tsx`, `server-activity.tsx`, `players.tsx`, `worlds.tsx`)
- [x] **Console resilience.** Console stays visible offline with a start button and disabled input, ANSI colors, searchable logs, jump-to-latest, and session/access re-checks every 15 s.
- [x] **Rate limiting.** 5 login attempts/15 min per email and 20 registrations/10 min shared bucket. (`backend/src/ratelimit.rs`)
- [x] **HugeIcons, locally bundled Monaco, `/v0` API, alpha footer.** No Lucide imports remain; API moved from `/v1`; homepage shows the `ALPHA BUILD` badge.

## Production readiness and Pterodactyl parity

The largest gaps between Lodestone and a production-ready, Pterodactyl-style panel.

### Roles and administration

- [~] **P1 Fill out the admin dashboard.** Users, Roles, Servers and Collections tabs exist; the Servers tab shows live CPU and memory per server (`GET /v0/admin/servers/usage`, one `stats --no-stream` call), sorts and filters, and runs bulk start/stop/restart (`POST /v0/admin/servers/power`, permission `servers.power_all`). Add Settings (registration mode, maintenance mode, `ALLOWED_IMAGE_PREFIXES`, port base), Activity/Audit log (a viewer for the `admin_audit` table), and runtime health (DB, Podman, S3).
- [~] **P1 Admin-created servers on behalf of users.** `POST /v0/servers` is admin-only and the create form has an owner dropdown, but there is no explicit "create for" flow and the activity log does not record actor separately from owner.
- [ ] **P1 Registration controls.** Invite links exist, but there is no admin setting for open / closed / invite-only registration, no email-domain allowlist, and no per-user server quota enforced before provisioning.
- [ ] **P1 Invite lifecycle management.** Links cannot be listed or revoked, and there is no resend or usage history — only a 7-day expiry and single-use consumption. (`backend/src/invites.rs`)
- [ ] **P2 Impersonation / support view.** Let an admin open a user's server view read-only for support, with an audit entry and a visible banner.
- [ ] **P1 Two-factor authentication (TOTP).** Enrolment, backup codes, and enforced 2FA for admins; store secrets encrypted at rest.
- [ ] **P2 SSO / OIDC / LDAP.** Optional external identity providers with role mapping (e.g. an IdP group maps to `admin`), plus a break-glass local admin account.

### Pterodactyl concepts

- [~] **P1 Nests and eggs (service templates).** TOML services grouped into collections exist (see Recently shipped). Servers remember the template (key, name and collection, migration 0020) they were created from, shown in Settings and on the console page, also after the template file is deleted. Still missing: versioning, install scripts, and user-editable variables with validation.
- [ ] **P1 Allocations (IP:port pools).** Ports are auto-assigned from one `MC_PORT_BASE`. Add an allocations table with IP + port ranges, assignment/unassignment, and unique-per-node enforcement.
- [ ] **P2 Nodes and a Wings-style daemon.** The API shells out to Podman on one host. Define a node model and authenticated agent for remote machines, node health, and server transfer.
- [ ] **P1 Schedules / tasks.** Cron-like per-server tasks: backups, restarts, console commands, power actions, with run history and failure notifications.
- [~] **P2 Per-server databases.** Databases are their own server kind (`kind = "database"`, engines and versions in `backend/src/databases.rs`, `GET /v0/databases/engines`): PostgreSQL, MySQL, MariaDB, MongoDB, Redis and Valkey, private by default (`exposure`, host port on 127.0.0.1), on the shared `lodestone` network as `server-<id>`, with a generated password on the Database tab and in `lodestone-credentials.txt`. Owners can switch public/private in Settings → Network access. Still missing: password rotation and backups.
- [ ] **P2 SFTP access.** A restricted SFTP gateway in front of the same container volume so users can use desktop clients.
- [ ] **P1 Application API and API keys.** Scoped, revocable tokens for automation distinct from the browser session cookie, with per-key permissions and rate limits.
- [ ] **P1 Startup command and egg variables editor.** Edit startup command and variables from the panel with validation, instead of only `compose.yaml` / `server.properties`.
- [ ] **P2 Server transfer / duplicate across nodes.** Move or clone a server and its volume to another node, preserving allocation, sub-users, and activity history.

### Identity and access

- [ ] **P1 Email verification and password reset transport.** An SMTP/HTTP mail provider, templated messages, expiring verification/reset tokens, resend flow, and an `email_verified` flag. Only authenticated password change exists today.
- [ ] **P1 Session management.** No endpoints or UI to list/revoke sessions or "sign out everywhere"; only current-session logout and password-change revokes others. Lifetimes are hardcoded (30-day default, 365-day remember, 12-hour short).
- [~] **P0 Re-check authorization on console sockets.** Handshake checks access and a 15 s timer closes revoked sessions, but each command is not re-authorized individually; revalidate per message and on expiry.
- [~] **P0 Rate limiting and lockout.** In-memory login/register limits exist; add CAPTCHA or account lockout after repeated failures, and consider persistence so restarts do not reset buckets.
- [ ] **P1 CSRF review.** Cookies are `SameSite=Lax` and cross-origin writes are blocked; revisit if the frontend is served cross-origin or cookie settings are relaxed.
- [ ] **P1 Dependency and secret scanning.** Dependabot/Renovate plus `cargo audit` and `pnpm audit` in CI.

### Reliability and data protection

- [ ] **P0 Backups with retention and restore.** Manual and scheduled snapshots of the `<container>-data` volume into the existing S3 storage, retention policy, checksums, preview/restore confirmation, and download links.
- [ ] **P0 Soft-delete / archive before destroy.** `DELETE /v0/servers/{id}` is permanent; add an `archived` flag and a trash/restore flow so a mistaken delete cannot lose a world.
- [ ] **P0 Migration safety and rollback.** Back up `lodestone.db` (or `pg_dump` on PostgreSQL) automatically before migrations run, document a restore drill, and keep migrations backward-compatible during rolling upgrades. (16 migrations applied so far.)
- [~] **P1 Database-level invariants.** "First sign-up becomes admin" is enforced by the `panel_settings.setup.first_admin` primary key (migration 0021), so simultaneous first sign-ups cannot both become admin. Still enforce one-admin-minimum and unique allocation ports with triggers/constraints, not only handler checks.
- [ ] **P0 Health, readiness, and liveness.** `/v0/health` returns only `{"status":"ok"}`; add DB, Podman, and S3 dependency checks plus separate readiness/liveness endpoints for probes.

### Deployment and operations

- [ ] **P0 CI workflow.** No `.github/` directory. Add GitHub Actions running `moon run root:check` on pushes/PRs plus `cargo fmt --check` and `biome check`.
- [ ] **P1 Production guide.** `cargo build --release`, `pnpm build` + `next start`, a sample nginx/Caddy reverse proxy with WebSocket support and a read timeout above the console/proxy timeout, and TLS.
- [ ] **P1 Official container image and compose stack.** Publish multi-arch images for API and frontend with a single `compose.yaml`. Only `deploy/garage/compose.yaml` exists today (local S3 dev service).
- [ ] **P1 Upgrade and versioning story.** Documented upgrade path (image tags, migration order, rollback), a `/v0/version` endpoint, and a build-time version shown in the UI.
- [ ] **P1 Structured logging and audit trail.** Replace `println!`/`eprintln!` with tracing and request/correlation IDs. The `server_activity` table covers server events only — extend it to admin/auth actions with tamper-evidence.
- [ ] **P1 Configuration validation at startup.** `DATABASE_URL` and S3 credentials already fail fast; validate `PORT`, `MC_PORT_BASE`, `CONTAINER_RUNTIME`, and `ALLOWED_IMAGE_PREFIXES` too (currently silent fallbacks or call-time failures), with a single env-var reference.
- [ ] **P2 Load and soak testing.** Stress the console WebSocket and provisioning path with many concurrent servers/clients; document resources and tuning knobs before calling the panel production-ready.
- [ ] **P2 Internationalization.** Extract UI strings and add a locale switcher.

## Servers and runtime

- [~] **P1 Per-server configuration.** Resource limits and a structured properties editor are shipped; still missing version pinning (image is always `latest`), per-server JVM flags, and validation beyond the known-key list.
- [ ] **P1 Search, filter, and sort the server list.** `/dashboard` renders the full list; add text search plus status/software/owner filters and a sort order (pagination if lists grow).
- [ ] **P1 Boot and restart policies.** Auto-start servers when the API restarts (only interrupted provisioning is recovered today), "start on boot", idle auto-stop, and crash-restart limits.
- [ ] **P1 Quotas and budgets.** Max servers per user, memory/disk budgets, and per-user port ranges instead of one global `MC_PORT_BASE`.
- [ ] **P1 Resource metrics.** CPU, memory, disk, and uptime per server; small charts on the detail page and alerts on thresholds or crashes.
- [ ] **P2 Clone / duplicate a server.** Copy the world and config into a new container on a different port. (Cross-node transfer is listed under Pterodactyl concepts.)
- [~] **P2 Console improvements.** ANSI colors, search/highlighting, jump-to-latest, offline visibility, and in-memory 50-command history exist. Still missing: history persisted across reloads, downloadable logs, timestamps, a working Ctrl+F shortcut, and multi-user awareness.
- [~] **P2 Mod and plugin management.** Plugins install from Modrinth/Spiget for Paper/Spiget-style servers; no Fabric/Forge mod registration, loader version selection, or enable/disable toggles.

## Account and settings

- [ ] **P1 Account deletion.** `/settings` covers display name, username, email, password, and avatar upload, but has no destructive delete flow with cascading servers/sessions.

## Files and uploads

- [~] **P1 Large upload UX.** The modal has multi-file drag-drop/click and real progress with done/failed states. Still missing: chunked/resumable uploads and cancellation; the per-file limit is 512 MiB streamed to a temp file.
- [ ] **P2 Multi-select actions.** Select several files/folders for download, move, or delete; zip downloads of multiple selections. (Single-file/folder downloads, rename, delete, and folder `.tar.gz` download already work.)
- [ ] **P2 Archive extraction server-side.** Upload a `.zip` / `.tar.gz` of mods or a world and extract it inside the container.
- [ ] **P2 File search and diff.** Search by name across the tree and preview changes before saving an edit.
- [ ] **P2 Permissions/ownership display.** Show mode and `UID:GID` in listings and allow changing them where safe.

## Testing and quality

- [ ] **P1 Backend integration tests.** No `tests/` directory or fake runtime. `CONTAINER_RUNTIME` is configurable, so spin up a temporary SQLite DB (and PostgreSQL in CI) and a fake CLI to test auth, authorization, provisioning, and file endpoints end to end (there are inline unit tests in `backend/src/*.rs`).
- [ ] **P1 Frontend E2E tests.** Playwright flows for register → create server → console command → file edit → logout, including the anonymous `/dashboard` redirect.
- [ ] **P1 Accessibility pass.** Keyboard navigation and focus management in dialogs, dropdowns, file manager, and console; verify with axe.
- [ ] **P2 State/UX verification of error boundaries.** `error.tsx` / `global-error.tsx` are built and type-checked but have not been exercised with a deliberate runtime exception in the browser.

## Small cleanups

- [ ] Finish the icon migration config: `frontend/components.json` still declares `"iconLibrary": "lucide"` even though no Lucide code remains.
- [ ] Drop the legacy unversioned `/health` alias in favor of `/v0/health` once nothing depends on it.
- [ ] Remove the stale "no xterm.js or CodeMirror" claim from the README now that Monaco is bundled locally.
