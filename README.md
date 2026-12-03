# Lodestone Panel

**The all-in-one control plane for everything you run.**

Most panels stop at games. Lodestone is built to be the single place a developer manages *all* of their services — Minecraft worlds, web apps, Discord bots, databases, and the small utilities that live between them. One login, one console, one file editor, one permission model across every workload.

Today, Minecraft is the first fully supported workload. The platform underneath it — container lifecycle, live logs, file access, sessions, and granular permissions — is deliberately workload-agnostic so Web and Discord services can join the same panel rather than becoming separate tools.

## What Lodestone is

- **One panel, every service.** A single dashboard for the things you host, not a different UI per tool.
- **A real console, not a log viewer.** Streaming output with ANSI color, command history, and clickable links.
- **Real file access.** Browse, edit, upload, download, and archive files on a running or stopped service.
- **An editor built for the job.** Tabs, diagnostics, search, completions, and syntax for the config formats you actually touch.
- **One identity and permission layer.** Sub-users get exact capabilities (power, console, files), and every action is audited.

## Available today

| Capability | Status |
| --- | --- |
| **Minecraft servers** — vanilla, Paper, Purpur, Fabric, Forge, NeoForge | Shipped |
| Power controls, provisioning, automatic restarts after API reboot | Shipped |
| Live WebSocket console with ANSI colors and RCON commands | Shipped |
| File manager with uploads, drag & drop, downloads, rename, delete | Shipped |
| Route-based multi-tab editor with diagnostics and completions | Shipped |
| Settings, owner selection, server icons, activity log | Shipped |
| Sub-users with per-capability permissions | Shipped |
| File history (last 10 versions, diff and restore), .zip/.jar browsing, YAML/JSON checks in the editor | Shipped |
| SFTP access per server (own port from `SFTP_PORT_BASE`, generated password) | Shipped |
| **Databases** — a server kind like Minecraft: PostgreSQL, MySQL, MariaDB, MongoDB, Redis or Valkey with a version picker, private by default, generated passwords, Database tab with connection strings | Shipped |
| **Web services** — deploy, proxy, and manage app containers | On the roadmap |
| **Discord bots** — tokens, restarts, and log streaming | On the roadmap |
| Managed database users/backups, scheduled tasks, backups, API keys, multi-node | On the roadmap |

We would rather label the roadmap honestly than claim features that are not there yet. Today's Lodestone is excellent at running Minecraft and is being built as the home for everything else.

## Architecture

| Project | Stack |
| --- | --- |
| [`backend/`](./backend) | Rust axum API, SQLite (default) or PostgreSQL via [sqlx](https://github.com/launchbadge/sqlx), Argon2id passwords, cookie sessions, [Podman](https://podman.io/) CLI for containers |
| [`frontend/`](./frontend) | Next.js 16 App Router (`src/`, TypeScript, Tailwind CSS 4, Biome, React Compiler, Cache Components, shadcn/ui, `@/*` alias), pnpm |
| [`packages/editor/`](./packages/editor) | In-house editor utilities (tokenizer, language detection, diagnostics) used by the Next.js frontend |

Projects are registered in [`.moon/workspace.yml`](./.moon/workspace.yml); toolchains and tasks live in [`.moon/toolchains.yml`](./.moon/toolchains.yml) and each project's `moon.yml`.

The console and editor are intentionally dependency-free: no xterm.js or CodeMirror. That keeps the UI consistent with Lodestone's own design language and lets the panel own its keyboard, focus, and rendering behavior.

## Why not just another panel?

| Area | Traditional game panels | Lodestone |
| --- | --- | --- |
| **Scope** | Game servers only | One control plane for Minecraft, Web, Discord, and more |
| **Architecture** | PHP/Laravel + separate daemon (Wings) | Rust (axum) + Next.js, single API with Podman exec |
| **Console** | xterm.js, PTY | Custom DOM terminal with ANSI colors |
| **File editor** | Basic textarea or CodeMirror | Custom editor with tabs, diagnostics, search, completions |
| **Identity** | Per-panel users, role-based access | One account, sub-users with exact per-capability permissions |
| **Maturity** | Years in production, multi-node | Early development, single-node — growing |

**We are not a Pterodactyl replacement yet.** If you need multi-node, scheduled backups, databases, SFTP, or a mature ecosystem today, use Pterodactyl. If you want a modern stack and a panel that is designed from the start to manage *all* of your services, Lodestone is the direction to watch.

## Requirements

- [`moon`](https://moonrepo.dev/docs/install) on your `PATH`
- Rust (`cargo`) and Node.js with pnpm — versions are read from your `PATH`, moon does not download toolchains
- [Podman](https://podman.io/) to run services (Docker works too — see [Configuration](#configuration)); the user running the API must be able to publish the chosen ports

## Getting started

```bash
curl -fsSL https://moonrepo.dev/install/moon.sh | bash
source "$HOME/.moon/bin/env"
moon run root:all
```

Frontend: `http://localhost:3000` — API: `http://localhost:3001` — Garage S3 API: `http://localhost:3900`. `root:all` starts Garage first, then the API and web app. On first start the API creates `backend/data/lodestone.db` and applies the migrations in `backend/migrations/sqlite/` automatically. To use PostgreSQL instead, set `DATABASE_URL=postgres://…` (see [Database](#database)). Register an account, then create a server from the dashboard.

Garage is a local S3-compatible store used for uploaded profile pictures (users and services). Its development configuration lives in `deploy/garage/`; a `.gitignore`d `generated.env` with random credentials and a rendered config are created on first start, along with the `lodestone` bucket. Service data and worlds are never stored in S3 — they stay in per-service container volumes.

> Earlier versions used `granite` names internally (`data/granite.db`, the `granite_session` cookie, `granite-mc-…` containers). They are renamed to Lodestone: an existing `data/granite.db` is moved to `data/lodestone.db` on start when `DATABASE_URL` is unset, signed-in browsers move to the new cookie automatically, and existing containers keep their names.

## Pages

- `/` — landing page with sign-in and registration links
- `/login`, `/register` — authentication forms, with "Keep me signed in" on by default
- `/dashboard` — your services, with a **Create Server** dialog (name, description, software, port, owner)
- `/dashboard/servers/[id]` — service details, power controls, and the live console
- `/dashboard/servers/[id]/files` — the file manager (works while the service is stopped)
- `/dashboard/servers/[id]/files/{path}` — dedicated in-house editor for a file
- `/dashboard/servers/[id]/properties` — edit `server.properties` with a live, color-coded MOTD preview
- `/dashboard/servers/[id]/activity` — audit trail of power actions, file changes, and sub-users, with the actor
- `/dashboard/servers/[id]/subusers` — grant permissions by username, change them, or revoke access
- `/dashboard/servers/[id]/settings` — edit name, description, port, owner, and server icon
- `/settings` — change display name, username, email, password, and profile picture
- Service settings — name, description, port, owner, icon, and service picture

The dashboard is protected twice: `frontend/src/proxy.ts` redirects visitors without a session cookie to `/login`, and the server-side data access layer validates the cookie against `GET /v0/auth/me` before rendering user data. Sessions are persistent and renew on use, so opening a new tab or restarting the browser keeps you signed in.

## How it fits together

The browser reaches the API through a Next.js rewrite (`/v0/*` → `http://localhost:3001/v0/*`), so cookies stay same-origin. This covers the console WebSocket (`/v0/servers/{id}/console`) and file uploads as well. The rewrite's proxy timeout is raised to 10 minutes (`experimental.proxyTimeout`) because stopping a service waits up to a minute for the world to save; a reverse proxy in front of the panel needs a similar read timeout.

Each service is an [`itzg/minecraft-server`](https://github.com/itzg/docker-minecraft-server) container with a named volume for its data. Creation returns immediately with status `provisioning`, then becomes `ready` (or `failed` with an error). Power actions wait for the runtime to finish, and stop sends SIGTERM so the world can save. File operations run coreutils in a short-lived helper container that mounts the service's volume, so files stay available while the service is stopped.

## Configuration

| Variable            | Default                                  | Used by  | Purpose                                                       |
| ------------------- | ---------------------------------------- | -------- | ------------------------------------------------------------- |
| `API_URL`           | `http://localhost:3001`                  | frontend | API origin for the rewrite and server-side data fetching      |
| `PORT`              | `3001`                                   | backend  | API listen port                                               |
| `DATABASE_URL`      | `sqlite://data/lodestone.db`             | backend  | Database: `sqlite://<file>` or `postgres://user:pass@host/db` |
| `DATABASE_MAX_CONNECTIONS` | `5`                               | backend  | Database connection pool size                                 |
| `CONTAINER_RUNTIME` | `podman`                                 | backend  | Container CLI (`docker` also works)                            |
| `MC_IMAGE`          | `docker.io/itzg/minecraft-server:latest` | backend  | Service image                                                 |
| `MC_MEMORY`         | `2G`                                     | backend  | Java heap per service                                         |
| `MC_PORT_BASE`      | `25565`                                  | backend  | First host port; services without a chosen port get the next free one |
| `MC_FILE_USER`      | `1000:1000`                              | backend  | `UID:GID` used for file operations inside the container       |
| `S3_ENDPOINT`       | `http://127.0.0.1:3900`                  | backend  | Garage/S3 endpoint for profile pictures                       |
| `S3_REGION`         | `garage`                                 | backend  | S3 signing region                                             |
| `S3_BUCKET`         | `lodestone`                              | backend  | Bucket for uploaded pictures                                  |
| `S3_ACCESS_KEY`     | dev key from `deploy/garage/generated.env`  | backend  | S3 access key ID                                              |
| `S3_SECRET_KEY`     | dev key from `deploy/garage/generated.env`  | backend  | S3 secret key                                                 |
| `COOKIE_SECURE`     | request scheme                             | backend  | Force/override the `Secure` flag on the session cookie         |
| `ALLOWED_IMAGE_PREFIXES`   | unset (any image)                   | backend  | Comma-separated registry prefixes allowed for Docker services |
| `SFTP_PORT_BASE`           | `2022`                              | backend  | First host port for per-server SFTP access |
| `SFTP_IMAGE`               | `docker.io/atmoz/sftp:alpine`       | backend  | Image of the per-server SFTP containers |
| `MODRINTH_API_URL`         | `https://api.modrinth.com/v2`       | backend  | Modrinth API (or a mirror) for plugin search and updates |
| `SPIGET_API_URL`           | `https://api.spiget.org/v2`         | backend  | Spiget API (or a mirror) for Spigot plugins |

### Database

SQLite is the default and needs no setup. To run on PostgreSQL, point `DATABASE_URL` at an existing, empty database; the API creates the tables on start. `deploy/postgres/compose.yaml` provides a local PostgreSQL 17 bound to `127.0.0.1:5432`:

```bash
POSTGRES_PASSWORD=change-me docker compose -f deploy/postgres/compose.yaml up -d   # or podman compose
export DATABASE_URL=postgres://lodestone:change-me@127.0.0.1:5432/lodestone
moon run root:all
```

The scheme of `DATABASE_URL` is the switch; leaving it unset keeps using `backend/data/lodestone.db`. Data is not copied between the two. See [`backend/README.md`](./backend/README.md#database) for the migration layout and the rules for portable SQL.

## Common tasks

```bash
moon run root:all            # start Garage, API, and web, stays running
moon run root:garage         # start only the local Garage S3 service
moon run root:check          # run every check, test, and build
moon run :build              # build both projects
moon run :lint               # clippy + Biome
moon run :check              # type-check both projects
moon run backend:test
moon run frontend:typecheck
moon query projects          # inspect the project graph
```

The root project in [`moon.yml`](./moon.yml) defines `root:all` (starts both dev servers and keeps them running until you stop it) and `root:check` (backend lint/check/test/build and frontend lint/typecheck/build). Formatting tasks are excluded from `check` because they modify files. Individual targets are `backend:{dev,build,check,test,format,lint}`, `frontend:{dev,build,lint,format,typecheck}`, and `editor:{lint,typecheck}`.

## API

All endpoints are under `/v0/`. See [`backend/README.md`](./backend/README.md) for the complete tables and protocols:

- [Authentication](./backend/README.md#authentication) — register, login, logout, `me`, and user listing
- [Minecraft servers](./backend/README.md#minecraft-servers) — create, list, get, power actions, settings (PATCH), and the console WebSocket
- [Files](./backend/README.md#files) — listing, read/write, download, folders, and move
- [Sub-users](./backend/README.md#sub-users) — list, add, update permissions, remove
- [Activity](./backend/README.md#activity) — audit trail
