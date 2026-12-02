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

# Databases used to be service templates; they are now a server kind of
# their own. Remove the old bundled template files, but only when they are
# unchanged, so the panel does not list them as unassigned services.
while read -r key sum; do
  file="$LODESTONE_SERVICES_DIR/$key.toml"
  if [ -f "$file" ] && [ "$(sha256sum "$file" | cut -c1-64)" = "$sum" ]; then
    rm -f "$file"
  fi
done <<'OLD_TEMPLATES'
postgres 1859bdc97c376d4ac5fd36ac3c4873d6f277d306ceae1831f86a554ed11709df
mysql 30ae46350e777b303948f25c1143b0f8397b666d95737d387214f4eecd9d87b7
mariadb 7a338f07118ffa093bfaafc5dde5bf5b7c5a0d6dd53ba7fe251acf743f953a05
mongodb 7ea35e5534b06e10638a38b528348dc218341bc5080cc4b895e0d7713953394c
redis 2da7a98513e401d8fa546aa82fe31e19e71b4f1ca4e899bd9c144ae42f06c949
valkey 1eb5820bc9e09c764be7f34e5405e61983e1be8b319fee9e92ba0e87fa631922
OLD_TEMPLATES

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
