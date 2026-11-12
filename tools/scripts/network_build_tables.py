"""network area: write serialize_views.csv, raise_events.csv, room_properties.csv, player_properties.csv.
Usage: python network_build_tables.py <out dir>
Rows are the network mapper's analysis of the decompiled game (file:line cited per row); no game source is embedded.
"""
import csv, os, sys

out = sys.argv[1]


def w(name, header, rows):
    with open(os.path.join(out, name), 'w', newline='', encoding='utf-8') as fh:
        cw = csv.writer(fh)
        cw.writerow(header)
        cw.writerows(rows)
    print(name, len(rows))


w('serialize_views.csv',
  ['class', 'fields_in_order(type)', 'condition', 'defined_file:line', 'observed_by_view_on', 'sync_mode(prefab/scene)', 'notes', 'source_path'],
  [
      ['PlayerController', 'position(Vector3); rotation(Quaternion); rigidbody.velocity(Vector3); speed(float); direction(float); IsGrounded(bool); isSprinting(bool); isCrouching(bool); IsCrawling(bool)',
       'write when stream.IsWriting && photonView.IsMine; read otherwise (9 values, same order)', 'PlayerController.cs:689',
       'PolyPlayer, BattleRoyaleBot (PolyPlayer child), BasicZombie, FastZombie (all Resources/*.prefab) and the PolyPlayer copies in AimTrainer/WeaponTest/tutorial scenes',
       'UnreliableOnChange (Resources/PolyPlayer.prefab); ownership Fixed (zombies: Request)',
       'Receiver builds a MotionGenerator keyframe from (position, velocity, rotation) with interpolationTime = delta of info.SentServerTime; MotionGenerator latency = 1/SerializationRate + Time.fixedDeltaTime = 1/24+0.05 = ~0.0917 s. Bots: the master client owns the view (room object) and writes it.',
       'ignored/decompiled/1v1/PlayerController.cs'],
      ['PlayerIK', 'aimPosition(Vector3) - world point the player is aiming at',
       'write when IsWriting && photonView.IsMine; read otherwise', 'PlayerIK.cs:306',
       'same PolyPlayer views (second ObservedComponent)', 'UnreliableOnChange', 'Drives the remote hand/head IK; no interpolation (assigned to _remoteAimPosition)', 'ignored/decompiled/1v1/PlayerIK.cs'],
      ['LazyNetworkPhysicsBody', 'transform.position(Vector3); _velocity(Vector3)',
       'write when IsWriting && photonView.IsMine; read: sets transform.position directly and _velocity', 'LazyNetworkPhysicsBody.cs:78',
       'AmmoPickupable, ArmorPickupable, BuildingMaterialPickupable, DogTagPickupable, FrostyRecoveryPickup, HealthPickupable, WeaponLevelBoosterPickupable, WeaponPickupable (GameObject/*.prefab)',
       'Off in the prefab; CustomSyncRate (same object) flips it to Unreliable on the MASTER ONLY, every _syncRate = 1.0 s, and only when position/velocity changed by >= 0.1 (prefab values _syncOnlyWhenNeccessary=1, _syncRate=1)',
       'Pickup physics is simulated locally on each client (own gravity + ground raycasts); the 1 Hz sync only corrects drift. Gravity/ground checks: _gravityScale 1, _minDistanceForGroundCheck 40 (prefab).',
       'ignored/decompiled/1v1/LazyNetworkPhysicsBody.cs; CustomSyncRate.cs'],
      ['LazyNetworkRigidBody', 'rigidbody.position(Vector3); rigidbody.velocity(Vector3)',
       'write when IsWriting && photonView.IsMine; read assigns rigidbody position+velocity', 'LazyNetworkRigidBody.cs:76',
       'explosive props in scenes (Car_*_Explosive, Van_*, Explosive_Barrel_01 ... UnreliableOnChange/Off scene views)', 'prefab/scene dependent (see scene_photonviews.csv); gated by CustomSyncRate (master only)',
       'Knockback additionally goes through the SetRemoteValues RPC (position, velocity) which extrapolates by (PhotonNetwork.Time - SentServerTime).', 'ignored/decompiled/1v1/LazyNetworkRigidBody.cs'],
      ['BallManager', 'transform.position(Vector3)', 'write only when IsWriting && PhotonNetwork.IsMasterClient; read only when !IsMasterClient (MotionGenerator keyframe, position only)', 'BallManager.cs:144',
       'PumpkinBall scene view (PumpkinBallFarm), SoccerBall (LOLBall_Western: PhotonTransformView instead)', 'Unreliable (PumpkinBallFarm scene)', 'Master owns the ball simulation; clients interpolate. Latency 1/SerializationRate + fixedDeltaTime.', 'ignored/decompiled/1v1/BallManager.cs'],
      ['RoyalDecreeSoldier', 'rigidbody.position(Vector3); rigidbody.rotation(Quaternion)', 'write when IsWriting && photonView.IsMine; read: MotionGenerator keyframe (zero velocity)', 'Justplay/Gameplay/Abilities/RoyalDecreeSoldier.cs:213',
       'RoyalDecree.prefab', 'UnreliableOnChange', 'Ability summon; instantiated with PhotonNetwork.Instantiate by the caster', 'ignored/decompiled/1v1/Justplay/Gameplay/Abilities/RoyalDecreeSoldier.cs'],
      ['SnowballBehaviour', 'rigidbody.position(Vector3); rigidbody.rotation(Quaternion); rigidbody.velocity(Vector3); transform.localScale(Vector3)', 'write when IsWriting && photonView.IsMine; read: keyframe(position, velocity, rotation) + scale', 'SnowballBehaviour.cs:202',
       'Snowball.prefab', 'UnreliableOnChange', 'Rolling snowball ability', 'ignored/decompiled/1v1/SnowballBehaviour.cs'],
      ['Photon.Pun.PhotonRigidbodyView (PUN built-in)', 'position(Vector3); rotation(Quaternion); velocity(Vector3) [m_SynchronizeVelocity=1]; angularVelocity omitted (m_SynchronizeAngularVelocity=0)', 'IsWriting', 'photon_decompiled/PhotonUnityNetworking/Photon.Pun/PhotonRigidbodyView.cs',
       'LOLBallFieldBall (LOLBall_Arena, LOLBall_City scenes)', 'UnreliableOnChange, OwnershipTransfer=Request, m_TeleportEnabled=1, teleport if distance > 5 (LOLBall_Arena.unity)', 'Ball ownership moves with the holder (TransferOwnership in LOLBallFieldBall.PickUpBallRPC)', 'ignored/re/network/photon_decompiled/PhotonUnityNetworking/Photon.Pun/PhotonRigidbodyView.cs'],
      ['Photon.Pun.PhotonTransformView (PUN built-in)', 'position(Vector3); direction(Vector3) [if m_SynchronizePosition]; rotation(Quaternion) [if m_SynchronizeRotation]; scale omitted unless m_SynchronizeScale', 'IsWriting', 'photon_decompiled/PhotonUnityNetworking/Photon.Pun/PhotonTransformView.cs',
       'SoccerBall (LOLBall_Western)', 'Unreliable (scene)', 'Moves toward the last network position at Distance*dt*SerializationRate', 'ignored/re/network/photon_decompiled/PhotonUnityNetworking/Photon.Pun/PhotonTransformView.cs'],
      ['(wire envelope, all views)', 'event 201 (unreliable) / 206 (reliable): object[]{ int serverTimestampMs, byte? levelPrefix, then one object[]{ viewID, false, null, ...fields } per dirty view }', 'built by PUN RunViewUpdate every UpdateIntervalOnSerialize; skipped entirely when the room has <= 1 players or the client is OfflineMode', 'photon_decompiled/PhotonUnityNetworking/Photon.Pun/PhotonNetwork.cs:3015-3140',
       'all', 'UnreliableOnChange sends a new frame when the values differ; when unchanged it sends the last frame once more as RELIABLE (event 206) then stops (mixedModeIsReliable)', 'SendRate = SerializationRate = 24 (set in PlayerController.Awake, PlayerController.cs:363-364) => interval 41 ms (1000/24 integer ms)', 'ignored/re/network/photon_decompiled/PhotonUnityNetworking/Photon.Pun/PhotonNetwork.cs'],
  ])

w('raise_events.csv',
  ['code', 'name', 'sender_side', 'receiver_options', 'payload', 'send_options', 'receiver_site', 'defined_file:line', 'source_path'],
  [
      [1, 'SpectateTarget (game-defined)', 'SpectateManager.SendSpectateTargetEvent', 'ReceiverGroup.All (_spectateTargetEventOptions)', 'object[2]{ int spectatorActorNumber, int spectateeId (-1 = none) }', 'Reliable', 'PlayersSpectatingYouHUD.OnEvent (Lol/OneVsOne/HUD/PlayersSpectatingYouHUD.cs:31)', 'SpectateManager.cs:321', 'ignored/decompiled/1v1/SpectateManager.cs'],
      [2, 'PlayAgainAsTeam / temporary party (game-defined)', 'PlayAgainAsTeamButton.CreateNewParty (lowest accepted actor number)', 'ReceiverGroup.Others', 'object[3]{ string partyId, string partyRoomName, string senderUserId }', 'Reliable', 'PlayAgainAsTeamButton.OnEvent (Justplay/UI/PlayAgainAsTeamButton.cs:240); accepted only from a teammate', 'Justplay/UI/PlayAgainAsTeamButton.cs:237', 'ignored/decompiled/1v1/Justplay/UI/PlayAgainAsTeamButton.cs'],
      [3, 'PartyMatchmakingCancelled (game-defined)', 'Matchmaker.StopMatchmaking (party leader)', 'ReceiverGroup.Others', 'string partyId', 'Reliable', 'Matchmaker.OnEvent case 3 (compares with PartyInfo.PartyId)', 'Justplay/Matchmaking/Matchmaker.cs:267', 'ignored/decompiled/1v1/Justplay/Matchmaking/Matchmaker.cs'],
      [4, 'PartyMatchFound (game-defined)', 'Matchmaker.HandleTicketResult (party leader, ticket Found)', 'ReceiverGroup.Others', 'string matchId (= Photon room name to join)', 'Reliable', 'Matchmaker.OnEvent case 4 -> JoinMatchAsPartyMember', 'Justplay/Matchmaking/Matchmaker.cs:213', 'ignored/decompiled/1v1/Justplay/Matchmaking/Matchmaker.cs'],
      [200, 'PUN RPC', 'PhotonNetwork.RPC (all 79 [PunRPC] methods)', 'by RpcTarget (see rpcs.csv): All/Others/MasterClient/AllBuffered/AllViaServer ...; buffered ones use EventCaching.AddToRoomCache', 'Hashtable{0:int viewID, 1:short prefix (if >0), 2:int serverTimestamp, 3:string name OR 5:byte shortcut index from PhotonServerSettings.RpcList, 4:object[] args}', 'Reliable', 'PhotonNetwork.ExecuteRpc', 'photon_decompiled/PhotonUnityNetworking/Photon.Pun/PhotonNetwork.cs:2745', 'ignored/re/network/photon_decompiled/PhotonUnityNetworking/Photon.Pun/PunEvent.cs'],
      [201, 'PUN SendSerialize (unreliable)', 'PhotonNetwork.RunViewUpdate', 'Others (interest group = view.Group, all 0)', 'object[]{ int ts, byte? prefix, object[]{viewID,false,null,values...}... }', 'Unreliable', 'OnSerializeRead', 'PhotonNetwork.cs:3063', 'ignored/re/network/photon_decompiled/PhotonUnityNetworking/Photon.Pun/PunEvent.cs'],
      [202, 'PUN Instantiation', 'PhotonNetwork.SendInstantiate', 'Others; caching AddToRoomCache (player objects) or AddToRoomCacheGlobal (InstantiateRoomObject)', 'Hashtable{0:string prefabName, 1:Vector3 pos (omitted if zero), 2:Quaternion rot (omitted if identity), 3:byte group (if !=0), 4:int[] viewIDs (if >1 view), 5:object[] instantiationData, 6:int serverTimestamp, 7:int viewID[0], 8:byte levelPrefix}', 'Reliable', 'PhotonNetwork.OnEvent -> NetworkInstantiate', 'PhotonNetwork.cs:1805', 'ignored/re/network/photon_decompiled/PhotonUnityNetworking/Photon.Pun/PunEvent.cs'],
      [203, 'PUN CloseConnection', 'disabled (PhotonNetwork.EnableCloseConnection=false)', '-', '-', '-', '-', 'PunEvent.cs', 'ignored/re/network/photon_decompiled/PhotonUnityNetworking/Photon.Pun/PunEvent.cs'],
      [204, 'PUN Destroy', 'PhotonNetwork.Destroy / RemoveInstantiatedGO', 'default (Others); scene-placed views are cached AddToRoomCacheGlobal (so late joiners also see the destroy), runtime-instantiated ones DoNotCache after a RemoveFromRoomCache of their Instantiate event', 'Hashtable{0: viewID}', 'Reliable', 'OnEvent', 'PunEvent.cs', 'ignored/re/network/photon_decompiled/PhotonUnityNetworking/Photon.Pun/PunEvent.cs'],
      [205, 'PUN RemoveCachedRPCs', 'PhotonNetwork.RemoveRPCs (not used by game code: no call site found)', '-', '-', '-', '-', 'PunEvent.cs', 'ignored/re/network/photon_decompiled/PhotonUnityNetworking/Photon.Pun/PunEvent.cs'],
      [206, 'PUN SendSerializeReliable', 'PhotonNetwork.RunViewUpdate (UnreliableOnChange settle frame, ReliableDeltaCompressed views)', 'Others', 'same as 201', 'Reliable', 'OnSerializeRead', 'PhotonNetwork.cs:3063', 'ignored/re/network/photon_decompiled/PhotonUnityNetworking/Photon.Pun/PunEvent.cs'],
      [207, 'PUN DestroyPlayer', 'PhotonNetwork.DestroyPlayerObjects (master destroys a leaver\'s objects)', 'default (Others)', 'Hashtable{0: actorNumber} (-1 = destroy everything: DestroyAll)', 'Reliable', 'OnEvent', 'PunEvent.cs', 'ignored/re/network/photon_decompiled/PhotonUnityNetworking/Photon.Pun/PunEvent.cs'],
      [209, 'PUN OwnershipRequest', 'PhotonView.RequestOwnership (game: KickableBall, LOLBallFieldBall views with Request mode)', 'All (SendToAllOptions)', 'int[]{viewID, currentOwnerActorNr}', 'Reliable', 'OnEvent', 'PunEvent.cs', 'ignored/re/network/photon_decompiled/PhotonUnityNetworking/Photon.Pun/PunEvent.cs'],
      [210, 'PUN OwnershipTransfer', 'PhotonView.TransferOwnership (LOLBallFieldBall.PickUpBallRPC)', 'All (SendToAllOptions)', 'int[]{viewID, newOwnerActorNr}', 'Reliable', 'OnEvent', 'Justplay/Gameplay/LOLBall/LOLBallFieldBall.cs:217', 'ignored/re/network/photon_decompiled/PhotonUnityNetworking/Photon.Pun/PunEvent.cs'],
      [211, 'PUN VacantViewIds', 'PUN internal (master)', '-', '-', '-', '-', 'PunEvent.cs', 'ignored/re/network/photon_decompiled/PhotonUnityNetworking/Photon.Pun/PunEvent.cs'],
      [212, 'PUN OwnershipUpdate', 'PUN internal (sent on master switch)', 'Others', 'int[] pairs', 'Reliable', 'OnEvent', 'PunEvent.cs', 'ignored/re/network/photon_decompiled/PhotonUnityNetworking/Photon.Pun/PunEvent.cs'],
      ['(chat)', 'Photon Chat private message / status', 'PhotonChatManager.SendPrivateMessage / SetStatus (separate ChatClient connection, AppIdChat)', 'recipient userId (Firebase user id)', 'custom type 77 PhotonChatMessage{MessageType:int, Data:string}; status custom type 82 PartyStatus{PlayerCount:int, Room:string}', 'Chat reliable', 'PhotonChatManager.OnPrivateMessage / OnStatusUpdate', 'PhotonChatManager.cs:51-52,227,235', 'ignored/decompiled/1v1/PhotonChatManager.cs'],
  ])

w('room_properties.csv',
  ['key', 'type', 'scope', 'set_by', 'read_by', 'meaning / values', 'file:line (writer)', 'source_path'],
  [
      ['C0', 'string', 'room (listed in lobby: CustomRoomPropertiesForLobby)', 'creator on CreateRoom (PhotonUtils.BasicRoomOptions); party leader changes it (PartyRoomConnector.OnGameModeChanged)', 'SQL lobby filter "C0 = \'<mode>\'" in JoinRandomRoom; PartyRoomConnector.OnRoomPropertiesUpdate', 'ModeName from ModesProperties (e.g. "1v1")', 'Justplay/Utils/PhotonUtils.cs:45; PartyRoomConnector.cs:187', 'ignored/decompiled/1v1/ConnectionProperties.cs'],
      ['C1', 'int', 'room (lobby-listed, ranked rooms only)', 'creator (CreateRatedRoom), master widens it every ModeInfo.RangeIncreaseTime seconds (IncreaseRoomRatingRange)', 'SQL filter "<rating> >= C1 AND <rating> <= C2 AND C0 = ..." (ConnectionProperties.GetRankedSqlFilter)', 'lower rating bound of the room (starts at GetRoomInitialRangeToUseByPlayerRating)', 'Assets/Scripts/GameModeConnector.cs:139,255', 'ignored/decompiled/1v1/ConnectionProperties.cs'],
      ['C2', 'int', 'room (lobby-listed, ranked)', 'same as C1', 'same as C1', 'upper rating bound', 'Assets/Scripts/GameModeConnector.cs:140,255', 'ignored/decompiled/1v1/ConnectionProperties.cs'],
      ['powerScore', 'float', 'room (lobby-listed, ranked)', 'creator; any master on player enter/leave (average of players\' powerScore)', 'PhotonUtils.GetRoomAveragePowerScore (bots difficulty/UI)', 'average equipment power score', 'Assets/Scripts/GameModeConnector.cs:141,371', 'ignored/decompiled/1v1/Justplay/Utils/PhotonUtils.cs'],
      ['SPI', 'int', 'room', 'creator (BasicRoomOptions)', 'Map.cs:139 (spawn point set index)', 'random in [0, DynamicSpawnPointCount) when the mode UsesDynamicSpawnPoints else 0', 'Justplay/Utils/PhotonUtils.cs:48', 'ignored/decompiled/1v1/Map.cs'],
      ['gameAutostartTime', 'float (Photon ServerTimestamp ms)', 'room', 'master (PhotonUtils.SetRoomAutostartTime / ResetRoomAutostartTime)', 'all (GameModeConnector/GameStarter countdown UI; master starts game when reached)', 'ServerTimestamp + MaxWaitTimeUntilAutostart*1000 once MinPlayers reached; -1 = disabled', 'Justplay/Utils/PhotonUtils.cs:102', 'ignored/decompiled/1v1/Justplay/Utils/PhotonUtils.cs'],
      ['ShouldPerformMatchmakingInGame', 'bool', 'room', 'creator when ModeInfo.ShouldPerformMatchmakingInGame (remote-config override)', 'PhotonUtils.IsCurrentRoomMatchmakingPerformedInGame (presence of key)', 'matchmaking continues inside the map scene (InGameGameStarter) instead of the lobby', 'Assets/Scripts/GameModeConnector.cs:155', 'ignored/decompiled/1v1/Justplay/Utils/PhotonUtils.cs'],
      ['matchmakingFinished', 'bool', 'room', 'master (InGameGameStarter.FinishMatchmaking)', 'all (InGameGameStarter.OnRoomPropertiesUpdate -> OnMatchmakingFinished -> GameManager Matchmaking->WaitingForPlayers)', 'in-game matchmaking closed', 'GameModesInfo/InGameGameStarter.cs:117', 'ignored/decompiled/1v1/GameModesInfo/InGameGameStarter.cs'],
      ['BotsDifficulty', 'string (BotDifficulty enum name)', 'room', 'creator (ShouldUseBotsWithPhotonMatchmaking) / FirstBattleRoyale ("Easy")', 'PhotonUtils.GetBotsDifficulty', 'None/Easy/... fills missing players with bots', 'Assets/Scripts/GameModeConnector.cs:151; FirstBattleRoyale.cs:21', 'ignored/decompiled/1v1/Justplay/Utils/PhotonUtils.cs'],
      ['TotalPlayers', 'int', 'room', 'master right before scene load (ConfigureGameToStart / FinishMatchmaking / FirstBattleRoyale=1)', 'PhotonUtils.GetNumberOfBotsInMatch = ModeInfo.MaxPlayers - TotalPlayers', 'real player count; bots fill the rest', 'Assets/Scripts/GameModeConnector.cs:101', 'ignored/decompiled/1v1/Justplay/Utils/PhotonUtils.cs'],
      ['curScn', 'string', 'room (PUN-reserved key)', 'master (SceneMoveHandler.MoveRoomToTransitionScene -> "MoveScene", or MoveRoomToTargetScene on web)', 'PUN: LoadLevelIfSynced on every non-master client whenever the key changes (also on joining: operation 226); PhotonConnector.OnRoomPropertiesUpdate picks the map', 'scene name to load now', 'SceneMoveHandler.cs:105,114', 'ignored/decompiled/1v1/SceneMoveHandler.cs'],
      ['trgScn', 'string', 'room', 'master (with curScn = MoveScene)', 'SceneMoveHandler.targetSceneName (client in MoveScene loads it after clearing memory)', 'real map scene (e.g. NormalMap) to load after the transition scene', 'SceneMoveHandler.cs:115', 'ignored/decompiled/1v1/SceneMoveHandler.cs'],
      ['gameStarting', 'bool', 'room', 'master (GameManager.Update, when TimeWhenGameShouldStart - Time <= _gameStartDelay)', 'GameManager.OnRoomPropertiesUpdate -> MatchState.Starting', 'countdown phase', 'Assets/Scripts/GameManager.cs:359', 'ignored/decompiled/1v1/Assets/Scripts/GameManager.cs'],
      ['timeForGameToStart', 'double (PhotonNetwork.Time)', 'room', 'master (CheckPlayersReady, Countdown/Clash start types)', 'all -> TimeWhenGameShouldStart', 'absolute photon time the countdown ends', 'Assets/Scripts/GameManager.cs:838,843', 'ignored/decompiled/1v1/Assets/Scripts/GameManager.cs'],
      ['gameStarted', 'bool', 'room', 'master (StartGame)', 'all (starts the match, late-join kick check)', 'match is live; written together with gameStartTime + gameStartTimestamp (+ zonePoints/zoneStartCloseTime/zoneTimeToShrink + weaponPickups when applicable)', 'Assets/Scripts/GameManager.cs:973', 'ignored/decompiled/1v1/Assets/Scripts/GameManager.cs'],
      ['gameStartTime', 'double (PhotonNetwork.Time)', 'room', 'master (StartGame)', 'all (remaining time = GameLength - (Time - gameStartTime))', 'match start in photon time', 'Assets/Scripts/GameManager.cs:975', 'ignored/decompiled/1v1/Assets/Scripts/GameManager.cs'],
      ['gameStartTimestamp', 'int (ServerTimestamp ms)', 'room', 'master (StartGame)', 'all (kick if joined later than LateJoinKickDelay after it)', 'late-join guard', 'Assets/Scripts/GameManager.cs:979', 'ignored/decompiled/1v1/Assets/Scripts/GameManager.cs'],
      ['gameOver / isTie / hasTimedOut / gameWinners', 'bool / bool / bool / int[]', 'room (set together in one SetCustomProperties)', 'master (GameManager.EndGame, not for parkour modes; for solo-result modes only when winners non-empty)', 'all (EndGame if state is InProgress)', 'final result broadcast; winners = actor numbers (bots excluded, ids are 1000+viewID)', 'Assets/Scripts/GameManager.cs:445-454', 'ignored/decompiled/1v1/Assets/Scripts/GameManager.cs'],
      ['zonePoints / zoneStartCloseTime / zoneTimeToShrink', 'Vector3[] / float / float', 'room', 'master at StartGame for IsZoneMode maps', 'all (ZoneCircle.ReadZoneSettingsFromRoomProperties before game start)', 'storm destination points and timings (master randomises)', 'ZoneCircle.cs:225-240', 'ignored/decompiled/1v1/ZoneCircle.cs'],
      ['weaponPickups', 'string[]', 'room', 'master at StartGame (WeaponPickupRandomizer)', 'all', 'weapon id for each static weapon pickup in the scene (index = scene order)', 'WeaponPickupRandomizer.cs:43', 'ignored/decompiled/1v1/WeaponPickupRandomizer.cs'],
      ['LAST_PING_<actor>', 'int (ms)', 'room', 'every client, every PingSendingIntervalInSec (PhotonMasterClientPrioritiser.SendPingCoroutine)', 'every client (picks a better master when the master ping is older than MasterClientConnectionTimeoutInMillisec)', 'client-side master-quality heartbeat; thresholds come from Firebase remote config (matchmakingMasterClientPrioritisingSettings / inGameMasterClientPrioritisingSettings)', 'Assets/Scripts/Network/PhotonMasterClientPrioritiser.cs:67', 'ignored/decompiled/1v1/Assets/Scripts/Network/PhotonMasterClientPrioritiser.cs'],
      ['partyId', 'string(16)', 'room (party)', 'party creator / rejoining leader', 'PartyRoomConnector', 'random id shared by the party', 'PartyRoomConnector.cs:595', 'ignored/decompiled/1v1/ConnectionProperties.cs'],
      ['subGameMode', 'int', 'room (party)', 'party leader', 'PartyRoomConnector', 'submode index', 'PartyRoomConnector.cs:192', 'ignored/decompiled/1v1/ConnectionProperties.cs'],
      ['friendly / weaponLevel / armorLevel / champLevel', 'bool / int / int / int', 'room (party + custom games)', 'party leader (PartyFriendlyBattleUI)', 'PhotonUtils.IsFriendlyBattle / GetCustom*Level -> equalised loadout levels', 'friendly battle option', 'PartyFriendlyBattleUI.cs:66-117; PartyGameConnector.cs:150-160', 'ignored/decompiled/1v1/PartyFriendlyBattleUI.cs'],
      ['AllowSniper / Siphon / MapType', 'bool / int / string', 'room (custom game options, PropertyType enum names)', 'custom-game host (PartyOptionsManager)', 'GameProperties.GetProperty<T>', 'custom game rule overrides ("NormalMap" or "BoxFight_Teams")', 'PartyOptionsManager.cs:35-50', 'ignored/decompiled/1v1/Lol/OneVsOne/Settings/PropertyType.cs'],
      ['247 (ExpectedUsers, Photon reserved)', 'string[]', 'room', 'JoinRandomRoom/CreateRoom(expectedUsers = party member UserIds) and GameStarter.RemoveFromRoomExpectedUsers (OpSetPropertiesOfRoom with expected-value CAS)', 'GameStarter (custom games wait until ExpectedUsers.Length == players)', 'slot reservation for parties', 'GameStarter.cs:210-217', 'ignored/decompiled/1v1/GameStarter.cs'],
  ])

w('player_properties.csv',
  ['key', 'type', 'set_by', 'read_by', 'meaning', 'source_path'],
  [
      ['(255) NickName', 'string', 'Connector.UpdatePhotonInfo (Firebase nickname or cached)', 'everyone', 'display name', 'photon_decompiled/PhotonRealtime/Photon.Realtime/Player.cs'],
      ['elo', 'float', 'local client', 'matchmaker ticket, UI', 'ServerUser.GeneralData.Elo (default 1000)', 'Player.cs:105'],
      ['openSkill', 'float', 'local client', 'matchmaker ticket', 'OpenSkillModel.Ranking', 'Player.cs:125'],
      ['rankXP', 'int', 'local client (non-local reads only)', 'MMR calc, team balance, UI', 'rank-road trophies', 'Player.cs:145'],
      ['mmr', 'int', 'local client (MatchmakingUtils.CalculateMMR(RankXP, PowerScore))', 'matchmaker ticket, analytics', 'matchmaking rating', 'Player.cs:165'],
      ['powerScore', 'int', 'local client', 'room average, bots difficulty', 'equipment power score', 'Player.cs:185'],
      ['platform', 'string', 'PhotonConnector.Start', 'analytics', '"Mobile" / "Desktop"', 'Player.cs:205'],
      ['skin', 'string', 'local client', 'PlayerSkinManager, InvalidSkinCheatDetector', 'equipped champion skin id', 'Player.cs:229'],
      ['party', 'string', 'PartyRoomConnector.ResetPartyData', 'TeamUtils (keep party together)', 'party room name', 'Player.cs:253'],
      ['partyMembers', 'string[]', 'PartyInfo/PartyPlayersManager', 'TeamUtils', 'userIds of party', 'Player.cs:365'],
      ['equippedWeapons / equippedArmor', 'PUNPlayerLoadoutSlot[] (custom type 83: {string ItemID, int ItemLevel})', 'Connector.UpdatePhotonInfo', 'WeaponsController (loadout), Max health calc, InvalidEquipmentLevelCheatDetector', 'equipped gear with levels - drives max health/armor (100/100 + armor bonuses) and weapon stats', 'Player.cs:277,301'],
      ['equippedWeaponSkins', 'string[]', 'Connector.UpdatePhotonInfo', 'weapon skin display', 'weapon skin ids', 'Player.cs:549'],
      ['health / armor', 'int', 'Connector.UpdatePhotonInfo (Equipment.MaxHealth/MaxArmor)', 'PlayerHealth.GetMaxHealthAndArmorByEquipment (cheat detection)', 'declared max values (default 100/100)', 'Player.cs:325,345'],
      ['inputType', 'int (Rewired ControllerType)', 'PhotonUtils.UpdateLocalPlayerInput', 'matchmaking/analytics', 'Keyboard / Joystick / Custom(touch)', 'Player.cs:389'],
      ['isLoggedIn', 'bool', 'Connector', 'UI', 'has Firebase user id', 'Player.cs:409'],
      ['fireBaseUserId', 'string', 'Connector (self-declared!)', 'PlayersManager (maps Photon UserId -> backend id for results/MMR/friends)', 'backend user id', 'Player.cs:429'],
      ['champion / championLevel', 'string / int', 'Connector', 'PlayerChampion, abilities', 'equipped champion id + level', 'Player.cs:449,469'],
      ['hasFriendsFeature', 'bool', 'Connector (age gate)', 'UI', 'age-gate flag', 'Player.cs:489'],
      ['IsPlayingAgain', 'bool', 'GameModeConnector/Matchmaker', 'PartyRoomConnector', 'rematch flag', 'Player.cs:509'],
      ['IsMatchmaker', 'bool', 'server-side matchmaker client (not set by game code)', 'player counts exclude it (GameManager.GetDefaultAnalyticValues, AnalyticsUtils)', 'marks a non-playing system client in the room', 'Player.cs:529'],
      ['team', 'byte (Teams.Team A..I, None=9)', 'MASTER on other players (TeamExtensions.SetTeam via TeamUtils.UpdateTeams) or the player in party lobby', 'PlayersManager, spawn, HUD', 'team assignment', 'TeamExtensions.cs:16'],
  ])
