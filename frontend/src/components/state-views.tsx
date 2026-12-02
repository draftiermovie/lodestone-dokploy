import {
  Alert01Icon,
  CompassIcon,
  Home01Icon,
  LoaderCircleIcon,
  RotateCcwIcon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import Link from "next/link";
import type { ReactNode } from "react";
import { Brand } from "@/components/brand";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import { cn } from "@/lib/utils";

/** Full-page loading state used by route-level loading boundaries. */
export function LoadingScreen({
  label = "Loading your panel…",
}: {
  label?: string;
}) {
  return (
    <main
      id="main-content"
      className="flex min-h-svh flex-col items-center justify-center gap-8 px-6 text-center"
    >
      <Brand />
      <div className="flex flex-col items-center gap-3">
        <HugeiconsIcon
          icon={LoaderCircleIcon}
          className="size-7 animate-spin text-[var(--lodestone-clay)] motion-reduce:animate-none"
        />
        <p className="text-sm text-muted-foreground">{label}</p>
      </div>
    </main>
  );
}

/** Shared error card. `onRetry` is optional for errors that cannot be retried. */
export function ErrorState({
  title = "Something went wrong",
  description = "We couldn't load this page. Try again, or head back to your servers.",
  onRetry,
  retryLabel = "Try again",
  homeHref = "/dashboard",
}: {
  title?: string;
  description?: string;
  onRetry?: () => void;
  retryLabel?: string;
  homeHref?: string;
}) {
  return (
    <main
      id="main-content"
      className="flex min-h-svh items-center justify-center px-4 py-12"
    >
      <div className="w-full max-w-md rounded-xl border bg-card p-6 text-center shadow-xs">
        <span className="mx-auto grid size-12 place-items-center rounded-xl bg-destructive/10 text-destructive">
          <HugeiconsIcon icon={Alert01Icon} className="size-6" />
        </span>
        <h1 className="mt-4 text-lg font-semibold tracking-[-0.02em]">
          {title}
        </h1>
        <p className="mt-2 text-sm leading-6 text-muted-foreground">
          {description}
        </p>
        <div className="mt-6 flex flex-wrap justify-center gap-2">
          {onRetry && (
            <Button onClick={onRetry}>
              <HugeiconsIcon icon={RotateCcwIcon} data-icon="inline-start" />
              {retryLabel}
            </Button>
          )}
          <Button
            variant={onRetry ? "outline" : "default"}
            render={<Link href={homeHref} />}
          >
            <HugeiconsIcon icon={Home01Icon} data-icon="inline-start" />
            Back to servers
          </Button>
        </div>
      </div>
    </main>
  );
}

/** Friendly 404 for unknown routes and missing resources. */
export function NotFoundState({
  title = "Page not found",
  description = "That page doesn't exist, or you no longer have access to it.",
  homeHref = "/dashboard",
}: {
  title?: string;
  description?: string;
  homeHref?: string;
}) {
  return (
    <main
      id="main-content"
      className="flex min-h-svh items-center justify-center px-4 py-12"
    >
      <div className="w-full max-w-md rounded-xl border bg-card p-6 text-center shadow-xs">
        <span className="mx-auto grid size-12 place-items-center rounded-xl bg-muted text-muted-foreground">
          <HugeiconsIcon icon={CompassIcon} className="size-6" />
        </span>
        <p className="mt-4 font-mono text-xs text-muted-foreground">404</p>
        <h1 className="mt-1 text-lg font-semibold tracking-[-0.02em]">
          {title}
        </h1>
        <p className="mt-2 text-sm leading-6 text-muted-foreground">
          {description}
        </p>
        <Button className="mt-6 w-full" render={<Link href={homeHref} />}>
          <HugeiconsIcon icon={Home01Icon} data-icon="inline-start" />
          Back to servers
        </Button>
      </div>
    </main>
  );
}

/** Shape of a typical panel page while its server-rendered data loads. */
export function PageSkeleton({ rows = 3 }: { rows?: number }) {
  return (
    <div className="mx-auto w-full max-w-6xl px-4 py-8 sm:px-6 sm:py-10">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div className="space-y-2">
          <Skeleton className="h-9 w-44" />
          <Skeleton className="h-4 w-64" />
        </div>
        <Skeleton className="h-9 w-28 rounded-lg" />
      </div>
      <div className="mt-8 grid gap-2">
        {Array.from({ length: rows }, (_, index) => index + 1).map((row) => (
          <Skeleton key={row} className="h-[4.5rem] w-full rounded-xl" />
        ))}
      </div>
    </div>
  );
}

/** Server section skeleton with the left navigation rail in place. */
export function PanelSkeleton({ children }: { children?: ReactNode }) {
  return (
    <>
      <div className="hidden w-52 shrink-0 flex-col border-r bg-muted/20 md:flex">
        <div className="flex h-12 items-center gap-2 border-b px-2.5">
          <Skeleton className="size-9 rounded-lg" />
          <Skeleton className="h-3.5 w-24" />
        </div>
        <div className="grid gap-1.5 p-2">
          {[0, 1, 2, 3, 4].map((row) => (
            <Skeleton key={row} className="h-9 w-full rounded-lg" />
          ))}
        </div>
      </div>
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        {children ?? (
          <div className="min-h-0 flex-1 p-4 sm:p-6">
            <Skeleton className="h-full w-full rounded-xl" />
          </div>
        )}
      </div>
    </>
  );
}

export function InlineError({
  message,
  className,
}: {
  message: string;
  className?: string;
}) {
  return (
    <div
      role="alert"
      className={cn(
        "flex items-start gap-2 rounded-lg border border-destructive/20 bg-destructive/10 px-3 py-2.5 text-sm text-destructive",
        className,
      )}
    >
      <HugeiconsIcon icon={Alert01Icon} className="mt-0.5 size-4 shrink-0" />
      <span>{message}</span>
    </div>
  );
}
