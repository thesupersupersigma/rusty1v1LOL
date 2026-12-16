# Our backend (Task 14)

Accounts, profiles, stats and progression for rusty1v1LOL, in place of JustPlay's cloud functions. Decision:
brainstorm 1.26. The original's backend is mapped in [`docs/map/backend.md`](../map/backend.md) (cited below as
`map §n`); `DEC/` = `ignored/decompiled/1v1/`. Guesses are marked **(inferred)**.

## 1. In one page

* **Same port, same process.** `rusty1v1-server --db <file>` answers JSON under `/api/v1/...` next to the page and
  the game (`/ws`); the crate is `rusty1v1-backend` (sync, one SQLite connection behind a lock, no async runtime: a
  handful of friends). No backend (`--db` unset) = the game as before.
* **Who you are** (since Task 15, the site is public, brainstorm 1.26 update): by default a **device guest account**,
  a random token kept on the device that is also the player's **recovery code** (§3); on a deployment gated by
  Cloudflare Access, Access's signed JWT. The game's WebSocket (and QUIC) is signed in the same way, and a signed-in
  player plays under the account's display name, whatever the client says.
* **What is stored:** an account id, the login key (the SHA-256 of a guest token, or the Access email; never shown or
  returned), since Task 25 the sign-in providers linked to it (the provider's user id only) and the hashes of the
  device tokens of devices that signed in with one (§3b), the display name, what the player wears, their settings, the stats and progression. No analytics, no IPs
  (rate limits keep addresses in memory only, §3a).
* **Results are the game server's.** When a room's match is decided, the lobby reports every signed-in player's
  result (`lobby::MatchRecord`) and the server writes it (`Backend::record`). There is no endpoint a client could
  report a result or a stat with; the original's clients did (`map §0.7`, `player/updateProgressAndStats`).
* **Earned progression only:** no real money, no paid currency, no gacha. All cosmetics stay unlocked.

## 2. The original's backend and what we port

| Original (`map §6`, `§9`) | What it did | Here |
|---|---|---|
| `player/login`, `player` (the 22-section `ServerUser`, `map §8`) | the whole user document, keyed by a Steam ticket | `GET /me`: only what the port uses (name, cosmetics, settings, stats, + Part C) |
| `player/nickname`, `ProfanityHandler` | set the nickname, masked by a word list | `PUT /me/name`, same filter, **unique** (§4) |
| `userSettings`, `userSettings/group` | controls sync (Rewired) | `PUT /me/profile` `settings` (the port's whole `Settings`) |
| `player/skins/*`, `player/emotes/*`, `equipment/equipItem` | equip owned items | `PUT /me/profile` `cosmetics`, any known id (all unlocked) |
| `player/updateProgressAndStats` (client-reported `MatchSummary`) | stats, trophies, rank XP | written by the game server (§7) |
| `rating/updateMMR`, `rating/guestMMR` (Elo 1000, OpenSkill) | matchmaking rating | Task 15, Part B.2 (§9.5) |
| `rankRoad/*`, `trophyRoad/*`, `challenges/*` | progression | Part C (§9) |
| `friends/*`, Photon Chat | friends, party | Part C (§9) |
| `product/*`, `lootBox/*`, `dailySpins/*`, `battlePass/buyPremium`, Steam/Xsolla payments | store, gacha, real money | **out** (brainstorm 1.26) |
| `analytics`, Playtika PSF, AppsFlyer, ads (`map §11-12`) | telemetry, offers, ads | **out** |
| `remoteConfig/fetch` (26 documents, values not on disk, `map §7`) | live balance | not needed: our data is `data/original` |
| `ageGate/*`, `player/setAccountForDeletion`, `reports/*` | compliance, moderation | out (private, friends only); deleting an account = a row (§6) |

## 3. Identity

**Device guests (the default since Task 15).** Without `--access-team` (or with `--guests`), `POST /api/v1/guest`
makes an account and returns a token of 128 random bits in 26 lowercase base32 characters; the database keeps only
its SHA-256 (`guest:<hex>`). The client keeps the token in its local profile, one per server
(`Profile::guest_tokens`), and sends it as `Authorization: Bearer` (API), `?token=` (WebSocket: a browser cannot set
headers on one) or in its first frame (QUIC). **The token is the recovery code**: the Profile screen shows it in
groups of four (`account::recovery_code`) and another device signs in with it (`Account::recover`; a wrong code keeps
the current account). No emails or passwords; since Task 25 an account may also be signed in to with Google, Discord or
GitHub (§3b). Anyone may make a
guest, so the HTTP layer limits how often one address may (§3a). Task 14's 64-character hex tokens keep working.

**A new recovery code** (Super's decision 2026-12-10; the original had no such codes, its accounts were Google/Apple
logins). `POST /api/v1/me/recovery`, signed in with the device token (`Authorization: Bearer`), makes a new token for
the same account and answers it once, `{token}`, like `POST /guest`; the database swaps the login key for the new
token's SHA-256 in one `UPDATE`, so the old token (and with it the old code, on every device that used it) stops
working at once. Game connections already open stay open; the next one needs the new token. Guest accounts only
(`400` for an Access account); no body is read (the HTTP layer's 64 KiB cap applies), and no endpoint shows any
code but the caller's own, which only the caller's device holds. Limits: the per-account API bucket, then **3 at
once and 3 a day per account** (`Backend::recoveries`, `429` "too many new recovery codes today"), and per address
the guest budget it shares with `POST /guest` (5 at once, then 10 an hour: both mint a token). The client: a
"New recovery code" button on the Profile screen's ID row and a confirmation dialog (§5). Tests:
`a_new_recovery_code_replaces_the_old_one` (old code `401`, new code signs in to the same account, only hashes
stored, the fourth call `429`, unauthenticated `401`, another account's own budget).

**A gated deployment (Cloudflare Access, optional).** Access sits in front of the whole hostname (`docs/port/deploy.md` §3) and
adds `Cf-Access-Jwt-Assertion` to every request it lets through, the WebSocket upgrade included. The server does not
trust the header's presence; `access::Verifier` checks it (`--access-team`, `--access-aud`):

1. three base64url parts; header `alg` must be `RS256` (no `none`, no HMAC), its `kid` picks the key;
2. the key from the team's certificates, `https://<team>.cloudflareaccess.com/cdn-cgi/access/certs` (cached an hour,
   fetched again for an unknown `kid` at most once a minute; a failed refresh keeps the old keys);
3. the RSA PKCS#1 v1.5 SHA-256 signature over `header.payload` (`ring`);
4. `aud` contains the application's AUD tag, `iss` is `https://<team>`, `exp`/`nbf` with 60 s of leeway;
5. `email` present (a service token has none) → the login key `access:<email, lowercase>`.

The first valid token of an email makes its account. Tested with a locally signed token and test certificates
(`crates/backend/src/tests.rs`: valid, expired, other audience, other issuer, unknown key, no email, tampered
signature, `alg: none`).

With Access configured, guests are off unless `--guests` is given too (`--dev-accounts`, Task 14's name, still works).

**The game.** With any way of signing in configured, the WebSocket upgrade needs a valid identity (else `401`), and
the lobby refuses a hello from an account without a name ("choose a display name first"). A signed-in player's hello
is rewritten with the account's name (`lobby.rs`), so names on the scoreboard are the unique ones.

## 3a. A public server: limits (Task 15)

The site is public (brainstorm 1.20 update), so everything is written for the open internet
(`crates/server/src/lib.rs` `Guard`, `crates/backend/src/limit.rs`):

| What | Limit | Where |
|---|---|---|
| Who the client is | the connecting address, or `CF-Connecting-IP` **only** when the connection came from a proxy in `--trust-proxy` (`private` = loopback and private ranges: Coolify's Traefik behind the tunnel); IPv6 counts per /64 | `limit::Proxies` |
| Guest accounts and new recovery codes | 5 at once, then 10 an hour, per address, shared (`429`); new codes also 3 at once, then 3 a day, per account (§3) | `http.rs`, `Backend::new_recovery` |
| API requests | 60 at once, then 10/s per address; 40 at once, then 5/s per account (the menus poll `/social` every 2 s) | `http.rs`, `Backend::handle` |
| Game connects (WebSocket, QUIC) | 10 at once, then one per 2 s per address (`429` before the handshake) | `http.rs`, `server/src/quic.rs` |
| Game connections open | 8 per address, `--max-connections` (256) in all, queues and rooms included, so rooms are capped too; the next one is told why (`Rejected`) and closed | `Guard::admit` |
| HTTP connections being served | 512 (a thread each); more are closed at once | `serve` |
| Sizes | request head 16 KiB, API body 64 KiB, a client's game message 16 KiB (WebSocket frame and message, QUIC frame), a QUIC token 256 bytes | `http.rs`, `ws.rs`, `quic.rs` |
| Names | the original's filter, unique (§4) | `names.rs` |
| Listing accounts | no endpoint does; everything but `POST /guest` needs a signed-in player, and a player only sees their own account, friends and party | §8 |

This machine (loopback: the server's own bots, tests) is not limited per address, only by the caps. Tests:
`crates/server/tests/public.rs` (limits with a trusted and an untrusted proxy, a full server, a 20 KB frame, no
listing), `limit.rs` unit tests.

## 3b. Sign in with Google, Discord and GitHub (Task 25)

Super's decision (2026-12-15): players can sign in, or make an account, with Google, Discord or GitHub, keeping their
guest progress; guest accounts and recovery codes stay and keep working. Code: `crates/backend/src/oauth.rs` (server),
`crates/client/src/oauth.rs` (the flow), `crates/client/src/account_dialog.rs` (the dialog), tests
`crates/backend/src/oauth_tests.rs` against a local mock provider (`oauth_mock.rs`).

**One flow for every client: our server is the OAuth client.** Each provider knows one redirect URI,
`<public URL>/api/v1/oauth/<provider>/callback`; the game never sees a provider's token.

1. The client makes its own PKCE pair (a 32-byte random verifier, its `S256` challenge) and opens
   `GET /api/v1/oauth/<provider>/start?challenge=<c>&return=<target>[&link=<ticket>]` in a browser: the tab itself on
   the web, the system browser natively (`xdg-open`, `open`, `rundll32 url.dll`; no crate). A signed-in client links:
   it first gets a one-use **link ticket** (`POST /oauth/link-ticket` with its Bearer token), as the browser's request
   carries none.
2. The server checks `return` against an exact allow-list: `<public URL>/play/app/` (the web game) or
   `http://127.0.0.1:<port>/oauth` (a native client's loopback, RFC 8252 §7.3: any port, that path only; not
   `localhost`, no other host, no query; anything else is `400` without a redirect). It keeps the pending sign-in in
   memory for 10 minutes (provider, its own PKCE verifier towards the provider, `state` and Google's `nonce`, 128
   random bits each, the client's challenge, the return target, the link ticket's account) and redirects to the
   provider: `response_type=code`, PKCE `S256`, `state`, `nonce` (Google), scope **Google `openid`, Discord
   `identify`, GitHub none**.
3. `GET /oauth/<provider>/callback?code&state`: an unknown, used, expired or other provider's `state` is an error page
   and nothing else. A provider's `error` (the player said no) goes back to the client as `?login_error=cancelled`.
   The server trades the code (`client_secret` from the environment, its PKCE verifier) with
   `rusty1v1_protocol::http::request`: **Google** sends an `id_token`, whose `iss`, `aud`, `exp` and `nonce` are checked
   (its signature is not: the token came straight from Google's token endpoint over our own TLS request, which OpenID
   Connect Core §3.1.3.7 item 6 allows); **Discord** `GET /users/@me` → `id`; **GitHub** `GET /user` → its numeric
   `id`. The provider's tokens are dropped there, never stored or logged; any failure is `?login_error=provider` (the
   log line says which step failed, never a code or token).
4. The server makes a **login code** (128 random bits, one use, **60 s**, bound to the client's challenge) and
   redirects to `return?login=<code>` (the web page takes it out of the address bar and the history at once).
5. The client redeems it: `POST /oauth/redeem {code, verifier}`. A wrong verifier, a second use or an expired code is
   `400`, and the code is gone. The answer (`api::OAuthDone`) is one of:
   * `{token}`: a sign-in. The provider's account, with a **new device token** for this device (the account's other
     devices keep theirs); or, if the provider is linked nowhere, a **new account** whose token is also its recovery
     code, as a guest's. The client imports its local profile into a new account as on a first sign-in (§5).
   * `{linked}`: a link; the signed-in account now has this provider (linking it again is fine).
   * `{conflict: {provider, name, login}}`: the provider is already linked to **another** account. Never merged:
     nothing changed, and the player chooses. "Use that account on this device" redeems the conflict's `login`, a
     login code for that account bound to the same verifier (10 minutes, enough for the dialog); "Stay here" drops it.
     The account left behind stays reachable with its recovery code, which the dialog shows.

**Native:** a std `TcpListener` on `127.0.0.1:0` takes the browser's one `GET /oauth?login=` (a favicon request gets a
404 and the wait goes on), answers "you can close this tab" and closes; it gives up after 5 minutes. Not a device code:
Discord has no device-authorization grant, and with our server in the middle the loopback leg never reaches a provider,
so no provider needs a loopback redirect URI. **Web:** a plain navigation; the verifier waits in `sessionStorage`,
and the page that comes back (`/play/app/?login=`) redeems. Web sign-in needs the site layout (the game at
`/play/app/`, `tools/build-site.sh`), as that is the one web return address.

**Accounts and devices: the `logins` table** (migration `1101_logins`, additive: nothing dropped, old tokens and rows
read as before). `accounts.login` keeps its meaning: the account's **recovery code** (the SHA-256 of a guest token),
or the Access email. `logins(key PRIMARY KEY, account → accounts ON DELETE CASCADE, created)` holds the rest:
`<provider>:<the provider's user id>` for a linked sign-in, and `device:<SHA-256>` for the token of a device that
signed in with a provider to an account that already existed. A token signs in if it is the recovery code or one of
the account's device tokens. `POST /me/recovery` keeps its meaning: it replaces the recovery code (every device that
used it stops working); called from a device with its own token, that device takes the new code as its token and its
old token is dropped. `GET /me` gained `links` (the providers linked) and `own_token` (this device's token is its own, not the
recovery code; `false` from an older server, whose tokens are all recovery codes). **The Profile screen's recovery code on a device that signed in with a provider**: there is none to
show (the server keeps only hashes, and this device's token is its own), so the ID row is hidden and "New recovery
code" makes one, which this device then holds and shows; the old code stops working where it was used.

**Unlink:** `DELETE /me/links/<provider>` (`404` if not linked). Unlinking the account's last provider asks first: on
another device only the recovery code gets in then. **Delete my account:** `DELETE /me` (the dialog asks twice, as
the original's `DeleteAccountPopup` asked with a countdown and a typed word): the account row goes, and with it every
row that points at it (each table's `ON DELETE CASCADE`: friends both ways, friend requests, presence, party
membership and invites, quests, progression, rating, wallet, battle pass, spins, events, leaderboard, boxes, links,
device tokens; a party it led is handed to the next member or closed, `social::tidy`), so friends no longer list it.
Every token of it is `401` at once. A match it is playing goes on to its end (the game connection stays open); its
result is not recorded (`Backend::record` skips accounts that are gone). The device then starts again as a fresh guest
with only its settings (`account::job_done`). The test `deleting_an_account_removes_every_row_of_it` checks every
column that references `accounts` (read from SQLite's foreign-key list), so a new table cannot be missed.

**Configuration** (environment only, nothing in the repository; `docs/port/deploy.md` §19, `selfhost.md` §7):
`RUSTY1V1_PUBLIC_URL` (e.g. `https://1v1.thesupersupersigma.com`) and `RUSTY1V1_OAUTH_{GOOGLE,DISCORD,GITHUB}_CLIENT_ID`
/ `_CLIENT_SECRET`. A provider is on only with both of its variables and the public URL, and only with guest accounts
(device tokens; not on an Access-gated server). `GET /api/v1/oauth` lists the ones that are on (the client shows only
those); every route of an off provider is `404`. **Testing and self-hosting only:** `RUSTY1V1_OAUTH_<P>_AUTH_URL`,
`_TOKEN_URL`, `_USER_URL` and `RUSTY1V1_OAUTH_GOOGLE_ISSUER` point a provider elsewhere (the mock:
`cargo run -p rusty1v1-server --example mock_oauth`). Secrets are never flags (`ps` would show them), never logged;
the server's start line names the providers that are on.

**Routes and limits.** All under the per-address API limit (60 at once, then 10/s, §3a); signed-in ones also under the
per-account one (40 at once, then 5/s). The pending sign-ins, the login codes and the link tickets are each capped at
10 000 entries (expired ones are dropped first; past that, `503`).

| Method, path | Who | What |
|---|---|---|
| `GET /oauth` | anyone | → `{providers: [...]}`, the ones that are on |
| `GET /oauth/<p>/start?challenge&return[&link]` | a browser | → `302` to the provider; `400` bad return/challenge/ticket, `404` off, `503` full |
| `GET /oauth/<p>/callback?code&state` | the provider's redirect | → `302` to `return?login=` or `?login_error=`; `400` page for a bad `state` |
| `POST /oauth/redeem` | anyone with the code and its verifier | `{code, verifier}` → `{token}`, `{linked}` or `{conflict}`; `400` |
| `POST /oauth/link-ticket` | signed in | → `{ticket}` (one use, 10 min) |
| `DELETE /me/links/<p>` | signed in | → `Me`; `404` not linked |
| `DELETE /me` | signed in | → `{}`; the account and all of it are gone |

The game's protocol (`PROTOCOL_VERSION`) does not change: only `/api/v1` grew, and the new `Me` fields have defaults.

**What we store and why** (the privacy page, `site/`, is written from this table):

| What | Where | Why | Kept until |
|---|---|---|---|
| The provider's name and its stable user id (Google's `sub`, Discord's and GitHub's numeric `id`) | `logins.key` | to know it is you the next time you sign in with it | you unlink it or delete the account |
| When it was linked | `logins.created` | to tell links apart when helping a player | the same |
| The SHA-256 of each device token of a device that signed in with a provider | `logins.key` (`device:`) | to recognise that device; the token itself is only on the device | a new recovery code made on that device, or the account's deletion |
| A pending sign-in, a login code, a link ticket (random values, the client's PKCE challenge, the provider's id for 60 s) | server memory only | to finish the sign-in safely | 10 minutes at most (a login code 60 s), or a restart |
| **Not stored:** provider access or refresh tokens, `id_token`s, emails, names, pictures, friends lists | | the scopes ask for none of it (Google `openid`, Discord `identify`, GitHub none), and what comes is dropped at once | |

Everything else about an account is as before (§1, §6). Tests: `oauth_tests.rs`: sign in fresh, a guest links and
keeps its progress, a second device signs in to the same account, a second provider, unlink, the conflict (both
choices), deletion (every table), recovery codes still working, every refusal (bad/missing/replayed/other provider's
`state`, replayed login code, wrong verifier, expired code, return addresses off the list including
`http://127.0.0.1.evil.com`, `//evil`, other paths and `localhost`, provider errors, Google's `nonce`/`aud`/`iss`/`exp`,
the per-account limit, off providers `404`) and a v0.22.0 database migrated (its migrations and writes, then this
version's server: everything reads, the old tokens sign in). `tools/web-smoke.mjs --only oauth` signs in on the web
through the mock.

## 4. Display names

`PUT /me/name`: the game's `clean_name` (no control characters, cut to **21 characters**, trimmed), then the original's
`ProfanityHandler.CheckForProfanity` (`DEC/ProfanityHandler.cs`, symbols `0→o @→a !→i 9→g` from `MainMenu.unity`,
lowercase, every listed word replaced by `*`; a masked name is **kept masked**, as the original did), then unique
regardless of case (`409` "that name is taken"). The word list is the original's TextAsset
(`base-list-of-bad-words_text-file_2018_07_30.txt`), read from a path at start (`--profanity`; a mount in the
container), not committed. The first login asks for a name (the name screen, `EnterNameScreen`); the PC original
took the Steam nickname and never opened that screen (`docs/port/ui.md` §2). Name-change rules: §9.

**21 characters, a deliberate deviation** (Super's decision, 2026-12-09, play test 5: "thesupersupersigma" and
"thesuper2sigma" were refused): the original's name fields stop at 12 (`TMP_InputField.m_CharacterLimit: 12` on
`EnterNameScreen` #60747 and the `ProfilePanel`s #24617, #57523) and `ProfilePanelHandler.TruncateName` cuts a longer
nickname. One limit everywhere, `rusty1v1_protocol::MAX_NAME` = 21: `clean_name` (the backend's names, the lobby's
hellos), every name field (`profile_screen::NAME_LIMIT`), the names shown. Texts too long for their box shrink as TMP's
auto-size does (`ui::AutoSize`, `docs/port/ui.md` §12).

## 5. The client (`crates/client/src/account.rs`)

When the menus open, the client asks `GET /api/v1/me` on the server it plays on (`wss://host/ws` →
`https://host/api/v1`); the browser's `fetch` is same-origin, so Access's cookie goes with it.

* `200`: signed in. The first time (`imported: false`) it sends this device's profile once (`POST /me/import`: name if
  free, cosmetics, settings; never stats), then the account's values replace the local ones.
* `401` → `POST /guest` (a LAN server with guests) → keep the token → `GET /me`.
* Anything else (no backend, unreachable, guests off): **offline**, the local profile as before; offline modes never
  need the backend.
* Signed in: a change of cosmetics or settings is sent (`PUT /me/profile`); the name screen's OK goes to
  `PUT /me/name` and a refusal shows on that screen; back in the menus after a match it fetches `/me` again for the
  stats the game server wrote, and stops counting stats locally.
* Signed in: the Profile screen shows the recovery code (§3), signs in with another device's code, and makes a new
  code ("New recovery code": a confirmation dialog, then the new code and "The old code no longer works", or the
  reason there is none: too many today, no connection). The new token replaces the device's old one in the profile
  (`Account::renew_code`).

* Signed in (Task 25, §3b): the Profile screen's **Account** button (a copy of its `Logout`, at the header's right)
  opens the account dialog (`account_dialog.rs`, a copy of `ConfirmationPopup`): what is linked, a row per provider the
  server has on ("Sign in with Google", Discord, GitHub, each in its brand's look; "Unlink <provider>" once linked),
  "Delete account" (asked twice), and "Privacy" (the server's `/privacy` page). A sign-in's result opens the dialog;
  a provider that is another account's opens the choice ("Use that account" / "Stay here", with this device's
  recovery code) wherever the player is in the menus. On a device that signed in with a provider (`own_token`)
  the ID row and its code are hidden until "New recovery code" makes one.

The local profile file stays the device's cache (and the offline profile).

## 6. Storage

One SQLite file (`--db`, `/data/rusty1v1.sqlite` in the container; `rusqlite` with SQLite compiled in). Named
migrations (`db.rs`, table `migrations`): each runs once in its own transaction; a released one is never edited. Core
table `accounts(id, login UNIQUE, name UNIQUE NOCASE, created, imported, cosmetics JSON, settings JSON, stats JSON)`.
**Code migration** `0601_champion_skins` (Task 17, `champion_skins.rs`): v0.16.0 let any skin be worn with any
champion; from v0.17.0 a champion wears only its own (`docs/port/abilities.md` §5.2). It needs the game data, so it
is Rust, run by `Backend::open` after the SQL ones, once, in its own transaction, recorded in `migrations`. Each
account's `cosmetics` goes through `api::champion_skins::fix` **(inferred**, the least surprising fix): entries of
`champion_skins` that are not that champion's skin are dropped; a `skin` of another champion makes that champion the
one played (the player keeps the look they chose) and its equipped skin; a skin of the played champion becomes its
equipped skin; a skin of no champion (`Default`, a zombie) gives way to the played champion's own; `skin` then names
what is worn. Cosmetics that do not read are left as they are. Test: `champion_skins::tests` (hand-made old
accounts, once only, and `PUT /me/profile`). The client's local profile gets the same fix when the game's data is
loaded (`champions::fix_profile`).
**Backup** = a copy of the file while no match is ending (or with the app stopped): `deploy.md` §5. Deleting an
account (also the player's own `DELETE /me`, §3b), renaming one or a new recovery code: the admin command, `rusty1v1-server admin ...` on the host while the app
runs (Task 17, `admin.rs`, `deploy.md` §11). The server's connection waits up to 5 s for a lock (`busy_timeout`), as
the command does, so neither fails when the other writes.

## 7. Match results

`Lobby::tick` keeps, per room, which player is which account; the first tick a room's match has an outcome it reports
`MatchRecord { room, mode, players: [PlayerResult { account, result, kills, deaths }] }`, with the original's rules,
shared by client and server in `rusty1v1_protocol::api`: `result_of` = `MatchResultInfo.GetMatchResult` (a leaver
loses), `counts` = `ModeInfo.ShouldUpdateProgressAndStats` (`DEC/ModeInfo.cs:447`: not offline, not custom — `1v1`
is custom, brainstorm 1.25 — not Zombies, Race or undefined), `Stats::update` = `GeneralDataModel.UpdateLocalStats`
(`DEC/GeneralDataModel.cs:154-179`). The server writes them in one transaction (`results` log line). Tested end to end
in `crates/server/tests/backend.rs`.

## 8. API (`/api/v1`, JSON)

| Method, path | Who | Body → answer |
|---|---|---|
| `GET /healthz` (not under `/api`) | anyone | `ok` |
| `POST /guest` | anyone (guests on, §3; rate limited per address, §3a) | → `{token}` |
| `GET /me` | signed in | → `Me {id, name, cosmetics, settings, stats, imported}` |
| `PUT /me/name` | signed in | `{name}` → `Me`; `400` empty, `409` taken |
| `PUT /me/profile` | signed in | `{cosmetics, settings}` → `Me`; `400` unknown item; other fields ignored. `cosmetics`: `skin`, `pickaxe`, `emotes`, and since Task 16 `champion` (an `abilities.ron` champion id, `UserChampions.SelectedChampion`) and `champion_skins` (champion id → skin id, `EquippedChampionSkins`), each checked against the data pack; since Task 17 what is kept follows "a champion wears only its own skins" (`api::champion_skins::fix`, §6): a `champion_skins` entry of another champion's skin is dropped, a `skin` of another champion plays that champion (an old client's locker choice keeps its look), a skin of no champion is replaced by the played champion's own |
| `POST /me/import` | signed in, once | `{name?, cosmetics, settings}` → `Me`; `409` the second time |
| `POST /me/recovery` | signed in, guests (§3) | no body → `{token}`, the new recovery code; the old one stops working; `400` not a guest, `429` over the limits |
| `DELETE /me` | signed in | → `{}`: the account and every row of it deleted (§3b) |
| `GET /oauth`, `/oauth/<p>/start`, `/oauth/<p>/callback`, `POST /oauth/redeem`, `/oauth/link-ticket`, `DELETE /me/links/<p>` | §3b | sign in with Google, Discord, GitHub |

Errors are `{"error": "..."}` with `400`/`401`/`404`/`409`/`500`. Types: `rusty1v1_protocol::api`. A breaking
change gets `/api/v2` beside it.

**Live things (party invites, friends online) are polled**, not pushed over a second WebSocket: the menus ask a small
endpoint every few seconds (§9). Deliberate: one code path for the browser and the native client over plain HTTP,
no long-lived connection to keep alive through Access; a few friends polling every 2–3 s is nothing for the server.
(The prompt suggested WebSocket messages; pushback recorded here and in the Task 14 report.)

## 9. Features (Task 14, Part C)

Filled in by Part C: progression (trophies, trophy road, rank road), quests, friends and party, the profile and stats
screens.

### 9.1 Progression: trophies and the rank road

**What the original has.** "Trophies" are the rank road's XP (`DEC/RankRoad/RankRoadManager.cs`, `UserRankRoadSeason
{XP, HighestXP, AvailableRewards, ClaimedRewards}`, `DEC/UserRankRoadSeason.cs`). The `TrophyRoad` screen
(`ScreenName.TrophyRoad` = `AccountRoadScreen` #128412, `AccountRoadScreenDisplay`) draws the rank road; the older
trophy road (`TrophyRoadManager`, `TrophyRoadScreen`, `TrophyRoadMenuBar`, remote config `TrophyRoadV2`) is in no
scene of this build (dead code) and is left out. Level/XP (`UserXPSettings`, `ProfilePanelHandler`'s XP bar) is
hidden in the build (`_isXPBarVisible` 0 on `ProfilePanel` #166; `XpUiHandler`/`ProfileXpBar` in no scene): left out.

| Rule | Original | Here |
|---|---|---|
| Ranks | `RankDataFactory.Init` from `RankRoadV3` tiers (`xp`, `rank_id`, `rank_division`); look from `Resources/LocalRanksData.asset` (7 divisions: icon, colours); names `Rank names` table (`rank_unranked`, `rank_bronze_1..3`, ... `rank_elite_3`) | **1:1** ids, divisions, icons, colours; one tier per rank (19). **(inferred)** thresholds 0, 25, 50, 100, ... 3500 (`RankRoadV3` is remote config, not on disk) |
| Seasons | `RankRoadV3.seasons` by date, or `is_account_road_active` (one permanent road) | one permanent road (the account road) **(inferred)**; `RankRoadEndOfSeasonManager` does nothing in the build |
| Trophies per match | the client's `GetModeRankXPGain` (`RankRoadManager.cs:161-186`): rank of the XP before the match → a list of steps (`RankXPGainPerGameMode`); a win takes step 0, else step `max(RoundToInt(placement / places × min(maxPlayers, steps)), 2) − 1` (half to even); nothing positive for a leaver; `+ kills + team kills` with `ShouldGainTrophiesForKills` (`RankRoadResultScreen.cs:57-67`, `GameManager.DidRankUp`) | **1:1** formula, in `rusty1v1_protocol::api::progression`, applied by the game server only (`progression::on_result`, for modes that count). **(inferred)** steps `[20,10,5,0,0]` (Unranked, Bronze), `[20,5,0,-5,-5]` (Silver, Gold), `[20,0,-5,-10,-10]` (above), in `progression.ron` (§13); trophies never go below 0 **(inferred**: the client's local road, `UserRankRoad.AddXPToSeason` `DEC/UserRankRoad.cs:8-16`, does not clamp; the server's rule is not on disk**)**; the daily first-win bonus (`DailyFirstWinTrophies`, remote config) is left out |
| Legacy rating | `RatingSettings.GetRatingChange` per `RankType` (`GameManager.cs:683-692`, only `ShouldUpdateRank`, not when time ran out), shown as the result boards' "Trophies" | **1:1** steps from `Resources/RatingSettings.asset`, kept per rank type, start 0 (**1:1** since Task 18: the ratings have no initialiser and `GeneralDataModel.DEFAULT_COMPETITIVE_RATING = 0`, `DEC/GeneralDataModel.cs:10`) |
| Rewards, claiming | tier rewards (loot boxes, LOL coins/tokens, equipment and mode unlocks; `rankRoad/claimRoadReward`), the lobby tooltip for unique rewards | **left out**: the tables are remote config, and every reward type is gacha, a currency or a lock (brainstorm 1.26). So no claim endpoint, no reward counter, no locks |
| Placement | `MatchResultInfo.GetPlayerPlacement` | `api::placement` (moved from the client), the lobby keeps each room's death ticks for it |

**API.** `GET /me/progression` → `Progression {trophies, highest, ratings: {"OneVsOne"|"TwoVsTwo"|"BoxOneVsOne": n}}`;
any other method `405`. Stored as JSON in `progression(account, data)` (migration `0101_progression`). `PlayerResult`
gained `placement`, `places`, `team_kills`, `left`, `timed_out` (computed by `api::results` from the room).

**Client** (`crates/client/src/progression.rs`): signed in, it fetches `/me/progression` when the menus open and after
every match. The lobby's rank bar (`RankBar` #122367: icon, `trophies/next`, the bar; a click opens the trophy road)
shows only then, as the original's (`RankRoadMainMenuDisplay.RefreshDisplay` needs a logged-in user). The trophy road
draws one copy of the scene's first `ARTierItem` per rank (`AccountRoadItem.SetDataInternal`: icon, colours,
`<DIVISION> <n>`, threshold, the bar and the trophies tooltip) and jumps to the current rank. Result screens: the
solo board's `RankRoadResultPanel` (placement, eliminations and total trophies, the rank bar at the new value) for
modes that count, and the 1v1, team and default boards' "Trophies" = the legacy rating change (`+0` offline). Not
ported: the bar's tween and `RankUpPopUp`, the personal best (its `RightAreaText` is off in the scene), the other
players' rank icons on the result rows (the roster carries no trophies).

### 9.2 Quests (`quests.rs`, Part C.2)

The original's challenges (`DEC/ChallengesManager.cs`, user-doc section `Challenges` = `UserChallenges`, endpoints
`challenges/{getChallengesData,getUserChallenges,updateChallengesProgress,claimChallenges}`, remote config
`ChallengesV2`, `map §6-§9`). Its client counted progress and reported it (`updateChallengesProgress`); here the game
server does, in `quests::on_result`, and a client can only claim.

* **Two lists, as the original:** daily and seasonal (`ChallengeCycleType` also has `Weekly`, which no code uses).
  The definitions were remote (`getChallengesData`, sent without a login: the same quests for everyone) and are not
  on disk, so the lists are **(inferred)**, in `data/inferred/rewards.ron` (`quests`, §13): 7 daily quests of which
  each day has 3 (the scene's three `QuestItem`s, rotating through the list), 6 seasonal ones. Kinds: only those a match result shows the server (`WinGame`,
  `PlayMatch` (not a leaver's: `HasLeftMidGame`, so `PlayerResult` gained `left`), `DefeatEnemies` (kills),
  `FinishDailyChallenges`), with the original's mode condition (`Challenge.IsModeConditionMet`, by mode name or the
  mode's `ChallengeID`). Damage, builds, top-3/5, time, potions, emotes, logins, spins, ads, friends: **left out**
  (the original's client counted them; the server does not see them). Texts: `GetDisplayText` of each kind.
* **Rotation:** `daily_rotation_hour` is remote: **(inferred)** 0, midnight UTC (the stub's value). Seasonal quests
  change on the 1st of the month (`GetChallengesResetTime` with no `SeasonalDropDays`). Server clock only.
* **Progress** (`OnLocalPlayerGameOver`): +1 for a win, +1 for a match played to its end, + the kills; capped at the
  target (`Challenge.Progress`); a daily quest finished counts one towards `FinishDailyChallenges`. Only for modes that
  count for stats (`Backend::record`); the original's `ShouldUpdateChallenges` also took online Zombies and Race.
* **Claims** (`POST /me/quests/claim {daily, seasonal, daily_bonus, streak_bonus}`, all or nothing, `409` otherwise):
  a quest complete and not claimed; the daily bonus once every daily quest is claimed (`CanClaimDailyBonus`), which
  counts the streak up (the original's client did, `ClaimDailyBonus`); the streak bonus at `StreakBonusDaysCount`
  days (remote; 5, `ChallengesStreakBonusDisplay.DEFAULT_TARGET_PROGRESS_VALUE`). **(inferred)** A day without the
  daily bonus ends a streak; a claimed streak bonus starts a new one the next day.
* **Rewards:** battle-pass XP in the original (`RewardType.BPExp`; amounts remote, ours **(inferred)**, `rewards.ron`); since Task 17
  a claim pays the claimed quests' XP and the daily bonus's into the battle pass (`wallet::grant`, §11). The streak
  bonus shows no reward and pays none. Rerolls cost a currency (`RerollData`): **left out**.
  Premium (battle-pass) quests: none.
* **Storage:** `quests(account, state JSON)`, one row per account.

| Method, path | Body → answer |
|---|---|
| `GET /me/quests` | → `Quests {daily, seasonal: [Quest {id, kind, mode, points_to_complete, points, claimed, xp}], daily_bonus_claimed, daily_bonus_xp, streak, streak_days, streak_bonus_claimed, now, daily_reset, seasonal_reset}` |
| `POST /me/quests/claim` | `QuestClaim` → `Quests`; `409` if any part is not claimable |

The client (`crates/client/src/quests.rs`) draws the converted `ChallengesScreen` (#101764): Daily / Seasonal tabs,
the three daily quests, the daily bonus (its three toggles), the streak's checkmarks, the seasonal list (claimed ones
hidden, most done first: `SortSeasonalChallenges`), the countdown (`GetFormattedTimeSpan`), the circular progress (a
conic gradient for the radial fill), and the lobby's quests button with its claimable count. Claims go at once (the
original batched them for 8 s). Left out: "new" badges (`SeenContentManager`), the battle pass's banner, tab and XP
bar (Task 16), the items' animations.

### 9.3 Friends, presence and party (`crates/backend/src/social.rs`, client `crates/client/src/social.rs`)

The original kept friends in the user document (`UserFriends`: `Friends`, `SentInvites`, `PendingInvites`,
`RecentlyPlayed`; endpoints `friends/{invite,accept,reject,remove,recentPlayers,friendData,add,token}`), presence and
invites in Photon Chat (`FriendStatus`, private messages `PartyInvite`, `FriendInvite`, ...), and a party was a hidden
Photon room of up to `GameProperties._partyMaxPlayers` = 16 whose name (5 digits, `_partyRoomNameLength`) was the party
code (`DEC/PartyRoomConnector.cs`, `DEC/FriendsManager.cs`). Here it is four small tables and one poll:

| Method, path (`/api/v1`) | Body | What (the original) |
|---|---|---|
| `GET /social?playing=<mode>` | | everything: friends with status and "last online", requests to me and from me, my party (code, leader, members, mode, queue), party invites, declined invites (once). Also presence: online = polled in the last 10 s **(inferred)**; `playing` gives "Playing {0}" |
| `POST /friends/invite` | `{name}` | `SendFriendInvite`, **by display name** (not an id): "Invalid friend ID", "Can't add yourself...", "Friend request sent" (already sent), "You already have an invite from this player", "You are already friends", "Friends amount limit reached" |
| `POST /friends/{accept,reject,remove}` | `{id}` | `AcceptInvite` (both become friends), `RejectInvite`, `RemoveFriend` (for both) |
| `POST /party/create` | `{mode}` | "Create party" (`CreateParty`): a new party, a fresh 5-digit code |
| `POST /party/join` | `{code}` | "Join with code", a friend's "Join", an accepted invite: "No such party", "Party is full" (`PartyPopup`) |
| `POST /party/{leave,kick}` | `{}`, `{id}` | `LeaveParty`; `KickPlayer` (leader only) |
| `POST /party/invite` | `{id}` | `InviteToParty`: friends only, makes a party first if none, "Party is full" |
| `POST /party/decline` | `{code}` | `PartyInviteDecline` (the inviter's toast "Invite has been declined") |
| `POST /party/mode` | `{mode}` | the leader's mode (the party room's `C0`): the members' lobby follows it |
| `POST /party/friendly` | `{on, weapon, armor, champion}` | the leader's Friendly Match settings (the party room's `friendly`, `weaponLevel`, `armorLevel`, `champLevel` properties, `PartyFriendlyBattleUI`; Task 20, below) |
| `POST /party/play`, `/party/cancel` | `{mode}`, `{}` | the leader's Play (`HandlePartyPlayButton`: "Too many players!" over `MaxPlayersForParty`; a custom game needs `MinPlayers`..`MaxPlayers`, "Not enough players!") and the leader's Cancel |

Every answer is the caller's `Social` (`rusty1v1_protocol::api::social`); nothing in it is a login or an email.
Party members also carry their equipped `skin` (Task 16, `PartyMemberInfo.Skin` in the original, for their characters
in the lobby, `docs/port/ui.md` §13): checked against the data when it is saved (`PUT /me/profile`) and again when it
is listed, so only a skin the data knows is sent (none otherwise; friends, requests and invites carry none). Test:
`a_party_invites_joins_plays_and_kicks` (a known skin listed, an unknown one left out).

* **Presence and leaving.** Any `/social`, `/friends/*` or `/party/*` request marks the player seen. A party member not
  seen for 10 s leaves the party (a Photon party room was left on disconnect, `OnDisconnected`); the client polls in the
  menus and during matches, so a match does not drop anyone. A party whose leader left gets the member who joined first
  **(inferred**: Photon's next master client), an empty party closes.
* **Queueing together.** The leader's Play sets the party's queue (mode, a counter, the members then). Members' clients
  see a new counter in their poll and queue for that mode (`PartyStartGameMultiplayer` runs on every member); the
  leader's Cancel clears it and the members leave the queue too (`GameStarter.OnPlayerLeftRoom`). When a signed-in game
  connection comes in, the server asks the backend for its queued party (`social::queued`) and gives it to the lobby
  (`lobby::Signed::party`: id, members). The lobby reads its queue in units: a party is one unit at its first member's
  place, ready when all its members are queued or after 10 s (`_temporaryPartyWaitTimeout`, **inferred** use), and goes
  into a room whole or not at all (Photon reserved the slots of a party's members, `PartyGameConnector.JoinRoom`
  `expectedUsers`). A party in a custom game gets a room of its own of its size (`PartyStartGamePrivate`). In the match
  a party is put on one team (`TeamUtils.UpdateTeams`: the least filled team, then its members while the team has room;
  `Match::assign_teams`, `Match::next_party`). Tests: `lobby.rs` (one team; waiting for the second member while four are
  queued; the wait; a custom game's own room), `game.rs`, `crates/server/tests/social.rs` (over HTTP and WebSocket).
* **Friendly battles** (Task 20; `DEC/PartyFriendlyBattleUI.cs`, `PartyInfo.cs:57-63, 133-136`, `PartyRoomConnector.cs:
  385-388, 409-428`, `PartyGameConnector.cs:139-171`, `Justplay/Utils/PhotonUtils.cs:151-189`). In a party whose mode
  is a **custom game** (`ModeInfo.IsCustomGame`: `1v1`, `1v1_Custom`, `BoxFight_Custom`, `Zone_Custom`, … 21 modes) the
  lobby shows the "Friendly Match" toggle and, while it is on, three level fields: weapon and armour (1..50) and
  **champion (0..10)**, all 10 at first and again in every new party (`ClearPartyInfo`). Everyone sees them; only the
  leader may change them (`interactable = isMaster`). They are columns of `parties` (migration `0302_friendly`), sent
  with `Social.party.friendly`; `POST /party/friendly` is the leader's alone (403 otherwise) and clamps the three
  levels to the original's ranges whatever was sent (`On*LevelEntered`). When a party member's game connection comes
  in, the server reads the queued party's setting (`social::friendly` → `lobby::Signed::friendly`); the lobby gives a
  party in a custom game its own room, and if the party is a friendly battle every player of that room plays their
  champion at the leader's level instead of the account's (`PlayerChampion.Awake`: `IsFriendlyBattle() ?
  GetCustomChampionLevel() : Owner.ChampionLevel`), so from level 3 with the passive, as any level. In any other mode
  the setting does nothing (`PhotonUtils.IsFriendlyBattle` needs `IsCustomGame`). A client never sends a level to the
  game server. **The weapon and armour levels** are kept, shown and synced like the original's but change nothing in
  a match: the original applies them only to loadout weapons and armour (`WeaponsController.GetStartingWeapons`,
  `PlayerHealth.UpdateHealthAndArmorByEquipment`, both under `ModeInfo.UsesLoadout`), and loadouts are off here (the
  classic kit, brainstorm §1.16). **Counting:** the original has no rule of its own for friendly battles; they are
  custom games, and a custom game never counts (`ModeInfo.ShouldUpdateProgressAndStats`, `api::counts`): no stats,
  trophies, quests, boxes or pass XP. Tests: `social::tests::a_party_invites_joins_plays_and_kicks` (defaults, the
  leader only, the clamps, a member sees it, the server's view only while queued), `lobby::tests::
  a_friendly_battle_plays_everyone_at_the_leaders_level` (7, 0, a level over 10, off, a mode that is not a custom
  game), `-p rusty1v1-server --test social` (`a_friendly_battle_over_http_and_websocket`), `social::tests::
  a_level_field_keeps_integers_in_range` (client), and the `friendly` run of `tools/web-smoke.mjs`.
* **Not on disk:** `FriendsSettings.MaxFriends` (remote config): 100 **(inferred)**.
* **Left out:** the Recent tab's list (`friends/recentPlayers`: no history is kept; the tab shows "No Recent
  Players"), invite links and tokens (`friends/add`, `friends/token`: mobile only), copying/pasting ids (no clipboard),
  party rooms for offline modes (the leader plays them alone), Discord presence. (The party's 3D
  characters in the lobby came in Task 16, `ui.md` §13.)
* **Screenshots** (`ignored/screenshots/task14/social/`, four native clients on one server, `--auto`): Party Up, a
  friend request sent (toast) and received (the friends button's badge, the Invites tab), the friend online with
  "Invite", the party invite popup, the leader's and the member's lobby (code, Leave, names), the member menu (KICK),
  the party of two queued as 2/4, and both in one 2v2 match facing the two strangers.

### 9.4 Profile and stats

**The screen** (`ProfileScreen` #147, `crates/client/src/profile_screen.rs`): "Player Profile", the profile panel
(default avatar, the name or "Click to change name", the pencil `EditButton`), six `AchievementItem`s and "Version:".
The lobby's profile panel opens it (`ProfilePanelHandler.SwitchToProfileScreen`; the original needed a login, here it
also opens offline with the local profile's stats **(inferred)**; without its servers the original showed zeros).

| Item (scene order) | Handler, `DEC/<file>.cs` | Value |
|---|---|---|
| 1v1 Victories #47 | `VictoriesAmountItemHandler`, `_gameModeNames` `1v1_Competitive`, `1v1_Clash` | sum of victories |
| Showdown Victories #43599 | same, `GrandBattleRoyale`, `Showdown` | sum of victories |
| Total Kills #43591 | `TotalKillsItemHandler` | `TotalKills` |
| 1v1 Victories % #43609 | `VictoriesPercentageItemHandler`, 1v1 names | won / (won + lost), `F1 %`; `0.0 %` when none |
| Showdown Victories % #43597 | same, Showdown names | same |
| Kill/Death #43590 | `KDItemHandler` | `0.0` with no kills, `<kills>.0` with no deaths, else `F1` |

A mode counts for a name when its key **contains** the name (`GeneralDataModel.GetStats`, `DEC/GeneralDataModel.cs:
181-201`): `1v1_Competitive` also sums `BoxFight_1v1_Competitive`, `Showdown` its Duos/Trios/Squads/ZeroBuilds. The
stats are the game server's (§7): signed in, `GET /me` after each match fills `Profile::stats`; offline, the local
counts. **No rank here**: the panel's level and XP bar are off on this screen (`_isXPBarVisible: 0`); the lobby's rank
bar is the progression part's. **No match history**: the original has none (no class or scene object). **Settings
sync** has no UI in the original (`FirebaseManager.UpdateUserSettings` → `SettingsManager.SetRemoteSettings`, silent);
ours is silent too (`PUT /me/profile`, §5). Left out: the Google/Apple sign-in buttons (mobile, `_mobileLogin`), the
Logout button (off in the scene), "Copy user id" (`DebugInfo`; an internal number). Since Task 15 the panel's
avatar is the equipped skin's thumbnail (`ProfilePanelHandler`), and the screen carries the **recovery code** (§3):
the code where `DebugInfo` shows the user id (`Debug/ID`, with "save this code to sign in on another device", or the
last refusal), and a code field with "Sign in" where the panel's phone sign-in buttons are (`MobileLogin/Login`, copies
of the panel's name field and the screen's `Logout` button); `Account::recover`, signed in only, native and web.

**Renaming** (`ProfilePanelHandler.StartEditName` / `OnEndNameEdit`): the pencil opens the panel's input field over the
name, filled with it; Enter, a click elsewhere or leaving the screen ends the edit, Escape restores the old text, an
empty one changes nothing (`Connector.OnPlayerNameChanged` skips it). Signed in it goes to `PUT /me/name`; a refusal
(taken, `409`) opens the name screen with the server's reason (as since Part B, inferred: the original's names were not
unique and a failed `player/nickname` was only logged). Offline the device's name changes (inferred; the original's
`EditName` button needed a login). **21 characters** since Task 15 (§4; the original's fields stop at 12,
`m_CharacterLimit: 12` on #60747, #24617, #57523, and `TruncateName` cuts, `DEC/ProfilePanelHandler.cs:197-204`): the
client's name fields stop at 21, shown names are cut to 21, and `PUT /me/name` cuts to 21 before the filter and the
uniqueness check. A name typed on the name screen while the first sign-in is under way is sent once signed in (before, the
import's answer replaced it with none and the screen asked again). No cooldown or change limit:
the original's client has none (the server's `player/nickname` is not on disk).

### 9.5 Rating and matchmaking by rating (Task 15, B2)

**The original has three numbers a player could call a rating**; what each did decides what we port.

| Number | Original | Shown? | Used for | Here |
|---|---|---|---|---|
| Trophies (rank road XP) | `UserRankRoadSeason.XP`; gained per match (§9.1) | lobby rank bar, trophy road, solo result board | **the matchmaking rating**: `GameModeConnector.GetUserRating` (`DEC/Assets/Scripts/GameModeConnector.cs:270-278`), `PartyGameConnector.GetUserRating` (`DEC/PartyGameConnector.cs:203-206`), the Unity Matchmaker ticket's `Trophies`/`MMR` (`DEC/Justplay/Matchmaking/Matchmaker.cs:153-170`) | §9.1 (Task 14), and now the lobby's rating |
| Legacy rating per `RankType` | `CustomRating`/`BoxRating`/`DuosRating` (`DEC/GeneralDataModel.cs:43-55, 87-105`), changed by `RatingSettings.GetRatingChange` (`DEC/RatingSettings.cs`, `Resources/RatingSettings.asset`) in `GameManager.UpdateGameFinishedStats` (`DEC/Assets/Scripts/GameManager.cs:683-696`: online, `ShouldUpdateRank`, time not run out, no change on a tie) | only its change: the result boards' trophies (`FFALeaderboardManager.cs:33`, `MatchResultInfo.RankChange`); the total never | nothing else | §9.1 (Task 14): `api::progression::rating_change`, kept in `Progression::ratings`, start 0 (`GeneralDataModel.DEFAULT_COMPETITIVE_RATING`) |
| Elo / OpenSkill (MMR) | `GeneralData.Elo` 1000, `OpenskillModel {mu 25, sigma 8.333333}` (`DEC/MmrHelper.cs:10-16`, `DEC/PlayerMMR.cs`); after each counted match the client asks `rating/updateMMR` (guests `rating/guestMMR` with their stored values) naming the players just above and below it by kills and the placement groups (`DEC/MmrHelper.cs:22-44`); the math is on JustPlay's server, not on disk | never (only analytics, `AnalyticsManager.cs:416`) | the Unity Matchmaker ticket's per-player `customData` only (`MatchmakerPlayer.cs:21-22`), whose matching rules were Unity's server's | Task 15 left it out; **Task 16 keeps it, hidden** (`crates/backend/src/rating.rs`, table `ratings`): Elo against the neighbours by kills and OpenSkill Plackett-Luce over the placement groups, the reconstruction of [rating-research.md](rating-research.md) §4; still read by no matching rule (the Unity Matchmaker is off) |

`RatingSettings.asset` (`Rating`: win / loss): 0: +8/0, 50: +8/−1, 100: +8/−2, 200: +8/−3, 300: +8/−4, 400: +8/−5,
500: +8/−6, 600: +8/−7, 700: +8/−8, 800: +7/−9, 900: +6/−10, 1000: +5/−11, 1100: +4/−12, 1200: +3/−12; the step is
the highest level at or below the current rating. No placement or provisional games: the first level's loss of 0 is
the only protection a new player gets. Hand-checked in `api::progression` tests and end to end (below).

**Matchmaking by rating** (`crates/protocol/src/lobby.rs`, `ranked`, `rating_window`, `Lobby::pick`). The server reads
a signed-in connection's trophies when it arrives (`progression::trophies`) and passes them in `Signed::rating`;
anonymous connections are 0 (the original's `?? 0`). The rules, from `GameModeConnector` and `ModeInfo`:

| Rule | Original | Here |
|---|---|---|
| When rating counts | `ShouldUseRank` (`GameModeConnector.cs:419-430`): `IsCompetitive`, or `MatchmakingType == PhotonRanked` with `PhotonNetwork.CountOfPlayers >= LowPopulation` (100); otherwise the first open room of the mode | same; "players online" = the lobby's connections, queued and playing (**inferred**: Photon counted everyone connected to its master server, menus included) |
| The window | a rated room is made with `[r − InitialRange, r + InitialRange]` (`ModeInfo.GetRoomInitialDynamicRangeToUseByPlayerRating`, `ModeInfo.cs:671-688`; `InitialRange` 10); every `RangeIncreaseTime` s (1 or 2) cycle `k` widens both ends by `k × RoundToInt(RangeIncreaseFactor / CountOfPlayers)` (6000), × `HardIncreaseFactor` (6) once `k × RangeIncreaseTime ≥ MaxWaitTimeBeforeHardIncrease` (8) (`GameModeConnector.cs:227-268`, `ModeInfo.cs:584-588`) | same numbers from `modes.ron`; `rating_window` |
| Who joins whom | a searching player joins a room whose `[C1, C2]` holds its rating (`ConnectionProperties.GetRankedSqlFilter`), else makes its own room and waits there | one central queue: each waiting player (or party) is a room, oldest first; another fits when its rating is in that room's window **or** the room's rating is in its own window (both are waiting rooms). Deliberate: Photon players never left their own room for a matching one, so two lone far-apart players could wait forever |
| Parties | the leader searches with his own rating (`PartyGameConnector.cs:197, 233`), members' slots reserved | the party's first queued member's rating; parties stay whole (Task 14 rules unchanged) |
| Room size, autostart | `MaxPlayers`; `MinPlayers` + `MaxWaitTimeUntilAutostart` | unchanged (the oldest of the group's wait) |
| Bots | `IsBRBotsMode` fill free places (`Room::fill_bots`, netcode §12); by-rating bots and difficulty (`ModeInfoOverrideByRating`: `MinBots`, `BotDifficulty`) are remote config | unchanged; no by-rating overrides |

**(inferred)** values, all remote config not on disk: `ModeInfoOverrides` none (`OverridenInitialRange`,
`OverridenRangeIncreaseFactor`, `OverridenLowPopulation`, `RoomRangeBasePopulation`, `ModeInfoOverrideByPlayerRating`,
`FixedMatchmakingGroupRangesByRating`: the asset's defaults are used); `MatchmakingRemoteSettings`
`trophy_count_weight` 1, `power_score_weight` 0 (the rating is the trophies, as the client did without the setting;
there is no power score here); the 11 `UnityMatchmaker` modes (all competitive) use the Photon rules above (their
ticket rules were Unity's server's); "online" as above.

**Only the game server writes ratings.** Trophies and the legacy ratings live in `progression` (migration
`0101_progression`, no new table: the matchmaking rating is the trophies), written in `Backend::record`'s transaction
(`progression::on_result`); `GET /me/progression` reads them, any other method is `405`, and `PUT /me/profile` ignores
them. No endpoint shows another player's rating (the original showed none either: the result rows' rank icons are off).
The client already shows them where the original does (§9.1, `docs/port/ui.md`): no client change in this step.

**Tests.** `cargo test -p rusty1v1-protocol lobby` (`the_rating_window_widens_like_the_original`: windows written out
by hand; `close_ratings_match_at_once_and_far_ones_after_the_window_widens`;
`below_low_population_a_ranked_mode_matches_first_come`; `a_party_searches_with_its_first_members_rating_and_stays_whole`;
`bots_still_fill_a_rated_room`; the Task 10–14 lobby tests unchanged), `cargo test -p rusty1v1-backend progression`
(a client cannot write trophies or ratings; `trophies` reads what `record` wrote), `cargo test -p rusty1v1-server
--test progression` (two signed-in bots play `BoxFight_1v1_Competitive` twice through the real server; after the
second match, matched by rating, Alpha has 40 trophies and a `BoxOneVsOne` rating of 16, computed by hand).

## 10. Wallet, rewards and champion levels (Task 17, Part A2)

The account's earned things (`crates/backend/src/wallet.rs`, types and rules `rusty1v1_protocol::api::wallet`; table
`wallet(account, data JSON)`, migration `0501_wallet`). **Earned only** (brainstorm 1.26, 1.30): written by the game
server, by the features' claims and by an upgrade that spends what was earned; no endpoint takes money, and nothing
a player has gets locked.

| Original | Here |
|---|---|
| `GeneralData.HardCurrency` (LOL coins, `CurrencyType.LC`), `LoLTokens` (LT) | `Wallet::coins`, `tokens` |
| `UserChampions.OwnedChampions[id].Level`, `ChampionShards` (`DEC/UserChampions.cs`) | `Wallet::levels` (absent = 0, `GetChampionLevel`), `shards`; every champion is owned |
| `Inventory.Spins` | `Wallet::spins` (the daily spin's, §11) |
| `JustPlay.Rewards.Reward {RewardType, Amount, ProductID}` (`DEC/RewardType.cs`: 12 kinds) | `api::wallet::Reward`; `wallet::grant(tx, account, rewards)` pays: coins, tokens, spins and shards (`Blueprints` of a champion) into the wallet, `BPExp` to `battle_pass::add_xp`, `EventXP` to `events::add_xp`; `Product`, the unlocks and `RemoveAds` change nothing (all unlocked, no ads) |
| `UserChampions.UpgradeChampion` / `CanChampionBeUpgraded` (`DEC/UserChampions.cs:36-115`), costs `ChampionData.UpgradeCosts` (`Champions.asset`: 25, 50, 100, 250, 500, 1000, 2000, 4000, 5000, 8000 shards and 300 … 100000 coins; `LOLTokens` 0 everywhere) | **1:1**: `abilities.ron` `upgrade_costs` (datagen from `champions.csv`), `Wallet::upgrade`; `POST /me/champions/upgrade {champion}` → `Wallet`, `409` with the reason when short or at level 10, `400` unknown |
| End of match: `GameManager.PostGameUpdates` → `HandleEndOfMatchRewards` → `lootBox/earnEndOfMatchRewards` (a loot box whose contents, remote config `LootBoxesDataV2`, are not on disk) | `wallet::on_result` → `api::wallet::match_rewards`, for modes that count (`api::counts`), never for a leaver: **(inferred)** win 50 coins + 15 shards of the champion played, tie 30 + 8, loss 20 + 5 (`rewards.ron` `match_rewards`, §13). Since Task 18 they come **in a loot box** (§10.1), paid when the player opens it |

### 10.1 Loot boxes (Task 18)

The original's end-of-match boxes (`UserInventory.LootBoxes`, `InventoryLootBoxData`, `MenuLootBoxes`,
`LootBoxMenuItem`, `InventoryLootboxPopup`, `OpenLootBoxScreen`; endpoints `lootBox/earnEndOfMatchRewards`,
`unlockLootBox`, `openGachaLootBox`, `openGachaLootBoxWithGems`, `openGachaLootBoxWithRV`, `queueBox`, `rvTimeCut`;
remote config `LootBoxesGachaV2`, whose stub is empty: `NumberOfLootBoxSlots 0`, `LootBoxesEnabled false`). Server:
`crates/backend/src/boxes.rs` (table `boxes(account, state JSON)`, migration `1001_boxes`); rules
`rusty1v1_protocol::api::boxes`; client `crates/client/src/boxes.rs` (`docs/port/ui.md` §18). **Earned only:** what is
paid in the original (gems to open now, the LOL+ subscription's queue) or watched (ads that cut the time or open
now) is left out and not shown.

| Original | Here |
|---|---|
| `NumberOfLootBoxSlots` (remote) | **(inferred)** 3: the lobby's `MenuLootBoxes` #58132 holds 3 `LootBoxMenuItem`s and `MenuLootBoxes.HandleRvBadges` sizes its array 3 |
| `AddLootBoxToInventory`: a match's box goes into the first empty slot (`LootBoxes[i] == null`); every slot full, no box (`ResultScreenLootBoxDisplay._boxSlotsFullString` "All Box Slots Full! Open Boxes to Free Slots") | **1:1**, `Inventory::earn`, from `Backend::record` (`wallet::on_result` → `boxes::on_result`, after the rank road's update); a match with no rewards (a leaver) gives no box |
| `InventoryLootBoxData {LootboxId, LootboxLevel, LootBoxGuid, StartUnlockTimestamp, TimeCutAmount}` | `StoredBox {id, level, start, rewards}`: `id` new per box (the guid: how the result screen tells the new box), `level` the rank (road index, `RankDataFactory.GetLevelsRankData()`) the player had when it was earned **(inferred**: the server's rule is not in the build; the box shows that rank's name and icon); one box kind (`LootboxId`) |
| Contents: decided by the server from `LootBoxesGachaV2` (remote, pools by rank) when opened | `api::wallet::match_rewards` (coins + shards of the champion played, §10), fixed when the box is earned and never sent before it is opened (`GET` shows the champion only) |
| Unlock time: `GachaLootboxData.GetFullUnlockTimeHours` (`ConfigurationsByRank` / a formula, remote), falling back to `DEFAULT_UNLOCK_TIME` = **5 h** | 5 h for every box (`UNLOCK_SECS`): the build's own fallback, the only value on disk; tunable in `api::boxes` |
| One box at a time: the Start button only shows when `StartUnlockTimestamp <= 0 && !existLootboxMidUnlock` (`InventoryLootboxPopup.HandleStartUnlockButton`); `IsMidUnlock` is false once the time is up | **1:1**, `Inventory::unlock` (`409` "another box is unlocking") |
| States `BeforeCountdown`, `Countdown`, `Ready` (`LootBoxMenuItem.InitLootboxState`); a ready box opens on a click | **1:1**, `api::boxes::state`, `BoxView::state` |
| `lootBox/openGachaLootBox` (free once ready) → `OpenLootBoxScreen` → `RewardUtils.ClaimRewards` | `POST /me/boxes/open {slot}`: a ready box leaves its slot and pays through `wallet::grant` in one transaction; the answer lists what it paid (`Opened`) |
| Gems to open early (`GetFullGemsToOpen`, `openGachaLootBoxWithGems`) | **left out** (bought) |
| The queue (`LootBoxesQueue`, `MaxLootBoxesQueues`, `queueBox`): only with a LOL+ subscription (`InventoryLootboxPopup.QueueLootboxAsync` shows the subscription popup otherwise) | **left out** (bought); where the original offered it, the slot says "Locked" and the popup shows its locked button **(inferred)** |
| RV time cut / open now (`BoxTimeCutter`, `rvTimeCut`, `openGachaLootBoxWithRV`) | **left out** (ads) |
| `NotificationData` (a push notification when a box is ready) | **left out** (no notifications) |

| Method, path | Body → answer |
|---|---|
| `GET /me/boxes` | → `Boxes {now, unlock_secs, slots: [BoxView {id, level, state, ready_at, champion} or null; 3]}`; other methods `405` |
| `POST /me/boxes/unlock` | `{slot}` → `Boxes`; `409` empty slot, already started, another box unlocking; `400` bad JSON |
| `POST /me/boxes/open` | `{slot}` → `Opened {rewards, level, boxes}`; `409` empty or not ready; `400` bad JSON |

A client names a slot and nothing else (extra fields are ignored); the per-account limiter and body cap apply (§3a).
**Old accounts lose nothing:** the table is new and starts empty; the wallet is untouched. The change for players:
a match's coins and shards now wait in a box (five hours to unlock, one box at a time, three slots; a fourth match
with every slot full earns nothing), as in the original, where Task 17 paid them at once. Tests: `cargo test -p
rusty1v1-protocol boxes`, `-p rusty1v1-backend boxes wallet battle_pass`.

**The original had no champion XP** (brainstorm 1.30): a level was an upgrade bought with the champion's shards and
coins. "Levels from playing" is therefore that: matches (and the battle pass, spins, events) earn shards and coins,
and the champion screens' Upgrade button spends them.

**In a match** a champion plays at the account's level: the server reads `wallet::levels` when a signed-in player
connects (`lobby::Signed::levels`), and the room gives the joining player's champion that level
(`Room::set_next_levels` → `World::set_champion`), as the original's `ChampionLevel` player property
(`Connector.cs:360-400`). A client never sends a level; unsigned players and bots play `abilities::DEFAULT_LEVEL` (0).
`PlayerResult::champion` (from the room's roster) says which champion's shards a match earns.

| Method, path | Body → answer |
|---|---|
| `GET /me/wallet` | → `Wallet {coins, tokens, shards: {champion: n}, levels: {champion: n}, spins}`; other methods `405` |
| `POST /me/champions/upgrade` | `{champion}` → `Wallet`; `409` not enough / top level, `400` unknown champion or bad JSON |

Tests: `cargo test -p rusty1v1-protocol wallet` (costs to level 10, match rewards, saturation),
`-p rusty1v1-backend wallet` (only the server earns; upgrades), `-p rusty1v1-protocol lobby::tests::a_signed_player`.

## 11. Battle pass and daily spins (Task 17, Part B2)

The original's LOL Pass (`DEC/BattlePassManager.cs`, `BattlePassScreenManager.cs`, `TierItem.cs`,
`BattlepassItemDisplay.cs`, user-doc section `BattlePass` = `UserBattlePass {Seasons: {id: BattlePassSeason {XP,
EarnedRewards, ClaimedRewards, ...}}, XPBankData}`, endpoints `battlePass/*`, remote config `BattlePassV4` +
`XPBank`) and its daily spins (`DEC/DailySpins/`, `DailySpinsConfigModel`, `DailySpinUserData`, endpoints
`dailySpins/{getDailySpinData,consumeSpin,consumeRv}`, `lootBox/claimSpins`, remote config `DailySpinsConfig`).
Server: `crates/backend/src/battle_pass.rs`, `spins.rs` (tables `battle_pass(account, state JSON)` and
`spins(account, state JSON)`, migrations `0601_battle_pass`, `0701_spins`); types and rules
`rusty1v1_protocol::api::{battle_pass, spins}`; client `crates/client/src/{battle_pass,spins,currency}.rs`.
**Earned only:** nothing is sold, nothing a player has is locked. Every value below that was remote config (the
stubs' are empty: `pass_list: []`, `DailySpinsConfig.is_enabled false`) is **(inferred)**, kept in
`data/inferred/rewards.ron` (`battle_pass`, `spins`; §13) since Task 18.

### 11.1 Battle pass

| Original | Here |
|---|---|
| Tiers (`BattlePassData.tiers[].xp`, remote) | 31 tiers, 0 to 30 (**1:1** count since Task 18: the scene's 31 pre-built `TierItem`s and the about page's "30 tiers of brand new amazing rewards!"); **(inferred)** tier *n* at *n* x 1000 XP (`rewards.ron`); tier 0 at 0 XP (`TierItem.InitBar`'s `index == 0 && tierXP == 0`). `GetCurrentTier`, `GetNextTier`, `GetTierLength` **1:1** on that table |
| `ClampUserXP`: a season's XP stops at the last tier's | **1:1** (30 000) |
| Seasons: `current_season`, `start_date`, `end_date` (remote, `IsMidSeason` = between them) | **(inferred)** calendar months, UTC, by the server's clock (the same reset as the seasonal quests); id `YYYY-MM`; always mid-season |
| Match XP: the server's `updateProgressAndStats` with `ShouldUpdateBattlePass` (the FTUE lock), `ModeInfo.GetModeBattlePassXP` (`DEC/ModeInfo.cs:637-648`), `GetBpXpEarned` (`DEC/BattlePassManager.cs:239-262`) | **1:1 rule**, `api::battle_pass::match_xp`, called by `Backend::record` (modes that count): a win `placement_xp[0]`; else index `max(min(RoundToInt(placement / players x maxPlayers), len), 2) - 1` (`RoundToInt` rounds halves to even); a leaver 0. `placement_xp` **(inferred)**: 150, 100, 90, 80, 70, 60, 50, 40, 35, 30 |
| `RewardType.BPExp` rewards (quests) | `wallet::grant` → `battle_pass::add_xp` (the quests' claim pays them since Task 17, §9.2) |
| RV boost (`BoostEndTime`, double XP for an ad, `battlePass/boostXPGain`) | **left out** (ads) |
| XP bank (`XPBank`: a cap on match XP refilled with a purchase; `is_active` false in the stub) | **left out** (refilled with money; off in the stub) |
| Free track (`free_rewards`, product ids, remote) | **(inferred)**, `free_rewards(tier)`: a spin at tiers 0, 5, 10, 15, 20, 25; 1000 LOL coins at 30; 150 coins on the other odd tiers; 25 shards on the rest, each of the 11 champions in turn (`SHARD_CHAMPIONS`). A season: 2800 coins, 6 spins, 12 x 25 shards |
| `EarnedRewards` (written by the server when a tier is reached) | derived: every tier whose XP is reached |
| `battlePass/claimReward {rewardId, rewardTier, seasonId, isRewardPremium}`, one reward | `POST /me/battle-pass/claim {tiers}`: any number of reached, unclaimed tiers, all or nothing (`409` otherwise, `400` more than 31), paid through `wallet::grant`; extra fields (`premium`) ignored |
| `BPEndOfSeasonManager.ClaimPreviousSeasonsRewards`: a past season's earned, unclaimed rewards are claimed | **1:1** server-side: the first touch of a new season pays them, then starts it at 0 XP |
| Premium track (`premium_rewards`, unique items, `IsPremium`, `battlePass/buyPremium`, subscriptions) and tier-up (`buyTierUp`, `tier_up_price`) | **left out**: bought. Not shown at all (not shown locked): the screen has no premium row, no "Activate", no tier-up buttons |
| `battlePass/engageFirstTimeWithBpSeason`, analytics, `banner_image`, `BackgroundImage`, `LobbyButtonImage` (remote art) | **left out** (analytics; the art is not on disk) |

| Method, path | Body → answer |
|---|---|
| `GET /me/battle-pass` | → `BattlePass {season, now, ends, xp, tiers: [Tier {xp, rewards: [Reward], earned, claimed}]}`; other methods `405` |
| `POST /me/battle-pass/claim` | `{tiers: [n]}` → `BattlePass`; `409` not reached / claimed / twice, `400` bad JSON or too many |

### 11.2 Daily spins

| Original | Here |
|---|---|
| `DailySpinsConfigModel.MaxDailySpins`, `HoursToRefresh` (remote) | **(inferred)** 1 free spin, back 24 h after it was used (`DailySpinsController.StartTimer` counts from `LastTimeUsed`), `rewards.ron`; the spin popup's design text agrees ("1 FREE SPIN every day", "Resets in 23:05:30", `Canvas_DailySpinPreviewPopup.prefab:2268, 2552`) but the number there is filled from config |
| `DailySpinUserData {SpinsLeft, MaxSpins, LastTimeUsed}`; a new account | the same, stored per account; **(inferred)** a new account starts with its free spin |
| `dailySpins/consumeSpin` (`FreeSpinsHandler`), then `lootBox/claimSpins` for `Inventory.Spins` (`InventorySpinsClaimer`) | `POST /me/spins/spin` (no body; anything sent is ignored): the free spin if left, else one of `Wallet::spins` (earned from the battle pass and the wheel); `409` none |
| RV spins (`MaxRV`, `consumeRv`, `RvSpinHandler`) | **left out** (ads) |
| The wheel: a loot box's content (`Product` → `LootBoxesGachaV2`, remote), picked by the server | **(inferred)** `api::spins::wheel()` (`rewards.ron`), 8 weighted slices out of 100: 100 coins (30), 250 coins (15), 1000 coins (2), 10 tokens (10), 50 tokens (3), 20 shards (25), 50 shards (10), another spin (5); shards go to a champion the server picks. The server alone picks: SplitMix64 of the account, its spin count and the clock; paid through `wallet::grant` |

| Method, path | Body → answer |
|---|---|
| `GET /me/spins` | → `Spins {free_left, free_max, earned, now, next_free, wheel: [Slice {reward, weight}]}`; other methods `405` |
| `POST /me/spins/spin` | → `SpinResult {slice, reward, spins}`; `409` no spin left |

Every request is the account's (rate limited by the per-account limiter, §3a; the body cap applies). Nothing a client
sends writes XP, tiers, spins or currencies: XP comes from `Backend::record` and from rewards, the claims only pay
what the server's state says is claimable, a spin's result is the server's.

### 11.3 The client

* **Lobby:** the battle pass button (`BattlePassButton` → `BPMenuBar`): with or without the notification of claimable
  tiers, the next tier's number, `xp/length` and the bar; the season's art (`LobbyButtonImage`) is remote: hidden.
  The free prizes button (`FreePrizesButtonHolder`, `MainMenuFreeItemButton`) while a spin is available (its "Free"
  label, `xN` for more than one (inferred); the RV icon off); a click spins (Task 20: then the results screen). The top
  panel's currencies (`CurrenicesHolder`: `CoinMeter`, `LoLTokensMeters`, `{n:n0}`) on the screens whose
  `ShowCurrency` is on (lobby, battle pass, trophy road, champion overview), without the "+" (the store).
* **Battle pass screen** (`BattlePassScreen` #6917, `ui.md` §15): one copy of the scene's first `TierItem` per tier,
  the bar to each tier, the tier numbers (achieved or not, the crown on the last), the free reward (icon, amount,
  claimed check, claimable glow), the XP to the next tier (`BPProgressionDisplay`), the season's countdown
  (`{0}d {1}h`, then `H:M:S`), the "lol pass" / "quests" tabs; it opens scrolled to the current tier. A click on a
  reached reward claims it; on a locked one the toast says "Earn more XP to unlock this tier"
  (`_defaultLocalizedNotEnoughXpMessage`). Signed in only (`ScreenFeatureRequirements.Login`); offline all of it is
  hidden.
* **Task 18:** the spin plays the roulette (`Canvas_Roullete`, `ui.md` §18) to the slice the server picked.
  `DailySpinDisplayPopup` (the chances list) is never shown in this build: `DailySpinsUIController.InitComponents`
  loads it disabled and nothing enables it or listens to its button; the lobby's button spins at once
  (`OnMenuDailySpinClickEvent`). So it is not ported. The battle pass XP on the result screens: `ui.md` §18.
* **Task 20** (`ui.md` §20): after the roulette the results screen (`GachaSkinsResults`) shows what the spin paid; a
  claimed coin or token tier of the pass sends its icons flying to the currency meter, which counts up
  (`CurrencyBPRewardClaimDisplay`); the box popup opens with the large popups' animation (`PopUpLarge`). **The item
  preview popups** (`BattlePassPopupItemPreview` and its factory, `GeneralItemPreview`, `BuyItemPreviewFactory`,
  `LootboxPopupBuyItemPreview`): none can open here, as in the original with these rewards (`ui.md` §20 says which
  product type opens which, and why).

Tests: `cargo test -p rusty1v1-protocol api::battle_pass api::spins` (tiers, the XP rule, the free track, the wheel's
weights, the free spin's schedule), `-p rusty1v1-backend battle_pass spins quests` (claims only reached tiers once and
all or nothing, a new season pays the last one's, XP from `Backend::record` and from quest claims, spins free then
earned and paid, a client cannot write XP or spins), `-p rusty1v1-client battle_pass currency`.

## 12. News, leaderboards and events (Task 17, Part B3)

Three features of the original's lobby that lived on JustPlay's servers and remote config (`map §7`): the news
banners, the leaderboards and the progression events. Backend `crates/backend/src/{news,leaderboards,events}.rs`,
types and rules `rusty1v1_protocol::api::{news,leaderboards,events}`, client `crates/client/src/{news,leaderboards,
events}.rs` (screens: `docs/port/ui.md` §15). All three need a signed-in player (every endpoint but `POST /guest`
does, §8); offline the lobby hides them, as the original's did without a login or a connection.

### 12.1 News

**The original** (`DEC/NewsBannerController.cs`, `MainMenuSettings.cs`, `NewsBannerSettings.cs`, `ScrollViewSnapper.cs`,
`ScrollItemPicker.cs`): remote config `FirebaseGeneralConfigData.MainMenuSettings` decided everything: `ShowBanner`
and a list of `Banners {Id, Link, MoveToScreen, NewsMessage, ImageUrl}`. The lobby's `Banner` #14923 has six slots
(`_banners`; `ConfigureScrollItems` takes `Min(6, Banners.Count)`); each slot shows the sprite of its id in
`Resources/newsbanner/NewsBannerData.asset` (8 ids: `news.1v1.arena`, `.comp`, `.other_comp`, `.justfall`,
`.justbuild`, `.halloween.2021`, `.pcVersion`, `.christmas.2021`), else the image downloaded from `ImageUrl`, else a
loading sprite. A click runs the asset's `newsBannerActionOnClick` (`None`, `NavigateToStore`, `NavigateToModesMenu`
(halloween), `NavigateToBattlePass`; christmas goes to the store), opens `Link` in a browser and switches to
`MoveToScreen` (a `ScreenName`), all three. The banners slide every `_changeBannerInterval` = 7 s, a picker
(`NewsItemPicker1..6`, white / grey 0.46) jumps to one, the strip under them shows the shown one's `NewsMessage` (hidden
when empty). Shown only with `ShowBanner`, outside a party and while connected (`ShouldShowBanners`). The PSF
"News" carousel (`LobbyBanner` #8690, `CarouselShowButton`, `NewsScreen`) was Playtika's gateway: left out (§2).

**Here.** The news are a file Super edits on the server, `news.json` **in the database's folder** (`/data/news.json`
in the container; `deploy.md` §12), read again whenever its modification time changes; `GET /news` answers it.

| Field | Original | Here |
|---|---|---|
| `show_banner` | `ShowBanner` | same; default `false` |
| `banners[].id` | `Id` | same; an id of the asset draws its sprite and does its action, **any other id is a text banner** (ours, **(inferred)**: the panel in the leaderboard rows' blue, `title` over it) |
| `banners[].message` | `NewsMessage` | same |
| `banners[].title` | none | a text banner's text |
| `banners[].screen` | `MoveToScreen` | same names (`ScreenName`); the ones this port has open (`ChooseMode`, `Leaderboards`, `ProgressionEvent`, `Quests`, `Profile`, `Locker`, `Settings`, `Party`, `Friends`, `TrophyRoad`, `ChampionSelection`, `Lobby`), the others do nothing |
| `Link`, `ImageUrl` | external link, downloaded image | **missing**: no external links or downloaded art (the client has no browser opener; art comes only from the game's own files) |
| `NavigateToStore`, `NavigateToBattlePass` | store, battle pass | nothing (no store; the battle pass is Part B2's screen, wired at merge) |

**Limits** (the server must not trust even Super's file to be sane): over 64 KiB, not JSON, an unknown field, an id
empty or over 64 characters, a title over 60, a message over 120, an unknown `screen` or a control character → the
**whole file is not used** (no news), logged once as `level=warn event=news file=... error=...`; the server keeps
running. More than 6 banners → the first 6 (the original's cut). A missing file is no news, silently. Tests: `cargo
test -p rusty1v1-backend news` (a good file and a change of it, ten bad files, the cut, the endpoint).

### 12.2 Leaderboards

**The original** (`DEC/Justplay/Leaderboards/`, `FirebaseLeaderboard*.cs`, `UserLeaderboard*.cs`): boards belonged to
timed **events** (remote config `Leaderboards`: `are_events_enabled`, `events {event_name, begin_date, end_date,
ui_settings, leaderboards}`, `leaderboards {leaderboard_size, leaderboard_name, title, description (and their finished
variants), category_type Main|Sub, parent_category, filters (Region, Mode, Skin), rewards by place range "1-3",
is_influencer_leaderboard}`). JustPlay's server kept the points (`UserLeaderboardData {Points, DidClaim,
FinalPlacement}`, raised on wins: `UpdateUserProgress(didWin, ...)`) and answered `leaderboards/getLeaderboardsData`
(per board a list of `{ID, Nickname, Points}`); after an event `checkForClaimableRewards` paid the place's rewards
(`RewardClaimer`, "You placed #n!"). The screen (`LeaderboardsScreen` #8733): up to 2 main tabs, sub tabs (8, each
with a skin's picture) under a parent tab, 50 pre-built rows (place, name, points, the place's reward), the own row
"{0} (You)" docked under them (its place only when within the list), the title and description, an "ENDS IN" timer,
an event banner image. Which boards the original actually ran (regions such as "Israel", influencer skins: the scene's
placeholders) is not on disk.

**Here** (**(inferred)** boards; all-time, as our stats are, not per event):

| Board | Category | Points (written only by the game server) |
|---|---|---|
| Trophies ("Trophy Leaders") | Main | the rank road's trophies (`progression`, §9.1) |
| Victories ("Most Victories") | Sub of "Stats" | `Stats.victories` summed over every mode (modes that count, §7) |
| Eliminations ("Most Eliminations") | Sub of "Stats" | `Stats.total_kills` |

Region boards (no regions kept), mode boards (possible from `victories`, not asked for) and skin boards (influencer
campaigns) are left out. `GET /leaderboards` → `Leaderboards {boards: [Board {id, name, title, description, category,
parent, top: [Placement {name, points, me}], rank, points}]}`: the top **50** (the scene's rows) named players with
more than 0 points, more first, **ties to the older account** (lower id; the original's order was its server's);
`rank` is the asker's place on the whole board by that order (`None` without points or a name) and `me` marks their
row: **names only**, no account ids, no logins. **Cheap:** table `leaderboard(account, trophies, victories, kills)`
(migration `0901_leaderboards`, filled from the existing accounts) with an index per board, kept up to date by
triggers on `accounts.stats` and `progression.data` (the game server's writes), so a board is an index walk and a
rank a count over the index. **Placement rewards: left out**: their tables were remote config, and an all-time board
never ends, so there is no moment to pay a place. No timer and no banner (no event end, no downloaded art). Any other
method `405`. Test: `boards_order_ties_and_my_own_place` (four named players and an unnamed one through
`Backend::record`: order, a tie, the asker's place and flag, trophies as `/me/progression` says, no ids, `405`, `401`).

### 12.3 Progression events

**The original** (`DEC/Justplay/ProgressionEvents/`, `FirebaseProgressionEventsData`, `ProgressionEventData`,
`UserProgressionEvents`): remote config `ProgressionEventsConfigV2` and `progressionEvents/getActiveEventConfig` named
the active event: `display_name`, `start_date`/`end_date`, `game_modes`, art URLs (`xp_sprite`, `mode_badge`,
`lobby_button`, `event_screen {logo, banner_image, background_image}`, each tier's `product_image`: downloaded and
cached), `info_text`, `actions [{type, conditions, xp, challenge_text}]`, `tiers [{xp, rewards}]`, `event_id`,
`occurence_id`. The client counted XP (`ProgressionEventsManager.ActionOccured`): `PlayMatch` at the end of a match
not left, `Eliminate` per kill, `Headshot`, `OpenSupplyCrate`, dog tags, `ChampionAbilityUsed` (× uses),
`UpgradeChampion` and `OpenBox` in the lobby; each action only in the event's modes, below its last tier
(`MaxXP`), with all its conditions met (`IsActionConditionMet`: `Weapon`, `WeaponType`, `Placement`, `TopPlacement`,
`Score` (score-based modes), `MatchResult`, `Champion` (`PhotonNetwork.LocalPlayer.ChampionID`), `InParty`,
`WinInParty`), and sent the total (`progressionEvents/updateProgress`); `claimTier` paid a reached tier's rewards
(coins, tokens, products, spins, loot boxes). `RewardType.EventXP` added XP from elsewhere.

**Here.** The event is **(inferred)** (`api::events::current`): "Weekly Event", Monday 00:00 UTC to the next Monday
(occurrence `week-<n>`), every mode that counts:

| Action (`challenge_text`) | Rule | XP |
|---|---|---|
| Play a match | `PlayMatch`, not left | 10 |
| Win a match | `PlayMatch` + `MatchResult` = `Win` | 20 |
| Eliminate a player | `Eliminate`, per kill | 5 |
| Play a match as {champion} | `PlayMatch` + `Champion` = the week's (the 11 champions in turn) | 15 |

The XP and the tiers are `rewards.ron`'s `event` (§13). Tiers: 50 / 125 / 225 / 350 / 500 / 675 / 875 / 1100 / 1300 / 1500 XP, rewards 100 coins, 150 coins, 10 tokens, 250
coins, 300 coins, 20 tokens, 400 coins, 500 coins, 30 tokens, 1000 coins + 50 tokens (a match is worth ~30 XP, so the
last tier is about 50 matches a week). The XP is counted **by the game server** (`events::on_result` in
`Backend::record`, `api::events::match_xp`): `PlayMatch` and `Eliminate` with the conditions a result shows
(placement, kills as the score of a score-based mode, result, champion); `Weapon`, `WeaponType`, the party conditions
and `OpenLootboxOfRarity` are never met and `Headshot`, crates, tags, ability uses, upgrades and boxes earn nothing
(a match result does not carry them; the event above uses none). XP stops at the last tier and a gain is capped there
(**(inferred)** from `OnPurchasedEventXP`'s `Math.Min(xp, MaxXP)`); `EventXP` rewards (`wallet::grant` →
`events::add_xp`) add the same way. Claims: `POST /me/events/claim {occurrence, tier}` → `Event`, `409` unless that tier
of the running occurrence is reached and not claimed; paid by `wallet::grant` in the same transaction, once. Unclaimed
tiers end with their week, as the original's screen only ever showed the active event. Nothing is sold: no
monetization button ("Get more!", `show_monetization_button`), no bought XP. Storage: `events(account, event,
occurrence, xp, claimed)` (migration `0801_events`). `GET /me/events` → `Event` (the definition with `xp`, `claimed`,
`now`); any other method on `/me/events` `405`. Tests: `cargo test -p rusty1v1-protocol events` (weeks and champions by
hand, each action's XP, the cap, every condition, claimable tiers), `-p rusty1v1-backend events` (XP from
`Backend::record` only, claims only when reached and only once, coins paid once, a custom mode earns nothing, the cap
of reward XP, the champion list is the data's).


## 13. Real values (Task 18)

Task 18 looked for the original's value of every **(inferred)** number above (brainstorm 1.31: keep Task 17's numbers,
replace what the build has, keep the rest tunable in data). Searched: the remote-config models and every field
initialiser (`RE/backend/remote_config_fields.csv`: none of these fields has one), the decompiled code's constants and
fallbacks, the `Resources/` ScriptableObjects (`LocalProductsData`, `LocalRanksData`, `RatingSettings`,
`UserXPSettings`, `ItemXPSettings`, `ChallengesUISettings`, `GameProperties`), the scenes' and prefabs' serialized
values and design texts, the English string tables, `StreamingAssets/` and the build folder (no cached remote config).
Task 01's verdict holds (`map §7`): the reward tables, tiers, schedules and weights were remote config and only their
shapes are in the client. No JustPlay endpoint was contacted.

**Where the inferred numbers live.** `data/inferred/rewards.ron` (`rusty1v1_data::rewards::RewardsFile`, checked by
its `validate()`, embedded by `rusty1v1_protocol::api::rewards()`; hand-written, not generated): match rewards, the
battle pass's tiers, placement XP and free track, the daily spin and its wheel, the weekly event's XP and tiers, the
quest lists and the daily bonus. The rank road's thresholds and trophy steps were already data (`progression.ron`,
datagen's `THRESHOLDS` / `xp_of`). An edit needs a rebuild of the server (and the client, which shows the numbers).

| Value | Real (source) / still inferred (why) |
|---|---|
| Match rewards: win 50 coins + 15 shards, tie 30 + 8, loss 20 + 5 | **inferred**: the end-of-match loot box's contents were `LootBoxesDataV2` (`LootBoxes`, `Pools`: no defaults); the server picked them (`lootBox/earnEndOfMatchRewards`). The scene's `MockMenuLootboxesPopup` shows "5 - 10 Coins", "3 - 5 Blueprints": a mock's placeholder, not data. `rewards.ron` `match_rewards` |
| Battle pass tier count 31 (0-30) | **real**: 31 pre-built `TierItem`s (`BattlePassScreen` `Grid` #6918) and "30 tiers of brand new amazing rewards!" (`BattlePassScreen/.../AboutPopup/Popup/Page 1/Details`, `MainMenu.unity:24641764`; string table `Popup - battle pass premium popup`: "30 tiers of amazing new prizes"). `battle_pass::TIERS`; `rewards.ron` must have 31 |
| Battle pass tier XP n x 1000 | **inferred**: `BattlePassV4.pass_list[].battle_pass.tiers[].xp`, remote, no default (the scene's "100 / 150", "2000/4000" are placeholders). `rewards.ron` `battle_pass.tiers[].xp` |
| `placement_xp` 150, 100, 90 ... 30 | **inferred**: `battle_pass.placement_xp` and `ModeInfoOverrides.OverridenBattlePassPlacementXP`, remote, no default (`_defaultModeInfoOverrides` is empty, `DEC/ModeInfo.cs:378`). `rewards.ron` `battle_pass.placement_xp` |
| Free track (spins, coins, shards) | **inferred**: `free_rewards`, remote product ids. `rewards.ron` `battle_pass.tiers[].free` |
| Seasons = calendar months | **inferred**: `start_date`/`end_date`, remote. A rule in code (`battle_pass.rs`), not a number |
| Daily spin: 1 free, 24 h | **inferred**, supported: `max_daily_spins`, `hours_to_refresh` remote (stub 0); the popup's design text "1 FREE SPIN every day" (`Canvas_DailySpinPreviewPopup.prefab:2268`). `rewards.ron` `spins` |
| The wheel's 8 slices and weights | **inferred**: the wheel was `DailySpinsConfig.product` → `LootBoxesGachaV2` (`PoolsWithWeights`), remote. The chances popup listed skins, LOL coins and gems (`Popup - daily spin preview popup` table); its "8.999994% chance" rows are placeholders. `rewards.ron` `spins.wheel` |
| Weekly event: XP 10 / 20 / 5 / 15, 10 tiers | **inferred**: `ProgressionEventsConfigV2.events[].actions`, `tiers`, remote (stub empty). `rewards.ron` `event`; the weekly schedule and champion rotation stay rules in code (`events.rs`) |
| Quests: 7 daily, 6 seasonal, targets and XP, daily bonus 300 XP | **inferred**: `challenges/getChallengesData` and `ChallengesV2.daily_bonus_rewards`, remote. `rewards.ron` `quests`. The 3 a day (the scene's `QuestItem`s) and the streak of 5 (`ChallengesStreakBonusDisplay.DEFAULT_TARGET_PROGRESS_VALUE`) were already the original's |
| Quest rotation at 00:00 UTC | **inferred**: `daily_rotation_hour`, remote (the stub's 0 is ours). A rule in code (`quests.rs`) |
| Rank thresholds 0, 25 ... 3500; trophy steps by division | **inferred**: `RankRoadV3` tiers and `RankXPGainPerGameMode.default_xp_per_rank`, remote, no defaults (`RankXPGainPerGameModeData.cs`). Data: `progression.ron` |
| Trophies never below 0 | **inferred**: the client's local road does not clamp (`DEC/UserRankRoad.cs:8-16`); the server's rule is not on disk |
| Legacy rating starts at 0 | **real**: `GeneralDataModel` ratings have no initialiser; `DEFAULT_COMPETITIVE_RATING = 0` (`DEC/GeneralDataModel.cs:10`) |
| Leaderboards: three all-time boards, top 50 | 50 is **real** (the scene's 50 rows); the boards stay **inferred** (`Leaderboards` events, remote) |

Tests keep their hand-computed numbers: the values did not change, they moved. `cargo test -p rusty1v1-data`
(`rewards.ron` loads and validates, a broken edit is refused), `-p rusty1v1-protocol` and `-p rusty1v1-backend` as
before.
