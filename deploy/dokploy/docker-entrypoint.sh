#!/bin/sh
# Start the Lodestone API and web app in one container. If either exits, the
# container stops so Dokploy/Docker can restart it.
set -eu

# Bundled service templates are copied on first start (and new ones on
# upgrades). Existing files are never overwritten, so panel edits persist.
mkdir -p "$LODESTONE_SERVICES_DIR"
for file in /app/services-default/*.toml; do
  target="$LODESTONE_SERVICES_DIR/$(basename "$file")"
  [ -e "$target" ] || cp "$file" "$target"
done

if [ ! -S /var/run/docker.sock ]; then
  echo "warning: /var/run/docker.sock is not mounted; servers cannot be created." >&2
fi

PORT="$API_PORT" /app/lodestone-api &
api=$!

cd /app/frontend
node node_modules/next/dist/bin/next start --hostname "$HOSTNAME" --port "$PORT" &
web=$!

stopping=0
trap 'stopping=1; kill -TERM "$api" "$web" 2>/dev/null || true' TERM INT
# Exit as soon as one of the two processes ends.
while kill -0 "$api" 2>/dev/null && kill -0 "$web" 2>/dev/null; do
  sleep 2
done
kill -TERM "$api" "$web" 2>/dev/null || true
wait || true
[ "$stopping" = 1 ] && exit 0
exit 1
