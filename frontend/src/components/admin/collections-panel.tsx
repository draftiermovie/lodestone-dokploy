"use client";

import {
  ArrowUpRightIcon,
  Layers01Icon,
  PencilEdit02Icon,
  PlusIcon,
  TrashIcon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useState } from "react";
import { toast } from "sonner";
import { CollectionDialog } from "@/components/admin/collection-dialog";
import { ConfirmDeleteDialog } from "@/components/admin/confirm-delete-dialog";
import { Badge } from "@/components/ui/badge";
import { Button, buttonVariants } from "@/components/ui/button";
import { apiRequest, causeMessage } from "@/lib/client-api";
import type { Collection, ServiceDefinition } from "@/lib/types";

/** Collections index: nests only. Services live inside each collection. */
export function CollectionsPanel({
  collections,
  services,
  canManageCollections,
}: {
  collections: Collection[];
  services: ServiceDefinition[];
  canManageCollections: boolean;
}) {
  const router = useRouter();
  const [collectionDialog, setCollectionDialog] = useState<{
    collection: Collection | null;
  } | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<Collection | null>(null);

  const assigned = new Set(collections.flatMap((item) => item.services));
  const unassigned = services.filter((service) => !assigned.has(service.key));

  async function removeCollection(collection: Collection) {
    try {
      await apiRequest(`/v0/admin/collections/${collection.id}`, {
        method: "DELETE",
        fallbackError: "Could not delete the collection.",
      });
    } catch (cause) {
      toast.error(causeMessage(cause, "Could not delete the collection."));
      throw cause;
    }
    toast.success(`Deleted ${collection.name}`);
    router.refresh();
  }

  return (
    <div className="grid gap-4">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h2 className="font-medium">Collections</h2>
          <p className="mt-1 text-xs text-muted-foreground">
            Groups of services offered together on the create-server page.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {unassigned.length > 0 && (
            <Link
              href="/admin/collections/unassigned"
              className={buttonVariants({ variant: "outline", size: "sm" })}
            >
              Unassigned services
              <Badge variant="secondary" className="ml-1">
                {unassigned.length}
              </Badge>
            </Link>
          )}
          {canManageCollections && (
            <Button
              type="button"
              size="sm"
              onClick={() => setCollectionDialog({ collection: null })}
            >
              <HugeiconsIcon icon={PlusIcon} data-icon="inline-start" />
              New collection
            </Button>
          )}
        </div>
      </div>

      {collections.length === 0 ? (
        <div className="flex flex-col items-center rounded-xl border border-dashed px-6 py-12 text-center">
          <span className="grid size-12 place-items-center rounded-xl border bg-muted/50 text-muted-foreground">
            <HugeiconsIcon icon={Layers01Icon} className="size-5" />
          </span>
          <h3 className="mt-4 font-medium">No collections yet</h3>
          <p className="mt-1 max-w-sm text-sm leading-6 text-muted-foreground">
            Create a collection to group services, for example all Minecraft
            templates.
          </p>
          {canManageCollections && (
            <Button
              type="button"
              className="mt-5"
              onClick={() => setCollectionDialog({ collection: null })}
            >
              <HugeiconsIcon icon={PlusIcon} data-icon="inline-start" />
              New collection
            </Button>
          )}
        </div>
      ) : (
        <ul className="grid gap-3 sm:grid-cols-2">
          {collections.map((collection) => (
            <li key={collection.id} className="group/card relative">
              <Link
                href={`/admin/collections/${collection.id}`}
                className="group flex h-full flex-col gap-3 rounded-xl border bg-card p-4 outline-none transition-colors hover:border-foreground/20 hover:bg-accent/40 focus-visible:ring-3 focus-visible:ring-ring/50"
              >
                <div className="flex items-start gap-3">
                  <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-[var(--lodestone-clay)]/10 text-[var(--lodestone-clay)]">
                    <HugeiconsIcon icon={Layers01Icon} className="size-4" />
                  </span>
                  <div className="min-w-0 flex-1">
                    <h3 className="truncate font-medium">{collection.name}</h3>
                    <p className="line-clamp-2 text-xs text-muted-foreground">
                      {collection.description || "No description"}
                    </p>
                  </div>
                  <HugeiconsIcon
                    icon={ArrowUpRightIcon}
                    className="size-4 shrink-0 text-muted-foreground transition-transform group-hover:translate-x-0.5 group-hover:-translate-y-0.5"
                  />
                </div>
                <div className="mt-auto flex items-center gap-2 text-xs text-muted-foreground">
                  <Badge variant="secondary">
                    {collection.services.length}{" "}
                    {collection.services.length === 1 ? "service" : "services"}
                  </Badge>
                  <span>Open collection</span>
                </div>
              </Link>
              {canManageCollections && (
                <div className="absolute top-3 right-9 flex gap-1 rounded-lg bg-card/90 p-0.5 opacity-0 backdrop-blur transition-opacity group-hover/card:opacity-100 focus-within:opacity-100">
                  <button
                    type="button"
                    aria-label={`Edit ${collection.name}`}
                    onClick={() => setCollectionDialog({ collection })}
                    className="rounded-md p-1.5 text-muted-foreground hover:bg-accent hover:text-foreground"
                  >
                    <HugeiconsIcon icon={PencilEdit02Icon} className="size-4" />
                  </button>
                  <button
                    type="button"
                    aria-label={`Delete ${collection.name}`}
                    onClick={() => setDeleteTarget(collection)}
                    className="rounded-md p-1.5 text-muted-foreground hover:bg-destructive/10 hover:text-destructive"
                  >
                    <HugeiconsIcon icon={TrashIcon} className="size-4" />
                  </button>
                </div>
              )}
            </li>
          ))}
        </ul>
      )}

      <CollectionDialog
        open={collectionDialog !== null}
        collection={collectionDialog?.collection ?? null}
        services={services}
        collections={collections}
        onClose={() => setCollectionDialog(null)}
      />
      <ConfirmDeleteDialog
        open={deleteTarget !== null}
        title={`Delete ${deleteTarget?.name ?? "collection"}?`}
        description="The collection is removed. Its service definitions and any servers created from them are not affected."
        action="Delete collection"
        onConfirm={() =>
          deleteTarget ? removeCollection(deleteTarget) : Promise.resolve()
        }
        onClose={() => setDeleteTarget(null)}
      />
    </div>
  );
}
