"use client";

import {
  ChevronRightIcon,
  CircleIcon,
  CrownIcon,
  ListChecksIcon,
  LoaderCircleIcon,
  SearchIcon,
  ShieldBanIcon,
  ShieldCheckIcon,
  UserPlusIcon,
  UsersIcon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { errorMessage } from "@/lib/files";
import type { Gamemode, Player, PlayersResponse } from "@/lib/types";
import { cn } from "@/lib/utils";

const gamemodes: Gamemode[] = [
  "survival",
  "creative",
  "adventure",
  "spectator",
];

type Filter = "all" | "online" | "op" | "banned" | "whitelisted";

type LiveState = "connecting" | "live" | "offline";

const filters: Array<{ value: Filter; label: string }> = [
  { value: "all", label: "All" },
  { value: "online", label: "Online" },
  { value: "op", label: "Operators" },
  { value: "banned", label: "Banned" },
  { value: "whitelisted", label: "Whitelisted" },
];

function matches(player: Player, filter: Filter) {
  switch (filter) {
    case "all":
      return true;
    case "online":
      return player.online;
    case "op":
      return player.op;
    case "banned":
      return player.banned;
    case "whitelisted":
      return player.whitelisted;
  }
}

const relative = new Intl.RelativeTimeFormat("en", { numeric: "auto" });

/** "5 minutes ago", "yesterday", … for a unix timestamp in seconds. */
function timeAgo(seconds: number, now: number) {
  const diff = seconds - now / 1000;
  const units: Array<[Intl.RelativeTimeFormatUnit, number]> = [
    ["year", 31_536_000],
    ["month", 2_592_000],
    ["week", 604_800],
    ["day", 86_400],
    ["hour", 3_600],
    ["minute", 60],
  ];
  for (const [unit, size] of units) {
    if (Math.abs(diff) >= size) {
      return relative.format(Math.round(diff / size), unit);
    }
  }
  return "just now";
}

function PlayerRow({
  player,
  now,
  onSelect,
}: {
  player: Player;
  now: number;
  onSelect: (player: Player) => void;
}) {
  const initial = player.name[0]?.toUpperCase() ?? "?";
  return (
    <li>
      <button
        type="button"
        aria-label={`View ${player.name}`}
        onClick={() => onSelect(player)}
        className="group flex w-full items-center gap-3 px-4 py-2.5 text-left transition-colors outline-none hover:bg-muted/60 focus-visible:bg-muted/60"
      >
        <span className="relative grid size-10 shrink-0 place-items-center rounded-lg bg-[var(--lodestone-clay)] font-mono text-sm font-bold text-[#2a1a12]">
          {initial}
          <HugeiconsIcon
            icon={CircleIcon}
            className="fill-emerald-500 text-emerald-500"
          />
        </span>
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-2">
            <span className="truncate font-medium">{player.name}</span>
            {player.op && (
              <Badge variant="secondary">
                <HugeiconsIcon icon={CrownIcon} data-icon="inline-start" />
                OP
              </Badge>
            )}
            {player.banned && (
              <Badge variant="destructive">
                <HugeiconsIcon
                  icon={ShieldBanIcon}
                  className="size-3.5"
                  data-icon="inline-start"
                />
                Banned
              </Badge>
            )}
            {player.whitelisted && (
              <Badge variant="outline" className="hidden sm:inline-flex">
                Whitelisted
              </Badge>
            )}
          </span>
          <span className="mt-0.5 block truncate font-mono text-[11px] text-muted-foreground">
            {player.uuid || "No UUID yet"}
          </span>
        </span>
        <span
          className={cn(
            "shrink-0 text-right text-xs",
            player.online
              ? "font-medium text-emerald-600 dark:text-emerald-400"
              : "text-muted-foreground",
          )}
        >
          {player.online
            ? "Online"
            : player.last_seen
              ? timeAgo(player.last_seen, now)
              : "Never seen"}
        </span>
        <HugeiconsIcon
          icon={ChevronRightIcon}
          className="size-4 shrink-0 text-muted-foreground/50 transition-transform group-hover:translate-x-0.5"
        />
      </button>
    </li>
  );
}

function LiveIndicator({ state }: { state: LiveState }) {
  const label = {
    live: "Live",
    connecting: "Connecting…",
    offline: "Reconnecting…",
  }[state];
  return (
    <span
      className="flex items-center gap-1.5 rounded-full border bg-card px-2.5 py-1 text-xs font-medium"
      title={
        state === "live"
          ? "Updates as soon as players join, leave or change roles."
          : "Trying to reach the live player feed."
      }
    >
      <span className="relative flex size-2">
        {state === "live" && (
          <span className="absolute inline-flex size-full animate-ping rounded-full bg-emerald-500 opacity-60 motion-reduce:hidden" />
        )}
        <span
          className={cn(
            "relative inline-flex size-2 rounded-full",
            state === "live" ? "bg-emerald-500" : "bg-amber-500",
          )}
        />
      </span>
      {label}
    </span>
  );
}

type PlayerAction =
  | "op"
  | "deop"
  | "ban"
  | "unban"
  | "kick"
  | "whitelist"
  | "unwhitelist"
  | "gamemode";

const done: Record<PlayerAction, (name: string) => string> = {
  op: (name) => `${name} is now an operator`,
  deop: (name) => `${name} is no longer an operator`,
  ban: (name) => `${name} was banned`,
  unban: (name) => `${name} was unbanned`,
  kick: (name) => `${name} was kicked`,
  whitelist: (name) => `${name} was added to the whitelist`,
  unwhitelist: (name) => `${name} was removed from the whitelist`,
  gamemode: (name) => `Gamemode of ${name} updated`,
};

const validName = /^[A-Za-z0-9_]{3,16}$/;

/** Whitelist, ban or OP someone who has never joined, by account name. */
function AddPlayerDialog({
  disabled,
  pending,
  onAct,
}: {
  disabled: boolean;
  pending: boolean;
  onAct: (name: string, action: PlayerAction) => Promise<boolean>;
}) {
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const trimmed = name.trim();
  const valid = validName.test(trimmed);

  async function run(action: PlayerAction) {
    if (!valid) return;
    if (await onAct(trimmed, action)) {
      setOpen(false);
      setName("");
    }
  }

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <Button
        type="button"
        size="sm"
        className="sm:ml-auto"
        disabled={disabled}
        onClick={() => setOpen(true)}
      >
        <HugeiconsIcon
          icon={UserPlusIcon}
          className="size-4"
          data-icon="inline-start"
        />
        Add player
      </Button>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>Add player</DialogTitle>
          <DialogDescription>
            Manage any Minecraft account by name, even if they have never joined
            this server.
          </DialogDescription>
        </DialogHeader>
        <form
          className="grid gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            void run("whitelist");
          }}
        >
          <Label htmlFor="add-player-name">Minecraft name</Label>
          <Input
            id="add-player-name"
            value={name}
            onChange={(event) => setName(event.target.value)}
            placeholder="e.g. Steve"
            autoComplete="off"
            spellCheck={false}
            maxLength={16}
            aria-invalid={trimmed !== "" && !valid}
            autoFocus
          />
          <p className="text-xs text-muted-foreground">
            {trimmed !== "" && !valid
              ? "3–16 characters: letters, numbers and underscores."
              : "The server looks the account up with Mojang."}
          </p>
        </form>
        <DialogFooter className="gap-2 sm:justify-start">
          <Button
            type="button"
            disabled={!valid || pending}
            onClick={() => void run("whitelist")}
          >
            {pending ? (
              <HugeiconsIcon
                icon={LoaderCircleIcon}
                className="animate-spin"
                data-icon="inline-start"
              />
            ) : (
              <HugeiconsIcon
                icon={ListChecksIcon}
                className="size-4"
                data-icon="inline-start"
              />
            )}
            Whitelist
          </Button>
          <Button
            type="button"
            variant="outline"
            disabled={!valid || pending}
            onClick={() => void run("op")}
          >
            <HugeiconsIcon
              icon={CrownIcon}
              className="size-4"
              data-icon="inline-start"
            />
            Make OP
          </Button>
          <Button
            type="button"
            variant="destructive"
            disabled={!valid || pending}
            onClick={() => void run("ban")}
          >
            <HugeiconsIcon
              icon={ShieldBanIcon}
              className="size-4"
              data-icon="inline-start"
            />
            Ban
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function Detail({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-start justify-between gap-4 border-b py-2 last:border-0">
      <dt className="shrink-0 text-muted-foreground">{label}</dt>
      <dd className="min-w-0 break-all text-right font-mono text-xs">
        {value}
      </dd>
    </div>
  );
}

/** Player directory and moderation actions for a Minecraft service. */
export function Players({
  serverId,
  serverName,
  canCommand,
  initial,
}: {
  serverId: number;
  serverName: string;
  canCommand: boolean;
  initial: PlayersResponse;
}) {
  const [data, setData] = useState(initial);
  const [selected, setSelected] = useState<Player | null>(null);
  const [gamemode, setGamemode] = useState<Gamemode>("survival");
  const [pending, setPending] = useState(false);
  const [filter, setFilter] = useState<Filter>("all");
  const [query, setQuery] = useState("");
  const [live, setLive] = useState<LiveState>("connecting");
  const [now, setNow] = useState(() => Date.now());

  const refresh = useCallback(async () => {
    try {
      const response = await fetch(`/v0/servers/${serverId}/players`);
      if (response.ok) setData((await response.json()) as PlayersResponse);
    } catch {
      // Keep the last known list; the live feed will catch up.
    }
  }, [serverId]);

  // Live feed: the backend pushes the full list whenever the server log
  // mentions a join, leave, kick, ban, OP or whitelist change.
  useEffect(() => {
    let socket: WebSocket | null = null;
    let retry: ReturnType<typeof setTimeout> | undefined;
    let attempts = 0;
    let stopped = false;

    const connect = () => {
      const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
      socket = new WebSocket(
        `${protocol}//${window.location.host}/v0/servers/${serverId}/players/live`,
      );
      socket.onopen = () => {
        attempts = 0;
        setLive("live");
      };
      socket.onmessage = (message) => {
        setData(JSON.parse(String(message.data)) as PlayersResponse);
      };
      socket.onclose = () => {
        if (stopped) return;
        setLive("offline");
        attempts += 1;
        retry = setTimeout(connect, Math.min(1000 * 2 ** attempts, 15_000));
      };
    };
    connect();

    return () => {
      stopped = true;
      clearTimeout(retry);
      socket?.close();
    };
  }, [serverId]);

  // Keep "5 minutes ago" labels current.
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(timer);
  }, []);

  const players = useMemo(
    () =>
      [...data.online, ...data.known].sort(
        (a, b) =>
          Number(b.online) - Number(a.online) ||
          (b.last_seen ?? 0) - (a.last_seen ?? 0) ||
          a.name.localeCompare(b.name),
      ),
    [data],
  );

  const counts = useMemo(
    () =>
      Object.fromEntries(
        filters.map(({ value }) => [
          value,
          players.filter((player) => matches(player, value)).length,
        ]),
      ) as Record<Filter, number>,
    [players],
  );

  const search = query.trim().toLowerCase();
  const visible = players.filter(
    (player) =>
      matches(player, filter) &&
      (!search ||
        player.name.toLowerCase().includes(search) ||
        player.uuid.toLowerCase().includes(search)),
  );

  async function act(
    path: PlayerAction,
    body?: unknown,
    name = selected?.name ?? "",
  ): Promise<boolean> {
    setPending(true);
    try {
      const response = await fetch(
        `/v0/servers/${serverId}/players/${encodeURIComponent(name)}/${path}`,
        {
          method: "POST",
          headers: body ? { "Content-Type": "application/json" } : undefined,
          body: body ? JSON.stringify(body) : undefined,
        },
      );
      if (!response.ok) {
        throw new Error(await errorMessage(response, "The command failed."));
      }
      toast.success(done[path](name));
      await refresh();
      setSelected(null);
      return true;
    } catch (cause) {
      toast.error(
        cause instanceof Error ? cause.message : "The command failed.",
      );
      return false;
    } finally {
      setPending(false);
    }
  }

  const current = selected
    ? ([...data.online, ...data.known].find(
        (player) => player.name === selected.name,
      ) ?? selected)
    : null;

  return (
    <section aria-labelledby="players-heading">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <h2
            id="players-heading"
            className="text-lg font-medium tracking-[-0.02em]"
          >
            Players
          </h2>
          <p className="mt-1 text-sm text-muted-foreground">
            Everyone who has played on {serverName}. Click a player to manage
            them.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <span className="flex items-center gap-1.5 rounded-full border bg-card px-2.5 py-1 text-xs font-medium">
            <HugeiconsIcon
              icon={UsersIcon}
              className="size-3.5 text-emerald-500"
            />
            {data.online.length} online · {players.length} total
          </span>
          <LiveIndicator state={live} />
        </div>
      </div>

      <div className="mt-6 flex flex-wrap items-center gap-3">
        <div className="relative w-full sm:w-64">
          <HugeiconsIcon
            icon={SearchIcon}
            className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground"
          />
          <Input
            type="search"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="Search name or UUID"
            aria-label="Search players"
            className="pl-8"
          />
        </div>
        <div
          role="tablist"
          aria-label="Filter players"
          className="flex flex-wrap gap-1 rounded-lg border bg-card p-0.5"
        >
          {filters.map(({ value, label }) => (
            <button
              key={value}
              type="button"
              role="tab"
              aria-selected={filter === value}
              onClick={() => setFilter(value)}
              className={cn(
                "flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition-colors outline-none focus-visible:ring-3 focus-visible:ring-ring/50",
                filter === value
                  ? "bg-muted text-foreground"
                  : "text-muted-foreground hover:text-foreground",
              )}
            >
              {label}
              <span className="tabular-nums text-muted-foreground">
                {counts[value]}
              </span>
            </button>
          ))}
        </div>
        <AddPlayerDialog
          disabled={!canCommand}
          pending={pending}
          onAct={(name, action) => act(action, undefined, name)}
        />
      </div>

      <div className="mt-4 overflow-hidden rounded-xl border bg-card shadow-xs">
        {visible.length === 0 ? (
          <p className="px-4 py-12 text-center text-sm text-muted-foreground">
            {players.length === 0
              ? "No players have joined yet."
              : search
                ? `No players match "${query.trim()}".`
                : "No players in this list."}
          </p>
        ) : (
          <ul className="divide-y">
            {visible.map((player) => (
              <PlayerRow
                key={player.name}
                player={player}
                now={now}
                onSelect={setSelected}
              />
            ))}
          </ul>
        )}
      </div>

      <Dialog
        open={current !== null}
        onOpenChange={(open) => {
          if (!open) setSelected(null);
        }}
      >
        {current && (
          <DialogContent className="sm:max-w-md">
            <DialogHeader>
              <DialogTitle>{current.name}</DialogTitle>
              <DialogDescription>
                Player record on {serverName}.
              </DialogDescription>
            </DialogHeader>

            <dl className="text-sm">
              <Detail label="Name" value={current.name} />
              <Detail label="UUID" value={current.uuid || "Unknown"} />
              <Detail
                label="Status"
                value={current.online ? "Online" : "Offline"}
              />
              <Detail label="Operator" value={current.op ? "Yes" : "No"} />
              <Detail label="Banned" value={current.banned ? "Yes" : "No"} />
              <Detail
                label="Whitelisted"
                value={current.whitelisted ? "Yes" : "No"}
              />
              <Detail
                label="Last seen"
                value={
                  current.online
                    ? "Now"
                    : current.last_seen
                      ? `${new Date(current.last_seen * 1000).toLocaleString()} (${timeAgo(current.last_seen, now)})`
                      : "Unknown"
                }
              />
            </dl>

            <div className="grid gap-3 border-t pt-3">
              <p className="text-xs font-semibold tracking-wide text-muted-foreground uppercase">
                Actions
              </p>
              {!canCommand && (
                <p className="text-xs text-muted-foreground">
                  You need console permission to manage players.
                </p>
              )}
              <div className="flex flex-wrap gap-2">
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={!canCommand || pending}
                  onClick={() => void act(current.op ? "deop" : "op")}
                >
                  <HugeiconsIcon
                    icon={ShieldCheckIcon}
                    data-icon="inline-start"
                  />
                  {current.op ? "De-OP" : "OP"}
                </Button>
                <Button
                  type="button"
                  size="sm"
                  variant={current.banned ? "outline" : "destructive"}
                  disabled={!canCommand || pending}
                  onClick={() => void act(current.banned ? "unban" : "ban")}
                >
                  <HugeiconsIcon
                    icon={ShieldBanIcon}
                    data-icon="inline-start"
                  />
                  {current.banned ? "Unban" : "Ban"}
                </Button>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={!canCommand || pending}
                  onClick={() =>
                    void act(current.whitelisted ? "unwhitelist" : "whitelist")
                  }
                >
                  <HugeiconsIcon
                    icon={ListChecksIcon}
                    className="size-4"
                    data-icon="inline-start"
                  />
                  {current.whitelisted ? "Remove from whitelist" : "Whitelist"}
                </Button>
                {current.online && (
                  <Button
                    type="button"
                    size="sm"
                    variant="destructive"
                    disabled={!canCommand || pending}
                    onClick={() => void act("kick")}
                  >
                    Kick
                  </Button>
                )}
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <Select
                  items={gamemodes.map((mode) => ({
                    value: mode,
                    label: mode,
                  }))}
                  value={gamemode}
                  onValueChange={(value) =>
                    value && setGamemode(value as Gamemode)
                  }
                  disabled={!canCommand || pending}
                >
                  <SelectTrigger className="w-36" aria-label="Gamemode">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {gamemodes.map((mode) => (
                      <SelectItem key={mode} value={mode}>
                        {mode[0]?.toUpperCase()}
                        {mode.slice(1)}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={!canCommand || pending}
                  onClick={() => void act("gamemode", { gamemode })}
                >
                  {pending && (
                    <HugeiconsIcon
                      icon={LoaderCircleIcon}
                      className="animate-spin"
                    />
                  )}
                  Set gamemode
                </Button>
              </div>
            </div>

            <DialogFooter>
              <DialogClose render={<Button variant="outline" />}>
                Close
              </DialogClose>
            </DialogFooter>
          </DialogContent>
        )}
      </Dialog>
    </section>
  );
}
