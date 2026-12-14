# Netcode: online play (Task 06), the lobby and rooms (Task 10)

An authoritative server runs `rusty1v1-sim`; clients send their commands and draw the state the
server sends back (`brainstorm.md` §1.6, §1.22). Offline Practice runs the same server room
inside the client behind an in-memory pipe, so there is one code path. Crates:
`rusty1v1-protocol` (engine-free: messages, snapshots, transports, the room and the client
session), `rusty1v1-server` (the headless binary), and the Bevy client.

## 1. What the original did, and why we don't

The original is **client-authoritative on a Photon relay** (`docs/map/network.md` §0): each client
owns and streams its own position (24 Hz, `UnreliableOnChange`, §5), the **shooter's client
computes damage and broadcasts `TakeHit`**, the **victim's client** decides death, buildings are
RPCs anyone can send, and a "master client" runs the match. Nothing is checked by a server (§10).
We keep its numbers and rules (they live in the sim) but not that trust model: the server owns
movement, hits, damage, builds, edits, deaths and the scoreboard, and a client can only say which
buttons it pressed and where it looks (`PlayerInput`). Network §17 lists what a replacement
server needs; this task covers 1 (connect, version gate, clock), 3 (one room), 6 (spawns), 8–11
(movement, shooting, building, death) and 13 (leave). The match controller (start, game length, win,
results) came in Task 08 (section 8), matchmaking and rooms in Task 10 (section 11); the backend is
later.

## 2. Transport

**WebSocket is the baseline**: it works for the native and the web client alike and passes
through Super's Cloudflare Tunnel (HTTP/WebSocket only, no raw UDP, no inbound ports). Messages
are binary WebSocket frames, one protocol message each. TCP means a lost packet stalls the
stream briefly instead of being dropped; the protocol is built for loss anyway (redundant inputs,
deltas against confirmed states, events re-sent until confirmed), so a UDP or WebTransport
transport can be added behind the same `Transport` trait (`send`, `recv`, `closed`, `close`;
never blocking) without touching the room or the session.

Crates, chosen for the fewest moving parts:

| Where | Crate | Why |
|---|---|---|
| Server and native client | `tungstenite` 0.30 (sync, `handshake` + `rustls-tls-webpki-roots`), `rustls` 0.23 with `ring` | One thread per connection pumps frames to channels (`crates/protocol/src/ws.rs`). A 2-player room needs no async runtime, so no `tokio`. The server never speaks TLS (cloudflared or nothing in front of it); the native client can dial `wss://` since Task 13 (one thread for both directions there, a TLS stream cannot be split). |
| Server, HTTP | `httparse` (already in `tungstenite`'s tree) | Since Task 13 the server also serves the web build on the same port (`--web-root`, `crates/server/src/http.rs`): it reads the request head, hands a WebSocket upgrade on `/ws` (or `/`) to `tungstenite` with the bytes already read, and answers anything else as a static file. |
| Web client | the browser's `WebSocket` via `web-sys` + `js-sys` + `wasm-bindgen` (already in Bevy's tree), `send_wrapper` | `send_wrapper` lets the single-threaded browser socket live in a Bevy resource. |
| Encoding | `postcard` 1 | Compact, serde-based, no schema files; varints keep ticks and ids small. |
| Server shutdown | `ctrlc` 3 | Ctrl-C sets a flag; the loop closes every socket. |

No game-networking framework: those pull Bevy into the server or the network layer into the
gameplay. The sim stays engine-free; the server binary has no Bevy.

## 2a. QUIC for native clients and self-hosted servers (Task 15, brainstorm 1.27)

**What the original did:** Photon's realtime UDP through Photon's cloud relays (`docs/map/network.md` §0-§1): every
client talked UDP to a relay, reliable RPCs and unreliable serialization on one connection.

**What we do:** WebSocket stays the default for every client (Super's server sits behind the Cloudflare Tunnel, which
carries HTTP/WebSocket only: no inbound ports, no UDP), and native clients default to it too
(`wss://1v1.thesupersupersigma.com/ws`, `menu::OUR_SERVER`). For **self-hosted servers**, one server binary also
listens on **QUIC** (`rusty1v1-server --udp-bind 0.0.0.0:9800`, off by default) and a native client joins with
`--connect udp://host:9800` or by typing `udp://host:9800` as the server in the settings (`docs/port/selfhost.md`).

| | |
|---|---|
| Crate | `quinn` 0.11 (`runtime-tokio`, `rustls-ring`) in `crates/protocol/src/quic.rs`; a 2-thread tokio runtime of its own, whole messages handed to the sync game loop through channels like `ws.rs` |
| Why QUIC, not `renet` + netcode tokens | TLS 1.3 built in, so any self-hoster gets encryption with no shared key between an auth server and the game server (netcode's connect tokens need one, or run unencrypted); a reliable stream and unreliable datagrams in one connection; congestion control and NAT keep-alives done; pure Rust on the `ring` the build already uses |
| Messages | the same `ClientMsg`/`ServerMsg` as over WebSocket. The control messages (`Hello`, `Welcome`, `Queued`, `Rejected`, `Bye`) go on one reliable ordered stream (`u32` length + bytes); the client's `Input` and the server's `Snapshot` go as **datagrams** when they fit (~1,200 bytes), else on the stream. Both already tolerate loss and reordering (inputs are resent until confirmed, snapshots are deltas against what the client acknowledged, events repeat until confirmed; a snapshot before the `Welcome` is ignored). The transport tells them apart by their first byte (postcard's variant index, pinned by `droppable_messages_are_recognised`) |
| Sign-in | the stream's first frame is the client's account token (`?token=` in the `udp://` address, from the profile), checked exactly like the WebSocket's (`server/src/quic.rs` → `http::identify`); the same rate limits and caps (`docs/port/backend.md` §3a) |
| Certificate | self-signed, made at every start; the client does not check it (encrypted, not authenticated: tokens are per server, so a man in the middle could only take a token for that self-hosted server). `shortcut:` in `quic.rs`: pin a fingerprint if self-hosters need it |
| Limits | 10 s idle timeout, keep-alive every 2 s, one bidirectional stream, no unidirectional ones, a client message at most 16 KiB, a token at most 256 bytes, a hello within 5 s |
| Backend | a self-hosted server's API stays HTTP on its TCP port: the client asks `http://host:<same port>/api/v1` for `udp://host:port` (`account::api_base`), so run TCP and UDP on the same port number |

Tests: `cargo test -p rusty1v1-protocol quic` (loopback both ways with the token, oversized messages and tokens
refused, and a UDP relay over real sockets with 40 ms ± 10 ms one way and 10 % loss: the stream arrives whole and in
order, most datagrams arrive, the RTT is measured), `crates/server/tests/public.rs` (a WebSocket and a QUIC client play
one match on one server and both hold the server's state; QUIC sign-in refused without or with a bad token, queued
with a good one). Measurements: §9b.

## 3. The tick, inputs and the clock

- The server steps at the sim's fixed rate, 20 Hz (`fixed_delta_time` 0.05 s).
- **Labels:** command `k` is for the step that starts at world tick `k`. The client numbers its
  commands; the server picks the one labelled with its current tick.
- **Redundancy:** every `Input` message carries every command the server has not confirmed yet
  (at most 32), so a lost message is covered by the next one if it arrives in time.
- **Late commands:** if command `k` is missing when tick `k` is stepped, the last command is
  repeated with only its held buttons (move, look, fire, aim, place); after 5 missing ticks in a
  row (250 ms: a hidden browser tab draws no frames and sends nothing, a frozen client neither)
  the player lets go of everything and only keeps its look (`HOLD_MISSING`, since v0.7.0). When `k` arrives later,
  its presses (jump, crouch, reload, slot, build, rotate, interact, edit) are applied with the
  next step: late, not lost.
- **Clock sync:** each snapshot carries `lead` = newest command held minus the tick that needed
  one. The session wants `lead >= min_lead` (0 in-process, 1 over a network, so one lost message
  is covered). Online (since v0.7.0) the client runs its own fixed-step clock at
  `Session::time_scale`: 3 % faster per tick of lead missing while any lead of the last second
  was below `min_lead` (at most 9 %), 2 % slower while all were above it, else exactly 1; extra
  commands (up to 5 at once) are only sent when commands are actually late (`lead < 0`) and one is
  skipped only when more than 4 ahead, then it waits 10 ticks to see the effect. In-process
  (offline, also with `--netsim`) the server steps with the client, so only the jumps apply. The
  bots steer the same way. No ping/pong is needed.

## 4. Snapshots and events

- After every step each client gets a **snapshot**: the whole `WorldState` (tick, RNG, avatars,
  pieces, next piece id) or, normally, a **delta** against the newest state the client confirmed
  (`ack` in its `Input`): only avatars and pieces that differ, plus removed piece ids. The server
  keeps 64 states (3.2 s) as baselines; older acks get a full snapshot. The client keeps the same
  64 and drops a delta whose baseline it lacks (a newer one follows).
- **Events** (`SimEvent`: shots, hits, damage, kills, builds, edits...) ride along: every event
  newer than the client's confirmed tick, so a lost snapshot loses none. The server keeps 10 s.
  The client takes each event once (by tick).
- **Scoreboard** (`RosterEntry`: name, skin, kills, deaths, connected) rides along when it changed
  since the confirmed tick. Only players count: Practice's dummies are targets. The skin is the
  one id the room accepted for the player ([skins.md](skins.md) §5); it is not sim state and is in no hash.

## 5. Prediction, reconciliation, interpolation

- **Prediction:** the client applies its own commands at once to a copy of the newest
  authoritative state, with the same deterministic sim (`World::set_state` + `World::step`).
  Bit for bit the same as the server, also in the browser against a native server: the sim's
  trigonometry is the `libm` crate's on every platform ([sim.md](sim.md)); look angles travel as
  exact `f32`s, so nothing needs quantising.
- **Reconciliation:** the client reads the network every frame (not only on ticks), starts again
  from the newest snapshot and replays the commands the server has not used (`label >= snapshot
  tick`); a wrong guess is gone within a round trip. A snapshot that moves the own player's
  predicted position is drawn as a correction that fades out over about 100 ms (more than 2 m, or
  a spawn: at once); on a LAN there are none (section 9).
  Since Task 18 players block each other (`sim.md` "Players block each other"): the replay meets the other players
  where the newest snapshot has them, so walking into a moving player may be corrected a round trip later.
- **Interpolation:** other players are drawn on the client's own clock, `delay` ticks behind it,
  between the two snapshots around that moment (position, yaw the short way round, pitch); never
  past the newest snapshot. The delay is fitted to how late snapshots arrived in the last 2 s
  (latest + 1 tick + a quarter tick): it grows at 10 % of a tick per tick and shrinks at 2 %, and
  when snapshots run dry the other player waits and goes on from there (the delay grows by the
  wait) instead of jumping ahead. Over 5 m between two snapshots (a respawn) is not slid across.
  Until v0.6.0 they were drawn 2 ticks behind the newest snapshot, picked on each client tick, so
  a tick without a new snapshot drew the last stretch again (a step back).
- **Events and scores come only from the server**, never from prediction: a shot's hit marker
  and damage number appear when the server confirms the hit (in-process: the same tick).
- **Offline:** `Joining::offline` puts the room in the client process (one in-memory
  connection). Each tick the client sends its command, the room steps right away and answers, and
  the client reads the snapshot: the same inputs on the same ticks as v0.5.0, so the same states
  (checked: section 8).

## 6. Joining and leaving

1. Client → `Hello { version, name, skin, mode }`: the mode the player picked in the menu (empty: the
   server's default mode, which is what `--connect` and the bots send).
2. The **lobby** (section 11) checks the protocol version, the name (trimmed, no control characters, at
   most 24 characters) and the mode (it must exist and be played online; else `Rejected` and close) and
   puts the connection in that mode's queue, answering `Queued { players, max }` whenever the queue
   changes.
3. When `max` connections wait for the same mode, they get a room of their own: the room resolves each
   skin (an id of `skins.ron`; anything else becomes the default skin, the player is not rejected), adds
   the players at the next single spawn points and answers `Welcome { version, player, mode, seed, tick }`
   and a full `Snapshot` of the world right then. The client builds the same world (`World::new` with the
   server's mode and seed and its own copy of the data pack; it must match the server's) and starts
   sending commands.
4. Leaving (closing the socket, or `Bye`): from the queue, the queue shrinks; from a room, the player's
   body is removed for good (`World::remove_player_with`: dead, never respawns, id not reused) and the
   scoreboard marks it. In a `1v1` the match goes to the other player (section 8). A room whose last
   player left closes.

## 7. Messages (`PROTOCOL_VERSION` 9)

Version 9 (Task 16): `Hello::champion` (an id of `abilities.ron`; empty = the default champion, Quick), the roster's
`champion`, `PlayerInput::ability` (slot 0 = `Ability1`/Q, 1 = `Ability2`/T), the snapshot's `Ext` `abilities` (champions,
ability slots, statuses, the abilities' own state), `SimEvent::Ability`, `DamageCause::Ability`
(`docs/port/abilities.md`).

Version 8 (Task 14): the snapshot's `Match` gained `parties` and `next_party` (a party on one team,
`docs/port/backend.md` §9.3); no message changed (signing in is the connection's, §11a).

Version 7 (Task 13): `Avatar` gained `knockback`, the snapshot's `Ext` `projectiles` (projectiles,
explosive props, platform riders, lock-ons), `SimEvent` four variants, `Target::Prop`, `DamageCause::Explosion`.

All messages are postcard-encoded enums; anything that does not decode exactly (trailing bytes
included) closes the connection. The version is checked in `Hello`/`Welcome`.

| Direction | Message | Fields |
|---|---|---|
| C → S | `Hello` | `version: u16`, `name: String`, `skin: String` (the string the original sends in `ChangeSkinsRPC`, `PlayerSkinManager.cs:361-364`), `mode: String` (since 4), `team: Option<u8>` (since 6), `pickaxe: String` (since 7), `champion: String` (since 9) |
| C → S | `Input` | `ack: Option<u64>` (newest snapshot tick held), `first: u64` (label of `inputs[0]`), `inputs: Vec<PlayerInput>` (≤ 32; `player` is ignored) |
| C → S | `Bye` | |
| S → C | `Queued` | `players: u32`, `max: u32` (since 4: the original's matchmaking screen shows them as `players/max`, `LoaderUI.UpdateRoomInfo`) |
| S → C | `Welcome` | `version: u16`, `player: u32`, `mode: String`, `seed: u64`, `tick: u64` |
| S → C | `Rejected` | `reason: String` (then the server closes) |
| S → C | `Snapshot` | `tick`, `baseline: Option<u64>` (`None` = full), `last_input: Option<u64>`, `lead: i32`, `rng`, `next_piece`, `avatar_count`, `avatars` (changed), `pieces` (new or changed), `removed` (piece ids), `events: Vec<(u64, SimEvent)>`, `roster: Option<Vec<RosterEntry>>`, `game: Option<Match>` (the match flow's state, whole every time: about 20 bytes) |

`PlayerInput`: `move_x`, `move_y`, `yaw`, `pitch` (f32), `jump`, `crouch`, `fire`, `aim`,
`reload`, `place`, `rotate`, `interact` (bool), `slot: Option<u8>`, `build: Option<BuildingType>`,
`edit: Option<u32>`, `clear_builds` (bool, since 6: Party's host button), `ability: Option<u8>` (since 9).

Version 2 (Task 08): `Snapshot::game` and `PlayerInput::rematch`, and the match events in `SimEvent`.
Version 4 (Task 10): `Hello::mode`, `Queued`; `PlayerInput::rematch`, `Match::rematch`, `Match::wins` and
`SimEvent::RematchAsked` are gone (one match per room, section 11).
Version 6 (Task 12): `PlayerInput::clear_builds`, `Hello::team` (the lobby's team pick), `Match::chosen`.

## 8. Modes

Default: **`1v1`**, the original's match (`modes.ron`: NormalMap, 2 players, building and weapons, no
zone or loot, `respawn_on_death: false`, `LastPlayersStanding`, 100 s). The match flow runs in the sim
([sim.md](sim.md), "Match flow"), so the room only steps it and the clients see it through snapshots and
events: the 3 s start with nobody able to act (both players are there from the start: the lobby opens a
room only when it is full), then a kill, a leaver or the 100 s limit (a tie) ends the match, and the
result screen follows 2.5 s later. **The room plays one match**: "Play again" on the result screen closes
the connection and queues again (section 11), as the original leaves its room and matchmakes again
(`MatchResultScreen.PlayAgainPressed`, `Connector.cs:404-414`, `docs/port/ui.md` §2). Until v0.9.0 both
players stayed and pressed Enter for a rematch in place, and the room counted wins (`brainstorm.md`
§1.23). The server logs `event=match_waiting|match_starting|match_started|match_ended` (`winners`, `tie`,
`timed_out`) with the room's number.

`--mode Practice` keeps the old Practice rules with 2 players: respawn after 2 s at a random single spawn,
no fall damage, unlimited ammo and materials, and Practice's 5 static dummies only offline. It is an
offline mode, so the lobby only accepts it when it is the server's default (`--mode`), for testing. Since
Task 11 every online mode runs the match flow on its own map, with its win condition, teams, scores and
zone ([sim.md](sim.md) "Match flow", [modes-plan.md](modes-plan.md)); the menus offer the wave-1 modes.

## 9. Measured (tsss-server, 2× Xeon E5620)

Release build, server bound to localhost, 2026-12-05; CPU and smoothness rows updated 2026-12-07
(v0.7.0).

| What | Value |
|---|---|
| Bandwidth, server → client | 7.1–13.0 KB/s per client while two players play (`event=stats`, 10 s windows; about 350–650 B per snapshot at 20 Hz: both avatars move every tick, pieces only when they change). Client → server: one `Input` per tick, about 30–50 B per command, all unconfirmed ones resent |
| Room step (sim step + snapshots + encoding) | 0.1–0.2 % of the tick budget (`busy_percent`; `--tick-log` `step_us` 9–100 µs) |
| Server process CPU, two real clients | v0.7.0: 0.8 % of one core (40 s run, two Xvfb clients); v0.6.0: 4.8 % (same run), the WebSocket threads polled every 1 ms |
| Server process CPU, idle | v0.7.0: 0.27 % of one core (60 s); v0.6.0: 1.25 % (60 s; 1.6 % over 619 s on 2026-12-05) |
| Server process CPU, two bots (in-process clients) | v0.7.0: 1.5 % of one core; v0.6.0: 8.9 % (60 s) |
| Tick timing | every tick 50 ms apart within the log's 1 ms resolution, before and after |
| Prediction on a LAN | 0 of 1191 snapshots mispredicted (two Xvfb clients, 30 s, v0.7.0) |
| Clients under Xvfb + lavapipe | 1–5 fps (software GPU); they still keep up with the server's clock, catching up several ticks per frame |

For comparison, the original streams about 2.4 KB/s per moving player **(inferred)**
(`docs/map/network.md` §11), but it sends no world state at all: every client keeps its own.
Deltas could shrink a lot (avatars are sent whole when anything in them changes); not needed at
this size.

Checked on this machine: the in-process loopback gives the same state hash as `simcli` and as
v0.5.1 on `box_1x1`, `practice_basics` and `doors`; all 10 Practice scenarios hash the same in
`simcli` before and after (the 2 Arena ones changed only because Arena no longer has dummies).
`cargo test`: `crates/protocol/tests/loopback.rs` (two bots in-process, without and with
`latency=80ms,jitter=20ms,loss=2%`) and `crates/server/tests/online.rs` (real server, two bots
over localhost WebSockets, a third turned away) both end with every client holding the server's
exact state, the same pieces and scoreboard, its own player within 5 cm.

## 9c. Performance pass (Task 18, tsss-server, 2026-12-11)

Release builds; the box (2× Xeon E5620, 16 threads, no AVX) was shared with five other builds, load average 20–35
throughout, so the absolute times are pessimistic and the before/after pairs were run back to back. "Before" is
`8d84bcb`, "after" this pass. No game behaviour changed: all 26 `simcli` scenario hashes, the pinned hashes in
`crates/sim/tests/projectile.rs` and the bytes each room sends per tick are identical.

**One room's server work per tick** (`cargo run --release -p rusty1v1-protocol --example roombench -- <mode> <humans>
<ticks>`: one `Host` with scripted players over in-memory connections, lock-step; times each `Host::tick`, which is
read + step + snapshots + encoding, the server thread's work for that room):

| Room (2400 ticks) | before: mean / p99 / max | after: mean / p99 / max | share of one core at 20 Hz |
|---|---|---|---|
| `1v1`, 2 players | 38 µs / 62 µs / 12 ms | 34 µs / 61 µs / 0.3 ms | 0.08 % → 0.07 % |
| `GrandBattleRoyale`, 1 player + 15 bots | 8.3 ms / 33 ms / 126 ms (3 ticks over 50 ms) | 2.3 ms / 7.2 ms / 16 ms (none) | 16.5 % → 4.6 % |
| `Zombies`, 1 player (+ waves) | 53 µs / 140 µs / 0.2 ms | 52 µs / 114 µs / 0.2 ms | 0.11 % → 0.10 % |
| `Practice`, 2 players + dummies | 57 µs / 130 µs / 0.3 ms | 47 µs / 88 µs / 0.2 ms | 0.11 % → 0.09 % |
| Opening a `GrandBattleRoyale` room (`Room::new`) | ~270 ms | ~13 ms | (on the tick thread: every room waited) |

**Rooms per core.** All rooms tick on the server's one game thread, so a tick is late when their sum passes 50 ms.
By the means: ~6 Battle Royale rooms with bots before (and its 33 ms p99 and 126 ms spikes made late ticks with one
room), ~20 after (~12 keeping room for a p99 tick); 1v1 and Zombies rooms cost well under 0.1 ms, so hundreds fit
and the network threads, not the tick, are the limit. A real server with `--mode GrandBattleRoyale --max-players 1
--bots 8` (8 rooms of 16, scripted clients over localhost WebSockets competing for the same cores) logged 678
`tick_overrun`s in 70 s before and 227 after (most when the box's load peaked); `busy_percent` 86–98 % before, 50–84 %
after. Opening rooms stalled every room: 15 BR rooms opening in one tick took 40 s of that tick on the loaded box
(both runs; the load test's "after" server predates the `projectile::init` fix, which takes a room's opening from ~270
to ~13 ms in `roombench`).

What was slow, and what changed (each the same result, only fewer things tested):

| Where | Before | Change |
|---|---|---|
| BR bots aiming (`World::look_to` → `camera_at`: ~9 camera rigs per shot, 4 rays each, each ray against all ~430 map solids and ~960 builds) | 67 % of a BR tick | `camera_at` picks the solids whose box comes within the camera's reach of its pivot once, for its four rays (`collide::box_near`, with a margin for a mesh hit's slack) |
| Supply crates (`items::crates`) cloned the map's crate list with its loot lists every tick | 0.56 ms a tick | read by index; a crate's loot is cloned when it drops |
| A destroyed build's support check (`check_support`): every pair of ~1000 pieces, and every unheld piece against every map solid | 25 ms per destroyed build | pieces sorted by their box's low x (only a run is tested), the map's boxes worked out once (`ground_test`) |
| Each BR brain parsed `bots.ron` (68 KB) | 95 ms first tick | parsed once (`brbots::file()`, a `OnceLock`) |
| The bots' pickaxe-reach test against every build; shot rays (`cast`) against every map solid | | pre-checked by box (`World::shapes_near`, `collide::ray_may_hit`) |
| `projectile::init`: every map solid against every collider of every explosive prop | ~255 ms per BR world | the prop's own colliders picked once |

The same `camera_at` serves the client every frame: the native client on lavapipe in a BR room drew 356 ms frames on
average before and 252 ms after (`client.md`, "Performance").

## 9b. WebSocket vs QUIC (Task 15, tsss-server, 2026-12-09)

Two scripted players (`protocol::bot`, a builder and a shooter) on one local `rusty1v1-server --udp-bind` in Practice,
20 s per case, through relays on this machine: a UDP relay that delays (40 ms ± 10 ms one way) and drops (5 %), and a
TCP relay that delays (40 ms one way). TCP never drops: loss on a real link shows as head-of-line stalls while TCP
retransmits, **modelled** here as a 250 ms pause of the whole stream on 5 % of the chunks (an estimate of a
retransmission timeout, not a measured TCP). Columns: snapshots taken per second; message bytes per second (the
protocol's, before WebSocket/QUIC framing); the gap between the newest command sent and the newest snapshot, in 50 ms
ticks (one round trip plus the server's input buffer: what prediction must cover); the longest pause between two
snapshots; whether the client ended holding a server state. Scratch program: `target/t15meas` (not committed).

| case | client | snapshots/s | in B/s | out B/s | cmd→snapshot gap mean (ticks) | p95 | longest snapshot pause (ms) | ended on server state |
|---|---|---|---|---|---|---|---|---|
| WS direct | a | 20.0 | 7345 | 1859 | 2.61 | 3 | 106 | true |
| WS direct | b | 20.0 | 7075 | 1642 | 2.29 | 3 | 100 | true |
| QUIC direct | a | 20.0 | 7211 | 1609 | 2.23 | 3 | 105 | true |
| QUIC direct | b | 20.0 | 7224 | 1555 | 2.15 | 3 | 121 | true |
| WS 40ms one way | a | 20.0 | 8056 | 2748 | 3.95 | 4 | 94 | true |
| WS 40ms one way | b | 20.0 | 8056 | 2744 | 3.94 | 4 | 94 | true |
| QUIC 40ms±10 one way | a | 20.0 | 8067 | 2703 | 3.87 | 4 | 100 | true |
| QUIC 40ms±10 one way | b | 20.0 | 8106 | 2732 | 3.92 | 4 | 97 | true |
| WS 40ms + stalls (model of 5% loss) | a | 19.8 | 8332 | 5689 | 8.32 | 12 | 324 | true |
| WS 40ms + stalls (model of 5% loss) | b | 19.8 | 8428 | 5588 | 8.22 | 12 | 306 | true |
| QUIC 40ms±10 + 5% loss | a | 19.2 | 7715 | 3091 | 4.45 | 5 | 145 | true |
| QUIC 40ms±10 + 5% loss | b | 19.0 | 7698 | 3013 | 4.33 | 5 | 150 | true |

What it says: on a clean link the two are the same (same messages, same rate; QUIC's datagrams arrive in the same
ticks). With loss, QUIC drops a lost snapshot or input and the next one carries on (gap +0.5 tick, longest pause
~150 ms, ~4 % fewer snapshots), while TCP holds everything behind the lost packet (in the model: gap doubled, pauses
over 300 ms, and the client sends ~2× the input bytes because unconfirmed commands pile up and are resent). That is
why native clients on a self-hosted server can choose UDP; through Super's tunnel WebSocket is the only option and
plays well on good links. Handshake: QUIC 1 round trip (TLS 1.3 included); WebSocket over TCP 2 (`ws://`), 3–4 with
TLS (`wss://`).

**Two native Linux clients over QUIC** (`target/release/rusty1v1 --server udp://… --auto …`, `xvfb-run`, software
rendering at ~5 fps), Step C of Task 15: against `rusty1v1-server --udp-bind --db` directly, both signed in as guests
over HTTP and joined over QUIC (`peer="udp:127.0.0.1" account=Some(1)`), played the `1v1` to its result (results
written), and Play again matched them into a new room. Through a UDP relay with 30 ms one way and 5 % loss
(`target/t15udp/relay.py`, scratch): the match played to its result; `session-report` of one client: 0 of 175
snapshots disagreed with the prediction, 19.8 snapshots/s, 12 server ticks never arrived (the lost datagrams, ~4 %),
3 late commands once playing.

## 9a. Smoothness pass (Task 07, v0.7.0)

The first play test (2026-12-06, web build, two tabs of one browser, home LAN) stuttered and
rubber-banded. What changed on the network side, and why (all measured; the full table of causes
is in [client.md](client.md), "Smoothness pass"):

- **Other players** move on the client's clock with an adaptive delay (section 5): this was the
  rubber-banding (headless harness, 80±20 ms and 2 % loss: 58 steps back and 35 pops in 6 s
  before, none after; real run on two Xvfb clients: speed spread 43 % → 2 %).
- **Clock**: smooth time scaling instead of bursts of extra commands and skipped ones (section 3):
  each burst drew the own player a tick ahead in one frame, each skip stood it still for one.
- **Prediction** is exact across platforms (`libm`; section 5).
- **Silent clients**: after 250 ms without commands the server lets go of the player's keys
  (section 3), so a hidden tab no longer runs on for the other player.
- **Server I/O**: blocking reads, a writer thread per connection that waits on its channel, and a
  main loop that sleeps until the next tick (`ws.rs`, `rusty1v1-server`): no 1 ms polling.
- **Tools**: the F3 overlay, session recordings and `tools/session-report` ([client.md](client.md)).

## 10. How to run

```sh
# Server on this machine (localhost only), two scripted bots, a log line per tick:
cd ~/rusty1v1LOL && cargo run --release -p rusty1v1-server -- --bots 2 --tick-log
# Offline Practice with a simulated network, to feel prediction:
cd ~/rusty1v1LOL && dist/linux/rusty1v1 --netsim latency=80ms,jitter=20ms,loss=2%
# Tests (in-process, real localhost WebSockets):
cd ~/rusty1v1LOL && cargo test -p rusty1v1-protocol -p rusty1v1-server
```

Server flags: `--bind` (default `127.0.0.1:9800`), `--mode` (default `1v1`), `--seed`,
`--max-players` (players every room holds; default: each mode's `MaxPlayers`), `--tick-log`, `--bots N`, `--data <dir>`,
`--web-root <dir>` (Task 13: also serve the web build on the same port; the game is on `/ws`). Logs are `key=value`
lines on stderr (`event=listening|http|connect|join|match_waiting|match_starting|match_started|build|
kill|match_ended|disconnect|stats|shutdown`; `http` only for page loads and errors, not every asset); `stats` every
10 s gives bytes per second and the share of time spent stepping. SIGTERM stops it as cleanly as Ctrl-C (systemd).

### Play a 1v1 (over Tailscale)

Super's tsss-server is on the tailnet as `<tailnet-ip>`. Start the server bound to that
address only (never `0.0.0.0` or a public address):

```sh
cd ~/rusty1v1LOL && cargo run --release -p rusty1v1-server -- --bind <tailnet-ip>:9800
```

Each player, on a machine signed in to the same tailnet, with a client build (`tools/build-linux.sh`
on Linux; Windows and macOS builds as in [client.md](client.md)):

```sh
cd ~/rusty1v1LOL && dist/linux/rusty1v1 --connect ws://<tailnet-ip>:9800 --name Super
```

```sh
cd ~/rusty1v1LOL && dist/linux/rusty1v1 --connect ws://<tailnet-ip>:9800 --name Friend
```

Both clients must be the same version as the server (same protocol and data pack; a different
protocol is refused with a message).

Web client, served by the game server itself to the tailnet (it carries the game's assets: never forward
the port to the internet):

```sh
cd ~/rusty1v1LOL && tools/build-web.sh && target/release/rusty1v1-server --bind <tailnet-ip>:9800 --web-root dist/web
```

then open `http://<tailnet-ip>:9800/`: the page plays on `ws://<tailnet-ip>:9800/ws` by itself
(`?connect=ws://...&name=Super` skips the menus).
Hold Tab for the scoreboard. A third player waits in the queue for an opponent. Stop the server
with Ctrl-C.

### Playing from outside the tailnet: the Cloudflare Tunnel (Task 13)

Ready since v0.13.0, set up by Super ([deploy.md](deploy.md)): `https://1v1.<domain>` behind Cloudflare Access, the
tunnel into `rusty1v1-server --web-root dist/web` (a systemd user service, `tools/systemd/rusty1v1.service`). One port
serves the page and the game; the page derives `wss://<host>/ws` from `https://<host>` (`menu::page_server`), and
Access's cookie covers the WebSocket on the same hostname. The native client speaks `wss://` too, but Access would need a
service token for it (not done): web only through the tunnel. Rehearsed locally without Cloudflare: `node
tools/web-smoke.mjs --only flow-tls` (two pages over `https`/`wss` through a local TLS endpoint).

## 11. Lobby, matchmaking and rooms (Task 10)

The original matchmakes through Photon (join or create a room of the selected mode, wait until it is
full, `GameModeConnector`, `GameStarter`) or the Unity Matchmaker for some modes (`docs/map/backend.md`
§10); "Play again" leaves the room, goes back to the main menu and matchmakes again. The server here does
the same job itself (`crates/protocol/src/lobby.rs`, run by `rusty1v1-server`):

* **One connection per match.** A client connects, says `Hello` with its mode and waits in that mode's
  queue (`Queued { players, max }`, the loader's `1/2`). Cancel closes the connection.
* **Matching** (Task 11). A mode's queue becomes a room when it holds the mode's `MaxPlayers`, or at least
  its `MinPlayers` once its oldest connection has waited `MaxWaitTimeUntilAutostart` (15-20 s;
  `InGameGameStarter`: a room starts full, or with enough players when the autostart time passed). The
  oldest connections get the room (seed = `--seed` + the room's number) and are welcomed into it at once;
  the match waits for exactly the players the room opened with (`Room::expect_players`). `--max-players
  <n>` gives every mode rooms of `n` instead (testing). Teams are assigned when the match starts
  (`sim::game::Match::assign_teams`, `TeamUtils`).
* **Matching by rating** (Task 15, B2; details and citations: `docs/port/backend.md` §9.5). A signed-in connection
  carries its trophies (`Signed::rating`, read from the backend when it connects; 0 without an account), the
  original's matchmaking rating (`GameModeConnector.GetUserRating`). A competitive mode, or a `PhotonRanked` one
  with at least `LowPopulation` (100) connections, matches by rating (`ShouldUseRank`): each waiting player or party,
  oldest first, is a room with a window around its rating, `InitialRange` (10) widened every `RangeIncreaseTime` s
  by cycle × `RangeIncreaseFactor` (6000) / connections, × `HardIncreaseFactor` (6) from
  `MaxWaitTimeBeforeHardIncrease` (8 s) (`lobby::rating_window`); another unit fits when either one's window holds
  the other's rating. Room sizes, the autostart wait, parties and bots are as above. Every other mode (and every
  mode with fewer than 100 connected, unless competitive) fills first come as before. The original's Elo/OpenSkill
  is not ported (never shown, its rule is not on disk; §9.5 there).
* **Friendly battles** (Task 20; `docs/port/backend.md` §9.3). A signed-in connection also carries its queued
  party's friendly battle level (`Signed::friendly`, read from the backend, the leader's choice). A room opened for a
  party in a custom game plays every champion at that level (`PhotonUtils.IsFriendlyBattle`, `PlayerChampion.Awake`);
  in any other mode it is ignored. No message changed: the setting travels over the HTTP API, never in a `Hello`.
* **Rooms side by side.** Every room steps at 20 Hz in the server's loop; a room whose players have all
  left closes (the last 8 closed rooms are kept for the log and the tests). Logs: `event=connect`,
  `queued` (`mode`, `waiting`), `room_opened` (`room`, `mode`, `players`), `join`, `match_*`, `kill`,
  `build`, `left_room`, `room_closed`, `disconnect`, `stats` (`rooms`, `connections`).
* **Leaving.** From the queue: the queue shrinks. From a room before or during the match: the other player
  wins (section 8). After the match: the room just loses the player; empty, it closes.
* **Play again** is a new connection in the queue a second after the result screen
  (`Connector.WaitAndPlayAgain`), so two players who both press it are matched again (into a new room) if
  nobody else is waiting; Continue goes back to the menu without queueing.
* Protocol 5 (Task 11): snapshots carry the match's teams and scores, the zone (`sim::zone::Zone`) and
  Clash rounds (`sim::clash::Clash`), whole (they are small).
* Tests (`cargo test -p rusty1v1-protocol lobby`): a `2v2` queue waits for 4 and its room gets teams; a
  `FFA_Normal` queue of 2 starts after the autostart wait; two in the queue get a room and a third waits; four
  get two rooms that both step, and an emptied room closes while the other plays on; a leaver loses in a
  room and leaves the queue before one; Play again is a new connection matched again into a fresh room;
  bad hellos (unknown mode, an offline mode, an empty name) are turned away. `crates/server/tests/online.rs`
  plays a 1v1 through the lobby over real WebSockets, a third client waiting in the queue.

## 11a. Signed-in players and results (Task 14)

With a backend (`rusty1v1-server --db`, `docs/port/backend.md`) the WebSocket upgrade is signed in like the API:
Cloudflare Access's `Cf-Access-Jwt-Assertion` (checked, §3 there) or, on a LAN server with `--dev-accounts`,
`/ws?token=<guest token>`; with any way of signing in configured an upgrade without a valid one gets `401`. The
lobby (`Lobby::add_signed`) plays a signed-in connection under its account's display name (the hello is rewritten),
refuses one without a name, keeps each room's `(player, account)` pairs, and the first tick a room's match has an
outcome it reports a `MatchRecord` (`LobbyReport::results`) with the original's result rules (`protocol::api`). The
server writes it into the backend on the lobby thread (`event=results`). The protocol itself is unchanged (still 7):
identity is the connection's, not a message.

## 12. Bots and wave 2 (Task 12)

* The room runs the bots' brains (`sim::bot`) before every step and feeds them the step's events; bots are players
  of the world (`World::bots`, in the state), so every client knows them and predicts them like other players. A
  room of an `IsBRBotsMode` mode counts its bots among the players its match waits for and adds them once its
  humans are in (`Room::fill_bots`): offline (`BotsPracticeMatch`, `Showdown_Offline`...) 15, online the free places
  of `MaxPlayers` (bot names "Bot N", the default skin: **inferred**, the original's `NicknamesGenerator` list is
  not data we can commit). Zombies have no roster row.
* Snapshots carry the new state (`World::items`, `bots`, the families' states) whole in `Snapshot::ext`, only when it
  changed since the baseline.
* Protocol 6 (this task): `PlayerInput::clear_builds`, `drop_weapon`, `Hello::team`, `Match::chosen`, the avatar's
  dive and channel state (Battle Royale), `Snapshot::ext`.
* `rusty1v1-server --bots N`'s scripted players also go for the ball and the tags in LOL Ball and DogTags.
* Known: the BR waiting platform is removed from `Config::static_solids` at run time; a client that rolls back past
  that tick predicts without it (a small, short mismatch, **inferred** harmless).

