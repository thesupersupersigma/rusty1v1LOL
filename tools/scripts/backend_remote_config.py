#!/usr/bin/env python3
"""backend area: list the 26 remote-config keys the client reads and the fields of each data class.

Parses DEC/1v1 handler classes (AFirebaseSettingsHandler<T> subclasses) at run time and writes
ignored/re/backend/remote_config.csv and remote_config_fields.csv. No decompiled code is stored here.
"""
import csv, os, re, subprocess
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
DEC = os.path.join(ROOT, 'ignored', 'decompiled', '1v1')
OUT = os.path.join(ROOT, 'ignored', 're', 'backend')

files = []
for dp, dn, fn in os.walk(DEC):
    for f in fn:
        if f.endswith('.cs'):
            files.append(os.path.join(dp, f))
text = {p: open(p, encoding='utf8', errors='replace').read() for p in files}

def rel(p): return os.path.relpath(p, DEC).replace('\\', '/')

class_file = {}
for p, t in text.items():
    for m in re.finditer(r'^(?:public |internal )?(?:sealed |abstract |static )?(?:partial )?(?:class|struct|enum) (\w+)', t, re.M):
        class_file.setdefault(m.group(1), p)

handlers = []
for p, t in text.items():
    m = re.search(r'class (\w+)\s*:\s*AFirebaseSettingsHandler<([\w.]+)>', t)
    if m:
        cp = re.search(r'ConfigParam = "(\w+)"', t)
        ci = re.search(r'ConfigIDParam = "(\w+)"', t)
        handlers.append((m.group(1), m.group(2), cp.group(1), ci.group(1), p, 'override void OnDataDeserialized' in t))

field_re = re.compile(r'^\t(?:public|internal|protected|private)(?: static| readonly| const)* ([\w<>\[\], .?]+?) (\w+)(?: = ([^;{]+))?;', re.M)
prop_re = re.compile(r'^\t(?:public|internal) ([\w<>\[\], .?]+?) (\w+) \{ get; (?:private |protected )?set; \}(?: = ([^;]+);)?', re.M)

def class_fields(name):
    p = class_file.get(name)
    if not p: return None, []
    t = text[p]
    m = re.search(r'^(?:public |internal )?(?:sealed )?(?:partial )?(?:class|struct) %s\b.*?\n\{(.*?)^\}' % re.escape(name), t, re.M | re.S)
    body = m.group(1) if m else t
    out = []
    for mm in re.finditer(r'((?:^\t\[[^\n]+\]\n)*)(^\t(?:public|internal)[^\n;{]*?(?: = [^;\n]+)?(?:;|\s*\{ get; (?:private |protected )?set; \}(?: = [^;\n]+;)?))', body, re.M):
        attrs, decl = mm.group(1), mm.group(2).strip()
        jp = re.search(r'JsonProperty\("([^"]+)"', attrs)
        if '(' in decl.split('=')[0]: continue  # method/ctor
        d = re.match(r'(?:public|internal)(?: static| readonly| const)* ([\w<>\[\], .?]+?) (\w+)(?: = ([^;]+))?(?:;| \{)', decl)
        if not d: continue
        init = d.group(3)
        if init is None:
            m2 = re.search(r'\} = ([^;]+);', decl)
            init = m2.group(1) if m2 else ''
        out.append((d.group(1), d.group(2), jp.group(1) if jp else d.group(2), init.strip()))
    return p, out

consumers = {}
for h, t, cp, ci, hp, ov in handlers:
    c = []
    for p, tx in text.items():
        if ('AFirebaseSettingsHandler<%s>' % t) in tx and p != hp:
            c.append(rel(p))
    consumers[t] = c

os.makedirs(OUT, exist_ok=True)
with open(os.path.join(OUT, 'remote_config.csv'), 'w', newline='', encoding='utf8') as f:
    w = csv.writer(f)
    w.writerow(['key', 'id_key', 'type', 'default', 'handler_overrides_post_init', 'n_consumer_files', 'consumers_top5', 'source'])
    for h, t, cp, ci, hp, ov in sorted(handlers, key=lambda x: x[2]):
        c = consumers[t]
        w.writerow([cp, ci, t, 'no client default: key and id-key MUST both be present in remoteConfig/fetch (missing => KeyNotFoundException in AFirebaseSettingsHandler.Init, AppInitializer waits forever); config id falls back to "default"; per-field initializers in remote_config_fields.csv; skeleton in stubs/remote_config_stub.json',
                    'yes' if ov else 'no', len(c), ';'.join(c[:5]), rel(hp)])
with open(os.path.join(OUT, 'remote_config_fields.csv'), 'w', newline='', encoding='utf8') as f:
    w = csv.writer(f)
    w.writerow(['key', 'data_class', 'json_name', 'field', 'type', 'initializer', 'source'])
    for h, t, cp, ci, hp, ov in sorted(handlers, key=lambda x: x[2]):
        p, fl = class_fields(t)
        for typ, name, jn, init in fl:
            w.writerow([cp, t, jn, name, typ, init, rel(p) if p else ''])
print(len(handlers), 'handlers')
