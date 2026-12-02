import {
  BoxesIcon,
  ChevronRightIcon,
  PlugIcon,
  PlusIcon,
  ServerIcon,
  UserIcon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import type { Metadata } from "next";
import Link from "next/link";
import { redirect } from "next/navigation";
import { Suspense } from "react";
import { ServerAvatar } from "@/components/server-avatar";
import { ServerStatusBadge } from "@/components/server-status-badge";
import { InlineError, PageSkeleton } from "@/components/state-views";
import { buttonVariants } from "@/components/ui/button";
import { apiGet } from "@/lib/api";
import { getCurrentUser } from "@/lib/auth";
import { can } from "@/lib/permissions";
import { runtimeLabel } from "@/lib/software";
import type { ServersResponse } from "@/lib/types";

export const metadata: Metadata = { title: "Servers" };

export default function DashboardPage() {
  return (
    <Suspense fallback={<DashboardSkeleton />}>
      <Dashboard />
    </Suspense>
  );
}

function DashboardSkeleton() {
  return <PageSkeleton rows={3} />;
}

async function Dashboard() {
  const [user, serverData] = await Promise.all([
    getCurrentUser(),
    apiGet<ServersResponse>("/v0/servers"),
  ]);
  if (!user) redirect("/login");
  const servers = serverData?.servers ?? [];

  return (
    <div className="mx-auto w-full max-w-6xl px-4 py-8 sm:px-6 sm:py-10">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <h1 className="text-2xl font-semibold tracking-[-0.03em] sm:text-3xl">
            Servers
          </h1>
          <p className="mt-1 text-sm text-muted-foreground">
            {servers.length === 0
              ? "You have no servers yet."
              : servers.length === 1
                ? "1 server you own or created."
                : `${servers.length} servers you own or created.`}
          </p>
        </div>
        {can(user, "servers.create") && (
          <Link href="/create" className={buttonVariants()}>
            <HugeiconsIcon icon={PlusIcon} data-icon="inline-start" />
            Create server
          </Link>
        )}
      </div>

      {!serverData && (
        <InlineError
          className="mt-6"
          message="Couldn't load your servers. Refresh the page to try again."
        />
      )}

      {servers.length === 0 ? (
        <div className="mt-8 flex flex-col items-center rounded-xl border border-dashed px-6 py-16 text-center">
          <span className="grid size-12 place-items-center rounded-xl border bg-muted/50 text-muted-foreground">
            <HugeiconsIcon icon={ServerIcon} className="size-5" />
          </span>
          <h2 className="mt-4 font-medium">No servers yet</h2>
          <p className="mt-1 max-w-sm text-sm leading-6 text-muted-foreground">
            Create a server, then use its console and files right here.
          </p>
        </div>
      ) : (
        <ul className="mt-8 grid gap-2">
          {servers.map((server) => (
            <li key={server.id}>
              <Link
                href={
                  server.kind === "blank"
                    ? `/dashboard/servers/${server.id}/settings`
                    : `/dashboard/servers/${server.id}`
                }
                className="group flex items-center gap-3 rounded-xl border bg-card px-3 py-3 shadow-xs outline-none transition-colors hover:border-foreground/20 hover:bg-accent/40 focus-visible:ring-3 focus-visible:ring-ring/50 sm:gap-4 sm:px-4"
              >
                <ServerAvatar
                  name={server.name}
                  icon={server.icon}
                  src={
                    server.avatar_key
                      ? `/v0/avatars/servers/${server.id}`
                      : undefined
                  }
                />
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1">
                    <h2 className="truncate font-medium">{server.name}</h2>
                    <ServerStatusBadge
                      status={server.status}
                      containerState={server.container_state}
                      installing={server.installing}
                    />
                  </div>
                  <p className="mt-0.5 truncate text-sm text-muted-foreground">
                    {server.description || "No description"}
                  </p>
                </div>
                <dl className="hidden shrink-0 grid-cols-[auto_auto] items-center gap-x-6 gap-y-1 text-xs text-muted-foreground md:grid">
                  <dt className="sr-only">Type</dt>
                  <dd className="inline-flex items-center gap-1.5">
                    <HugeiconsIcon icon={BoxesIcon} className="size-3.5" />
                    {runtimeLabel(server)}
                  </dd>
                  <dt className="sr-only">Owner</dt>
                  <dd className="inline-flex items-center gap-1.5">
                    <HugeiconsIcon icon={UserIcon} className="size-3.5" />
                    {server.owner.username}
                  </dd>
                  {server.kind !== "blank" && (
                    <>
                      <dt className="sr-only">Port</dt>
                      <dd className="inline-flex items-center justify-end gap-1.5 font-mono tabular-nums">
                        <HugeiconsIcon icon={PlugIcon} className="size-3.5" />
                        {server.port}
                      </dd>
                    </>
                  )}
                </dl>
                <HugeiconsIcon
                  icon={ChevronRightIcon}
                  className="size-4 shrink-0 text-muted-foreground transition-transform group-hover:translate-x-0.5 motion-reduce:transition-none"
                />
              </Link>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
