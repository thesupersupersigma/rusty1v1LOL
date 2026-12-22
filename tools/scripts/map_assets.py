"""Copies the art the map props name (data/original/maps/*.ron) from the AssetRipper rip into
ignored/assets/maps/{meshes,textures}/ (never committed). Run from the repo root:
python -I tools/scripts/map_assets.py"""
import pathlib, re, shutil, sys

# Not resolve(): on Windows that turns the setup's short drive letter back into a path over 260 characters.
root = pathlib.Path(__file__).absolute().parents[2]
rip = root / "ignored/ripped/primary/Assets"
out = root / "ignored/assets/maps"
meshes, textures = set(), set()
for f in sorted((root / "data/original/maps").glob("*.ron")):
    text = f.read_text()
    meshes |= set(re.findall(r'mesh: "([^"]+)"', text)) - {"Cube", "Plane"}
    textures |= set(re.findall(r'texture: Some\("([^"]+)"\)', text))
# Not a map prop: the client loads the BR supply crate's art itself (items_view.rs).
meshes.add("gold_lootbox_lite")
textures.add("golden_lootboxes_lite_color_map")
missing = []
for kind, names, src, ext in (("meshes", meshes, "Mesh", ".glb"), ("textures", textures, "Texture2D", ".png")):
    (out / kind).mkdir(parents=True, exist_ok=True)
    for n in sorted(names):
        s = rip / src / (n + ext)
        if s.exists():
            shutil.copyfile(s, out / kind / (n + ext))
        else:
            missing.append(str(s))
print(f"{len(meshes)} meshes, {len(textures)} textures -> {out}")
if missing:
    print("missing:", *missing, sep="\n  ")
    sys.exit(1)
