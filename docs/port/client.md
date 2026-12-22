# `rusty1v1-client`: the Bevy client (Task 04, feel pass Task 05, character and match Task 08, UI Task 10)

The playable Practice arena (`crates/client`, binary `rusty1v1`) on Bevy 0.20.1: Linux x86_64,
Web (wasm: WebGPU, or WebGL2 where the browser has no WebGPU; "WebGPU and WebGL2") and Windows x86_64 from one codebase (`brainstorm.md` §1.20). It runs the
authoritative sim ([sim.md](sim.md)) through the protocol's session: offline the server's room
runs in-process, online it is a `rusty1v1-server` (Task 06, [netcode.md](netcode.md)). Guesses
are marked **(inferred)**.

## Architecture

| Module | What it does |
|---|---|
| `lib.rs`, `main.rs`, `cli.rs` | App assembly (`app(cli, ClientHooks)`, a library since Task 26), the thin `rusty1v1` binary, command line |
| `external.rs` | External game modes (Task 26, [external-modes.md](external-modes.md)): `GameModes`, `MatchGate`, `LiveEventView`, `LiveEventEnd`, the player hooks' types |
| `boot.rs` | Finds the asset and data folders, loads the data pack and `manifest.ron`, pulls meshes out of the GLBs, creates the match |
| `sim.rs` | `Joining` (offline: the room in-process; online: a server) until the first snapshot, then `Sim`: the fixed-step clock (`Sim::advance`, steered online), one `PlayerInput` per tick (live or scripted) to the session, the network read every frame, the predicted `World` it draws, previous positions and correction fading for the own player, the other players' interpolation clock, the server's `SimEvent`s, the `Probe` behind the overlay and recorder; `sim/smooth.rs`: the smoothness harness and tests |
| `net.rs` | WebSocket transport (native: the protocol's; web: the browser's), name tags over other players, scoreboard (hold Tab) |
| `input.rs` | Keymap from `input_actions.ron`, per-tick input collection, mouse look, cursor grab / pointer lock |
| `scene.rs` | Ground, lights, avatars (the character, or capsules without it), held weapons, third-person camera |
| `character.rs`, `animator.rs` | The real character (`player/character.glb`) and the original `PlayerAnimator` run from `animator.ron` ([character.md](character.md) §9) |
| `ui/`, `menu.rs`, `choose_mode.rs`, `settings.rs`, `locker.rs`, `matchui.rs`, `profile.rs`, `autopilot.rs` | The original's UI (Task 10, [ui.md](ui.md)): its converted layouts drawn as Bevy UI, the menus and their flow, mode select, settings (applied live), locker, the match's waiting / eliminated / result / pause screens, the local profile, the `--auto` test driver |
| `pieces.rs` | Placed pieces (with swinging door panels), placement ghost, edit tile overlay |
| `building_fx.rs` | The pieces' visuals (Task 20, "Building visuals (Task 20)"): opacity by health, the break fade, the pickaxe shake, the creation effect, the floating health bar, the preview's look and slide, the edit layout's tiles and arrows |
| `skin_fx.rs`, `ability_fx_combust.rs` | The skins' effects, the bodies' tints and dissolves ([skins.md](skins.md) §6); Combust's and Dash's tints and the `Burning` HUD effect ([abilities.md](abilities.md) "Combust") |
| `edit.rs` | Edit mode UI |
| `fx.rs` | Events to muzzle flashes, tracers, damage numbers, hit markers, dummy flash, messages, sounds |
| `hud.rs` | The original's in-match HUD (since Task 10, [ui.md](ui.md)): hotbar, ammo, building bar, health and armor bars, crosshairs, hit marker, scopes, kill feed; help (F1) |
| `capture.rs` | `--screenshot`, `--exit-at`, frame timing |
| `debug.rs` | F3 debug overlay, session recorder (`--record`, F4 on the web) |

## Sim and rendering

* The client **decides no gameplay**. It turns devices into `PlayerInput` and draws `World` +
  `SimEvent`s. Where it needs an answer about the rules it asks the sim: `World::camera_at` (the
  view, for this frame's look), `World::placement` (ghost position and refusal),
  `World::edit_target` / `in_edit_range` (edit mode), `building::shape` / `tiles` (placeholders,
  edit grid). These are read-only.
* The sim steps at its own `dt` (0.05 s, 20 Hz) in `Sim::advance`, called once per frame in
  `Update` with Bevy's virtual frame time (capped at 250 ms offline, 1 s online): it runs the
  ticks that are due and reads the network. Online its clock runs a few percent faster or slower
  to stay just ahead of the server's (`Session::time_scale`, [netcode.md](netcode.md) §3); until
  v0.6.0 it was Bevy's `FixedUpdate`, and the clock was kept in step by sending extra commands or
  skipping one, which jumped the own player. Until 5 frames in a row took under 100 ms after
  joining, the clock stands still and "Starting..." stays up (the first frames upload the arena and
  compile its shaders); after 5 s it starts anyway (since v0.8.0: a software GPU never draws that
  fast, and the offline web page never started there).
* Rendering interpolates the own player's feet, camera zoom and recoil between the previous and
  the last tick by `Sim::alpha`; a server correction of the own player fades out over about
  100 ms (over 2 m: at once). Other players are drawn between their snapshots on their own clock
  ([netcode.md](netcode.md) §5), look included. (Re)spawns, leaving the map and scripted teleports
  snap. The local player's look is applied every frame; the sim gets it per tick, and the camera
  is the sim's `World::camera_at` around the drawn position with this frame's look, so the
  crosshair is where the server aims.
* Input is collected in `PreUpdate`, so it reaches the same frame's ticks. Edge actions (jump,
  crouch, reload, rotate, slot, build hotkey, edit confirm) go out on exactly one tick; a tap between
  two ticks is not lost. Held actions (move, fire, aim, place) go out every tick.
* Look: radians, yaw 0 faces -Z and grows to the left, pitch positive up, clamped to -80..+89 deg
  (`vThirdPersonCamera` limits). 0.2315 deg per mouse count: the original's PC default slider 0.28
  (`SettingsPanel.cs:381-382`) × 8.267501 × the Unity mouse axis 0.1 (`InputCalculations.cs:66-69`);
  Task 04 used 0.1. Aiming multiplies it by 1.0, aiming through a scope by 0.25
  (`InputCalculations.cs:26`).
* Camera: the sim's ([sim.md](sim.md)): 2.52 m behind and 0.50 m right of a pivot 1.5 m above the
  feet (1.0 m crouched), FOV 50.534 deg, pulled in by walls, zoomed while aiming, with recoil and
  shake. Shots go where the crosshair (screen centre) is. The own avatar is hidden when the camera
  is within 0.7 m of its head (`PlayerEffects`, `_bodyDissappearDistance` of `PolyPlayer.prefab`)
  or a scope is up.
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
| RMB | Aim (19), ResetEdit (8) | `aim` (hold; sniper: scope); in edit mode: restore all tiles |
| R | Reload (20), Rotate (10) | `reload`, `rotate` (ramps) |
| Z / X / C / V | Wall / Floor / Ramp / Roof (2-5) | `build` |
| G | Edit (7) | enter edit mode; again to confirm (`edit`) |
| E | Interact (9) | `interact` (open / close the looked-at door) |
| Escape | Pause (17) | release the mouse: the pause menu (Settings, Leave Game; click to resume) |
| Mouse wheel | **(inferred)** | next build piece while building, else next weapon |
| F1 | (client only) | show / hide the controls help |
| F3 | (client only) | show / hide the debug overlay |
| F4 | (client only, web) | start / stop a session recording (stopping downloads it) |

Not mapped: Trap (Y), free cursor (Left Alt) and touch. A phone can load the web build but cannot
play it. Gamepads: below.

## Input devices (Task 18)

### What the original had

The build is the **Steam PC build**: `PlatformManager.CheckIsMobile()`, `CheckIsPC()`, `CheckIfWeb()`,
`CheckIsIos()`, `CheckIsAndroid()` return `false` and `CheckIsSteam()` `true`, as compiled constants
(`DEC/PlatformManager.cs:63-125`). Every `PlatformManager.IsMobile` branch is dead code here.

| Device | In the build | Here |
|---|---|---|
| Keyboard and mouse | Rewired keyboard and mouse maps, category 0 (`Input Manager.prefab`, `rewired_actions.csv`); rebinding with Rewired's `InputMapper` (`RebindManager`) | as before (Input map above, Settings → Keyboard) |
| Gamepad | Rewired Gamepad Template maps (GUID `83b427e4-...`), category 0 Default (building) and 1 Shooting (combat), switched by the player state (`PlayerController.stateToCategory`, `PlayerController.cs:366-380`; `ChangeState`, `:583-585`); controller look (`InputCalculations.ControllerInput`); aim assist (`AimAssistEnemyFollower`); a Controller settings tab with its own bindings and settings (`ControllerSettings`, `ContentController` #271) | **ported** (`pad.rs`, `settings.rs`): below |
| Touch | A Rewired custom controller (`TouchController`) with on-screen joysticks and buttons (`MobileHudLayoutManager`, `HudManager._lJoystick`), the `SettingsMobile` page #97 with a Touch tab | **not planned**: every touch path needs `IsMobile`, which is `false` in this build (`InputManager.IsUsingTouchScreen` is `IsMobile && ...`, `InputManager.cs:37-46`; `InputCalculations.cs:33-67`), so the PC build never ran it; the 2026-12-04 brainstorm also said no touch controls for now |
| UI navigation with a gamepad | `ControllerNavigationHandler`s per screen (`Justplay/Controllers/`, Navigation map category 2: D-pad, A select, B back, bumpers tabs) and Unity's `StandaloneInputModule` | **ported** in Task 20: "Input devices (Task 20)" below |

`PlayerController.cs:431-437` (asked about in the task): on the player's own avatar, once its skin is in,
it re-layers the player to `OurPlayer`, turns its own `AutoAim` sphere off and, **if a controller is
connected and not on mobile, calls `ChangeControllerMapByState()`**, which enables the joystick map of the
current state's category (`InputManager.SwitchControllerMap(Joystick, GetControllerCurrentCategory(), 0)`,
`:533-536`). It destroys nothing: there is no `PhotonNetwork.Destroy` there.

### Gamepad (`pad.rs`)

Bevy's gamepad input (the `bevy_gilrs` feature: XInput / Windows.Gaming.Input on Windows, evdev via udev on
Linux, IOKit on macOS, the browser Gamepad API on the web). The first gamepad counts
(`maxJoysticksPerPlayer` 1). Bindings are the original's, from `input_actions.ron` `gamepad_default` /
`gamepad_shooting`; Rewired names to Bevy: A/B/X/Y = South/East/West/North, bumpers = `LeftTrigger` /
`RightTrigger`, triggers = `LeftTrigger2` / `RightTrigger2`, stick buttons = `LeftThumb` / `RightThumb`.

| Button | Combat (Shooting map) | Building (Default map) |
|---|---|---|
| Left stick | move (analog) | move |
| Right stick | look | look |
| RT | shoot; in edit mode select tiles | wall + place |
| LT | aim | ramp + place |
| RB / LB | next / previous weapon, never the pickaxe | floor / roof + place |
| A | jump | jump |
| B | tap: switch to building (the last piece, Wall first **(inferred)**); hold 0.2 s: edit; in edit mode: confirm | tap: back to the weapon; hold: edit |
| X | reload, interact | ability 2 |
| Y | ability 1 | ability 1 |
| Right stick click | crouch, reset edit | rotate, reset edit |
| D-pad left / down / up / right | pickaxe (again: back to the weapon before it) / emote wheel / drop weapon / - | pickaxe / emote wheel / drop weapon / interact, place |
| Start | pause; again: resume | pause |

Rules, each from the original:
* Buttons are down past half way (`InputBehavior` `_buttonDeadZone` 0.5); sticks: Rewired's radial dead zone of
  the gamepad's hardware definition since Task 20 (below).
* B: `Edit` is `GetButtonTimedPressDown(7, 0.2)` with a gamepad (`EditingManager.cs:339`), a plain press in
  edit mode (`:219`); `ChangeControllerState` is the release (`PlayerController.ChangeStatePressed`,
  `GetButtonUp(25)`), not when the press started in edit mode or edit mode is on (`isChangingStateAllowed`,
  `EditingManager.cs:51, 398`). From combat it selects the last piece (`BuildingManager.cs:169-175`), from
  building the weapon in hand (`WeaponsController.cs:1564-1570`).
* Weapon scroll: the positive pole (LB) goes one slot back, the negative (RB) forward, wrapping between slot 1
  and the last (`num3 = IsControllerConnected ? 1 : 0`, `WeaponsController.cs:1670-1700`), skipping empty and
  forbidden (sniper) slots.
* Pickaxe button on the pickaxe: back to the weapon before it (`HandlePickaxeSlotButtonPress`, `:1603-1611`).
* In edit mode RT (Shoot) selects tiles like Place (`EditingManager.cs:92-99`); "Edit on release" and
  "Reset edit choice" are the Controller tab's when a gamepad is connected (`:257, 266`).
* Emote wheel: hold D-pad down; the right stick picks (`GetJoysticksNormalizedDirection`, thresholds 0.5 and
  0.9 from `MainMenu.unity`), the stick at rest highlights nothing, the release plays the last pick.
* Look (`InputCalculations.cs:136-176, 83-95`), degrees a frame: x = stick × (s / 0.4) × 11.4192 × s,
  y = the same × 0.5 × the Y-axis multiplier, s = sensitivity (0.35); aiming: × a × (a / 0.4) with a = aim
  sensitivity (0.28) instead of s, × sniper multiplier × 0.25 through a scope; × build / edit multiplier while
  building / editing; look acceleration (on): each axis through the `LookAccelerationSettings` curve
  (`curve(|v| × 4) × sign`) and × dt × 120, else × dt × 60. A setting of 0 counts as its default 0.4 / 1
  (`SetSensitivitySettings`). Full right at 60 fps without acceleration: 3.497 degrees a frame (210 °/s).
* Aim assist, on by default (`ControllerSettings.AutoAim`, `AimAssistEngager.IsAimAssistEnabled`: a game on,
  the gamepad used last, the setting on), for weapons with `UsesAimAssist`: the crosshair ray (shoot ray pose
  along the view, the weapon's range) must reach an enemy's `AutoAim` sphere (radius 0.6 × 2.3013 × 0.95 =
  1.312 m at 0.963 m above the feet, `PolyPlayer.prefab`) before any building or map collider; teammates have
  it off. Then `AimAssistEnemyFollower.GetMoveVector`: nothing the first frame on a target; then the target's
  move across the screen / distance × 40, at most 2, minus the player's own look × 0.5, plus while shooting a
  sideways pull to the body-to-head line × 5 / distance; nothing past 100 m. The move turns the camera the next
  frame (`WeaponsController.cs:400-403`), a sniper only scoped. Values: `ControllerSettings.AimAssistSettings`
  (40, 40, 2, 0.5, 0.5, 5, 100, 5), under `_aimAssistControllerMaximums` (60, 60, 5, 1, 1, 8, 100, 100);
  Firebase's `ControllerAimAssist` could override them (**inferred: the defaults**). The head is the avatar's
  eye **(inferred: `SkinManager.PlayerHead`)**; "game started" is "alive in a match with the mouse captured"
  **(inferred)**; `IsTargettable` (abilities that hide a player) is not checked **(inferred)**.
* Start pauses and resumes. A browser may refuse the pointer lock without a click: click to resume there.

Tests (hand-computed): `pad::tests` (both maps, B tap / hold / edit mode, rebinding, the stick turn with and
without acceleration, the follower, the magnet, the sphere ray) and `emote_view::tests::the_stick_picks_like_the_original`.
They drive Bevy `Gamepad` values synthetically; no real gamepad was available.

**Not ported:** Firebase look-acceleration / aim-assist overrides (not on disk); vibration (the original's `JustVibrate` drives phone haptics, `Taptic`, `Justplay/Utils/Vibrations/JustVibrate.cs`;
no gamepad rumble).

**Edit mode:** look at your own piece from close up and press G. Hold LMB and drag over tiles to
remove or restore them (the first tile decides which), RMB restores everything, G confirms; the
message line names the resulting shape. Confirm while looking at a solid part of the piece, because
the sim edits whatever is under the crosshair. Ramps are edited as in the original: their 8 tiles lie flat
under the ramp; hold LMB on a corner and drag through the next corners (2: half ramp, 3: L, 4: U, rising
along the drag), or on an edge tile and onto another tile (a full ramp rising away from that edge); RMB
resets to the full ramp along the current shape.
A weapon or build key cancels.

## Input devices (Task 20)

**Stick dead zone.** Rewired gives each gamepad the hardware definition that matches it
(`matchingCriteria.productGUID`: USB vendor and product ids) and calibrates its sticks with the definition's
`axisDeadZone` (`EXP/Assets/MonoBehaviour/<definition>.asset`), as one radial zone per stick
(`defaultJoystickAxis2DDeadZoneType` 1 in `Input Manager.prefab`). `datagen` reads six definitions into
`input_actions.ron` `pads`: Xbox 360 0.25, Xbox One 0.2, DualShock 4 0.15, DualSense 0.15, Switch Pro 0.2 and
`StandardizedGamepad_Our` ("Gamepad", 0.2: what Rewired gives a pad it does not know). `pad::definition` picks by
the ids Bevy reports, else by gilrs's name (**inferred**: Rewired matches the platform's names with its own regexes),
else the unknown-pad definition (an unknown pad thus gets the Xbox One's numbers). `pad::dead_zone`: nothing inside
the zone, the rest stretched back to 0..1 along the stick's direction (**inferred**: Rewired's calibration code is
not in the build's sources; a calibrated axis starts at 0 at the zone's edge and reaches 1 at full tilt). Bevy's
own per-axis 0.05 is switched off (`pad::raw_axes`). Test: `each_gamepad_gets_its_definition_and_dead_zone`.

**Menus with a gamepad** (`ui/padnav.rs`). The original has two layers:

| Layer | Original | Here |
|---|---|---|
| Shortcuts | Rewired's `UINavigation` map (category 2) raises `ControllerNavigationEvents`; one handler per place: `MainMenuControllerNavigationHandler` (Back = the top panel's back button, `BackButtonHelper`), `PlayScreen...` (Play = Play, Options = change mode), `PauseMenu...` (Select resumes, Options opens the settings, Back closes them, not while a binding listens; Back held 2 s, `_holdTime`, leaves the match, its `loader` ring filling), `ResultScreen...` (Back = Continue or Exit, Play = Play Again), `Spectate...` (bumpers = next / previous target, `SpectateManager.GetNextSpectateTarget`: by player id, wrapping; Back leaves) | the same, each pressing the screen's own button as a click would (every check a click makes still holds); the buttons from `input_actions.ron` `gamepad_navigation` |
| Unity's navigation | every scene's `EventSystem` has a plain `StandaloneInputModule` on Unity's input axes: `Horizontal` / `Vertical` = joystick axes 0 / 1 (the left stick, `dead` 0.19), `Submit` = joystick button 0 (A); `m_RepeatDelay` 0.5 s, `m_InputActionsPerSecond` 10 (`ProjectSettings/InputManager.asset`); a move goes to `Selectable.FindSelectable` (navigation Automatic) | `padnav::Repeat` (first move at once, the second after 0.5 s, then every 0.1 s; a turn by a right angle starts over; `DetermineMoveDirection`'s 0.6 dead zone, the larger axis wins) and `padnav::find` (from the selected button's edge, the best `dot / distance²`); A presses the selected button |
| Glyph hints | `ControllerDependantImage` on 17 buttons outside the settings: the action's glyph while a pad is connected | `padnav::hints` |

**Two deliberate differences:** the original has no `m_FirstSelected` anywhere (a button is selected only by
clicking it) and shows no selection (`Selectable.transition` None on 4145 of the menu's 4214 buttons), so a pad
alone could not start navigating there. Here the first move with nothing selected picks the button nearest the
middle of the screen, and the selected button wears a white outline. The D-pad does not move the selection, as in
the original (its `UINavigation` D-pad actions have no listener and Unity's axes are the left stick).
Tests: `a_held_stick_moves_once_waits_then_repeats`, `the_selection_moves_to_the_best_button_that_way`,
`glyph_hints_sit_on_the_buttons_the_actions_press`, `matchui::tests::the_bumpers_step_through_the_living_by_id`.

**Glyphs** (Controller tab and hints). `InputManager.GetActionGlyph` looks the element's name
(`ActionElementMap.elementIdentifierName`: Xbox `A`, `Left Shoulder`, ...; PlayStation `Cross`, `L1`, ...) up in
`Resources/GlyphsSettings.asset` (`ButtonsType` 0 Default; the fallback names `Button 1`..`4`). `ui.ron` `glyphs`
holds the 23 glyphs and the 4 fallbacks; `pad::glyph_key` maps the template element to the controller's element
name (**inferred**: Rewired's template-to-controller pairing is not in the build's sources; it is by position). With a
gamepad connected the Controller tab shows the glyph image, else the button name as text (as there); Start and Back
have no Xbox glyph, so text stands in (as there). Test: `every_default_binding_has_its_glyph`.

**Magnetic aim assist** (`DEC/LegacyMagneticAimAssist.cs`): behind `AimAssistSettings.UseLegacyAimAssist`, off in
the code's defaults (the remote config could turn it on; not on disk), here `PadSettings::legacy_aim_assist` (off;
no screen sets it, as there). `pad::magnetic` is `GetMoveVector`: the look input bent toward the point of the
target's body-to-head line level with the crosshair (`_aimDirectionAssistanceCurve` of `PolyPlayer.prefab` by the
angle, none past 90 degrees), slowed by the reticule friction (`_reticuleFrictionLowerBound` 0.75 / `UpperBound` 0.8
x the distance factor, clamped to 0.5..0.9 / 0.6..1.1, eased by how fast the target moves across the view, upper
bound 20), plus a pull of `k x 0.05 x 2` (`_assistingDisplacementMultiplierWeb`, `WEB_INPUT_MULTIPLIER`) toward the target when the look goes its way; with it on and a target under
the crosshair, its vector is the whole turn (`WeaponsController.AllowCameraMovement`). No look, no move
(`HandleZeroInput`'s smoothing is the phone's). Test: `the_magnetic_assist_bends_slows_and_pulls`.

There is no physical gamepad on this machine: everything above is tested on the mapping and navigation logic and
with Bevy gamepad events injected (`--auto` `pad:` steps, `pad:LeftStickY=-1` for a stick); a real pad is a Task 22
check (`playtest-checklist.md`).

## Command line

**Without `--connect`, `--mode`, `--script`, `--screenshot` or `--exit-at` the game opens the original's menus**
(since v0.10.0, [ui.md](ui.md)); those flags are developer overrides that start a match straight away, as
before. `--server <host:port>` is the server the menus play online on (default: this machine on port 9800; the
web build: the page's host, or the one set in the settings), `--menu` keeps the menus with `--screenshot` /
`--exit-at`, `--auto <steps>` drives everything unattended ([ui.md](ui.md) §9). Key bindings, mouse sensitivity and
the rest are set in the menus' settings and kept in the profile (`~/.config/rusty1v1LOL/profile.ron`, the browser's
`localStorage`).

`--mode <name>` (default `Practice`; an external mode's id too, [external-modes.md](external-modes.md)), `--seed <n>`,
`--assets <dir>`, `--data <dir>` (the data folder, default `data/` next to the binary, else `data/original`; Task 26),
`--windowed <W>x<H>` (default
1280x720, resizable), `--script <simcli scenario.ron>` (drives the player; its mode and seed apply
unless overridden), `--screenshot <file.png> --screenshot-at <tick>` (repeatable),
`--exit-at <tick>` (the exit line also prints the state hash), `--connect ws://<host>:<port>`
with `--name <name>` (online; see [netcode.md](netcode.md)), `--skin <skin>` (the skin you wear, below),
`--netsim latency=80ms,jitter=20ms,loss=2%` (offline only: a simulated network between the game and its
in-process server), `--camera <x,y,z,yaw,pitch>` (holds the camera in place, for screenshots). The web
build takes no arguments; it reads `?connect=ws://...&name=...&skin=...` (developer overrides), `&server=` and
`&auto=` from the page URL. The scenario format and driver are shared with
`simcli` (`rusty1v1_sim::script`); online, a script's teleports are ignored (only the server
moves players). `--record <file.jsonl>` writes a session recording (below). `--capsules` draws
capsules instead of the character (debugging).

### Visual switches (Task 20)

`--without <name,...>` (web: `&without=...`) switches visuals off, so the same scene can be compared with and without
each (the real-GPU pass, `playtest-checklist.md`). Everything is on by default. An unknown name is refused (the page
ignores a list with one). Code asks `Res<cli::Without>::on("<name>")`.

| Name | What it switches |
|---|---|
| `shadows` | the sun's shadow maps ("Rendering (Task 20)") |
| `skybox` | the scenes' sky (else the old clear colour) |
| `post` | the original's colour pipeline: the scene's sun, ambient probe and gamma-space toon sums, no tonemapping (the original has **no** post-processing; off: the fixed sun, bluish ambient and ACES curve of before Task 20) |
| `foot-ik` | nothing: the build has no foot IK to port ([character.md](character.md) §9 "Gaps") |
| `storm` | the zone wall's and BR platform dissolve's own shaders (else the old unlit wall, the platform just vanishes) |
| `building-fx` | the pieces' opacity by health, break fade, pickaxe shake, creation effect and health bar; the preview's look and slide; the edit tiles and ramp arrows (Task 20, "Building visuals (Task 20)") |
| `skin-fx` | the skins' particle and line effects, the bodies' spawn/death dissolve ([skins.md](skins.md) §6.1) |
| `ability-fx` | the particle modules added in Task 20 (collision, lights, force over lifetime, rotation by speed, curl noise), Combust's and Dash's tints and the `Burning` HUD effect |
| `weapon-fx` | muzzle flashes, tracers, impacts and hit effects from the weapons' prefabs |
| `hud-fx` | HUD effects (vignette, speed lines), crosshair spread, kill-feed animations |
| `transitions` | the win / defeat transition and its slow motion |

### Building visuals (Task 20)

What the original draws around a build piece, ported from `DEC/Building.cs`, `BuildingEffects.cs`,
`BuildingManager.cs`, `FloatingHealthBar.cs`, `ToggleableBuildingPart.cs` and the four piece prefabs
(`EXP/Assets/Resources/Wall|Floor|Ramp|Roof.prefab`), with the player prefab's `PlayerBuildingManager`
(`EXP/Assets/GameObject/PolyPlayer.prefab`). The numbers are read by `tools/scripts/building_fx_assets.py` into
`ignored/assets/fx_building/` (`building.ron`, and the creation effects' particle systems in `fx.ron`,
[assets.md](assets.md)); `building_fx.rs` draws them. Switch: `--without building-fx` (or no folder) gives the
older look: opaque pieces that vanish at once, an unlit tinted preview that jumps, see-through edit boxes.

| What | The original | Here |
|---|---|---|
| Opacity by health | `Building.GetBuildingAlpha`: `Mathf.Lerp(_minAlpha, _maxAlpha, Health / MaxHealth)` with the prefabs' `_minAlpha` 0.5 and `_maxAlpha` 1 (the code's defaults 0.4 and 0.8 are overridden); `SetPlacedColor` / `UpdateBuildingAlpha` give the material the creator's colour with that alpha, and `PlayerColors.GetBuildingColor()` is white, so only the alpha shows. `BuildingEffects.SetColor` switches the material to `SGUtils.RenderingMode.Transparent` (blended, `_ZWrite` 1) when the alpha is not 1 and back to opaque when it is | 1:1: full health opaque, half 0.75, none 0.5; the piece's own copy of its toon material, blended and writing depth (`ToonMaterial::set_piece_color`); a piece at full health keeps the shared material. Pieces start at full health (`BuildingsSettings.InitialHealthPercentage` 1), so a new piece is opaque |
| Break fade | `Building.Die` (`TakeHit` with `isLocal`: only on the client whose hit took the health to 0): `DieAnimationCoroutine` fades the material's alpha from what the last hit left (`_minAlpha`, the health being 0) to 0 over `_destructionAnimationDelay` 0.25 s, then the piece goes; on the other clients and for a collapse `OnDestroyReceived` removes it at once. `_destructionEffectParticles` is unset in all four prefabs | 1:1: a piece the own hit broke fades 0.5 to 0 in 0.25 s (`dying_alpha`); every other removal is immediate |
| "Dissolve" | the prefabs carry a `DissolveEffect` with `Building_Dissolve.mat` and `_dissolveLength` 3, but nothing drives it: `BuildingEffects.UpdateDissolvingBricksPhase` has no caller and `ApplyCreationEffect` only reads the length | not drawn, as in the original (dead code) |
| Shake | `BuildingEffects.PlayShake` when the hit's weapon has `EffectsSettings.PlayHitAnimationForBuildings` (only the five pickaxe assets): the legacy `Shake` clip scales the piece 1, 0.95 at 1/30 s, 1, 1.05 at 0.1 s, 1 at 0.133 s | 1:1 on every melee hit on a piece (`shake_scale`, the clip's Hermite curve) |
| Creation effect | `BuildingEffects.ApplyCreationEffect` from `PlaceBuilding`: `_creationEffectParticles` plays when `Building.IsTouchingGround()` (`WallBuild_VFX` on walls and ramps, `FloorBuild_VFX` on floors and roofs, each at its place in the prefab, scale 0.5) | 1:1 through Task 18's particle port (`building/Wall`, .. of `fx_building/fx.ron`); ground contact is the sim's test (a map collider within `sizeXY / 2` of the slot) |
| Health bar | `FloatingHealthBar` on the prefab's `HealthBar` quad (1 m x 0.03 m, 1.93 m above a wall's centre, 0.66 a floor's, 0.87 a ramp's, 2.27 a roof's), `AlignToCamera`, `UI/HealthBar` with `greenred.png` and `_Fill` = health / max. `OnValueChanged` shows it while under the maximum and starts a coroutine that hides it `_timeToShow` 2 s later; it is called for the own hits (`isLocal`) and for every heal (`RestoreHealth`) | 1:1 timing, including that an older change's coroutine hides the bar a newer change showed (`BarState`); the shader's body is not in the export: drawn as the texture's two pixels, green for the filled part from the left and red for the rest, unlit **(inferred)** |
| Preview | `BuildingManager` instantiates the piece itself and `SetBuildingPossibleColor` / `SetBuildingImpossibleColor` give it `buildingRightColor` (0.481, 0.518, 0.972, alpha 0.431) or `buildingWrongColor` (0.8, 0, 0, alpha 0.431): the piece's own lit material, tinted and see-through | 1:1: the piece's model with its toon material in that colour (before: an unlit flat tint) |
| Preview slide | `Building.MoveRenderer`: when the preview's slot changes, its renderer moves from where it is drawn to the new slot over `PlayerBuildingManager.animationDuration` 0.04 s along `animationCurve` (keys 0, 0.50 at 0.24, 0.76 at 0.50, 0.89 at 0.75, 1), and turns the same way (`RotateRendererCoroutine`: a floor or roof turned in place keeps its old rotation, which looks the same) | 1:1 (`slide_at`); a capture runs one 0.05 s tick per frame, so there the slide is over within the frame |
| Editing: the piece | `Building.SetEditing`: a wall gets the colour (0, 0, 0, 0), every other piece `buildingEditingColor` (1, 1, 1, alpha 0.235), in its last confirmed shape; `StopEditing` gives the placed colour back | 1:1 (the older look hid every edited piece and previewed a ramp's new shape, which the original does not) |
| Editing: tiles | `EditLayout`'s cubes with `ToggleableBuildingPart`: `toggledColor` (0.099, 0.404, 0.75), `untoggledColor` (0.643 grey), `errorColor` (0.978, 0.043, 0.140) while the pattern is no shape; material `EditLayout Floor.mat` (`Shader Graphs/BuildingOpaqueShader`, lit, metallic 0.82, smoothness 1). A roof's tiles (`PyramidToggleableBuildingPart`) move by `diff` (0, 0.2, 0 in the prefab; the code's default is 1) while off and are all blue, or all grey while the pattern is no shape. No hover highlight | 1:1 places, sizes, colours and the roof's lift; a `StandardMaterial` with the same metallic and smoothness stands in for the shader graph **(inferred)** |
| Editing: arrows | a ramp's four arrow tiles carry an `Arrow` object (a Unity plane with `arrow.png`, Sprites/Default) shown while the tile's `ToggleDirection` is LEFT, RIGHT, UP or DOWN, turned about its z by `rotArr` (90, 270, 0, 180) | 1:1 from `RampEdit`'s directions; the plane's texture layout is Unity's built-in mesh's **(inferred)**, checked against the directions' names |

Not ported: `BuildingPart`'s collider activation and `RepositionPlayer` are gameplay (the sim's); the occlusion portal
(`_occlusionPortal` is unset in the prefabs); `SettingsPanel.BuildingColors` (always on, and the colour is white).

Tests: `building_fx.rs` (`opacity_follows_health`, `a_piece_takes_its_colour_from_health_or_the_edit`,
`a_broken_piece_fades_from_half_to_nothing`, `the_shake_clip_squeezes_then_swells`,
`the_preview_slides_along_its_curve`, `the_health_bar_shows_for_two_seconds_after_a_change`,
`the_arrow_plane_keeps_unitys_layout`), `pieces.rs` (`edit_tiles_take_the_prefabs_colours`), `toon.rs`
(`task_20_effects_set_their_uniforms`), and the script's `--test`.

### Choosing a skin (Task 09)

`--skin <skin>` (web: `&skin=<skin>`) names one of the 27 skins of `data/original/skins.ron`
([skins.md](skins.md)) by its id (`lol.1v1.playerskins.pack.quick.cyber`), by the id without its
`lol.1v1.playerskins.pack.` start (`quick.cyber`, `68`; the plain mannequin is `Default`) or by its name
(`"Cyber Quick"`, any case, whole). Nothing given: the
original's default for new players, `Quick`. A value that matches no skin stops the start and lists the
ids. The skin goes to the server in the join message and comes back to everyone in the roster, so every
player is drawn in the skin they chose. The skin cannot change during a session: restart to change it.

```sh
cd /home/thesupersupersigma/rusty1v1LOL && cargo run --release -p rusty1v1-client -- --skin quick.cyber
cd /home/thesupersupersigma/rusty1v1LOL && cargo run --release -p rusty1v1-client -- --connect ws://<tailnet-ip>:9800 --name Super --skin 68
```

Web: `http://<lan-ip>:8787/?connect=ws://<lan-ip>:9800&name=Super&skin=quick.cyber`. A skin with no
file (CI packages, or a file that does not load) is drawn as the default skin, then as the character's
own body, then as a capsule ([skins.md](skins.md) §5).

## Debug overlay and session recordings (Task 07)

Nobody can feel the game on tsss-server, so the client measures itself.

**F3** shows the overlay (top left), native and web:

| Line | What it says |
|---|---|
| fps, frame avg / p99 / worst | frame time over the last 5 s; a worst far above the average is a hitch |
| tick, ticks this frame | the newest predicted tick; sim ticks run in this frame (20 Hz, so 0 or 1 at 60 fps) |
| ping, input lead | round trip (lowest in 5 s: command sent → the server holding it, seen in a snapshot); how many ticks early the server holds my commands (below 0: late, the server guessed) |
| snapshots, newest | snapshots per second (20 expected) and how old the newest one is |
| interpolation delay | how far in the past the other players are drawn |
| prediction error, corrections | the server's own player against what this client predicted for that tick (should be 0.000 on a LAN); corrections per second that moved the drawn own player, and their mean size |
| traffic | bytes per second in and out |
| window focused | a background tab or unfocused window is throttled by the system |

**Recording:** natively `--record <file.jsonl>` records the whole session; in the web build **F4**
starts a recording and F4 again stops it and downloads `rusty1v1-<date>.jsonl`. The file is JSON
lines, one record each (format and example in `crates/protocol/src/record.rs`): a `start` line, then
per frame (`frame`: real time, frame time, render alpha, ticks run, camera position and look, where
the own and the other players were drawn, focus), per command (`input`: label and buttons), per
snapshot (`snapshot`: arrival time, server tick, lead, the own player on the server against the
prediction for that tick, the correction applied). About 1 MB per minute.

**Report:** `cargo run --release -p session-report -- <file.jsonl>` prints frame-time spikes, how
often and how far the own player and the camera jumped, prediction errors and corrections,
snapshot gaps, input lead and clock drift, the other players' jitter, and which of the causes
below the numbers point to.

**How to send me a recording:** if something feels wrong, press F4, play the bad part for about
60 s, press F4 again, and copy the downloaded file to
`\\<server>\<share>\rusty1v1LOL-builds\recordings\` (on tsss-server:
`/storage/actuallyStorage/rusty1v1LOL-builds/recordings/`). Say what you did and when it felt bad.

## Smoothness pass (Task 07, v0.7.0)

The first play test (2026-12-06: web build in ungoogled-chromium, server and web on tsss-server,
two players in two tabs of one browser, home LAN) connected and worked, but movement and camera
stuttered and rubber-banded. Measured with the headless harness (`crates/client/src/sim/smooth.rs`:
the client's frame logic with simulated frame timings, walking straight and then turning with the
mouse, offline and through the in-process server with a second, scripted player; "before" is
v0.6.0's frame logic) and with a real server and two Linux clients under Xvfb (`--record`,
`session-report`; 16 fps on the software GPU). The causes, as `session-report` numbers them:

| # | Cause | Real? | Evidence | Fix | Before → after |
|---|---|---|---|---|---|
| 1 | Mouse look at tick rate | No | Look was already applied every frame (v0.5.0); the camera is the sim's `World::camera_at`, the same function the server aims with, around the drawn position | none | harness: 0 frames with mouse input and no turn, before and after |
| 2 | Own player drawn at tick positions / snapping | Partly: it was interpolated, but a correction mid-tick moved it at once | Server nudging the player 0.3 m | correction fades over ~100 ms, snaps over 2 m | largest step in one frame 0.31 → 0.13 m at 60 Hz, 0.45 → 0.25 m at 30–90 Hz (a normal step: 0.125 / 0.25 m) |
| 3 | Reconciliation churn | Only browser against native server | No mispredictions natively, even with 80±20 ms and 2 % loss; but glibc and wasm `sin`/`cos` differ in the last bit for 2.5 % of angles | `libm` for all sim trigonometry (changes 2 of 12 `simcli` hashes, events the same to the centimetre) | real run: 0 of 1191 snapshots mispredicted |
| 4 | Other players | **Yes: the rubber-banding** | Drawn between two snapshots picked per client tick: a tick without a new snapshot stepped them back | own clock with an adaptive delay, rotation interpolated, no extrapolation | harness 80±20 ms, 2 %, 60 Hz: 58 steps back and 35 pops in 6 s → 0 and 0; uneven frames without latency: 10 → 0; real run: speed spread 43 % → 2 % |
| 5 | Frame pacing / fixed step | Yes | Bursts of up to 6 commands and skipped ones to keep the clock; the first frame after joining (3 s on the software GPU) made it catch up 20 ticks at once | own fixed-step clock steered by time scale; clock still while "Starting..." | own player speed spread at 80 ms: 9 % → 0.02 % (harness), 15 % → 3 % (real run); input lead −57..+23 → +1..+3; 20 ticks in the first frame → 0 |
| 6 | Background tabs | **Yes, in that setup** | A hidden tab draws no frames and sends nothing; the server repeated the last held keys for ever, so that player kept running for the other one | server lets go of the keys after 250 ms; F3 shows when frames stopped; play in two windows | test: a silent player stops after 5 ticks |
| 7 | Web build speed | Size, yes | 56.5 MB wasm | `web` profile (fat LTO, one codegen unit), `wasm-opt -O` | 56.5 → 42.1 MB (10.4 MB gzipped); build 10 → 22 min |
| 8 | Server polling | Not for smoothness (ticks 50 ms apart within 1 ms before too), CPU yes | WebSocket threads woke every 1 ms | blocking reader, waiting writer, loop sleeps to the tick | CPU idle 1.25 → 0.27 %, two bots 8.9 → 1.5 %, two clients 4.8 → 0.8 % of a core |

Not measurable here: how a real browser paces frames, WebGL shader compilation, and how the web
client feels. That is what the checklist below is for.

## Lag spikes at the match start (Task 12, v0.12.0)

Play test 4 had slight lag spikes; Task 11 found the server clean and suspected first-use work in the
client. Measured with a scripted match start (`target/task12/lagrun.sh`: a server and two native clients
under Xvfb, one wearing a non-default skin and shooting, the other recording with `--record`;
`session-report`) and a traced client (`--features bevy/trace_chrome`, the trace read per system):

* What the match start loaded: every skin a player could wear arrived when the roster named it, the map's
  meshes and textures when the match began, and the in-match HUD's 327 sprites when it first showed.
  **Now the skins and sprites load at boot, behind the loading screen** (`boot.rs`: every skin, every sprite of
  `ui.ron`; 23 MB of skins), **and "Starting..." waits for the match's map art** (`main.rs`: no time limit while a
  map mesh is loading; ~100 MB for all maps, so not at boot). Asset loads after the match setup: **327 → 0**.
* First-use GPU work (pipelines for a model or material the first time it is drawn: a build piece, its ghost,
  a weapon, the shot flash) now happens behind "Starting...": `warmup.rs` draws every model part and every
  material once with an offscreen camera of the main camera's settings (156 models) and drops it when the
  game clock starts.
* Frame times on the software GPU (6-8 fps): every slow frame was already behind "Starting..." (the clock
  waits up to 5 s for fast frames, `main.rs` `Warm`), before and after: in play the worst frame was 149 ms
  before and 157 ms after (median 116 → 122 ms), none over 250 ms. The difference shows on a real GPU or in a
  browser, where the clock starts after five fast frames and late assets used to arrive in play: that part
  can only be confirmed by a play test (F3/F4 there).
* Still in the first frames: one 1.8 s texture preparation 1.7 s after the setup (runtime images such as the
  text atlases of the HUD's fonts), and 1 s preparing the light's shadow maps; both behind "Starting..." here.

## Playtest checklist

1. **Offline first.** Open the web build without `?connect=` and walk, turn, build and shoot. Press
   **F3**: fps around your screen's rate, "ticks this frame" 0 or 1, "prediction error 0.000".
   If it is already jerky offline, it is not the network.
2. **Online in two separate windows or two devices, never two tabs of one browser**: a background
   tab draws no frames and sends nothing (since v0.7.0 its player stops after 250 ms, but you
   cannot play it). Put the windows side by side, or use the PC and the Chromebook.
3. In each window: F3. Online you want snapshots about 20/s, input lead 1–3, prediction error 0.000,
   corrections 0/s, and "window focused".
4. **If anything feels wrong:** press **F4**, play the bad part for about 60 s, press **F4** again
   (the browser downloads `rusty1v1-<date>.jsonl`), and copy the file to
   `\\<server>\<share>\rusty1v1LOL-builds\recordings\`. Say what you did and when it felt
   bad. Natively: `--record session.jsonl`.

Rebuilding the web build (about 25 minutes on tsss-server):

```sh
cd ~/rusty1v1LOL && tools/build-web.sh
```

Restarting both servers (Ctrl-C the old ones in their terminals first). The game server, bound to
tsss-server's LAN address as in the first play test **(inferred)** (or its tailnet address
`<tailnet-ip>`; never `0.0.0.0` or a public address):

```sh
cd ~/rusty1v1LOL && cargo build --release -p rusty1v1-server && target/release/rusty1v1-server --bind <lan-ip>:9800
```

The web server for `dist/web/` (port 8787; LAN and tailnet only, never forwarded):

```sh
cd ~/rusty1v1LOL && tools/serve-web.sh
```

Then open `http://<lan-ip>:8787/?connect=ws://<lan-ip>:9800&name=Super` in one window and
`...&name=Friend` in another (or the tailnet addresses, see [netcode.md](netcode.md) §10). Reload
with the cache bypassed (Ctrl+Shift+R) after a rebuild.

## Asset loading

* **Asset folder:** `--assets`, else `assets/` next to the binary (`dist/` builds), else
  `ignored/assets/` of the repository. Web: `assets/` next to `index.html`.
* **Data pack:** `data/` next to the binary or `index.html`, else `data/original/`. It loads through a
  second Bevy asset source (`data://`), so native and web share the code. A missing or invalid data
  pack is fatal.
* Everything goes through `manifest.ron`. A missing manifest, entry or file means a placeholder and a
  warning: flat green ground, the sim's colliders drawn in brick, a box for a weapon, silence.
* Used entries: `textures/ground` (tiled 10x10, offset 0.25, `Ground08.mat`), the four
  `building/*_prefab` GLBs, `weapons/*`, `audio/*` (volumes from `AudioClipsMapping`; only without `audio18/`,
  "Audio (Task 18)"), and
  `player/character` and the `player/skin/<id>` skins when present (the build scripts copy them only if
  they exist; skins load when the match shows them, your own and the default during the loading screen).
* Building prefabs: one child node per shape option (matched by `building.ron` option name); only
  `Builds_Brick` meshes are drawn. The option node's transform comes from `building.ron` and the edit
  pattern; each mesh set sits under the 180 deg Y turn of [coordinates.md](coordinates.md). A
  `Door` child is kept apart and turns about the sim's hinge by the piece's door angle.
* glTF materials are made matte (AssetRipper leaves metalness at the glTF default 1).

### Map art (Task 11)

The maps other than NormalMap draw their `props` (`scene.rs`): Unity's cube and plane built in code, other
meshes from `maps/meshes/<name>.glb`, textures from `maps/textures/<name>.png` (repeating: materials tile them).
Since Task 12 each prop has its own material (`MapLayout::materials`: the shader's name, colour, texture and
tiling, emission texture and the numbers below): Toony Colors Pro 2 shaders (`BasicToonShader`, `FadeToonShader`,
`PlayerToonShader`...) draw with the toon material and the material's own ramp, highlight, shadow, specular and
rim numbers; URP Unlit and particle shaders unlit; URP Lit and anything else (shader graphs: inferred) as a lit
standard material with its colour, texture, `_Metallic`, `_Smoothness`, emission and `_Surface` (1 = blended).
Until v0.11.0 every prop used the ground's toon numbers. A statically batched renderer (`m_StaticBatchInfo`) draws
only its sub-meshes of the scene's combined mesh, in world space (`Prop::submeshes`, Task 12). Pickups and crates:
`items_view.rs` (weapon models, crate art from the BR family, plain shapes for the rest). `python -I tools/scripts/map_assets.py` copies them from the rip into
`ignored/assets/maps/` (never committed). GLBs load as `Gltf` (the client's `GlbBytesLoader` also claims
`.glb`, so an untyped labelled load would go to it). Maps without props draw their solid boxes grey.

## Rendering (Task 20)

`crates/client/src/render20.rs` gives each match the light of its scene, from the map's `render` block
([datapack.md](datapack.md): `tools/scripts/render_tables.py` reads the build's level files, `datagen` adds the
pipeline asset's shadow numbers) and the sky files of `ignored/assets/render20/sky/` (`tools/scripts/render_assets.py`,
[assets.md](assets.md)). Drawing only; switches `shadows`, `skybox`, `post` ("Visual switches").

**What the original renders with.** URP in **gamma space** (`ProjectSettings.asset` `m_ActiveColorSpace: 0`), forward
renderer `ForwardRenderer.asset` with no renderer features and **no post-processing** (`postProcessData: {fileID: 0}`;
every camera has `m_RenderPostProcessing: 0` and `m_Antialiasing: 0`; the export has no `VolumeProfile`), HDR off
in all three pipeline assets, no lightmaps (`m_EnableBakedLightmaps: 0`, `m_EnableRealtimeLightmaps: 0`), no fog in
any playable scene. The settings screen's quality (`DEC/QualitySettings.cs`; `MainMenu.unity` `_qualities`) picks a
pipeline asset: Low → `UniversalRP-LowQuality`, Medium → `-MediumQuality`, High → `-HighQuality`. Its default is
High on Steam and **Low in the browser build** (`SettingsPanel.cs:373`: `Init(PlatformManager.IsSteam ? 2 : 0)`), and so
is the port's since Task 23 (`profile.rs`: native High, web Low): the web draws no shadows until the player chooses High
in Settings. The mobile builds picked by the device's tier (`SettingsPanel.cs:329, 355`, `Utils.cs:310-326`: tiers 1-2 Low,
0, 3 and 4 Medium, 5+ High); the port has no mobile build. Unity's own per-platform levels (`QualitySettings.asset`
`m_PerPlatformDefaultQuality`: Standalone 5, WebGL 3) hold only until the menu scene's panel sets the player's. A web
player whose profile was saved before Task 23 keeps the High it holds (the file does not say whether it was chosen).

| Effect | Original (source) | Here | Native | Web (WebGL2; the WebGPU build as native, but MSAA off) |
|---|---|---|---|---|
| Sun | the scene's one active directional light: colour, intensity, rotation (`Map/Light/Directional Light`; NormalMap (1, 0.957, 0.839) × 1.1) | the same numbers: Bevy's illuminance is set so the toon shader gets back `m_Color × m_Intensity` exactly (`sun_light`, test) | yes | yes |
| Ambient | `RenderSettings` ambient probe (skybox ambient: the build's `m_AmbientProbe` × `m_AmbientIntensity`; flat: `m_AmbientSkyColor`), sampled per normal by `SampleSH9` | the same nine coefficients per channel as Unity's seven `unity_SH*` constants (`sh_constants`, tests), sampled per normal in the toon and storm shaders; standard materials get the probe's average | yes | yes |
| Shadows | High only (`m_MainLightShadowsSupported` 1; Low, Medium 0): distance 50, 2 cascades split at 0.25, border 0.1, a 2048 atlas, depth and normal bias 1 texel, soft (`m_SoftShadowsSupported` 1) when the light says soft (`m_Shadows.m_Type` 2: NormalMap, Clash, LOL Ball, CityMap; 1 hard elsewhere); strength 0.4 | Bevy's cascaded shadow map with the same distance, cascades (no overlap, as URP) and a 1024 map per cascade (URP's tile in the 2048 atlas); biases converted from texels **(inferred**, `biases`); soft = `Gaussian` filtering, hard = `Hardware2x2`; strength, the fade over the last 10 % and `ramp *= atten` in the toon shader as the build's compiled `BasicToonShader` does ([character.md](character.md) "Toon shading, exactly") | yes | one cascade over 50 m with the whole 2048 map (Bevy's WebGL2 limit) |
| Shadow casters | every renderer with a shadow pass | everything but see-through, unlit and particle materials (`no_shadow`) | yes | yes |
| Skybox | `m_SkyboxMaterial`: `Skybox/Procedural` (most maps; the sun disc where the light is), `Skybox/Cubemap` (`Town_BR_Skybox_01`, `Skybox_WesternUFO_BR_mat`), `Bakery/Skybox` (`NightSkyChristmas`) | baked to six faces by `render_assets.py`: the procedural shader's own sums per pixel (it agrees with Unity's own reflection probes of the same skies to 0.5/255 on average, `--test`), cubemaps × `_Tint` × 2 × `_Exposure`; Bevy's `Skybox` at the brightness that shows the file's colours | yes | yes |
| Colour pipeline | gamma space, no tonemapping, LDR | the toon and storm shaders compute in gamma like the original and hand the GPU linear values; the camera's tonemapping is `None` | yes | yes |
| Bloom, colour adjustments, vignette, depth of field | none (no post-processing) | none | — | — |
| MSAA | High: 8×; Low, Medium: off | High: 4× (Bevy's portable maximum); Low, Medium: off | yes | off (as before: WebGL2 build without multisampling) |
| Fog | off in every playable scene | none; `datagen` refuses a scene with fog | — | — |

Not ported: the reflection probe (the scene's sky as `unity_SpecCube0`) on URP Lit materials. It matters for the
few glossy URP Lit props, the Box maps' cage (`1v1BoxWall*`, `_Smoothness` 1, see-through): in the original its
faces reflect the sky more and more towards grazing angles; here, lit by the sun and ambient alone, the sideways
faces come out slate grey where the old look (`--without post`, strong ambient) had them white (Bevy's environment
map needs a prefiltered cube, which WebGL2 cannot make at run time) **(inferred: how bright they were is for the
Mac pass)**. Also the reflection's share in the storm graphs' URP Lit (2 % of the blurred sky), the additional
(point) lights of props and effects, `PumpkinBallFarm` (no sky; not a ported map), `BR_Western New` (trilight
ambient and fog; not a ported map).

**Frame time (lavapipe, software Vulkan; meaningless for a real GPU, only relative).** Median frame time over the 293 frames the client counts in a 300-tick offline lockstep run
(`--exit-at 300`, the client's own `capture` log line), 1280x720, on a machine shared with other builds (±20 %):

| Run | Practice | BR_City (BattleRoyaleFirstMatch, 16 players on the platform) |
|---|---|---|
| all on | 265 ms | 259 ms |
| `--without shadows` | 240 ms | 248 ms |
| `--without skybox` | 263 ms | 302 ms |
| `--without post` | 286 ms | 365 ms |
| `--without shadows,post,skybox` | 125 ms | 207 ms |

Each switch alone is within the noise; all three off together saves a third to a half on lavapipe. Software-rendered
screenshot runs stay practical with everything on (a 300-tick run is about 1.5 minutes); runs that only need the
picture can pass `--without shadows,post,skybox`.

## Builds

Each script has `--help`. All output goes to `dist/` (gitignored: it contains game assets). Only
`Mesh`, `Texture` and `Audio` manifest entries are copied, and the skinned `player/character` and
`player/skin/<id>` GLBs (the 27 skins add 23 MB; releases carry no assets at all).

| Script | Output |
|---|---|
| `tools/build-linux.sh` | `dist/linux/` (`rusty1v1`, `assets/`, `data/`) |
| `tools/build-web.sh` | `dist/web/` (`index.html`, `rusty1v1.js` and `rusty1v1_bg.wasm` for WebGL2, `rusty1v1_webgpu.js` and `rusty1v1_webgpu_bg.wasm` for WebGPU since v0.25.0, `assets/`, `data/`; `--only webgl2\|webgpu` builds one, "WebGPU and WebGL2"); installs the `wasm-bindgen-cli` version of `Cargo.lock` into `target/tools/`; builds with the `web` profile (fat LTO, one codegen unit) and runs `wasm-opt -O` if installed (`cargo install wasm-opt --locked --root target/tools`, done on tsss-server). v0.9.0: the wasm is 44.2 MB (42 MB in v0.8.0), `dist/web/` 88 MB with the assets (43 MB: the 27 skins 23 MB, the character 8.7 MB) and the data (3 MB); 15 min to build, 16 with `wasm-opt` |
| `tools/build-windows.sh` | `dist/windows/`, `dist/rusty1v1-windows-x86_64.zip`, copied to `/storage/actuallyStorage/rusty1v1LOL-builds/` |
| `tools/serve-web.sh [--port 8787]` | serves `dist/web/` on `0.0.0.0` with the right MIME types |

Development on Linux: `cargo run -p rusty1v1-client --features dev` (Bevy dynamic linking, native
Linux only). The dev profile optimises dependencies (`opt-level = 3`).

## WebGPU and WebGL2 (Task 27, v0.25.0)

Bevy draws through wgpu, which in a browser sits on **WebGL2** or **WebGPU**, chosen when the wasm is built: Bevy's
`webgpu` feature turns WebGL2 off in that build. So `tools/build-web.sh` builds the client twice into one folder,
sharing `assets/` and `data/`:

| Build | Files | How |
|---|---|---|
| WebGL2 | `rusty1v1.js`, `rusty1v1_bg.wasm` (the names of old) | `cargo build --profile web -p rusty1v1-client --target wasm32-unknown-unknown` |
| WebGPU | `rusty1v1_webgpu.js`, `rusty1v1_webgpu_bg.wasm` | the same with `--features bevy/webgpu` (Bevy's own feature; we add none) |

cargo keeps both builds' crates side by side in `target/`, so a rebuild of one does not undo the other's. `--only
webgl2` or `--only webgpu` builds one (quick tests) and removes the other's files; a site (`build-site.sh`) needs both.

**The page picks** (`crates/client/web/index.html`): WebGPU when `navigator.gpu` exists **and**
`navigator.gpu.requestAdapter()` gives an adapter (within 3 s), otherwise WebGL2; with neither it says so. It logs
`graphics: the <webgpu|webgl2> build`. **`?gpu=webgl2`** or **`?gpu=webgpu`** forces one (`/?gpu=...` is redirected
to the game like `/?connect=...`, and goes with `&connect=`, `&without=` and the rest).

**The fallback:** if the WebGPU build fails before the game has started (the client sets `window.rusty1v1Started`
after five seconds of frames, `render20::started`: not after the first frame, because a lost device is reported a few
frames late; the loading screen shows far longer than that), the page says "WebGPU did not start; switching to WebGL2" and reloads itself with `gpu=webgl2`
added to its address (the rest of the query kept as written). That address forces WebGL2, so the fallback happens at
most once and cannot loop. A failure is either a page error or unhandled rejection (a panic: no adapter, a refused
limit) or a **render error** (a lost device, an invalid pipeline), which throws nothing: Bevy logs it and quits. So
the client replaces Bevy's `RenderErrorHandler` on the web with `render20::render_error`, which calls the page's
`window.rusty1v1Failed` first and then quits as Bevy does. An error after that is the game's own and does not
switch.

**Where players see it:** Settings → General, small under the graphics quality ("WebGPU", "WebGL2"; natively the
backend's name, e.g. "Vulkan"), and the F3 overlay's last line (`graphics WebGPU (<adapter>)`), both from Bevy's
`RenderAdapterInfo` (`render20::backend_name`).

**What stays the same:** gameplay (the sim does not know), protocol 10, and the defaults: the web's quality is Low
whichever build runs (the original's browser default, "Rendering"), MSAA off on the web. A WebGPU device has storage
buffers, so `render20::gl_class` gives it its two shadow cascades at High (Task 26), as natively.

**Testing it:** headless Chromium here (playwright's chromium-1255) has `navigator.gpu` but **no adapter** as it
comes. `--enable-unsafe-webgpu` gives it SwiftShader's software adapter (vendor `google`, architecture `swiftshader`),
but alone its device is **lost** right after Bevy creates it ("A valid external Instance reference no longer exists",
before any frame); with `--enable-features=Vulkan --use-vulkan=swiftshader --use-webgpu-adapter=swiftshader` as well
it works (found in Task 27; the first finding is why render errors fall back too). `node tools/web-smoke.mjs --gpu
webgpu` runs every check on that browser (the page picks WebGPU by itself), the default `--gpu webgl2` on the plain one
(the page picks WebGL2), and each game run checks the backend wgpu logged (`backend: BrowserWebGpu` / `backend: Gl`).
`--only fallback-no-adapter` opens `?gpu=webgpu` on the plain browser (the build panics: no adapter) and
`--only fallback-device-lost` the page on `--enable-unsafe-webgpu` alone (the page picks WebGPU, the device is lost);
both expect one reload into WebGL2 and the menus. Both run with the default `--gpu webgl2`.

**Compared (Task 27, SwiftShader both, the default Low quality):** the same scenes from both runs' screenshots (menus,
matchmaking, results, Practice offline and online, AimTrainer, a party lobby) look the same: the sky is identical to the
pixel, the ground differs by about one level in 255 on average (at most 13-23: texture filtering and rounding of two
drivers), the menus differ only where the character animates. Differences that are timing, not drawing: particles and
the spawn effect caught at other moments, and the Zombies run's "start" shot, which the WebGPU page took after the
player had already lost (the room keeps running on the server). No backend bug found. Not compared here: High (the
WebGPU build's two shadow cascades against WebGL2's one, "Rendering") and a real GPU; both are for the real-GPU pass.

## Web smoke test (Task 08)

```sh
cd ~/rusty1v1LOL && tools/build-web.sh && cargo build --release -p rusty1v1-server && node tools/web-smoke.mjs --shots ignored/screenshots/task08
```

Serves `dist/web` on 127.0.0.1, starts a server, and in headless Chromium (software WebGL2) loads
the page without and with `?connect=`, waits for the page to go into the game (no click gate since Task 15), waits for the game's `playing` log
line, holds W for 2 s and fails on any panic, page error or shader error (`--only offline|online` for one).
Since v0.9.0 the online page wears a skin (`&skin=quick.cyber`), so the toon material and the skin loading
are exercised in the browser too. Since v0.10.0 the offline page goes through the menus (name, mode select's
Free Build, Play) and a third run, `flow`, opens two pages against a lobby server and plays the menus' online
flow twice: Matchmaking 1/2, the match (scripted players, `&auto=`), the result screen, Play Again, matched
again (`--only flow`; [ui.md](ui.md) §9). 2026-12-07: offline, online and flow all `ok` (screenshots in
`ignored/screenshots/task10/web/`).

**Since v0.13.0 (Task 13)** every page comes from `rusty1v1-server --web-root` (one port for the page and the game),
the flow pages name no server (they derive it from the page), `--only boot` measures the boot (time and bytes to the
menus; `--web <dir>` for another build) and `--only flow-tls` plays the flow over `https`/`wss` through a local TLS
endpoint (the tunnel's dress rehearsal).

**Why the two-page flow failed 3/3 in Task 12:** not the game. The harness started `tools/serve-web.sh` with its
output piped and never read it; Python's `http.server` writes a log line per request, so after ~400 requests (the
first page's boot plus part of the second's) the 64 KB pipe was full, the request thread writing its line blocked,
and the other request threads waited on that stream's lock: the second page's last ~65 requests never finished, it
never reached the menus, and the first page waited in *Matchmaking 1/2* until the step timed out. Shown on the
v0.12.0 build and harness (2026-12-09): it fails as before; the same build passes with the harness draining the pipe,
and also with the files served by `rusty1v1-server`. Fixed in the harness (every child's output is drained).

**Lazy skins (Task 13):** boot loads only the equipped skin and the default one; the locker loads a skin when it shows
it, and a room's roster loads its skins behind "Starting..." (the match clock waits for them like for the map's art,
`main.rs`), so nothing loads mid-match. Measured with `--only boot` (headless Chromium, localhost, 2026-12-09):
v0.12.0: menus after ~12.8 s, 457 requests, 145 MB, 27 skin files; v0.13.0: menus after ~11.5 s, 431 requests,
122.7 MB unpacked and **54.6 MB over the wire** (gzip copies), 1 skin file. The rest is the wasm (46 MB, 11.6 MB
gzipped), the UI sprites and the character.

**Why the offline page did not load (playtest 2):** the in-memory pipe between the game and its
in-process server read the system clock (`Instant::now`) even without a network simulator, and the
browser has no clock in Rust's std: `panicked at library/std/src/sys/time/unsupported.rs` right after
"match: mode Practice". Online the pipe is not used, so that worked. Fixed in v0.8.0: the clock is
only read with `--netsim` (native only).


Since v0.14.0: `--docker <image>` runs every server from the Coolify image, `--lobby <url>` sends the boot, flow and
`party` runs to a running server (the compose test project), and `party` signs two pages in as LAN guests, makes them
friends and a party, and checks the leader's Play takes both into one match (`docs/port/deploy.md` §8).
## Performance on a laptop (v0.27.0)

Measured on a laptop with an i7-1265U and Intel Iris Xe graphics (Windows, Vulkan, High quality, a 1920x1020 window,
60 Hz with vsync, on mains power), 12 s of an offline match with `--auto "...;bot:shooter"` and `--record`:

| Mode | v0.26.1 | v0.27.0 |
|---|---|---|
| Free Build, the bot building | 57 fps | 60 fps |
| Free Build, the bot shooting | 57 fps | 60 fps |
| Zombies | 49 fps | 60 fps |
| Showdown Practice | 45 fps | 60 fps |
| Aim Trainer | 53 fps | 60 fps |

60 is the screen's rate. The GPU was half idle before: one thread did too much. A build with `--features
bevy/trace_chrome` (`TRACE_CHROME=<file>`) showed what, in Showdown Practice, per frame:

* 10 ms: Bevy laid out, clipped and stacked the hidden screens too. They leave its tree now (`ui/park.rs`, [ui.md](ui.md) 8.2).
* 2.7 ms while the waiting platform dissolves: every surface had a material of its own, sent to the GPU every frame.
  Surfaces that share a material share its dissolve; the zone wall's is written only when it changes.
* 1.5 ms: footsteps looked every build piece up again for every foot.
* 1.6 ms: the settings page was filled and read while closed.

## Performance and first load (Task 18)

Measured on tsss-server, 2026-12-11, under load average 20–35 (other builds): before = `8d84bcb`, after = this pass,
every run against a local server. The server side is in [netcode.md](netcode.md) §9c.

**First load to the menus** (headless Chromium from `~/.cache/ms-playwright`, a fresh profile, the page from a local
`rusty1v1-server --web-root`; scratch script `target/perf/boot.mjs`, built on `tools/web-smoke.mjs`'s boot). Chromium
asks for brotli on `http://127.0.0.1` too (localhost counts as secure), so the rows hold for the live https site:

| | before | after |
|---|---|---|
| Requests before the menus | 621 | 621 |
| Bytes over the wire before the menus, browser cache on (a real first visit) | 68.7 MB | 52.9 MB |
| The same with the cache off (`web-smoke.mjs`'s way: the character GLB is then fetched twice) | 72.7 MB | 56.3 MB |
| wasm (48.96 MB raw) | 12.46 MB gzip | 7.46 MB brotli |
| UI sprites (444 PNGs) | 31.1 MB | 25.8 MB |
| `data/ui.ron` (11.1 MB raw) | 0.59 MB gzip | 0.19 MB brotli |
| Time to the menus (localhost, loaded box; mostly decoding) | 15.5 s | 13.2 s |

What changed:

* **Brotli copies.** `tools/build-web.sh` writes a `.br` (Node's zlib, quality 11) next to every `.gz`; the server
  already preferred `.br` when the browser accepts it (`http.rs`). Without Node the build stays gzip-only.
* **Lossless PNGs.** With `oxipng` installed (`cargo install oxipng --locked --root target/tools`) the build
  recompresses every PNG with `-o 2 --nx`: `--nx` keeps each file's colour type and bit depth, because Bevy picks the
  texture format from them (a grey PNG made `L8` would load as a red-only texture). All 731 PNGs decode to the same
  pixels with the same header and chunks (checked with Pillow), 73.7 → 55.6 MB, and a Practice screenshot from the
  original and the recompressed assets is pixel-identical (`ignored/screenshots/task18/perf/practice_png_*.png`).
  The oxipng and brotli passes add ~15 minutes to the build on the loaded box.
* **The character GLB is requested twice** (its glTF, and its raw bytes for the additive clips), but the browser's
  cache answers the second with a 304 of 159 bytes; it only costs 4 MB with the cache off. A change that asked for
  the bytes after the glTF was measured, saved nothing, and was reverted.
* Not done: `wasm-opt -Oz` (13 % smaller raw but only 0.5 % smaller brotlied, and slower code; `-Os` gave the same
  file as `-O`); loading the screens' sprites or the abilities' art after the menus (a picture could pop in late, a
  visible change); the code is 31 % `bevy_ecs` and 11 % reflection (`bevy_reflect`, `erased_serde`), which
  `reflect_auto_register` pulls in and scenes need: not removable without checking every screen.

**Native client on lavapipe** (`xvfb-run`, release, `--connect`/`--server` a local server; frame times from
`capture.rs`'s exit summary, 900 ticks):

| | before | after |
|---|---|---|
| Lobby, 30 s (`--auto "wait:30;quit"`) | CPU 94 s, max RSS 3.59 GB | CPU 88 s, max RSS 3.32 GB |
| Online `1v1` against `--bots 1` | 176 ms mean, 166 median, 348 max | 176 ms mean, 167 median, 404 max |
| Online `GrandBattleRoyale`, 15 bots | 356 ms mean, 337 median, 856 max | 252 ms mean, 240 median, 556 max |

The BR gain is `World::camera_at` (the camera's collision against the map and the ~1000 builds, every frame and in the
prediction). Lavapipe is a software GPU on a busy CPU: compare the columns, not the numbers with a real GPU.

## How to play

**Since v0.10.0: open the page and use the menus**, as in the original ([ui.md](ui.md)). On tsss-server, once
(rebuild after an update):

```sh
cd ~/rusty1v1LOL && tools/build-web.sh && cargo build --release -p rusty1v1-server
```

then run the game server, which serves the page too (Task 13: one port, `--web-root`), bound to the LAN address
(or the tailnet's `<tailnet-ip>`; never a public address; Ctrl-C stops it). As a service, and through the
Cloudflare Tunnel for friends outside: [deploy.md](deploy.md).

```sh
cd ~/rusty1v1LOL && target/release/rusty1v1-server --bind <lan-ip>:9800 --web-root dist/web
```

Then each player opens **`http://<lan-ip>:9800/`** (two windows or two devices), waits for the download,
types a name, and:

* **1v1 online:** press **PLAY!** (the mode button shows `1v1`). The loader says *Matchmaking... 1/2* until a
  second player presses Play; the match starts in its own room, a kill (or 100 s, a tie) ends it, the result
  screen counts it (*Victory!* / *Defeat* / *Time's Up!*, kills/deaths) and offers **Continue** (back to the
  menu) and **Play Again** (straight back into matchmaking). `1v1` wins are not counted (a custom game in the
  original); the modes that count show *Wins: N* on their card and the mode button.
* **Other modes (v0.11.0):** the mode button opens *Change mode*; the tabs at the bottom jump to *Trophies*
  (`1v1` Competitive, the Box Clash modes, Box 1v1 Competitive, Teams 2v2 Competitive), *Casual* (2v2, 3v3, 4v4,
  Normal FFA, 1v1 Arena, Box 1v1, Box Teams 2v2, Big Box, Battle Royale, BR Teams 2v2, Zone Wars) and *Custom*
  (1v1, 1v1 Arena (Custom1v1Map), Deathmatch, Box, Mini Box, Big Box, Battle Royale, Zone). Pick a card, then
  **PLAY!**. A room starts when the mode's `MaxPlayers` are queued, or with its `MinPlayers` after 15-20 s
  (e.g. `2v2` needs 4 players, `FFA_Normal` 2-8, Zone Wars 4-8). To fill a room without friends, start the server
  with scripted players for that mode: `cd ~/rusty1v1LOL && target/release/rusty1v1-server --bind <lan-ip>:9800
  --mode 2v2 --bots 2` (they queue for `--mode`). Per-mode notes: [modes-plan.md](modes-plan.md) §5 and the
  family pages ([modes-arena.md](modes-arena.md), [modes-box.md](modes-box.md), [modes-zone.md](modes-zone.md)).
* **Practice:** the mode button → *Practice* → *Free Build*, then **PLAY!**.
* Settings (gear, top right): mouse sensitivity, key bindings, sound, and the **Server** field if the game server
  is not on the page's host. The locker (lobby) picks the skin you play in. Escape in a match: the pause menu.

The page plays on the server that served it (Task 13, `menu::page_server`): `http://host:port/` → `ws://host:port/ws`,
`https://host/` → `wss://host/ws`; another server: the settings' Server field, or `&server=host:port` in the URL. The
developer URLs still work (`?connect=ws://<lan-ip>:9800/ws&name=Super&skin=68` skips the menus). `tools/serve-web.sh`
(port 8787) still serves `dist/web/` alone for development; its pages need `&server=` (no game next to them).
`dist/web/` is a plain static folder: copy it anywhere that serves static files with `application/wasm` for `.wasm`.
It works at any path, not only at `/` (since v0.21.0 the public site has it at `/play/app/`, `tools/build-site.sh`):
every URL the page uses is relative to it (`./rusty1v1.js`, the wasm from `import.meta.url`, Bevy's `assets/…` and
`data/…`, no service worker), the query is read from `location.search`, and only the server's own `/ws` and `/api/v1`
are at the host's root, found from `location.host`. Opened without its trailing slash (`/play/app`) the relative URLs
would point one folder up, so `rusty1v1-server` redirects a folder to its slash.
**Never on a public server and never port-forwarded:** it ships the original game's assets.

**The wave-2 modes (Task 12):** in the menus, the mode button opens the mode select: **Trophy** (Showdown, Duos,
Trios, Squads, ZeroBuilds, Grand BR, Mini BR, the bots matches, 1v1–4v4 Clash, LOL Ball, Team DogTags), **Casual**
(City Zone Wars, Zombies co-op, Farm, Farm 2v2), **Custom** (the custom versions), **Practice** (Free Build,
AimTrainer, WeaponTest, Zombies, offline Showdown); pick a card, then Play. Battle Royale rooms fill up with bots
when they start. Modes without a card in the original (`BotsPracticeMatch`, the tutorials) start from the command
line (`rusty1v1 --mode ShortTutorial`). The game server on tsss-server serves every mode through its lobby:

```sh
cd ~/rusty1v1LOL && cargo build --release -p rusty1v1-server && target/release/rusty1v1-server --bind <lan-ip>:9800 --web-root dist/web
```

(`--mode <name> --bots <n>` makes a server for one mode with scripted players, for tests.)

**Windows:** take `rusty1v1-windows-x86_64.zip` from
`\\<server>\<share>\rusty1v1LOL-builds\`, unpack it into a folder and run `rusty1v1.exe`.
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

## Accounts (Task 14)

`account.rs` signs in to the game server's backend when the menus open (`docs/port/backend.md` §5): `GET
/api/v1/me` next to the server it plays on (`wss://host/ws` → `https://host/api/v1`), with the browser's `fetch`
(same origin: Cloudflare Access's cookie goes along) or, natively, `rusty1v1_protocol::http::request` on a thread. On a
LAN server with guest accounts it gets a token once (`POST /guest`) and keeps it in the local profile per server
(`Profile::guest_tokens`); the game's WebSocket URL then carries `?token=` (`account::with_token`). First login:
the local profile is imported once. Signed in: cosmetics and settings changes go up (`PUT /me/profile`), the name
screen renames on the server, the stats come down after each match and are no longer counted locally. No backend,
unreachable, or not signed in: the local profile as before (offline play needs nothing). Developer overrides
(`--connect`, `--mode`, unattended `--screenshot`) skip it. Feature screens call their endpoints with
`Account::request`.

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

## Feel pass (tsss-server, 2026-12-05, v0.5.0)

Screenshots (gitignored) in `ignored/screenshots/task05/`, taken in lockstep under Xvfb at
1280x720: hits under the crosshair from 50, 5 and 1 m, inside a 1x1 (before and after), a center
door shut and open, standing on a pyramid roof, a floor edit, the sniper scope and the shot after
it, falling off the map and back, and the HUD at 800x600 (before and after).

## Platforms (Task 18)

Checked on tsss-server (Linux x86_64, 2026-12-11, a loaded host: load average 15-42 on 16 cores, so times and fps
are pessimistic). Wine is not installed and may not be (brainstorm §1.13); nothing was installed but `rustup target add`.
`release.yml` builds every native target on its own runner (with `libudev-dev`, which `bevy_gilrs` needs on Linux).

| Platform | Built here | `cargo check` | Smoke-tested | Needs real hardware |
|---|---|---|---|---|
| Linux x86_64 | yes | yes | native client headless (lavapipe, Settings screenshots); web client in headless Chromium | native client on a real GPU, a gamepad |
| Windows x86_64 (mingw) | yes, release: `rusty1v1.exe` 115 MB, `rusty1v1-server.exe` 13 MB | yes | no (no Wine) | everything that runs |
| Windows ARM64 (msvc) | no | fails at `blake3` and `ring` (need clang / the MSVC ARM64 headers); `rusty1v1-sim`, `rusty1v1-data` pass | no | all (CI builds it) |
| macOS x86_64 / arm64 | no | fails at `blake3`, `ring` (need Apple clang and the SDK); sim and data pass | no | all (CI builds a universal package) |
| Linux ARM64 | no | fails at `blake3`, `ring` (need `aarch64-linux-gnu-gcc`); `alsa-sys`, `libudev-sys` would need the target's libraries next; sim and data pass | no | all (CI builds it) |
| Web (wasm32) | yes (`tools/build-web.sh`, fat LTO) | yes | boot, menus, an online Practice match, walking | a real-GPU browser, Chromebook, Firefox / Safari |

The C crates in the way of the cross checks: `blake3` (Bevy), `ring` (quinn / rustls / rcgen in `rusty1v1-protocol`),
`libsqlite3-sys` (bundled SQLite, the server's backend) on all four; `alsa-sys` and `libudev-sys` (gilrs) on ARM
Linux. None of it is a code problem: each needs that platform's C toolchain, which the CI runners have.

**Windows exes** (`x86_64-w64-mingw32-objdump -p`): both import only system DLLs (no `libgcc_s`, `libstdc++`,
`libwinpthread`: `check_mingw_exe` passes). The client imports ADVAPI32, bcrypt, combase, dwmapi, dxgi, gdi32, imm32,
kernel32, msvcrt, ntdll, ole32, oleaut32, propsys, rpcrt4, setupapi, shell32, uiautomationcore, user32, userenv, uxtheme,
ws2_32 and `api-ms-win-core-winrt-*` (gilrs' Windows.Gaming.Input backend: Windows 10 or later, input only while the
window has focus; no XInput import). **Both are console-subsystem exes**: the client has no `windows_subsystem`
attribute, so Windows opens a console window next to the game (open question: keep it for logs or hide it in release).
mingw's ld warns "corrupt .drectve at end of def file" on the server (harmless).

**Low-end web run** (`node tools/web-smoke.mjs --only lowend --web target/web --server <rusty1v1-server> --throttle 1,4`;
its own server on 127.0.0.1, an 800x450 viewport, SwiftShader software GL, CPU throttling through the DevTools
protocol, a frame counter injected into the page):

| CPU | wasm started | menus up | menus fps | match playing | match fps idle / walking |
|---|---|---|---|---|---|
| 1x (3 runs) | 7-9 s | 23-26 s | 12-15 | 29 s | 3-8 / 7.7-9.3 |
| 4x slower (2 runs) | 22 s | 86-90 s | 3.7-4.1 | 93-95 s | 5-7 / 7 |

The boot fetches 623 requests, 73.1 MB on the wire (149.5 MB unpacked); the wasm is 49.1 MB (12.5 MB gzipped). No
errors on the page's console. These fps are CPU rendering on a busy host: they bound nothing on a real GPU. Found on
the way: headless Chromium sometimes refuses the pointer lock to the first synthetic click (the harness clicks up to
three times), and a `?connect=` page could not join a server started with `--db` (`could not join: disconnected:
closed (1006)`; the low-end run uses a server without `--db`; open question for the join path's owner).

### Needs real hardware (the playtest checklist)

* **Windows 10 / 11 x86_64:** both exes start; the client's console window; DX12 / Vulkan on NVIDIA, AMD and an Intel
  iGPU; audio (WASAPI); an Xbox and a PlayStation pad (Windows.Gaming.Input, focus only): the Controller tab's
  "No controller found" goes away, bindings show, rebinding takes a button, a match plays with the pad (move, look, B
  tap / hold, aim assist pulls on a bot); the firewall prompt for a LAN server (`--bind 0.0.0.0`, none for 127.0.0.1);
  SmartScreen's warning on the unsigned exes; a profile under a non-ASCII user name.
* **Windows ARM64** (a Snapdragon laptop): the CI package starts, D3D12 on Adreno, a pad.
* **macOS Intel and Apple Silicon:** the universal CI package opens (unsigned, not notarised: right-click Open), Metal,
  audio, pads through IOKit (Xbox / DualSense over Bluetooth), Retina scaling, Cmd-Q.
* **Linux ARM64** (a Raspberry Pi 5 or an ARM laptop): the CI package on glibc 2.35 or later, Vulkan or GL ES on the
  board's GPU, ALSA audio, pads through udev (the user in the `input` group).
* **Linux x86_64 with a real GPU:** fps in the menus and a busy match (BR with bots); a pad through evdev.
* **Chromebook:** load time on its CPU (4x throttling here gave 90 s to the menus), WebGL2 on its GPU, pointer lock,
  a pad through the Gamepad API (Start resumes only after a click: the page owns the pointer lock), the 73 MB
  download over Wi-Fi.
* **Other browsers** (Firefox, Safari 17+): WebGL2, pointer lock, the Gamepad API, audio autoplay.

## Audio (Task 18)

`crates/client/src/audio.rs` plays the original's sounds and music from `ignored/assets/audio18/` (written by
`tools/scripts/audio_assets.py`; the web and native builds copy the folder, `tools/dist-common.sh`). The original
plays every sound as a MasterAudio sound group by name (`AudioManager.PlayClip`, `DEC/AudioManager.cs`; the name is
an `AudioClipType` or a `[SoundGroup]` string) and its music as MasterAudio playlists (`StartPlaylist`). Without
the folder the classic kit's 18 clips stand in for the 15 groups they came from and there is no music. The
abilities' own groups stay `ability_art.rs`'s.

**What the script takes.** Every sound group of `Scenes/Maps/NormalMap.unity` (its `MasterAudio` and the
`InGameSoundGroups` creator; the other match scenes have the same 120), the ball groups of
`LOL_Ball/LOLBall_City.unity` and the menu's of `MainMenu.unity`: each group's clips, the group volume x its bus
volume, each variation's volume, loop, the variation `AudioSource`'s min/max distance and rolloff (and its custom
curve), and 2D when its bus has `forceTo2D` (buses `UI`, `IngameHUD`, `MenuHUD`; MasterAudio's
`mixerSpatialBlendType` 1 makes every other group fully 3D). The playlists `Lobby background` (`MainMenu.unity`)
and `In-Game Platform Phase Background` (the BR and Clash scenes) with each song's volume and loop, and
MasterAudio's `crossFadeTime` (1 s). Each weapon's `WeaponSoundSettings` (`ignored/re/combat/weapons.csv`,
`AudioClipType` numbers turned into names). The footstep triggers of `GameObject/PolyPlayer.prefab`. Left out: the songs `StoreMusic`
and `AlbumExtended 3` (the `ScreenMusic` of the Shop and Album screens, which the port does not have). The two WAV
clips (`Rifle_Reload`, `Rifle_EmptyClip`) are copied as WAV, which the client reads too (Bevy's `wav` feature, since
Task 28: the setup needs no ffmpeg); they were re-encoded to OGG Vorbis before.

**Size.** 9.1 MB: 7.0 MB of sound effects (99 files, 1.5 MB of them the three spin clips), 2.0 MB of music (3 songs), the 70 kB `audio.ron`. None of it
is in the boot set: `audio.ron` is fetched once the game has booted, then every sound effect; a song when it
first plays (the menu song right after the boot).

**Volumes and 3D.** A sound plays at group volume x variation volume x the call's volume (`PlayClip(.., volume)`)
x, for a 3D sound, Unity's rolloff at its distance from the camera, blended by the spatial blend
(`ability_art::heard`; no panning). The variation is picked at random (MasterAudio's default random play). The
game-sound slider is Bevy's `GlobalVolume` (`SetGameSfxVolume` = `MasterVolumeLevel`, sound groups only); the music
slider (`SetMusicVolume` = `PlaylistMasterVolume`) multiplies each song's volume and its fade, set on the music's
sinks every frame, so the game-sound slider does not touch music (`settings.rs`). A sound called without a
position (`PlaySound`) is 2D **(inferred: MasterAudio plays it at its own object, which the build keeps with the
listener)**. Looping ability sounds now follow the game-sound slider too (their sink volume replaced it).

**When sounds play** (`DEC/` call sites):

| Event | Group | Original |
|---|---|---|
| A shot (anyone's, 3D at the shooter) | the weapon's `ShootSound` (e.g. `SingleShotAssaultRifle`, the pickaxe's `MeleeSwing`) | `WeaponEffects.PlayFireSoundEffects` |
| A hit (anyone's, 3D at the shooter) | the weapon's `HitSound` (only the pickaxe has one: `MeleeHit`) | `WeaponEffects.PlayHitSound` |
| My hit, 2D | `BulletHitBuilding` (piece, prop, barrier, decoy; constructs **(inferred)**), `BulletHitShield` / `ShieldBreak` (the target had armor; break when `armor - damage <= 0`), `HeadShotEffect` / `BulletHitEffect` | `WeaponEffectsUtils.GetAttackHitClipType`, `PlayerController.TakeDamage` |
| Damage to me (not storm or bleed) | `BulletHitMe` | `PlayerHealth.cs:448, 804, 818` |
| I die / I kill | `PlayerDeath` / `EnemyKilled` | `PlayerEffects.ApplyDeathSoundEffects` |
| Weapon switch (3D) | the weapon's `WeaponSwapSound`; the reload sound stops | `WeaponEffects.PlayEquipEffects`, `StopReloadEffects` |
| Reload start (3D) | the weapon's `ReloadSound` | `WeaponEffects.PlayReloadEffects` |
| I aim | the weapon's `ZoomInSound` (snipers) | `WeaponsController.ToggleAimingRemote` |
| Jump, land (3D, anyone) | `PlayerJump`, `PlayerLand` | `vThirdPersonController.cs:150`, `PlayerController.cs:865` |
| A foot's trigger sphere reaches the ground (3D, anyone; not crouched; 0.15 s apart per player) | `FootstepSound` | `FootStepManager`, `FootStepTrigger` on `Ball_L` / `Ball_R` |
| Build placed (3D) | `BuildingPlace` | `Building.cs:543` |
| A piece I broke | `BuildingDestruction` at 0.25 | `Building.TakeHit` (`isLocal`) |
| The build preview moved or turned | `BuildingSilhouetteMove` | `Building.MoveRenderer` (`pieces.rs`) |
| Edit start, a tile toggled, an edit confirmed that changed the shape | `EditStart`, `EditTile`, `EditFinish` | `Building.cs:757, 799`, `ToggleableBuildingPart.cs:140` (`edit.rs`) |
| Door (3D) | `DoorClose` when it was open, else `DoorOpen` | `DoorOption.Interact` |
| Crate opened (3D) | `ChestLootOpen` | `SupplyCrate._openBoxSound` |
| I pick something up | `PickUp` | `WeaponPickup` (`PickUpSound`) |
| An explosion (3D) | `Explosion` **(inferred: no code names it)** | the scenes' group |
| An explosive prop's fuse starts (3D) | `Siphon` | `ExplosiveProp._explosionPrimedSound` |
| My drop (BR) | `PlayerRegularDive` loop; `PlayerFastDive` loop while strength >= 0.3; gliding: `PlayerGlideStart`, `PlayerGlide` loop 0.3 s later; landing `PlayerDiveLanding` | `OurPlayerDiveSoundsController` |
| Match countdown 3, 2, 1 | `GameCountdownTick` | `GameStartingHUD.Update`, `ClashUIController` |
| A timed match's last 10 s (`DoesTimeEndWithCountdown`) | `GameCountdownTick` each second | `TimerCounter.UpdateTimerContent` |
| Clash: a round resets / starts | `Pre Round Sound` / `Start Battle Sound` | `ClashUIController.OnRoundReset` / `OnRoundStarted` |
| BR start (`GameStartTransitionType.Countdown` modes) | `Start Battle Sound` | `BRWaitingPhaseBackgroundMusicController.OnGameStarted` |
| Final showdown | `Showdown Sound` | `ZoneCircle._finalShowdownSound` |
| Match end | `VictoryJingle` (won, or a parkour mode) / `DefeatJingle` | `ResultScreenManager.DisplayResultsCoroutine` |
| LOL Ball: taken, dropped by a death, goal, round reset | `LOLBallYouHaveBall` / `AllyHasBall` / `EnemyHasBall` (nothing when passed within a team, unless to me), `LOLBallAllyDropBall` / `EnemyDropBall`, `LOLBallGoal` + `LOLBallScore`, `LOLBallRoundStart` | `LOLBallSoundManager`, `LOLBallGoal.GoalMade` |
| Pointer comes over a button / a click (release over it) | `MouseButtonHover` / `MouseButtonClick` | `ButtonBehaviourOnAction` (`ui/mod.rs` `Clickable::entered`, `Clicked`) |
| A reward claim sent (quests, battle pass, events) | `Success1` | `ChallengeScreenItem._claimSoundFX`, `BattlePassScreenManager._claimAndPurchaseSound` (`account.rs`) |
| A match found (queue to match) | `MatchFoundSound` | `MatchmakerGameStarter.OnJoinedRoom` |
| The daily spin's wheel starts (`roulette.rs`) | `SpinSound1` / `2` / `3` for `MegaSpin1` / `2` / `3` (`AnimationData._soundClip`): one clip as long as the spin with its ticks and end in it, at the animation's speed; a sped-up spin is silent until 95 % of it (`_speedUpUnmuteTime`), then at volume 1 **(inferred: x the game-sound slider)**, its speed following the wheel's (`ChangeSoundTimescale`). The web plays the clip at volume 1 (the WebGL build's own `AudioSource`, the same file). The wheel's animation events only start particles (`UnityEventAnimationNotifier` → `UIParticle.Play`); no tick or win sound besides the clip | `RouletteController.Spin` / `PlaySound`, `RouletteScreen.SpeedUp` |

**Music.**

| When | What | Original |
|---|---|---|
| In the menus (and the queue), every screen but Enter Name | `Lobby background` from its first song, `JPMainLoopVersion` (looped), unless music already plays; Enter Name stops it at once | `MainMenuBackgroundMusicController` (`ShouldScreenHaveMusic`: not `PracticeBattle`, not `EnterName`); every port screen's `ScreenMusic` is that song or none |
| A match starts | the menu music fades out over 0.5 s | `OnGameStarted`, `_audioFadeoutTimeOnStop` 0.5 |
| BR (and every `GameStartTransitionType.Countdown` mode): the match scene is up | `In-Game Platform Phase Background` (`PlatformMusic`) until the match starts (0.5 s fade), stopped at once at the end, again at the final showdown | `BRWaitingPhaseBackgroundMusicController` |
| LOL Ball, 26 s left | `In-Game Platform Phase Background` | `LOLBallUIManager._timeRemainingEvents` |
| Match won | `VictoryMusic` (once), then `JPMainLoopVersion`, which carries into the menus | `ResultScreenManager`: `StartPlaylistOnClip`, `QueuePlaylistClip` |

A new song crossfades over the 1 s `crossFadeTime` when one plays, else starts at once (`fadeInFirstSong` 0); a
song that ends plays the queued one, else the playlist's next (`isAutoAdvance`, `loopPlaylist`). Playlist volume 1
(`_playlistVolumeModifier`: 2 on mobile only).

**Task 20 (B5): MasterAudio's rules and the weapons' last sounds.** `tools/scripts/audio20_assets.py` writes
`ignored/assets/audio20/audio.ron` (optional; read with `audio18/`, copied by `tools/dist-common.sh`):

| What | Original | Here |
|---|---|---|
| Voices | each variation's `weight` (MasterAudio clones it that many times: the group's voices); `retriggerPercentage` (105 groups 0: the next voice of the shuffled pool restarts even if it plays; 15 groups 100: a playing voice is skipped, and with none free nothing plays); `limitPolyphony` / `voiceLimitCount`, `limitMode` (frame- or time-based; all off in the build's 123 groups, ported anyway); the bus's `voiceLimit` and `busVoiceLimitExceededMode` (`Weapons` 24 and `Players` 16 stop the farthest voice, `Buildings` 12 too, `IngameHUD` 8, `UI` 3, `LOLBall` 4, `MenuHUD` 8 the oldest) | `MasterAudio.PlaySoundAtVolume`, `TryPlayVariationOrOtherMatches`, `PlaySoundIfAvailable`, `FindBusVoiceToStop` (`primary/Scripts/MAScripts/DarkTonic/MasterAudio/MasterAudio.cs`) | `audio::Voices::pick`: a voice plays its clip's length / pitch (lengths read with ffprobe); a stopped bus voice stops at once **(inferred: MasterAudio fades it over `stopOldestBusFadeTime`)**; looping groups are their owners' (no rules) |
| Variation order | `_randomizer`: the sources shuffled, refilled when all played, not starting with the last one (`useNoRepeatRefill`, all groups); 5 groups top to bottom | `RefillSoundGroupPool` | the same; the shuffle is the client's own (no seed to match) |
| Random pitch and volume | `useRandomPitch` (8 variations: ±0.1 added to pitch 1), `useRandomVolume` (none), `probabilityToPlay` (all 100) | `SoundGroupVariation.Play` | the clip's speed (Bevy's speed changes pitch and tempo, as Unity's pitch) |
| Empty-clip click | the weapon's `EmptyClipSound` at its attack source on a trigger pull with an empty magazine and no ammo | `WeaponsController.TryFireWeapon` → `WeaponEffects.PlayEmptyClipEffects` | `SimEvent::DryFire` (the sim's, area B1) |
| Flamethrower (and Tesla Cannon) | one shot sound while it fires (`SingleShotFlamethrower` loops), stopped two shot intervals after the last shot, on unequip or death; its group's linked groups play with it (`childSoundGroups`: `FlamethrowerStart`) and when it stops (`endLinkedGroups`: `FlamethrowerEnd`; the only linked groups of the build) | `ContinuousWeaponEffects.PlayFireSoundEffects`, `StopEffectsAfterDelay`, `PlayUnequipEffects`; `MasterAudio.PlaySoundAtVolume`, `SoundGroupVariation.PlayEndLinkedGroups` | the same (`Sounds::stop`) |
| Trail shot | `UseTrailEffect` weapons play `_trailShotSound` instead of the shot sound (the Hellfire Shotgun: `SingleShotHellfireShotgun`; the Silver Bullet has `UseTrailEffect` off) | `HitscanWeaponEffects.PlayFireSoundEffects` | the same |
| Railgun | `_chargeUpSound` (`RailgunCharge`) while it channels, `_fireSound` (`RailgunFire`) on the shot, both from its `_sfxGroup` prefab | `RailgunWeaponEffects.ToggleBeamState`, `PlayRailgunShotEffects` | the same: the sim's channel (Task 23, [sim.md](sim.md) "Weapons that charge or hit several targets") starts the charge and stops it when it fires or is cancelled; WeaponTest has the railgun on its floor |
| Seeker lock-on | `_lockingOnSound` (`SeekerLockingOn`) at once and every `TimeToLockOn / _lockingOnSoundCount` (0.6 / 3) until locked, then `_lockedOnSound` (`SeekerLockedOn`), 2D, for my Seeker | `SeekerLockOnHUD.OnAttemptingToLockOn`, `PlayLockingOnSound`, `OnLockedOn` | from the sim's lock (`projectile::Lock`: target and start); the lock-on HUD's art is not drawn (HUD) |
| Footstep contact | the foot's trigger sphere (`Ball_L` r 0.0661, `Ball_R` r 0.0708, `m_Center` ±(0.0453, 0.062, 0) in the bone) entering a collider on `_stepLayers` (97792: `Wall`, `Ramp`, `Floor`, `Roof`, `Trap`, `Building`, `Ground`): the map's ground and builds, not props on `Default` | `FootStepTrigger.OnTriggerEnter`, `FootStepManager.ShouldPlaySound` | the sphere against the map's non-trigger colliders on those layers and the build pieces' solid parts, per collider entered; without `audio20/` the old stand-in (the feet's height) |

B-19 (`bugs.md`): the weapons' own sounds (swap, reload, zoom, empty, and each weapon's shot) never played since Task 18:
the client looked them up by the weapon's asset name, the file is keyed by its id; every shot fell back to its type's
group.

**Missing:** the zoom-out sound (no weapon has one), `Sticker`, the ultimate-ready `Success1`, the champion upgrade's
`Success1`, `HyperModeActivated`, the tutorial's, the loadout's equip sounds (screens and HUD the port does not have or
other areas own). **(inferred):** every button plays the hover and click (the build turns
`_playSound` off on 138 of ~3,600); the battle pass claim's sound plays when the claim is sent (the original: on
success); other pickups than weapons play `PickUp`; the Clash round reset sound from the second round; trigger-trigger
contacts give no footstep (only solid colliders are tested). A note from the original: `FootStepManager` sets
`_volumeMe` (0.28) on the trigger's own `AudioSource`, which MasterAudio does not play through, so steps are at
the group's volume for everyone (ported as such).

## Weapon effects (Task 20)

`crates/client/src/weapon_fx.rs` draws each weapon's own effects from `ignored/assets/fx_weapons/`
(`tools/scripts/weapon_fx_assets.py`: `weapons.ron` says what each of the 97 weapons plays, read from its row of
`ignored/re/combat/weapons.csv`, its prefab and its stats asset; `fx.ron` holds the particle systems, lines, textures
and models in `abilities.ron`'s layout, which `ability_art.rs` loads as a pack and runs through Task 18's particle
port). Without the folder, or with `--without weapon-fx`, `fx.rs` draws the old placeholders (a flash sphere, a line
tracer, a growing fireball, a ball per projectile, plain numbers).

| Weapon class (`WeaponEffects` subclass; prefabs / weapons) | On a shot (everyone's) | On a hit (mine only: `PlayHitVisualEffects`' `isMine`) |
|---|---|---|
| Hitscan (`HitscanWeaponEffects`; 19 prefabs / 82 weapons, one of them the Plasma Rifle, which fires projectiles) | the skin pack's `_shotParticles` (and the systems under them) at the held model's `_weaponFireOrigin`, following the weapon; per hit a bullet (`BulletController`: `Bullet` 200 m/s, `SniperBullet` / `RailgunBullet` 600 m/s, gone after `timeToDestroy` 0.6 s) from 0.5 m ahead of the fire origin when the hit is over 2 m away, with its `TrailRenderer` (0.05 s of the way, width 0.03 x its curve, its colour gradient and material); a shot that hit nothing flies to the range; `UseTrailEffect` (the Hellfire Shotgun) draws `BulletTrailLong` (`RailgunShotFX`: line, clip and particles) instead | when the bullet arrives (or at once within 2 m): `BulletHole` (buildings, props; the shotguns' map hits `BulletHole_Shotgun`), the player's `Pickaxe_Hit_VFX_0`, `Hit_VFX_Shield_0` (armor left) or `Hit_VFX_Shield_break_0` (all armor taken) following the player (`FollowPos`); a second player hit within 0.5 m of a shown one shows nothing; a barrier (the decoy) none |
| Railgun (`RailgunWeaponEffects`) | while it charges (Task 23) `_chargeRenderer`'s particles at the fire origin and `_beamRenderer`'s line from it to the aim point; on the shot, shot particles; `_shotFX` (`RailgunDust`) from the fire origin to the last hit when it hit `MaxTargetsHit`, else to its range | at once |
| Stream (`StreamWeaponEffects`: the flamethrower), Tesla Cannon | the looping shot particles while it fires, stopped two shot intervals after the last shot or on a switch (`ContinuousWeaponEffects`); the Tesla Cannon has no shot particles but its forked lightning (Task 23, below) | at once |
| Melee (pickaxe, fire axe; 13 skins each) | the player's pickaxe skin's swing particles **(inferred: stopped after the swing interval; the `StopSwingEffect` animation event's time is not in the build's clips)** | `Pickaxe_Hit_VFX_Wall` (buildings), the player's hit effects |
| Projectile (`ProjectileWeaponModel`: RPG, grenade launcher, Kunai, Plasma Rifle, Seeker; the consumables and the LOL Ball have no effects) | shot particles; the projectile prefab's particle systems, `TrailRenderer`s (its way of their `m_Time`) and model (`PrefabHierarchyObject/<prefab>.glb`: Kunai, RPG, Seeker) along its flight, turned along its way; when it ends, the model and trails go and the particles stop emitting | `KunaiHit`, `ArrowHit` (Seeker), `PlasmaRifleBulletHole`; explosions: `ExplosionSpawner._explosionPrefabs` type 1 `GrenadeExplosion_VFX` scaled by the radius (type 2, the snowball's, stays its owner's) |

**The Tesla Cannon's lightning** (Task 23; `TeslaCannonWeaponEffects.PlayForkedLightningEffects`, for everyone:
`SimulatePhysicsCastsForRemotePlayers` is on). Each shot shows for `_effectDuration` 0.1 s `_staticRenderer`'s 12-point
bolt, 6 m ahead at a random turn, and a fork to each of the shot's first four hits that takes damage
(`_lockOnRenderers` 4, `_probabilityForContactPointTether` 0), within `_boltMaxRange` 10 m and not behind: 10
`_segments`, their joints 0.15 m off the straight line (`_displacementOnBolt`), its end within 0.5 m of the hit
(`_displacementOnContactPoint`). Their material's shader (`TeslaCannonBoltShader`) is a dummy in the export; its program
in the build was decoded (UnityPy, the DXBC read by hand): `uv x (1, 1 / 11) + (time, ceil(time x 20) / 11)`, the
texture x `_Color` (2, 2, 2), added (`SrcAlpha One`). The bolts cast shadows, as their shader and renderers do.
From `fx_special/` (`tools/scripts/special_weapon_assets.py`); without it no lightning, no charge particles, no beam.
**(inferred):** the bolts start at the old muzzle point, as the port draws no Tesla Cannon model (a box is held).
Not ported: the railgun model's own `_animation` while it charges (the held model is the sniper's).

**Damage numbers** (`FloatingIconManager.CreateDamagePopup`, `DamageNumber.prefab`, `FloatingDamage`): for my hits on
players, props and barriers (none on builds or the map), 0.4 m above the hit, `LuckiestGuy-Regular` (copied to
`fx_weapons/fonts/`), white, red for a head shot, blue (0.118, 0.431, 0.984) for a player with armor before the hit
(`GameProperties`); over `timeToDestroy` 0.5 s the popup's scale is camera distance x 0.002 x the field of view x its
scale curve (1.6, 2.2, 1.6, 1.5, 1), it travels 0.4 to 0.7 left or right and up `sin(pi t) x 0.5` (both x that scale),
fading out. **(inferred):** TMP's 3D text is 0.1 world units per point; the popup faces the camera; its 0.25 black
outline is a shadow here (Bevy text has no outline).

**Placement.** The muzzle sits at the held model's fire origin (the prefab that model comes from: one per weapon type,
`boot::weapon_prefab`), with the weapon's own shot particles placed relative to its own fire origin; weapons without a
model use the old muzzle point facing the aim **(inferred)**. Impacts face the surface's normal (three rays at the
hit); on a player the shot's way back **(inferred: the original's collider normal)**. The hit marker was already 1:1
(`hud.rs`: the scene's `HitMarkerController` values give no growth).

**(inferred):** a weapon's shot particles restart only once the last play has died (`ParticleSystem.Play()` does nothing
while the system plays); the sim reports one hit per target, not per pellet, so a shotgun draws one bullet per target it
hit (and one to the range when it hit nothing), not one per pellet; other players' shots fly to their hits, not to
their aim point (the original: no raycast for remote shooters). The script bakes each system's `scalingMode` (Hierarchy, Local, Shape) and the prefab
root's own scale (`BulletHole` 0.06: a pooled prefab keeps it) into the table; speeds stay unscaled (the particle
port scales sizes and shapes only). Two built-in legacy shaders the weapons use and the abilities do not are mapped
by their fileIDs: 202 `Particles/Alpha Blended`, 203 `Particles/Alpha Blended Premultiply` **(inferred: the build's
shader bundle carries both; the ids follow 200 / 201's)**. A mesh-mode system without a mesh (the RPG's second
`SmokeTrail`) draws no particles, as in Unity.

## Differences from the original

1. The character is any of the original's 27 skins with the original animator, `PlayerIK` for the arms,
   mirrored crouch clips and its toon shader's own sums (Task 20), without the skins' effects and
   Violet's three own clips (there is no foot IK to port: the build has none, [character.md](character.md) §9 "Gaps") ([character.md](character.md) §9 "Gaps", [skins.md](skins.md) §6). Dummies
   wear the default skin. Since v0.10.0 the building pieces and the ground are toon-shaded too
   (`FadeToonShader` / `BasicToonShader` numbers, [character.md](character.md) §9 "Toon shading").
2. No kill cam. (The sniper and red-dot scopes are the original's HUD images since Task 10; this line said otherwise
   until Task 20.)
3. Camera, shots, collision and aiming differences are the sim's ([sim.md](sim.md), differences 4
   and 7). Camera zoom and recoil are drawn between two 20 Hz ticks.
4. Doors swing at once to open or shut (as the original's `DoorOption` sets the angle); their sounds since Task 18
   ("Audio (Task 18)").
5. Edit mode: since Task 20 the tiles, the ramp's arrows and the roof's raised tiles are the prefabs' ("Building
   visuals (Task 20)"); `--without building-fx` (or no `fx_building/`) draws the older see-through boxes without
   arrows and with a flat roof grid. A piece of the scene's own builds is not editable.
6. The weapons' effects are the original's since Task 20 ("Weapon effects (Task 20)"; placeholders without
   `fx_weapons/`). The pieces' opacity by health,
   break fade, shake, creation effect, health bar and the preview's slide are the original's since Task 20
   ("Building visuals (Task 20)"); the abilities' particle systems since Task 18 (`abilities.md` §6).
7. Lighting is the scene's own since Task 20: its sun, ambient probe, sky and (at High quality) shadow maps, in
   gamma space as the original ("Rendering (Task 20)"); the original has no post effects. Not drawn: the props'
   point lights (the particles' lights are, since Task 20 B3: "Building visuals (Task 20)", `abilities.md` §6). The small
   see-through gaps in walls are in the original `Wall_New` mesh; walls collide as the original's
   solid boxes.
8. The ground collider floats 9 cm above the ground mesh, as in the original, so feet do too.
9. The original's menus, HUD and result screen since v0.10.0 ([ui.md](ui.md) lists what is 1:1, disabled or
   hidden); gamepads since Task 18 ("Input devices (Task 18)"); no touch (dead code in the PC build).
10. Web: WebGL2 without multisampling; Escape belongs to the browser; sound starts after the first
    click.

## (inferred) list

Wheel cycling; the default pickaxe skin (`Pickaxe_Default`); weapon model
chosen by `WeaponType`; the old light (`--without post`) and the shadow biases in metres ("Rendering (Task 20)");
the toon brightness on pieces and ground (`--without post` only); skin names and rarity, the toon model and its
0.6 brightness, the weapon's world scale in the hand, the remote players' aim point and the head-forward
limit of the IK ([character.md](character.md) §9); the weapon effects' ("Weapon effects (Task 20)"); the audio's
("Audio (Task 18)").

## Open questions

1. Is the original's 0.28 default sensitivity right on a real mouse (it is 2.8 × Task 04's)?
2. Touch controls for the phone.
3. Shadows, sky and the gamma-space light, once there is a GPU to judge them on.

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
