"""Extract the particle systems the original draws inside its UI canvases into ignored/assets/fx_hud/ (Task 23,
docs/port/ui.md §21.3).

Usage (the repo venv, docs/port/skins.md):
  target/venv/bin/python -I tools/scripts/ui_particle_assets.py          # (re)write ignored/assets/fx_hud/
  target/venv/bin/python -I tools/scripts/ui_particle_assets.py --test   # self-checks only

Reads the AssetRipper export: every `UIParticle` (Coffee.UIParticle) under the match scene's `HUDEffects`
(`Scenes/Maps/NormalMap.unity`: speed lines, the electro zone's sparks and shields, the burn's flames) and the ones of
the daily spin's roulette (`Prefabs/GachaSkins/Canvas_Roullete.prefab`) but its jackpot segments' (the port's wheel has
none). Writes, under ignored/assets/fx_hud/ (UI_PARTICLE_ASSETS_OUT: elsewhere), never git:
  fx.ron       the systems in `abilities.ron`'s layout (`ability_art.rs` reads it), and `ui`: which converted node
               (`ui.ron` screen and path) draws which, `m_Scale3D` (canvas pixels per particle unit) and the seconds
               a `prewarm` system has run when it appears
  textures/    their textures
"""
import os
import shutil
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ability_assets as A  # noqa: E402
import skin_fx_assets as S  # noqa: E402
import weapon_fx_assets as W  # noqa: E402
from ability_assets import Doc, bevy_pos, bevy_rot, fid, num  # noqa: E402
from building_fx_assets import components  # noqa: E402

OUT = os.environ.get("UI_PARTICLE_ASSETS_OUT") or os.path.join(A.ROOT, "ignored/assets/fx_hud")
# The converted screen, its file, the GameObject its paths start at (`tools/datagen/src/ui.rs`), what to take below it.
SOURCES = [
    ("hud", "Scenes/Maps/NormalMap.unity", "Hud", lambda p: p.startswith("HUDEffects/")),
    ("roulette", "Prefabs/GachaSkins/Canvas_Roullete.prefab", "Canvas_Roullete", lambda p: "/Jackpot/" not in p),
]


def path_under(doc, go, root):
    """The names from below the GameObject called `root` down to `go`, joined by `/`; None if it is not below one."""
    names = []
    while go:
        name = doc.get(go)[1]["m_Name"]
        if name == root:
            return "/".join(reversed(names))
        names.append(name)
        go = S.parent(doc, go)
    return None


def system(doc, ui, paths, textures):
    """The particle systems a `UIParticle` draws (`m_Particles`, in its drawing order), relative to it."""
    top = fid(ui["m_GameObject"])
    modules = [doc.get(fid(r))[1].get("SubModule") or {} for r in ui["m_Particles"]]
    subs = {fid(x["emitter"]) for m in modules if int(num(m.get("enabled"))) for x in m.get("subEmitters") or []}
    out = []
    for ref in ui["m_Particles"]:
        f = fid(ref)
        go = fid(doc.get(f)[1]["m_GameObject"])
        # `UIParticle` draws in the renderer's place and switches it off, at times in the saved scene already.
        next(doc.get(c)[1] for cls, c in components(doc, go) if cls == 199)["m_Enabled"] = "1"
        e = A.emitter(doc, f, paths, textures, top, None, None, subs)
        pos, rot, scale = S.relative(doc, go, top)
        e["pos"], e["rot"], e["scale"] = bevy_pos(pos), bevy_rot(rot), scale
        W.scaled(doc, f, e, 1.0)
        # What the client's UI renderer does not draw.
        assert not (e["trail"] or e["mesh"] or e["material"]["emission"]), e["name"]
        assert e["material"]["blend"] in (0, 1), e["material"]
        out.append(e)
    return W.finish_subs(out)


def tables(paths, textures):
    effects, nodes = {"__map": True}, []
    for screen, file, root, wanted in SOURCES:
        doc = Doc(os.path.join(A.EXP, file))
        for f, (cls, lines) in doc.raw.items():
            if cls != 114 or not any(ln.startswith("  m_Scale3D:") for ln in lines):
                continue
            ui = doc.get(f)[1]
            path = path_under(doc, fid(ui["m_GameObject"]), root)
            if path is None or not wanted(path):
                continue
            # `autoScaling` always answers true (`UIParticle.cs:164`): the node's own scale is undone, so
            # `m_Scale3D` is canvas pixels.
            effect = f"ui/{screen}/{path}"
            effects[effect] = system(doc, ui, paths, textures)
            warm = [float(num(p["lengthInSec"])) for p in (doc.get(fid(r))[1] for r in ui["m_Particles"])
                    if int(num(p.get("prewarm")))]
            nodes.append({"screen": screen, "node": path, "effect": effect, "scale": float(num(ui["m_Scale3D"]["x"])),
                          "prewarm": max(warm, default=0.0)})
    return effects, sorted(nodes, key=lambda n: n["effect"])


def write(out, script, effects, textures, **more):
    """`fx.ron` in `abilities.ron`'s layout and its textures, in folder `out`."""
    from PIL import Image

    os.makedirs(os.path.join(out, "textures"), exist_ok=True)
    files = {"__map": True}
    for name, src in textures.items():
        files[name] = f"textures/{name}.png"
        dst = os.path.join(out, files[name])
        if src == A.DEFAULT_PARTICLE:
            A.default_particle(dst)
            continue
        img = Image.open(src)
        if max(img.size) > A.MAX_TEXTURE:
            k = max(img.size) // A.MAX_TEXTURE
            img.resize((img.size[0] // k, img.size[1] // k), Image.LANCZOS).save(dst)
        else:
            shutil.copyfile(src, dst)
    with open(os.path.join(out, "fx.ron"), "w", encoding="utf-8") as f:
        f.write(f"// Written by tools/scripts/{script} from the AssetRipper export; docs/port/assets.md.\n"
                + A.ron({"version": 2, "effects": effects, "textures": files, **more}) + "\n")


def main():
    textures = {}
    effects, nodes = tables(A.guid_paths(), textures)
    write(OUT, "ui_particle_assets.py", effects, textures, ui=nodes)
    print(f"{len(nodes)} UI nodes, {sum(len(v) for k, v in effects.items() if k != '__map')} emitters, "
          f"{len(textures)} textures -> {OUT}")


def test():
    textures = {}
    effects, nodes = tables(A.guid_paths(), textures)
    by = {n["node"]: n for n in nodes}
    assert [n for n in by if n.startswith("HUDEffects/")] == [
        "HUDEffects/Burning/UIParticle/UIParticle", "HUDEffects/Electricity/UIParticle/UIParticle",
        "HUDEffects/ElectricityHeal/UIParticle/UIParticle", "HUDEffects/SpeedLines/UIParticle"], list(by)
    assert all(n["scale"] == 50.0 and n["prewarm"] == 0.0 for p, n in by.items() if p.startswith("HUDEffects/"))
    lines = effects["ui/hud/HUDEffects/SpeedLines/UIParticle"][0]
    assert (lines["rate"]["s"], lines["shape"]["radius"], lines["render"], lines["length_scale"]) == (125.0, 35.0, 1, 5.0)
    first, second = effects["ui/roulette/WinFx"]
    assert second["sub"] and [x["system"] for x in first["subs"]] == [1] and by["RouletteHolder/Rays"]["prewarm"] == 1.0
    print("ui_particle_assets.py: self-checks pass")


if __name__ == "__main__":
    test() if "--test" in sys.argv else main()
