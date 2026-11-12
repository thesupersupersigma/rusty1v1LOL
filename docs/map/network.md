# Network map (Photon PUN 2 end to end)

Author: thesupersupersigma. Scope: everything the game does with Photon (Realtime + Chat), the Unity Matchmaker client, and the Photon-shaped state it keeps in rooms and players. Evidence is read from `ignored/` (short paths: `DEC/` = `ignored/decompiled/1v1/`, `EXP/` = `ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets/`, `NET/` = `ignored/re/network/`). Anything guessed is marked **(inferred)**. Bulk data lives in `NET/` (listed at the end). No Photon/JustPlay endpoint was contacted; no secret is written here (App IDs are only in `NET/secrets_not_committed.md`).

## 0. The one-paragraph version

The game is **client-authoritative on top of a Photon cloud room that is just a relay**. Photon (Name Server -> Master Server -> Game Server) provides: lobby + SQL room search, room membership, room/player key-value properties, a server clock, an event relay with a per-room event cache (instantiations, buffered RPCs) and master-client election. Everything else is game code: movement is owned and sent by each player's client (24 Hz), shots are replayed on every client by an RPC, the **shooter's client computes damage and broadcasts `TakeHit`**, each client keeps its own copy of every player's health, the **victim's client** decides down/death and announces it, buildings are RPC-created pieces with no PhotonView, and the **master client** (the room's lowest-actor-number survivor, or whoever Photon elects) acts as the "server" for bots, loot, zone, timeouts, match start/end properties and building collapse. There is no server-side validation of any of it; anti-cheat is peer-side detection that is reported to the backend after the match. A Rust replacement therefore has to replace the **Photon room services** first (items 1-6 of the last section), and may then choose to make the sim authoritative.

## 1. Key classes and how they connect

```mermaid
flowchart TD
  subgraph Persistent["InitialScene (DontDestroyOnLoad)"]
    NM[NetworkManager<br/>reachability + connect events]
    PC[PhotonConnector<br/>connect / auth / reconnect]
    RM[RegionManager<br/>name-server region list]
    CH[PhotonChatManager<br/>Photon Chat: friends/party invites]
    KA[PhotonKeepAlive<br/>web only SendAcksOnly 0.25s]
    EH[PhotonEventsHandler<br/>current/latest room id]
  end
  subgraph Menu["MainMenu scene"]
    CON[Connector<br/>Play flow, scene start, play-again]
    GM1[GameModes object: PhotonView 46]
    GMC[GameModeConnector subclasses<br/>OneVsOne, Teams, FreeForAll, BattleRoyale, RaceMode, Offline...]
    PRC[PartyRoomConnector / PartyGameConnector / GameStarter]
    MM[Matchmaker + MatchmakerGameStarter<br/>Unity Matchmaker v2 HTTP]
    MCP[PhotonMasterClientPrioritiser<br/>LAST_PING_n room props]
  end
  SMH[SceneMoveHandler<br/>curScn / trgScn + MoveScene]
  subgraph Map["Map scene (e.g. NormalMap)"]
    GM[GameManager: scene PhotonView id 1<br/>= GameManager + PlayersManager + BuildingNetworkController<br/>+ ProjectileManager + ExplosionSpawner + WinConditionManager ...]
    PL[PolyPlayer prefab view<br/>PlayerController, PlayerIK, PlayerHealth,<br/>WeaponsController, PlayerAbilities ...]
    BOT[BotsManager, BattleRoyaleBot, Zombies]
    PK[Pickupable / SupplyCrate room objects]
  end
  PC --> RM
  PC --> NM
  CON --> GMC --> |JoinLobby / JoinRandomRoom / CreateRoom| PUN[(PhotonNetwork)]
  GMC --> PRC
  GMC --> MM
  CON --> SMH --> |LoadLevel| Map
  GM --> |RPC / room props| PUN
  PL --> |OnPhotonSerializeView 24Hz + RPC| PUN
  PUN --> Photon[(Photon Cloud: Name -> Master -> Game server)]
  CH --> PhotonChat[(Photon Chat server)]
```

| Class (file) | Role |
|---|---|
| `NetworkManager` (`DEC/NetworkManager.cs`) | Singleton; tracks `IsConnected` (= reachable && connected to Photon && !OfflineMode && !blocked), raises `OnNetworkStateChange`; `DisconnectFromNetwork` blocks the network (used by "go offline"). |
| `PhotonConnector` (`DEC/PhotonConnector.cs`) | `Connect()` -> `RegionManager.RefreshRegions` -> `InitConnection` (AppId, GameVersion, custom auth, `ConnectToRegion`/`ConnectUsingSettings`), 10 s connect timeout, reconnect logic, applies Firebase `PhotonVersion` override. Details in `NET/photon_config.md`. |
| `RegionManager` (`DEC/RegionManager.cs`) | Name-server region list, selected region in `PlayerPrefs["region"]`, validation, `ChangeRegion` = planned reconnect. |
| `Connector` (`DEC/Assets/Scripts/Network/Connector.cs`) | Menu-side orchestrator: `JoinMode(GameModeConnector)`, `StartGame` (closes room, loads scene), play again, party entry, `UpdatePhotonInfo` (fills all local-player custom properties from the backend user). Sets `PhotonNetwork.PrefabPool = new PUNPrefabPool()`. |
| `GameModeConnector` and subclasses (`DEC/Assets/Scripts/GameModeConnector.cs`; `OneVsOne`, `OneVsOneCompetitive`, `Teams`, `FreeForAll`, `BattleRoyale`, `FirstBattleRoyale`, `RaceMode`, `OfflineGameModeConnector`) | One per mode button under `GameModes`: lobby join, SQL `JoinRandomRoom`, `CreateRoom`, rating-range widening, autostart timer, bots config. `Teams` adds team assignment. |
| `PartyRoomConnector`, `PartyGameConnector`, `GameStarter` (`DEC/`) | Party = a Photon room (5-digit code). Leader starts via RPC, all members leave the party room and enter a game room together using `expectedUsers`. |
| `Matchmaker`, `MatchmakerApi`, `MatchmakerGameStarter` (`DEC/Justplay/Matchmaking/`) | Optional Unity Matchmaker v2 path (HTTP ticket -> `matchId`), then plain `JoinRoom(matchId)`. |
| `PhotonMasterClientPrioritiser` (`DEC/Assets/Scripts/Network/`) | Client-side "who has the freshest connection" heartbeat in room properties; moves master away from a stale master. |
| `SceneMoveHandler` (`DEC/SceneMoveHandler.cs`) | `PhotonNetwork.LoadLevel` wrapper + `MoveScene` hop + `curScn`/`trgScn` room properties. |
| `GameManager`, `PlayersManager`, `WinConditionManager` (+ handlers) (`DEC/Assets/Scripts/GameManager.cs`, `DEC/PlayersManager.cs`) | In-match state machine (`MatchState`), spawning, death ordering, result properties. |
| `PlayerController`, `PlayerHealth`, `WeaponsController`, `PlayerAbilities`, `PlayerRevive` | Player prefab network behaviour (movement stream, RPCs). |
| `BuildingNetworkController`, `Building` | RPC-driven building pieces (no PhotonViews). |
| `ProjectileManager`, `ExplosionSpawner`, `ZoneCircle`, `PickupableManager`, `SupplyCrate`, `BotsManager`, `ZombiesModeManager`, `BallManager`/`LOLBall*`/`PumpkinBallGameManager` | Mode-specific replicated systems (master driven). |
| `PUNPrefabPool`, `PUNPrefabPoolManager` | `IPunPrefabPool`: serves `PhotonNetwork.Instantiate` from pooled prefabs registered in the scene, else `Resources.Load(prefabId)`. |
| `PhotonCustomTypeRegister` (`DEC/Assets/Scripts/Network/`) | Registers custom wire types 88 (`ExplosionData`), 83 (`PUNPlayerLoadoutSlot`), 76 (`HomingProjectileLockOnEvent`) via `MSLIMA.Serializer`; chat registers 77 (`PhotonChatMessage`) and 82 (`PartyStatus`). Vector2/3/Quaternion are 87/86/81 and `Player` is 80 (PhotonRealtime / PUN). |
| `PhotonChatManager` (`DEC/PhotonChatManager.cs`) | Second Photon connection (Chat) for friend online status and private messages (party/friend invites). |
| `CustomSyncRate`, `LazyNetworkPhysicsBody`, `LazyNetworkRigidBody` | Low-rate sync for pickups/props, gated by the master. |

## 2. Connection, configuration, region, auth (summary; full table in `NET/photon_config.md`)

- `EXP/Assets/Resources/PhotonServerSettings.asset`: Name Server (`UseNameServer: 1`), **no fixed region** (selected at runtime), no private server, UDP with protocol fallback, `AuthMode 0`, `AppVersion 0.306` (overridden by Firebase `PhotonVersion`), **RpcList of 79 names**, App IDs present in `NET/secrets_not_committed.md`. The effective Photon AppVersion string is `"<AppVersion>_2.42"`; clients with another string never see each other.
- Region: `PlayerPrefs["region"]`, else `ConnectUsingSettings()` ping-picks the best region and stores it. Connect timeout 10 s (`PhotonConnector._connectionTimeout`, `RegionManager._connectionTimeout`, InitialScene).
- Auth: when Firebase remote config `enable_photon_auth` is true the client sends Photon **custom authentication** (`auth-token` = Firebase ID token, `provider` = login provider name). Otherwise anonymous (Photon-generated `UserId`). Rooms are created with `PublishUserId = true`; the client also publishes its backend id as the player property `fireBaseUserId` (self-declared). `CheatUtils.GetMatchCheaterReports` trusts `UserId` only when `enable_photon_auth` is on (`DEC/Justplay/CheatDetection/CheatUtils.cs:23`).
- `AutomaticallySyncScene = false` is set at connect, **but** the forked PUN follows `curScn` changes on non-master clients regardless of that flag (section 4).
- Send/serialize rate: `PhotonNetwork.SendRate = SerializationRate = 24` set in `PlayerController.Awake` (`DEC/PlayerController.cs:363`). Because `PhotonNetwork` stores `1000 / rate` integer milliseconds, the interval is 41 ms. `Time.fixedDeltaTime = 0.05` (20 Hz physics, `EXP/../ProjectSettings/TimeManager.asset`). MAX_VIEW_IDS = 1000.
- Chat: separate `ChatClient`, user id = backend user id, FixedRegion `us` (InitialScene), statuses/messages use custom types 82/77; message kinds `PhotonChatMessageType = PartyInvite, PartyInviteDecline, FriendInvite, FriendInviteAccept, FriendInviteReject, FriendRemoved, FriendAddedWithLink` (`DEC/PhotonChatMessageType.cs`). Only used in menus (friends/party).

## 3. Lobby, rooms and matchmaking (what happens when Play is pressed)

1. `GameModesHandler.OnPlayPressed` -> selected mode's `GameModeConnector.OnPlayPressed` -> `Connector.JoinMode` (desktop non-mobile solo players first see a video ad: `GameModeConnector.StartJoinMode`).
2. If `Matchmaker.IsEnabled` (mode `MatchmakingType = UnityMatchmaker` and Firebase `unity_matchmaker_enabled`, optional region limit): HTTP ticket flow (section 3.2). Otherwise Photon matchmaking:
   `PhotonNetwork.JoinLobby(TypedLobby "1v1Lobby" or "1v1Lobby_Mobile", SqlLobby)` -> `OnJoinedLobby` -> `JoinRandomRoom(expectedProps {C0 = ModeName}, expectedMaxPlayers 0, MatchmakingMode.FillRoom, null, sqlFilter, expectedUsers)` -> `OnJoinRandomFailed` -> `CreateRoom(null name, options)` -> `OnCreateRoomFailed` (name clash/race) -> `JoinRoom()` again. (`GameModeConnector.cs:60-71, 184-206, 313-329, 414`)
3. SQL filters: plain `C0 = '<mode>'`; ranked `<rating> >= C1 AND <rating> <= C2 AND C0 = '<mode>'` (`ConnectionProperties.GetRankedSqlFilter`). Ranked search is used when `ModeInfo.IsCompetitive`, or when mode `MatchmakingType == PhotonRanked` **and** `PhotonNetwork.CountOfPlayers >= LowPopulation` (default 100, remote overridable). With fewer players online everyone just fills the first open room for the mode.
4. Room options: `PhotonUtils.BasicRoomOptions`: `MaxPlayers = ModeInfo.MaxPlayers`, `IsOpen = true` (false for FTUE matches), `PublishUserId`, props `C0`, `SPI`, lobby props `["C0"]` (+ `C1`,`C2`,`powerScore` when ranked); optional `BotsDifficulty`, `ShouldPerformMatchmakingInGame`. For ranked rooms `MaxPlayers = ModeInfo.GetMaxRealPlayers(rating)` (MaxPlayers minus bots-by-rating).
5. **Rating range widening** (ranked, master only): every `RangeIncreaseTime` seconds the master rewrites `C1 = C1 - inc*cycle`, `C2 = C2 + inc*cycle`, `inc = round(RangeIncreaseFactor / CountOfPlayers)`, multiplied by `HardIncreaseFactor` after `MaxWaitTimeBeforeHardIncrease` s of waiting (`GameModeConnector.IncreaseRoomRatingRange`). Initial range from `ModeInfo.GetRoomInitialRangeToUseByPlayerRating` (remote overrides).
6. **Autostart timer**: when `PlayerCount >= MinPlayers` the master writes `gameAutostartTime = ServerTimestamp + MaxWaitTimeUntilAutostart*1000` (`PhotonUtils.ValidateAutostartTimer`); below MinPlayers it writes `-1`. `ShouldGameStart()` (master only; `PartyInfo.IsPartyMode` -> false): `PlayerCount == MaxPlayers` or (`PlayerCount >= MinPlayers` and the timer elapsed). Team modes also require players divisible by team count and teams assigned (`Teams.ShouldGameStart`).
7. `Connector.Update` -> `StartGame`: master sets `IsOpen = false`, `IsVisible = false`, `ConfigureGameToStart` (bots modes: writes `TotalPlayers = PlayerCount` and waits for it to appear), fades, then `SceneMoveHandler.LoadLevel(ModeInfo.GetRandomMap(refresh))`: the master picks the random scene from the mode's `_scenePool` locally and the choice propagates in `trgScn`/`curScn`.

Numbers for the first match mode, read from `EXP/Resources/ModesProperties.asset` (entry `1v1`, also `NET/../modes.csv`): `MinPlayers 2`, `MaxPlayers 2`, `MatchmakingType 1 (PhotonRanked)`, `IsCompetitive 0`, `MaxWaitTimeUntilAutostart 20`, `MaxWaitTimeBeforeHardIncrease 8`, `HardIncreaseFactor 6`, `InitialRange 10`, `RangeIncreaseTime 1`, `RangeIncreaseFactorDefault 6000`, `LowPopulationDefault 100`, `GameStartTransitionType 0 (StartInstantly)`, `CustomGameStartDelay -1`, `GameLength 100`, `CanTimeOut 1`, `WinConditionType 0 (LastPlayersStanding)`, `RespawnOnDeath 0`, `HasDownedState 0`, `ImmunityTime 2`, `StartingHealth 100`, `StartingArmor 100`, scene pool `NormalMap` only. `1v1_Competitive` is `MatchmakingType 2 (UnityMatchmaker)`, `IsCompetitive 1`, `GameLength 180`, `RangeIncreaseTime 2`. Mode counts: 52 modes PhotonRanked, 22 Photon, 11 UnityMatchmaker (matchmaking types are further overridden at runtime by Firebase `ModeInfoOverrides`: `MatchmakingType`, `ShouldPerformMatchmakingInGame`, `OverridenLowPopulation`, `ShouldUseBotsWithPhotonMatchmaking`, `FixedMatchmakingGroupRangesByRating`, bot difficulty by rating... `DEC/ModeInfoOverrides.cs`). The remote values are not in the repo (backend map).

### 3.1 Bots and "in-game matchmaking"
`ShouldUseBotsWithPhotonMatchmaking` modes (BR): room property `BotsDifficulty`, master writes `TotalPlayers`, number of bots = `ModeInfo.MaxPlayers - TotalPlayers` (`PhotonUtils.GetNumberOfBotsInMatch`; fixed 15 for offline modes). `ShouldPerformMatchmakingInGame` modes put everyone into the map scene while matchmaking continues (`InGameGameStarter`, `MatchState.Matchmaking`, room props `ShouldPerformMatchmakingInGame` / `matchmakingFinished`).

### 3.2 Unity Matchmaker path
`MatchmakerApi` (`DEC/Justplay/Matchmaking/MatchmakerApi.cs`): anonymous session auth against `player-auth.services.api.unity.com`, `POST /v2/tickets` with `{queueName = mode name with '_' -> '-', attributes{Lobby 'Mobile'|'Web', Trophies, MMR, GameVersion, Region, InputMethod}, players[{id = Photon UserId, customData{Elo, Openskill, Trophies, MMR, Lobby, Region, GameVersion, InputMethod}}]}`, polls `GET /v2/tickets/status?id=` every 1 s (`Status` `InProgress|Found|Timeout|Failed`, `Found` carries `ip`, `port`, `matchId`), `DELETE` to cancel. On `Found` the client does `PhotonNetwork.JoinRoom(matchId)` (up to 5 retries, 1 s apart). The party leader raises custom events 4 (`matchId`) / 3 (`partyId`, cancel) to followers. The Photon room named `matchId` is created by a server-side Photon client flagged `IsMatchmaker` that is **not in this repo** **(inferred)**.

### 3.3 Parties and friends
- Party = Photon room: name = 5 digits (`GameProperties._partyRoomNameLength = 5`) whose numeric range encodes the region, `MaxPlayers 16`, `IsVisible false`, `EmptyRoomTtl 0`, lobby `TypedLobby.Default`; leader = master client; party state in room props `C0`, `subGameMode`, `partyId`, `friendly/weaponLevel/armorLevel/champLevel`, per-player `team`/`party`/`partyMembers`.
- Leader presses Play -> RPC `PartyStartGameMultiplayer` / `PartyStartGamePrivate` (AllBuffered, or All when Unity matchmaker on) -> everyone `LeaveRoom`, reconnects to master, leader joins/creates a game room passing `expectedUsers = PartyInfo.GetPartyMembers()` (user ids) so the slots are reserved (`PartyGameConnector.cs:200,217`); followers watch the leader with `PhotonNetwork.FindFriends` (`OnFriendListUpdate` -> `friendInfo.Room` -> `JoinRoom`), max 5 failed polls at 0.1 s then back to the party room. Custom (friendly) games wait until `ExpectedUsers.Length == PlayerCount` (`GameStarter.Update`). `GameStarter.RemoveFromRoomExpectedUsers` edits the reserved list with `OpSetPropertiesOfRoom` using expected-value CAS on key 247.
- "Play again as team" after a match: lowest-actor accepted player creates a temporary party and tells the others with custom event 2.

## 4. Scene sync and the match lifecycle

Scene load (`DEC/SceneMoveHandler.cs`, forked `PhotonNetwork.cs:3329`):
1. Master: `MoveRoomToTransitionScene(target)` sets room props `curScn = "MoveScene"`, `trgScn = <map>`, then `SendAllOutgoingCommands`, then `PhotonNetwork.LoadLevel("MoveScene")` locally (`PlatformManager.IsWeb` skips MoveScene and sets `curScn = <map>` directly).
2. Every non-master client receives the property change and `PhotonHandler.OnRoomPropertiesUpdate` -> `LoadLevelIfSynced()` -> `LoadLevel(curScn)`, through the `OnSyncedSceneLoad` middleware list (`Connector.OnSceneLoadedWithPhoton` runs analytics + sets chat status to Playing, then continues). Late joiners get the same via operation response 226 (`JoinGame`).
3. `MoveScene` (`SceneMover`/`SceneMoveHandler.Start`): reads `trgScn`, `AppMemoryHandler.ClearMemory`, preloads the equipped skin Addressable, then **each client independently** `PhotonNetwork.LoadLevel(trgScn)`. The master never writes the final scene into `curScn` on non-web builds.
4. `LoadLevel` sets `IsMessageQueueRunning = false`; `NewSceneLoaded()` turns it back on (not while in `MoveScene`). While paused the client queues but does not dispatch incoming events, so RPCs/instantiates sent by faster loaders are processed after the scene is ready. The server must keep relaying reliably to a client that is mid-load.
5. Leaving a match: `GameManager.ReturnToMainMenu` -> `PhotonUtils.MigrateMasterClient` (master hands over to next actor so the room survives) -> `LeaveRoom` -> `OnLeftRoom` -> `SceneMoveHandler.LoadLevel(MainMenu)`.

Match state machine (`MatchState`, `DEC/Assets/Scripts/GameManager.cs`): `Matchmaking -> WaitingForPlayers -> Starting -> InProgress -> Ending -> Ended`.

```mermaid
stateDiagram-v2
  [*] --> WaitingForPlayers: scene loaded (Matchmaking if in-game matchmaking)
  WaitingForPlayers --> Starting: master: all players+bots spawned (CheckPlayersReady) and StartInstantly, or TimeWhenGameShouldStart - Time <= _gameStartDelay (sets room prop gameStarting)
  Starting --> InProgress: master StartGame after _gameStartDelay; writes gameStarted, gameStartTime, gameStartTimestamp (+zone, weaponPickups)
  InProgress --> Ending: WinCondition met on each client (or master TimeRanOut); master writes gameOver,isTie,hasTimedOut,gameWinners
  Ending --> Ended: result screen displayed locally
```

- `GameManager.Start`: `TimeWhenGameShouldStart = Time + (Firebase max_wait_time_for_players, default 10 s)`. `_gameStartDelay = 3` in `EXP/Scenes/Maps/NormalMap.unity` (line 1246101) unless the mode sets `CustomGameStartDelay >= 0` (1v1: -1). Master `Update`: when `TimeWhenGameShouldStart - Time <= _gameStartDelay` -> `Starting` + room prop `gameStarting`; when `Time >= TimeWhenGameShouldStart` (and master) -> `StartGame`. `CheckPlayersReady` fires on each `PlayerSpawned`: when the number of registered player controllers >= `PlayerCount` (and bots >= `GetNumberOfBotsInMatch()` online) the game is "ready"; with `GameStartTransitionType` StartInstantly the master waits `_gameStartDelay` then `StartGame`; Countdown: `max(sceneLoadedTime + min_wait_time_for_players(default 10), Time + delay)` published as room prop `timeForGameToStart`; Clash: `Time + delay`.
- `StartGame` (master): sets `gameStarted/gameStartTime/gameStartTimestamp` (zone maps add `zonePoints/zoneStartCloseTime/zoneTimeToShrink`, BR adds `weaponPickups`). Every client runs `StartGame` when it sees `gameStarted`; a client whose join timestamp is later than `gameStartTimestamp + late_join_kick_delay` (Firebase) kicks itself out (`GameManager.OnRoomPropertiesUpdate`).
- Time limit: `_remainingTime = GameLength - (PhotonNetwork.Time - gameStartTime)`; **only the master** raises `TimeRanOut` (-> `CheckForGameOver(forceEndGame)`).
- Win conditions (`WinConditionManager`): each client evaluates locally from replicated state (death RPCs, `OnPlayerLeftRoom`): `LastManStanding` = no opposing player controllers left; none -> tie list; `LastTeamStanding`, `ScoreBased`, `TeamScoreBased`, `Race`, `Zombies`. The master additionally broadcasts the result in room props so slow clients converge (`GameManager.EndGame:443-455`). Client then computes XP/rank locally and reports to the backend (`GameManager.UpdateGameFinishedStats`, `PostGameUpdates` -> `FirebaseAPI.Player.UpdateProgressAndStats(MatchSummary{RoomId, placement, kills, ReportedPlayers ...})`, backend map).

Room properties (every key, who writes/reads): `NET/room_properties.csv`. Player properties (typed accessors added to `Photon.Realtime.Player`, 20 keys): `NET/player_properties.csv`.

## 5. Per-frame / per-tick network flow

| What | Where | Rate / trigger |
|---|---|---|
| Photon service loop (`PhotonHandler`) | Unity `Update`/`FixedUpdate` (dispatch, `SendOutgoingCommands`) | send interval 41 ms (`SendRate 24`), serialize interval 41 ms; `IsMessageQueueRunning=false` pauses dispatch only |
| Player transform stream | `PlayerController.OnPhotonSerializeView` + `PlayerIK` | 24 Hz when changed (view `UnreliableOnChange`) |
| Interpolation | `AnySync.MotionGenerator(latency = 1/SerializationRate + Time.fixedDeltaTime = 0.0417 + 0.05 = 0.0917 s)` fed with `info.SentServerTime` deltas | per frame for remote players: `UpdatePlayback(deltaTime)` then position/rotation/velocity assigned (`PlayerController.cs:874-879`) |
| Pickup/prop sync | `CustomSyncRate` (master only) | every `_syncRate` = 1.0 s when `LazyNetworkPhysicsBody` changed >= 0.1 |
| Immediate flush | `PhotonNetwork.SendAllOutgoingCommands()` after building placement/hit and scene prop writes (`BuildingManager.cs:351`, `SceneMoveHandler.cs:107`) | on demand |
| Master ping heartbeat | `PhotonMasterClientPrioritiser.SendPingCoroutine` writes room prop `LAST_PING_<actor>` | every `ping_sending_interval_in_sec` (Firebase), only while `IsMessageQueueRunning` |
| Master re-election | `PrioritiseMasterClientCoroutine` | `SwitchMasterClient(best)` when master ping age > `master_client_connection_timeout_in_millisec`; candidate must be fresher than `new_master_client_connection_threshold_in_millisec` |
| Match timer | `GameManager.Update` (master checks timeout) | per frame |
| Zone | `ZoneCircle` coroutines (shrink) + storm damage `TakeHit` from the victim's own client (`ZoneCircle.cs:488`, sender must be the owner) | per tick |
| Autostart / rating range | `GameModeConnector.RatingRangeIncCoroutine` (master) | `RangeIncreaseTime` s |
| Focus loss | `ApplicationFocusMonitor` (`OnApplicationFocusChange(int)` external callback starts `DelayedKick`; Unity focus/pause events call `HandleFocusLoss`) | 10 s then `LeaveRoom`; in a live match `HandleFocusLoss` migrates the master instead |
| Speed hack guard | `GameProtectionManager.CheckSpeed` | per frame: while accumulated `Time.deltaTime` runs more than 10 s ahead of the wall clock a counter increments each frame; after 10 such frames `LeaveRoom` |
| Web keep-alive | `PhotonKeepAlive` | every 0.25 s during transitions (web only) |

Observed-component payloads (field order, conditions, sync mode per prefab/scene): `NET/serialize_views.csv`. Prefab and scene view inventory: `NET/prefab_photonviews.csv`, `NET/scene_photonviews.csv`.
Key facts: `PolyPlayer` (also `BattleRoyaleBot`'s child, zombies) has **one PhotonView, `UnreliableOnChange`, `OwnershipTransfer Fixed`, observing `PlayerController` + `PlayerIK`**; per frame it carries 9 + 1 values: position, rotation, velocity, speed, direction, grounded, sprinting, crouching, crawling, aim position. All maps have exactly one scene view for managers: `GameManager` with `sceneViewId 1` (`Off`); BR maps add `BotsManager` and ~50-135 `SupplyCrate` views; LOLBall adds ball/spawner views; zombies adds `ZombiesModeManager`.

## 6. RPCs

All 79 `[PunRPC]` methods (71 distinct names; overloads share a name and PUN picks by parameter types/count) are in `NET/rpcs.csv` (class, method, args, target, caller site, file:line, view host, RpcList index, notes). Totals from the 108 `.RPC(` call sites: `RpcTarget.All` 93, `Others` 6, `AllViaServer` 3, `AllBuffered` 1 (`ChangeSkinsRPC`), `MasterClient` 1 (`PlayerLeftBoundaries`), `Player` target 1 (`BuildingStatusUpdate`, legacy), runtime-chosen 3 (party start x2, `ExecuteGeneric`). Only one RPC is routed to the master (`PlayerLeftBoundaries`); there is no request/response pattern: nearly everything is "tell everyone, every client applies it".

Event wire format (PUN event 200; `PhotonNetwork.cs:2735+`): `Hashtable{0: int viewID, 1: short levelPrefix (only if > 0), 2: int serverTimestamp(ms, sender's synced clock), 3: string methodName | 5: byte RpcList index, 4: object[] args}`. `PhotonMessageInfo.SentServerTime` (used by hit timing, projectile ids, fire-rate cheat detector) comes from key 2.

By system (first-match relevant ones in bold):

| System | RPCs (target) | Carries |
|---|---|---|
| Player/state (PlayerController, PlayerSkinManager, EmoteManager, PlayerEffects) | **`ChangeStateRemote`** (All; Combat/Building/PlacingProps), `ChangeColorRPC`, **`ChangeSkinsRPC`** (AllBuffered, skin id), `PlayEmoteInGame`, `StopEmoteInGame`, `ChannelStateChangedRPC` (Others) | enums as int/byte, ids |
| Weapons (WeaponsController) | **`FireWeaponRemote`** (All; hitscan: aimPoint, isAiming, fireCount, weaponIndex; projectile adds fireOrigin + playerVelocity), **`SwitchWeaponRemote`**, `SwapWeaponSlotsRPC`, `DropWeaponRemote`, `ToggleReloadRemote`, `ToggleAimingRemote`, `TriggerChannelAnimation`, `OnHitRemote` (melee effects) | weapon id strings, slot bytes, Vector3 |
| Damage/health (PlayerHealth, via PlayerController.TakeDamage) | **`TakeHit`** (All; 5 overloads: weapon hit with attacker-computed `damage`; fall damage; storm/bleed; ability; legacy trap), `TakeRestorativeHit` (heal, 2 overloads), `PlayerDown` | attacker actor id, weapon id string, weapon level, damager position `Vector3?`, shotsCounter, headShotCounter, damage |
| Death (PlayersManager) | **`PlayerDiedRemote`** (**AllViaServer**) | deadId, killerId?, damageSourceId, isHeadShot (+ sender stamp) |
| Revive (PlayerRevive) | `ChannelReviveRemote`, `PlayerRevivedRemote`, `ToggleRevivingAnimation` | (modes with `HasDownedState`) |
| Building (BuildingNetworkController) | **`CreateBuildingRemote`**, **`HitBuildingRemote`**, **`DestroyBuildingRemote`**, `BuildingShapeChangedRemote`, `KillAllBuildingsRemote`, `ExecuteGenericRemote` (door rotation) | building id (GUID string for player pieces, scene index string for map pieces), type, position, rotation, material id+level, creation time (`PhotonNetwork.Time`) |
| Projectiles / explosions | `SpawnWeaponProjectileRPC`, `SpawnAbilityProjectileRPC`, `DespawnProjectileRPC`, `ProjectileCollisionRPC` (Others), `ProjectileEventRPC`, `SpawnExplosionRPC` (custom type 88) | projectile id = f(sourceId, weaponId, SentServerTime) |
| Loot (Pickupable, SupplyCrate) | `PickUpRemote`, `OpenCrateRemote` | player id, pickup mode |
| Abilities | `PerformActiveAbilityRPC`, `CancelActiveAbilityRPC`, `SnowballTakeHitRPC`, `CollideSnowballRPC`, `BarrierShockwaveHitRPC`, `RoyalDecree*`, `HitShadowCloneRPC`, `DragonsGraspHitRPC` | slot index, attacker id string, damage int |
| Bots (BotsManager, BotStateMachine, BotAttacking, BotWandering, BattleRoyaleBotController) | `SetStateRPC`, `SetAttackingStateRPC`, `SetTargetPlayerRemote` (Others), `TrySetNextNodePathRemote` (Others, Vector3[]), `OnMatchmakingFinishedSync` | master -> others bot AI state |
| Modes | `CallNextWaveRemote` (zombies), `GoalMadeRPC` (AllViaServer), `PickUpBallRPC` (AllViaServer), `OnPlayerCapturedBall`, `RespawnBall`, `StopFlashingBall`, `PlayerLeftBoundaries` (MasterClient), `OnDroppingBall`, `UpdateScore` | team byte, ids |
| Party (PartyRoomConnector) | `PartyStartGameMultiplayer/Private`, `UpdateAllPartyUI`, `UpdatePartyMembersUI`, `KickPlayer` (Others), `Emote` | party only |
| Legacy/dead | `NetworkBuildingManager.ActivateBuilding/BuildingStatusUpdate` (no caller), `Trap.TakeHit` call (matches no overload), `RemoveWeaponRemote` (no `.RPC` site) | - |

RpcList mismatch: 8 names are in `PhotonServerSettings.RpcList` without a method in 1v1.dll (`ClickRpc, DestroyRpc, ForceLostRpc, ForceTieRpc, ForceWinRpc, SetBuildingInfinityHealthRpc, SetBuildingsInfinityHealthRpc, RoyalDecreeSetTarget`: dev-menu leftovers). All 71 real names are in the list (`NET/rpcs_not_in_rpclist.txt` is empty).

## 7. Raise events (non-PUN-internal)

Only 4 game-defined codes exist (`NET/raise_events.csv`): **1** spectate target (`object[]{ spectatorActor, spectateeId }`, All, reliable), **2** play-again-as-team party (`object[]{ partyId, roomName, leaderUserId }`, Others), **3** party matchmaking cancelled (`string partyId`), **4** party match found (`string matchId`). PUN uses 200-212 (200 RPC, 201 serialize, 202 instantiate, 204 destroy, 206 reliable serialize, 207 destroy player, 209/210 ownership request/transfer, 212 ownership update; 203 close-connection disabled). `PhotonNetwork.RaiseEvent` is wrapped only in those three files.

## 8. Instantiation, view ids, ownership, master authority

- Instantiated through `PhotonNetwork.Instantiate` (player-owned) or `InstantiateRoomObject` (master, owner 0); event 202 is cached in the room (`AddToRoomCache` / `AddToRoomCacheGlobal`) and **removed from the server cache by a filter on key 7 (= first viewID)** when destroyed (`ServerCleanInstantiateAndDestroy`). Full list with instantiation data: `NET/instantiate_calls.csv`. Names: `PolyPlayer` (players and bots), `BattleRoyaleBot`, `BasicZombie`, `FastZombie`, trap prefabs, pickupable prefabs, ability prefabs (`BarrierShockwave`, `RoyalDecree`, `ShadowClone`, `Snowball`). Wall/Floor/Ramp/Roof prefabs have **no PhotonView**.
- `PUNPrefabPool` serves them from `PUNPrefabPoolManager` pools (prefabs registered per scene) else `Resources.Load(prefabName)`. Prefab names are the wire identifiers, so a Rust client needs the same name -> spawn function table.
- ViewID = `ownerActor * 1000 + sub` (sub 1..999, round-robin skipping used ids); room objects use owner 0 (ids 1..999) and live in the same id space as scene views (scene view ids are small integers; `GameManager` = 1, party `GameModes` view in MainMenu = 46). Instantiated bot id: `PlayerId = 1000 + ViewID` (`PlayerController.cs:339`); human `PlayerId = photonView.CreatorActorNr` (the Photon actor number).
- Ownership: all game views are `OwnershipTransfer Fixed` except the LOL ball and zombies (`Request`) and `KickableBall`; `LOLBallFieldBall.PickUpBallRPC` calls `TransferOwnership(holder)`. On master switch PUN gives room objects to the new master and `PlayerController.OnMasterClientSwitched` re-enables gravity on bots the new master now simulates.
- **Master-client authority** (every `IsMasterClient` branch in the code): game start/timeout/result properties; bots (spawn with random 0-5 s delays, AI state machine, paths, targets, landing, attack); zombie waves; loot (supply crate drops, weapon drops on death, pickup spawners, pickup despawn); building cascade collapse (`DestroyBuildingRemote`) and `KillAllBuildingsRemote`; non-player explosion damage and knockback; ball capture/respawn (LOL ball, pumpkin); zone points and weapon pickup randomisation (written into room props at `StartGame`); team assignment (`TeamUtils.UpdateTeams` writes `team` on other players' properties); lobby rating range and autostart; `CustomSyncRate` pickup sync; the transition-scene writes. Anything the master does is unvalidated and is re-run by the new master after migration (e.g. `OnMasterClientSwitched` restarts the rating coroutine or `StartGame` if `curScn` is still unset).

Who decides what (replicated-state authority):

| Fact | Decided by | Replicated how |
|---|---|---|
| Player position/aim/animation flags | owner client | 24 Hz stream, interpolated with 92 ms latency |
| Fire event | shooter | `FireWeaponRemote` to All |
| Hit detection + damage amount | shooter's client (hitscan raycast per client, damage via `CombatHelper.CalculateHitResult` from `WeaponStatsDatabase`) | `TakeHit` with explicit `damage` (All); each client applies to its replica of the victim's health/armor |
| Fall / storm / bleed damage | victim's client | `TakeHit` (receivers require `info.Sender == owner`) |
| Explosion damage | each affected player's own client (non-players: master) | `ApplyHit` locally from `SpawnExplosionRPC` |
| Down / death | victim's client (`photonView.IsMine` branch of `ApplyHit`) | `PlayerDown` (All), `PlayerDiedRemote` (AllViaServer) |
| Kill credit | victim's `PlayerHealth.KillerId`: last player hit within 5 s (`PhotonNetwork.Time - SentTime <= 5`) | in `PlayerDiedRemote` |
| Building placement/damage/destroy | placer / hit instigator (`isLocal = Sender is local`) | `CreateBuildingRemote` / `HitBuildingRemote` / `DestroyBuildingRemote` (All) |
| Loot, bots, zone, results | master | room props / RPCs |
| Match end | each client from replicated deaths + master room props | `gameOver,isTie,gameWinners` |

## 9. Disconnect, reconnect, rejoin, timeouts

- No `PlayerTtl`/`ReconnectAndRejoin`/`RejoinRoom`/`EmptyRoomTtl` for game rooms: **a client that disconnects during a match is gone** (`GameManager.OnDisconnected` -> `ExitGameSession(wasDisconnected)` -> counted as left/loss; others see `OnPlayerLeftRoom`, which marks the player dead at `PhotonNetwork.Time` and re-evaluates the win condition). Photon's default `CleanupCacheOnLeave` removes the leaver's cached instantiate events; PUN destroys the leaver's objects (event 207 by master).
- Menu: `PhotonConnector.OnDisconnected(error)` -> `AttemptReconnect` (full connect again, region validated), `OnReconnectPressed` button (`ReconnectButton`), `ApplicationFocusMonitor` triggers it on focus regain.
- Party rooms rejoin by `JoinOrCreateRoom(partyRoomName)` (leader) or by watching the leader through `FindFriends` for up to 10 x 0.1 s then 2 s (`PartyRoomConnector.RejoinParty`).
- Timeouts: connect 10 s; focus loss 10 s; temporary party 10 s; `late_join_kick_delay` (Firebase) after `gameStartTimestamp`; `PhotonNetwork.KeepAliveInBackground` 0 (scene value), Firebase override, 60 s on return to menu; Photon transport timeouts are Photon defaults (not overridden in code: no `MaxResendsBeforeDisconnect`/`QuickResends` writes found).
- Master loss: Photon elects the lowest-actor-number client; the game additionally migrates deliberately before leaving (`MigrateMasterClient`) and re-elects away from stale masters via `PhotonMasterClientPrioritiser` (`SwitchMasterClient`). The honeypot `PhotonNetwork.SetMasterClient` sets `DidUserInvokePhoton` instead of doing anything.

## 10. Validation and anti-cheat that touch the network path

- **Server side: none in this repo.** Photon is a relay; room joining is gated only by AppVersion and (if `enable_photon_auth`) a custom-auth webhook (not in repo).
- **Peer-side detection** (`DEC/Justplay/CheatDetection/*`): every client runs `CheatDetector`s on every other player and reports at match end via `MatchSummary.ReportedPlayers`: `FastLanding` (dive-to-landing time < config), `Flying` (airtime > config + ability bonus), `ExcessiveDamageReceived` (total damage - healing > respawns x (maxHealth+maxArmor) from equipment), `MaxHealth` (declared > equipment-derived), `ExcessiveFireRate` (`SentServerTime` delta < `DelayBetweenShots - ErrorMargin`, N occurrences), `WeaponMismatch` (damage source id/level differs from the shooter's current weapon, or ability not equipped), `ExcessiveAbilityUsage` (ability used while on cooldown), `InvalidSkin` (champion/skin not in catalogue), `InvalidEquipmentLevel` (declared level > item max), plus local-only `SpeedHack`, `MemoryTampering`, `CodeInjection`, `PhotonInvocation` (`PhotonNetwork.DidUserInvokePhoton`). Thresholds come from Firebase `cheater_settings` (`FirebaseCheaterSettingsData`).
- `GameProtectionManager` (`_isSpeedCheckEnabled 1`, `_speedCheckDifference 10`, `_speedCheckKickChances 10` in NormalMap.unity): game-time vs wall-clock drift > 10 s for more than 10 frames -> self `LeaveRoom` (client-side, trivially bypassable).
- Receiver-side sender checks that do exist: `TakeHit` fall/storm overloads require `info.Sender.ActorNumber == photonView.OwnerActorNr`; `PartyRoomConnector.KickPlayer` self-checks `UserId` (anyone could send it). Nothing checks that a `TakeHit` attacker id equals the sender, that damage matches weapon stats, that a building position is legal, or that a placed building is paid for (ammo is decremented by the receivers).

## 11. Bandwidth-relevant details

- Players stream ~10 values at 24 Hz only when changed. Rough size per frame **(inferred)**: header 3 values + Vector3 x3 (12 B each, custom type) + Quaternion 16 B + 2 floats + 3 bools + aim Vector3 + type tags ~= 100 B/frame, i.e. ~2.4 KB/s per moving player upstream and x(N-1) downstream. Standing still sends one reliable settle frame then nothing (`UnreliableOnChange` mixed mode).
- `RpcTarget.All` RPCs are sent once to the server and fanned out; `FireWeaponRemote` is a ~40 B hitscan event per burst, and `TakeHit` ~60 B. Strings (weapon ids like `lol.1v1.weapons...`, building GUIDs 36 chars) are sent as full strings on every call; only the RPC *name* is shortened by `RpcList`.
- Pickups sync at most 1 Hz; bots' views are `UnreliableOnChange` and move only as fast as the master simulates them; the master therefore also pays upload for all bots (BR modes).
- BR maps instantiate 50-135 `SupplyCrate` scene views and 15 bots (`PhotonUtils.DEFAULT_NUMBER_OF_BOTS`), which are all in the same room event cache for late joiners.

## 12. OfflineMode interaction

Offline modes (`ModesProperties.IsOffline = 1`: Practice, AimTrainer, WeaponTest, tutorials, Zombies, BotsPracticeMatch*, Showdown_Offline/FTUE, PipeRun) run the **same networked code** over PUN's local loopback: `OfflineGameModeConnector.JoinMode` sets `PhotonNetwork.OfflineMode = true` (disconnecting from the cloud first if needed) and creates a 1-player local room (`BasicRoomOptions(1, mode)`). In `OfflineMode`: `IsConnectedAndReady = true`, `NetworkClientState` reports `Joined`, the local player is always the master, RPCs execute locally, `ServerTimestamp` is a local stopwatch in ms (`PhotonNetwork.Time = (uint)ServerTimestamp / 1000.0`, cached per frame; `MovingPlatform` substitutes `Time.timeSinceLevelLoad`), `RunViewUpdate` is skipped, `SPI` is not read (`Map.cs:137`), autostart is skipped, `NetworkManager.IsConnected` is false (so menus treat the user as offline), and `GameManager` spawns `_numberOfBots` bots with `SpawnBot` (non-BR) or `BotsManager` bots (15). After the match `Connector.CheckOfflineMode` reconnects (`PlannedDisconnect(shouldReconnect: true)`) if the network is reachable. Editor-only: `GameManager._debugMode` forces `OfflineMode` + `CreateRoom(null)`.

## 13. What depends on Unity vs pure logic

| Pure logic (ports straight across) | Needs a Bevy/Rust replacement |
|---|---|
| Matchmaking rules (SQL filters, rating range widening formula, autostart timer, team balancing `TeamUtils`), room/player property schemas, party/expected-user flow, mode data from `ModesProperties` | Photon transport itself (UDP/WS reliability, ack/resend, server time, region ping) |
| Match state machine, win conditions, death/kill-credit rules, scoring, result summary | `PhotonNetwork.LoadLevel`/scene loading and `IsMessageQueueRunning` pause (-> Bevy states + a client-side inbound queue) |
| Damage math (`CombatHelper`, `PlayerHealth.ApplyHit`, heal), building id/grid rules, drop tables, zone parameter generation, projectile id derivation | `PhotonView`/`PhotonNetwork.Instantiate`/prefab pool (-> spawn registry keyed by prefab name + replicated entity ids) |
| Interpolation math (`MotionGenerator`: keyframes, latency 0.0917 s, error correction) | Physics-driven parts: `CharacterController`/Rigidbody movement, hitscan raycasts and layer masks (`Weapons.OtherHitsLayerMask`, `BuildingsLayerMask`), `Physics.Linecast` explosion occlusion, trigger-based ball capture, ground checks in `LazyNetworkPhysicsBody`, NavMesh bots |
| Anti-cheat detectors (formulas on replicated state) | Animator-driven events (`OnWeaponAnimationEvent`, fire timing), coroutines/`WaitForSeconds` timers (-> Bevy timers), `Time.timeScale` pause in offline modes |

## 14. Open questions

1. Exact semantics of `ShouldPerformMatchmakingInGame` rooms and the server-side "matchmaker" client (`IsMatchmaker`): only the client half is visible. The Photon room for a `matchId` is created elsewhere **(inferred)**.
2. Photon custom-auth webhook contract (what it returns as `UserId`, nickname, `AuthCookie`) is not in the repo; `enable_photon_auth` is a remote value.
3. Remote-config numbers that tune the network layer are not in the repo: `PhotonVersion`, `matchmakingMasterClientPrioritisingSettings` / `inGameMasterClientPrioritisingSettings` (ping interval, timeouts), `max_wait_time_for_players`, `min_wait_time_for_players`, `late_join_kick_delay`, cheater thresholds, `PhotonBackgroundKeepAliveTime`, `LowPopulation`/range overrides. They need defaults chosen by the backend map.
4. The Photon protocol version in the shipped `Photon3Unity3D.dll` (GpBinary 1.6 vs 1.8) was not determined; custom types 80/81/86/87 for Player/Quaternion/Vector3/Vector2 suggest the classic custom-type registration **(inferred)**. Needed only if the original client must be able to talk to the new server.
5. How `PhotonMessageInfo.SentServerTime` behaves across the 32-bit `ServerTimestamp` wrap (Photon `Time` correction) and how Photon's timestamp offset sync works is Photon-internal; the Rust server must provide an equivalent monotonic ms clock.
6. Whether Zombies waves and BR bots keep working after master migration (they reuse `OnMasterClientSwitched` handlers; behaviour under loss of the bot-owning client is untested).
7. `PlayerController.IsBot` casts `InstantiationData[0]` to `bool`, but `BotsManager` instantiates `BattleRoyaleBot` with `{int botIndex, Team}`; presumably the prefab's serialized `_isBot` is already true so the cast is skipped (read: `PlayerController.cs:186`); not verified in the prefab YAML.

## 15. Rust/Bevy port notes

- **Engine-free `net-protocol` + `match-sim` crates**: define the message set from `NET/rpcs.csv`, `raise_events.csv`, `room_properties.csv`, `player_properties.csv` (typed structs, not Photon hashtables), the room lifecycle, matchmaking rules, `MatchState`, win conditions, kill credit, health/armor apply, scoring. These are deterministic functions of replicated state and can be unit-tested against recorded RPC sequences.
- **Server model decision (needs the lead)**: (a) *relay-compatible*: reproduce Photon room services and keep the client-authoritative game, which is the smallest path to a first match and lets the Rust client reuse the original logic; (b) *authoritative*: the server runs the sim (movement, hitscan, damage, buildings, loot) and the client only predicts/interpolates; requires a headless physics world per map (colliders from the scene export, building grid) and weapon/armor/ability/building data from the other maps. Plan: ship (a) behind a trait boundary, then move each system (health first, then shots, then buildings) to server-side validation without changing the message names.
- Replace PhotonView semantics with an `EntityId` (`owner_actor * 1000 + sub` can be kept for debugging) plus a spawn registry keyed by the **same prefab names** (`PolyPlayer`, `BattleRoyaleBot`, ...); instantiation data = typed struct per prefab (`instantiate_calls.csv`).
- Transport: unreliable channel for the 24 Hz state stream (timestamps in ms, server-synced), reliable ordered channel for RPC-equivalents; `AllViaServer` ordering needs a server-assigned sequence number (deaths/goals must be seen in the same order by everyone); buffered RPC/instantiate replay for late joiners = server-side room event log with removal by key (viewID).
- Interpolation: port `MotionGenerator` (position+velocity extrapolation, error correction speed 10, time correction 3, latency `1/24 + fixed_dt`; Bevy fixed timestep 20 Hz to match `Time.fixedDeltaTime 0.05`).
- Keep `PhotonNetwork.Time`-style `f64` clock helper; all building ids (GUID strings), projectile ids (`source+attack+SentServerTime`) and `creationTime` values depend on it.
- Offline modes: implement an in-process loopback transport (local server task) rather than separate single-player code; the master is always the local player.
- Chat/party: a small presence + private-message service (status ints, `PartyStatus{room,count}`, 7 message kinds) replaces Photon Chat; parties map to rooms or just to party objects in the lobby service.

## 16. Facts other areas must agree with

| Fact | Value | Source |
|---|---|---|
| Send / serialization rate | 24 Hz (41 ms integer interval) | `DEC/PlayerController.cs:363-364` |
| Physics fixed timestep | 0.05 s (20 Hz) | `EXP/../ProjectSettings/TimeManager.asset` |
| Remote interpolation latency | 1/24 + 0.05 = 0.0917 s | `PlayerController.Awake`, `MotionGenerator` |
| 1v1 mode: players / length / immunity / start health+armor | 2-2 / 100 s / 2 s / 100+100 | `ModesProperties.asset` entry `1v1` |
| 1v1 competitive length | 180 s | same, `1v1_Competitive` |
| Game start delay on NormalMap | 3 s (mode `CustomGameStartDelay -1` means "use scene value") | `NormalMap.unity:1246101` |
| Default wait for players | 10 s (remote `max_wait_time_for_players`) | `GameManager.cs:342` |
| Autostart wait in lobby | 20 s for 1v1 | `ModesProperties.asset` |
| Max party size / code length / room TTL | 16 / 5 digits / 0 | `GameProperties.asset` |
| Damage is computed by the shooter; victim health is replicated by `TakeHit` events | - | `CombatHelper.cs:243`, `PlayerHealth.cs:441-560` |
| Kill credit window | last player hit within 5 s of death time | `PlayerHealth.cs:399-410` |
| Max health/armor default | 100 / 100 plus armor-equipment bonuses | `PlayerHealth.GetMaxHealthAndArmorByEquipment`, `Player.Health/Armor` defaults |
| Building ammo cost | 10 per piece (`playerBuildingManager.CurrentAmmo -= 10`, not when `IsBuildingAmmoUnlimited`) | `BuildingNetworkController.cs:293` |
| Room object / bot id | bot `PlayerId = 1000 + ViewID`; human `PlayerId = actor number` | `PlayerController.cs:339` |
| Player prefab name | `PolyPlayer` (bots `BattleRoyaleBot`, zombies `BasicZombie`/`FastZombie`); `PUN2Player` is an unused sample | `PlayersManager.cs`, `Resources/*.prefab` |
| Max players per mode and mode names | see `modes.csv` | `ModesProperties.asset` |
| Offline modes list (11) | listed in `docs/map/inventory.md` s.3 | `ModesProperties.asset` |
| Tutorial/offline scenes contain scene-placed `PolyPlayer` views | AimTrainer 20, WeaponTest 18, tutorials 3 | `NET/scene_photonviews.csv` |

## 17. What a replacement authoritative server must implement

Ordered by what the **first 1v1 match** needs (connect -> room -> scene load -> spawn -> movement sync -> shooting/damage -> building sync -> death -> win/results). Each item names the Photon feature it replaces and the messages/state involved.

1. **Connect, version gate, auth, clock, region** - replaces Name Server + Master Server connect, `AppVersion` match, custom authentication, `PublishUserId`, `ServerTimestamp`/`PhotonNetwork.Time`, region list/ping.
   Messages: `Connect{gameVersion, authToken?, provider}` -> `Welcome{userId, serverTimeMs, regions[]}`; periodic time-sync ping/pong (one 32-bit ms clock `ServerTimestamp` shared by all clients, `PhotonNetwork.Time = (uint)ts/1000.0` as f64 seconds; every RPC/serialize frame is stamped with it; `info.SentServerTime` is used for projectile ids, kill credit window, fire-rate checks, building `creationTime`). State: session (userId, region, actor-independent), kick on version mismatch. Reconnect = a new session (no rejoin for matches).
2. **Lobby and matchmaking** - replaces the SQL lobby (`C0/C1/C2/powerScore`), `JoinRandomRoom(FillRoom)`/`CreateRoom` race handling, `CountOfPlayers`, the master-run rating-range widening and the 20 s autostart timer. The server can do this centrally: `FindMatch{mode, rating, mmr, party members, lobby(Mobile/Web/crossplay), version}` -> match/room. 1v1 rule set: 2 players, wait up to 20 s, range widening per `ModesProperties` (6000/CountOfPlayers per cycle, hard factor 6 after 8 s) only when online players >= LowPopulation (100) else first-fit; no bots in 1v1. Party/expected-users reservation (`ExpectedUsers`, 16-player party rooms with 5-digit region-coded names, leader = master).
3. **Room service** - replaces Photon rooms: `Room{name, maxPlayers, isOpen, isVisible, customProperties (string keys, table in room_properties.csv), players}`; actor numbers (1-based, never reused in a room); events `PlayerEntered/Left`, `MasterClientSwitched`, `RoomPropertiesChanged`, `PlayerPropertiesChanged`; property writes with optional expected-value CAS (`OpSetPropertiesOfRoom` key 247); player properties (20 keys, `player_properties.csv`, 3 custom array types) readable by everyone; `PublishUserId`; master = lowest actor number, switchable (`SwitchMasterClient`), re-elected on leave; `IsOpen=false/IsVisible=false` at start; destroy room when empty; leaver cleanup. The 1v1 lifecycle properties: `C0, SPI, gameAutostartTime, TotalPlayers (bots modes), curScn/trgScn, gameStarting, timeForGameToStart, gameStarted/gameStartTime/gameStartTimestamp, gameOver/isTie/hasTimedOut/gameWinners`.
4. **Scene load / game start choreography** - replaces `curScn`/`trgScn` + `LoadLevelIfSynced` + `IsMessageQueueRunning` pause. Server sends `LoadScene{mapName}` (map chosen from the mode's scene pool, `NormalMap` for 1v1) and holds back/queues events per client until that client sends `SceneReady` (the original client pauses dispatch while loading and relies on Photon to keep reliable events). No `MoveScene` hop is needed in the Rust client.
5. **Event relay with room cache** - replaces `RaiseEvent` + `EventCaching`: relay by target (All incl. sender / Others / MasterClient / single player; `AllViaServer` = server-sequenced so the sender also gets it in the global order), buffered RPCs for late joiners (only `ChangeSkinsRPC` uses `AllBuffered`), and the **instantiate cache** with removal by filter (viewID in key 7), `DestroyPlayer` cleanup of a leaver's objects, interest groups (all 0, can be ignored).
6. **Entity spawn and ids** - replaces `PhotonNetwork.Instantiate/InstantiateRoomObject/Destroy`, view-id allocation and `OnPhotonInstantiate`: allocate `ownerActor*1000+sub` (or an equivalent id), store `{prefabName, pos, rot, instantiationData, owner}`, replay to late joiners, auto-destroy with owner. First match: each client instantiates `PolyPlayer` with data `{false, isRespawn}` at the spawn point chosen by sorted actor index (`PlayersManager.GetPlayerSpawnPoint`); the server may instead choose spawn points. `CheckPlayersReady` needs "all players spawned" (server can track it).
7. **Match controller (what the master client does)** - replaces the master's duties in `GameManager`: `WaitingForPlayers` until all spawned (fallback 10 s), start after 3 s on NormalMap, write/broadcast start, enforce `GameLength` 100 s (tie on timeout in 1v1 = both listed as winners with `isTie`), immunity 2 s from start, kick late joiners (`late_join_kick_delay`), end-of-match properties. Needed state: `MatchState`, `gameStartTime`, per-player alive/dead + `DeathTime`.
8. **Movement sync** - replaces `OnPhotonSerializeView` (event 201/206) for `PlayerController`+`PlayerIK`: accept 24 Hz unreliable frames `{ts, position, rotation, velocity, speed, direction, grounded, sprinting, crouching, crawling, aimPosition}` from the owner and relay to others (UnreliableOnChange: also the reliable settle frame). If authoritative: accept inputs, run the character controller on the server at 20 Hz (`fixedDeltaTime 0.05`), validate speed/airtime (see detectors), and send snapshots. Skip all sends when the room has <= 1 player.
9. **Shooting/damage** - replaces `FireWeaponRemote` fan-out + `TakeHit`/`TakeRestorativeHit`/`PlayerDown`: relay fire events (weaponIndex, aimPoint, fireOrigin, velocity, fireCount). Minimum: relay `TakeHit{attackerId, weaponId, level, damagerPos, shots, headShots, damage}` as sent. Better: the server resolves hits (raycast vs players and building colliders, headshot by collider tag), computes damage from `WeaponStatsDatabase`/`ArmorStatsDatabase` (other maps), applies armor-first-then-health, regen (`ShieldRegen`), self-damage multiplier, immunity, and emits identical `TakeHit` events so clients keep working; add rate limiting using `DelayBetweenShots` and weapon ownership checks (the WeaponMismatch/ExcessiveFireRate logic). Weapons/projectile/explosion RPCs (`SpawnWeaponProjectileRPC`, `ProjectileCollisionRPC`, `SpawnExplosionRPC`) follow the same rule.
10. **Building sync** - replaces `CreateBuildingRemote/HitBuildingRemote/DestroyBuildingRemote/BuildingShapeChangedRemote/KillAllBuildingsRemote/ExecuteGenericRemote` (door) with no PhotonViews: authoritative building registry keyed by id (GUID for player pieces, scene-list index string for map pieces), grid snapped to 1e-3, one piece per type per position, material id + level, cost 10 ammo/piece, `creationTime`, health from `BuildingsSettings`/`BuildsMaterialStatsDatabase`, initial health regen over time, damage -> destroy when health <= 0, **adjacent-support collapse** (master-only today: `GetAdjacentBuildings` + `IsTouchingGround`), `BuildsDisabled`/`IsBuildingAmmoUnlimited` per mode, one-hit mode. Broadcast to All; late joiners are not served today (rooms are closed after start) so a snapshot-on-join is optional for 1v1.
11. **Death and kill credit** - replaces `PlayerDiedRemote` (`AllViaServer`) and the victim-side death decision: server marks dead, assigns kill credit (last attacker within 5 s), no respawn in 1v1 (`RespawnOnDeath 0`), `HasDownedState 0` (no `PlayerDown`/revive), weapon/ammo/material drops by the master (`DoWeaponsDropOnDeath` etc. per mode).
12. **Win condition, results, post-match** - replaces each client's `LastManStanding` evaluation + master `gameOver/isTie/gameWinners` room properties + `OnPlayerLeftRoom` handling: end the match when one player remains (or on time-out/tie), publish winners as actor numbers, send the final scoreboard stats (kills, deaths, damage, accuracy, placement, headshots, builds) that the clients currently compute themselves, and report to the backend (replacing client-computed `UpdateProgressAndStats`, XP/rank/MMR updates, loot box rewards, cheater reports). Room stays until all leave; the leaver migration step (`MigrateMasterClient`) becomes unnecessary when the server owns the match.
13. **Leave/disconnect handling** - `OnPlayerLeftRoom` equivalent: mark player dead at server time, destroy their entities, evaluate win condition, remove cached events; 10 s focus-loss leave is a client policy; no rejoin in v1 (a later addition: keep the actor slot for N seconds = Photon `PlayerTtl`).
14. **Not needed for the first 1v1 but in the same service**: Photon Chat replacement (presence status ints, private messages `PartyInvite/FriendInvite...`, `PartyStatus`), party rooms + expected users, bot AI + loot master duties (BR), zone/storm and weapon pickup randomisation properties, LOL ball/pumpkin/zombie modes, spectate event (code 1) and play-again-as-team event (code 2).
15. **Validation to add beyond Photon** (so cheating is not trivially possible): signed session/userId (do not trust `fireBaseUserId`), sender == owner checks on all owner-only RPCs, damage/fire-rate/airtime/speed limits as in the detectors list above, building placement legality, per-event rate limits.

## Files delivered

- `docs/map/network.md` (this file).
- Data in `ignored/re/network/` (gitignored): `rpcs.csv`, `serialize_views.csv`, `raise_events.csv`, `room_properties.csv`, `player_properties.csv`, `instantiate_calls.csv`, `prefab_photonviews.csv`, `scene_photonviews.csv`, `photon_config.md`, `secrets_not_committed.md`, plus raw extraction (`rpcs_defs_raw.csv`, `rpc_callsites_raw.csv`, `rpclist_not_defined_in_game.txt`, `rpcs_not_in_rpclist.txt`, `photon_files.txt`) and decompiled Photon assemblies in `photon_decompiled/` (PUN 2.42 fork, Realtime, Chat, serializer, AnySync).
- Scripts in `tools/scripts/` (no game source): `network_rpcs.py`, `network_build_rpcs.py`, `network_build_tables.py`, `network_photonviews.py`, `network_sceneviews.py`.
