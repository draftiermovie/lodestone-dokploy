"use client";

import {
  KeyRoundIcon,
  LoaderCircleIcon,
  ShieldCheckIcon,
  TriangleAlertIcon,
  UserRoundIcon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { type FormEvent, type ReactNode, useState } from "react";
import { toast } from "sonner";
import { AvatarPicker } from "@/components/avatar-picker";
import { RequiredMark } from "@/components/required-mark";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { errorMessage } from "@/lib/files";
import type { AuthResponse, User } from "@/lib/types";
import { cn } from "@/lib/utils";

function Alert({ children }: { children: ReactNode }) {
  return (
    <p
      role="alert"
      aria-live="polite"
      className="flex items-start gap-2 rounded-lg border border-destructive/20 bg-destructive/10 px-3 py-2.5 text-sm text-destructive"
    >
      <HugeiconsIcon
        icon={TriangleAlertIcon}
        className="mt-0.5 size-4 shrink-0"
      />
      <span>{children}</span>
    </p>
  );
}

function Unsaved({ visible }: { visible: boolean }) {
  return (
    <span
      aria-live="polite"
      className={cn(
        "inline-flex items-center gap-1.5 font-mono text-[11px] text-muted-foreground transition-opacity",
        visible ? "opacity-100" : "opacity-0",
      )}
    >
      <span className="size-1.5 rounded-full bg-[var(--lodestone-clay)]" />
      Unsaved changes
    </span>
  );
}

/** Account settings: identity rail, then profile and security as one sheet. */
export function SettingsForm({ user }: { user: User }) {
  const router = useRouter();
  const [username, setUsername] = useState(user.username);
  const [email, setEmail] = useState(user.email);
  const [displayName, setDisplayName] = useState(user.display_name);
  const [currentPassword, setCurrentPassword] = useState("");
  const [newPassword, setNewPassword] = useState("");
  const [profileError, setProfileError] = useState<string | null>(null);
  const [passwordError, setPasswordError] = useState<string | null>(null);
  const [profilePending, setProfilePending] = useState(false);
  const [passwordPending, setPasswordPending] = useState(false);

  const profileDirty =
    displayName !== user.display_name ||
    username !== user.username ||
    email !== user.email;
  const passwordDirty = currentPassword !== "" || newPassword !== "";

  async function saveProfile(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setProfileError(null);
    setProfilePending(true);

    try {
      const response = await fetch("/v0/auth/me", {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          username: username.trim(),
          email: email.trim(),
          display_name: displayName.trim(),
        }),
      });
      if (!response.ok) {
        throw new Error(
          await errorMessage(response, "Could not save your profile."),
        );
      }
      const updated = (await response.json()) as AuthResponse;
      setUsername(updated.user.username);
      setEmail(updated.user.email);
      setDisplayName(updated.user.display_name);
      toast.success("Profile saved");
      router.refresh();
    } catch (cause) {
      setProfileError(
        cause instanceof Error ? cause.message : "Could not save your profile.",
      );
    } finally {
      setProfilePending(false);
    }
  }

  async function savePassword(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setPasswordError(null);
    setPasswordPending(true);

    try {
      const response = await fetch("/v0/auth/password", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          current_password: currentPassword,
          new_password: newPassword,
        }),
      });
      if (!response.ok) {
        throw new Error(
          await errorMessage(response, "Could not change your password."),
        );
      }
      setCurrentPassword("");
      setNewPassword("");
      toast.success("Password changed");
    } catch (cause) {
      setPasswordError(
        cause instanceof Error
          ? cause.message
          : "Could not change your password.",
      );
    } finally {
      setPasswordPending(false);
    }
  }

  const display = user.display_name || user.username;
  const avatarSrc = user.avatar_key
    ? `/v0/avatars/users/${user.id}`
    : undefined;

  return (
    <div className="mt-8 grid gap-8 lg:grid-cols-[14rem_minmax(0,1fr)]">
      <aside className="self-start lg:sticky lg:top-20">
        <div className="relative overflow-hidden rounded-xl border bg-card p-4 shadow-xs">
          <span
            aria-hidden
            className="absolute inset-y-4 left-0 w-0.5 rounded-r-full bg-[var(--lodestone-clay)]"
          />
          <AvatarPicker
            endpoint="me"
            name={display}
            src={avatarSrc}
            canEdit
            onUploaded={() => router.refresh()}
            onRemoved={() => router.refresh()}
          />
          <div className="mt-3">
            <p className="truncate text-sm font-semibold">{display}</p>
            <p
              className="truncate font-mono text-xs text-muted-foreground"
              translate="no"
            >
              @{user.username}
            </p>
          </div>
          <p
            className="mt-3 truncate rounded-md bg-muted/50 px-2 py-1.5 font-mono text-[11px] text-muted-foreground"
            title={user.email}
            translate="no"
          >
            {user.email}
          </p>
        </div>

        <nav aria-label="Settings sections" className="mt-5 grid gap-1">
          <Link
            href="#profile"
            className="flex items-center gap-2 rounded-lg px-3 py-2 text-sm font-medium text-muted-foreground transition-colors hover:bg-accent hover:text-foreground focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            <HugeiconsIcon icon={UserRoundIcon} className="size-4" />
            Profile
          </Link>
          <Link
            href="#security"
            className="flex items-center gap-2 rounded-lg px-3 py-2 text-sm font-medium text-muted-foreground transition-colors hover:bg-accent hover:text-foreground focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            <HugeiconsIcon icon={KeyRoundIcon} className="size-4" />
            Security
          </Link>
        </nav>
        <p className="mt-5 hidden px-3 text-xs leading-5 text-muted-foreground lg:block">
          Changes apply to this account across every server you own.
        </p>
      </aside>

      <div className="grid min-w-0 gap-6">
        <section
          id="profile"
          aria-labelledby="profile-heading"
          className="scroll-mt-20 overflow-hidden rounded-xl border bg-card shadow-xs"
        >
          <header className="flex flex-wrap items-center justify-between gap-2 border-b px-5 py-4 sm:px-6">
            <div>
              <h2
                id="profile-heading"
                className="text-lg font-medium tracking-[-0.02em]"
              >
                Profile
              </h2>
              <p className="mt-1 text-sm text-muted-foreground">
                How this account appears across the panel.
              </p>
            </div>
            <Unsaved visible={profileDirty} />
          </header>

          <form
            method="post"
            onSubmit={saveProfile}
            className="grid gap-5 px-5 py-5 sm:px-6"
          >
            <div className="grid gap-2">
              <Label htmlFor="settings-display-name">Display name</Label>
              <Input
                id="settings-display-name"
                name="display_name"
                maxLength={50}
                autoComplete="nickname"
                spellCheck={false}
                value={displayName}
                onChange={(event) => setDisplayName(event.target.value)}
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
              <p className="text-xs leading-5 text-muted-foreground">
                Leave blank to use your username.
              </p>
            </div>

            <div className="h-px bg-border/70" />

            <div className="grid gap-2">
              <Label htmlFor="settings-username">
                Username
                <RequiredMark />
              </Label>
              <Input
                id="settings-username"
                name="username"
                required
                minLength={3}
                maxLength={32}
                autoComplete="username"
                spellCheck={false}
                value={username}
                onChange={(event) => setUsername(event.target.value)}
              />
              <p className="text-xs leading-5 text-muted-foreground">
                3–32 letters, numbers, or underscores.
              </p>
            </div>

            <div className="grid gap-2">
              <Label htmlFor="settings-email">
                Email
                <RequiredMark />
              </Label>
              <Input
                id="settings-email"
                name="email"
                type="email"
                required
                maxLength={254}
                autoComplete="email"
                spellCheck={false}
                value={email}
                onChange={(event) => setEmail(event.target.value)}
              />
            </div>

            {profileError && <Alert>{profileError}</Alert>}

            <div className="flex flex-wrap items-center justify-between gap-3 border-t pt-4">
              <p className="text-xs text-muted-foreground">
                Press ⌘/Ctrl+Enter to save.
              </p>
              <Button type="submit" disabled={!profileDirty || profilePending}>
                {profilePending && (
                  <HugeiconsIcon
                    icon={LoaderCircleIcon}
                    className="animate-spin"
                    data-icon="inline-start"
                  />
                )}
                Save profile
              </Button>
            </div>
          </form>
        </section>

        <section
          id="security"
          aria-labelledby="security-heading"
          className="scroll-mt-20 overflow-hidden rounded-xl border bg-card shadow-xs"
        >
          <header className="flex flex-wrap items-center justify-between gap-2 border-b px-5 py-4 sm:px-6">
            <div>
              <h2
                id="security-heading"
                className="text-lg font-medium tracking-[-0.02em]"
              >
                Password
              </h2>
              <p className="mt-1 text-sm text-muted-foreground">
                You will stay signed in on this device after changing it.
              </p>
            </div>
            <Unsaved visible={passwordDirty} />
          </header>

          <form
            method="post"
            onSubmit={savePassword}
            className="grid gap-5 px-5 py-5 sm:px-6"
          >
            <div className="grid gap-2">
              <Label htmlFor="current-password">
                Current password
                <RequiredMark />
              </Label>
              <Input
                id="current-password"
                name="current_password"
                type="password"
                required
                autoComplete="current-password"
                spellCheck={false}
                value={currentPassword}
                onChange={(event) => setCurrentPassword(event.target.value)}
              />
            </div>

            <div className="grid gap-2">
              <Label htmlFor="new-password">
                New password
                <RequiredMark />
              </Label>
              <Input
                id="new-password"
                name="new_password"
                type="password"
                required
                minLength={8}
                autoComplete="new-password"
                spellCheck={false}
                value={newPassword}
                onChange={(event) => setNewPassword(event.target.value)}
              />
              <p className="text-xs leading-5 text-muted-foreground">
                At least 8 characters.
              </p>
            </div>

            {passwordError && <Alert>{passwordError}</Alert>}

            <div className="flex flex-wrap items-center justify-between gap-3 border-t pt-4">
              <p className="flex items-center gap-1.5 text-xs text-muted-foreground">
                <HugeiconsIcon icon={ShieldCheckIcon} className="size-3.5" />
                Other sessions stay signed in.
              </p>
              <Button
                type="submit"
                variant="outline"
                disabled={!passwordDirty || passwordPending}
              >
                {passwordPending && (
                  <HugeiconsIcon
                    icon={LoaderCircleIcon}
                    className="animate-spin"
                    data-icon="inline-start"
                  />
                )}
                Change password
              </Button>
            </div>
          </form>
        </section>
      </div>
    </div>
  );
}
