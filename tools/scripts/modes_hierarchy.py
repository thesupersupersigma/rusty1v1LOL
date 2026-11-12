"""modes: print a scene's GameObject hierarchy to depth N with descendant counts and component classes.

usage: python modes_hierarchy.py <scene.unity> <out.txt> [depth=3] [maxchildren=40]
"""
import os, sys, collections
sys.path.insert(0, os.path.dirname(__file__))
import modes_scene_extract as X

def main():
    sc, out = sys.argv[1], sys.argv[2]
    depth = int(sys.argv[3]) if len(sys.argv) > 3 else 3
    maxc = int(sys.argv[4]) if len(sys.argv) > 4 else 40
    p = sc if os.path.exists(sc) else os.path.join(X.EXP, "Scenes", sc)
    _, _, n, ctx = X.scan(p, [])
    trans, gos, cbg, world = ctx["trans"], ctx["gos"], ctx["comps_by_go"], ctx["world"]
    kids = collections.defaultdict(list)
    for tid, t in trans.items():
        kids[t["father"]].append(tid)
    cnt = {}
    def count(tid):
        if tid in cnt: return cnt[tid]
        c = 1 + sum(count(k) for k in kids.get(tid, []))
        cnt[tid] = c
        return c
    lines = [f"{os.path.basename(p)}: {n} GameObjects"]
    def show(tid, d):
        t = trans[tid]
        comps = [c.split(".")[-1] for c in cbg.get(t["go"], [])]
        pos = tuple(round(v, 1) for v in world(tid)[0]) if not t["ui"] else "ui"
        lines.append("  " * d + f"{gos.get(t['go'],'?')} [{count(tid)}] {pos} {','.join(comps[:6])}")
        if d + 1 < depth:
            ch = sorted(kids.get(tid, []), key=lambda k: -count(k))
            for k in ch[:maxc]:
                show(k, d + 1)
            if len(ch) > maxc:
                lines.append("  " * (d + 1) + f"... +{len(ch)-maxc} more")
    roots = [tid for tid, t in trans.items() if t["father"] == 0 or t["father"] not in trans]
    for r in sorted(roots, key=lambda k: -count(k)):
        show(r, 0)
    open(out, "w", encoding="utf8").write("\n".join(lines))
    print(len(lines), "lines ->", out)
main()
