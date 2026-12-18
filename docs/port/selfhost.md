# Hosting your own server (Task 15)

Anyone may run a rusty1v1LOL server. It is one program, `rusty1v1-server`, and it needs no game art: only the game's
numbers (`data/`, a copy of `data/original`). Those are the original game's, so neither the repository, the release
packages nor the Docker image hold them: make them once from your own copy of 1v1.LOL (the Steam build is free) with
`rusty1v1-server --setup "<the folder with 1v1_LOL.exe>" [--data <dir>]` (it downloads its tools, pinned and
checksum-checked, and needs nothing installed; Windows, macOS and Linux on x86-64, macOS on Apple silicon), or in a
checkout with `tools/gen-data.sh` (`docs/port/datapack.md`, "Making it"). Without them the server stops at start and says so. One port number does everything:

* **TCP 9800**: the game over WebSocket (`/ws`), our backend's API (`/api/v1`, accounts and stats), the health check
  (`/healthz`) and, if you give it one, the web build.
* **UDP 9800** (optional, `--udp-bind`): the game over QUIC, encrypted UDP, for native clients (like the original's UDP
  networking through Photon; `docs/port/netcode.md` §2a). The backend's API stays on TCP, so open **both** with the
  same number.

Players with the native game join you by typing `udp://your-address:9800` (or `ws://your-address:9800`, or just
`your-address:9800`) in the lobby's **Join server** button, the settings' **Server** field, or with `--server`. The web
build always plays on the server that served its page.

**Super's own public server** (`https://1v1.thesupersupersigma.com`, the game at `/play/app/`) is different: it sits behind a Cloudflare Tunnel
with no inbound ports, so it is WebSocket only, never UDP (`docs/port/deploy.md`). Native clients play there by default
(`wss://1v1.thesupersupersigma.com/ws`, `menu::OUR_SERVER`) until the player picks another server.

## 1. Get the server

**From a release package** (Linux, Windows, macOS): unpack it. Next to the game (`rusty1v1`) is `rusty1v1-server`
(`rusty1v1-server.exe` on Windows). Copy the `data/original/` you made next to them as `data/` (the server finds
`data/` next to itself), or pass `--data <dir>`.

**From the source** (any machine with Rust; the toolchain in `rust-toolchain.toml` installs itself):

```sh
cd ~/rusty1v1LOL && cargo build --release -p rusty1v1-server
```

It is then `target/release/rusty1v1-server`, and it finds `data/original` in the checkout by itself (after
`tools/gen-data.sh`). Copied elsewhere, put a `data/` folder next to it (`cp -r data/original <dir>/data`), or pass
`--data <dir>`.

## 2. Run it

A public server with accounts and QUIC (the usual choice):

```sh
cd ~/rusty1v1-server && ./rusty1v1-server --bind 0.0.0.0:9800 --udp-bind 0.0.0.0:9800 --db rusty1v1.sqlite
```

* `--bind 0.0.0.0:9800` accepts other machines (the default, `127.0.0.1:9800`, only this one).
* `--udp-bind 0.0.0.0:9800` adds QUIC. Leave it out for WebSocket only.
* `--db <file>` turns on our backend: guest accounts made per device, names, stats, progression, friends and parties
  (`docs/port/backend.md`). The file is made if missing; a backup is a copy of it (stop the server first). Without
  `--db` there are no accounts: anyone plays under the name they typed, and nothing is kept.
* `--profanity <file>` filters display names with a word list, one word per line (the original's list is in the game's
  files, `docs/port/deploy.md`; a missing file means no filter).
* `--max-connections <n>` caps game connections at once, queues and rooms included (default 256). The per-address
  limits of `docs/port/backend.md` §3a are always on.
* `--trust-proxy <list>`: **only** behind a reverse proxy (nginx, Caddy, Traefik, a tunnel) that sets
  `CF-Connecting-IP`; list the proxy's address, or `private` for loopback and private ranges. Without a proxy leave it
  out: then anyone could send the header and pick their own address for the rate limits.
* `--web-root <dir>`: also serve the web build (below). Without it the server is for native clients only.

Every option can also be an environment variable (`RUSTY1V1_BIND`, `RUSTY1V1_UDP_BIND`, `RUSTY1V1_DB`, ...);
`rusty1v1-server --help` lists them all. Ctrl-C or SIGTERM stops it cleanly.

Check it from the same machine: `curl -s http://127.0.0.1:9800/healthz` answers `ok`. Its first log line,
`event=listening`, shows `udp=Some("0.0.0.0:9800")` when QUIC is on.

**Keep it running** on Linux with the systemd user unit in `tools/systemd/` (`docs/port/deploy.md`, appendix): put
the options in `~/.config/rusty1v1/server.env` as `RUSTY1V1_*` lines.

## 3. Open the ports

On the server's firewall (Ubuntu's ufw shown), then forward the same ports on your router if players come from the
internet:

```sh
sudo ufw allow 9800/tcp comment 'rusty1v1 web, WebSocket, API'
sudo ufw allow 9800/udp comment 'rusty1v1 QUIC'
```

Windows asks to allow the program the first time it listens; allow it for the networks players come from. Players on
the internet need your public address (or a domain name pointing to it); on a LAN or a tailnet the machine's address
is enough.

## 4. Docker

The repository's `deploy/Dockerfile` builds an image with only the server (no game art, no data). Mount your
`data/original` read-only on `/app/data`. It declares TCP and UDP 9800; publish both:

```sh
cd ~/rusty1v1LOL && docker build -f deploy/Dockerfile -t rusty1v1-server .
docker run -d --name rusty1v1 --restart unless-stopped \
  -p 9800:9800/tcp -p 9800:9800/udp \
  -e RUSTY1V1_UDP_BIND=0.0.0.0:9800 -e RUSTY1V1_DB=/data/rusty1v1.sqlite -e RUSTY1V1_WEB_ROOT= \
  -v rusty1v1-data:/data -v "$PWD/data/original:/app/data:ro" \
  rusty1v1-server
```

`RUSTY1V1_WEB_ROOT=` (empty) turns off the web build, which the image expects at `/srv/web`; to serve one, drop that
variable and add `-v /path/to/dist/web:/srv/web:ro`. The same as a compose file (`docker compose up -d --build` in a
folder with this `compose.yml`, the checkout at `../rusty1v1LOL`):

```yaml
services:
  rusty1v1:
    build:
      context: ../rusty1v1LOL
      dockerfile: deploy/Dockerfile
    restart: unless-stopped
    ports:
      - "9800:9800/tcp"
      - "9800:9800/udp"
    environment:
      RUSTY1V1_UDP_BIND: 0.0.0.0:9800
      RUSTY1V1_DB: /data/rusty1v1.sqlite
      RUSTY1V1_WEB_ROOT: ""            # or mount a web build on /srv/web and remove this line
    volumes:
      - rusty1v1-data:/data
      - ../rusty1v1LOL/data/original:/app/data:ro   # the game data, made by tools/gen-data.sh
    stop_grace_period: 15s
volumes:
  rusty1v1-data: {}
```

Docker's published ports go around ufw (Docker writes its own iptables rules), so the container is reachable as soon
as it runs; bind to one address (`-p 192.168.1.10:9800:9800/udp`) to limit that. Players' addresses reach the server
through Docker's port mapping as they are, so no `--trust-proxy` here either.

## 5. What you supply: the game itself

Packages and the image hold **none of the original game's art and sounds** (`docs/port/ci.md`); the server does not
need them, but players do, and a web build contains them:

* **Native players** each need the asset folder (the one with `manifest.ron`) next to their game as `assets/`, or start
  it with `--assets <dir>`. It is made from a copy of the original game's files (AssetRipper's export into
  `ignored/ripped/`) with `python -I ignored/assets/select_assets.py`, `tools/scripts/ui_assets.py` and
  `tools/scripts/map_assets.py` (`docs/port/assets.md`, `docs/port/ui.md` §8.1, `docs/port/client.md` "Asset
  loading"); `tools/build-linux.sh` / `tools/build-windows.sh` then put the game, its assets and data into `dist/`.
* **A web build** (`tools/build-web.sh` → `dist/web/`, `docs/port/client.md` "Builds") is the browser game with those
  assets inside. It ships the original's art to everyone who opens the page: your choice and your responsibility.
  Serve it one of two ways:
  * **Just the game at `/`:** `--web-root dist/web`; players open `http://your-address:9800/`.
  * **The full site** (our landing page at `/`, the game at `/play/app/`, as on Super's server):
    `tools/build-site.sh --game dist/web --out dist/site`, then `--web-root dist/site`; players open
    `http://your-address:9800/` and press **Play in your browser**. The server sends `/play` and old game links
    (`/?connect=…`) on to `/play/app/` by itself. Change `site/index.html` first if you want your own words there.

  A web build holds two builds of the game (`index.html` picks one when it opens): **WebGPU** where the browser has
  it, **WebGL2** otherwise, sharing one `assets/` and `data/` (`docs/port/client.md` "WebGPU and WebGL2"). Browsers
  offer WebGPU only on a secure page: `https://`, or `http://localhost`/`127.0.0.1`. Over plain `http://` to another
  address the page always picks WebGL2, which works; put the server behind HTTPS (a reverse proxy or a tunnel) to
  give players WebGPU. `?gpu=webgl2` or `?gpu=webgpu` in the page's address forces one, e.g. to compare.

The game and the server must be the same version (the protocol version is checked when a player connects).

## 6. How players join

* **Native, from the menus:** the lobby's **Join server** button (under the profile panel), type `udp://host:9800`
  (QUIC), `ws://host:9800` or `host:9800` (WebSocket), **Join**: it becomes the server the menus play on and queues
  for the selected mode at once. The settings' **Server** field shows and edits the same address; empty there means
  our public server again. A `udp://` or bare address without a port gets 9800 (`crates/client/src/join.rs`).
* **Native, from the command line:** `rusty1v1 --server udp://host:9800` (kept in the profile like the field).
* **Web:** open the server's page (`http://host:9800/`, or `http://host:9800/play/app/` with the full site; needs
  `--web-root`).

With `--db` each player gets a guest account on your server the first time (its token is kept on their device, one per
server; the Profile screen's recovery code moves it to another device). Accounts on different servers are separate.

## 7. Notes

* The QUIC certificate is made fresh at every start and the client does not check it: the traffic is encrypted, but a
  player cannot tell your server from an impostor on the way (`docs/port/netcode.md` §2a, a `shortcut:` there).
* UDP that a network blocks (some school, office or hotel networks) cannot be fixed by the server: those players use
  `ws://host:9800`, which needs only TCP.
* Tested locally in Task 15: the Docker image with TCP and UDP 19900 mapped to 9800 on 127.0.0.1, two native clients
  joining over `udp://127.0.0.1:19900` through **Join server** and playing a 1v1 (`ignored/screenshots/task15/b1/`).

## 8. Sign in with Google, Discord or GitHub (optional, Task 25)

Without anything set up, players get guest accounts with a recovery code (nothing to configure). To let them sign in
with Google, Discord or GitHub, make your **own** OAuth apps (the official server's are not yours to use) with the
steps of `docs/port/deploy.md` §19, using your server's public HTTPS address instead of
`https://1v1.thesupersupersigma.com` in every URL (the redirect URI is `<your address>/api/v1/oauth/<provider>/callback`;
Google's consent screen also wants your own privacy page), then start the server with them in its environment:

```sh
RUSTY1V1_PUBLIC_URL=https://your.host \
RUSTY1V1_OAUTH_DISCORD_CLIENT_ID=... RUSTY1V1_OAUTH_DISCORD_CLIENT_SECRET=... \
  ./rusty1v1-server --bind 0.0.0.0:9800 --web-root site --db rusty1v1.sqlite
```

(with Docker: `-e RUSTY1V1_PUBLIC_URL=... -e ...`). Any one, two or three providers; each needs both of its variables.
They work only with guest accounts (the default) and for the web game only from the site layout (the game at
`/play/app/`, `tools/build-site.sh`), which is where a browser sign-in comes back to; native clients come back to
themselves. The public address must be what players' browsers reach (behind a proxy, the proxy's HTTPS address).
`RUSTY1V1_OAUTH_<P>_AUTH_URL`, `_TOKEN_URL`, `_USER_URL` and `RUSTY1V1_OAUTH_GOOGLE_ISSUER` point a provider at another
address: for tests with the local mock (`cargo run -p rusty1v1-server --example mock_oauth`, `docs/port/backend.md`
§3b), not for real players.
