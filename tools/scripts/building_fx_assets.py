"""Extract the building pieces' visuals into ignored/assets/fx_building/ (Task 20, docs/port/client.md "Building
visuals (Task 20)").

Usage (the repo venv, docs/port/skins.md):
  target/venv/bin/python -I tools/scripts/building_fx_assets.py          # (re)write ignored/assets/fx_building/
  target/venv/bin/python -I tools/scripts/building_fx_assets.py --test   # self-checks only

Reads the AssetRipper export: the four piece prefabs (`Resources/Wall|Floor|Ramp|Roof.prefab`: `Building`,
`BuildingEffects`, the `EditLayout` tiles with their `ToggleableBuildingPart`s and arrows, the `HealthBar`, the
`Effects` particle system, the `Shake` clip) and the player's `PlayerBuildingManager` (`GameObject/PolyPlayer.prefab`:
the preview colours and the preview's slide). Writes, all under ignored/assets/fx_building/ (BUILDING_FX_ASSETS_OUT:
elsewhere), never git:
  building.ron         the numbers `crates/client/src/building_fx.rs` draws with (fields: `BuildingFx` there)
  fx.ron               the creation effects' particle systems, in `abilities.ron`'s layout (`ability_art.rs` reads it)
  textures/<name>.png  the particle textures and the ramp tiles' arrow
Positions and rotations are converted to Bevy space (mirror Z), relative to the piece's root.
"""
import os
import shutil
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ability_assets as A  # noqa: E402
from ability_assets import Doc, bevy_pos, bevy_rot, color, fid, keys, num, ron, to_root, vec  # noqa: E402

OUT = os.environ.get("BUILDING_FX_ASSETS_OUT") or os.path.join(A.ROOT, "ignored/assets/fx_building")
PIECES = ["Wall", "Floor", "Ramp", "Roof"]


def components(doc, go_id):
    """The GameObject's components: (classID, fileID)."""
    return [(doc.raw[fid(c["component"])][0], fid(c["component"])) for c in doc.get(go_id)[1]["m_Component"]]


def children(doc, go_id):
    tr = next(f for cls, f in components(doc, go_id) if cls in (4, 224))
    return [fid(doc.get(fid(ch))[1]["m_GameObject"]) for ch in doc.get(tr)[1].get("m_Children") or []]


def local(doc, go_id):
    """The GameObject's own local transform, Bevy space: position, rotation, scale."""
    tr = doc.get(next(f for cls, f in components(doc, go_id) if cls in (4, 224)))[1]
    return {"pos": bevy_pos(vec(tr["m_LocalPosition"])), "rot": bevy_rot(vec(tr["m_LocalRotation"], "xyzw")),
            "scale": vec(tr["m_LocalScale"])}


def in_root(doc, go_id):
    """The GameObject's transform relative to the prefab root, Bevy space."""
    pos, rot, scl, _, _ = to_root(doc, go_id)
    return {"pos": bevy_pos(pos), "rot": bevy_rot(rot), "scale": scl}


def behaviour(doc, go_id, field):
    """The MonoBehaviour of the GameObject that has `field`."""
    for cls, f in components(doc, go_id):
        if cls == 114 and field in doc.get(f)[1]:
            return doc.get(f)[1]
    return None


def scale_curve(path):
    """A legacy clip's scale curve (x; the Shake clip scales all three alike): keys (time, value, in, out), length."""
    doc = Doc(path)
    clip = doc.get(doc.of_class(74)[0])[1]
    ks = clip["m_ScaleCurves"][0]["curve"]["m_Curve"]
    out = [[float(num(k["time"])), float(num(k["value"]["x"])), float(num(k["inSlope"]["x"])),
            float(num(k["outSlope"]["x"]))] for k in ks]
    return out, float(num(clip["m_AnimationClipSettings"]["m_StopTime"], 1))


def piece(name, paths, textures, effects):
    doc = Doc(os.path.join(A.EXP, "Resources", name + ".prefab"))
    root = next(f for f in doc.of_class(1) if doc.get(f)[1]["m_Name"] == name
                and not fid(doc.get(next(c for k, c in components(doc, f) if k == 4))[1].get("m_Father")))
    building = behaviour(doc, root, "_destructionAnimationDelay")
    effects_mb = behaviour(doc, root, "_creationEffectParticles")
    tops = {doc.get(c)[1]["m_Name"]: c for c in children(doc, root)}
    # The health bar: a quad (Unity's built-in, 1 x 1) at its place and scale, `UI/HealthBar` with `greenred.png`.
    bar_go = fid(doc.get(fid(building["HealthBar"]))[1]["m_GameObject"])
    bar = behaviour(doc, bar_go, "_timeToShow")
    bar_t = in_root(doc, bar_go)
    rend = doc.get(next(f for cls, f in components(doc, bar_go) if cls == 23))[1]
    mat = Doc(paths[rend["m_Materials"][0]["guid"]])
    tex = mat.get(mat.of_class(21)[0])[1]["m_SavedProperties"]["m_TexEnvs"]["_MainTex"]["m_Texture"]["guid"]
    # `greenred.png` is two pixels: the filled part's colour and the rest's.
    from PIL import Image

    two = Image.open(paths[tex]).convert("RGB")
    fill, rest = ([c / 255.0 for c in two.getpixel((x, 0))] for x in (0, two.size[0] - 1))
    # The creation effect (`BuildingEffects._creationEffectParticles`), placed as its GameObject is in the piece.
    creation = None
    ps = fid(effects_mb["_creationEffectParticles"])
    if ps:
        go = fid(doc.get(ps)[1]["m_GameObject"])
        e = A.emitter(doc, ps, paths, textures, top=go)
        if e:
            e.pop("_id")
            e["subs"] = []
            # The emitter's own placement becomes the effect's (the client places the effect).
            t = in_root(doc, go)
            e["pos"], e["rot"], e["scale"] = [0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0]
            effects["building/" + name] = [e]
            creation = dict(t, effect="building/" + name)
    # The shake (`BuildingEffects._animation`, a legacy Animation on the root).
    anim = doc.get(fid(effects_mb["_animation"]))[1]
    shake, shake_length = scale_curve(paths[anim["m_Animation"]["guid"]])
    # The edit tiles: `Building.Toggleables` in order, each a cube at its place with its three colours; a roof's
    # tile moves by `diff` while off (`PyramidToggleableBuildingPart`); a ramp's arrow tiles carry an arrow (a
    # Unity plane with `arrow.png`) that the code turns about its z (`ToggleableBuildingPart.rotArr`).
    tiles = []
    for ref in building["Toggleables"]:
        mb = doc.get(fid(ref))[1]
        go = fid(mb["m_GameObject"])
        tile = dict(in_root(doc, go), name=doc.get(go)[1]["m_Name"], toggled=color(mb["toggledColor"]),
                    untoggled=color(mb["untoggledColor"]), error=color(mb["errorColor"]),
                    lift=bevy_pos(vec(mb["diff"])) if "diff" in mb else [0.0, 0.0, 0.0], arrow=None)
        if fid(mb.get("arrowObj")):
            arrow = fid(mb["arrowObj"])
            quad = children(doc, arrow)[0]
            qrend = doc.get(next(f for cls, f in components(doc, quad) if cls == 23))[1]
            qmat = Doc(paths[qrend["m_Materials"][0]["guid"]])
            guid = qmat.get(qmat.of_class(21)[0])[1]["m_SavedProperties"]["m_TexEnvs"]["_MainTex"]["m_Texture"]["guid"]
            textures["arrow"] = paths[guid]
            a = local(doc, arrow)
            tile["arrow"] = {"pos": a["pos"], "scale": a["scale"], "quad": local(doc, quad)}
        tiles.append(tile)
    return {
        "min_alpha": float(num(building["_minAlpha"])), "max_alpha": float(num(building["_maxAlpha"])),
        "destruction": float(num(building["_destructionAnimationDelay"])),
        "renderer_offset": bevy_pos(vec(building["RendererPositionOffset"])),
        "bar": {"pos": bar_t["pos"], "scale": bar_t["scale"], "show": float(num(bar["_timeToShow"])),
                "fill": fill, "rest": rest},
        "creation": creation, "shake": [tuple(k) for k in shake], "shake_length": shake_length, "tiles": tiles,
    }, tops


def manager():
    """`PlayerBuildingManager` on the player prefab: the preview's colours and its slide."""
    doc = Doc(os.path.join(A.EXP, "GameObject/PolyPlayer.prefab"))
    for f, (cls, lines) in doc.raw.items():
        if cls == 114 and any(ln.startswith("  buildingRightColor:") for ln in lines):
            mb = doc.get(f)[1]
            return {
                "slide": float(num(mb["animationDuration"])), "slide_curve": [tuple(k) for k in keys(mb["animationCurve"])],
                "right": color(mb["buildingRightColor"]), "wrong": color(mb["buildingWrongColor"]),
                "editing": color(mb["buildingEditingColor"]), "hit": color(mb["buildingHitColor"]),
            }
    raise SystemExit("no PlayerBuildingManager in PolyPlayer.prefab")


A.OPTIONAL |= {"creation", "arrow"}


def main():
    paths = A.guid_paths()
    textures, effects = {}, {"__map": True}
    pieces = {"__map": True}
    for name in PIECES:
        pieces[name], _ = piece(name, paths, textures, effects)
    os.makedirs(os.path.join(OUT, "textures"), exist_ok=True)
    table = dict(manager(), version=1, pieces=pieces,
                 # `ToggleableBuildingPart.rotArr`: the arrow's turn about z for NONE, EMPTY, LEFT, RIGHT, UP, DOWN.
                 arrow_turn=[0.0, 0.0, 90.0, 270.0, 0.0, 180.0])
    texfiles = {"__map": True}
    repeat = []
    for name, src in textures.items():
        dst = os.path.join(OUT, "textures", name + ".png")
        if src == A.DEFAULT_PARTICLE:
            A.default_particle(dst)
        else:
            shutil.copyfile(src, dst)
            meta = src + ".meta"
            if os.path.exists(meta) and any(ln.strip() == "wrapU: 0" for ln in open(meta, encoding="utf-8")):
                repeat.append(name)
        texfiles[name] = "textures/" + name + ".png"
    head = "// Written by tools/scripts/building_fx_assets.py from the AssetRipper export; docs/port/client.md.\n"
    with open(os.path.join(OUT, "building.ron"), "w", encoding="utf-8") as f:
        f.write(head + ron(table) + "\n")
    with open(os.path.join(OUT, "fx.ron"), "w", encoding="utf-8") as f:
        f.write(head + ron({"version": 2, "effects": effects, "textures": texfiles, "repeat": sorted(repeat)}) + "\n")
    print(f"{len(pieces) - 1} pieces, {len(effects) - 1} effects, {len(textures)} textures -> {OUT}")


def test():
    # The Shake clip: 1 -> 0.95 -> 1 -> 1.05 -> 1 by 0.133 s, held to 1 s.
    paths = A.guid_paths()
    textures, effects = {}, {"__map": True}
    wall, _ = piece("Wall", paths, textures, effects)
    assert [round(k[1], 2) for k in wall["shake"]] == [1.0, 0.95, 1.0, 1.05, 1.0, 1.0] and wall["shake_length"] == 1.0
    assert (wall["min_alpha"], wall["max_alpha"], wall["destruction"]) == (0.5, 1.0, 0.25)
    assert len(wall["tiles"]) == 9 and wall["tiles"][0]["name"] == "TopLeft"
    # The top-left tile of the wall: 0.34 of 5 m to the left, 0.34 of 3.5 m up; 1.6 x 1.12 x 0.101 m.
    t = wall["tiles"][0]
    assert all(abs(a - b) < 1e-4 for a, b in zip(t["pos"], [-1.7, 1.19, 0.0])), t["pos"]
    assert all(abs(a - b) < 1e-4 for a, b in zip(t["scale"], [1.6, 1.12, 0.101])), t["scale"]
    ramp, _ = piece("Ramp", paths, textures, effects)
    assert sum(1 for t in ramp["tiles"] if t["arrow"]) == 4 and "arrow" in textures
    roof, _ = piece("Roof", paths, textures, effects)
    # `PyramidToggleableBuildingPart.diff` is 0.2 m in the prefab (the code default is 1).
    assert roof["tiles"][0]["lift"] == [0.0, 0.2, 0.0]
    assert "building/Wall" in effects and manager()["slide"] == 0.04
    print("building_fx_assets.py: self-checks pass")


if __name__ == "__main__":
    test() if "--test" in sys.argv else main()
