"use client";

import { useCallback, useEffect, useId, useRef, useState } from "react";
import { InlineError } from "@/components/state-views";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import { errorMessage } from "@/lib/files";
import { cn } from "@/lib/utils";

type Range = "1h" | "24h";

type UsagePoint = {
  t: number;
  cpuPercent: number;
  cpuPeak: number;
  memoryBytes: number;
  memoryLimitBytes: number;
};

type UsageHistory = {
  intervalSeconds: number;
  from: number;
  to: number;
  points: UsagePoint[];
};

/** Samples are taken every 30 seconds; refresh at the same pace. */
const REFRESH_MS = 30_000;

const RANGES: Array<{ value: Range; label: string }> = [
  { value: "1h", label: "Last hour" },
  { value: "24h", label: "Last 24 hours" },
];

function formatBytes(bytes: number) {
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(value >= 100 || unit === 0 ? 0 : 1)} ${units[unit]}`;
}

function formatPercent(value: number) {
  return `${value.toFixed(value >= 100 ? 0 : 1)}%`;
}

function formatTime(t: number) {
  return new Date(t * 1000).toLocaleTimeString([], {
    hour: "2-digit",
    minute: "2-digit",
  });
}

/** CPU and memory over the last hour or day, from the panel's samples. */
export function ServerUsage({
  serverId,
  memoryLimitMb,
}: {
  serverId: number;
  /** The server's own memory limit, when it has one. */
  memoryLimitMb?: number;
}) {
  const [range, setRange] = useState<Range>("1h");
  const [history, setHistory] = useState<UsageHistory | null>(null);
  const [error, setError] = useState<string | null>(null);

  // Only the newest request may update the chart, so a slow response for
  // the previous range cannot replace the current one.
  const requestRef = useRef(0);
  const load = useCallback(async () => {
    const request = ++requestRef.current;
    try {
      const response = await fetch(
        `/v0/servers/${serverId}/usage?range=${range}`,
        { cache: "no-store" },
      );
      if (request !== requestRef.current) return;
      if (!response.ok) {
        throw new Error(
          await errorMessage(response, "Could not load the usage history."),
        );
      }
      const data = (await response.json()) as UsageHistory;
      if (request !== requestRef.current) return;
      setHistory(data);
      setError(null);
    } catch (cause) {
      if (request !== requestRef.current) return;
      setError(
        cause instanceof Error
          ? cause.message
          : "Could not load the usage history.",
      );
    }
  }, [serverId, range]);

  useEffect(() => {
    setHistory(null);
    void load();
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") void load();
    }, REFRESH_MS);
    return () => window.clearInterval(timer);
  }, [load]);

  const latest = history?.points.at(-1);
  const recent =
    latest && history && Date.now() / 1000 - latest.t < 3 * 60
      ? latest
      : undefined;
  // Without a limit of its own a container may use the host's memory; that
  // is not shown as a limit.
  const memoryLimit = memoryLimitMb ? memoryLimitMb * 1024 * 1024 : undefined;

  return (
    <div className="mx-auto grid max-w-5xl gap-5">
      <header className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="text-lg font-semibold">Usage</h1>
          <p className="text-sm text-muted-foreground">
            Sampled every 30 seconds while the server runs; kept for a day.
          </p>
        </div>
        <fieldset
          aria-label="Time range"
          className="inline-flex rounded-lg border bg-muted/40 p-0.5"
        >
          {RANGES.map((option) => (
            <Button
              key={option.value}
              type="button"
              size="sm"
              variant="ghost"
              aria-pressed={range === option.value}
              onClick={() => setRange(option.value)}
              className={cn(
                "h-7 rounded-md px-3 text-xs",
                range === option.value &&
                  "bg-background text-foreground shadow-xs",
              )}
            >
              {option.label}
            </Button>
          ))}
        </fieldset>
      </header>

      {error && <InlineError message={error} />}

      {!history ? (
        <div className="grid gap-5">
          <Skeleton className="h-64 w-full rounded-xl" />
          <Skeleton className="h-64 w-full rounded-xl" />
        </div>
      ) : history.points.length === 0 ? (
        <div className="rounded-xl border border-dashed px-6 py-14 text-center text-sm text-muted-foreground">
          No samples yet. Usage is recorded every 30 seconds while the server is
          running.
        </div>
      ) : (
        <>
          <UsageChart
            title="CPU"
            description="Percent of one core; can exceed 100% on several cores."
            headline={recent ? formatPercent(recent.cpuPercent) : "Not running"}
            history={history}
            range={range}
            value={(point) => point.cpuPercent}
            format={formatPercent}
            detail={(point) =>
              `Peak ${formatPercent(point.cpuPeak)}${
                range === "24h" ? " in these 5 minutes" : ""
              }`
            }
            minimumMax={100}
            seriesClass="[--series:#257de0] dark:[--series:#338ced]"
          />
          <UsageChart
            title="Memory"
            description={
              memoryLimit
                ? `Limit ${formatBytes(memoryLimit)}`
                : "No memory limit set"
            }
            headline={
              recent
                ? `${formatBytes(recent.memoryBytes)}${
                    memoryLimit ? ` of ${formatBytes(memoryLimit)}` : ""
                  }`
                : "Not running"
            }
            history={history}
            range={range}
            value={(point) => point.memoryBytes}
            format={formatBytes}
            reference={
              memoryLimitMb
                ? { value: memoryLimitMb * 1024 * 1024, label: "Limit" }
                : undefined
            }
            seriesClass="[--series:#00b894] dark:[--series:#00a888]"
            unit={1024 * 1024}
          />
        </>
      )}
    </div>
  );
}

type ChartProps = {
  title: string;
  description: string;
  headline: string;
  history: UsageHistory;
  range: Range;
  value: (point: UsagePoint) => number;
  format: (value: number) => string;
  detail?: (point: UsagePoint) => string;
  /** The y-axis reaches at least this value. */
  minimumMax?: number;
  /** A horizontal reference line, e.g. the memory limit. */
  reference?: { value: number; label: string };
  /** Sets `--series` for light and dark mode. */
  seriesClass: string;
  /** Axis steps are round numbers of this unit (e.g. 1 MiB for memory). */
  unit?: number;
};

const HEIGHT = 200;
const PAD = { top: 12, right: 12, bottom: 24, left: 64 };

/** Round up to a 1/2/5 × 10^n step so axis labels stay readable. */
function niceMax(value: number) {
  if (value <= 0) return 1;
  const exponent = 10 ** Math.floor(Math.log10(value));
  for (const step of [1, 2, 2.5, 5, 10]) {
    if (value <= step * exponent) return step * exponent;
  }
  return 10 * exponent;
}

function UsageChart({
  title,
  description,
  headline,
  history,
  range,
  value,
  format,
  detail,
  minimumMax = 0,
  reference,
  seriesClass,
  unit = 1,
}: ChartProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(640);
  const [hover, setHover] = useState<number | null>(null);
  const [showTable, setShowTable] = useState(false);
  const titleId = useId();

  useEffect(() => {
    const node = containerRef.current;
    if (!node) return;
    const observer = new ResizeObserver(([entry]) => {
      setWidth(Math.max(280, entry.contentRect.width));
    });
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  const { points, intervalSeconds, from, to } = history;
  const values = points.map(value);
  // Headroom above the data (and the reference line), never below the floor.
  const top = Math.max(
    minimumMax,
    Math.max(reference?.value ?? 0, ...values) * 1.05,
  );
  // Binary units (memory) round to a power of two, e.g. 1 GiB.
  const yMax =
    unit === 1
      ? niceMax(top)
      : 2 ** Math.ceil(Math.log2(Math.max(top / unit, 1))) * unit;
  const plotWidth = width - PAD.left - PAD.right;
  const plotHeight = HEIGHT - PAD.top - PAD.bottom;
  const x = (t: number) => PAD.left + ((t - from) / (to - from)) * plotWidth;
  const y = (v: number) => PAD.top + plotHeight - (v / yMax) * plotHeight;

  // Split into runs; a missing sample (server stopped) breaks the line.
  const runs: UsagePoint[][] = [];
  for (const point of points) {
    const run = runs.at(-1);
    const previous = run?.at(-1);
    if (run && previous && point.t - previous.t <= intervalSeconds * 1.5) {
      run.push(point);
    } else {
      runs.push([point]);
    }
  }
  const baseline = y(0);
  const linePath = (run: UsagePoint[]) =>
    run
      .map(
        (point, index) =>
          `${index === 0 ? "M" : "L"}${x(point.t).toFixed(1)},${y(value(point)).toFixed(1)}`,
      )
      .join("");
  const areaPath = (run: UsagePoint[]) => {
    const first = run[0];
    const last = run.at(-1) ?? first;
    return `${linePath(run)}L${x(last.t).toFixed(1)},${baseline}L${x(first.t).toFixed(1)},${baseline}Z`;
  };

  const ticks = [0, 0.25, 0.5, 0.75, 1].map((ratio) => ratio * yMax);
  const timeTicks = Array.from(
    { length: 5 },
    (_, index) => from + ((to - from) * index) / 4,
  );

  const hovered = hover === null ? null : points[hover];

  function pick(clientX: number) {
    const rect = containerRef.current?.getBoundingClientRect();
    if (!rect || points.length === 0) return;
    const t =
      from + ((clientX - rect.left - PAD.left) / plotWidth) * (to - from);
    let best = 0;
    for (let index = 1; index < points.length; index++) {
      if (Math.abs(points[index].t - t) < Math.abs(points[best].t - t)) {
        best = index;
      }
    }
    setHover(best);
  }

  return (
    <section
      aria-labelledby={titleId}
      className={cn("rounded-xl border bg-card p-4 sm:p-5", seriesClass)}
    >
      <header className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
        <div>
          <h2 id={titleId} className="text-sm font-medium">
            {title}
          </h2>
          <p className="text-xs text-muted-foreground">{description}</p>
        </div>
        <p className="text-2xl font-semibold tabular-nums">{headline}</p>
      </header>

      <div
        ref={containerRef}
        className="relative mt-3 touch-pan-y"
        onPointerMove={(event) => pick(event.clientX)}
        onPointerLeave={() => setHover(null)}
      >
        <svg
          width={width}
          height={HEIGHT}
          role="img"
          aria-label={`${title} over the ${range === "1h" ? "last hour" : "last 24 hours"}`}
          className="block max-w-full overflow-visible"
        >
          {ticks.map((tick) => (
            <g key={tick}>
              <line
                x1={PAD.left}
                x2={width - PAD.right}
                y1={y(tick)}
                y2={y(tick)}
                className="stroke-border"
                strokeWidth={1}
              />
              <text
                x={PAD.left - 8}
                y={y(tick)}
                dy="0.32em"
                textAnchor="end"
                className="fill-muted-foreground text-[11px] tabular-nums"
              >
                {format(tick)}
              </text>
            </g>
          ))}
          {timeTicks.map((t, index) => (
            <text
              key={t}
              x={x(t)}
              y={HEIGHT - 6}
              textAnchor={
                index === 0
                  ? "start"
                  : index === timeTicks.length - 1
                    ? "end"
                    : "middle"
              }
              className="fill-muted-foreground text-[11px] tabular-nums"
            >
              {formatTime(t)}
            </text>
          ))}
          {reference && reference.value <= yMax && (
            <g>
              <line
                x1={PAD.left}
                x2={width - PAD.right}
                y1={y(reference.value)}
                y2={y(reference.value)}
                className="stroke-muted-foreground/60"
                strokeWidth={1}
              />
              <text
                x={width - PAD.right}
                y={y(reference.value) - 4}
                textAnchor="end"
                className="fill-muted-foreground text-[11px]"
              >
                {reference.label}
              </text>
            </g>
          )}
          {runs.map((run) => (
            <g key={run[0].t}>
              <path
                d={areaPath(run)}
                className="fill-[var(--series)] opacity-15"
              />
              {run.length === 1 ? (
                <circle
                  cx={x(run[0].t)}
                  cy={y(value(run[0]))}
                  r={3}
                  className="fill-[var(--series)]"
                />
              ) : (
                <path
                  d={linePath(run)}
                  fill="none"
                  className="stroke-[var(--series)]"
                  strokeWidth={2}
                  strokeLinejoin="round"
                  strokeLinecap="round"
                />
              )}
            </g>
          ))}
          {hovered && (
            <g>
              <line
                x1={x(hovered.t)}
                x2={x(hovered.t)}
                y1={PAD.top}
                y2={baseline}
                className="stroke-foreground/40"
                strokeWidth={1}
              />
              <circle
                cx={x(hovered.t)}
                cy={y(value(hovered))}
                r={4.5}
                className="fill-[var(--series)] stroke-card"
                strokeWidth={2}
              />
            </g>
          )}
        </svg>
        {hovered && (
          <div
            role="status"
            className="pointer-events-none absolute top-0 z-10 rounded-md border bg-popover px-2.5 py-1.5 text-xs shadow-md"
            style={{
              left: Math.min(
                Math.max(x(hovered.t) + 10, PAD.left),
                width - 170,
              ),
            }}
          >
            <p className="text-muted-foreground">
              {new Date(hovered.t * 1000).toLocaleString([], {
                hour: "2-digit",
                minute: "2-digit",
                month: "short",
                day: "numeric",
              })}
            </p>
            <p className="mt-0.5 flex items-center gap-1.5">
              <span
                aria-hidden
                className="h-0.5 w-3 rounded-full bg-[var(--series)]"
              />
              <strong className="tabular-nums">{format(value(hovered))}</strong>
              <span className="text-muted-foreground">{title}</span>
            </p>
            {detail && (
              <p className="text-muted-foreground">{detail(hovered)}</p>
            )}
          </div>
        )}
      </div>

      <div className="mt-2 flex justify-end">
        <Button
          type="button"
          size="sm"
          variant="ghost"
          className="h-7 px-2 text-xs text-muted-foreground"
          aria-expanded={showTable}
          onClick={() => setShowTable((current) => !current)}
        >
          {showTable ? "Hide table" : "Show as table"}
        </Button>
      </div>
      {showTable && (
        <div className="mt-1 max-h-64 overflow-y-auto rounded-lg border">
          <table className="w-full text-xs">
            <thead className="sticky top-0 bg-muted text-left text-muted-foreground">
              <tr>
                <th scope="col" className="px-3 py-1.5 font-medium">
                  Time
                </th>
                <th scope="col" className="px-3 py-1.5 text-right font-medium">
                  {title}
                </th>
              </tr>
            </thead>
            <tbody className="divide-y tabular-nums">
              {[...points].reverse().map((point) => (
                <tr key={point.t}>
                  <td className="px-3 py-1">
                    {new Date(point.t * 1000).toLocaleString([], {
                      hour: "2-digit",
                      minute: "2-digit",
                      month: "short",
                      day: "numeric",
                    })}
                  </td>
                  <td className="px-3 py-1 text-right">
                    {format(value(point))}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}
