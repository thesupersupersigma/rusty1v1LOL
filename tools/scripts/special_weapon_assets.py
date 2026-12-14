"""Extract what the railgun draws while it charges and the Tesla Cannon's lightning into ignored/assets/fx_special/
(Task 23, docs/port/client.md "Weapon effects").

Usage (the repo venv, docs/port/skins.md):
  target/venv/bin/python -I tools/scripts/special_weapon_assets.py          # (re)write ignored/assets/fx_special/
  target/venv/bin/python -I tools/scripts/special_weapon_assets.py --test   # self-checks only

Reads the AssetRipper export's `GameObject/RailGun.prefab` (`RailgunWeaponEffects`: `_chargeRenderer`,
`_beamRenderer`) and `GameObject/Tesla Cannon.prefab` (`TeslaCannonWeaponEffects`: `_staticRenderer`,
`_lockOnRenderers`). Writes fx.ron (`abilities.ron`'s layout, read by `ability_art.rs`) and textures/ under
ignored/assets/fx_special/ (SPECIAL_WEAPON_ASSETS_OUT: elsewhere), never git. The Tesla Cannon's numbers are in
`weapon_fx.rs`; `--test` checks them against the prefab.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ability_assets as A  # noqa: E402
import ui_particle_assets as U  # noqa: E402
import weapon_fx_assets as W  # noqa: E402
from ability_assets import fid, num, vec  # noqa: E402

OUT = os.environ.get("SPECIAL_WEAPON_ASSETS_OUT") or os.path.join(A.ROOT, "ignored/assets/fx_special")


# `Shader Graphs/TeslaCannonBoltShader` (`TeslaCannonBolt.mat`) is a dummy in the export; the build's own program, read
# with UnityPy and decoded (pass `Universal Forward`, blend `SrcAlpha One`), is
#   uv = uv * (1, 1 / _Rows) + (time * _ScrollSpeed, ceil(time * _TextureSpeed) / _Rows)
#   colour = _MainTexture(uv).rgb * _Color.rgb, alpha = _Color.a
def sheet(guid, paths):
    floats = A.Doc(paths[guid]).get(2100000)[1]["m_SavedProperties"]["m_Floats"]
    return [float(num(floats[k])) for k in ("_Rows", "_TextureSpeed", "_ScrollSpeed")]


def line(doc, f, paths, textures):
    """A `LineRenderer` without a clip; its points in its own frame (Unity space: the client turns them)."""
    lr = doc.get(f)[1]
    par = lr["m_Parameters"]
    return {
        "points": [vec(p) for p in lr.get("m_Positions") or []], "width": float(num(par.get("widthMultiplier"), 1)),
        "width_curve": A.keys(par.get("widthCurve")), "color": A.gradient(par["colorGradient"]),
        "texture_mode": int(num(par.get("textureMode"))), "texture_scale": vec(par.get("textureScale") or {}, "xy"),
        "material": A.look_of(lr["m_Materials"][0], paths, textures), "clip": {"__map": True}, "clip_length": 0.0,
    }


def tables(paths, textures):
    """(effects, lines, the Tesla Cannon's `TeslaCannonWeaponEffects`)."""
    doc = A.Doc(os.path.join(W.EXP, "GameObject/RailGun.prefab"))
    rail = W.mono_with(doc, "_chargeUpSound")
    model = W.mono_with(doc, "_weaponFireOrigin")
    origin = W.transform_of(doc, fid(doc.get(fid(model["_weaponFireOrigin"]))[1]["m_GameObject"]))
    effects = {"__map": True, "railgun/charge": W.subtree(
        doc, [fid(rail["_chargeRenderer"])], paths, textures, origin, W.root_scale(doc))}
    lines = {"__map": True, "railgun/beam": line(doc, fid(rail["_beamRenderer"]), paths, textures)}
    doc = A.Doc(os.path.join(W.EXP, "GameObject/Tesla Cannon.prefab"))
    tesla = W.mono_with(doc, "_staticRenderer")
    for name, f in (("tesla/static", tesla["_staticRenderer"]), ("tesla/bolt", tesla["_lockOnRenderers"][0])):
        lines[name] = line(doc, fid(f), paths, textures)
        lines[name]["material"]["blend"] = 1
        lines[name]["flipbook"] = sheet(doc.get(fid(f))[1]["m_Materials"][0]["guid"], paths)
    return effects, lines, tesla


def main():
    textures = {}
    effects, lines, _ = tables(A.guid_paths(), textures)
    U.write(OUT, "special_weapon_assets.py", effects, textures, lines=lines,
            repeat=[lines["tesla/bolt"]["material"]["texture"]])
    print(f"{len(effects['railgun/charge'])} emitters, {len(lines) - 1} lines, {len(textures)} textures -> {OUT}")


def test():
    effects, lines, tesla = tables(A.guid_paths(), {})
    assert len(effects["railgun/charge"]) == 2 and lines["railgun/beam"]["width"] == 0.4
    assert len(lines["tesla/static"]["points"]) == 12 and lines["tesla/bolt"]["points"] == []
    assert lines["tesla/bolt"]["flipbook"] == [11.0, 20.0, 1.0]
    # `weapon_fx.rs`: BOLTS, SEGMENTS, WOBBLE, CONTACT, BOLT_LIFE, BOLT_RANGE; no tether to a wall.
    assert [len(tesla["_lockOnRenderers"])] + [float(num(tesla[k])) for k in (
        "_segments", "_displacementOnBolt", "_displacementOnContactPoint", "_effectDuration", "_boltMaxRange",
        "_probabilityForContactPointTether")] == [4, 10.0, 0.15, 0.5, 0.1, 10.0, 0.0]
    print("special_weapon_assets.py: self-checks pass")


if __name__ == "__main__":
    test() if "--test" in sys.argv else main()
