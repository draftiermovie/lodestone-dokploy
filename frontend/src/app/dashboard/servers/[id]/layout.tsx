import { notFound } from "next/navigation";
import { type ReactNode, Suspense } from "react";
import { FileEditorProvider } from "@/components/file-editor-provider";
import { ServerLiveProvider } from "@/components/server-live";
import { ServerSidebar } from "@/components/server-sidebar";
import { ServerTabs } from "@/components/server-tabs";
import { SessionExpired } from "@/components/session-expired";
import { PanelSkeleton } from "@/components/state-views";
import { apiGet } from "@/lib/api";
import type { ServerResponse } from "@/lib/types";

// This layout loads the server behind a Suspense boundary; skip instant
// validation until the data fetch moves into each page segment.
export const instant = false;

type Params = LayoutProps<"/dashboard/servers/[id]">["params"];

export default function ServerLayout({
  children,
  params,
}: {
  children: ReactNode;
  params: Params;
}) {
  return (
    <div
      data-server-layout
      className="flex h-[calc(100dvh-3.5rem)] min-h-[32rem]"
    >
      <Suspense fallback={<ServerLoading />}>
        <ServerShell params={params}>{children}</ServerShell>
      </Suspense>
    </div>
  );
}

function ServerLoading() {
  return <PanelSkeleton />;
}

async function ServerShell({
  params,
  children,
}: {
  params: Params;
  children: ReactNode;
}) {
  const { id } = await params;
  if (!/^\d+$/.test(id)) notFound();
  const data = await apiGet<ServerResponse>(`/v0/servers/${id}`);
  if (!data) return <SessionExpired />;

  const navigation = (
    <ServerTabs
      serverId={data.server.id}
      kind={data.server.kind}
      database={Boolean(data.server.database)}
    />
  );

  return (
    <ServerLiveProvider
      serverId={data.server.id}
      initialStatus={data.server.status}
      initialContainerState={data.container_state}
      initialInstalling={data.server.installing}
    >
      <ServerSidebar
        serverId={data.server.id}
        name={data.server.name}
        icon={data.server.icon}
        kind={data.server.kind}
        database={Boolean(data.server.database)}
        avatarKey={data.server.avatar_key}
      />
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <div className="shrink-0 border-b bg-background/95 md:hidden">
          {navigation}
        </div>
        <div className="min-h-0 flex-1 overflow-hidden">
          <FileEditorProvider
            serverId={data.server.id}
            serverKind={data.server.kind}
            permissions={data.permissions}
          >
            {children}
          </FileEditorProvider>
        </div>
      </div>
    </ServerLiveProvider>
  );
}
