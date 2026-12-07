"""Extract the UI art and English texts the converted screens use into ignored/assets/ui/ (Task 10).

Usage (Pillow and UnityPy come with the venv of docs/port/skins.md):
  target/venv/bin/python -I tools/scripts/ui_assets.py

Reads data/original/ui.ron (the converted layouts: which sprites and fonts are drawn), the AssetRipper
export (sprite assets and their atlas textures, TMP font assets and their source fonts), the scene trees of
tools/scripts/ui_tree.py (ignored/re/ui/*.nodes.jsonl: the static TMP texts) and the game's localization
bundles (the string tables). Writes, all under ignored/assets/ui/ (never git):
  sprites/<name>.png   each sprite cut out of its texture (Unity's texture rect, y from the bottom)
  skins/<name>.png     the locker thumbnail of each skin (skins.ron `thumbnail`, the sprite asset of that
                       name anywhere in the export), cut out the same way
  fonts/<TMP font asset>.<ttf|otf>   the source font of each TMP font asset the layouts name
  texts_en.ron         (tables: {<table GUID>: {<key id>: text}}, table_names: {<GUID>: name},
                        nodes: {"<scene>#<GameObject>": the TMP text as authored},
                        modes: {<mode>: its name on the mode cards, ModesMenuSettings})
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


def sprite_png(name, paths, manifest, src=None, folder="sprites"):
    src = src or os.path.join(EXP, "Sprite", name + ".asset")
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
    img.crop(box).save(os.path.join(OUT, folder, name + ".png"))
    manifest.append((folder + "/" + name + ".png", os.path.relpath(tex, ROOT) + f" rect {box}", "Sprite"))
    return True


def skin_thumbnails(paths, manifest):
    """The locker items' pictures (`ProductData.ThumbnailPath`, `ScrollerViewItem.SetProductImage`): the
    sprite named by each skin's `thumbnail` in skins.ron; most sit under Graphics/00_MainUI/Store/."""
    ron = open(os.path.join(ROOT, "data/original/skins.ron"), encoding="utf-8").read()
    names = sorted(set(re.findall(r'thumbnail: "([^"]+)"', ron)))
    found = {}
    for d, _, files in os.walk(EXP):
        for f in files:
            if f.endswith(".asset") and f[:-6] in names:
                found.setdefault(f[:-6], os.path.join(d, f))
    ok = 0
    for n in names:
        if n not in found:
            print(f"skin thumbnail {n}: no sprite asset", file=sys.stderr)
            continue
        ok += sprite_png(n, paths, manifest, found[n], "skins")
    return ok, len(names)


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
    shared, strings, keys = {}, {}, {}
    for f in glob.glob(os.path.join(BUNDLES, "localization-assets-shared*.bundle")):
        for o in UnityPy.load(f).objects:
            if o.type.name == "MonoBehaviour":
                t = o.read_typetree()
                if "m_TableCollectionNameGuidString" in t:
                    g = t["m_TableCollectionNameGuidString"]
                    shared[g] = t["m_TableCollectionName"]
                    keys[g] = {e["m_Key"]: int(e["m_Id"]) for e in t.get("m_Entries", [])}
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
    return shared, strings, keys


def mode_names(shared, strings, keys):
    """ModesMenuSettings: each mode's display name (its table entry, by GUID and id or by table name and
    key name; else its default string)."""
    text = open(os.path.join(EXP, "Resources", "ModesMenuSettings.asset"), encoding="utf-8").read()
    by_name = {v: k for k, v in shared.items()}
    out = {}
    for block in text.split("  - ModeName: ")[1:]:
        mode = block.split("\n", 1)[0].strip()
        m = re.search(r"m_TableCollectionName: (\S+)", block)
        table = m.group(1) if m else ""
        guid = table[5:] if table.startswith("GUID:") else by_name.get(table)
        kid = int((re.search(r"m_KeyId: (\d+)", block) or [None, "0"])[1])
        kname = (re.search(r"m_Key: (\S*)", block) or [None, ""])[1]
        if not kid and kname and guid in keys:
            kid = keys[guid].get(kname, 0)
        default = re.search(r"_defaultString: (.*)", block).group(1).strip().strip("'")
        out[mode] = strings.get(guid, {}).get(kid) or default
    return out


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
    for d in ("sprites", "fonts", "skins"):
        os.makedirs(os.path.join(OUT, d), exist_ok=True)
    paths, manifest = guid_paths(), []
    ok = sum(sprite_png(n, paths, manifest) for n in sprite_names)
    thumbs = skin_thumbnails(paths, manifest)
    fonts(font_names, paths, manifest)
    shared, strings, keys = tables(manifest)
    nodes = node_texts()
    modes = mode_names(shared, strings, keys)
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
        fh.write("  },\n  modes: {\n")
        for k in sorted(modes):
            fh.write(f"    {ron_str(k)}: {ron_str(modes[k])},\n")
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
    print(f"{ok}/{len(sprite_names)} sprites, {thumbs[0]}/{thumbs[1]} skin thumbnails, {len(font_names)} fonts, {len(strings)} tables "
          f"({sum(map(len, strings.values()))} strings), {len(nodes)} node texts -> {OUT}")


if __name__ == "__main__":
    main()
