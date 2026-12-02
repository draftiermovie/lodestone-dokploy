"use client";

import {
  ChevronRightIcon,
  FileCodeIcon,
  Folder01Icon,
  FolderOpenIcon,
  RefreshCwIcon,
  TriangleAlertIcon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import { type ReactNode, useCallback, useEffect, useState } from "react";
import { useFileEditor } from "@/components/file-editor-provider";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import {
  cachedListing,
  clearFileCache,
  setCachedListing,
} from "@/lib/file-cache";
import { errorMessage, filesUrl, joinPath, parentPath } from "@/lib/files";
import type { FileEntry, FileListResponse } from "@/lib/types";
import { cn } from "@/lib/utils";

type FolderState = {
  entries: FileEntry[];
  status: "loading" | "ready" | "error";
  error?: string;
};

/** Map file extensions to a subtle color for the icon. */
const fileColors: Record<string, string> = {
  yml: "text-emerald-600 dark:text-emerald-400",
  yaml: "text-emerald-600 dark:text-emerald-400",
  json: "text-amber-600 dark:text-amber-400",
  properties: "text-violet-600 dark:text-violet-400",
  conf: "text-sky-600 dark:text-sky-400",
  cfg: "text-sky-600 dark:text-sky-400",
  toml: "text-sky-600 dark:text-sky-400",
  sk: "text-pink-600 dark:text-pink-400",
  txt: "text-muted-foreground",
  md: "text-muted-foreground",
};

function iconColor(name: string) {
  const ext = name.split(".").pop()?.toLowerCase();
  return ext ? fileColors[ext] : undefined;
}

export function FileTree({ serverId }: { serverId: number }) {
  const { activePath, openFile } = useFileEditor();
  const [folders, setFolders] = useState<Record<string, FolderState>>({});
  const [expanded, setExpanded] = useState<Set<string>>(new Set([""]));
  const [collapsed, setCollapsed] = useState(false);

  const load = useCallback(
    async (path: string) => {
      const cached = cachedListing(serverId, path);
      setFolders((previous) => ({
        ...previous,
        [path]: {
          entries: cached?.entries ?? previous[path]?.entries ?? [],
          status: cached ? "ready" : "loading",
        },
      }));
      // Fresh entries need no request at all; stale ones revalidate silently.
      if (cached && !cached.stale) return;
      try {
        const response = await fetch(filesUrl(serverId, "", { path }));
        if (!response.ok) {
          throw new Error(
            await errorMessage(response, "Could not load this folder."),
          );
        }
        const data = (await response.json()) as FileListResponse;
        setCachedListing(serverId, path, data.entries);
        setFolders((previous) => ({
          ...previous,
          [path]: { entries: data.entries, status: "ready" },
        }));
      } catch (cause) {
        setFolders((previous) => ({
          ...previous,
          [path]: {
            entries: previous[path]?.entries ?? [],
            status: "error",
            error:
              cause instanceof Error
                ? cause.message
                : "Could not load this folder.",
          },
        }));
      }
    },
    [serverId],
  );

  useEffect(() => {
    void load("");
  }, [load]);

  // Reveal the active file when arriving at a deep URL directly.
  useEffect(() => {
    if (!activePath) return;
    const parents: string[] = [];
    let current = parentPath(activePath);
    while (current) {
      parents.unshift(current);
      current = parentPath(current);
    }
    setExpanded((previous) => {
      const next = new Set(previous);
      for (const parent of parents) next.add(parent);
      next.add("");
      return next;
    });
    for (const parent of parents) {
      if (!folders[parent]) void load(parent);
    }
  }, [activePath, load, folders]);

  function toggle(path: string) {
    const opening = !expanded.has(path);
    setExpanded((previous) => {
      const next = new Set(previous);
      if (opening) next.add(path);
      else next.delete(path);
      return next;
    });
    if (opening && !folders[path]) void load(path);
  }

  function row(entry: FileEntry, parent: string, depth: number): ReactNode {
    const path = joinPath(parent, entry.name);
    const isFolder = entry.kind === "directory";
    const isExpanded = expanded.has(path);
    const active = !isFolder && activePath === path;
    const color = iconColor(entry.name);
    // Non-navigable entries (symlinks, special files) must not look or act
    // clickable — render them as plain rows instead of focusable dead buttons.
    const interactive = entry.kind !== "other";
    const rowClass = cn(
      "group relative flex min-h-9 w-full items-center gap-2 rounded-md py-1.5 pr-2 text-left text-[13px]",
      interactive
        ? "cursor-pointer outline-none transition-colors hover:bg-accent/60 focus-visible:ring-3 focus-visible:ring-ring/50"
        : "cursor-default opacity-60 select-none",
      active
        ? "bg-accent font-medium text-foreground"
        : "text-muted-foreground",
    );
    const content = (
      <>
        {/* Active file indicator bar */}
        {active && (
          <span className="absolute inset-y-1 left-0 w-0.5 rounded-full bg-[var(--lodestone-clay)]" />
        )}
        <span
          style={{ paddingLeft: `${depth * 14 + 8}px` }}
          className="flex items-center gap-2 min-w-0 flex-1"
        >
          {isFolder ? (
            <HugeiconsIcon
              icon={ChevronRightIcon}
              className={cn(
                "size-3.5 shrink-0 text-muted-foreground/60 transition-transform motion-reduce:transition-none",
                isExpanded && "rotate-90",
              )}
            />
          ) : (
            <span className="size-3.5 shrink-0" />
          )}
          {isFolder ? (
            isExpanded ? (
              <HugeiconsIcon
                icon={FolderOpenIcon}
                className="size-4 shrink-0 fill-amber-500/10 text-amber-600 dark:text-amber-400"
              />
            ) : (
              <HugeiconsIcon
                icon={Folder01Icon}
                className="size-4 shrink-0 fill-amber-500/10 text-amber-600 dark:text-amber-400"
              />
            )
          ) : (
            <HugeiconsIcon
              icon={FileCodeIcon}
              className={cn(
                "size-4 shrink-0",
                color ?? "text-muted-foreground",
              )}
            />
          )}
          <span className="truncate">{entry.name}</span>
        </span>
      </>
    );

    return (
      <li key={path}>
        {interactive ? (
          <Button
            type="button"
            variant="ghost"
            onClick={() => {
              if (isFolder) toggle(path);
              else openFile(path);
            }}
            aria-expanded={isFolder ? isExpanded : undefined}
            aria-current={active ? "page" : undefined}
            title={path}
            className={rowClass}
          >
            {content}
          </Button>
        ) : (
          <div title={path} className={rowClass}>
            {content}
          </div>
        )}
        {isFolder && isExpanded && children(path, depth + 1)}
      </li>
    );
  }

  function children(path: string, depth: number): ReactNode {
    const folder = folders[path];
    if (!folder || folder.status === "loading") {
      return (
        <ul className="space-y-0.5" aria-hidden>
          {[0, 1, 2].map((index) => (
            <li
              key={index}
              className="py-1 pr-2"
              style={{ paddingLeft: `${depth * 14 + 24}px` }}
            >
              <Skeleton className="h-3 w-24" />
            </li>
          ))}
        </ul>
      );
    }
    if (folder.status === "error") {
      return (
        <p
          className="flex items-center gap-1.5 py-1 text-xs text-destructive"
          style={{ paddingLeft: `${depth * 14 + 24}px` }}
        >
          <HugeiconsIcon
            icon={TriangleAlertIcon}
            className="size-3.5 shrink-0"
          />
          {folder.error}
        </p>
      );
    }
    if (folder.entries.length === 0) {
      return (
        <p
          className="py-1 text-xs text-muted-foreground italic"
          style={{ paddingLeft: `${depth * 14 + 24}px` }}
        >
          Empty folder
        </p>
      );
    }
    return (
      <ul className="space-y-0.5">
        {folder.entries.map((entry) => row(entry, path, depth))}
      </ul>
    );
  }

  if (collapsed) {
    return (
      <aside
        aria-label="Server files"
        className="hidden md:flex md:w-12 md:shrink-0 md:flex-col md:items-center md:border-r md:bg-muted/30 md:py-3"
      >
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="size-8"
          onClick={() => setCollapsed(false)}
          aria-label="Expand file explorer"
          title="Expand explorer"
        >
          <HugeiconsIcon icon={ChevronRightIcon} className="size-4" />
        </Button>
      </aside>
    );
  }

  return (
    <aside
      aria-label="Server files"
      className="flex min-h-0 flex-col border-b bg-muted/30 md:w-64 md:shrink-0 md:border-b-0 md:border-r"
    >
      {/* Header */}
      <div className="flex h-11 shrink-0 items-center justify-between border-b bg-muted/20 px-3">
        <h2 className="text-xs font-semibold tracking-wide text-foreground uppercase">
          Explorer
        </h2>
        <div className="flex items-center gap-1">
          <Button
            type="button"
            variant="ghost"
            size="icon"
            className="size-7"
            aria-label="Refresh file tree"
            title="Refresh"
            onClick={() => {
              clearFileCache(serverId);
              void load("");
            }}
          >
            <HugeiconsIcon icon={RefreshCwIcon} className="size-3.5" />
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="icon"
            className="size-7"
            onClick={() => setCollapsed(true)}
            aria-label="Collapse file explorer"
            title="Collapse explorer"
          >
            <HugeiconsIcon
              icon={ChevronRightIcon}
              className="size-4 rotate-180"
            />
          </Button>
        </div>
      </div>
      {/* Tree */}
      <div className="min-h-0 flex-1 overflow-auto py-2 pr-1.5 pl-1">
        {children("", 0)}
      </div>
      {/* Footer */}
      <div className="shrink-0 border-t bg-card px-3 py-2">
        <p className="text-[11px] text-muted-foreground tabular-nums">
          {Object.values(folders)
            .filter((f) => f.status === "ready")
            .reduce((sum, f) => sum + f.entries.length, 0)}{" "}
          items
        </p>
      </div>
    </aside>
  );
}
