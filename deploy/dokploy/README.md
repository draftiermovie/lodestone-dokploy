# Lodestone on Dokploy

One image runs the Lodestone API (Rust) and web app (Next.js). A Garage
container provides the S3 storage the panel uses for profile pictures.

## Files

Put them in the repository at `deploy/dokploy/`:

| File | Purpose |
| --- | --- |
| `Dockerfile` | Multi-stage build: API, web app, small Node runtime with the Docker CLI |
| `Dockerfile.dockerignore` | Keeps `node_modules`, `target`, `.next` and local data out of the build |
| `docker-entrypoint.sh` | Starts the API on `127.0.0.1:3001` and the web app on `:3000` |
| `compose.yaml` | Lodestone + Garage for a Dokploy **Compose** service |
| `.env.example` | Variables to fill in on Dokploy's Environment tab |

## Deploy

1. In Dokploy: **Create Service → Compose**. Use the Lodestone Git repository,
   and set **Compose Path** to `./deploy/dokploy/compose.yaml`.
2. On the **Environment** tab, paste `.env.example` and fill in each secret
   (the commands to generate them are in the file). Generate them once and
   keep them: the Garage keys must stay the same across deploys.
3. **Domains**: add your domain for the `lodestone` service, port `3000`,
   with HTTPS.
4. **Deploy**, open the domain and sign up. The first account becomes the
   admin, and a "Databases" collection is created automatically.

### Without Git (pre-built image)

```bash
docker build -f deploy/dokploy/Dockerfile -t registry.example.com/lodestone:latest .
docker push registry.example.com/lodestone:latest
```

Then, in `compose.yaml`, remove the `build:` block and set `image:` to the
pushed tag.

## Things to know

- **Docker socket.** Lodestone starts game and database servers as sibling
  containers through `/var/run/docker.sock`. Whoever is admin in the panel
  effectively controls Docker on that host, so only run it on a machine you
  trust it with.
- **Server ports bypass Dokploy's proxy.** A Minecraft server or a public
  database listens directly on the host (starting at `MC_PORT_BASE`, 25565 by
  default). Open those ports in your firewall. Private databases listen on
  `127.0.0.1` only.
- **SFTP ports.** When SFTP is turned on for a server it gets its own port,
  starting at `SFTP_PORT_BASE` (2022 by default, set it on the `lodestone`
  service). Open that range in your firewall too.
- **Data.** The panel's SQLite database and service templates live in the
  `lodestone-data` volume (`/data`). Each server keeps its files in its own
  Docker volume named `granite-mc-…-data`. Back these up.
- **Service templates** are copied into `/data/services` on the first start.
  New templates from later image versions are added; your edits are kept.
- **PostgreSQL instead of SQLite:** set `DATABASE_URL=postgres://…` on the
  `lodestone` service.
- **Health check:** `GET /v0/health` on the API, run inside the container.
