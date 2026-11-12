"""Minimal Unity-YAML reader (no PyYAML needed) used by the player-area map scripts.

load_docs(path) -> list of dicts {"class_id": int, "file_id": int, "type": "MonoBehaviour", "data": {...}}
Handles block maps/lists, flow maps {a: 1, b: 2}, flow lists [1, 2], and plain/quoted scalars.
Scalars are returned as int/float when they look numeric, else str. Read-only on the export.
"""
import re, csv, os

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
EXP = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject")
HDR = re.compile(r"^--- !u!(\d+) &(-?\d+)")
NUM = re.compile(r"^-?\d+(\.\d+)?([eE][-+]?\d+)?$")


def scalar(s):
    s = s.strip()
    if s == "":
        return ""
    if s[0] == "'" and s[-1] == "'":
        return s[1:-1].replace("''", "'")
    if s[0] == '"' and s[-1] == '"':
        return s[1:-1]
    if NUM.match(s):
        return float(s) if ("." in s or "e" in s or "E" in s) else int(s)
    return s


def split_top(s, sep=","):
    out, depth, cur = [], 0, ""
    for ch in s:
        if ch in "{[":
            depth += 1
        elif ch in "}]":
            depth -= 1
        if ch == sep and depth == 0:
            out.append(cur)
            cur = ""
        else:
            cur += ch
    if cur.strip():
        out.append(cur)
    return out


def flow(s):
    s = s.strip()
    if s.startswith("{"):
        d = {}
        for part in split_top(s[1:-1]):
            if ":" not in part:
                continue
            k, v = part.split(":", 1)
            d[k.strip()] = flow(v)
        return d
    if s.startswith("["):
        return [flow(p) for p in split_top(s[1:-1])]
    return scalar(s)


def parse_block(lines, i, indent):
    """lines: list of (indent, text). Returns (value, next_i)."""
    if i >= len(lines):
        return None, i
    ind, txt = lines[i]
    if txt.startswith("- ") or txt == "-":
        out = []
        while i < len(lines) and lines[i][0] == indent and (lines[i][1].startswith("- ") or lines[i][1] == "-"):
            t = lines[i][1][2:] if lines[i][1] != "-" else ""
            if t.strip() == "":
                i += 1
                if i < len(lines) and lines[i][0] > indent:
                    v, i = parse_block(lines, i, lines[i][0])
                    out.append(v)
                else:
                    out.append(None)
                continue
            # item may start a map: "- key: value" ; rewrite as nested block at indent+2
            if re.match(r"^[^\s\"'\[{][^:]*:( |$)", t) or re.match(r"^[\w\.\-\[\]]+:( |$)", t):
                lines[i] = (indent + 2, t)
                v, i = parse_block(lines, i, indent + 2)
                out.append(v)
            else:
                out.append(flow(t))
                i += 1
        return out, i
    d = {}
    while i < len(lines) and lines[i][0] == indent and not lines[i][1].startswith("- "):
        t = lines[i][1]
        m = re.match(r"^([^:]+?):(?: (.*))?$", t)
        if not m:
            i += 1
            continue
        k, v = m.group(1), m.group(2)
        i += 1
        if v is None or v == "":
            if i < len(lines) and (lines[i][0] > indent or (lines[i][0] == indent and lines[i][1].startswith("- "))):
                v2, i = parse_block(lines, i, lines[i][0])
                d[k] = v2
            else:
                d[k] = ""
        else:
            d[k] = flow(v) if v[0] in "{[" else scalar(v)
    return d, i


def load_docs(path):
    docs = []
    cur = None
    buf = []

    def flush():
        if cur is None:
            return
        lines = []
        for ln in buf:
            if not ln.strip():
                continue
            ind = len(ln) - len(ln.lstrip(" "))
            lines.append((ind, ln.strip()))
        # first line is "TypeName:" at indent 0
        if lines:
            tname = lines[0][1].rstrip(":")
            v, _ = parse_block(lines, 1, lines[1][0]) if len(lines) > 1 else ({}, 1)
            docs.append({"class_id": cur[0], "file_id": cur[1], "type": tname, "data": v or {}})

    with open(path, encoding="utf8", errors="ignore") as f:
        for line in f:
            line = line.rstrip("\n").rstrip("\r")
            m = HDR.match(line)
            if m:
                flush()
                cur = (int(m.group(1)), int(m.group(2)))
                buf = []
            elif line.startswith("%") or line.startswith("---"):
                continue
            else:
                buf.append(line)
    flush()
    return docs


_lut = None


def script_lut():
    global _lut
    if _lut is None:
        _lut = {}
        for r in csv.DictReader(open(os.path.join(ROOT, "ignored/re/script_guids.csv"), encoding="utf8")):
            _lut[(r["guid"], int(r["file_id"]))] = r
    return _lut


def script_class(mb):
    s = mb.get("m_Script") or {}
    r = script_lut().get((s.get("guid"), s.get("fileID")))
    return r["class"] if r else "?%s:%s" % (str(s.get("guid"))[:8], s.get("fileID"))


def iter_raw(path):
    """Yield (class_id, file_id, [lines]) for each YAML document without parsing it (cheap on 700 MB scenes)."""
    cur, buf = None, []
    with open(path, encoding="utf8", errors="ignore") as f:
        for line in f:
            m = HDR.match(line)
            if m:
                if cur is not None:
                    yield cur[0], cur[1], buf
                cur, buf = (int(m.group(1)), int(m.group(2))), []
            elif cur is not None:
                buf.append(line.rstrip("\n").rstrip("\r"))
    if cur is not None:
        yield cur[0], cur[1], buf


def parse_lines(class_id, file_id, lines):
    """Parse one raw doc (as yielded by iter_raw) into the load_docs structure."""
    ls = []
    for ln in lines:
        if not ln.strip():
            continue
        ls.append((len(ln) - len(ln.lstrip(" ")), ln.strip()))
    if len(ls) < 2:
        return {"class_id": class_id, "file_id": file_id, "type": ls[0][1].rstrip(":") if ls else "", "data": {}}
    v, _ = parse_block(ls, 1, ls[1][0])
    return {"class_id": class_id, "file_id": file_id, "type": ls[0][1].rstrip(":"), "data": v or {}}


def obscured(d):
    """Decode an ACTk ObscuredFloat/ObscuredInt serialized dict. Returns (value, kind) or None.
    ObscuredFloat: swap bytes 2 and 3 of hiddenValue then XOR currentCryptoKey, reinterpret as float32.
    ObscuredInt: hiddenValue XOR currentCryptoKey. (Algorithms read from ACTk.Runtime.dll via ilspycmd.)"""
    import struct
    if not (isinstance(d, dict) and "hiddenValue" in d and "currentCryptoKey" in d):
        return None
    h, k = d["hiddenValue"], d["currentCryptoKey"]
    if not (isinstance(h, int) and isinstance(k, int)):
        return None
    if "hiddenValueOldByte4" in d:
        b = bytearray(struct.pack("<i", h))
        b[1], b[2] = b[2], b[1]
        v = struct.unpack("<i", bytes(b))[0] ^ k
        return round(struct.unpack("<f", struct.pack("<i", v))[0], 6), "ObscuredFloat"
    v = (h ^ k) & 0xFFFFFFFF
    if v >= 2 ** 31:
        v -= 2 ** 32
    return v, "ObscuredInt"
