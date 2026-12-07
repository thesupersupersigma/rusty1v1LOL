"""Extract the UI art and English texts the converted screens use into ignored/assets/ui/ (Task 10).

Usage (Pillow and UnityPy come with the venv of docs/port/skins.md):
  target/venv/bin/python -I tools/scripts/ui_assets.py

Reads data/original/ui.ron (the converted layouts: which sprites and fonts are drawn), the AssetRipper
export (sprite assets and their atlas textures, TMP font assets and their source fonts), the scene trees of
tools/scripts/ui_tree.py (ignored/re/ui/*.nodes.jsonl: the static TMP texts) and the game's localization
bundles (the string tables). Writes, all under ignored/assets/ui/ (never git):
  sprites/<name>.png   each sprite cut out of its texture (Unity's texture rect, y from the bottom)
  fonts/<TMP font asset>.<ttf|otf>   the source font of each TMP font asset the layouts name
  texts_en.ron         (tables: {<table GUID>: {<key id>: text}}, table_names: {<GUID>: name},
                        nodes: {"<scene>#<GameObject>": the TMP text as authored})
  manifest.ron         every file above with where it came from
Other languages in the build: Spanish (es) and Hebrew (he), not extracted.
"""
import glob
import json
import os
import re
import shutil
import sys

import UnityPy
from PIL import Image

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
EXP = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets")
BUNDLES = os.path.join(ROOT, "ignored/1v1.LOL/1v1_LOL_Data/StreamingAssets/aa/StandaloneWindows64")
OUT = os.path.join(ROOT, "ignored/assets/ui")
SCENES = ("MainMenu", "NormalMap")


def guid_paths():
    out = {}
    for d, _, files in os.walk(EXP):
        for f in files:
            if f.endswith(".meta"):
                with open(os.path.join(d, f), encoding="utf-8", errors="replace") as fh:
                    for ln in fh:
                        if ln.startswith("guid: "):
                            out[ln[6:].strip()] = os.path.join(d, f[:-5])
                            break
    return out


def ron_str(s):
    return json.dumps(s, ensure_ascii=False)


def sprite_png(name, paths, manifest):
    src = os.path.join(EXP, "Sprite", name + ".asset")
    text = open(src, encoding="utf-8").read()
    rd = text[text.index("  m_RD:"):]
    guid = re.search(r"texture: \{fileID: \d+, guid: (\w+)", rd).group(1)
    r = re.search(r"textureRect:\s+serializedVersion: 2\s+x: ([\d.\-e]+)\s+y: ([\d.\-e]+)\s+width: ([\d.\-e]+)\s+height: ([\d.\-e]+)", rd)
    x, y, w, h = (float(v) for v in r.groups())
    tex = paths.get(guid)
    if not tex or not os.path.exists(tex):
        print(f"sprite {name}: texture {guid} not in the export", file=sys.stderr)
        return False
    img = Image.open(tex)
    H = img.height
    box = (round(x), round(H - y - h), round(x + w), round(H - y))
    img.crop(box).save(os.path.join(OUT, "sprites", name + ".png"))
    manifest.append(("sprites/" + name + ".png", os.path.relpath(tex, ROOT) + f" rect {box}", "Sprite"))
    return True


def fonts(names, paths, manifest):
    for name in sorted(names):
        asset = glob.glob(os.path.join(EXP, "Resources", "**", name + ".asset"), recursive=True)
        if not asset:
            print(f"font {name}: no TMP font asset", file=sys.stderr)
            continue
        m = re.search(r"m_SourceFontFile: \{fileID: \d+, guid: (\w+)", open(asset[0], encoding="utf-8").read())
        src = paths.get(m.group(1)) if m else None
        if not src:
            print(f"font {name}: source font not in the export", file=sys.stderr)
            continue
        dst = os.path.join("fonts", name + os.path.splitext(src)[1])
        shutil.copyfile(src, os.path.join(OUT, dst))
        manifest.append((dst, os.path.relpath(src, ROOT), "Font"))


def tables(manifest):
    shared, strings = {}, {}
    for f in glob.glob(os.path.join(BUNDLES, "localization-assets-shared*.bundle")):
        for o in UnityPy.load(f).objects:
            if o.type.name == "MonoBehaviour":
                t = o.read_typetree()
                if "m_TableCollectionNameGuidString" in t:
                    shared[t["m_TableCollectionNameGuidString"]] = t["m_TableCollectionName"]
                    manifest.append(("texts_en.ron", os.path.relpath(f, ROOT) + " " + t["m_Name"], "Text"))
    by_name = {v: k for k, v in shared.items()}
    for f in glob.glob(os.path.join(BUNDLES, "localization-string-tables-english*.bundle")):
        for o in UnityPy.load(f).objects:
            if o.type.name != "MonoBehaviour":
                continue
            t = o.read_typetree()
            if "m_TableData" not in t:
                continue
            coll = t["m_Name"].rsplit("_", 1)[0]
            guid = by_name.get(coll)
            if guid is None:
                print(f"table {t['m_Name']}: no shared data", file=sys.stderr)
                continue
            strings[guid] = {int(e["m_Id"]): e["m_Localized"] for e in t["m_TableData"]}
    return shared, strings


def node_texts():
    out = {}
    for scene in SCENES:
        for ln in open(os.path.join(ROOT, "ignored/re/ui", scene + ".nodes.jsonl")):
            if "TextMeshProUGUI" not in ln:
                continue
            n = json.loads(ln)
            for c in n["components"]:
                if c["type"] == "TMPro.TextMeshProUGUI":
                    out[f"{scene}#{n['id']}"] = str(c["fields"].get("m_text", ""))
    return out


def main():
    ui = open(os.path.join(ROOT, "data/original/ui.ron"), encoding="utf-8").read()
    sprite_names = re.findall(r'\(\s*name: "([^"]+)",\s*size:', ui[ui.index("sprites: ["):])
    font_names = set(re.findall(r'font: "([^"]+)"', ui)) - {""}
    for d in ("sprites", "fonts"):
        os.makedirs(os.path.join(OUT, d), exist_ok=True)
    paths, manifest = guid_paths(), []
    ok = sum(sprite_png(n, paths, manifest) for n in sprite_names)
    fonts(font_names, paths, manifest)
    shared, strings = tables(manifest)
    nodes = node_texts()
    with open(os.path.join(OUT, "texts_en.ron"), "w", encoding="utf-8") as fh:
        fh.write("(\n  tables: {\n")
        for g in sorted(strings):
            fh.write(f"    {ron_str(g)}: {{\n")
            for k in sorted(strings[g]):
                fh.write(f"      {k}: {ron_str(strings[g][k])},\n")
            fh.write("    },\n")
        fh.write("  },\n  table_names: {\n")
        for g in sorted(shared):
            fh.write(f"    {ron_str(g)}: {ron_str(shared[g])},\n")
        fh.write("  },\n  nodes: {\n")
        for k in sorted(nodes):
            fh.write(f"    {ron_str(k)}: {ron_str(nodes[k])},\n")
        fh.write("  },\n)\n")
    manifest.append(("texts_en.ron", "ignored/re/ui/{MainMenu,NormalMap}.nodes.jsonl (static TMP texts)", "Text"))
    seen = set()
    with open(os.path.join(OUT, "manifest.ron"), "w", encoding="utf-8") as fh:
        fh.write("[\n")
        for path, source, kind in manifest:
            if (path, source) in seen:
                continue
            seen.add((path, source))
            fh.write(f"  (path: {ron_str(path)}, source: {ron_str(source)}, kind: {kind}),\n")
        fh.write("]\n")
    print(f"{ok}/{len(sprite_names)} sprites, {len(font_names)} fonts, {len(strings)} tables "
          f"({sum(map(len, strings.values()))} strings), {len(nodes)} node texts -> {OUT}")


if __name__ == "__main__":
    main()
