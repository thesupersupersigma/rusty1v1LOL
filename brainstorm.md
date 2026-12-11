# rusty1v1LOL — Brainstorm & Design Doc

> A private revival of 1v1.LOL (JustPlay.LOL's Unity shoot-and-build game) rewritten
> in Rust: an engine-free shared sim, a Bevy client and an authoritative Rust server
> replacing Photon. Same method as rustyAC (decompile → map → port → verify), but the
> original is a Unity **Mono** build, so the "decompile" is near-original C#.
>
> This doc is a living record. Nothing gets deleted: ideas move between sections as
> decisions get made, with a date. The change log stays brief: about 3 sentences per
> day, no per-commit logging.

Last updated: 2026-12-11

---

## ROADMAP (read this first, updated 2026-12-09)

A plan, not set in stone. Task numbers ahead are rough; each phase may take more
tasks than listed. Versions: `v0.N.0` = after task N, side quests and fixes take the
patch number (`v0.2.1`, `v0.5.2`...), `v1.0.0` = the revival is fully done (see 1.11).

**Where we are (2026-12-11):** Tasks 01–17 done on tsss-server (1.19), latest tag **v0.17.0** (to deploy:
`docs/port/deploy.md` §13, then §1a for every update). Task 17: **the backend's remaining screens and earned
progression** (1.30): a wallet of earned LOL coins, tokens, champion shards and spins (`docs/port/backend.md` §10);
champions level up with the original's Upgrade at its real costs and play at the account's level, and wear only their
own skins (old accounts migrated); the LOL Pass (free track) and daily spins (§11); news banners from
`/storage/rusty1v1/news.json`, leaderboards and a weekly event (§12); the 26 abilities' sounds, particle effects and
models (`docs/port/abilities.md` §6); radial cooldown rings, Royal Decree's soldiers block players; an admin command
for moderation on the host (`deploy.md` §11). Protocol 9 (unchanged).
Earlier: Task 16 (v0.16.0): champions and the 26 abilities, the champion screens, safe publishing to
`/storage/rusty1v1/web`, the original's hidden Elo/OpenSkill rebuilt, a new recovery code, party members in the lobby.
Earlier: Task 15 (v0.15.0): Task 15: the play-test-5 bugs fixed (`docs/port/bugs.md`), public-safe guest accounts with a
recovery code and rate limits, QUIC for self-hosted servers (`docs/port/selfhost.md`), matchmaking by trophies like the
original (`docs/port/backend.md` §9.5).
Earlier: Tasks 01–14, **v0.14.0**.
The game opens in **the original's menus** (`docs/port/ui.md`) and plays **73 of the 85 modes** (`docs/port/modes-plan.md`
§5; the other 12 have no scene in the build or are dead code). Protocol 8. **Deployed as a Coolify Docker Compose app**
(`deploy/`, `docs/port/deploy.md`): one container, one port for the page, the game (`/ws`), our backend (`/api/v1`) and
`/healthz`; the web build and the name filter's word list are read-only bind mounts, the database is
`/storage/rusty1v1/rusty1v1.sqlite`. **Our backend** (1.26, `docs/port/backend.md`): accounts from Cloudflare Access
(or LAN guests with `--dev-accounts`), unique display names, the profile on the server (imported once from the device),
stats, trophies and the rank road, daily/seasonal quests, friends and parties that queue together, all written by the
game server; the Profile, Trophy Road, Quests, Friends and Party Up screens. Offline play keeps the local profile.
**Play test 5 (2026-12-09, v0.14.0):** deployed through Coolify at `https://1v1.thesupersupersigma.com`, multiplayer
works over the tunnel, but "the game is SO buggy" (`docs/port/bugs.md`). The site is **public, without Cloudflare
Access** (1.28). Task 15 (playtest fixes, native UDP + self-hosting, rating and matchmaking) is done (v0.15.0); Super
redeploys, then play test 6. Next: Task 16 (champions & abilities).
Still open: the Windows build on real Windows, Violet's own three clips (optional).

### Phase 1: first playable — Practice, offline (Tasks 01–06)
| Task | What you get | State |
|---|---|---|
| 01 | Map of the original game (`docs/map/`) | ✅ v0.1.0 |
| 02 | Cargo workspace, RON data pack, Practice map, assets copied to `ignored/assets/` | ✅ v0.2.0 |
| 02.1 | This doc replaces CLAUDE.md, semver tags, LF line endings | ✅ v0.2.1 |
| 03 | `rusty1v1-sim` core: movement, health/armor, fall damage, respawn, hitscan, building lattice; `simcli` | ✅ v0.3.0 |
| 04 | Bevy client shell: Practice arena, controller, third-person camera, input, capsule player | ✅ v0.4.0 |
| 04.1 | GitHub Actions release builds for every platform (patch release v0.4.1) | ✅ v0.4.1 |
| 05 | **Feel pass:** camera collision, shots from the camera, doors + real edit/roof/ramp collision, aim zoom, recoil, map bounds (1.21) | ✅ v0.5.0 |
| ~~06~~ | **Real character:** headless Unity bake → GLB with skeleton + clips; real character model and animations in the client (1.17) | → re-scoped 2026-12-04: headless bake ruled out; split into 06a and 06b |
| 06a | **Bake kit:** Unity mini-project with a one-click bake script, bake output → GLB converter (1.17), planned as v0.5.1 | ✅ v0.5.1 (the bake itself waits for Super) |
| ~~06b~~ | **Real character in the client:** the model and animations from the baked GLB, planned as v0.6.0 | → renumbered 2026-12-04: now Task 07 (v0.7.0) |
| 06 | **Animator masks + online step 1:** the layer masks recovered from the build; `rusty1v1-protocol`, in-process loopback with prediction, a dedicated server two clients can join (1.22) | ✅ v0.6.0 |
| ~~07~~ | **Real character in the client:** the model and animations from the baked GLB, with the recovered masks (1.17) | → renumbered 2026-12-06: now Task 09 |
| 07 | **Smoothness pass:** F3 debug overlay, session recorder and `session-report`, then the causes of the jerky first play test fixed and measured | ✅ v0.7.0 |
| ~~08~~ | **Round flow:** the real `1v1` mode with rounds, score and restart | → merged 2026-12-07: part of the new 08 |
| ~~09~~ | **Real character in the client:** the model and animations from the baked GLB, with the recovered masks (1.17); after Super's Unity bake | → merged 2026-12-07: part of the new 08 (the bake is done) |
| 08 | **Real character + round flow (merged, Super's request):** the baked `PolyPlayer` with its animator in the client, the real `1v1` mode with its match flow, the offline web page fixed | ✅ v0.8.0 |
| ~~05~~ | Weapons in the client: hitscan, falloff, headshots, ammo/reload, pickaxe, dummies | → re-scoped 2026-12-04: Task 04 covered most of it; the rest is in the new 05 |
| ~~06~~ | Building and edit mode in the client | → re-scoped 2026-12-04: Task 04 covered most of it; the rest is in the new 05 |
| ~~07~~ | Animation, models, HUD, audio | → re-scoped 2026-12-04: character and animations are the new 06; Task 04 added a plain HUD and sounds |

### Phase 2: online 1v1 (Tasks 06–08, 09+)
| Task | What you get | State |
|---|---|---|
| ~~07+~~ | **Online:** local loopback + `rusty1v1-protocol`, then a dedicated server + rooms/matchmaking for 1v1 on tsss-server | → renumbered 2026-12-04: step 1 is Task 06, the rest 08+ |
| ~~08+~~ | **Online, continued:** dedicated-server polish, rooms/matchmaking, more modes online | → renumbered 2026-12-06: the round flow is Task 08, the rest 10+ |
| ~~10+~~ | **Online, continued:** dedicated-server polish, rooms/matchmaking, more modes online | → renumbered 2026-12-07: 08 and 09 merged, now 09+ |
| ~~09+~~ | **Online, continued:** dedicated-server polish, rooms/matchmaking, more modes online | → re-planned 2026-12-07 after play test 3: split into the rows below; rooms and matchmaking come with Task 10's "Play again" flow |
| 09 | **Skins + character polish:** every player skin (the plain default one too) on the shared rig, aim IK, mirrored crouch clips, toon shading, weapon grips | ✅ v0.9.0 |
| 10 | **UI and menus ported 1:1**, with the original result screen, win counting and "Play again" flow (replaces our in-place rematch, 1.23) | ✅ v0.10.0 |
| ~~11+~~ | **More modes:** Box Fight, Zone Wars, then zone, loot and bots for Battle Royale | → re-planned 2026-12-08 after play test 4: rows below |
| 11 | **Game modes, wave 1** (shared core + three families by subagents, `docs/port/modes-plan.md`): *Arena* (1v1_Competitive, 1v1_Custom, 2v2-4v4, Teams_2v2, FFA_Normal, FreeForAll, Deathmatch_Custom, Arena, Party), *Box* (the 7 Box Fight modes, the 4 Clash Box modes with rounds), *Zone* (BattleRoyale, _Custom, _Teams_2v2, Teams_2v2_Competitive, Zone Wars on Cubes, Zone_Custom) | ✅ v0.11.0 |
| 12 | **Game modes, wave 2:** Battle Royale (loot, crates, inventory, dive/glide, waiting platform, 4-phase zone, **bots**), Clash on its own maps, CityMap Zone Wars, Farm, LOL Ball, DogTags, Zombies, AimTrainer, WeaponTest, tutorials; leftovers of wave 1 (`modes-plan.md` §5) | ✅ v0.12.0 |
| 13 | **Tunnel readiness + wave-3 gaps:** one port for the web build and the WebSocket (`--web-root`, `/ws`), the client finds its server from the page (`wss://` behind HTTPS), lazy skin loading, a systemd user unit and `docs/port/deploy.md` for the Cloudflare Tunnel behind Access; then downed/revive (BR team modes), scene builds and explosive props, convex mesh colliders, projectile/explosive weapons, WeaponTest's platform and barrels, LongTutorial's house, LOL Ball's pickup spawners, the BR result at death, bot names/skins/emotes, the locker's leftovers (`modes-plan.md` §5) | ✅ v0.13.0 |
| – | **Super:** deploy in Coolify, then the friends play test over the Cloudflare Tunnel behind Access (`docs/port/deploy.md`) | after Task 14 (moved 2026-12-09: deploy through Coolify first) |
| 14 | **Coolify deploy + our backend:** the server as a Coolify Docker Compose app (1.20), then accounts/profiles on tsss-server (replacing the local profile), stats, trophies / trophy road / rank road, quests, friends + party, as the original (earned progression only; no real-money purchases; 1.26) | ✅ v0.14.0 |
| – | **Super:** play test 5 over the tunnel (public site, 1.28): "very buggy", `docs/port/bugs.md` | ✅ 2026-12-09 |
| 15 | **Playtest fixes, native UDP + self-hosting, rating & matchmaking:** the play-test-5 bugs, public-safe accounts without Access (device guests + recovery code, rate limits), an optional encrypted UDP transport (QUIC) for self-hosted servers next to the WebSocket, anyone can host the server, the original's rating and rating-based matchmaking (1.27, 1.28) | ✅ v0.15.0 |
| 16 | **Champions & abilities:** the 26 abilities, champions screens, loadouts, the rest of the locker (pickaxes, emotes, stickers if not done in 13); safe publishing of the web build, the original's online rating researched and rebuilt, a new recovery code (1.29) | ✅ v0.16.0 |
| 17 | **Remaining screens** the backend unlocks (battle pass, daily spins, news, leaderboards, events) with earned currency only; champion levels and their own skins 1:1, ability sounds and effects, an admin command (1.30) | ✅ v0.17.0 |
| 18 | **Platform pass:** real Windows/macOS/Chromebook testing, performance on real GPUs, controller support if the original had it | planned |
| – | **v1.0.0**: the full game ported 1:1 (1.11) | after Task 18 |
| ~~08~~ | Local server loopback + `rusty1v1-protocol` (online becomes a transport swap) | → re-scoped 2026-12-04: part of 07+ |
| ~~09~~ | Dedicated server + rooms/matchmaking for 1v1 on tsss-server | → re-scoped 2026-12-04: part of 07+ |

### Phase 3: everything else (after online)
Backend (profile/config stub, then Axum), more modes (Clash/BoxFight, zones and loot,
bots, LOL Ball, Zombies), browser build. Order per `docs/map/README.md` §5.

---

## 0. The Core Framing (read this first)

1v1.LOL is a third-person shooter where you shoot and build walls, floors, ramps and
roofs. The Steam build (app 2305790) is Unity 2022.3.53f1, **Mono**, URP. It splits
into four parts, and each is handled differently:

| Part | What it is | What we do |
|---|---|---|
| Unity engine (`UnityPlayer.dll`) | Generic engine, not JustPlay's code | Don't decompile; replace with Bevy |
| Game code (`1v1.dll`, 4,294 types) | Near-original C# via ILSpy | Map, then port the rules to Rust |
| Assets | Scenes, prefabs, meshes, audio | AssetRipper; numbers → RON, art stays local |
| Multiplayer + backend | Photon PUN 2 + JustPlay's cloud-function REST API | Our own authoritative server and backend |

Facts from Task 01 that shape everything: the original is **client-authoritative**
(each player's PC decides hits and deaths); all 85 modes are one scene template plus a
settings table; every weapon, building and mode number is on disk; offline Practice
needs no backend at all.

Core tension: a 1:1 port of observable behaviour (numbers, rules, feel), **not** a
bit-exact port like rustyAC — Unity's PhysX and animation system aren't being ported,
so "same" is verified against the documented values, not an oracle.

Second tension: interest may fade, so small visible wins come first (Practice before
online, capsule before real models).

---

## 1. Accepted Decisions

### 1.1 Context — 2026-11-11
**Decision: private hobby revival; nothing published.** Game downloaded via Steam.
Private GitHub repo `thesupersupersigma/rusty1v1LOL`. Project folder
`C:\Users\thesupersupersigma\Desktop\project5\rusty1v1LOL`.
- Update (2026-11-30): the project now lives at `~/rusty1v1LOL` on tsss-server; see 1.19.

### 1.2 Full rewrite in Rust, same as rustyAC — 2026-11-11
**Decision: rewrite the game in Rust rather than patch or reuse the Unity client.**
- Faster alternative on record: keep the original client and point it at our own
  Photon-compatible server (weeks, not months). Rejected, see 3.

### 1.3 Engine: Bevy — 2026-11-11
**Decision: Bevy for the client.** Its wgpu backend covers DX12/Vulkan/Metal and
WebGPU (a browser build could run on the Chromebook), ECS fits Unity's component
model, and it opens up modding. There's no game-side renderer to port (rendering lives
inside Unity's URP), so rustyAC's D3D11-port approach doesn't apply.

### 1.4 Decompile path: ILSpy + AssetRipper, no Ghidra — 2026-11-11
**Decision: Mono build → `ilspycmd` project dumps; AssetRipper for assets.**
- `ignored/decompiled/` = ILSpy projects of `1v1.dll`, `Assembly-CSharp`,
  `1v1.DevSettings`, `Lol.OneVsOne.Helpers`, `Assembly-CSharp-firstpass`.
- `ignored/ripped/unity/` = AssetRipper "Unity Project" export (YAML for mapping);
  `ignored/ripped/primary/` = "Primary Content" export (glTF/PNG/audio for the client).
- Beebyte Obfuscator's attribute DLL ships, but names are not obfuscated.
- Burst code (`lib_burst_generated.dll`) is URP-only; no gameplay needs Ghidra (Task 01).
- No ILSpy MCP: Claude Code reads the dumped `.cs` files directly (faster, no tool-cap cost).

### 1.5 Repo layout and what's committed — 2026-11-11, updated 2026-11-12
**Decision:**
- Gitignored: `ignored/` (game, rips, decompiled, `re/`, `assets/`), `prompts/`,
  `tools/AssetRipper_*/`, `tools/ILSpy_*/`, `target/`.
- `.gitattributes` pins LF everywhere (2026-11-12): `datagen --check` and the RON
  round-trip tests are byte-exact, and Windows CRLF conversion would break them on a
  fresh clone.

### 1.6 Server model: authoritative — 2026-11-12
**Decision (Task 01's recommendation, adopted): build the sim authoritative from day
one.** All rules live in an engine-free crate shared by client and server; offline
modes run the same sim behind an in-process loopback. Reproduce the original's
numbers and hit rules, not its client-authoritative trust model.

### 1.7 Workspace crates — 2026-11-12
**Decision:** `rusty1v1-data` (structs + RON), `rusty1v1-sim` (rules), `datagen`,
`assetcheck` now; later `rusty1v1-assets`, `rusty1v1-protocol`, `rusty1v1-client`
(Bevy), `rusty1v1-server`, `rusty1v1-backend` (Axum). See `docs/map/README.md` §3.

### 1.8 Data is moddable RON; game-derived split — 2026-11-12
**Decision:**
- Runtime data lives in human-editable RON files, not Rust constants or Unity YAML.
- `data/original/` = numbers only, derived from the game, committed. Regenerated by
  `cargo run -p datagen` (`--check` verifies).
- `ignored/assets/` = art/audio/meshes, never committed.
- No decompiled C# in committed files. If the repo ever goes public, dropping
  `data/original/` and swapping assets is the whole job.
- Update (2026-12-04): collision meshes for build pieces are allowed in `data/original/`;
  render meshes, textures, animation and audio still never go in git. (Super chose to keep
  them.)

### 1.9 First playable: Practice — 2026-11-12
**Decision: mode `Practice` (scene `Maps/NormalMap`), offline, one player, plus static
dummies borrowed from `AimTrainer`.** Exercises movement, camera, weapons, health,
building and edit with no map art, loot, zone, AI or backend.

### 1.10 Workflow: prompts, commits and tags — 2026-11-12
**Decision: Claude Code runs git and leaves clean commits plus a release tag; Super
only runs `git push --follow-tags`.**
- Prompts live in `prompts/NN_name.md` (gitignored), started with:
  `Read prompts/NN_name.md and follow every instruction in it exactly, including all
  of its rules, then reply in the format it asks for at the end.`
- **Every prompt must tell Claude Code to read this section first**, because Claude
  Code auto-loads `CLAUDE.md` but not `brainstorm.md`.
- Start of session: `git status`; never commit changes it didn't make (list them).
- Commit per logical step that builds and passes tests; stage explicit paths; check
  nothing from `ignored/` or `prompts/` and no secrets get in.
- Messages: Conventional Commits, `type(scope): summary`, imperative, ≤72 chars,
  optional plain-English body.
- **Never** in a commit or tag: links to a Claude session or claude.ai, "Generated with
  Claude Code", `Co-Authored-By` trailers, the user's real name.
- **Release, at the end of each task** (same as rustyAC): bump
  `[workspace.package] version` in `Cargo.toml` (and `Cargo.lock`) in a commit
  `chore(release): vX.Y.Z`, then an **annotated** tag on that commit:
  `git tag -a vX.Y.Z -m "rusty1v1LOL vX.Y.Z: <short summary>"`.
  Annotated is required: `git push --follow-tags` skips lightweight tags. Never move,
  delete or recreate an existing tag; stop and report instead.
- **Never:** push, pull, fetch, change remotes, `--force`, `reset --hard`, `rebase`,
  `commit --amend`, `git config`, `git clean`, deleting branches/tags, history rewrites.
  Work on `master`.
- Final report lists every commit (short hash + subject) and the tag.
- Every handoff states: model, effort, subagents (and limit), new vs same session.
- Update (2026-11-12): the first version of this (same day) lived in `CLAUDE.md` and
  tagged `task-01`/`task-02`. Super asked for rustyAC's way instead: rules in this doc,
  semver tags. `task-NN` tags were replaced by `v0.1.0`/`v0.2.0`; see 3.

### 1.11 Versioning — 2026-11-12
**Decision: like rustyAC.** `v0.N.0` after task N; fixes and side quests bump the patch
(`v0.2.1`); `v1.0.0` when the revival is fully done (definition: see 4).
- `v0.1.0` and `v0.2.0` were retagged onto the existing Task 01/02 commits, so their
  `Cargo.toml` still says 0.1.0; the release-commit rule starts at `v0.2.1`.
- Update (2026-11-12): **`v1.0.0` = the full game ported 1:1** (Super's answer): all 85
  modes, bots, HUD/menus, online play and a backend for accounts/progression. "1:1" means
  the same observable behaviour and numbers (see 0), not bit-exact Unity physics.

### 1.12 Identity and licensing — 2026-11-11
**Decision:** never the user's real name anywhere; credit/author = `thesupersupersigma`
(lowercase). Crates: `authors = ["thesupersupersigma"]`, `publish = false`, no license
field until decided (see 4).

### 1.13 Rules for every agent session — 2026-11-11
**Decision:** `ignored/` is read-only except folders a prompt allows; never launch the
original game or contact JustPlay, Playtika, Photon, Steam, Twitch or any live
endpoint; no toolchain or system-package installs (crates via cargo are fine); mark
guesses **(inferred)**; cite `docs/map/*` for game values; run tests/clippy before
claiming they pass; final reports start with a plain-English summary.
- Update (2026-12-04): installing the Rust toolchain pinned in `rust-toolchain.toml` via
  rustup is allowed (it's the project's own pin), nothing else system-wide.

### 1.14 Coordinates — 2026-11-12 (Task 02)
**Decision:** spatial data is stored already converted to Bevy (Unity is left-handed
Y-up; mirror Z). Measured: AssetRipper's GLBs are mirrored along X, so the loader puts
each GLB scene under `Quat::from_rotation_y(PI)`; whether that holds for skinned meshes
is **(inferred)**. Details: `docs/port/coordinates.md`.
- Update (2026-12-05): measured on the skinned player body and its skeleton (Task 06a):
  the same X mirror, so the character GLB takes the same fix. Sampled animations stay
  **(inferred)** until the bake has run.

### 1.15 Where things run — 2026-11-11
**Decision:** decompiling, exporting and Claude Code tasks on Super's Windows PC
(space freed 2026-11-11). tsss-server is available for heavy builds (cross-compile to
`x86_64-pc-windows-gnu`) and will host the game server later.
- Update (2026-11-30): work moved to tsss-server, Linux-first; see 1.19.

### 1.16 Starting loadout: the classic kit — 2026-11-12
**Decision: `loadouts_enabled = false`.** Practice starts with pickaxe + shotgun + AR +
sniper, the original client's default when no remote config arrives. Pickaxe + 9mm + SCAR
(`loadouts_enabled = true`) stays one RON edit away (`data/original/modes.ron`). Was in 2.

### 1.17 Animations come from the game's own clips, baked in Unity — 2026-11-12
**Decision:** the 104 player clips are Unity humanoid muscle curves, not bone rotations.
Plan: open the AssetRipper project in Unity 2022.3 and export baked GLB/FBX clips in
Task 07; placeholders until then. Rejected: our own muscle→bone converter (see 3). Was in 2.
- Update (2026-12-04): try the bake **headless on tsss-server** (Unity Editor for Linux in
  batch mode, free Personal license) before needing the PC or Mac; moved earlier, to Task 06.
- Update (2026-12-04): headless bake ruled out: a Unity Personal licence can only be
  activated by logging into the Unity Hub GUI. Instead the server prepares a bake kit,
  Super runs the bake once by hand in the Unity editor on the MacBook or the Windows PC,
  and the server converts the output (Task 06a).
- Update (2026-12-05): Super bakes on his Windows PC on 2026-12-05; the server-side
  remote-desktop route is not needed. The animator's per-layer body masks, which the rip
  lost, are investigated in Task 06 (`docs/port/character.md`, "Animator masks").
- Update (2026-12-07): **the bake is done**: Super ran it on 2026-12-06 on the Windows PC, and
  `tools/charbake` converted it into `ignored/assets/player/character.glb` (16.4 MB: 2 meshes,
  1 skin, 65 joints, 104 animations, 7,387 frames; `--validate` OK). Used from Task 08 on.

### 1.18 `r#None` in RON stays — 2026-11-12
**Decision:** keep `r#None`, RON's spelling of enum variants named `None`. Cosmetic only.

### 1.19 Linux-first on tsss-server — 2026-11-30
**Decision:** the project moved to `~/rusty1v1LOL` on tsss-server (Ubuntu 22.04, 2× Xeon
E5620, no AVX, no GPU, no display). Sim, server and data tasks run headless there. The
Bevy client needs a machine with a display and GPU: macOS on the MacBook works natively,
Windows gets tested at the end. The Windows tool folders (`tools/AssetRipper_*`,
`tools/ILSpy_*`) stay in `tools/`. No `target-cpu=native` or AVX-specific code.
- Update (2026-12-04): the client is also built and smoke-tested on the server, under
  Xvfb with a software GPU; see 1.20.

### 1.20 Build targets — 2026-12-04
**Decision: one codebase.**
- Linux x86_64: built and smoke-tested on tsss-server under Xvfb with a software GPU.
- Web (wasm + WebGL2): built on the server; the output is a static folder of
  html/js/wasm/assets that Super hosts privately.
- Windows x86_64: cross-compiled on the server with mingw.
- macOS: built on the Intel MacBook; universal build via CI.
- ARM (Linux arm64, macOS Apple Silicon, Windows arm64): via CI in Task 04.1.
- The web build is never public: it ships the original game's assets.
- Update (2026-12-09): **deploy via Coolify** (Super's decision): the server runs as a Coolify *Docker Compose*
  resource like Super's other services, reached through Coolify's Traefik and the `cloudflared` container on the
  `coolify` network, behind Cloudflare Access; the image has no game art, the web build and data come in as
  read-only bind mounts (`deploy/`, `docs/port/deploy.md`). The systemd unit + ufw rule of Task 13 (never
  applied) stay documented only as an alternative.
- Update (2026-12-09, play test 5): **the site is public, without Cloudflare Access** (Super's decision). He accepts
  that the web build serves the original game's assets publicly; "never public" above no longer holds for the
  deployed web build. Everything the server exposes must be safe for the open internet (1.28).

### 1.21 Match the original's feel where it differs today — 2026-12-04
**Decision (answers to Task 04's open questions, Super agreed):** camera collision; shots
fired from the camera like the original (changes one sim rule); real doors and real
roof/ramp/edit collision. → Task 05. Today's differences: `docs/port/client.md`.

### 1.22 Networking transport — 2026-12-05 (Task 06)
**Decision: WebSocket first, behind a transport trait; the server runs the sim, clients send
commands.** Details: `docs/port/netcode.md`.
- WebSocket works for the native and the web client and through Super's Cloudflare Tunnel (HTTP/
  WebSocket only, no raw UDP, no inbound ports). UDP over the tailnet or WebTransport can come
  later behind the same `Transport` trait; the protocol already tolerates loss.
- 20 Hz authoritative server; clients send labelled input commands with redundancy; the server
  sends full or delta snapshots against the client's confirmed state, plus `SimEvent`s and the
  scoreboard until confirmed. Client-side prediction with replay for the local player,
  interpolation (100 ms) for the others; clock sync from the server's "lead" report.
- Crates: `tungstenite` (sync, a thread per connection; no `tokio` for a 2-player room),
  the browser's `WebSocket` via `web-sys`, `postcard` with a protocol version in the handshake.
  No networking framework: no Bevy in the server, no gameplay in the network layer.
- Offline Practice runs the same room in-process over an in-memory pipe (one code path), with a
  `--netsim` option to try latency, jitter and loss locally.
- Not the original's model: Photon relay with client-authoritative movement, damage and death
  (`docs/map/network.md` §0); we keep its numbers, not its trust.

### 1.23 Match flow: the original 1v1, with a rematch in place — 2026-12-07 (Task 08)
**Decision: port `GameManager`'s state machine with the last-player-standing win condition into the
sim; keep both players in the room between matches.** The original `1v1` is a single round (a kill,
a leaver or 100 s end it; a time-out is a tie) and "Play again" requeues through matchmaking, which
we do not have; so both players press Enter on the result screen and the next match starts in place
with a reset arena, and the room counts wins as the score. The original shows no countdown for
`1v1`; ours shows the 3 s start. Details: `docs/port/sim.md` "Match flow".
- Update (2026-12-07, play test 3): Super wants the result screen, the win counting and "Play again"
  exactly like the original. Task 10 replaces our in-place rematch with the original flow (the extra
  above stays until then).
- Update (2026-12-07, Task 10, v0.10.0): **the rematch extra is removed; the original flow is ported.** A room
  plays one match; the result screen (Victory! / Defeat / Time's Up!, `(kills/deaths)`, Winner!) offers Continue
  (back to the menu) and Play Again (back into matchmaking after 1 s, `Connector.WaitAndPlayAgain`); the server is
  now a lobby that matches two queued players into a new room (`docs/port/netcode.md` §11). The room's win count
  and the start countdown are gone; wins are counted in the profile with the original's rule
  (`GeneralDataModel.UpdateLocalStats`) and shown on the mode button ("Wins: N"). Decision: `1v1` counts,
  although the original's `1v1` is a custom game that does not (`docs/port/ui.md` §4).

### 1.25 Play test 4 and what may be committed — 2026-12-08
**Play test 4 (Super, 2026-12-08, v0.10.0):** everything works; slight lag spikes; visual bugs: the `1v1`
art on the lobby's mode button is stretched and misplaced, and the mode-select cards overlap.
**Decisions (Super, 2026-12-08):**
- **`1v1` wins are not counted**, as in the original (a custom game: `ModeInfo.ShouldUpdateProgressAndStats`,
  `GameManager.PostGameUpdates` → `GeneralDataModel.UpdateLocalStats`). Replaces the Task 10 decision in 1.23.
- **What may be committed (extends 1.8):** numbers and ids, and **collision geometry** (map colliders, like
  the build-piece meshes) may go in `data/original/`; if one map's collision data is over ~5 MB it stays in
  `ignored/` and is loaded at runtime (server and client), with CI tests on small maps. Render meshes,
  textures, audio and UI art never go in git.

### 1.24 Super's answers after Task 09 — 2026-12-07
**Decision (Super, 2026-12-07):**
- **Toon look for the map and the building pieces: yes.** Port the original's `FadeToonShader` the same
  way as the character's toon shader (`docs/port/character.md` §9 "Toon shading"), with its numbers read
  from the materials. Done in Task 10, Step 0.
- **Violet's own three clips: later, optional.** If `BakeOutputViolet` appears on the share, wire it
  in; otherwise leave the hook (`docs/port/skins.md` §7). Not on the share on 2026-12-07.
- **The 39 unused hats and masks** (`docs/port/skins.md` §1): only if the original UI actually equips
  them somewhere; Task 10 Part A checks, otherwise they stay out.

### 1.26 Backend — 2026-12-09 (Task 14)
**Decision: our own small backend inside `rusty1v1-server`, on the same port, written for this port, not the
original's `v4720_*` API** (`docs/port/backend.md`; the original's: `docs/map/backend.md`).
- **Identity:** behind the tunnel, Cloudflare Access's signed JWT (`Cf-Access-Jwt-Assertion`, checked against the
  team's certs and the application's audience) → one account per Access identity; the first login asks for a
  display name (unique, filtered). A **LAN/tailnet dev mode** (a flag, off by default) gives local guest accounts
  with a token kept on the device. The game WebSocket uses the same identity.
- **Storage:** one SQLite file in the mounted data folder, with migrations; a backup is a copy of the file. Stored:
  an account id, the Access email only as the login key (never shown to other players), the display name,
  settings, equipped cosmetics, stats and progression. No analytics.
- **Earned progression only:** no real-money purchases, no paid currency, no gacha paid with money. Rewards the
  original sold or gave from gacha become earned or display-only, never locks.
- **All cosmetics stay unlocked** (as since Task 09), unless the original's data grants one through earned
  progression; nothing Super has now gets locked.
- **Match results, stats and progression are written by the game server** when a match ends, never accepted from
  a client (the original's clients reported them, `docs/map/backend.md` §0.7).
- Offline play keeps the local profile.
- Update (2026-12-09, play test 5): **identity no longer comes from Access by default** (the site is public, 1.20).
  The default is **device guest accounts**: a random token kept on the device (only its SHA-256 on the server) and a
  **recovery code** the player can save to sign in on another device; no emails, passwords or third-party logins (an
  OAuth login can come later). The Access JWT stays as an optional mode for a gated deployment. Public-safe limits:
  per-IP and per-account rate limits, frame/body size limits, connection caps, the name filter, no endpoint that
  lists accounts (`docs/port/backend.md` §3).

### 1.27 Native transport: QUIC for self-hosted servers — 2026-12-09 (Task 15)
**Decision: native clients default to our server over WebSocket (`wss://1v1.thesupersupersigma.com/ws`, like the web
build); an encrypted UDP transport, QUIC via `quinn`, is an option for self-hosted servers** (like the original's UDP
networking through Photon, `docs/map/network.md`). Details: `docs/port/netcode.md` §2a.
- Super cannot host UDP (no inbound ports; the tunnel carries HTTP/WebSocket only), so his server stays WebSocket.
- One server binary serves both: WebSocket always, QUIC with `--udp-bind` (off by default). Same protocol messages;
  over QUIC the control messages go on a reliable stream and snapshots/inputs as unreliable datagrams (they already
  tolerate loss, 1.22). Both sign in with the same account token.
- Why QUIC and not `renet` + netcode tokens: TLS built in for any self-hoster (no shared key with an auth server),
  reliable streams and datagrams in one connection, maintained, pure Rust on the `ring` the build already uses.

### 1.28 Play test 5 and Super's decisions — 2026-12-09
**Play test 5 (Super, v0.14.0, deployed through Coolify, over the tunnel):** multiplayer works; "the game is SO
buggy": ramp edits only give the U shape, the boot page's "Click to play" overlay should go, no character in the
lobby, the lobby's 1v1 mode icon and top-left player icon shrunk and off-center, names refused, party names faint
(`docs/port/bugs.md`).
**Decisions (Super, 2026-12-09):**
- **Public site without Cloudflare Access** (1.20, 1.26 updated).
- **Display names up to 21 characters**, a deliberate deviation from the original's 12 (`docs/port/backend.md` §4).
- **Native clients default to our WebSocket server; UDP is optional, for self-hosting**, and anyone may host our
  server (1.27).
- **Rating and rating-based matchmaking 1:1**: part of the game (answers the Task 14 open question).
- **Keep `sim`, `protocol`, `server` and `backend` engine-free** and the client's Bevy parts reusable plugins, for a
  later mash-up with other Rust rewrites (Bevy as the shared client).

### 1.29 Safe publishing, rating research, Task 16 decisions — 2026-12-10
**Incident (Task 15, 2026-12-10):** the live container bind-mounted the checkout's `dist/web`, so an agent's test
`tools/build-web.sh` changed the public site for about 20 minutes (it was rebuilt from v0.14.0).
**Fix (Task 16, Step 0): nothing in the checkout is live any more.** `tools/publish-web.sh` copies a finished build to
`/storage/rusty1v1/web` beside the live one and swaps it in with a rename, keeping `web.prev` for `--rollback`, and
refuses an incomplete build; it also copies the name filter's word list to `/storage/rusty1v1/profanity.txt`. The
compose file mounts `/storage/rusty1v1` read-only on `/srv/live` (the folder, not `web/`, because a mount of `web/`
would keep the old folder after the rename). Updating = build → publish → (server changed) Coolify Redeploy
(`docs/port/deploy.md` §1a; the one-time switch: §10). `tools/build-web.sh --out DIR` builds elsewhere.
**Decisions (Super, 2026-12-10):**
- **Rating:** no Elo invented blindly; first find out how the original's online rating and matchmaking actually worked
  (client code, Photon matchmaking, remote config, public sources), then build that (`docs/port/rating-research.md`).
- **Keep first-come matching in casual modes** on a small server (the original's behaviour).
- **Keep the art-free mode button** (the original scene has the image off, B-05).
- **A way to issue a new recovery code**, which invalidates the old one.
- Later the same day: **champion levels 1:1 with the original**: everyone plays level 0 (where the original's players
  started; upgrades came from shards), so no passives (they need level 3), and no server setting for it
  (`docs/port/abilities.md` §2). Levelling can come with Task 17's earned rewards.

### 1.30 Local servers only, Task 17 decisions — 2026-12-11
**Incident (Task 16, 2026-12-10):** a subagent's native screenshot run connected to the **live** server (the native
client's default, 1.27) and made a guest account "Alpha" there. Nothing else changed; the account is deleted with the
admin command below (Super runs it).
**Rule (every agent, from Task 17): every native or web test connects to a local server the agent started**, given
explicitly (`--connect`/`--server ws://127.0.0.1:<port>/ws`, the page's `?connect=`); before any native client run,
check its command line names one. No client may fall back to `1v1.thesupersupersigma.com`. Briefs repeat this verbatim.
**Decisions (Super, 2026-12-11, his go-ahead on the recommendations):**
- **Champions wear only their own skins, 1:1** (`PlayerSkinManager.IsInvalidChampionSkin`); every skin stays unlocked.
- **Champion levels from playing**, no money: levels unlock the passive (level 3+) and the level's numbers as the
  original. Recorded (Task 17, Step 0): the original had **no champion XP**; a champion levelled by an upgrade paid
  in its **shards** and LOL coins at `Champions.asset`'s cost table (`UserChampions.UpgradeChampion`, 25 … 8000
  shards, 300 … 100000 coins), shards and coins coming from end-of-match boxes, the battle pass and spins (amounts
  remote config). So "XP per match" is ported as that: every counted match earns shards of the champion played and
  coins (amounts **(inferred)**), and the original's Upgrade button spends them (`docs/port/backend.md`).
- **Battle pass, daily spins, news, leaderboards, events**: earned rewards only, nothing paid, nothing players have
  gets locked.
- **Ability sounds and real effects**: Task 17 may write extracted audio and VFX into new subfolders of
  `ignored/assets/` (nothing else there).
- **An admin command** for moderation, run on the host (`docker exec`), never reachable over the network:
  `rusty1v1-server admin list-accounts | delete-account | rename | reset-recovery`.

---

## 2. Under Consideration

- **Animations** → Decided 2026-11-12, moved to 1.17. (Was: no GLB in the rip has skins
  or clips; the 104 player clips are Unity humanoid muscle-curve YAML. Recommendation:
  placeholders through Task 06, then bake real clips in the Unity 2022.3 editor from the
  AssetRipper project. A custom muscle-curve converter is possible but a big job of its own.)
- **Starting loadout** → Decided 2026-11-12, moved to 1.16. (Was: `loadouts_enabled`,
  recommendation `false`: pickaxe + shotgun + AR + sniper instead of pickaxe + 9mm + SCAR.)
- **Browser build** → Decided 2026-12-04, moved to 1.20 (WebGL2, so the Chromebook can run it).
  (Was: wasm + WebGPU for the Chromebook; Bevy makes it possible; later.)
- **Touch controls** for phones — not now (2026-12-04), maybe later.
- **Hosting** — game server on tsss-server; friends over Tailscale (Cloudflare Tunnel
  doesn't suit raw UDP game traffic). Update (2026-12-05): with WebSocket as the transport
  (1.22) the tunnel works too, behind Cloudflare Access; not configured yet
  (`docs/port/netcode.md` §10). Update (2026-12-07): when testing over the Cloudflare Tunnel, keep
  the web build and the game server behind Cloudflare Access (friends only): the build ships the
  original game's assets (1.20).
- **Backend contract** — keep JustPlay's `v4720_*` form-encoded API shape or design a
  cleaner one. Leaning cleaner: we own the client, so compatibility buys nothing.
- **`weapons.ron` size** (~2 MB, mostly per-level rows for 97 weapons) — fine as one
  file for now; split per weapon if it gets in the way.
- **Ubuntu 22.04 runners** — GitHub retires them 2027-04-17; before then, build the Linux
  packages inside a 22.04 container.
- **Play tests in two tabs of one browser are misleading** (2026-12-06): background tabs are
  throttled (a hidden tab draws no frames and sends no input). Use two windows or two devices.
- **macOS builds only on `v0.N.0` releases** if Actions minutes get tight (Pro = 3,000
  Linux-equivalent minutes/month, a full release ≈ 525).

---

## 3. Rejected Ideas

- **Photon-compatible relay for the original Unity client.** Only useful if the
  original client must connect; it isn't the goal (1.2, 1.6).
- **Decompiling/porting Unity itself (`UnityPlayer.dll`).** It's a generic engine;
  Bevy replaces it (1.3).
- **Ghidra-first / IL2CPP tooling.** The build is Mono (1.4).
- **Unity YAML at runtime.** Data is converted once to RON (1.8).
- **rustyAC-style bit-exact oracles.** Unity physics (PhysX) and animation aren't
  ported; verify against documented numbers instead (0).
- **An ILSpy MCP.** A full project dump read directly is faster and costs no tools (1.4).
- **`CLAUDE.md` for project rules (2026-11-12).** Replaced the same day by this doc at
  Super's request, matching rustyAC (1.10).
- **`task-NN` tags (2026-11-12).** Replaced by semver tags (1.11).
- **Our own muscle-curve → bone-rotation converter (2026-11-12).** A big job of its own;
  baking the clips in the Unity editor is cheaper (1.17).

---

## 4. Open Questions

- ~~**Starting loadout:** `loadouts_enabled` true or false?~~ answered 2026-11-12, see 1.16.
- ~~**Animation route:** placeholders now, Unity bake later?~~ answered 2026-11-12, see 1.17.
- ~~**`docs/map/README.md` §4 says 36 team spawn points; the right number is 32.** Fix in
  Task 03?~~ answered 2026-11-12: yes, fixed in Task 03.
- ~~**`r#None` in RON** for enum variants named `None`: keep or rename?~~ answered
  2026-11-12, see 1.18.
- ~~**What counts as `v1.0.0`?**~~ answered 2026-11-12, see 1.11.
- **License** for our own code if it ever goes public.
- **Online bots (Task 13):** the original's per-rating bot difficulty and whether online rooms get bots at all come from
  remote config, not on disk; without it the original spawns no online bots. Ours fill BR rooms with Easy bots
  **(inferred)**. Keep that, or no online bots?
- **Committed text (Task 13):** the 252 bot nicknames are now in `data/original/bots.ron` and the locker's item ids/names
  in `locker.ron` (treated as game data like ids). Fine under 1.8/1.25, or keep them in `ignored/`?
- **Locker art (Task 13):** the locker's 109 item pictures are copied into `ignored/assets/ui/locker/` by
  `tools/scripts/extract_locker_art.py`; another machine needs that script run. The default emote wheel (6 dances,
  2 stickers) and item names/rarities are **(inferred)** (backend data in the original).
- ~~**Collision meshes in `data/original/`** (Task 05): roofs, ramps, arches and corners
  collide as the original's `MeshCollider`s, 13 low-poly meshes (644 triangles) in
  `building.ron`, some of them also the drawn mesh. Fine under 1.8's "numbers derived from
  the game", or should they move out of git?~~ answered 2026-12-04: they stay, see 1.8.
- **Progression values (Task 14):** the original's rank thresholds, trophies per placement, quest lists, targets and
  rewards were remote config (not on disk); ours are **(inferred)** and listed in `docs/port/backend.md` §9.1–9.2
  (thresholds 0, 25, 50, 100 … 3500; `[20,10,5,0,0]`-style steps; 7 daily + 6 seasonal quests). Keep, or tune?
- **Live social updates are polled (Task 14):** the menus ask `/api/v1/social` every 2 s instead of a pushed WebSocket
  channel (`backend.md` §8). Fine for a few friends; revisit only if it ever feels slow.
- ~~**Matchmaking rating (Task 14):** the original's Elo/OpenSkill (`rating/updateMMR`) is not ported; the lobby matches by
  mode only. Needed?~~ answered 2026-12-09: yes, 1:1 (1.28), Task 15.
- **Elo/OpenSkill (Task 15):** the original matched by trophies (ported, `backend.md` §9.5); its MMR (`MmrHelper`,
  `rating/updateMMR`: Elo 1000, OpenSkill mu 25 / sigma 8.33) was computed on JustPlay's server, never shown, and only fed
  Unity Matchmaker tickets; its update rule is not on disk. Left out. Add an invented one anyway (stored, unused)?
- **Rating in casual modes (Task 15):** like the original, `PhotonRanked` modes (`1v1`, `2v2`…) only match by rating from
  100 players online (`LowPopulation`); below that it is first come. Competitive modes always match by rating. Keep?
- **The lobby mode button (Task 15):** the original never shows mode art on it (`ModeImg` #120460 inactive, only its
  sprite swapped); ours now shows just the name. Super saw art there in play test 4: confirm the original's look is wanted.
- **Task 17's inferred values:** match coins/shards (win 50 + 15, tie 30 + 8, loss 20 + 5), the LOL Pass (31 tiers of
  1000 XP, monthly seasons, its free track), the daily spin (one free a day, 8 slices), the weekly event (10 tiers) and
  the leaderboards (all-time trophies, victories, eliminations) were remote config in the original (`backend.md`
  §10-§12). Keep, or tune after play test 6?
- **Migrated looks (Task 17):** an account that wore another champion's skin in v0.16.0 now plays that skin's champion
  (it keeps its look). Fine, or reset those to Quick instead?
- **Players blocking each other (Task 17 B5):** the original's physics matrix makes players collide with each other
  (`OurPlayer` against `Player`); ours pass through. Port it (changes scenario hashes), or keep?
- **B-01 "very buggy" (play test 5):** needs specifics (mode, what happened, F4 recordings in `recordings/`).
- Everything else from Task 01 is collected in `docs/map/README.md` §6.

---

## 5. Change Log

- **2026-11-11**: Idea: revive 1v1.LOL like rustyAC. Build confirmed Mono (Unity
  2022.3.53f1); AssetRipper + ILSpy exports done; Bevy chosen; Task 01 written.
- **2026-11-12**: Task 01 (map) and Task 02 (workspace + data pack) done.
  Authoritative server adopted; git workflow settled: Claude Code commits and tags,
  Super pushes. This doc replaced CLAUDE.md, tags moved to semver (v0.1.0, v0.2.0,
  v0.2.1), LF line endings pinned. Super answered the open questions: classic kit
  (1.16), animations baked in Unity (1.17), `r#None` stays (1.18), 32 team spawn points,
  and `v1.0.0` = the full game ported 1:1 (1.11).
- **2026-12-03**: The project moved to tsss-server and goes Linux-first (1.19); Task 03
  (`rusty1v1-sim` core) started there.
- **2026-12-04**: Task 03 done (v0.3.0): authoritative, deterministic sim for Practice plus the
  `simcli` scenario runner; deliberate differences from Unity are in `docs/port/sim.md`.
  Task 04 (Bevy client) started, with Linux, Web (WebGL2) and Windows builds made on the
  server (1.20) and CI for every platform moved to Task 04.1. Super answered Task 04's open
  questions (feel pass 1.21, headless Unity bake 1.17, no touch controls for now) and the
  roadmap was re-scoped: 05 feel pass, 06 real character, 07+ online. Task 05 started.
- **2026-12-05**: Task 05 (feel pass) done (v0.5.0): the sim owns the camera and aims every
  ray from it, pieces collide with the original's prefab colliders, door edits are swinging
  doors, aiming zooms (sniper scope), recoil and shake, and map boundaries; default mouse
  sensitivity is now the original's 0.28. Task 06 is split into 06a, the bake kit
  (v0.5.1), and 06b, the character in the client (v0.6.0): the headless bake is ruled out
  and the collision meshes stay in git (both decided 2026-12-04). 06a done (v0.5.1): a bake
  kit on the share and `tools/charbake`; nothing has run in Unity yet. Roadmap renumbered
  (decided 2026-12-04): Task 06 = animator masks + online step 1 (v0.6.0), the character
  in the client becomes Task 07 (v0.7.0), online polish 08+. Task 06 done (v0.6.0): the
  animator masks are in the build and now in `animator.ron` (AssetRipper drops them; its patch
  waits for .NET 10); online step 1 works over WebSocket with prediction (1.22).
- **2026-12-06**: First play test (web, two tabs of one browser, home LAN): online works, but movement and camera stutter and rubber-band; roadmap renumbered (07 smoothness, 08 round flow, 09 character).
- **2026-12-07**: Task 07 done (v0.7.0): the client measures itself (F3, F4 recordings,
  `session-report`) and the stutter's causes were fixed and measured: other players drawn on a
  steady clock with an adaptive delay (the rubber-banding), the client clock steered smoothly,
  corrections faded, `libm` trigonometry so the browser predicts a native server exactly, silent
  clients stop after 250 ms, smaller web build, no polling in the server.
- **2026-12-06**: Second play test (web build in ungoogled-chromium over the LAN): online plays with
  good fps and "everything seems to work"; players are still capsules, and the offline page (no
  `?connect=`) does not load. Super ran the Unity bake on the Windows PC the same day.
- **2026-12-07**: Super asked for the real character and the round flow in one task: Task 08 now
  covers both (old 08 and 09 merged, online polish becomes 09+); the bake was converted with
  `charbake` (1.17). Task 08 done (v0.8.0): the real character with the original animator in
  the client, the original `1v1` match flow in the sim with a rematch in place (1.23), the offline
  web page fixed and a headless web smoke test.
- **2026-12-07**: Third play test (Super, the real character and the `1v1`): "everything looks good".
  Follow-ups: all the original's skins (and its plain default one), then the UI, result screen and
  win counting 1:1 (Task 10), then more modes; the roadmap is re-ordered and Task 09 started.
- **2026-12-07**: Task 09 done (v0.9.0): all 27 skins of 11 packs, read from the build without Unity
  (UnityPy and the AssetRipper export), bound to the character's skeleton and animated by its clips
  (`docs/port/skins.md`); `--skin`/`&skin=`, sent in the join message (protocol 3); the original's
  `PlayerIK`, mirrored crouch clips, weapon grips and a toon material. Offline Practice hashes are
  those of v0.8.0. Only Violet's three own clips would need Unity again (optional).
- **2026-12-07**: Super answered Task 09's questions (1.24): toon shading for the map and pieces, Violet's own clips later and optional, the unused hats and masks only if the original UI equips them. Task 10 (UI and menus 1:1) started.
- **2026-12-07**: Task 10 done (v0.10.0): the original's menus, HUD, locker, settings and result screen, converted from its scene files and drawn as Bevy UI, with a local profile; Play again through the server's new lobby and rooms (the in-place rematch is gone, 1.23); toon-shaded map and pieces; three subagents ported settings, locker and HUD.
- **2026-12-08**: Fourth play test (v0.10.0): everything works, slight lag spikes, the lobby's mode art stretched and the mode cards overlapping; `1v1` wins stop counting like the original, map collision data may be committed (1.25). Task 11 (game modes, wave 1: Arena, Box, Zone families) started.
- **2026-12-08**: Task 11 done (v0.11.0): a shared mode core (any map scene extracted, the match flow for every online mode with teams, scores, spawns and respawns, the zone, rooms per mode size) and three subagent families (Arena, Box with Clash rounds, Zone) make 29 online modes playable; the lobby's mode art and the mode cards keep their aspect; the server logs late ticks; Task 12 = wave 2.
- **2026-12-08**: Task 12 (game modes, wave 2: 43 modes in six families, the shared pickups, loot and bot core, Task 11's carry-overs) started.
- **2026-12-08**: Task 12 done (v0.12.0): Task 11's carry-overs (lag-spike preloading and pipeline warm-up, the solo result screen, the Clash VS screen, team picking, Party's host button, map materials and static batching), a shared core (items, loot, crates, bots run by the rooms, all 17 wave-2 maps) and six subagent families (Battle Royale, Bots, Clash maps + CityMap, LOL Ball + DogTags, Zombies + Farm, offline training): 73 of 85 modes play; Task 13 = the rest.
- **2026-12-09**: Task 13 (tunnel readiness: one port, `wss://` from the page, lazy skins, a systemd unit and deploy docs for the Cloudflare Tunnel behind Access; then the wave-3 gaps by subagents) started; the roadmap after it: Super's tunnel play test, 14 backend, 15 champions, 16 remaining screens, 17 platform pass, then v1.0.0.
- **2026-12-09**: Task 13 done (v0.13.0): one port for the web build and the game, the page finds its `wss://` server, lazy skins (boot 145 → 55 MB over the wire), a systemd unit and `docs/port/deploy.md` for the Cloudflare Tunnel behind Access (Coolify's cloudflared reaches the host via the Docker gateway and one ufw rule); the two-page web test's Task 12 failure was the harness's unread pipe; five subagents closed the wave-3 gaps (BR downed/revive and death screens, destructible scene builds and hulls, projectiles and explosive props, bot names and skins, pickaxes/emotes/stickers). Paused once for the usage limit and resumed.
- **2026-12-09**: Task 14 started: Super deploys through Coolify as a Docker Compose app (1.20) and the friends play test moves after this task; our backend is designed (1.26). Defaults taken without objection: bots keep filling online BR rooms (Easy), bot nicknames and locker names stay in `data/original/`, the leftover branch `worktree-agent-aac3a6e9d5115bb7a` is Super's to delete.
- **2026-12-09**: Task 14 done (v0.14.0): the server is a Coolify Docker Compose app (image without art, bind mounts,
  `/healthz`, tested in a throwaway compose project), and `rusty1v1-backend` gives accounts (Access JWT or LAN guests),
  the profile on the server, stats written by the game server, and four subagents' features: trophies and the rank road,
  quests, friends and party queueing, the Profile screen with the original's 12-character names. Protocol 8.
- **2026-12-09**: Play test 5 (v0.14.0, deployed through Coolify): multiplayer works over the tunnel but the game is very
  buggy (`docs/port/bugs.md`). Super made the site public without Access, wants 21-character names, rating and
  rating-based matchmaking 1:1, native clients on our WebSocket with UDP optional for self-hosting (1.27, 1.28); Task
  15 started, champions move to 16.
- **2026-12-10**: Task 15 done (v0.15.0): public-safe device guests with a recovery code, rate limits and caps; QUIC
  (`--udp-bind`) next to the WebSocket with native clients defaulting to our `wss://` server; four subagents fixed the
  ramp edits, the boot page, the lobby (character, mode button, names), 21-character names, matchmaking by trophies with
  the original's widening window, and self-hosting (guide, Join server, server in packages). Measured: QUIC holds up
  under 5 % loss where TCP stalls.
- **2026-12-10**: Task 16 (champions & abilities, v0.16.0) started. Step 0 fixed the Task 15 incident for good: the
  live site is published with `tools/publish-web.sh` to `/storage/rusty1v1/web`, never read from the checkout (1.29).
  Super's decisions: research the original's rating before building one, first-come matching in casual modes stays,
  the art-free mode button stays, a new recovery code can be issued.
- **2026-12-10**: Task 16 done (v0.16.0): the ability core in the sim and five subagents (mobility, offence, defence
  abilities; champion screens, HUD slot and Abilities layer; recovery code, profile layout, party in the lobby); the
  original's hidden Elo/OpenSkill rebuilt after researching how its rating worked (matchmaking was by trophies, as
  Task 15 did). Champions play at level 0 like the original (Super). A subagent's screenshot run reached the live
  site once and made a guest account "Alpha" (the native client defaults to it; rule added to briefs).
- **2026-12-11**: Task 17 (v0.17.0: battle pass, daily spins, news, leaderboards, events; champion levels and own skins;
  ability sounds and effects; an admin command) started. After the Alpha incident every test uses a local server only
  (1.30); the original levelled champions with shards and coins, not XP, so matches earn those (1.30).
- **2026-12-11**: Task 17 done (v0.17.0): an admin command and the earned-progression core (wallet, rewards, champion
  levels at the original's upgrade costs), then five subagents: champion levels/upgrades and own skins (with a migration
  of old looks), the LOL Pass and daily spins, news/leaderboards/events, the abilities' sounds and particle effects, and
  bug checks (radial rings, blocking soldiers). Every test used local servers only; no scenario hash changed.
