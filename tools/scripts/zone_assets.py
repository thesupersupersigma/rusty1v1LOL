"""Copies the zone wall's texture (Zone_Material.mat's Texture2D_3847B41F = zone_texture.png, used by
the ZoneWall of every zone scene) from the AssetRipper rip into ignored/assets/maps/textures/ (never
committed), where crates/client/src/zone_view.rs loads it. Run from the repo root:
python -I tools/scripts/zone_assets.py"""
import pathlib, shutil, sys

# Not resolve(): on Windows that turns the setup's short drive letter back into a path over 260 characters.
root = pathlib.Path(__file__).absolute().parents[2]
src = root / "ignored/ripped/primary/Assets/Texture2D/zone_texture.png"
out = root / "ignored/assets/maps/textures"
if not src.exists():
    sys.exit(f"missing: {src}")
out.mkdir(parents=True, exist_ok=True)
shutil.copyfile(src, out / src.name)
print(f"{src.name} -> {out}")
