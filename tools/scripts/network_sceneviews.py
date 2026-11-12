"""network area: list PhotonView components that live inside scenes (scene views), with observed classes.
Usage: python network_sceneviews.py <ExportedProject/Assets dir> <script_guids.csv> <out csv>
Streams every .unity file once; resolves scripts through script_guids.csv. Read-only.
"""
import csv, os, re, sys

assets, guids_csv, out_csv = sys.argv[1:4]
cls = {}
for r in csv.DictReader(open(guids_csv, encoding='utf-8')):
    cls[(r['guid'], r['file_id'])] = r['class']
SYNC = {0: 'Off', 1: 'ReliableDeltaCompressed', 2: 'Unreliable', 3: 'UnreliableOnChange'}
OWN = {0: 'Fixed', 1: 'Request', 2: 'Takeover'}
hdr = re.compile(r'^--- !u!(\d+) &(-?\d+)')
scr = re.compile(r'm_Script: \{fileID: (-?\d+), guid: (\w+)')
fid_re = re.compile(r'fileID: (-?\d+)')
rows = []
for dp, _, fs in os.walk(os.path.join(assets, 'Scenes')):
    for f in sorted(fs):
        if not f.endswith('.unity'):
            continue
        p = os.path.join(dp, f)
        rel = os.path.relpath(p, os.path.join(assets, 'Scenes')).replace('\\', '/')
        names, klass, views = {}, {}, {}
        typ = fid = None
        view = None
        grab = False
        with open(p, encoding='utf-8', errors='replace') as fh:
            for ln in fh:
                m = hdr.match(ln)
                if m:
                    typ, fid = int(m.group(1)), m.group(2)
                    grab = False
                    continue
                if typ == 1 and ln.startswith('  m_Name:'):
                    names[fid] = ln[9:].strip()
                elif typ == 114:
                    if ln.startswith('  m_GameObject:'):
                        m2 = fid_re.search(ln)
                        if m2:
                            views.setdefault(fid, {})['go'] = m2.group(1)
                    s = scr.search(ln)
                    if s:
                        c = cls.get((s.group(2), s.group(1)), '?')
                        klass[fid] = c
                        if c == 'Photon.Pun.PhotonView':
                            views.setdefault(fid, {})['view'] = True
                    if fid in views and views[fid].get('view'):
                        t = ln.strip()
                        if t.startswith('Synchronization:'):
                            views[fid]['sync'] = SYNC.get(int(t.split(':')[1]), '?')
                        elif t.startswith('OwnershipTransfer:'):
                            views[fid]['own'] = OWN.get(int(t.split(':')[1]), '?')
                        elif t.startswith('sceneViewId:'):
                            views[fid]['svid'] = t.split(':')[1].strip()
                        elif t.startswith('ObservedComponents:'):
                            grab = True
                            views[fid]['obs'] = []
                            continue
                        elif grab:
                            m3 = fid_re.search(t)
                            if t.startswith('-') and m3:
                                views[fid]['obs'].append(m3.group(1))
                            else:
                                grab = False
        for k, v in views.items():
            if v.get('view'):
                rows.append([rel, names.get(v.get('go', ''), '?'), v.get('sync', ''), v.get('own', ''), v.get('svid', ''),
                             ';'.join(klass.get(o, 'fileID:' + o) for o in v.get('obs', []))])
        print(rel, len(views), flush=True)
with open(out_csv, 'w', newline='', encoding='utf-8') as fh:
    w = csv.writer(fh)
    w.writerow(['source_scene', 'gameobject', 'synchronization', 'ownership_transfer', 'scene_view_id', 'observed_components'])
    w.writerows(rows)
print(len(rows), 'scene PhotonViews')
