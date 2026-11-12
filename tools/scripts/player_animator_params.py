"""player area: list Animator controller parameters/layers/states and which decompiled scripts touch each parameter.

Output: ignored/re/player/animator_params.csv   (controller, param, type, default, set_by (script:line list), source path)
        ignored/re/player/animator_states_<controller>.txt  (layers, states with tags, speed, motion names)
Usage: python tools/scripts/player_animator_params.py [ControllerName ...]   (default PlayerAnimator)
Read-only on the export / decompiled trees.
"""
import sys, os, re, csv, collections
sys.path.insert(0, os.path.dirname(__file__))
from player_yaml import *

names = sys.argv[1:] or ["PlayerAnimator"]
DEC = os.path.join(ROOT, "ignored/decompiled")
OUT = os.path.join(ROOT, "ignored/re/player")
os.makedirs(OUT, exist_ok=True)

# index every call to Animator.SetX(...) / StringToHash("...") / Play / CrossFade in game code
set_re = re.compile(r'Animator\.StringToHash\("([^"]+)"\)')
call_re = re.compile(r'\.(SetBool|SetFloat|SetTrigger|SetInteger|ResetTrigger|GetBool|GetFloat|GetInteger)\(\s*"([^"]+)"')
hashvar_re = re.compile(r'(?:static readonly |readonly |private |public |const )*(?:static )?(?:readonly )?int\s+(\w+)\s*=\s*Animator\.StringToHash\("([^"]+)"\)')
usage = collections.defaultdict(set)   # param -> set(file)
for root in ("1v1", "Assembly-CSharp", "Assembly-CSharp-firstpass", "1v1.DevSettings"):
    base = os.path.join(DEC, root)
    for dp, dn, fn in os.walk(base):
        for f in fn:
            if not f.endswith(".cs"):
                continue
            p = os.path.join(dp, f)
            txt = open(p, encoding="utf8", errors="ignore").read()
            rel = os.path.relpath(p, ROOT).replace("\\", "/")
            hv = {}
            for m in hashvar_re.finditer(txt):
                hv[m.group(1)] = m.group(2)
            for m in call_re.finditer(txt):
                usage[m.group(2)].add("%s:%s(%s)" % (rel, m.group(1), "lit"))
            for var, pname in hv.items():
                for m in re.finditer(r"\.(SetBool|SetFloat|SetTrigger|SetInteger|ResetTrigger)\(\s*" + re.escape(var) + r"\b", txt):
                    usage[pname].add("%s:%s" % (rel, m.group(1)))
                if not re.search(r"\.(SetBool|SetFloat|SetTrigger|SetInteger|ResetTrigger)\(\s*" + re.escape(var) + r"\b", txt):
                    usage[pname].add("%s:hash-only" % rel)
TYPES = {1: "Float", 3: "Int", 4: "Bool", 9: "Trigger"}

# data-driven parameter names: ScriptableObject fields whose string value equals a parameter name
import glob
EXPA = EXP + "/Assets"
data_users = collections.defaultdict(collections.Counter)   # param -> Counter("fieldname @ folder")
kv = re.compile(r"^\s+(?:<(\w+)>k__BackingField|(\w+)):\s*([A-Za-z0-9_]+)\s*$")
globs = [(EXPA + "/Scripts/Gameplay/AbilitiesSystem/Data/**/*.asset", "abilities UX data"), (EXPA + "/MonoBehaviour/*.asset", "MonoBehaviour assets (weapons)"), (EXPA + "/Resources/EmotesData.asset", "EmotesData")]
for pat, label in globs:
    for fp in glob.glob(pat, recursive=True):
        for ln in open(fp, encoding="utf8", errors="ignore"):
            m = kv.match(ln)
            if m:
                data_users[m.group(3)]["%s.%s" % (label, m.group(1) or m.group(2))] += 1

rows = []
for cname in names:
    path = EXP + "/Assets/AnimatorController/%s.controller" % cname
    docs = load_docs(path)
    by_id = {d["file_id"]: d for d in docs}
    ctrl = [d for d in docs if d["type"] == "AnimatorController"][0]["data"]
    params = ctrl.get("m_AnimatorParameters", [])
    for p in params:
        t = p.get("m_Type")
        dv = {1: p.get("m_DefaultFloat"), 3: p.get("m_DefaultInt"), 4: p.get("m_DefaultBool"), 9: p.get("m_DefaultBool")}.get(t)
        users = sorted(usage.get(p["m_Name"], []))
        du = data_users.get(p["m_Name"])
        dd = "; ".join("%s x%d" % kv2 for kv2 in du.most_common(4)) if du else ""
        rows.append([cname, p["m_Name"], TYPES.get(t, t), dv, " | ".join(users), dd, "Assets/AnimatorController/%s.controller" % cname])
    # layers & states
    out = ["# %s  documents=%d" % (cname, len(docs))]
    for L in ctrl.get("m_AnimatorLayers", []):
        sm = by_id.get(L["m_StateMachine"]["fileID"], {}).get("data", {})
        out.append("\nLAYER %s  blending=%s defaultWeight=%s  mask=%s" % (L.get("m_Name"), L.get("m_BlendingMode"), L.get("m_DefaultWeight"), L.get("m_AvatarMask", {}).get("fileID")))
        seen = set()

        def walk(smd, depth):
            for ch in smd.get("m_ChildStates", []):
                st = by_id.get(ch["m_State"]["fileID"], {}).get("data", {})
                trs = []
                for tr in st.get("m_Transitions", []):
                    td = by_id.get(tr["fileID"], {}).get("data", {})
                    dst = by_id.get(td.get("m_DstState", {}).get("fileID"), {}).get("data", {}).get("m_Name", "(exit/sm)")
                    conds = ",".join("%s %s %s" % (c["m_ConditionEvent"], {1: "if", 2: "ifnot", 3: ">", 4: "<", 6: "==", 7: "!="}.get(c["m_ConditionMode"], c["m_ConditionMode"]), c["m_EventTreshold"]) for c in td.get("m_Conditions", []))
                    trs.append("%s[%s%s dur=%s]" % (dst, conds, " exit=%s" % td.get("m_ExitTime") if td.get("m_HasExitTime") else "", td.get("m_TransitionDuration")))
                out.append("%sSTATE %s tag='%s' speed=%s speedParam=%s -> %s" % ("  " * depth, st.get("m_Name"), st.get("m_Tag"), st.get("m_Speed"), st.get("m_SpeedParameter") if st.get("m_SpeedParameterActive") else "-", "; ".join(trs)[:600]))
            for sub in smd.get("m_ChildStateMachines", []):
                sd = by_id.get(sub["m_StateMachine"]["fileID"], {}).get("data", {})
                out.append("%sSUBMACHINE %s" % ("  " * depth, sd.get("m_Name")))
                walk(sd, depth + 1)
        walk(sm, 1)
    open(os.path.join(OUT, "animator_states_%s.txt" % cname), "w", encoding="utf8").write("\n".join(out))
    print(cname, len(params), "params,", len(ctrl.get("m_AnimatorLayers", [])), "layers")

with open(os.path.join(OUT, "animator_params.csv"), "w", newline="", encoding="utf8") as f:
    w = csv.writer(f)
    w.writerow(["controller", "param", "type", "default", "set_or_read_by (decompiled script:call)", "name_supplied_by_data (asset field)", "source"])
    w.writerows(rows)
print("rows", len(rows))
