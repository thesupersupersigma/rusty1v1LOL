"""building area: extract the edit-mode lookup tables (toggled-tile bitmask -> shape option) into CSV.

Parses the `toggled_to_state` dictionaries out of the decompiled Wall/Floor/Roof/RampBuilding.cs (reads them,
does not copy them into the repo) and joins them with the prefab data: option name (child index of the piece
prefab), tile order of Building.Toggleables, and which tiles each mask keeps.
Writes ignored/re/building/edit_patterns.csv. Read-only on decompiled code and export.
"""
import csv, os, re, sys, json
sys.path.insert(0, os.path.dirname(__file__))
import building_prefab_dump as bp

ROOT = bp.ROOT
DEC = os.path.join(ROOT, "ignored/decompiled/1v1")
OUT = bp.OUT

ROT = {"defRot": 0, "topToBotRot": 180, "rightToLeftRot": 90, "leftToRightRot": 270}
SCALE = {"defScale": "1,1,1", "flippedScale": "-1,1,1", "lowWall": "1,0.6,1", "halfWall": "1,0.8,1"}
# mask encoding: SimpleEditableBuilding -> 1 bit per tile, tile 0 = MSB. DirectionalEditableBuilding (ramp) -> 4 bits per
# tile slot (0 = off, else direction+1 where NONE=0,EMPTY=1,LEFT=2,RIGHT=3,UP=4,DOWN=5) -- but only ARROW tiles are summed by
# GetStateByToggled (3 bits per arrow slot: LEFT=1,RIGHT=2,UP=3,DOWN=4).

def toggles(piece):
    """tile names in Building.Toggleables order"""
    docs = bp.parse(os.path.join(bp.EXP, "Resources", piece + ".prefab"))
    names = {}
    for i, d in docs.items():
        if d["type"] == 1:
            names[i] = bp.field(d, "m_Name")
    cls_of = {}
    for i, d in docs.items():
        if d["type"] == 114:
            g = bp.field(d, "m_GameObject")
            if g:
                cls_of[i] = int(re.search(r"fileID: (-?\d+)", g).group(1))
    root = None
    for i, d in docs.items():
        if d["type"] == 114 and any(l.startswith("  Toggleables:") for l in d["lines"]) and any(l.startswith("  BuildingType:") for l in d["lines"]):
            root = d
    res = []
    if root:
        on = False
        for l in root["lines"]:
            if l.startswith("  Toggleables:"):
                on = True; continue
            if on:
                m = re.match(r"  - \{fileID: (-?\d+)\}", l)
                if m:
                    go = cls_of.get(int(m.group(1)))
                    res.append(names.get(go, "?"))
                else:
                    break
    return res

def options(piece):
    rows = json.load(open(os.path.join(OUT, f"prefab_{piece}.json")))
    return [r["name"] for r in rows if r["depth"] == 1 and any(c["c"] in ("MB:BuildingOption", "MB:DoorOption") for c in r["components"])]

def parse_table(fname):
    t = open(os.path.join(DEC, fname), encoding="utf8").read()
    # blocks:  { 493, new BuildingShapeState(1, defRot, defScale) }
    pat = re.compile(r"\{\s*(\d+),\s*new BuildingShapeState\((\d+),\s*(\w+),\s*(\w+)\)\s*\}")
    return [(int(a), int(b), ROT[c], SCALE.get(d, d)) for a, b, c, d in pat.findall(t)]

def main():
    w = csv.writer(open(os.path.join(OUT, "edit_patterns.csv"), "w", newline="", encoding="utf8"))
    w.writerow(["piece", "mask_dec", "mask_bin", "mask_encoding", "option_index", "option_name", "rotation_y_deg", "scale_xyz",
                "tiles_kept_in_mask", "source"])
    for piece, fname, nbits in [("Wall", "WallBuilding.cs", 9), ("Floor", "FloorBuilding.cs", 4), ("Roof", "RoofBuilding.cs", 4), ("Ramp", "RampBuilding.cs", None)]:
        tiles = toggles(piece)
        opts = options(piece)
        rows = parse_table(fname)
        src = f"ignored/decompiled/1v1/{fname} (toggled_to_state) + ignored/ripped/.../Resources/{piece}.prefab"
        print(piece, "tiles", tiles, "options", len(opts), "table rows", len(rows))
        for mask, idx, rot, sc in rows:
            if nbits:
                bits = format(mask, f"0{nbits}b")
                kept = ";".join(tiles[i] for i in range(nbits) if bits[i] == "1")
                enc = f"1 bit/tile, {nbits} tiles, tile0=MSB"
            else:
                # arrow slots of 3 bits: LEFT=1,RIGHT=2,UP=3,DOWN=4; ramp tile order in Toggleables (arrow tiles only)
                bits = format(mask, "012b")
                enc = "12 bits = 4 arrow slots x 3 bits (0 off, 1 LEFT, 2 RIGHT, 3 UP, 4 DOWN); slot order TopCenter,MiddleLeft,MiddleRight,BottomCenter, first slot = highest bits"
                names = ["TopCenter", "MiddleLeft", "MiddleRight", "BottomCenter"]
                code = {0: "off", 1: "LEFT", 2: "RIGHT", 3: "UP", 4: "DOWN"}
                kept = ";".join(f"{names[i]}={code.get((mask >> (3 * (3 - i))) & 7, '?')}" for i in range(4))
            name = opts[idx] if idx < len(opts) else "?"
            w.writerow([piece, mask, bits, enc, idx, name, rot, sc, kept, src])

if __name__ == "__main__":
    main()
