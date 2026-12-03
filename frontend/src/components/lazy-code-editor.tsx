"use client";

import { LoaderCircleIcon } from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import dynamic from "next/dynamic";

/**
 * The Monaco-based {@link import("@/components/code-editor").CodeEditor},
 * loaded only in the browser.
 *
 * Monaco touches `window` while its modules are evaluated, so importing
 * `@/components/code-editor` statically anywhere on a page's server render
 * path (even from a Client Component, which is still pre-rendered on the
 * server) fails with "window is not defined". Always use this wrapper outside
 * of `code-editor.tsx` itself.
 */
export const CodeEditor = dynamic(
  () => import("@/components/code-editor").then((mod) => mod.CodeEditor),
  {
    ssr: false,
    loading: () => (
      <div className="grid h-full place-items-center text-sm text-muted-foreground">
        <HugeiconsIcon
          icon={LoaderCircleIcon}
          className="size-5 animate-spin motion-reduce:animate-none"
        />
      </div>
    ),
  },
);

/** The Monaco diff view, loaded only in the browser like {@link CodeEditor}. */
export const CodeDiff = dynamic(
  () => import("@/components/code-editor").then((mod) => mod.CodeDiff),
  {
    ssr: false,
    loading: () => (
      <div className="grid h-full place-items-center text-sm text-muted-foreground">
        <HugeiconsIcon
          icon={LoaderCircleIcon}
          className="size-5 animate-spin motion-reduce:animate-none"
        />
      </div>
    ),
  },
);
