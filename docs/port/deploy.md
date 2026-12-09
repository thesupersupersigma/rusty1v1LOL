# Putting the game online for friends (Task 13)

One link for everyone: `https://1v1.thesupersupersigma.com` (example name), behind **Cloudflare Access** so only
the people you allow can open it. The web build ships the original game's assets, so it must never be public
(brainstorm 1.20); Access is what keeps it private.

How it fits together:

```
friend's browser ──https/wss──▶ Cloudflare (Access login) ──tunnel──▶ cloudflared ──http/ws──▶ rusty1v1-server :9800
                                                                                               ├─ /      the web build (dist/web)
                                                                                               └─ /ws    the game (WebSocket)
```

* **One port for everything** (`rusty1v1-server --web-root dist/web`): the page, its wasm and assets over plain
  HTTP, and the game's WebSocket on `/ws` of the same port (`/` still works for older clients). Files are sent
  with their types (`application/wasm` for the wasm), revalidated with `ETag`s (a rebuild is picked up at once),
  and as the `.gz` copies `tools/build-web.sh` makes when the browser accepts gzip (the 46 MB wasm is ~11 MB).
* **The page finds its server by itself**: opened as `https://host`, it plays on `wss://host/ws`; opened as
  `http://host:port`, on `ws://host:port/ws`. The settings' server field and `?connect=` still override it.
* **Cloudflare terminates TLS**, so the server itself speaks plain HTTP and is never reachable from outside:
  it listens only where cloudflared can reach it (below).

**Where tsss-server's cloudflared runs (checked 2026-12-09):** in Docker, as Coolify's container
`cloudflared-main` (a *remote-managed* tunnel, `tunnel run` with a token) on Docker's `coolify` network. Inside
that container `localhost` is the container itself, not tsss-server, so the tunnel must point at the host's
address on that network: its gateway, **`10.0.2.1`** (`docker network inspect coolify` → `Gateway`). tsss-server's
firewall (ufw, incoming policy DROP) drops what containers send to the host, so that one port needs a ufw rule
for the `coolify` subnet (section 1; tested 2026-12-09: without it a container's request to `10.0.2.1` times
out). The `~/.cloudflared/config.yml` (a locally-managed tunnel for `shell.`) is not running at the moment.

Every block below starts with `cd`, so it can be pasted as it is.

## 1. Build and install the service (once)

```sh
cd ~/rusty1v1LOL
tools/build-web.sh                          # dist/web: the page, the wasm, assets and their .gz copies
cargo build --release -p rusty1v1-server    # target/release/rusty1v1-server
```

```sh
cd ~/rusty1v1LOL
mkdir -p ~/.config/systemd/user ~/.config/rusty1v1
cp tools/systemd/rusty1v1.service ~/.config/systemd/user/
# Where the server listens: the Docker gateway, so Coolify's cloudflared reaches it (see above).
echo 'RUSTY1V1_BIND=10.0.2.1:9800' > ~/.config/rusty1v1/server.env
systemctl --user daemon-reload
systemctl --user enable --now rusty1v1
# Keep user services running when you are logged out and start them at boot (asks for your password).
sudo loginctl enable-linger "$USER"
# Let Coolify's cloudflared (Docker network `coolify`, 10.0.2.0/24) reach port 9800 on the host, nothing else.
sudo ufw allow from 10.0.2.0/24 to 10.0.2.1 port 9800 proto tcp comment 'rusty1v1 via cloudflared'
```

The address in `~/.config/rusty1v1/server.env`, one of:

| `RUSTY1V1_BIND=` | Who reaches it | Use it for |
|---|---|---|
| `10.0.2.1:9800` | tsss-server and the containers on the `coolify` network | the tunnel through Coolify's cloudflared (**today's setup**) |
| `127.0.0.1:9800` | tsss-server only (the unit's default) | a cloudflared running on the host itself (section 2B) |
| `0.0.0.0:9800` | also the LAN and the tailnet (and the Docker networks), where ufw lets them in | the tunnel **and** LAN/Tailscale play at once (LAN play on 9800 worked in play tests 1-4, so ufw already lets the LAN in) |

After changing it: `cd ~/rusty1v1LOL && systemctl --user restart rusty1v1`.

After an update (`git pull` and a rebuild):

```sh
cd ~/rusty1v1LOL
tools/build-web.sh && cargo build --release -p rusty1v1-server && systemctl --user restart rusty1v1
```

Players with the page open get the new version when they reload it.

## 2. The Cloudflare side

**Do section 3 (Access) first**, or in the same sitting before you tell anyone the link: a public hostname
without an Access application in front of it is open to anyone who guesses it.

### 2A. Remote-managed tunnel (the one in Coolify, today's setup)

In the Cloudflare dashboard: **Zero Trust → Networks → Tunnels →** the tunnel Coolify's cloudflared runs →
**Edit → Public Hostname → Add a public hostname**:

* Subdomain `1v1`, domain `thesupersupersigma.com`, path empty.
* Service: type **HTTP**, URL **`10.0.2.1:9800`** (not `localhost:9800`: see above).
* Nothing under "Additional application settings" is needed; WebSockets pass through tunnels as they are.

Save; Cloudflare adds the DNS record itself. Check from tsss-server that the container can reach the server
(a throwaway container on the same network; the `redis:7-alpine` image is already there, its `wget` is enough):

```sh
cd ~/rusty1v1LOL
docker run --rm --network coolify redis:7-alpine wget -qS -O /dev/null http://10.0.2.1:9800/ 2>&1 | head -3
```

`HTTP/1.1 200 OK` means the tunnel will reach the game; `Operation timed out` means the ufw rule of section 1 is
missing.

### 2B. Locally-managed tunnel (`~/.cloudflared/config.yml`), if you ever run cloudflared on the host

Add the rule **before** the catch-all `http_status:404` line (rules are matched top to bottom):

```yaml
ingress:
  - hostname: shell.thesupersupersigma.com
    service: http://localhost:38473
  - hostname: 1v1.thesupersupersigma.com
    service: http://localhost:9800
  - service: http_status:404
```

Then point the name at the tunnel and (re)start that cloudflared, with `RUSTY1V1_BIND=127.0.0.1:9800`:

```sh
cd ~/.cloudflared
cloudflared tunnel ingress validate
cloudflared tunnel route dns c7ad8366-5256-4e06-b023-0c135811b046 1v1.thesupersupersigma.com
cloudflared tunnel run c7ad8366-5256-4e06-b023-0c135811b046
```

## 3. Cloudflare Access (who may play)

**Zero Trust → Access → Applications → Add an application → Self-hosted:**

* Application name `rusty1v1LOL`; session duration e.g. 24 hours (how often friends log in again).
* Public hostname: subdomain `1v1`, domain `thesupersupersigma.com`, **path empty** (the whole host: the page,
  the assets and `/ws`).
* Identity: **One-time PIN** (Zero Trust → Settings → Authentication → Login methods → add "One-time PIN" if it
  is not there): friends type their email address and get a code, no account needed.
* Policy: name `friends`, action **Allow**, include **Emails** → your friends' addresses (and yours). Anyone
  else gets Cloudflare's login page and cannot get past it.

**WebSockets work through Access on the same hostname:** after the login the browser holds Access's
`CF_Authorization` cookie for `1v1.thesupersupersigma.com` and sends it with the `wss://…/ws` upgrade too, so
the game connection passes the same policy; nothing else to configure. (WebSockets are on by default for the
zone: **your domain → Network → WebSockets**.)

## 4. How friends join

1. Open `https://1v1.thesupersupersigma.com`.
2. Log in through Cloudflare Access: type the email address you allowed, then the code Cloudflare emails them.
3. Wait for "Click to play" (the first visit downloads ~55 MB; later visits only check for changes), click it,
   type a name and press Play: the page connects to the game on the same address by itself.

A desktop browser with WebGL2 (Chrome, Edge, Firefox, Safari 15+), keyboard and mouse. Two windows of one
browser work, two tabs do not (a hidden tab is throttled; brainstorm §2).

## 5. Native clients (not yet)

The native client speaks `wss://` (`--connect wss://1v1.thesupersupersigma.com/ws`, rustls with the webpki
roots), but Access would stop it: a program cannot do the email login. It would need an Access **service
token** (Zero Trust → Access → Service credentials → Service Tokens, plus a *Service Auth* policy on the
application) sent as `CF-Access-Client-Id` / `CF-Access-Client-Secret` headers with the upgrade, which the
client does not do yet. **Web only for now**; native players use the LAN or the tailnet (section 7).

## 6. Checking it

```sh
cd ~/rusty1v1LOL
systemctl --user status rusty1v1 --no-pager        # running, and its last lines
journalctl --user -u rusty1v1 -f                   # live: page loads (event=http), connect, queued, room_opened, kills
curl -sI http://10.0.2.1:9800/ | head -3           # the page from tsss-server: 200 OK (use the address you bound)
curl -sI https://1v1.thesupersupersigma.com/ | head -5
```

The last one, from anywhere, must **not** be `200`: a `302` to `….cloudflareaccess.com` means Access stands in
front of the game. In the game, **F3** shows the connection: `ping`, snapshots per second, corrections; with a
friend far away, ping is the round trip through Cloudflare.

If the page loads but "Matchmaking..." never comes: the journal shows no `connect` line → the WebSocket did not
reach the server (check the hostname's service URL); `handshake_failed` → something in between is not passing the
upgrade.

## 7. LAN and Tailscale (still works)

Set `RUSTY1V1_BIND=0.0.0.0:9800` (section 1) and open `http://10.0.0.140:9800/` on the LAN or
`http://100.101.174.125:9800/` on the tailnet: the page plays on `ws://<that address>:9800/ws` by itself.
`tools/serve-web.sh` (port 8787, development) still serves `dist/web` on its own; a page from it has no game
server next to it, so give it one: `?server=10.0.0.140:9800` or the settings' server field.

Never forward port 9800 (or 8787) on the router: no inbound ports, the tunnel is the only way in from outside.
