/** Legal and build-status footer shared across the panel and the landing page. */
export function SiteFooter() {
  return (
    <footer className="border-t py-6">
      <div className="mx-auto flex w-full max-w-6xl flex-col items-center gap-2 px-4 text-center sm:px-6">
        <p className="text-xs text-muted-foreground">
          © 2026 LodeStone Panel. All Rights Reserved.
        </p>
        <span className="inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 font-mono text-[10px] font-medium tracking-widest text-muted-foreground uppercase">
          <span
            aria-hidden
            className="size-1.5 rounded-full bg-[var(--lodestone-clay)]"
          />
          Alpha build
        </span>
      </div>
    </footer>
  );
}
