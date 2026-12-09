# Bots family: the Battle Royale bots (Task 12)

The bots of every `IsBRBotsMode` mode (the Showdown family, Grand BR, `MiniBattleRoyaleBots(Teams)`,
`BotsPracticeMatch(FTUE)`, `BattleRoyaleFirstMatch`, `Showdown_Offline` / `_FTUE`): `JustPlay.Bots` ported. Paths:
`DEC/` = `ignored/decompiled/1v1/`, `EXP/` = the AssetRipper export's `Assets/`, `RE/` = `ignored/re/modes/`,
PREFAB = `EXP/Resources/BattleRoyaleBot.prefab` (dump `RE/prefabs/BattleRoyaleBot.jsonl`). Full notes on the
original: `RE/bots.md`. Guesses are marked **(inferred)**.

Code: `crates/sim/src/brbots.rs` (the brain and the `BotsManager` setup), `crates/sim/tests/brbots.rs`,
`crates/data/src/bots.rs` + `tools/datagen/src/bots.rs` → `data/original/bots.ron`, `Brain::hear` in
`crates/sim/src/bot.rs`. The rest is the shared core (`docs/port/modes-plan.md` §4a): `World::bots`, `add_bot`,
the room's brains and bot fill (`bot::fill_count`: 15 offline, `MaxPlayers` minus the humans online), `Nav`
(Dijkstra), `line_of_sight`.

## 1. Data (`bots.ron`)

* `difficulties`: Easy/Medium/Hard (`EXP/MonoBehaviour/*BotDifficulty.asset`; numbers in `RE/bots.md` §3).
* `managers`: the `BotsManager` of BR_City, BR_Western, BR_Dragons_Island and BR_Practice_City (Mini_BR_City
  has none) from the scene dumps `RE/scene_components/Battle_Royale__*.jsonl` and the scene YAML (transforms):
  `default_difficulty` (`_defaultBotsDifficulty`: 1, 1, **3**, 1), the 15 `_spawnPoint`s (on the waiting
  platform, y 200), per bot index its `BotPaths` (each `NodePath`'s `GetNodes()`: the active descendants, depth
  first), emotes, `BotWeaponsIds`, skins; `_botsLoadoutData` (keys 675/550/437/325/0) and
  `_loadoutLevelMult/Min/Max` (0.5, 1, 50). The bot graph itself is the map's (`MapLayout::bot_graph`).
* The brain reads `bots.ron` compiled in (`brbots::file`, `include_str!`): `bot::brain(kind, seed)` gets no
  data pack. A test checks it equals the data pack's copy; a modded `data/` dir does not reach the brain.

## 1a. Online difficulty (Task 13)

The original's bot code reads only the three `*BotDifficulty.asset` tables (§1). Which one a room uses online is the
room property `BotsDifficulty`: `FirstBattleRoyale` sets Easy; every other connector sets it only with
`ShouldUseBotsWithPhotonMatchmaking`, from `ModeInfoOverrideByPlayerRating` (`MinRating` → `BotDifficulty`, `MinBots`;
`ModeInfo.cs:590-593`, `:717-728`, `GameModeConnector.cs:149-152`, `PartyGameConnector.cs:250-254`). Both fields
come only from remote config (`GameModesV5.modes_info[mode]`, `ModeInfo.cs:650-658`; the fallback
`ModeInfoOverrides` is empty, `:378`), which is not on disk (`RE/backend/remote_config.csv`): there is no per-mode or
per-trophy table to extract. Without remote config the original would set no difficulty and spawn **no** bots
online (`PhotonUtils.GetNumberOfBotsInMatch`, `PhotonUtils.cs:233-248`); the port keeps its bots at Easy
**(inferred)**. The unused `bot::difficulty` (a scene-name guess) is gone; `brbots::difficulty` is the one rule.

## 2. Setup (`BotsManager`, `BattleRoyaleBotController.InitBot`)

| Original | Port |
|---|---|
| `CreateBot(i)` at `_spawnPoint[i]` after `Random.Range(0, 5)` s | `brbots::init_bot`: the bot stands at `_spawnPoint[i]`; **no 0-5 s delay** (the room adds all bots at once) |
| `UsesLoadout`: `[LoadoutMeleeWeapon, WeaponPool[i % n]]` of the first loadout tier the room's average power score reaches, level `clamp(RoundToInt(avgWeaponLevel × 0.5), 1, 50)` | same; the port has no power scores or weapon levels: score 0 **(inferred)** → tier 0 (9mm pistol, SCAR, pump shotgun, micro SMG), level 1 |
| else `BotWeaponsIds` (pickaxe + one gun per index, `RE/bots.md` §2) | same |
| `BotWandering.InitPaths` with no graph (BR_Practice_City: `_nodesGraph` `{fileID: 0}`) throws a `NullReferenceException` before weapons, landing spot and state machine are set | the same outcome: such a bot keeps the mode's weapons and never thinks (`State::Uninitialized`, it stands where it is). **Open** (`RE/bots.md` §6): only a runtime check can tell whether the shipped game really did this in `BotsPracticeMatchFTUE` / `MiniBattleRoyaleBots(Teams)`; the switch is `BrBot::init` |
| difficulty: offline `_defaultBotsDifficulty`, online the room property `BotsDifficulty` (`BotsManager.cs:124-128`) | offline the scene's; online Easy: 1:1 for `BattleRoyaleFirstMatch` (its connector `FirstBattleRoyale`, MainMenu #105916, sets Easy, `FirstBattleRoyale.cs:17-26`), **(inferred)** for the others (§1a) |
| `StartingBotHealth/Armor` | the core's |
| name: `NicknamesGenerator.GeneratedNickname` (`NicknamesGenerator.cs:45-48`, a random one of the asset's 252, repeats possible), drawn on **every client** (`BotsManager.GetBotPlayerInfo`, `:195-198`) | `brbots::nickname`: the room draws it once (seeded) and the roster sends it to all **(deliberate: one name per bot everywhere)** |
| skin: `UpdateSkin` on the master, sent to all (`BattleRoyaleBotController.cs:166-172`): a random one of `_skinIdsOptions` = the scene's `BotSkins[i]` (`:83`) | `brbots::skin`, in the roster (`Room::sync_bots`); a skin `skins.ron` lacks becomes the default, a client without its files falls back as for players; BR_Practice_City: the prefab's skin (`InitBot` throws before `:83`) |
| champion `ChampionPool[i % n]` and its skins (25 % `_championSkinChance` → all its skins, else its default; `BotsManager.cs:135-147`) | not reachable: only when `ChampionProductDataFactory.TryGetProduct` finds the champion, whose products come from remote config (`FirebaseChampionsData.Products`, `ChampionProductDataFactory.cs:12-24`), not on disk; without them the original keeps the scene's `BotSkins`, as the port does. Champion abilities not ported |
| free ammo: out of ammo → `AddAmmo(2 × MagazineSize)` before firing | `brbots::after_step`: a BR bot whose held gun is out of ammo gets `2 × MagazineSize` (capped at `MaxAmmoCapacity − magazine`) |
| the bots' weapons are in `WeaponStatsDatabase` | `brbots::extend_kit` adds them to `Config::kit` after the loot weapons |

## 3. The state machine (`BotStateMachine`, master only in the original; the room's brain here)

Coroutines and `Update`s become deadlines on the world clock (`tick × 0.05 s` for `PhotonNetwork.Time`);
`Random` draws come from the brain's seeded generator with the same ranges (`Awake`'s strafe offset first).

**WaitingPlatform** (`BotWaitingPlatform.cs`): once a human is in (`OurPlayerSpawned`; **(inferred)** the
master's own player), walk (`speed 1`, no sprint, turning to it) to a random other player until within 5 m
(`_emoteStartingDistance`, PREFAB), stop, wait 3-5 s, double the distance, pick another; `GameStarted` stops
it. → **Landing** at `DiveStateChanged(true)`: after the start, falling inside the `DiveStateTrigger` box
(`DiveStateTrigger.cs`; a map without one: falling **(inferred)**). Emotes (Task 13, `skins.md` §8): 0.1-1.5 s after
stopping at the target a random one of the bot's `BotEmotes`, stopped at the next target, at `GameStarted` and on
leaving the state (`BotWaitingPlatform.cs:132-163`).

**Landing** (`BotLanding.cs`, check every 0.1 s, PREFAB): steer at full speed to the first node of its first
`BotPath` until within 1 m (XZ), then stop. → **Wandering** at `DiveStateChanged(false)`: grounded
(`vThirdPersonMotor.cs:749`), or at rest where the sim's ground check fails (a ledge) **(inferred)**. The
obstacle handler starts at the dive (`BattleRoyaleBotController.DiveStateChange`).

**Wandering** (`BotWandering.cs`): `InitPaths` turns `BotPaths[0]` into a loop over the graph
(`BotUtils.GetGraphNodesFromRandomNodes`: each point's nearest node by flat distance, distinct; a second pass
when only one; consecutive nodes joined by `Graph.GetShortestPath`, last node dropped). It walks the loop
sprinting at 0.8, a node counts within 1 m (XZ), and pauses 1 s on each (`_timeSinceLastNode`, not reset on
entering: the first second is a pause too). Every 2 s (`_timeBetweenStateChangeChecks`) a viable target →
**Attacking**. Shoot back: `PlayersManager.PlayerDamaged` while wandering, at most every 0.3 s, a damager within
`MaxViewDistance` with `ChanceToShootBackAtOpponent` (0.5) becomes the target and the bot attacks 0.6 s later.
**1:1 quirk**: the original never checks who was hit, so any player hurting anyone near the bot counts.

Zone (`TrySetNextNodesPath` on `ZoneCircle.StartedShrinking`, any state): a new loop from 4 random points around
a random centre in the next circle (`GenerateNodePathWithIntermediateRoute`: centre offset `[0, 0.5) R`, point
spread `[0, 0.5) × (1 − ratio) R`), followed by the Dijkstra route from the bot's nearest node to its first node;
`_currNode` 0. **1:1 quirk**: the route is appended *after* the loop and `CalculateTargetNode` drops the first
`count` nodes once `_currNode ≥ count − 1`, so the bot walks straight to the loop and the drop eats loop nodes.
Next radius = `_radius × collider radius` **(inferred: `NextRadius` in metres)**.

**Attacking** (`BotAttacking.cs`): on entering, no target yet → the nearest viable one. Every 0.5 s (at once on
entering): target gone, dead or farther than `TargetLossDistance` → **Wandering** (the target cleared, the pickaxe
back in hand). The target dies → the nearest viable player, or **Wandering** (`CheckBotTargetChanged`).

* **RunningAttack** (`BotRunningAttack.cs`, every 0.33 s): radius = `ShootingStartDistance` if the target has a
  hitscan gun with ammo (`HasShootingWeaponAvailable`), else 2 m. Armed target within `MinShootingDistance`
  (1 m if the bot has no gun) + the bot's own `Random.Range(-5, 5)` (flat) → stop, **StrafeAttack**. Outside the
  radius: pickaxe, sprint at `RushingTargetSpeed`. Inside: walk at `ShootingPlayerSpeed`, take the gun out if the
  target is armed, else fire.
* **StrafeAttack** (`BotStrafeAttack.cs`, every 0.05 s after a 0.2-1.0 s start delay; PREFAB values): flat
  distance > `ExitStrafeDistance` (20) → RunningAttack. Five nodes on an arc around the target: radius
  `[0.9, 1.1] × MinShootingDistance` (0.6 m holding the pickaxe), each ×`[0.95, 1.05]`, angle step
  `[20, 33]/6` deg from the 2nd step, random side; a node is passed within 0.4 m, after 1.3 s, or when within 2 m
  of the target; after the 5th it stops and waits `max(Random.Range(-2, 2), 0)` (re-rolled every cycle); speed
  `[MinStrafeSpeed, MaxStrafeSpeed]` per node. It faces the target, takes its gun out, fires every cycle.

`BotMovement` (FixedUpdate): turn `Lerp(rotation, look, 5 × dt)` (`_rotationSpeed` 5, PREFAB), input = the local
XZ direction to the move target × speed. `Sprint(false)` runs (tier 1 of `vThirdPersonAnimator`, 4.5 m/s) instead
of sprinting (6 m/s): the port's player always sprints, so a run is the input × 4.5 / 6 (same speed).

**Targets** (`BotUtils.TryGetClosestViablePlayer`): the nearest living player (bots included) closer than
`TargetDetectionDistance` (feet to feet), not a teammate, in view: within `MaxViewDistance` 90 m, horizontal angle
to the body's forward ≤ 105°, vertical ≤ 70° (centres: feet + 0.7513 m, `MainCollider.height / 2`), and no solid
between the centres (`World::solid_ray`: map colliders and builds, for `_layersThatHidePlayers`).

**Aim** (`BotUtils.GetAimPoint`, per shot): a hit with `ShootingHitChance` (hitscan weapon) or `MeleeHitChance`
(anything else), ×3 against a bot; a hit aims within ±0.1 m of the target's centre (hip when crouching: 0.56 m
**(inferred)**), a miss 0.8-1.2 m off on each axis with random signs, across the line of sight. No target (the
obstacle handler swinging): 100 m ahead. The brain looks at the aim point the tick it fires (`World::look_to`):
the shot leaves along the camera ray like a player's.

**Obstacles** (`BotObstacleHandler.cs`, every 0.15 s from the dive): a build piece within 1.45 m of the melee
origin → fire (the held weapon); with a move target, moved < 0.4 m over 0.5 s (4 cycles) → jump. Bots never
build.

## 4. Differences

* The brain turns its body to the aim point when it fires (the original fires at the aim point whatever the body
  faces): the body snaps, then turns on.
* Guns that need a fresh press fire every other tick at most when held each cycle (`isFirstClick: true` in the
  original fires whenever the cooldown allows).
* No 0-5 s spawn delay; no champions or abilities (`ActiveAbilities[0]`); names: one per bot for
  every client (the original drew one per client); BR_Practice_City's bots get a name and a roster row although
  the original's `InitializeBot` throws before `RegisterSingleBot` (`BotsManager.cs:116-122`), so they had none
  there **(Open, as their idle brain)**; names over the heads are the port's roster name tags (`net.rs`), not the
  original's `PlayerIndicator` (proximity, colours);
  `MAX_PLAYERS_TARGETING_THE_SAME_PLAYER` (2) not checked: another brain's target is not in the world.
* `IsTargettable` (champion invisibility) and `IsDowned` do not exist in the port: always targettable, never downed.
* The original's Dijkstra (`DEC/Graph.cs`) orders ties by list order; `Nav::path` by index: equal-length paths may
  differ.
* Movement, dive and collisions are the sim's: bots can get stuck where Unity's character would slide or step
  (e.g. BR_City's plaza pool); they jump as the original does.

## 5. (inferred) list

Online difficulty Easy (except `BattleRoyaleFirstMatch`: 1:1); room power score 0 / weapon level 1; landing on a ledge at rest; a map without a dive
trigger dives when falling; next zone radius in metres; hip height 0.56 m; "a human of the room is in" for
`OurPlayerSpawned`; BR_Practice_City's bots never think (§2, Open).

## 6. Requested core changes (the master's; `world.rs`, `room.rs` are read-only to this family)

1. `World::new` (end): `crate::brbots::extend_kit(&mut w, data);` — the bots' weapons in the kit, same on every
   peer.
2. `World::reset_avatar` (end): `crate::brbots::init_bot(self, id);` — spawn point and weapons every time a BR bot
   is reset (it joins; the match start resets everyone). It does not call `reset_avatar`.
3. `World::step`, after `crate::br::after_step(self, &mut events);`: `crate::brbots::after_step(self);` — free
   ammo.
4. `Room::step`, right after `let events = self.world.step(&inputs);`:
   `for (&id, b) in &mut self.brains { b.hear(&self.world, id, &events); }` — shoot back.
5. Done in Task 13: names (`bots.ron` `nicknames`, from `NicknamesGenerator.asset`'s serialized `_nicknames`) and
   skins in `Room::fill_bots` / `sync_bots`.
6. Teams (`CreateBotTeamsDict`): whole teams of bots on letters no human uses — the core's `assign_teams`
   decides; check it fills `ResetPlayersPerTeam` bots per team.

Without 1-4 the brain still runs: bots keep the mode's weapons (the pickaxe) and spawn where the core puts them.

## 7. Tests (`crates/sim/tests/brbots.rs`)

The harness plays the room (`think` before, `hear` after each step), calls the hooks of §6, and stands in for
the Battle Royale family (the platform's colliders go at `GameStarted`, no fall damage while diving): data,
setup and loadouts, free ammo, WaitingPlatform → Landing → Wandering, the node loop with its pauses, targeting
(distance, view angles, dead, behind a solid), aim rolls by difficulty (20 000 rolls each), Running → Strafe →
Running → Wandering with the weapon switches and shots, shoot back, and 15 bots + a human for 150 s on BR_City
and BR_Western: every bot lands, attacks, shoots and kills, the same seed gives the same state hash twice.

## 8. Status

Done: §1-§3 for every BR bot mode (BR_City, BR_Western, BR_Dragons_Island; BR_Practice_City as the original's
code says), emotes (Task 13). Missing: champions/abilities, the 2-bots-per-target cap, the spawn delay. Since Task 13: names and skins as the original, online difficulty documented (§1a). Depends on: §6 (core), the Battle Royale family's

## 9. Screenshots (Xvfb, `ignored/screenshots/task12/bots/`)

`rusty1v1 --mode BotsPracticeMatch --seed 1` (BR_Western), taken with §6 items 1-4 applied locally and a stand-in
for the Battle Royale family's dissolve (platform colliders off at `GameStarted`, no fall damage), neither
committed: `1_platform` (the 15 bots walking to players on the waiting platform), `2_platform_dissolved` (all
dove), `3_spread_t600` / `4_spread_t1200` (top-down: bots spread over the map, a tracer, 12 then 3 left),
`5_player_t300` .. `7_player_t600` (bots with their guns shooting at the idle player).

## 10. Task 13 (names, skins, difficulty)

Code: `brbots::nickname`, `brbots::skin`, `brbots::difficulty`, `Room::fill_bots` / `sync_bots`, datagen
`bots::nicknames`. Tests: `sim/tests/brbots.rs` `names_and_skins_from_the_original` (252 names, the YAML-quoted
`'Atomic '` keeps its space, a seed gives the same names, every bot's picks are exactly its listed skins,
BR_Practice_City none), `protocol/tests/loopback.rs` (15 bots of BotsPracticeMatch: names from the list, skins from
BR_Western's lists, the client's roster equal to the room's). Screenshots (Xvfb, `ignored/screenshots/task13/bots/`,
`target/shots.sh showdown` against `rusty1v1-server --mode Showdown`): `bots_platform.png` (bots named "Warrior",
"Broomspun" over their heads on the platform), `bots_t50.png` ("Steel Forge", "Rage", "Frenzy", "Warrior" after the
dive, a bot in another Quick skin next to the player, tracers of bots fighting), `bots_t90.png` .. `bots_t170.png`
(the player down, bots named over the island).
