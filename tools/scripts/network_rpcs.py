"""network area: extract every [PunRPC] method and every RPC call site from the decompiled game.
Usage: python network_rpcs.py <DEC/1v1 dir> <out dir>
Writes rpcs.csv (definitions) and rpc_callsites.csv (call sites) into <out dir>.
"""
import csv, os, re, sys

root, out = sys.argv[1], sys.argv[2]
os.makedirs(out, exist_ok=True)
cls_re = re.compile(r'^\s*(?:public |internal |private |protected |static |abstract |sealed |partial )*(?:class|struct)\s+(\w+)')
meth_re = re.compile(r'^\s*(?:public |private |protected |internal |static |virtual |override |async )*[\w<>\[\],\.?]+\s+(\w+)\s*\((.*)\)\s*$')
call_re = re.compile(r'\b(\w+(?:\.\w+)*)\.(RPC|RpcSecure)\(\s*(.*)')
defs, calls = [], []
for dp, _, fs in os.walk(root):
    for f in fs:
        if not f.endswith('.cs'):
            continue
        p = os.path.join(dp, f)
        rel = os.path.relpath(p, root).replace('\\', '/')
        lines = open(p, encoding='utf-8', errors='replace').read().split('\n')
        cur = ''
        for i, ln in enumerate(lines):
            m = cls_re.match(ln)
            if m:
                cur = m.group(1)
            if '[PunRPC' in ln:
                j = i + 1
                while j < len(lines) and lines[j].strip().startswith('['):
                    j += 1
                sig = lines[j].strip() if j < len(lines) else ''
                mm = meth_re.match(sig)
                name, args = (mm.group(1), mm.group(2)) if mm else (sig, '')
                defs.append([cur, name, args, rel, j + 1])
            c = call_re.search(ln)
            if c:
                rest = c.group(3)
                # join following line when the call is split
                if rest.count('(') >= rest.count(')') and i + 1 < len(lines):
                    rest += ' ' + lines[i + 1].strip()
                calls.append([cur, c.group(1), c.group(2), rest.strip()[:200], rel, i + 1])
with open(os.path.join(out, 'rpcs_defs_raw.csv'), 'w', newline='', encoding='utf-8') as fh:
    w = csv.writer(fh); w.writerow(['class', 'method', 'args', 'file', 'line']); w.writerows(defs)
with open(os.path.join(out, 'rpc_callsites_raw.csv'), 'w', newline='', encoding='utf-8') as fh:
    w = csv.writer(fh); w.writerow(['class', 'receiver', 'kind', 'call_text', 'file', 'line']); w.writerows(calls)
print(len(defs), 'defs', len(calls), 'callsites')
