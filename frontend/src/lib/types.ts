/** Panel-wide permissions a role can grant (see `backend/src/roles.rs`). */
export const PANEL_PERMISSIONS = [
  "users.view",
  "users.invite",
  "users.assign_roles",
  "users.delete",
  "roles.manage",
  "servers.create",
  "servers.view_all",
  "servers.power_all",
  "collections.manage",
  "services.manage",
] as const;

export type PanelPermission = (typeof PANEL_PERMISSIONS)[number];

/** The built-in role that always holds every permission. */
export const ADMIN_ROLE_ID = 1;
/** The built-in default role for new accounts. */
export const USER_ROLE_ID = 2;

export type User = {
  id: number;
  email: string;
  username: string;
  display_name: string;
  role_id: number;
  /** Name of the account's role, e.g. `admin` or `user`. */
  role: string;
  /** Effective panel permissions granted by the role. */
  permissions: PanelPermission[];
  /** Object key of the profile picture in S3 storage. */
  avatar_key: string;
};

/** A panel role: a named set of panel permissions. */
export type Role = {
  id: number;
  name: string;
  description: string;
  /** Built-in roles (`admin`, `user`) cannot be renamed or deleted. */
  builtin: boolean;
  permissions: PanelPermission[];
  memberCount: number;
  createdAt: number;
};

/** One entry of the permission catalogue served with the roles. */
export type PermissionInfo = {
  key: PanelPermission;
  group: "users" | "roles" | "servers" | "templates" | string;
  label: string;
  description: string;
  /** Permissions that are always granted together with this one. */
  implies: PanelPermission[];
};

export type RolesResponse = {
  roles: Role[];
  permissions: PermissionInfo[];
};

export type AuthResponse = {
  user: User;
};

export type UserSummary = {
  id: number;
  username: string;
};

export type UsersResponse = {
  users: UserSummary[];
};

/** `provisioning` while the container is pulled/created, then `ready` or `failed`. */
export type ServerStatus = "provisioning" | "ready" | "failed";

/** What kind of workload a service runs. */
export type ServerKind = "minecraft" | "docker" | "blank" | "database";

/** A database engine offered by `GET /v0/databases/engines`. */
export type DatabaseEngine = {
  /** Stored as the server's `software`, e.g. `postgresql`. */
  key: string;
  name: string;
  description: string;
  /** Newest (the default) first. */
  versions: string[];
  containerPort: number;
  scheme: ConnectionScheme;
  user: string;
  database: string;
  memoryMb: number;
};

export type DatabaseEnginesResponse = { engines: DatabaseEngine[] };

/** Server software, passed to the itzg image as `TYPE`. */
export type ServerSoftware =
  | "vanilla"
  | "paper"
  | "purpur"
  | "fabric"
  | "forge"
  | "neoforge";

export type WorldDimension = "overworld" | "nether" | "end";

export type World = {
  id: number;
  name: string;
  slug: string;
  seed: string;
  dimension: WorldDimension | string;
  world_type: string;
  created_at: number;
  /** Directory inside the service volume where this world lives. */
  directory: string;
};

export type WorldsResponse = { worlds: World[] };

export type Player = {
  name: string;
  uuid: string;
  last_seen: number | null;
  op: boolean;
  banned: boolean;
  whitelisted: boolean;
  online: boolean;
};

export type PlayersResponse = {
  online: Player[];
  known: Player[];
};

export type Gamemode = "survival" | "creative" | "adventure" | "spectator";

export type Server = {
  id: number;
  name: string;
  description: string;
  owner: UserSummary;
  port: number;
  software: ServerSoftware;
  /** Minecraft version and optional build chosen at creation. */
  version?: string;
  build?: string;
  kind: ServerKind;
  /** Container image for Docker services; omitted otherwise. */
  image?: string;
  status: ServerStatus;
  error: string | null;
  /** True while a Minecraft server is still on its first start. */
  installing?: boolean;
  /** Object key of the service picture in S3 storage. */
  avatar_key?: string;
  /** `letter` for an initial tile, `logo` for the Lodestone mark. */
  icon: "letter" | "logo";
  created_at: number;
  /** The service template the server was created from, if any. */
  service?: ServiceOrigin;
  /** Resource limits; 0 means the runtime default. */
  memoryMb?: number;
  cpuCores?: number;
  pidsLimit?: number;
  /** `private` binds the host port to 127.0.0.1 only. */
  exposure?: Exposure;
  /** Name on the shared `lodestone` network, e.g. `server-12`. */
  network_alias?: string;
  /** Connection scheme when the server is a database. */
  database?: ConnectionScheme;
};

/** Whether a server's host port is reachable from other machines. */
export type Exposure = "public" | "private";

export type ConnectionScheme = "postgresql" | "mysql" | "mongodb" | "redis";

/** `GET /v0/servers/{id}/connection` */
export type ServerConnection = {
  scheme: ConnectionScheme;
  user: string;
  password: string;
  database: string;
  /** Host port the database is published on. */
  port: number;
  exposure: Exposure;
  /** Name on the shared network; empty for older servers. */
  networkAlias: string;
  network: string;
  /** Port to use together with `networkAlias`. */
  containerPort: number;
};

/**
 * Where a server came from. `name` and `collection` are copies taken at
 * creation time, so they remain after the template is edited or deleted.
 */
export type ServiceOrigin = {
  key: string;
  name: string;
  /** Collection the template was picked from, when known. */
  collection?: string;
  /**
   * Whether the template file still exists and is valid. Only reported by
   * `GET /v0/servers/{id}`, not in server lists.
   */
  available?: boolean;
};

/** A server with the live container state, when known. */
export type ServerWithState = Server & {
  /** Live container state such as `running` or `exited`. */
  container_state?: string;
};

export type ServersResponse = {
  servers: ServerWithState[];
};

/** An earlier version of a file (`GET /v0/servers/{id}/files/history`). */
export type FileVersion = {
  id: string;
  /** When this content was replaced by a save, Unix milliseconds. */
  savedAt: number;
  size: number;
};

export type FileHistoryResponse = { path: string; versions: FileVersion[] };

/** One problem from `POST /v0/servers/{id}/skript/reload`. */
export type ScriptProblem = {
  line?: number;
  message: string;
  code?: string;
  severity: "error" | "warning";
};

export type SkriptReloadResponse = {
  script: string;
  ok: boolean;
  /** Skript reported a result for the reload. */
  finished: boolean;
  problems: ScriptProblem[];
  output: string;
};

/** `GET /v0/admin/servers/usage`: live state and usage of one server. */
export type ServerUsage = {
  id: number;
  containerState?: string;
  /** Only present while the container runs. */
  cpuPercent?: number;
  memoryBytes?: number;
  memoryLimitBytes?: number;
};

export type ServerUsageResponse = { servers: ServerUsage[] };

/** `POST /v0/admin/servers/power` */
export type BulkPowerResponse = {
  results: Array<{ id: number; ok: boolean; error?: string }>;
};

export type ServerResponse = {
  server: Server;
  /** Live container state such as `running` or `exited`, when known. */
  container_state?: string;
  /** Omitted when the caller has full access. */
  permissions?: Permission[];
};

export type PortSuggestion = {
  port: number;
};

export type ApiErrorBody = {
  error?: string;
};

/** Messages sent by the console WebSocket. */
export type ConsoleEvent =
  | { type: "status"; status: ServerStatus; error: string | null }
  | { type: "log"; line: string }
  | { type: "response"; command: string; output: string; ok: boolean }
  | { type: "closed"; reason: string };

export type FileEntryKind = "directory" | "file" | "other";

export type FileEntry = {
  name: string;
  kind: FileEntryKind;
  size: number;
  /** Unix timestamp in seconds. */
  modified: number;
};

export type FileListResponse = {
  path: string;
  entries: FileEntry[];
};

export type FileContentResponse = {
  path: string;
  content: string;
};

export const PERMISSIONS = [
  "power_start",
  "power_stop",
  "power_restart",
  "console_command",
  "file_read",
  "file_write",
] as const;

export type Permission = (typeof PERMISSIONS)[number];

export type SubUser = {
  id: number;
  username: string;
  owner: boolean;
  permissions: Permission[];
};

export type SubUsersResponse = {
  subusers: SubUser[];
};

export type ActivityEvent = {
  id: number;
  kind: string;
  detail: string | null;
  created_at: number;
  actor: {
    id: number;
    username: string;
    display_name: string;
  };
};

export type ActivityResponse = {
  events: ActivityEvent[];
};

/** Resource limits of a service template; 0 means the runtime default. */
export type ServiceResources = {
  memoryMb: number;
  cpuCores: number;
  pidsLimit: number;
};

/** A service definition ("egg") loaded from a TOML file under `services/`. */
export type ServiceDefinition = {
  /** File stem of the TOML file, e.g. `minecraft-paper`. */
  key: string;
  name: string;
  description: string;
  kind: ServerKind;
  /** Free-form platform key for JAR services, e.g. `paper` or `velocity`. */
  software: string | null;
  /** Base URL of the JAR API; defaults to MC Utils. Empty for other kinds. */
  jarApi: string;
  /** Only set for `docker` services. */
  image: string;
  /** Only used by `docker` services; run with `sh -c`. */
  startupCommand: string;
  /** Port inside a `docker` service's container the host port maps to. */
  containerPort: number;
  /** Default exposure of servers created from this template. */
  exposure: Exposure;
  /** Connection details of database templates. */
  connection?: {
    scheme: ConnectionScheme;
    user?: string;
    database?: string;
  };
  resources: ServiceResources;
  env: Record<string, string>;
};

/** A TOML file on disk that fails to parse or validate. */
export type InvalidService = {
  key: string;
  error: string;
};

export type ServicesResponse = {
  services: ServiceDefinition[];
  invalid: InvalidService[];
};

export type ServiceSourceResponse = {
  key: string;
  source: string;
  service?: ServiceDefinition;
  error?: string;
};

/** Raw version list proxied from a service's JAR API. */
export type ServiceVersionsResponse = {
  software: string;
  versions: Array<
    | string
    | {
        version?: string;
        build?: string;
        downloadUrl?: string;
        [key: string]: unknown;
      }
  >;
};

/** An administrator-managed group of service definitions. */
export type Collection = {
  id: number;
  name: string;
  description: string;
  createdBy: number;
  createdAt: number;
  /** Member service keys; a key may name a file that no longer exists. */
  services: string[];
};

export type CollectionsResponse = {
  collections: Collection[];
};
