"""network area: join [PunRPC] definitions with their call sites into rpcs.csv.
Usage: python network_build_rpcs.py <out dir> <PhotonServerSettings.asset>
Reads <out>/rpcs_defs_raw.csv and <out>/rpc_callsites_raw.csv (made by network_rpcs.py).
The notes dict below is analysis written by the network mapper (not game code).
"""
import csv, os, re, sys

out, settings = sys.argv[1:3]
rpc_list = []
on = False
for ln in open(settings, encoding='utf-8'):
    if ln.startswith('  RpcList:'):
        on = True
        continue
    if on:
        if ln.startswith('  - '):
            rpc_list.append(ln[4:].strip())
        else:
            break

HOST_GM = 'GameManager scene view (viewID 1)'
HOST_PLAYER = 'player view (PolyPlayer / bot prefab, owner = player or master for bots)'
HOST = {
    'BallManager': 'PumpkinBall scene view (PumpkinBallFarm only)',
    'BuildingNetworkController': HOST_GM, 'PlayersManager': HOST_GM, 'ProjectileManager': HOST_GM,
    'ExplosionSpawner': HOST_GM, 'PumpkinBallGameManager': HOST_GM + ' (inferred from scene table)',
    'LOLBallManager': HOST_GM + ' (inferred)', 'ZombiesModeManager': 'ZombiesModeManager scene view (Zombies scene)',
    'BotsManager': 'BotsManager scene view (BR scenes)', 'NetworkBuildingManager': 'legacy, no caller found',
    'PartyRoomConnector': 'MainMenu GameModes scene view (viewID 46)',
    'EmoteManager': HOST_PLAYER, 'PlayerChannellingController': HOST_PLAYER, 'PlayerController': HOST_PLAYER,
    'PlayerHealth': HOST_PLAYER, 'PlayerRevive': HOST_PLAYER, 'PlayerSkinManager': HOST_PLAYER,
    'WeaponsController': HOST_PLAYER, 'PlayerAbilities': HOST_PLAYER, 'BattleRoyaleBotController': HOST_PLAYER,
    'BotAttacking': HOST_PLAYER, 'BotStateMachine': HOST_PLAYER, 'BotWandering': HOST_PLAYER,
    'Pickupable': 'pickupable prefab view (room object or scene view)', 'SnowballBehaviour': 'Snowball prefab view',
    'SupplyCrate': 'SupplyCrate scene/room view',
    'Trap': 'trap prefab view', 'LazyNetworkRigidBody': 'physics prop views (explosive cars/barrels)',
    'BarrierShockwaveBehaviour': 'BarrierShockwave prefab view', 'DragonsGraspBehaviour': 'ability behaviour (inferred: player view)',
    'RoyalDecreeSoldier': 'RoyalDecree prefab view', 'ShadowCloneController': 'ShadowClone prefab view',
    'LOLBallFieldBall': 'LOLBallFieldBall scene view', 'DestructibleProp': 'prop scene view',
}
NOTES = {
    ('BallManager', 'OnPlayerCapturedBall'): 'LOLBall/Pumpkin: master detects ball trigger, all clients attach ball to player head',
    ('BallManager', 'RespawnBall'): 'master tells all to reset ball to default spawn point',
    ('BallManager', 'StopFlashingBall'): 'ball flash end',
    ('BuildingNetworkController', 'KillAllBuildingsRemote'): 'request to wipe buildings; only the master executes it (then sends DestroyBuildingRemote per piece)',
    ('BuildingNetworkController', 'ExecuteGenericRemote'): 'reflection call of a registered Building method by name with object[] args',
    ('BuildingNetworkController', 'HitBuildingRemote'): 'damage to a building piece by id; hit-instigator client decides destruction. Overload with hitWithMelee/playerId vs 3-arg overload (hitWithMelee=false)',
    ('BuildingNetworkController', 'DestroyBuildingRemote'): 'remove building by id; master additionally cascades to unsupported neighbours',
    ('BuildingNetworkController', 'CreateBuildingRemote'): 'place a building piece. Client-chosen position/rotation, id = new GUID string, creationTime = PhotonNetwork.Time. No server validation',
    ('BuildingNetworkController', 'BuildingShapeChangedRemote'): 'edit mode: change a piece shape (child index, rotation, scale)',
    ('EmoteManager', 'StopEmoteInGame'): 'cancel emote',
    ('EmoteManager', 'PlayEmoteInGame'): 'emoteId + UserId (empty for bots)',
    ('LazyNetworkRigidBody', 'SetRemoteValues'): 'knockback/force on physics props: sets position+velocity then extrapolates by (Time - SentServerTime)',
    ('NetworkBuildingManager', 'ActivateBuilding'): 'legacy master-validated build path (InstantiateRoomObject per piece); no live caller found',
    ('NetworkBuildingManager', 'BuildingStatusUpdate'): 'legacy reply to ActivateBuilding',
    ('PartyRoomConnector', 'KickPlayer'): 'party leader kicks userId (receiver self-checks UserId and leaves)',
    ('PartyRoomConnector', 'UpdateAllPartyUI'): 'refresh party UI on all members',
    ('PartyRoomConnector', 'PartyStartGamePrivate'): 'leader pressed Play for offline/custom mode: everyone leaves the party room and joins a game room',
    ('PartyRoomConnector', 'PartyStartGameMultiplayer'): 'leader pressed Play for public mode: everyone leaves party room and enters matchmaking',
    ('PartyRoomConnector', 'UpdatePartyMembersUI'): 'refresh party member list',
    ('PartyRoomConnector', 'Emote'): 'party lobby emote (userId, emoteId)',
    ('Pickupable', 'PickUpRemote'): 'requester claims pickup; every client runs the effect; master destroys the room object',
    ('PlayerChannellingController', 'ChannelStateChangedRPC'): 'potion/open-box/revive/railgun channel start/stop (visual)',
    ('PlayerController', 'ChangeStateRemote'): 'Combat/Building/PlacingProps mode switch',
    ('PlayerController', 'ChangeColorRPC'): 'player colour index (float)',
    ('PlayerHealth', 'PlayerDown'): 'owner sends when downed (revive modes)',
    ('PlayerHealth', 'TakeRestorativeHit'): 'heal. Overload A (6 args) = healing weapon hit computed per client from weapon stats; overload B (4 args) = flat heal/regen with restorationID',
    ('PlayerHealth', 'TakeHit'): 'damage. 6 overloads picked by arg list: (1) weapon hit with explicit damage int, from shooter; (2) trap/zone-style by source id and level; (3) fall damage (sender must be owner); (4) env damage Storm/Bleed (sender must be owner); (5) ability damage by attackerID+abilityID. Every client applies it to its replica of the victim health; only the victim owner decides down/death',
    ('PlayerRevive', 'ToggleRevivingAnimation'): 'reviver animation flag',
    ('PlayerRevive', 'ChannelReviveRemote'): 'sent to the downed player view: being revived yes/no',
    ('PlayerRevive', 'PlayerRevivedRemote'): 'revive completed',
    ('PlayerSkinManager', 'ChangeSkinsRPC'): 'AllBuffered: skin id applied on spawn, replayed to late joiners',
    ('PlayersManager', 'PlayerDiedRemote'): 'AllViaServer so every client sees the same ordering of deaths; carries killer, weapon id, headshot',
    ('PumpkinBallGameManager', 'PlayerLeftBoundaries'): 'client -> master',
    ('PumpkinBallGameManager', 'OnDroppingBall'): 'ball dropped by player id',
    ('PumpkinBallGameManager', 'UpdateScore'): 'score increment',
    ('SnowballBehaviour', 'SnowballTakeHitRPC'): 'projectile-like prop damage by attackerId string',
    ('SnowballBehaviour', 'CollideSnowballRPC'): 'explode at point',
    ('SupplyCrate', 'OpenCrateRemote'): 'supply crate opened (isBot); sender actor recorded; master spawns the drops',
    ('Trap', 'ShowDamage'): 'trap hit visual',
    ('WeaponsController', 'SwapWeaponSlotsRPC'): 'hotbar swap',
    ('WeaponsController', 'FireWeaponRemote'): 'fire. Overload 1 (aimPoint, isAiming, fireCount, weaponIndex) for hitscan; overload 2 adds fireOrigin + playerVelocity for projectile weapons. Every client replays the shot locally; only the shooter converts hits to TakeHit/HitBuilding RPCs',
    ('WeaponsController', 'OnHitRemote'): 'melee hit effects (point, normal, hit type byte, layer byte, headshot)',
    ('WeaponsController', 'ToggleAimingRemote'): 'ADS flag',
    ('WeaponsController', 'DropWeaponRemote'): 'drop weapon (id, slot, position, direction); master creates the pickupable',
    ('WeaponsController', 'RemoveWeaponRemote'): 'remove weapon from slot (2 overloads); only called as a local method, no .RPC() call site found',
    ('WeaponsController', 'SwitchWeaponRemote'): 'equip weapon id in slot',
    ('WeaponsController', 'TriggerChannelAnimation'): 'animator trigger name',
    ('WeaponsController', 'ToggleReloadRemote'): 'reload start/stop with ammo counts',
    ('ZombiesModeManager', 'CallNextWaveRemote'): 'zombies: next wave number + start time (PhotonNetwork.Time based)',
    ('BattleRoyaleBotController', 'SetTargetPlayerRemote'): 'bot target player id (master -> others)',
    ('BotAttacking', 'SetAttackingStateRPC'): 'bot run/strafe attack state',
    ('BotsManager', 'OnMatchmakingFinishedSync'): 'in-game matchmaking finished marker for bots',
    ('BotStateMachine', 'SetStateRPC'): 'bot FSM state (WaitingPlatform/Landing/Wandering/Attacking)',
    ('BotWandering', 'TrySetNextNodePathRemote'): 'bot nav path nodes (Vector3[]) master -> others',
    ('ExplosionSpawner', 'SpawnExplosionRPC'): 'explosion with custom type ExplosionData (code 88); damage resolved by affected-player owners and master for non-players',
    ('BarrierShockwaveBehaviour', 'BarrierShockwaveHitRPC'): 'ability prop damage',
    ('DragonsGraspBehaviour', 'DragonsGraspHitRPC'): 'ability hit on playerHitID',
    ('PlayerAbilities', 'CancelActiveAbilityRPC'): 'slot index',
    ('PlayerAbilities', 'PerformActiveAbilityRPC'): 'slot index',
    ('RoyalDecreeSoldier', 'RoyalDecreeSetTargetRPC'): 'soldier target player id (-1 none)',
    ('RoyalDecreeSoldier', 'RoyalDecreeTakeHitRPC'): 'damage to soldier',
    ('RoyalDecreeSoldier', 'DestroyRoyalDecreeRPC'): 'despawn soldier',
    ('ShadowCloneController', 'HitShadowCloneRPC'): 'damage to decoy',
    ('LOLBallFieldBall', 'PickUpBallRPC'): 'AllViaServer; ball holder becomes sender; ownership of ball view is then transferred (TransferOwnership)',
    ('LOLBallManager', 'GoalMadeRPC'): 'AllViaServer goal for Teams.Team (byte enum)',
    ('DestructibleProp', 'HitDestructiblePropRPC'): 'damage to prop',
    ('ProjectileManager', 'SpawnWeaponProjectileRPC'): 'projectile spawned on every client; projectileID = f(sourceID, weaponID, SentServerTime)',
    ('ProjectileManager', 'SpawnAbilityProjectileRPC'): 'same for ability projectiles',
    ('ProjectileManager', 'DespawnProjectileRPC'): 'despawn by id',
    ('ProjectileManager', 'ProjectileCollisionRPC'): 'owner -> Others: where/what a projectile hit (hitID + idType)',
    ('ProjectileManager', 'ProjectileEventRPC'): 'custom event data (HomingProjectileLockOnEvent, custom type 76)',
}
TARGET_CODES = {'All': 0, 'Others': 1, 'MasterClient': 2, 'AllBuffered': 3, 'OthersBuffered': 4, 'AllViaServer': 5, 'AllBufferedViaServer': 6}


def split_args(text):
    """Return top-level argument list of a call whose text starts right after '(' ."""
    args, depth, cur = [], 0, ''
    for ch in text:
        if ch in '([{':
            depth += 1
        elif ch in ')]}':
            if depth == 0:
                break
            depth -= 1
        if ch == ',' and depth == 0:
            args.append(cur.strip())
            cur = ''
        else:
            cur += ch
    if cur.strip():
        args.append(cur.strip())
    return args


RENAME = {'ItemSpawnInfo': 'SupplyCrate', 'Wave': 'ZombiesModeManager'}  # nested/last-declared class in the same file
defs = list(csv.DictReader(open(os.path.join(out, 'rpcs_defs_raw.csv'), encoding='utf-8')))
for d in defs:
    d['class'] = RENAME.get(d['class'], d['class'])
calls = list(csv.DictReader(open(os.path.join(out, 'rpc_callsites_raw.csv'), encoding='utf-8')))
parsed = []
for c in calls:
    a = split_args(c['call_text'])
    if not a:
        continue
    name = a[0].strip('"')
    tgt = a[1] if len(a) > 1 else ''
    parsed.append({'name': name, 'target': tgt, 'nargs': max(len(a) - 2, 0), 'site': f"{c['file']}:{c['line']}", 'cls': c['class']})

# TakeHit/TakeRestorativeHit overloads share arg counts: call sites assigned by reading the argument lists
MANUAL = {
    ('TakeHit', 'int damagerId, string damageSourceID, int weaponLevel'): ['PlayerController.cs:641'],
    ('TakeHit', 'string damageSourceID, int weaponLevel, Vector3? damagerPos, int creatorId'): ['Trap.cs:175 (3 args incl. WeaponType enum; matches no overload: legacy/dead path)'],
    ('TakeHit', 'int damage, Vector3? damagerPos, int damagerId, bool pierceArmor'): ['PlayerHealth.cs:418', 'Tutorial/DecreasePlayerHealth.cs:48'],
    ('TakeHit', 'string damageSourceID, int damage, DamagerType damagerType'): ['PlayerController.cs:647', 'PlayerHealth.cs:358', 'ZoneCircle.cs:488'],
    ('TakeHit', 'int attackerID, string abilityID, int damage'): ['PlayerController.cs:652'],
    ('TakeRestorativeHit', 'int healerId, string healingSourceID, int weaponLevel'): ['PlayerController.cs:637'],
    ('TakeRestorativeHit', 'int healerId, string healingSourceID, int healAmount'): ['PlayerHealth.cs:582'],
}
rows = []
for d in defs:
    plist = [p for p in re.split(r',\s*(?![^<>]*>)', d['args']) if p.strip()]
    n_net = len([p for p in plist if 'PhotonMessageInfo' not in p])
    n_opt = len([p for p in plist if '=' in p])
    cands = [p for p in parsed if p['name'] == d['method']]
    same = [p for p in cands if n_net - n_opt <= p['nargs'] <= n_net]
    use = same if same and len(same) != len(cands) else cands
    if len([x for x in defs if x['method'] == d['method']]) > 1:
        use = same
    targets = sorted({p['target'].replace('RpcTarget.', '') for p in use})
    sites = sorted({p['site'] for p in use})
    for (m, pref), sl in MANUAL.items():
        if d['method'] == m and d['args'].startswith(pref):
            sites = sl
            targets = ['All']
    if d['method'] in ('PartyStartGamePrivate', 'PartyStartGameMultiplayer'):
        sites = ['PartyRoomConnector.cs:77', 'PartyRoomConnector.cs:82 (method name chosen at runtime)']
        targets = ['AllBuffered (Unity matchmaker off)', 'All (Unity matchmaker on)']
    if d['method'] == 'ExecuteGenericRemote':
        targets = ['caller-supplied RpcTarget']
    idx = rpc_list.index(d['method']) if d['method'] in rpc_list else -1
    rows.append([d['class'], d['method'], d['args'], '|'.join(targets) if targets else '(no direct caller found)',
                 ';'.join(sites), f"{d['file']}:{d['line']}", HOST.get(d['class'], '?'), idx,
                 NOTES.get((d['class'], d['method']), ''), d['file']])
with open(os.path.join(out, 'rpcs.csv'), 'w', newline='', encoding='utf-8') as fh:
    w = csv.writer(fh)
    w.writerow(['class', 'method', 'args', 'rpc_target', 'caller_sites_file:line', 'defined_file:line', 'photon_view_host',
                'rpclist_index_in_PhotonServerSettings', 'notes', 'source_path'])
    w.writerows(rows)
missing = [r for r in rpc_list if r not in {d['method'] for d in defs}]
open(os.path.join(out, 'rpclist_not_defined_in_game.txt'), 'w').write('\n'.join(missing) + '\n')
nolist = sorted({d['method'] for d in defs if d['method'] not in rpc_list})
open(os.path.join(out, 'rpcs_not_in_rpclist.txt'), 'w').write('\n'.join(nolist) + '\n')
print(len(rows), 'rows;', len(rpc_list), 'in RpcList;', len(missing), 'listed-not-defined;', len(nolist), 'defined-not-listed')
