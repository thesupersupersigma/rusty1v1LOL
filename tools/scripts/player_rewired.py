"""player area: flatten the Rewired user data (actions + default keyboard/mouse/gamepad/touch maps).

Source: Assets/GameObject/Input Manager.prefab (Rewired.InputManager._userData), action ids cross-checked with
decompiled RewiredConsts/Action.cs. Writes ignored/re/player/rewired_actions.csv.
Map categories: 0 Default (building/edit layout), 1 Shooting (combat layout), 2 Navigation (UI).
PlayerController.stateToCategory maps PlayerState.Building/PlacingProps -> 0, Combat -> 1 (joystick/custom controller only;
keyboard and mouse have a single category-0 map that contains both building and shooting actions).
"""
import sys, os, re, csv, collections
sys.path.insert(0, os.path.dirname(__file__))
from player_yaml import *

SRC = "Assets/GameObject/Input Manager.prefab"
docs = load_docs(EXP + "/" + SRC)
ud = [d for d in docs if d["type"] == "MonoBehaviour"][0]["data"]["_userData"]

KEY = {8: "Backspace", 9: "Tab", 13: "Return", 27: "Escape", 32: "Space", 127: "Delete", 273: "UpArrow", 274: "DownArrow", 275: "RightArrow",
       276: "LeftArrow", 301: "CapsLock", 303: "RightShift", 304: "LeftShift", 305: "RightControl", 306: "LeftControl", 307: "RightAlt", 308: "LeftAlt",
       323: "Mouse0", 324: "Mouse1", 325: "Mouse2"}
for i in range(26):
    KEY[97 + i] = chr(65 + i)
for i in range(10):
    KEY[48 + i] = str(i)
for i in range(12):
    KEY[282 + i] = "F%d" % (i + 1)
GP = {0: "LeftStickX", 1: "LeftStickY", 2: "RightStickX", 3: "RightStickY", 4: "A/Cross", 5: "B/Circle", 6: "C", 7: "X/Square", 8: "Y/Triangle", 9: "Z",
      10: "LeftBumper", 11: "LeftTrigger", 12: "RightBumper", 13: "RightTrigger", 14: "Back/Select", 15: "Start", 16: "Guide", 17: "LeftStickButton",
      18: "RightStickButton", 19: "DPadUp", 20: "DPadRight", 21: "DPadDown", 22: "DPadLeft", 23: "LeftStick", 24: "RightStick", 25: "DPad"}
MOUSE = {0: "Horizontal", 1: "Vertical", 2: "Wheel", 3: "LeftButton", 4: "RightButton", 5: "MiddleButton", 6: "Button4", 7: "Button5"}
touch = {e["_id"]: e["_name"] for e in ud["customControllers"][0]["_elementIdentifiers"]}
RANGE = {0: "full", 1: "+", 2: "-"}
CONTRIB = {0: "pos", 1: "neg"}


def fmt(m, names, kb=False):
    s = names.get(m["_keyboardKeyCode"] if kb else m["_elementIdentifierId"], str(m["_keyboardKeyCode"] if kb else m["_elementIdentifierId"]))
    mods = [KEY.get(m["_modifierKey%d" % i], "") for i in (1, 2, 3) if m.get("_modifierKey%d" % i)]
    if mods:
        s = "+".join(mods) + "+" + s
    if m["_elementType"] == 0 and not kb:
        s += "[range=%s]" % RANGE.get(m["_axisRange"], m["_axisRange"])
    if m["_invert"]:
        s += "[invert]"
    return s + ("{%s}" % CONTRIB[m["_axisContribution"]] if (kb or m["_elementType"] == 0) else "")


bind = collections.defaultdict(lambda: collections.defaultdict(list))   # action -> device/map -> [strings]
for m in ud["keyboardMaps"]:
    for a in m["actionElementMaps"]:
        bind[a["_actionId"]]["keyboard(map cat %d)" % m["categoryId"]].append(fmt(a, KEY, kb=True))
for m in ud["mouseMaps"]:
    for a in m["actionElementMaps"]:
        bind[a["_actionId"]]["mouse(map cat %d)" % m["categoryId"]].append(fmt(a, MOUSE))
for m in ud["joystickMaps"]:
    assert m["hardwareGuidString"] == "83b427e4-086f-47f3-bb06-be266abd1ca5"   # Rewired Gamepad Template
    for a in m["actionElementMaps"]:
        bind[a["_actionId"]]["gamepad(map cat %d)" % m["categoryId"]].append(fmt(a, GP))
for m in ud["customControllerMaps"]:
    for a in m["actionElementMaps"]:
        bind[a["_actionId"]]["touch(map cat %d)" % m["categoryId"]].append(fmt(a, touch))

cats = {c["_id"]: c["_name"] for c in ud["actionCategories"]}
# RewiredConsts friendly names (decompiled Action.cs) for cross-check
consts = {}
for ln in open(os.path.join(ROOT, "ignored/decompiled/1v1/RewiredConsts/Action.cs"), encoding="utf8"):
    m = re.search(r"public const int (\w+) = (\d+);", ln)
    if m:
        consts[int(m.group(2))] = m.group(1)

cols = ["keyboard(map cat 0)", "mouse(map cat 0)", "gamepad(map cat 0)", "gamepad(map cat 1)", "gamepad(map cat 2)", "touch(map cat 0)", "touch(map cat 1)"]
rows = []
for a in sorted(ud["actions"], key=lambda x: x["_id"]):
    i = a["_id"]
    row = [i, a["_name"], a["_descriptiveName"], consts.get(i, ""), "Axis" if a["_type"] == 0 else "Button", cats.get(a["_categoryId"]), a["_behaviorId"]]
    for c in cols:
        row.append(" | ".join(bind[i].get(c, [])))
    row.append(SRC)
    rows.append(row)
extra = [k for k in bind if k not in {a["_id"] for a in ud["actions"]} and k != -1]
out = os.path.join(ROOT, "ignored/re/player/rewired_actions.csv")
os.makedirs(os.path.dirname(out), exist_ok=True)
with open(out, "w", newline="", encoding="utf8") as f:
    w = csv.writer(f)
    w.writerow(["action_id", "name", "descriptive_name", "RewiredConsts_field", "type", "action_category", "input_behavior_id"] + cols + ["source"])
    w.writerows(rows)
print("actions", len(rows), "unbound-ids-in-maps", extra, "->", out)
b = ud["inputBehaviors"][0]
print({k: v for k, v in b.items() if k in ("_digitalAxisGravity", "_digitalAxisSensitivity", "_mouseXYAxisMode", "_mouseXYAxisSensitivity", "_buttonDeadZone", "_joystickAxisSensitivity", "_buttonShortPressTime", "_buttonLongPressTime", "_digitalAxisSimulation", "_digitalAxisSnap")})
