"""building area: dump the IntersectionPoints (support / overlap probe points) of every option of every build piece.

For each Resources/{Wall,Floor,Ramp,Roof}.prefab and each BuildingOption/DoorOption child of the piece root, reads the
referenced IntersectionPoints MonoBehaviour (Points[] = {IsEdge, pointTransform}) and resolves each point's position in
the PIECE ROOT's local space (option offset included, root transform excluded).
Writes ignored/re/building/intersection_points.csv. Read-only on the export.
"""
import csv, os, re, sys
sys.path.insert(0, os.path.dirname(__file__))
import building_prefab_dump as bp

def run(piece, w):
    path = os.path.join(bp.EXP, "Resources", piece + ".prefab")
    docs = bp.parse(path)
    trs = {i: d for i, d in docs.items() if d["type"] == 4}
    info = {}
    for i, t in trs.items():
        info[i] = {"go": int(re.search(r"fileID: (-?\d+)", bp.field(t, "m_GameObject")).group(1)),
                   "father": int(re.search(r"fileID: (-?\d+)", bp.field(t, "m_Father")).group(1)),
                   "q": bp.block_vec(t, "m_LocalRotation"), "p": bp.block_vec(t, "m_LocalPosition"), "s": bp.block_vec(t, "m_LocalScale")}
    root = [i for i, t in info.items() if t["father"] == 0][0]
    def local_in_root(tid):
        # compose from tid up to (but excluding) root
        chain = []
        cur = tid
        while cur != root and cur in info:
            chain.append(info[cur]); cur = info[cur]["father"]
        pos = [0.0, 0.0, 0.0]; q = [0, 0, 0, 1]; s = [1, 1, 1]
        for t in reversed(chain):
            sp = [t["p"][k] * s[k] for k in range(3)]
            r = bp.qrot(q, sp)
            pos = [pos[k] + r[k] for k in range(3)]
            q = bp.qmul(q, t["q"]); s = [s[k] * t["s"][k] for k in range(3)]
        return pos
    names = {i: bp.field(d, "m_Name") for i, d in docs.items() if d["type"] == 1}
    kids = [j for j, t in info.items() if t["father"] == root]
    # order children like transform m_Children order of the root
    ch = []
    for l in trs[root]["lines"]:
        m = re.match(r"  - \{fileID: (-?\d+)\}", l)
        if m: ch.append(int(m.group(1)))
    mb_by_go = {}
    for i, d in docs.items():
        if d["type"] == 114:
            g = bp.field(d, "m_GameObject")
            if g: mb_by_go.setdefault(int(re.search(r"fileID: (-?\d+)", g).group(1)), []).append(d)
    src = f"ignored/ripped/.../Assets/Resources/{piece}.prefab"
    idx = 0
    for c in ch:
        go = info[c]["go"]
        ip = None
        for d in mb_by_go.get(go, []):
            f = bp.field(d, "IntersectionPoints")
            if f is not None:
                ip = int(re.search(r"fileID: (-?\d+)", f).group(1))
        is_option = any(bp.field(d, "Parts") is not None or bp.field(d, "IntersectionPoints") is not None for d in mb_by_go.get(go, []))
        if not is_option:
            continue
        pts = []
        if ip and ip in docs:
            lines = docs[ip]["lines"]
            k = 0
            while k < len(lines):
                if lines[k].startswith("  - IsEdge:"):
                    edge = int(lines[k].split(":")[1])
                    tid = int(re.search(r"fileID: (-?\d+)", lines[k + 1]).group(1))
                    pts.append((edge, local_in_root(tid)))
                    k += 2
                else:
                    k += 1
        for n, (edge, p) in enumerate(pts):
            w.writerow([piece, idx, names[go], n, edge, round(p[0], 4), round(p[1], 4), round(p[2], 4), src])
        idx += 1
    print(piece, "options", idx)

if __name__ == "__main__":
    w = csv.writer(open(os.path.join(bp.OUT, "intersection_points.csv"), "w", newline="", encoding="utf8"))
    w.writerow(["piece", "option_index", "option_name", "point_index", "is_edge", "x", "y", "z", "source"])
    for p in ["Wall", "Floor", "Ramp", "Roof"]:
        run(p, w)
