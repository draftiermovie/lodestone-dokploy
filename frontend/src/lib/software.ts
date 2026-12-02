import type { ServerSoftware } from "@/lib/types";

/** Server software offered when creating a server, in display order. */
export const softwareOptions: {
  value: ServerSoftware;
  label: string;
  description: string;
}[] = [
  {
    value: "vanilla",
    label: "Vanilla",
    description: "The official server from Mojang",
  },
  {
    value: "paper",
    label: "Paper",
    description: "Faster, runs Bukkit and Paper plugins",
  },
  {
    value: "purpur",
    label: "Purpur",
    description: "Paper with extra gameplay settings",
  },
  { value: "fabric", label: "Fabric", description: "Lightweight mod loader" },
  { value: "forge", label: "Forge", description: "The classic mod loader" },
  {
    value: "neoforge",
    label: "NeoForge",
    description: "Modern fork of Forge",
  },
];

export function softwareLabel(software: ServerSoftware) {
  return (
    softwareOptions.find((option) => option.value === software)?.label ??
    software
  );
}

const ENGINE_NAMES: Record<string, string> = {
  postgresql: "PostgreSQL",
  mysql: "MySQL",
  mariadb: "MariaDB",
  mongodb: "MongoDB",
  redis: "Redis",
  valkey: "Valkey",
};

/** What a server runs, e.g. "Paper", "PostgreSQL 17" or a Docker image. */
export function runtimeLabel(server: {
  kind: string;
  software: string;
  image?: string;
  version?: string;
}) {
  if (server.kind === "blank") return "Project";
  if (server.kind === "docker") return server.image ?? "Docker";
  if (server.kind === "database") {
    const name = ENGINE_NAMES[server.software] ?? server.software;
    return server.version ? `${name} ${server.version}` : name;
  }
  return softwareLabel(server.software as ServerSoftware);
}
