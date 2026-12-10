# Putting the game online for friends (Task 13, Coolify since Task 14)

One link for everyone: `https://1v1.thesupersupersigma.com`, behind **Cloudflare Access** so only the people you
allow can open it. The web build ships the original game's assets, so it must never be public (brainstorm 1.20);
Access is what keeps it private. Since Task 14 the server runs as a **Coolify Docker Compose app**, like your other
services (brainstorm 1.20, decision of 2026-12-09); the systemd unit of Task 13 is kept as an alternative (appendix).

```
friend's browser ─https/wss─▶ Cloudflare (Access login) ─tunnel─▶ cloudflared ─http─▶ coolify-proxy (Traefik) ─http/ws─▶ rusty1v1 container :9800
   (cloudflared-main and coolify-proxy are containers on Docker's `coolify` network)                                    ├─ /          the web build (/srv/web, read-only)
                                                                                                                       ├─ /ws        the game (WebSocket)
                                                                                                                       ├─ /api/v1/…  our backend (docs/port/backend.md)
                                                                                                                       └─ /healthz   200 "ok" (the container's health check)
```

* **One port for everything:** the page, its wasm and assets, the game's WebSocket on `/ws`, the backend's API and
  the health check, all on the container's port 9800. Files are sent with their types, revalidated with `ETag`s and
  as the `.gz` copies `tools/build-web.sh` makes.
* **The page finds its server by itself**: opened as `https://host`, it plays on `wss://host/ws`.
* **Cloudflare terminates TLS**; Traefik and the container speak plain HTTP, and nothing is reachable from outside
  except through the tunnel and Access.

**What goes where.** The image (`deploy/Dockerfile`) holds the server binary and `data/original` (numbers only, from
git); never game art or audio. The rest comes from tsss-server's disk through `deploy/docker-compose.yml`:

| Host path | In the container | What | Mode |
|---|---|---|---|
| `/home/thesupersupersigma/rusty1v1LOL/dist/web` | `/srv/web` | the web build (`tools/build-web.sh`): page, wasm, assets | read-only |
| `/home/thesupersupersigma/rusty1v1LOL/ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets/TextAsset/base-list-of-bad-words_text-file_2018_07_30.txt` | `/srv/profanity.txt` | the original's name filter word list (`docs/port/backend.md` §4) | read-only |
| `/storage/rusty1v1` | `/data` | the backend's database, `rusty1v1.sqlite` | read-write |

Every map's collision data is in `data/original` (brainstorm 1.25: all under ~5 MB), so nothing else from `ignored/`
is needed at runtime. The settings, as environment variables (flags of `rusty1v1-server --help` win over them):

| Variable | Compose file's value | Meaning |
|---|---|---|
| `RUSTY1V1_BIND` | `0.0.0.0:9800` | inside the container; no host port is published |
| `RUSTY1V1_WEB_ROOT` | `/srv/web` | the web build |
| `RUSTY1V1_DATA` | (unset: `/app/data`, the image's copy) | another data folder, e.g. a mounted `data/original` |
| `RUSTY1V1_DB` | `/data/rusty1v1.sqlite` | the backend's database (unset: no backend) |
| `RUSTY1V1_PROFANITY` | `/srv/profanity.txt` | the name filter's word list (unset or missing file: no filter) |
| `RUSTY1V1_ACCESS_TEAM` | set in Coolify | your Zero Trust team domain, e.g. `yourteam.cloudflareaccess.com` (section 3) |
| `RUSTY1V1_ACCESS_AUD` | set in Coolify | the Access application's **Application Audience (AUD) Tag** (section 3) |
| `RUSTY1V1_TRUST_PROXY` | `private` | believe `CF-Connecting-IP` from Traefik (the Docker network), for the per-address limits (`backend.md` §3a) |
| `RUSTY1V1_GUESTS` | (unset) | guest accounts are the default without Access; `1` keeps them on even with Access |
| `RUSTY1V1_MAX_CONNECTIONS` | (unset: 256) | game connections at once |

Every block below starts with `cd`, so it can be pasted as it is.

## 1. On tsss-server: the web build and the folders (once, and after every update)

```sh
cd ~/rusty1v1LOL
git pull                       # the version to deploy
tools/build-web.sh             # dist/web: the page, the wasm, assets and their .gz copies (~20 min)
```

```sh
cd ~/rusty1v1LOL
# The database folder, owned by uid 1000 (the container's user). A plain folder: no ZFS compression wanted on work
# folders, and the database is small anyway.
sudo mkdir -p /storage/rusty1v1 && sudo chown 1000:1000 /storage/rusty1v1
# The mounts must exist before the first deploy:
ls dist/web/index.html ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets/TextAsset/base-list-of-bad-words_text-file_2018_07_30.txt
```

The container reads `dist/web` live: after `tools/build-web.sh` players get the new page on their next reload, even
without a redeploy. A server change (Rust code under `crates/`) needs a redeploy (section 2, step 5).

If the checkout or the storage folder moves, change the host paths in `deploy/docker-compose.yml` (they are the only
place they are written).

## 2. Coolify: the app

Your other compose app (`whoknows`) is built by Coolify from git, and all your apps use **`http://`** domains:
their Traefik routers listen only on the `http` entrypoint, because Cloudflare does TLS (check: `docker inspect
<container> | grep 'routers.*entryPoints'` shows `=http`, or the app's **Domains** field in Coolify starts with
`http://`). Do the same here.

**Way A, from the private GitHub repo (recommended, like `whoknows`):**

1. Coolify → **Projects** → your project (e.g. `thesupersupersigma`, or a new `rusty1v1LOL`) → **+ New** → **Private
   Repository (with GitHub App)** (or **Deploy Key**, whichever your other apps use) → `thesupersupersigma/rusty1v1LOL`,
   branch `master`.
2. **Build Pack: Docker Compose.** **Base Directory: `/deploy`**, **Docker Compose Location: `/docker-compose.yml`**
   (so the compose file's folder and the project folder are the same and its `context: ..` is the repo's root
   whichever Coolify uses). Continue.
3. On the service `rusty1v1`, **Domains**: `http://1v1.thesupersupersigma.com:9800` (the `:9800` tells Coolify the
   container port; Traefik itself serves port 80). Leave "Connect to Predefined Network" off.
4. **Environment Variables** (Developer view or one by one): `RUSTY1V1_ACCESS_TEAM` and `RUSTY1V1_ACCESS_AUD` from
   section 3. Do not set `RUSTY1V1_DEV_ACCOUNTS` here.
5. **Deploy.** The first build compiles the server (~5–10 min on tsss-server); later ones reuse Docker's cache.
   **After an update**: `git push` (from your PC) or `git pull` here as section 1, then **Redeploy** in Coolify (or turn
   on Auto Deploy / the webhook as for your other apps). A redeploy stops the old container with SIGTERM: matches in
   progress end, and players reconnect from the menu.

**Way B, paste the compose file (no GitHub access for Coolify):** build the image on tsss-server, then give Coolify a
compose file that uses it instead of building:

```sh
cd ~/rusty1v1LOL
docker build -t rusty1v1:latest -f deploy/Dockerfile .
```

Coolify → your project → **+ New** → **Docker Compose Empty** → paste `deploy/docker-compose.yml` with its `build:`
block (3 lines) replaced by `image: rusty1v1:latest` → steps 3–5 above. After an update: `git pull`, the
`docker build` above, then **Redeploy**.

## 3. Cloudflare Access (who may play), first

**Do this before the hostname exists** (section 4): a public hostname without an Access application in front of it is
open to anyone who guesses it.

**Zero Trust → Access → Applications → Add an application → Self-hosted:**

* Application name `rusty1v1LOL`; session duration e.g. 24 hours (how often friends log in again).
* Public hostname: subdomain `1v1`, domain `thesupersupersigma.com`, **path empty** (the whole host: the page, the
  assets, `/ws` and `/api`).
* Identity: **One-time PIN** (Zero Trust → Settings → Authentication → Login methods → add "One-time PIN" if it is
  not there): friends type their email address and get a code, no account needed.
* Policy: name `friends`, action **Allow**, include **Emails** → your friends' addresses (and yours).
* Save. Open the application again → **Overview** (or Basic information): copy the **Application Audience (AUD) Tag**
  → Coolify's `RUSTY1V1_ACCESS_AUD`. Your team domain is under **Settings → Custom Pages** (or the address bar of
  the login page): `<yourteam>.cloudflareaccess.com` → `RUSTY1V1_ACCESS_TEAM`. Redeploy after setting them.

The server checks Access's signed token (`Cf-Access-Jwt-Assertion`) on every API call and on the game's WebSocket
(`docs/port/backend.md` §3): an account is one Access email; the email is only the login key and is never shown to
other players. WebSockets pass through Access on the same hostname (the browser sends Access's `CF_Authorization`
cookie with the `wss://…/ws` upgrade too).

## 4. Cloudflare Tunnel: the hostname, the same way as your other subdomains

Your tunnel is remote-managed and runs in Coolify's `cloudflared-main` container on the `coolify` network, so it
reaches Traefik directly. **Check how an existing subdomain is set up**: Zero Trust → **Networks → Tunnels** → the
tunnel → **Edit → Public Hostname**: look at `whoknows.thesupersupersigma.com` (or `git.`): its **Service** (most
likely type `HTTP`, URL `coolify-proxy:80`). Then **Add a public hostname**:

* Subdomain `1v1`, domain `thesupersupersigma.com`, path empty.
* **Service: exactly the same as the existing one** (e.g. `HTTP` → `coolify-proxy:80`); Traefik picks the app by the
  host name, so all your subdomains share it. Nothing under "Additional application settings" (WebSockets pass).

Save; Cloudflare adds the DNS record itself. The Task 13 route (`10.0.2.1:9800` and a ufw rule) is not needed: the
container never listens on the host.

## 5. Checking it

```sh
cd ~/rusty1v1LOL
docker ps --filter name=rusty1v1 --format '{{.Names}}  {{.Status}}'    # "Up … (healthy)"
C=$(docker ps --filter name=rusty1v1 --format '{{.Names}}' | head -1)
docker exec "$C" curl -fsS http://127.0.0.1:9800/healthz            # ok
docker logs --tail 20 "$C"                                          # listening, then page loads (event=http), connect, room_opened…
curl -sI https://1v1.thesupersupersigma.com/ | head -5
```

The last one, from anywhere, must be a **`302` to `….cloudflareaccess.com`** (never `200`): Access stands in front of
the game. Coolify shows the same logs under the app → **Logs**. In the game, **F3** shows the connection: `ping`,
snapshots per second, corrections.

If the page loads but "Matchmaking..." never comes: the logs show no `connect` line → the WebSocket did not reach the
container; `handshake_failed` → something in between is not passing the upgrade; `401`/`not signed in` lines → the
Access team or AUD is wrong (the log says which check failed).

**Backups** of the backend: `/storage/rusty1v1/rusty1v1.sqlite` is the whole database. Copy it while no match is
ending (or stop the app in Coolify first): `cd /storage/rusty1v1 && cp rusty1v1.sqlite rusty1v1-$(date +%F).sqlite`.

## 6. How friends join

1. Open `https://1v1.thesupersupersigma.com`.
2. Log in through Cloudflare Access: the email address you allowed, then the code Cloudflare emails them.
3. Wait for the download (the first visit downloads ~55 MB; the page goes into the game by itself); the first time, choose a display name
   (unique). Press Play.

A desktop browser with WebGL2, keyboard and mouse. Two windows of one browser work, two tabs do not.

## 7. Native clients

Through the tunnel, Access stops a native client (a program cannot do the email login; it would need an Access
service token, not implemented): **web only through the tunnel**. Native players use the LAN or the tailnet: run a
second, LAN-only server with `RUSTY1V1_DEV_ACCOUNTS=1` (appendix) and `--server 10.0.0.140:9800`.

## 8. Testing the image locally (what Task 14 did; never Coolify's containers)

```sh
cd ~/rusty1v1LOL/deploy
docker compose -p rusty1v1-test -f docker-compose.yml -f compose.test.yml up -d --build
curl -s http://127.0.0.1:19800/healthz
cd ~/rusty1v1LOL && node tools/web-smoke.mjs --docker rusty1v1-test:latest --lobby http://127.0.0.1:19800
cd ~/rusty1v1LOL/deploy && docker compose -p rusty1v1-test -f docker-compose.yml -f compose.test.yml down -v --rmi local
```

`deploy/compose.test.yml` gives the test its own project, network and volume and publishes the port on
`127.0.0.1:19800` only (with guest accounts on, as on a LAN). The smoke runs boot, offline, online, the two-page flow
(Play again) and `party` (two guests become friends, form a party, the leader's Play takes both into one FFA_Normal room)
against it; Task 14's run: all 7 ok.

## Appendix: without Coolify (the Task 13 systemd route, an alternative)

Never applied on tsss-server; kept for a machine without Coolify, or a LAN-only second server.

```sh
cd ~/rusty1v1LOL
tools/build-web.sh && cargo build --release -p rusty1v1-server
mkdir -p ~/.config/systemd/user ~/.config/rusty1v1
cp tools/systemd/rusty1v1.service ~/.config/systemd/user/
echo 'RUSTY1V1_BIND=0.0.0.0:9800' > ~/.config/rusty1v1/server.env     # LAN + tailnet; 127.0.0.1:9800 = this machine only
systemctl --user daemon-reload && systemctl --user enable --now rusty1v1
sudo loginctl enable-linger "$USER"                                   # keep it running when logged out
```

The same `RUSTY1V1_*` variables go in `~/.config/rusty1v1/server.env` (e.g. `RUSTY1V1_DB=…`, `RUSTY1V1_DEV_ACCOUNTS=1`
for LAN guests). LAN: `http://10.0.0.140:9800/`, tailnet: `http://100.101.174.125:9800/`. Through Coolify's cloudflared
instead of Traefik, the tunnel's service would be `HTTP` → `10.0.2.1:9800` (the `coolify` network's gateway), with
`RUSTY1V1_BIND=10.0.2.1:9800` and one ufw rule for the `coolify` subnet:
`sudo ufw allow from 10.0.2.0/24 to 10.0.2.1 port 9800 proto tcp comment 'rusty1v1 via cloudflared'`.
`tools/serve-web.sh` (port 8787, development) still serves `dist/web` alone; give its pages a server with
`?server=10.0.0.140:9800`.

Never forward port 9800 (or 8787) on the router: the tunnel is the only way in from outside.
