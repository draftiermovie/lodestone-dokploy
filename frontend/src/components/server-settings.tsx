"use client";

import {
  ContainerIcon,
  Database01Icon,
  FileCodeIcon,
  InfoIcon,
  LayoutTemplateIcon,
  LoaderCircleIcon,
  LockKeyholeIcon,
  ServerIcon,
  TrashIcon,
  TriangleAlertIcon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import { useRouter } from "next/navigation";
import { type FormEvent, type ReactNode, useRef, useState } from "react";
import { toast } from "sonner";
import { AvatarPicker } from "@/components/avatar-picker";
import { ComposeEditor } from "@/components/compose-editor";
import { ServerAvatar } from "@/components/server-avatar";
import { ServerNetworkAccess } from "@/components/server-network-access";
import { ServerSftp } from "@/components/server-sftp";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Textarea } from "@/components/ui/textarea";
import { errorMessage } from "@/lib/files";
import { syncMinecraftIcon } from "@/lib/minecraft-icon";
import { runtimeLabel } from "@/lib/software";
import type { Server, ServerResponse, UserSummary } from "@/lib/types";
import { cn } from "@/lib/utils";

const MIN_PORT = 1024;
const MAX_PORT = 65535;

type IconChoice = Server["icon"];

function SectionLabel({ children }: { children: ReactNode }) {
  return (
    <legend className="text-xs font-semibold tracking-wide text-muted-foreground uppercase">
      {children}
    </legend>
  );
}

/** Settings for a service: identity and access on the left, definition on the right. */
export function ServerSettings({
  server,
  users,
  canManage,
}: {
  server: Server;
  users: UserSummary[];
  canManage: boolean;
}) {
  const router = useRouter();
  const [name, setName] = useState(server.name);
  const [description, setDescription] = useState(server.description);
  const [port, setPort] = useState(String(server.port));
  const [ownerId, setOwnerId] = useState(String(server.owner.id));
  const [icon, setIcon] = useState<IconChoice>(server.icon);
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);

  /** Mirror the panel icon into Minecraft's server list. */
  async function updateMinecraftIcon(
    source: Parameters<typeof syncMinecraftIcon>[0],
  ) {
    if (server.kind !== "minecraft") {
      return;
    }
    try {
      await syncMinecraftIcon(source);
      toast.success("Minecraft server icon updated", {
        description: "Players see it after the next server restart.",
      });
    } catch (cause) {
      toast.error(
        cause instanceof Error
          ? cause.message
          : "Could not update the Minecraft icon.",
      );
    }
  }

  const nameRef = useRef<HTMLInputElement>(null);
  const portRef = useRef<HTMLInputElement>(null);
  const errorRef = useRef<HTMLParagraphElement>(null);

  const ownerItems = users.map((user) => ({
    value: String(user.id),
    label:
      user.id === Number(ownerId)
        ? `${user.username} (current)`
        : user.username,
  }));

  function fail(message: string, focus?: "name" | "port") {
    setError(message);
    if (focus === "name") nameRef.current?.focus();
    else if (focus === "port") portRef.current?.focus();
    else errorRef.current?.focus();
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!canManage) {
      fail("Only the owner can change these settings.");
      return;
    }
    const trimmed = name.trim();
    if (!trimmed) {
      fail("Enter a service name.", "name");
      return;
    }
    const parsedPort = Number(port);
    if (
      server.kind !== "blank" &&
      (!Number.isInteger(parsedPort) ||
        parsedPort < MIN_PORT ||
        parsedPort > MAX_PORT)
    ) {
      fail(`Choose a port between ${MIN_PORT} and ${MAX_PORT}.`, "port");
      return;
    }

    setError(null);
    setPending(true);
    try {
      const response = await window.fetch(`/v0/servers/${server.id}`, {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          name: trimmed,
          description: description.trim(),
          port: parsedPort,
          owner_id: Number(ownerId),
          icon,
        }),
      });
      if (!response.ok) {
        throw new Error(
          await errorMessage(response, "Could not save the settings."),
        );
      }
      const updated = (await response.json()) as ServerResponse;
      setName(updated.server.name);
      setDescription(updated.server.description);
      setPort(String(updated.server.port));
      setOwnerId(String(updated.server.owner.id));
      setIcon(updated.server.icon);
      toast.success("Settings saved");
      if (
        !updated.server.avatar_key &&
        (updated.server.icon !== server.icon ||
          updated.server.name !== server.name)
      ) {
        void updateMinecraftIcon(updated.server);
      }
      router.refresh();
    } catch (cause) {
      fail(
        cause instanceof Error ? cause.message : "Could not save the settings.",
      );
    } finally {
      setPending(false);
    }
  }

  const RuntimeIcon =
    server.kind === "docker"
      ? ContainerIcon
      : server.kind === "blank"
        ? FileCodeIcon
        : server.kind === "database"
          ? Database01Icon
          : ServerIcon;
  const runtimeText =
    server.kind === "blank" ? "Blank project" : runtimeLabel(server);

  return (
    <div className="grid gap-6 lg:grid-cols-[minmax(0,1fr)_minmax(20rem,0.8fr)]">
      <form
        method="post"
        onSubmit={handleSubmit}
        className="rounded-xl border bg-card shadow-xs"
      >
        <header className="flex items-start gap-3 rounded-t-xl border-b px-5 py-4">
          <span className="grid size-10 shrink-0 place-items-center rounded-lg border bg-muted/50 text-muted-foreground">
            <HugeiconsIcon icon={RuntimeIcon} className="size-4" />
          </span>
          <div className="min-w-0">
            <h2
              id="settings-heading"
              className="text-lg font-medium tracking-[-0.02em]"
            >
              Service settings
            </h2>
            <p className="mt-1 text-sm text-muted-foreground">
              Identity, ownership, and appearance for {server.name}.
            </p>
          </div>
        </header>

        <div className="grid gap-6 px-5 py-5">
          {!canManage && (
            <p className="flex items-start gap-2 rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-sm text-amber-800 dark:text-amber-300">
              <HugeiconsIcon
                icon={LockKeyholeIcon}
                className="mt-0.5 size-4 shrink-0"
              />
              Only the owner can change these settings.
            </p>
          )}

          <fieldset disabled={!canManage} className="grid gap-4">
            <SectionLabel>Identity</SectionLabel>
            <div className="grid gap-2">
              <Label htmlFor="settings-name">Name</Label>
              <Input
                ref={nameRef}
                id="settings-name"
                name="name"
                required
                maxLength={64}
                autoComplete="off"
                value={name}
                onChange={(event) => setName(event.target.value)}
                aria-invalid={error !== null && !name.trim()}
              />
            </div>
            <div className="grid gap-2">
              <Label htmlFor="settings-description">Description</Label>
              <Textarea
                id="settings-description"
                name="description"
                maxLength={500}
                placeholder="What is this service for?"
                value={description}
                onChange={(event) => setDescription(event.target.value)}
                onKeyDown={(event) => {
                  if (
                    event.key === "Enter" &&
                    (event.metaKey || event.ctrlKey)
                  ) {
                    event.preventDefault();
                    event.currentTarget.form?.requestSubmit();
                  }
                }}
              />
              <p className="text-xs text-muted-foreground">
                Press ⌘/Ctrl+Enter to save.
              </p>
            </div>
          </fieldset>

          <div className="border-t" />

          <fieldset disabled={!canManage} className="grid gap-4">
            <SectionLabel>Deployment</SectionLabel>
            {server.kind !== "blank" && (
              <div className="grid gap-2">
                <Label htmlFor="settings-port">Host port</Label>
                <Input
                  ref={portRef}
                  id="settings-port"
                  name="port"
                  inputMode="numeric"
                  pattern="[0-9]*"
                  autoComplete="off"
                  value={port}
                  onChange={(event) => setPort(event.target.value)}
                  aria-invalid={
                    error !== null &&
                    (Number(port) < MIN_PORT || Number(port) > MAX_PORT)
                  }
                />
                <p className="text-xs text-muted-foreground">
                  A changed port takes effect when the container is recreated.
                </p>
              </div>
            )}
            <div className="grid gap-2">
              <Label htmlFor="settings-owner">Owner</Label>
              <Select
                items={ownerItems}
                value={ownerId}
                onValueChange={(value) => value !== null && setOwnerId(value)}
                disabled={!canManage}
              >
                <SelectTrigger id="settings-owner" className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {ownerItems.map((item) => (
                    <SelectItem key={item.value} value={item.value}>
                      {item.label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
          </fieldset>

          <div className="border-t" />

          <fieldset disabled={!canManage} className="grid gap-3">
            <SectionLabel>Appearance</SectionLabel>
            <div className="grid grid-cols-2 gap-3">
              {(["letter", "logo"] as const).map((choice) => (
                <Button
                  key={choice}
                  type="button"
                  variant="outline"
                  aria-pressed={icon === choice}
                  onClick={() => setIcon(choice)}
                  className={cn(
                    "h-auto min-h-16 cursor-pointer justify-start gap-3 rounded-lg px-3 py-2 text-left",
                    icon === choice &&
                      "border-[var(--lodestone-clay)] bg-accent/50 ring-1 ring-[var(--lodestone-clay)]",
                  )}
                >
                  <ServerAvatar name={name} icon={choice} />
                  <span className="text-sm font-medium">
                    {choice === "letter" ? "First letter" : "Lodestone logo"}
                  </span>
                </Button>
              ))}
            </div>
          </fieldset>

          {error && (
            <p
              ref={errorRef}
              role="alert"
              tabIndex={-1}
              className="rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-sm text-destructive outline-none"
            >
              {error}
            </p>
          )}
          <p aria-live="polite" className="sr-only">
            {pending ? "Saving settings" : ""}
          </p>
        </div>

        <footer className="sticky bottom-0 z-10 flex flex-wrap items-center justify-between gap-3 rounded-b-xl border-t bg-card/95 px-5 py-4 backdrop-blur">
          <p className="text-xs text-muted-foreground">
            Changes are saved to this service only.
          </p>
          <Button type="submit" disabled={!canManage || pending}>
            {pending && (
              <HugeiconsIcon
                icon={LoaderCircleIcon}
                className="animate-spin motion-reduce:animate-none"
                data-icon="inline-start"
              />
            )}
            Save changes
          </Button>
        </footer>
      </form>

      <aside className="grid content-start gap-6">
        <section
          aria-labelledby="picture-heading"
          className="rounded-xl border bg-card p-5 shadow-xs"
        >
          <h3
            id="picture-heading"
            className="text-sm font-medium tracking-tight"
          >
            Picture
          </h3>
          <p className="mt-1 text-sm text-muted-foreground">
            Shown next to this service throughout the panel.
          </p>
          <div className="mt-4">
            <AvatarPicker
              endpoint={`servers/${server.id}`}
              name={server.name}
              src={
                server.avatar_key
                  ? `/v0/avatars/servers/${server.id}`
                  : undefined
              }
              canEdit={canManage}
              onUploaded={(key) => {
                router.refresh();
                void updateMinecraftIcon({ ...server, avatar_key: key });
              }}
              onRemoved={() => {
                router.refresh();
                void updateMinecraftIcon({ ...server, avatar_key: undefined });
              }}
            />
          </div>
        </section>

        {server.kind === "blank" ? (
          <section
            aria-labelledby="definition-heading"
            className="rounded-xl border bg-card p-5 shadow-xs"
          >
            <header className="mb-4">
              <h3
                id="definition-heading"
                className="text-sm font-medium tracking-tight"
              >
                Definition
              </h3>
              <p className="mt-1 text-sm text-muted-foreground">
                Describe the services this project runs in{" "}
                <code className="font-mono text-foreground">compose.yaml</code>.
              </p>
            </header>
            <ComposeEditor serverId={server.id} embedded />
          </section>
        ) : (
          <section
            aria-labelledby="runtime-heading"
            className="rounded-xl border bg-card p-5 shadow-xs"
          >
            <h3
              id="runtime-heading"
              className="text-sm font-medium tracking-tight"
            >
              Runtime
            </h3>
            <div className="mt-4 flex items-center gap-3">
              <span className="grid size-10 shrink-0 place-items-center rounded-lg border bg-muted/50 text-muted-foreground">
                <HugeiconsIcon icon={RuntimeIcon} className="size-4" />
              </span>
              <div className="min-w-0">
                <p className="truncate font-mono text-sm font-medium">
                  {runtimeText}
                </p>
                <p className="text-xs text-muted-foreground capitalize">
                  {server.kind} service
                </p>
              </div>
            </div>
            <dl className="mt-4 grid gap-3 border-t pt-4 text-sm">
              <div className="flex items-center justify-between gap-3">
                <dt className="text-muted-foreground">Status</dt>
                <dd className="font-medium capitalize">
                  {server.installing ? "Installing" : server.status}
                </dd>
              </div>
              <div className="flex items-center justify-between gap-3">
                <dt className="text-muted-foreground">Port</dt>
                <dd className="font-mono tabular-nums">{server.port}</dd>
              </div>
            </dl>
          </section>
        )}

        {server.kind !== "blank" && (
          <ServerNetworkAccess server={server} canManage={canManage} />
        )}

        {server.status === "ready" && (
          <ServerSftp serverId={server.id} canManage={canManage} />
        )}

        {server.service && (
          <section
            aria-labelledby="template-heading"
            className="rounded-xl border bg-card p-5 shadow-xs"
          >
            <h3
              id="template-heading"
              className="flex items-center gap-2 text-sm font-medium tracking-tight"
            >
              <HugeiconsIcon
                icon={LayoutTemplateIcon}
                className="size-4 text-muted-foreground"
              />
              Template
            </h3>
            <p className="mt-1 text-sm text-muted-foreground">
              The service template this server was created from.
            </p>
            <dl className="mt-4 grid gap-3 border-t pt-4 text-sm">
              <div className="flex items-center justify-between gap-3">
                <dt className="text-muted-foreground">Service</dt>
                <dd className="truncate font-medium">{server.service.name}</dd>
              </div>
              <div className="flex items-center justify-between gap-3">
                <dt className="text-muted-foreground">Key</dt>
                <dd className="truncate font-mono text-xs">
                  {server.service.key}
                </dd>
              </div>
              {server.service.collection && (
                <div className="flex items-center justify-between gap-3">
                  <dt className="text-muted-foreground">Collection</dt>
                  <dd className="truncate">{server.service.collection}</dd>
                </div>
              )}
            </dl>
            {server.service.available === false && (
              <p className="mt-4 flex items-start gap-2 rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-sm text-amber-800 dark:text-amber-300">
                <HugeiconsIcon
                  icon={TriangleAlertIcon}
                  className="mt-0.5 size-4 shrink-0"
                />
                This template no longer exists or is invalid. The server keeps
                the settings it was created with.
              </p>
            )}
          </section>
        )}

        <section
          aria-labelledby="ownership-heading"
          className="rounded-xl border bg-card p-5 shadow-xs"
        >
          <h3
            id="ownership-heading"
            className="text-sm font-medium tracking-tight"
          >
            Access
          </h3>
          <p className="mt-3 flex items-start gap-2 text-sm leading-6 text-muted-foreground">
            <HugeiconsIcon icon={InfoIcon} className="mt-1 size-4 shrink-0" />
            {canManage
              ? "You own this service and can manage its settings and sub-users."
              : `Owned by ${server.owner.username}. Only the owner can change these details.`}
          </p>
        </section>

        {canManage && (
          <section
            aria-labelledby="danger-heading"
            className="rounded-xl border border-destructive/30 bg-destructive/5 p-5"
          >
            <h3
              id="danger-heading"
              className="text-sm font-medium tracking-tight text-destructive"
            >
              Danger zone
            </h3>
            <p className="mt-2 text-sm leading-6 text-muted-foreground">
              Deleting {server.name} removes its container, files, and activity
              permanently. This cannot be undone.
            </p>
            <form
              id={`delete-service-${server.id}`}
              action={`/v0/servers/${server.id}/delete`}
              method="post"
            />
            <Button
              type="button"
              variant="destructive"
              className="mt-4"
              onClick={() => setConfirmDelete(true)}
            >
              <HugeiconsIcon icon={TrashIcon} data-icon="inline-start" />
              Delete service
            </Button>
          </section>
        )}
      </aside>

      <AlertDialog open={confirmDelete} onOpenChange={setConfirmDelete}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete {server.name}?</AlertDialogTitle>
            <AlertDialogDescription>
              Its container, files, and activity will be removed permanently.
              This cannot be undone.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Keep service</AlertDialogCancel>
            <AlertDialogAction
              type="submit"
              form={`delete-service-${server.id}`}
              variant="destructive"
            >
              Delete service
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}
