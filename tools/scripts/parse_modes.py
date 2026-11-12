"""Flattens Resources/ModesProperties.asset into ignored/re/modes.csv (one row per mode, all scalar fields + scene list)."""
import csv, os, re
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
src = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets/Resources/ModesProperties.asset")
GMT = ["Standard", "BattleRoyale", "Clash", "LOLBall", "DogTags"]
WCT = {0: "LastPlayersStanding", 1: "ScoreBased", 2: "Race", 3: "Zombies", 99: "Undefined"}
modes, cur, ctx = [], None, None
for ln in open(src, encoding="utf8").read().split("\n"):
    if ln.startswith("  - ModeName:"):
        cur = {"ModeName": ln.split(":", 1)[1].strip(), "_scenes": []}; modes.append(cur); ctx = None; continue
    if cur is None: continue
    if ln.startswith("  ") and not ln.startswith("   ") and not ln.startswith("  -"):
        cur = None; continue
    m = re.match(r"^    (\w+):(?: (.*))?$", ln)
    if m:
        ctx = m.group(1); v = (m.group(2) or "").strip()
        if v: cur[ctx] = v
        continue
    m = re.match(r"^      - (\S.*)$", ln)   # list items (m_keys under _scenePool; SubModes use deeper indent)
    if m and ctx == "_scenePool": cur["_scenes"].append(m.group(1).strip())
for md in modes:
    md["GameModeTypeName"] = GMT[int(md["GameModeType"])]
    md["WinConditionName"] = WCT[int(md["WinConditionType"])]
cols = ["ModeName", "GameModeTypeName", "WinConditionName", "_scenes"]
for md in modes:
    for k in md:
        if k not in cols: cols.append(k)
with open(os.path.join(ROOT, "ignored/re/modes.csv"), "w", newline="", encoding="utf8") as fh:
    w = csv.DictWriter(fh, fieldnames=cols); w.writeheader()
    for md in modes: md = dict(md); md["_scenes"] = ";".join(md["_scenes"]); w.writerow(md)
print(len(modes), "modes,", len(cols), "fields")
for md in modes:
    print(f'{md["ModeName"]}|{md["GameModeTypeName"]}|{md["WinConditionName"]}|off={md.get("IsOffline")}|{md.get("MinPlayers")}-{md.get("MaxPlayers")}|{";".join(md["_scenes"])}')
