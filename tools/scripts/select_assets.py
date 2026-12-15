"""Copies the first-playable assets out of the AssetRipper rips into ignored/assets/ and writes manifest.ron.

Run from anywhere: python -I tools/scripts/select_assets.py (tools/gen-data.sh does)
Read-only on ignored/ripped and ignored/re; only writes under ignored/assets/. Re-running overwrites the copies.
How each pick was found is in docs/port/assets.md.
"""
import csv, hashlib, json, os, re, shutil, sys

IGN = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "ignored")
HERE = os.path.join(IGN, "assets")
PRIMARY = os.path.join(IGN, "ripped", "primary")  # manifest `source` is relative to this
UNITY = "../unity/AssetRipper_export_20261111_234728/ExportedProject/Assets"
RE = os.path.join(IGN, "re")

entries = []  # (name, path, source, kind, note)


def md5(p):
    return hashlib.md5(open(p, "rb").read()).hexdigest()


def dup_note(src_abs):
    """AssetRipper suffixes name clashes with _0, _1...; say whether the siblings are byte-identical."""
    d, f = os.path.split(src_abs)
    stem, ext = os.path.splitext(f)
    base = re.sub(r"_\d$", "", stem)
    sibs = sorted(x for x in os.listdir(d) if x != f and re.fullmatch(re.escape(base) + r"(_\d)?" + re.escape(ext), x))
    if not sibs:
        return ""
    h = md5(src_abs)
    same = [s for s in sibs if md5(os.path.join(d, s)) == h]
    diff = [s for s in sibs if s not in same]
    out = " Byte-identical duplicates: " + ", ".join(same) + "." if same else ""
    return out + (" Differing same-base variants (not used): " + ", ".join(diff) + "." if diff else "")


def add(name, dest, source, kind, note=""):
    src_abs = os.path.normpath(os.path.join(PRIMARY, source))
    if not os.path.isfile(src_abs):
        sys.exit(f"missing source: {source}")
    dest_abs = os.path.join(HERE, dest)
    os.makedirs(os.path.dirname(dest_abs), exist_ok=True)
    shutil.copyfile(src_abs, dest_abs)
    entries.append((name, dest, source, kind, (note + dup_note(src_abs)).strip()))


# --- player -----------------------------------------------------------------
add("player/polyplayer", "player/PolyPlayer.glb", "Assets/Resources/PolyPlayer.glb", "Mesh",
    "Resources/PolyPlayer.prefab hierarchy: 65-bone QUICK skeleton as plain nodes, face meshes, jetpack. "
    "No skin, no animations (AssetRipper glTF export never writes skins); the 10 body SkinnedMeshRenderers were inactive so are absent.")
add("player/body_quick", "player/SM_Chr_Quick_01.glb", "Assets/Mesh/SM_Chr_Quick_01.glb", "SkinnedMesh",
    "Default skin body (QUICK SkinPack part, (inferred) default = plain Quick). Has JOINTS_0/WEIGHTS_0 but no glTF skin; "
    "bind poses + bone hashes are in player/SM_Chr_Quick_01.asset, bone order in player/PolyPlayer.prefab (m_Bones).")
add("player/body_quick_albedo", "player/Quick_Albedo.png", "Assets/Texture2D/Quick_Albedo.png", "Texture",
    "Material Quick.mat _BaseMap for body_quick.")
add("player/body_quick_specular", "player/Quick_Specular.png", "Assets/Texture2D/Quick_Specular.png", "Texture",
    "Material Quick.mat _SpecularColor2 (toon shader) for body_quick.")
add("player/body_quick_mesh_yaml", "player/SM_Chr_Quick_01.asset", UNITY + "/Mesh/SM_Chr_Quick_01.asset", "UnityYaml",
    "Unity Mesh YAML: m_BindPose, m_BoneNameHashes, m_RootBoneNameHash, needed to build the glTF skin.")
add("player/prefab_yaml", "player/PolyPlayer.prefab", UNITY + "/Resources/PolyPlayer.prefab", "UnityYaml",
    "Prefab YAML: SkinnedMeshRenderer m_Bones order, Animator (avatar + controller refs), colliders.")
add("player/avatar_quick", "player/QuickAvatar.asset", UNITY + "/Avatar/QuickAvatar.asset", "UnityYaml",
    "Humanoid Avatar of the QUICK SkinPack (SkinPack.PackAvatar); needed to turn muscle curves into bone rotations.")
add("player/animator_controller", "player/PlayerAnimator.controller", UNITY + "/AnimatorController/PlayerAnimator.controller", "UnityYaml",
    "PlayerAnimator (QuickAnimator.overrideController overrides nothing); 6 layers, states in re/player/animator_states_PlayerAnimator.txt.")

# Every motion PlayerAnimator references, resolved by guid (the _0 names are the referenced ones, not duplicates).
U_ABS = os.path.normpath(os.path.join(PRIMARY, UNITY))
ctrl = open(os.path.join(U_ABS, "AnimatorController/PlayerAnimator.controller"), encoding="utf8").read()
want = set(re.findall(r"m_Motion: \{fileID: \d+, guid: ([0-9a-f]+)", ctrl))
clips = {}
for f in os.listdir(os.path.join(U_ABS, "AnimationClip")):
    if f.endswith(".anim.meta"):
        g = re.search(r"guid: ([0-9a-f]+)", open(os.path.join(U_ABS, "AnimationClip", f), encoding="utf8").read()).group(1)
        if g in want:
            clips[g] = f[:-5]
if len(clips) != len(want):
    sys.exit(f"unresolved PlayerAnimator motions: {sorted(want - set(clips))}")
for f in sorted(clips.values()):
    add("player/anim/" + f[:-5], "player/anim/" + f, UNITY + "/AnimationClip/" + f, "Animation",
        "Unity AnimationClip YAML, humanoid muscle curves (m_FloatCurves); retarget via player/avatar_quick.")

# --- building ---------------------------------------------------------------
for piece in ["Wall", "Floor", "Ramp", "Roof"]:
    add(f"building/{piece.lower()}_prefab", f"building/{piece}.glb", f"Assets/Resources/{piece}.glb", "Mesh",
        f"Resources/{piece}.prefab: every edit option + edit-layout tiles + health bar as nodes, textures embedded (Builds_Brick).")
opts = {}
for r in csv.DictReader(open(os.path.join(RE, "building", "piece_options.csv"), encoding="utf8")):
    opts.setdefault((r["piece"], r["mesh"]), []).append(f'{r["option_index (BuildingShapeState.ChildIndex)"]} {r["option_name"]}')
for (piece, mesh), used in opts.items():
    add(f"building/{piece.lower()}/{mesh}", f"building/{piece.lower()}/{mesh}.glb", f"Assets/Mesh/{mesh}.glb", "Mesh",
        f"{piece} option(s) {'; '.join(used)} (re/building/piece_options.csv). Untextured; use building/brick_albedo.")
add("building/brick_albedo", "building/Brick_builds_color_map.png", "Assets/Texture2D/Brick_builds_color_map.png", "Texture",
    "Builds_Brick.mat _BaseMap (default build material).")

# --- weapons (re/combat/weapons.csv model_prefab) -----------------------------
for name, f, ids in [
    ("weapons/pickaxe", "Pickaxe_0", "defaultpickaxe(+_br, _loadout), melee.pickaxe; all pickaxe skins are child nodes, default = Pickaxe_Default (inferred)"),
    ("weapons/pistol_9mm", "9mmPistol", "9mmpistol, 9mmpistol_br_1..5"),
    ("weapons/assault_rifle", "ARPoly", "scar, ak_br_1..5, ar.default (SCAR and Default Assault Rifle share this model)"),
    ("weapons/shotgun", "ShotgunPoly", "shotgun.default, pump_shotgun, shotgun_br_1..5"),
    ("weapons/sniper", "Sniper", "sniper.default (sniper_br_* use SemiAutoSniper instead)"),
]:
    add(name, f"weapons/{f}.glb", f"Assets/PrefabHierarchyObject/{f}.glb", "Mesh",
        f"GameObject/{f}.prefab, weapons {ids}. Textures embedded, muzzle FX quads included.")

# --- textures -----------------------------------------------------------------
add("textures/ground", "textures/new_ground.png", "Assets/Texture2D/new_ground.png", "Texture",
    "NormalMap GroundFloor (builtin Cube scaled 100x1x100) material Ground08.mat _BaseMap, tiling 10x10, offset 0.25,0.25.")

# --- audio (AudioClipType -> clip via Resources/audio/AudioClipsMapping.asset) --
for name, f, note in [
    ("audio/shot_pistol", "Pistol_SingleShot.ogg", "(inferred) by name: 9mm ShootSound=55 has no AudioClipsMapping entry."),
    ("audio/shot_ar", "Rifle_SingleShot.ogg", "SingleShotAssaultRifle (7), volume 0.2."),
    ("audio/shot_shotgun", "Shotgun_SingleShot.ogg", "SingleShotShotgun (9), volume 0.2."),
    ("audio/shot_sniper", "Sniper_SingleShot.ogg", "SingleShotSniper (5), volume 0.2."),
    ("audio/melee_swing_1", "woosh1.ogg", "MeleeSwing (44, random of 2), volume 0.65."),
    ("audio/melee_swing_2", "woosh2.ogg", "MeleeSwing (44, random of 2), volume 0.65."),
    ("audio/melee_hit", "Axe Body Hit.ogg", "MeleeHit (45), volume 0.65."),
    ("audio/hit_body", "Bullet Hit Enemy_Body.ogg", "BulletHitEffect (12), volume 0.45."),
    ("audio/hit_head", "Bullet Hit Enemy_Headshot.ogg", "HeadShotEffect (13), volume 0.45."),
    ("audio/hit_building_1", "Bullet Hit Building 1.ogg", "BulletHitBuilding (11, random of 2), volume 0.35."),
    ("audio/hit_building_2", "Bullet Hit Building 2.ogg", "BulletHitBuilding (11, random of 2), volume 0.35."),
    ("audio/hit_me_1", "Bullet Hit Me_1.ogg", "BulletHitMe (14, random of 2), volume 0.35."),
    ("audio/hit_me_2", "Bullet Hit Me_2.ogg", "BulletHitMe (14, random of 2), volume 0.35."),
    ("audio/build_place", "IMPACT_Wood_Plank_On_Wood_Pile_13_mono.ogg", "BuildingPlace (15), volume 1."),
    ("audio/build_destroy", "Building_Destruction.ogg", "BuildingDestruction (17), volume 0.25."),
    ("audio/edit_start", "Edit Building Tiles_Pressing G.ogg", "EditStart (20), volume 0.3."),
    ("audio/edit_tile", "Selecting Individual Building Tiles.ogg", "EditTile (21), volume 0.1."),
    ("audio/edit_finish", "Execute Edit.ogg", "EditFinish (22), volume 0.15."),
]:
    add(name, "audio/" + f, "Assets/AudioClip/" + f, "Audio", note)


# --- built later --------------------------------------------------------------
# The real character: tools/charbake makes it from the one-time Unity bake (docs/port/character.md).
# It is marked optional, so assetcheck accepts its absence and the client keeps the capsule.
OPTIONAL = {"player/character"}
entries.append(("player/character", "player/character.glb", "../../unity-bake-output/character.json", "SkinnedMesh",
                "The default skin with skeleton and clips, built by tools/charbake from the Unity bake."))

# The skins: tools/scripts/extract_skins.py reads them from the build and `charbake skin --all` makes the
# GLBs (docs/port/skins.md). Optional like the character, so a missing one means the fallback chain.
INVENTORY = os.path.join(RE, "skins", "inventory.json")
if os.path.isfile(INVENTORY):
    for sk in json.load(open(INVENTORY))["skins"]:
        name = "player/skin/" + sk["id"]
        OPTIONAL.add(name)
        entries.append((name, "player/skins/%s.glb" % sk["id"], "../../re/skins/%s/character.json" % sk["id"], "SkinnedMesh",
                        "Skin %s (%s pack, body %s), built by charbake skin from the skinpacks bundle." % (sk["name"], sk["pack"], sk["body"])))

# --- manifest.ron (same layout as rusty1v1_data::io::to_ron: pretty, 2-space indent) --
def s(v):
    return '"' + v.replace("\\", "\\\\").replace('"', '\\"') + '"'


entries.sort()
names = [e[0] for e in entries]
assert len(names) == len(set(names)), "duplicate logical names"
lines = ["["]
for name, path, source, kind, note in entries:
    lines += ["  (", f"    name: {s(name)},", f"    path: {s(path)},", f"    source: {s(source)},",
              f"    kind: {kind},", f"    note: {s(note)},"]
    lines += ["    optional: true,", "  ),"] if name in OPTIONAL else ["  ),"]
lines.append("]")
open(os.path.join(HERE, "manifest.ron"), "w", encoding="utf8", newline="\n").write("\n".join(lines) + "\n")
print(f"{len(entries)} entries written")
