"use client";

import {
  FileCodeIcon,
  Folder01Icon,
  LoaderCircleIcon,
  Search01Icon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import { useEffect, useMemo, useState } from "react";
import { CodeEditor } from "@/components/lazy-code-editor";
import { InlineError } from "@/components/state-views";
import { Input } from "@/components/ui/input";
import { errorMessage, filesUrl } from "@/lib/files";
import { cn } from "@/lib/utils";

type ArchiveEntry = { name: string; size: number; directory: boolean };
type ArchiveResponse = {
  path: string;
  entries: ArchiveEntry[];
  truncated: boolean;
};
type EntryContent = { content: string };

/** Descriptor files opened first, in this order, when present. */
const PREFERRED = [
  "plugin.yml",
  "paper-plugin.yml",
  "bungee.yml",
  "velocity-plugin.json",
  "fabric.mod.json",
  "META-INF/mods.toml",
  "META-INF/neoforge.mods.toml",
  "pack.mcmeta",
  "META-INF/MANIFEST.MF",
];

/** Extensions that are worth opening as text inside an archive. */
const TEXT =
  /\.(ya?ml|json|mcmeta|toml|properties|txt|md|mf|cfg|conf|sk|xml|lang|ini|csv|sql|js|ts)$/i;

function formatSize(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MiB`;
}

/** Read-only browser for the files inside a .zip or .jar. */
export function ArchiveViewer({
  serverId,
  path,
}: {
  serverId: number;
  path: string;
}) {
  const [entries, setEntries] = useState<ArchiveEntry[] | null>(null);
  const [truncated, setTruncated] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
  const [content, setContent] = useState<string | null>(null);
  const [contentError, setContentError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    let cancelled = false;
    setEntries(null);
    setSelected(null);
    setError(null);
    fetch(filesUrl(serverId, "/archive", { path }), { cache: "no-store" })
      .then(async (response) => {
        if (!response.ok) {
          throw new Error(
            await errorMessage(response, "Could not open the archive."),
          );
        }
        return (await response.json()) as ArchiveResponse;
      })
      .then((data) => {
        if (cancelled) return;
        setEntries(data.entries);
        setTruncated(data.truncated);
        const names = new Set(data.entries.map((entry) => entry.name));
        setSelected(PREFERRED.find((name) => names.has(name)) ?? null);
      })
      .catch((cause: unknown) => {
        if (!cancelled) {
          setError(
            cause instanceof Error
              ? cause.message
              : "Could not open the archive.",
          );
        }
      });
    return () => {
      cancelled = true;
    };
  }, [path, serverId]);

  useEffect(() => {
    setContent(null);
    setContentError(null);
    if (!selected) return;
    let cancelled = false;
    setLoading(true);
    fetch(filesUrl(serverId, "/archive/entry", { path, entry: selected }), {
      cache: "no-store",
    })
      .then(async (response) => {
        if (!response.ok) {
          throw new Error(
            await errorMessage(response, "Could not open this file."),
          );
        }
        return ((await response.json()) as EntryContent).content;
      })
      .then((text) => {
        if (!cancelled) setContent(text);
      })
      .catch((cause: unknown) => {
        if (!cancelled) {
          setContentError(
            cause instanceof Error
              ? cause.message
              : "Could not open this file.",
          );
        }
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [path, selected, serverId]);

  const visible = useMemo(() => {
    const needle = query.trim().toLowerCase();
    const files = (entries ?? []).filter((entry) => !entry.directory);
    return needle
      ? files.filter((entry) => entry.name.toLowerCase().includes(needle))
      : files;
  }, [entries, query]);

  if (error) {
    return (
      <div className="grid h-full place-items-center p-6">
        <InlineError message={error} className="max-w-md" />
      </div>
    );
  }
  if (!entries) {
    return (
      <div className="grid h-full place-items-center text-sm text-muted-foreground">
        <HugeiconsIcon
          icon={LoaderCircleIcon}
          className="size-5 animate-spin motion-reduce:animate-none"
        />
      </div>
    );
  }

  return (
    <div className="flex h-full min-h-0 flex-col md:flex-row">
      <nav
        aria-label="Files in the archive"
        className="flex max-h-56 min-h-0 shrink-0 flex-col border-b md:max-h-none md:w-72 md:border-r md:border-b-0"
      >
        <div className="relative border-b p-2">
          <HugeiconsIcon
            icon={Search01Icon}
            className="pointer-events-none absolute top-1/2 left-4 size-3.5 -translate-y-1/2 text-muted-foreground"
          />
          <Input
            type="search"
            aria-label="Filter files in the archive"
            placeholder={`Filter ${visible.length} files`}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            className="h-8 pl-7 text-xs"
          />
        </div>
        <ul className="min-h-0 flex-1 overflow-y-auto p-1 text-[13px]">
          {visible.map((entry) => {
            const textual = TEXT.test(entry.name);
            const folder = entry.name.includes("/")
              ? entry.name.slice(0, entry.name.lastIndexOf("/") + 1)
              : "";
            const base = entry.name.slice(folder.length);
            return (
              <li key={entry.name}>
                <button
                  type="button"
                  onClick={() => setSelected(entry.name)}
                  aria-current={selected === entry.name}
                  title={entry.name}
                  className={cn(
                    "flex w-full items-center gap-2 rounded-md px-2 py-1 text-left outline-none hover:bg-accent/60 focus-visible:ring-3 focus-visible:ring-ring/50",
                    selected === entry.name && "bg-accent",
                    !textual && "text-muted-foreground",
                  )}
                >
                  <HugeiconsIcon
                    icon={textual ? FileCodeIcon : Folder01Icon}
                    className={cn(
                      "size-3.5 shrink-0",
                      textual ? "text-[var(--lodestone-clay)]" : "opacity-0",
                    )}
                  />
                  <span className="min-w-0 flex-1 truncate">
                    {folder && (
                      <span className="text-muted-foreground">{folder}</span>
                    )}
                    {base}
                  </span>
                  <span className="shrink-0 text-[11px] text-muted-foreground tabular-nums">
                    {formatSize(entry.size)}
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
        {truncated && (
          <p className="border-t px-3 py-1.5 text-[11px] text-muted-foreground">
            Only the first 10,000 entries are listed.
          </p>
        )}
      </nav>
      <div className="relative min-h-0 flex-1">
        {selected && content !== null ? (
          <CodeEditor
            key={selected}
            path={`${path}/${selected}`}
            value={content}
            onChange={() => {}}
            onSave={() => {}}
            readOnly
          />
        ) : (
          <div className="grid h-full place-items-center p-6 text-center text-sm text-muted-foreground">
            {loading ? (
              <HugeiconsIcon
                icon={LoaderCircleIcon}
                className="size-5 animate-spin motion-reduce:animate-none"
              />
            ) : contentError ? (
              <InlineError message={contentError} className="max-w-md" />
            ) : (
              <span>
                Choose a file to view it. Archives are read-only here; download
                the archive to change it.
              </span>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
