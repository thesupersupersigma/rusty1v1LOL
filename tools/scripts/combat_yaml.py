"""Tiny Unity-YAML loader + GUID join helpers for the combat map. Usage: import combat_yaml as cy."""
import csv, os, re, glob
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
ASSETS = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets")
OUT = os.path.join(ROOT, "ignored/re/combat")
RAW_KEYS = {"m_keys", "_descriptionModifierVariables", "m_Name"}  # hex-packed arrays / names stay strings
FLOW = re.compile(r"^\{(.*)\}$")

def scalar(v):
    v = v.strip()
    if v == "": return ""
    m = FLOW.match(v)
    if m:
        d = {}
        for part in re.split(r",\s*(?=\w+:)", m.group(1)):
            if ":" in part:
                k, x = part.split(":", 1); d[k.strip()] = scalar(x)
        return d
    if v.startswith("[") and v.endswith("]"):
        inner = v[1:-1].strip()
        return [scalar(x) for x in inner.split(",")] if inner else []
    if re.fullmatch(r"-?\d+", v): return int(v)
    if re.fullmatch(r"-?\d*\.?\d+(e[-+]?\d+)?|-?\d+\.\d*(e[-+]?\d+)?", v, re.I):
        try: return float(v)
        except: pass
    if v in ("Infinity", "-Infinity", "NaN"): return float(v.replace("Infinity", "inf"))
    if len(v) >= 2 and v[0] == v[-1] and v[0] in "'\"": return v[1:-1]
    return v

def parse(text):
    """Return list of (file_id, type_name, dict) docs. Only handles Unity block-style YAML."""
    docs = []
    parts = re.split(r"^--- !u!(\d+) &(-?\d+)[^\n]*\n", text, flags=re.M)
    for i in range(1, len(parts), 3):
        cid, fid, body = parts[i], parts[i+1], parts[i+2]
        lines = [l for l in body.split("\n") if l.strip() and not l.lstrip().startswith("#")]
        pos = [0]
        def block(indent):
            # decide list or map from first line
            if pos[0] >= len(lines): return {}
            first = lines[pos[0]]
            ind = len(first) - len(first.lstrip())
            if first.lstrip().startswith("- "):
                out = []
                while pos[0] < len(lines):
                    l = lines[pos[0]]; ci = len(l) - len(l.lstrip())
                    if ci < ind or not l.lstrip().startswith("- ") and ci == ind: break
                    if ci > ind: break
                    body_ = l.lstrip()[2:]
                    pos[0] += 1
                    if re.match(r"^[\w<>$.\[\]]+:( |$)", body_) and not FLOW.match(body_):
                        # map item starting on dash line
                        k, v = body_.split(":", 1)
                        d = {}
                        if v.strip() == "":
                            d[k] = block_child(ind + 2)
                        else: d[k] = scalar(v)
                        # continue with remaining keys at indent ind+2
                        d.update(mapping(ind + 2))
                        out.append(d)
                    else:
                        out.append(scalar(body_))
                return out
            return mapping(ind)
        def block_child(min_indent):
            if pos[0] >= len(lines): return ""
            l = lines[pos[0]]; ci = len(l) - len(l.lstrip())
            if ci >= min_indent or (ci == min_indent - 2 and l.lstrip().startswith("- ")):
                return block(ci)
            return ""
        def mapping(ind):
            d = {}
            while pos[0] < len(lines):
                l = lines[pos[0]]; ci = len(l) - len(l.lstrip())
                if ci != ind or l.lstrip().startswith("- "): break
                m = re.match(r"^([^:]+?):(?: (.*))?$", l.strip())
                if not m: pos[0] += 1; continue
                k, v = m.group(1), m.group(2)
                pos[0] += 1
                if v is None or v.strip() == "":
                    # nested map/list, or empty scalar
                    if pos[0] < len(lines):
                        nl = lines[pos[0]]; ni = len(nl) - len(nl.lstrip())
                        if ni > ind or (ni == ind and nl.lstrip().startswith("- ")):
                            d[k] = block(ni); continue
                    d[k] = ""
                else:
                    d[k] = v.strip() if k in RAW_KEYS else scalar(v)
            return d
        pos[0] = 0
        top = mapping(0) if lines and not lines[0].startswith("-") else {}
        # first line is e.g. 'MonoBehaviour:' -> nested map at indent 2
        if len(top) == 1:
            tn, inner = next(iter(top.items()))
            docs.append((int(fid), tn, inner))
        else:
            docs.append((int(fid), "?", top))
    return docs

_script = None
def script_table():
    global _script
    if _script is None:
        _script = {}
        with open(os.path.join(ROOT, "ignored/re/script_guids.csv"), encoding="utf8") as fh:
            for r in csv.DictReader(fh):
                _script[(r["guid"], int(r["file_id"]))] = r
    return _script

def cls_of(mono):
    s = mono.get("m_Script") or {}
    r = script_table().get((s.get("guid"), s.get("fileID")))
    return r["class"] if r else None

_guid = None
def guid_table():
    """guid -> asset path (relative to Assets) for every .meta in Assets (cached)."""
    global _guid
    if _guid is None:
        _guid = {}
        for p in glob.glob(ASSETS + "/**/*.meta", recursive=True):
            try:
                with open(p, encoding="utf8", errors="ignore") as fh:
                    for ln in fh:
                        if ln.startswith("guid:"):
                            _guid[ln.split(":")[1].strip()] = os.path.relpath(p[:-5], ASSETS).replace("\\", "/"); break
            except OSError: pass
    return _guid

def load(path):
    with open(path, encoding="utf8", errors="ignore") as fh:
        return parse(fh.read())

def mono(path):
    for fid, tn, d in load(path):
        if tn == "MonoBehaviour": return d
    return None

def flat(d, prefix="", out=None):
    out = {} if out is None else out
    if isinstance(d, dict):
        if set(d) >= {"fileID"} and len(d) <= 3: out[prefix] = f"ref:{d.get('guid','')}:{d['fileID']}"; return out
        for k, v in d.items(): flat(v, f"{prefix}/{k}" if prefix else k, out)
    elif isinstance(d, list):
        for i, v in enumerate(d): flat(v, f"{prefix}/{i}", out)
    else: out[prefix] = d
    return out
