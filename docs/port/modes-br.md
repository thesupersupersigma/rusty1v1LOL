# Battle Royale family (Task 12): Showdown, Grand BR, Mini BR, the bot and FTUE modes

21 modes played on the five BR maps (`BR_City`, `BR_Western`, `BR_Dragons_Island`, `Mini_BR_City`,
`BR_Practice_City`): a match starts on a floating waiting platform, the platform dissolves, the players dive and
glide down, loot weapons, potions and crates, the 4-phase storm closes in and the last player (or team) standing
wins ("You are #1"). Built on the wave-2 core (`docs/port/modes-plan.md` §4a: `items.rs`, `bot.rs`, the zone);
this family adds `crates/sim/src/br.rs`, the dive and glide in `player.rs`, the consumable channel, ammo delay and
weapon levels in `world.rs` / `combat.rs`, `crates/client/src/br_view.rs`, the crate art in `items_view.rs` and the
BR weapons' icons in `hud.rs`. The bots' brain (`brbots.rs`) is the Bots family's: until it lands, bots stand idle.

`DEC` = `ignored/decompiled/1v1/`, `EXP` = the Unity export, `RE` = `ignored/re/`. Guesses are marked
**(inferred)**.

## 1. The modes (every field from `RE/modes/modes_decoded.csv`)

Common to all 21: `WinConditionType` LastPlayersStanding, `SpawnPointsType` FFA (the platform's 16
`WaitingPlatformSpawnPoints`), `StartingHealth` 100 / `StartingArmor` 0, `MaxWeaponSlots` 6, finite ammo with
`StartingWeaponAmmoPercentage` 20, building materials 0 at the start (`DefaultBuildingMaterialsPerBuilding` 20, Custom
50), fall damage on, `IsZoneMode` 1 and `HasFinalShowdown` 1, `CanTimeOut` 0 (no clock: the storm ends it),
`MaxPowerCoreDropsOnDeath` 5, `UseSoloMatchResultScreen` 1, `DelayBeforeResultScreenDisplay` 5 s, no respawn.

| Mode | Type | Scene pool | Players | Teams | Start | Loadout | Drops on death | Power cubes | Ammo delay | Notes |
|---|---|---|---|---|---|---|---|---|---|---|
| `Showdown` | Standard | Western/City/Dragons 33 each | 1-16 | - | Countdown | yes | weapons, ammo, materials | yes | 5 s | ult charge 7; sub-modes Showdown/_Duos |
| `Showdown_Custom` | Standard | same | 2-16 | - | Countdown | yes | ammo, materials | yes | 5 s | custom game, bot armor 50 |
| `Showdown_Duos` | Standard | same | 2-16 | 8 x 2 | Countdown | yes | ammo, materials | yes | 5 s | downed state |
| `Showdown_Trios` | Standard | same | 3-15 | 6 x 3 | Countdown | yes | ammo, materials | yes | 5 s | downed state |
| `Showdown_Squads` | Standard | same | 4-16 | 4 x 4 | Countdown | yes | ammo, materials | yes | 5 s | downed state |
| `ShowdownZeroBuilds` | Standard | same | 1-16 | - | Countdown | yes | ammo, materials | yes | 5 s | builds disabled |
| `ShowdownZeroBuilds_Duos` | BattleRoyale | same | 2-16 | 8 x 2 | Countdown | yes | ammo, materials | yes | 5 s | builds disabled, downed |
| `Showdown_Offline` | Standard | same | 1 (+15 bots) | - | Countdown | yes | ammo, materials | yes | 5 s | offline, immunity 2 s with bubble |
| `Showdown_FTUE` | Standard | BR_City | 1 (+15 bots) | - | Countdown | yes | weapons, ammo, materials | yes | 10 s | offline, `CanDropWeapons` 0 |
| `GrandBattleRoyale` | BattleRoyale | Western/City/Dragons | 1-16 | - | Countdown | no | weapons, ammo, materials | no | 0 | loot only |
| `GrandBattleRoyale_Custom` | BattleRoyale | same | 2-16 | - | Countdown | no | weapons, ammo, materials | no | 0 | custom, no bots (`IsBRBotsMode` 0) |
| `GrandBattleRoyale_Duos` | BattleRoyale | same | 2-16 | 8 x 2 | Countdown | no | weapons, ammo, materials | no | 0 | downed state |
| `GrandBattleRoyaleZeroBuilds` | BattleRoyale | BR_City | 1-16 | - | Countdown | no | weapons, ammo, materials | no | 0 | builds disabled |
| `MiniBattleRoyale` | BattleRoyale | Mini_BR_City | 4-10 | - | **StartInstantly**, cannot move while waiting | no | weapons | no | 0 | no bots |
| `MiniBattleRoyale_Custom` | BattleRoyale | Mini_BR_City | 2-8 | - | Countdown | no | weapons | no | 0 | custom, no bots |
| `MiniBattleRoyale_Duos` | BattleRoyale | Mini_BR_City | 6-10 | 5 x 2 | Countdown | no | weapons | no | 0 | downed state, no bots |
| `BattleRoyaleFirstMatch` | BattleRoyale | BR_City | 1-16 | - | Countdown | no | weapons, ammo, materials | no | 0 | |
| `BotsPracticeMatch` | BattleRoyale | Western 1 / City 9 | 1 (+15 bots) | - | Countdown | no | weapons, ammo, materials | no | 0 | offline, immunity 2 s, own result board |
| `BotsPracticeMatchFTUE` | BattleRoyale | BR_Practice_City | 1 (+15 bots) | - | Countdown | no | weapons, ammo, materials | no | 0 | offline |
| `MiniBattleRoyaleBots` | BattleRoyale | BR_Practice_City | 2-10 | - | Countdown | no | weapons | no | 0 | |
| `MiniBattleRoyaleBotsTeams` | BattleRoyale | BR_Practice_City | 2-16 | 8 x 2 | Countdown | no | weapons | no | 0 | downed state |

"Loadout" is `_usesLoadout`; it only takes effect with the remote flag `AreLoadoutsEnabled` (`combat.md` §3.2), which
this port keeps off (`brainstorm.md` §1.16, `data/original/modes.ron` `loadouts_enabled: false`). So the Showdown
modes play here as the original does without remote config: the pickaxe (`defaultpickaxe_loadout`) and the loot on
the ground (`WeaponPickupRandomizer` keeps the pickups because `UsesLoadout` is false). One RON edit turns loadouts on:
then they start with pickaxe + 9mm + SCAR and the ground pickups go (`items::on_start`).

## 2. The waiting platform (`br.rs`)

* **Spawn**: the FFA points are the platform's (`BR_City` 16 points at y 203.5); players fall onto its floor
  (`BR_Waiting_Platform/Colliders/Collider (9)`, top at y 199) and its bounce-pad mesh.
* **Countdown** (`GameManager.CheckPlayersReady`, `DEC/Assets/Scripts/GameManager.cs:834-840`):
  `TimeWhenGameShouldStart = max(sceneLoaded + MinWaitTimeForPlayers, now + _gameStartDelay)`;
  `MinWaitTimeForPlayers` is remote config, `?? 10f` without it. The core starts a full room after the scene's 3 s;
  `br::after_step` stretches the first `Starting` to 10 s (200 ticks) for `Countdown` modes. `StartInstantly`
  (`MiniBattleRoyale`) keeps 3 s. `CanPlayersMoveWhileWaiting` (all but `MiniBattleRoyale`) is the core's `can_act`.
* **Dissolve** (`DEC/WaitingPlatform.cs`): at `GameStarted` the platform dissolves over `_dissolveDuration` 1 s;
  `_platformCollidersParent` (`Colliders/`) goes off after 0.5 s, the whole object (the bounce-pad mesh too) after
  1 s. `br::State::platform` 0/1/2; `sync_platform` takes those solids out of `Config::static_solids` (and puts them
  back if a client's prediction rolls back before them). `SimEvent::PlatformDissolved` at 1 s.
* **Immunity**: `ImmunityTime` 5 s (bots practice / Showdown_Offline 2 s) from the spawn, as in every mode
  (`ShouldStartWithInvincibility`, `docs/map/modes.md` §1.2): it runs out on the platform.
* **God mode while waiting to dive** (Task 20; `DoPlayersStartInDiveState`, **off in all 85 modes of the build**, so
  nobody sees this without editing `modes.ron`). With the flag a player does not wait on the platform but hangs in
  the air where it spawned, in the dive state, until `GameStarted`:

  | Rule | Original | Port |
  |---|---|---|
  | The dive state from the spawn | `vThirdPersonController.Start` → `SetDiveState(true)` (`DEC/Invector/CharacterController/vThirdPersonController.cs:85-89`) | `World::reset_avatar`: `Dive::Diving` |
  | God mode until the start | `PlayerController.cs:396-402`: `SetGodMode(true)`, off again on `GameManager.GameStarted` | `World::god_mode()` = the flag and not `game_started()` |
  | What god mode is: a flight, **not** invulnerability. `SetGodMode` switches the rigidbody's gravity off (`vThirdPersonMotor.cs:438-445`); `ControlFlyBehaviour` (`:568-583`) sets the velocity to `flySpeed` (10 m/s × the speed multipliers) × (camera forward × move y + camera right × move x), straight down at `flySpeed` while crouch is held, up while jump is held (`vThirdPersonInput.FlyInput`, `:156-168`) | | `World::act`: `Mods::velocity`; the press of the tick stands for the held button, as Bat Swarm's flight (the input has no held jump or crouch) |
  | No crouch, no jump (`Crouch`, `Jump` return at once, `vThirdPersonController.cs:105-107, 139-141`), no jump hold, no air control (`vThirdPersonMotor.cs:585-611`) | | the flight's velocity replaces them; a fresh avatar is not grounded, so neither toggles |
  | `CheckGround` returns at once (`:715-720`): the grounded flag stays as it was, so no landing, no fall damage, and the dive does not end by touching something; the colliders stay on (it cannot fly through the map) | | `Mods::god`: `move_avatar` skips the ground check after the sweep |
  | `HandleFalling` still runs (`PlayerController.cs:839-851`): a diver below the map's glide height glides | | same |
  | Damage: nothing changes. God mode blocks no damage, storm or knockback; but `ShouldStartWithInvincibility` is `!DoPlayersStartInDiveState` (`ModeInfo.cs:517`), so these modes give **no spawn immunity** before the start (`PlayerHealth.cs:149`, `:649`); a spawn after the start is immune as usual | | `reset_avatar`: `immune_ticks` 0 before the start |
  | Moving needs `CanPlayersAct` (`vThirdPersonInput.cs:86`: `CanPlayersMoveWhileWaiting` before the start), else the body hovers | | the core's input gate (`World::step`) |
  | `FastLandingCheatDetector` (enabled only with the flag) | cheat report | not ported (no client authority to police) |

  At `GameStarted` gravity is back and the player, still in the dive state, dives from where it hovers. Tests
  `god_mode_hovers_and_flies_until_the_game_starts`, `no_god_mode_without_the_flag_or_after_the_start`
  (`crates/sim/tests/task20.rs`). **(inferred)**: a respawn also starts in the dive state (the original makes a new
  player object whose `Start` runs again; not checked, no mode has the flag).

## 3. Dive and glide (`player.rs`)

* **Trigger** (`DEC/DiveStateTrigger.cs`): the scene's `DiveStateTrigger` box (BR_City: 1000 x 50 x 1000 at y 170)
  calls `SetDiveState(true)` once per player (`_onlyTriggersOnce`) when `GameManager.HasGameStarted`; checked in
  `br::after_step` with the feet in the box. `OnDiveStateChanged` clears the fall start
  (`DEC/PlayerController.cs:477-480`), and `HandleFalling` does not take it again before the landing: **no fall
  damage** after a dive.
* **Diving** (`vThirdPersonMotor.AirControl`, `DEC/Invector/CharacterController/vThirdPersonMotor.cs:602-690`, the
  prefab's numbers in `data/original/player.ron` `dive`): the strafe input (`speed` +0.5 above 0.5, sprint always on),
  times the held weapon's speed multiplier and 1.2 (`ControlSpeed`), clamped to 1.5, never backwards, times
  `jumpForward` 4 and 1.2 again: 7.2 m/s forward with the pickaxe. Fall speed `lerp(5, 27, strength)`, the strength
  easing at 4/s towards `InverseLerp(15, 70, camera pitch)` while moving forward, else towards 0. Then the engine's
  gravity step (-9.81 x 0.05) is added after the write, as Unity does after `FixedUpdate`.
* **Gliding** (`PlayerController.HandleFalling`, `DEC/PlayerController.cs:840-852`): below
  `Map._glideStartingHeight` (30 on City/Dragons/Mini/Practice, 50 on Western). The velocity eases at 3/s towards
  (horizontal x 1.5, -5), capped at -5, then gravity: a steady 5.49 m/s fall.
* **Landing** (`CheckGround`, `vThirdPersonMotor.cs:745-750`): grounded ends both (`SetDiveState(false)`).
* `SimEvent::DiveChanged` on each change. The state (`Avatar::dive`) is hashed only while not `None`.
* **Fast dive** (Task 13): `FastDiveToggle` (Rewired action 36; bound only to a touch button in
  `data/original/input_actions.ron`, no key or mouse binding) → `vThirdPersonInput.FlyInput` →
  `ToggleAutoFastDive` flips `isAutoFastDiving` (`PlayerInput::fast_dive` pressed, `Avatar::fast_dive`). While it is
  on the strength's target is 1 whatever the stick and camera (`vThirdPersonMotor.cs:639-652`): 27 m/s down. It is
  cleared when the dive ends (`SetDiveState(false)`, `vThirdPersonMotor.cs:770-777`), and it can be switched on
  before the dive (on the platform), as in the original. The client maps action 36 (`input.rs`) with no default key.
  Test `fast_dive_dives_at_full_speed_until_toggled_off_or_landed` (twice, same hash).

## 4. The storm (`zone.rs`, core; checked here)

BR_City (`docs/map/modes.md` §5, `RE/modes/zone_phases.csv`): R0 150, `shrinkPercentage` 0.7, wait 60 s, then four
30 s shrinks 30 s apart, 150 → 105 → 60 → 15 → ~0, 2/4/6/8 % of max health per 1 s tick (`_tickDamageIncrementPerWave`
2), random secondary points (`n = ceil((300 - 60) / 60)` = 4). BR_Western shrinks 40 s each, BR_Practice_City waits
40 s and shrinks 25 s. The **final showdown** (`HasFinalShowdown`) closes the wall at `_shrinkSpeed` (2 u/s, Mini 5,
Practice 1.65) once two players or teams are left. Test `br_city_zone_shrinks_in_four_phases_with_rising_damage`;
each phase change comes a step later than the last (0.15 s by 90 s, 0.55 s by 210 s), as each state change of the
lifecycle takes a step (a coroutine frame in the original).

## 5. Loot, consumables, ammo, power cubes

* **Pickups and crates**: the core (`items.rs`, `docs/port/modes-plan.md` §4a): 73 / 47 / 21 / 51 / 51 placed weapon
  pickups rolled at the start (44/30/19/5/2 % tiers), 49 / 43 / 35 / 38 / 38 supply crates opening in 0.75 s.
* **Consumables** (`healingitemmed`, `armoritemmed`: `SelfUseWeaponModel`, `HasChannelTime`; `world.rs`
  `World::consumable`): the trigger starts a 2.5 s channel (`WeaponsController.cs:1081-1086`,
  `PlayerChannellingController.StartChannelling`) only when it would do something (`SelfUseWeaponModel.CanWeaponFire`:
  health / armor below max) and after the `EquipDelay`; the player moves at `ChannelMoveSpeedMultiplier` 0.65
  meanwhile. Switching weapons, entering build mode or dying stops it (`OnEquippedWeaponChanged`,
  `OnPlayerStateChanged`, `OnPlayerDied`). At its end: one used (after the ammo delay), and
  `CombatHelper.CalculateHealResult` (`CombatHelper.cs:183-188`): `HealthToPlayers` / `ArmorToPlayers` 50 % of the max
  → +50 health / +50 armor, clamped (`PlayerHealth.HealPlayer`). An empty one leaves the hotbar
  (`WeaponsController.cs:1295-1298`). Events `ChannelStarted`, `ChannelEnded`, `Healed`. Up to 3 per slot
  (`MaxAmmoCapacity`, the core's stacking).
* **Ammo**: finite, 20 % at the start (core). `DelayUntilAmmoIsConsumed` (`WeaponModel.cs:353`, `:408`): before
  `GameStarted` and for the first 5 s (Showdown_FTUE 10 s) shots and reloads use nothing (`br::consumes_ammo`). In the
  original this holds in every mode; the port applies it only where `World::br` exists, so earlier modes keep their
  hashes (deliberate scope).
* **Power cubes** (Showdown family, `DoPowerCoresDrop`): crates drop one (core). Taking one raises every multi-level
  weapon a level (core); `combat::at_level` makes the level count in damage: that level's stats (`GetStatsForLevel`)
  and +2.5 % per level above the cap (`WeaponModel.AddLevels`, `WeaponModel.cs:185-197`). The BR loot weapons have
  one level each, so only loadout weapons gain (loadouts are off, §1). On death with
  `DoAmmoAndMaterialsDropOnDeath` a player drops `min(cubes taken, MaxPowerCoreDropsOnDeath 5)` cubes
  (`WeaponsController.OnPlayerDied`, `WeaponsController.cs:2026-2031`, `PickupableDataTracker.GetAmountPickedUp`):
  `br::State::cubes`, thrown `dir * 4 + up * 3` on the ring after the weapons, ammo and materials.
* **Death drops** per mode (table §1): the core's `items::on_death` (`DoWeaponsDropOnDeath`,
  `DoAmmoAndMaterialsDropOnDeath`).
* **ZeroBuilds** (`BuildsDisabled`): the core refuses the build keys; the HUD hides the building bar.
* **Teams** (Duos/Trios/Squads/BotsTeams): the core's `assign_teams` (`TeamUtils`), last team standing, no hits on
  teammates.

## 6. End, placement, result

`LastManStandingWinCondition` / `LastTeamStandingWinCondition` (core): with no clock the storm or the last kill ends
it. The client's `matchui.rs` (Part D / Arena) shows `SoloEndGameResults` ("You are #n", by death time) or the bots
practice board for `BotsPracticeMatch(FTUE)`.

**At my death** (Task 13; `ModeInfo.DoesGameEndOnLocalPlayerDeath`, `DEC/ModeInfo.cs:531-541`: no respawn and
`LastPlayersStanding`, every mode here): `CameraManager.OnPlayerDied` runs the kill cam (`_killCamDuration` 2 s in
every BR scene), then `SpectateManager.OnKillCamFinished` (`DEC/SpectateManager.cs:440-453`):

* `HasSpectate` off (`Showdown_Offline`, `BotsPracticeMatch`, `BotsPracticeMatchFTUE`), or `ExitSpectateIfTeamDead`
  with my team gone (the Duos/Trios/Squads modes): `ResultScreenManager.ExitSpectate` →
  `GameManager.ShowEndGameScreen(skipTransitionAnimation: true)`: the result screen at once ("You are #n" by death
  time, "Your team is #n" in teams), with Play Again and Exit.
* Otherwise `BeginSpectating` (`DEC/SpectateManager.cs:172-196`): the `SpectateScreen` (`ui.ron` screen `spectate`,
  NormalMap #5023 without its kill feed): "Spectating", the target's name and health / armor, players left (solo) or
  teams left (teams), "You placed: #n" (`ShowPlayerPlacement`: solo only), and Exit (`_continueButton`). The target:
  the killer, in teams a living teammate; when the target dies, its killer (teams: the next teammate). The camera is
  the target's own view (`SpectateCameraMode.FollowAim`, the scene's `_defaultCameraMode` 0). Exit (or Escape, as
  Android's back key) → the result screen; the match's end stops spectating and shows the end flow as before.
  Pure parts tested in `matchui.rs` (`spectating_follows_the_killer_or_the_team`).
* (inferred / not ported) the kill cam's turn towards the killer (the camera stays where it was for the 2 s), the
  target arrows (`_changeSpectateTargetButtons`, off), the bars' fill (numbers only), the teammate-alive popup of
  `OnExitSpectatePressed`, the spectate kill feed. Applied to this family only (`w.br`): other modes with the same
  flags keep their end-of-match screen (deliberate scope).

## 7. Drawing (client)

* `br_view.rs`: the platform's props (`BR_Waiting_Platform/*`) dissolve, hide when the sim's platform is gone and
  come back for a new match; the props vanish at 1 s (**1:1**, Task 18: `_dissolveDuration` 1, `DEC/WaitingPlatform.cs:24`,
  kept by all 8 scene copies). **The dissolve** (Task 20, `storm.rs` + `storm.wesl`, switch `storm`):
  `DissolveEffect.SwitchToDissolveMaterial` gives every renderer `BR_Waiting_Platform_Dissolve.mat` with the
  surface's own `_BaseMap` and `_Color`, and `_DissolvePhase` runs 0 → 1 over the second (`CalcPhase`; unit test).
  `Shader Graphs/DissolvePlatform`, from the build's compiled DX11 code: the noise `death_texture` (copied to
  `render20/` by `render_assets.py`) laid over the view (view-space x, y × 0.5) cuts away where it is below the
  phase; the rest is `base × _Color × 0.6 + _EdgeColor (0.0037, 0.668, 0.783) × sqrt(phase) × 0.667`, lit as URP Lit
  with it as base and emission (as the zone wall). Not drawn: the dissolve's particles. `--without storm`: the props
  just vanish at 1 s, as before.
  Task 13: once hidden they stay hidden for that match (`Match::round`): a prediction correction that restores a
  state from before the dissolve for a frame no longer shows them again (unit test in `br_view.rs`; the session side
  is checked by `crates/protocol/tests/br_platform.rs`, a lossy, late loopback where the predicted platform never
  comes back once gone).
* `items_view.rs`: supply crates are the original's `gold_lootbox_lite` mesh with `golden_lootboxes_lite_color_map`,
  sized and placed by their renderer's `BoxCollider` (`SupplyCrate (n)/Renders/golden_lootboxes_animation`, 0.825 m).
  Ammo, materials and power cubes stay plain shapes **(inferred)**: their prefabs' art
  (`EXP/GameObject/*Pickupable.prefab`) is not in the asset set.
* `hud.rs`: the 6-slot hotbar (core) gets the BR weapons' icons (`BR_ICONS`, from each weapon's
  `EXP/Scripts/Equipment/Weapons/Data/Graphics/<Weapon> N graphics.asset`: `HotbarIcon`, `KillFeedIcon`,
  `KillFeedIconAngle`). The alive counter (`PlayersAliveCounter`) and materials were already there.

## 7a. Downed and revive (Task 13, `br.rs`)

The team modes with `HasDownedState` (`Showdown_Duos/Trios/Squads`, `ShowdownZeroBuilds_Duos`,
`GrandBattleRoyale_Duos`, `MiniBattleRoyale_Duos`, `MiniBattleRoyaleBotsTeams`). `PH` = `DEC/PlayerHealth.cs`,
`PR` = `DEC/PlayerRevive.cs`; numbers from the prefab (`data/original/player.ron` `health`).

* **Down instead of dying** (`PH:536-541`, `ShouldDownPlayer` `:596-603`, `CanBeRevived` `:605-612`): at 0 health,
  if a teammate of the same kind is up (a bot looks at the bots of its team, a player at the players): health back to
  `MaxDownedHealth` = `_maxHealth` 100, the armor kept, `_downedImmunityDuration` 1 s immune, `SimEvent::Downed`.
  A player whose only teammates are bots dies at once, as in the original.
* **Downed** (`PlayerController.CanAct`, `TryFireWeapon`, `Jump`, `Crouch`, `Pickupable.CanPickUp`,
  `WeaponsController.OnPlayerDowned`, `PlayerBuildingManager.OnPlayerDowned`): only crawling and looking; no fire,
  build, jump, crouch, interact or touch pickups; weapons put away (reload, potion channel and building cancelled).
  `SetCrawling` (`vThirdPersonController.cs:119-131`): the legs collider and the crouch camera height (the sim's
  crouched capsule, also its hit volumes, inferred), `crawlSpeed` 1.3 m/s with no weapon multiplier
  (`vThirdPersonAnimator.cs:133-135`). Hits take health only (`PH:500-503`); enemies can finish (teammates cannot
  hit, `CanHitAllies`).
* **Bleed** (`HealthBleed`, `PH:353-360`): 5 every 1 s (`DamageCause::Bleed`, pierces armor), the first as the
  immunity ends: 20 s to bleed out. The downer gets the kill (`SetActualKiller`, `DownerId`).
* **Revive** (`PR:50-69`, `:92-112`, `:121-190`): a teammate (any kind) standing still (grounded, no move input)
  and not shooting (the trigger held, inferred) whose legs touch the downed player's `ReviveCollider` (r 1.32 at y 0.5,
  body-scaled; the reviver's legs capsule stands in for its trigger, inferred) channels `_timeToRevive` 5 s
  (`SimEvent::Reviving`); meanwhile the downed player cannot move or turn and does not bleed; a broken channel restarts
  the bleed's 1 s wait. At the end: up with `_maxHealth * (_reviveHealthPercent / 100)` = 100 (integer division as the
  original), no immunity, standing, the held weapon's `EquipDelay` (`SimEvent::Revived`). Several revivers: the lowest
  id (inferred: the original takes the last to enter the range). The lock until the stand-up animation ends
  (`PR:183`) is not ported (inferred).
* **Team wipe** (`CheckIfTeamWiped`, `PH:663-686`): when a teammate dies and nobody is left up, a downed player dies
  (players only: `IsMine()` leaves bots out, so a downed bot bleeds out). Last team standing as before.
* **Bots** (`brbots.rs`): the bot code has no revive or finishing logic (`DEC/Justplay/Bots/`: only
  `BotRunningAttack` waits while downed, `:79-83`); a downed bot stands still (inferred for its other states); the
  revive is `PlayerRevive`'s own, so a bot standing by a downed teammate revives it; downed enemies stay targets.
* **Client**: `hud.rs` shows the `DownedBar` in place of health and armor (`HudManager.ToggleDownedHud`) and the
  `Revive` channel (`ChannelActionUIController`, "4.2s"; its ring's fill not drawn, inferred) to the reviver and the
  revived; `animator.rs` drives `IsCrawling` (the `Crawling` states) and unequips. Not ported: the teammate HUD
  (`TeammateHud`), the kill feed's knocked / revived lines, the revive animation layer (`IsReviving`).
* Tests: `crates/sim/tests/br_downed.rs` (down, crawl 1.3 m/s, bleed-out at 20 s by `Bleed`, revive in 5 s and a
  broken one, team wipe, no down without the flag; the revive run twice with the same hash), `br_modes.rs` (every team
  mode's match finishes downed foes).

## 8. What is 1:1, inferred, missing

| Mode | 1:1 | Inferred | Missing |
|---|---|---|---|
| `Showdown` | platform, countdown, dive/glide, zone, loot, potions, ammo delay 5 s, power cubes, drops, solo end | platform dissolve look; pickup shapes | loadouts (off by decision §1.16), ultimate charge (no abilities), downed state n/a, bots' brain (Bots family) |
| `Showdown_Custom` | as Showdown | as Showdown | as Showdown; custom-game options |
| `Showdown_Duos` | as Showdown, teams of 2, downed + revive (§7a), result at death | as Showdown; §7a | teammate HUD |
| `Showdown_Trios` | as Showdown, teams, downed + revive | as Showdown; §7a | team size from the core (15 / 6 = 2, see §9) |
| `Showdown_Squads` | as Showdown, teams of 4, downed + revive | as Showdown; §7a | teammate HUD |
| `ShowdownZeroBuilds` | as Showdown, no builds | as Showdown | as Showdown |
| `ShowdownZeroBuilds_Duos` | as Showdown_Duos, no builds | as Showdown; §7a | teammate HUD |
| `Showdown_Offline` | as Showdown, offline, 15 bots, immunity 2 s | as Showdown | immunity bubble look; bots' brain |
| `Showdown_FTUE` | as Showdown, ammo delay 10 s, no drop key | as Showdown | FTUE prompts; bots' brain |
| `GrandBattleRoyale` | platform, countdown, dive/glide, zone, ground loot, crates, potions, drops, solo end | as Showdown | bots' brain |
| `GrandBattleRoyale_Custom` | as Grand BR, no bots | as Showdown | custom-game options |
| `GrandBattleRoyale_Duos` | as Grand BR, teams of 2, downed + revive | as Showdown; §7a | teammate HUD |
| `GrandBattleRoyaleZeroBuilds` | as Grand BR, no builds | as Showdown | bots' brain |
| `MiniBattleRoyale` | instant start, frozen while waiting, Mini_BR_City, showdown speed 5 | as Showdown | - |
| `MiniBattleRoyale_Custom` | as Mini BR with a countdown | as Showdown | custom-game options |
| `MiniBattleRoyale_Duos` | as Mini BR, teams of 2, downed + revive | as Showdown; §7a | teammate HUD |
| `BattleRoyaleFirstMatch` | as Grand BR on BR_City | as Showdown | bots' brain |
| `BotsPracticeMatch` | offline, BR_Western 1 / BR_City 9, 15 bots, immunity 2 s | as Showdown | bots' brain |
| `BotsPracticeMatchFTUE` | offline on BR_Practice_City (zone 40/25 s, showdown 1.65) | as Showdown | FTUE prompts; bots' brain |
| `MiniBattleRoyaleBots` | BR_Practice_City, up to 10 | as Showdown | bots' brain |
| `MiniBattleRoyaleBotsTeams` | as above, teams of 2, downed + revive | as Showdown; §7a | teammate HUD |

Every mode, Task 13: fast dive (§3), the result screen or spectating at my death (§6), standing on BR_City's grass
(§9.8). Not ported in any mode: the dive camera (`CameraManager._diveStateCamSettings`: FOV 80, distance 3, pitch
-40), the platform's soccer ball, the kill cam's turn to the killer, `DelayUntilAutoshootIsAvailable` (mobile
auto-fire only), the BR start HUD's 5..0 count (`GameStartingHUD`).

## 9. Found in the core (reported to the master, not changed here)

1. Done in Task 13 (§6).
2. Done in Task 13 (§3).
3. `scene.rs`: props carry no path; `br_view.rs` finds the platform's by their transform. A `Name` with
   `Prop::path` would make that exact.
4. `game.rs`: the `Countdown` minimum wait (`MinWaitTimeForPlayers`, §2) lives in `br.rs`, which rewrites the
   first `Starting` ticks; `Match::start` could take it instead (Clash and the BR modes are the only `Countdown` ones
   that move while waiting).
5. `assign_teams`: a team is full at `MaxPlayers / NumberOfTeams` in integers: `Showdown_Trios` (15 / 6) makes teams
   of 2. Worth checking against `TeamUtils.IsTeamFull`.
6. Asset set: the BR weapons' hotbar sprites `9mmPistol_Hotbar_Icon_1`, `ArmorItem_Hotbar_Icon_1`,
   `Autopistol_Hotbar_Icon`, `AutoSniper_Hotbar_Icon_1`, `BurstAR_HotbarIcon_1`, `SM_Wep_Rifle_Assault_01 icon`,
   `HealthItem_Hotbar_Icon_1`, `MicroSMG_Hotbar_Icon_1`, `Deagle_Hotbar_Icon_1`, `Shorty_Hotbar_Icon_0`,
   `TacticalSMG_Hotbar_Icon_1` and the kill-feed `pistol-icon_0`, `smg-icon_0` are not in `ignored/assets/ui/sprites`
   (some are in `EXP/Texture2D`, the rest in atlases); those slots show no icon until the asset script copies them.
7. `menu.rs` `PLAYABLE` (Part D): none of the 21 modes is in it yet, so the lobby's Play button refuses them and
   `--server` / `--connect` runs cannot reach a BR room from the client. The server side works: `rusty1v1-server
   --mode GrandBattleRoyale --bots 2` opens the room, fills it with 14 BR bots and starts the match at tick 200 (the
   10 s countdown). Offline (`--mode <name>`, a local room) every mode runs.
8. Fixed in Task 13: `BR_City` ground. The island's ground boxes
   (`CityMap/Environment/GroundMesh/BR_Island_edited_rework/Box_collider (n)`, layer Ground) sit under a parent turned
   -90 deg about X with an uneven scale (0.0236, 0.0709, 0.0039), and are turned again themselves. datagen multiplied
   the local scales axis by axis, which is wrong under a turned parent, so the boxes landed metres off and players stood
   on `CityMap/OceanFloor` (y -0.98). `Scene::world` (`tools/datagen/src/scene.rs`) now composes the parents' full
   matrices for the position and takes Unity's `Transform.lossyScale` (the diagonal of `inverse(worldRotation) *
   worldRotationAndScale`) for the collider's size, as Unity does for primitive colliders. Every map with such a
   hierarchy changed (see the Task 13 report). A body resting on a turned box kept a float residue of its push-out
   (~1e-6 m/s up) that blocked grounding: `player.rs` now ignores an upward speed under 1e-4 m/s. Test
   `a_player_stands_on_br_city_grass` (feet at 0.049 on the box top at -0.003).
9. Drawing seen in the screenshots (core): the bots' name labels float off their heads on the BR maps, and the
   platform's floor (`Colliders/Collider (9)`) has no render prop of its own: players stand around the bounce pad on an
   invisible floor (as in the scene: the floor's art is the pad and the landing-pad meshes).

## 10. Playing them

```sh
# any of the 21 in a local room (offline ones as in the original; online ones with the room's bots)
target/release/rusty1v1 --mode BotsPracticeMatch
# online: a server for one mode (its room fills with bots once the humans are in); the client's lobby can
# join it once Part D lists the BR modes (§9.7)
target/release/rusty1v1-server --bind 127.0.0.1:9811 --mode GrandBattleRoyale --bots 2
```

On the platform: walk around until the count ends; when it dissolves, look down and hold forward to dive fast, look
level to slow down; below the glide height you glide. Loot weapons with Interact (E), walk into crates to open them,
fire a potion to drink it (2.5 s, keep the weapon in hand). Tests: `cargo test -p rusty1v1-sim --test br` (rules),
`--test br_modes` (one deterministic match per mode, twice, and one per map).

## 11. Screenshots (`ignored/screenshots/task12/br/`, Xvfb + lavapipe, opened and checked)

| File | Shows |
|---|---|
| `01_platform.png` | BotsPracticeMatch: the player and bots on the waiting platform; HUD: 6 slots (pickaxe), alive 16, kills 0, materials 0, armor 0, the emote tip of the waiting phase |
| `06_platform_overview.png` | BattleRoyaleFirstMatch from a fixed camera: 16 players around the bounce pad during the 10 s countdown |
| `07_platform_gone.png` | the same camera at tick 225: the pad is gone (`br_view.rs`) and everyone falls |
| `02_dissolve.png` | the player's view right after the dissolve (tick 226) |
| `03_dive.png` | diving (pitch -60, forward) over BR_City |
| `04_glide.png` | gliding near the ground below 30 m |
| `05_landed.png` | after landing, walking on (here into the sea at the island's edge) |
| `08_loot_and_crates.png` | BR_City from a fixed camera: two supply crates in the original's `gold_lootbox_lite` art and a rolled weapon pickup |
| `12_elimination.png` | Showdown_Offline: a pickaxe hit (20) on a bot on the platform, kills 1, alive 15 |
| `13_last_bots.png` | kills 14, alive 2 |
| `14_result.png` | `SoloEndGameResults`: "Showdown / You are #1" with Play Again / Exit |
| `15_zone_wall.png` | the storm wall faded in (58-63 s after the start) seen from inside at BR_City's edge |

Not shot: the hotbar with BR weapons and potions (covered by `tests/br.rs`), a storm hit from outside, the online
client (§9.7).


### Task 13 screenshots (`ignored/screenshots/task13/br/`, Xvfb + lavapipe, opened and checked)

| File | Shows |
|---|---|
| `01_downed_enemy.png` | MiniBattleRoyaleBotsTeams (scenario option `min_players: Some(1)`): a bot knocked down by the pickaxe, in the `Crawling` (KO) pose, its teammate still up |
| `02_downed_crawl_bleeding.png` | the same bot 4 s later, still down and bleeding |
| `04_standing_on_grass.png` | BattleRoyaleFirstMatch: the player dropped on BR_City's island at (-10.86, -29.05) stands on the ground, feet at its surface |
| `05_kill_cam.png` | Showdown_Offline: just after a deadly fall, the 2 s kill cam |
| `06_result_on_death.png` | Showdown_Offline (`HasSpectate` off): "You are #16" at once after the kill cam, the match still running |
| `07_spectating.png` | GrandBattleRoyale: the `SpectateScreen` after the kill cam, following the next living player (no killer for a fall) |

Not shot: a revive. In a local room the only human's teammates are bots, so the player is never downed
(`CanBeRevived` looks at players only), and the idle bots of BR_Practice_City do not stand within revive range of
a downed teammate. `br_downed.rs` covers it. The fast dive is not shot either; its test covers it.
