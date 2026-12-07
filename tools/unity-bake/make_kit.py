"""Builds the Unity bake kit (docs/port/character.md) from the AssetRipper export.

Usage: python3 -I -B tools/unity-bake/make_kit.py [--zip <path>]
Reads ignored/ripped/unity/ (read-only). Writes the mini project to ignored/unity-bake/ and zips it
for the machine that runs the bake. The kit holds the default skin's assets and every PlayerAnimator
clip, each with its .meta file, plus the Violet skin pack's (its prefab, avatar, two meshes, materials,
textures and the three clips its animator overrides, docs/port/skins.md), our editor script and the
"Doing the bake" steps as README.md. No game script goes in.
"""
import argparse, re, shutil, sys, zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "ignored/unity-bake"
ZIP = Path("/storage/actuallyStorage/rusty1v1LOL-builds/rusty1v1-unity-bake-kit.zip")
SCRIPT = "Assets/Editor/Rusty1v1Bake.cs"
PREFAB = "Resources/PolyPlayer.prefab"
CONTROLLER = "AnimatorController/PlayerAnimator.controller"
MESHES = ["Mesh/SM_Chr_Quick_01.asset", "Mesh/SM_Chr_QuickFace_01.asset"]
MATERIALS = ["Material/Quick.mat", "Material/Quick face.mat"]
OTHERS = ["Avatar/QuickAvatar.asset", "AnimatorOverrideController/QuickAnimator.overrideController"]
# The Violet pack has its own avatar and plays three clips of its own (VioletAnimator.overrideController).
VIOLET_PREFAB = "Prefabs/SkinPacks/VIOLET.prefab"
VIOLET_OVERRIDES = "AnimatorOverrideController/VioletAnimator.overrideController"
VIOLET_MESHES = ["Mesh/SM_Chr_Violet_01.asset", "Mesh/SM_Chr_VioletFace_01.asset"]
VIOLET_MATERIALS = ["Material/Violet.mat", "Material/Violet face.mat"]
VIOLET_OTHERS = ["Avatar/VioletAvatar.asset"]


def die(message):
    sys.exit(f"make_kit: {message}")


def read(path):
    return path.read_text(encoding="utf-8")


def guid_of(asset):
    match = re.search(r"^guid: ([0-9a-f]{32})$", read(Path(f"{asset}.meta")), re.M)
    return match.group(1) if match else die(f"no guid in {asset}.meta")


def resolve(assets, folder, guids):
    """The files in assets/folder that carry these guids; every guid must be found."""
    found = {}
    for meta in sorted((assets / folder).glob("*.meta")):
        asset = meta.with_suffix("")
        if asset.is_file() and guid_of(asset) in guids:
            found[guid_of(asset)] = f"{folder}/{asset.name}"
    missing = sorted(set(guids) - set(found))
    if missing:
        die(f"not in {folder}: {missing}")
    return sorted(found.values())


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--zip", type=Path, default=ZIP)
    zip_path = parser.parse_args().zip

    exports = sorted(ROOT.glob("ignored/ripped/unity/AssetRipper_export_*/ExportedProject"))
    if not exports:
        die("no AssetRipper export under ignored/ripped/unity/")
    export = exports[-1]
    assets = export / "Assets"

    prefab = read(assets / PREFAB)
    for path in MESHES + MATERIALS:
        if guid_of(assets / path) not in prefab:
            die(f"{PREFAB} does not use {path}")
    textures = set()
    for material in MATERIALS:
        textures |= set(re.findall(r"m_Texture: \{fileID: \d+, guid: ([0-9a-f]{32})", read(assets / material)))
    clips = set(re.findall(r"m_Motion: \{fileID: \d+, guid: ([0-9a-f]{32})", read(assets / CONTROLLER)))
    violet = read(assets / VIOLET_PREFAB)
    for path in VIOLET_MESHES + VIOLET_MATERIALS:
        if guid_of(assets / path) not in violet:
            die(f"{VIOLET_PREFAB} does not use {path}")
    for material in VIOLET_MATERIALS:
        textures |= set(re.findall(r"m_Texture: \{fileID: \d+, guid: ([0-9a-f]{32})", read(assets / material)))
    clips |= set(re.findall(r"m_OverrideClip: \{fileID: \d+, guid: ([0-9a-f]{32})", read(assets / VIOLET_OVERRIDES)))
    texture_files = resolve(assets, "Texture2D", textures)
    clip_files = resolve(assets, "AnimationClip", clips)
    wanted = ([PREFAB, CONTROLLER, VIOLET_PREFAB] + MESHES + MATERIALS + OTHERS + VIOLET_MESHES + VIOLET_MATERIALS
              + VIOLET_OTHERS + texture_files + clip_files)

    if OUT.exists():
        if not (OUT / SCRIPT).is_file():
            die(f"{OUT} exists but is not a kit made by this script; move it away first")
        shutil.rmtree(OUT)

    def copy(source, relative):
        target = OUT / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, target)
        return target

    for path in wanted:
        copy(assets / path, f"Assets/{path}")
        copy(assets / f"{path}.meta", f"Assets/{path}.meta")
        folder_meta = assets / f"{Path(path).parent}.meta"
        if folder_meta.is_file():
            copy(folder_meta, f"Assets/{Path(path).parent}.meta")
    # The only edit to a copied asset: the export marks meshes unreadable, the bake script reads them.
    for path in MESHES + VIOLET_MESHES:
        copy_path = OUT / "Assets" / path
        text = read(copy_path)
        if text.count("m_IsReadable: 0") != 1:
            die(f"{path}: expected one 'm_IsReadable: 0'")
        copy_path.write_bytes(text.replace("m_IsReadable: 0", "m_IsReadable: 1").encode())

    packages = read(export / "Packages/manifest.json")
    downloads = [n for n in re.findall(r'"([^"]+)":\s*"', packages) if not n.startswith("com.unity.modules.")]
    if downloads:
        die(f"the export's manifest needs packages that would be downloaded: {downloads}")
    copy(export / "Packages/manifest.json", "Packages/manifest.json")
    for name in ["ProjectVersion.txt", "TagManager.asset"]:  # the prefab uses the game's tags and layers
        copy(export / "ProjectSettings" / name, f"ProjectSettings/{name}")
    copy(ROOT / "tools/unity-bake/Rusty1v1Bake.cs", SCRIPT)
    guide = re.search(r"^## \d+\. Doing the bake\n.*?(?=^## )", read(ROOT / "docs/port/character.md"), re.M | re.S)
    if not guide:
        die("docs/port/character.md has no 'Doing the bake' section")
    (OUT / "README.md").write_bytes(guide.group(0).encode())

    files = sorted(p for p in OUT.rglob("*") if p.is_file())
    names = [p.relative_to(OUT).as_posix() for p in files]
    code = [n for n in names if n.lower().endswith((".cs", ".dll", ".asmdef", ".asmref", ".rsp"))]
    if code != [SCRIPT]:
        die(f"unexpected code in the kit: {code}")

    # Fixed order and timestamps: the same inputs give the same zip.
    staging = ROOT / "target/unity-bake-kit.zip"
    staging.parent.mkdir(exist_ok=True)
    with zipfile.ZipFile(staging, "w", zipfile.ZIP_DEFLATED) as archive:
        for path, name in zip(files, names):
            info = zipfile.ZipInfo(f"rusty1v1-unity-bake/{name}", (2026, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            archive.writestr(info, path.read_bytes())
    zip_path.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(staging, zip_path)

    def count(prefix, suffix):
        return sum(n.startswith(prefix) and n.endswith(suffix) for n in names)

    print(f"{OUT.relative_to(ROOT)}: {len(files)} files, {sum(p.stat().st_size for p in files) / 1e6:.1f} MB")
    print(f"  clips {count('Assets/AnimationClip/', '.anim')}, meshes {count('Assets/Mesh/', '.asset')},"
          f" materials {count('Assets/Material/', '.mat')}, textures {count('Assets/Texture2D/', '.png')},"
          f" prefabs {count('Assets/Resources/', '.prefab')}, avatars {count('Assets/Avatar/', '.asset')},"
          f" controllers {count('Assets/Animator', 'ontroller')}, .meta {count('Assets/', '.meta')},"
          f" scripts: only {SCRIPT}")
    print(f"{zip_path}: {zip_path.stat().st_size / 1e6:.2f} MB ({zip_path.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
