"""player area: stream a scene .unity and print the serialized fields of chosen script classes (and cameras).

Usage: python tools/scripts/player_scene_extract.py <Scenes/relative/path.unity> Class1,Class2 [--cameras]
Prints GameObject name + fields per match. Memory-light: only matching docs are parsed.
"""
import sys, os, re
sys.path.insert(0, os.path.dirname(__file__))
from player_yaml import *

scene = sys.argv[1]
want = set(sys.argv[2].split(",")) if len(sys.argv) > 2 and sys.argv[2] else set()
cams = "--cameras" in sys.argv
path = EXP + "/Assets/Scenes/" + scene
lut = script_lut()
go_name, hits, cam_hits = {}, [], []
SC = re.compile(r"m_Script: \{fileID: (-?\d+), guid: ([0-9a-f]{32})")
for cid, fid, lines in iter_raw(path):
    if cid == 1:
        for l in lines:
            if l.startswith("  m_Name:"):
                go_name[fid] = l[9:].strip()
                break
    elif cid == 114:
        for l in lines:
            s = SC.search(l)
            if s:
                r = lut.get((s.group(2), int(s.group(1))))
                if r and r["class"] in want:
                    hits.append(parse_lines(cid, fid, lines))
                break
    elif cid == 20 and cams:
        cam_hits.append(parse_lines(cid, fid, lines))
SKIP = {"m_ObjectHideFlags", "m_CorrespondingSourceObject", "m_PrefabInstance", "m_PrefabAsset", "m_EditorHideFlags", "m_EditorClassIdentifier", "m_Script", "m_Name"}
for h in hits + cam_hits:
    d = h["data"]
    g = d.get("m_GameObject", {}).get("fileID")
    cls = script_class(d) if h["class_id"] == 114 else "Camera"
    print("== %s on '%s' (fileID %s)" % (cls, go_name.get(g), h["file_id"]))
    for k, v in d.items():
        if k in SKIP or k == "m_GameObject":
            continue
        if isinstance(v, dict) and set(v) <= {"fileID", "guid", "type"}:
            continue
        s = str(v)
        print("   %s = %s" % (k, s if len(s) < 260 else s[:260] + "..."))
