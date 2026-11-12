"""building area: dump the Wall/Floor/Ramp/Roof build-piece prefabs (Unity YAML) into a readable tree.

Reads EXP/Assets/Resources/{Wall,Floor,Ramp,Roof}.prefab, resolves transforms to world space,
colliders (box/mesh), mesh bounds (m_LocalAABB from EXP/Assets/Mesh/*.asset) and MonoBehaviour classes
(via ignored/re/script_guids.csv). Writes ignored/re/building/prefab_<piece>.txt and prefab_<piece>.json.
Read-only on the export. Usage: python building_prefab_dump.py [PrefabName ...]
"""
import csv, json, math, os, re, sys, collections

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
EXP = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets")
OUT = os.path.join(ROOT, "ignored/re/building")
os.makedirs(OUT, exist_ok=True)

HDR = re.compile(r"^--- !u!(\d+) &(-?\d+)( stripped)?")
lut = {}
for r in csv.DictReader(open(os.path.join(ROOT, "ignored/re/script_guids.csv"), encoding="utf8")):
    lut[(r["guid"], int(r["file_id"]))] = r["class"]

_mesh_guid = None
def mesh_index():
    global _mesh_guid
    if _mesh_guid is None:
        _mesh_guid = {}
        d = os.path.join(EXP, "Mesh")
        for fn in os.listdir(d):
            if fn.endswith(".asset.meta"):
                m = re.search(r"guid: ([0-9a-f]{32})", open(os.path.join(d, fn), encoding="utf8").read())
                if m:
                    _mesh_guid[m.group(1)] = os.path.join(d, fn[:-5])
    return _mesh_guid

_mesh_cache = {}
def mesh_info(guid):
    if guid in _mesh_cache:
        return _mesh_cache[guid]
    p = mesh_index().get(guid)
    res = None
    if p:
        t = open(p, encoding="utf8", errors="ignore").read()
        name = re.search(r"m_Name: (.*)", t)
        c = re.search(r"m_LocalAABB:\s*\n\s*m_Center: \{x: (\S+), y: (\S+), z: (\S+)\}\s*\n\s*m_Extent: \{x: (\S+), y: (\S+), z: (\S+)\}", t)
        res = {"name": name.group(1).strip() if name else "", "file": os.path.relpath(p, ROOT).replace("\\", "/")}
        if c:
            v = [float(x) for x in c.groups()]
            res["center"] = v[:3]; res["extent"] = v[3:]
    _mesh_cache[guid] = res
    return res

def vec(s):
    return [float(x) for x in re.findall(r"[xyzw]: (-?[0-9.eE+-]+|nan|inf)", s)]

def parse(path):
    docs = {}
    cur = None
    for line in open(path, encoding="utf8", errors="ignore"):
        m = HDR.match(line)
        if m:
            cur = {"type": int(m.group(1)), "id": int(m.group(2)), "lines": []}
            docs[cur["id"]] = cur
        elif cur is not None:
            cur["lines"].append(line.rstrip("\n"))
    return docs

def field(doc, name):
    for l in doc["lines"]:
        if l.startswith("  " + name + ":"):
            return l.split(":", 1)[1].strip()
    return None

def block_vec(doc, name):
    v = field(doc, name)
    return vec(v) if v else None

def qmul(a, b):
    ax, ay, az, aw = a; bx, by, bz, bw = b
    return [aw*bx+ax*bw+ay*bz-az*by, aw*by-ax*bz+ay*bw+az*bx, aw*bz+ax*by-ay*bx+az*bw, aw*bw-ax*bx-ay*by-az*bz]

def qrot(q, v):
    x, y, z, w = q
    # v' = v + 2w(q x v) + 2 q x (q x v)
    cx = y*v[2]-z*v[1]; cy = z*v[0]-x*v[2]; cz = x*v[1]-y*v[0]
    dx = y*cz-z*cy; dy = z*cx-x*cz; dz = x*cy-y*cx
    return [v[0]+2*(w*cx+dx), v[1]+2*(w*cy+dy), v[2]+2*(w*cz+dz)]

def euler_y(q):
    x, y, z, w = q
    return math.degrees(math.atan2(2*(w*y+x*z), 1-2*(y*y+x*x))) if abs(x) + abs(z) < 1e-6 else None

def euler(q):
    x, y, z, w = q
    sinr = 2*(w*x+y*z); cosr = 1-2*(x*x+y*y)
    rx = math.degrees(math.atan2(sinr, cosr))
    sinp = 2*(w*y-z*x)
    ry = math.degrees(math.asin(max(-1, min(1, sinp))))
    siny = 2*(w*z+x*y); cosy = 1-2*(y*y+z*z)
    rz = math.degrees(math.atan2(siny, cosy))
    return [round(rx, 2), round(ry, 2), round(rz, 2)]

def dump(name):
    path = os.path.join(EXP, "Resources", name + ".prefab")
    docs = parse(path)
    gos = {i: d for i, d in docs.items() if d["type"] == 1}
    trs = {i: d for i, d in docs.items() if d["type"] == 4}
    go_tr = {}
    for i, t in trs.items():
        g = int(re.search(r"fileID: (-?\d+)", field(t, "m_GameObject")).group(1))
        go_tr[g] = i
    info = {}
    for i, t in trs.items():
        g = int(re.search(r"fileID: (-?\d+)", field(t, "m_GameObject")).group(1))
        f = int(re.search(r"fileID: (-?\d+)", field(t, "m_Father")).group(1))
        info[i] = {"go": g, "father": f, "q": block_vec(t, "m_LocalRotation"), "p": block_vec(t, "m_LocalPosition"), "s": block_vec(t, "m_LocalScale")}
    world = {}
    def wt(i):
        if i in world:
            return world[i]
        t = info[i]
        if t["father"] == 0 or t["father"] not in info:
            world[i] = (t["p"], t["q"], t["s"])
        else:
            pp, pq, ps = wt(t["father"])
            sp = [t["p"][k]*ps[k] for k in range(3)]
            r = qrot(pq, sp)
            world[i] = ([pp[k]+r[k] for k in range(3)], qmul(pq, t["q"]), [ps[k]*t["s"][k] for k in range(3)])
        return world[i]
    # component index
    comps = collections.defaultdict(list)
    for i, d in docs.items():
        if d["type"] in (1, 4):
            continue
        g = field(d, "m_GameObject")
        if g:
            comps[int(re.search(r"fileID: (-?\d+)", g).group(1))].append(d)
    rows = []
    def walk(i, depth, path):
        t = info[i]; g = gos[t["go"]]
        nm = field(g, "m_Name")
        layer = int(field(g, "m_Layer")); tag = field(g, "m_TagString"); act = field(g, "m_IsActive")
        wp, wq, ws = wt(i)
        row = {"depth": depth, "name": nm, "path": path + "/" + nm, "layer": layer, "tag": tag, "active": act == "1",
               "local_pos": t["p"], "local_euler": euler(t["q"]), "local_scale": t["s"],
               "world_pos": [round(x, 4) for x in wp], "world_scale": [round(x, 4) for x in ws], "components": []}
        for d in comps.get(t["go"], []):
            ty = d["type"]
            if ty == 65:
                c = block_vec(d, "m_Center"); sz = block_vec(d, "m_Size")
                row["components"].append({"c": "BoxCollider", "trigger": field(d, "m_IsTrigger") == "1", "enabled": field(d, "m_Enabled") == "1",
                                          "center": c, "size": sz,
                                          "world_size": [round(abs(sz[k]*ws[k]), 4) for k in range(3)],
                                          "world_center": [round(x, 4) for x in (lambda r: [wp[k]+r[k] for k in range(3)])(qrot(wq, [c[k]*ws[k] for k in range(3)]))]})
            elif ty == 64:
                mg = re.search(r"guid: ([0-9a-f]{32})", field(d, "m_Mesh") or "")
                mi = mesh_info(mg.group(1)) if mg else None
                row["components"].append({"c": "MeshCollider", "trigger": field(d, "m_IsTrigger") == "1", "enabled": field(d, "m_Enabled") == "1",
                                          "convex": field(d, "m_Convex") == "1", "mesh": mi})
            elif ty == 33:
                mg = re.search(r"guid: ([0-9a-f]{32})", field(d, "m_Mesh") or "")
                mi = mesh_info(mg.group(1)) if mg else None
                row["components"].append({"c": "MeshFilter", "mesh": mi})
            elif ty == 23:
                row["components"].append({"c": "MeshRenderer", "enabled": field(d, "m_Enabled") == "1"})
            elif ty == 114:
                s = re.search(r"m_Script: \{fileID: (-?\d+), guid: ([0-9a-f]{32})", "\n".join(d["lines"]))
                cls = lut.get((s.group(2), int(s.group(1))), "?") if s else "?"
                row["components"].append({"c": "MB:" + cls, "enabled": field(d, "m_Enabled") == "1", "id": d["id"]})
            elif ty == 198: row["components"].append({"c": "ParticleSystem"})
            elif ty == 212: row["components"].append({"c": "SpriteRenderer"})
            elif ty == 111: row["components"].append({"c": "Animation"})
            elif ty == 199: row["components"].append({"c": "ParticleSystemRenderer"})
            else: row["components"].append({"c": f"type{ty}"})
        rows.append(row)
        kids = [j for j, tt in info.items() if tt["father"] == i]
        for j in kids:
            walk(j, depth + 1, row["path"])
    roots = [i for i, t in info.items() if t["father"] == 0]
    for r in roots:
        walk(r, 0, "")
    json.dump(rows, open(os.path.join(OUT, f"prefab_{name}.json"), "w"), indent=1)
    with open(os.path.join(OUT, f"prefab_{name}.txt"), "w", encoding="utf8") as f:
        for r in rows:
            f.write("  " * r["depth"] + f'{r["name"]} [layer={r["layer"]} tag={r["tag"]} active={int(r["active"])}] lp={r["local_pos"]} le={r["local_euler"]} ls={r["local_scale"]}\n')
            for c in r["components"]:
                if c["c"] in ("MeshRenderer",):
                    continue
                f.write("  " * r["depth"] + "    - " + json.dumps(c) + "\n")
    print(name, "game objects:", len(rows), "->", f"ignored/re/building/prefab_{name}.txt")

if __name__ == "__main__":
    for n in (sys.argv[1:] or ["Wall", "Floor", "Ramp", "Roof"]):
        dump(n)
