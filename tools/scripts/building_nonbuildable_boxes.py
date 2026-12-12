"""building area: world-space boxes of the NonBuildable (layer 29) volumes of every map scene.

BuildingUtils.IsBuildingPositionOverlapsNonBuildableArea overlaps a sphere (radius sizeXY/3 = 1.4167 m) with layer 29
colliders, so a Rust port needs these volumes as data. Streams each scene YAML once (transforms, GameObject layer/name,
BoxColliders), resolves world transforms and writes ignored/re/building/nonbuildable_boxes.csv
(scene, name, world centre xyz, local box size xyz, world scale xyz, world yaw/euler deg, is_trigger, collider kind).
Non-box colliders on layer 29 are counted but not dumped. Read-only on the export.
"""
import csv, os, re, sys, math
sys.path.insert(0, os.path.dirname(__file__))
import building_prefab_dump as bp

HDR = re.compile(r"^--- !u!(\d+) &(-?\d+)")
RID = re.compile(r"fileID: (-?\d+)")

def stream(path):
    go_layer, go_name = {}, {}
    tr = {}      # id -> dict(go, father, p, q, s)
    boxes = []   # (go, center, size, trigger)
    other = {}   # go -> count of non-box colliders
    cur = None; fid = None; rec = None
    for line in open(path, encoding="utf8", errors="ignore"):
        m = HDR.match(line)
        if m:
            if cur == 4 and rec is not None: tr[fid] = rec
            if cur == 65 and rec is not None: boxes.append(rec)
            cur, fid = int(m.group(1)), int(m.group(2)); rec = None
            if cur == 4: rec = {}
            elif cur == 65: rec = {}
            elif cur in (64, 135, 136, 137):  # mesh, sphere, capsule, wheel: only count
                rec = {"kind": cur}
            continue
        if cur == 1:
            if line.startswith("  m_Layer:"): go_layer[fid] = int(line.split(":")[1])
            elif line.startswith("  m_Name:"): go_name[fid] = line[9:].strip()
        elif cur == 4 and rec is not None:
            if line.startswith("  m_GameObject:"): rec["go"] = int(RID.search(line).group(1))
            elif line.startswith("  m_Father:"): rec["father"] = int(RID.search(line).group(1))
            elif line.startswith("  m_LocalRotation:"): rec["q"] = bp.vec(line)
            elif line.startswith("  m_LocalPosition:"): rec["p"] = bp.vec(line)
            elif line.startswith("  m_LocalScale:"): rec["s"] = bp.vec(line)
        elif cur == 65 and rec is not None:
            if line.startswith("  m_GameObject:"): rec["go"] = int(RID.search(line).group(1))
            elif line.startswith("  m_IsTrigger:"): rec["trigger"] = int(line.split(":")[1])
            elif line.startswith("  m_Size:"): rec["size"] = bp.vec(line)
            elif line.startswith("  m_Center:"): rec["center"] = bp.vec(line)
        elif cur in (64, 135, 136, 137) and rec is not None and line.startswith("  m_GameObject:"):
            other[int(RID.search(line).group(1))] = other.get(int(RID.search(line).group(1)), 0) + 1
    if cur == 4 and rec is not None: tr[fid] = rec
    if cur == 65 and rec is not None: boxes.append(rec)
    return go_layer, go_name, tr, boxes, other

def main():
    scenes_dir = os.path.join(bp.EXP, "Scenes")
    w = csv.writer(open(os.path.join(bp.OUT, "nonbuildable_boxes.csv"), "w", newline="", encoding="utf8"))
    w.writerow(["scene", "name", "world_center_x", "world_center_y", "world_center_z", "local_box_size_x", "local_box_size_y", "local_box_size_z",
                "world_scale_x", "world_scale_y", "world_scale_z", "world_euler_x", "world_euler_y", "world_euler_z", "is_trigger", "source"])
    only = sys.argv[1:]
    for dp, dn, fn in os.walk(scenes_dir):
        dn.sort(key=str.upper)  # Windows (NTFS) order, where the table was first made
        for f in sorted(fn):
            if not f.endswith(".unity"): continue
            p = os.path.join(dp, f)
            rel = os.path.relpath(p, scenes_dir).replace("\\", "/")[:-6]
            if f[:-6] in ("MainMenu", "InitialScene") or (only and not any(o in rel for o in only)):
                continue
            go_layer, go_name, tr, boxes, other = stream(p)
            targets = {g for g, l in go_layer.items() if l == 29}
            if not targets: continue
            go_tr = {t["go"]: i for i, t in tr.items() if "go" in t}
            world = {}
            def wt(i):
                if i in world: return world[i]
                t = tr[i]
                if t.get("father", 0) == 0 or t["father"] not in tr:
                    world[i] = (t["p"], t["q"], t["s"])
                else:
                    pp, pq, ps = wt(t["father"])
                    r = bp.qrot(pq, [t["p"][k] * ps[k] for k in range(3)])
                    world[i] = ([pp[k] + r[k] for k in range(3)], bp.qmul(pq, t["q"]), [ps[k] * t["s"][k] for k in range(3)])
                return world[i]
            n = 0
            for b in boxes:
                g = b.get("go")
                if g not in targets or g not in go_tr: continue
                wp, wq, ws = wt(go_tr[g])
                c = b["center"]
                r = bp.qrot(wq, [c[k] * ws[k] for k in range(3)])
                wc = [wp[k] + r[k] for k in range(3)]
                eul = bp.euler(wq)
                w.writerow([rel, go_name.get(g, ""), *[round(x, 3) for x in wc], *[round(x, 3) for x in b["size"]], *[round(x, 3) for x in ws], *eul,
                            b.get("trigger", 0), os.path.relpath(p, bp.ROOT).replace("\\", "/")])
                n += 1
            print(rel, "layer29 GOs", len(targets), "box colliders dumped", n, "non-box colliders on them", sum(other.get(g, 0) for g in targets), flush=True)

if __name__ == "__main__":
    main()
