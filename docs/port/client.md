# `rusty1v1-client`: the Bevy client (Task 04)

The playable Practice arena (`crates/client`, binary `rusty1v1`) on Bevy 0.20.1: Linux x86_64,
Web (wasm + WebGL2) and Windows x86_64 from one codebase (`brainstorm.md` §1.20). It runs the
authoritative sim ([sim.md](sim.md)) in-process. Guesses are marked **(inferred)**.

## Architecture

| Module | What it does |
|---|---|
| `main.rs`, `cli.rs` | App assembly, command line |
| `boot.rs` | Finds the asset and data folders, loads the data pack and `manifest.ron`, pulls meshes out of the GLBs, creates the match |
| `sim.rs` | Owns the `World`: one `PlayerInput` per fixed tick (live or scripted), previous positions for interpolation, collected `SimEvent`s |
| `input.rs` | Keymap from `input_actions.ron`, per-tick input collection, mouse look, cursor grab / pointer lock |
| `scene.rs` | Ground, lights, avatar capsules, held weapons, third-person camera |
| `pieces.rs` | Placed pieces, placement ghost, edit tile overlay |
| `edit.rs` | Edit mode UI |
| `fx.rs` | Events to muzzle flashes, tracers, damage numbers, hit markers, dummy flash, messages, sounds |
| `hud.rs` | Health/armor, ammo, hotbar, build row, crosshair, FPS + tick, help (F1) |
| `capture.rs` | `--screenshot`, `--exit-at`, frame timing |

## Sim and rendering

* The client **decides no gameplay**. It turns devices into `PlayerInput` and draws `World` +
  `SimEvent`s. Where it needs an answer about the rules it asks the sim: `World::placement` (ghost
  position and refusal), `World::edit_target` / `in_edit_range` (edit mode), `World::aim_point`
  (crosshair), `building::tiles` (edit grid). These are read-only and were added in Task 04;
  scenario output is unchanged.
* The sim steps in `FixedUpdate` at its own `dt` (0.05 s, 20 Hz). Rendering interpolates feet
  positions between the previous and the last tick by the fixed clock's overstep. (Re)spawns and
  scripted teleports snap. The local player's look is applied every frame; the sim gets it per tick.
* Input is collected in `PreUpdate`, so it reaches the same frame's ticks. Edge actions (jump,
  crouch, reload, rotate, slot, build hotkey, edit confirm) go out on exactly one tick; a tap between
  two ticks is not lost. Held actions (move, fire, aim, place) go out every tick.
* Look: radians, yaw 0 faces -Z and grows to the left, pitch positive up, clamped to -80..+89 deg
  (`vThirdPersonCamera` limits). 0.083 deg per mouse count (`player.md` §4 at the slider value 0.1,
  **(inferred)** default).
* Camera (`player.md` §4): vertical FOV 50.534 deg, 2.57 m behind and 0.2 m right of a pivot 1.5 m
  above the feet (1.0 m crouched, lerp 20/s). **No camera collision yet.**
* **Lockstep:** with `--screenshot` or `--exit-at` the app advances exactly one tick per frame and
  draws that tick, compiles pipelines synchronously and ignores real time, so tick numbers name
  exact pictures even at a few frames per second.

## Input map

Bindings are read from `data/original/input_actions.ron` (the original's Rewired actions, by id,
`RewiredConsts/Action.cs`), so editing that file rebinds the game.

| Key | Rewired action (id) | `PlayerInput` |
|---|---|---|
| W / S | Move Vertical (15) | `move_y` +1 / -1 |
| A / D | Move Horizontal (14) | `move_x` -1 / +1 |
| Mouse | Mouse X / Y | `yaw`, `pitch` |
| Space | Jump (0) | `jump` |
| Left Shift | Crouch (26) | `crouch` (toggle) |
| F | Slot1 (1) | `slot` 0, pickaxe |
| 1 / 2 / 3 | Slot2/3/4 (21, 22, 27) | `slot` 1 shotgun, 2 assault rifle, 3 sniper |
| 4 / 5 | Slot5/6 (34, 35) | `slot` 4, 5 (empty in the classic kit) |
| LMB | Shoot (18), Place (16) | `fire`, `place` |
| RMB | Aim (19), ResetEdit (8) | `aim`; in edit mode: restore all tiles |
| R | Reload (20), Rotate (10) | `reload`, `rotate` (ramps) |
| Z / X / C / V | Wall / Floor / Ramp / Roof (2-5) | `build` |
| G | Edit (7) | enter edit mode; again to confirm (`edit`) |
| Escape | Pause (17) | release the mouse (click captures it again) |
| Mouse wheel | **(inferred)** | next build piece while building, else next weapon |
| F1 | (client only) | show / hide the controls help |

Not mapped: Trap (Y), Interact (E), abilities (Q, T), emote wheel (B), free cursor (Left Alt),
gamepad and touch. A phone can load the web build but cannot play it.

**Edit mode:** look at your own piece from close up and press G. Hold LMB and drag over tiles to
remove or restore them (the first tile decides which), RMB restores everything, G confirms; the
message line names the resulting shape. Confirm while looking at a solid part of the piece, because
the sim edits whatever is under the crosshair. Ramps cycle through their edit table with each click.
A weapon or build key cancels.

## Command line

`--mode <name>` (default `Practice`), `--seed <n>`, `--assets <dir>`, `--windowed <W>x<H>` (default
1280x720, resizable), `--script <simcli scenario.ron>` (drives the player; its mode and seed apply
unless overridden), `--screenshot <file.png> --screenshot-at <tick>` (repeatable),
`--exit-at <tick>`. The web build takes no arguments. The scenario format and driver are shared
with `simcli` (`rusty1v1_sim::script`).

## Asset loading

* **Asset folder:** `--assets`, else `assets/` next to the binary (`dist/` builds), else
  `ignored/assets/` of the repository. Web: `assets/` next to `index.html`.
* **Data pack:** `data/` next to the binary or `index.html`, else `data/original/`. It loads through a
  second Bevy asset source (`data://`), so native and web share the code. A missing or invalid data
  pack is fatal.
* Everything goes through `manifest.ron`. A missing manifest, entry or file means a placeholder and a
  warning: flat green ground, the sim's colliders as brick boxes, a box for a weapon, silence.
* Used entries: `textures/ground` (tiled 10x10, offset 0.25, `Ground08.mat`), the four
  `building/*_prefab` GLBs, `weapons/*`, `audio/*` (volumes from `AudioClipsMapping`).
* Building prefabs: one child node per shape option (matched by `building.ron` option name); only
  `Builds_Brick` meshes are drawn. The option node's transform comes from `building.ron` and the edit
  pattern; each mesh set sits under the 180 deg Y turn of [coordinates.md](coordinates.md). The ramp
  mesh was checked to rise the same way as the sim's collider.
* glTF materials are made matte (AssetRipper leaves metalness at the glTF default 1).

## Builds

Each script has `--help`. All output goes to `dist/` (gitignored: it contains game assets). Only
`Mesh`, `Texture` and `Audio` manifest entries are copied.

| Script | Output |
|---|---|
| `tools/build-linux.sh` | `dist/linux/` (`rusty1v1`, `assets/`, `data/`) |
| `tools/build-web.sh` | `dist/web/` (`index.html`, `rusty1v1.js`, `rusty1v1_bg.wasm`, `assets/`, `data/`); installs the `wasm-bindgen-cli` version of `Cargo.lock` into `target/tools/`; runs `wasm-opt` if installed |
| `tools/build-windows.sh` | `dist/windows/`, `dist/rusty1v1-windows-x86_64.zip`, copied to `/storage/actuallyStorage/rusty1v1LOL-builds/` |
| `tools/serve-web.sh [--port 8787]` | serves `dist/web/` on `0.0.0.0` with the right MIME types |

Development on Linux: `cargo run -p rusty1v1-client --features dev` (Bevy dynamic linking, native
Linux only). The dev profile optimises dependencies (`opt-level = 3`).

## How to play

**Web** (PC or Chromebook with keyboard and mouse):

```sh
cd ~/rusty1v1LOL && tools/build-web.sh && tools/serve-web.sh
```

Open `http://<tailnet-ip>:8787` and press *Click to play*. `dist/web/` is a plain static folder:
copy it anywhere that serves static files with `application/wasm` for `.wasm`. **Never on a public
server and never port-forwarded:** it ships the original game's assets.

**Windows:** take `rusty1v1-windows-x86_64.zip` from
`\\10.0.0.140\actuallyStorage\rusty1v1LOL-builds\`, unpack it into a folder and run `rusty1v1.exe`.
The exe is unsigned, so SmartScreen may ask first.

**macOS** (Intel MacBook, not built or tested in this task): install rustup, clone the repository,
copy `ignored/assets/` over from tsss-server by hand (it is not in git), then

```sh
cd rusty1v1LOL && cargo run -p rusty1v1-client --release -- --assets <path-to-assets>
```

**Linux on tsss-server** (no display): run it under Xvfb, e.g.

```sh
cd ~/rusty1v1LOL && tools/build-linux.sh && WGPU_BACKEND=vulkan xvfb-run -a -s "-screen 0 1280x720x24" \
  dist/linux/rusty1v1 --script tools/simcli/scenarios/box_1x1.ron \
  --screenshot /tmp/box.png --screenshot-at 58 --exit-at 60
```

## Smoke test (tsss-server, 2026-12-04, v0.4.0)

**Linux** (`dist/linux`, run from another directory): Xvfb 1280x720, `WGPU_BACKEND=vulkan` works
(adapter llvmpipe, Mesa 23.2.1), so the `gl` fallback was not needed. No audio device, so sound was
not heard. Frame time with 4x MSAA: median 123-231 ms per frame depending on the scene, mean
134-241 ms (about 4-7 fps), single frames up to 0.9 s while a match starts. That is the software
GPU; it says nothing about real hardware.

Screenshots (gitignored) in `ignored/screenshots/task04/`: spawn, the 1x1 box, its door edit from
inside and outside, body and headshot damage numbers, the shotgun, the ramp climb, the tower after
the fall and from the side. Keyboard, mouse look, building and a door edit were also played with
synthetic X11 input (`12_*` to `16_*`). XTEST relative motion arrived doubled in winit, taken to be
an injection artefact **(inferred)**: check mouse sensitivity on a real mouse.

After the release, `--windowed 800x600`, the crouched capsule (`17_*`, `18_*`), floor, roof and ramp
placement and a floor and roof edit (`19_*`, `20_*`) were checked with the `--features dev` build.
All 43 wall and floor edit patterns were also compared mesh against sim tiles by script: no
mirrored shapes; the only clear differences are corner tiles of the three arch patterns.

**Web**: served by `tools/serve-web.sh` (`.wasm` as `application/wasm`) and loaded in an
already-present headless Chromium with software WebGL2 (SwiftShader): the match started a few
seconds after the download, *Click to play* took pointer lock, a wall was built and the rifle
selected, no HTTP errors (`web*.png`). The wasm is 56 MB (about 12 MB if the host compresses it;
`serve-web.sh` does not). Real browsers, the Chromebook and sound are untested.

**Windows**: cross-compiled and zipped; imports only system DLLs. Not run.

## Differences from the original

1. Capsules (with the sim's head sphere) instead of `PolyPlayer`; no animation; weapons sit at a
   fixed offset.
2. No camera collision, aim-down-sights zoom (aiming only tightens spread), recoil, shake or kill cam.
3. The sim's shots start at the camera pivot, 0.2 m left of the camera (sim.md difference 4). The
   crosshair is drawn where that ray goes, so up close it sits slightly left of the screen centre.
4. Doors are open doorways: the door panel is not drawn, matching the sim (no door objects).
5. Edit mode: tiles are boxes; ramps are edited by cycling shapes, not by dragging arrows; roofs show
   their 2x2 grid flat; no confirm-on-release setting.
6. Effects are placeholders (flash sphere, line tracer, plain numbers); no particles, piece health
   fade, dissolve or placement slide.
7. Lighting is one directional light (all WebGL2 allows) and ambient: no shadows, skybox or URP post effects. The toon
   brick shader is replaced by its highlight colour as a flat tint **(inferred)**. The small
   see-through gaps in walls are in the original `Wall_New` mesh; the sim's colliders are solid.
8. The ground collider floats 9 cm above the ground mesh, as in the original, so feet do too.
9. Plain HUD; no menus, settings or rebinding UI; no gamepad or touch.
10. Web: WebGL2 without multisampling; Escape belongs to the browser; sound starts after the first
    click.
11. Collision follows the sim, not the mesh (sim.md difference 7): roofs and their edit shapes are
    drawn as the original slopes but collide as a flat slab, the raised rim of edited floors is not
    solid, edited ramps collide as the full ramp, and the open corners of the arch edits are solid.
    Players and shots pass through what is only drawn.

## Known issues

* In windows around 800 px wide the hotbar overlaps the health and armor bars.

## (inferred) list

Mouse sensitivity default; wheel cycling; the default pickaxe skin (`Pickaxe_Default`); weapon model
chosen by `WeaponType`; grip offset, light setup and colours; brick tint; which of two sound variants
plays (by tick parity, the original picks at random); damage number style.

## Open questions

1. Camera collision: the camera clips into walls, and inside a 1x1 it often sits outside the box.
2. Should shots come from the camera ray, as in the original, instead of the pivot? That is a sim rule.
3. Doors (open/close with E) need sim support.
4. Touch controls for the phone.
5. Real shaders for bricks, and shadows, once there is a GPU to judge them on.

## Notes for Task 04.1 (CI)

Done in Task 04.1: see [ci.md](ci.md).

* The repository has no art: CI can build and test the binaries, but cannot produce playable
  packages unless the assets are provided privately. Everything else it needs is committed
  (`data/original/`).
* Linux needs `libasound2-dev libudev-dev pkg-config libx11-dev libxkbcommon-x11-0` (X11 only; add
  the `wayland` feature if wanted). Bevy 0.20.1 needs Rust 1.97.1 or later.
* `cargo test --workspace` needs no window or GPU. `assetcheck` needs `--allow-missing`.
* The wasm job needs target `wasm32-unknown-unknown` and `wasm-bindgen-cli` at the `Cargo.lock`
  version; Windows arm64, Linux arm64 and macOS universal builds are untried.
