"use client";

import {
  BanIcon,
  CrownIcon,
  FilePenIcon,
  FilePlusIcon,
  FolderPlusIcon,
  Gamepad01Icon,
  GlobeIcon,
  HistoryIcon,
  ListMinusIcon,
  ListPlusIcon,
  LogOutIcon,
  PlayIcon,
  PuzzleIcon,
  RotateCwIcon,
  ServerIcon,
  Settings01Icon,
  ShieldCheckIcon,
  ShieldOffIcon,
  SquareIcon,
  TrashIcon,
  TriangleAlertIcon,
  UserMinus01Icon,
  UserPenIcon,
  UserPlusIcon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon, type IconSvgElement } from "@hugeicons/react";
import { type ReactNode, useCallback, useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/lib/files";
import type { ActivityEvent, ActivityResponse } from "@/lib/types";
import { cn } from "@/lib/utils";

type Category = "power" | "files" | "players" | "access" | "server";

const categories: Array<{ id: Category | "all"; label: string }> = [
  { id: "all", label: "All" },
  { id: "power", label: "Power" },
  { id: "players", label: "Players" },
  { id: "files", label: "Files" },
  { id: "access", label: "Access" },
  { id: "server", label: "Server" },
];

const tones = {
  green: "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300",
  amber: "bg-amber-500/15 text-amber-700 dark:text-amber-300",
  sky: "bg-sky-500/15 text-sky-700 dark:text-sky-300",
  violet: "bg-violet-500/15 text-violet-700 dark:text-violet-300",
  red: "bg-destructive/15 text-destructive",
  gray: "bg-muted text-muted-foreground",
};

type EventStyle = {
  icon: IconSvgElement;
  tone: keyof typeof tones;
  category: Category;
  /** The action, phrased after the actor's name. */
  text: (detail: ReactNode) => ReactNode;
};

const eventStyles: Record<string, EventStyle> = {
  server_created: {
    icon: ServerIcon,
    tone: "green",
    category: "server",
    text: (detail) => <>created the server {detail}</>,
  },
  server_updated: {
    icon: Settings01Icon,
    tone: "gray",
    category: "server",
    text: () => <>changed the server settings</>,
  },
  plugin_installed: {
    icon: PuzzleIcon,
    tone: "green",
    category: "server",
    text: (detail) => <>installed the plugin {detail}</>,
  },
  plugin_updated: {
    icon: PuzzleIcon,
    tone: "sky",
    category: "server",
    text: (detail) => <>updated the plugin {detail}</>,
  },
  plugin_removed: {
    icon: PuzzleIcon,
    tone: "red",
    category: "server",
    text: (detail) => <>removed the plugin {detail}</>,
  },
  sftp_enabled: {
    icon: Settings01Icon,
    tone: "amber",
    category: "server",
    text: (detail) => (
      <>turned on SFTP{detail ? <> on port {detail}</> : null}</>
    ),
  },
  sftp_disabled: {
    icon: Settings01Icon,
    tone: "gray",
    category: "server",
    text: () => <>turned off SFTP</>,
  },
  sftp_password_changed: {
    icon: Settings01Icon,
    tone: "amber",
    category: "server",
    text: () => <>created a new SFTP password</>,
  },
  skript_reloaded: {
    icon: RotateCwIcon,
    tone: "sky",
    category: "server",
    text: (detail) => <>reloaded the script {detail}</>,
  },
  exposure_changed: {
    icon: ShieldCheckIcon,
    tone: "amber",
    category: "server",
    text: (detail) => <>made the server {detail}</>,
  },
  world_created: {
    icon: GlobeIcon,
    tone: "green",
    category: "server",
    text: (detail) => <>created the world {detail}</>,
  },
  power_start: {
    icon: PlayIcon,
    tone: "green",
    category: "power",
    text: () => <>started the server</>,
  },
  power_stop: {
    icon: SquareIcon,
    tone: "red",
    category: "power",
    text: () => <>stopped the server</>,
  },
  power_restart: {
    icon: RotateCwIcon,
    tone: "amber",
    category: "power",
    text: () => <>restarted the server</>,
  },
  file_written: {
    icon: FilePenIcon,
    tone: "sky",
    category: "files",
    text: (detail) => <>edited {detail}</>,
  },
  folder_created: {
    icon: FolderPlusIcon,
    tone: "sky",
    category: "files",
    text: (detail) => <>created the folder {detail}</>,
  },
  file_renamed: {
    icon: FilePlusIcon,
    tone: "sky",
    category: "files",
    text: (detail) => <>renamed {detail}</>,
  },
  file_deleted: {
    icon: TrashIcon,
    tone: "red",
    category: "files",
    text: (detail) => <>deleted {detail}</>,
  },
  player_op: {
    icon: CrownIcon,
    tone: "amber",
    category: "players",
    text: (detail) => <>made {detail} an operator</>,
  },
  player_deop: {
    icon: ShieldOffIcon,
    tone: "gray",
    category: "players",
    text: (detail) => <>removed operator from {detail}</>,
  },
  player_ban: {
    icon: BanIcon,
    tone: "red",
    category: "players",
    text: (detail) => <>banned {detail}</>,
  },
  player_unban: {
    icon: ShieldCheckIcon,
    tone: "green",
    category: "players",
    text: (detail) => <>unbanned {detail}</>,
  },
  player_kick: {
    icon: LogOutIcon,
    tone: "red",
    category: "players",
    text: (detail) => <>kicked {detail}</>,
  },
  player_whitelist: {
    icon: ListPlusIcon,
    tone: "sky",
    category: "players",
    text: (detail) => <>added {detail} to the whitelist</>,
  },
  player_unwhitelist: {
    icon: ListMinusIcon,
    tone: "gray",
    category: "players",
    text: (detail) => <>removed {detail} from the whitelist</>,
  },
  player_gamemode: {
    icon: Gamepad01Icon,
    tone: "violet",
    category: "players",
    text: (detail) => <>changed the game mode of {detail}</>,
  },
  subuser_added: {
    icon: UserPlusIcon,
    tone: "violet",
    category: "access",
    text: (detail) => <>gave {detail} access</>,
  },
  subuser_updated: {
    icon: UserPenIcon,
    tone: "violet",
    category: "access",
    text: (detail) => <>changed the permissions of {detail}</>,
  },
  subuser_removed: {
    icon: UserMinus01Icon,
    tone: "red",
    category: "access",
    text: (detail) => <>removed access for {detail}</>,
  },
};

function describe(kind: string): EventStyle {
  return (
    eventStyles[kind] ?? {
      icon: HistoryIcon,
      tone: "gray",
      category: "server",
      text: (detail) => (
        <>
          {kind.replaceAll("_", " ")} {detail}
        </>
      ),
    }
  );
}

const fullTime = new Intl.DateTimeFormat("en", {
  dateStyle: "medium",
  timeStyle: "short",
});
const clockTime = new Intl.DateTimeFormat("en", { timeStyle: "short" });
const dayFormat = new Intl.DateTimeFormat("en", {
  weekday: "long",
  month: "long",
  day: "numeric",
});
const relative = new Intl.RelativeTimeFormat("en", { numeric: "auto" });

function dayKey(date: Date) {
  return `${date.getFullYear()}-${date.getMonth()}-${date.getDate()}`;
}

function dayLabel(date: Date, now: Date) {
  const days = Math.round(
    (new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime() -
      new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime()) /
      86_400_000,
  );
  if (days === 0) return "Today";
  if (days === 1) return "Yesterday";
  return dayFormat.format(date);
}

function timeLabel(date: Date, now: Date) {
  const minutes = Math.round((now.getTime() - date.getTime()) / 60_000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return relative.format(-minutes, "minute");
  return clockTime.format(date);
}

export function ServerActivity({ serverId }: { serverId: number }) {
  const [events, setEvents] = useState<ActivityEvent[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState<Category | "all">("all");
  const [now, setNow] = useState(() => new Date());

  const load = useCallback(async () => {
    const response = await fetch(`/v0/servers/${serverId}/activity`);
    if (!response.ok) {
      throw new Error(await errorMessage(response, "Could not load activity."));
    }
    const data = (await response.json()) as ActivityResponse;
    setEvents(data.events);
    setNow(new Date());
  }, [serverId]);

  useEffect(() => {
    load()
      .catch((cause: unknown) => {
        setError(
          cause instanceof Error ? cause.message : "Could not load activity.",
        );
      })
      .finally(() => setLoading(false));
  }, [load]);

  // Keep "5 minutes ago" accurate while the page stays open.
  useEffect(() => {
    const timer = setInterval(() => setNow(new Date()), 30_000);
    return () => clearInterval(timer);
  }, []);

  const counts = new Map<Category | "all", number>([["all", events.length]]);
  for (const event of events) {
    const category = describe(event.kind).category;
    counts.set(category, (counts.get(category) ?? 0) + 1);
  }
  const visible = events.filter(
    (event) => filter === "all" || describe(event.kind).category === filter,
  );

  // Same-day repeats of one action (saving a file five times in a row)
  // collapse into one row with a count.
  const days: Array<{ key: string; label: string; entries: Entry[] }> = [];
  for (const event of visible) {
    const date = new Date(event.created_at * 1000);
    const key = dayKey(date);
    let day = days.at(-1);
    if (day?.key !== key) {
      day = { key, label: dayLabel(date, now), entries: [] };
      days.push(day);
    }
    const previous = day.entries.at(-1);
    if (
      previous &&
      previous.event.kind === event.kind &&
      previous.event.detail === event.detail &&
      previous.event.actor.id === event.actor.id
    ) {
      previous.count += 1;
      previous.oldest = event.created_at;
    } else {
      day.entries.push({ event, count: 1, oldest: event.created_at });
    }
  }

  return (
    <section aria-labelledby="activity-heading">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <h2
            id="activity-heading"
            className="text-lg font-medium tracking-[-0.02em]"
          >
            Activity
          </h2>
          <p className="mt-1 text-sm text-muted-foreground">
            The latest changes to this server and who made them.
          </p>
        </div>
        <Button
          variant="outline"
          disabled={loading}
          onClick={() => {
            setError(null);
            setLoading(true);
            load()
              .catch((cause: unknown) => {
                setError(
                  cause instanceof Error
                    ? cause.message
                    : "Could not load activity.",
                );
              })
              .finally(() => setLoading(false));
          }}
        >
          <HugeiconsIcon
            icon={RotateCwIcon}
            data-icon="inline-start"
            className={cn(loading && "animate-spin")}
          />
          Refresh
        </Button>
      </div>

      {events.length > 0 && (
        <div
          role="tablist"
          aria-label="Filter activity"
          className="mt-6 flex w-fit flex-wrap gap-1 rounded-lg border bg-card p-0.5"
        >
          {categories
            .filter(
              (category) =>
                category.id === "all" || (counts.get(category.id) ?? 0) > 0,
            )
            .map((category) => (
              <button
                key={category.id}
                type="button"
                role="tab"
                aria-selected={filter === category.id}
                onClick={() => setFilter(category.id)}
                className={cn(
                  "inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 text-sm font-medium text-muted-foreground outline-none transition-colors hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50",
                  filter === category.id &&
                    "bg-muted text-foreground shadow-xs",
                )}
              >
                {category.label}
                <span className="font-mono text-xs tabular-nums text-muted-foreground">
                  {counts.get(category.id) ?? 0}
                </span>
              </button>
            ))}
        </div>
      )}

      {error && (
        <p
          role="alert"
          aria-live="polite"
          className="mt-6 flex items-start gap-2 rounded-lg border border-destructive/20 bg-destructive/10 px-3 py-2.5 text-sm text-destructive"
        >
          <HugeiconsIcon
            icon={TriangleAlertIcon}
            className="mt-0.5 size-4 shrink-0"
          />
          <span>{error}</span>
        </p>
      )}

      {loading && events.length === 0 ? (
        <div className="mt-6 space-y-2" aria-busy>
          {[0, 1, 2, 3].map((row) => (
            <div
              key={row}
              className="h-14 animate-pulse rounded-xl border bg-card"
            />
          ))}
        </div>
      ) : events.length === 0 ? (
        <div className="mt-6 flex flex-col items-center rounded-xl border border-dashed px-6 py-16 text-center">
          <span className="grid size-12 place-items-center rounded-xl border bg-muted/50 text-muted-foreground">
            <HugeiconsIcon icon={HistoryIcon} className="size-5" />
          </span>
          <h3 className="mt-4 font-medium">Nothing here yet</h3>
          <p className="mt-1 max-w-sm text-sm leading-6 text-muted-foreground">
            Starting the server, editing a file, or managing players will show
            up here.
          </p>
        </div>
      ) : (
        <div className="mt-6 grid gap-6">
          {days.map((day) => (
            <section key={day.key} aria-label={day.label}>
              <h3 className="mb-2 text-xs font-medium tracking-wide text-muted-foreground uppercase">
                {day.label}
              </h3>
              <ol className="divide-y overflow-hidden rounded-xl border bg-card shadow-xs">
                {day.entries.map((entry) => (
                  <ActivityRow key={entry.event.id} entry={entry} now={now} />
                ))}
              </ol>
            </section>
          ))}
        </div>
      )}
    </section>
  );
}

type Entry = {
  /** The newest event of the run. */
  event: ActivityEvent;
  count: number;
  /** When the first event of the run happened, in seconds. */
  oldest: number;
};

function ActivityRow({ entry, now }: { entry: Entry; now: Date }) {
  const { event, count } = entry;
  const { icon: Icon, tone, text } = describe(event.kind);
  const date = new Date(event.created_at * 1000);
  const title =
    count > 1
      ? `${count} times, ${fullTime.format(new Date(entry.oldest * 1000))} – ${clockTime.format(date)}`
      : fullTime.format(date);
  const actor = event.actor.display_name || event.actor.username;
  const detail = event.detail ? (
    <span className="font-medium break-all text-foreground">
      {event.detail}
    </span>
  ) : null;

  return (
    <li className="flex items-center gap-3 px-4 py-3 transition-colors hover:bg-muted/40">
      <span
        className={cn(
          "grid size-9 shrink-0 place-items-center rounded-lg",
          tones[tone],
        )}
      >
        <HugeiconsIcon icon={Icon} className="size-4" />
      </span>
      <p className="min-w-0 flex-1 text-sm leading-6 text-muted-foreground">
        <span className="font-medium text-foreground">{actor}</span>{" "}
        {text(detail)}
        {count > 1 && (
          <span className="ml-2 inline-flex rounded-md border px-1.5 font-mono text-xs leading-5 text-muted-foreground tabular-nums">
            ×{count}
          </span>
        )}
      </p>
      <time
        dateTime={date.toISOString()}
        title={title}
        className="shrink-0 text-xs text-muted-foreground tabular-nums"
      >
        {timeLabel(date, now)}
      </time>
    </li>
  );
}
