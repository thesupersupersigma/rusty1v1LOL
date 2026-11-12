"""player area: dump a prefab (default Resources/PolyPlayer.prefab) as a flat component table.

Writes ignored/re/player/<prefab>_components.txt : one block per GameObject (path, layer, tag, active)
with each component's type / script class and its non-reference fields.
Usage: python tools/scripts/player_prefab_dump.py [PrefabName]
"""
import sys, os, collections
sys.path.insert(0, os.path.dirname(__file__))
from player_yaml import *

name = sys.argv[1] if len(sys.argv) > 1 else "PolyPlayer"
path = EXP + "/Assets/Resources/%s.prefab" % name
docs = load_docs(path)
by_id = {d["file_id"]: d for d in docs}
tf_of_go, father_of_tf, go_of_tf = {}, {}, {}
for d in docs:
    if d["type"] in ("Transform", "RectTransform"):
        g = d["data"].get("m_GameObject", {}).get("fileID")
        tf_of_go[g] = d["file_id"]
        go_of_tf[d["file_id"]] = g
        father_of_tf[d["file_id"]] = d["data"].get("m_Father", {}).get("fileID", 0)


def gpath(g):
    parts = []
    n = 0
    while g and n < 60:
        n += 1
        parts.append(by_id[g]["data"].get("m_Name", "?") if g in by_id else "?")
        f = father_of_tf.get(tf_of_go.get(g), 0)
        g = go_of_tf.get(f)
    return "/".join(reversed(parts))


SKIP = {"m_ObjectHideFlags", "m_CorrespondingSourceObject", "m_PrefabInstance", "m_PrefabAsset", "m_GameObject",
        "m_EditorHideFlags", "m_EditorClassIdentifier", "m_Name", "serializedVersion"}
out = []
cnt = collections.Counter(d["type"] if d["type"] != "MonoBehaviour" else "MB:" + script_class(d["data"]) for d in docs)
out.append("# %s  documents=%d" % (path.split("ExportedProject/")[1], len(docs)))
out.append("# type histogram: " + ", ".join("%s=%d" % kv for kv in cnt.most_common()))
for d in docs:
    if d["type"] != "GameObject":
        continue
    gd = d["data"]
    out.append("\n== %s  layer=%s tag=%s active=%s" % (gpath(d["file_id"]), gd.get("m_Layer"), gd.get("m_TagString"), gd.get("m_IsActive")))
    for c in gd.get("m_Component", []):
        cid = c["component"]["fileID"]
        comp = by_id.get(cid)
        if not comp:
            out.append("  (missing %s)" % cid)
            continue
        t = comp["type"]
        if t == "MonoBehaviour":
            t = "MB:" + script_class(comp["data"])
        out.append("  - " + t)
        for k, v in comp["data"].items():
            if k in SKIP or k == "m_Script":
                continue
            if isinstance(v, dict) and set(v) <= {"fileID", "guid", "type"}:
                continue
            if isinstance(v, list) and v and all(isinstance(x, dict) and "fileID" in x for x in v):
                continue
            s = str(v)
            out.append("      %s = %s" % (k, s if len(s) < 300 else s[:300] + "..."))
of = os.path.join(os.path.dirname(__file__), "..", "..", "ignored", "re", "player", "%s_components.txt" % name)
open(of, "w", encoding="utf8").write("\n".join(out))
print("wrote", of, len(out), "lines")
