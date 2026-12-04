# Lodestone panel ↔ node contract

Status: **frozen** at protocol version **1** (`PROTOCOL_VERSION`).

This document is the agreement between the panel (the `backend/` API) and the
node agent (the small service that runs on every machine hosting Lodestone
services). The two sides are built in parallel against this file; the Rust
types, constants and helpers in this crate are its executable form. Where this
file and the code disagree, fix whichever is wrong in a change that also adds
an entry to the [change log](#change-log) below. Do not change the contract
silently.

## 1. Roles

- The **agent** listens on HTTP (HTTPS in production, see [§8](#8-transport-security))
  and performs container and file work on its machine with the
  `lodestone-runtime` crate, the same code the panel uses for its own machine.
- The **panel** is the only client. It stores, per node, a base URL
  (e.g. `https://node-1.example.com:8443`) and a shared **token**.
- The agent is stateless apart from its nonce cache and per-container locks.
  The panel's database stays the source of truth; the agent never calls the
  panel.

Every agent operation corresponds to one `Runtime` method and must behave
exactly like it (same CLI calls, same defaults, same error text). The table
in [§4](#4-routes) names the method for each route.

## 2. Conventions

- All routes live under `/v1/`. Paths are case-sensitive.
- Request and response bodies are JSON (`Content-Type: application/json`,
  UTF-8) unless a route says otherwise. Field names are `snake_case`.
- Receivers **ignore unknown JSON fields**. Optional fields have defaults
  (documented on each type with `#[serde(default)]`), so senders may omit them.
- `{container}` in a path is a container name created by the panel. It must
  pass `valid_container_name`: 1–128 characters of `[A-Za-z0-9_.-]`, starting
  with a letter or digit, and not one of the reserved segments `states`,
  `stats`, `minecraft`, `image`, `blank`. The agent answers `400 bad_request`
  otherwise. Build paths with `routes::path(route, container)`.
- Success without a body is `204 No Content`.
- Time values are Unix seconds (`i64`).

## 3. Errors

Every non-2xx response has the body `ErrorBody`:

```json
{ "code": "runtime_failed", "message": "Error: no such container: x" }
```

| `code`           | HTTP | Meaning                                                         |
|------------------|------|-----------------------------------------------------------------|
| `unauthorized`   | 401  | Missing/malformed/expired/replayed/wrong signature ([§6](#6-authentication)). |
| `bad_request`    | 400  | Invalid container name, query or body.                          |
| `not_found`      | 404  | Unknown route.                                                  |
| `busy`           | 409  | Another power action or exposure change runs for the container (`PowerError::Busy`). |
| `runtime_failed` | 502  | The container runtime failed; `message` is the runtime's error text exactly as `Runtime` returns it (stderr, truncated to 1000 characters). |
| `internal`       | 500  | Anything else.                                                  |

Clients treat an unknown `code` as `internal`. The `message` of an
`unauthorized` error must not reveal which check failed.

Methods that return `Option` in `Runtime` (`state`, `logs`, `logs_since`) do
**not** use errors for "missing": they answer `200` with `null`, exactly as the
method returns `None` (container missing *or* runtime unavailable).

## 4. Routes

Constants are in `routes`. Bodies are the types of the same name in `types`.

| Constant | Method & path | Body → Response | `Runtime` method |
|---|---|---|---|
| `HEALTH` | `GET /v1/health` | — → `HealthResponse` | (`--version` probe, `port_base`) |
| `PORTS_CHECK` | `POST /v1/ports/check` | `PortCheckRequest` → `PortCheckResponse` | `host_port_is_free` per port |
| `CONTAINER_STATES` | `GET /v1/containers/states` | — → `StatesResponse` | `states` |
| `CONTAINER_STATS` | `POST /v1/containers/stats` | `StatsRequest` → `StatsResponse` | `stats` |
| `VOLUME_SIZES` | `GET /v1/volumes/sizes` | — → `VolumeSizesResponse` | `volume_sizes` |
| `CREATE_MINECRAFT` | `POST /v1/containers/minecraft` | `CreateMinecraftRequest` → `204` | `create_minecraft` |
| `CREATE_IMAGE` | `POST /v1/containers/image` | `CreateImageRequest` → `204` | `create_image` |
| `CREATE_BLANK` | `POST /v1/containers/blank` | `CreateBlankRequest` → `204` | `create_blank` |
| `CONTAINER` | `DELETE /v1/containers/{container}` | — → `204` | `remove_service` |
| `CONTAINER_STATE` | `GET /v1/containers/{container}/state` | — → `StateResponse` | `state` |
| `CONTAINER_POWER` | `POST /v1/containers/{container}/power` | `PowerRequest` → `204` / `409 busy` | `power` |
| `CONTAINER_EXPOSURE` | `POST /v1/containers/{container}/exposure` | `ChangeExposureRequest` → `204` / `409 busy` | `change_exposure` (→ `recreate`) |
| `CONTAINER_LOGS` | `GET /v1/containers/{container}/logs[?since=<unix>]` | — → `LogsResponse` | `logs` (no `since`), `logs_since` |
| `CONTAINER_LOGS_FOLLOW` | `GET /v1/containers/{container}/logs/follow[?tail=<n>]` (WebSocket) | see [§5.1](#51-follow-logs-websocket) | `follow_logs` |
| `CONTAINER_RCON` | `POST /v1/containers/{container}/rcon` | `RconRequest` → `RconResponse` / `502` | `rcon` |
| `CONTAINER_FILES_EXEC` | `POST /v1/containers/{container}/files/exec?arg=…[&stdin=1]` | stream → frames, see [§5.2](#52-file-commands-framed-http) | `file_command` |
| `CONTAINER_FILES_SEED` | `POST /v1/containers/{container}/files/seed` | `SeedFileRequest` → `204` | `seed_file` |
| `CONTAINER_VOLUME_PREPARE` | `POST /v1/containers/{container}/volume/prepare` | — → `204` | `prepare_volume` |
| `CONTAINER_SFTP` | `POST /v1/containers/{container}/sftp` | `CreateSftpRequest` → `204` | `create_sftp` |
| `CONTAINER_SFTP` | `DELETE /v1/containers/{container}/sftp` | — → `204` | `remove_sftp` |

Notes:

- **Health.** `status` is always `"ok"`. `protocol_version` must equal the
  panel's `PROTOCOL_VERSION`; the panel marks the node incompatible otherwise.
  `port_base` is the agent's `MC_PORT_BASE` (default 25565); the panel
  allocates host ports for this node starting there.
- **Ports.** At most 256 ports per request (`400` otherwise). `free` lists the
  requested ports that nothing listens on (`0.0.0.0` bind succeeds), in request
  order. The panel still checks its own database for ports assigned to
  services that are not running.
- **Power and exposure** share one lock per container. A request that finds
  it held fails fast with `409 busy`; it does not queue.
- **Stop** waits up to 60 s for the server to save. Clients must allow at
  least 120 s for `power` and `exposure`, and 10 minutes for the `create_*`
  routes (image pulls).
- **RCON** commands are serialized per container; the agent gives up after
  10 s with `502` and message `The server did not answer in time.`
- **SFTP state** is read with `CONTAINER_STATE` on `sftp_container(container)`
  (`{container}-sftp`). `CreateSftpRequest.password` must never be logged or
  stored by the agent.
- **Seed file.** `name` is a single file name below `/data` (no `/`, not empty,
  `.` or `..`); `400` otherwise.
- **Local panel.** The panel keeps using `lodestone-runtime` directly for its
  own machine; the contract applies only to remote nodes.

## 5. Streaming

### 5.1 Follow logs (WebSocket)

`GET /v1/containers/{container}/logs/follow?tail=<n>` with a WebSocket upgrade
(`ws://` or `wss://`). `tail` defaults to `0` and is the number of past lines
sent first (the panel uses 500 for the console and 0 for player tracking).

- The upgrade request is signed like any `GET` with an empty body
  ([§6](#6-authentication)); the agent verifies before upgrading and answers
  `401` without upgrading on failure.
- The agent sends **text** messages, each one JSON `LogMessage`:

  ```json
  {"type":"line","stream":"stdout","line":"[12:00:00] Done (3.1s)!"}
  {"type":"line","stream":"stderr","line":"WARN something"}
  {"type":"end"}
  {"type":"error","message":"Could not run `podman`: …"}
  ```

  `line` is one line without its line ending, exactly as the runtime printed
  it (ANSI codes included; the panel strips formatting). Invalid UTF-8 is
  replaced with U+FFFD. The relative order of lines within one stream is
  preserved; stdout and stderr may interleave arbitrarily.
- `end` (both streams closed, e.g. the container stopped) or `error`
  (following could not start or broke) is the last message; the agent then
  closes the socket with a normal close frame.
- The panel sends no data messages (the agent ignores any). Closing the
  socket from either side stops following and the agent kills its
  `logs --follow` process.
- Ping/pong: the agent sends a WebSocket ping at least every 30 s; either side
  may close a connection that has been silent for 90 s.

### 5.2 File commands (framed HTTP)

`POST /v1/containers/{container}/files/exec` runs one program against the
container's data volume in a short-lived helper container — the exact
command `Runtime::file_command(container, stdin)` builds, with the given
arguments appended (file user, `--volume {container}-data:/data`,
`--workdir /data`, helper image).

**Request**

- Query: one `arg=<value>` per argument, in order, percent-encoded
  (`application/x-www-form-urlencoded` rules); the first `arg` is the program.
  At least one `arg` is required. Optional `stdin=1`: the request body becomes
  the program's stdin. Without `stdin=1` stdin is closed (`/dev/null`) and the
  body must be empty.
  Example: `?arg=tee&arg=--&arg=%2Fdata%2F.a.part&stdin=1`.
- Body: streamed (chunked transfer encoding allowed), any size. The agent
  copies it to the program's stdin as it arrives and closes stdin at the end of
  the body. The signature uses `UNSIGNED-PAYLOAD` for this route **always**,
  with or without `stdin=1`; the query (and so every argument) is signed.

**Response**

`200 OK`, `Content-Type: application/vnd.lodestone.frames`
(`frames::CONTENT_TYPE`), body streamed as a sequence of frames:

```text
+--------+---------------------+------------------+
| kind   | length              | payload          |
| 1 byte | u32, big-endian     | `length` bytes   |
+--------+---------------------+------------------+
```

| kind   | name     | payload |
|--------|----------|---------|
| `0x01` | `stdout` | raw bytes from the program's stdout |
| `0x02` | `stderr` | raw bytes from the program's stderr |
| `0x03` | `exit`   | JSON `ExitStatus` `{"success":bool,"code":int\|null}` — **final** |
| `0x04` | `error`  | JSON `ExecError` `{"message":string}` — **final** |

Rules:

1. `length` ≤ 1 MiB (`frames::MAX_PAYLOAD`). Larger output is split across
   frames. Data frames may be split at any byte; receivers concatenate each
   stream's payloads in order. stdout and stderr frames may interleave.
2. The body ends with **exactly one** final frame (`exit` or `error`) and
   nothing after it. `exit.success` is `true` exactly when the code is 0;
   `code` is `null` when the program was killed by a signal.
3. `error` means the program could not run to completion on the agent side
   (spawn failure, I/O error); output sent before it is valid.
4. A non-zero exit is still `200` with an `exit` frame. Error status codes are
   only used before any frame is sent (auth, bad container name, no `arg`).
5. A body that ends without a final frame, has bytes after it, has an unknown
   kind or an oversized `length` is a protocol error; the receiver must treat
   the exit status as unknown (`frames::FrameDecoder` reports all of these).
6. If the panel closes the connection, the agent kills the program and its
   helper container. The panel enforces its own timeouts by doing exactly
   that.

The agent sends frames as output arrives (no buffering of the whole output),
so downloads stream.

## 6. Authentication

Every request, including the WebSocket upgrade and `/v1/health`, carries:

```text
Authorization: Lodestone-HMAC ts=<unix>,nonce=<hex16>,sig=<hex>
```

- `ts`: Unix seconds when the request was signed (decimal digits only).
- `nonce`: 16 lowercase hex characters (8 random bytes), fresh per request.
- `sig`: 64 lowercase hex characters,
  `HMAC-SHA256(key = token as UTF-8 bytes, message = canonical request)`.

The **canonical request** is five lines joined by `\n` (no trailing newline):

```text
METHOD
PATH?QUERY
ts
nonce
hex(sha256(body))
```

- `METHOD`: upper case (`GET`, `POST`, `DELETE`).
- `PATH?QUERY`: the request target exactly as sent on the wire, with its
  percent-encoding, without scheme or host; just `PATH` when there is no
  query. Reverse proxies in front of the agent must not rewrite it.
- body hash: lowercase hex SHA-256 of the exact body bytes; for an empty body
  `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`.
  Streamed bodies (`files/exec`) use the literal `UNSIGNED-PAYLOAD`.

Header parsing (`auth::Signature::parse`) accepts the three parameters in any
order with optional spaces after commas; each must appear exactly once and no
others are allowed. Senders emit them as `ts=…,nonce=…,sig=…` with no spaces.

The agent verifies in this order and answers `401 unauthorized` on any failure:

1. The header parses.
2. `|now − ts| ≤ 60 s` (`auth::MAX_CLOCK_SKEW`). Nodes must keep their clock in
   sync (NTP).
3. The signature matches, compared in constant time (`auth::verify`).
4. The nonce has not been seen in the last 120 s (`auth::NONCE_TTL`,
   `auth::NonceCache::check`); it is then remembered. The nonce is only
   recorded after the signature is valid, so unauthenticated traffic cannot
   fill the cache.

Because the nonce TTL (120 s) covers the whole accepted timestamp range
(±60 s), a captured request cannot be replayed. Body integrity of streamed
uploads is not covered by the signature; it relies on TLS ([§8](#8-transport-security)).

Helpers: `auth::sign` (panel), `auth::verify` + `auth::NonceCache` (agent),
`auth::body_hash`, `auth::generate_token` (64 hex characters; the panel
creates one per node and shows it once to the operator).

Test vector (also in the unit tests):

```text
token  = 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
method = POST
target = /v1/containers/lodestone-mc-1/power
body   = {"action":"start"}
ts     = 1700000000
nonce  = 00112233aabbccdd
body hash = 7a9f8a4e677b8a10f503149539cdddad8d5ebe5a96da7f6aadfbd32e58e25b3f
sig       = 9067308fba3ff1f946493781204c066a2548f5fe7d34dcf4d2c81c506219747a
```

## 7. Value types

Shared values (`Exposure`, `Software`, `PowerAction`, `Limits`,
`TemplateSettings`, `ContainerStats`) mirror the `lodestone-runtime` types
field for field. With the crate feature `runtime`, `From` conversions in both
directions are available; both sides should use them rather than mapping by
hand. JSON spellings:

- `Exposure`: `"public"` | `"private"`.
- `Software`: `"vanilla"` | `"paper"` | `"purpur"` | `"fabric"` | `"forge"` | `"neoforge"`.
- `PowerAction`: `"start"` | `"stop"` | `"restart"`.
- `Limits`: `{"memory_mb":0,"cpu_cores":0,"pids_limit":0}`; `0` = runtime default.
- `ContainerStats`: `{"cpu_percent":12.5,"memory_bytes":…,"memory_limit_bytes":…}`
  (note: the panel's own browser API keeps its camelCase JSON; this is the
  node wire format only).

## 8. Transport security

The signature authenticates requests but does not encrypt them. File contents,
console output and SFTP passwords travel in the bodies. In production the
agent must be reached over HTTPS/WSS (directly or behind a TLS-terminating
proxy that preserves the request target) or over a private network such as
WireGuard. Plain HTTP is acceptable only on loopback or for development.

## 9. Compatibility and change policy

- Compatible (no version bump, but add a change-log entry): new routes, new
  optional request fields with defaults, new response fields, new error codes
  (clients map unknown ones to `internal`).
- Incompatible (bump `PROTOCOL_VERSION`, change-log entry, coordinate both
  sides): removing or renaming anything, changing a field's type or meaning,
  changing the canonical request, the frame layout or a status code.

## Change log

- **v1** (initial): routes, types, framing and `Lodestone-HMAC` signing as
  described above.
