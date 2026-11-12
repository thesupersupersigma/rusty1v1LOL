"""building area: per-weapon damage-to-buildings table from the exported WeaponBaseData ScriptableObjects.

Scans EXP/Assets/MonoBehaviour/*.asset for WeaponBaseData (script fileID -1037363597 in 1v1.dll) and writes
ignored/re/building/weapon_building_damage.csv: one row per weapon asset with DamageToBuildings / DamageToPlayers per
level, attack type, rounds per shot, whether hits play the building shake animation, explosion damage.
(The combat area owns the full weapons.csv; this is only the building-relevant slice, with source paths.)
"""
import csv, os, re

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
EXP = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets")
OUT = os.path.join(ROOT, "ignored/re/building")
os.makedirs(OUT, exist_ok=True)
ATTACK = {0: "Hitscan", 1: "Projectile", 2: "Melee", 3: "SelfUse"}

def num(s):
    return float(s) if s not in (None, "") else None

def main():
    d = os.path.join(EXP, "MonoBehaviour")
    rows = []
    for fn in sorted(os.listdir(d)):
        if not fn.endswith(".asset"):
            continue
        p = os.path.join(d, fn)
        t = open(p, encoding="utf8", errors="ignore").read()
        if "fileID: -1037363597, guid: 9df183ff" not in t:
            continue
        name = re.search(r"m_Name: (.*)", t).group(1).strip()
        wid = re.search(r"\n  Id: (.*)", t)
        wid = wid.group(1).strip() if wid else ""
        head, _, lv = t.partition("\n  _statsByLevel:")
        atk = re.search(r"\n    AttackType: (\d+)", head)
        atk = ATTACK.get(int(atk.group(1)), "?") if atk else "?"
        rps = re.search(r"RoundsPerShot:\s*\n(?:      .*\n)*?      fakeValue: (\S+)", head)
        hitanim = re.search(r"PlayHitAnimationForBuildings: (\d)", head)
        expl = re.search(r"DoesExplodeOnHit: (\d)", head)
        maxt = re.search(r"MaxTargetsHit: (\d+)", head)
        dmgb = [float(x) for x in re.findall(r"\n      DamageToBuildings: (\S+)", lv)]
        dmgp = [float(x) for x in re.findall(r"\n      DamageToPlayers: (\S+)", lv)]
        rpm = [float(x) for x in re.findall(r"\n  - RoundsPerMinute: (\S+)", lv)]
        fmt = lambda a: ";".join(("%g" % x) for x in a)
        rows.append([name, wid, atk, rps.group(1) if rps else "", maxt.group(1) if maxt else "", hitanim.group(1) if hitanim else "", expl.group(1) if expl else "",
                     len(dmgb), fmt(dmgb), fmt(dmgp), fmt(rpm), os.path.relpath(p, ROOT).replace("\\", "/")])
    with open(os.path.join(OUT, "weapon_building_damage.csv"), "w", newline="", encoding="utf8") as f:
        w = csv.writer(f)
        w.writerow(["asset_name", "weapon_id", "attack_type", "rounds_per_shot", "max_targets_hit", "play_hit_anim_for_buildings", "explodes_on_hit", "levels",
                    "damage_to_buildings_by_level", "damage_to_players_by_level", "rounds_per_minute_by_level", "source"])
        w.writerows(rows)
    print(len(rows), "weapon assets")

if __name__ == "__main__":
    main()
