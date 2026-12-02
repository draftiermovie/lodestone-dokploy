import type { ServerKind, ServiceDefinition } from "@/lib/types";

export const kindLabels: Record<ServerKind, string> = {
  minecraft: "Minecraft",
  docker: "Docker",
  blank: "Blank",
  database: "Database",
};

/** Default JAR API used by Minecraft-style service definitions. */
export const DEFAULT_JAR_API = "https://mcutils.com/api/server-jars";

/** One-line description of what a service runs, e.g. "Minecraft · Paper". */
export function serviceSummary(service: ServiceDefinition) {
  if (service.kind === "minecraft") {
    const platform = service.software || "server";
    return `${kindLabels.minecraft} · ${platform}`;
  }
  if (service.kind === "docker") {
    return `${kindLabels.docker} · ${service.image}`;
  }
  return kindLabels[service.kind];
}

/**
 * One-line form of a service validation error. TOML parse errors span several
 * lines (position, snippet, caret, reason); keep the position and the reason.
 */
export function shortServiceError(error: string) {
  const lines = error
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
  if (lines.length <= 1) return lines[0] ?? error;
  return `${lines[0]}: ${lines[lines.length - 1]}`;
}

/** Starting point for a new service definition in the TOML editor. */
export const SERVICE_TEMPLATE = `# Service definition ("egg"). The file name is the service key.
name = "My service"
description = ""

# Where to download the server JAR. Versions are chosen when creating a server.
jar_api = "https://mcutils.com/api/server-jars"

# Platform key used by the JAR API, e.g. paper, purpur, velocity, fabric.
software = "paper"

# Optional limits; 0 or omitted uses the runtime default.
[resources]
memory_mb = 2048   # 128-16384
cpu_cores = 2      # 1-32
pids_limit = 512   # 64-4096

# Optional extra environment variables for the container.
[env]
# DIFFICULTY = "normal"
`;

/** Fields edited by the visual service creator. */
export type ServiceDraft = {
  name: string;
  description: string;
  jarApi: string;
  software: string;
  memoryMb: number;
  cpuCores: number;
  pidsLimit: number;
  /**
   * Raw body of the `[env]` table. The visual form does not edit it, but it
   * must survive switching between the visual and TOML views.
   */
  env: string;
};

/** Escape a value for a TOML basic (double-quoted) string. */
function tomlString(value: string) {
  let out = "";
  for (const char of value) {
    const code = char.codePointAt(0) ?? 0;
    if (char === "\\") out += "\\\\";
    else if (char === '"') out += '\\"';
    else if (char === "\n") out += "\\n";
    else if (char === "\r") out += "\\r";
    else if (char === "\t") out += "\\t";
    else if (code < 0x20 || code === 0x7f)
      out += `\\u${code.toString(16).padStart(4, "0")}`;
    else out += char;
  }
  return `"${out}"`;
}

/** Decode the escapes of a TOML basic string body in a single pass. */
function unescapeTomlString(value: string) {
  const simple: Record<string, string> = {
    b: "\b",
    t: "\t",
    n: "\n",
    f: "\f",
    r: "\r",
    '"': '"',
    "\\": "\\",
  };
  return value.replace(
    /\\(u[0-9a-fA-F]{4}|U[0-9a-fA-F]{8}|.)/g,
    (match, sequence: string) => {
      if (sequence.length > 1) {
        const code = Number.parseInt(sequence.slice(1), 16);
        return code <= 0x10ffff ? String.fromCodePoint(code) : match;
      }
      return simple[sequence] ?? match;
    },
  );
}

/** Convert the visual form into a TOML definition. */
export function draftToToml(draft: ServiceDraft): string {
  return [
    `# Service definition ("egg"). The file name is the service key.`,
    `name = ${tomlString(draft.name)}`,
    `description = ${tomlString(draft.description)}`,
    "",
    "# Where to download the server JAR. Versions are chosen when creating a server.",
    `jar_api = ${tomlString(draft.jarApi || DEFAULT_JAR_API)}`,
    "",
    "# Platform key used by the JAR API, e.g. paper, purpur, velocity, fabric.",
    `software = ${tomlString(draft.software)}`,
    "",
    "[resources]",
    `memory_mb = ${draft.memoryMb}`,
    `cpu_cores = ${draft.cpuCores}`,
    `pids_limit = ${draft.pidsLimit}`,
    "",
    "[env]",
    draft.env.trim(),
    "",
  ].join("\n");
}

/** Read the fields we understand back out of a TOML definition. */
export function tomlToDraft(source: string): ServiceDraft {
  const value = (key: string) => {
    const match = source.match(
      new RegExp(`^${key}\\s*=\\s*"([^"\\\\]*(?:\\\\.[^"\\\\]*)*)"`, "m"),
    );
    if (!match) return "";
    return unescapeTomlString(match[1]);
  };
  // Everything between the `[env]` header and the next table header.
  const envLines: string[] = [];
  let inEnv = false;
  for (const line of source.split(/\r?\n/)) {
    const header = line.match(/^\s*\[\s*([^\]]+?)\s*\]\s*(?:#.*)?$/);
    if (header) inEnv = header[1] === "env";
    else if (inEnv) envLines.push(line);
  }
  const number = (key: string) => {
    const match = source.match(new RegExp(`^${key}\\s*=\\s*(\\d+)`, "m"));
    return match ? Number(match[1]) : 0;
  };
  return {
    name: value("name"),
    description: value("description"),
    jarApi: value("jar_api") || DEFAULT_JAR_API,
    software: value("software") || "paper",
    memoryMb: number("memory_mb"),
    cpuCores: number("cpu_cores"),
    pidsLimit: number("pids_limit"),
    env: envLines.join("\n").trim(),
  };
}
