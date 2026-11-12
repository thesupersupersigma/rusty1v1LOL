"""Step-2 spot checks: re-verify random values of the area CSVs against the original YAML / decompiled source.
Usage: python crosscheck_spotcheck.py  (seeded, deterministic). Prints PASS/FAIL per sample."""
import csv, glob, os, random, re
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
EXP = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject")
RE = os.path.join(ROOT, "ignored/re")
DEC = os.path.join(ROOT, "ignored/decompiled/1v1")
random.seed(7)
res = {}

def num(s):
    try: return float(s)
    except: return None
def same(a, b):
    x, y = num(a), num(b)
    return (x is not None and y is not None and abs(x - y) < 1e-4) or str(a).strip() == str(b).strip()
def yaml_has(path, key, val):
    """True (+line no.) if `key: val` occurs anywhere in the YAML file."""
    lines = open(path, encoding="utf8", errors="ignore").read().splitlines()
    for i, ln in enumerate(lines):
        m = re.match(r"^\s*(?:- )?%s:\s*(.*?)\s*$" % re.escape(key), ln)
        if not m: continue
        v = m.group(1)
        if v == "":  # ACTk Obscured* value: the plain value is stored in fakeValue (hiddenValue is the XOR-scrambled copy)
            for nxt in lines[i + 1:i + 14]:
                mm = re.match(r"^\s*fakeValue:\s*(.*?)\s*$", nxt)
                if mm: v = mm.group(1); break
        if same(v, val): return i + 1
    return 0
def report(name, ok, what):
    res.setdefault(name, []).append(ok)
    print(("PASS " if ok else "FAIL ") + name + " | " + what)

def csv_rows(p): return list(csv.DictReader(open(p, encoding="utf8")))

# 1. weapons.csv: 10 random (weapon, numeric 'Stats/..' field) vs MonoBehaviour/<asset>.asset
rows = csv_rows(RE + "/combat/weapons.csv")
n = 0
while n < 10:
    r = random.choice(rows)
    cols = [k for k, v in r.items() if k.startswith("Stats/") and v not in ("", None) and num(v) is not None and "/" not in k[6:]]
    if not cols: continue
    k = random.choice(cols); f = os.path.join(EXP, "Assets/MonoBehaviour", r["asset"] + ".asset")
    ln = yaml_has(f, k.split("/")[-1], r[k]) if os.path.exists(f) else 0
    report("weapons.csv", bool(ln), f'{r["asset"]} {k}={r[k]} (yaml line {ln})'); n += 1
# 2. armor_levels.csv
rows = csv_rows(RE + "/player/armor_levels.csv")
for r in random.sample(rows, 5):
    f = os.path.join(EXP, "Assets/MonoBehaviour", r["asset"])
    ln = os.path.exists(f) and yaml_has(f, "HealthBonus", r["HealthBonus"])
    report("armor_levels.csv", bool(ln), f'{r["asset"]} L{r["level"]} HealthBonus={r["HealthBonus"]} (line {ln})')
# 3. abilities.csv: L0/ numeric fields
rows = csv_rows(RE + "/combat/abilities.csv"); n = 0
while n < 10:
    r = random.choice(rows)
    cols = [k for k, v in r.items() if k.startswith("L0/") and v not in ("",) and num(v) is not None]
    if not cols: continue
    k = random.choice(cols); src = r["source"].replace("ExportedProject/", "")
    f = os.path.join(EXP, src) if not os.path.isabs(src) else src
    kk = k.split("/")[-1]
    ln = (yaml_has(f, kk, r[k]) or yaml_has(f, "<%s>k__BackingField" % kk, r[k])) if os.path.exists(f) else 0
    report("abilities.csv", bool(ln), f'{r.get("m_Name")} {k}={r[k]} (line {ln})'); n += 1
# 4. modes_decoded.csv vs ModesProperties.asset (block by ModeName)
txt = open(EXP + "/Assets/Resources/ModesProperties.asset", encoding="utf8").read().split("\n  - ModeName: ")
blocks = {b.split("\n")[0].strip(): b for b in txt[1:]}
rows = csv_rows(RE + "/modes/modes_decoded.csv"); n = 0
for r in random.sample(rows, 10):
    k = random.choice(["MinPlayers", "MaxPlayers", "StartingHealth", "ImmunityTime", "GameLength", "Siphon", "MaxWeaponSlots", "ZoneTimeToShrink"])
    m = re.search(r"^    %s: (.*)$" % k, blocks[r["ModeName"]], re.M)
    report("modes_decoded.csv", bool(m and same(m.group(1), r[k])), f'{r["ModeName"]} {k}={r[k]} (yaml {m.group(1) if m else None})')
# 5. player_params.csv: component/field/value/source
rows = [r for r in csv_rows(RE + "/player/player_params.csv") if num(r["value"]) is not None]
for r in random.sample(rows, 10):
    src = r["source"].split(":")[0].split(" ")[0]
    cand = [p for p in (os.path.join(ROOT, src), os.path.join(EXP, src), os.path.join(EXP, "Assets", src)) if os.path.isfile(p)]
    ln = yaml_has(cand[0], r["field"].split("/")[-1].split(".")[-1], r["value"]) if cand else -1
    report("player_params.csv", ln > 0, f'{r["component"]}.{r["field"]}={r["value"]} src={src} ({"line %d" % ln if ln > 0 else "no file" if ln < 0 else "not found"})')
# 6. rpcs.csv: method must exist as [PunRPC] near defined_file:line
rows = csv_rows(RE + "/network/rpcs.csv")
for r in random.sample(rows, 10):
    d = r["defined_file:line"].replace("\\", "/"); fn = d.split(":")[0]
    p = [x for x in (os.path.join(ROOT, fn), os.path.join(DEC, fn), os.path.join(ROOT, "ignored/decompiled", fn)) if os.path.isfile(x)]
    ok = False
    if p:
        t = open(p[0], encoding="utf8", errors="ignore").read()
        ok = re.search(r"\[PunRPC\][^{;]*?\b%s\s*\(" % re.escape(r["method"]), t, re.S) is not None
    report("rpcs.csv", ok, f'{r["class"]}.{r["method"]} @ {d}')
# 7. endpoints.csv: url fragment appears in the caller file
rows = [r for r in csv_rows(RE + "/backend/endpoints.csv") if r["caller_class_file_line"]]
for r in random.sample(rows, 10):
    fn = r["caller_class_file_line"].split(":")[1].replace("\\", "/")
    p = [x for x in (os.path.join(ROOT, fn), os.path.join(DEC, fn), os.path.join(ROOT, "ignored/decompiled", fn), os.path.join(RE, "backend", fn)) if os.path.isfile(x)]
    frag = re.sub(r"^\{BaseServerUrl\}v\d+_", "", r["url_pattern"]).split("?")[0]
    frag = frag if not frag.startswith("http") else frag.split("/")[-1][:20]
    ok = bool(p) and (frag in open(p[0], encoding="utf8", errors="ignore").read())
    report("endpoints.csv", ok, f'{r["method"]} {r["url_pattern"][:70]} in {fn}' + ("" if p else " (file not found)"))
print({k: f"{sum(v)}/{len(v)}" for k, v in res.items()})
