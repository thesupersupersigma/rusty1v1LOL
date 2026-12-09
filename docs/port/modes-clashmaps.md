# Clash maps and CityMap Zone Wars (Task 12)

Eight modes: the six Clash modes on their own maps (`1v1_Clash`, `1v1_Clash_Custom`, `2v2_Clash`, `3v3_Clash`,
`4v4_Clash`, `Clash_Custom`; scene pool Zombies:1, Clash_City:1, Clash_Western:1) and the two Zone Wars modes on
CityMap (`City_ZoneWars_Custom`, `Teams_City_ZoneWars`). Paths: `DEC/` = `ignored/decompiled/1v1/`, `EXP/` = the
AssetRipper export's `Assets/`, `RE/` = `ignored/re/`. Mode values from `RE/modes/modes_decoded.csv` (the
`ModesProperties` asset). Guesses are marked **(inferred)**.

Code: `crates/sim/src/clash.rs` (the rounds, Task 11, `docs/port/modes-box.md` §4; this family added the kill
scores of the two custom modes), `crates/sim/tests/clash_maps.rs`, `crates/sim/tests/zonewars_city.rs`. The rest
is the shared core (maps, spawns, the box clamp, the zone, the match flow, `docs/port/modes-plan.md` §2) and the
Box family's `clash_view.rs` (scoreboard, countdown, VS screen), which needed no change for these maps.

## 1. The modes

| Mode | Players | Teams | Spawns | Win | Box clamp | Kills score | Custom |
|---|---|---|---|---|---|---|---|
| `1v1_Clash` | 2 | no | Single | first to 2 rounds | yes | no | no |
| `1v1_Clash_Custom` | 2 | no | Single | first to 2 points | **no** | **yes** | yes |
| `2v2_Clash` | 4 | 2 × 2 | Teams | first team to 2 rounds | yes | no | no |
| `3v3_Clash` | 6 | 2 × 3 | Teams | first team to 2 rounds | yes | no | no |
| `4v4_Clash` | 8 | 2 × 4 | Teams | first team to 2 rounds | yes | no | no |
| `Clash_Custom` | 2-8 | 2 × up to 4 (picked in the lobby) | Teams | first team to 2 points | **no** | **yes** | yes |
| `City_ZoneWars_Custom` | 2-8 | 8 × 1 (picked) | FFA | last team standing | no | (no score win) | yes |
| `Teams_City_ZoneWars` | 4-8 | 4 × 2 | Teams | last team standing | no | (no score win) | no |

Clash, all six (as the Clash Box modes, `modes-box.md` §1): `GameStartTransitionType` Clash with
`CustomGameStartDelay` 7 s, `GameLength` 90 s a round (no time-out: `DoesGameEndOnTimeOut` 0), `ZoneTimeToShrink`
20 s, `ScoreToWin` 2 with `HasTargetScore`, `RespawnType` Custom (the round manager respawns), `ImmunityTime` 1 s,
100/100 health and armor, siphon 0, the classic kit with the sniper, `DelayBeforeResultScreenDisplay` 5 s,
`UseSoloMatchResultScreen` 1. Zone Wars, both: `StartInstantly` (scene delay 1 s), `GameLength` 300 s with time-out,
siphon 50, immunity 2 s, no respawn, the scene's zone, `UseSoloMatchResultScreen` 0. Tested:
`clash_modes_play_rounds_on_their_three_maps`, `both_city_modes_are_zone_wars_on_citymap`.

## 2. Clash on Zombies, Clash_City and Clash_Western

### 2.1 Rounds and maps

* **Scene pick**: `ModesProperties.PickRandomSceneFromPool`, a weighted pick from the room's seed (core
  `world::pick_scene`); with the server's `--seed 0` the first room plays Clash_Western, `2` Zombies, `6` Clash_City.
* **Rounds**: `clash.rs` unchanged for the eight modes without kill scores (`ClashModeManager`, `modes-box.md` §4):
  frozen 7 s countdown, a round point to the last side standing, 3 s, builds gone, everyone respawned frozen, the zone
  reset, 7 s, next round. Spawns per round: solo `SpawnPoints[(PlayerId + Round) % n]` over the scene's 2 single
  points, teams `GetPlayerSpawnPoint(isRespawn, Round - 1)` over `Team1`/`Team2` (the scenes have 4 team groups;
  `min(4, NumberOfTeams 2)` = 2 are used). Tested on every map with full rooms:
  `every_clash_map_holds_its_players_at_their_spawns` (all land and stand, none shares a spawn, the sides start
  > 15 m apart), `every_clash_mode_plays_to_a_winner_deterministically`.
* **Zone** (`EXP/Scenes/Maps/1v1_Clash/Clash_City.unity`, `Clash_Western.unity`, `Maps/Zombies.unity`; `docs/map/
  modes.md` §5): one wall per scene, R 40 at (27.6, -27) on Clash_City, R 45 at (27.3, -30.3) on Clash_Western, R 40
  at (2.3, 1.7) on Zombies (Bevy x, z), invisible until 2 s before it closes. `StartRound` sets its close time to
  `GameLength` (`ClashModeManager.cs:179`), so every round it waits 90 s and shrinks to nothing in the mode's 20 s,
  10 % of max health a second through armor. The Zombies scene's own close time is `Infinity` (the Zombies mode never
  closes it); Clash's 90 s replaces it. Tested: `each_clash_maps_zone_waits_the_round_then_closes_in_20_s`,
  `a_clash_round_on_zombies_is_ended_by_its_zone` (two idle players: the farther one dies first, the round goes to the
  other).
* **Box clamp**: `IsBoxMode` 1 in the four non-custom modes, 0 in the two custom ones. `PlayerBoundaries` clamps to
  the `Map` bounds: ±999 on Clash_City and Clash_Western (only the y bounds -1..500 matter: below or above, back to
  the spawn), x -22..27 and Unity z -27..22 on Zombies, the arena inside its fence. The Zombies fences are on layer
  `Plane` (remote players only) and so hold nobody: in the custom modes a player walks through them and off the
  ground (back to the spawn below y -1). Tested: `the_box_clamp_holds_clash_players_inside_the_zombies_fence`.
* **Collision** (core extraction, `data/original/maps/*.ron`; what blocks `OurPlayer` per the layer matrix):
  Zombies 3 solids (the ground and two small boxes; the 4 fences are `Plane`); Clash_City 155 boxes (99 not triggers:
  the shops' walls and floors on layers Wall/Floor, lamps, trees, signs, bins, cars; 56 `BuildingEdit` triggers) and 6 convex mesh
  colliders (dumpsters, barriers); Clash_Western 1,065 boxes (944 Ground: the town's terrain steps and houses) and
  61 capsules (60 cacti, a building): 1,110 solids. Tested: walking 2 s towards the other player covers > 8 m,
  a wall builds, a shot kills, on each map (`players_walk_build_and_fight_on_every_clash_map`).

### 2.2 Kill scores in the custom modes (`clash::score_deaths`)

`1v1_Clash_Custom` and `Clash_Custom` have `ShouldRaiseScoreOnDeath` 1 (the other eight 0). So
`GameScoreManager.UpdateScoreOnPlayerDeath` (`DEC/GameScoreManager.cs:123-175`) runs before `ClashModeManager.
OnPlayerDied`, both on `PlayersManager.PlayerDied` (`PlayersManager.cs:468-491`):

* a kill gives the killer +1 (`_pointsGainedOnKill` 1 in all three scenes) and its team +1 (the shared
  `Match::on_death`);
* `ShouldUpdateScore`'s Clash branch (:162-173): a killer without a controller (dead before the victim) scores
  nothing (the core's point is taken back);
* no killer or the victim's own hand (storm, fall; suicides lose `_pointsLostOnSuicide` 0): the point goes to the
  first entry of `PlayerControllers` (:129-147), the victim already removed: the lowest living id **(inferred**, as
  for the round point).

Then the round point of `EndRound` comes on top. With `ScoreToWin` 2 a custom match is usually over in its first
round: in `1v1_Clash_Custom` the kill (+1) and the round (+1) make 2; in a 2v2 `Clash_Custom` two kills make 2 before
the round ends. That is the original's data, kept. Tested: `the_custom_clash_modes_also_score_kills`,
`a_custom_clash_death_without_a_killer_scores_the_first_player_left`.

### 2.3 Map objects that do not work yet (core, reported)

* **Scene buildings** (Task 13, done, §2.4).
* **Explosive props** (`DEC/Justplay/Gameplay/Props/ExplosiveProp.cs`, `DestructibleProp.cs`,
  `Justplay/Explosions/ExplosionProcessor.cs`): Clash_City's 4 cars (`Car_Red_Explosive`, `Ute_Blue_Explosive`,
  `Ice_Cream_Truck_Explosive`, `Van_Mesh_Blue`: 225 health, primed 2.5 s, radius 10, force 500 + up 400, 100 % of max
  health to players with fall-off 0.25, 600 to builds), Clash_Western's 7 `Explosive_Barrel_01` (50 health, 1 s,
  radius 5, force 400 + 300, 100 %, 300 to builds) and `Ambo_Explosive` (as the cars). Shots hit them, at 0 health they
  prime, explode (`GetExplosionDamage`: `ceil(MaxHealth × 100 %) × (1 - d × 0.25 / R)`, not through walls) and vanish.
  Since Task 13 they are ported (`crates/sim/src/projectile.rs`, `data/original/props.ron`, [../map/combat.md](../map/combat.md)): health, priming, blast, chains, no respawn.
* **Static batching** (drawing): most of Clash_City's and Clash_Western's scenery is static-batched: the renderer
  names a `Combined Mesh (root: scene) …` mesh whose vertices are already in world space and draws only its sub-meshes
  `m_StaticBatchInfo.firstSubMesh .. + subMeshCount`. The map RON keeps the combined mesh with the renderer's
  transform, so the client draws the whole combined mesh scaled at every renderer: Clash_City shows no ground, roads
  or shops (190 of its props), Clash_Western misses 55 of 88. Collision is unaffected (colliders are extracted apart).
  Zombies and CityMap have no static batching and draw right.

The exact core changes are in §6.

### 2.4 Scene buildings (Task 13)

Clash_City has 72 pre-placed `WallBuilding`/`FloorBuilding` pieces (24 floors, 48 walls; 150 health, some
75/225/450; 24 walls `IsProp`), Clash_Western 16 (`RE/building/scene_buildings.csv`, `docs/map/building.md` §3.3):
the pizza shop, the yellow shop, the western UFO shop. The same code covers every extracted scene with them: BR_City
1,015, Mini_BR_City and BR_Practice_City 886, BR_Western 366, BR_Dragons_Island 249, LOLBall_City 158,
LOLBall_Western 82, LongTutorial 140 (Zombies and CityMap have none).

* **Which**: `BuildingNetworkController._sceneBuildings` in list order, those with `IsSceneBuilding` (and active at
  load), registered by `InitializeSceneBuildings` (`DEC/BuildingNetworkController.cs:312-322`) at
  `GetGridSnappedPosition` (rounded to the mm, `:403-410`). Datagen: `MapLayout::scene_builds` (path, type,
  position, rotation, `MaxHealth`, `AmountOfMaterialInBuilding`, `IsProp`, `DropsBuildingMaterialsOnHit`); the
  colliders and props under each one carry `build: Some(i)`.
* **As pieces**: piece `i` of the world (`World::add_scene_pieces`, creator `building::SCENE`: `creatorId` -1,
  `:303`), with its own colliders from the scene (not a prefab shape; they leave the static solids), `Health =
  MaxHealth` (`AwakeInternal`, `DEC/Building.cs:273`; `placeAtStart` false: no initial-health regen; the material's
  health is skipped for scene buildings, `:230`). Shots and the pickaxe damage them through the core's
  `damage_piece` (`Building.TakeHit`, `:946`), so explosions (area `weapons`) do too; the pickaxe's material refund
  uses their own `AmountOfMaterialInBuilding` when > 0 (`:980`) and `DropsBuildingMaterialsOnHit`. At 0 health
  they go with their colliders; the client hides their props (`scene.rs` `ScenePart`). Nobody edits them (no
  `EditLayout`, not the player's); they have no doors.
* **Support**: a broken non-prop one re-checks the support of the others (`DestroyBuildingRemote`: not for
  `IsProp`). One with a collider on `Ground` or `InvisibleWall` holds itself up (`GetCollidingNeighbors` skips only
  the building's own GameObject, `DEC/BuildingManager.cs:254`, and their colliders are on children); the few the
  sim's support test finds unheld at load (BR_City's school door frames, BR_Western's satellite dishes) stand as
  placed **(inferred**: the original checks only around a building that died, with probe points the sim's bounds
  stand in for).
* **Rounds**: `KillAllBuildings(shouldKillSceneBuildings: false)` at each Clash reset (`ClashModeManager.cs:146`,
  `KillAllBuildingsRemote` `:204-215`) leaves them as they are: broken ones stay broken for the rest of the match;
  a new match (a new scene) restores them all. `kill_all_pieces` (LOL Ball's pads, Party's clear, the tutorial's
  `DestroyAllBuildings`) keeps them too.
* Tested: `a_clash_city_scene_wall_is_shot_down_and_stays_down_across_rounds`; screenshot `clash_wall_*` (§5).

## 3. Zone Wars on CityMap (`EXP/Scenes/Maps/ZoneWars/CityMap.unity`, `data/original/maps/CityMap.ron`)

No rule of its own (`DEC/ZoneWars.cs` is an empty `GameModeConnector`, `modes-zone.md` §4): the core's
last-player/team-standing match with the scene's zone. Checked against the scene:

* **Zone**: R 70, no wait, one 110 s shrink to nothing at 10 %/s, visible from the start (`_isZoneVisibleOnStart` 1),
  from the wall's place (Unity 102.4, 2.1, 94.6) to `_primaryTargetPoint` (115, 0, 60): the circle slides 37 m (Unity +x, -z)
  while it closes (0.34 m/s). Tested: `the_citymap_zone_slides_to_its_target_over_110_s` (R 35 half-way at the
  mid-point, 0 at the target after 110 s).
* **Spawns**: 2 single, 10 FFA, 4 team groups of 8 (`Team1`..`Team4` around the four corners of the city).
  `City_ZoneWars_Custom` (FFA, 8 one-player teams by the lobby's pick) and `Teams_City_ZoneWars` (Teams, 4 teams of 2,
  `MaxPlayers / NumberOfTeams`, assigned by `TeamUtils` without ranks). Tested: `citymap_holds_a_full_room_at_its_spawns`.
* **Bounds**: the `Map` component's 0..100 (x, Unity z; its transform is scaled ×2 but the bounds are plain fields):
  the spawns lie up to x 188, outside them; neither mode has `IsBoxMode`, so only y -1..500 is used.
* **Collision**: 534 boxes (516 Ground), 66 convex mesh colliders (two have no mesh and collide with nothing; one more
  extracts empty), 47 foliage spheres (trees): 645 solids. Tested: `citymap_collision_is_what_the_player_meets`,
  `players_walk_and_build_on_citymap`. **Convex hulls** (Task 13): Unity (PhysX) collides with the convex hull of a
  `MeshCollider` with `m_Convex` 1, so the datagen writes each such mesh's hull (`tools/datagen/src/hull.rs`:
  quickhull order, closed and around every vertex, tolerance 1e-6 of the mesh's size, coarser up to 1e-3 when
  rounding opens it) in place of its triangles, with `convex: true`. All 63 CityMap meshes (the recess of
  `Building_House_08 #3`, 6.2 m deep, is solid now), Clash_City's 6, the BR maps' (BR_City 41), LongTutorial's 4 and
  Farm's ground (`SM_Generic_Ground_Flat_01`, its hull's top 0.07-0.19 m above the low spots). PhysX's 255-polygon
  cap is not applied **(inferred**: no hull here comes near it). Tested: `citymap_mesh_colliders_are_their_convex_hulls`.
* **Drawing**: 221 props with their materials, no static batching: draws right (screenshots §5).
* Deterministic matches: `both_city_modes_play_to_a_winner_deterministically`.

## 4. How to play

```sh
# a server (room seed 2: Zombies; 6: Clash_City; 0: Clash_Western), two clients picking the mode in the lobby
target/release/rusty1v1-server --bind 127.0.0.1:9813 --mode 1v1_Clash --seed 2
target/release/rusty1v1 --server 127.0.0.1:9813        # Play with the mode set to 1v1_Clash
# team modes and Zone Wars with scripted players filling the room
target/release/rusty1v1-server --bind 127.0.0.1:9813 --mode Teams_City_ZoneWars --bots 3
```

The eight modes are in `menu::PLAYABLE` (Task 12); the mode cards and categories are Part D's. The unattended run
used for the screenshots: two clients with `--auto "…;mode:1v1_Clash;click:lobby/BottomPanel/PlayButtonParent/
PlayButton;until:match;bot:shooter;…"` (`docs/port/ui.md` §9). Tests: `cargo test -p rusty1v1-sim --test clash_maps
--test zonewars_city`.

## 5. Screenshots

Task 13 (`ignored/screenshots/task13/world/`, Xvfb + lavapipe; a server `--mode 1v1_Clash --seed 6 --bots 1` on
Clash_City and a client `--connect` driven by `clash_wall.script.ron`, kept beside the pictures):
`clash_wall_before.png` (the yellow shop's front, a scene `WallBuilding` with its window, from the second spawn),
`clash_wall_down.png` (after a magazine of the AR: the wall is gone and the shop's inside shows through).

`ignored/screenshots/task12/clashmaps/` (Xvfb + lavapipe, two clients, `bot:shooter` against `bot:builder`):

* `zombies.match_a.png`, `zombies.match_b.png`: 1v1_Clash on Zombies, the arena, its fence and props drawn right;
  `zombies.board_a.png`: the round board after round 1 ("Round 2", round 1's dot won, the kill feed);
  `zombies.result_a.png`: the solo result screen ("1v1 Clash", Victory!).
* `city.match_a.png` (the first countdown's board "Round 1" with the white 3), `city.board_a.png` ("Round 2"),
  `city.match_b.png`: Clash_City **draws wrong** (static batching, §2.3): players stand on an invisible ground; only
  the props that are not batched show (dumpsters, cars, the pizza sign).
* `western.match_a.png` ("GO!"), `western.match_b.png`, `western.board_a.png` ("Round 2"), `western.result_a.png`:
  Clash_Western's road, terrain, cacti, explosive barrels and water tower draw; its 55 batched pieces (the
  houses) show as stray fragments in the sky (§2.3).
* `citymap.match_a.png`, `citymap.match_b.png`: City_ZoneWars_Custom, houses, streets, the truck and the blue zone wall
  (visible from the start) drawn right; `citymap.result_a.png` (Alpha's "Victory!" transition), `citymap.result_b.png`
  (Bravo's Zone Wars board, "Defeat": Bravo lost; see §6.7).
* `zombies2v2.*`: 2v2_Clash on Zombies with two scripted players (`--bots 2`): `match_a` (the other side across the arena,
  the team score 0-0), `board_a` ("Round 2", team score 1-0), `vs_outro_b` (Bravo's side lost;
  Alpha had already quit, so only bot2 stands on the right), `result_b` ("Your team is #2").

## 6. Requested core changes

1. **Static batching** (`tools/datagen/src/map.rs` props, `crates/client/src/scene.rs`): for a `MeshRenderer` whose
   `m_StaticBatchInfo.subMeshCount` > 0, the `MeshFilter`'s mesh is the scene's combined mesh, in world space
   (`m_StaticBatchRoot` 0 on every Clash_City renderer). Emit the prop with its sub-mesh range (`firstSubMesh`,
   `subMeshCount`) and an identity transform, and draw only those glTF meshes of the combined GLB (AssetRipper writes one
   glTF mesh per sub-mesh in order: `Combined Mesh (root_ scene) 2_8.glb` has 179; `SM_Prop_Barrier_Plastic_01`'s
   `firstSubMesh` 38 is the glTF mesh around Bevy (46.9, -23)), each with the renderer's `m_Materials[i]`, under the
   usual GLB turn. 12 extracted maps have combined meshes (both Clash maps, the BR maps, the LOL Ball maps, the
   tutorials).
2. **Scene buildings** (done, Task 13, §2.4) (`BuildingNetworkController.InitializeSceneBuildings`; extraction + `World`): the pre-placed
   `WallBuilding`/`FloorBuilding`/`RampBuilding`/`RoofBuilding` pieces as world pieces with their serialized
   `MaxHealth`, `IsProp`, `AmountOfMaterialInBuilding`, kept by `KillAllBuildings(false)`; their colliders out of the
   static solids. Clash_City 72, Clash_Western 16, BR_City 1,015 (`docs/map/building.md` §3.3).
3. **Explosive props** (`ExplosiveProp` / `DestructibleProp` / `ExplosionProcessor`): props with health hit by shots,
   primed at 0, an explosion after `_explosionDelay` with `GetExplosionDamage` and knockback (`ExplosionsConfig`
   curves), removed with their colliders. In 8 extracted scenes (Clash_City 4, Clash_Western 8, BR_City 15, BR_Western
   19, LOLBall_City 8, LOLBall_Western 7, WeaponTestOffline 12; BR_Mega, BR_City_Christmas not extracted).
4. **Convex mesh colliders** (done, Task 13, §3) (`map.rs` meshes or `world::static_solids`): `m_Convex` 1 (all 66 on CityMap, all 6 on
   Clash_City) collides as the convex hull of the mesh's vertices; use the hull's faces instead of the triangles.
5. **Result transition in Clash** (`crates/client/src/matchui.rs`, Arena family): `WinFxHolder` / `DefeatFxHolder`
   show at the end of a Clash match ("Victory!" with light sweeps over the VS outro, also in the Box family's
   `clash_box.vs_outro_a.png`); `ResultScreenManager.cs:491` skips the transition when `GameModeType` is Clash:
   `paint.show(at("WinFxHolder"), ending && won && !clash)`, same for defeat.
6. **The first countdown is lost on a slow client**: the room's countdown starts when the room is full, so a client that
   loads for ~6 s (lavapipe) misses the VS intro and the "Round 1" board. The original starts it when every player
   has spawned (`GameManager.CheckPlayersReady` → `Clash`: `now + gameStartDelay`). Not seen on real GPUs (inferred).
7. **Zone Wars board title**: reported in Task 12 as "Defeat" on both clients after Alpha won. **Not a bug (Task 13)**:
   `citymap.result_b.png` is Bravo's client (`citymap.b.log`: "queueing ... as Bravo"), and Bravo lost: its
   "Defeat" is right, and Alpha's "Winner!" tag on Bravo's board is right too; `citymap.result_a.png` is Alpha's
   end transition ("Victory!"), taken before its board. Alpha's own board was never captured. The board title is
   `MatchResultInfo.GetResultString` of the viewer's own result (`matchui::title`, shared by the 1v1, team and
   default boards and the solo board up to two players). Checked by
   `matchui::tests::a_zone_wars_winner_reads_victory_and_the_loser_defeat` (City_ZoneWars_Custom played in the sim
   to the result screen, seed 11: Alpha "Victory!", Bravo "Defeat", same state hash twice; the same on `1v1` and
   `1v1_Competitive`) and Xvfb (`target/shots.sh zonewars`: Alpha `bot:shooter`, Bravo `bot:builder`):
   `ignored/screenshots/task13/bots/zonewars_winner_board.png` (Alpha's board: "Victory!", Alpha "Winner!") and
   `zonewars_loser_board.png` (Bravo's: "Defeat"). Other boards: the 1v1, team and default boards share `title`;
   the solo board uses it up to two players and LOL Ball, else a placement; the Zombies board (`zombies_view.rs`)
   reads the same `result_of` (Victory! only on a win): no other mode has the bug.

## 7. Status

| Mode | 1:1 | Inferred | Missing |
|---|---|---|---|
| `1v1_Clash` | rounds, freeze, round point, reset, spawns per round, zone 90 + 20 s on all three maps, Zombies' `Infinity` close time replaced, box clamp, scene pick; scene buildings (health, breaking, kept broken across rounds, §2.4); convex hulls | first living controller = lowest id; actor number = id + 1; scene buildings unheld at load stand | explosive props (area `weapons`); the win transition over the VS outro (§6.5) |
| `1v1_Clash_Custom` | as `1v1_Clash` without the clamp; kill and no-killer scores | as above | as above |
| `2v2_Clash`, `3v3_Clash`, `4v4_Clash` | as `1v1_Clash` with team groups swapping every reset after the first | as above | as above |
| `Clash_Custom` | as the custom 1v1 with teams picked in the lobby (core) | as above | as above |
| `City_ZoneWars_Custom` | zone (R 70, 110 s, sliding), FFA spawns, 8 picked teams, last standing, time-out, siphon 50; convex hulls (§3); the board's title (the "Defeat" report was the loser's screen, §6.7) | PhysX's 255-polygon hull cap not applied | `IsPlayerCustomColor` |
| `Teams_City_ZoneWars` | as above with 4 teams of 2 in their groups | as above | — |

Client: no change in `clash_view.rs` was needed for these maps (the board, countdown and "GO!" show on all three,
screenshots §5); the eight modes were added to `menu::PLAYABLE` so the lobby can start them.
