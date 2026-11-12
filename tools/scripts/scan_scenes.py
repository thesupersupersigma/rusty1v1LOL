"""Streams every .unity scene YAML and writes ignored/re/scenes/<scene>.json + scenes_summary.csv.

Per scene: GameObject count, root GameObjects with their MonoBehaviour classes (resolved via script_guids.csv),
and a histogram of all MonoBehaviour classes. Read-only on the export.
"""
import csv, json, os, re, sys, collections

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
EXP = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets")
OUTD = os.path.join(ROOT, "ignored/re/scenes")
os.makedirs(OUTD, exist_ok=True)

lut = {}
for r in csv.DictReader(open(os.path.join(ROOT, "ignored/re/script_guids.csv"), encoding="utf8")):
    lut[(r["guid"], int(r["file_id"]))] = r["class"]

HDR = re.compile(r"^--- !u!(\d+) &(-?\d+)")
SCRIPT = re.compile(r"m_Script: \{fileID: (-?\d+), guid: ([0-9a-f]{32})")

def scan(path):
    gos, trans, mbs = {}, {}, []   # id->name ; transformId->(goId,father) ; (goId, class)
    cur = None; fid = None; cur_go = None; cur_name = None; cur_father = None
    roots_doc = []
    go_active = {}
    comp_of = collections.defaultdict(list)
    unresolved = collections.Counter()
    with open(path, encoding="utf8", errors="ignore") as f:
        for line in f:
            m = HDR.match(line)
            if m:
                cur, fid = int(m.group(1)), int(m.group(2)); cur_go = None
                continue
            if cur == 1:
                if line.startswith("  m_Name:"): gos[fid] = line[9:].strip()
                elif line.startswith("  m_IsActive:"): go_active[fid] = line.split(":")[1].strip() == "1"
            elif cur in (4, 224):  # Transform / RectTransform
                if line.startswith("  m_GameObject:"):
                    cur_go = int(re.search(r"fileID: (-?\d+)", line).group(1))
                elif line.startswith("  m_Father:"):
                    father = int(re.search(r"fileID: (-?\d+)", line).group(1))
                    trans[fid] = (cur_go, father)
            elif cur == 114:
                if line.startswith("  m_GameObject:"):
                    cur_go = int(re.search(r"fileID: (-?\d+)", line).group(1))
                else:
                    s = SCRIPT.search(line)
                    if s:
                        k = (s.group(2), int(s.group(1)))
                        cls = lut.get(k)
                        if cls is None:
                            unresolved[f"{k[0]}:{k[1]}"] += 1
                            cls = f"?{k[0][:8]}:{k[1]}"
                        mbs.append((cur_go, cls))
    # roots: transforms with father 0
    root_gos = [g for (g, fa) in trans.values() if fa == 0 and g in gos]
    comps = collections.defaultdict(list)
    for g, c in mbs: comps[g].append(c)
    hist = collections.Counter(c for _, c in mbs)
    return {
        "game_objects": len(gos), "mono_behaviours": len(mbs),
        "roots": [{"name": gos[g], "active": go_active.get(g, True), "components": comps.get(g, [])} for g in root_gos],
        "class_histogram": hist.most_common(),
        "unresolved": unresolved.most_common(),
    }, gos, comps

sc_dir = os.path.join(EXP, "Scenes")
summ = []
for dp, _, fs in os.walk(sc_dir):
    for f in sorted(fs):
        if f.endswith(".unity"):
            p = os.path.join(dp, f)
            rel = os.path.relpath(p, sc_dir).replace("\\", "/")
            print("scanning", rel, os.path.getsize(p) // 1048576, "MB", flush=True)
            d, gos, comps = scan(p)
            d["scene"] = rel
            # manager-like objects anywhere (name or class hints)
            pat = re.compile(r"Manager|Controller|Service|Bootstrap|Installer|Initializer|Spawner|Director|Handler|Config|Settings|Zone|Storm|Mode|Match|Round|Loot|Bot", re.I)
            mgrs = []
            for g, cl in comps.items():
                hit = [c for c in cl if pat.search(c.split(".")[-1]) and not c.startswith("UnityEngine.UI") and not c.startswith("TMPro")]
                if hit: mgrs.append({"object": gos.get(g, "?"), "classes": hit})
            d["manager_like"] = mgrs[:400]
            json.dump(d, open(os.path.join(OUTD, rel.replace("/", "__") + ".json"), "w"), indent=1)
            summ.append((rel, d["game_objects"], d["mono_behaviours"], len(d["roots"]), len(d["unresolved"])))
with open(os.path.join(ROOT, "ignored/re/scenes_summary.csv"), "w", newline="") as fh:
    w = csv.writer(fh); w.writerow(["scene", "gameobjects", "monobehaviours", "root_objects", "unresolved_script_kinds"]); w.writerows(summ)
