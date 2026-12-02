"use client";

import {
  Activity01Icon,
  ChartLineData01Icon,
  CompassIcon,
  Database01Icon,
  Folder01Icon,
  PuzzleIcon,
  Settings01Icon,
  SlidersHorizontalIcon,
  SquareTerminalIcon,
  UserRoundIcon,
  UsersIcon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon, type IconSvgElement } from "@hugeicons/react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { Fragment, useEffect, useState } from "react";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import type { ServerKind } from "@/lib/types";
import { cn } from "@/lib/utils";

type Tab = { href: string; label: string; icon: IconSvgElement };

export function ServerTabs({
  serverId,
  kind = "minecraft",
  database = false,
  variant = "bar",
  collapsed = false,
}: {
  serverId: number;
  kind?: ServerKind;
  /** Show the Database tab (connection details of a database server). */
  database?: boolean;
  variant?: "bar" | "sidebar";
  collapsed?: boolean;
}) {
  const pathname = usePathname();
  // The sidebar lives in a cached App Shell, so its prerendered HTML can carry
  // a different pathname than the page being hydrated. Decide active state
  // after mount so the server and first client render agree.
  const [mounted, setMounted] = useState(false);
  useEffect(() => setMounted(true), []);
  const base = `/dashboard/servers/${serverId}`;
  const trailing: Tab[] = [
    ...(kind === "blank"
      ? []
      : [{ href: `${base}/usage`, label: "Usage", icon: ChartLineData01Icon }]),
    { href: `${base}/activity`, label: "Activity", icon: Activity01Icon },
    { href: `${base}/subusers`, label: "Subusers", icon: UsersIcon },
    ...(kind === "minecraft"
      ? [
          {
            href: `${base}/plugins`,
            label: "Plugins",
            icon: PuzzleIcon,
          },
        ]
      : []),
    { href: `${base}/settings`, label: "Settings", icon: Settings01Icon },
  ];
  const files: Tab = {
    href: `${base}/files`,
    label: "Files",
    icon: Folder01Icon,
  };
  const tabs: Tab[] =
    kind === "blank"
      ? [files, ...trailing]
      : [
          { href: base, label: "Console", icon: SquareTerminalIcon },
          ...(database
            ? [
                {
                  href: `${base}/database`,
                  label: "Database",
                  icon: Database01Icon,
                },
              ]
            : []),
          files,
          ...(kind === "minecraft"
            ? [
                { href: `${base}/worlds`, label: "Worlds", icon: CompassIcon },
                {
                  href: `${base}/players`,
                  label: "Players",
                  icon: UserRoundIcon,
                },
                {
                  href: `${base}/properties`,
                  label: "Properties",
                  icon: SlidersHorizontalIcon,
                },
              ]
            : []),
          ...trailing,
        ];

  const sidebar = variant === "sidebar";
  const iconOnly = sidebar && collapsed;

  return (
    <nav
      aria-label="Server sections"
      className={
        sidebar
          ? cn("flex flex-col gap-0.5 py-3", iconOnly ? "px-1.5" : "px-2")
          : "flex gap-0.5 overflow-x-auto px-2 sm:px-4"
      }
    >
      {tabs.map(({ href, label, icon: Icon }) => {
        const active = mounted
          ? href === `${base}/files`
            ? pathname === href || pathname.startsWith(`${href}/`)
            : pathname === href
          : false;
        const link = (
          <Link
            href={href}
            aria-label={iconOnly ? label : undefined}
            aria-current={active ? "page" : undefined}
            className={cn(
              "relative inline-flex shrink-0 items-center gap-2 text-[13px] font-medium whitespace-nowrap outline-none transition-colors focus-visible:ring-3 focus-visible:ring-ring/50",
              sidebar
                ? cn(
                    "h-9 rounded-lg px-2.5",
                    iconOnly && "w-9 justify-center px-0",
                  )
                : "h-10 rounded-t-md px-2.5",
              active
                ? sidebar
                  ? "bg-accent text-foreground before:absolute before:inset-y-2 before:left-0 before:w-0.5 before:rounded-full before:bg-[var(--lodestone-clay)]"
                  : "text-foreground after:absolute after:inset-x-3 after:bottom-0 after:h-0.5 after:rounded-full after:bg-[var(--lodestone-clay)]"
                : "text-muted-foreground hover:bg-accent/50 hover:text-foreground",
            )}
          >
            <HugeiconsIcon icon={Icon} className="size-4 shrink-0" />
            {!iconOnly && label}
          </Link>
        );

        if (iconOnly) {
          return (
            <Tooltip key={href}>
              <TooltipTrigger render={link} />
              <TooltipContent side="right">{label}</TooltipContent>
            </Tooltip>
          );
        }
        return <Fragment key={href}>{link}</Fragment>;
      })}
    </nav>
  );
}
