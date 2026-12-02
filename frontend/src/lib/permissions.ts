import type { PanelPermission, User } from "@/lib/types";

/** Whether the account's role grants `permission`. */
export function can(
  user: Pick<User, "permissions"> | null | undefined,
  permission: PanelPermission,
) {
  return user?.permissions?.includes(permission) ?? false;
}

/** Whether the account's role grants any of `permissions`. */
export function canAny(
  user: Pick<User, "permissions"> | null | undefined,
  permissions: readonly PanelPermission[],
) {
  return permissions.some((permission) => can(user, permission));
}

/** True when `granted` contains every permission in `wanted`. */
export function covers(
  granted: readonly PanelPermission[],
  wanted: readonly PanelPermission[],
) {
  return wanted.every((permission) => granted.includes(permission));
}

/** Permissions that unlock a section of the admin area. */
export const ADMIN_AREA_PERMISSIONS: readonly PanelPermission[] = [
  "users.view",
  "users.invite",
  "users.assign_roles",
  "users.delete",
  "roles.manage",
  "servers.view_all",
  "servers.power_all",
  "collections.manage",
  "services.manage",
];

/** Whether the account may open `/admin` at all. */
export function canOpenAdmin(
  user: Pick<User, "permissions"> | null | undefined,
) {
  return canAny(user, ADMIN_AREA_PERMISSIONS);
}
