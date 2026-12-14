"""player area: the colliders a shot can hit on a player, placed in a reference pose per stance, for datagen (player.ron `hit`).

Output: ignored/re/hitboxes/colliders.json
Usage:  python3 -I -B tools/scripts/player_hit_colliders.py
Read-only on the export and the Unity bake (`docs/port/character.md` §5).

What a shot can hit (`docs/port/sim.md` "Hitboxes"): `HitscanWeaponModel` casts with `WeaponsController.HitLayerMask`
and the default trigger interaction, and `DynamicsManager.m_QueriesHitTriggers` is on, so every enabled collider of
the player on a layer of `_playersLayerMask` counts, trigger or not; a headshot is a hit on a collider tagged `Head`
(`PlayerController.GetHitInfo`). This script
  1. lists those colliders of `Resources/PolyPlayer.prefab` (layer in the mask read from the prefab),
  2. compares every skin pack (`Prefabs/SkinPacks/*.prefab`), the zombies and the Battle Royale bot with them and
     writes down each difference (`differences`; the table is PolyPlayer's own, the embedded QUICK pack),
  3. places them in the player's local space (Unity axes, metres, the root's scale applied) for each stance, with
     the bones where the first frame of the stance's base-layer clip puts them (the Unity bake), and
  4. notes which stances have the root capsule (`vThirdPersonController.Crouch` / `SetCrawling` and
     `PlayerSkinManager.UpdateMainCollider` switch it off while crouching or crawling).
"""
import json, os, struct, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from player_yaml import EXP, ROOT, load_docs

OUT = os.path.join(ROOT, "ignored/re/hitboxes/colliders.json")
BAKE = os.path.join(ROOT, "ignored/unity-bake-output")
PLAYER = "Assets/Resources/PolyPlayer.prefab"
# The same character under other roots: every skin pack, the zombies, the Battle Royale bot.
OTHERS = sorted("Assets/Prefabs/SkinPacks/" + f for f in os.listdir(os.path.join(EXP, "Assets/Prefabs/SkinPacks")) if f.endswith(".prefab")) + [
    "Assets/Resources/BasicZombie.prefab", "Assets/Resources/FastZombie.prefab", "Assets/Resources/BattleRoyaleBot.prefab"]
# Stance -> the clip of the base layer's state at rest (`docs/port/character.md` "Layers, states and transitions"):
# Strafing Movement (0, 0), Strafing Crouch (0, 0), Crawling (0, 0), Diving at DivingStrength 1, Gliding.
STANCES = {"standing": "IdleUnarmed", "crouched": "Crouch_Idle", "downed": "crawling_idle", "diving": "DiveFast", "gliding": "Gliding"}
# The root capsule is off while crouching or crawling.
NO_ROOT_CAPSULE = {"crouched", "downed"}
SHAPES = {"CapsuleCollider", "SphereCollider", "BoxCollider", "MeshCollider"}


def qmul(a, b):
    (ax, ay, az, aw), (bx, by, bz, bw) = a, b
    return (aw * bx + ax * bw + ay * bz - az * by, aw * by - ax * bz + ay * bw + az * bx,
            aw * bz + ax * by - ay * bx + az * bw, aw * bw - ax * bx - ay * by - az * bz)


def qrot(q, v):
    (x, y, z), (qx, qy, qz, qw) = v, q
    tx, ty, tz = 2 * (qy * z - qz * y), 2 * (qz * x - qx * z), 2 * (qx * y - qy * x)
    return (x + qw * tx + (qy * tz - qz * ty), y + qw * ty + (qz * tx - qx * tz), z + qw * tz + (qx * ty - qy * tx))


def compose(parent, local):
    """World (position, rotation, scale) of `local` under `parent`; the scales here are uniform."""
    (pp, pq, ps), (p, q, s) = parent, local
    v = qrot(pq, tuple(a * b for a, b in zip(p, ps)))
    return (tuple(a + b for a, b in zip(pp, v)), qmul(pq, q), tuple(a * b for a, b in zip(ps, s)))


def xyz(d, keys="xyz"):
    return tuple(float(d[k]) for k in keys)


def prefab(path):
    """(colliders, hit layer mask or None, root scale): every collider with its object and transform chain."""
    docs = {d["file_id"]: d for d in load_docs(os.path.join(EXP, path))}
    tr = {i: d["data"] for i, d in docs.items() if d["type"] == "Transform"}
    go = {i: d["data"] for i, d in docs.items() if d["type"] == "GameObject"}
    of_go = {t["m_GameObject"]["fileID"]: i for i, t in tr.items()}

    def chain(t):
        out = []
        while t in tr:
            out.append(t)
            t = tr[t]["m_Father"]["fileID"]
        return out[::-1]

    cols = []
    for d in docs.values():
        if d["type"] not in SHAPES:
            continue
        c, g = d["data"], d["data"]["m_GameObject"]["fileID"]
        names = [go[tr[t]["m_GameObject"]["fileID"]]["m_Name"] for t in chain(of_go[g])]
        cols.append({
            "name": go[g]["m_Name"], "path": "/".join(names), "shape": d["type"], "layer": go[g]["m_Layer"],
            "tag": go[g]["m_TagString"], "trigger": bool(c.get("m_IsTrigger")),
            "enabled": bool(c.get("m_Enabled")) and all(go[tr[t]["m_GameObject"]["fileID"]]["m_IsActive"] for t in chain(of_go[g])),
            "radius": float(c.get("m_Radius", 0)), "height": float(c.get("m_Height", 0)), "direction": c.get("m_Direction", 1),
            "center": xyz(c["m_Center"]),
            # The object's own local transform (root-level colliders are placed with it).
            "local": (xyz(tr[of_go[g]]["m_LocalPosition"]), xyz(tr[of_go[g]]["m_LocalRotation"], "xyzw"), xyz(tr[of_go[g]]["m_LocalScale"])),
            "depth": len(names),
        })
    mask = None
    for d in docs.values():
        if d["type"] == "MonoBehaviour" and "_playersLayerMask" in d["data"]:
            mask = int(d["data"]["_playersLayerMask"]["m_Bits"])
    return cols, mask


def skin_part(c):
    """What must be the same on every character: the collider below the skin's `Root`, by bone path."""
    i = c["path"].find("/Root/")
    return None if i < 0 else (c["path"][i + 1:], c["shape"], c["layer"], c["tag"], c["trigger"], c["enabled"],
                               c["radius"], c["height"], c["direction"], c["center"], c["local"][2])


def root_part(c):
    return (c["name"], c["shape"], c["tag"], c["trigger"], c["enabled"], c["radius"], c["height"], c["direction"], c["center"], c["local"])


def capsule(world, c):
    """A capsule collider under the world transform `world`: (a, b, radius). A sphere has a == b."""
    p, q, s = world
    if abs(s[0] - s[1]) > 1e-5 * abs(s[0]) or abs(s[0] - s[2]) > 1e-5 * abs(s[0]):
        sys.exit(f"{c['path']}: scale {s} is not uniform")
    scale = abs(s[0])
    r = c["radius"] * scale
    half = max(c["height"] * scale / 2 - r, 0.0) if c["shape"] == "CapsuleCollider" else 0.0
    axis = qrot(q, tuple(1.0 if i == c["direction"] else 0.0 for i in range(3)))
    centre = tuple(a + b for a, b in zip(p, qrot(q, tuple(x * scale for x in c["center"]))))
    return ([centre[i] - axis[i] * half for i in range(3)], [centre[i] + axis[i] * half for i in range(3)], r)


def main():
    cols, mask = prefab(PLAYER)
    layers = [i for i in range(32) if mask >> i & 1]
    dyn = open(os.path.join(EXP, "ProjectSettings/DynamicsManager.asset")).read()
    triggers = "m_QueriesHitTriggers: 1" in dyn
    hit = [c for c in cols if c["layer"] in layers and c["enabled"]]
    for c in hit:
        if c["shape"] not in ("CapsuleCollider", "SphereCollider"):
            sys.exit(f"{c['path']}: a {c['shape']} on a hit layer")
        if c["trigger"] and not triggers:
            sys.exit("queries do not hit triggers: the trigger colliders must go")
    skin = sorted(filter(None, map(skin_part, cols)))
    roots = sorted(root_part(c) for c in cols if c["depth"] == 2 and "/Root/" not in c["path"])
    # 2. the other characters' colliders against these (root-level ones only where the prefab is a whole player).
    keys = ("shape", "layer", "tag", "trigger", "enabled", "radius", "height", "direction", "center", "scale")
    mine = {x[0]: x[1:] for x in skin}
    same, differences = [], []
    for path in OTHERS:
        other, _ = prefab(path)
        theirs = {x[0]: x[1:] for x in filter(None, map(skin_part, other))}
        diff = []
        for bone in sorted(set(mine) | set(theirs)):
            a, b = mine.get(bone), theirs.get(bone)
            if a != b:
                diff.append({"collider": bone.rsplit("/", 1)[-1], "path": bone,
                             "player": a and {k: v for k, v, w in zip(keys, a, b or a) if b is None or v != w},
                             "this": b and {k: v for k, v, w in zip(keys, b, a or b) if a is None or v != w}})
        whole = [c for c in other if c["name"] in ("LegsCollider", "CrawlCollider")]
        if whole:
            depth = min(c["depth"] for c in whole)
            if sorted(root_part(c) for c in other if c["depth"] == depth and "/Root/" not in c["path"]) != roots:
                sys.exit(f"{path}: its root colliders differ from PolyPlayer's")
        name = os.path.basename(path)[:-len(".prefab")]
        if diff:
            differences.append({"prefab": name, "colliders": diff})
        else:
            same.append(name)

    # 3. the stances, from the bake.
    bake = json.load(open(os.path.join(BAKE, "character.json")))
    nodes, scale = bake["nodes"], bake["player_scale"][0]
    if len(set(bake["player_scale"])) != 1:
        sys.exit("the player's root scale is not uniform")
    index = {}
    for i, n in enumerate(nodes):
        path = n["name"] if n["parent"] < 0 else index[n["parent"]] + "/" + n["name"]
        index[i] = path
    by_path = {p.split("/", 1)[1]: i for i, p in index.items() if "/" in p}  # below the skin root
    root = ((0.0, 0.0, 0.0), (0.0, 0.0, 0.0, 1.0), (scale,) * 3)
    stances = {}
    for stance, clip_name in STANCES.items():
        clip = next(k for k in bake["clips"] if k["name"] == clip_name)
        data = open(os.path.join(BAKE, clip["data"]), "rb").read()
        off = 4 * clip["frames"]  # frame 0, after the time stamps
        world = []
        for i, n in enumerate(nodes):
            v = struct.unpack_from("<10f", data, off + i * 40)
            local = (v[0:3], v[3:7], v[7:10])
            world.append(compose(root if n["parent"] < 0 else world[n["parent"]], local))
        out = []
        for c in hit:
            below = c["path"].find("/Root/")
            if below >= 0:
                a, b, r = capsule(world[by_path[c["path"][below + 1:]]], c)
            elif c["depth"] == 1:
                if stance in NO_ROOT_CAPSULE:
                    continue
                a, b, r = capsule(((0.0, 0.0, 0.0), (0.0, 0.0, 0.0, 1.0), (scale,) * 3), c)
            else:
                a, b, r = capsule(compose(root, c["local"]), c)
            out.append({"name": c["name"], "layer": c["layer"], "head": c["tag"] == "Head", "trigger": c["trigger"],
                        "a": [round(x, 5) for x in a], "b": [round(x, 5) for x in b], "radius": round(r, 5)})
        # `PlayerController.HeadPosition`: the head collider's transform (`SkinPack.HeadCollider`).
        head = world[next(i for i, n in enumerate(nodes) if n["name"] == "HeadCollider")][0]
        stances[stance] = {"clip": clip_name, "head_position": [round(x, 5) for x in head], "colliders": out}

    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    json.dump({
        "source": [PLAYER, "ProjectSettings/DynamicsManager.asset", "unity-bake-output/character.json"],
        "hit_layers": layers, "queries_hit_triggers": triggers, "same_colliders": same, "differences": differences,
        "root_scale": scale,
        # Every collider of the prefab as serialized, with its object's own local position and scale.
        "prefab_colliders": [dict({k: c[k] for k in ("path", "shape", "layer", "tag", "trigger", "enabled", "radius", "height", "direction", "center")},
                                  position=c["local"][0], scale=c["local"][2])
                             for c in sorted(cols, key=lambda c: c["path"])],
        "stances": stances,
    }, open(OUT, "w"), indent=1)
    print(f"{OUT}: {len(hit)} hit colliders of {len(cols)}, layers {layers}, {len(same)} other prefabs identical, {len(stances)} stances")
    for d in differences:
        for c in d["colliders"]:
            print(f"  {d['prefab']} differs: {c['collider']} {c['player']} -> {c['this']}")
    for stance, s in stances.items():
        h = next(c for c in s["colliders"] if c["head"])
        print(f"  {stance:9} {s['clip']:14} {len(s['colliders'])} colliders, head at y {(h['a'][1] + h['b'][1]) / 2:.3f} r {h['radius']:.3f}")


if __name__ == "__main__":
    main()
