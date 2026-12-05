"""player area: dump the compiled per-layer data of the PlayerAnimator controller straight from the build.

AssetRipper 2.0.0 writes every layer with `m_Mask: {fileID: 0}` (it never rebuilds AvatarMasks), but a
player build keeps each layer's mask compiled into its LayerConstant: `m_BodyMask` (a HumanPoseMask,
three 32-bit words) and `m_SkeletonMask` (transform path hashes + weights). This reads them with
UnityPy, names everything through the controller's `m_TOS` (hash -> string) table, and adds the
parameter list and each layer's state names. Decoding the body-mask bits into body parts happens in
`datagen` (tools/datagen/src/animator.rs), so the rule lives next to its test.

Output: ignored/re/character/avatar_masks.json
Usage:  target/venv/bin/python -I tools/scripts/extract_avatar_masks.py [<Data dir>] [<controller name>]
        (defaults: ignored/1v1.LOL/1v1_LOL_Data, PlayerAnimator; needs `pip install UnityPy` in the venv)
Read-only on the build.
"""
import json, os, sys

import UnityPy

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
DATA = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "ignored/1v1.LOL/1v1_LOL_Data")
NAME = sys.argv[2] if len(sys.argv) > 2 else "PlayerAnimator"
OUT = os.path.join(ROOT, "ignored/re/character/avatar_masks.json")
# AnimatorControllerParameterType
PARAM_TYPES = {1: "Float", 3: "Int", 4: "Bool", 9: "Trigger"}


def find_controller():
    hits = []
    for f in sorted(os.listdir(DATA)):
        p = os.path.join(DATA, f)
        if os.path.isdir(p) or f.endswith((".resS", ".resource")):
            continue
        try:
            env = UnityPy.load(p)
        except Exception:
            continue  # not a serialized file
        for o in env.objects:
            if o.type.name == "AnimatorController" and o.peek_name() == NAME:
                hits.append((f, o))
    if len(hits) != 1:
        sys.exit("expected one AnimatorController %r in %s, found %d" % (NAME, DATA, len(hits)))
    return hits[0]


def main():
    fname, obj = find_controller()
    t = obj.read_typetree()
    c = t["m_Controller"]
    tos = dict(t["m_TOS"])

    def name(h):
        if h not in tos:
            sys.exit("hash %d not in m_TOS" % h)
        return tos[h]

    defaults = c["m_DefaultValues"]["data"]
    params = []
    for v in c["m_Values"]["data"]["m_ValueArray"]:
        ty = PARAM_TYPES.get(v["m_Type"])
        if ty is None:
            sys.exit("unknown parameter type %d" % v["m_Type"])
        arr = {"Float": "m_FloatValues", "Int": "m_IntValues"}.get(ty, "m_BoolValues")
        params.append({"name": name(v["m_ID"]), "type": ty, "default": defaults[arr][v["m_Index"]]})

    layers = []
    for i, L in enumerate(c["m_LayerArray"]):
        d = L["data"]
        bm = d["m_BodyMask"]
        sm = c["m_StateMachineArray"][d["m_StateMachineIndex"]]["data"]
        layers.append({
            "index": i,
            "name": name(d["m_Binding"]),
            "state_machine_index": d["m_StateMachineIndex"],
            "synchronized_layer_index": d["m_StateMachineSynchronizedLayerIndex"],
            "blending_mode": d["(int&)m_LayerBlendingMode"],  # 0 override, 1 additive
            "default_weight": d["m_DefaultWeight"],
            "ik_pass": d["m_IKPass"],
            "synced_layer_affects_timing": d["m_SyncedLayerAffectsTiming"],
            "body_mask_words": [bm["word0"], bm["word1"], bm["word2"]],
            "skeleton_mask": [
                {"path": tos.get(e["m_PathHash"], "#%d" % e["m_PathHash"]), "weight": e["m_Weight"]}
                for e in d["m_SkeletonMask"]["data"]["m_Data"]
            ],
            "states": [name(s["data"]["m_NameID"]) for s in sm["m_StateConstantArray"]],
        })

    out = {
        "source": "%s path_id %d (%s)" % (fname, obj.path_id, NAME),
        "unity_version": str(obj.assets_file.unity_version),
        "controller": NAME,
        "parameters": params,
        "layers": layers,
    }
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "w", newline="\n") as fh:
        json.dump(out, fh, indent=1)
        fh.write("\n")
    for L in layers:
        print(L["index"], L["name"], L["blending_mode"], L["default_weight"], L["body_mask_words"],
              len(L["skeleton_mask"]), "skeleton entries", len(L["states"]), "states")
    print("wrote", OUT)


main()
