"""building area: write pieces.csv, piece_options.csv, mode_building_params.csv, constants.csv into ignored/re/building/.

Needs prefab_<Piece>.json (run building_prefab_dump.py first). Reads Resources/BuildsMaterialStatsDatabase.asset and its
two material assets for health, ignored/re/modes.csv for the per-mode building parameters, and Resources/BuildingsSettings.asset.
Read-only on the export. Numbers marked 'code' come from decompiled field initialisers / constants (file cited in the row).
"""
import csv, json, os, re, sys
sys.path.insert(0, os.path.dirname(__file__))
import building_prefab_dump as bp

ROOT, EXP, OUT = bp.ROOT, bp.EXP, bp.OUT
REL = lambda p: os.path.relpath(p, ROOT).replace("\\", "/")

def kv(path, key):
    m = re.search(r"^\s*" + re.escape(key) + r": (.*)$", open(path, encoding="utf8").read(), re.M)
    return m.group(1).strip() if m else None

# ---- material health (BuildsMaterialStatsDatabase -> two assets)
mat_dir = os.path.join(EXP, "MonoBehaviour")
health = {}
for fn in ("Default_0.asset", "Golden.asset"):
    p = os.path.join(mat_dir, fn)
    t = open(p, encoding="utf8").read()
    mid = re.search(r"\n  Id: (.*)", t).group(1).strip()
    hp = re.findall(r"Health: (\d+)", t)
    health[mid] = (hp, REL(p))
default_hp = health["lol.1v1.buildsmaterial.default"][0]
golden_hp = health["lol.1v1.buildsmaterial.golden"][0]

PIECES = [
    # name, enum, layer_placed, collider desc, tag, footprint desc, center_y_rule, place_dist_factor, edit_dist_factor
    ("Wall", 0, "Wall (9)", "MeshCollider (Mesh/Wall.asset), BoxCollider edit trigger 5.15x3.5x0.06 on layer BuildingEdit (27)", "Wall",
     "pivot = centre of wall face; spans x +-2.5, y +-1.75, z -0.05..+0.05 around root", "y = 3.5*k + 1.75", 1.3, 1.3),
    ("Floor", 1, "Floor (11)", "BoxCollider 5.0x0.1x5.0 (centre y+0.05) + inner BoxCollider 4.8x0.01x4.8; edit trigger BoxCollider 5x0.1x5 on BuildingEdit (27)", "Floor",
     "pivot = centre of tile at the BOTTOM face; slab occupies y 0..0.1", "y = 3.5*k", 1.75, 1.75),
    ("Ramp", 2, "Ramp (10)", "MeshCollider (Mesh/Ramp.asset), BoxCollider 5x0.2x6 edit/inside colliders tilted -35 deg about X", "Ramp",
     "pivot = centre of the 5x5 cell at half storey height; slope rises 3.5 over 5.0 (35 deg)", "y = 3.5*k + 1.75", 2.1, 2.1),
    ("Roof", 3, "Roof (12)", "MeshCollider (Mesh/Pyramid.asset) + 4 flat BoxCollider InsideColliders on the pyramid faces", "Roof",
     "pivot = centre of tile at floor level; pyramid apex 1.82 above it", "y = 3.5*k (same grid call as Floor)", 1.75, 2.5),
]

def piece_rows():
    out = []
    for name, enum, layer, coll, tag, pivot, ycen, pd, ed in PIECES:
        rows = json.load(open(os.path.join(OUT, f"prefab_{name}.json")))
        # first option mesh = full piece
        full = [r for r in rows if r["depth"] == 1 and any(c["c"] == "MB:BuildingOption" for c in r["components"])][0]
        mesh = None
        i = rows.index(full)
        for r in rows[i + 1:]:
            if r["depth"] <= 1: break
            for c in r["components"]:
                if c["c"] == "MeshFilter" and c.get("mesh") and mesh is None and "Collider" not in r["name"]:
                    mesh = c["mesh"]
        ext = mesh["extent"]
        size = [round(2 * x, 4) for x in ext]
        n_opts = len([r for r in rows if r["depth"] == 1 and any(c["c"] in ("MB:BuildingOption", "MB:DoorOption") for c in r["components"])])
        n_tiles = len([r for r in rows if r["depth"] == 2 and any(c["c"] in ("MB:ToggleableBuildingPart", "MB:PyramidToggleableBuildingPart") for c in r["components"])])
        out.append([name, enum, f"ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets/Resources/{name}.prefab",
                    mesh["name"], size[0], size[1], size[2], pivot, ycen, coll, "Building (14) while previewing; " + layer + " once placed",
                    tag, default_hp[0], golden_hp[0], 10, 5.0, 3.5, pd, ed, n_opts, n_tiles,
                    f"{REL(os.path.join(EXP, 'Resources', name + '.prefab'))}; {mesh['file']}; {health['lol.1v1.buildsmaterial.default'][1]}"])
    return out

with open(os.path.join(OUT, "pieces.csv"), "w", newline="", encoding="utf8") as f:
    w = csv.writer(f)
    w.writerow(["piece", "BuildingType_enum", "prefab_path", "full_option_mesh", "size_x_m", "size_y_m", "size_z_m", "pivot", "grid_center_y_rule",
                "placed_collider", "layer", "tag", "health_default_material", "health_golden_material", "cost_materials_per_place",
                "grid_step_xz_m (sizeX)", "grid_step_y_m (sizeY)", "place_max_dist_factor (x sizeXY=4.25)", "edit_max_dist_factor (x sizeXY=4.25)",
                "option_count (edit shapes)", "edit_tiles", "source"])
    w.writerows(piece_rows())

# ---- piece options
with open(os.path.join(OUT, "piece_options.csv"), "w", newline="", encoding="utf8") as f:
    w = csv.writer(f)
    w.writerow(["piece", "option_index (BuildingShapeState.ChildIndex)", "option_name", "kind", "mesh", "mesh_size_xyz_m", "colliders_under_option", "source"])
    for name in ("Wall", "Floor", "Ramp", "Roof"):
        rows = json.load(open(os.path.join(OUT, f"prefab_{name}.json")))
        idx = 0
        kids = [i for i, r in enumerate(rows) if r["depth"] == 1]
        for k, i in enumerate(kids):
            r = rows[i]
            kind = [c["c"] for c in r["components"] if c["c"] in ("MB:BuildingOption", "MB:DoorOption")]
            if not kind: continue
            end = kids[k + 1] if k + 1 < len(kids) else len(rows)
            mesh = None; cols = []
            for x in rows[i + 1:end]:
                for c in x["components"]:
                    if c["c"] == "MeshFilter" and c.get("mesh") and mesh is None and "ollider" not in x["name"]:
                        mesh = c["mesh"]
                    if c["c"] in ("BoxCollider", "MeshCollider"):
                        cols.append(c["c"] + (" trigger" if c.get("trigger") else ""))
            from collections import Counter
            cc = ";".join(f"{n}x{k2}" for k2, n in Counter(cols).items())
            size = [round(2 * e, 3) for e in mesh["extent"]] if mesh and "extent" in mesh else ""
            w.writerow([name, idx, r["name"], kind[0][3:], mesh["name"] if mesh else "", "x".join(map(str, size)) if size else "", cc,
                        REL(os.path.join(EXP, "Resources", name + ".prefab"))])
            idx += 1

# ---- per-mode building parameters
src = os.path.join(ROOT, "ignored/re/modes.csv")
with open(os.path.join(OUT, "mode_building_params.csv"), "w", newline="", encoding="utf8") as f:
    w = csv.writer(f)
    w.writerow(["mode", "IsBuildingAmmoUnlimited", "StartingBuildingMaterialAmount", "DefaultBuildingMaterialsPerBuilding", "BuildsDisabled",
                "DoAmmoAndMaterialsDropOnDeath", "source"])
    for r in csv.DictReader(open(src, encoding="utf8")):
        w.writerow([r["ModeName"], r["IsBuildingAmmoUnlimited"], r["StartingBuildingMaterialAmount"], r["DefaultBuildingMaterialsPerBuilding"],
                    r["BuildsDisabled"], r["DoAmmoAndMaterialsDropOnDeath"], "ignored/re/modes.csv <- Resources/ModesProperties.asset"])

# ---- constants
bs = os.path.join(EXP, "Resources/BuildingsSettings.asset")
pp = os.path.join(EXP, "Resources/PolyPlayer.prefab")
C = [
    ("sizeX (grid step in x,z)", "5.0", "code: PlayerBuildingManager.sizeX static field initialiser (not serialized)", "ignored/decompiled/1v1/PlayerBuildingManager.cs"),
    ("sizeY (grid step / storey height)", "3.5", "code: PlayerBuildingManager.sizeY static", "ignored/decompiled/1v1/PlayerBuildingManager.cs"),
    ("sizeXY", "4.25", "code: (sizeX+sizeY)/2 computed in Awake", "ignored/decompiled/1v1/PlayerBuildingManager.cs"),
    ("nonBuildableAreaOverlapThreshold", "1.41667", "code: sizeXY/3", "ignored/decompiled/1v1/PlayerBuildingManager.cs"),
    ("AMMO_PER_BUILD (materials per placed piece)", "10", "code const", "ignored/decompiled/1v1/BuildingManager.cs"),
    ("TIME_BETWEEN_ERRORS (toast throttle, s)", "2", "code const", "ignored/decompiled/1v1/BuildingManager.cs"),
    ("initial building health percentage", kv(bs, "_initialHealthPercentage"), "asset", REL(bs)),
    ("initial health regen duration (s)", kv(bs, "_initialHealthRegenDuration"), "asset (no effect while percentage is 1)", REL(bs)),
    ("initial health regen interval (s)", kv(bs, "_initialHealthRegenInterval"), "asset", REL(bs)),
    ("material health Default (level 1)", default_hp[0], "asset", health["lol.1v1.buildsmaterial.default"][1]),
    ("material health Golden (level 1)", golden_hp[0], "asset", health["lol.1v1.buildsmaterial.golden"][1]),
    ("default build material id", kv(os.path.join(EXP, "Resources/BuildsMaterialStatsDatabase.asset"), "_defaultBuildsMaterial"), "asset", "ignored/ripped/.../Resources/BuildsMaterialStatsDatabase.asset"),
    ("PlayerBuildingManager.timeBetweenBuilds (s)", "0.01", "prefab ObscuredFloat fakeValue (code default 0.1)", REL(pp)),
    ("PlayerBuildingManager.neighborsTimeToDie (s)", kv(pp, "neighborsTimeToDie"), "prefab (code default 1.0)", REL(pp)),
    ("PlayerBuildingManager.animationDuration (s)", kv(pp, "animationDuration"), "prefab (code default 0.1)", REL(pp)),
    ("PlayerBuildingManager.controllerEditDelay (s)", kv(pp, "controllerEditDelay"), "prefab", REL(pp)),
    ("PlayerBuildingManager.rayCastMaxDistance (m)", kv(pp, "rayCastMaxDistance"), "prefab", REL(pp)),
    ("wallMaxDistance factor", kv(pp, "wallMaxDistance"), "prefab (x sizeXY)", REL(pp)),
    ("floorMaxDistance factor", kv(pp, "floorMaxDistance"), "prefab (x sizeXY)", REL(pp)),
    ("rampMaxDistance factor", kv(pp, "rampMaxDistance"), "prefab (x sizeXY)", REL(pp)),
    ("roofMaxDistance factor", kv(pp, "roofMaxDistance"), "prefab (x sizeXY)", REL(pp)),
    ("trapAmmo", kv(pp, "trapAmmo"), "prefab (trap feature unreachable)", REL(pp)),
    ("BuildingAmmo default (ObscuredInt fakeValue)", "1500", "prefab; overwritten with StartingBuildingMaterialAmount when mode is not ammo-unlimited", REL(pp)),
    ("HPMultiplier default", kv(pp, "HPMultiplier"), "prefab; set by CityOfGoldPassive", REL(pp)),
    ("building tags/layers: Wall,Ramp,Floor,Roof,Building,Plane,Ground,BuildingIgnoreRaycast,ToggleableBuilding,BuildingEdit,NonBuildable,InvisibleWall", "9,10,11,12,14,15,16,17,18,27,29,30", "TagManager layer indices", "ignored/ripped/.../ProjectSettings/TagManager.asset"),
    ("collision radius default / non-edge probe radius (m)", "0.2 / 0.47", "code: BuildingManager.GetCollidingNeighbors", "ignored/decompiled/1v1/BuildingManager.cs"),
    ("Building pickup default amount (prefab)", "100", "prefab ObscuredInt fakeValue (code default 250)", "ignored/ripped/.../GameObject/BuildingMaterialPickupable.prefab"),
    ("pickup pickUpOnTouch / delay / anim", "1 / 0.5 s / 0.1 s", "prefab", "ignored/ripped/.../GameObject/BuildingMaterialPickupable.prefab"),
    ("Trap.Damage (unreachable feature)", "150", "code static", "ignored/decompiled/1v1/Trap.cs"),
    ("destroy animation delay (s)", "0.1", "code field default", "ignored/decompiled/1v1/Building.cs"),
    ("dummy building lifetime (s)", "10", "code", "ignored/decompiled/1v1/Building.cs"),
    ("min / max health alpha", "0.4 / 0.8", "code field defaults", "ignored/decompiled/1v1/Building.cs"),
    ("BuildingPart collider activate delay / no-touch time (s)", "0.2 / 0.05", "code", "ignored/decompiled/1v1/BuildingPart.cs"),
    ("Plane prefab (raycast helper)", "Unity Plane 10x10 scaled (10,0.1,10) = 100x100 m, layer Plane(15), rotated 45 deg", "prefab", "ignored/ripped/.../GameObject/Plane.prefab"),
]
with open(os.path.join(OUT, "constants.csv"), "w", newline="", encoding="utf8") as f:
    w = csv.writer(f)
    w.writerow(["name", "value", "kind/notes", "source"])
    w.writerows(C)
print("wrote pieces.csv piece_options.csv mode_building_params.csv constants.csv")
