"use client";

import {
  CheckIcon,
  CopyIcon,
  LoaderCircleIcon,
  PlusIcon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import Image from "next/image";
import { useRouter } from "next/navigation";
import { type FormEvent, useEffect, useState } from "react";
import { toast } from "sonner";
import { assignableRoles } from "@/components/admin/role-dialog";
import { RequiredMark } from "@/components/required-mark";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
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
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  ADMIN_ROLE_ID,
  type ApiErrorBody,
  type Role,
  USER_ROLE_ID,
  type User,
} from "@/lib/types";

type CreateUserResponse = {
  user: User;
  inviteUrl: string;
  expiresAt: number;
};

type CreatedUser = {
  user: User;
  inviteLink: string;
};

const USERNAME_PATTERN = /^[A-Za-z0-9_]{3,32}$/;
const EMAIL_PATTERN = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

/** Create an account and hand the admin a single-use invite link. */
export function CreateUserDialog({
  currentUser,
  roles,
}: {
  currentUser: User;
  roles: Role[];
}) {
  const router = useRouter();
  const roleOptions = assignableRoles(currentUser, roles).map((role) => ({
    value: String(role.id),
    label: role.name,
  }));
  const defaultRole =
    roleOptions.find((option) => option.value === String(USER_ROLE_ID))
      ?.value ??
    roleOptions[0]?.value ??
    "";
  const [open, setOpen] = useState(false);
  const [displayName, setDisplayName] = useState("");
  const [username, setUsername] = useState("");
  const [email, setEmail] = useState("");
  const [role, setRole] = useState(defaultRole);
  const [avatar, setAvatar] = useState<File | null>(null);
  const [previewUrl, setPreviewUrl] = useState<string | null>(null);
  const [result, setResult] = useState<CreatedUser | null>(null);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);

  // The preview URL belongs to the selected File and must be released when the
  // selection changes or the dialog is closed.
  useEffect(() => {
    if (!avatar) {
      setPreviewUrl(null);
      return;
    }
    const url = URL.createObjectURL(avatar);
    setPreviewUrl(url);
    return () => URL.revokeObjectURL(url);
  }, [avatar]);

  useEffect(() => {
    if (!copied) return;
    const timeout = window.setTimeout(() => setCopied(false), 2000);
    return () => window.clearTimeout(timeout);
  }, [copied]);

  function reset() {
    setDisplayName("");
    setUsername("");
    setEmail("");
    setRole(defaultRole);
    setAvatar(null);
    setPreviewUrl(null);
    setResult(null);
    setCopied(false);
    setError(null);
    setPending(false);
  }

  function handleOpenChange(nextOpen: boolean) {
    if (!nextOpen) reset();
    setOpen(nextOpen);
  }

  function validate(): string | null {
    if (!displayName.trim()) return "Enter a display name.";
    if (displayName.trim().length > 50) {
      return "The display name must be 50 characters or fewer.";
    }
    if (!USERNAME_PATTERN.test(username.trim())) {
      return "The username must be 3–32 letters, numbers, or underscores.";
    }
    if (email.trim() && !EMAIL_PATTERN.test(email.trim())) {
      return "Enter a valid email address, or leave it blank.";
    }
    if (!role) return "Choose a role.";
    return null;
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const validationError = validate();
    if (validationError) {
      setError(validationError);
      return;
    }

    setError(null);
    setPending(true);
    try {
      const response = await fetch("/v0/admin/users", {
        method: "POST",
        cache: "no-store",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          username: username.trim(),
          displayName: displayName.trim(),
          ...(email.trim() ? { email: email.trim() } : {}),
          roleId: Number(role),
        }),
      });

      if (!response.ok) {
        const body = (await response.json().catch(() => ({}))) as ApiErrorBody;
        throw new Error(body.error ?? "Could not create the user.");
      }

      const data = (await response.json()) as CreateUserResponse;

      if (avatar) {
        try {
          const form = new FormData();
          form.append("file", avatar);
          const upload = await fetch(`/v0/admin/users/${data.user.id}/avatar`, {
            method: "POST",
            body: form,
          });
          if (!upload.ok) {
            const body = (await upload
              .json()
              .catch(() => ({}))) as ApiErrorBody;
            throw new Error(body.error ?? "The avatar upload failed.");
          }
        } catch {
          // The account and its invite are still usable without a picture.
          toast.warning(
            "User created, but the profile picture could not be uploaded. You can add one later.",
          );
        }
      }

      setResult({
        user: data.user,
        inviteLink: `${window.location.origin}${data.inviteUrl}`,
      });
      setCopied(false);
      toast.success("User created");
    } catch (cause) {
      toast.error(
        cause instanceof Error ? cause.message : "Could not create the user.",
      );
      setError(
        cause instanceof Error ? cause.message : "Could not create the user.",
      );
    } finally {
      setPending(false);
    }
  }

  async function copyInvite() {
    if (!result) return;
    try {
      await navigator.clipboard.writeText(result.inviteLink);
      setCopied(true);
      toast.success("Invite link copied");
    } catch {
      toast.error("Could not copy the link. Select and copy it manually.");
    }
  }

  function finish() {
    handleOpenChange(false);
    router.refresh();
  }

  const initial = displayName.trim().charAt(0).toUpperCase() || "?";
  const usernameInvalid =
    username.length > 0 && !USERNAME_PATTERN.test(username);

  return (
    <Dialog open={open} onOpenChange={handleOpenChange}>
      <Button type="button" onClick={() => setOpen(true)}>
        <HugeiconsIcon icon={PlusIcon} data-icon="inline-start" />
        Create user
      </Button>

      <DialogContent className="max-w-md">
        {result ? (
          <>
            <DialogHeader>
              <DialogTitle>Invite ready</DialogTitle>
              <DialogDescription>
                Send this link to{" "}
                {result.user.display_name || result.user.username}. They can use
                it to finish setting up their account.
              </DialogDescription>
            </DialogHeader>

            <div className="flex items-center gap-3 rounded-xl border bg-muted/40 p-3 text-sm">
              <span className="grid size-10 shrink-0 place-items-center rounded-lg bg-[var(--lodestone-clay)] font-mono text-base font-bold text-[#2a1a12]">
                {(result.user.display_name || result.user.username)
                  .charAt(0)
                  .toUpperCase()}
              </span>
              <div className="min-w-0 flex-1">
                <p className="truncate font-medium">
                  {result.user.display_name || result.user.username}
                </p>
                <p className="truncate text-xs text-muted-foreground">
                  @{result.user.username}
                </p>
              </div>
              <Badge
                variant={
                  result.user.role_id === ADMIN_ROLE_ID
                    ? "default"
                    : "secondary"
                }
              >
                {result.user.role}
              </Badge>
            </div>

            <div className="grid gap-2">
              <Label htmlFor="invite-link">Invite link</Label>
              <div className="flex gap-2">
                <Input
                  id="invite-link"
                  readOnly
                  value={result.inviteLink}
                  onFocus={(event) => event.currentTarget.select()}
                  className="min-w-0 font-mono text-xs"
                />
                <Button
                  type="button"
                  variant="outline"
                  onClick={() => void copyInvite()}
                  aria-label="Copy invite link"
                >
                  <HugeiconsIcon
                    icon={copied ? CheckIcon : CopyIcon}
                    data-icon="inline-start"
                  />
                  {copied ? "Copied" : "Copy"}
                </Button>
              </div>
              <p className="text-xs leading-5 text-muted-foreground">
                This link expires in 7 days and can only be used once. It opens
                /setup, where the invitee signs in and is asked to set a profile
                picture if none was set.
              </p>
            </div>

            <DialogFooter>
              <Button type="button" onClick={finish}>
                Done
              </Button>
            </DialogFooter>
          </>
        ) : (
          <form onSubmit={handleSubmit} noValidate className="grid gap-4">
            <DialogHeader>
              <DialogTitle>Create user</DialogTitle>
              <DialogDescription>
                Add an account and share a single-use invite link with them.
              </DialogDescription>
            </DialogHeader>

            <div className="grid gap-2">
              <Label htmlFor="new-user-name">
                Display name
                <RequiredMark />
              </Label>
              <Input
                id="new-user-name"
                required
                maxLength={50}
                autoComplete="nickname"
                disabled={pending}
                placeholder="Their name"
                value={displayName}
                onChange={(event) => setDisplayName(event.target.value)}
                aria-invalid={
                  (error !== null && !displayName.trim()) || undefined
                }
              />
            </div>

            <div className="grid gap-2">
              <Label htmlFor="new-user-username">
                Username
                <RequiredMark />
              </Label>
              <Input
                id="new-user-username"
                required
                minLength={3}
                maxLength={32}
                pattern="[A-Za-z0-9_]{3,32}"
                autoComplete="off"
                spellCheck={false}
                disabled={pending}
                placeholder="theirname"
                value={username}
                onChange={(event) => setUsername(event.target.value)}
                aria-invalid={usernameInvalid || undefined}
              />
              <p className="text-xs text-muted-foreground">
                3–32 letters, numbers, or underscores.
              </p>
            </div>

            <div className="grid gap-2">
              <Label htmlFor="new-user-email">Email</Label>
              <Input
                id="new-user-email"
                type="email"
                autoComplete="email"
                spellCheck={false}
                disabled={pending}
                placeholder="generated if left blank"
                value={email}
                onChange={(event) => setEmail(event.target.value)}
              />
            </div>

            <div className="grid gap-2">
              <Label htmlFor="new-user-role">
                Role
                <RequiredMark />
              </Label>
              <Select
                items={roleOptions}
                value={role}
                disabled={pending}
                onValueChange={(value) => {
                  if (typeof value === "string") setRole(value);
                }}
              >
                <SelectTrigger id="new-user-role" className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {roleOptions.map((option) => (
                    <SelectItem key={option.value} value={option.value}>
                      {option.label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>

            <div className="grid gap-2">
              <Label htmlFor="new-user-avatar">
                Profile picture (optional)
              </Label>
              <div className="flex items-center gap-3">
                {previewUrl ? (
                  <Image
                    src={previewUrl}
                    alt="Selected profile picture"
                    width={40}
                    height={40}
                    unoptimized
                    className="size-10 rounded-lg object-cover"
                  />
                ) : (
                  <span className="grid size-10 shrink-0 place-items-center rounded-lg border bg-muted/50 font-mono text-base font-bold text-muted-foreground">
                    {initial}
                  </span>
                )}
                <Input
                  id="new-user-avatar"
                  type="file"
                  accept="image/*"
                  disabled={pending}
                  onChange={(event) => {
                    const file = event.target.files?.[0] ?? null;
                    if (file && !file.type.startsWith("image/")) {
                      toast.error("Choose an image file.");
                      event.target.value = "";
                      setAvatar(null);
                      return;
                    }
                    setAvatar(file);
                  }}
                  className="min-w-0 flex-1"
                />
              </div>
              <p className="text-xs text-muted-foreground">
                They can set one during setup if you leave this blank.
              </p>
            </div>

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
              <DialogClose
                render={<Button variant="outline" disabled={pending} />}
              >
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
                Create user
              </Button>
            </DialogFooter>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}
