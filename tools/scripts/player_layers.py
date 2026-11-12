"""player area: decode TagManager layers + DynamicsManager layer-collision matrix + LayerMask bit values.

Writes ignored/re/player/layers.csv  (index, name, collides_with (names), source)
Usage: python tools/scripts/player_layers.py            -> writes csv
       python tools/scripts/player_layers.py 73345 ...  -> also prints decoded masks
Matrix format: m_LayerCollisionMatrix = 32 little-endian uint32, row i bit j set = layers i and j collide (verified symmetric).
"""
import sys, os, re, struct, csv
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
PS = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/ProjectSettings")

tm = open(os.path.join(PS, "TagManager.asset"), encoding="utf8").read()
lay = re.search(r"layers:\n((?:  - .*\n)+)", tm).group(1).strip("\n").split("\n")
names = [l[4:].strip() for l in lay]
names += [""] * (32 - len(names))
dyn = open(os.path.join(PS, "DynamicsManager.asset"), encoding="utf8").read()
h = re.search(r"m_LayerCollisionMatrix: (\w+)", dyn).group(1)
rows = [struct.unpack("<I", bytes.fromhex(h[i:i + 8]))[0] for i in range(0, len(h), 8)]


def decode(mask):
    return [names[i] or "layer%d" % i for i in range(32) if (mask >> i) & 1]


if __name__ == "__main__":
    out = os.path.join(ROOT, "ignored/re/player/layers.csv")
    os.makedirs(os.path.dirname(out), exist_ok=True)
    with open(out, "w", newline="", encoding="utf8") as f:
        w = csv.writer(f)
        w.writerow(["index", "name", "collides_with", "source"])
        for i in range(32):
            if not names[i]:
                continue
            w.writerow([i, names[i], ";".join(decode(rows[i])), "ProjectSettings/TagManager.asset + DynamicsManager.asset"])
    print("wrote", out)
    for a in sys.argv[1:]:
        print(a, "->", decode(int(a)))
