#!/usr/bin/env python3
"""backend area: extract the Cloud Functions HTTP surface from the decompiled client.

Reads ApiUrls.cs (path constants) and FirebaseAPI.cs (callers) under
ignored/decompiled/1v1 and writes ignored/re/backend/endpoints_firebaseapi.csv.
Run:  python tools/scripts/backend_endpoints.py
No decompiled code is stored in this script; it only parses the files at run time.
"""
import csv, os, re, sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
DEC = os.path.join(ROOT, 'ignored', 'decompiled', '1v1')
OUT = os.path.join(ROOT, 'ignored', 're', 'backend')
os.makedirs(OUT, exist_ok=True)

api_urls = open(os.path.join(DEC, 'ApiUrls.cs'), encoding='utf8').read()
paths = set(re.findall(r'const string \w+ = "([A-Za-z0-9/]+)";', api_urls))
paths = {p for p in paths if '/' in p or p in ('analytics', 'player', 'userSettings')}

src_path = os.path.join(DEC, 'FirebaseAPI.cs')
lines = open(src_path, encoding='utf8').read().split('\n')

cls_re = re.compile(r'^\t(?:public |internal |private )?(?:static )?class (\w+)')
m_re = re.compile(r'^\t(?:\t)?(?:public|private|internal) static (?:async )?(.+?) (\w+)(?:<[^>]*>)?\(')

methods = []  # (cls, name, ret, start_line, end_line)
cur_cls = 'FirebaseAPI'
starts = []
for i, ln in enumerate(lines):
    mc = cls_re.match(ln)
    if mc:
        cur_cls = mc.group(1)
        continue
    mm = re.match(r'^(\t{1,2})(?:public|private|internal) static (?:async )?(.+?) (\w+)(?:<[^>]*>)?\(', ln)
    if mm:
        indent = len(mm.group(1))
        cls = 'FirebaseAPI' if indent == 1 else cur_cls
        starts.append((cls, mm.group(3), mm.group(2), i))
for k, (cls, name, ret, s) in enumerate(starts):
    e = starts[k + 1][3] if k + 1 < len(starts) else len(lines)
    methods.append((cls, name, ret, s, e))

rows = []
for cls, name, ret, s, e in methods:
    body = '\n'.join(lines[s:e])
    urls = []
    for p in sorted(paths, key=len, reverse=True):
        if '"%s"' % p in body and not any(p in u and p != u for u in urls):
            urls.append(p)
    if not urls:
        continue
    verb = set()
    if 'SendGetRequest' in body or 'ApiHelper.Method.Get' in body: verb.add('GET')
    if 'SendPostRequest' in body or 'ApiHelper.Method.Post' in body: verb.add('POST')
    if 'SendDeleteRequest' in body or 'ApiHelper.Method.Delete' in body: verb.add('DELETE')
    kq, kf = [], []
    for k2 in re.findall(r'AddQueryParam\("(\w+)"', body):
        if k2 not in kq: kq.append(k2)
    for k2 in re.findall(r'AddToFormBody\("(\w+)"', body):
        if k2 not in kf: kf.append(k2)
    for k2 in re.findall(r'\{\s*"(\w+)",\s', body):  # dictionary initialisers passed to SendRequestAuthenticated
        if k2 in paths or k2 in kq or k2 in kf: continue
        (kq if verb == {'GET'} else kf).append(k2)
    keys = (['query:' + ','.join(kq)] if kq else []) + (['form:' + ','.join(kf)] if kf else [])
    resp = ''
    mr = re.search(r'Send(?:Get|Post|Delete)Request<(.+?)>\(|SendRequestAuthenticated<(.+?)>\(|\.SendRequest<(.+?)>\(', body)
    if mr:
        resp = next(g for g in mr.groups() if g)
    auth = 'auth-token' if ('CreateRequestWithAuth' in body or 'SendRequestAuthenticated' in body) else 'none'
    for u in urls:
        rows.append({
            'method': '/'.join(sorted(verb)) or '?',
            'url_pattern': '{BaseServerUrl}v4720_' + u,
            'request_type': ' '.join(keys) if keys else '(none)',
            'response_type': resp or ret,
            'auth': auth,
            'caller': '%s.%s:FirebaseAPI.cs:%d' % (cls, name, s + 1),
        })

# ---- external call sites of FirebaseAPI.<Class>.<Method>( ... ) in the rest of the game code ----
calls = {}
for root in ('1v1', 'Assembly-CSharp', '1v1.DevSettings'):
    base = os.path.join(ROOT, 'ignored', 'decompiled', root)
    for dp, dn, fn in os.walk(base):
        for f in fn:
            if not f.endswith('.cs'): continue
            p = os.path.join(dp, f)
            rp = os.path.relpath(p, base).replace(os.sep, '/')
            if rp == 'FirebaseAPI.cs': continue
            for i, ln in enumerate(open(p, encoding='utf8', errors='replace'), 1):
                for m in re.finditer(r'FirebaseAPI\.(?:(\w+)\.)?(\w+)\(', ln):
                    key = '%s.%s' % (m.group(1) or 'FirebaseAPI', m.group(2))
                    calls.setdefault(key, []).append('%s:%d' % (rp, i))

# DailySpins.ConsumeDailySpin/ConsumeRv call a private helper; patch verb/response
for r in rows:
    if r['method'] == '?':
        r['method'] = 'POST'; r['response_type'] = 'DailySpinResults'; r['auth'] = 'auth-token'

# critical-path classification, traced by hand in docs/map/backend.md section 5/6
CRIT_A = {  # needed to get the ORIGINAL Unity client from launch to the main menu
    'remoteConfig/fetch': 'y(A)', 'player/getRegionInfo': 'y(A)', 'player/login': 'y(A)', 'userSettings/time': 'y(A)',
    'battlePass/getActivePassConfig': 'soft(A)', 'albums/getActiveAlbumConfig': 'soft(A)', 'progressionEvents/getActiveEventConfig': 'soft(A)',
    'player/guestLogin': 'n', 'auth/userId': 'soft(A)',
}
CRIT_B = {  # extra for an online match
    'player': 'y(B)', 'player/updateProgressAndStats': 'y(B)', 'rating/updateMMR': 'soft(B)', 'rating/guestMMR': 'soft(B)',
    'lootBox/earnEndOfMatchRewards': 'soft(B)', 'challenges/updateChallengesProgress': 'soft(B)', 'battlePass/boostXPGain': 'soft(B)',
    'player/boostBattlePassRewards': 'soft(B)', 'reports/autoReportUser': 'n', 'challenges/getChallengesData': 'soft(A)',
    'challenges/getUserChallenges': 'soft(A)', 'leaderboards/getLeaderboardsData': 'soft(A)',
}
for r in rows:
    path = r['url_pattern'].split('v4720_')[1]
    r['on_critical_path'] = CRIT_A.get(path) or CRIT_B.get(path) or 'n'
    sites = []
    for k in set(c.split(':')[0] for c in [r['caller']]):
        pass
    meth = r['caller'].split(':')[0]  # Class.Method
    cs = calls.get(meth, [])
    r['external_callers'] = ';'.join(cs[:6]) + ('...+%d' % (len(cs) - 6) if len(cs) > 6 else '')

extra = [  # non-FirebaseAPI traffic, each verified in the decompiled source named in 'caller'
    ('POST', 'https://matchmaker.services.api.unity.com/v2/tickets', 'MatchmakerTicket json', 'MatchmakerTicketResponse', 'Bearer idToken', 'MatchmakerApi.CreateTicket:Justplay/Matchmaking/MatchmakerApi.cs:84', 'n (only if matchmaker_settings.UnityMatchmakerEnabled)', 'Justplay/Matchmaking/Matchmaker.cs'),
    ('GET', 'https://matchmaker.services.api.unity.com/v2/tickets/status?id=', '-', 'MatchmakerTicketStatus{status,message,ip,port,matchId}', 'Bearer idToken', 'MatchmakerApi.CheckTicketStatus:Justplay/Matchmaking/MatchmakerApi.cs:96', 'n', 'Justplay/Matchmaking/Matchmaker.cs'),
    ('DELETE', 'https://matchmaker.services.api.unity.com/v2/tickets?id=', '-', 'object', 'Bearer idToken', 'MatchmakerApi.CancelTicket:Justplay/Matchmaking/MatchmakerApi.cs:108', 'n', 'Justplay/Matchmaking/Matchmaker.cs'),
    ('POST', 'https://player-auth.services.api.unity.com/v1/authentication/anonymous', 'header ProjectId', 'MatchmakerAuthResponse{userId,idToken,sessionToken,expiresIn}', 'none', 'MatchmakerApi.Authenticate:Justplay/Matchmaking/MatchmakerApi.cs:36', 'n', 'Justplay/Matchmaking/Matchmaker.cs'),
    ('POST', 'https://player-auth.services.api.unity.com/v1/authentication/session-token', 'json {sessionToken}', 'MatchmakerAuthResponse', 'none', 'MatchmakerApi.Authenticate:Justplay/Matchmaking/MatchmakerApi.cs:36', 'n', ''),
    ('POST', 'https://accounts.google.com/o/oauth2/v2/auth (browser) + https://www.googleapis.com/oauth2/v4/token', 'PKCE code exchange', 'id_token', 'none', 'PCToGoogleLoginPerformer.Login:Justplay/Auth/PC/PCToGoogleLoginPerformer.cs', 'n (optional Google link)', ''),
    ('POST', 'https://identitytoolkit.googleapis.com/v1/accounts:signInWithIdp', 'json {requestUri,postBody,returnIdpCredential,returnSecureToken}', 'idToken,refreshToken', 'api key query', 'PCToGoogleLoginPerformer.ObtainFirebaseIdToken', 'n', ''),
    ('POST', 'https://securetoken.googleapis.com/v1/token', 'form {grant_type=refresh_token,refresh_token}', 'id_token,refresh_token', 'api key query', 'PCToGoogleLoginPerformer.RefreshIdToken', 'n', ''),
    ('GET', 'https://justplay-cdn.playtika.com/justbuild/1v1Assets/StandaloneWindows64/Prod/4.713/catalog_*.hash', 'Addressables CheckForCatalogUpdates', 'text hash', 'none', 'AddressablesHandler.RefreshCatalogs:Justplay/Addressables/AddressablesHandler.cs:164 (URL from aa/settings.json)', 'y(A)', ''),
    ('GET', 'https://onevone.psf.playtika.com/ (TheBox gateway: login-service, external-user-registration-service, popups-service, bonus-frontend, assets-service, event streams)', 'see docs/map/backend.md section 8', 'varies', 'Playtika tokens', 'PsfLightManager.InitializeBox:Justplay/PsfLight/PsfLightManager.cs', 'n', ''),
    ('GET', 'https://api.twitch.tv/helix/streams , /helix/users?id=', 'Twitch', 'json', 'Twitch', 'TwitchStreams.cs', 'n', ''),
    ('GET', '{runtime image URLs from remote config}', 'sprite/texture download + disk cache', 'Texture2D/Sprite', 'none', 'NetworkService.GetFile:Network/NetworkService/NetworkService.cs:67', 'n', ''),
    ('GET', 'https://*.digitaloceanspaces.com/justbuild/1v1Files/{Gacha,Champions}/*.csv', 'balance sheets', 'csv', 'none', 'WeaponStatsDatabase.UpdateBRBalanceData etc (editor/test-mode/dev-menu only)', 'n', ''),
]
for r in rows:
    if r['url_pattern'].endswith('v4720_auth/userId'):
        r['url_pattern'] = '{BaseServerUrl}auth/userId  (NO v4720_ prefix: GetServerUrl(addVersion:false))'
final = []
for r in rows:
    final.append([r['method'], r['url_pattern'], r['request_type'], r['response_type'], r['auth'], r['caller'], r['on_critical_path'], r['external_callers']])
for e in extra:
    final.append([e[0], e[1], e[2], e[3], e[4], e[5], e[6], e[7]])
with open(os.path.join(OUT, 'endpoints.csv'), 'w', newline='', encoding='utf8') as f:
    w = csv.writer(f)
    w.writerow(['method', 'url_pattern', 'request_type', 'response_type', 'auth', 'caller_class_file_line', 'on_critical_path', 'other_call_sites_file_line'])
    w.writerows(final)
print(len(rows), 'rows;', len({r['url_pattern'] for r in rows}), 'distinct urls;', len(paths), 'path consts')
used = {r['url_pattern'].split('v4720_')[1] for r in rows}
print('consts never used inside FirebaseAPI.cs:', sorted(paths - used))
