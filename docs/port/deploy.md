# Putting the game online (Task 13, Coolify since Task 14, public since Task 15)

One link for everyone: `https://1v1.thesupersupersigma.com`. **Since play test 5 the site is public, without
Cloudflare Access** (Super's decision of 2026-12-09, brainstorm 1.20 and 1.26 updates: he accepts that the web build
serves the original game's assets publicly). Players get device guest accounts with a recovery code
(`docs/port/backend.md` §3) and the server protects itself with rate limits and caps (§3a there). Access stays
possible as an option for a gated deployment (section 3). The server runs as a **Coolify Docker Compose app**, like
your other services; the systemd unit of Task 13 is kept as an alternative (appendix). To run a server of your own
elsewhere, with UDP for native clients: `docs/port/selfhost.md`.

```
player's browser ─https/wss─▶ Cloudflare ─tunnel─▶ cloudflared ─http─▶ coolify-proxy (Traefik) ─http/ws─▶ rusty1v1 container :9800
   (cloudflared-main and coolify-proxy are containers on Docker's `coolify` network)                                    ├─ /          the web build (/srv/live/web, read-only)
                                                                                                                       ├─ /ws        the game (WebSocket)
                                                                                                                       ├─ /api/v1/…  our backend (docs/port/backend.md)
                                                                                                                       └─ /healthz   200 "ok" (the container's health check)
```

* **One port for everything:** the page, its wasm and assets, the game's WebSocket on `/ws`, the backend's API and
  the health check, all on the container's port 9800. Files are sent with their types, revalidated with `ETag`s and
  as the `.br` (brotli, preferred) or `.gz` copies `tools/build-web.sh` makes (Task 18: the `.br` copies need Node on
  the build machine, the lossless PNG pass `oxipng` in `target/tools/bin`; `docs/port/client.md`, "Performance and
  first load"). Cloudflare asks the origin for brotli and passes a `br` answer on **(inferred** from Cloudflare's
  documentation; check once with `curl -sI -H 'Accept-Encoding: br' https://<host>/rusty1v1_bg.wasm`, which should
  show `content-encoding: br`).
* **The page finds its server by itself**: opened as `https://host`, it plays on `wss://host/ws`.
* **Cloudflare terminates TLS**; Traefik and the container speak plain HTTP, and nothing is reachable from outside
  except through the tunnel. The server takes the player's address for its rate limits from Cloudflare's
  `CF-Connecting-IP`, and believes it only from Traefik (`RUSTY1V1_TRUST_PROXY=private`).
* **No UDP here**: the tunnel carries HTTP/WebSocket only and tsss-server has no inbound ports, so this server is
  WebSocket-only; native clients play on it over `wss://` by default (section 7).

**What goes where.** The image (`deploy/Dockerfile`) holds the server binary only; nothing from the original game. Since
v0.19.0 the game data (`data/original`, numbers only) is not in git either: it is made from your copy of the game by
`tools/gen-data.sh` (`docs/port/datapack.md`) and mounted like the web build. Everything comes from tsss-server's disk
through `deploy/docker-compose.yml`:

| Host path | In the container | What | Mode |
|---|---|---|---|
| `/storage/rusty1v1` | `/srv/live` | what players get, put there only by `tools/publish-web.sh`: `web/` (the web build: page, wasm, assets), `web.prev/` (the version before, for a rollback) and `profanity.txt` (the original's name filter word list, `docs/port/backend.md` §4) | read-only |
| `/storage/rusty1v1` | `/data` | the backend's database, `rusty1v1.sqlite` | read-write |
| `/storage/rusty1v1/data` | `/app/data` | the game data: a copy of the checkout's `data/original`, put there by hand (section 15); the server stops at start without it | read-only |

**Since Task 16 nothing in the checkout is mounted** (until v0.15.0 the container read `dist/web` and the word list from
`~/rusty1v1LOL`, so any `tools/build-web.sh` there changed the public site at once; Task 15 did that by accident for
about 20 minutes). A build now changes nothing live until you publish it (section 1a). The same folder is mounted twice
on purpose: read-only for the site, so the server can never change it, and read-write for the database. `web/` itself is
not mounted, because the publish swaps it in with a rename and a mount of the folder would keep the old one.

Every map's collision data is in `data/original` (brainstorm 1.25: all under ~5 MB), so nothing else from `ignored/`
is needed at runtime. The settings, as environment variables (flags of `rusty1v1-server --help` win over them):

| Variable | Compose file's value | Meaning |
|---|---|---|
| `RUSTY1V1_BIND` | `0.0.0.0:9800` | inside the container; no host port is published |
| `RUSTY1V1_WEB_ROOT` | `/srv/live/web` | the web build |
| `RUSTY1V1_DATA` | (the image's: `/app/data`, the mount) | the game data folder |
| `RUSTY1V1_DB` | `/data/rusty1v1.sqlite` | the backend's database (unset: no backend) |
| `RUSTY1V1_PROFANITY` | `/srv/live/profanity.txt` | the name filter's word list (unset or missing file: no filter) |
| `RUSTY1V1_ACCESS_TEAM` | (unset; only gated) | your Zero Trust team domain, e.g. `yourteam.cloudflareaccess.com` (section 3) |
| `RUSTY1V1_ACCESS_AUD` | (unset; only gated) | the Access application's **Application Audience (AUD) Tag** (section 3) |
| `RUSTY1V1_TRUST_PROXY` | `private` | believe `CF-Connecting-IP` from Traefik (the Docker network), for the per-address limits (`backend.md` §3a) |
| `RUSTY1V1_GUESTS` | (unset) | guest accounts are the default without Access; `1` keeps them on even with Access |
| `RUSTY1V1_MAX_CONNECTIONS` | (unset: 256) | game connections at once |

Every block below starts with `cd`, so it can be pasted as it is.

## 1. On tsss-server: the folder (once)

```sh
cd ~/rusty1v1LOL
# The live folder, owned by uid 1000 (you, and the container's user). A plain folder: no ZFS compression wanted on work
# folders, and the database is small anyway.
sudo mkdir -p /storage/rusty1v1 && sudo chown 1000:1000 /storage/rusty1v1
```

Then build and publish once (section 1a) before the first deploy: the container expects `/storage/rusty1v1/web`.
If the storage folder moves, change the host paths in `deploy/docker-compose.yml` and `tools/publish-web.sh --to`.

## 1a. Updating the live site (every release)

Three steps: build (changes nothing live), publish (the page changes), and only if the server changed, redeploy.

1. **tsss-server shell**, the version to deploy, its web build and the site around it (~20 min; players see nothing
   yet). Since v0.21.0 the live folder is the **site**: the landing page (`site/`) at `/`, the game at `/play/app/`
   (`tools/build-site.sh` puts them together; the server redirects `/play` and old `/?connect=…` links there):
   ```sh
   cd ~/rusty1v1LOL
   git pull
   tools/build-web.sh --out target/web
   tools/build-site.sh --game target/web --out target/site
   ```
2. **tsss-server shell**, publish it (seconds): the script refuses a build that is incomplete or still running, copies
   it beside the live one and swaps it in with a rename, keeping the old one as `web.prev`. Players get the new page
   on their next reload.
   ```sh
   cd ~/rusty1v1LOL
   tools/publish-web.sh --from target/site
   ```
3. **Coolify** → the rusty1v1 app → **Redeploy**, only when the release changed the server (anything under `crates/`
   except the client, or `data/original`; every release note says so). Matches in progress end. If `data/original`
   changed, copy it to `/storage/rusty1v1/data` first (section 15, step 2).

The web build bundles the `data/original` of the checkout it was built in (`tools/build-web.sh` copies it next to the
page), so build it on tsss-server, where the data is; the page and the server must use the same data.

Something wrong with the new page? Put the previous one back (and the same command again undoes the rollback):
```sh
cd ~/rusty1v1LOL
tools/publish-web.sh --rollback
```
A web build and the server must speak the same protocol: when you roll the page back across a protocol change, roll
the server back too (Coolify → the app → **Deployments** → the previous one → **Redeploy**).

## 2. Coolify: the app

Your other compose apps are built by Coolify from git, and all your apps use **`http://`** domains:
their Traefik routers listen only on the `http` entrypoint, because Cloudflare does TLS (check: `docker inspect
<container> | grep 'routers.*entryPoints'` shows `=http`, or the app's **Domains** field in Coolify starts with
`http://`). Do the same here.

**Way A, from the private GitHub repo (recommended, like your other apps):**

1. Coolify → **Projects** → your project (e.g. `thesupersupersigma`, or a new `rusty1v1LOL`) → **+ New** → **Private
   Repository (with GitHub App)** (or **Deploy Key**, whichever your other apps use) → `thesupersupersigma/rusty1v1LOL`,
   branch `master`.
2. **Build Pack: Docker Compose.** **Base Directory: `/deploy`**, **Docker Compose Location: `/docker-compose.yml`**
   (so the compose file's folder and the project folder are the same and its `context: ..` is the repo's root
   whichever Coolify uses). Continue.
3. On the service `rusty1v1`, **Domains**: `http://1v1.thesupersupersigma.com:9800` (the `:9800` tells Coolify the
   container port; Traefik itself serves port 80). Leave "Connect to Predefined Network" off.
4. **Environment Variables**: none needed (the compose file sets them). Only for a gated deployment:
   `RUSTY1V1_ACCESS_TEAM` and `RUSTY1V1_ACCESS_AUD` from section 3. `RUSTY1V1_DEV_ACCOUNTS` is no longer read
   (guests are the default).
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

## 3. Optional: Cloudflare Access (a gated deployment)

Not used since Task 15 (the site is public). To limit who may play again, put an Access application in front of the
hostname and set both variables below; the server then signs players in with Access's token instead of guest
accounts (guests too only with `RUSTY1V1_GUESTS=1`). Native clients cannot pass Access (a program cannot do the email
login), so a gated server is web-only.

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
tunnel → **Edit → Public Hostname**: look at one of your other subdomains: its **Service** (most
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
curl -sI https://1v1.thesupersupersigma.com/play/app/ | head -1
curl -sI 'https://1v1.thesupersupersigma.com/?connect=x' | grep -i -E '^HTTP|^location'
```

The curls, from anywhere: **`200`** for the landing page and for the game, and a **`302`** to `/play/app/?connect=x`
for an old game link (with Access, every one a `302` to `….cloudflareaccess.com`). The
rate limits, from your PC: 100 requests, 20 at a time, are faster than the 10 a second one address may keep up after
a burst of 60, so about 60 answer `401` (not signed in) and the rest `429` (all `401`: the limits are not running). The server's
`event=rate_limited` log lines then name **your** address; Traefik's (`10.0.…`) there means `RUSTY1V1_TRUST_PROXY` is
not `private`, and every player would share one limit:

```sh
seq 100 | xargs -P 20 -I{} curl -s -o /dev/null -w '%{http_code}\n' https://1v1.thesupersupersigma.com/api/v1/me | sort | uniq -c
```
 Coolify shows the same logs under the app → **Logs**. In the game, **F3** shows the connection: `ping`,
snapshots per second, corrections.

If the page loads but "Matchmaking..." never comes: the logs show no `connect` line → the WebSocket did not reach the
container; `handshake_failed` → something in between is not passing the upgrade; `401`/`not signed in` lines → the
token is unknown (a database that was replaced) or, gated, the Access team or AUD is wrong (the log says which check
failed). `rate_limited` lines with Traefik's address (`10.0.…`) instead of players' → `RUSTY1V1_TRUST_PROXY` is not
`private`.

**Backups** of the backend: `/storage/rusty1v1/rusty1v1.sqlite` is the whole database. Copy it while no match is
ending (or stop the app in Coolify first): `cd /storage/rusty1v1 && cp rusty1v1.sqlite rusty1v1-$(date +%F).sqlite`.

## 6. How friends join

1. Open `https://1v1.thesupersupersigma.com` and press **Play in your browser** (or go straight to `/play/app/`).
2. Wait while it says the game files are downloading (the first visit downloads ~55 MB); it goes straight into the
   game. The first time, choose a display name (unique, up to 21 characters). Press Play.
3. To keep the account on another device or browser: Profile → the **recovery code** in the ID row (write it down);
   on the other device, Profile → type it in the code field → **Sign in**.

A desktop browser with WebGPU or WebGL2 (the page picks, `client.md` "WebGPU and WebGL2"), keyboard and mouse. Two windows of one browser work, two tabs do not.

## 7. Native clients

The native client (Linux, Windows, macOS packages) plays on **this server by default**, over
`wss://1v1.thesupersupersigma.com/ws` like the web build (through the tunnel: WebSocket only, never UDP), with its
own guest account (a recovery code from the web build signs it in to the same account). Another server: the lobby's
**Join server** button, the server field in the settings or `--server <address>`; `udp://host:9800` for a
self-hosted server with QUIC ([selfhost.md](selfhost.md)).

## 8. Testing the image locally (what Task 14 did; never Coolify's containers)

```sh
cd ~/rusty1v1LOL
mkdir -p target/live && tools/publish-web.sh --from <a web build, e.g. a worktree's dist/web> --to target/live
cd ~/rusty1v1LOL/deploy
docker compose -p rusty1v1-test -f docker-compose.yml -f compose.test.yml up -d --build
curl -s http://127.0.0.1:19800/healthz
cd ~/rusty1v1LOL && node tools/web-smoke.mjs --docker rusty1v1-test:latest --lobby http://127.0.0.1:19800
cd ~/rusty1v1LOL/deploy && docker compose -p rusty1v1-test -f docker-compose.yml -f compose.test.yml down -v --rmi local
```

`deploy/compose.test.yml` gives the test its own project, network and volume, mounts `target/live` instead of
`/storage/rusty1v1` (published there with `--to`) and publishes the port on `127.0.0.1:19800` only (guest accounts are the default). The smoke runs boot, offline, online, the two-page flow
(Play again) and `party` (two guests become friends, form a party, the leader's Play takes both into one FFA_Normal room)
against it; Task 14's run: all 7 ok.

## 9. Redeploying for v0.15.0 (Task 15)

What changes on the live site: no "Click to play" (the page goes straight in), device guest accounts with a recovery
code, rate limits, 21-character names, rating and matchmaking by rating, the play-test-5 fixes. No new ports (no UDP:
the tunnel cannot carry it), one new environment variable that the compose file already sets
(`RUSTY1V1_TRUST_PROXY=private`), and new database tables that the server adds itself at start (migrations; back the
file up first). Task 14's guest tokens keep working.

1. **tsss-server shell**, push the release so Coolify can build it:
   ```sh
   cd ~/rusty1v1LOL
   git push --follow-tags
   ```
2. **tsss-server shell**, the new web build (the container reads it live; ~20 min):
   ```sh
   cd ~/rusty1v1LOL
   tools/build-web.sh
   ```
3. **tsss-server shell**, a backup of the database before the new migrations:
   ```sh
   cd /storage/rusty1v1
   cp rusty1v1.sqlite rusty1v1-before-v0.15.0.sqlite
   ```
4. **Coolify** → the rusty1v1 app → **Environment Variables**: delete `RUSTY1V1_ACCESS_TEAM`, `RUSTY1V1_ACCESS_AUD`
   and `RUSTY1V1_DEV_ACCOUNTS` if they are there (with Access variables set but no Access in front, nobody could sign
   in). Nothing to add.
5. **Coolify** → **Redeploy** (matches in progress end; players come back from the menu).
6. Check it (section 5): `healthy`, `curl -sI https://1v1.thesupersupersigma.com/` → `200`, the rate-limit check → some `429`, and in the logs `listening … guests=true trust_proxy=…` and players' real addresses in
   `event=http` / `event=connect` lines.

## 10. Redeploying for v0.16.0 (Task 16): the one-time switch to `/storage/rusty1v1/web`

What changes for players: champions and their abilities (Q/T in a match), the champion screens, a "New recovery code"
button on the Profile screen, party members standing in the lobby. Protocol 9: the new page and the new server must go
live together (the steps below do that). The server adds a `ratings` table itself at start (back the file up first,
step 3). No new variables to set.

v0.16.0's compose file serves the site from `/storage/rusty1v1/web` instead of the checkout's `dist/web` (section 1a
explains why). The running v0.15.0 container still reads `dist/web` until the redeploy, so this once the new build goes
to a scratch folder (`--out`), not `dist/web`: the old site and its server stay untouched and in step until the
redeploy switches both at the same moment.

1. **tsss-server shell**, push the release so Coolify can build it (Auto Deploy, if it is on, would redeploy now:
   then do steps 2–4 quickly, before its server build ends, or turn Auto Deploy off for this one):
   ```sh
   cd ~/rusty1v1LOL
   git push --follow-tags
   ```
2. **tsss-server shell**, the v0.16.0 web build into a scratch folder (~20 min; nothing live changes):
   ```sh
   cd ~/rusty1v1LOL
   tools/build-web.sh --out target/web-v0.16.0
   ```
3. **tsss-server shell**, publish it to the new live folder (the old container doesn't read it yet) and back up the
   database:
   ```sh
   cd ~/rusty1v1LOL
   tools/publish-web.sh --from target/web-v0.16.0
   ls /storage/rusty1v1/web/index.html /storage/rusty1v1/profanity.txt
   cp /storage/rusty1v1/rusty1v1.sqlite /storage/rusty1v1/rusty1v1-before-v0.16.0.sqlite
   ```
4. **Coolify** → the rusty1v1 app → **Redeploy** (it picks up the new compose file from git: the new mounts and
   variables need nothing typed in Coolify). Matches in progress end.
5. Check it (section 5): `healthy`, `curl -sI https://1v1.thesupersupersigma.com/` → `200`, and in the logs
   `listening … web_root=/srv/live/web`. From now on `dist/web` is just a build folder: updates follow section 1a.
   `target/web-v0.16.0` can go once you are happy (`rm -rf ~/rusty1v1LOL/target/web-v0.16.0`).

## 11. Moderation: the admin command (Task 17)

`rusty1v1-server admin` changes the live database from the host, while the app runs. It is a command inside the
container, not an endpoint: nothing on the network can reach it (`crates/backend/src/admin.rs`). It uses the
container's own settings (`RUSTY1V1_DB`, `RUSTY1V1_PROFANITY`), so no paths are needed:

```sh
cd ~/rusty1v1LOL
C=$(docker ps --filter name=rusty1v1 --format '{{.Names}}' | head -1); echo "$C"   # the app's container
docker exec "$C" /app/rusty1v1-server admin list-accounts                # id, name, guest/access, created (no tokens, no emails)
docker exec "$C" /app/rusty1v1-server admin delete-account Alpha         # an account and all of its rows
docker exec "$C" /app/rusty1v1-server admin rename Alpha Bravo           # a display name (filtered, unique)
docker exec "$C" /app/rusty1v1-server admin reset-recovery Alpha         # a new recovery code, printed once
```

`<who>` is a display name in any case, or `#<id>` from the list (guests who never chose a name have none).

**Safe while the server runs.** Each command is one SQLite transaction taken with `BEGIN IMMEDIATE`: SQLite's file
lock means the command and the server never write at once, and each waits up to 5 s for the other (the server's
connection has the same wait since v0.17.0, so a match ending during a command is written a moment later, not lost).
The command refuses, changing nothing, when the file is missing (it never makes one), opens read-only, is not the
game's database, has not been brought up to date by this version's server (start the app once after an update), or
stays locked past the wait ("the database is busy ... try again"). The database keeps SQLite's default rollback
journal (no WAL), so a backup is still a copy of the one file (§5). Take one before a deletion you might regret:

```sh
cp /storage/rusty1v1/rusty1v1.sqlite /storage/rusty1v1/rusty1v1-$(date +%F-%H%M).sqlite
```

What each does: **delete-account** removes the account; its friends, requests, presence, party membership, invites,
quests, progression, wallet and rating go with it (foreign keys), a party it led gets its next member as leader (or
closes), and its device token stops working (a game already running keeps playing until it ends). **rename** goes
through the same cleaning and word list as the Profile screen and refuses a name in use. **reset-recovery** works for
guest accounts only; the old code, and every device signed in with it, stops working at once, as with the Profile
screen's "New recovery code" (`docs/port/backend.md` §3).

## 12. News banners: `news.json` (Task 17)

The lobby's news banners come from a file next to the database: **`/storage/rusty1v1/news.json`** on the host
(`/data/news.json` in the container; with another `RUSTY1V1_DB`, `news.json` in that file's folder). No setting and no
restart: the server reads it again whenever it changes (players see it the next time their lobby opens). No file = no
news. Format (`docs/port/backend.md` §12.1):

```json
{
  "show_banner": true,
  "banners": [
    { "id": "news.1v1.pcVersion", "message": "The PC version is back!" },
    { "id": "news.1v1.halloween.2021", "message": "Spooky modes" },
    { "id": "welcome", "title": "Welcome to the revival!", "message": "Climb the leaderboards", "screen": "Leaderboards" }
  ]
}
```

* `show_banner`: `false` hides all of them.
* `id`: one of the original's banners draws its picture: `news.1v1.arena`, `news.1v1.comp`, `news.1v1.other_comp`,
  `news.1v1.justfall`, `news.1v1.justbuild`, `news.1v1.halloween.2021` (a click opens the modes), `news.1v1.pcVersion`,
  `news.1v1.christmas.2021`. Any other id (1-64 characters) is a plain text banner showing `title`.
* `message` (up to 120 characters): the line under the banner. `title` (up to 60): a text banner's text.
* `screen` (optional): what a click opens: `ChooseMode`, `Leaderboards`, `ProgressionEvent`, `BattlePass`, `Quests`, `Profile`,
  `Locker`, `Settings`, `Party`, `Friends`, `TrophyRoad`, `ChampionSelection`, `Lobby`.
* At most 6 banners are shown (the first 6). The file may be up to 64 KiB.

A mistake (bad JSON, an unknown field, a text too long, an unknown screen) turns the news off until it is fixed and
logs why (`level=warn event=news ...` in the app's log in Coolify); the game keeps running. A good file logs
`level=info event=news banners=<n>`. Edit it as uid 1000 (`nano /storage/rusty1v1/news.json`); check it with
`python3 -m json.tool /storage/rusty1v1/news.json` before saving if unsure.

## 13. Redeploying for v0.17.0 (Task 17)

What changes for players: the battle pass (LOL Pass), daily spins, coins and tokens in the lobby, news banners,
leaderboards, a weekly event; champions level up with earned shards and coins and wear only their own skins; the
abilities' sounds and effects. Still protocol 9, so the page and the server may go live in either order (the new page
on the old server hides the new screens; the new endpoints answer 404 until the redeploy). At its first start the
server adds its tables (`wallet`, battle pass, spins, events, leaderboard) and moves any account that wore another
champion's skin to that champion (`backend.md` §5): back the database up first (step 1). No new variables; the compose
file is unchanged. The order is the safe one: everything live changes only in steps 4 and 6.

1. **tsss-server shell**, back up the database (seconds):
   ```sh
   cd /storage/rusty1v1 && cp rusty1v1.sqlite rusty1v1-before-v0.17.0.sqlite && ls -l rusty1v1*.sqlite
   ```
2. **tsss-server shell**, the new UI art and texts into `ignored/assets/ui/` (v0.17.0's screens need 26 more
   sprites; a minute; the abilities' sounds and effects are already in `ignored/assets/abilities/`, made by
   `tools/scripts/ability_assets.py` during the task):
   ```sh
   cd ~/rusty1v1LOL
   target/venv/bin/python -I tools/scripts/ui_assets.py
   ls ignored/assets/abilities/manifest.ron && ls ignored/assets/ui/sprites | wc -l    # 444
   ```
3. **tsss-server shell**, the web build into a scratch folder (~20 min; nothing live changes):
   ```sh
   cd ~/rusty1v1LOL
   tools/build-web.sh --out target/web-v0.17.0
   ```
4. **tsss-server shell**, publish it (players get the new page on their next reload):
   ```sh
   cd ~/rusty1v1LOL
   tools/publish-web.sh --from target/web-v0.17.0
   ```
5. **tsss-server shell**, push the release (with Auto Deploy on, Coolify starts redeploying now):
   ```sh
   cd ~/rusty1v1LOL
   git push --follow-tags
   ```
6. **Coolify** → the rusty1v1 app → **Redeploy** (skip if Auto Deploy already did). Matches in progress end.
7. Check it (section 5), then the admin command and the first moderation (section 11):
   ```sh
   cd ~/rusty1v1LOL
   C=$(docker ps --filter name=rusty1v1 --format '{{.Names}}' | head -1); echo "$C"
   docker logs "$C" 2>&1 | grep -m1 listening
   docker exec "$C" /app/rusty1v1-server admin list-accounts
   docker exec "$C" /app/rusty1v1-server admin delete-account Alpha
   ```
8. Optional: news banners (section 12): `nano /storage/rusty1v1/news.json`.

Something wrong? The page: `tools/publish-web.sh --rollback` (section 1a). The server: Coolify → Deployments → the
v0.16.0 one → Redeploy; its database still opens (the new tables are ignored), or copy
`rusty1v1-before-v0.17.0.sqlite` back with the app stopped.

## 14. Redeploying for v0.18.0 (Task 18)

What changes for players: players block each other (as the original); end-of-match coins and shards come in loot
boxes (three slots, five hours to unlock, one at a time, as the original); the daily spin plays its roulette; the LOL
Pass XP shows on the result screens; the abilities' particle effects as the original's; no white boxes on any screen;
the original's sounds and music; gamepads; Battle Royale rooms about 3.6x cheaper on the server; a smaller first load
(brotli, recompressed PNGs). Still protocol 9, so the page and the server may go live in either order (until both are
new, bumping into another player may be corrected for a moment: only the new server blocks). At its first start the
server adds the `boxes` table (`backend.md` §10.1); nothing existing changes. No new variables; the compose file is
unchanged. Everything live changes only in steps 5 and 7.

1. **tsss-server shell**, back up the database (seconds):
   ```sh
   cd /storage/rusty1v1 && cp rusty1v1.sqlite rusty1v1-before-v0.18.0.sqlite && ls -l rusty1v1*.sqlite
   ```
2. **tsss-server shell**, the new art into `ignored/` (a few minutes; nothing live changes): the new screens' sprites
   (475 sprites after it, was 444), the abilities' effects data version 2 (Task 18's particle systems; without it the
   game draws the old stand-ins), and the roulette's tree that `datagen --check` needs. The sounds and music
   (`ignored/assets/audio18/`, 9.1 MB) were already written during the task; the check below lists them.
   ```sh
   cd ~/rusty1v1LOL
   target/venv/bin/python -I tools/scripts/ui_assets.py
   target/venv/bin/python -I tools/scripts/ability_assets.py
   target/venv/bin/python -I tools/scripts/ui_tree.py ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets/Prefabs/GachaSkins/Canvas_Roullete.prefab
   ls ignored/assets/ui/sprites | wc -l && ls ignored/assets/audio18 && cargo run -q -p datagen -- --check
   ```
3. **tsss-server shell**, once: the lossless PNG pass the web build uses (already installed in `target/tools/bin`
   during Task 18; this does nothing if it is there). Node is needed too for the `.br` copies (`node --version`).
   ```sh
   cd ~/rusty1v1LOL
   ls target/tools/bin/oxipng || cargo install oxipng --locked --root target/tools
   ```
4. **tsss-server shell**, the web build into a scratch folder (~35 min, 15 more than before for the PNGs and brotli;
   nothing live changes):
   ```sh
   cd ~/rusty1v1LOL
   tools/build-web.sh --out target/web-v0.18.0
   ```
5. **tsss-server shell**, publish it (players get the new page on their next reload):
   ```sh
   cd ~/rusty1v1LOL
   tools/publish-web.sh --from target/web-v0.18.0
   ```
6. **tsss-server shell**, push the release (with Auto Deploy on, Coolify starts redeploying now; the `v0.18.0` tag also
   builds every native package on GitHub for the play test):
   ```sh
   cd ~/rusty1v1LOL
   git push --follow-tags
   ```
7. **Coolify** → the rusty1v1 app → **Redeploy** (skip if Auto Deploy already did). Matches in progress end.
8. Check it (section 5), and that brotli reaches the browser through Cloudflare (`content-encoding: br`; if it says
   `gzip` or nothing, the page still works, only bigger):
   ```sh
   cd ~/rusty1v1LOL
   curl -sI -H 'Accept-Encoding: br' https://1v1.thesupersupersigma.com/rusty1v1_bg.wasm | grep -i -E 'HTTP|content-encoding|content-length'
   C=$(docker ps --filter name=rusty1v1 --format '{{.Names}}' | head -1); docker logs "$C" 2>&1 | grep -m1 listening
   ```
9. Then the play test: `docs/port/playtest-checklist.md`.

Something wrong? The page: `tools/publish-web.sh --rollback` (section 1a). The server: Coolify → Deployments → the
v0.17.0 one → Redeploy; its database still opens (the `boxes` table is ignored; coins and shards still in unopened
boxes stay there until v0.18.0 runs again), or copy `rusty1v1-before-v0.18.0.sqlite` back with the app stopped.

## 15. Redeploying for v0.19.0 (Task 19): the game data moves out of git

What changes for players: nothing (the same game and numbers as v0.18.0). What changes for the server: the repository no
longer holds `data/original`, so the image has no game data and reads it from a read-only mount of
`/storage/rusty1v1/data` (the compose file's new line). **Copy the data there before the redeploy**, or the new
container stops at start with "no game data in /app/data". `~/rusty1v1LOL/data/original` itself stays on disk (it is
only untracked); the web build keeps bundling it. Everything live changes only in step 4.

1. **tsss-server shell**, check the checkout's data is complete and current (seconds; prints `40 file(s) up to date`):
   ```sh
   cd ~/rusty1v1LOL
   cargo run -q -p datagen -- --check
   ```
2. **tsss-server shell**, copy it beside the live files (seconds; the running v0.18.0 container does not read it):
   ```sh
   cd ~/rusty1v1LOL
   mkdir -p /storage/rusty1v1/data && rsync -a --delete data/original/ /storage/rusty1v1/data/ && ls /storage/rusty1v1/data | wc -l
   ```
   (`18`: the files and the `maps/` folder.) Run the same line again whenever `data/original` changes.
3. **tsss-server shell**, push the release (after the history rewrite; with Auto Deploy on, Coolify starts redeploying):
   ```sh
   cd ~/rusty1v1LOL
   git push --follow-tags
   ```
4. **Coolify** → the rusty1v1 app → **Redeploy** (skip if Auto Deploy already did). Matches in progress end.
5. Check it (section 5) and that the server found its data:
   ```sh
   cd ~/rusty1v1LOL
   C=$(docker ps --filter name=rusty1v1 --format '{{.Names}}' | head -1); docker logs "$C" 2>&1 | grep -m1 -E 'listening|no game data'
   ```
   No new web build is needed: the v0.18.0 page plays the same game.

Something wrong? Coolify → Deployments → the v0.18.0 one → Redeploy: that image still has its own copy of the data, and
the mount only exists in the new compose file. `/storage/rusty1v1/data` can stay; nothing else reads it.

## 16. Redeploying for v0.20.0 (Task 20): the port finished

What changes for players: shots hit the original's own colliders (a smaller, higher head; arms, legs and feet count
as body hits); the pickaxe hits on its swing; each map's own sun, sky and shadows; the original's building, skin,
ability and weapon effects; the crosshair spread, kill-feed animation, HUD effects and the Victory/Defeat transition;
each weapon's own sounds; menus with a gamepad; friendly battles in parties; the daily spin's results screen.
**Protocol 10** (was 9): a v0.19.0 page cannot play on the new server, nor the new page on the old one (each says
"protocol version"), so **publish the page and redeploy the server back to back** (steps 7 and 8). The **game data
changed** (`player.ron`, every map, `ui.ron`, `input_actions.ron`): copy it just before the redeploy, never earlier,
because a v0.19.0 server that restarts cannot read the new files. At its first start the server adds four columns to
`parties` (migration `0302_friendly`); nothing existing changes. No new variables; the compose file is unchanged.
Everything live changes only in steps 6 to 8.

1. **tsss-server shell**, back up the database (seconds):
   ```sh
   cd /storage/rusty1v1 && cp rusty1v1.sqlite rusty1v1-before-v0.20.0.sqlite && ls -l rusty1v1*.sqlite
   ```
2. **tsss-server shell**, the new art into `ignored/` (about 10 minutes; nothing live changes). `ui_assets.py` and
   `ability_assets.py` rewrite shared folders (new HUD sprites and pad glyphs, the spin's art, the particle modules);
   the other five write new folders and were already run during the task, so they are only needed on another machine
   (`render_assets.py` takes about 7 minutes, `audio20_assets.py` needs `ffprobe`):
   ```sh
   cd ~/rusty1v1LOL
   target/venv/bin/python -I tools/scripts/ui_assets.py
   target/venv/bin/python -I tools/scripts/ability_assets.py
   ls ignored/assets/render20 ignored/assets/fx_building ignored/assets/fx_skins ignored/assets/fx_weapons ignored/assets/audio20 >/dev/null && echo "new folders there"
   cargo run -q -p assetcheck && cargo run -q -p datagen -- --check
   ```
   (If a folder is missing: `target/venv/bin/python -I tools/scripts/<render_assets|building_fx_assets|skin_fx_assets|weapon_fx_assets|audio20_assets>.py`.)
3. **tsss-server shell**, the web build into a scratch folder (~35 min; nothing live changes):
   ```sh
   cd ~/rusty1v1LOL
   tools/build-web.sh --out target/web-v0.20.0
   ```
4. **tsss-server shell**, keep the live data for a rollback (seconds; nothing live changes):
   ```sh
   cd /storage/rusty1v1 && rm -rf data-v0.19.0 && cp -a data data-v0.19.0 && ls data-v0.19.0 | wc -l
   ```
5. **tsss-server shell**, push the release (the `v0.20.0` tag builds the native packages on GitHub). **Turn Coolify's
   Auto Deploy off first** if it is on, so the server is not redeployed before the page and the data are ready:
   ```sh
   cd ~/rusty1v1LOL
   git push --follow-tags
   ```
6. **tsss-server shell**, the new data beside the live files (seconds; the running v0.19.0 container read its data at
   start and keeps playing):
   ```sh
   cd ~/rusty1v1LOL
   rsync -a --delete data/original/ /storage/rusty1v1/data/ && ls /storage/rusty1v1/data | wc -l
   ```
7. **tsss-server shell**, publish the page (players get it on their next reload):
   ```sh
   cd ~/rusty1v1LOL
   tools/publish-web.sh --from target/web-v0.20.0
   ```
8. **Coolify** → the rusty1v1 app → **Redeploy** at once (then Auto Deploy back on if you use it). Matches in progress
   end; players on an old page reload.
9. Check it (section 5):
   ```sh
   cd ~/rusty1v1LOL
   C=$(docker ps --filter name=rusty1v1 --format '{{.Names}}' | head -1); docker logs "$C" 2>&1 | grep -m1 -E 'listening|no game data|error'
   ```
10. Then the Mac pass: `docs/port/playtest-checklist.md` "v0.20.0 on the MacBook".

Something wrong? All three together, since the protocol changed: the page `tools/publish-web.sh --rollback`
(section 1a); the data `rsync -a --delete /storage/rusty1v1/data-v0.19.0/ /storage/rusty1v1/data/`; the server
Coolify → Deployments → the v0.19.0 one → Redeploy. The database still opens on v0.19.0 (it ignores the new columns), or
copy `rusty1v1-before-v0.20.0.sqlite` back with the app stopped.

## 17. Redeploying v0.20.0 and v0.21.0 together (Task 21): the landing page, the game at `/play/app/`

v0.20.0 was tagged but never deployed, so this deploys both at once: everything of section 16 (**protocol 10**, new
game data, the `0302_friendly` migration) plus v0.21.0's site. What changes for players besides section 16: `/` is now
the landing page (ours, no art from the game); the game moves to **`/play/app/`**; `/play` and old shared links
(`/?connect=…`, `/?without=…`) are redirected there by the new server with their query. Guest accounts are unaffected
(the token lives in the browser's storage per origin, and the origin is unchanged). The page, the data and the server
must change back to back (steps 7 to 9); nothing live changes before step 7. No new variables; the compose file is
unchanged (`/srv/live/web` now holds the site). Between steps 8 and 9 the old server serves the new site, so for that
minute `/play` (no slash) answers 404 and the game would not match anyway (the protocol changed).

1. **tsss-server shell**, back up the database (seconds):
   ```sh
   cd /storage/rusty1v1 && cp rusty1v1.sqlite rusty1v1-before-v0.21.0.sqlite && ls -l rusty1v1*.sqlite
   ```
2. **tsss-server shell**, the new art into `ignored/` (section 16, step 2; about 10 minutes; nothing live changes):
   ```sh
   cd ~/rusty1v1LOL
   target/venv/bin/python -I tools/scripts/ui_assets.py
   target/venv/bin/python -I tools/scripts/ability_assets.py
   ls ignored/assets/render20 ignored/assets/fx_building ignored/assets/fx_skins ignored/assets/fx_weapons ignored/assets/audio20 >/dev/null && echo "new folders there"
   cargo run -q -p assetcheck && cargo run -q -p datagen -- --check
   ```
3. **tsss-server shell**, the web build into a scratch folder (~35 min; nothing live changes):
   ```sh
   cd ~/rusty1v1LOL
   tools/build-web.sh --out target/web-v0.21.0
   ```
4. **tsss-server shell**, the site around it (seconds):
   ```sh
   cd ~/rusty1v1LOL
   tools/build-site.sh --game target/web-v0.21.0 --out target/site-v0.21.0
   ```
5. **tsss-server shell**, keep the live data for a rollback (seconds):
   ```sh
   cd /storage/rusty1v1 && rm -rf data-v0.19.0 && cp -a data data-v0.19.0 && ls data-v0.19.0 | wc -l
   ```
6. **tsss-server shell**, push both releases (the tags build the native packages on GitHub). **Turn Coolify's Auto
   Deploy off first** if it is on:
   ```sh
   cd ~/rusty1v1LOL
   git push --follow-tags
   ```
7. **tsss-server shell**, the new data beside the live files (the running v0.19.0 server read its data at start):
   ```sh
   cd ~/rusty1v1LOL
   rsync -a --delete data/original/ /storage/rusty1v1/data/ && ls /storage/rusty1v1/data | wc -l
   ```
8. **tsss-server shell**, publish the site:
   ```sh
   cd ~/rusty1v1LOL
   tools/publish-web.sh --from target/site-v0.21.0
   ```
9. **Coolify** → the rusty1v1 app → **Redeploy** at once (then Auto Deploy back on). Matches in progress end; players
   on an old page reload.
10. Check it (section 5, the three curls included):
    ```sh
    cd ~/rusty1v1LOL
    C=$(docker ps --filter name=rusty1v1 --format '{{.Names}}' | head -1); docker logs "$C" 2>&1 | grep -m1 -E 'listening|no game data|error'
    curl -sI 'https://1v1.thesupersupersigma.com/?connect=x' | grep -i -E '^HTTP|^location'
    ```
11. Change the game link in the Discord to `https://1v1.thesupersupersigma.com/` (the landing page) if you like; old
    links keep working.

Something wrong? All three together, as in section 16: the page `cd ~/rusty1v1LOL && tools/publish-web.sh --rollback`
(back to the v0.19.0 game at `/`); the data `rsync -a --delete /storage/rusty1v1/data-v0.19.0/ /storage/rusty1v1/data/`;
the server Coolify → Deployments → the v0.19.0 one → Redeploy. The database still opens on v0.19.0, or copy
`rusty1v1-before-v0.21.0.sqlite` back with the app stopped.

## 18. Redeploying for v0.22.0 (Tasks 22, 23): animated hitboxes, data from any copy

What changes for players: hits land on colliders that move with the animation (a runner's legs and arms, a crouch, a
dance; server side, as the original), divers, gliders and revivers are drawn in their poses, the HUD's particles
(speed lines, the zone's sparks, the roulette's lights), Ryujin's dragon follows Jade's abilities, the railgun charges
and the Tesla Cannon forks its lightning (both on WeaponTest's floor), the web starts at Low quality as the original's
browser build. **Protocol 10, unchanged** (no snapshot or message format changed), so an open v0.21.0 page keeps
playing on the new server; it predicts hits on the old still colliders until it reloads, and the server decides every
hit. **The game data changed and the new server will not start without `hit_poses.ron`** (new, 1.9 MB): copy the data
first (step 3). The v0.21.0 server reads the new data too (checked in Task 24: it starts, `score_icon` and
`hit_poses.ron` are ignored), so the copy is safe while it runs and before a restart. No migration, no new variables,
the compose file is unchanged. The data and the art in `~/rusty1v1LOL` were made by Task 24 with `tools/gen-data.sh`
from the game alone (no Unity bake); `datagen --check` in that checkout names `player.ron` and `hit_poses.ron`
because `ignored/unity-bake-output` there holds the Unity bake (10 µm apart, `character.md` §4): leave them as they are.

1. **tsss-server shell**, back up the database (seconds):
   ```sh
   cd /storage/rusty1v1 && cp rusty1v1.sqlite rusty1v1-before-v0.22.0.sqlite && ls -l rusty1v1*.sqlite
   ```
2. **tsss-server shell**, keep the live data for a rollback (seconds):
   ```sh
   cd /storage/rusty1v1 && rm -rf data-v0.21.0 && cp -a data data-v0.21.0 && ls data-v0.21.0 | wc -l
   ```
3. **tsss-server shell**, the new data beside the live files (seconds; the running server read its data at start):
   ```sh
   cd ~/rusty1v1LOL && rsync -a --delete data/original/ /storage/rusty1v1/data/ && ls -l /storage/rusty1v1/data/hit_poses.ron
   ```
4. **tsss-server shell**, push the release (the `v0.22.0` tag builds the native packages on GitHub). **Turn Coolify's
   Auto Deploy off first** if it is on:
   ```sh
   cd ~/rusty1v1LOL && git push --follow-tags
   ```
5. **tsss-server shell**, the web build and the site around it (~35 min; nothing live changes):
   ```sh
   cd ~/rusty1v1LOL && tools/build-web.sh --out target/web-v0.22.0 && tools/build-site.sh --game target/web-v0.22.0 --out target/site-v0.22.0
   ```
6. **When you are ready, at Coolify:** publish the site, then **Redeploy** at once (then Auto Deploy back on):
   ```sh
   cd ~/rusty1v1LOL && tools/publish-web.sh --from target/site-v0.22.0
   ```
   Coolify → the rusty1v1 app → **Redeploy**. Matches in progress end; players on an old page reload.
7. Check it (section 5):
   ```sh
   cd ~/rusty1v1LOL && C=$(docker ps --filter name=rusty1v1 --format '{{.Names}}' | head -1); docker logs "$C" 2>&1 | grep -m1 -E 'listening|no game data|error'
   ```

Something wrong? The page `cd ~/rusty1v1LOL && tools/publish-web.sh --rollback`; the data
`rsync -a --delete /storage/rusty1v1/data-v0.21.0/ /storage/rusty1v1/data/`; the server Coolify → Deployments → the
v0.21.0 one → Redeploy. The database is untouched by v0.22.0 (no migration); `rusty1v1-before-v0.22.0.sqlite` is there
if needed (copy it back with the app stopped).

## 19. Sign in with Google, Discord and GitHub: setting up the apps (Task 25)

Players can sign in with Google, Discord or GitHub and keep their guest progress (`docs/port/backend.md` §3b). Our
server is the OAuth client: each provider gets one redirect URI, and every secret lives only in Coolify's
environment. A provider is on when its two variables **and** `RUSTY1V1_PUBLIC_URL` are set; leave a provider's
variables out and its button does not show. Nothing to do here keeps the game as it was (guests and recovery codes).
The privacy page the consent screens link to, `https://1v1.thesupersupersigma.com/privacy`, is part of the site
(`site/`). Each app asks for the smallest scope: Google `openid`, Discord `identify`, GitHub none (we keep only the
provider's user id, no email or name).

**Google** (Google Cloud Console; the "Google Auth Platform" pages, called "OAuth consent screen" in older consoles):

1. <https://console.cloud.google.com/> → the project picker → **New project**, name `rusty1v1LOL` → **Create**, and
   select it.
2. ☰ → **APIs & Services** → **OAuth consent screen** (or **Google Auth Platform**) → **Get started**. App name
   `rusty1v1LOL`, user support email: players see it if they open the app's details on the consent screen, so pick an
   address you are happy to show (a Google Group you own works; not a personal one). **Audience: External.** Contact information: your email. Agree →
   **Create**.
3. **Branding**: App home page `https://1v1.thesupersupersigma.com/`, Application privacy policy link
   `https://1v1.thesupersupersigma.com/privacy`, Authorized domains `thesupersupersigma.com`. No logo (a logo makes
   Google review the app). **Save**.
4. **Data Access** → **Add or remove scopes**: tick only `openid` (no `email`, no `profile`) → **Update** → **Save**.
5. **Audience** → Publishing status → **Publish app** → confirm: **In production**. With only `openid` Google does
   not need to verify the app; in "Testing" only listed test users could sign in.
6. **Clients** (or **Credentials** → **Create credentials** → **OAuth client ID**): Application type **Web
   application**, name `rusty1v1-server`. Authorized JavaScript origins: none. **Authorized redirect URIs** → **Add
   URI**: `https://1v1.thesupersupersigma.com/api/v1/oauth/google/callback` → **Create**. Copy the **Client ID** and
   the **Client secret** (shown in the client's page later too).

**Discord** (<https://discord.com/developers/applications>):

1. **New Application**, name `rusty1v1LOL`, accept the terms → **Create**. On **General Information** you may set
   the Privacy Policy URL `https://1v1.thesupersupersigma.com/privacy`.
2. **OAuth2**: copy the **Client ID**; **Reset Secret** → copy the **Client Secret** (shown once). **Redirects** →
   **Add Redirect**: `https://1v1.thesupersupersigma.com/api/v1/oauth/discord/callback` → **Save Changes**. Leave
   **Public Client** off. Nothing else: the server asks for `identify` itself (no URL generator, no bot).

**GitHub** (your account: **Settings** → **Developer settings** → **OAuth Apps** → **New OAuth App**; not a GitHub
App):

1. Application name `rusty1v1LOL`, Homepage URL `https://1v1.thesupersupersigma.com/`, Authorization callback URL
   `https://1v1.thesupersupersigma.com/api/v1/oauth/github/callback`. Leave **Enable Device Flow** off →
   **Register application**.
2. Copy the **Client ID**; **Generate a new client secret** → copy it (shown once).

**Coolify:** the app → **Environment Variables** → add (the compose file passes exactly these through; never put them
in the repository):

```
RUSTY1V1_PUBLIC_URL=https://1v1.thesupersupersigma.com
RUSTY1V1_OAUTH_GOOGLE_CLIENT_ID=<Google client ID>
RUSTY1V1_OAUTH_GOOGLE_CLIENT_SECRET=<Google client secret>
RUSTY1V1_OAUTH_DISCORD_CLIENT_ID=<Discord client ID>
RUSTY1V1_OAUTH_DISCORD_CLIENT_SECRET=<Discord client secret>
RUSTY1V1_OAUTH_GITHUB_CLIENT_ID=<GitHub client ID>
RUSTY1V1_OAUTH_GITHUB_CLIENT_SECRET=<GitHub client secret>
```

Untick "Build Variable" for them (the build does not need them), then **Redeploy**. The `_AUTH_URL`, `_TOKEN_URL`,
`_USER_URL` and `_ISSUER` variables are for tests and self-hosting only: never set them here. On a gated deployment
(Cloudflare Access, §3) there are no guest accounts, and with them no provider sign-in.

**Checking each one:**

1. The container's start line names the providers that are on: `docker logs <container> 2>&1 | grep oauth=` →
   `oauth="google,discord,github"`. And `curl -s https://1v1.thesupersupersigma.com/api/v1/oauth` →
   `{"providers":["google","discord","github"]}`.
2. In a browser: the game → **Profile** → **Account** → **Sign in with Google**: Google's page asks once ("rusty1v1LOL
   wants to access your Google Account"), then the game comes back and says "Google linked.". Then Discord, then
   GitHub. **Profile → Account** lists "Signed in with Google, Discord, GitHub.".
3. On another device (or a private window): the same button → the same account, with its name and stats.
4. If one fails: the provider's page says `redirect_uri_mismatch` / "Invalid OAuth2 redirect_uri" → the redirect URI
   in its console is not exactly the one above. The game says "The provider did not confirm who you are" → the
   container's log has a line `event=oauth provider=<p> error=...`: `token endpoint: HTTP 401` (or `400`) is a wrong
   client secret or ID; `id_token: for another application` a Google client ID that is not the one the secret
   belongs to. Fix the variable, Redeploy.

## 20. Redeploying for v0.23.0 (Task 25): sign-in, releases, the new site

What changes for players: the new landing page and a privacy page at `/privacy/`; **Profile → Account** signs in with
Google, Discord or GitHub (once you have set up the apps, §19; until then the buttons do not show), links more,
unlinks, and deletes the account. **Protocol 10, unchanged** (only `/api/v1` grew), so an open v0.22.0 page keeps
playing; it gets the Account button when it reloads. **No game data change** (no copy needed). **The database gets
one additive migration** (`1101_logins`, a new table; nothing existing changes), so the backup in step 1 is the way
back. The compose file passes seven new variables through (§19); unset, they change nothing.

1. **tsss-server shell**, back up the database (seconds):
   ```sh
   cd /storage/rusty1v1 && cp rusty1v1.sqlite rusty1v1-before-v0.23.0.sqlite && ls -l rusty1v1*.sqlite
   ```
2. **Browser**, if you want sign-in on from the start: make the three apps and add the variables in Coolify (§19),
   without redeploying yet. You can also do this later; each provider appears after the next Redeploy.
3. **tsss-server shell**, push the release. **Turn Coolify's Auto Deploy off first** if it is on. The `v0.23.0` tag
   now publishes a GitHub release with every package (`ci.md`):
   ```sh
   cd ~/rusty1v1LOL && git push --follow-tags
   ```
4. **tsss-server shell**, the web build and the site around it (~35 min; nothing live changes):
   ```sh
   cd ~/rusty1v1LOL && tools/build-web.sh --out target/web-v0.23.0 && tools/build-site.sh --game target/web-v0.23.0 --out target/site-v0.23.0
   ```
5. **When you are ready, at Coolify:** publish the site, then **Redeploy** at once (then Auto Deploy back on):
   ```sh
   cd ~/rusty1v1LOL && tools/publish-web.sh --from target/site-v0.23.0
   ```
   Coolify → the rusty1v1 app → **Redeploy**. Matches in progress end; players on an old page reload.
6. Check it (section 5, and §19 "Checking each one" for the providers):
   ```sh
   cd ~/rusty1v1LOL && C=$(docker ps --filter name=rusty1v1 --format '{{.Names}}' | head -1); docker logs "$C" 2>&1 | grep -m2 -E 'listening|oauth=|error'
   curl -sI https://1v1.thesupersupersigma.com/privacy/ | head -1
   ```
7. **The GitHub releases** (`ci.md` "Running the release workflow by hand"): v0.23.0's appears by itself when its
   run passes (~40 min). v0.22.0 never got one; build it from its tag with the new workflow:
   ```sh
   cd ~/rusty1v1LOL && gh workflow run release.yml --ref master -f tag=v0.22.0 && sleep 5 && gh run list --workflow release.yml -L 3
   ```

Something wrong? The page `cd ~/rusty1v1LOL && tools/publish-web.sh --rollback`; the server Coolify → Deployments →
the v0.22.0 one → Redeploy. A v0.22.0 server ignores the new table, so guests and recovery codes work on it, but a
device that signed in only with a provider is logged out there (its token lives in the new table). To undo the
migration too, stop the app and copy `rusty1v1-before-v0.23.0.sqlite` back (accounts made since are lost).

## 21. Redeploying v0.24.0 and v0.25.0 together (Tasks 26, 27): WebGPU in the browser

What changes for players: **v0.25.0** gives the browser game **WebGPU where the browser has it, WebGL2 otherwise**
(`client.md` "WebGPU and WebGL2"): the page picks by itself, a WebGPU start that fails reloads once into WebGL2, and
Settings → General shows which one runs (small, under the graphics quality; also on F3). `?gpu=webgl2` /
`?gpu=webgpu` forces one, and `/?gpu=...` is sent on to the game like `/?connect=...`. **v0.24.0** (external game
modes) changes nothing players see. **Protocol 10, unchanged**: an open v0.23.0 page keeps playing. **No game data
change** (no copy to `/storage/rusty1v1/data`) and **no database migration**. The server image changes (v0.24.0's
room code, v0.25.0's `gpu` redirect), so Redeploy as usual. The web folder holds both builds (two wasm files, ~52 MB
each, ~7.9 MB each as brotli); a player downloads only one, so the first visit is the same size as before.

**The web build takes about twice as long** (two fat-LTO wasm builds): on tsss-server 24 min (WebGL2) + 26 min
(WebGPU) when quiet, 83 min end to end with the assets and compression and another project compiling alongside.

1. **tsss-server shell**, back up the database anyway (seconds; nothing migrates):
   ```sh
   cd /storage/rusty1v1 && cp rusty1v1.sqlite rusty1v1-before-v0.25.0.sqlite && ls -l rusty1v1*.sqlite
   ```
2. **tsss-server shell**, push both releases (**Coolify's Auto Deploy off first** if it is on). Each tag publishes its
   own GitHub release (`ci.md`); the web package now holds both builds:
   ```sh
   cd ~/rusty1v1LOL && git push --follow-tags
   ```
3. **tsss-server shell**, the web build and the site (~1-1.5 h; nothing live changes):
   ```sh
   cd ~/rusty1v1LOL && tools/build-web.sh --out target/web-v0.25.0 && tools/build-site.sh --game target/web-v0.25.0 --out target/site-v0.25.0
   ```
4. **When you are ready, at Coolify:** publish the site, then **Redeploy** at once (then Auto Deploy back on):
   ```sh
   cd ~/rusty1v1LOL && tools/publish-web.sh --from target/site-v0.25.0
   ```
   Coolify → the rusty1v1 app → **Redeploy**. Matches in progress end; players on an old page reload.
5. Check it: both wasm files come as brotli, the redirect works, and in a desktop Chrome or Edge Settings → General
   says **WebGPU** (Firefox or Safari without WebGPU: **WebGL2**; `?gpu=webgl2` shows WebGL2 anywhere):
   ```sh
   cd ~/rusty1v1LOL && for f in rusty1v1_bg.wasm rusty1v1_webgpu_bg.wasm; do curl -sI -H 'Accept-Encoding: br' https://1v1.thesupersupersigma.com/play/app/$f | grep -i -E '^HTTP|content-encoding'; done
   curl -sI 'https://1v1.thesupersupersigma.com/?gpu=webgl2' | grep -i -E '^HTTP|^location'
   ```

Something wrong? Only the WebGPU build misbehaving on someone's machine: tell them `?gpu=webgl2` (the rest keeps
working). The whole page: `cd ~/rusty1v1LOL && tools/publish-web.sh --rollback` (the v0.23.0 page plays on the
v0.25.0 server: same protocol); the server: Coolify → Deployments → the v0.23.0 one → Redeploy. Nothing in the
database changed, so `rusty1v1-before-v0.25.0.sqlite` is only for an accident.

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

The same `RUSTY1V1_*` variables go in `~/.config/rusty1v1/server.env` (e.g. `RUSTY1V1_DB=…`; guests are on by
default). LAN: `http://<lan-ip>:9800/`, tailnet: `http://<tailnet-ip>:9800/`. Through Coolify's cloudflared
instead of Traefik, the tunnel's service would be `HTTP` → `10.0.2.1:9800` (the `coolify` network's gateway), with
`RUSTY1V1_BIND=10.0.2.1:9800` and one ufw rule for the `coolify` subnet:
`sudo ufw allow from 10.0.2.0/24 to 10.0.2.1 port 9800 proto tcp comment 'rusty1v1 via cloudflared'`.
`tools/serve-web.sh` (port 8787, development) still serves `dist/web` alone; give its pages a server with
`?server=<lan-ip>:9800`.

Never forward port 9800 (or 8787) on the router: the tunnel is the only way in from outside.
