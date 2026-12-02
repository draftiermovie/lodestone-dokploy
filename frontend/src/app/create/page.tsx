import type { Metadata } from "next";
import { redirect } from "next/navigation";
import { Suspense } from "react";
import {
  CreateServerForm,
  type TemplateGroup,
} from "@/components/create-server-form";
import { PanelShell } from "@/components/panel-shell";
import { Skeleton } from "@/components/ui/skeleton";
import { apiGet } from "@/lib/api";
import { getCurrentUser } from "@/lib/auth";
import { can } from "@/lib/permissions";
import type {
  CollectionsResponse,
  DatabaseEnginesResponse,
  ServicesResponse,
  UsersResponse,
} from "@/lib/types";

export const metadata: Metadata = { title: "Create a service" };

export default function CreatePage() {
  return (
    <PanelShell>
      <Suspense fallback={<CreateSkeleton />}>
        <Create />
      </Suspense>
    </PanelShell>
  );
}

function CreateSkeleton() {
  return (
    <div className="mx-auto w-full max-w-3xl px-4 py-8 sm:px-6 sm:py-10">
      <Skeleton className="h-4 w-28" />
      <Skeleton className="mt-3 h-9 w-52" />
      <Skeleton className="mt-2 h-4 w-72" />
      <div className="mt-8 grid gap-5">
        <Skeleton className="h-40 w-full rounded-xl" />
        <Skeleton className="h-96 w-full rounded-xl" />
        <Skeleton className="h-40 w-full rounded-xl" />
      </div>
    </div>
  );
}

async function Create() {
  const user = await getCurrentUser();
  if (!user) redirect("/login");
  if (!can(user, "servers.create")) redirect("/dashboard");

  const [userData, collectionData, serviceData, engineData] = await Promise.all(
    [
      apiGet<UsersResponse>("/v0/users"),
      apiGet<CollectionsResponse>("/v0/admin/collections"),
      apiGet<ServicesResponse>("/v0/admin/services"),
      apiGet<DatabaseEnginesResponse>("/v0/databases/engines"),
    ],
  );
  const users = userData?.users ?? [];

  // Collections become template groups; members whose definition is missing
  // or invalid are left out, and empty groups are not offered.
  const services = new Map(
    (serviceData?.services ?? []).map((service) => [service.key, service]),
  );
  const templates: TemplateGroup[] = (collectionData?.collections ?? [])
    .map((collection) => ({
      id: collection.id,
      name: collection.name,
      services: collection.services.flatMap((key) => {
        const service = services.get(key);
        return service ? [service] : [];
      }),
    }))
    .filter((group) => group.services.length > 0);

  return (
    <CreateServerForm
      currentUser={user}
      users={users}
      templates={templates}
      engines={engineData?.engines ?? []}
    />
  );
}
