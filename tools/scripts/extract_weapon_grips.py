"""character area: how weapon models sit in the hand and what `PlayerIK` aims with, for datagen (animator.ron).

Output: ignored/re/character/weapon_grips.json
Usage:  python3 -I -B tools/scripts/extract_weapon_grips.py
Read-only on the export. Per weapon prefab (`Assets/GameObject/<prefab>.prefab`): the transforms the
`WeaponModel` component names, relative to the prefab's root, in Unity space (datagen converts them):
  aim_reference     `_aimReference`: its forward is where the barrel points (`PlayerIK.RotateAimArm`)
  hand_ik_target    `_handIKTarget`: where the support hand goes (`PlayerIK.UpdateArmsIK`); a melee weapon
                    is also held by it (`MeleeWeaponModel.AddToPlayerLoadout`)
  in_hand           the root's local transform under the hand: the weapon is placed with zero position and
                    identity rotation (`WeaponModel.AddToPlayerLoadout`), a melee weapon takes its
                    `_handIKTarget`'s local transform instead
and `PlayerIK`'s serialized numbers from `PolyPlayer.prefab`.
"""
import json, os, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from player_yaml import EXP, ROOT, load_docs, script_class

OUT = os.path.join(ROOT, "ignored/re/character/weapon_grips.json")
PREFABS = ["ARPoly", "ShotgunPoly", "Sniper", "9mmPistol", "Pickaxe_0"]
PLAYER_IK = ["_aimPositionLerpSpeed", "_maxAimAngle", "_smoothArmIKRotation", "_smoothArmAlignWeight", "_rotateWeaponByAnimationSpeed"]


def trs(t):
    return {"position": [t["m_LocalPosition"][k] for k in "xyz"], "rotation": [t["m_LocalRotation"][k] for k in "xyzw"],
            "scale": [t["m_LocalScale"][k] for k in "xyz"]}


def mul(a, b):
    """Local transform of `b` inside `a` (positions and rotations; the scales used here are 1)."""
    (ax, ay, az, aw), (bx, by, bz, bw) = a["rotation"], b["rotation"]
    q = [aw * bx + ax * bw + ay * bz - az * by, aw * by - ax * bz + ay * bw + az * bx,
         aw * bz + ax * by - ay * bx + az * bw, aw * bw - ax * bx - ay * by - az * bz]
    x, y, z = [c * s for c, s in zip(b["position"], a["scale"])]
    qx, qy, qz, qw = ax, ay, az, aw
    # rotate (x, y, z) by a's rotation
    tx, ty, tz = 2 * (qy * z - qz * y), 2 * (qz * x - qx * z), 2 * (qx * y - qy * x)
    p = [x + qw * tx + (qy * tz - qz * ty), y + qw * ty + (qz * tx - qx * tz), z + qw * tz + (qx * ty - qy * tx)]
    return {"position": [a["position"][i] + p[i] for i in range(3)], "rotation": q, "scale": [a["scale"][i] * b["scale"][i] for i in range(3)]}


def model(prefab):
    docs = {d["file_id"]: d for d in load_docs(os.path.join(EXP, "Assets/GameObject", prefab + ".prefab"))}
    tr = {i: d["data"] for i, d in docs.items() if d["type"] == "Transform"}
    go = {i: d["data"] for i, d in docs.items() if d["type"] == "GameObject"}
    root = next(i for i, t in tr.items() if t["m_Father"]["fileID"] == 0)
    wm = next(d["data"] for d in docs.values() if d["type"] == "MonoBehaviour" and script_class(d["data"]).endswith("WeaponModel"))

    def below_root(t):
        """The transform of `t` inside the root (the root's own transform left out)."""
        chain = []
        while t != root:
            chain.append(trs(tr[t]))
            t = tr[t]["m_Father"]["fileID"]
        out = {"position": [0, 0, 0], "rotation": [0, 0, 0, 1], "scale": [1, 1, 1]}
        for x in reversed(chain):
            out = mul(out, x)
        return out

    named = {}
    for key, name in (("_aimReference", "aim_reference"), ("_handIKTarget", "hand_ik_target")):
        ref = wm[key]["fileID"]
        if ref not in tr:
            raise SystemExit(f"{prefab}: {key} is not a transform of the prefab")
        named[name] = below_root(ref)
    melee = script_class(wm) == "MeleeWeaponModel"
    named["in_hand"] = named["hand_ik_target"] if melee else {"position": [0, 0, 0], "rotation": [0, 0, 0, 1], "scale": [1, 1, 1]}
    return {"prefab": prefab, "model_class": script_class(wm), "root": go[tr[root]["m_GameObject"]["fileID"]]["m_Name"], **named}


def player_ik():
    docs = load_docs(os.path.join(EXP, "Assets/Resources/PolyPlayer.prefab"))
    ik = next(d["data"] for d in docs if d["type"] == "MonoBehaviour" and script_class(d["data"]) == "PlayerIK")
    if ik["_weaponIKAdjustList"]["fileID"] != 0:
        raise SystemExit("PlayerIK has a weapon IK adjust list now: its offsets would have to be read too")
    return {k: ik[k] for k in PLAYER_IK}


def main():
    out = {"player_ik": player_ik(), "models": [model(p) for p in PREFABS]}
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    json.dump(out, open(OUT, "w"), indent=1)
    print("wrote", os.path.relpath(OUT, ROOT))
    for m in out["models"]:
        print(m["prefab"], m["model_class"], "in_hand", [round(v, 3) for v in m["in_hand"]["position"]])


main()
