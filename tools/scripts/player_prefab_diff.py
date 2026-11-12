"""player area: diff movement/health values between the player-family prefabs (PolyPlayer, BattleRoyaleBot, BasicZombie, FastZombie).
Prints only fields whose (decoded) value differs from PolyPlayer for vThirdPersonController, PlayerHealth, PlayerController, Rigidbody, BotController.
"""
import sys, os
sys.path.insert(0, os.path.dirname(__file__))
from player_yaml import *

def vals(name):
    out = {}
    for d in load_docs(EXP + "/Assets/Resources/%s.prefab" % name):
        dd = d["data"]
        if d["type"] == "MonoBehaviour":
            c = script_class(dd).split(".")[-1]
        elif d["type"] == "Rigidbody" and dd["m_GameObject"]["fileID"]:
            c = "Rigidbody"
        else:
            continue
        if c not in ("vThirdPersonController", "PlayerHealth", "PlayerController", "Rigidbody", "BotController", "PlayerRevive"):
            continue
        for k, v in dd.items():
            if isinstance(v, dict):
                o = obscured(v)
                v = o[0] if o else None if set(v) <= {"fileID", "guid", "type"} else str(v)[:80]
            if isinstance(v, list) or v is None:
                continue
            out[(c, k)] = v
    return out

base = vals("PolyPlayer")
for n in sys.argv[1:] or ["BattleRoyaleBot", "BasicZombie", "FastZombie"]:
    o = vals(n)
    print("== %s vs PolyPlayer" % n)
    for k in sorted(set(base) | set(o)):
        if k[1] in ("m_Enabled", "m_ObjectHideFlags") or str(k[1]).startswith("m_Corr"):
            continue
        if base.get(k) != o.get(k):
            print("  %s.%s: %s -> %s" % (k[0], k[1], base.get(k), o.get(k)))
