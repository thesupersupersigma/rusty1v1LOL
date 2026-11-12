"""modes: per map scene, list spawn-point parents referenced by the Map component (single / ffa / teams / dynamic) with child positions.

usage: python modes_map_spawns.py <out.csv> <scene1.unity> [scene2 ...]   (paths absolute or relative to Assets/Scenes)
Output columns: scene, parent_kind, parent_name, child_count, children_world_positions(first 24), source_path
"""
import csv, os, sys
sys.path.insert(0, os.path.dirname(__file__))
import modes_scene_extract as X

def main():
    out, scenes = sys.argv[1], sys.argv[2:]
    if scenes and scenes[0].startswith('@'):  # @listfile: one scene path per line (paths may contain spaces)
        scenes = [l.strip() for l in open(scenes[0][1:], encoding='utf8') if l.strip()]
    rows = []
    for sc in scenes:
        p = sc if os.path.exists(sc) else os.path.join(X.EXP, "Scenes", sc)
        hits, _, _, ctx = X.scan(p, ["Map"])
        trans, gos, world = ctx["trans"], ctx["gos"], ctx["world"]
        kids = {}
        for tid, t in trans.items():
            kids.setdefault(t["father"], []).append(tid)
        rel = os.path.relpath(p, X.ROOT).replace("\\", "/")
        for h in hits:
            f = h["fields"]
            refs = [("single", f.get("_singleSpawnPoints")), ("ffa", f.get("_ffaSpawnPoints")), ("teams", f.get("_teamSpawnPoints"))]
            for i, r in enumerate(f.get("_dynamicFfaSpawnPoints") or []): refs.append((f"dynamicFFA[{i}]", r))
            for i, r in enumerate(f.get("_dynamicTeamsSpawnPoints") or []): refs.append((f"dynamicTeams[{i}]", r))
            for kind, r in refs:
                tid = int(r.get("fileID", 0)) if isinstance(r, dict) else 0
                if tid not in trans:
                    continue
                ch = kids.get(tid, [])
                pos = [tuple(round(x, 1) for x in world(c)[0]) for c in ch]
                rows.append({"scene": rel.split("Scenes/")[-1], "parent_kind": kind, "parent_name": gos.get(trans[tid]["go"], "?"), "child_count": len(ch),
                             "children_world_positions": " ".join(str(q).replace(" ", "") for q in pos[:24]), "source_path": rel})
    with open(out, "w", newline="", encoding="utf8") as fh:
        w = csv.DictWriter(fh, fieldnames=["scene", "parent_kind", "parent_name", "child_count", "children_world_positions", "source_path"])
        w.writeheader(); w.writerows(rows)
    print(len(rows), "rows ->", out)

main()
