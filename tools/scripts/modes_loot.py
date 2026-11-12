"""modes: flatten SupplyCrate / WeaponPickupRandomizer / WeaponPickup data per scene.

Inputs : ignored/re/modes/scene_components/*.jsonl (modes_scene_extract.py output)
Outputs: ignored/re/modes/loot_summary.csv       one row per scene: counts of crates / weapon pickups / bot nodes / zombie+tutorial bots...
         ignored/re/modes/loot_supply_crates.csv one row per (scene, distinct crate config) with the numeric fields
         ignored/re/modes/loot_weapon_pools.csv  one row per (scene, table, pool index) with drop rate and weapon ids
"""
import collections, csv, glob, json, os
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
OUT = os.path.join(ROOT, "ignored/re/modes")
SK = {"m_ObjectHideFlags", "m_CorrespondingSourceObject", "m_PrefabInstance", "m_PrefabAsset", "m_GameObject", "m_EditorHideFlags", "m_EditorClassIdentifier",
      "m_Script", "m_Enabled", "m_Name", "_openCrateAnimation", "_proximityDetectionCollider", "_gameStartParticles", "_openBoxSound", "_loadoutLevelCurve"}
summ, crates, pools = [], [], []
for p in sorted(glob.glob(os.path.join(OUT, "scene_components", "*.jsonl"))):
    scene = os.path.basename(p)[:-6].split("__", 1)[1]
    rel = os.path.relpath(p, ROOT).replace("\\", "/")
    cnt = collections.Counter(); cfg = collections.OrderedDict()
    for l in open(p, encoding="utf8"):
        d = json.loads(l); c = d["class"].split(".")[-1]
        cnt[c] += 1
        if c == "SupplyCrate":
            k = json.dumps({a: b for a, b in d["fields"].items() if a not in SK}, sort_keys=True)
            cfg.setdefault(k, [0, d["path"]]); cfg[k][0] += 1
        if c == "WeaponPickupRandomizer":
            for i, x in enumerate(d["fields"].get("_possibleWeapons", [])):
                pools.append({"scene": scene, "table": "WeaponPickupRandomizer._possibleWeapons", "pool_index": i, "drop_rate": x["DropRate"], "items": ";".join(x["WeaponPool"]), "source": rel})
    for k, (n, ex) in cfg.items():
        d = json.loads(k)
        row = {"scene": scene, "crate_count_with_this_config": n, "example_path": ex, "source": rel}
        for a, b in d.items():
            if a == "_weaponPool":
                for i, x in enumerate(b):
                    pools.append({"scene": scene, "table": "SupplyCrate._weaponPool", "pool_index": i, "drop_rate": x["DropRate"], "items": ";".join(x["WeaponPool"]), "source": rel})
                row["_weaponPool_tiers"] = len(b)
            elif isinstance(b, (dict, list)):
                row[a] = json.dumps(b)
            else:
                row[a] = b
        crates.append(row)
    summ.append({"scene": scene, "SupplyCrate": cnt["SupplyCrate"], "WeaponPickup": cnt["WeaponPickup"], "bot_graph_Node": cnt["Node"], "NodePath": cnt["NodePath"],
                 "BotController": cnt["BotController"], "ZoneCircle": cnt["ZoneCircle"], "BotsManager": cnt["BotsManager"], "MovingPlatform": cnt["MovingPlatform"], "source": rel})


def dump(name, rows):
    cols = []
    for r in rows:
        for k in r:
            if k not in cols: cols.append(k)
    with open(os.path.join(OUT, name), "w", newline="", encoding="utf8") as fh:
        w = csv.DictWriter(fh, fieldnames=cols); w.writeheader(); w.writerows(rows)
    print(name, len(rows))


dump("loot_summary.csv", summ); dump("loot_supply_crates.csv", crates); dump("loot_weapon_pools.csv", pools)
