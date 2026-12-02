"use client";

import { LoaderCircleIcon } from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import { useRouter } from "next/navigation";
import { type FormEvent, useState } from "react";
import { toast } from "sonner";
import { RequiredMark } from "@/components/required-mark";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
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
import { Textarea } from "@/components/ui/textarea";
import { apiRequest, causeMessage } from "@/lib/client-api";
import { serviceSummary } from "@/lib/services";
import type { Collection, ServiceDefinition } from "@/lib/types";

const MAX_NAME = 100;
const MAX_DESCRIPTION = 500;

/**
 * Create a collection (`collection === null`) or edit an existing one: name,
 * description and which service definitions it groups.
 */
export function CollectionDialog({
  open,
  collection,
  services,
  collections,
  onClose,
}: {
  open: boolean;
  collection: Collection | null;
  services: ServiceDefinition[];
  /** All collections, so services already grouped elsewhere can be hidden. */
  collections: Collection[];
  onClose: () => void;
}) {
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      <DialogContent className="sm:max-w-lg">
        {open && (
          <CollectionForm
            key={collection?.id ?? "new"}
            collection={collection}
            services={services}
            collections={collections}
            onDone={onClose}
          />
        )}
      </DialogContent>
    </Dialog>
  );
}

function CollectionForm({
  collection,
  services,
  collections,
  onDone,
}: {
  collection: Collection | null;
  services: ServiceDefinition[];
  collections: Collection[];
  onDone: () => void;
}) {
  const router = useRouter();
  // A service may only belong to one collection. Hide every service already
  // assigned elsewhere; while editing, keep the ones in this collection so
  // they can stay selected or be unchecked.
  const assignedElsewhere = new Set(
    collections
      .filter((item) => item.id !== collection?.id)
      .flatMap((item) => item.services),
  );
  const availableServices = services.filter(
    (service) => !assignedElsewhere.has(service.key),
  );
  const available = new Set(availableServices.map((service) => service.key));
  const unavailable = (collection?.services ?? []).filter(
    (key) => !available.has(key),
  );
  const [name, setName] = useState(collection?.name ?? "");
  const [description, setDescription] = useState(collection?.description ?? "");
  const [selected, setSelected] = useState<Set<string>>(
    () =>
      new Set((collection?.services ?? []).filter((key) => available.has(key))),
  );
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);

  function toggle(key: string, checked: boolean) {
    setSelected((current) => {
      const next = new Set(current);
      if (checked) next.add(key);
      else next.delete(key);
      return next;
    });
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) {
      setError("Give the collection a name.");
      return;
    }
    if (trimmed.length > MAX_NAME) {
      setError(`Names can be at most ${MAX_NAME} characters.`);
      return;
    }
    if (description.trim().length > MAX_DESCRIPTION) {
      setError(`Descriptions can be at most ${MAX_DESCRIPTION} characters.`);
      return;
    }

    setError(null);
    setPending(true);
    const body = {
      name: trimmed,
      description: description.trim(),
      services: [...selected],
    };
    try {
      if (collection) {
        await apiRequest<Collection>(`/v0/admin/collections/${collection.id}`, {
          method: "PATCH",
          body,
          fallbackError: "Could not save the collection.",
        });
        toast.success("Collection saved");
      } else {
        await apiRequest<Collection>("/v0/admin/collections", {
          method: "POST",
          body,
          fallbackError: "Could not create the collection.",
        });
        toast.success("Collection created");
      }
      onDone();
      router.refresh();
    } catch (cause) {
      setError(causeMessage(cause, "Could not save the collection."));
      setPending(false);
    }
  }

  return (
    <form onSubmit={handleSubmit} noValidate className="grid gap-4">
      <DialogHeader>
        <DialogTitle>
          {collection ? "Edit collection" : "New collection"}
        </DialogTitle>
        <DialogDescription>
          Collections group service templates. They are offered together when an
          admin creates a server.
        </DialogDescription>
      </DialogHeader>

      <div className="grid gap-2">
        <Label htmlFor="collection-name">
          Name
          <RequiredMark />
        </Label>
        <Input
          id="collection-name"
          required
          maxLength={MAX_NAME}
          autoComplete="off"
          disabled={pending}
          placeholder="Minecraft"
          value={name}
          onChange={(event) => setName(event.target.value)}
          aria-invalid={(error !== null && !name.trim()) || undefined}
        />
      </div>

      <div className="grid gap-2">
        <Label htmlFor="collection-description">Description</Label>
        <Textarea
          id="collection-description"
          maxLength={MAX_DESCRIPTION}
          disabled={pending}
          placeholder="What kind of services belong here?"
          value={description}
          onChange={(event) => setDescription(event.target.value)}
          rows={2}
        />
      </div>

      <fieldset className="grid gap-2" disabled={pending}>
        <legend className="mb-2 text-sm font-medium">
          Services{" "}
          <span className="font-normal text-muted-foreground">
            ({selected.size} selected)
          </span>
        </legend>
        <p className="text-xs text-muted-foreground">
          Only services not already in another collection are shown.
        </p>
        {availableServices.length === 0 ? (
          <p className="rounded-lg border border-dashed px-3 py-4 text-center text-sm text-muted-foreground">
            No unassigned service definitions yet. Create one inside a
            collection first.
          </p>
        ) : (
          <div className="grid max-h-64 gap-1.5 overflow-y-auto pr-1">
            {availableServices.map((service) => (
              <Label
                key={service.key}
                className="items-start gap-3 rounded-lg border px-3 py-2.5 font-normal transition-colors has-data-checked:border-[var(--lodestone-clay)]/40 has-data-checked:bg-[var(--lodestone-clay)]/5"
              >
                <Checkbox
                  checked={selected.has(service.key)}
                  onCheckedChange={(checked) =>
                    toggle(service.key, checked === true)
                  }
                  className="mt-0.5"
                />
                <span className="grid min-w-0 gap-0.5">
                  <span className="truncate font-medium">{service.name}</span>
                  <span className="truncate text-xs text-muted-foreground">
                    {serviceSummary(service)} ·{" "}
                    <code className="font-mono">{service.key}</code>
                  </span>
                </span>
              </Label>
            ))}
          </div>
        )}
        {unavailable.length > 0 && (
          <p className="text-xs text-muted-foreground">
            Missing or invalid definitions are dropped when you save:{" "}
            {unavailable.map((key, index) => (
              <span key={key}>
                {index > 0 && ", "}
                <code className="font-mono">{key}</code>
              </span>
            ))}
          </p>
        )}
      </fieldset>

      {error && (
        <p
          role="alert"
          aria-live="polite"
          className="rounded-lg bg-destructive/10 px-3 py-2 text-sm text-destructive"
        >
          {error}
        </p>
      )}

      <DialogFooter>
        <DialogClose render={<Button variant="outline" disabled={pending} />}>
          Cancel
        </DialogClose>
        <Button type="submit" disabled={pending}>
          {pending && (
            <HugeiconsIcon
              icon={LoaderCircleIcon}
              className="animate-spin"
              data-icon="inline-start"
            />
          )}
          {collection ? "Save collection" : "Create collection"}
        </Button>
      </DialogFooter>
    </form>
  );
}
