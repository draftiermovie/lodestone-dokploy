"use client";

import Image from "next/image";
import { useRef, useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";

const SIZE = 256;

type Point = { x: number; y: number };

/** Encode the cropped square as WebP, falling back to PNG where unsupported. */
async function encodeAvatar(canvas: HTMLCanvasElement) {
  for (const [type, quality, extension] of [
    ["image/webp", 0.82, "webp"],
    ["image/png", undefined, "png"],
  ] as const) {
    const blob = await new Promise<Blob | null>((resolve) =>
      canvas.toBlob(resolve, type, quality),
    );
    // Browsers silently fall back to PNG when a codec is unsupported; only
    // accept a blob that actually has the requested type.
    if (blob && blob.size > 0 && blob.type === type) return { blob, extension };
  }
  throw new Error("Could not encode the cropped image.");
}

/**
 * Uploads a square-cropped profile picture to the S3-backed avatar endpoint.
 * Servers and users use the same flow with different endpoints.
 */
export function AvatarPicker({
  endpoint,
  name,
  src,
  canEdit,
  onUploaded,
  onRemoved,
}: {
  endpoint: "me" | `servers/${number}`;
  name: string;
  src?: string;
  canEdit: boolean;
  onUploaded: (key: string) => void;
  onRemoved: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [image, setImage] = useState<HTMLImageElement | null>(null);
  const [zoom, setZoom] = useState(1);
  const [offset, setOffset] = useState<Point>({ x: 0, y: 0 });
  const [pending, setPending] = useState(false);
  const fileRef = useRef<HTMLInputElement>(null);
  const dragRef = useRef<Point | null>(null);

  const baseScale = image
    ? Math.max(SIZE / image.naturalWidth, SIZE / image.naturalHeight)
    : 1;
  const scale = baseScale * zoom;
  const width = image ? image.naturalWidth * scale : SIZE;
  const height = image ? image.naturalHeight * scale : SIZE;

  function clamp(next: Point): Point {
    return {
      x: Math.min(0, Math.max(SIZE - width, next.x)),
      y: Math.min(0, Math.max(SIZE - height, next.y)),
    };
  }

  function chooseFile(file: File | undefined) {
    if (!file) return;
    if (!file.type.startsWith("image/")) {
      toast.error("Choose an image file.");
      return;
    }
    const url = URL.createObjectURL(file);
    const next = new window.Image();
    next.onload = () => {
      setImage(next);
      setZoom(1);
      setOffset(clamp({ x: 0, y: 0 }));
      URL.revokeObjectURL(url);
    };
    next.onerror = () => {
      toast.error("That image could not be opened.");
      URL.revokeObjectURL(url);
    };
    next.src = url;
  }

  async function upload() {
    if (!image) return;
    setPending(true);
    try {
      const canvas = document.createElement("canvas");
      canvas.width = SIZE;
      canvas.height = SIZE;
      const context = canvas.getContext("2d");
      if (!context) throw new Error("Could not prepare the image.");
      // A viewport pixel (x, y) maps to image pixel (x - offset.x) / scale.
      // Sampling with a positive offset would read outside the source and
      // leave blank bands along the cropped edge.
      const sourceSize = SIZE / scale;
      const sourceX = Math.max(
        0,
        Math.min(image.naturalWidth - sourceSize, -offset.x / scale),
      );
      const sourceY = Math.max(
        0,
        Math.min(image.naturalHeight - sourceSize, -offset.y / scale),
      );
      context.drawImage(
        image,
        sourceX,
        sourceY,
        sourceSize,
        sourceSize,
        0,
        0,
        SIZE,
        SIZE,
      );
      const { blob, extension } = await encodeAvatar(canvas);

      const path =
        endpoint === "me"
          ? "/v0/me/avatar"
          : `/v0/servers/${endpoint.split("/")[1]}/avatar`;
      const response = await fetch(path, {
        method: "POST",
        body: (() => {
          const form = new FormData();
          form.append("file", blob, `avatar.${extension}`);
          return form;
        })(),
      });
      if (!response.ok) {
        const body = (await response.json().catch(() => ({}))) as {
          error?: string;
        };
        throw new Error(body.error ?? "Could not upload the picture.");
      }
      const data = (await response.json()) as { avatar_key?: string };
      toast.success("Profile picture updated");
      onUploaded(data.avatar_key ?? "");
      setOpen(false);
      setImage(null);
    } catch (cause) {
      toast.error(
        cause instanceof Error
          ? cause.message
          : "Could not upload the picture.",
      );
    } finally {
      setPending(false);
    }
  }

  async function remove() {
    setPending(true);
    try {
      const path =
        endpoint === "me"
          ? "/v0/me/avatar"
          : `/v0/servers/${endpoint.split("/")[1]}/avatar`;
      const response = await fetch(path, { method: "DELETE" });
      if (!response.ok) throw new Error("Could not remove the picture.");
      toast.success("Profile picture removed");
      onRemoved();
    } catch (cause) {
      toast.error(
        cause instanceof Error
          ? cause.message
          : "Could not remove the picture.",
      );
    } finally {
      setPending(false);
    }
  }

  const initial = Array.from(name.trim())[0]?.toUpperCase() ?? "?";
  const preview = src ? (
    <Image
      src={src}
      alt=""
      width={40}
      height={40}
      unoptimized
      className="size-10 rounded-lg object-cover"
    />
  ) : (
    <span className="grid size-10 place-items-center rounded-lg bg-[var(--lodestone-clay)] font-mono text-base font-bold text-[#2a1a12]">
      {initial}
    </span>
  );

  return (
    <div className="flex flex-wrap items-center gap-3">
      {preview}
      {canEdit && (
        <>
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => setOpen(true)}
          >
            Change picture
          </Button>
          {src && (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={pending}
              onClick={() => void remove()}
            >
              Remove
            </Button>
          )}
        </>
      )}

      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent className="max-w-md">
          <DialogHeader>
            <DialogTitle>Crop your picture</DialogTitle>
            <DialogDescription>
              Drag the image to frame it, then use the zoom controls. The result
              is saved as a square PNG.
            </DialogDescription>
          </DialogHeader>

          <Input
            ref={fileRef}
            type="file"
            accept="image/*"
            className="hidden"
            onChange={(event) => chooseFile(event.target.files?.[0])}
          />

          <div
            className="relative mx-auto size-64 cursor-grab touch-none overflow-hidden rounded-xl border bg-muted/40 active:cursor-grabbing"
            onPointerDown={(event) => {
              if (!image) return;
              dragRef.current = {
                x: event.clientX - offset.x,
                y: event.clientY - offset.y,
              };
              event.currentTarget.setPointerCapture(event.pointerId);
            }}
            onPointerMove={(event) => {
              const start = dragRef.current;
              if (!start) return;
              setOffset(
                clamp({
                  x: event.clientX - start.x,
                  y: event.clientY - start.y,
                }),
              );
            }}
            onPointerUp={() => {
              dragRef.current = null;
            }}
          >
            {image ? (
              <Image
                src={image.src}
                alt="Picture preview"
                width={width}
                height={height}
                unoptimized
                draggable={false}
                className="pointer-events-none max-w-none select-none"
                style={{
                  width,
                  height,
                  transform: `translate(${offset.x}px, ${offset.y}px)`,
                }}
              />
            ) : (
              <div className="grid size-full place-items-center text-sm text-muted-foreground">
                No image selected
              </div>
            )}
          </div>

          <div className="flex items-center justify-center gap-2">
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={!image || zoom <= 1}
              onClick={() => {
                const next = Math.max(1, zoom - 0.25);
                setZoom(next);
                setOffset((current) =>
                  clamp({
                    x: (current.x - SIZE / 2) * (next / zoom) + SIZE / 2,
                    y: (current.y - SIZE / 2) * (next / zoom) + SIZE / 2,
                  }),
                );
              }}
            >
              −
            </Button>
            <span className="w-12 text-center font-mono text-xs tabular-nums text-muted-foreground">
              {zoom.toFixed(2)}×
            </span>
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={!image || zoom >= 3}
              onClick={() => {
                const next = Math.min(3, zoom + 0.25);
                setZoom(next);
                setOffset((current) =>
                  clamp({
                    x: (current.x - SIZE / 2) * (next / zoom) + SIZE / 2,
                    y: (current.y - SIZE / 2) * (next / zoom) + SIZE / 2,
                  }),
                );
              }}
            >
              +
            </Button>
          </div>

          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              onClick={() => fileRef.current?.click()}
            >
              Choose file
            </Button>
            <Button
              type="button"
              disabled={!image || pending}
              onClick={() => void upload()}
            >
              {pending ? "Saving…" : "Save picture"}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
