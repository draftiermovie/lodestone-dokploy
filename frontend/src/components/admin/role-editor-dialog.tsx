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
import { can } from "@/lib/permissions";
import {
  ADMIN_ROLE_ID,
  type PanelPermission,
  type PermissionInfo,
  type Role,
  type User,
} from "@/lib/types";

const MAX_NAME = 32;
const MAX_DESCRIPTION = 200;

const GROUP_LABELS: Record<string, string> = {
  users: "Users",
  roles: "Roles",
  servers: "Servers",
  templates: "Service templates",
};

/** Catalogue entries grouped in catalogue order. */
export function groupPermissions(catalogue: PermissionInfo[]) {
  const groups: Array<{ key: string; label: string; items: PermissionInfo[] }> =
    [];
  for (const info of catalogue) {
    let group = groups.find((entry) => entry.key === info.group);
    if (!group) {
      group = {
        key: info.group,
        label: GROUP_LABELS[info.group] ?? info.group,
        items: [],
      };
      groups.push(group);
    }
    group.items.push(info);
  }
  return groups;
}

/**
 * Create a role (`editing === null`) or edit one: name, description and the
 * panel permissions it grants.
 */
export function RoleEditorDialog({
  open,
  editing: role,
  currentUser,
  permissionCatalogue,
  onClose,
}: {
  open: boolean;
  /** The role to edit, or `null` to create a new one. */
  editing: Role | null;
  currentUser: User;
  permissionCatalogue: PermissionInfo[];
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
          <RoleForm
            key={role?.id ?? "new"}
            role={role}
            currentUser={currentUser}
            catalogue={permissionCatalogue}
            onDone={onClose}
          />
        )}
      </DialogContent>
    </Dialog>
  );
}

function RoleForm({
  role,
  currentUser,
  catalogue,
  onDone,
}: {
  role: Role | null;
  currentUser: User;
  catalogue: PermissionInfo[];
  onDone: () => void;
}) {
  const router = useRouter();
  const isAdminRole = role?.id === ADMIN_ROLE_ID;
  const [name, setName] = useState(role?.name ?? "");
  const [description, setDescription] = useState(role?.description ?? "");
  const [selected, setSelected] = useState<Set<PanelPermission>>(
    () => new Set(role?.permissions ?? []),
  );
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);

  const impliedBy = (key: PanelPermission) =>
    catalogue.filter(
      (info) => info.implies.includes(key) && selected.has(info.key),
    );

  function toggle(info: PermissionInfo, checked: boolean) {
    setSelected((current) => {
      const next = new Set(current);
      if (checked) {
        next.add(info.key);
        for (const implied of info.implies) next.add(implied);
      } else {
        next.delete(info.key);
      }
      return next;
    });
  }

  /** Toggle every permission in a category, skipping ones the caller cannot grant. */
  function toggleGroup(group: { items: PermissionInfo[] }, checked: boolean) {
    setSelected((current) => {
      const next = new Set(current);
      for (const info of group.items) {
        const held = can(currentUser, info.key);
        const requiredBy = catalogue.filter(
          (entry) => entry.implies.includes(info.key) && current.has(entry.key),
        );
        const locked = !held || requiredBy.length > 0;
        if (locked) continue;
        if (checked) {
          next.add(info.key);
          for (const implied of info.implies) next.add(implied);
        } else {
          next.delete(info.key);
        }
      }
      return next;
    });
  }

  const lost = (role?.permissions ?? []).filter((key) => !selected.has(key));
  const ordered = catalogue
    .map((info) => info.key)
    .filter((key) => selected.has(key));

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) {
      setError("Give the role a name.");
      return;
    }
    if (trimmed.length > MAX_NAME) {
      setError(`Role names can be at most ${MAX_NAME} characters.`);
      return;
    }
    if (description.trim().length > MAX_DESCRIPTION) {
      setError(`Descriptions can be at most ${MAX_DESCRIPTION} characters.`);
      return;
    }

    setError(null);
    setPending(true);
    try {
      if (role) {
        await apiRequest<Role>(`/v0/admin/roles/${role.id}`, {
          method: "PATCH",
          body: {
            ...(role.builtin ? {} : { name: trimmed }),
            description: description.trim(),
            ...(isAdminRole ? {} : { permissions: ordered }),
          },
          fallbackError: "Could not save the role.",
        });
        toast.success(`Saved ${trimmed}`);
      } else {
        await apiRequest<Role>("/v0/admin/roles", {
          method: "POST",
          body: {
            name: trimmed,
            description: description.trim(),
            permissions: ordered,
          },
          fallbackError: "Could not create the role.",
        });
        toast.success(`Created ${trimmed}`);
      }
      onDone();
      router.refresh();
    } catch (cause) {
      setError(causeMessage(cause, "Could not save the role."));
      setPending(false);
    }
  }

  return (
    <form onSubmit={handleSubmit} noValidate className="grid gap-4">
      <DialogHeader>
        <DialogTitle>{role ? `Edit ${role.name}` : "New role"}</DialogTitle>
        <DialogDescription>
          A role decides what its members may do across the panel. Access to
          individual servers is granted separately on each server.
        </DialogDescription>
      </DialogHeader>

      <div className="grid gap-2">
        <Label htmlFor="role-name">
          Name
          <RequiredMark />
        </Label>
        <Input
          id="role-name"
          required
          maxLength={MAX_NAME}
          autoComplete="off"
          disabled={pending || role?.builtin}
          placeholder="Moderators"
          value={name}
          onChange={(event) => setName(event.target.value)}
          aria-invalid={(error !== null && !name.trim()) || undefined}
        />
        {role?.builtin && (
          <p className="text-xs text-muted-foreground">
            Built-in roles keep their name.
          </p>
        )}
      </div>

      <div className="grid gap-2">
        <Label htmlFor="role-description">Description</Label>
        <Textarea
          id="role-description"
          maxLength={MAX_DESCRIPTION}
          disabled={pending}
          placeholder="Who gets this role and why?"
          value={description}
          onChange={(event) => setDescription(event.target.value)}
          rows={2}
        />
      </div>

      <fieldset className="grid gap-3" disabled={pending || isAdminRole}>
        <legend className="mb-1 text-sm font-medium">
          Permissions{" "}
          <span className="font-normal text-muted-foreground">
            ({selected.size} of {catalogue.length})
          </span>
        </legend>
        {isAdminRole && (
          <p className="text-xs text-muted-foreground">
            The admin role always has every permission, including ones added in
            later versions.
          </p>
        )}
        <div className="grid max-h-80 gap-4 overflow-y-auto pr-1">
          {groupPermissions(catalogue).map((group) => {
            const selectedCount = group.items.filter((info) =>
              selected.has(info.key),
            ).length;
            const allChecked = selectedCount === group.items.length;
            const someChecked = selectedCount > 0;
            return (
              <div key={group.key} className="grid gap-1.5">
                <div className="flex items-center gap-2">
                  <Checkbox
                    checked={allChecked}
                    indeterminate={someChecked && !allChecked}
                    onCheckedChange={(checked) =>
                      toggleGroup(group, checked === true)
                    }
                    aria-label={`Select all ${group.label} permissions`}
                  />
                  <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                    {group.label}
                  </p>
                  <span className="text-xs tabular-nums text-muted-foreground">
                    {selectedCount}/{group.items.length}
                  </span>
                </div>
                {group.items.map((info) => {
                  const held = can(currentUser, info.key);
                  const requiredBy = impliedBy(info.key);
                  const locked = !held || requiredBy.length > 0;
                  return (
                    <Label
                      key={info.key}
                      title={
                        !held
                          ? "You can only grant permissions you hold yourself."
                          : undefined
                      }
                      className="items-start gap-3 rounded-lg border px-3 py-2.5 font-normal transition-colors has-data-checked:border-[var(--lodestone-clay)]/40 has-data-checked:bg-[var(--lodestone-clay)]/5 has-disabled:opacity-70"
                    >
                      <Checkbox
                        checked={isAdminRole || selected.has(info.key)}
                        disabled={isAdminRole || locked}
                        onCheckedChange={(checked) =>
                          toggle(info, checked === true)
                        }
                        className="mt-0.5"
                      />
                      <span className="grid min-w-0 gap-0.5">
                        <span className="font-medium">{info.label}</span>
                        <span className="text-xs text-muted-foreground">
                          {info.description}
                          {requiredBy.length > 0 &&
                            ` Required by ${requiredBy
                              .map((entry) => entry.label)
                              .join(", ")}.`}
                        </span>
                      </span>
                    </Label>
                  );
                })}
              </div>
            );
          })}
        </div>
      </fieldset>

      {role && lost.length > 0 && role.memberCount > 0 && (
        <p
          role="alert"
          className="rounded-lg bg-destructive/10 px-3 py-2 text-sm text-destructive"
        >
          {role.memberCount === 1
            ? "Its member loses permissions and is"
            : `Its ${role.memberCount} members lose permissions and are`}{" "}
          signed out of every session (except you).
        </p>
      )}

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
          {role ? "Save role" : "Create role"}
        </Button>
      </DialogFooter>
    </form>
  );
}
