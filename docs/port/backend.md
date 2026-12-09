# Our backend (Task 14)

Accounts, profiles, stats and progression for rusty1v1LOL, in place of JustPlay's cloud functions. Decision:
brainstorm 1.26. The original's backend is mapped in [`docs/map/backend.md`](../map/backend.md) (cited below as
`map §n`); `DEC/` = `ignored/decompiled/1v1/`. Guesses are marked **(inferred)**.

## 1. In one page

* **Same port, same process.** `rusty1v1-server --db <file>` answers JSON under `/api/v1/...` next to the page and
  the game (`/ws`); the crate is `rusty1v1-backend` (sync, one SQLite connection behind a lock, no async runtime: a
  handful of friends). No backend (`--db` unset) = the game as before.
* **Who you are:** behind the Cloudflare Tunnel, Cloudflare Access's signed JWT (§3); on a LAN/tailnet server with
  `--dev-accounts`, a guest token kept on the device. The game's WebSocket is signed in the same way, and a
  signed-in player plays under the account's display name, whatever the client says.
* **What is stored:** an account id, the Access email **only as the login key** (never shown or returned), the display
  name, what the player wears, their settings, the stats (and, with Part C, progression). No analytics, no IPs.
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
| `rating/updateMMR`, `rating/guestMMR` (Elo 1000, OpenSkill) | matchmaking rating | not ported: the lobby matches by mode only (Task 10); open question |
| `rankRoad/*`, `trophyRoad/*`, `challenges/*` | progression | Part C (§9) |
| `friends/*`, Photon Chat | friends, party | Part C (§9) |
| `product/*`, `lootBox/*`, `dailySpins/*`, `battlePass/buyPremium`, Steam/Xsolla payments | store, gacha, real money | **out** (brainstorm 1.26) |
| `analytics`, Playtika PSF, AppsFlyer, ads (`map §11-12`) | telemetry, offers, ads | **out** |
| `remoteConfig/fetch` (26 documents, values not on disk, `map §7`) | live balance | not needed: our data is `data/original` |
| `ageGate/*`, `player/setAccountForDeletion`, `reports/*` | compliance, moderation | out (private, friends only); deleting an account = a row (§6) |

## 3. Identity

**Behind the tunnel (Cloudflare Access).** Access sits in front of the whole hostname (`docs/port/deploy.md` §3) and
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

**LAN/tailnet (`--dev-accounts`, off by default).** `POST /api/v1/guest` makes an account and returns a random
256-bit token; the database keeps only its SHA-256 (`guest:<hex>`). The client keeps the token in its local profile,
one per server (`Profile::guest_tokens`), and sends it as `Authorization: Bearer` (API) or `?token=` (WebSocket: a
browser cannot set headers on one). Never turn this on behind the tunnel: anyone through Access could make guests.

**The game.** With any way of signing in configured, the WebSocket upgrade needs a valid identity (else `401`), and
the lobby refuses a hello from an account without a name ("choose a display name first"). A signed-in player's hello
is rewritten with the account's name (`lobby.rs`), so names on the scoreboard are the unique ones.

## 4. Display names

`PUT /me/name`: the game's `clean_name` (no control characters, trimmed, at most 24 characters), then the original's
`ProfanityHandler.CheckForProfanity` (`DEC/ProfanityHandler.cs`, symbols `0→o @→a !→i 9→g` from `MainMenu.unity`,
lowercase, every listed word replaced by `*`; a masked name is **kept masked**, as the original did), then unique
regardless of case (`409` "that name is taken"). The word list is the original's TextAsset
(`base-list-of-bad-words_text-file_2018_07_30.txt`), read from a path at start (`--profanity`; a mount in the
container), not committed. The first login asks for a name (the name screen, `EnterNameScreen`); the PC original
took the Steam nickname and never opened that screen (`docs/port/ui.md` §2). Name-change rules: §9.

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

The local profile file stays the device's cache (and the offline profile).

## 6. Storage

One SQLite file (`--db`, `/data/rusty1v1.sqlite` in the container; `rusqlite` with SQLite compiled in). Named
migrations (`db.rs`, table `migrations`): each runs once in its own transaction; a released one is never edited. Core
table `accounts(id, login UNIQUE, name UNIQUE NOCASE, created, imported, cosmetics JSON, settings JSON, stats JSON)`.
**Backup** = a copy of the file while no match is ending (or with the app stopped): `deploy.md` §5. Deleting an
account: `sqlite3 rusty1v1.sqlite "DELETE FROM accounts WHERE name = 'X'"` (with the app stopped).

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
| `POST /guest` | anyone, `--dev-accounts` only | → `{token}` |
| `GET /me` | signed in | → `Me {id, name, cosmetics, settings, stats, imported}` |
| `PUT /me/name` | signed in | `{name}` → `Me`; `400` empty, `409` taken |
| `PUT /me/profile` | signed in | `{cosmetics, settings}` → `Me`; `400` unknown item; other fields ignored |
| `POST /me/import` | signed in, once | `{name?, cosmetics, settings}` → `Me`; `409` the second time |

Errors are `{"error": "..."}` with `400`/`401`/`404`/`409`/`500`. Types: `rusty1v1_protocol::api`. A breaking
change gets `/api/v2` beside it.

**Live things (party invites, friends online) are polled**, not pushed over a second WebSocket: the menus ask a small
endpoint every few seconds (§9). Deliberate: one code path for the browser and the native client over plain HTTP,
no long-lived connection to keep alive through Access; a few friends polling every 2–3 s is nothing for the server.
(The prompt suggested WebSocket messages; pushback recorded here and in the Task 14 report.)

## 9. Features (Task 14, Part C)

Filled in by Part C: progression (trophies, trophy road, rank road), quests, friends and party, the profile and stats
screens.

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
Logout button (off in the scene), "Copy user id" (`DebugInfo`; an internal number), the equipped skin's portrait.

**Renaming** (`ProfilePanelHandler.StartEditName` / `OnEndNameEdit`): the pencil opens the panel's input field over the
name, filled with it; Enter, a click elsewhere or leaving the screen ends the edit, Escape restores the old text, an
empty one changes nothing (`Connector.OnPlayerNameChanged` skips it). Signed in it goes to `PUT /me/name`; a refusal
(taken, `409`) opens the name screen with the server's reason (as since Part B, inferred: the original's names were not
unique and a failed `player/nickname` was only logged). Offline the device's name changes (inferred; the original's
`EditName` button needed a login). **12 characters**: every name field of the original has `m_CharacterLimit: 12`
(`EnterNameScreen` #60747, `ProfilePanel`s #24617, #57523) and `TruncateName` cuts a longer nickname
(`DEC/ProfilePanelHandler.cs:197-204`), so the client's name fields stop at 12, shown names are cut to 12, and
`PUT /me/name` cuts to 12 before the filter and the uniqueness check (replaces §4's 24). A name typed on the name screen while the first sign-in is under way is sent once signed in (before, the
import's answer replaced it with none and the screen asked again). No cooldown or change limit:
the original's client has none (the server's `player/nickname` is not on disk).
