"""character area: PlayerAnimator's state graph (states, motions, blend trees, transitions) for datagen.

Output: ignored/re/character/animator_graph.json
Usage:  python3 -I -B tools/scripts/extract_animator_graph.py
Read-only on the export. Sub-state machines are flattened here, the way Unity walks them:
a transition into a machine goes through its entry transitions, else its default state; a
transition to Exit goes through the parent's "on exit of" transitions, else the parent's entry.
So every transition target becomes a list of (conditions, state path) candidates, first match wins.
"""
import glob, json, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from player_yaml import EXP, ROOT, load_docs

CONTROLLER = EXP + "/Assets/AnimatorController/PlayerAnimator.controller"
OUT = os.path.join(ROOT, "ignored/re/character/animator_graph.json")
MODES = {1: "If", 2: "IfNot", 3: "Greater", 4: "Less", 6: "Equals", 7: "NotEqual"}
BLEND = {0: "Simple1D", 1: "SimpleDirectional2D", 2: "FreeformDirectional2D", 3: "FreeformCartesian2D", 4: "Direct"}

clips = {}
for meta in glob.glob(EXP + "/Assets/AnimationClip/*.anim.meta"):
    for line in open(meta, encoding="utf8"):
        if line.startswith("guid: "):
            clips[line.split()[1]] = os.path.basename(meta)[: -len(".anim.meta")]

docs = load_docs(CONTROLLER)
by_id = {d["file_id"]: d["data"] for d in docs}
ctrl = [d for d in docs if d["type"] == "AnimatorController"][0]["data"]


def ref(r):
    return r.get("fileID", 0) if isinstance(r, dict) else 0


def motion(r):
    if r.get("guid"):
        return {"Clip": clips[r["guid"]]}
    bt = by_id[ref(r)]
    return {"BlendTree": {
        "blend_type": BLEND[bt["m_BlendType"]],
        "parameter": bt["m_BlendParameter"],
        "parameter_y": bt.get("m_BlendParameterY") or "",
        "children": [{
            "motion": motion(c["m_Motion"]),
            "threshold": float(c["m_Threshold"]),
            "position": [float(c["m_Position"]["x"]), float(c["m_Position"]["y"])],
            "time_scale": float(c["m_TimeScale"]),
            "cycle_offset": float(c["m_CycleOffset"]),
            "mirror": bool(c["m_Mirror"]),
        } for c in bt["m_Childs"]],
    }}


def conditions(t):
    return [{"parameter": c["m_ConditionEvent"], "mode": MODES[c["m_ConditionMode"]], "threshold": float(c["m_EventTreshold"])}
            for c in t.get("m_Conditions") or []]


def flatten(layer_name, root_id):
    parent, path_of, states = {}, {}, []

    def walk(mid, prefix):
        m = by_id[mid]
        for ch in m.get("m_ChildStates") or []:
            sid = ref(ch["m_State"])
            path_of[sid] = prefix + by_id[sid]["m_Name"]
            parent[sid] = mid
            states.append(sid)
        for ch in m.get("m_ChildStateMachines") or []:
            sub = ref(ch["m_StateMachine"])
            parent[sub] = mid
            walk(sub, prefix + by_id[sub]["m_Name"] + "/")

    walk(root_id, "")

    def entry(mid, depth):
        m = by_id[mid]
        out = []
        for t in m.get("m_EntryTransitions") or []:
            out += [{"conditions": conditions(by_id[ref(t)]) + c["conditions"], "state": c["state"]}
                    for c in target(by_id[ref(t)], mid, depth)]
        default = ref(m.get("m_DefaultState"))
        if default:
            out.append({"conditions": [], "state": path_of[default]})
        elif m.get("m_ChildStateMachines"):
            raise SystemExit(f"{layer_name}: machine {m['m_Name']} has no default state")
        return out

    def exit_of(mid, depth):
        """Leaving machine `mid` through its Exit node."""
        if mid == root_id:
            return entry(root_id, depth)
        up = parent[mid]
        out = []
        for pair in by_id[up].get("m_StateMachineTransitions") or []:
            if ref(pair["first"]) == mid:
                for t in pair["second"]:
                    out += [{"conditions": conditions(by_id[ref(t)]) + c["conditions"], "state": c["state"]}
                            for c in target(by_id[ref(t)], up, depth)]
        return out + entry(up, depth)

    def target(t, owner, depth):
        """Candidates for transition `t` whose source lives in machine `owner`."""
        if depth > 8:
            raise SystemExit(f"{layer_name}: transitions loop")
        if t.get("m_IsExit"):
            return exit_of(owner, depth + 1)
        if ref(t.get("m_DstState")):
            return [{"conditions": [], "state": path_of[ref(t["m_DstState"])]}]
        if ref(t.get("m_DstStateMachine")):
            return entry(ref(t["m_DstStateMachine"]), depth + 1)
        raise SystemExit(f"{layer_name}: transition without a destination")

    def transition(tid, owner):
        t = by_id[tid]
        if t.get("m_Mute") or t.get("m_Solo"):
            raise SystemExit(f"{layer_name}: muted or solo transitions are not supported")
        return {
            "conditions": conditions(t),
            "to": target(t, owner, 0),
            "duration": float(t["m_TransitionDuration"]),
            "fixed_duration": bool(t["m_HasFixedDuration"]),
            "offset": float(t["m_TransitionOffset"]),
            "exit_time": float(t["m_ExitTime"]) if t["m_HasExitTime"] else None,
            "can_transition_to_self": bool(t.get("m_CanTransitionToSelf", 1)),
            "interruption_source": int(t.get("m_InterruptionSource", 0)),
        }

    any_state = []
    for mid in [root_id] + [m for m in parent if by_id[m].get("m_ChildStates") is not None and m not in states]:
        for tid in by_id[mid].get("m_AnyStateTransitions") or []:
            any_state.append(transition(ref(tid), mid))
    out_states = []
    for sid in states:
        s = by_id[sid]
        m = s.get("m_Motion")
        out_states.append({
            "path": path_of[sid],
            "name": s["m_Name"],
            "tag": s.get("m_Tag") or "",
            "speed": float(s["m_Speed"]),
            "speed_parameter": s["m_SpeedParameter"] if s.get("m_SpeedParameterActive") else None,
            "cycle_offset": float(s.get("m_CycleOffset", 0)),
            "motion": motion(m) if (m.get("guid") or ref(m)) else None,
            "behaviours": len(s.get("m_StateMachineBehaviours") or []),
            "transitions": [transition(ref(t), parent[sid]) for t in s.get("m_Transitions") or []],
        })
    paths = [s["path"] for s in out_states]
    if len(set(paths)) != len(paths):
        raise SystemExit(f"{layer_name}: duplicate state paths")
    return {"name": layer_name, "default_state": entry(root_id, 0)[-1]["state"], "any_state": any_state, "states": out_states}


layers = [flatten(L["m_Name"], ref(L["m_StateMachine"])) for L in ctrl["m_AnimatorLayers"]]
os.makedirs(os.path.dirname(OUT), exist_ok=True)
with open(OUT, "w", encoding="utf8") as f:
    json.dump({"controller": ctrl["m_Name"], "source": os.path.relpath(CONTROLLER, ROOT), "layers": layers}, f, indent=1)
print(OUT, sum(len(l["states"]) for l in layers), "states", sum(len(l["any_state"]) + sum(len(s["transitions"]) for s in l["states"]) for l in layers), "transitions")
