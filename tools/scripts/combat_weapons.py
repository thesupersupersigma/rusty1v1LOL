"""combat: flatten every WeaponBaseData asset to ignored/re/combat/weapons.csv (+ weapon_levels.csv). Run from anywhere."""
import sys, os, csv, struct
sys.path.insert(0, os.path.dirname(__file__))
import combat_yaml as cy

def dec(d):
    """Decode ACTk Obscured* dicts to plain values (uses fakeValue when active, else XOR-decodes hiddenValue)."""
    if isinstance(d, dict):
        if "currentCryptoKey" in d and "hiddenValue" in d:
            if d.get("fakeValueActive") and "fakeValue" in d: return d["fakeValue"]
            h, k = d["hiddenValue"], d["currentCryptoKey"]
            if "hiddenValueOldByte4" in d:  # ObscuredFloat
                try: return round(struct.unpack("<f", struct.pack("<i", (h ^ k) if abs(h ^ k) < 2**31 else 0))[0], 6)
                except Exception: return d.get("fakeValue")
            return d.get("fakeValue", h ^ k)
        return {k: dec(v) for k, v in d.items()}
    if isinstance(d, list): return [dec(x) for x in d]
    return d

ENUMS = {
 "WeaponType": "None Melee AssaultRifle Shotgun SniperRifle SMG Pistol Trap Recovery Special".split(),
 "AttackType": "Hitscan Projectile Melee SelfUse".split(),
 "CrosshairType": "None Melee AR Shotgun SMG Pinpoint Pistol Misc GrenadeLauncher RPG Flamethrower Seeker".split(),
 "RaycastType": "Ray Sphere Box".split(),
 "BaseRarity": "Common Uncommon Rare Epic Legendary Mythic".split(),
 "RestorationType": "None HealthAndArmor Health Armor".split(),
 "SkinType": "None Melee ByID".split(),
}
def enum(name, v):
    t = ENUMS.get(name)
    return t[v] if t and isinstance(v, int) and 0 <= v < len(t) else v

def model_table(g):
    """weapon Id -> (model component class, prefab path, serialized ranged-model fields) via EquipmentGraphicData.Prefab."""
    gd = os.path.join(cy.ASSETS, "Scripts/Equipment/Weapons/Data/Graphics"); out, cache = {}, {}
    for fn in sorted(os.listdir(gd)):
        if not fn.endswith(".asset"): continue
        m = cy.mono(os.path.join(gd, fn)); pr = (m or {}).get("Prefab") or {}
        pp = g.get(pr.get("guid"), "")
        if not pp: continue
        if pp not in cache: cache[pp] = cy.load(os.path.join(cy.ASSETS, pp))
        for fid, tn, d in cache[pp]:
            if fid == pr["fileID"]:
                out[m["ID"]] = ((cy.cls_of(d) or "").split(".")[-1], pp, d, "Assets/Scripts/Equipment/Weapons/Data/Graphics/" + fn)
    return out

def main():
    g = cy.guid_table(); models = model_table(g)
    mb = os.path.join(cy.ASSETS, "MonoBehaviour")
    rows, lrows = [], []
    for fn in sorted(os.listdir(mb)):
        if not fn.endswith(".asset"): continue
        p = os.path.join(mb, fn); m = cy.mono(p)
        c = cy.cls_of(m) if m else None
        if not c or "WeaponBaseData" not in c: continue
        m = dec(m); src = "ExportedProject/Assets/MonoBehaviour/" + fn
        st = m["Stats"]; lv = m["_statsByLevel"]
        row = {"asset": fn[:-6], "class": c.split(".")[-1], "source": src, "Id": m["Id"], "levels": len(lv)}
        for k in ("BaseRarity", "BaseLevel", "BasePowerScore", "_doesRarityScaleWithLevel", "SkinType", "DisplaySize"):
            row[k] = enum(k, m.get(k))
        mt = models.get(m["Id"])
        if mt:
            row["model_class"], row["model_prefab"] = mt[0], mt[1]
            for k in ("_defaultSpreadRatio", "_minDistanceForCrosshairRay", "_alwaysUseCrosshair", "_alwaysUseMuzzleBeam"):
                if k in mt[2]: row["model" + k] = mt[2][k]
            row["graphics_asset"] = mt[3]
        row["weapon_modifiers"] = ";".join(os.path.basename(g.get(x.get("guid"), "?")) for x in m.get("_weaponModifiers", []) if isinstance(x, dict))
        for k, v in cy.flat(st).items():
            if k.startswith(("StatsForLevel", "AnimationSettings", "EffectsSettings", "SoundSettings")): continue
            if v == "" or v is None: continue
            if isinstance(v, str) and v.startswith("ref:"):
                gid = v.split(":")[1]; v = g.get(gid, v) if gid else ""
            row["Stats/" + k] = enum(k, v)
        for k, v in cy.flat(st.get("AnimationSettings", {})).items():
            if k in ("PlayerMovesetID", "ShootAnimationType", "ShootAnimationTrigger", "ReloadAnimationTrigger"): row["Anim/" + k] = v
        for k, v in cy.flat(st.get("SoundSettings", {})).items(): row["Sound/" + k] = v
        def lvl(prefix, L):
            for k, v in cy.flat(L).items(): row[prefix + k] = v
        lvl("L1/", lv[0])
        if len(lv) > 1: lvl("Lmax/", lv[-1])
        if "ZoomedInStats" in m:
            lvl("Zoomed/", m["ZoomedInStats"]); row["ZoomedInDamageMultiplier"] = m.get("ZoomedInDamageMultiplier")
        rows.append(row)
        for i, L in enumerate(lv):
            r = {"asset": fn[:-6], "Id": m["Id"], "level": i + 1, "source": src}
            r.update(cy.flat(L)); lrows.append(r)
    cols = []
    for r in rows:
        for k in r:
            if k not in cols: cols.append(k)
    head = ["asset", "Id", "class", "levels", "source"]
    cols = head + [c for c in cols if c not in head]
    with open(os.path.join(cy.OUT, "weapons.csv"), "w", newline="", encoding="utf8") as fh:
        w = csv.DictWriter(fh, fieldnames=cols); w.writeheader(); w.writerows(rows)
    lc = []
    for r in lrows:
        for k in r:
            if k not in lc: lc.append(k)
    with open(os.path.join(cy.OUT, "weapon_levels.csv"), "w", newline="", encoding="utf8") as fh:
        w = csv.DictWriter(fh, fieldnames=lc); w.writeheader(); w.writerows(lrows)
    print(len(rows), "weapons,", len(cols), "cols;", len(lrows), "level rows")

if __name__ == "__main__": main()
