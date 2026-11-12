"""modes: decode Resources/ModesProperties.asset into ignored/re/modes/modes_decoded.csv (+ families, zone_phases input).

Every row = one ModeInfo entry. Enum ints become names (from the decompiled enums), the scene pool gets weights,
families are assigned by name rules, each row carries the source asset path + line number.
"""
import csv, os, struct, sys, re
sys.path.insert(0, os.path.dirname(__file__))
import modes_uyaml as Y

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
EXP = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets")
SRC = os.path.join(EXP, "Resources/ModesProperties.asset")
OUT = os.path.join(ROOT, "ignored/re/modes")
os.makedirs(OUT, exist_ok=True)

ENUMS = {
    "GameModeType": ["Standard", "BattleRoyale", "Clash", "LOLBall", "DogTags"],
    "WinConditionType": {0: "LastPlayersStanding", 1: "ScoreBased", 2: "Race", 3: "Zombies", 99: "Undefined"},
    "SpawnPointsType": ["Single", "FFA", "Teams"],
    "GameStartTransitionType": ["StartInstantly", "Countdown", "Clash"],
    "MatchmakingType": ["Photon", "PhotonRanked", "UnityMatchmaker"],
    "RankType": ["OneVsOne", "TwoVsTwo", "BoxOneVsOne"],
    "RespawnType": ["Unlimited", "Elimination", "Custom"],
    "GameModeAnalyticsType": ["Default", "BattleRoyal"],
}


def en(field, v):
    t = ENUMS[field]
    i = int(v)
    if isinstance(t, dict):
        return t.get(i, f"?{i}")
    return t[i] if 0 <= i < len(t) else f"?{i}"


def family(name, d):
    n = name
    if n in ("Practice", "AimTrainer", "WeaponTest"):
        return "Offline practice tools"
    if n in ("ShortTutorial", "LongTutorial"):
        return "Tutorials"
    if n == "Test":
        return "Test (no scene)"
    if n.startswith("PipeRun"):
        return "PipeRun (scene missing)"
    if n.startswith("Vikings"):
        return "Vikings (scene missing)"
    if n.startswith("Gulag"):
        return "Gulag (scene missing)"
    if n.startswith("Zombies"):
        return "Zombies"
    if n.startswith("Pumpkin"):
        return "Pumpkin Ball"
    if n.startswith("LOLBall"):
        return "LOL Ball"
    if n.startswith("TeamDogTags"):
        return "DogTags"
    if n.startswith("Farm"):
        return "Farm"
    if "Clash_Box" in n:
        return "Clash Box"
    if "Clash" in n:
        return "Clash"
    if "BoxFight" in n:
        return "BoxFight"
    if n in ("Snow_Zone",):
        return "ZoneWars (Snow, scene missing)"
    if "ZoneWars" in n or n == "Zone_Custom":
        return "ZoneWars"
    if n in ("BotsPracticeMatch", "BotsPracticeMatchFTUE", "MiniBattleRoyaleBots", "MiniBattleRoyaleBotsTeams", "Showdown_Offline", "Showdown_FTUE", "BattleRoyaleFirstMatch"):
        return "BR bots / practice / FTUE"
    if n.startswith("MiniBattleRoyale"):
        return "Mini BR"
    if n.startswith("GrandBattleRoyale"):
        return "Grand BR"
    if n.startswith("Showdown"):
        return "Showdown"
    if n.startswith("BattleRoyale") or n == "Teams_2v2_Competitive":
        return "Zone BR on NormalMapZone"
    return "Standard arena (1v1/2v2/FFA/Party)"


def main():
    raw = open(SRC, encoding="utf8").read().split("\n")
    # line numbers of each '  - ModeName:' for source citations
    starts = [i + 1 for i, ln in enumerate(raw) if ln.startswith("  - ModeName:")]
    docs = Y.parse_asset(SRC)
    assert len(docs) == 1
    modes = docs[0][2]["MonoBehaviour"]["_modesInfo"] if "MonoBehaviour" in docs[0][2] else docs[0][2]["_modesInfo"]
    assert len(modes) == len(starts), (len(modes), len(starts))
    scene_files = set()
    for dp, _, fs in os.walk(os.path.join(EXP, "Scenes")):
        for f in fs:
            if f.endswith(".unity"):
                scene_files.add(f[:-6])
    rel = os.path.relpath(SRC, ROOT).replace("\\", "/")
    rows = []
    fields = None
    for m, ln in zip(modes, starts):
        sp = m.get("_scenePool", {})
        keys = sp.get("m_keys") or []
        vals_hex = sp.get("m_values", "") or ""
        w = [struct.unpack("<i", bytes.fromhex(vals_hex[i:i + 8]))[0] for i in range(0, len(vals_hex), 8)] if vals_hex else []
        row = {"Family": family(m["ModeName"], m), "ModeName": m["ModeName"]}
        row["GameModeType_name"] = en("GameModeType", m["GameModeType"])
        row["WinConditionType_name"] = en("WinConditionType", m["WinConditionType"])
        row["ScenePool"] = ";".join(f"{k}:{x}" for k, x in zip(keys, w))
        row["ScenesExistInInstall"] = ";".join(f"{k}={'yes' if k in scene_files or k in ('NormalMap','Zombies') else 'NO'}" for k in keys)
        for f_, enum in (("SpawnPointsType", "SpawnPointsType"), ("GameStartTransitionType", "GameStartTransitionType"),
                         ("MatchmakingType", "MatchmakingType"), ("RankType", "RankType"), ("RespawnType", "RespawnType"),
                         ("GameModeAnalyticsType", "GameModeAnalyticsType")):
            row[f_ + "_name"] = en(enum, m.get(f_, 0))
        sub = m.get("SubModes") or []
        row["SubModes"] = ";".join(s.get("ModeName", "") for s in sub) if isinstance(sub, list) else ""
        sw = m.get("StartingWeapons") or []
        row["StartingWeapons"] = ";".join(sw) if isinstance(sw, list) else ""
        for k, v in m.items():
            if k in ("_scenePool", "SubModes", "StartingWeapons", "ScoreIcon"):
                continue
            row[k] = v
        row["source_path"] = rel
        row["source_line"] = ln
        rows.append(row)
        fields = list(row.keys()) if fields is None else fields
    # union of columns, stable order: ours first
    allcols = []
    for r in rows:
        for k in r:
            if k not in allcols:
                allcols.append(k)
    front = ["Family", "ModeName", "GameModeType_name", "WinConditionType_name", "ScenePool", "ScenesExistInInstall", "IsOffline", "IsCustomGame", "MinPlayers", "MaxPlayers"]
    cols = front + [c for c in allcols if c not in front and c not in ("source_path", "source_line")] + ["source_path", "source_line"]
    order = {}
    for r in rows:
        order.setdefault(r["Family"], len(order))
    rows.sort(key=lambda r: (order[r["Family"]], r["ModeName"]))
    with open(os.path.join(OUT, "modes_decoded.csv"), "w", newline="", encoding="utf8") as fh:
        w = csv.DictWriter(fh, fieldnames=cols, extrasaction="ignore")
        w.writeheader()
        w.writerows(rows)
    print(len(rows), "modes,", len(cols), "columns")
    fam = {}
    for r in rows:
        fam.setdefault(r["Family"], []).append(r["ModeName"])
    for k, v in fam.items():
        print(f"{k} ({len(v)}): {', '.join(v)}")


if __name__ == "__main__":
    main()
