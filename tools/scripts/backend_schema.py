#!/usr/bin/env python3
"""backend area: expand the ServerUser model (the JSON returned by player/login) into a field tree.

Parses decompiled model classes under ignored/decompiled/1v1 at run time (nothing is copied into this
script) and writes ignored/re/backend/firestore_schema_tree.md (the generated part of firestore_schema.md).
Newtonsoft default naming applies: JSON name = C# member name unless [JsonProperty("x")].
usage: python backend_schema.py [RootClass ...]   (default: ServerUser)
"""
import os, re, sys
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
DEC = os.path.join(ROOT, 'ignored', 'decompiled', '1v1')
OUT = os.path.join(ROOT, 'ignored', 're', 'backend')

text = {}
for dp, dn, fn in os.walk(DEC):
    for f in fn:
        if f.endswith('.cs'):
            p = os.path.join(dp, f)
            text[p] = open(p, encoding='utf8', errors='replace').read()
def rel(p): return os.path.relpath(p, DEC).replace('\\', '/')

defs = {}  # name -> (path, kind, body)
decl_re = re.compile(r'^(?:\t)?(?:public |internal )?(?:sealed |abstract |static )?(?:partial )?(class|struct|enum) (\w+)[^\n{]*\n\t?\{', re.M)
for p, t in text.items():
    for m in decl_re.finditer(t):
        name = m.group(2)
        start = m.end()
        depth = 1; i = start
        while i < len(t) and depth:
            c = t[i]
            if c == '{': depth += 1
            elif c == '}': depth -= 1
            i += 1
        defs.setdefault(name, (p, m.group(1), t[start:i - 1], m.group(0).split(chr(10))[0]))

# name collisions: prefer the JustPlay.Rewards.Reward used by ServerUser (the other Reward is an analytics event)
_rp = os.path.join(DEC, 'Justplay', 'Rewards', 'Reward.cs')
if _rp in text:
    m_ = re.search(r'^\tpublic class Reward\b[^\n]*\n\t\{|^public class Reward\b[^\n]*\n\{', text[_rp], re.M)
    if m_:
        s_ = m_.end(); d_ = 1; k_ = s_
        while k_ < len(text[_rp]) and d_:
            d_ += {'{': 1, '}': -1}.get(text[_rp][k_], 0); k_ += 1
        defs['Reward'] = (_rp, 'class', text[_rp][s_:k_ - 1], 'public class Reward')

decl_start = re.compile(r'^\s*(?:public|internal)\b')
BAD = re.compile(r'\b(static|const|event|delegate|class|struct|enum|interface|abstract)\b')

def members(name):
    p, kind, body, _hdr = defs[name]
    if kind == 'enum':
        vals = []
        for m in re.finditer(r'^\t+(\w+)(?: = ([-\w]+))?,?\s*$', body, re.M):
            vals.append(m.group(1) + ('=' + m.group(2) if m.group(2) else ''))
        return vals
    out = []
    L = body.split('\n')
    depth = 0; i = 0; attrs = ''
    while i < len(L):
        ln = L[i]
        if depth == 0 and ln.strip().startswith('['):
            attrs += ln + '\n'
        if depth == 0 and decl_start.match(ln):
            decl = ln; j = i; dd = ln.count('{') - ln.count('}')
            while j + 1 < len(L):
                s = decl.rstrip()
                if dd == 0 and (s.endswith(';') or s.endswith('}')):
                    break
                nxt = L[j + 1]
                head0 = decl.split(' = ')[0]
                if dd == 0 and '(' in head0 and 'get;' not in decl and nxt.strip() == '{':
                    break  # method body follows
                j += 1; decl += '\n' + nxt; dd += nxt.count('{') - nxt.count('}')
            flat = ' '.join(x.strip() for x in decl.split('\n'))
            head = flat.split(' = ')[0].split(' { get')[0]
            ok = ('(' not in head.replace('Func<', '').replace('Action<', '')) and not BAD.search(head) and 'JsonIgnore' not in attrs
            if ok:
                mm = re.match(r'(?:public|internal)(?: virtual| readonly| override| new)* ([\w<>\[\], .?]+?) (\w+)(?=\s*(?:=|\{|;|$))\s*(.*)$', flat)
                if mm:
                    typ, mem, rest = mm.groups()
                    init = ''
                    mi = re.search(r'\}\s*=\s*(.+?);?\s*$', rest) or re.search(r'^=\s*(.+?);?\s*$', rest)
                    if mi: init = mi.group(1)
                    jp = re.search(r'JsonProperty\("([^"]+)"', attrs)
                    init = re.sub(r'\s+', ' ', init)[:90]
                    out.append((jp.group(1) if jp else mem, typ.strip(), init))
            attrs = ''
            for k in range(i, j + 1):
                depth += L[k].count('{') - L[k].count('}')
            i = j + 1
            continue
        if depth == 0 and not ln.strip().startswith('['):
            attrs = ''
        depth += ln.count('{') - ln.count('}')
        i += 1
    return out

def split_generic(t):
    t = t.strip().rstrip('?')
    m = re.match(r'(\w[\w.]*)<(.+)>$', t)
    if m:
        args, depth, cur = [], 0, ''
        for ch in m.group(2):
            if ch == '<': depth += 1
            if ch == '>': depth -= 1
            if ch == ',' and depth == 0: args.append(cur.strip()); cur = ''
            else: cur += ch
        args.append(cur.strip())
        return m.group(1), args
    if t.endswith('[]'): return 'Array', [t[:-2]]
    return t, []

lines = []
seen_full = set()
def emit(name, indent, depth):
    if name not in defs: return
    if defs[name][1] == 'enum': return
    if name in seen_full or depth > 7:
        lines.append('%s- (see `%s` above)' % ('  ' * indent, name)); return
    seen_full.add(name)
    allm = list(members(name))
    hb = re.search(r':\s*(\w+)(?:<([^>]+)>)?', defs[name][3])
    if hb and hb.group(1) in defs and defs[hb.group(1)][1] == 'class':
        sub = {}
        gm = re.search(r'class %s<([^>]+)>' % hb.group(1), defs[hb.group(1)][3])
        if gm and hb.group(2): sub = dict(zip([x.strip() for x in gm.group(1).split(',')], [x.strip() for x in hb.group(2).split(',')]))
        for jn_, typ_, init_ in members(hb.group(1)):
            for k_, v_ in sub.items(): typ_ = re.sub(r'(?<![A-Za-z0-9_])' + k_ + r'(?![A-Za-z0-9_])', v_, typ_)
            allm.append((jn_, typ_, init_ + ('' if not init_ else '') ))
        # base of base
        hb2 = re.search(r'^[^:]*?:\s*(\w+)', defs[hb.group(1)][3].split(' where ')[0])
        if hb2 and hb2.group(1) in defs and defs[hb2.group(1)][1] == 'class':
            allm += members(hb2.group(1))
    for jn, typ, init in allm:
        base, args = split_generic(typ)
        elem = None
        if base in ('List', 'IList', 'IEnumerable', 'HashSet', 'Array') and args: elem = args[0]
        if base in ('Dictionary', 'IDictionary', 'SortedDictionary') and len(args) == 2: elem = args[1]
        note = ''
        t0b, _ = split_generic(elem or base)
        if t0b in defs and defs[t0b][1] == 'enum':
            note = ' enum{%s}' % ','.join(members(t0b)[:12])
        lines.append('%s- `%s`: `%s`%s%s' % ('  ' * indent, jn, typ, (' = `%s`' % init) if init else '', note))
        target = split_generic(elem)[0] if elem else base
        if target in defs and defs[target][1] != 'enum':
            emit(target, indent + 1, depth + 1)

roots = sys.argv[1:] or ['ServerUser']
for r in roots:
    lines.append('## %s (%s)' % (r, rel(defs[r][0])))
    emit(r, 0, 0)
    lines.append('')
os.makedirs(OUT, exist_ok=True)
with open(os.path.join(OUT, 'firestore_schema_tree.md'), 'w', encoding='utf8') as f:
    f.write('# Generated tree: %s\n\nBy tools/scripts/backend_schema.py from ignored/decompiled/1v1. Names are JSON keys (Newtonsoft default = C# member name).\nNested types appear once, later references say "see above".\n\n' % ', '.join(roots))
    f.write('\n'.join(lines) + '\n')
print(len(lines), 'lines;', len(seen_full), 'types expanded')
