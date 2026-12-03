"use client";

import {
  CheckIcon,
  CopyIcon,
  LoaderCircleIcon,
  ViewIcon,
  ViewOffIcon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import { useCallback, useEffect, useState } from "react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/lib/files";

type SftpInfo = {
  enabled: boolean;
  port?: number;
  username: string;
  password?: string;
  exposure: "public" | "private";
  state?: string;
  folder: string;
};

/**
 * SFTP access for desktop tools such as FileZilla or WinSCP. Shown to people
 * who may edit files; only the owner can turn it on or change the password.
 */
export function ServerSftp({
  serverId,
  canManage,
}: {
  serverId: number;
  canManage: boolean;
}) {
  const [info, setInfo] = useState<SftpInfo | null>(null);
  const [hidden, setHidden] = useState(false);
  const [pending, setPending] = useState<"toggle" | "password" | null>(null);
  const [host, setHost] = useState("");

  const load = useCallback(async () => {
    const response = await fetch(`/v0/servers/${serverId}/sftp`, {
      cache: "no-store",
    });
    // No file-edit permission (or the server is not ready): no SFTP section.
    if (!response.ok) {
      setHidden(true);
      return;
    }
    setInfo((await response.json()) as SftpInfo);
  }, [serverId]);

  useEffect(() => {
    setHost(window.location.hostname);
    void load();
  }, [load]);

  async function change(
    kind: "toggle" | "password",
    request: () => Promise<Response>,
    success: string,
  ) {
    setPending(kind);
    try {
      const response = await request();
      if (!response.ok) {
        throw new Error(
          await errorMessage(response, "Could not change SFTP access."),
        );
      }
      setInfo((await response.json()) as SftpInfo);
      toast.success(success);
    } catch (cause) {
      toast.error(
        cause instanceof Error
          ? cause.message
          : "Could not change SFTP access.",
      );
    } finally {
      setPending(null);
    }
  }

  if (hidden || !info) return null;
  const address =
    info.exposure === "private" ? "127.0.0.1" : host || "your-server";

  return (
    <section
      aria-labelledby="sftp-heading"
      className="rounded-xl border bg-card p-5 shadow-xs"
    >
      <header className="flex items-center justify-between gap-3">
        <h3 id="sftp-heading" className="text-sm font-medium tracking-tight">
          SFTP access
        </h3>
        <Badge variant={info.enabled ? "secondary" : "outline"}>
          {info.enabled
            ? info.state === "running"
              ? "On"
              : (info.state ?? "On")
            : "Off"}
        </Badge>
      </header>
      <p className="mt-1 text-sm text-muted-foreground">
        Manage files with FileZilla, WinSCP or any SFTP client. The server's
        files are in the <code className="font-mono">data</code> folder.
      </p>

      {info.enabled && info.port && info.password && (
        <dl className="mt-4 grid gap-1 border-t pt-3 text-sm">
          <Row label="Host" value={address} />
          <Row label="Port" value={String(info.port)} />
          <Row label="Username" value={info.username} />
          <Row label="Password" value={info.password} secret />
          <Row
            label="Address"
            value={`sftp://${info.username}@${address}:${info.port}`}
          />
        </dl>
      )}
      {info.enabled && info.exposure === "private" && (
        <p className="mt-2 text-xs text-muted-foreground">
          This server is private, so SFTP only listens on the panel host. Use an
          SSH tunnel, or make the server public under Network access.
        </p>
      )}

      {canManage && (
        <div className="mt-4 flex flex-wrap gap-2">
          <Button
            type="button"
            variant={info.enabled ? "outline" : "default"}
            size="sm"
            disabled={pending !== null}
            onClick={() =>
              void change(
                "toggle",
                () =>
                  fetch(`/v0/servers/${serverId}/sftp`, {
                    method: "PUT",
                    headers: { "Content-Type": "application/json" },
                    body: JSON.stringify({ enabled: !info.enabled }),
                  }),
                info.enabled ? "SFTP turned off" : "SFTP turned on",
              )
            }
          >
            {pending === "toggle" && (
              <HugeiconsIcon
                icon={LoaderCircleIcon}
                className="animate-spin motion-reduce:animate-none"
                data-icon="inline-start"
              />
            )}
            {info.enabled ? "Turn off" : "Turn on SFTP"}
          </Button>
          {info.enabled && (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={pending !== null}
              onClick={() =>
                void change(
                  "password",
                  () =>
                    fetch(`/v0/servers/${serverId}/sftp/password`, {
                      method: "POST",
                    }),
                  "New SFTP password created",
                )
              }
            >
              {pending === "password" && (
                <HugeiconsIcon
                  icon={LoaderCircleIcon}
                  className="animate-spin motion-reduce:animate-none"
                  data-icon="inline-start"
                />
              )}
              New password
            </Button>
          )}
        </div>
      )}
    </section>
  );
}

function Row({
  label,
  value,
  secret = false,
}: {
  label: string;
  value: string;
  secret?: boolean;
}) {
  const [revealed, setRevealed] = useState(false);
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(false), 1500);
    return () => window.clearTimeout(timer);
  }, [copied]);

  return (
    <div className="flex items-center gap-2">
      <dt className="w-20 shrink-0 text-muted-foreground">{label}</dt>
      <dd className="flex min-w-0 flex-1 items-center gap-0.5">
        <code className="min-w-0 flex-1 truncate font-mono text-xs">
          {secret && !revealed ? "•".repeat(12) : value}
        </code>
        {secret && (
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label={revealed ? "Hide password" : "Show password"}
            onClick={() => setRevealed((current) => !current)}
            className="text-muted-foreground"
          >
            <HugeiconsIcon icon={revealed ? ViewOffIcon : ViewIcon} />
          </Button>
        )}
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          aria-label={`Copy ${label.toLowerCase()}`}
          onClick={async () => {
            await navigator.clipboard.writeText(value);
            setCopied(true);
          }}
          className="text-muted-foreground"
        >
          <HugeiconsIcon
            icon={copied ? CheckIcon : CopyIcon}
            className={copied ? "text-emerald-600 dark:text-emerald-400" : ""}
          />
        </Button>
      </dd>
    </div>
  );
}
