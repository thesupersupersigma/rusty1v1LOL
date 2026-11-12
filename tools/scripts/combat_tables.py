"""combat: build markdown table fragments for docs/map/combat.md from ignored/re/combat/*.csv -> ignored/re/combat/_frag_*.md"""
import csv, os, re, math
R = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "ignored", "re", "combat"))
def rd(n): return list(csv.DictReader(open(os.path.join(R, n), encoding="utf8")))
def f(x):
    try: v = float(x)
    except: return str(x)
    return str(int(v)) if v == int(v) else ("%.4g" % v)
W = rd("weapons.csv")
def shots_per_s(r):
    rpm = float(r["L1/RoundsPerMinute"] or 0); n = max(int(float(r["L1/BurstFireCount"] or 1)), 1); bd = float(r["L1/BurstFireDelay"] or 0)
    return n / (60 / rpm + (n - 1) * bd) if rpm else 0
def row(r, with_levels=True):
    t = r["Stats/AttackType"]; mt = r["Stats/WeaponType"]
    pel = int(float(r["Stats/RoundsPerShot"] or 1)); d = float(r["L1/DamageSettings/DamageToPlayers"] or 0)
    dps = d * pel * shots_per_s(r)
    sp = "%s/%s/+%s" % (f(r["L1/SpreadSettings/DefaultSpread"]), f(r["L1/SpreadSettings/AimingSpread"]), f(r["L1/SpreadSettings/IncreasePerShot"]))
    fo = "%s->%s" % (f(r["L1/DamageSettings/MaxDamageDistance"]), f(r["L1/DamageSettings/MinDamageDistance"])) if r["L1/DamageSettings/IsDamageAffectedByDistance"] == "1" else "none"
    hs = f(r["L1/DamageSettings/HeadshotMultiplier"]) if r["L1/DamageSettings/CanHeadshot"] == "1" else "-"
    dm = f(d) + ("x%d" % pel if pel > 1 else "")
    lv = ("%s (Lv50 %s)" % (dm, f(r["Lmax/DamageSettings/DamageToPlayers"]))) if r["levels"] != "1" else dm
    mag = "%s/%s" % (f(r["L1/AmmoSettings/MagazineSize"]), f(r["L1/AmmoSettings/MaxAmmoCapacity"]))
    return "| %s | %s | %s | %s | %s | %s | %s | %s | %s | %s | %s | %s |" % (r["asset"], mt, t, lv, f(r["L1/DamageSettings/DamageToBuildings"]), hs, f(r["L1/RoundsPerMinute"]), mag, f(r["L1/AmmoSettings/ReloadTime"]), sp, f(r["Stats/Range"]) + " (" + fo + ")", f(dps))
hdr = "| Weapon | Type | Attack | Dmg to players (x pellets) | Dmg to buildings | Headshot x | RPM | Mag/Max ammo | Reload s | Spread def/aim/+shot | Range m (falloff max->min dist) | Raw DPS |\n|---|---|---|---|---|---|---|---|---|---|---|---|"
main = [r for r in W if "_br_" not in r["Id"]]
open(os.path.join(R, "_frag_weapons.md"), "w", encoding="utf8").write(hdr + "\n" + "\n".join(row(r) for r in main) + "\n")
# BR tiers
fam = {}
for r in W:
    m = re.match(r"(.*)_br_(\d)$", r["Id"])
    if m: fam.setdefault(r["asset"].rsplit(" ", 1)[0], {})[int(m.group(2))] = r
lines = ["| BR family | Dmg tier1..5 | RPM | Mag | Reload s tier1..5 | Range | Rarity tier1..5 |", "|---|---|---|---|---|---|---|"]
for k, d in fam.items():
    t = [d[i] for i in sorted(d)]
    pel = int(float(t[0]["Stats/RoundsPerShot"] or 1))
    lines.append("| %s | %s | %s | %s | %s | %s | %s |" % (k, "/".join(f(x["L1/DamageSettings/DamageToPlayers"]) for x in t) + (" x%d" % pel if pel > 1 else ""), f(t[0]["L1/RoundsPerMinute"]), f(t[0]["L1/AmmoSettings/MagazineSize"]), "/".join(f(x["L1/AmmoSettings/ReloadTime"]) for x in t), f(t[0]["Stats/Range"]), "/".join(x["BaseRarity"][:3] for x in t)))
open(os.path.join(R, "_frag_br.md"), "w", encoding="utf8").write("\n".join(lines) + "\n")
# abilities
A = rd("abilities.csv"); C = rd("champions.csv")
who = {}
for c in C:
    for k in ("Active", "Passive", "Ultimate"):
        if c[k]: who[c[k]] = c["asset"] + " (" + k.lower() + ")"
import ast
def short(v):
    if v.startswith("{"):
        try:
            d = ast.literal_eval(v); return "{" + ",".join("%s=%s" % (k, x) for k, x in d.items() if x not in (0, 0.0)) + "}"
        except Exception: return v
    return v
def keyvals(r, skip=("Cooldown",)):
    ks = [k[3:] for k in r if k.startswith("L0/") and r[k] != "" and k[3:] not in skip + ("TriggerAbility",)]
    out = []
    for k in ks:
        v0, v1 = r["L0/" + k], r["Lmax/" + k]
        if r["varies/" + k] == "yes": out.append("%s %s->%s" % (k, short(v0), short(v1)))
        else: out.append("%s %s" % (k, short(v0)))
    return "; ".join(out)
lines = ["| Ability | Class | Kind | Champion | Cooldown s (Lv0->Lv10) | Duration | Level data (Lv0->Lv10) |", "|---|---|---|---|---|---|---|"]
for r in A:
    kind = "passive" if r["class"].endswith("Passive") else "active"
    cd = ("%s->%s" % (f(r["L0/Cooldown"]), f(r["Lmax/Cooldown"]))) if r.get("L0/Cooldown") else "-"
    dur = f(r["L0/Duration"]) if r.get("L0/Duration") else "-"
    lines.append("| %s | %s | %s | %s | %s | %s | %s |" % (r["asset"], r["class"], kind, who.get(r["asset"], "none (unreferenced)"), cd, dur, keyvals(r, ("Cooldown", "Duration"))))
open(os.path.join(R, "_frag_abilities.md"), "w", encoding="utf8").write("\n".join(lines) + "\n")
# armor
AR = rd("armor.csv")
lines = ["| Armor | Type | Rarity | HP bonus Lv1->Lv50 | Shield bonus Lv1->Lv50 | Weapon modifier | Player modifier |", "|---|---|---|---|---|---|---|"]
for r in AR:
    pm = ",".join(x.split("/")[-1] + "=" + r[x] for x in r if x.startswith("L1/PlayerStatModifier/") and r[x] not in ("0", "0.0", ""))
    lines.append("| %s | %s | %s | %s->%s | %s->%s | %s | %s |" % (r["asset"], r["ArmorType"], r["BaseRarity"], r["L1/HealthBonus"], r["Lmax/HealthBonus"], r["L1/ShieldBonus"], r["Lmax/ShieldBonus"], r["L1/WeaponStatModifiers"] or "-", pm or "-"))
open(os.path.join(R, "_frag_armor.md"), "w", encoding="utf8").write("\n".join(lines) + "\n")
lines = ["| Champion | Active | Passive | Ultimate | Upgrade shards (Lv1..10) | Upgrade LOL coins |", "|---|---|---|---|---|---|"]
for c in C: lines.append("| %s | %s | %s | %s | %s | %s |" % (c["asset"], c["Active"], c["Passive"], c["Ultimate"] or "(none assigned)", c["upgrade_shards"].replace(";", "/"), c["upgrade_coins"].replace(";", "/")))
open(os.path.join(R, "_frag_champions.md"), "w", encoding="utf8").write("\n".join(lines) + "\n")
print("fragments written")
