import {
  ArrowLeft01Icon,
  BoxesIcon,
  Calendar01Icon,
  LayoutTemplateIcon,
  PlugIcon,
  UserIcon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon, type IconSvgElement } from "@hugeicons/react";
import Link from "next/link";
import type { ReactNode } from "react";
import { ServerAddress } from "@/components/server-address";
import { ServerAvatar } from "@/components/server-avatar";
import { LiveStatusBadge, ServerPowerControls } from "@/components/server-live";
import { apiGet } from "@/lib/api";
import { runtimeLabel } from "@/lib/software";
import type { ServerResponse } from "@/lib/types";
import { cn } from "@/lib/utils";

function Fact({
  icon: Icon,
  label,
  children,
}: {
  icon: IconSvgElement;
  label: string;
  children: ReactNode;
}) {
  return (
    <div className="flex min-w-0 items-start gap-2">
      <HugeiconsIcon
        icon={Icon}
        className="mt-0.5 size-4 shrink-0 text-muted-foreground"
      />
      <div className="min-w-0">
        <dt className="text-xs text-muted-foreground">{label}</dt>
        <dd className="truncate font-mono text-xs font-medium">{children}</dd>
      </div>
    </div>
  );
}

/** Server identity belongs on the console — the other sections stay full-bleed. */
export async function ServerIdentity({ serverId }: { serverId: number }) {
  const data = await apiGet<ServerResponse>(`/v0/servers/${serverId}`);
  if (!data) return null;
  const { server } = data;
  const created = new Date(server.created_at * 1000).toLocaleDateString("en", {
    dateStyle: "medium",
    timeZone: "UTC",
  });

  return (
    <div className="shrink-0">
      <Link
        href="/dashboard"
        className="inline-flex items-center gap-1.5 rounded-md text-sm font-medium text-muted-foreground outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50"
      >
        <HugeiconsIcon icon={ArrowLeft01Icon} className="size-4" />
        All servers
      </Link>
      <section className="mt-3 overflow-hidden rounded-xl border bg-card shadow-xs">
        <div className="p-4 sm:p-6">
          <div className="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
            <div className="flex min-w-0 items-center gap-3">
              <ServerAvatar
                name={server.name}
                icon={server.icon}
                size="lg"
                src={
                  server.avatar_key
                    ? `/v0/avatars/servers/${server.id}`
                    : undefined
                }
              />
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                  <h1 className="min-w-0 truncate text-xl font-semibold tracking-[-0.03em] sm:text-2xl">
                    {server.name}
                  </h1>
                  <LiveStatusBadge />
                </div>
                {server.description && (
                  <p className="mt-1.5 max-w-prose text-sm leading-6 text-muted-foreground">
                    {server.description}
                  </p>
                )}
              </div>
            </div>
            <ServerPowerControls />
          </div>
          <dl
            className={cn(
              "mt-5 grid gap-x-6 gap-y-4 border-t pt-4 text-xs sm:grid-cols-2",
              server.service ? "lg:grid-cols-5" : "lg:grid-cols-4",
            )}
          >
            <Fact icon={PlugIcon} label="Address">
              <ServerAddress port={server.port} exposure={server.exposure} />
            </Fact>
            <Fact
              icon={BoxesIcon}
              label={
                server.kind === "docker"
                  ? "Image"
                  : server.kind === "database"
                    ? "Engine"
                    : "Software"
              }
            >
              {runtimeLabel(server)}
            </Fact>
            <Fact icon={UserIcon} label="Owner">
              {server.owner.username}
            </Fact>
            <Fact icon={Calendar01Icon} label="Created">
              {created}
            </Fact>
            {server.service && (
              <Fact icon={LayoutTemplateIcon} label="Template">
                <span title={server.service.key}>{server.service.name}</span>
                {server.service.available === false && (
                  <span className="text-muted-foreground"> (deleted)</span>
                )}
              </Fact>
            )}
          </dl>
        </div>
      </section>
    </div>
  );
}
