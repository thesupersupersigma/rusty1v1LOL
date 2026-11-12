#!/usr/bin/env python3
"""backend area: generate a structurally complete stub for GET remoteConfig/fetch.

For each of the 26 config keys (see backend_remote_config.py) it builds
  { "<Key>": "<json string of {Configs:{default:<skeleton>}}>", "<IdKey>": "default", ... }
where the skeleton has every field present: collections empty ([] / {}), numbers 0, bools false,
strings "", enums = first member name, nested classes expanded (depth <= 4). OVERRIDES hold the few values
that are not just empty. Output: ignored/re/backend/stubs/remote_config_stub.json (+ _pretty.json).
This is a null-safety skeleton, not original data. Values the real server returns are unknown (inferred).
"""
import json, os, re, sys
here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, here)
sys.argv = [sys.argv[0]]
import backend_schema as S  # parses the decompiled model classes (also rewrites firestore_schema_tree.md)

ROOT = S.ROOT
OUT = os.path.join(ROOT, 'ignored', 're', 'backend', 'stubs')
os.makedirs(OUT, exist_ok=True)

# ---- handlers: key, id key, data class ----
handlers = []
for p, t in S.text.items():
    m = re.search(r'class (\w+)\s*:\s*AFirebaseSettingsHandler<([\w.]+)>', t)
    if m:
        cp = re.search(r'ConfigParam = "(\w+)"', t).group(1)
        ci = re.search(r'ConfigIDParam = "(\w+)"', t).group(1)
        handlers.append((cp, ci, m.group(2)))
handlers.sort()

NUM = {'int', 'long', 'float', 'double', 'short', 'byte', 'uint', 'ulong', 'decimal'}

def default_for(typ, depth, seen):
    base, args = S.split_generic(typ)
    nullable = typ.strip().endswith('?')
    if base in NUM: return 0
    if base == 'bool': return False
    if base == 'string': return ''
    if base in ('DateTime', 'DateTimeOffset'): return '2000-01-01T00:00:00Z'
    if base == 'TimeSpan': return '00:00:00'
    if base == 'object': return None
    if base in ('List', 'IList', 'IEnumerable', 'HashSet', 'Array', 'IReadOnlyList'): return []
    if base in ('Dictionary', 'IDictionary', 'SortedDictionary'): return {}
    if base in S.defs:
        kind = S.defs[base][1]
        if kind == 'enum':
            vals = S.members(base)
            return vals[0].split('=')[0] if vals else 0
        if nullable: return None
        if base in seen or depth > 4: return None
        return skeleton(base, depth + 1, seen | {base})
    return None

def skeleton(cls, depth=0, seen=frozenset()):
    out = {}
    for jn, typ, init in S.members(cls):
        out[jn] = default_for(typ, depth, seen | {cls})
    hb = re.search(r':\s*(\w+)', S.defs[cls][3])
    if hb and hb.group(1) in S.defs and S.defs[hb.group(1)][1] == 'class' and hb.group(1) not in ('MonoBehaviour', 'ScriptableObject'):
        for jn, typ, init in S.members(hb.group(1)):
            out.setdefault(jn, default_for(typ, depth, seen | {cls}))
    return out

OVERRIDES = {
    # AppInitializer reads HardOfflineTimeout; 0 disables the watchdog (AppInitializer.cs StartOfflineMonitor)
    'Version': {'HardOfflineTimeout': 0, 'PhotonVersion': ''},
    # GameModeHelpers.Init: default_mode empty -> GameProperties.DefaultLocalGameMode (1v1_Clash)
    'GameModesV5': {'default_mode': 'Practice', 'practice_modes': ['Practice', 'AimTrainer', 'WeaponTest'],
                    'max_wait_time_for_players': 30.0, 'min_wait_time_for_players': 15.0},
    # FirebaseCheaterSettingsData.EnablePhotonAuth is dereferenced without a null check (PhotonConnector.cs InitConnection)
    # zeros would make every detector fire at once (occurence counter >= 0), so use "never" thresholds
    'CheaterSettings': {'enable_photon_auth': False,
                        'fast_landing_config': {'min_landing_time': 0},
                        'flying_config': {'max_flying_time': 3600},
                        'excessive_fire_rate': {'error_margin': 1000, 'occurence_count': 1000000},
                        'excessive_ability_usage': {'occurence_count': 1000000},
                        'weapon_mismatch_config': {'occurence_count': 1000000}},
    # FTUE: TutorialType.None marks the tutorial finished (LoadingScreenManager.OnRemoteConfigDataReceived)
    'FTUEConfigV2': {'tutorial_settings': {'TutorialType': 'None'}},
    # Matchmaker.IsEnabled is null-safe but its OnRemoteConfigReceived dereferences MatchmakerSettings
    'GeneralConfigV6': {'matchmaker_settings': {'unity_matchmaker_enabled': False, 'is_region_limited': False, 'matchmaking_regions': []}},
}

stub = {}
for key, idkey, cls in handlers:
    sk = skeleton(cls)
    sk.update(OVERRIDES.get(key, {}))
    stub[key] = json.dumps({'Configs': {'default': sk}}, separators=(',', ':'))
    stub[idkey] = 'default'

with open(os.path.join(OUT, 'remote_config_stub.json'), 'w', encoding='utf8') as f:
    json.dump(stub, f, separators=(',', ':'))
pretty = {k: (json.loads(v) if v.startswith('{') else v) for k, v in stub.items()}
with open(os.path.join(OUT, 'remote_config_stub_pretty.json'), 'w', encoding='utf8') as f:
    json.dump(pretty, f, indent=1)
print(len(handlers), 'keys,', len(json.dumps(stub)), 'bytes')


# ---------------- player/login (ServerUser) stub ----------------
def merge(a, b):
    for k, v in b.items():
        if isinstance(v, dict) and isinstance(a.get(k), dict): merge(a[k], v)
        else: a[k] = v
    return a

user = skeleton('ServerUser')
merge(user, {
    'GeneralData': {
        'ID': 'local-player-0001', 'Nickname': 'Player', 'CreatedAt': '2026-01-01T00:00:00Z',
        'Elo': 1000.0, 'XP': 0, 'SoftCurrency': 0, 'HardCurrency': 1000, 'LoLTokens': 0,
        'Settings': None, 'FriendInviteLink': None,
        # AgeGate.IsUnderage must be non-null or AgeGateManager shows the age popup
        'AgeGate': {'IsUnderage': False, 'GuardianEmail': '', 'GuardianPermissionGranted': [], 'ShouldShowUpdatedPermissionsPopup': False},
        'PrivacySettings': {'PrivacyVersion': 'V2', 'HasSeenTailoredAdsPopup': True, 'HasAcceptedTailoredAds': False},
        'Logins': {'LastLoginTime': 0, 'CurrentLoginTime': 0, 'TotalLogins': 1, 'DailyConsecutiveLogins': 1},
        'OpenskillModel': {'Ranking': 0.0, 'RatingData': {'mu': 25.0, 'sigma': 8.333333}},
    },
    'Equipment': {
        'Equipment': {'lol.1v1.weapons.scar': {'Level': 0}, 'lol.1v1.weapons.pump_shotgun': {'Level': 0}},
        'Loadouts': [{'LoadoutName': '', 'EquippedArmor': [''], 'EquippedWeapons': ['lol.1v1.weapons.scar', 'lol.1v1.weapons.pump_shotgun', ''], 'EquippedBuildsMaterial': ['']}],
        'AvailableLoadouts': 1, 'AvailableArmorSlots': 1, 'AvailableWeaponSlots': 3, 'EquippedLoadout': 0,
    },
    'Skins': {'CharacterSkins': ['lol.1v1.playerskins.pack.quick.default'], 'EquippedCharacterSkin': 'lol.1v1.playerskins.pack.quick.default',
              'OwnedEmotes': [], 'EquippedEmotes': [], 'WeaponSkins': [], 'EquippedChampionSkins': {}, 'EquippedWeaponSkins': []},
    'Champions': {'OwnedChampions': {'lol.1v1.champions.quick': {'Level': 0}}, 'ChampionShards': {}, 'SelectedChampion': 'lol.1v1.champions.quick'},
    'Settings': None,
    'PsfToken': '',
    'DevicePerformanceTier': 0,
})
with open(os.path.join(OUT, 'player_login_stub.json'), 'w', encoding='utf8') as f:
    json.dump(user, f, indent=1)
print('player_login_stub.json written')

# ---------------- follow-up config endpoints + small stubs ----------------
bp = skeleton('FirebaseBattlePassData'); bp['current_season'] = 'defaultSeason'
alb = skeleton('Album'); alb['occurence_id'] = 'defaultAlbum'
ev = skeleton('ProgressionEventData')
small = {
    'battlePass_getActivePassConfig.json': bp,
    'albums_getActiveAlbumConfig.json': alb,
    'progressionEvents_getActiveEventConfig.json': ev,
    'player_getRegionInfo.json': {'Country': 'US', 'Region': 'us', 'IsBlocked': False, 'AgeGateLimit': 0},
    'userSettings_time.json': '2026-11-12T12:00:00.000Z',
}
for fn, obj in small.items():
    with open(os.path.join(OUT, fn), 'w', encoding='utf8') as f:
        json.dump(obj, f, indent=1)
print('small stubs written:', ', '.join(small))
