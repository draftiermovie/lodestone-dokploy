"use client";

import {
  HistoryIcon,
  LoaderCircleIcon,
  RotateLeft01Icon,
  XIcon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import { useCallback, useEffect, useState } from "react";
import { CodeDiff } from "@/components/lazy-code-editor";
import { InlineError } from "@/components/state-views";
import { Button } from "@/components/ui/button";
import { errorMessage, filesUrl } from "@/lib/files";
import type {
  FileContentResponse,
  FileHistoryResponse,
  FileVersion,
} from "@/lib/types";
import { cn } from "@/lib/utils";

function formatSize(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MiB`;
}

function formatWhen(ms: number) {
  const seconds = Math.round((Date.now() - ms) / 1000);
  if (seconds < 60) return "just now";
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `${hours} h ago`;
  return new Date(ms).toLocaleString([], {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

/**
 * Earlier versions of a file, compared side by side with the current text.
 * Restoring puts the old text back and saves it, so the version it replaces
 * is kept in the history too.
 */
export function FileHistory({
  serverId,
  path,
  current,
  canRestore,
  onRestore,
  onClose,
}: {
  serverId: number;
  path: string;
  /** The editor's current text (including unsaved edits). */
  current: string;
  canRestore: boolean;
  /** Replace the file with `content` and save; resolves to success. */
  onRestore: (content: string) => Promise<boolean>;
  onClose: () => void;
}) {
  const [versions, setVersions] = useState<FileVersion[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<FileVersion | null>(null);
  const [content, setContent] = useState<string | null>(null);
  const [loadingContent, setLoadingContent] = useState(false);
  const [restoring, setRestoring] = useState(false);

  const load = useCallback(async () => {
    try {
      const response = await fetch(filesUrl(serverId, "/history", { path }), {
        cache: "no-store",
      });
      if (!response.ok) {
        throw new Error(
          await errorMessage(response, "Could not load the history."),
        );
      }
      const data = (await response.json()) as FileHistoryResponse;
      setVersions(data.versions);
      setSelected((current) => current ?? data.versions[0] ?? null);
      setError(null);
    } catch (cause) {
      setError(
        cause instanceof Error ? cause.message : "Could not load the history.",
      );
    }
  }, [path, serverId]);

  useEffect(() => {
    setVersions(null);
    setSelected(null);
    void load();
  }, [load]);

  useEffect(() => {
    if (!selected) {
      setContent(null);
      return;
    }
    let cancelled = false;
    setLoadingContent(true);
    fetch(
      filesUrl(serverId, "/history/content", { path, version: selected.id }),
      { cache: "no-store" },
    )
      .then(async (response) => {
        if (!response.ok) {
          throw new Error(
            await errorMessage(response, "Could not open this version."),
          );
        }
        return ((await response.json()) as FileContentResponse).content;
      })
      .then((text) => {
        if (!cancelled) setContent(text);
      })
      .catch((cause: unknown) => {
        if (!cancelled) {
          setError(
            cause instanceof Error
              ? cause.message
              : "Could not open this version.",
          );
        }
      })
      .finally(() => {
        if (!cancelled) setLoadingContent(false);
      });
    return () => {
      cancelled = true;
    };
  }, [path, selected, serverId]);

  async function restore() {
    if (content === null) return;
    setRestoring(true);
    const ok = await onRestore(content);
    setRestoring(false);
    if (ok) {
      setSelected(null);
      await load();
    }
  }

  return (
    <section
      aria-label="File history"
      className="absolute inset-0 z-20 flex min-h-0 flex-col bg-background"
    >
      <header className="flex shrink-0 flex-wrap items-center gap-2 border-b px-3 py-2">
        <HugeiconsIcon
          icon={HistoryIcon}
          className="size-4 text-muted-foreground"
        />
        <h2 className="text-sm font-medium">History</h2>
        <p className="min-w-0 flex-1 truncate text-xs text-muted-foreground">
          {selected
            ? `Red: version from ${formatWhen(selected.savedAt)} · Green: current text`
            : "Earlier versions are kept each time the file is saved (last 10, files up to 1 MiB)."}
        </p>
        {selected && canRestore && (
          <Button
            size="sm"
            disabled={content === null || restoring}
            onClick={() => void restore()}
          >
            <HugeiconsIcon
              icon={restoring ? LoaderCircleIcon : RotateLeft01Icon}
              className={cn(
                "size-3.5",
                restoring && "animate-spin motion-reduce:animate-none",
              )}
            />
            Restore this version
          </Button>
        )}
        <Button
          size="icon"
          variant="ghost"
          className="size-7"
          aria-label="Close history"
          onClick={onClose}
        >
          <HugeiconsIcon icon={XIcon} className="size-4" />
        </Button>
      </header>

      <div className="flex min-h-0 flex-1 flex-col md:flex-row">
        <nav
          aria-label="Versions"
          className="max-h-40 shrink-0 overflow-y-auto border-b md:max-h-none md:w-60 md:border-r md:border-b-0"
        >
          {error && <InlineError className="m-2" message={error} />}
          {versions === null ? (
            <p className="p-3 text-xs text-muted-foreground">Loading…</p>
          ) : versions.length === 0 ? (
            <p className="p-3 text-xs leading-5 text-muted-foreground">
              No earlier versions yet. One is kept every time this file is
              saved.
            </p>
          ) : (
            <ul className="p-1">
              {versions.map((version) => (
                <li key={version.id}>
                  <button
                    type="button"
                    aria-current={selected?.id === version.id}
                    onClick={() => setSelected(version)}
                    className={cn(
                      "flex w-full items-baseline justify-between gap-2 rounded-md px-2.5 py-2 text-left text-sm outline-none hover:bg-accent/60 focus-visible:ring-3 focus-visible:ring-ring/50",
                      selected?.id === version.id &&
                        "bg-accent font-medium text-foreground",
                    )}
                  >
                    <span title={new Date(version.savedAt).toLocaleString()}>
                      {formatWhen(version.savedAt)}
                    </span>
                    <span className="text-xs text-muted-foreground tabular-nums">
                      {formatSize(version.size)}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </nav>
        <div className="relative min-h-0 flex-1">
          {selected && content !== null && !loadingContent ? (
            <CodeDiff path={path} original={content} modified={current} />
          ) : (
            <div className="grid h-full place-items-center p-6 text-center text-sm text-muted-foreground">
              {loadingContent ? (
                <HugeiconsIcon
                  icon={LoaderCircleIcon}
                  className="size-5 animate-spin motion-reduce:animate-none"
                />
              ) : (
                "Choose a version to compare it with the current text."
              )}
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
