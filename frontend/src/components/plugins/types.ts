/** Shared shapes for the server-scoped plugin API. */

export type PluginSource = "modrinth" | "spigot";
export type PluginSourceFilter = "all" | PluginSource;

export type ManagedPlugin = {
  file: string;
  name: string;
  slug: string | null;
  source: PluginSource | "external";
  version: string | null;
  author: string | null;
  icon: string | null;
  downloads: number | null;
  managed: boolean;
};

export type PluginResult = {
  id: string;
  source: PluginSource;
  name: string;
  slug: string;
  icon: string | null;
  author: string;
  description: string;
  downloads: number;
  gameVersions: string[];
  loaders: string[];
};

export type PluginsResponse = { plugins: ManagedPlugin[] };

export type PluginSearchResponse = {
  results: PluginResult[];
  total: number;
};

export type PluginInstallResponse = { plugin: ManagedPlugin };

/** A managed plugin with a newer release on its registry. */
export type PluginUpdate = {
  file: string;
  name: string;
  source: PluginSource;
  current: string | null;
  latest: string | null;
};

export type PluginUpdatesResponse = {
  updates: PluginUpdate[];
  checked: number;
  /** Plugins whose registry could not be reached. */
  errors?: string[];
};
