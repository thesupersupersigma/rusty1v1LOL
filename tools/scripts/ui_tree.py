"""Dump the uGUI hierarchy of a Unity scene or prefab (Task 10, docs/port/ui.md).

Usage: python3 -I tools/scripts/ui_tree.py <scene.unity|prefab.prefab> [...] [--out ignored/re/ui]

For each input writes, under --out:
  <name>.nodes.jsonl  one JSON object per GameObject: id, name, active, parent, children (in order),
                      rect (anchors, pivot, anchored position, size delta, scale, rotation z) and
                      components [{type, fields}] (MonoBehaviour fields parsed, references kept as
                      {fileID, guid}; a guid also gets "path", the export file it names)
  <name>.tree.txt     the same as an indented tree for reading and grepping: name, [off], component
                      types, rect, text ("..."), localized key (loc=<table>#<keyId>), sprite file

Reads the AssetRipper export (EXP) and ignored/re/script_guids.csv; stdlib only.
"""
import csv
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from modes_uyaml import parse_lines, parse_flow  # noqa: E402

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
EXP = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets")
HDR = re.compile(r"^--- !u!(\d+) &(-?\d+)")
KEEP = {1, 4, 224, 114, 223}


def guid_paths():
    out = {}
    for d, _, files in os.walk(EXP):
        for f in files:
            if f.endswith(".meta"):
                with open(os.path.join(d, f), encoding="utf-8", errors="replace") as fh:
                    for ln in fh:
                        if ln.startswith("guid: "):
                            out[ln[6:].strip()] = os.path.relpath(os.path.join(d, f[:-5]), EXP).replace("\\", "/")
                            break
    return out


def script_classes():
    out = {}
    with open(os.path.join(ROOT, "ignored/re/script_guids.csv"), newline="") as fh:
        for r in csv.DictReader(fh):
            out[(r["guid"], r["file_id"])] = r["class"]
    return out


def docs(path):
    cur = None
    with open(path, encoding="utf-8", errors="replace") as fh:
        for ln in fh:
            m = HDR.match(ln)
            if m:
                if cur:
                    yield cur
                cls = int(m.group(1))
                cur = (cls, int(m.group(2)), [] if cls in KEEP else None)
            elif cur and cur[2] is not None:
                cur[2].append(ln.rstrip("\n"))
    if cur:
        yield cur


def ref(v):
    return int(v.get("fileID", 0)) if isinstance(v, dict) else 0


def vec(v, *keys):
    return [float(v.get(k, 0)) for k in keys] if isinstance(v, dict) else None


def annotate(v, paths):
    """Adds "path" to every {guid: ...} reference."""
    if isinstance(v, dict):
        if "guid" in v and v["guid"] in paths:
            v["path"] = paths[v["guid"]]
        for x in v.values():
            annotate(x, paths)
    elif isinstance(v, list):
        for x in v:
            annotate(x, paths)


def dump(path, out_dir, paths, classes):
    gos, trs, comps = {}, {}, {}
    for cls, fid, lines in docs(path):
        if lines is None:
            continue
        d = parse_lines(lines)
        body = next(iter(d.values())) if d else {}
        if cls == 1:
            gos[fid] = {"id": fid, "name": str(body.get("m_Name", "")), "active": str(body.get("m_IsActive")) == "1"}
        elif cls in (4, 224):
            t = {
                "go": ref(body.get("m_GameObject")),
                "father": ref(body.get("m_Father")),
                "children": [ref(c) for c in body.get("m_Children") or []],
            }
            if cls == 224:
                q = vec(body.get("m_LocalRotation"), "x", "y", "z", "w")
                t["rect"] = {
                    "anchor_min": vec(body.get("m_AnchorMin"), "x", "y"),
                    "anchor_max": vec(body.get("m_AnchorMax"), "x", "y"),
                    "pos": vec(body.get("m_AnchoredPosition"), "x", "y"),
                    "size": vec(body.get("m_SizeDelta"), "x", "y"),
                    "pivot": vec(body.get("m_Pivot"), "x", "y"),
                    "scale": vec(body.get("m_LocalScale"), "x", "y", "z"),
                    "rot": q,
                }
            trs[fid] = t
        else:
            go = ref(body.get("m_GameObject"))
            if cls == 223:
                typ, fields = "Canvas", {k: body[k] for k in ("m_RenderMode", "m_SortingOrder", "m_OverrideSorting") if k in body}
            else:
                s = body.get("m_Script") or {}
                typ = classes.get((s.get("guid", ""), str(s.get("fileID", ""))), "?" + s.get("guid", "")[:8])
                fields = {k: v for k, v in body.items() if k not in (
                    "m_ObjectHideFlags", "m_CorrespondingSourceObject", "m_PrefabInstance", "m_PrefabAsset",
                    "m_GameObject", "m_EditorHideFlags", "m_Script", "m_EditorClassIdentifier", "m_Name")}
                annotate(fields, paths)
            comps.setdefault(go, []).append({"id": fid, "type": typ, "fields": fields})
    tr_of = {t["go"]: k for k, t in trs.items()}
    nodes = {}
    for gid, g in gos.items():
        t = trs.get(tr_of.get(gid))
        n = dict(g)
        n["parent"] = trs[t["father"]]["go"] if t and t["father"] in trs else 0
        n["children"] = [trs[c]["go"] for c in (t["children"] if t else []) if c in trs]
        n["rect"] = t.get("rect") if t else None
        n["components"] = comps.get(gid, [])
        nodes[gid] = n
    name = os.path.splitext(os.path.basename(path))[0]
    os.makedirs(out_dir, exist_ok=True)
    with open(os.path.join(out_dir, name + ".nodes.jsonl"), "w") as fh:
        for n in nodes.values():
            fh.write(json.dumps(n, separators=(",", ":")) + "\n")
    roots = [n for n in nodes.values() if n["parent"] == 0]
    with open(os.path.join(out_dir, name + ".tree.txt"), "w") as fh:
        def walk(n, depth):
            fh.write("  " * depth + line(n) + "\n")
            for c in n["children"]:
                if c in nodes:
                    walk(nodes[c], depth + 1)
        for r in roots:
            walk(r, 0)
    print(f"{name}: {len(nodes)} GameObjects, {len(roots)} roots", file=sys.stderr)


def short(t):
    return t.rsplit(".", 1)[-1]


def line(n):
    parts = [n["name"] or "<unnamed>", f"#{n['id']}"]
    if not n["active"]:
        parts.append("[off]")
    types = [short(c["type"]) for c in n["components"]]
    if types:
        parts.append("{" + ",".join(types) + "}")
    r = n["rect"]
    if r and r["anchor_min"]:
        f = lambda v: ",".join(f"{x:g}" for x in v)  # noqa: E731
        parts.append(f"a=[{f(r['anchor_min'])}..{f(r['anchor_max'])}] p=({f(r['pos'])}) s=({f(r['size'])}) pv=({f(r['pivot'])})")
    for c in n["components"]:
        fl = c["fields"]
        if c["type"] == "TMPro.TextMeshProUGUI":
            parts.append(json.dumps(str(fl.get("m_text", ""))[:60]))
        elif c["type"] == "JustPlay.Localization.LocalizedTextMeshPro":
            ls = fl.get("_localizedString") or {}
            tbl = ((ls.get("m_TableReference") or {}).get("m_TableCollectionName") or "")
            key = ((ls.get("m_TableEntryReference") or {}).get("m_KeyId") or "")
            parts.append(f"loc={str(tbl).replace('GUID:', '')[:8]}#{key}")
        elif c["type"] in ("UnityEngine.UI.Image", "UnityEngine.UI.RawImage"):
            sp = fl.get("m_Sprite") or fl.get("m_Texture") or {}
            if isinstance(sp, dict) and sp.get("path"):
                parts.append("img=" + os.path.basename(sp["path"]))
    return " ".join(parts)


def main():
    args = sys.argv[1:]
    out = os.path.join(ROOT, "ignored/re/ui")
    if "--out" in args:
        i = args.index("--out")
        out = args[i + 1]
        del args[i:i + 2]
    if not args:
        sys.exit(__doc__)
    paths, classes = guid_paths(), script_classes()
    for a in args:
        dump(a, out, paths, classes)


if __name__ == "__main__":
    main()
