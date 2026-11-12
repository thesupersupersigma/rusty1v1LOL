#!/usr/bin/env python3
"""backend area: find credential-like values in the original game files and write them ONLY to
ignored/re/backend/secrets_not_committed.md (gitignored). This script contains no secrets; it reads them at run time.
Never paste the output into docs/.
"""
import json, os, re
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
DEC = os.path.join(ROOT, 'ignored', 'decompiled')
EXP = os.path.join(ROOT, 'ignored', 'ripped', 'unity', 'AssetRipper_export_20261111_234728', 'ExportedProject', 'Assets')
INST = os.path.join(ROOT, 'ignored', '1v1.LOL', '1v1_LOL_Data')
OUT = os.path.join(ROOT, 'ignored', 're', 'backend', 'secrets_not_committed.md')

out = ['# SECRETS - NOT COMMITTED', '',
       'Written by tools/scripts/backend_secrets_scan.py. Lives under ignored/ (gitignored). Do not copy into docs/ or commit.', '']

def sec(title): out.extend(['', '## ' + title, ''])

# 1. google-services-desktop.json
p = os.path.join(INST, 'StreamingAssets', 'google-services-desktop.json')
sec('Firebase client config (StreamingAssets/google-services-desktop.json)')
d = json.load(open(p, encoding='utf8'))
def walk(o, path=''):
    if isinstance(o, dict):
        for k, v in o.items(): walk(v, path + '/' + k)
    elif isinstance(o, list):
        for i, v in enumerate(o): walk(v, '%s[%d]' % (path, i))
    else:
        out.append('- `%s` = `%s`' % (path, o))
walk(d)

# 2. literals in decompiled game code
sec('Credential-like literals in DEC/1v1 (file:line: value)')
pats = [r'"[0-9]{8,}-[a-z0-9]+\.apps\.googleusercontent\.com"', r'"GOCSPX-[^"]+"', r'"AIza[0-9A-Za-z_-]{30,}"',
        r'"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}"']
for dp, dn, fn in os.walk(os.path.join(DEC, '1v1')):
    for f in fn:
        if not f.endswith('.cs'): continue
        fp = os.path.join(dp, f)
        for i, ln in enumerate(open(fp, encoding='utf8', errors='replace'), 1):
            for pt in pats:
                for m in re.finditer(pt, ln):
                    out.append('- `%s:%d` %s' % (os.path.relpath(fp, os.path.join(DEC, '1v1')).replace(os.sep, '/'), i, m.group(0)))
for dp, dn, fn in os.walk(os.path.join(DEC, '1v1')):
    for f in fn:
        if f == 'DiscordManager.cs':
            for ln in open(os.path.join(dp, f), encoding='utf8', errors='replace'):
                if '_clientId' in ln and '=' in ln: out.append('- DiscordManager: `%s`' % ln.strip())

# 2b. hard-coded HTTP auth headers (Twitch Client-ID / Bearer token etc.)
sec('Hard-coded HTTP credentials (Client-ID / Bearer literals)')
for dp, dn, fn in os.walk(os.path.join(DEC, '1v1')):
    for f in fn:
        if not f.endswith('.cs'): continue
        fp = os.path.join(dp, f)
        for i, ln in enumerate(open(fp, encoding='utf8', errors='replace'), 1):
            if re.search(r'"Client-ID"|"Bearer [A-Za-z0-9]{16,}"', ln):
                out.append('- `%s:%d` %s' % (os.path.relpath(fp, os.path.join(DEC, '1v1')).replace(os.sep, '/'), i, ln.strip()))

# 3. Resources assets
sec('Photon / Facebook / AppLovin / TheBox / Unity Services assets')
res = os.path.join(EXP, 'Resources')
for name, keys in [('PhotonServerSettings.asset', ('AppIdRealtime', 'AppIdFusion', 'AppIdChat', 'AppIdVoice', 'AppVersion')),
                   ('FacebookSettings.asset', ('clientTokens', 'appIds', '- ')),
                   ('AppLovinSettings.asset', ('SdkKey', 'sdkKey', 'Key', 'key')),
                   ('Configurations.asset', ('ApplicationToken', 'TenantId'))]:
    fp = os.path.join(res, name)
    if not os.path.exists(fp): continue
    out.append('### %s' % name)
    for ln in open(fp, encoding='utf8', errors='replace'):
        s = ln.strip()
        if any(s.startswith(k) for k in keys) and ':' in s or (name == 'FacebookSettings.asset' and re.match(r'- [0-9a-f]{10,}', s)):
            out.append('- `%s`' % s)
fp = os.path.join(INST, 'StreamingAssets', 'UnityServicesProjectConfiguration.json')
if os.path.exists(fp):
    out.append('### StreamingAssets/UnityServicesProjectConfiguration.json')
    out.append('```json'); out.append(open(fp, encoding='utf8').read().strip()); out.append('```')

# 4. Unity matchmaker project id
sec('Unity Gaming Services matchmaker (MatchmakerApi.cs)')
fp = os.path.join(DEC, '1v1', 'Justplay', 'Matchmaking', 'MatchmakerApi.cs')
for ln in open(fp, encoding='utf8'):
    if 'PROJECT_ID =' in ln: out.append('- `%s`' % ln.strip())

# 5. any other long opaque literal (possible keys): list only, for manual review
sec('Other long opaque string literals (review manually; may be hashes, not secrets)')
seen = 0
rx = re.compile(r'"([A-Za-z0-9+/_=-]{32,})"')
for dp, dn, fn in os.walk(os.path.join(DEC, '1v1')):
    for f in fn:
        if not f.endswith('.cs'): continue
        fp = os.path.join(dp, f)
        for i, ln in enumerate(open(fp, encoding='utf8', errors='replace'), 1):
            if 'http' in ln: continue
            for m in rx.finditer(ln):
                v = m.group(1)
                if re.fullmatch(r'[A-Za-z]+', v) or v.count('_') > 3: continue
                out.append('- `%s:%d` `%s`' % (os.path.relpath(fp, os.path.join(DEC, '1v1')).replace(os.sep, '/'), i, v[:80]))
                seen += 1
out.append('')
out.append('(%d candidates)' % seen)
os.makedirs(os.path.dirname(OUT), exist_ok=True)
open(OUT, 'w', encoding='utf8').write('\n'.join(out) + '\n')
print('wrote', OUT, len(out), 'lines')
