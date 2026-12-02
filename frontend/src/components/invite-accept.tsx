"use client";

import { LoaderCircleIcon, Shield01Icon } from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import { useRouter } from "next/navigation";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import type { ApiErrorBody } from "@/lib/types";

export type InviteUser = {
  username: string;
  displayName: string;
  needsAvatar: boolean;
  role: string;
};

/** Accepts an admin-created invite; the endpoint sets the session cookie. */
export function InviteAccept({
  token,
  user,
}: {
  token: string;
  user: InviteUser;
}) {
  const router = useRouter();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function accept() {
    setPending(true);
    setError(null);
    try {
      const response = await fetch(
        `/v0/invites/${encodeURIComponent(token)}/accept`,
        { method: "POST", cache: "no-store" },
      );
      if (!response.ok) {
        const body = (await response.json().catch(() => ({}))) as ApiErrorBody;
        throw new Error(body.error ?? "Could not accept the invitation.");
      }
      router.push("/setup");
      router.refresh();
    } catch (cause) {
      setError(
        cause instanceof Error
          ? cause.message
          : "Could not accept the invitation.",
      );
      setPending(false);
    }
  }

  return (
    <div className="mx-auto w-full max-w-md px-4 py-16 sm:py-24">
      <div className="rounded-xl border bg-card p-6 text-card-foreground shadow-xs">
        <span className="grid size-12 place-items-center rounded-xl bg-muted text-[var(--lodestone-clay)]">
          <HugeiconsIcon icon={Shield01Icon} className="size-6" />
        </span>
        <h1 className="mt-4 text-2xl font-semibold tracking-[-0.03em]">
          You&apos;re invited
        </h1>
        <p className="mt-2 text-sm leading-6 text-muted-foreground">
          An administrator has invited{" "}
          <span className="font-medium text-foreground">
            {user.displayName}
          </span>{" "}
          (@{user.username}) to this panel with the {user.role} role.
        </p>
        {user.needsAvatar && (
          <p className="mt-3 text-sm leading-6 text-muted-foreground">
            You&apos;ll be asked to set a profile picture during setup.
          </p>
        )}
        {error && (
          <p
            role="alert"
            aria-live="polite"
            className="mt-4 rounded-lg bg-destructive/10 px-3 py-2 text-sm text-destructive"
          >
            {error}
          </p>
        )}
        <Button
          type="button"
          className="mt-6 h-11 w-full"
          disabled={pending}
          onClick={() => void accept()}
        >
          {pending && (
            <HugeiconsIcon
              icon={LoaderCircleIcon}
              className="animate-spin"
              data-icon="inline-start"
            />
          )}
          Accept invitation
        </Button>
      </div>
    </div>
  );
}
