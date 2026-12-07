"""skins area: every player skin, read from the build, in the bake format `charbake` converts.

The original has 27 skins (`LocalProductsData._skinPackProducts`) in 11 skin packs (the Addressables
bundle `skinpacks`, prefabs `Assets/Prefabs/SkinPacks/*.prefab`). A skin is one body part of a pack
(`PlayerSkinPart.Renderers`: the skinned body plus, for most, a static face on the `Head` bone).
Structure (hierarchy, parts, materials) comes from the AssetRipper export; vertex data comes from the
build with UnityPy (checked bit for bit against the Unity bake of the default body).

Output (all under ignored/re/skins/, read-only on the build and the export):
  inventory.json        every skin, pack, part, material, and the rig check against the baked rig
  <skin id>/            per skin, a "bake output" (docs/port/character.md section 5, no clips) plus
                        `materials[].shader/props` (every number of the material) and `attach`
Usage:  target/venv/bin/python -I tools/scripts/extract_skins.py [<skinpacks bundle>]
        (default: the bundle in ignored/1v1.LOL; needs UnityPy in the venv, see docs/port/skins.md)
"""
import csv, glob, json, math, os, shutil, struct, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from player_yaml import EXP, ROOT, load_docs, script_class

import UnityPy
from UnityPy.helpers.MeshHelper import MeshHandler

ASSETS = EXP + "/Assets"
OUT = os.path.join(ROOT, "ignored/re/skins")
BAKE = os.path.join(ROOT, "ignored/unity-bake-output")
BUNDLE = (sys.argv[1:] or glob.glob(ROOT + "/ignored/1v1.LOL/1v1_LOL_Data/StreamingAssets/aa/StandaloneWindows64/skinpacks__*.bundle"))[0]
SCALE = 0.95  # PolyPlayer.prefab's root scale; the packs are its children
# Names are remote data (`SkinRemoteProductData.Name`); these come from the asset names. (inferred)
NAMES = {
    "Default": "Default", "lol.1v1.playerskins.pack.13": "Zombie (female)", "lol.1v1.playerskins.pack.16": "Zombie (male)",
    "lol.1v1.playerskins.pack.65": "Leader (Midas)", "lol.1v1.playerskins.pack.66": "Cyborg Ninja (Voltage)",
    "lol.1v1.playerskins.pack.67": "Rock Golem (Blaze)", "lol.1v1.playerskins.pack.68": "Samurai Warrior (Ryujin)",
    "lol.1v1.playerskins.pack.69": "Ninja (Shadow)", "lol.1v1.playerskins.pack.293": "Snowman (Frost)",
    "lol.1v1.playerskins.pack.quick.default": "Quick", "lol.1v1.playerskins.pack.quick.cyber": "Cyber Quick",
    "lol.1v1.playerskins.pack.quick.golden": "Golden Quick", "lol.1v1.playerskins.pack.quick.pink": "Pink Quick",
    "lol.1v1.playerskins.pack.quick.red": "Red Quick", "lol.1v1.playerskins.pack.quick.gamelegends_1": "Unspeakable Quick",
    "lol.1v1.playerskins.pack.quick.gamelegends_2": "Rug Quick", "lol.1v1.playerskins.pack.quick.gamelegends_3": "Lazar Quick",
    "lol.1v1.playerskins.pack.quick.gamelegends_4": "Clix Quick", "lol.1v1.playerskins.pack.quick.gamelegends_5": "Slogo Quick",
    "lol.1v1.playerskins.pack.violet.default": "Violet", "lol.1v1.playerskins.pack.violet.rainbow": "Rainbow Violet",
    "lol.1v1.playerskins.pack.violet.dark": "Dark Violet", "lol.1v1.playerskins.pack.sentinel.default": "Sentinel",
    "lol.1v1.playerskins.pack.fang.default": "Fang", "lol.1v1.playerskins.pack.fang.dark": "Dark Fang",
    "lol.1v1.playerskins.pack.poseidon.default": "Poseidon (human)", "lol.1v1.playerskins.pack.poseidon.aqua": "Poseidon (aqua)",
}

# ---- Unity matrices: row-major lists of 16, column vectors (Unity's convention) -----------------


def mul(a, b):
    return [sum(a[r * 4 + k] * b[k * 4 + c] for k in range(4)) for r in range(4) for c in range(4)]


def trs(p, q, s):
    x, y, z, w = q
    r = [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w),
         2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w),
         2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]
    return [r[0] * s[0], r[1] * s[1], r[2] * s[2], p[0],
            r[3] * s[0], r[4] * s[1], r[5] * s[2], p[1],
            r[6] * s[0], r[7] * s[1], r[8] * s[2], p[2], 0, 0, 0, 1]


def inverse(m):
    """Gauss-Jordan inverse of a 4x4 (row-major list of 16)."""
    a = [list(m[r * 4:r * 4 + 4]) + [1.0 if r == c else 0.0 for c in range(4)] for r in range(4)]
    for c in range(4):
        p = max(range(c, 4), key=lambda r: abs(a[r][c]))
        a[c], a[p] = a[p], a[c]
        d = a[c][c]
        a[c] = [v / d for v in a[c]]
        for r in range(4):
            if r != c:
                f = a[r][c]
                a[r] = [x - f * y for x, y in zip(a[r], a[c])]
    return [a[r][4 + c] for r in range(4) for c in range(4)]


def rotation_of(m):
    """Quaternion (x, y, z, w) of the rotation part of a TRS matrix (scale divided out)."""
    cols = [[m[r * 4 + c] for r in range(3)] for c in range(3)]
    cols = [[v / math.sqrt(sum(x * x for x in col)) for v in col] for col in cols]
    r = [[cols[c][i] for c in range(3)] for i in range(3)]
    t = r[0][0] + r[1][1] + r[2][2]
    if t > 0:
        s = math.sqrt(t + 1) * 2
        return [(r[2][1] - r[1][2]) / s, (r[0][2] - r[2][0]) / s, (r[1][0] - r[0][1]) / s, s / 4]
    i = max(range(3), key=lambda k: r[k][k])
    j, k = (i + 1) % 3, (i + 2) % 3
    s = math.sqrt(r[i][i] - r[j][j] - r[k][k] + 1) * 2
    q = [0.0] * 4
    q[i], q[3] = s / 4, (r[k][j] - r[j][k]) / s
    q[j], q[k] = (r[j][i] + r[i][j]) / s, (r[k][i] + r[i][k]) / s
    return q


def qangle(a, b):
    d = abs(sum(x * y for x, y in zip(a, b)))
    return math.degrees(2 * math.acos(min(1.0, d)))


# ---- the export: guids, products, prefabs ---------------------------------------------------------
GUID = {}
for sub in ("Mesh", "Material", "Avatar", "AnimatorController", "AnimatorOverrideController", "Texture2D", "AnimationClip", "Shader"):
    for meta in glob.glob(f"{ASSETS}/{sub}/**/*.meta", recursive=True):
        for line in open(meta, encoding="utf8", errors="ignore"):
            if line.startswith("guid:"):
                GUID[line.split()[1]] = meta[: -len(".meta")]
                break


def asset(ref):
    """Path of the asset a {fileID, guid} reference names, or None."""
    return GUID.get(ref.get("guid")) if isinstance(ref, dict) and ref.get("fileID") else None


def stem(path):
    return os.path.splitext(os.path.basename(path))[0] if path else None


def listed(v):
    return v if isinstance(v, list) else []


def products():
    d = [x for x in load_docs(ASSETS + "/Resources/LocalProductsData.asset") if x["type"] == "MonoBehaviour"][0]["data"]
    return [{"id": p["Id"], "thumbnail": p["ThumbnailAdress"], "head": p.get("Head") or "", "body": p["Body"],
             "label": p["SkinPackLabel"]["m_LabelString"]} for p in d["_skinPackProducts"]]


def properties():
    d = [x for x in load_docs(ASSETS + "/Resources/GameProperties.asset") if x["type"] == "MonoBehaviour"][0]["data"]
    return {"starting": listed(d["_startingDefaultSkins"]), "locker": listed(d["_lockerDefaultSkins"]),
            "default_label": d["_defaultLabel"]["m_LabelString"]}


def pack_prefabs():
    """label -> prefab path, from the Addressables catalog (the label is the last key)."""
    out = {}
    for row in csv.DictReader(open(ROOT + "/ignored/re/addressables_catalog.csv", encoding="utf8")):
        if row["internal_id"].startswith("Assets/Prefabs/SkinPacks/"):
            out[row["keys"].split("|")[-1]] = os.path.join(ASSETS, "..", row["internal_id"])
    return out


class Pack:
    """One SkinPack prefab: its transforms, components and the node a Transform fileID names."""

    def __init__(self, path):
        self.docs = {d["file_id"]: d for d in load_docs(path)}
        self.go = {i: d["data"] for i, d in self.docs.items() if d["type"] == "GameObject"}
        self.tr = {i: d["data"] for i, d in self.docs.items() if d["type"] == "Transform"}
        self.go_of = {i: t["m_GameObject"]["fileID"] for i, t in self.tr.items()}
        self.tr_of = {g: i for i, g in self.go_of.items()}
        self.root = [i for i, t in self.tr.items() if t["m_Father"]["fileID"] == 0][0]
        self.name = self.go[self.go_of[self.root]]["m_Name"]
        self.comps = {g: [self.docs[c["component"]["fileID"]] for c in d["m_Component"]] for g, d in self.go.items()}
        self.pack = next(d["data"] for d in self.docs.values() if d["type"] == "MonoBehaviour" and script_class(d["data"]) == "SkinPack")
        self.parts = {}
        for d in self.docs.values():
            if d["type"] == "MonoBehaviour" and script_class(d["data"]) == "PlayerSkinPart":
                self.parts[(d["data"]["PartName"], d["data"]["Part"])] = d["data"]

    def node_name(self, tr_id):
        return self.go[self.go_of[tr_id]]["m_Name"]

    def path(self, tr_id):
        out = []
        while tr_id:
            out.append(self.node_name(tr_id))
            tr_id = self.tr[tr_id]["m_Father"]["fileID"]
        return "/".join(reversed(out))

    def component(self, tr_id, kind):
        g = self.go_of[tr_id]
        return next((c["data"] for c in self.comps[g] if c["type"] == kind), None)

    def tr_of_component(self, file_id):
        """Transform of the GameObject a component fileID belongs to."""
        return self.tr_of[self.docs[file_id]["data"]["m_GameObject"]["fileID"]]

    def world(self, tr_id):
        chain = []
        while tr_id:
            chain.append(tr_id)
            tr_id = self.tr[tr_id]["m_Father"]["fileID"]
        m = trs([0, 0, 0], [0, 0, 0, 1], [1, 1, 1])
        for t in reversed(chain):
            x = self.tr[t]
            m = mul(m, trs([x["m_LocalPosition"][k] for k in "xyz"], [x["m_LocalRotation"][k] for k in "xyzw"],
                           [x["m_LocalScale"][k] for k in "xyz"]))
        return m


def material(path, cache={}):
    """A .mat of the export: shader, textures, colours, floats."""
    if path in cache:
        return cache[path]
    d = load_docs(path)[0]["data"]
    sp = d["m_SavedProperties"]
    shader = stem(asset(d["m_Shader"]))
    textures = {k: {"file": os.path.basename(asset(v["m_Texture"])), "scale": [v["m_Scale"]["x"], v["m_Scale"]["y"]],
                    "offset": [v["m_Offset"]["x"], v["m_Offset"]["y"]]}
                for k, v in (sp.get("m_TexEnvs") or {}).items() if asset(v["m_Texture"])}
    colors = {k: [v["r"], v["g"], v["b"], v["a"]] for k, v in (sp.get("m_Colors") or {}).items()}
    floats = dict(sp.get("m_Floats") or {})
    queue = d.get("m_CustomRenderQueue", -1)
    cache[path] = {"name": d["m_Name"], "shader": shader, "textures": textures, "colors": colors, "floats": floats, "queue": queue}
    return cache[path]


# ---- the build: meshes ----------------------------------------------------------------------------
print("reading", os.path.relpath(BUNDLE, ROOT))
ENV = UnityPy.load(BUNDLE)
MESHES = {}
for o in ENV.objects:
    if o.type.name == "Mesh":
        m = o.read()
        MESHES[m.m_Name] = m


def mesh_name(path):
    for line in open(path, encoding="utf8", errors="ignore"):
        if line.startswith("  m_Name:"):
            return line.split(":", 1)[1].strip()
    raise SystemExit(f"{path}: no m_Name")


def decode(m):
    h = MeshHandler(m)
    h.process()
    n = len(h.m_Vertices)
    assert len(h.m_Normals) == n and (not h.m_UV0 or len(h.m_UV0) == n), m.m_Name
    return h, h.get_triangles()


def write(folder, name, fmt, rows):
    data = b"".join(struct.pack("<" + fmt, *r) if isinstance(r, (tuple, list)) else struct.pack("<" + fmt, r) for r in rows)
    open(os.path.join(folder, name), "wb").write(data)
    return name


# ---- the rig check against the baked rig --------------------------------------------------------
BAKED = json.load(open(BAKE + "/character.json"))["nodes"]
BAKED_BY_NAME = {n["name"]: n for n in BAKED}
# Not rig: faces, accessories and effects hang under the head or the hand and differ per skin.
NOT_RIG = ("SM_Chr_", "SM_Item", "SM_Char", "SM_Santa", "SM_Attach", "4th_july")


def rig_check(pack):
    """Compare the pack's skeleton (everything under `Root`) with the baked one, by bone name."""
    kids = {}
    for t, x in pack.tr.items():
        kids.setdefault(x["m_Father"]["fileID"], []).append(t)
    root = next(t for t in kids[pack.root] if pack.node_name(t) == "Root")
    nodes = {}

    def walk(t, parent):
        nodes.setdefault(pack.node_name(t), (parent, t))
        for c in kids.get(t, []):
            walk(c, pack.node_name(t))

    walk(root, "QUICK")
    names = {n for n in nodes if not n.startswith(NOT_RIG)}
    baked = {n for n in BAKED_BY_NAME if not n.startswith(NOT_RIG)}
    parents = [(n, nodes[n][0], BAKED[BAKED_BY_NAME[n]["parent"]]["name"]) for n in names & baked
               if nodes[n][0] != BAKED[BAKED_BY_NAME[n]["parent"]]["name"]]
    off = []
    for n in sorted(names & baked):
        x, b = pack.tr[nodes[n][1]], BAKED_BY_NAME[n]
        dp = math.dist([x["m_LocalPosition"][k] for k in "xyz"], b["position"])
        dr = qangle([x["m_LocalRotation"][k] for k in "xyzw"], b["rotation"])
        if dp > 0.005 or dr > 1.0:
            off.append([n, round(dp, 3), round(dr, 1)])
    return {"bones": len(names), "shared": len(names & baked), "missing": sorted(baked - names), "extra": sorted(names - baked),
            "parent_mismatches": parents, "rest_differs": off}


def bind_locals(joints, node_parent, bind):
    """Each joint's local transform at bind time, `B_parent * inverse(B_joint)` (the mesh's own placement
    cancels out), as {joint node: (position, rotation)}; a joint whose parent is not a joint has none."""
    at = {n: i for i, n in enumerate(joints)}
    out = {}
    for i, n in enumerate(joints):
        p = node_parent[n]
        if p in at:
            m = mul(bind[at[p]], inverse(bind[i]))
            out[n] = ([m[3], m[7], m[11]], rotation_of(m))
    return out


def read_bind(folder, mesh):
    raw = open(os.path.join(folder, mesh["bind_poses"]), "rb").read()
    return [list(struct.unpack_from("<16f", raw, 64 * i)) for i in range(len(mesh["joints"]))]


def baked_state():
    """The baked default body: its joints' bind-local transforms by name, the bones the clips write (the
    humanoid bones: the animator, not the prefab, decides their pose) and the hips height."""
    b = json.load(open(BAKE + "/character.json"))
    nodes, mesh = b["nodes"], b["meshes"][0]
    parent = [n["parent"] for n in nodes]
    locals_ = bind_locals(mesh["joints"], parent, read_bind(BAKE, mesh))
    by_name = {nodes[n]["name"]: v for n, v in locals_.items()}
    count, written = len(nodes), set()
    for clip in b["clips"]:
        f = clip["frames"]
        pose = struct.unpack_from(f"<{f * count * 10}f", open(os.path.join(BAKE, clip["data"]), "rb").read(), f * 4)
        for i in range(1, count):
            for fr in range(f):
                o = (fr * count + i) * 10
                if math.dist(pose[o:o + 3], nodes[i]["position"]) > 1e-5 or 1 - abs(sum(x * y for x, y in zip(pose[o + 3:o + 7], nodes[i]["rotation"]))) > 1e-6:
                    written.add(nodes[i]["name"])
                    break
    return by_name, written


BAKED_LOCALS, HUMANOID = baked_state()


def bind_vs_baked(joints, names, node_parent, bind):
    """How far this mesh's bind pose is from the baked default body's, bone by bone (shared names only)."""
    worst_p, worst_r, who_p, who_r, n = 0.0, 0.0, None, None, 0
    for node, (p, q) in bind_locals(joints, node_parent, bind).items():
        k = names[node]
        if k not in BAKED_LOCALS:
            continue
        n += 1
        dp, dr = math.dist(p, BAKED_LOCALS[k][0]), qangle(q, BAKED_LOCALS[k][1])
        if dp > worst_p:
            worst_p, who_p = dp, k
        if dr > worst_r:
            worst_r, who_r = dr, k
    return {"compared": n, "max_position_m": round(worst_p, 4), "at_position": who_p, "max_rotation_deg": round(worst_r, 2), "at_rotation": who_r}


def hips_height(pack, joints_tr, bind, positions):
    """Height of the hips above the ground when the soles are on it, at the mesh's bind pose: the lowest
    vertex with the hips where the prefab has them. The animator scales the hips by this (humanoid scale)."""
    hips = next(t for t in pack.tr if pack.node_name(t) == "Hips")
    jh = pack.world(hips)
    s = mul(jh, bind[[pack.node_name(t) for t in joints_tr].index("Hips")])
    low = min(s[4] * x + s[5] * y + s[6] * z + s[7] for x, y, z in positions)
    return jh[7] - low


# ---- one skin -----------------------------------------------------------------------------------
ATTACH = {"DefaultHandler": "defaultHandler", "LHandler": "LHandHolder"}  # the names the client looks up


def extract(skin, pack, report):
    part = pack.parts.get((skin["body"], 0))
    if part is None:
        raise SystemExit(f"{skin['id']}: no body part {skin['body']!r} in {pack.name}")
    rends = [pack.tr_of_component(r["fileID"]) for r in part["Renderers"] if r["fileID"] in pack.docs]
    skinned = [t for t in rends if pack.component(t, "SkinnedMeshRenderer")]
    static = [t for t in rends if pack.component(t, "MeshRenderer") and pack.component(t, "MeshFilter")]
    skipped = sorted({pack.docs[r["fileID"]]["type"] for r in part["Renderers"] if r["fileID"] in pack.docs}
                     - {"SkinnedMeshRenderer", "MeshRenderer"})
    if len(skinned) != 1:
        raise SystemExit(f"{skin['id']}: {len(skinned)} skinned renderers")
    smr = pack.component(skinned[0], "SkinnedMeshRenderer")
    bones = [b["fileID"] for b in smr["m_Bones"]]
    if 0 in bones or len(bones) != len(set(bones)):
        raise SystemExit(f"{skin['id']}: bones missing or repeated")
    attach = {k: pack.pack[k]["fileID"] for k in ATTACH if pack.pack[k]["fileID"]}
    # nodes: the bones, the hand sockets and the static meshes' nodes, with their ancestors, in file order
    need = set()
    for t in [*bones, *attach.values(), *static]:
        while t and t != pack.root:
            need.add(t)
            t = pack.tr[t]["m_Father"]["fileID"]
    order, index = [pack.root], {pack.root: 0}

    def walk(t):
        for c in pack.tr[t]["m_Children"]:
            c = c["fileID"]
            if c in need:
                index[c] = len(order)
                order.append(c)
                walk(c)

    walk(pack.root)
    rename = {t: ATTACH[k] for k, t in attach.items()}
    nodes = []
    for t in order:
        x = pack.tr[t]
        nodes.append({"name": "QUICK" if t == pack.root else rename.get(t, pack.node_name(t)),
                      "parent": index[x["m_Father"]["fileID"]] if t != pack.root else -1,
                      "position": [x["m_LocalPosition"][k] for k in "xyz"], "rotation": [x["m_LocalRotation"][k] for k in "xyzw"],
                      "scale": [x["m_LocalScale"][k] for k in "xyz"]})
    names = [n["name"] for n in nodes]
    siblings = {(n["parent"], n["name"]) for n in nodes}
    if len(siblings) != len(nodes):
        raise SystemExit(f"{skin['id']}: two sibling nodes with one name, the animation paths would clash")

    folder = os.path.join(OUT, skin["id"])
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(folder + "/textures")
    mats, mat_index, meshes = [], {}, []

    def add_material(ref):
        path = asset(ref)
        if path is None:
            raise SystemExit(f"{skin['id']}: a renderer has no material")
        if path in mat_index:
            return mat_index[path]
        m = material(path)
        tex = m["textures"].get("_BaseMap") or m["textures"].get("_MainTex")
        c = m["colors"].get("_Color") or m["colors"].get("_BaseColor") or [1, 1, 1, 1]
        for t in m["textures"].values():
            shutil.copy(os.path.join(ASSETS, "Texture2D", t["file"]), folder + "/textures/" + t["file"])
        props = {k: v for k, v in {**m["floats"], **m["colors"]}.items() if not k.startswith("__")}
        emi = m["textures"].get("_Emission")
        mats.append({"name": m["name"], "base_color": c, "base_texture": "textures/" + tex["file"] if tex else "",
                     "emission_texture": "textures/" + emi["file"] if emi else "",
                     "alpha_blend": m["queue"] >= 3000, "textures": [{"property": k, **v, "file": "textures/" + v["file"]} for k, v in m["textures"].items()],
                     "shader": m["shader"], "props": props})
        mat_index[path] = len(mats) - 1
        return mat_index[path]

    def add_mesh(t, kind):
        rend = pack.component(t, kind)
        ref = rend["m_Mesh"] if kind == "SkinnedMeshRenderer" else pack.component(t, "MeshFilter")["m_Mesh"]
        path = asset(ref)
        if path is None:
            return None  # a built-in mesh (a cube behind an emitter), not part of the look
        m = MESHES[mesh_name(path)]
        h, tris = decode(m)
        if len(tris) > len(rend["m_Materials"]):
            raise SystemExit(f"{skin['id']}: {len(tris)} submeshes, {len(rend['m_Materials'])} materials")
        n = len(h.m_Vertices)
        tag = f"mesh{len(meshes)}"
        info = {"name": pack.node_name(t), "skinned": kind == "SkinnedMeshRenderer", "node": -1 if kind == "SkinnedMeshRenderer" else index[t],
                "vertex_count": n, "tangents": "", "joints": [], "bind_poses": "", "bone_indices": "", "bone_weights": "", "uvs": ""}
        info["positions"] = write(folder, tag + "_pos.bin", "fff", h.m_Vertices)
        info["normals"] = write(folder, tag + "_nrm.bin", "fff", [v[:3] for v in h.m_Normals])
        if h.m_UV0:
            info["uvs"] = write(folder, tag + "_uv.bin", "ff", h.m_UV0)
        if kind == "SkinnedMeshRenderer":
            tr = [b["fileID"] for b in rend["m_Bones"]]
            bind = [[getattr(M, f"e{r}{c}") for r in range(4) for c in range(4)] for M in m.m_BindPose]
            if len(bind) != len(tr) or not h.m_BoneIndices or any(i >= len(tr) for v in h.m_BoneIndices for i in v):
                raise SystemExit(f"{skin['id']}: bind poses or bone indices do not fit the {len(tr)} bones")
            info["joints"] = [index[b] for b in tr]
            info["bind_poses"] = write(folder, tag + "_bind.bin", "f" * 16, bind)
            info["bone_indices"] = write(folder, tag + "_bi.bin", "HHHH", h.m_BoneIndices)
            info["bone_weights"] = write(folder, tag + "_bw.bin", "ffff", h.m_BoneWeights)
            report["bind"] = bind_vs_baked(info["joints"], names, [n["parent"] for n in nodes], bind)
            report["hips_height"] = round(hips_height(pack, tr, bind, h.m_Vertices), 4)
            # Humanoid bones: the animator writes their pose, so the skeleton rests where the mesh was bound.
            for node, (pos, rot) in bind_locals(info["joints"], [n["parent"] for n in nodes], bind).items():
                if names[node] in HUMANOID and names[node] != "Hips":
                    nodes[node]["position"], nodes[node]["rotation"] = [round(v, 7) for v in pos], [round(v, 7) for v in rot]
        info["submeshes"] = []
        for k, tri in enumerate(tris):
            flat = [i for f in tri for i in f]
            info["submeshes"].append({"material": add_material(rend["m_Materials"][k]), "index_count": len(flat),
                                      "indices": write(folder, f"{tag}_idx{k}.bin", "I", flat)})
        meshes.append(info)
        report.setdefault("vertices", 0)
        report["vertices"] += n
        report["triangles"] = report.get("triangles", 0) + sum(len(t) for t in tris)
        return info

    body = add_mesh(skinned[0], "SkinnedMeshRenderer")
    extras = []
    for t in static:
        if add_mesh(t, "MeshRenderer"):
            extras.append(pack.node_name(t))
    bake = {"format_version": 1, "unity_version": "2022.3.53f1", "fps": 30, "character": "PolyPlayer", "player_scale": [SCALE] * 3,
            "nodes": nodes, "materials": mats, "meshes": meshes, "clips": [],
            "skin": {"id": skin["id"], "pack": pack.name, "body": skin["body"]}}
    json.dump(bake, open(folder + "/character.json", "w"), indent=1)
    report.update({"joints": len(body["joints"]), "nodes": len(nodes), "extras": extras, "skipped": skipped, "materials": [m["name"] for m in mats],
                   "shaders": sorted({m["shader"] for m in mats}), "textures": sorted({t["file"] for m in mats for t in m["textures"]}),
                   "attach": {v: pack.path(attach[k]) for k, v in ATTACH.items() if k in attach}})
    return report


def main():
    prod, prop, prefabs = products(), properties(), pack_prefabs()
    packs = {label: Pack(path) for label, path in prefabs.items()}
    inventory = {"starting_default_skins": prop["starting"], "locker_default_skins": prop["locker"], "default_label": prop["default_label"],
                 "packs": [], "skins": []}
    for label, pack in sorted(packs.items()):
        p = pack.pack
        path = asset(p["AnimatorController"])
        controller, overrides = stem(path), []
        if path and path.endswith(".overrideController"):
            for d in load_docs(path):
                for c in listed(d["data"].get("m_Clips")):
                    overrides.append([stem(asset(c["m_OriginalClip"])), stem(asset(c["m_OverrideClip"]))])
        inventory["packs"].append({"label": label, "prefab": pack.name, "avatar": stem(asset(p["PackAvatar"])), "controller": controller,
                                   "override_clips": overrides, "rig": rig_check(pack),
                                   "body_parts": sorted(k[0] for k in pack.parts if k[1] == 0), "other_parts": len([k for k in pack.parts if k[1] != 0])})
    for s in prod:
        pack = packs[s["label"]]
        report = extract(s, pack, {"id": s["id"], "name": NAMES[s["id"]], "pack": pack.name, "label": s["label"], "body": s["body"],
                                   "head": s["head"], "thumbnail": s["thumbnail"],
                                   "rarity": "Mythic" if "Mythic" in s["body"] else None})
        body_part = pack.parts[(s["body"], 0)]
        report["custom_animator"] = stem(asset(body_part["AnimatorController"])) if body_part.get("HasCustomAnimator") else None
        inventory["skins"].append(report)
        print(f"{s['id']}: {report['joints']} joints, {report['vertices']} vertices, extras {report['extras']}")
    quick = next(x for x in inventory["skins"] if x["id"] == prop["starting"][0])["hips_height"]
    for x in inventory["skins"]:
        x["ground_offset"] = round(x["hips_height"] - quick, 3)
        # The bind pose (not the prefab's rest pose) is what the baked clips fit, see docs/port/skins.md
        b = x["bind"]
        x["rig"] = "exact" if b["max_position_m"] <= 0.01 and b["max_rotation_deg"] <= 1 else "proportions"
    json.dump(inventory, open(OUT + "/inventory.json", "w"), indent=1)
    print("wrote", os.path.relpath(OUT, ROOT) + "/inventory.json")


if __name__ == "__main__":
    main()
