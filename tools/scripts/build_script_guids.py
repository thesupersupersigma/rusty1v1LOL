"""Builds ignored/re/script_guids.csv: (guid, file_id, class, assembly, path) for every script class.

DLL classes: guid = assembly guid from Assets/Plugins/*.dll.meta, file_id = Unity MonoScript hash of namespace+name.
Assembly-CSharp classes: guid from Assets/Scripts/**.cs.meta, file_id = 11500000.
Needs ignored/re/types_all.csv (run list_types.cs first).
"""
import csv, os, re, sys
from md4 import script_file_id

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
EXP = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets")
DEC = os.path.join(ROOT, "ignored/decompiled")
OUT = os.path.join(ROOT, "ignored/re/script_guids.csv")

def meta_guid(p):
    m = re.search(r"^guid:\s*([0-9a-f]{32})", open(p, encoding="utf8", errors="ignore").read(), re.M)
    return m.group(1) if m else None

# assembly name -> guid
asm_guid = {}
# Walks in Windows (NTFS) order, where the tables were first made: the first of two same-named files wins.
def walk(top):
    for dp, dn, fs in os.walk(top):
        dn.sort(key=str.upper)
        yield dp, dn, sorted(fs, key=str.upper)

for dp, _, fs in walk(os.path.join(EXP, "Plugins")):
    for f in fs:
        if f.endswith(".dll.meta"):
            asm_guid[f[:-9]] = meta_guid(os.path.join(dp, f))

# decompiled file index
dec_index = {}  # (asm, filename-without-ext) -> relpath
for asm in sorted(os.listdir(DEC), key=str.upper):
    for dp, _, fs in walk(os.path.join(DEC, asm)):
        for f in fs:
            if f.endswith(".cs"):
                dec_index.setdefault((asm, f[:-3]), os.path.relpath(os.path.join(dp, f), ROOT).replace("\\", "/"))

rows = []
with open(os.path.join(ROOT, "ignored/re/types_all.csv"), encoding="utf8") as fh:
    for r in csv.DictReader(fh):
        asm = r["assembly"]
        g = asm_guid.get(asm)
        if not g:
            continue
        top = r["name"].split("/")[0]
        full = (r["namespace"] + "." if r["namespace"] else "") + r["name"].replace("/", "+")
        fid = script_file_id(r["namespace"], r["name"].split("/")[-1]) if "/" not in r["name"] else None
        if fid is None:
            continue  # nested types are never scene components
        path = dec_index.get((asm, top.split("`")[0])) or dec_index.get((asm, top)) or ""
        rows.append((g, fid, full, asm, path, r["base"]))

# Assembly-CSharp(-firstpass) classes: real .cs files with meta guids
for dp, _, fs in walk(os.path.join(EXP, "Scripts")):
    for f in fs:
        if f.endswith(".cs.meta"):
            g = meta_guid(os.path.join(dp, f))
            cs = os.path.join(dp, f[:-5])
            rel = os.path.relpath(cs, EXP).replace("\\", "/")
            ns = ""
            if os.path.exists(cs):
                txt = open(cs, encoding="utf8", errors="ignore").read()
                m = re.search(r"^namespace\s+([\w.]+)", txt, re.M)
                ns = m.group(1) if m else ""
            name = f[:-8]
            asm = "Assembly-CSharp(-firstpass)"
            rows.append((g, 11500000, (ns + "." if ns else "") + name, asm, os.path.relpath(cs, ROOT).replace("\\", "/"), ""))

with open(OUT, "w", newline="", encoding="utf8") as fh:
    w = csv.writer(fh)
    w.writerow(["guid", "file_id", "class", "assembly", "path", "base"])
    w.writerows(rows)
print(len(rows), "rows;", len(asm_guid), "assembly guids;", sum(1 for r in rows if r[4]), "with source path")
