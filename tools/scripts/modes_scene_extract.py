"""modes: stream one scene/prefab .unity YAML and dump components of chosen classes with their GameObject path + world position.

usage: python modes_scene_extract.py <scene path relative to Assets/Scenes or a .unity/.prefab file> <out.jsonl> <Class1,Class2,...> [--tree <name-regex>]
 - classes are matched against the 'class' column of ignored/re/script_guids.csv (namespace-less last segment also accepted)
 - each output line: {scene, class, go, path, world_pos, fields:{...}}  (fields = the MonoBehaviour body parsed by modes_uyaml)
 - '--tree <regex>' additionally prints every GameObject whose name matches (name, path, world_pos, component classes)
Read-only; never loads a scene whole (single streaming pass, buffers one document at a time).
"""
import csv, json, math, os, re, sys
sys.path.insert(0, os.path.dirname(__file__))
import modes_uyaml as Y

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
EXP = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets")
HDR = re.compile(r"^--- !u!(\d+) &(-?\d+)")
SCRIPT = re.compile(r"m_Script: \{fileID: (-?\d+), guid: ([0-9a-f]{32})")


def load_lut():
    lut = {}
    for r in csv.DictReader(open(os.path.join(ROOT, "ignored/re/script_guids.csv"), encoding="utf8")):
        lut[(r["guid"], int(r["file_id"]))] = r["class"]
    return lut


def qmul(a, b):
    ax, ay, az, aw = a; bx, by, bz, bw = b
    return (aw*bx + ax*bw + ay*bz - az*by, aw*by - ax*bz + ay*bw + az*bx, aw*bz + ax*by - ay*bx + az*bw, aw*bw - ax*bx - ay*by - az*bz)


def qrot(q, v):
    x, y, z, w = q
    # v' = q * (v,0) * q^-1
    p = qmul(qmul(q, (v[0], v[1], v[2], 0.0)), (-x, -y, -z, w))
    return (p[0], p[1], p[2])


def vec(d, k, default):
    v = d.get(k)
    if isinstance(v, dict):
        try:
            return tuple(float(v[a]) for a in default[1])
        except Exception:
            pass
    return default[0]


def _unwrap(d):
    """Unity docs start with a single key ('MonoBehaviour:', 'Transform:'); return its body."""
    if isinstance(d, dict) and len(d) == 1:
        v = next(iter(d.values()))
        if isinstance(v, dict):
            return v
    return d


def scan(path, wanted, tree_re=None):
    lut = load_lut()
    wl = {w.lower() for w in wanted}
    gos, trans, comps_by_go = {}, {}, {}
    hits = []
    cur = None; buf = []

    def flush():
        nonlocal cur, buf
        if cur is None:
            return
        t, fid = cur
        if t == 1:
            nm = ""
            for ln in buf:
                if ln.startswith("  m_Name:"):
                    nm = ln[9:].strip()
            gos[fid] = nm
        elif t in (4, 224):
            d = _unwrap(Y.parse_lines(buf))
            f = d.get("m_Father", {})
            trans[fid] = {
                "go": int(d.get("m_GameObject", {}).get("fileID", 0)),
                "father": int(f.get("fileID", 0)) if isinstance(f, dict) else 0,
                "pos": vec(d, "m_LocalPosition", ((0, 0, 0), "xyz")) if t == 4 else (0, 0, 0),
                "rot": vec(d, "m_LocalRotation", ((0, 0, 0, 1), "xyzw")) if t == 4 else (0, 0, 0, 1),
                "scl": vec(d, "m_LocalScale", ((1, 1, 1), "xyz")) if t == 4 else (1, 1, 1),
                "ui": t == 224,
            }
        elif t == 114:
            txt = "\n".join(buf[:14])
            m = SCRIPT.search(txt)
            cls = lut.get((m.group(2), int(m.group(1))), "?") if m else "?"
            gm = re.search(r"m_GameObject: \{fileID: (-?\d+)", txt)
            go = int(gm.group(1)) if gm else 0
            comps_by_go.setdefault(go, []).append(cls)
            short = cls.split(".")[-1].lower()
            if cls.lower() in wl or short in wl:
                hits.append((cls, go, _unwrap(Y.parse_lines(buf))))
        cur = None; buf = []

    with open(path, encoding="utf8", errors="ignore") as f:
        for ln in f:
            m = HDR.match(ln)
            if m:
                flush()
                t = int(m.group(1))
                cur = (t, int(m.group(2))) if t in (1, 4, 224, 114) else None
                buf = []
                continue
            if cur is not None:
                buf.append(ln.rstrip("\n"))
        flush()
    go2t = {v["go"]: k for k, v in trans.items()}
    memo = {}

    def world(tid):
        if tid in memo:
            return memo[tid]
        t = trans[tid]
        if t["father"] == 0 or t["father"] not in trans:
            r = (t["pos"], t["rot"], t["scl"])
        else:
            pp, pr, ps = world(t["father"])
            lp = (t["pos"][0]*ps[0], t["pos"][1]*ps[1], t["pos"][2]*ps[2])
            rp = qrot(pr, lp)
            r = ((pp[0]+rp[0], pp[1]+rp[1], pp[2]+rp[2]), qmul(pr, t["rot"]), (ps[0]*t["scl"][0], ps[1]*t["scl"][1], ps[2]*t["scl"][2]))
        memo[tid] = r
        return r

    def gopath(go):
        names = []; tid = go2t.get(go)
        seen = 0
        while tid is not None and seen < 60:
            names.append(gos.get(trans[tid]["go"], "?"))
            f = trans[tid]["father"]
            tid = f if f in trans else None
            seen += 1
        return "/".join(reversed(names))

    out = []
    for cls, go, fields in hits:
        tid = go2t.get(go)
        wp = wr = ws = None
        if tid is not None:
            wp, wr, ws = world(tid)
        out.append({"class": cls, "go": gos.get(go, "?"), "path": gopath(go), "world_pos": [round(x, 3) for x in wp] if wp else None,
                    "world_scale": [round(x, 3) for x in ws] if ws else None, "fields": fields})
    tree = []
    if tree_re:
        rx = re.compile(tree_re, re.I)
        for g, nm in gos.items():
            if rx.search(nm):
                tid = go2t.get(g)
                wp = [round(x, 2) for x in world(tid)[0]] if tid is not None else None
                tree.append({"name": nm, "path": gopath(g), "world_pos": wp, "components": comps_by_go.get(g, [])})
    ctx = {"gos": gos, "trans": trans, "world": world, "gopath": gopath, "comps_by_go": comps_by_go}
    return out, tree, len(gos), ctx


def main():
    a = sys.argv[1:]
    if len(a) < 3:
        print(__doc__); sys.exit(1)
    scene, outp, classes = a[0], a[1], [c for c in a[2].split(",") if c]
    tree_re = a[a.index("--tree") + 1] if "--tree" in a else None
    p = scene if os.path.isabs(scene) or os.path.exists(scene) else os.path.join(EXP, "Scenes", scene)
    hits, tree, n, _ctx = scan(p, classes, tree_re)
    rel = os.path.relpath(p, ROOT).replace("\\", "/")
    with open(outp, "w", encoding="utf8") as fh:
        for h in hits:
            h["scene"] = rel
            fh.write(json.dumps(h) + "\n")
        for t in tree:
            t["scene"] = rel; t["kind"] = "tree"
            fh.write(json.dumps(t) + "\n")
    print(f"{rel}: {n} GameObjects, {len(hits)} component hits, {len(tree)} tree hits -> {outp}")


if __name__ == "__main__":
    main()
