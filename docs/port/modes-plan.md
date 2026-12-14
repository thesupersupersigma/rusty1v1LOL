# Game modes: the plan (Task 11, v0.11.0; wave 2: Task 12)

All 85 `ModeInfo` entries (`docs/map/modes.md` §2, `ignored/re/modes/modes_decoded.csv`) grouped into
**families** by what they need, the shared core they stand on, and which families this task does (wave 1)
and which wait for Task 12 (wave 2). Guesses are marked **(inferred)**. Final status: §5.

## 1. Families and what each needs

| Family | Modes | Maps (scene pool) | Needs |
|---|---|---|---|
| **Arena** | `1v1` (done), `1v1_Competitive`, `1v1_Custom`, `2v2`, `3v3`, `4v4`, `Teams_2v2`, `FFA_Normal`, `FreeForAll`, `Deathmatch_Custom`, `Arena`, `Party` | NormalMap, Custom1v1Map | teams + team spawns, last-team-standing, score-based solo/team wins, respawn with delay, N-player lobby, FFA/team result screens; Custom1v1Map's colliders (2 mesh colliders) |
| **Box** | `BoxFight_1v1`, `BoxFight_1v1_Competitive`, `BoxFight_Big`, `BoxFight_Big_Custom`, `BoxFight_Custom`, `BoxFight_Teams_2v2`, `MiniBoxFight_Custom`, `1v1_Clash_Box`..`4v4_Clash_Box` | BoxFight, BoxFight_Teams, BoxFight_Big | the box maps (boxes only), `IsBoxMode` clamp (exists), the zone (Clash shrinks it after 90 s; BoxFight's runs with scene values, `modes.md` §5 **(inferred)**), Clash rounds (`ClashModeManager`, first to 2) |
| **Zone** | `BattleRoyale`, `BattleRoyale_Custom`, `BattleRoyale_Teams_2v2`, `Teams_2v2_Competitive`, `BattleRoyale_ZoneWars`, `Zone_Custom` | NormalMapZone, Cubes | the zone (`ZoneCircle`: one shrink, 10 %/s), zone respawn inside the circle (Teams_2v2_Competitive: Elimination, 20 s), the Cubes map (boxes, 70 render meshes) |
| Zone (CityMap) | `City_ZoneWars_Custom`, `Teams_City_ZoneWars` | CityMap | wave 2: 66 mesh colliders, 222 render meshes |
| Clash | `1v1_Clash`, `1v1_Clash_Custom`, `2v2`/`3v3`/`4v4_Clash`, `Clash_Custom` | Zombies, Clash_City, Clash_Western | wave 2: the Clash rounds come with Box; the maps are big (Clash_Western: 1063 mesh colliders) |
| Farm | `Farm`, `Farm_2v2`, `Farm_Custom` | Farm | wave 2: 283 render meshes, 128 capsule colliders |
| LOL Ball | `LOLBall`, `LOLBall_Custom` | LOLBall_Arena | wave 2: server-side ball physics, goals, round reset (`modes.md` §7.1) |
| DogTags | `TeamDogTags`, `TeamDogTags_Custom` | LOLBall_City, LOLBall_Western | wave 2: pickups (tags) |
| Zombies | `Zombies`, `Zombies_Co-op`, `Zombies_Custom` | Zombies | wave 2: zombie AI and waves (`modes.md` §7.3) |
| Battle Royale | Showdown ×7, Grand BR ×4, Mini BR ×3, BR bots/practice/FTUE ×7 | BR_City, BR_Western, BR_Dragons_Island, Mini_BR_City, BR_Practice_City | wave 2: loot, crates, inventory, dive/glide, waiting platform, 4-phase zone, **bots** (`Justplay.Bots`) |
| Offline tools | `Practice` (done), `AimTrainer`, `WeaponTest` | NormalMap, AimTrainer, WeaponTestOffline | wave 2: moving dummies, weapon pickups, every weapon family |
| Tutorials | `ShortTutorial`, `LongTutorial` | ShortTutorial, LongTutorial | wave 2: tutorial scripts, tutorial bots |
| Not planned | `PipeRun`×3, `Gulag`×3, `Vikings`×2, `Snow_Zone`, `FFA_Winter`, `Test` | missing scenes | their scenes are not in the build (`modes.md` §2) |
| Not planned | `Pumpkin_Ball` | PumpkinBallFarm | its managers turn themselves off for its `GameModeType` (dead in the build, `modes.md` §7.4) |

**Bots** are a family of their own in the original (`Justplay.Bots`), but only the BR maps fill with them
(`IsBRBotsMode`, 17 modes, all on BR maps); no wave-1 mode has bots. So the bot framework moves to wave 2 with
Battle Royale. Bots for testing (and for an offline run of a wave-1 mode) are the scripted clients of
`rusty1v1_protocol::bot`, which already send `PlayerInput`s like a human.

## 2. Shared core (Part B, master)

Only what several wave-1 families need:

1. **Maps** (all families): any scene → `data/original/maps/<Scene>.ron` (`MapLayout` generalised: optional
   ground, box and mesh colliders with their layers, spawn sets, bounds, the zone's scene values, the render
   list: built-in cubes, mesh files and material colours/textures). NormalMap stays `maps/practice.ron`
   (it keeps the Practice dummies). The world picks the map from the mode's scene pool (seeded weighted pick,
   `ModesProperties.PickRandomSceneFromPool`). Players collide with the colliders whose layer collides with
   `OurPlayer` in the layer matrix. A map whose collision data is over ~5 MB would load from `ignored/`
   (none in wave 1, §3).
2. **Teams and spawns** (Arena, Box, Zone): team assignment, `SpawnPointsType` (single / FFA / teams),
   `PlayersManager.GetPlayerSpawnPoint`.
3. **Rules engine** (all): `GameManager`'s state machine generalised from the `1v1` flow: start delay per
   `GameStartTransitionType`, `GameLength`/time-out, `WinConditionManager`'s handlers (last player standing,
   last team standing, score-based solo/team, undefined), `GameScoreManager` (kill +1, suicide 0), respawn
   (`RespawnOnDeath`, `max(RespawnDelay, 2 s)`, `RespawnType`), per-mode starting health/armor/materials.
4. **Zone** (Box, Zone, later Clash/Farm/BR): `ZoneCircle` lifecycle, damage tick, zone respawn points.
5. **Lobby** (all): N-player and team rooms: queue per mode, start at `MaxPlayers`, or at `MinPlayers` after
   `MaxWaitTimeUntilAutostart`; protocol 5.

Not in the core this time (no wave-1 family uses them): pickups and inventory, the bot framework (wave 2,
with Battle Royale).

### Core API (built in Part B; what the families build on)

* **Data** (`crates/data/src/map.rs`, `lib.rs`): `DataPack::map(scene)` → `MapLayout` (`maps/practice.ron` =
  NormalMap, `files::MAPS` = the others): `spawns` (single / ffa / teams), `bounds`, `colliders` (boxes with
  layer, tag, trigger), `meshes` (mesh colliders), `non_buildable`, `zone: Option<ZoneDef>` (`ZoneCircle`
  values), `props` (drawn meshes: `Cube`/`Plane` or a mesh file stem, colour, texture, tiling),
  `spawn_height`, `game_start_delay`. Generated by `tools/datagen/src/map.rs` (`MAPS`); art copied by
  `tools/scripts/map_assets.py` into `ignored/assets/maps/`.
* **World** (`crates/sim/src/world.rs`): `World::new` picks the map from the mode's scene pool
  (`pick_scene`, seeded); `static_solids` = non-trigger boxes and meshes on layers `OurPlayer` collides
  with; `spawn_point(id, respawn)` = `PlayersManager.GetPlayerSpawnPoint`; damage causes `Weapon`, `Fall`,
  `Storm`; no hits on teammates unless the weapon `can_hit_allies`.
* **Match** (`crates/sim/src/game.rs`, every online mode): phases `Waiting → Starting → InProgress → Ending →
  Ended`; `expected` players (the lobby's room); `teams` (`assign_teams`, `TeamUtils`), `scores`,
  `team_scores` (`on_death`, `add_score`, `add_team_score`), `out_of_play`, `left`; `check()` implements
  last player/team standing and score-based solo/team wins with ties; `can_act(mode)`; `decided()`.
* **Zone** (`crates/sim/src/zone.rs`, `World::zone`): `ZoneCircle`'s lifecycle from `RoundStarted`, analytic
  trigger, damage ticks (`DamageCause::Storm`, pierces armor), `final_showdown`, `random_spawn`.
* **Lobby** (`crates/protocol/src/lobby.rs`): queue per mode, room at `MaxPlayers` or at `MinPlayers` after
  `MaxWaitTimeUntilAutostart`; `Room::expect_players`; protocol 5. `rusty1v1-server --mode <m> --bots <n>`
  fills a mode's queue with scripted players.
* **Hooks** for the families (each owns its files): `crates/sim/src/arena.rs`, `clash.rs` (+ `World::clash`
  state, in `WorldState`, snapshots and the hash), `zonewars.rs`: `after_step(&mut World, &mut events)`
  runs at the end of every step (server and client prediction alike). Client: `crates/client/src/
  zone_view.rs` (`ZoneViewPlugin`), `clash_view.rs` (`ClashViewPlugin`); the Arena family owns `matchui.rs`
  (result screens, scoreboard).

## 3. Map extraction plan (A2)

| Map | Families | What to extract | Collision size (est.) |
|---|---|---|---|
| NormalMap | Arena | done (`maps/practice.ron`) | 2 boxes |
| NormalMapZone | Zone | ground, spawns, bounds, zone (R 75, one 120 s shrink, 10 %/s) | 1 box |
| Custom1v1Map | Arena | 7 boxes (2 triggers), 2 mesh colliders (layer Ground), 7 render meshes | < 50 KB |
| BoxFight, BoxFight_Teams, BoxFight_Big | Box | 12 boxes each (Ground, Plane, NonBuildable), 6 built-in cubes + the zone wall, zone R 40 | < 10 KB each |
| Cubes | Zone | 249 boxes (172 triggers: building-surface helpers), 70 render meshes, zone R 50 | ~120 KB |
| CityMap (wave 2) | Zone | 534 boxes, 66 mesh colliders, 47 spheres, 222 render meshes | ~1 MB (inferred) |
| Clash_City / Clash_Western (wave 2) | Clash | 155 / 1063 mesh colliders, 350 / 122 render meshes | 1-5 MB (inferred) |
| BR maps (wave 2) | Battle Royale | spawns, crates, pickups, bot graph, waiting platform, dive trigger | 5-20 MB (inferred): candidates for `ignored/` |

Render meshes, materials' textures: copied by `ignored/assets/select_assets.py` into `ignored/assets/maps/`
(never committed); the map RON only names them.

## 4. Order and waves

Core (maps → teams/spawns → rules → zone → lobby) first, then the three wave-1 families in parallel
(subagents, own worktrees): **Arena**, **Box**, **Zone**. Then Part D (menus, lobby counts, result screens,
win counting) and the release. Wave 2 (Task 12): Battle Royale with bots, Clash maps, Farm, LOL Ball,
DogTags, Zombies, AimTrainer/WeaponTest, tutorials, CityMap Zone Wars.

## 4a. Wave 2 (Task 12, v0.12.0)

The 43 remaining modes of §5 in **six families**, each a subagent in its own worktree made from the commit that
finishes the shared core below; the 12 "not planned" modes stay out.

| Family | Modes | Maps | What it adds (on the core) |
|---|---|---|---|
| **Battle Royale** (21) | Showdown, _Custom, _Duos, _Trios, _Squads, ShowdownZeroBuilds, ShowdownZeroBuilds_Duos, Showdown_Offline, Showdown_FTUE; GrandBattleRoyale, _Custom, _Duos, GrandBattleRoyaleZeroBuilds; MiniBattleRoyale, _Custom, _Duos; BattleRoyaleFirstMatch, BotsPracticeMatch, BotsPracticeMatchFTUE, MiniBattleRoyaleBots, MiniBattleRoyaleBotsTeams | BR_City, BR_Western, BR_Dragons_Island, Mini_BR_City, BR_Practice_City | waiting platform (and its dissolve), dive and glide, the 4-phase zone and final showdown, consumables (heal and shield items), loadout/ammo rules, power cubes and weapon levels, the BR HUD (alive count, the 6-slot hotbar's icons), pickup and crate art; `br.rs`, `hud.rs` |
| **Bots** | the bots of every BR mode, the FTUE modes' bots | BR maps' waypoint graphs | `Justplay.Bots` ported 1:1: the 4-state machine (waiting platform → landing → wandering ↔ attacking: running / strafe), perception by `BotViewProperties`, Dijkstra paths and `NodePath`s, obstacle handling with the pickaxe, aim rolls by difficulty, loadouts by bot index, names; `brbots.rs`, the `BotsManager` data |
| **Clash maps + CityMap Zone Wars** (8) | 1v1_Clash, 1v1_Clash_Custom, 2v2/3v3/4v4_Clash, Clash_Custom; City_ZoneWars_Custom, Teams_City_ZoneWars | Zombies (as an arena), Clash_City, Clash_Western; CityMap | the Clash rounds (Task 11) on the three Clash maps, their zones; CityMap's Zone Wars; `clash.rs`, `zonewars.rs`, `clash_view.rs` |
| **LOL Ball + DogTags** (4) | LOLBall, LOLBall_Custom; TeamDogTags, TeamDogTags_Custom | LOLBall_Arena; LOLBall_City, LOLBall_Western | the server-side ball (pick up, carry, throw, goals, round reset), dog tags on death and their scoring; `ball.rs`, `ball_view.rs` |
| **Zombies + Farm** (6) | Zombies, Zombies_Co-op, Zombies_Custom; Farm, Farm_2v2, Farm_Custom | Zombies; Farm | zombie waves and the zombies' `BotController` brain, the Zombies result; Farm's zone match; `zombies.rs`, `zombies_view.rs` |
| **Offline training** (4) | AimTrainer, WeaponTest, ShortTutorial, LongTutorial | AimTrainer, WeaponTestOffline, ShortTutorial, LongTutorial | moving dummies on their paths, WeaponTest's placed weapons and platform, the tutorials' scripted steps, prompts and bots; `training.rs`, `training_view.rs` |

**Maps** (A2): all 17 scenes are extracted into `data/original/maps/` (`tools/datagen/src/map.rs`): boxes, mesh,
sphere and capsule colliders (those of moving things left out), props with their materials, spawns, the zone,
the glide height, loot (weapon pickups, crates and their tables) and the bot graph. Collision data per map:
BR_Western 1.9 MB, BR_City 1.8, BR_Dragons_Island 1.6, Mini_BR_City and BR_Practice_City 1.5, LOLBall_City and
_Western 0.5, CityMap 0.5, Clash_Western 0.4, the others under 0.3: all under the ~5 MB of the commit rule, so
none loads from `ignored/`. Their art (398 meshes, 104 textures, ~100 MB) is copied by
`tools/scripts/map_assets.py` into `ignored/assets/maps/` and loads with its match, behind "Starting...".

**Shared core** (Part B, master; read-only to the families, who report what they need changed):
* `sim/items.rs`: pickups (weapons with their ammo and level, ammo, materials, power cubes, dog tags) tossed and
  resting, taken by touch or the interact key after `_pickupDelay`; the hotbar (`MaxWeaponSlots`, consumable
  stacks, swap and drop); supply crates (open range, `_timeToOpen`, drops on a ring); the scene's weapon roll at the
  match start; death drops; the drop key (`PlayerInput::drop_weapon`). `World::items`.
* `sim/bot.rs`: `World::bots` (avatars that are bots, `BotKind`), `World::add_bot`, the `Brain` trait (one
  `PlayerInput` per step), perception (`line_of_sight`, `enemies`, `in_view`), `Nav` (Dijkstra over the map's
  graph), `steer`, `fill_count` (15 offline, `MaxPlayers` minus the players online) and `bots.ron`
  (Easy/Medium/Hard). Bots get `StartingBotHealth/Armor`. The room (`protocol/room.rs`) makes each bot's brain,
  runs it before every step, and fills BR bot rooms once their humans are in (online and offline alike).
* `World::solid_ray`, capsule solids, `Match::applies` for offline modes with a win condition, the kit
  extended by the map's loot weapons (`Config::starting` = the starting weapons), `SimEvent::PickedUp / Dropped /
  CrateOpened`, `client/items_view.rs` (pickups and crates drawn plainly), the solo result screen (Step 0).
* Hooks: `br.rs`, `ball.rs`, `zombies.rs`, `training.rs` each have a `State` in `World` (`WorldState`, the hash
  and the snapshot's `ext` only when `Some`), `init`, `on_start`, `after_step`, and a `brain` where the family
  has bots (the BR bots' brain is `brbots.rs`, the Bots family's).

**Order**: core → the six families in parallel → Part D (mode select, lobby sizes and bot fill, result screens,
win counting) → release. Families that do not finish go to Task 13.

## 5. Status of all 85 modes (end of Task 13, v0.13.0)

Waves 1-3 are done: **73 modes play** (offline: Practice, AimTrainer, WeaponTest, the two tutorials, Zombies,
Showdown_Offline, Showdown_FTUE, BotsPracticeMatch, BotsPracticeMatchFTUE; the other 63 online), LongTutorial now to
its finish. Task 13 added, across the modes: destructible scene builds and convex mesh colliders (every map that has
them), projectile/explosive weapons and explosive props, downed/revive and fast dive in Battle Royale, the result or
spectating at death, the original's bot names and skins, emotes, stickers and pickaxes (Practice and every online
mode). The 12 "not planned" modes stay out (their scenes are not in the build, or dead code). Per-family
detail (1:1 / inferred / missing, with citations): [modes-arena.md](modes-arena.md), [modes-box.md](modes-box.md),
[modes-zone.md](modes-zone.md), [modes-br.md](modes-br.md), [modes-bots.md](modes-bots.md),
[modes-clashmaps.md](modes-clashmaps.md), [modes-ball.md](modes-ball.md), [modes-zombies.md](modes-zombies.md),
[modes-training.md](modes-training.md). Cards: the mode select lists a mode where the original has a card for it
(`ModesMenuSettings`); the others start with `--mode` (`Teams_2v2`, `FreeForAll`, `Party`, `BotsPracticeMatch`, the
tutorials).

| Mode | Family | Win | Players | Scene pool | Status |
|---|---|---|---|---|---|
| `1v1` | Arena | LastPlayersStanding | 2-2 | NormalMap:1 | done (v0.8.0); wins not counted since v0.11.0 |
| `1v1_Competitive` | Arena | LastPlayersStanding | 2-2 | NormalMap:1 | done v0.11.0 (Arena); solo result screen since v0.12.0 |
| `1v1_Custom` | Arena | ScoreBased | 2-8 | Custom1v1Map:1 | done v0.11.0 (Arena); bounce pad, delete-builds button; team picking since v0.12.0 |
| `2v2` | Arena | LastPlayersStanding | 4-4 | NormalMap:1 | done v0.11.0 (Arena) |
| `3v3` | Arena | LastPlayersStanding | 6-6 | NormalMap:1 | done v0.11.0 (Arena) |
| `4v4` | Arena | LastPlayersStanding | 8-8 | NormalMap:1 | done v0.11.0 (Arena) |
| `Arena` | Arena | ScoreBased | 2-2 | Custom1v1Map:1 | done v0.11.0 (Arena) |
| `Deathmatch_Custom` | Arena | ScoreBased | 2-8 | NormalMap:1 | done v0.11.0 (Arena); team picking since v0.12.0 |
| `FFA_Normal` | Arena | ScoreBased | 2-8 | NormalMap:1 | done v0.11.0 (Arena) |
| `FFA_Winter` | No scene | ScoreBased | 4-8 | FFA_Winter:1 | not planned: its scene is not in the build |
| `FreeForAll` | Arena | ScoreBased | 3-4 | NormalMap:1 | done v0.11.0 (Arena); no card in the original menus: `--mode` only |
| `Party` | Arena | Undefined | 2-15 | NormalMap:1 | done v0.11.0 (Arena); no card (party mode): `--mode` only; host button since v0.12.0 |
| `Teams_2v2` | Arena | LastPlayersStanding | 4-4 | NormalMap:1 | done v0.11.0 (Arena); no card in the original menus: `--mode` only |
| `1v1_Clash` | Clash | ScoreBased | 2-2 | Zombies:1, Clash_City:1, Clash_Western:1 | done v0.12.0 (Clash maps): rounds on Zombies, Clash_City, Clash_Western; scene builds destructible, kept broken across rounds (Task 13); explosive props (Task 13) |
| `1v1_Clash_Custom` | Clash | ScoreBased | 2-2 | Zombies:1, Clash_City:1, Clash_Western:1 | done v0.12.0 (Clash maps): rounds on Zombies, Clash_City, Clash_Western; scene builds destructible, kept broken across rounds (Task 13); explosive props (Task 13); kill scores |
| `2v2_Clash` | Clash | ScoreBased | 4-4 | Zombies:1, Clash_City:1, Clash_Western:1 | done v0.12.0 (Clash maps): rounds on Zombies, Clash_City, Clash_Western; scene builds destructible, kept broken across rounds (Task 13); explosive props (Task 13) |
| `3v3_Clash` | Clash | ScoreBased | 6-6 | Zombies:1, Clash_City:1, Clash_Western:1 | done v0.12.0 (Clash maps): rounds on Zombies, Clash_City, Clash_Western; scene builds destructible, kept broken across rounds (Task 13); explosive props (Task 13) |
| `4v4_Clash` | Clash | ScoreBased | 8-8 | Zombies:1, Clash_City:1, Clash_Western:1 | done v0.12.0 (Clash maps): rounds on Zombies, Clash_City, Clash_Western; scene builds destructible, kept broken across rounds (Task 13); explosive props (Task 13) |
| `Clash_Custom` | Clash | ScoreBased | 2-8 | Zombies:1, Clash_City:1, Clash_Western:1 | done v0.12.0 (Clash maps): rounds on Zombies, Clash_City, Clash_Western; scene builds destructible, kept broken across rounds (Task 13); explosive props (Task 13); kill scores |
| `1v1_Clash_Box` | Box | ScoreBased | 2-2 | BoxFight:1 | done v0.11.0 (Box); VS screen since v0.12.0 |
| `2v2_Clash_Box` | Box | ScoreBased | 4-4 | BoxFight_Teams:1 | done v0.11.0 (Box); VS screen since v0.12.0 |
| `3v3_Clash_Box` | Box | ScoreBased | 6-6 | BoxFight_Big:1 | done v0.11.0 (Box); VS screen since v0.12.0 |
| `4v4_Clash_Box` | Box | ScoreBased | 8-8 | BoxFight_Big:1 | done v0.11.0 (Box); VS screen since v0.12.0 |
| `AimTrainer` | Offline tools | Undefined | 1-1 | AimTrainer:1 | done v0.12.0 (Training): 20 targets, 3 walking their paths |
| `Practice` | Offline tools | Undefined | 1-1 | NormalMap:1 | done (v0.3.0+) |
| `WeaponTest` | Offline tools | Undefined | 1-1 | WeaponTestOffline:1 | done v0.12.0 (Training): targets, the 61 placed weapons, 6 slots, drop; Task 13: moving platform, barrels (chains), non-hitscan weapons and explosions |
| `BattleRoyale` | Zone | LastPlayersStanding | 1-1 | NormalMapZone:1 | done v0.11.0 (Zone) |
| `BattleRoyale_Custom` | Zone | LastPlayersStanding | 2-8 | NormalMapZone:1 | done v0.11.0 (Zone) |
| `BattleRoyale_Teams_2v2` | Zone | LastPlayersStanding | 4-8 | NormalMapZone:1 | done v0.11.0 (Zone) |
| `Teams_2v2_Competitive` | Zone | LastPlayersStanding | 4-4 | NormalMapZone:1 | done v0.11.0 (Zone) |
| `BattleRoyaleFirstMatch` | Battle Royale | LastPlayersStanding | 1-16 | BR_City:1 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `BotsPracticeMatch` | Battle Royale | LastPlayersStanding | 1-1 | BR_Western:1, BR_City:9 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `BotsPracticeMatchFTUE` | Battle Royale | LastPlayersStanding | 1-1 | BR_Practice_City:1 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); its bots stay idle as in the original (BR_Practice_City has no bot graph, inferred); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `MiniBattleRoyaleBots` | Battle Royale | LastPlayersStanding | 2-10 | BR_Practice_City:1 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); idle bots as in the original (no bot graph, inferred); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `MiniBattleRoyaleBotsTeams` | Battle Royale | LastPlayersStanding | 2-16 | BR_Practice_City:1 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); downed/revive (Task 13); idle bots (no bot graph, inferred); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `Showdown_FTUE` | Battle Royale | LastPlayersStanding | 1-16 | BR_City:1 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `Showdown_Offline` | Battle Royale | LastPlayersStanding | 1-1 | BR_Western:33, BR_City:33, BR_Dragons_Island:33 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `BattleRoyale_ZoneWars` | Zone | LastPlayersStanding | 4-8 | Cubes:1 | done v0.11.0 (Zone) |
| `City_ZoneWars_Custom` | Zone (CityMap) | LastPlayersStanding | 2-8 | CityMap:1 | done v0.12.0 (Clash maps): CityMap's zone and spawns; convex hull mesh colliders as the original (Task 13); the winner's board reads Victory! (Task 13, the "Defeat" report was the loser's screen) |
| `Teams_City_ZoneWars` | Zone (CityMap) | LastPlayersStanding | 4-8 | CityMap:1 | done v0.12.0 (Clash maps): CityMap's zone and spawns; convex hull mesh colliders as the original (Task 13) |
| `Zone_Custom` | Zone | LastPlayersStanding | 2-8 | Cubes:1 | done v0.11.0 (Zone) |
| `BoxFight_1v1` | Box | LastPlayersStanding | 2-2 | BoxFight:1 | done v0.11.0 (Box) |
| `BoxFight_1v1_Competitive` | Box | LastPlayersStanding | 2-2 | BoxFight:1 | done v0.11.0 (Box) |
| `BoxFight_Big` | Box | LastPlayersStanding | 4-8 | BoxFight_Big:1 | done v0.11.0 (Box) |
| `BoxFight_Big_Custom` | Box | LastPlayersStanding | 2-8 | BoxFight_Big:1 | done v0.11.0 (Box) |
| `BoxFight_Custom` | Box | LastPlayersStanding | 2-8 | BoxFight_Teams:1 | done v0.11.0 (Box) |
| `BoxFight_Teams_2v2` | Box | LastPlayersStanding | 4-4 | BoxFight_Teams:1 | done v0.11.0 (Box) |
| `MiniBoxFight_Custom` | Box | LastPlayersStanding | 2-8 | BoxFight:1 | done v0.11.0 (Box) |
| `Farm` | Farm | LastPlayersStanding | 2-2 | Farm:1 | done v0.12.0 (Zombies + Farm): the Farm zone, spawns, trees |
| `Farm_2v2` | Farm | LastPlayersStanding | 4-4 | Farm:1 | done v0.12.0 (Zombies + Farm): the Farm zone, spawns, trees |
| `Farm_Custom` | Farm | LastPlayersStanding | 2-8 | Farm:1 | done v0.12.0 (Zombies + Farm): the Farm zone, spawns, trees |
| `GrandBattleRoyale` | Battle Royale | LastPlayersStanding | 1-16 | BR_Western:33, BR_City:33, BR_Dragons_Island:33 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `GrandBattleRoyaleZeroBuilds` | Battle Royale | LastPlayersStanding | 1-16 | BR_City:1 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `GrandBattleRoyale_Custom` | Battle Royale | LastPlayersStanding | 2-16 | BR_Western:33, BR_City:33, BR_Dragons_Island:33 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `GrandBattleRoyale_Duos` | Battle Royale | LastPlayersStanding | 2-16 | BR_Western:33, BR_City:33, BR_Dragons_Island:33 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); downed/revive (Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `Gulag` | No scene | LastPlayersStanding | 2-2 | Gulag:1 | not planned: its scene is not in the build |
| `Gulag_2v2` | No scene | LastPlayersStanding | 4-4 | Gulag:1 | not planned: its scene is not in the build |
| `Gulag_Custom` | No scene | LastPlayersStanding | 2-8 | Gulag:1 | not planned: its scene is not in the build |
| `LOLBall` | LOL Ball | ScoreBased | 6-6 | LOLBall_Arena:1 | done v0.12.0 (Ball): server ball, goals, round reset, bounce pads; the arena's 18 pickup spawners (Task 13) |
| `LOLBall_Custom` | LOL Ball | ScoreBased | 2-8 | LOLBall_Arena:1 | done v0.12.0 (Ball): server ball, goals, round reset, bounce pads; the arena's 18 pickup spawners (Task 13) |
| `TeamDogTags` | DogTags | ScoreBased | 4-8 | LOLBall_Western:1, LOLBall_City:1 | done v0.12.0 (Ball): tags on death and their scoring; destructible scene builds, explosive props (Task 13) |
| `TeamDogTags_Custom` | DogTags | ScoreBased | 2-8 | LOLBall_Western:1, LOLBall_City:1 | done v0.12.0 (Ball): tags on death and their scoring; destructible scene builds, explosive props (Task 13) |
| `LongTutorial` | Tutorials | Undefined | 1-1 | LongTutorial:1 | done (Training, Task 13): all 10 steps playable to the finish (the house's scene builds, switched colliders, healing) |
| `ShortTutorial` | Tutorials | Undefined | 1-1 | ShortTutorial:1 | done v0.12.0 (Training): the 4 steps, bots, crate, finish |
| `MiniBattleRoyale` | Battle Royale | LastPlayersStanding | 4-10 | Mini_BR_City:1 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `MiniBattleRoyale_Custom` | Battle Royale | LastPlayersStanding | 2-8 | Mini_BR_City:1 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `MiniBattleRoyale_Duos` | Battle Royale | LastPlayersStanding | 6-10 | Mini_BR_City:1 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); downed/revive (Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `PipeRun` | No scene | Race | 1-1 | Deathrun:1 | not planned: its scene is not in the build |
| `PipeRun_Custom` | No scene | Race | 2-8 | Deathrun:1 | not planned: its scene is not in the build |
| `PipeRun_Race` | No scene | Race | 2-8 | Deathrun:1 | not planned: its scene is not in the build |
| `Pumpkin_Ball` | Pumpkin Ball | ScoreBased | 4-6 | PumpkinBallFarm:1 | not planned: its managers disable themselves for its GameModeType (dead in the build, modes.md §7.4) |
| `Showdown` | Battle Royale | LastPlayersStanding | 1-16 | BR_Western:33, BR_City:33, BR_Dragons_Island:33 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `ShowdownZeroBuilds` | Battle Royale | LastPlayersStanding | 1-16 | BR_Western:33, BR_City:33, BR_Dragons_Island:33 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `ShowdownZeroBuilds_Duos` | Battle Royale | LastPlayersStanding | 2-16 | BR_Western:33, BR_City:33, BR_Dragons_Island:33 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); downed/revive (Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `Showdown_Custom` | Battle Royale | LastPlayersStanding | 2-16 | BR_Western:33, BR_City:33, BR_Dragons_Island:33 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `Showdown_Duos` | Battle Royale | LastPlayersStanding | 2-16 | BR_Western:33, BR_City:33, BR_Dragons_Island:33 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); downed/revive (Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `Showdown_Squads` | Battle Royale | LastPlayersStanding | 4-16 | BR_Western:33, BR_City:33, BR_Dragons_Island:33 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); downed/revive (Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `Showdown_Trios` | Battle Royale | LastPlayersStanding | 3-15 | BR_Western:33, BR_City:33, BR_Dragons_Island:33 | done v0.12.0 (BR, Bots): platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, BR bots (the original's names and skins since Task 13); downed/revive (Task 13); Task 13: fast dive, result/spectate at death, ground fix, destructible scene builds, explosive props |
| `Snow_Zone` | No scene | LastPlayersStanding | 4-8 | SnowZone:1 | not planned: its scene is not in the build |
| `Test` | No scene | Undefined | 1-1 | Test:1 | not planned: its scene is not in the build |
| `Vikings_Custom` | No scene | ScoreBased | 2-8 | Vikings:1 | not planned: its scene is not in the build |
| `Vikings_Teams_3v3` | No scene | ScoreBased | 2-6 | Vikings:1 | not planned: its scene is not in the build |
| `Zombies` | Zombies | Zombies | 1-1 | Zombies:1 | done v0.12.0 (Zombies): 10 waves, the zombies' brain and pickaxe, the Zombies board; the revive ad missing (no best-wave record exists in the original, `modes-zombies.md` §5) |
| `Zombies_Co-op` | Zombies | Zombies | 2-4 | Zombies:1 | done v0.12.0 (Zombies): 10 waves, the zombies' brain and pickaxe, the Zombies board; the revive ad missing (no best-wave record exists in the original, `modes-zombies.md` §5); zombies out of the kill feed and player list as in the original (Task 13) |
| `Zombies_Custom` | Zombies | Zombies | 2-4 | Zombies:1 | done v0.12.0 (Zombies): 10 waves, the zombies' brain and pickaxe, the Zombies board; the revive ad missing (no best-wave record exists in the original, `modes-zombies.md` §5); zombies out of the kill feed and player list as in the original (Task 13) |
