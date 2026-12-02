import type { Metadata } from "next";
import { Suspense } from "react";
import { ServerUsage } from "@/components/server-usage";
import { Skeleton } from "@/components/ui/skeleton";
import { apiGet } from "@/lib/api";
import type { ServerResponse } from "@/lib/types";

export const metadata: Metadata = { title: "Usage" };

export default function ServerUsagePage({
  params,
}: PageProps<"/dashboard/servers/[id]/usage">) {
  return (
    <Suspense
      fallback={
        <div className="space-y-3 p-4 sm:p-6" aria-busy>
          <Skeleton className="h-8 w-40" />
          <Skeleton className="h-64 w-full rounded-xl" />
          <Skeleton className="h-64 w-full rounded-xl" />
        </div>
      }
    >
      <Usage params={params} />
    </Suspense>
  );
}

async function Usage({
  params,
}: {
  params: PageProps<"/dashboard/servers/[id]/usage">["params"];
}) {
  const { id } = await params;
  const data = await apiGet<ServerResponse>(`/v0/servers/${id}`);
  return (
    <div className="h-full min-h-0 overflow-auto p-4 sm:p-6">
      <ServerUsage
        serverId={Number(id)}
        memoryLimitMb={data?.server.memoryMb || undefined}
      />
    </div>
  );
}
