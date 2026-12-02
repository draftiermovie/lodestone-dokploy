"use client";

import {
  ArrowUp01Icon,
  CheckIcon,
  ChevronRightIcon,
  Download01Icon,
  EllipsisIcon,
  FilePlusIcon,
  FolderOpenIcon,
  FolderPlusIcon,
  HardDriveIcon,
  LoaderCircleIcon,
  PencilIcon,
  PlusIcon,
  RefreshCwIcon,
  SquarePenIcon,
  TrashIcon,
  TriangleAlertIcon,
  Upload01Icon,
  XIcon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon, type IconSvgElement } from "@hugeicons/react";
import { usePathname, useRouter, useSearchParams } from "next/navigation";
import {
  type DragEvent,
  Fragment,
  type ReactNode,
  useEffect,
  useRef,
  useState,
} from "react";
import { toast } from "sonner";
import { useFileEditor } from "@/components/file-editor-provider";
import { FileNameDialog } from "@/components/file-name-dialog";
import { useServerLive } from "@/components/server-live";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { Progress } from "@/components/ui/progress";
import { Skeleton } from "@/components/ui/skeleton";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import {
  cachedListing,
  clearFileCache,
  setCachedListing,
} from "@/lib/file-cache";
import {
  errorMessage,
  filesUrl,
  formatModified,
  formatSize,
  iconFor,
  joinPath,
  opensInEditor,
  parentPath,
} from "@/lib/files";
import type { FileEntry, FileListResponse } from "@/lib/types";
import { cn } from "@/lib/utils";

type Listing =
  | { state: "loading" }
  | { state: "error"; status: number; message: string }
  | { state: "ready"; path: string; entries: FileEntry[] };

type Upload = {
  id: number;
  name: string;
  progress: number;
  state: "queued" | "uploading" | "done" | "error";
  error?: string;
};

type NameDialog =
  | { kind: "folder" }
  | { kind: "file" }
  | { kind: "rename"; entry: FileEntry };

/** PUT a file with upload progress, which `fetch` cannot report. */
function uploadFile(
  url: string,
  file: File,
  onProgress: (fraction: number) => void,
) {
  return new Promise<void>((resolve, reject) => {
    const request = new XMLHttpRequest();
    request.open("PUT", url);
    request.upload.onprogress = (event) => {
      if (event.lengthComputable) {
        onProgress(event.loaded / event.total);
      }
    };
    request.onload = () => {
      if (request.status < 300) {
        resolve();
        return;
      }
      let message = "The upload failed.";
      try {
        message =
          (JSON.parse(request.responseText) as { error?: string }).error ??
          message;
      } catch {}
      reject(new Error(message));
    };
    request.onerror = () =>
      reject(new Error("The upload failed. Check your connection."));
    request.send(file);
  });
}

export function FileManager({ serverId }: { serverId: number }) {
  const router = useRouter();
  const pathname = usePathname();
  const searchParams = useSearchParams();
  const path = joinPath(searchParams.get("path") ?? "");

  const { revision } = useServerLive();
  const { openFile, setActivePath } = useFileEditor();
  const [listing, setListing] = useState<Listing>({ state: "loading" });
  const [reload, setReload] = useState(0);
  const [uploads, setUploads] = useState<Upload[]>([]);
  const [uploadOpen, setUploadOpen] = useState(false);
  const [modalDragging, setModalDragging] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [nameDialog, setNameDialog] = useState<NameDialog | null>(null);
  const [deleting, setDeleting] = useState<FileEntry | null>(null);
  const [deletePending, setDeletePending] = useState(false);
  const [replacing, setReplacing] = useState<File[] | null>(null);

  const fileInput = useRef<HTMLInputElement>(null);
  const dragDepth = useRef(0);
  const nextUploadId = useRef(0);

  // `reload` and `revision` are not read inside; changing them re-runs the
  // fetch on refresh and after the server was started, stopped or restarted.
  // biome-ignore lint/correctness/useExhaustiveDependencies: see above
  useEffect(() => {
    const controller = new AbortController();
    const cached = cachedListing(serverId, path);
    if (cached) {
      // Render instantly from the in-memory cache, then revalidate if stale.
      setListing({ state: "ready", path, entries: cached.entries });
      if (!cached.stale) return;
    } else {
      // Keep showing the previous folder while refreshing it; only show the
      // skeleton when changing folders.
      setListing((previous) =>
        previous.state === "ready" && previous.path === path
          ? previous
          : { state: "loading" },
      );
    }

    (async () => {
      try {
        const response = await fetch(filesUrl(serverId, "", { path }), {
          signal: controller.signal,
        });
        if (!response.ok) {
          setListing({
            state: "error",
            status: response.status,
            message: await errorMessage(response, "Could not load the files."),
          });
          return;
        }
        const data = (await response.json()) as FileListResponse;
        setCachedListing(serverId, data.path, data.entries);
        setListing({ state: "ready", path: data.path, entries: data.entries });
      } catch {
        if (!controller.signal.aborted) {
          setListing({
            state: "error",
            status: 0,
            message: "Could not reach the panel. Check your connection.",
          });
        }
      }
    })();

    return () => controller.abort();
  }, [serverId, path, reload, revision]);

  useEffect(() => {
    setActivePath(null);
  }, [setActivePath]);

  const refresh = () => {
    clearFileCache(serverId);
    setReload((value) => value + 1);
  };
  const entries = listing.state === "ready" ? listing.entries : [];

  function navigate(target: string) {
    const query = target ? `?${new URLSearchParams({ path: target })}` : "";
    router.push(`${pathname}${query}`, { scroll: false });
  }

  function download(target: string) {
    const link = document.createElement("a");
    link.href = filesUrl(serverId, "/download", { path: target });
    link.download = "";
    document.body.append(link);
    link.click();
    link.remove();
  }

  function open(entry: FileEntry) {
    const target = joinPath(path, entry.name);
    if (entry.kind === "directory") {
      navigate(target);
    } else if (opensInEditor(entry)) {
      openFile(target);
    } else {
      download(target);
    }
  }

  async function runUploads(files: File[], overwrite: boolean) {
    const queued = files.map((file) => ({
      id: nextUploadId.current++,
      name: file.name,
      progress: 0,
      state: "queued" as const,
    }));
    setUploads((previous) => [...previous, ...queued]);
    const update = (id: number, change: Partial<Upload>) =>
      setUploads((previous) =>
        previous.map((upload) =>
          upload.id === id ? { ...upload, ...change } : upload,
        ),
      );

    // One at a time keeps big uploads from competing for bandwidth.
    for (const [index, file] of files.entries()) {
      const { id } = queued[index];
      update(id, { state: "uploading" });
      try {
        await uploadFile(
          filesUrl(serverId, "/content", {
            path: joinPath(path, file.name),
            overwrite: String(overwrite),
          }),
          file,
          (progress) => update(id, { progress }),
        );
        update(id, { state: "done", progress: 1 });
        window.setTimeout(
          () =>
            setUploads((previous) =>
              previous.filter((upload) => upload.id !== id),
            ),
          2500,
        );
      } catch (cause) {
        update(id, {
          state: "error",
          error: cause instanceof Error ? cause.message : "The upload failed.",
        });
      }
    }
    refresh();
  }

  function startUpload(files: File[]) {
    if (files.length === 0) {
      return;
    }
    const existing = new Set(entries.map((entry) => entry.name));
    if (files.some((file) => existing.has(file.name))) {
      setReplacing(files);
    } else {
      void runUploads(files, false);
    }
  }

  function handleDrop(event: DragEvent<HTMLDivElement>) {
    event.preventDefault();
    dragDepth.current = 0;
    setDragging(false);
    if (listing.state !== "ready") {
      return;
    }

    const items = Array.from(event.dataTransfer.items);
    const folders = items.filter(
      (item) => item.webkitGetAsEntry?.()?.isDirectory,
    ).length;
    if (folders > 0) {
      toast.warning("Folders cannot be uploaded directly.", {
        description: "Upload the files inside, or a .zip of the folder.",
      });
    }
    const files = items
      .filter((item) => !item.webkitGetAsEntry?.()?.isDirectory)
      .map((item) => item.getAsFile())
      .filter((file): file is File => file !== null);
    startUpload(files);
  }

  function handleDragEnter(event: DragEvent<HTMLDivElement>) {
    if (!event.dataTransfer.types.includes("Files")) {
      return;
    }
    event.preventDefault();
    dragDepth.current += 1;
    setDragging(true);
  }

  function handleDragLeave() {
    dragDepth.current = Math.max(0, dragDepth.current - 1);
    if (dragDepth.current === 0) {
      setDragging(false);
    }
  }

  async function submitName(name: string): Promise<string | null> {
    if (!nameDialog) {
      return null;
    }
    const target = joinPath(path, name);
    let response: Response;
    if (nameDialog.kind === "folder") {
      response = await fetch(filesUrl(serverId, "/folders"), {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ path: target }),
      });
    } else if (nameDialog.kind === "file") {
      response = await fetch(filesUrl(serverId, "/content", { path: target }), {
        method: "PUT",
        body: "",
      });
    } else {
      response = await fetch(filesUrl(serverId, "/move"), {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          from: joinPath(path, nameDialog.entry.name),
          to: target,
        }),
      });
    }

    if (!response.ok) {
      return errorMessage(response, "That did not work. Try again.");
    }
    refresh();
    if (nameDialog.kind === "file") {
      openFile(target);
    } else if (nameDialog.kind === "folder") {
      toast.success(`Created folder ${name}`);
    } else {
      toast.success(`Renamed to ${name}`);
    }
    return null;
  }

  async function confirmDelete() {
    if (!deleting) {
      return;
    }
    setDeletePending(true);
    const response = await fetch(
      filesUrl(serverId, "", { path: joinPath(path, deleting.name) }),
      { method: "DELETE" },
    );
    setDeletePending(false);
    if (response.ok) {
      toast.success(`Deleted ${deleting.name}`);
      setDeleting(null);
      refresh();
    } else {
      toast.error(await errorMessage(response, "Could not delete it."));
    }
  }

  const segments = path ? path.split("/") : [];
  const ready = listing.state === "ready";

  return (
    <section
      aria-label="Server files"
      className="overflow-hidden rounded-xl border bg-card shadow-xs"
    >
      {/* Toolbar */}
      <div className="flex flex-col gap-2 border-b bg-muted/20 p-2 sm:flex-row sm:items-center sm:gap-3 sm:px-3">
        <nav
          aria-label="Folder"
          className="terminal-scroll flex min-w-0 flex-1 items-center overflow-x-auto font-mono text-xs [scrollbar-width:none]"
        >
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => navigate("")}
            className={cn(
              "h-auto shrink-0 gap-1.5 rounded-md px-2 py-1.5 font-medium",
              segments.length > 0 && "text-muted-foreground",
            )}
            aria-current={segments.length === 0 ? "page" : undefined}
          >
            <HugeiconsIcon icon={HardDriveIcon} className="size-4" />
            Server
          </Button>
          {segments.map((segment, index) => {
            const target = segments.slice(0, index + 1).join("/");
            const current = index === segments.length - 1;
            return (
              <Fragment key={target}>
                <HugeiconsIcon
                  icon={ChevronRightIcon}
                  className="size-3.5 shrink-0 text-muted-foreground/70"
                />
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  onClick={() => navigate(target)}
                  aria-current={current ? "page" : undefined}
                  className={cn(
                    "h-auto max-w-[12rem] shrink-0 truncate rounded-md px-2 py-1.5",
                    current
                      ? "font-medium"
                      : "text-muted-foreground hover:text-foreground",
                  )}
                >
                  {segment}
                </Button>
              </Fragment>
            );
          })}
        </nav>

        <div className="flex items-center gap-1">
          <Tooltip>
            <TooltipTrigger
              render={
                <Button
                  variant="ghost"
                  size="icon"
                  disabled={!path}
                  onClick={() => navigate(parentPath(path))}
                  aria-label="Up one folder"
                />
              }
            >
              <HugeiconsIcon icon={ArrowUp01Icon} />
            </TooltipTrigger>
            <TooltipContent>Up one folder</TooltipContent>
          </Tooltip>
          <Tooltip>
            <TooltipTrigger
              render={
                <Button
                  variant="ghost"
                  size="icon"
                  onClick={refresh}
                  aria-label="Refresh"
                />
              }
            >
              <HugeiconsIcon icon={RefreshCwIcon} />
            </TooltipTrigger>
            <TooltipContent>Refresh</TooltipContent>
          </Tooltip>

          <div className="ml-auto flex items-center gap-1 sm:ml-1">
            <DropdownMenu>
              <DropdownMenuTrigger
                disabled={!ready}
                render={<Button variant="outline" />}
              >
                <HugeiconsIcon icon={PlusIcon} data-icon="inline-start" />
                New
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end" className="min-w-40">
                <DropdownMenuItem
                  onClick={() => setNameDialog({ kind: "folder" })}
                >
                  <HugeiconsIcon icon={FolderPlusIcon} />
                  Folder
                </DropdownMenuItem>
                <DropdownMenuItem
                  onClick={() => setNameDialog({ kind: "file" })}
                >
                  <HugeiconsIcon icon={FilePlusIcon} />
                  Text file
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
            <Button disabled={!ready} onClick={() => setUploadOpen(true)}>
              <HugeiconsIcon icon={Upload01Icon} data-icon="inline-start" />
              Upload
            </Button>
            {uploads.length > 0 && !uploadOpen && (
              <Button
                variant="ghost"
                onClick={() => setUploadOpen(true)}
                aria-label="View upload progress"
              >
                <HugeiconsIcon
                  icon={LoaderCircleIcon}
                  className="animate-spin motion-reduce:animate-none"
                  data-icon="inline-start"
                />
                Uploading {uploads.length}…
              </Button>
            )}
            <Input
              ref={fileInput}
              type="file"
              multiple
              className="hidden"
              onChange={(event) => {
                const files = Array.from(event.target.files ?? []);
                if (files.length) {
                  setUploadOpen(true);
                  startUpload(files);
                }
                event.target.value = "";
              }}
            />
          </div>
        </div>
      </div>

      <Dialog open={uploadOpen} onOpenChange={setUploadOpen}>
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>Upload files</DialogTitle>
            <DialogDescription>
              Add files to{" "}
              {path ? <code className="font-mono">{path}</code> : "this folder"}
              . You can select several at once.
            </DialogDescription>
          </DialogHeader>

          {uploads.length === 0 ? (
            <button
              type="button"
              onClick={() => fileInput.current?.click()}
              onDragEnter={(event) => {
                event.preventDefault();
                setModalDragging(true);
              }}
              onDragOver={(event) => event.preventDefault()}
              onDragLeave={() => setModalDragging(false)}
              onDrop={(event) => {
                event.preventDefault();
                setModalDragging(false);
                const files = Array.from(event.dataTransfer.files);
                if (files.length) startUpload(files);
              }}
              className={cn(
                "grid cursor-pointer place-items-center rounded-xl border border-dashed px-6 py-12 text-center outline-none transition-colors focus-visible:ring-3 focus-visible:ring-ring/50",
                modalDragging
                  ? "border-[var(--lodestone-clay)] bg-[var(--lodestone-clay)]/5"
                  : "border-border hover:border-foreground/25 hover:bg-muted/30",
              )}
            >
              <span className="grid size-11 place-items-center rounded-xl bg-muted text-muted-foreground">
                <HugeiconsIcon icon={Upload01Icon} className="size-5" />
              </span>
              <span className="mt-3 block text-sm font-medium">
                {modalDragging
                  ? "Drop to upload"
                  : "Drag files here or click to browse"}
              </span>
              <span className="mt-1 block text-xs text-muted-foreground">
                Multiple files · up to 512 MiB each
              </span>
            </button>
          ) : (
            <ul aria-label="Uploads" className="grid gap-3">
              {uploads.map((upload) => (
                <li
                  key={upload.id}
                  className="flex items-center gap-3 rounded-lg border px-3 py-2.5 text-sm"
                >
                  {upload.state === "done" ? (
                    <HugeiconsIcon
                      icon={CheckIcon}
                      className="size-4 shrink-0 text-emerald-600 dark:text-emerald-400"
                    />
                  ) : upload.state === "error" ? (
                    <HugeiconsIcon
                      icon={TriangleAlertIcon}
                      className="size-4 shrink-0 text-destructive"
                    />
                  ) : (
                    <HugeiconsIcon
                      icon={LoaderCircleIcon}
                      className="size-4 shrink-0 animate-spin text-muted-foreground motion-reduce:animate-none"
                    />
                  )}
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center justify-between gap-3">
                      <p className="truncate font-medium">{upload.name}</p>
                      <span className="shrink-0 font-mono text-xs tabular-nums text-muted-foreground">
                        {upload.state === "done"
                          ? "Done"
                          : upload.state === "error"
                            ? "Failed"
                            : `${Math.round(upload.progress * 100)}%`}
                      </span>
                    </div>
                    {upload.state === "error" ? (
                      <p className="truncate text-xs text-destructive">
                        {upload.error}
                      </p>
                    ) : (
                      <Progress
                        value={Math.round(upload.progress * 100)}
                        aria-label={`Uploading ${upload.name}`}
                        className="mt-1.5"
                      />
                    )}
                  </div>
                  {upload.state === "error" && (
                    <Button
                      variant="ghost"
                      size="icon-sm"
                      aria-label={`Dismiss ${upload.name}`}
                      onClick={() =>
                        setUploads((previous) =>
                          previous.filter((item) => item.id !== upload.id),
                        )
                      }
                    >
                      <HugeiconsIcon icon={XIcon} />
                    </Button>
                  )}
                </li>
              ))}
            </ul>
          )}

          <DialogFooter>
            <Button variant="outline" onClick={() => setUploadOpen(false)}>
              {uploads.length > 0 ? "Close" : "Cancel"}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* Listing, also the drop target for uploads */}
      {/* biome-ignore lint/a11y/noStaticElementInteractions: drag and drop is an optional shortcut for the Upload button. */}
      <div
        className="relative min-h-80"
        onDragEnter={handleDragEnter}
        onDragOver={(event) => {
          if (dragging) {
            event.preventDefault();
          }
        }}
        onDragLeave={handleDragLeave}
        onDrop={handleDrop}
      >
        {listing.state === "loading" && <ListingSkeleton />}

        {listing.state === "error" && (
          <ListingMessage
            icon={TriangleAlertIcon}
            title="Could not open this folder"
            description={listing.message}
            action={
              listing.status === 409 || listing.status === 0 ? (
                <Button variant="outline" onClick={refresh}>
                  <HugeiconsIcon
                    icon={RefreshCwIcon}
                    data-icon="inline-start"
                  />
                  Try again
                </Button>
              ) : path ? (
                <Button variant="outline" onClick={() => navigate("")}>
                  <HugeiconsIcon
                    icon={HardDriveIcon}
                    data-icon="inline-start"
                  />
                  Go to the top folder
                </Button>
              ) : null
            }
          />
        )}

        {ready && entries.length === 0 && (
          <ListingMessage
            icon={FolderOpenIcon}
            title="This folder is empty"
            description="Drop files here or use Upload to add some. You can do this while the server is stopped."
          />
        )}

        {ready && entries.length > 0 && (
          <div className="text-sm">
            <div
              aria-hidden
              className="hidden grid-cols-[minmax(0,1fr)_6rem_11rem_2.5rem] gap-4 border-b bg-muted/20 px-4 py-2 font-mono text-xs text-muted-foreground md:grid"
            >
              <span>Name</span>
              <span className="text-right">Size</span>
              <span>Modified</span>
            </div>
            <ul aria-label="Files">
              {entries.map((entry) => {
                const Icon = iconFor(entry);
                const isFolder = entry.kind === "directory";
                const target = joinPath(path, entry.name);
                return (
                  <li
                    key={entry.name}
                    className="group grid grid-cols-[minmax(0,1fr)_2.5rem] items-center gap-x-4 border-b px-2 last:border-b-0 hover:bg-accent/40 md:grid-cols-[minmax(0,1fr)_6rem_11rem_2.5rem] md:px-4"
                  >
                    <span className="min-w-0">
                      <Button
                        type="button"
                        variant="ghost"
                        onClick={() => open(entry)}
                        disabled={entry.kind === "other"}
                        className="h-auto w-full min-w-0 justify-start gap-3 rounded-md px-2 py-2.5 text-left disabled:cursor-default md:px-0"
                      >
                        <HugeiconsIcon
                          icon={Icon}
                          className={cn(
                            "size-5 shrink-0",
                            isFolder
                              ? "fill-muted-foreground/15 text-muted-foreground"
                              : "text-muted-foreground",
                          )}
                        />
                        <span className="min-w-0">
                          <span
                            className={cn(
                              "block truncate",
                              isFolder && "font-medium",
                              entry.name.startsWith(".") &&
                                "text-muted-foreground",
                            )}
                          >
                            {entry.name}
                          </span>
                          <span className="block truncate text-xs text-muted-foreground tabular-nums md:hidden">
                            {isFolder ? "Folder" : formatSize(entry.size)},{" "}
                            {formatModified(entry.modified)}
                          </span>
                        </span>
                      </Button>
                    </span>
                    <span className="hidden text-right text-muted-foreground tabular-nums md:block">
                      {isFolder ? "" : formatSize(entry.size)}
                    </span>
                    <span className="hidden truncate text-muted-foreground tabular-nums md:block">
                      {formatModified(entry.modified)}
                    </span>
                    <span className="flex justify-end">
                      <DropdownMenu>
                        <DropdownMenuTrigger
                          render={
                            <Button
                              variant="ghost"
                              size="icon"
                              aria-label={`Actions for ${entry.name}`}
                              className="text-muted-foreground"
                            />
                          }
                        >
                          <HugeiconsIcon icon={EllipsisIcon} />
                        </DropdownMenuTrigger>
                        <DropdownMenuContent align="end" className="min-w-44">
                          {isFolder ? (
                            <DropdownMenuItem onClick={() => navigate(target)}>
                              <HugeiconsIcon icon={FolderOpenIcon} />
                              Open
                            </DropdownMenuItem>
                          ) : (
                            entry.kind === "file" && (
                              <DropdownMenuItem
                                onClick={() => openFile(target)}
                              >
                                <HugeiconsIcon icon={SquarePenIcon} />
                                Edit
                              </DropdownMenuItem>
                            )
                          )}
                          <DropdownMenuItem onClick={() => download(target)}>
                            <HugeiconsIcon icon={Download01Icon} />
                            {isFolder ? "Download as .tar.gz" : "Download"}
                          </DropdownMenuItem>
                          <DropdownMenuItem
                            onClick={() =>
                              setNameDialog({ kind: "rename", entry })
                            }
                          >
                            <HugeiconsIcon icon={PencilIcon} />
                            Rename
                          </DropdownMenuItem>
                          <DropdownMenuSeparator />
                          <DropdownMenuItem
                            variant="destructive"
                            onClick={() => setDeleting(entry)}
                          >
                            <HugeiconsIcon icon={TrashIcon} />
                            Delete
                          </DropdownMenuItem>
                        </DropdownMenuContent>
                      </DropdownMenu>
                    </span>
                  </li>
                );
              })}
            </ul>
          </div>
        )}

        {dragging && (
          <div className="pointer-events-none absolute inset-2 grid place-items-center rounded-xl border-2 border-dashed border-foreground/30 bg-background/85 backdrop-blur-sm">
            <div className="text-center">
              <HugeiconsIcon
                icon={Upload01Icon}
                className="mx-auto size-8 text-muted-foreground"
              />
              <p className="mt-2 font-medium">
                Drop to upload to {segments.at(-1) ?? "the server folder"}
              </p>
            </div>
          </div>
        )}
      </div>

      <FileNameDialog
        open={nameDialog !== null}
        onOpenChange={(isOpen) => {
          if (!isOpen) {
            setNameDialog(null);
          }
        }}
        title={
          nameDialog?.kind === "folder"
            ? "New folder"
            : nameDialog?.kind === "file"
              ? "New text file"
              : `Rename ${nameDialog?.entry.name ?? ""}`
        }
        description={
          nameDialog?.kind === "rename"
            ? "Plugins and the server look for files by name, so renaming can change what gets loaded."
            : `It is created in ${path ? `/${path}` : "the server folder"}.`
        }
        submitLabel={nameDialog?.kind === "rename" ? "Rename" : "Create"}
        initialName={nameDialog?.kind === "rename" ? nameDialog.entry.name : ""}
        onSubmit={submitName}
      />

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(isOpen) => {
          if (!isOpen) {
            setDeleting(null);
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete {deleting?.name}?</AlertDialogTitle>
            <AlertDialogDescription>
              {deleting?.kind === "directory"
                ? "The folder and everything in it are deleted. This cannot be undone."
                : "The file is deleted. This cannot be undone."}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={deletePending}
              onClick={confirmDelete}
            >
              {deletePending ? "Deleting…" : "Delete"}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog
        open={replacing !== null}
        onOpenChange={(isOpen) => {
          if (!isOpen) {
            setReplacing(null);
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Replace existing files?</AlertDialogTitle>
            <AlertDialogDescription>
              {(() => {
                const existing = new Set(entries.map((entry) => entry.name));
                const names = (replacing ?? [])
                  .map((file) => file.name)
                  .filter((name) => existing.has(name));
                return names.length === 1
                  ? `${names[0]} already exists here and will be replaced.`
                  : `${names.length} files already exist here and will be replaced.`;
              })()}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              onClick={() => {
                const files = replacing ?? [];
                setReplacing(null);
                void runUploads(files, true);
              }}
            >
              Replace
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  );
}

function ListingSkeleton() {
  return (
    <div className="divide-y" aria-busy>
      {[72, 56, 64, 48, 60, 40].map((width) => (
        <div key={width} className="flex items-center gap-3 px-4 py-3">
          <Skeleton className="size-5 rounded" />
          <Skeleton className="h-4" style={{ width: `${width * 3}px` }} />
        </div>
      ))}
    </div>
  );
}

function ListingMessage({
  icon: Icon,
  title,
  description,
  action,
}: {
  icon: IconSvgElement;
  title: string;
  description: string;
  action?: ReactNode;
}) {
  return (
    <div className="flex flex-col items-center px-6 py-16 text-center">
      <span className="grid size-12 place-items-center rounded-full bg-muted text-muted-foreground">
        <HugeiconsIcon icon={Icon} className="size-6" />
      </span>
      <h3 className="mt-4 text-base font-semibold">{title}</h3>
      <p className="mt-1 max-w-sm text-sm text-muted-foreground">
        {description}
      </p>
      {action && <div className="mt-5">{action}</div>}
    </div>
  );
}
