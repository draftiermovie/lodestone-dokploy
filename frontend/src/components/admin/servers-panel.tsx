"use client";

import {
  ArrowDown01Icon,
  ArrowUp01Icon,
  LoaderCircleIcon,
  PlayIcon,
  RotateCwIcon,
  Search01Icon,
  ServerIcon,
  SquareIcon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useCallback, useEffect, useMemo, useState } from "react";
import { toast } from "sonner";
import { ServerAvatar } from "@/components/server-avatar";
import { ServerStatusBadge } from "@/components/server-status-badge";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { errorMessage } from "@/lib/files";
import { runtimeLabel } from "@/lib/software";
import type {
  BulkPowerResponse,
  ServerUsage,
  ServerUsageResponse,
  ServerWithState,
} from "@/lib/types";
import { cn } from "@/lib/utils";

/** How often live usage is refreshed while the page is visible. */
const POLL_MS = 5000;

type SortKey = "name" | "type" | "owner" | "status" | "cpu" | "memory";
type PowerAction = "start" | "stop" | "restart";

const ACTION_LABELS: Record<PowerAction, { verb: string; done: string }> = {
  start: { verb: "Start", done: "started" },
  stop: { verb: "Stop", done: "stopped" },
  restart: { verb: "Restart", done: "restarted" },
};

/** Human-readable bytes, e.g. "512 MiB" or "1.4 GiB". */
export function formatBytes(bytes: number) {
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const digits = value >= 100 || unit === 0 ? 0 : 1;
  return `${value.toFixed(digits)} ${units[unit]}`;
}

/** Status order for sorting: running first, failures last. */
function statusRank(server: ServerWithState, live?: ServerUsage) {
  if (server.status === "failed") return 4;
  if (server.status !== "ready") return 2;
  const state = live?.containerState ?? server.container_state;
  if (state === "running") return 0;
  if (state === "restarting" || state === "created") return 1;
  return 3;
}

/**
 * Every server with live CPU and memory, sortable, with bulk power actions
 * for accounts that may control all servers.
 */
export function ServersPanel({
  servers,
  canPower,
}: {
  servers: ServerWithState[];
  canPower: boolean;
}) {
  const router = useRouter();
  const [usage, setUsage] = useState<Map<number, ServerUsage>>(new Map());
  const [usageError, setUsageError] = useState(false);
  const [sort, setSort] = useState<{ key: SortKey; descending: boolean }>({
    key: "name",
    descending: false,
  });
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [confirm, setConfirm] = useState<PowerAction | null>(null);
  const [pending, setPending] = useState<PowerAction | null>(null);

  const loadUsage = useCallback(async () => {
    try {
      const response = await fetch("/v0/admin/servers/usage", {
        cache: "no-store",
      });
      if (!response.ok) throw new Error();
      const data = (await response.json()) as ServerUsageResponse;
      setUsage(new Map(data.servers.map((entry) => [entry.id, entry])));
      setUsageError(false);
    } catch {
      setUsageError(true);
    }
  }, []);

  // Poll while the tab is visible; pause in the background.
  useEffect(() => {
    void loadUsage();
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") void loadUsage();
    }, POLL_MS);
    const onVisible = () => {
      if (document.visibilityState === "visible") void loadUsage();
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [loadUsage]);

  const visible = useMemo(() => {
    const needle = query.trim().toLowerCase();
    const filtered = needle
      ? servers.filter((server) =>
          [server.name, server.owner.username, runtimeLabel(server)].some(
            (value) => value.toLowerCase().includes(needle),
          ),
        )
      : servers;
    const direction = sort.descending ? -1 : 1;
    const value = (server: ServerWithState): string | number => {
      const live = usage.get(server.id);
      switch (sort.key) {
        case "name":
          return server.name.toLowerCase();
        case "type":
          return runtimeLabel(server).toLowerCase();
        case "owner":
          return server.owner.username.toLowerCase();
        case "status":
          return statusRank(server, live);
        case "cpu":
          return live?.cpuPercent ?? -1;
        case "memory":
          return live?.memoryBytes ?? -1;
      }
    };
    return [...filtered].sort((a, b) => {
      const left = value(a);
      const right = value(b);
      if (left < right) return -direction;
      if (left > right) return direction;
      return a.name.localeCompare(b.name);
    });
  }, [servers, usage, sort, query]);

  // Only servers that exist and finished creating can be powered.
  const selectable = visible.filter((server) => server.status === "ready");
  const selectedVisible = selectable.filter((server) =>
    selected.has(server.id),
  );
  const allSelected =
    selectable.length > 0 && selectedVisible.length === selectable.length;

  const running = servers.filter(
    (server) =>
      (usage.get(server.id)?.containerState ?? server.container_state) ===
      "running",
  ).length;
  const totalCpu = [...usage.values()].reduce(
    (sum, entry) => sum + (entry.cpuPercent ?? 0),
    0,
  );
  const totalMemory = [...usage.values()].reduce(
    (sum, entry) => sum + (entry.memoryBytes ?? 0),
    0,
  );

  function toggleSort(key: SortKey) {
    setSort((current) =>
      current.key === key
        ? { key, descending: !current.descending }
        : // Usage columns are most useful biggest-first.
          { key, descending: key === "cpu" || key === "memory" },
    );
  }

  function toggle(id: number, checked: boolean) {
    setSelected((current) => {
      const next = new Set(current);
      if (checked) next.add(id);
      else next.delete(id);
      return next;
    });
  }

  function toggleAll(checked: boolean) {
    setSelected((current) => {
      const next = new Set(current);
      for (const server of selectable) {
        if (checked) next.add(server.id);
        else next.delete(server.id);
      }
      return next;
    });
  }

  async function run(action: PowerAction) {
    const ids = selectedVisible.map((server) => server.id);
    if (ids.length === 0) return;
    setPending(action);
    try {
      const response = await fetch("/v0/admin/servers/power", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ ids, action }),
      });
      if (!response.ok) {
        throw new Error(
          await errorMessage(response, "Could not run the action."),
        );
      }
      const { results } = (await response.json()) as BulkPowerResponse;
      const failed = results.filter((result) => !result.ok);
      const succeeded = results.length - failed.length;
      if (succeeded > 0) {
        toast.success(
          `${succeeded} server${succeeded === 1 ? "" : "s"} ${ACTION_LABELS[action].done}`,
        );
      }
      for (const result of failed) {
        const name =
          servers.find((server) => server.id === result.id)?.name ??
          `#${result.id}`;
        toast.error(`${name}: ${result.error ?? "failed"}`);
      }
      setSelected(new Set());
      setConfirm(null);
      await loadUsage();
      router.refresh();
    } catch (cause) {
      toast.error(
        cause instanceof Error ? cause.message : "Could not run the action.",
      );
    } finally {
      setPending(null);
    }
  }

  return (
    <div className="grid gap-4">
      <div className="grid gap-3 sm:grid-cols-3">
        <Summary label="Running" value={`${running} / ${servers.length}`} />
        <Summary label="CPU in use" value={`${totalCpu.toFixed(1)}%`} />
        <Summary label="Memory in use" value={formatBytes(totalMemory)} />
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <div className="relative min-w-0 flex-1 sm:max-w-xs">
          <HugeiconsIcon
            icon={Search01Icon}
            className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground"
          />
          <Input
            type="search"
            aria-label="Filter servers"
            placeholder="Filter by name, owner or type"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            className="pl-8"
          />
        </div>
        <p className="text-xs text-muted-foreground" aria-live="polite">
          {usageError
            ? "Live usage is unavailable right now."
            : `Live usage refreshes every ${POLL_MS / 1000} seconds.`}
        </p>
        {canPower && selectedVisible.length > 0 && (
          <div className="ml-auto flex flex-wrap items-center gap-2 rounded-lg border bg-muted/40 py-1 pr-1 pl-3">
            <span className="text-sm tabular-nums">
              {selectedVisible.length} selected
            </span>
            <Button
              size="sm"
              variant="outline"
              disabled={pending !== null}
              onClick={() => void run("start")}
            >
              {pending === "start" ? (
                <HugeiconsIcon
                  icon={LoaderCircleIcon}
                  className="animate-spin motion-reduce:animate-none"
                  data-icon="inline-start"
                />
              ) : (
                <HugeiconsIcon icon={PlayIcon} data-icon="inline-start" />
              )}
              Start
            </Button>
            <Button
              size="sm"
              variant="outline"
              disabled={pending !== null}
              onClick={() => setConfirm("restart")}
            >
              <HugeiconsIcon icon={RotateCwIcon} data-icon="inline-start" />
              Restart
            </Button>
            <Button
              size="sm"
              variant="outline"
              disabled={pending !== null}
              onClick={() => setConfirm("stop")}
              className="text-destructive"
            >
              <HugeiconsIcon icon={SquareIcon} data-icon="inline-start" />
              Stop
            </Button>
            <Button
              size="sm"
              variant="ghost"
              disabled={pending !== null}
              onClick={() => setSelected(new Set())}
            >
              Clear
            </Button>
          </div>
        )}
      </div>

      <div className="overflow-x-auto rounded-xl border bg-card">
        <table className="w-full min-w-[40rem] text-sm">
          <thead className="border-b bg-muted/40 text-left text-xs text-muted-foreground">
            <tr>
              {canPower && (
                <th scope="col" className="w-10 py-2.5 pl-4">
                  <Checkbox
                    aria-label="Select all servers"
                    checked={allSelected}
                    indeterminate={selectedVisible.length > 0 && !allSelected}
                    disabled={selectable.length === 0}
                    onCheckedChange={(checked) => toggleAll(checked === true)}
                  />
                </th>
              )}
              <SortHeader
                label="Server"
                sortKey="name"
                sort={sort}
                onSort={toggleSort}
              />
              <SortHeader
                label="Type"
                sortKey="type"
                sort={sort}
                onSort={toggleSort}
                className="hidden lg:table-cell"
              />
              <SortHeader
                label="Owner"
                sortKey="owner"
                sort={sort}
                onSort={toggleSort}
                className="hidden md:table-cell"
              />
              <SortHeader
                label="Status"
                sortKey="status"
                sort={sort}
                onSort={toggleSort}
              />
              <SortHeader
                label="CPU"
                sortKey="cpu"
                sort={sort}
                onSort={toggleSort}
              />
              <SortHeader
                label="Memory"
                sortKey="memory"
                sort={sort}
                onSort={toggleSort}
              />
            </tr>
          </thead>
          <tbody className="divide-y">
            {visible.length === 0 ? (
              <tr>
                <td
                  colSpan={canPower ? 7 : 6}
                  className="px-4 py-10 text-center text-muted-foreground"
                >
                  <HugeiconsIcon
                    icon={ServerIcon}
                    className="mx-auto mb-2 size-5"
                  />
                  No servers match “{query}”.
                </td>
              </tr>
            ) : (
              visible.map((server) => {
                const live = usage.get(server.id);
                const ready = server.status === "ready";
                return (
                  <tr
                    key={server.id}
                    className={cn(
                      "transition-colors hover:bg-accent/30",
                      selected.has(server.id) && "bg-accent/40",
                    )}
                  >
                    {canPower && (
                      <td className="py-2.5 pl-4">
                        <Checkbox
                          aria-label={`Select ${server.name}`}
                          checked={selected.has(server.id)}
                          disabled={!ready}
                          onCheckedChange={(checked) =>
                            toggle(server.id, checked === true)
                          }
                        />
                      </td>
                    )}
                    <td className="w-[30%] px-3 py-2.5">
                      <Link
                        href={
                          server.kind === "blank"
                            ? `/dashboard/servers/${server.id}/settings`
                            : `/dashboard/servers/${server.id}`
                        }
                        className="flex min-w-0 items-center gap-3 rounded-md outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
                      >
                        <ServerAvatar
                          name={server.name}
                          icon={server.icon}
                          className="size-8 rounded-lg text-xs"
                          src={
                            server.avatar_key
                              ? `/v0/avatars/servers/${server.id}`
                              : undefined
                          }
                        />
                        <span className="min-w-0">
                          <span className="block max-w-64 truncate font-medium">
                            {server.name}
                          </span>
                          <span className="block truncate text-xs text-muted-foreground lg:hidden">
                            {runtimeLabel(server)}
                          </span>
                        </span>
                      </Link>
                    </td>
                    <td className="hidden px-3 py-2.5 text-muted-foreground lg:table-cell">
                      <span
                        className="block max-w-56 truncate"
                        title={runtimeLabel(server)}
                      >
                        {runtimeLabel(server)}
                      </span>
                    </td>
                    <td className="hidden px-3 py-2.5 text-muted-foreground md:table-cell">
                      @{server.owner.username}
                    </td>
                    <td className="px-3 py-2.5">
                      <ServerStatusBadge
                        status={server.status}
                        containerState={
                          live?.containerState ?? server.container_state
                        }
                        installing={server.installing}
                      />
                    </td>
                    <td className="px-3 py-2.5">
                      <UsageBar
                        value={live?.cpuPercent}
                        // A full bar is 100% of the cores the server may use.
                        max={100 * Math.max(server.cpuCores ?? 1, 1)}
                        label={
                          live?.cpuPercent === undefined
                            ? undefined
                            : `${live.cpuPercent.toFixed(1)}%`
                        }
                      />
                    </td>
                    <td className="px-3 py-2.5 pr-4">
                      <UsageBar
                        value={live?.memoryBytes}
                        max={
                          server.memoryMb
                            ? server.memoryMb * 1024 * 1024
                            : live?.memoryLimitBytes
                        }
                        label={
                          live?.memoryBytes === undefined
                            ? undefined
                            : `${formatBytes(live.memoryBytes)}${
                                server.memoryMb
                                  ? ` / ${formatBytes(server.memoryMb * 1024 * 1024)}`
                                  : ""
                              }`
                        }
                      />
                    </td>
                  </tr>
                );
              })
            )}
          </tbody>
        </table>
      </div>

      <AlertDialog
        open={confirm !== null}
        onOpenChange={(open) => {
          if (!open && pending === null) setConfirm(null);
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {confirm ? ACTION_LABELS[confirm].verb : ""}{" "}
              {selectedVisible.length} server
              {selectedVisible.length === 1 ? "" : "s"}?
            </AlertDialogTitle>
            <AlertDialogDescription>
              {confirm === "stop"
                ? "Players and apps connected to them are disconnected. Each server gets up to 60 seconds to save before it is stopped."
                : "Each server stops (saving first) and starts again. Connected players and apps are disconnected briefly."}{" "}
              {selectedVisible
                .slice(0, 5)
                .map((server) => server.name)
                .join(", ")}
              {selectedVisible.length > 5
                ? ` and ${selectedVisible.length - 5} more`
                : ""}
              .
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={pending !== null}>
              Cancel
            </AlertDialogCancel>
            <AlertDialogAction
              variant={confirm === "stop" ? "destructive" : "default"}
              disabled={pending !== null}
              onClick={() => {
                if (confirm) void run(confirm);
              }}
            >
              {pending && (
                <HugeiconsIcon
                  icon={LoaderCircleIcon}
                  className="animate-spin motion-reduce:animate-none"
                  data-icon="inline-start"
                />
              )}
              {confirm ? ACTION_LABELS[confirm].verb : ""}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}

function Summary({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-xl border bg-card px-4 py-3">
      <p className="text-xs text-muted-foreground">{label}</p>
      <p className="mt-1 text-lg font-semibold tabular-nums">{value}</p>
    </div>
  );
}

function SortHeader({
  label,
  sortKey,
  sort,
  onSort,
  className,
}: {
  label: string;
  sortKey: SortKey;
  sort: { key: SortKey; descending: boolean };
  onSort: (key: SortKey) => void;
  className?: string;
}) {
  const active = sort.key === sortKey;
  return (
    <th
      scope="col"
      aria-sort={
        active ? (sort.descending ? "descending" : "ascending") : "none"
      }
      className={cn("px-3 py-1.5 font-medium", className)}
    >
      <button
        type="button"
        onClick={() => onSort(sortKey)}
        className={cn(
          "inline-flex items-center gap-1 rounded px-1 py-1 -mx-1 outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50",
          active && "text-foreground",
        )}
      >
        {label}
        <HugeiconsIcon
          icon={active && sort.descending ? ArrowDown01Icon : ArrowUp01Icon}
          className={cn("size-3.5", !active && "opacity-0")}
        />
      </button>
    </th>
  );
}

function UsageBar({
  value,
  max,
  label,
}: {
  value?: number;
  max?: number;
  label?: string;
}) {
  if (value === undefined || label === undefined) {
    return <span className="text-xs text-muted-foreground">—</span>;
  }
  const ratio = max && max > 0 ? Math.min(value / max, 1) : 0;
  return (
    <div className="grid min-w-24 gap-1">
      <span className="text-xs tabular-nums">{label}</span>
      <span className="h-1.5 overflow-hidden rounded-full bg-muted">
        <span
          className={cn(
            "block h-full rounded-full transition-[width] duration-500",
            ratio > 0.9
              ? "bg-destructive"
              : ratio > 0.7
                ? "bg-amber-500"
                : "bg-emerald-500",
          )}
          style={{ width: `${Math.max(ratio * 100, 2)}%` }}
        />
      </span>
    </div>
  );
}
