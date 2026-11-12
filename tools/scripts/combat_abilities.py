"""combat: flatten Ability + ChampionData assets -> ignored/re/combat/{abilities,ability_levels,champions}.csv"""
import sys, os, csv, re
sys.path.insert(0, os.path.dirname(__file__))
import combat_yaml as cy
SKIP = {"m_ObjectHideFlags","m_CorrespondingSourceObject","m_PrefabInstance","m_PrefabAsset","m_GameObject","m_Enabled","m_EditorHideFlags","m_Script","m_EditorClassIdentifier","references","dataPerLevel"}
def nk(k): return re.sub(r"^<(.+)>k__BackingField$", r"\1", k)
def norm(d):
    return {nk(k): v for k, v in d.items()}
def main():
    g = cy.guid_table(); mb = os.path.join(cy.ASSETS, "MonoBehaviour")
    abil, lrows, champs = [], [], []
    for fn in sorted(os.listdir(mb)):
        if not fn.endswith(".asset"): continue
        p = os.path.join(mb, fn); m = cy.mono(p); c = cy.cls_of(m) if m else None
        if not c: continue
        src = "ExportedProject/Assets/MonoBehaviour/" + fn
        if c.startswith("JustPlay.Gameplay.Abilities.") and not c.endswith("UXData"):
            docs = cy.load(p); root = docs[0][2]
            refs = {r["rid"]: r for r in root.get("references", {}).get("RefIds", [])}
            levels = [refs[x["rid"]] for x in root["dataPerLevel"] if x["rid"] in refs]
            row = {"asset": fn[:-6], "class": c.split(".")[-1], "source": src, "levels": len(levels)}
            for k, v in norm(root).items():
                if k in SKIP: continue
                row[k] = v
            row["levelDataClass"] = levels[0]["type"]["class"] if levels else ""
            ld = [norm(l["data"]) for l in levels]
            keys = []
            for d in ld:
                for k in d:
                    if k not in keys: keys.append(k)
            for k in keys:
                vals = [d.get(k) for d in ld]
                row["L0/" + k] = vals[0]; row["Lmax/" + k] = vals[-1]
                row["varies/" + k] = "yes" if len(set(map(str, vals))) > 1 else "no"
            abil.append(row)
            for i, d in enumerate(ld):
                r = {"asset": fn[:-6], "ID": row.get("ID"), "level_index": i, "source": src}; r.update(d); lrows.append(r)
        elif c.endswith("ChampionData"):
            champs.append((fn, m, src))
    # champions
    crow = []
    def aname(ref):
        return os.path.basename(g.get(ref.get("guid"), "")).replace(".asset", "") if isinstance(ref, dict) and ref.get("guid") else ""
    for fn, m, src in champs:
        mm = norm(m)
        crow.append({"asset": fn[:-6], "ID": mm["ID"], "source": src, "BasePowerScore": mm["BasePowerScore"], "PowerScoreIncreasePerLevel": mm["PowerScoreIncreasePerLevel"],
                     "Active": aname(mm["ActiveAbility"]), "Passive": aname(mm["PassiveAbility"]), "Ultimate": aname(mm["UltimateAbility"]),
                     "upgrade_shards": ";".join(str(x["Shards"]) for x in mm["UpgradeCosts"]), "upgrade_coins": ";".join(str(x["LOLCoins"]) for x in mm["UpgradeCosts"]),
                     "upgrade_texts": " | ".join(f'{i}:{t["ShortDescription"]}' for i, t in enumerate(mm["UpgradeTexts"]))})
    def w(name, rows):
        cols = []
        for r in rows:
            for k in r:
                if k not in cols: cols.append(k)
        with open(os.path.join(cy.OUT, name), "w", newline="", encoding="utf8") as fh:
            ww = csv.DictWriter(fh, fieldnames=cols); ww.writeheader(); ww.writerows(rows)
    w("abilities.csv", abil); w("ability_levels.csv", lrows); w("champions.csv", crow)
    print(len(abil), "abilities", len(lrows), "level rows", len(crow), "champions")
    for r in crow: print(r["asset"], "|", r["Active"], "|", r["Passive"], "|", r["Ultimate"], "|ps", r["BasePowerScore"], r["PowerScoreIncreasePerLevel"])
    print([a["asset"] for a in abil])
main()
