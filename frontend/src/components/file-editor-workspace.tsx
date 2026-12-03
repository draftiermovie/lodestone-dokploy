"use client";

import {
  Alert02Icon,
  CheckmarkCircle02Icon,
  Download01Icon,
  FileCodeIcon,
  HistoryIcon,
  LoaderCircleIcon,
  RotateCwIcon,
  SaveIcon,
  TriangleAlertIcon,
  XIcon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  type KeyboardEvent,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { toast } from "sonner";
import { ArchiveViewer } from "@/components/archive-viewer";
import type { EditorMarker } from "@/components/code-editor";
import { useFileEditor } from "@/components/file-editor-provider";
import { FileHistory } from "@/components/file-history";
import { FileTree } from "@/components/file-tree";
import { CodeEditor } from "@/components/lazy-code-editor";
import { Button } from "@/components/ui/button";
import { fileName } from "@/lib/editor";
import { errorMessage } from "@/lib/files";
import type { SkriptReloadResponse } from "@/lib/types";
import { cn } from "@/lib/utils";

/** Set when arrow keys move between tabs so the new route can restore focus. */
let pendingTabFocus = false;

/** Scripts Skript loads live here; only they can be reloaded. */
function isSkriptScript(path: string) {
  return /^plugins\/skript\/scripts\/.+\.sk$/i.test(path);
}

/** Shared empty list, so files without problems keep a stable prop. */
const NO_MARKERS: EditorMarker[] = [];

type ReloadState =
  | { status: "running" }
  | { status: "done"; result: SkriptReloadResponse }
  | { status: "failed"; error: string };

export function FileEditorWorkspace({
  serverId,
  path,
}: {
  serverId: number;
  path: string;
}) {
  const {
    tabs,
    files,
    canWrite,
    switchTab,
    closeTab,
    save,
    saveAsync,
    retry,
    download,
    updateContent,
    canCommand,
    serverKind,
  } = useFileEditor();
  const [reloads, setReloads] = useState<Record<string, ReloadState>>({});
  /** The file whose history is open, if any. */
  const [historyPath, setHistoryPath] = useState<string | null>(null);
  // The file a "jump to line" belongs to, so it never moves another tab.
  const [reveal, setReveal] = useState<{
    path: string;
    line: number;
    nonce: number;
  } | null>(null);
  const canReload =
    serverKind === "minecraft" && canCommand && isSkriptScript(path);
  const reload = reloads[path];

  const reloadScript = useCallback(async () => {
    const target = path;
    if (files[target]?.dirty && !(await saveAsync(target))) {
      toast.error("Save the script before reloading it.");
      return;
    }
    setReloads((current) => ({ ...current, [target]: { status: "running" } }));
    try {
      const response = await fetch(`/v0/servers/${serverId}/skript/reload`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ path: target }),
      });
      if (!response.ok) {
        throw new Error(
          await errorMessage(response, "Could not reload the script."),
        );
      }
      const result = (await response.json()) as SkriptReloadResponse;
      setReloads((current) => ({
        ...current,
        [target]: { status: "done", result },
      }));
      const errors = result.problems.filter((p) => p.severity === "error");
      if (!result.finished) {
        toast.message(`Sent the reload for ${result.script}`, {
          description: "Skript did not report a result; see the panel below.",
        });
      } else if (errors.length > 0) {
        toast.error(
          `${result.script}: ${errors.length} error${errors.length === 1 ? "" : "s"}`,
        );
      } else {
        toast.success(`Reloaded ${result.script}`);
      }
    } catch (cause) {
      const error =
        cause instanceof Error ? cause.message : "Could not reload the script.";
      setReloads((current) => ({
        ...current,
        [target]: { status: "failed", error },
      }));
      toast.error(error);
    }
  }, [files, path, saveAsync, serverId]);

  // Computed once per reload result: a new array on every render would make
  // the editor re-apply markers at their original lines after each edit.
  const markersByPath = useMemo(() => {
    const result: Record<string, EditorMarker[]> = {};
    for (const [target, state] of Object.entries(reloads)) {
      if (state.status !== "done") continue;
      result[target] = state.result.problems.flatMap((problem) =>
        problem.line
          ? [
              {
                line: problem.line,
                message: problem.code
                  ? `${problem.message}\n\n${problem.code}`
                  : problem.message,
                severity: problem.severity,
              },
            ]
          : [],
      );
    }
    return result;
  }, [reloads]);
  const tablistRef = useRef<HTMLDivElement>(null);
  const editorAreaRef = useRef<HTMLDivElement>(null);
  const file = files[path];

  useEffect(() => {
    if (!path) return;
    const active = tablistRef.current?.querySelector('[aria-selected="true"]');
    active?.scrollIntoView({ block: "nearest", inline: "nearest" });
    // A client-side route change keeps the outgoing tree hidden in the DOM
    // briefly; move focus into the newly active tab once it commits.
    if (pendingTabFocus) {
      pendingTabFocus = false;
      tablistRef.current
        ?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]')
        ?.focus();
    }
  }, [path]);

  const handleTabKeys = useCallback(
    (event: KeyboardEvent<HTMLDivElement>) => {
      if (
        event.key !== "ArrowLeft" &&
        event.key !== "ArrowRight" &&
        event.key !== "Home" &&
        event.key !== "End"
      ) {
        return;
      }
      event.preventDefault();
      const index = tabs.indexOf(path);
      const next =
        event.key === "Home"
          ? 0
          : event.key === "End"
            ? tabs.length - 1
            : event.key === "ArrowLeft"
              ? (index - 1 + tabs.length) % tabs.length
              : (index + 1) % tabs.length;
      const target = tabs[next];
      if (!target) return;
      pendingTabFocus = true;
      switchTab(target);
    },
    [path, switchTab, tabs],
  );

  return (
    <section
      aria-label="File editor"
      className="flex h-full min-h-0 w-full flex-col overflow-hidden bg-background"
    >
      {/* Tab strip */}
      <div
        ref={tablistRef}
        role="tablist"
        aria-label="Open files"
        onKeyDown={handleTabKeys}
        className="flex h-10 shrink-0 items-stretch gap-0.5 overflow-x-auto border-b bg-muted/20 px-1.5"
      >
        {tabs.map((tab) => {
          const entry = files[tab];
          const active = tab === path;
          return (
            <div
              key={tab}
              role="presentation"
              className={cn(
                "group relative flex shrink-0 items-center",
                active
                  ? "bg-card text-foreground"
                  : "text-muted-foreground hover:bg-accent/50",
              )}
            >
              {/* Active tab top accent */}
              {active && (
                <span className="absolute inset-x-2 top-0 h-0.5 rounded-full bg-[var(--lodestone-clay)]" />
              )}
              <Button
                type="button"
                variant="ghost"
                role="tab"
                id={`editor-tab-${encodeURIComponent(tab)}`}
                aria-controls={`editor-panel-${encodeURIComponent(tab)}`}
                aria-selected={active}
                tabIndex={active ? 0 : -1}
                title={tab}
                onClick={() => switchTab(tab)}
                className="h-full min-w-0 cursor-pointer gap-2 rounded-none py-1.5 pl-3 pr-1 text-[13px] focus-visible:ring-inset"
              >
                <HugeiconsIcon
                  icon={FileCodeIcon}
                  className={cn(
                    "size-3.5 shrink-0",
                    active
                      ? "text-[var(--lodestone-clay)]"
                      : "text-muted-foreground",
                  )}
                />
                <span
                  className={cn(
                    "max-w-36 truncate",
                    active && "font-medium",
                    entry?.dirty && "italic",
                  )}
                >
                  {fileName(tab)}
                </span>
                {entry?.dirty && (
                  <span
                    role="img"
                    aria-label="Unsaved changes"
                    className="size-1.5 shrink-0 rounded-full bg-amber-500"
                  />
                )}
              </Button>
              <Button
                type="button"
                variant="ghost"
                size="icon"
                aria-label={`Close ${fileName(tab)}`}
                tabIndex={active ? 0 : -1}
                onClick={() => closeTab(tab)}
                className="mr-1 size-6 shrink-0 cursor-pointer rounded text-muted-foreground/60 focus-visible:ring-inset"
              >
                <HugeiconsIcon icon={XIcon} className="size-3" />
              </Button>
            </div>
          );
        })}
        <div className="ml-auto flex shrink-0 items-center gap-1 border-l pl-2">
          {canReload && (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="h-7 gap-1.5 px-2 text-xs"
              onClick={() => void reloadScript()}
              disabled={
                reload?.status === "running" || file?.status !== "ready"
              }
              title="Save and run skript reload for this script"
            >
              <HugeiconsIcon
                icon={
                  reload?.status === "running" ? LoaderCircleIcon : RotateCwIcon
                }
                className={cn(
                  "size-3.5",
                  reload?.status === "running" &&
                    "animate-spin motion-reduce:animate-none",
                )}
              />
              Reload script
            </Button>
          )}
          <Button
            type="button"
            variant={historyPath === path ? "secondary" : "ghost"}
            size="icon"
            className="size-7"
            onClick={() =>
              setHistoryPath((current) => (current === path ? null : path))
            }
            disabled={
              file?.archive ||
              (file?.status !== "ready" && file?.status !== "saving")
            }
            aria-label="File history"
            aria-pressed={historyPath === path}
            title="History"
          >
            <HugeiconsIcon icon={HistoryIcon} className="size-4" />
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="icon"
            className="size-7"
            onClick={() => download(path)}
            disabled={file?.status === "loading"}
            aria-label="Download file"
            title="Download"
          >
            <HugeiconsIcon icon={Download01Icon} className="size-4" />
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="icon"
            className="size-7"
            onClick={() => save(path)}
            disabled={!canWrite || !file?.dirty || file?.status === "saving"}
            aria-label="Save file"
            title="Save (Ctrl+S)"
          >
            {file?.status === "saving" ? (
              <HugeiconsIcon
                icon={LoaderCircleIcon}
                className="size-4 animate-spin motion-reduce:animate-none"
              />
            ) : (
              <HugeiconsIcon icon={SaveIcon} className="size-4" />
            )}
          </Button>
        </div>
      </div>

      {/* Main workbench */}
      <div className="flex min-h-0 flex-1 flex-col md:flex-row">
        <FileTree serverId={serverId} />
        <div
          ref={editorAreaRef}
          id={`editor-panel-${encodeURIComponent(path)}`}
          role="tabpanel"
          aria-labelledby={`editor-tab-${encodeURIComponent(path)}`}
          className="relative min-h-0 flex-1 bg-background"
        >
          {(!file || file.status === "loading") && (
            <div className="grid h-full place-items-center gap-3 text-sm text-muted-foreground">
              <HugeiconsIcon
                icon={LoaderCircleIcon}
                className="size-5 animate-spin motion-reduce:animate-none"
              />
              Opening {fileName(path)}…
            </div>
          )}
          {Object.values(files)
            // Keep the editor mounted while saving so focus, caret and undo
            // history survive the save.
            .filter(
              (open) =>
                !open.archive &&
                (open.status === "ready" || open.status === "saving"),
            )
            .map((open) => (
              <CodeEditor
                key={open.path}
                path={open.path}
                value={open.content}
                onChange={(content) => updateContent(open.path, content)}
                onSave={() => save(open.path)}
                readOnly={!canWrite}
                hidden={open.path !== path}
                markers={markersByPath[open.path] ?? NO_MARKERS}
                reveal={reveal?.path === open.path ? reveal : null}
              />
            ))}
          {file?.archive && <ArchiveViewer serverId={serverId} path={path} />}
          {historyPath === path && file && !file.archive && (
            <FileHistory
              serverId={serverId}
              path={path}
              current={file.content}
              canRestore={canWrite}
              onClose={() => setHistoryPath(null)}
              onRestore={async (content) => {
                updateContent(path, content);
                const saved = await saveAsync(path);
                if (saved) {
                  toast.success(`Restored ${fileName(path)}`);
                  setHistoryPath(null);
                } else {
                  toast.error("Could not save the restored version.");
                }
                return saved;
              }}
            />
          )}
          {file?.status === "error" && (
            <div className="absolute inset-0 z-10 grid place-items-center bg-background p-6 text-center">
              <div className="max-w-sm">
                <HugeiconsIcon
                  icon={TriangleAlertIcon}
                  className="mx-auto size-8 text-destructive"
                />
                <p className="mt-3 font-medium">Could not open this file</p>
                <p className="mt-1 text-sm break-words text-muted-foreground">
                  {file.error?.message}
                </p>
                <div className="mt-4 flex justify-center gap-2">
                  <Button
                    type="button"
                    variant="outline"
                    onClick={() => retry(path)}
                  >
                    Try again
                  </Button>
                  {file.error?.canDownload && (
                    <Button type="button" onClick={() => download(path)}>
                      <HugeiconsIcon
                        icon={Download01Icon}
                        data-icon="inline-start"
                      />
                      Download instead
                    </Button>
                  )}
                </div>
              </div>
            </div>
          )}
        </div>
      </div>
      {canReload && reload && reload.status !== "running" && (
        <ReloadPanel
          state={reload}
          onReveal={(line) =>
            setReveal((current) => ({
              path,
              line,
              nonce: (current?.nonce ?? 0) + 1,
            }))
          }
          onClose={() =>
            setReloads((current) => {
              const next = { ...current };
              delete next[path];
              return next;
            })
          }
        />
      )}
    </section>
  );
}

/** Result of the last `skript reload` for the open script. */
function ReloadPanel({
  state,
  onReveal,
  onClose,
}: {
  state: Exclude<ReloadState, { status: "running" }>;
  onReveal: (line: number) => void;
  onClose: () => void;
}) {
  const problems = state.status === "done" ? state.result.problems : [];
  const errors = problems.filter((p) => p.severity === "error").length;
  const warnings = problems.length - errors;
  const summary =
    state.status === "failed"
      ? state.error
      : !state.result.finished
        ? `Reload sent for ${state.result.script}, but Skript did not report a result. If "script loader thread size" in Skript's config.sk is above 0, scripts load in the background and errors only show in game; set it to 0 to see them here.`
        : problems.length === 0
          ? `Reloaded ${state.result.script} without errors.`
          : `${[
              errors > 0 && `${errors} error${errors === 1 ? "" : "s"}`,
              warnings > 0 && `${warnings} warning${warnings === 1 ? "" : "s"}`,
            ]
              .filter(Boolean)
              .join(", ")} in ${state.result.script}`;
  const tone =
    state.status === "failed" || errors > 0
      ? "error"
      : warnings > 0 || (state.status === "done" && !state.result.finished)
        ? "warning"
        : "ok";

  return (
    <section
      aria-label="Skript reload result"
      className="max-h-48 shrink-0 overflow-y-auto border-t bg-muted/20 text-sm"
    >
      <header className="sticky top-0 flex items-center gap-2 border-b bg-background/95 px-3 py-1.5">
        <HugeiconsIcon
          icon={tone === "ok" ? CheckmarkCircle02Icon : Alert02Icon}
          className={cn(
            "size-4 shrink-0",
            tone === "ok" && "text-emerald-600 dark:text-emerald-400",
            tone === "warning" && "text-amber-600 dark:text-amber-400",
            tone === "error" && "text-destructive",
          )}
        />
        <p className="min-w-0 flex-1 font-medium">{summary}</p>
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="size-6"
          aria-label="Close reload result"
          onClick={onClose}
        >
          <HugeiconsIcon icon={XIcon} className="size-3" />
        </Button>
      </header>
      {problems.length > 0 && (
        <ul className="divide-y">
          {problems.map((problem) => (
            <li
              key={`${problem.line}:${problem.severity}:${problem.message}:${problem.code ?? ""}`}
            >
              <button
                type="button"
                disabled={!problem.line}
                onClick={() => problem.line && onReveal(problem.line)}
                className="flex w-full items-start gap-3 px-3 py-1.5 text-left outline-none hover:bg-accent/50 focus-visible:bg-accent/50 disabled:cursor-default"
              >
                <span
                  className={cn(
                    "mt-0.5 w-16 shrink-0 font-mono text-xs tabular-nums",
                    problem.severity === "error"
                      ? "text-destructive"
                      : "text-amber-600 dark:text-amber-400",
                  )}
                >
                  {problem.line ? `Line ${problem.line}` : "—"}
                </span>
                <span className="min-w-0">
                  <span className="block">{problem.message}</span>
                  {problem.code && (
                    <code className="block truncate font-mono text-xs text-muted-foreground">
                      {problem.code}
                    </code>
                  )}
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
