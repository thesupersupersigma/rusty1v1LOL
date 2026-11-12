"""modes: list BotController dummies / WeaponPickups / MovingPlatforms of the offline practice scenes with world positions.

Output ignored/re/modes/offline_scene_objects.csv (scene, kind, path, x,y,z, key flags, source_path). Reads modes_scene_extract jsonl dumps.
"""
import csv, glob, json, os
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
OUT = os.path.join(ROOT, "ignored/re/modes")
rows = []
for scene in ("Offline__AimTrainer", "Offline__WeaponTestOffline", "Other__ShortTutorial", "Other__LongTutorial"):
    p = os.path.join(OUT, "scene_components", scene + ".jsonl")
    rel = os.path.relpath(p, ROOT).replace("\\", "/")
    for l in open(p, encoding="utf8"):
        d = json.loads(l); c = d["class"].split(".")[-1]
        if c not in ("BotController", "WeaponPickup", "MovingPlatform", "SupplyCrate"):
            continue
        f = d["fields"]; pos = d["world_pos"] or [None] * 3
        flags = ""
        if c == "BotController":
            flags = "static={_isStaticBot} canMove={_canMove} oneHit={_shouldDieInOneHit} respawn={_shouldRespawn}/{_respawnTime}s canShoot={_canShoot} animator={_isAnimatorActive}".format(**{k: f.get(k) for k in ("_isStaticBot", "_canMove", "_shouldDieInOneHit", "_shouldRespawn", "_respawnTime", "_canShoot", "_isAnimatorActive")})
        elif c == "MovingPlatform":
            flags = json.dumps({k: v for k, v in f.items() if not k.startswith("m_") and not isinstance(v, (dict, list))})
        rows.append({"scene": scene.split("__")[1], "kind": c, "path": d["path"], "x": pos[0], "y": pos[1], "z": pos[2], "flags": flags, "source_path": rel})
with open(os.path.join(OUT, "offline_scene_objects.csv"), "w", newline="", encoding="utf8") as fh:
    w = csv.DictWriter(fh, fieldnames=["scene", "kind", "path", "x", "y", "z", "flags", "source_path"]); w.writeheader(); w.writerows(rows)
print(len(rows), "rows")
