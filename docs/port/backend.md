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
| `POST /party/play`, `/party/cancel` | `{mode}`, `{}` | the leader's Play (`HandlePartyPlayButton`: "Too many players!" over `MaxPlayersForParty`; a custom game needs `MinPlayers`..`MaxPlayers`, "Not enough players!") and the leader's Cancel |

Every answer is the caller's `Social` (`rusty1v1_protocol::api::social`); nothing in it is a login or an email.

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
* **Not on disk:** `FriendsSettings.MaxFriends` (remote config): 100 **(inferred)**.
* **Left out:** the Recent tab's list (`friends/recentPlayers`: no history is kept; the tab shows "No Recent
  Players"), invite links and tokens (`friends/add`, `friends/token`: mobile only), copying/pasting ids (no clipboard),
  party rooms for offline modes (the leader plays them alone), friendly battle settings, Discord presence, the party's
  3D characters in the lobby (their names show where they stand).
* **Screenshots** (`ignored/screenshots/task14/social/`, four native clients on one server, `--auto`): Party Up, a
  friend request sent (toast) and received (the friends button's badge, the Invites tab), the friend online with
  "Invite", the party invite popup, the leader's and the member's lobby (code, Leave, names), the member menu (KICK),
  the party of two queued as 2/4, and both in one 2v2 match facing the two strangers.

