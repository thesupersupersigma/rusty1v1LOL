"""Extract the skins' effects and the player's body effects into ignored/assets/fx_skins/ (Task 20,
docs/port/skins.md §6 and docs/port/abilities.md "Combust").

Usage (the repo venv, docs/port/skins.md):
  target/venv/bin/python -I tools/scripts/skin_fx_assets.py          # (re)write ignored/assets/fx_skins/
  target/venv/bin/python -I tools/scripts/skin_fx_assets.py --test   # self-checks only

Reads the AssetRipper export:
  * the skin packs (`Prefabs/SkinPacks/*.prefab`): `SkinPack.SpecialEffectsDictionary` (the GameObjects a body part
    switches on: particle systems on bones, some held upright by `StaticTransform`, the Jade Dragon's head on its
    `PathCreator` path with its `LocalTrailRenderer` line) and `MenuSpecialEffectContainer` (menu only);
  * the player (`GameObject/PolyPlayer.prefab`): `PlayerEffects` (`_dissolveLength`, `_ultimateReadyTintEffect`,
    the spawn effect, the death effect prefab) and its `DissolveEffect` material (`PlayerDissolve_0.mat`);
  * the abilities' tints (`Combust UX.asset`, `Dash UX.asset`) and the `Burning` HUD effect of
    `Scenes/Maps/NormalMap.unity` (its background image, clips and UI particle system).
Writes, all under ignored/assets/fx_skins/ (SKIN_FX_ASSETS_OUT: elsewhere), never git:
  skins.ron            what `crates/client/src/skin_fx.rs` reads (fields there)
  fx.ron               the particle systems and lines, in `abilities.ron`'s layout (`ability_art.rs` reads it)
  textures/, meshes/   their textures and mesh particles' meshes
An effect's place is given in its bone's frame of the skin's GLB (AssetRipper's GLBs mirror X; the effect's own
data is in Bevy space, mirror Z, hence the half turn about Y: docs/port/skins.md §6).
"""
import math
import os
import shutil
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ability_assets as A  # noqa: E402
from ability_assets import (Doc, bevy_pos, bevy_rot, color, fid, gradient, keys, look_of, num, quat_mul, quat_rot,  # noqa: E402
                            ron, vec)
from building_fx_assets import children, components  # noqa: E402

OUT = os.environ.get("SKIN_FX_ASSETS_OUT") or os.path.join(A.ROOT, "ignored/assets/fx_skins")
PACKS = os.path.join(A.EXP, "Prefabs/SkinPacks")
# Samples per Bezier segment of a `PathCreator` path (its own vertex path splits finer; the client walks the
# polyline by distance, as `VertexPath.GetPointAtDistance` does).
SAMPLES = 16


def transform_of(doc, go):
    return doc.get(next(f for cls, f in components(doc, go) if cls in (4, 224)))[1]


def parent(doc, go):
    f = fid(transform_of(doc, go).get("m_Father"))
    return fid(doc.get(f)[1]["m_GameObject"]) if f else 0


def trs(doc, go):
    t = transform_of(doc, go)
    return vec(t["m_LocalPosition"]), vec(t["m_LocalRotation"], "xyzw"), vec(t["m_LocalScale"])


def compose(a, b):
    """Parent `a` o child `b`, each (pos, rot, scale), Unity space."""
    (ap, ar, asc), (bp, br, bs) = a, b
    return ([x + y for x, y in zip(ap, quat_rot(ar, [s * p for s, p in zip(asc, bp)]))], quat_mul(ar, br),
            [x * y for x, y in zip(asc, bs)])


IDENTITY = ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0])


def relative(doc, go, top):
    """`go` in the frame of its ancestor `top` (Unity space); identity for `top` itself."""
    out = IDENTITY
    while go and go != top:
        out = compose(trs(doc, go), out)
        go = parent(doc, go)
    return out


def quat_inv(q):
    return [-q[0], -q[1], -q[2], q[3]]


def in_bone(t):
    """A Unity transform under a bone -> the Bevy transform under that bone's node of the skin's GLB: the GLB's
    frames mirror X, the effect's own data mirrors Z, so T(Mx t) R(Mx r Mx) RotY(pi) S."""
    p, q, s = t
    turn = [0.0, 1.0, 0.0, 0.0]
    return {"pos": [-p[0] + 0.0, p[1], p[2]], "rot": quat_mul([q[0], -q[1] + 0.0, -q[2] + 0.0, q[3]], turn), "scale": s}


def behaviours(doc, go):
    return [doc.get(f)[1] for cls, f in components(doc, go) if cls == 114]


def static_rotation(doc, go):
    """`StaticTransform._freezeRotation`: the world rotation the GameObject is held at (Unity), else None."""
    for mb in behaviours(doc, go):
        if "_freezeRotation" in mb and int(num(mb["_freezeRotation"])) and fid(mb.get("_transform")):
            return vec(mb["_fixedRotation"], "xyzw")
    return None


def systems_under(doc, go):
    """The particle systems of `go` and below, with their GameObjects."""
    out = []
    stack = [go]
    while stack:
        g = stack.pop()
        out += [(f, g) for cls, f in components(doc, g) if cls == 198]
        stack += children(doc, g)
    return sorted(out)


def effect(doc, top, paths, textures):
    """The particle systems under GameObject `top` as one effect, placed relative to `top` (Bevy space). A child
    held at a world rotation (`StaticTransform`) under a root held at one keeps the difference of the two."""
    subs = set()
    for f in doc.of_class(198):
        sm = doc.get(f)[1].get("SubModule") or {}
        raw = sm.get("subEmitters") or [] if int(num(sm.get("enabled"))) else []
        subs |= {fid(x.get("emitter")) for x in (raw if isinstance(raw, list) else [raw]) if isinstance(x, dict)}
    held = static_rotation(doc, top)
    out = []
    for f, go in systems_under(doc, top):
        e = A.emitter(doc, f, paths, textures, top, None, None, subs)
        if not e:
            continue
        pos, rot, scl = relative(doc, go, top)
        own = static_rotation(doc, go)
        if held and own and go != top:
            rot = quat_mul(quat_inv(held), own)
        e["pos"], e["rot"], e["scale"] = bevy_pos(pos), bevy_rot(rot), scl
        out.append(e)
    index = {e["_id"]: i for i, e in enumerate(out)}
    for e in out:
        e["subs"] = [dict(s, system=index[s["system"]]) for s in e["subs"] if s["system"] in index]
    for e in out:
        del e["_id"]
    return out


def bezier(points, closed):
    """A `BezierPath`'s cubic segments (anchor, control, control, anchor; a closed path's last segment returns to
    the first anchor) sampled as a polyline."""
    n = len(points)
    segments = n // 3
    out = []
    for i in range(segments):
        a, b, c = points[i * 3], points[i * 3 + 1], points[i * 3 + 2]
        d = points[(i * 3 + 3) % n] if closed else points[i * 3 + 3]
        for k in range(SAMPLES):
            t = k / SAMPLES
            u = 1 - t
            out.append([u * u * u * a[j] + 3 * u * u * t * b[j] + 3 * u * t * t * c[j] + t * t * t * d[j]
                        for j in range(3)])
    if not closed:
        out.append(points[-1])
    return out


def apply(t, p):
    pos, rot, scl = t
    return [a + b for a, b in zip(pos, quat_rot(rot, [s * x for s, x in zip(scl, p)]))]


def dragon(doc, top, paths, textures, lines, name):
    """`JadeDragonSkinVFX`: the head (`PathFollower` on a `PathCreator` path, both under the effect) and the line
    behind it (`LocalTrailRenderer`: the head's local positions, one every `distIncrement`, the last
    `maxPositions`), all in the effect's frame (Bevy space)."""
    trail = next((mb for mb in behaviours(doc, top) if "distIncrement" in mb), None)
    line = next((doc.get(f)[1] for cls, f in components(doc, top) if cls == 120), None)
    if not trail or not line:
        return None
    head = fid(doc.get(fid(trail["objToFollow"]))[1]["m_GameObject"])
    follower = next(mb for mb in behaviours(doc, head) if "pathCreator" in mb)
    creator = doc.get(fid(follower["pathCreator"]))[1]
    path_go = fid(creator["m_GameObject"])
    bez = creator["editorData"]["_bezierPath"]
    closed = int(num(bez.get("isClosed"))) == 1
    frame = relative(doc, path_go, top)
    pts = [bevy_pos(apply(frame, p)) for p in bezier([vec(p) for p in bez["points"]], closed)]
    par = line["m_Parameters"]
    mats = [m for m in (line.get("m_Materials") or []) if isinstance(m, dict)]
    lines[name] = {
        "points": [], "width": float(num(par.get("widthMultiplier"), 1)), "width_curve": keys(par.get("widthCurve")),
        "color": gradient(par["colorGradient"]), "texture_mode": int(num(par.get("textureMode"))),
        "texture_scale": vec(par.get("textureScale") or {}, "xy"), "material": look_of(mats[0] if mats else None, paths, textures),
        "clip": {"__map": True}, "clip_length": 0.0,
    }
    return {
        "head": head, "path": [tuple(p) for p in pts], "closed": closed, "speed": float(num(follower["speed"])),
        "spacing": float(num(trail["distIncrement"])),
        "points": int(num(trail["maxPositions"])) if int(num(trail.get("limitTrailLength"))) else 0, "line": name,
    }


def pack(path, paths, textures, effects, lines):
    """The pack's body parts with effects: {part: [attachment]}."""
    doc = Doc(path)
    name = os.path.splitext(os.path.basename(path))[0]
    skin = next((doc.get(f)[1] for f, (cls, ls) in doc.raw.items()
                 if cls == 114 and any(ln.startswith("  SpecialEffectsDictionary:") for ln in ls)), None)
    if not skin:
        return {}
    # The skeleton: every Transform a SkinnedMeshRenderer binds, and the rig's `Root`.
    bones = set()
    for f in doc.of_class(137):
        for b in doc.get(f)[1].get("m_Bones") or []:
            if fid(b):
                bones.add(fid(doc.get(fid(b))[1]["m_GameObject"]))
    menu = fid(skin.get("MenuSpecialEffectContainer"))
    d = skin["SpecialEffectsDictionary"]
    out = {}
    for part, value in zip(d.get("m_keys") or [], d.get("m_values") or []):
        entries = []
        for i, ref in enumerate(value.get("data") or []):
            top = fid(ref)
            if not top:
                continue
            # The nearest bone above, and the effect's place under it.
            bone, at = parent(doc, top), trs(doc, top)
            in_menu = False
            while bone and bone not in bones and doc.get(bone)[1]["m_Name"] != "Root":
                in_menu |= bone == menu
                at = compose(trs(doc, bone), at)
                bone = parent(doc, bone)
            if not bone:
                continue
            key = f"skin/{name}/{part}/{i}"
            entry = dict(in_bone(at), bone=doc.get(bone)[1]["m_Name"], effect=key, menu=in_menu, upright=None, dragon=None)
            held = static_rotation(doc, top)
            if held:
                entry["upright"] = bevy_rot(held)
            snake = dragon(doc, top, paths, textures, lines, key + "/line")
            if snake:
                # The head's own systems are the effect; it moves along the path.
                effects[key] = effect(doc, snake.pop("head"), paths, textures)
                entry["dragon"] = snake
            else:
                effects[key] = effect(doc, top, paths, textures)
            if effects[key] or snake:
                entries.append(entry)
        if entries:
            out[part] = entries
    return out


def tint(t):
    """A `TintEffectParams`."""
    return {"color": color(t["TintColor"]), "ease_in": float(num(t["EaseInDuration"])),
            "ease_out": float(num(t["EaseOutDuration"])), "instant": int(num(t["IsInstant"])) == 1}


def find_asset(name):
    for d, _, files in os.walk(A.EXP):
        if name in files:
            return os.path.join(d, name)
    raise SystemExit("no " + name)


def asset_body(path):
    doc = Doc(path)
    return doc.get(doc.of_class(114)[0])[1]


def player(paths, textures, effects):
    """`PlayerEffects` and its `DissolveEffect` on the player prefab."""
    doc = Doc(os.path.join(A.EXP, "GameObject/PolyPlayer.prefab"))
    fx = next(doc.get(f)[1] for f, (cls, ls) in doc.raw.items()
              if cls == 114 and any(ln.startswith("  _ultimateReadyTintEffect:") for ln in ls))
    dissolve = doc.get(fid(fx["_dissolveEffect"]))[1]
    mat = Doc(paths[dissolve["_dissolveMaterial"]["guid"]])
    props = mat.get(mat.of_class(21)[0])[1]["m_SavedProperties"]
    mask = None
    for key, tex in props["m_TexEnvs"].items():
        if key.startswith("_SampleTexture2D") and isinstance(tex, dict) and tex["m_Texture"].get("guid"):
            mask = "dissolve_mask"
            textures[mask] = paths[tex["m_Texture"]["guid"]]
    out = {
        "dissolve": {
            "length": float(num(fx["_dissolveLength"])), "edge": color(props["m_Colors"]["_EdgeColor"])[:3],
            "width": float(num(props["m_Floats"]["_EdgeWidth"])),
            "noise_scale": float(num(props["m_Floats"]["Vector1_3F892B65"])), "mask": mask,
        },
        "ultimate": tint(fx["_ultimateReadyTintEffect"]),
        "spawn": None, "death": None,
    }
    # `_spawnEffect` (a system of the prefab) and `_deathEffectPrefab` (its own prefab, following the player).
    if fid(fx["_spawnEffect"]):
        go = fid(doc.get(fid(fx["_spawnEffect"]))[1]["m_GameObject"])
        effects["player/spawn"] = effect(doc, go, paths, textures)
        pos, rot, scl, _, _ = A.to_root(doc, go)
        out["spawn"] = {"effect": "player/spawn", "pos": bevy_pos(pos), "rot": bevy_rot(rot), "scale": scl}
    death = paths.get(fx["_deathEffectPrefab"].get("guid", ""))
    if death:
        d = Doc(death)
        root = next(g for g in d.of_class(1) if not parent(d, g))
        effects["player/death"] = effect(d, root, paths, textures)
        out["death"] = {"effect": "player/death", "pos": [0.0, 0.0, 0.0], "rot": [0.0, 0.0, 0.0, 1.0],
                        "scale": [1.0, 1.0, 1.0]}
    return out


def burning(paths, textures, effects):
    """The `Burning` HUD effect (`HUDEffectsManager._hudEffects[7]` of the match scene): its background image's
    colour, the alpha its start and end clips give it, and its UI particle system (`UIParticle.m_Scale3D`)."""
    doc = Doc(os.path.join(A.EXP, "Scenes/Maps/NormalMap.unity"))
    manager = next(doc.get(f)[1] for f, (cls, ls) in doc.raw.items()
                   if cls == 114 and any(ln.startswith("  _hudEffects:") for ln in ls))
    ref = next(kv["_value"] for kv in manager["_hudEffects"]["_keyValues"] if int(num(kv["_key"])) == 7)
    hud = doc.get(fid(ref))[1]
    root = fid(hud["m_GameObject"])

    def alpha(guid):
        d = Doc(paths[guid])
        clip = d.get(d.of_class(74)[0])[1]
        for c in clip.get("m_FloatCurves") or []:
            if c["attribute"] == "m_Color.a":
                return [tuple(k) for k in keys(c["curve"])]
        return []

    system = fid(hud["_particleSystem"])
    go = fid(doc.get(system)[1]["m_GameObject"])
    background, scale, border, corner = None, 1.0, [0.0] * 4, 1.0
    stack = [root]
    while stack:
        g = stack.pop()
        stack += children(doc, g)
        for mb in behaviours(doc, g):
            if "m_Sprite" in mb and doc.get(g)[1]["m_Name"] == "Background":
                background = color(mb["m_Color"])
                # The sliced sprite: its border (left, bottom, right, top; texture pixels) and how many canvas
                # pixels one of them is (100 reference pixels per unit / (the sprite's x the image's multiplier)).
                sprite = Doc(paths[mb["m_Sprite"]["guid"]])
                sp = sprite.get(sprite.of_class(213)[0])[1]
                border = vec(sp["m_Border"], "xyzw")
                corner = 100.0 / (float(num(sp["m_PixelsToUnits"])) * float(num(mb.get("m_PixelsPerUnitMultiplier"), 1)))
            if "m_Scale3D" in mb:
                scale = float(num(mb["m_Scale3D"]["x"]))
    # The canvas the effect is on scales with the screen's width (`CanvasScaler`: reference 1920 x 1080, match 0).
    effects["hud/Burning"] = effect(doc, go, paths, textures)
    return {"color": background[:3], "start": alpha(hud["_playAnimationClip"]["guid"]),
            "end": alpha(hud["_stopAnimationClip"]["guid"]), "effect": "hud/Burning", "scale": scale,
            "border": border, "corner": corner, "canvas_width": 1920.0}


A.OPTIONAL |= {"upright", "dragon", "spawn", "death", "mask"}


def tables(paths, textures, effects, lines):
    parts = {"__map": True}
    for f in sorted(os.listdir(PACKS)):
        if f.endswith(".prefab"):
            parts.update(pack(os.path.join(PACKS, f), paths, textures, effects, lines))
    combust = asset_body(find_asset("Combust UX.asset"))
    dash = asset_body(find_asset("Dash UX.asset"))
    return {
        "version": 1, "parts": parts, "player": player(paths, textures, effects),
        "tints": {"__map": True, "combust_tick": tint(combust["TickBombTint"]), "burn": tint(combust["BurnPlayerTint"]),
                  "dash": tint(dash["<TintEffect>k__BackingField"])},
        # One-tuples: the writer makes a list of plain numbers a fixed tuple.
        "combust_ticks": [(float(num(t)),) for t in combust["TickBombIntervals"]],
        "burning": burning(paths, textures, effects),
    }


def main():
    paths = A.guid_paths()
    textures, effects, lines = {}, {"__map": True}, {"__map": True}
    table = tables(paths, textures, effects, lines)
    for d in ("textures", "meshes"):
        os.makedirs(os.path.join(OUT, d), exist_ok=True)
    from PIL import Image

    texfiles = {"__map": True}
    repeat = []
    for name, src in textures.items():
        dst = os.path.join(OUT, "textures", name + ".png")
        texfiles[name] = "textures/" + name + ".png"
        if src == A.DEFAULT_PARTICLE:
            A.default_particle(dst)
            continue
        meta = src + ".meta"
        if os.path.exists(meta) and any(ln.strip() == "wrapU: 0" for ln in open(meta, encoding="utf-8")):
            repeat.append(name)
        img = Image.open(src)
        if max(img.size) > A.MAX_TEXTURE:
            k = max(img.size) // A.MAX_TEXTURE
            img.resize((img.size[0] // k, img.size[1] // k), Image.LANCZOS).save(dst)
        else:
            shutil.copyfile(src, dst)
    for base, src in A.MESHES.items():
        shutil.copyfile(src, os.path.join(OUT, "meshes", base))
    head = "// Written by tools/scripts/skin_fx_assets.py from the AssetRipper export; docs/port/skins.md §6.\n"
    with open(os.path.join(OUT, "skins.ron"), "w", encoding="utf-8") as f:
        f.write(head + ron(table) + "\n")
    with open(os.path.join(OUT, "fx.ron"), "w", encoding="utf-8") as f:
        f.write(head + ron({"version": 2, "effects": effects, "textures": texfiles, "lines": lines,
                            "repeat": sorted(repeat)}) + "\n")
    count = sum(len(v) for k, v in effects.items() if k != "__map")
    print(f"{len(table['parts']) - 1} skin parts, {len(effects) - 1} effects ({count} emitters), {len(lines) - 1} lines, "
          f"{len(textures)} textures -> {OUT}")


def test():
    # Composition: a child at (1, 0, 0) under a parent turned 90 degrees about y (Unity: +x goes to -z) at (0, 2, 0).
    q = [0.0, math.sin(math.pi / 4), 0.0, math.cos(math.pi / 4)]
    p, _, _ = compose(([0.0, 2.0, 0.0], q, [1.0, 1.0, 1.0]), ([1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0]))
    assert all(abs(a - b) < 1e-9 for a, b in zip(p, [0.0, 2.0, -1.0])), p
    # Under a bone the place mirrors X and the content turns half round about y.
    t = in_bone(([1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0]))
    assert t["pos"] == [-1.0, 2.0, 3.0] and t["rot"] == [0.0, 1.0, 0.0, 0.0]
    # A straight Bezier (controls on the line) samples evenly; a closed path returns to its start.
    line = bezier([[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0]], False)
    assert len(line) == SAMPLES + 1 and abs(line[SAMPLES // 2][0] - 1.5) < 1e-9 and line[-1] == [3, 0, 0]
    loop = bezier([[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [-1, 1, 0], [-1, 0, 0]], True)
    assert len(loop) == 2 * SAMPLES and loop[0] == [0, 0, 0]
    # The real data: the Mythic skins' parts, the dragon's path, the tints.
    paths = A.guid_paths()
    textures, effects, lines = {}, {"__map": True}, {"__map": True}
    table = tables(paths, textures, effects, lines)
    parts = table["parts"]
    assert len(parts["Character_Rock_Golem_Mythic"]) == 7, list(parts)
    jade = parts["Character_Samurai_Warrior_Mythic"][0]
    d = jade["dragon"]
    assert (d["speed"], d["points"], d["closed"], d["spacing"]) == (1.5, 15, True, 0.1), d["speed"]
    assert parts["SM_Chr_Fang_01"][0]["menu"] and not parts["Character_Snowman_Mythic"][0]["menu"]
    assert table["tints"]["combust_tick"] == {"color": [1.0, 1.0, 1.0, 1.0], "ease_in": 0.05, "ease_out": 0.0,
                                               "instant": True}
    assert [t[0] for t in table["combust_ticks"]] == [1.0, 1.5, 2.0, 2.25, 2.5, 2.6, 2.7, 2.8, 2.9]
    assert table["player"]["dissolve"]["length"] == 0.75 and table["player"]["dissolve"]["width"] == 0.05
    assert [round(k[1], 2) for k in table["burning"]["start"]] == [0.0, 0.25]
    # The vignette's corners: 100 / (54.33 x 0.5) = 3.68 canvas pixels per texture pixel.
    assert abs(table["burning"]["corner"] - 3.6812) < 1e-3 and table["burning"]["border"][0] > 217
    print("skin_fx_assets.py: self-checks pass")


if __name__ == "__main__":
    test() if "--test" in sys.argv else main()
