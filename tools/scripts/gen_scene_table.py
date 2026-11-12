"""Prints the markdown scene table for docs/map/inventory.md from ignored/re/scenes/*.json + modes.csv + build settings order."""
import csv, glob, json, os, re, collections
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
EXP = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject")
bs = re.findall(r"path: Assets/Scenes/(.+)\.unity", open(EXP + "/ProjectSettings/EditorBuildSettings.asset").read())
modes = collections.defaultdict(list)
for r in csv.DictReader(open(os.path.join(ROOT, "ignored/re/modes.csv"), encoding="utf8")):
    for s in r["_scenes"].split(";"):
        if s: modes[s].append(r["ModeName"])
SKIP = ("UnityEngine.", "TMPro", "Rewired", "UniversalAdditional")
def short(c): return c.split(".")[-1]
print("| # | Scene (Assets/Scenes/...) | MB | GameObjects | Modes whose scene pool uses it (ModesProperties.asset) | Top-level objects: notable scripts |")
print("|---|---|---|---|---|---|")
for i, name in enumerate(bs):
    p = os.path.join(ROOT, "ignored/re/scenes", name.replace("/", "__") + ".unity.json")
    d = json.load(open(p))
    mb = os.path.getsize(os.path.join(EXP, "Assets/Scenes", name + ".unity")) / 1048576
    key = name.split("/")[-1]
    ms = modes.get(key, [])
    mtxt = (", ".join(ms[:6]) + (f" (+{len(ms)-6} more)" if len(ms) > 6 else "")) if ms else "none"
    objs = []
    for r in d["roots"]:
        cs = [short(c) for c in r["components"] if not c.startswith(SKIP)]
        if cs: objs.append(f'`{r["name"]}`: ' + ", ".join(cs[:6]) + ("..." if len(cs) > 6 else ""))
    print(f"| {i} | `{name}` | {mb:.0f} | {d['game_objects']:,} | {mtxt} | " + "; ".join(objs)[:420].replace("|", "/") + " |")
extra = [os.path.relpath(p, EXP + "/Assets/Scenes").replace("\\", "/")[:-6] for p in glob.glob(EXP + "/Assets/Scenes/**/*.unity", recursive=True)]
print("\nNot in EditorBuildSettings list:", [e for e in extra if e not in bs])
print("Mode scene keys with no .unity file:", sorted(k for k in modes if k not in [n.split('/')[-1] for n in extra]))
