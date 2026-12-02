"use client";

import { ServerIcon, Shield01Icon } from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { cn } from "@/lib/utils";

/** Primary destinations in the panel header. */
export function MainNav({ showAdmin = false }: { showAdmin?: boolean }) {
  const pathname = usePathname();
  const serversActive =
    pathname === "/dashboard" || pathname.startsWith("/dashboard/");
  const adminActive = pathname === "/admin" || pathname.startsWith("/admin/");

  return (
    <nav aria-label="Main" className="flex items-center gap-1">
      <Link
        href="/dashboard"
        aria-current={serversActive ? "page" : undefined}
        className={cn(
          "relative inline-flex h-14 items-center gap-2 rounded-md px-2 text-sm font-medium outline-none transition-colors focus-visible:ring-3 focus-visible:ring-ring/50",
          serversActive
            ? "text-foreground"
            : "text-muted-foreground hover:text-foreground",
        )}
      >
        <HugeiconsIcon icon={ServerIcon} className="size-4 shrink-0" />
        Servers
        {serversActive && (
          <span
            aria-hidden
            className="absolute inset-x-1 bottom-0 h-0.5 rounded-full bg-[var(--lodestone-clay)]"
          />
        )}
      </Link>
      {showAdmin && (
        <Link
          href="/admin"
          aria-current={adminActive ? "page" : undefined}
          className={cn(
            "relative inline-flex h-14 items-center gap-2 rounded-md px-2 text-sm font-medium outline-none transition-colors focus-visible:ring-3 focus-visible:ring-ring/50",
            adminActive
              ? "text-foreground"
              : "text-muted-foreground hover:text-foreground",
          )}
        >
          <HugeiconsIcon icon={Shield01Icon} className="size-4" />
          Admin
          {adminActive && (
            <span
              aria-hidden
              className="absolute inset-x-1 bottom-0 h-0.5 rounded-full bg-[var(--lodestone-clay)]"
            />
          )}
        </Link>
      )}
    </nav>
  );
}
