# Netcode: online step 1 (Task 06)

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
(movement, shooting, building, death) and 13 (leave). Matchmaking and the backend are later
tasks; the match controller (start, game length, win, results) came in Task 08 (section 8).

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
| Server and native client | `tungstenite` 0.30 (sync, `handshake` feature only) | One thread per connection pumps frames to channels (`crates/protocol/src/ws.rs`). A 2-player room needs no async runtime, so no `tokio`; no TLS needed on the tailnet. |
| Web client | the browser's `WebSocket` via `web-sys` + `js-sys` + `wasm-bindgen` (already in Bevy's tree), `send_wrapper` | `send_wrapper` lets the single-threaded browser socket live in a Bevy resource. |
| Encoding | `postcard` 1 | Compact, serde-based, no schema files; varints keep ticks and ids small. |
| Server shutdown | `ctrlc` 3 | Ctrl-C sets a flag; the loop closes every socket. |

No game-networking framework: those pull Bevy into the server or the network layer into the
gameplay. The sim stays engine-free; the server binary has no Bevy.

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

1. Client → `Hello { version, name, skin }`.
2. Server checks the protocol version, the player limit and the name (trimmed, no control
   characters, at most 24 characters; else `Rejected` and close), resolves the skin (an id of
   `skins.ron`; anything else becomes the default skin, the player is not
   rejected), adds a player at the next
   single spawn point, and answers `Welcome { version, player, mode, seed, tick }` and a full
   `Snapshot` of the world right now. The client builds the same world (`World::new` with the
   server's mode and seed and its own copy of the data pack; it must match the server's) and
   starts sending commands.
3. Leaving (closing the socket, or `Bye`): the player's body is removed for good
   (`World::remove_player_with`: dead, never respawns, id not reused), the scoreboard marks it. In a
   `1v1` the match goes to the other player (section 8).

## 7. Messages (`PROTOCOL_VERSION` 3)

All messages are postcard-encoded enums; anything that does not decode exactly (trailing bytes
included) closes the connection. The version is checked in `Hello`/`Welcome`.

| Direction | Message | Fields |
|---|---|---|
| C → S | `Hello` | `version: u16`, `name: String`, `skin: String` (the string the original sends in `ChangeSkinsRPC`, `PlayerSkinManager.cs:361-364`) |
| C → S | `Input` | `ack: Option<u64>` (newest snapshot tick held), `first: u64` (label of `inputs[0]`), `inputs: Vec<PlayerInput>` (≤ 32; `player` is ignored) |
| C → S | `Bye` | |
| S → C | `Welcome` | `version: u16`, `player: u32`, `mode: String`, `seed: u64`, `tick: u64` |
| S → C | `Rejected` | `reason: String` (then the server closes) |
| S → C | `Snapshot` | `tick`, `baseline: Option<u64>` (`None` = full), `last_input: Option<u64>`, `lead: i32`, `rng`, `next_piece`, `avatar_count`, `avatars` (changed), `pieces` (new or changed), `removed` (piece ids), `events: Vec<(u64, SimEvent)>`, `roster: Option<Vec<RosterEntry>>`, `game: Option<Match>` (the match flow's state, whole every time: about 20 bytes) |

`PlayerInput`: `move_x`, `move_y`, `yaw`, `pitch` (f32), `jump`, `crouch`, `fire`, `aim`,
`reload`, `place`, `rotate`, `interact`, `rematch` (bool), `slot: Option<u8>`,
`build: Option<BuildingType>`, `edit: Option<u32>`.

Version 2 (Task 08): `Snapshot::game` and `PlayerInput::rematch`, and the match events in
`SimEvent`. `rematch` is a press: a late command's press is applied with the next step, like a jump.

## 8. Modes

Default since Task 08: **`1v1`**, the original's match (`modes.ron`: NormalMap, 2 players,
building and weapons, no zone or loot, `respawn_on_death: false`, `LastPlayersStanding`, 100 s).
The match flow runs in the sim ([sim.md](sim.md), "Match flow"), so the server only steps it and
the clients see it through snapshots and events: waiting for the second player, 3 s with nobody
able to act, then a kill, a leaver or the 100 s limit (a tie) ends the match, the result screen
follows 2.5 s later, and when both players press **Enter** the next match starts in place (builds
removed, both back at their spawns with fresh health, armor and weapons; our addition: the original
requeues). A player leaving hands the match to the other; a new player joining a waiting room or a
finished match starts a fresh one. The server logs `event=match_waiting|match_starting|
match_started|match_ended` (`winners`, `tie`, `timed_out`); `--bots` press rematch by themselves.

`--mode Practice` keeps the old Practice rules with 2 players: respawn after 2 s at a random
single spawn, no fall damage, unlimited ammo and materials, and Practice's 5 static dummies only
offline. Other online modes without a last-player-standing solo win condition (`FFA_Normal`, team
modes, Clash) run without a match flow, as before.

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
`--max-players` (default 2), `--tick-log`, `--bots N`, `--data <dir>`. Logs are `key=value`
lines on stderr (`event=listening|connect|join|match_waiting|match_starting|match_started|build|
kill|match_ended|disconnect|stats|shutdown`); `stats` every
10 s gives bytes per second and the share of time spent stepping.

### Play a 1v1 (over Tailscale)

Super's tsss-server is on the tailnet as `100.101.174.125`. Start the server bound to that
address only (never `0.0.0.0` or a public address):

```sh
cd ~/rusty1v1LOL && cargo run --release -p rusty1v1-server -- --bind 100.101.174.125:9800
```

Each player, on a machine signed in to the same tailnet, with a client build (`tools/build-linux.sh`
on Linux; Windows and macOS builds as in [client.md](client.md)):

```sh
cd ~/rusty1v1LOL && dist/linux/rusty1v1 --connect ws://100.101.174.125:9800 --name Super
```

```sh
cd ~/rusty1v1LOL && dist/linux/rusty1v1 --connect ws://100.101.174.125:9800 --name Friend
```

Both clients must be the same version as the server (same protocol and data pack; a different
protocol is refused with a message).

Web client, served from tsss-server to the tailnet (it carries the game's assets: never forward
the port to the internet):

```sh
cd ~/rusty1v1LOL && tools/build-web.sh && tools/serve-web.sh
```

then open `http://100.101.174.125:8787/?connect=ws://100.101.174.125:9800&name=Super`.
Hold Tab for the scoreboard. A third player is turned away (`--max-players 2`). Stop the server
with Ctrl-C.

### Not done yet: playing from outside the tailnet

Through Super's Cloudflare Tunnel: the tunnel would forward `wss://<host>/` (WebSocket over
HTTPS) to `ws://127.0.0.1:9800` on tsss-server, behind a Cloudflare Access policy so only invited
accounts reach it, and the server keeps binding to localhost. The web client can then connect to
`wss://...` as is; the native client cannot yet (no TLS in its `tungstenite` build: add the
`rustls-tls-webpki-roots` feature), and Access would need a service token or a browser login
for native clients. Not configured in this task.
