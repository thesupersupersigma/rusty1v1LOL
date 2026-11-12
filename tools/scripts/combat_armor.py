"""combat: flatten ArmorBaseData assets -> ignored/re/combat/armor.csv (+ armor_levels.csv)."""
import sys, os, csv, struct
sys.path.insert(0, os.path.dirname(__file__))
import combat_yaml as cy
RARITY = "Common Uncommon Rare Epic Legendary Mythic".split()
WTYPE = "None Melee AssaultRifle Shotgun SniperRifle SMG Pistol Trap Recovery Special".split()
MODV = "BonusShieldRegen BonusMaterialHarvest BonusAmmoCapacity BonusMagazineSize BonusReloadSpeed BonusDamage".split()
def ints(h):  # hex-packed little-endian int32 array
    h = str(h).strip()
    return [struct.unpack("<i", bytes.fromhex(h[i:i+8]))[0] for i in range(0, len(h), 8)] if h else []
def main():
    mb = os.path.join(cy.ASSETS, "MonoBehaviour"); rows, lrows = [], []
    for fn in sorted(os.listdir(mb)):
        if not fn.endswith(".asset"): continue
        m = cy.mono(os.path.join(mb, fn)); c = cy.cls_of(m) if m else None
        if not c or not c.endswith("ArmorBaseData"): continue
        src = "ExportedProject/Assets/MonoBehaviour/" + fn; lv = m["_statsByLevel"]
        mods = ints(m.get("_descriptionModifierVariables", ""))
        def modsummary(L):
            ks = ints(L["WeaponStatModifiers"].get("m_keys", "")); vs = L["WeaponStatModifiers"].get("m_values") or []
            out = []
            for k, v in zip(ks, vs):
                out.append(f"{WTYPE[k]}:" + ",".join(f"{a}={b}" for a, b in v.items() if b))
            return ";".join(out)
        row = {"asset": fn[:-6], "Id": m["Id"], "source": src, "ArmorType": ["BodyArmor", "Helmet"][m["ArmorType"]],
               "BaseRarity": RARITY[m["BaseRarity"]], "BaseLevel": m["BaseLevel"], "levels": len(lv),
               "descriptionFormat": m.get("_descriptionFormat", ""), "descriptionVars": ";".join(MODV[i] for i in mods)}
        for tag, L in (("L1", lv[0]), ("Lmax", lv[-1])):
            for k in ("HealthBonus", "ShieldBonus", "PowerScore", "BlueprintsToUpgrade", "LOLCoinsToUpgrade"): row[f"{tag}/{k}"] = L[k]
            row[f"{tag}/WeaponStatModifiers"] = modsummary(L)
            for k, v in L["PlayerStatModifier"].items(): row[f"{tag}/PlayerStatModifier/{k}"] = v
        rows.append(row)
        for i, L in enumerate(lv):
            r = {"asset": fn[:-6], "Id": m["Id"], "level": i + 1, "source": src}
            for k in ("HealthBonus", "ShieldBonus", "PowerScore", "BlueprintsToUpgrade", "LOLCoinsToUpgrade", "LOLTokensToUpgrade"): r[k] = L[k]
            r["WeaponStatModifiers"] = modsummary(L)
            for k, v in L["PlayerStatModifier"].items(): r["PlayerStatModifier/" + k] = v
            lrows.append(r)
    for name, data in (("armor.csv", rows), ("armor_levels.csv", lrows)):
        cols = []
        for r in data:
            for k in r:
                if k not in cols: cols.append(k)
        with open(os.path.join(cy.OUT, name), "w", newline="", encoding="utf8") as fh:
            w = csv.DictWriter(fh, fieldnames=cols); w.writeheader(); w.writerows(data)
    print(len(rows), "armors", len(lrows), "level rows")
    for r in rows: print(r["asset"], r["BaseRarity"], r["L1/HealthBonus"], r["L1/ShieldBonus"], "|", r["Lmax/HealthBonus"], r["Lmax/ShieldBonus"], "|", r["L1/WeaponStatModifiers"], r["Lmax/WeaponStatModifiers"], r["L1/PlayerStatModifier/BonusShieldRegen"], r["L1/PlayerStatModifier/BonusMaterialHarvestMultiplier"])
main()
