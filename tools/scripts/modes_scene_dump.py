"""modes: dump every component (raw fields) of the GameObjects whose name matches a regex, plus child names.

usage: python modes_scene_dump.py <scene.unity (path or relative to Assets/Scenes)> <name-regex> [--exact] [--depth N]
Prints per matching GameObject: path, then each component document (class id / resolved script class) with its parsed fields
(long lists truncated). Streaming, one pass to index + one pass to emit; safe on 100 MB scenes.
"""
import csv, json, os, re, sys
sys.path.insert(0, os.path.dirname(__file__))
import modes_uyaml as Y

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
EXP = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets")
HDR = re.compile(r"^--- !u!(\d+) &(-?\d+)")
SCRIPT = re.compile(r"m_Script: \{fileID: (-?\d+), guid: ([0-9a-f]{32})")
UNITY_CLASSES = {1: "GameObject", 4: "Transform", 20: "Camera", 23: "MeshRenderer", 33: "MeshFilter", 54: "Rigidbody", 64: "MeshCollider", 65: "BoxCollider",
                 81: "AudioListener", 82: "AudioSource", 95: "Animator", 108: "Light", 111: "Animation", 114: "MonoBehaviour", 135: "SphereCollider",
                 136: "CapsuleCollider", 137: "SkinnedMeshRenderer", 198: "ParticleSystem", 199: "ParticleSystemRenderer", 212: "SpriteRenderer",
                 222: "CanvasRenderer", 223: "Canvas", 224: "RectTransform", 225: "CanvasGroup", 205: "LODGroup", 96: "TrailRenderer", 120: "LineRenderer"}


def short(v, n=90):
    s = json.dumps(v) if not isinstance(v, str) else v
    return s if len(s) <= n else s[:n] + "..."


def main():
    a = sys.argv[1:]
    scene, rx = a[0], re.compile(a[1], re.I)
    exact = "--exact" in a
    p = scene if os.path.exists(scene) else os.path.join(EXP, "Scenes", scene)
    lut = {(r["guid"], int(r["file_id"])): r["class"] for r in csv.DictReader(open(os.path.join(ROOT, "ignored/re/script_guids.csv"), encoding="utf8"))}
    gos, father, tgo = {}, {}, {}
    # pass 1: names + hierarchy
    cur = None
    with open(p, encoding="utf8", errors="ignore") as f:
        for ln in f:
            m = HDR.match(ln)
            if m:
                cur = (int(m.group(1)), int(m.group(2))); continue
            if cur is None:
                continue
            if cur[0] == 1 and ln.startswith("  m_Name:"):
                gos[cur[1]] = ln[9:].strip()
            elif cur[0] in (4, 224):
                if ln.startswith("  m_GameObject:"):
                    tgo[cur[1]] = int(re.search(r"fileID: (-?\d+)", ln).group(1))
                elif ln.startswith("  m_Father:"):
                    father[cur[1]] = int(re.search(r"fileID: (-?\d+)", ln).group(1))
    go_of_t = {t: g for t, g in tgo.items()}
    t_of_go = {g: t for t, g in tgo.items()}
    children = {}
    for t, fa in father.items():
        if fa in go_of_t:
            children.setdefault(go_of_t[fa], []).append(go_of_t[t])
    match = {g for g, nm in gos.items() if (nm == a[1] if exact else rx.search(nm))}
    print(f"{len(match)} GameObject(s) match {a[1]!r} in {os.path.basename(p)}")

    def path(g):
        out = []
        while g is not None:
            out.append(gos.get(g, "?")); t = t_of_go.get(g); fa = father.get(t, 0)
            g = go_of_t.get(fa)
        return "/".join(reversed(out))
    # pass 2: components of matches
    cur = None; buf = []; comps = {}

    def flush():
        if cur and cur[0] not in (1,):
            txt = "\n".join(buf)
            m = re.search(r"m_GameObject: \{fileID: (-?\d+)", "\n".join(buf[:14]))
            if m and int(m.group(1)) in match:
                comps.setdefault(int(m.group(1)), []).append((cur[0], buf[:]))
    with open(p, encoding="utf8", errors="ignore") as f:
        for ln in f:
            m = HDR.match(ln)
            if m:
                flush(); cur = (int(m.group(1)), int(m.group(2))); buf = []; continue
            if cur is not None:
                buf.append(ln.rstrip("\n"))
        flush()
    for g in sorted(match, key=path):
        print("=" * 100)
        print("GO:", path(g), "| children:", [gos.get(c, "?") for c in children.get(g, [])][:25])
        for cid, body in comps.get(g, []):
            d = Y.parse_lines(body)
            d = next(iter(d.values())) if isinstance(d, dict) and len(d) == 1 else d
            cname = UNITY_CLASSES.get(cid, f"class{cid}")
            if cid == 114:
                m = SCRIPT.search("\n".join(body[:14]))
                cname = "MonoBehaviour:" + (lut.get((m.group(2), int(m.group(1))), "?") if m else "?")
            print("  --", cname)
            if isinstance(d, dict):
                for k, v in d.items():
                    if k in ("m_ObjectHideFlags", "m_CorrespondingSourceObject", "m_PrefabInstance", "m_PrefabAsset", "m_GameObject", "m_EditorHideFlags", "m_EditorClassIdentifier", "m_Script"):
                        continue
                    print(f"       {k}: {short(v)}")


if __name__ == "__main__":
    main()
