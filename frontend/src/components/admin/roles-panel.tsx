"use client";

import {
  PencilEdit02Icon,
  Shield01Icon,
  TrashIcon,
  UserShield01Icon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import { useRouter } from "next/navigation";
import { useState } from "react";
import { toast } from "sonner";
import { ConfirmDeleteDialog } from "@/components/admin/confirm-delete-dialog";
import { RoleEditorDialog } from "@/components/admin/role-editor-dialog";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { apiRequest, causeMessage } from "@/lib/client-api";
import { covers } from "@/lib/permissions";
import {
  ADMIN_ROLE_ID,
  type PermissionInfo,
  type Role,
  USER_ROLE_ID,
  type User,
} from "@/lib/types";

/** Every role with its members and permissions; create, edit and delete. */
export function RolesPanel({
  currentUser,
  roles,
  permissionCatalogue,
}: {
  currentUser: User;
  roles: Role[];
  permissionCatalogue: PermissionInfo[];
}) {
  const [editRole, setEditRole] = useState<Role | null>(null);
  const [deleteRole, setDeleteRole] = useState<Role | null>(null);
  const labels = new Map(
    permissionCatalogue.map((info) => [info.key, info.label]),
  );
  const holds = (role: Role) =>
    covers(currentUser.permissions, role.permissions);

  return (
    <>
      <ul className="grid gap-3 sm:grid-cols-2">
        {roles.map((role) => {
          const editBlocker = holds(role)
            ? null
            : "This role has permissions you do not hold.";
          const deleteBlocker = role.builtin
            ? "Built-in roles cannot be deleted."
            : editBlocker;
          return (
            <li
              key={role.id}
              className="flex flex-col gap-3 rounded-xl border bg-card p-4"
            >
              <div className="flex items-start gap-3">
                <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-[var(--lodestone-clay)]/10 text-[var(--lodestone-clay)]">
                  <HugeiconsIcon
                    icon={
                      role.id === ADMIN_ROLE_ID
                        ? Shield01Icon
                        : UserShield01Icon
                    }
                    className="size-4"
                  />
                </span>
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <h3 className="truncate font-medium">{role.name}</h3>
                    {role.builtin && <Badge variant="outline">Built-in</Badge>}
                    {role.id === currentUser.role_id && (
                      <span className="text-xs text-muted-foreground">
                        (your role)
                      </span>
                    )}
                  </div>
                  <p className="line-clamp-2 text-xs text-muted-foreground">
                    {role.description || "No description"}
                  </p>
                </div>
                <div className="flex shrink-0 gap-1">
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    aria-label={`Edit ${role.name}`}
                    title={editBlocker ?? undefined}
                    disabled={editBlocker !== null}
                    onClick={() => setEditRole(role)}
                  >
                    <HugeiconsIcon icon={PencilEdit02Icon} />
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    aria-label={`Delete ${role.name}`}
                    title={deleteBlocker ?? undefined}
                    disabled={deleteBlocker !== null}
                    onClick={() => setDeleteRole(role)}
                    className="text-muted-foreground hover:text-destructive"
                  >
                    <HugeiconsIcon icon={TrashIcon} />
                  </Button>
                </div>
              </div>

              <p className="text-xs text-muted-foreground">
                {role.memberCount === 1
                  ? "1 member"
                  : `${role.memberCount} members`}{" "}
                ·{" "}
                {role.id === ADMIN_ROLE_ID
                  ? "every permission"
                  : role.permissions.length === 0
                    ? "no panel permissions"
                    : `${role.permissions.length} of ${permissionCatalogue.length} permissions`}
              </p>
              {role.id !== ADMIN_ROLE_ID && role.permissions.length > 0 && (
                <ul className="flex flex-wrap gap-1.5">
                  {role.permissions.map((key) => (
                    <li key={key}>
                      <Badge variant="secondary">
                        {labels.get(key) ?? key}
                      </Badge>
                    </li>
                  ))}
                </ul>
              )}
            </li>
          );
        })}
      </ul>

      <RoleEditorDialog
        open={editRole !== null}
        editing={editRole}
        currentUser={currentUser}
        permissionCatalogue={permissionCatalogue}
        onClose={() => setEditRole(null)}
      />
      <DeleteRoleConfirm
        key={deleteRole?.id ?? "none"}
        role={deleteRole}
        roles={roles}
        currentUser={currentUser}
        onClose={() => setDeleteRole(null)}
      />
    </>
  );
}

/** Delete a custom role, moving any members to another role first. */
function DeleteRoleConfirm({
  role,
  roles,
  currentUser,
  onClose,
}: {
  role: Role | null;
  roles: Role[];
  currentUser: User;
  onClose: () => void;
}) {
  const router = useRouter();
  const targets = roles.filter(
    (candidate) =>
      candidate.id !== role?.id &&
      covers(currentUser.permissions, candidate.permissions),
  );
  const defaultTarget =
    targets.find((candidate) => candidate.id === USER_ROLE_ID) ?? targets[0];
  const [target, setTarget] = useState<string>(
    defaultTarget ? String(defaultTarget.id) : "",
  );
  const members = role?.memberCount ?? 0;
  const targetRole = targets.find(
    (candidate) => String(candidate.id) === target,
  );
  const losesPermissions =
    role !== null &&
    targetRole !== undefined &&
    !covers(targetRole.permissions, role.permissions);

  async function remove() {
    if (!role) return;
    const query = members > 0 && target ? `?reassignTo=${target}` : "";
    try {
      await apiRequest(`/v0/admin/roles/${role.id}${query}`, {
        method: "DELETE",
        fallbackError: "Could not delete the role.",
      });
    } catch (cause) {
      toast.error(causeMessage(cause, "Could not delete the role."));
      throw cause;
    }
    toast.success(`Deleted ${role.name}`);
    router.refresh();
  }

  const items = targets.map((candidate) => ({
    value: String(candidate.id),
    label: candidate.name,
  }));

  return (
    <ConfirmDeleteDialog
      open={role !== null}
      title={`Delete ${role?.name ?? "role"}?`}
      description={
        members === 0
          ? "Nobody has this role. It is removed for good."
          : `${members === 1 ? "1 account has" : `${members} accounts have`} this role. Choose the role they move to before it is removed.`
      }
      action="Delete role"
      confirmDisabled={members > 0 && !targetRole}
      onConfirm={remove}
      onClose={onClose}
    >
      {members > 0 && (
        <div className="grid gap-2">
          <Label htmlFor="delete-role-target">Move members to</Label>
          {items.length === 0 ? (
            <p className="text-sm text-muted-foreground">
              There is no other role you may assign.
            </p>
          ) : (
            <Select
              items={items}
              value={target}
              onValueChange={(value) => {
                if (typeof value === "string") setTarget(value);
              }}
            >
              <SelectTrigger id="delete-role-target" className="w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {items.map((item) => (
                  <SelectItem key={item.value} value={item.value}>
                    {item.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
          {losesPermissions && (
            <p className="text-xs text-destructive">
              They lose permissions and are signed out of every session.
            </p>
          )}
        </div>
      )}
    </ConfirmDeleteDialog>
  );
}
