"""Extract the weapons' effects into ignored/assets/fx_weapons/ (Task 20, docs/port/client.md "Weapon effects (Task 20)").

Usage (the repo venv, docs/port/skins.md):
  target/venv/bin/python -I tools/scripts/weapon_fx_assets.py          # (re)write ignored/assets/fx_weapons/
  target/venv/bin/python -I tools/scripts/weapon_fx_assets.py --test   # the self-checks only

Every weapon of `ignored/re/combat/weapons.csv` (97) names its prefab (`model_prefab`), its bullet and trail prefabs
(`WeaponStats.BulletPrefab`, `TrailPrefab`), its projectile prefab and, in its stats asset, its hit effects
(`WeaponEffectsSettings.BuildingHitPrefab`, `OtherHitPrefab`). This reads, from the AssetRipper export (EXP):
  - each weapon prefab's `WeaponEffects` (which subclass: hitscan, railgun, stream, Tesla cannon; `UseTrailEffect`,
    `_bulletSpawnInitDistance`, `_minDistanceToSpawnBullet`, `_minimumHitsDistanceForEffect`, the railgun's
    `_shotFX`), its `_weaponFireOrigin`, and every `WeaponSkinPack`'s `_shotParticles` (the muzzle flash, or a
    melee skin's swing) with the particle systems below them, placed relative to the fire origin;
  - the bullet prefabs (`BulletController._speed`, `PoolObject.timeToDestroy`, the `TrailRenderer`);
  - the trail prefabs (`RailgunShotFX`: its `LineRenderer`, legacy `Animation` clip and `ParticleSystem`);
  - the hit prefabs (`BulletHole`, ...; the player's `PlayerEffects._playerHitPrefab`, `_shieldHitPrefab`,
    `_shieldBreakPrefab` of `GameObject/PolyPlayer.prefab`), the explosions (`ExplosionSpawner._explosionPrefabs`
    of `Scenes/Maps/NormalMap.unity`) and the projectiles (their particle systems, `TrailRenderer`s and model).
Particle systems go through `ability_assets.py`'s reader (Task 18's format, `particles.rs`). Writes, under
ignored/assets/fx_weapons/ (WEAPON_FX_OUT: elsewhere), never git:
  fx.ron               the effects, lines, textures and models in `abilities.ron`'s layout (version 2), read with it
                       (`ability_art.rs` `PACKS`)
  weapons.ron          version 1: per weapon id what it plays; the bullets, the player's hit effects, the explosions,
                       the projectiles (`crates/client/src/weapon_fx.rs`)
  textures/, meshes/, models/   what the effects draw with
"""
import csv
import os
import shutil
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ability_assets as A  # noqa: E402
from modes_uyaml import num  # noqa: E402

ROOT = A.ROOT
EXP = A.EXP
OUT = os.environ.get("WEAPON_FX_OUT") or os.path.join(ROOT, "ignored/assets/fx_weapons")
WEAPONS = os.path.join(ROOT, "ignored/re/combat/weapons.csv")
PLAYER = "GameObject/PolyPlayer.prefab"
# Two of Unity's built-in legacy particle shaders the weapons' materials use and the abilities' do not (the build's
# `unitybuiltinshaders` bundle carries both): 202 `Particles/Alpha Blended` (SrcAlpha, OneMinusSrcAlpha of 2 x
# vertex colour x `_TintColor` x texture) and 203 `Particles/Alpha Blended Premultiply` (One, OneMinusSrcAlpha of
# vertex colour x texture x vertex alpha) **(inferred: the fileIDs after 200 / 201's)**.
A.BUILTIN_SHADERS.setdefault(202, ("Legacy Shaders/Particles/Alpha Blended", 0, "_TintColor", True))
A.BUILTIN_SHADERS.setdefault(203, ("Legacy Shaders/Particles/Alpha Blended Premultiply", 2, None, False))
EXPLOSIONS = "Scenes/Maps/NormalMap.unity"


def prefab_name(path):
    return os.path.splitext(os.path.basename(path))[0]


def quat_conj(q):
    return [-q[0], -q[1], -q[2], q[3]]


def relative(e, origin):
    """An emitter placed relative to `origin` (Bevy position and rotation in the same frame) instead."""
    pos, rot = origin
    inv = quat_conj(rot)
    e["pos"] = A.quat_rot(inv, [a - b for a, b in zip(e["pos"], pos)])
    e["rot"] = A.quat_mul(inv, e["rot"])
    return e


def finish_subs(out):
    """Sub-emitters by their index in the effect's list (as `ability_assets.effect`)."""
    index = {e["_id"]: i for i, e in enumerate(out)}
    for e in out:
        e["subs"] = [dict(s, system=index[s["system"]]) for s in e["subs"] if s["system"] in index]
    for e in out:
        del e["_id"]
    return out


def root_scale(doc):
    """The prefab root's own `m_LocalScale` (x), which `ability_assets.to_root` leaves out: a pooled prefab keeps it
    (`MF_AutoPool.Spawn`)."""
    for f in doc.of_class(4):
        tr = doc.get(f)[1]
        if not A.fid(tr.get("m_Father")):
            return float(num((tr.get("m_LocalScale") or {}).get("x"), 1))
    return 1.0


def scaled(doc, ps_id, e, root):
    """The emitter as Unity scales it (`ParticleSystem.scalingMode`): 0 Hierarchy, its sizes and shape by every scale
    above it and the root's; 1 Local, by its own `m_LocalScale` only; 2 Shape, its shape only. Its place in the
    effect takes the root's scale either way."""
    mode = int(num(doc.get(ps_id)[1].get("scalingMode")))
    go = doc.get(A.fid(doc.get(ps_id)[1]["m_GameObject"]))[1]
    tr = next(doc.get(A.fid(c["component"]))[1] for c in go["m_Component"]
              if doc.raw[A.fid(c["component"])][0] in (4, 224))
    full = [root * x for x in e["scale"]]
    e["pos"] = [root * x for x in e["pos"]]
    if mode == 1:
        e["scale"] = A.vec(tr.get("m_LocalScale") or {"x": 1, "y": 1, "z": 1})
    elif mode == 2:
        e["scale"] = [1.0, 1.0, 1.0]
        if e.get("shape"):
            e["shape"]["scale"] = [a * b for a, b in zip(e["shape"]["scale"], full)]
    else:
        e["scale"] = full
    return e


def subtree(doc, systems, paths, textures, origin, root=1.0):
    """The particle systems at or below the GameObjects of `systems` (`ParticleSystem.Play()` plays the children
    too; `None`: all of the prefab), relative to `origin`, scaled by the prefab root's `root`."""
    tops = {A.fid(doc.get(s)[1]["m_GameObject"]) for s in systems} if systems is not None else None
    subs = set()
    for f in doc.of_class(198):
        sm = doc.get(f)[1].get("SubModule") or {}
        raw = sm.get("subEmitters") or [] if int(num(sm.get("enabled"))) else []
        subs |= {A.fid(x.get("emitter")) for x in (raw if isinstance(raw, list) else [raw]) if isinstance(x, dict)}
    out = []
    for f in sorted(doc.of_class(198)):
        ids = A.names_ids(doc, A.fid(doc.get(f)[1]["m_GameObject"]))
        top = ids[-1] if tops is None else next((t for t in ids if t in tops), None)
        if top is None:
            continue
        e = A.emitter(doc, f, paths, textures, top if tops is not None else None, None, None, subs)
        if e and e["render"] == 4 and not e.get("mesh"):
            # Mesh mode without a mesh draws no particles in Unity (the RPG's second `SmokeTrail`); its trails stay.
            e["render"] = 5
        if e:
            out.append(relative(scaled(doc, f, e, root), origin))
    return finish_subs(out)


def prefab_effect(name, paths, textures, root=True):
    """Every particle system of `GameObject/<name>.prefab`, scaled as Unity does (with the root's own scale unless
    `root` is false: an explosion's root takes the radius instead)."""
    doc = A.Doc(os.path.join(EXP, "GameObject", name + ".prefab"))
    return subtree(doc, None, paths, textures, ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]),
                   root_scale(doc) if root else 1.0)


def transform_of(doc, go_id):
    pos, rot, _, _, _ = A.to_root(doc, go_id)
    return A.bevy_pos(pos), A.bevy_rot(rot)


def mono_with(doc, field):
    for f, (cls, lines) in doc.raw.items():
        if cls == 114 and any(ln.startswith("  " + field + ":") for ln in lines):
            return doc.get(f)[1]
    return None


def weapon_prefab(rel, paths, textures, effects):
    """What a weapon prefab plays: {kind, fire_origin, muzzle: {skin id: effect}, hitscan settings, railgun shot}."""
    doc = A.Doc(os.path.join(EXP, rel))
    name = prefab_name(rel)
    model = mono_with(doc, "_weaponFireOrigin")
    origin = transform_of(doc, A.fid(doc.get(A.fid(model["_weaponFireOrigin"]))[1]["m_GameObject"]))
    melee = mono_with(doc, "_hitBoxCastExtends") is not None
    out = {"kind": "Melee" if melee else "Other", "fire_pos": origin[0], "fire_rot": origin[1],
           "muzzle": {"__map": True}, "use_trail": False, "spawn_distance": 0.5, "min_distance": 2.0,
           "min_hits_distance": 0.5, "shot_fx": ""}
    # `MeleeWeaponModel.AddToPlayerLoadout` makes the player's `MeleeHitOrigin` the fire origin: a melee skin's swing
    # stays placed in the weapon's own frame.
    if melee:
        origin = ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0])
    hitscan = mono_with(doc, "UseTrailEffect")
    if hitscan:
        out.update(kind="Hitscan", use_trail=int(num(hitscan.get("UseTrailEffect"))) == 1,
                   spawn_distance=float(num(hitscan.get("_bulletSpawnInitDistance"), 0.5)),
                   min_distance=float(num(hitscan.get("_minDistanceToSpawnBullet"), 2)),
                   min_hits_distance=float(num(hitscan.get("_minimumHitsDistanceForEffect"), 0.5)))
    rail = mono_with(doc, "_chargeUpSound")
    if rail:
        out["kind"] = "Railgun"
        out["shot_fx"] = trail_prefab(rail["_shotFX"]["guid"], paths, textures, effects)
    if mono_with(doc, "_streamTransform"):
        out["kind"] = "Stream"
    if mono_with(doc, "_lightningRenderers") or "Tesla" in name:
        out["kind"] = "Tesla"
    for f, (cls, lines) in doc.raw.items():
        if cls != 114 or not any(ln.startswith("  _weaponSkinID:") for ln in lines):
            continue
        pack = doc.get(f)[1]
        systems = [A.fid(s) for s in pack.get("_shotParticles") or [] if A.fid(s)]
        emitters = subtree(doc, systems, paths, textures, origin, root_scale(doc)) if systems else []
        if emitters:
            key = f"muzzle/{name}/{pack['_weaponSkinID']}"
            effects[key] = emitters
            out["muzzle"][pack["_weaponSkinID"]] = key
    return out


def trail_renderer(doc, tr, paths, textures):
    """A `TrailRenderer`: how long its points live, its width (x the curve over the trail: 0 at the newest point),
    colour along it, minimum vertex distance and material."""
    par = tr["m_Parameters"]
    mats = [m for m in (tr.get("m_Materials") or []) if isinstance(m, dict)]
    return {"time": float(num(tr.get("m_Time"), 5)), "width": float(num(par.get("widthMultiplier"), 1)),
            "width_curve": A.keys(par.get("widthCurve")), "color": A.gradient(par["colorGradient"]),
            "min_vertex_distance": float(num(tr.get("m_MinVertexDistance"), 0.1)),
            "material": A.look_of(mats[0] if mats else None, paths, textures)}


def bullet(rel, paths, textures):
    """A `BulletController` prefab: speed, the pool's `timeToDestroy`, its trail."""
    doc = A.Doc(os.path.join(EXP, rel))
    mb = mono_with(doc, "_speed")
    return {"speed": float(num(mb.get("_speed"), 200)), "life": float(num(mb.get("timeToDestroy"), 1)),
            "ribbon": trail_renderer(doc, doc.get(A.fid(mb["_trailRenderer"]))[1], paths, textures)}


def trail_prefab(guid, paths, textures, effects):
    """A `RailgunShotFX` prefab: its line (`lines`) and particle system (`effects`), both by the prefab's name."""
    name = prefab_name(paths[guid])
    if "trail/" + name not in effects:
        effects["trail/" + name] = prefab_effect(name, paths, textures)
        LINES["trail/" + name] = A.line_effect(paths[guid], paths, textures)
    return "trail/" + name


LINES = {"__map": True}


def hit_effect(guid, paths, textures, effects):
    if not guid or guid not in paths:
        return ""
    name = prefab_name(paths[guid])
    if "hit/" + name not in effects:
        effects["hit/" + name] = prefab_effect(name, paths, textures)
    return "hit/" + name


def effects_settings(source):
    """`Stats.EffectsSettings` of the weapon's asset (`source` of weapons.csv, relative to the export's project)."""
    doc = A.Doc(os.path.join(EXP, "..", source.split("ExportedProject/", 1)[-1]))

    def find(v):
        if isinstance(v, dict):
            if isinstance(v.get("EffectsSettings"), dict):
                return v["EffectsSettings"]
            return next((r for r in map(find, v.values()) if r is not None), None)
        return None

    return find(doc.get(doc.of_class(114)[0])[1]) or {}


def projectile(rel, paths, textures, effects, models):
    """A projectile prefab: every particle system (placed at the projectile), its `TrailRenderer`s (each with its
    place in the projectile) and its prefab model when it has a mesh."""
    name = prefab_name(rel)
    doc = A.Doc(os.path.join(EXP, rel))
    effects["projectile/" + name] = prefab_effect(name, paths, textures)
    trails = []
    for f in doc.of_class(96):
        tr = doc.get(f)[1]
        if int(num(tr.get("m_Enabled"), 1)) == 0:
            continue
        pos, _, _, active, _ = A.to_root(doc, A.fid(tr["m_GameObject"]))
        if active:
            trails.append(dict(trail_renderer(doc, tr, paths, textures), pos=A.bevy_pos(pos)))
    model = ""
    glb = os.path.join(A.PRIMARY, name + ".glb")
    if doc.of_class(33) and os.path.exists(glb):
        model = "projectile/" + name
        models[model] = glb
    return {"effect": "projectile/" + name, "trails": trails, "model": model}


def explosions(paths, textures, effects):
    """`ExplosionSpawner._explosionPrefabs` (ExplosionVFXType -> prefab; 0 Invisible has none)."""
    doc = A.Doc(os.path.join(EXP, EXPLOSIONS))
    mb = mono_with(doc, "_explosionPrefabs")
    out = {"__map": True}
    kv = mb["_explosionPrefabs"].get("_keyValues") or []
    for k in kv if isinstance(kv, list) else [kv]:
        guid = (k.get("_value") or {}).get("guid")
        if guid in paths:
            name = prefab_name(paths[guid])
            # `CreateExplosionVFX` sets the root's scale to the radius.
            effects["explosion/" + name] = prefab_effect(name, paths, textures, root=False)
            out[str(int(num(k["_key"])))] = "explosion/" + name
    return out


FONT = "Resources/fonts & materials/LuckiestGuy-Regular.ttf"


def damage_number(paths):
    """`FloatingIconManager.CreateDamagePopup`'s prefab (`damagePrefab` of the match scene, `DamageNumber`):
    `FloatingDamage`'s animation settings, the pool's `timeToDestroy`, the TMP text's size and outline (its
    material), `_extraHeight`, and `GameProperties`' three text colours. The font is copied to `fonts/`."""
    scene = A.Doc(os.path.join(EXP, EXPLOSIONS))
    mgr = mono_with(scene, "damagePrefab")
    doc = A.Doc(paths[mgr["damagePrefab"]["guid"]])
    fd = mono_with(doc, "_fixedSize")
    text = mono_with(doc, "m_fontSize")
    mat = A.Doc(paths[text["m_sharedMaterial"]["guid"]])
    props = mat.get(mat.of_class(21)[0])[1]["m_SavedProperties"]
    gp = A.Doc(os.path.join(EXP, "Resources/GameProperties.asset"))
    colours = gp.get(gp.of_class(114)[0])[1]
    os.makedirs(os.path.join(OUT, "fonts"), exist_ok=True)
    shutil.copyfile(os.path.join(A.ROOT, "ignored/ripped/primary/Assets", FONT),
                    os.path.join(OUT, "fonts", os.path.basename(FONT)))
    return {"time": float(num(fd.get("timeToDestroy"), 0.5)), "fixed_size": float(num(fd.get("_fixedSize"))),
            "min_travel": float(num(fd.get("_minHorizontalTravelDistance"))),
            "max_travel": float(num(fd.get("_maxHorizontalTravelDistance"))),
            "height": float(num(fd.get("_maxPopupHeight"))), "scale_curve": A.keys(fd.get("_scaleCurve")),
            "extra_height": float(num(mgr.get("_extraHeight"))), "font_size": float(num(text.get("m_fontSize"))),
            "outline": float(num((props.get("m_Floats") or {}).get("_OutlineWidth"))),
            "outline_color": A.color((props.get("m_Colors") or {}).get("_OutlineColor") or {}),
            "font": "fonts/" + os.path.basename(FONT),
            "default_color": A.color(colours["_defaultColor"]), "headshot_color": A.color(colours["_headshotColor"]),
            "armor_color": A.color(colours["_armorColor"])}


def player_hits(paths, textures, effects):
    doc = A.Doc(os.path.join(EXP, PLAYER))
    mb = mono_with(doc, "_playerHitPrefab")
    return {k: hit_effect(mb[f"_{k}Prefab"].get("guid"), paths, textures, effects)
            for k in ("playerHit", "shieldHit", "shieldBreak")}


def main():
    paths = A.guid_paths()
    textures, effects, models = {}, {"__map": True}, {}
    prefabs, bullets, projectiles, weapons = {"__map": True}, {"__map": True}, {"__map": True}, {"__map": True}
    for row in csv.DictReader(open(WEAPONS, encoding="utf-8")):
        rel = row["model_prefab"]
        name = prefab_name(rel)
        if name not in prefabs:
            prefabs[name] = weapon_prefab(rel, paths, textures, effects)
        b = row["Stats/BulletPrefab"]
        if b and prefab_name(b) not in bullets:
            bullets[prefab_name(b)] = bullet(b, paths, textures)
        trail = ""
        if row["Stats/TrailPrefab"]:
            # normpath: on Windows `paths` has `\` where the table has `/`.
            prefab = os.path.normpath(os.path.join(EXP, row["Stats/TrailPrefab"]))
            guid = next(g for g, p in paths.items() if os.path.normpath(p) == prefab)
            trail = trail_prefab(guid, paths, textures, effects)
        p = row["Stats/ProjectilePrefab"]
        if p and prefab_name(p) not in projectiles:
            projectiles[prefab_name(p)] = projectile(p, paths, textures, effects, models)
        fx = effects_settings(row["source"])
        weapons[row["Id"]] = {
            # (`ability_assets.ron` writes a key named `trail` as an option: these are `trail_fx`, `ribbon`.)
            "prefab": name, "bullet": prefab_name(b) if b else "", "trail_fx": trail,
            "projectile": prefab_name(p) if p else "",
            "building_hit": hit_effect((fx.get("BuildingHitPrefab") or {}).get("guid"), paths, textures, effects),
            "other_hit": hit_effect((fx.get("OtherHitPrefab") or {}).get("guid"), paths, textures, effects),
        }
    player = player_hits(paths, textures, effects)
    blasts = explosions(paths, textures, effects)
    write(paths, textures, effects, models, {
        "version": 1, "weapons": weapons, "prefabs": prefabs, "bullets": bullets, "projectiles": projectiles,
        "player_hit": player["playerHit"], "shield_hit": player["shieldHit"], "shield_break": player["shieldBreak"],
        "explosions": blasts, "damage": damage_number(paths)})
    count = sum(len(v) for k, v in effects.items() if k != "__map")
    print(f"{len(weapons) - 1} weapons, {len(prefabs) - 1} prefabs, {len(effects) - 1} effects ({count} emitters), "
          f"{len(LINES) - 1} lines, {len(textures)} textures, {len(models)} models -> {OUT}")


def write(paths, textures, effects, models, table):
    from PIL import Image

    os.makedirs(os.path.join(OUT, "textures"), exist_ok=True)
    texfiles, repeat = {"__map": True}, []
    for name, src in textures.items():
        meta = src + ".meta"
        if os.path.exists(meta) and any(ln.strip() == "wrapU: 0" for ln in open(meta, encoding="utf-8")):
            repeat.append(name)
        dst = os.path.join(OUT, "textures", name + ".png")
        texfiles[name] = "textures/" + name + ".png"
        if src == A.DEFAULT_PARTICLE:
            A.default_particle(dst)
            continue
        img = Image.open(src)
        if max(img.size) > A.MAX_TEXTURE:
            k = max(img.size) // A.MAX_TEXTURE
            img.resize((img.size[0] // k, img.size[1] // k), Image.LANCZOS).save(dst)
        else:
            shutil.copyfile(src, dst)
    os.makedirs(os.path.join(OUT, "meshes"), exist_ok=True)
    for base, src in A.MESHES.items():
        shutil.copyfile(src, os.path.join(OUT, "meshes", base))
    os.makedirs(os.path.join(OUT, "models"), exist_ok=True)
    out_models = {"__map": True}
    for name, glb in models.items():
        base = name.replace("/", "_") + ".glb"
        shutil.copyfile(glb, os.path.join(OUT, "models", base))
        out_models[name] = {"path": "models/" + base, "hide": [], "glow": {"__map": True}}
    head = "// Written by tools/scripts/weapon_fx_assets.py from the AssetRipper export; docs/port/client.md.\n"
    with open(os.path.join(OUT, "fx.ron"), "w", encoding="utf-8") as f:
        f.write(head + A.ron({"version": 2, "sounds": {"__map": True}, "effects": effects, "textures": texfiles,
                              "models": out_models, "lines": LINES, "repeat": sorted(repeat)}) + "\n")
    with open(os.path.join(OUT, "weapons.ron"), "w", encoding="utf-8") as f:
        f.write(head + A.ron(table) + "\n")


def test():
    # An emitter 1 m ahead (-Z) of an origin turned 90 degrees about Y sits 1 m to the origin's own side.
    s = 2 ** -0.5
    e = relative({"pos": [0.0, 0.0, -1.0], "rot": [0.0, s, 0.0, s]}, ([0.0, 0.0, 0.0], [0.0, s, 0.0, s]))
    assert all(abs(a - b) < 1e-9 for a, b in zip(e["pos"], [1.0, 0.0, 0.0])), e
    assert all(abs(a - b) < 1e-9 for a, b in zip(e["rot"], [0.0, 0.0, 0.0, 1.0])), e
    # An origin moved by (0, 0, -2): what was at (0, 0, -3) is 1 m ahead of it.
    e = relative({"pos": [0.0, 0.0, -3.0], "rot": [0.0, 0.0, 0.0, 1.0]}, ([0.0, 0.0, -2.0], [0.0, 0.0, 0.0, 1.0]))
    assert e["pos"] == [0.0, 0.0, -1.0]
    print("weapon_fx_assets.py: self-checks pass")


if __name__ == "__main__":
    test() if "--test" in sys.argv else main()
