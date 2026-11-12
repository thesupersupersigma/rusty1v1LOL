# Area map: player (controller, camera, input, health, death)

Scope: how one player avatar moves, looks, takes damage, dies, respawns, spectates and emotes in the Unity build of 1v1.LOL, and what that means for the Rust/Bevy port.
Short paths: `DEC/` = `ignored/decompiled/1v1/`, `EXP/` = `ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/`. Bulk data is in `ignored/re/player/` (gitignored); tables here quote it. Anything not read from code/data is marked **(inferred)**.

## 0. Headline findings

1. **There is no `CharacterController`.** The player is a PhysX `Rigidbody` (mass 40, rotation frozen, continuous collision, interpolated) with a `CapsuleCollider`. Velocity is written directly every frame by an Invector-derived motor. (`EXP/Assets/Resources/PolyPlayer.prefab`; the `CharacterController` in `PUN2Player.prefab` is an unused PUN-demo stub: nothing in `DEC/` references that prefab name.)
2. **Invector is a small, heavily rewritten slice**: 4 files make up the controller (`vThirdPersonMotor/Controller/Animator/Input`, about 1,600 lines in `DEC/Invector/CharacterController/`), plus `vThirdPersonCamera`. The rest of `DEC/Invector` is a hand/weapon IK solver (`vIKSolver`, `vWeaponIKAdjust*`, `IKAdjust`) used at runtime by `PlayerIK` for weapon-hand placement, and `vThirdPersonDummy` (shadow-clone ability body). Everything gameplay-specific (health, revive, channelling, skins, emotes, bots) is JustPlay code.
3. **Everything is client-authoritative.** The owner simulates its own movement and sends 9 fields at 24 Hz; other clients interpolate (their Rigidbody gravity is off and Y is frozen). The shooter computes damage and RPCs it to all clients; the *victim's* client owns the HP number and decides down/death. Only post-hoc "cheat detectors" exist (they report at the end of the match). A server-authoritative Rust server will be a behavioural change, not a port.
4. **Fixed timestep is 0.05 s (20 Hz)** (`EXP/ProjectSettings/TimeManager.asset`) but almost all player logic runs in `Update`/`OnAnimatorMove`/`LateUpdate` (frame-rate dependent), with only air control and fall tracking in `FixedUpdate`.
5. **Sprint is always on.** `vThirdPersonInput.SprintInput` calls `Sprint(true)` every frame; the Shift key is *crouch* (toggle). Ground speed is therefore 6.0 m/s, crouched 4.5 m/s, crawling 1.3 m/s.
6. All ACTk "Obscured" numbers in prefabs were **decoded** (algorithm read from `ACTk.Runtime.dll`: swap bytes 2 and 3, XOR key; `tools/scripts/player_yaml.py:obscured`). Decoded values match the inspector `fakeValue`s.

## 1. Key classes and how they connect

Real player prefab: `Resources/PolyPlayer.prefab` (600 YAML documents; root `PolyPlayer`, layer 8 `Player`, tag `Player`, local scale 0.95). Bots and zombies are the same prefab family (`BattleRoyaleBot`, `BasicZombie`, `FastZombie`: same component stack plus `BotController` / `_isBot`, `alwaysWalk`/`isAlwaysGrounded` for zombies; diff in `tools/scripts/player_prefab_diff.py`). Full component dump: `ignored/re/player/PolyPlayer_components.txt`.

```mermaid
flowchart LR
  PV[PhotonView sync=UnreliableOnChange] --> PC[PlayerController]
  PV --> IK[PlayerIK: aim point]
  PC --> TPC[vThirdPersonController : vThirdPersonAnimator : vThirdPersonMotor]
  TPI[vThirdPersonInput] --> TPC
  TPI --> CAM[vThirdPersonCamera + CameraManager]
  RW[Rewired InputManager wrapper] --> TPI
  PC --> PH[PlayerHealth]
  PC --> PRV[PlayerRevive]
  PC --> CH[PlayerChannellingController]
  PC --> EM[EmoteManager]
  PC --> SK[PlayerSkinManager / SkinPack]
  PC --> PE[PlayerEffects colour/death dissolve]
  PC --> WC[WeaponsController]
  PC --> PB[PlayerBuildingManager]
  PC --> PA[PlayerAbilities / StatusEffects]
  PM[PlayersManager] -->|spawn, die RPC, respawn| PC
  SP[SpectateManager] --> CAM
```

| Class (file in `DEC/`) | Role |
|---|---|
| `Invector/CharacterController/vThirdPersonMotor.cs` | Ground check, jump, air control, dive/glide, knockback, step/slope, physic-material swap. Holds all tunables. |
| `.../vThirdPersonAnimator.cs` | Pushes locomotion state to the Animator; **`OnAnimatorMove` is where ground velocity is applied** (`ControlSpeed`). Throttles animator update mode by distance. |
| `.../vThirdPersonController.cs` | Crouch/crawl/jump entry points, speed/jump multipliers (`ApplySpeedMultiplier`, `ApplyJumpBoost`, `CustomJump`), collider swapping. |
| `.../vThirdPersonInput.cs` | Reads Rewired, drives camera rotation + yaw, calls the controller. Owner-only. Sprint forced on. |
| `PlayerController.cs` | Identity (`PlayerId`, bot flag), state (Combat/Building/PlacingProps), network sync (`OnPhotonSerializeView`), remote interpolation, fall tracking, hit-box scaling, respawn helper. |
| `PlayerHealth.cs` | Health/armor model, all `TakeHit`/`TakeRestorativeHit`/`PlayerDown` RPCs, fall damage, bleed, shield regen, immunity, siphon. |
| `PlayerRevive.cs`, `PlayerChannellingController.cs` | Downed-state revive channel; generic channels (potion, open box, revive, railgun) that slow the player. |
| `vThirdPersonCamera.cs`, `CameraManager.cs` | Third-person rig, collision, recoil/shake, ADS zoom, dive camera, kill cam. |
| `InputManager.cs`, `InputCalculations.cs`, `RewiredConsts/*` | Static Rewired wrapper (player 0), look-delta maths per device, action ids. |
| `SpectateManager.cs` | Post-death camera (follow-aim or free-form), kill feed, respawn timer UI. |
| `EmoteManager.cs`, `Justplay/Utils/EmoteUtils.cs`, `PlayerSkinManager.cs`, `PlayerColors.cs`, `PlayerEffects.cs` | Emotes, skins (Addressables skin packs), colours, death dissolve. |
| `PlayerBoundaries.cs`, `PlayerTeleportController.cs`, `PlayerJetpack.cs`, `DiveStateTrigger.cs` | Out-of-bounds, teleporters, dive visuals/trigger volumes. |

## 2. Per-frame / per-tick flow

All times are the owner's client; remote clients only run the "remote" path.

| When | Who | What (file) |
|---|---|---|
| `Update` (owner or bot) | `vThirdPersonInput.Update` | `motor.UpdateMotor()` = `CheckGround` -> `ControlJumpBehaviour` -> `ControlFlyBehaviour` (god mode) -> `ControlLocomotion` (strafe: sets `speed`,`direction` from input); then `UpdateAnimator()`. Skipped if `OverridePlayerMovement`. |
| `Update` (remote) | `PlayerController.Update` | `motionGenerator.UpdatePlayback` -> set transform; copy `speed/direction/grounded/sprint/crouch/crawl` into the controller and call `UpdateAnimator()`; toggle main hit collider when crouched. |
| Animator evaluation | `vThirdPersonAnimator.OnAnimatorMove` | Owner + grounded only: yaw from `animator.rootRotation`; pick speed tier; `ControlSpeed` writes `Rigidbody.velocity` (horizontal lerp factor `20*dt`, vertical kept). Remote: zero angular velocity. |
| `LateUpdate` (owner) | `vThirdPersonInput.LateUpdate` | `InputHandle`: camera rotate -> `UpdateTargetDirection` -> yaw (`RotateWithAnotherTransform` = `Rigidbody.MoveRotation(yaw=camera yaw)`), then move/jump/crouch/fly/fast-dive input (blocked unless `GameManager.CanPlayersAct` and not movement-locked). |
| `LateUpdate` | `vThirdPersonCamera.LateUpdate` | `CameraMovement` (follow, collision, recoil, shake). |
| `FixedUpdate` 20 Hz | `vThirdPersonInput.FixedUpdate` | `AirControl()` (owner and bots). |
| `FixedUpdate` 20 Hz | `PlayerController.FixedUpdate` | `HandleFalling()` (fall start Y, landing -> fall damage, glide trigger), stores previous velocity. |
| 24 Hz | Photon | `OnPhotonSerializeView` (PlayerController, PlayerIK). |
| Coroutines | `PlayerHealth` | downed bleed every 1 s; shield regen every 5 s while armor < max; immunity timer (`ModeInfo.ImmunityTime`); 1 s downed immunity. `PlayerChannellingController`: one coroutine per channel. `PlayerRevive`: `Update` toggles the channel when conditions change. `CameraManager`: zoom coroutine, kill-cam coroutine (2 s). |
| Async timers | `PlayersManager` | respawn delay (`max(RespawnDelay, 2 s)`), `AsyncHelper.WaitAndExecute`. |

Execution order between the `LateUpdate`s of input and camera is not set in code **(open question: script execution order lives in the 1v1.dll MonoScript metadata, not exported)**.

## 3. Movement (real values)

Source for all of these: `EXP/Assets/Resources/PolyPlayer.prefab` (`vThirdPersonController`, `Rigidbody`, `CapsuleCollider`), complete list in `ignored/re/player/player_params.csv`.

### 3.1 Body and physics

| Item | Value |
|---|---|
| Root transform scale | 0.95 (so world capsule radius ~0.285, height ~1.43) |
| Root `CapsuleCollider` | radius 0.3, height 1.5026, direction Y, center (0, 0.696, 0), solid |
| Rigidbody | mass 40, drag 0, angular drag 0.05, gravity on, **interpolate**, **continuous** collision, constraints 112 = freeze rotation X/Y/Z |
| Gravity | PhysX -9.81 plus **extra gravity** `extraGravity = -10` applied each `Update` while airborne (x2 in the 0.08-0.2 m "near ground" band) = about -19.8 m/s^2 effective |
| Physic materials swapped on the capsule | `MaxFriction` (1/1, combine Max) when grounded and idle; `Friction` (0/0, combine Max) when grounded and moving; `Slippy` (0/0, combine Min) in air or during knockback (`Assets/PhysicMaterial/*.physicMaterial`) |
| Crouch collider | root capsule disabled, `LegsCollider` (r 0.3, h 0.9, center y 0.56) becomes solid |
| Crawl (downed) collider | `CrawlCollider` (r 0.3, h 0.9, direction **Z**, center y 0.56) solid, root disabled |
| Gravity / fixed step | `m_Gravity (0,-9.81,0)`, `Fixed Timestep 0.05`, `Maximum Allowed Timestep 0.333`, contact offset 0.01, solver iterations 6/1 |

### 3.2 Locomotion (always strafe-style)

`locomotionType = 1 (OnlyStrafe)` so the "free" speeds (0) are never used; `PlayerController.isStrafing` is also 1.

| Parameter | Value | Notes |
|---|---:|---|
| `strafeSprintSpeed` | **6.0** m/s | used standing (sprint forced on: tier factor 1.5) |
| `strafeRunningSpeed` | **4.5** m/s | used when crouched (tier factor 0.75) |
| `strafeWalkSpeed` | 2.0 m/s | only if channel/general multiplier pulls the tier factor <= 0.5 |
| `crawlSpeed` | 1.3 m/s | downed |
| `flySpeed` (god mode) | 10 m/s | |
| tier rule | `num = 1.5*(crouch?0.5:1)*channelMult*generalMult`; `num<=0.5` walk, `<=1` run, else sprint; the chosen speed is **also** multiplied by `channelMult*generalMult` | quirk to keep for parity (`vThirdPersonAnimator.cs:130-160`, `vThirdPersonController.cs:270-276`) |
| ground acceleration | `velocity = Lerp(velocity, dir*speed, 20*dt)` | first-order lag, ~0.05 s time constant at 60 fps; during knockback factor is `dt` instead |
| jump | `jumpHeight 5.5` (vertical velocity), held for `jumpTimer 0.2 s`, then gravity | approx 1.9 m apex, 0.75 s air time **(inferred from the numbers)**; jump while crouched only un-crouches |
| bounce pad (tag `Bounce`) | vy 30 for `BounceTimer 1.8 s` | |
| air control | each FixedUpdate: `velocity = Lerp(velocity, dir*jumpForward(4)*clamp(|input|,1.5), jumpTimePassed*airControlPower(0.15))`, `jumpTimePassed` accumulates air time | `jumpAirControl = 1` |
| `airSpeed` | 3 | unused in the code read (field exists) |
| ground check | sphere cast, origin pos+up*r, radius 0.9r, length r+2, mask `groundLayer`; `groundDistance = round(hit - 0.1r, 2)`; grounded when <= `_fallStopDistance` 0.08; airborne when >= 0.2 (0.5 if horizontal speed^2 > 1) | |
| `groundLayer` | Default, BuildingCulling, Wall, Ramp, Floor, Roof, Ground | so players walk on building pieces |
| slope | `slopeLimit 45`; on slopes steeper than 46 deg (<= 85) the player slides (`vy = -clamp((angle-45)*2, 0, 10)`) | |
| step offset | `CheckForStepOffset = 0` in the prefab: **no step-up** (`stepOffsetStart/End` are 1/1 and unused) | CharacterController-style stepping does not exist |
| knockback | `v *= 0.2` (grounded) / `0.8` (air), then `AddForce(force*KnockbackMultiplier(1), Impulse)` (dv = force/40), loss-of-control time = `|force|*0.0005` s | sources: explosions, shockwave, knockback weapon effect, props, snowball |
| speed / jump modifiers | `ApplySpeedMultiplier(%)`, `SetChannelSpeedMultiplier`, `ApplyJumpBoost(%)` (`jumpHeight *= 1+p/100`), `ApplyJumpMultiplier(%)` (also scales `extraGravity` by `3(1+p/100)`), `CustomJump(vel, airControl, duration)` (leap) | used by abilities and statuses |
| weapon speed | each weapon asset has `BonusMoveSpeedMultiplier` (pickaxes +0.25, others 0) and `ChannelMoveSpeedMultiplier` (3 weapons 0.65, 1 weapon 0.7) | `ignored/re/player/weapon_camera_move.csv` |
| out of bounds | `PlayerBoundaries`: y below `Map.MinGroundSize.y` (NormalMap -1, BR_City -20) or above max (500) => respawn at initial/spawn point (parkour: checkpoint); Box modes clamp xyz | map bounds come from scene `Map` component fields |

### 3.3 Crouch, slide, dive, parkour

* **Crouch** (Shift, toggle): lowers the camera height from 1.5 to 1.0, forces "walk" tier (4.5 m/s), swaps colliders. Not allowed in the air unless forced. Rewired action 26.
* **Slide**: only the passive steep-slope slide above. No slide button.
* **Crawl**: not an input; set when downed (`SetCrawling`).
* **Dive / glide (battle-royale drop)**: `DiveStateTrigger` volumes call `SetDiveState(true)` (`ModeInfo.DoPlayersStartInDiveState` is 0 in all 85 shipped modes). Dive: vertical velocity = `-lerp(5, 27, diveStrength)` where strength follows camera pitch 15..70 deg (smoothing 4/s); horizontal x1.2. **Glide** starts when `y <= Map.GlideStartingHeight` (50 on NormalMap/BR_Western, 30 on BR_City/Dragons Island/Mini BR): vertical -5, horizontal x1.5, ease 3/s. Landing ends both. `FastDiveToggle` (action 36) forces max strength. Camera in dive: FOV 80, distance 3, right offset 0, 5 s zoom, pitch pre-rotated to -40 deg over 1 s.
* **Parkour**: `IsParkourMode` modes (3) use checkpoints (`CheckpointManager`) and skip landing effects; no extra movement verbs.
* **God mode / fly**: `isGodMode` (test builds / dive pre-start): free flight at `flySpeed`, jump = up, crouch = down.

### 3.4 Fall damage

`PlayerController.HandleFalling` (FixedUpdate) records Y when leaving the ground; on landing `PlayerHealth.HandleFallDamage(lastY, newY)` runs **only on the owner and only if the mode has `IsFallDamageEnabled`** (65 of 85 modes). With `x = drop - 12.6 m`: if `x >= 0`, damage = `curve(x / 9.9) * maxHealth`, pierces armor, sent as `TakeHit(int damage, pos, creatorId, pierce=true)` to all. Curve keys (t, v): (0, 0.111), (0.145, 0.190), (0.289, 0.260), (0.364, 0.341), (0.492, 0.491), (0.642, 0.640), (0.704, 0.740), (0.841, 0.991), (1, 1.0) = 11 % of max HP at 12.6 m, 100 % at 22.5 m. Hermite tangents are in `ignored/re/player/curves.json`. Falling during a custom jump resets the start Y.

## 4. Camera

Rig: `vThirdPersonCamera` + `CameraManager` on one GameObject with the `MainCamera` (`Maps/NormalMap.unity`; every map scene contains a `vThirdPersonCamera` object, but only NormalMap was read, see open question 4). No shoulder swap exists anywhere in the code.

| Parameter | Value |
|---|---|
| Vertical FOV / near / far | 50.534 deg (= 80 deg horizontal at 16:9) / 0.1 / 1000 |
| `defaultDistance` | 2.57 m behind |
| `rightOffset` | 0.2 (fixed over-the-right-shoulder) |
| Pivot height | `_initHeight 1.5` above the feet (crouch 1.0, lerp `smoothFollowCrouch 20`) |
| Sensitivity multipliers | `xMouseSensitivity = yMouseSensitivity = 1` (real sensitivity comes from `InputCalculations`) |
| Pitch limits | `yMinLimit -89` (look up) .. `yMaxLimit +80` (look down; Unity pitch is positive downwards); final rotation clamped to +-89.9 |
| Rotation smoothing | `smoothCameraRotation 10000` (effectively none), `UseCameraFollowSmoothing 0` |
| Position smoothing | distance lerp `smoothFollow 100 * dt` |
| Collision | 4 raycasts from the pivot to the near-plane corners at `defaultDistance`; on hit, distance shrinks (`cullingDistance - 0.1`); sphere-cast upward (r 0.4) to lower the pivot under ceilings. Culling mask `Default, UI, Player, Wall, Ramp, Floor, Roof, Plane, Ground` (spectate: same minus Player) |
| ADS | `CameraManager.SetZoomState(weapon.ZoomSettings)` lerps distance, rightOffset and FOV; **most weapons: FOV unchanged 50.53, distance 1.0, rightOffset 0.6, 0.4 s** (73 of 97 weapon assets); scoped weapons: FOV 15 (13 assets), 25 (1), 37.5 (1), distance 1, rightOffset 0.5/0.35; 5 assets have no zoom. Table: `ignored/re/player/weapon_camera_move.csv` |
| Dive camera | FOV 80, distance 3, rightOffset 0, 5 s, pitch -40 deg start (`CameraManager._diveStateCamSettings`) |
| Recoil | `AddRecoil(Vector2, duration, returnForce)`: offset subtracted from yaw/pitch, returns with `Lerp(.., 0, dt*returnForce)` |
| Shake | per-frame random offset in camera space, intensity lerped to 0 (unscaled time) |
| Kill cam | 2 s, slerp to look at the killer (+1 m up) with a 0->1 linear curve; skipped if `!ShowDeathCam` (27 modes) |
| Aim ray | `CreateShootRayFromCamera`: from a child transform of the camera (`_shootRayPose`, moved to `_rayZoomedPos` while ADS) along camera forward |

Look input (mouse): `delta = Input.GetAxis("Mouse X/Y")` (Unity legacy axis, sensitivity 0.1, `EXP/ProjectSettings/InputManager.asset`) `* 8.267501 * SettingsPanel.SensitivityX/Y` (static default 0.1, real value from the settings UI) `* ZoomedInMultiplier` while aiming (`SniperZoomedInMultiplier*0.25` when scoped), `* Time.timeScale`; invert-Y optional. So about 0.083 deg per mouse count at the default 0.1. Gamepad: `axis * (sens/0.4) * 11.4192 * sens`, vertical x0.5, `* dt * 60` (120 with look acceleration), extra build/edit multipliers. Touch: custom-controller axes 2/3 (or 4/5) `* 8.267501 * Sensitivity` (Y halved, Firebase `YSensitivityFactor`), optional "look acceleration" curve (`Resources/lookacceleration/LookAccelerationSettings.asset`, curve in `curves.json`, delta factor 4, accel factor 1) and `InputSmoothness` lerp. Defaults for the sensitivity sliders are in the MainMenu settings UI (not extracted, **open question**).

## 5. Input (Rewired)

Wrapper: `InputManager` (static, `ReInput.players.GetPlayer(0)`); keyboard + mouse, gamepad (Rewired Gamepad Template GUID `83b427e4-...`), and a **touch "custom controller"** (`TouchController`, elements Axis0..5 + named buttons) driven by Rewired `TouchJoystick/TouchButton` UI components (`MobileHudLayoutManager`, `HudManager._lJoystick`). Source: `EXP/Assets/GameObject/Input Manager.prefab` (`_userData`), flattened by `tools/scripts/player_rewired.py` into **`ignored/re/player/rewired_actions.csv`** (49 actions: id, name, type, category, default bindings per device).

Key facts:

* Action ids (`RewiredConsts/Action.cs`): Jump 0, Slot1 1, Wall 2, Floor 3, Ramp 4, Roof 5, Trap 6, Edit 7, ResetEdit 8, Interact 9, Rotate 10, ScrollBuildings 11, MouseX 12, MouseY 13, Move X/Y 14/15, Place 16, Pause 17, Shoot 18, Aim 19, Reload 20, Slot2/3 21/22, ChangeControllerState 25, Crouch 26, Slot4 27, ScrollWheel 28, Next/PrevSpectate 30/31, OpenWheel (emotes) 32, FreeCursorMode 33, Slot5/6 34/35, FastDiveToggle 36, UI navigation 39-47, DropWeapon 48, Options 49, RotateCharacter 50, LeftTrigger 51, Ability1/2 52/54. Categories: Default (0), UINavigation (1). Map categories: Default (building layout), Shooting (combat layout), Navigation.
* **Keyboard defaults**: W/S = move Y, A/D = move X, Space = jump, Left Shift = crouch, F = slot 1 (pickaxe), 1-5 = slots 2-6, Z/X/C/V = wall/floor/ramp/roof, Y = trap, G = edit, E = interact, R = rotate piece **and** reload, Q/T = ability 1/2, B = emote wheel, Left Alt = free cursor, Esc = pause. Mouse: left = place + shoot, right = reset edit + aim, wheel = scroll buildings / scroll wheel.
* **Gamepad**: left stick move, right stick look, A jump, B edit/change state, X interact/reload, Y ability 1, RT shoot (combat map) or wall (building map), LT aim or ramp, bumpers = roof/floor (building) / scroll (combat), D-pad: left slot 1, down emote wheel, up drop weapon, right interact/trap; Start pause; RS click crouch (combat) / reset edit.
* Controller map switching: `PlayerController.ChangeState` -> `InputManager.SwitchControllerMap(Joystick, category)`: Building/PlacingProps = map 0, Combat = map 1. Keyboard and mouse have one category-0 map holding both building and shooting actions.
* Behaviour defaults: digital-axis gravity/sensitivity 3, snap on, button dead zone 0.5, short press 0.25 s, long press 1 s, mouse axis mode 0 sensitivity 1 (`inputBehaviors[0]`). Rebinds persist through `UserDataStore_PlayerPrefs` (`RebindManager`).
* **Mobile/touch**: crouch button ignores keyboard input if a controller is connected (`vThirdPersonInput.CrouchInput`); look comes from custom-controller axes; sensitivity/acceleration differ (see 4). The default touch map lists Axis0/1/2/3/19/20 with action `-1` in the export, so how the left stick reaches Move X/Y (14/15) is **an open question** (probably a Rewired serialization detail; the `TouchJoystick` writes Axis0/Axis1).

## 6. Health, shield (armor), death, respawn, spectate

### 6.1 Model (`PlayerHealth.cs`, prefab values decoded)

* `_maxHealth 100`, `_maxArmor 100`, `_shieldRegen 0`, regen interval 5 s, `_downedBleedPerSecond 5`, `_reviveHealthPercent 100`, `_downedImmunityDuration 1 s`.
* **Loadout armor** raises the maxima in modes with `UsesLoadout` (73 of 85): max = 100 + sum of equipped armor `HealthBonus` / `ShieldBonus` at the item level (`Photon player properties Health/Armor` are computed client-side by `UserEquipment.CalculateHealthAndArmor`). 10 armors x 50 levels in `ignored/re/player/armor_levels.csv` (e.g. basic level 1 = +70/+70, level 50 = +585/+585; energy level 1 = +73/+50 with `BonusShieldRegen 0.1`; construction has `BonusMaterialHarvestMultiplier 0.25`). So an end-game player can have up to 710 HP (100 + 610, raider/buckshot/energy at level 50) before shield; armor (shield) bonus is up to 702.
* **Starting values** per mode: `StartingHealth` is 100 % everywhere; `StartingArmor` is 100 % in 62 modes, 0 in 23 (e.g. GrandBattleRoyale starts with no shield). Bots: `StartingBotArmor` 100/0/20/50. `RespawnStartingArmor` applies to respawned players. Table: `ignored/re/player/mode_player_params.csv`.
* **Damage application** (`ApplyHit`): ignored if dead, game not started, or immune. If downed: HP only. Else armor first (unless `pierceArmor`), overflow into HP; if HP goes above max (heal overshoot) the excess goes to armor. Clamp both to [0, max]. Fall damage, storm and bleed pierce armor. Health is an `ObscuredInt` (ACTk).
* **Who owns health:** every client runs `ApplyHit` for every player (so mirrors stay roughly in sync for HUD/spectate), but only `photonView.IsMine` (the victim; for bots, the master client) runs down/death decisions. `Siphon` (killer heals `ModeInfo.Siphon`: 10, 30, 50 or 200 in 20 modes) and `HealPlayer` change only the local copy **(inferred: mirrors on other clients are not updated by siphon)**.
* **Shield regen**: coroutine every 5 s heals `_shieldRegen` armor (prefab 0 + `ceil(maxArmor * BonusShieldRegen)` from armor) while armor < max; restarts on hit.
* **Immunity**: `ModeInfo.ImmunityTime` (1/2/3/5 s) after spawn/game start with a visual bubble; also 1 s after being downed.
* **Last-hit attribution**: a stack of recent `HitInfo`; if the killing blow is fall/zone/bleed, the killer is the most recent player hit within 5 s (or the downer for bleed) (`SetActualKiller`).
* `DefenceMultiplier`, `CanDie`, `IsTargetMode` (one-shot dummy targets) are runtime switches.

### 6.2 Death, respawn, spectate

1. Owner reaches 0 HP: `ShouldDownPlayer()` (mode `HasDownedState` and a live teammate) -> `PlayerDown` RPC (all) else `Die()` -> `PlayerDied` event -> `PlayersManager.CallPlayerDiedRPC` -> RPC `PlayerDiedRemote(deadId, killerId, damageSourceId, isHeadShot)` to **AllViaServer** (ordered).
2. Every client: removes the player from the live dictionaries, updates kills/deaths/score, fires `PlayerDied` (kill feed, camera, UI). `PlayerEffects` plays death sound + dissolve and `SetActive(false)` (the dead object is not destroyed there). `PlayerController.OnPlayerDied` disables hit colliders, locks movement.
3. **Respawn** (27 modes `RespawnOnDeath`; types Unlimited 0 / Elimination 1 / Custom 2): after `max(RespawnDelay, 2 s)` the dead player's client calls `PhotonNetwork.Instantiate("PolyPlayer", spawn, rot, 0, {isBot=false, isRespawn=true})`: **respawn = a brand new networked object**, not a reset (only bots use `PlayerController.Respawn`). Spawn point choice: `PlayersManager.GetPlayerSpawnPoint` (team spawn groups; ordered by actor number at match start and in score-on-death modes, random otherwise; `ZoneCircle.GetRandomSpawnPoint` for respawns in zone modes). Delays: Clash modes use `RespawnType Custom` with delay 0 (their own mode manager handles respawn, `PlayersManager` skips them), LOLBall 7 s, TeamDogTags/Pumpkin 5 s, Teams_2v2_Competitive 20 s (Elimination), FFA/Arena/Practice/AimTrainer 0 s (min 2 s applies).
4. **Spectate** (`SpectateManager`, modes with `HasSpectate`, 82 of 85): after the kill cam, follow the killer or the next teammate (`NextSpectate/PreviousSpectate`), camera mode FollowAim (copies the target's aim direction) or FreeForm (look input). The chosen target is broadcast with `RaiseEvent(code 1, [myActor, targetPlayerId], ReceiverGroup.All, Reliable)` (used so the spectated player can show "being watched"; **(inferred)**).
5. **Downed (7 duo/trio/squad modes)**: HP set to max, crawl pose, bleed 5 HP/s (1 s ticks, pierces armor), 1 s immunity. A teammate revives by standing still (grounded, no input, not shooting) inside the downed player's `ReviveCollider` (sphere r 1.32 at y 0.5, layer 20 `PlayerDetection`, tag `ReviveCollider`) for **5 s** (prefab `_timeToRevive 5`, script default 2) -> `PlayerRevivedRemote` RPC -> HP = max. If every teammate is down/dead the downed players die (`CheckIfTeamWiped`).

## 7. Emotes, colours, skins

* **Emotes** (`EmoteManager`): RPC `PlayEmoteInGame(emoteId, userId)` / `StopEmoteInGame()` to all; plays Animator state `MainAnimationName` on emote layer 5 (menu layer 1) via `Animator.Play(state, layer, 0)`; stickers show a world sprite for 2.5 s. 100 emotes (24 dances, 76 stickers) in `Resources/LocalProductsData.asset` -> `ignored/re/player/emotes.csv`. Emote cancels when the player moves (`StopEmote` in `MoveCharacter`) and cannot start while diving. Wheel UI: `OpenWheel` action + `ChoiceWheelManager`.
* **Colours** (`PlayerColors`, `Resources/PlayerColors.asset`): 9 team/player colours (red, green, yellow, orange, purple, cyan, pink, black, blue); the local player is always blue (swapped to the last slot), others by room order index (or `PlayerId % 9` in `ArePlayerColorsStatic` modes; team index in team modes; HSV `(value, 0.6, 1)` for custom-colour modes via RPC `ChangeColorRPC(float)`). Enemy rim outline/silhouette via `PlayerSkinManager`.
* **Skins** (`PlayerSkinManager`, `SkinPack`): the prefab embeds the `QUICK` pack (10 `PlayerSkinPart` meshes, skinned rig, hit colliders); the other 10 packs (`ANCIENT_EMPIRE ... VIOLET`) are Addressables prefabs instantiated under the player (`ChangeSkin`, RPC `ChangeSkinsRPC(skinId)`); each pack brings its own colliders, `AnimatorController` (override controllers `*Animator.overrideController`) and hand/back anchors. Hit colliders live on bones (layer 24 `PlayerHitCollider`, trigger; head capsule layer 21 `PlayerHead` tag `Head`); `HitBoxSizeMultiplier` from Firebase remote config can scale them (default 1).

## 8. Layers, tags, colliders

Layer table (index: name) from `ProjectSettings/TagManager.asset`: 0 Default, 5 UI, 6 Barrier, 7 BuildingCulling, **8 Player**, 9 Wall, 10 Ramp, 11 Floor, 12 Roof, 13 Trap, 14 Building, 15 Plane, 16 Ground, 17 BuildingIgnoreRaycast, 18 ToggleableBuilding, **19 OurPlayer**, 20 PlayerDetection, **21 PlayerHead**, 22 AutoAim, 23 Zone, **24 PlayerHitCollider**, 25 PlayerNoCollision, 26 Prop, 27 BuildingEdit, 28 LOLBall, 29 NonBuildable, 30 InvisibleWall, **31 BotPlayer**. Tags: LegsCollider, Plane, Floor, Ramp, Wall, Roof, BuildingEditLayout, Ground, Head, AutoAim, Weapon, Door, PlayerBody, BuildingEdit, PlayerHead, TeamPlayer, Bounce, NonBuildable, PlayerPressedUi, Teleporter, IgnoreUI, SoccerBall, ReviveCollider, LOLBall.
Full collision matrix decoded to `ignored/re/player/layers.csv` (matrix verified symmetric). Key consequences: **Player (8) does not collide with Player (8)** (remote players do not block each other) but the local `OurPlayer` (19) collides with `Player` and `BotPlayer`; Wall/Ramp/Floor/Roof collide with all player layers and Default/Barrier/Prop/LOLBall; `Plane` collides only with Barrier and Player; `AutoAim` and `Trap` collide with nothing.
At runtime `PlayerController.Start` re-layers the local player (`Player`/`PlayerHead`/`PlayerHitCollider` -> `OurPlayer`), bots to `BotPlayer`, and remote players in Race mode to `PlayerNoCollision`.
Prefab colliders: root capsule (solid, layer 8), `LegsCollider` (trigger when standing, tag `LegsCollider`, carries `PlayerDetector` for `ReviveCollider`), `CrawlCollider`, `ReviveCollider` (sphere r 1.32, disabled until downed), `AutoAim` and `AutoShootCanceller` (trigger spheres r 0.6, layers 22/25), bone hit colliders (capsules/spheres, triggers).
Raycast masks used by shooting (`WeaponsController`): players = {Player, OurPlayer, PlayerHead, PlayerHitCollider, BotPlayer}; buildings = {Barrier, BuildingCulling, Wall, Ramp, Floor, Roof, Trap, Building, Prop}; other = {Ground}; auto-aim = {AutoAim}. Footstep ray mask = {Wall, Ramp, Floor, Roof, Trap, Building, Ground}.

## 9. Animator parameters used by gameplay code

Controller `Assets/AnimatorController/PlayerAnimator.controller` (47 parameters, 6 layers: Base, UpperBody, Abilities, Shot, PickaxeLayer, FullBodyOverride; Base has `Airborne` (Landing/Jump/Falling) and `Locomotion` (+`Crawling`) sub-state machines; states tagged `Crawling`/`HeadTrack`/`CustomAction`). Full table with setter scripts: **`ignored/re/player/animator_params.csv`**; layer/state dump: `animator_states_PlayerAnimator.txt`.

| Parameter(s) | Type | Set by |
|---|---|---|
| `InputHorizontal`, `InputVertical`, `InputMagnitude`, `IsStrafing`, `IsGrounded`, `IsCrouching`, `GroundDistance`, `VerticalVelocity` (airborne only) | float/bool | `vThirdPersonAnimator.UpdateAnimator` (every frame; dampTime 0.1) |
| `IsDiving`, `IsGliding`, `DivingStrength`, `IsCrawling` | bool/float | same, only if the controller has the BR parameters |
| `IsReviving` | bool | `PlayerRevive.ToggleRevivingAnimation` (RPC) |
| `MovesetId`, `WeaponId` (float) | | `WeaponsController` from `WeaponStats.AnimationSettings` |
| `Idle*/Aiming*/Reload*` (Pistol, Rifle, Shotgun, RPG, Pickaxe, Kunai), `Shoot`, `PickaxeHitTrigger`, `Drinking`, `Unarmed` | triggers | names come from weapon assets (`AnimationSettings.*Trigger`), set by `WeaponsController` |
| `StopEmote` (trigger), emote states | | `EmotesData` asset + `EmoteManager` |
| `PowerUp` (bool) | | `PlayerAbilities` |
| `DragonsGrasp`, `FireOrb`, `Charge`, `Combust`, `Visor`, `BarrierAppear`, `Dash`, `Slice`, `AquaCannon`, `RunSpeedMultiplier` | | names supplied by ability UX data assets (`Assets/Scripts/Gameplay/AbilitiesSystem/Data/**`) |
| `ThrowBall` | trigger | `LOLBallHandBall` |

Root motion is **on** in the Animator (`m_ApplyRootMotion 1`) but the controller ignores `deltaPosition` (`useRootMotion = 0`) and only uses `animator.rootRotation`. Animator culling mode: remote players `CullCompletely` and `AnimatePhysics` beyond 40 m (30 in prefab) on "optimized animators" quality (`vThirdPersonAnimator.HandleAnimatorUpdateTime`).

## 10. What goes over the network (this area)

| Mechanism | Payload | Caller -> receiver |
|---|---|---|
| `OnPhotonSerializeView` `PlayerController` | position, rotation, velocity (Vector3), speed, direction, isGrounded, isSprinting, isCrouching, isCrawling; 24 Hz (`SendRate = SerializationRate = 24` set in `PlayerController.Awake`); view sync `UnreliableOnChange` | owner -> others (interpolated by `AnySync.MotionGenerator`, latency `1/24 + 0.05 = 0.092 s`, error correction 10, time correction 3) |
| `OnPhotonSerializeView` `PlayerIK` | aim position (Vector3) | owner -> others |
| RPC `ChangeStateRemote(PlayerState)` | Combat/Building/PlacingProps | owner -> All |
| RPC `ChangeColorRPC(float)` | hue | -> all |
| RPC `TakeHit` (5 overloads on `PlayerHealth`) | (a) `int damagerId, string sourceId, int weaponLevel, Vector3? pos, int shots, int headshots, int damage` (weapon hit, damage computed by the shooter); (b) `string sourceId, int level, Vector3? pos, int creatorId` (damage derived on receive); (c) `int damage, Vector3? pos, int damagerId, bool pierce` (fall damage; accepted only if sender == owner); (d) `string sourceId, int damage, DamagerType, Vector3? pos` (storm/bleed; sender == owner); (e) `int attackerId, string abilityId, int damage, Vector3? pos` | shooter/owner -> **All** on the victim's PhotonView |
| RPC `TakeRestorativeHit` (2 overloads), `PlayerDown()` | heal/revive-related | -> All |
| RPC `ToggleRevivingAnimation(bool)`, `ChannelReviveRemote(bool)`, `PlayerRevivedRemote()` | revive channel | reviver -> All |
| RPC `ChannelStateChangedRPC(PlayerChannelType, bool)` | channel indicator | owner -> Others |
| RPC `PlayEmoteInGame(string, string)`, `StopEmoteInGame()` | emote id + user id | -> All |
| RPC `ChangeSkinsRPC(string)` | skin id | -> All |
| RPC `PlayersManager.PlayerDiedRemote(int, int?, string, bool)` | death record | victim (or master for bots) -> **AllViaServer** |
| `RaiseEvent(1, [actor, targetId])` | spectate target | reliable, receivers All |
| Spawn | `PhotonNetwork.Instantiate("PolyPlayer", pos, rot, 0, [isBot, isRespawn])`; bots via `InstantiateRoomObject` (master owns) | |
| Player custom properties read here | `Health`, `Armor`, `EquippedArmor`, `Skin`, team | set in `Connector` (see network map) |

Exhaustive RPC/serialize catalogue belongs to the network map.

## 11. Engine dependence vs pure logic

| Pure game logic (ports straight) | Needs an engine replacement |
|---|---|
| Health/armor/downed/revive state machine, damage routing, shield regen, bleed, siphon, immunity timers, last-hit attribution, fall damage formula + curve, speed tier/multiplier rules, jump multiplier rules, respawn/spectate target logic, colour assignment, emote/skin id logic, input action list, look-delta formulas, sensitivity maths, camera follow maths (given a ray-cast function), armor tables, per-mode player parameters | **Rigidbody + CapsuleCollider (PhysX)** with continuous collision, interpolation, physic-material friction combine, sphere-cast ground check, per-frame velocity writes; `Physics.autoSyncTransforms`; **Animator** (blend trees, 6 layers, root rotation, state tags, `Animator.Play`, IK for arms/aim); **raycasts / layer masks** (camera collision, ground check, hit detection against bone colliders); **trigger volumes** (`PlayerDetector`, `DiveStateTrigger`, revive sphere, teleporters, bounce pads); Photon interpolation (`MotionGenerator`); Rewired (device layer, rebinding, touch controls); Addressables skin packs; NavMesh for bots (modes map). |

## 12. Open questions

1. Script execution order between `vThirdPersonInput.LateUpdate` and `vThirdPersonCamera.LateUpdate` (not exported).
2. Default values of the mouse/aim sensitivity sliders and `ZoomedInMultiplier` (live in MainMenu settings UI and PlayerPrefs).
3. Touch movement path (default touch map has action `-1` on Axis0/1; see section 5).
4. Whether the camera values differ in other maps (read only from `NormalMap`; all maps carry a `vThirdPersonCamera`).
5. Exact `LegacyMagneticAimAssist` / `AimAssistEnemyFollower` behaviour (combat map owns aim assist; values are in `player_params.csv`).
6. `PUN2Player.prefab` is a leftover PUN demo prefab (capsule stub); `Maps/Offline/Practice` and which prefab each mode really spawns is a modes-map question (everything found spawns `PolyPlayer`).
7. Mixed Update/FixedUpdate physics (velocity set in `OnAnimatorMove` each frame, 20 Hz physics): exact replay of the feel needs either the same loop structure or a retuned fixed-step character controller.
8. Whether `Siphon`/`HealPlayer` ever sync to other clients (looks local-only).

## 13. Rust/Bevy port notes

**Engine-free sim crate (`rusty1v1-sim`, shared by client and server)**
* `PlayerState` struct: position, velocity, yaw/pitch, flags (grounded, crouch, crawl, dive, glide, jumping), timers; `PlayerParams` loaded from the extracted tables (`player_params.csv`, `curves.json`).
* Movement step as a pure function of (state, input, ground-query results, dt): 6/4.5/1.3 m/s tiers, first-order velocity lag `20*dt`, jump (5.5 m/s for 0.2 s), extra gravity -10 on top of -9.81, air control lerp, knockback impulse (dv = force/40), dive/glide caps. Run it at a **fixed tick** on the server (20-60 Hz); the original is frame-rate dependent so pick a tick and re-tune once.
* Health module: `max = 100 + armor bonuses`, `apply_hit(dmg, pierce)`, down/revive/bleed, regen, immunity, siphon, fall-damage curve (Hermite keys), last-hit attribution (5 s). Make the server the owner of HP (the original is not).
* Input mapping table (action ids/bindings) and look-delta maths as data + pure functions; camera follow as a function of (target pos, yaw, pitch, crouch height, ray-cast closure).
* Respawn/spectate target selection and spawn-point rules (modes crate).

**Bevy-side replacements**
* Character body: a kinematic capsule controller (e.g. a Rapier/Avian character controller) driven by the sim step, plus a sphere-cast ground check with the same radius (0.9 x 0.285..0.3) and masks; keep the capsule at world r 0.285, h 1.43 (prefab scale 0.95). The Unity friction-combine swapping can be replaced by explicit "idle/moving/air" damping.
* Skeleton/animation: glTF skins from the ripped models, an animation state machine mirroring the 6 layers and the parameters in `animator_params.csv` (locomotion blend by `InputHorizontal/Vertical/Magnitude`, airborne sub-machine, crawl, emote layer, upper-body weapon layer).
* Hit colliders: per-bone capsules/spheres (names `Spine_01`, `Spine_02`, `HeadCollider`, limbs) as sensor shapes on layers equivalent to PlayerHitCollider/PlayerHead; headshot = head collider.
* Camera: Bevy camera entity reproducing the rig (vertical FOV 50.534, distance 2.57, right 0.2, height 1.5/1.0) with sphere/ray queries for collision, ADS lerps from weapon data.
* Input: `leafwing-input-manager`/`bevy_input` actions mirroring the Rewired table, gamepad and touch layers later.
* Remote players: snapshot interpolation with ~92 ms latency and error correction, replacing `MotionGenerator`.

## 14. Facts other areas must agree with

| Fact | Value | Source |
|---|---|---|
| Fixed timestep | 0.05 s (20 Hz) | `ProjectSettings/TimeManager.asset` |
| Photon send / serialization rate | 24 / 24 | `PlayerController.cs:363-364` |
| Base max HP / armor | 100 / 100; loadout adds armor `HealthBonus`/`ShieldBonus` (per armor: HealthBonus 62-73 at level 1 and 518-610 at level 50; ShieldBonus 50-84 at level 1 and 418-702 at level 50; so max HP is up to 100+610 = 710) | `PlayerHealth` prefab, `armor_levels.csv` |
| Starting HP/armor % | HP 100 % in all 85 modes; armor 100 % in 62 modes, 0 in 23 | `modes.csv` |
| Immunity after spawn | 1 s (10 modes), 2 s (51), 3 s (4), 5 s (20) | `modes.csv` |
| Siphon | 10, 30, 50, 200 HP on kill in 20 modes | `modes.csv` |
| Fall damage | free up to 12.6 m, 11 % max HP at 12.6 m, 100 % at 22.5 m, pierces armor, 65 modes | `PlayerHealth` |
| Downed: bleed 5 HP/s, 1 s immunity, revive 5 s, revive radius 1.32, revive to 100 % | | prefab |
| Ground / crouch / crawl speed | 6.0 / 4.5 / 1.3 m/s; jump velocity 5.5 for 0.2 s; extra gravity -10 | prefab |
| Weapon move-speed modifiers | pickaxes `BonusMoveSpeedMultiplier` +0.25; 3 weapons channel 0.65, 1 weapon 0.7 | weapon assets |
| Player capsule | r 0.3, h 1.50, scale 0.95; legs capsule r 0.3 h 0.9 | prefab |
| Layers | Player 8, OurPlayer 19, PlayerHead 21, PlayerHitCollider 24, BotPlayer 31; Wall/Ramp/Floor/Roof 9-12 are walkable ground | `TagManager.asset` |
| Camera | vertical FOV 50.534, dist 2.57, right 0.2, ADS dist 1.0 right 0.6 (most weapons) | scene, weapon assets |
| Player id | humans `CreatorActorNr`, bots `1000 + ViewID` | `PlayerController.cs:331` |
| Minimum respawn delay | 2 s | `PlayersManager.cs:16` |
| Spectate event | `RaiseEvent` code 1, reliable, all | `SpectateManager.cs:321` |

## 15. Files produced by this map

Committed: this file; scripts `tools/scripts/player_yaml.py` (Unity-YAML reader + ACTk decoder), `player_prefab_dump.py`, `player_prefab_diff.py`, `player_scene_extract.py`, `player_layers.py`, `player_rewired.py`, `player_animator_params.py`, `player_params.py`.
Bulk (gitignored, `ignored/re/player/`): `player_params.csv` (402 tunables with source paths), `rewired_actions.csv`, `animator_params.csv`, `animator_states_PlayerAnimator.txt`, `layers.csv`, `armor_levels.csv`, `mode_player_params.csv`, `weapon_camera_move.csv`, `emotes.csv`, `curves.json`, `PolyPlayer_components.txt` (+ `BattleRoyaleBot/BasicZombie/FastZombie_components.txt`), `MotionGenerator.decompiled.cs.txt`, `ObscuredFloat.decompiled.cs.txt`.
