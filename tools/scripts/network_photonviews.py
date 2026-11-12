"""network area: list every Photon view component (PhotonView + observed components) in the exported prefabs.
Usage: python network_photonviews.py <ExportedProject/Assets dir> <script_guids.csv> <out csv>
Streams each YAML file; resolves m_Script {fileID,guid} through script_guids.csv.
"""
import csv, os, re, sys

assets, guids_csv, out_csv = sys.argv[1:4]
cls = {}
for r in csv.DictReader(open(guids_csv, encoding='utf-8')):
    cls[(r['guid'], r['file_id'])] = r['class']
SYNC = {0: 'Off', 1: 'ReliableDeltaCompressed', 2: 'Unreliable', 3: 'UnreliableOnChange'}
OWN = {0: 'Fixed', 1: 'Request', 2: 'Takeover'}
doc_re = re.compile(r'^--- !u!(\d+) &(-?\d+)')
scr_re = re.compile(r'm_Script: \{fileID: (-?\d+), guid: (\w+)')


def parse(path):
    docs = {}
    cur = None
    for ln in open(path, encoding='utf-8', errors='replace'):
        m = doc_re.match(ln)
        if m:
            cur = {'type': int(m.group(1)), 'lines': []}
            docs[m.group(2)] = cur
        elif cur is not None:
            cur['lines'].append(ln.rstrip('\n'))
    return docs


def field(lines, key):
    for ln in lines:
        s = ln.strip()
        if s.startswith(key + ':'):
            return s.split(':', 1)[1].strip()
    return ''


rows = []
for dp, _, fs in os.walk(assets):
    for f in fs:
        if not f.endswith('.prefab'):
            continue
        p = os.path.join(dp, f)
        if os.path.getsize(p) > 60_000_000:
            continue
        txt = open(p, encoding='utf-8', errors='replace').read()
        if '7033f03d09d1bd0032d912463ac99743' not in txt:
            continue
        docs = parse(p)
        gos = {k: field(v['lines'], 'm_Name') for k, v in docs.items() if v['type'] == 1}
        scripts = {}
        for k, v in docs.items():
            if v['type'] == 114:
                m = scr_re.search('\n'.join(v['lines'][:12]))
                if m:
                    scripts[k] = cls.get((m.group(2), m.group(1)), 'guid:' + m.group(2)[:8] + '/' + m.group(1))
        for k, v in docs.items():
            if v['type'] == 114 and scripts.get(k) == 'Photon.Pun.PhotonView':
                L = v['lines']
                go = gos.get(field(L, 'm_GameObject').replace('{fileID: ', '').replace('}', ''), '?')
                obs = []
                grab = False
                for ln in L:
                    if ln.strip().startswith('ObservedComponents:'):
                        grab = True
                        continue
                    if grab:
                        m2 = re.search(r'fileID: (-?\d+)', ln)
                        if ln.strip().startswith('-') and m2:
                            obs.append(scripts.get(m2.group(1), 'fileID:' + m2.group(1)))
                        else:
                            grab = False
                rows.append([os.path.relpath(p, assets).replace('\\', '/'), go,
                             SYNC.get(int(field(L, 'Synchronization') or 0), '?'),
                             OWN.get(int(field(L, 'OwnershipTransfer') or 0), '?'),
                             field(L, 'Group'), field(L, 'observableSearch'), field(L, 'sceneViewId'),
                             ';'.join(obs)])
with open(out_csv, 'w', newline='', encoding='utf-8') as fh:
    w = csv.writer(fh)
    w.writerow(['source_prefab', 'gameobject', 'synchronization', 'ownership_transfer', 'group', 'observable_search', 'scene_view_id', 'observed_components'])
    w.writerows(sorted(rows))
print(len(rows), 'PhotonView components')
