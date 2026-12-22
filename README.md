# rusty1v1LOL — 1v1.LOL rewritten in Rust

**rusty1v1LOL** is an open-source rewrite of **1v1.LOL** (JustPlay.LOL), the third-person shoot-and-build game, in
**Rust**. It aims to be a 1:1 copy of the original's PC build (Unity 2022.3): the same movement, weapons, building and
editing, modes, champions, menus and progression. Every rule is ported from the original game and cites where it came
from.

It runs natively on Linux, Windows and macOS, and in the browser through WebAssembly: the site is
**[1v1.thesupersupersigma.com](https://1v1.thesupersupersigma.com)**, the game itself at
**[/play/app/](https://1v1.thesupersupersigma.com/play/app/)**. <sub>im not buying a domain for this</sub>

Community, questions and bug reports: the **[Discord](https://discord.gg/trvtVNWzaf)**.

---

## Download and play

**Browser:** play at **[1v1.thesupersupersigma.com/play/app/](https://1v1.thesupersupersigma.com/play/app/)**. You get a guest account
straight away. To play it on another device, **sign in with Google, Discord or GitHub** (Profile → Account), or save
the **recovery code** from your profile. We keep only which provider and its user id for you: see the
[privacy page](https://1v1.thesupersupersigma.com/privacy/).

**Linux, Windows, macOS**
1. Get the newest package for your system from the **[Releases page](https://github.com/thesupersupersigma/rusty1v1LOL/releases)**
   (Linux x64 and ARM64, Windows x64 and ARM64, macOS for Intel and Apple Silicon in one; `SHA256SUMS.txt` to check
   the download) and unpack it somewhere you can write to.
2. Run **`rusty1v1`** (`rusty1v1.exe` on Windows). It plays on the public server by default; the lobby's
   **Join server** button picks another one. Run `rusty1v1 --help` for the options.
3. **The first start sets itself up.** The packages carry nothing from the original game, so on its first start the
   game finds 1v1.LOL on your computer (the free Steam build; if it is somewhere else, choose its folder) and makes its
   data, art and sounds from it: one button, about 10 to 30 minutes and 7.5 GB of space while it runs, no terminal. Your
   copy of the game is only read. Settings → **Game files** runs it again, or saves the files as
   a zip to skip this on another computer of yours (keep it to yourself: it is the original game's art). Servers:
   `rusty1v1-server --setup <the game's folder>` ([docs/port/selfhost.md](docs/port/selfhost.md)).

---

## What works

| Area | Status |
|---|---|
| **Modes** | **73 of the original's 85 modes**: 1v1, Box Fights, Build Fights, Zone Wars, Battle Royale with bots, Clash, LOL Ball, Dog Tags, Zombies, Farm, the aim trainer, weapon test and the tutorials, on 24 maps. The other 12 have no scene in the build or were dead code. |
| **Combat** | The original's weapons, armor, healing, projectiles, scopes, recoil and aim, from the game's own data. Downed and revive in Battle Royale. |
| **Building** | Walls, floors, ramps and roofs on the original's grid, editing, doors, destructible scene builds, and the original's preview, health fade, break and edit visuals. |
| **Characters** | The original's character, 104 animations and its animator with masks, aim IK, 27 skins in 11 packs with their effects, pickaxes, emotes and stickers; hits land on the original's own colliders, which move with the animation on the server too. |
| **Champions** | 11 champions and all 26 abilities with their sounds and particle effects, passives from level 3, upgrades with earned shards and coins. |
| **Online** | Our own authoritative server instead of Photon: WebSocket and QUIC, client prediction and reconciliation, rooms, parties, friends, matchmaking by trophies, guest accounts with recovery codes, sign-in with Google, Discord and GitHub. |
| **Progression** | Trophies and the rank road, quests, the LOL Pass free track, daily spins, loot boxes, leaderboards, events and news. Everything is earned by playing; nothing is for sale. |
| **Graphics** | Each map's own sun, sky and shadows, the zone wall's and BR platform's shaders, every weapon's muzzle flashes, tracers, impacts and explosions from its prefab, the railgun's charge and the Tesla Cannon's lightning; High quality natively, Low in the browser, as the original. |
| **UI** | The original's menus, HUD and result screens, converted 1:1 from its scene trees, with the crosshair spread, kill feed, HUD effects and their particles, the Victory/Defeat transition; friendly battles in parties. |
| **Sound and input** | The original's sounds, music and UI sounds with its voice limits and pitch variation; keyboard and mouse, and gamepads in game and in the menus. |

Not planned: anything bought with money or ads (gems, the premium pass, ad rewards), and touch controls (dead code in
the PC build). The full list of every system and its status is [docs/port/parity.md](docs/port/parity.md).

---

## How it's verified

rusty1v1LOL is ported from the original game, not remade from memory.

- **Mapped first:** `docs/map/` describes how the original works, from its decompiled code and its scenes, with the
  source file and line for each rule. Each port note in `docs/port/` cites the same way, and marks a guess as
  **(inferred)**.
- **Data from the game itself:** `tools/gen-data.sh` makes `data/original/` from the game's files (`tools/datagen` is
  its last step), and `datagen --check` fails if it's stale.
- **One simulation, everywhere:** all gameplay rules live in an engine-free crate (`rusty1v1-sim`) that the server,
  the client and offline play share. It's deterministic; scenario tests pin its results bit for bit.
- **Netcode:** two real clients play full matches over WebSocket and QUIC against a local server in the tests, with
  zero mispredicted snapshots.
- **Browser:** a headless-Chromium smoke test boots the web build and plays offline, online, in a party and through
  the menus.

---

## Roadmap

- **Done (v0.20.0):** every system of the original this project's build server can test is ported
  ([parity.md](docs/port/parity.md): 87 of 119 rows 1:1, the rest inferred from remote config, not planned, or
  waiting for real hardware).
- **Done (v0.22.0):** `tools/gen-data.sh` makes the data and the art from any copy of the game, without Unity;
  hitboxes follow the animation; the HUD's particles, the railgun's charge and the Tesla Cannon's lightning.
- **Next:** the real-GPU pass (a Mac with a GPU: shadows, effects, sound, a pad); then **v1.0.0**, the full game 1:1;
  then everything free: no currencies, rank skins by rank only.
- **Later:** crossovers with the other Rust rewrites.

---

## Host your own server

Anyone can run a server: one program, `rusty1v1-server`, one port (TCP and optionally UDP 9800), no game art needed.
It's in every release package and has a Docker setup. See [docs/port/selfhost.md](docs/port/selfhost.md).

---

## Build from source

Rust stable (the toolchain in `rust-toolchain.toml` installs itself):

```
git clone https://github.com/thesupersupersigma/rusty1v1LOL
cd rusty1v1LOL
cargo build --release -p rusty1v1-client -p rusty1v1-server
cargo test --workspace
tools/gen-data.sh --game <your 1v1.LOL install folder>
```

Without the game data the build and the tests still work: the tests that need it are ignored and say so. The last line
makes the data and the art from your own copy of the game, the same on every computer; `tools/gen-data.sh --help` lists
what it needs (Rust and a .NET SDK), downloads and writes, and
[docs/port/datapack.md](docs/port/datapack.md) has the steps for Linux, macOS and Windows.

The web build is `tools/build-web.sh`, the site around it (`site/`, the landing page) `tools/build-site.sh`, the release packages `tools/package.sh <target>`. How to play, the command line
and the controls: [docs/port/client.md](docs/port/client.md). Releases and CI: [docs/port/ci.md](docs/port/ci.md). Adding a game
mode of your own in a separate binary (offline): [docs/port/external-modes.md](docs/port/external-modes.md).

| Path | What |
|---|---|
| `crates/sim` | The engine-free, authoritative game rules |
| `crates/client` | The Bevy client: menus, modes, rendering, sound, input |
| `crates/protocol`, `crates/server`, `crates/backend` | Network protocol, the game server, accounts and progression |
| `crates/data`, `data/` | Typed game data and the RON data pack (`data/original/` is made locally, not in git) |
| `tools/` | Data generation, asset checks, the character bake, scenario runner, build and deploy scripts |
| `docs/map/`, `docs/port/` | How the original works, and how each part was ported |

---

## Contributing and community

Pull requests are welcome. Questions, bugs and ideas: the **[Discord](https://discord.gg/trvtVNWzaf)**, or GitHub
issues.

rusty1v1LOL is a hobby project, so updates come in bursts. Much of the code is written with AI help (Claude), and every
port is checked against the original game rather than trusted.

---

## License

GPL-3.0-or-later for the game, MIT OR Apache-2.0 for the small standalone parts. Details in
[LICENSING.md](LICENSING.md).

*1v1.LOL is a trademark of its owners. rusty1v1LOL is an independent fan project.*
