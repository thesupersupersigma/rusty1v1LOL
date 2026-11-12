"""building area: stream every map scene YAML and tally scene-placed buildings and no-build volumes.

For each scene (skips MainMenu/InitialScene/MoveScene/ClearMemory/EditHud) it counts
  * Building MonoBehaviours by class (Wall/Floor/Ramp/Roof) and their flags (IsStatic, IsSceneBuilding, IsProp,
    IsUnchangeable, MaxHealth, AmountOfMaterialInBuilding, DropsBuildingMaterialsOnHit),
  * GameObjects on layer 29 (NonBuildable) and 30 (InvisibleWall), and BoxColliders/MeshColliders on those objects.
Writes ignored/re/building/scene_buildings.csv and nonbuildable_volumes.csv. Read-only on the export.
Never loads a whole scene: line-streaming state machine.
"""
import csv, os, re, sys, collections

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
EXP = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets")
OUT = os.path.join(ROOT, "ignored/re/building")
os.makedirs(OUT, exist_ok=True)
SKIP = ("MainMenu", "InitialScene", "MoveScene", "ClearMemorySceneMove", "EditHud")
BUILD_CLASSES = {"WallBuilding", "FloorBuilding", "RampBuilding", "RoofBuilding"}
LAYERS = {29: "NonBuildable", 30: "InvisibleWall"}

lut = {}
for r in csv.DictReader(open(os.path.join(ROOT, "ignored/re/script_guids.csv"), encoding="utf8")):
    lut[(r["guid"], int(r["file_id"]))] = r["class"]

HDR = re.compile(r"^--- !u!(\d+) &(-?\d+)")
SCRIPT = re.compile(r"m_Script: \{fileID: (-?\d+), guid: ([0-9a-f]{32})")
FIELDS = ["IsDummy", "IsStatic", "IsSceneBuilding", "IsProp", "IsUnchangeable", "IsCustomColor", "MaxHealth",
          "AmountOfMaterialInBuilding", "DropsBuildingMaterialsOnHit", "BuildingType"]

def scan(path):
    cur = None; fid = None
    go_layer = {}; go_name = {}
    cols = []            # (go, kind, trigger/size info)
    blds = []            # dict
    cur_rec = None
    cur_go = None
    for line in open(path, encoding="utf8", errors="ignore"):
        m = HDR.match(line)
        if m:
            if cur_rec is not None:
                cur_rec["go"] = cur_go; blds.append(cur_rec); cur_rec = None
            cur, fid = int(m.group(1)), int(m.group(2)); cur_go = None
            continue
        if cur == 1:
            if line.startswith("  m_Layer:"): go_layer[fid] = int(line.split(":")[1])
            elif line.startswith("  m_Name:"): go_name[fid] = line[9:].strip()
        elif cur in (64, 65):
            if line.startswith("  m_GameObject:"):
                cur_go = int(re.search(r"fileID: (-?\d+)", line).group(1))
                cols.append((cur_go, "BoxCollider" if cur == 65 else "MeshCollider"))
        elif cur == 114:
            if line.startswith("  m_GameObject:"):
                cur_go = int(re.search(r"fileID: (-?\d+)", line).group(1))
                if cur_rec is not None: cur_rec["go"] = cur_go
            else:
                s = SCRIPT.search(line)
                if s:
                    cls = lut.get((s.group(2), int(s.group(1))))
                    if cls in BUILD_CLASSES:
                        cur_rec = {"cls": cls}
                elif cur_rec is not None:
                    k = line.strip().split(":")[0]
                    if k in FIELDS:
                        cur_rec[k] = line.split(":", 1)[1].strip()
    if cur_rec is not None:
        cur_rec["go"] = cur_go; blds.append(cur_rec)
    return go_layer, go_name, cols, blds

def main():
    scenes_dir = os.path.join(EXP, "Scenes")
    files = []
    for dp, dn, fn in os.walk(scenes_dir):
        for f in fn:
            if f.endswith(".unity"):
                files.append(os.path.join(dp, f))
    sb = csv.writer(open(os.path.join(OUT, "scene_buildings.csv"), "w", newline="", encoding="utf8"))
    sb.writerow(["scene", "class", "count", "static", "scene_building", "prop", "unchangeable", "dummy", "max_health_values", "amount_of_material_values", "drops_on_hit_values", "source"])
    nb = csv.writer(open(os.path.join(OUT, "nonbuildable_volumes.csv"), "w", newline="", encoding="utf8"))
    nb.writerow(["scene", "layer_name", "game_objects", "with_box_collider", "with_mesh_collider", "example_names", "source"])
    only = sys.argv[1:]
    for p in sorted(files):
        rel = os.path.relpath(p, scenes_dir).replace("\\", "/")
        sname = rel[:-6]
        if sname.split("/")[-1] in SKIP or (only and not any(o in sname for o in only)):
            continue
        go_layer, go_name, cols, blds = scan(p)
        src = os.path.relpath(p, ROOT).replace("\\", "/")
        agg = collections.defaultdict(lambda: collections.defaultdict(collections.Counter))
        for b in blds:
            a = agg[b["cls"]]
            a["n"]["n"] += 1
            for k in ("IsStatic", "IsSceneBuilding", "IsProp", "IsUnchangeable", "IsDummy", "MaxHealth", "AmountOfMaterialInBuilding", "DropsBuildingMaterialsOnHit"):
                a[k][b.get(k, "?")] += 1
        for cls, a in sorted(agg.items()):
            f = lambda k: ";".join(f"{v}:{n}" for v, n in sorted(a[k].items()))
            sb.writerow([sname, cls, a["n"]["n"], f("IsStatic"), f("IsSceneBuilding"), f("IsProp"), f("IsUnchangeable"), f("IsDummy"), f("MaxHealth"), f("AmountOfMaterialInBuilding"), f("DropsBuildingMaterialsOnHit"), src])
        for lay, lname in LAYERS.items():
            gos = [g for g, l in go_layer.items() if l == lay]
            if not gos: continue
            gs = set(gos)
            box = sum(1 for g, k in cols if g in gs and k == "BoxCollider")
            mesh = sum(1 for g, k in cols if g in gs and k == "MeshCollider")
            ex = ";".join(sorted({go_name.get(g, "") for g in gos})[:6])
            nb.writerow([sname, lname, len(gos), box, mesh, ex, src])
        print(sname, {c: a["n"]["n"] for c, a in agg.items()}, {LAYERS[l]: sum(1 for x in go_layer.values() if x == l) for l in LAYERS}, flush=True)

if __name__ == "__main__":
    main()
