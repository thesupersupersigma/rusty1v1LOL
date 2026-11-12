"""Tiny Unity-YAML reader (stdlib only) used by the modes_* scripts.

Handles the subset AssetRipper emits: block maps/sequences (Unity puts '- ' at the key's indent),
flow maps/sequences ({fileID: 0}, []), quoted scalars. Values stay strings except where noted;
use num() to convert. Multi-document files are split on '--- !u!<class> &<id>' headers.
"""
import re

_HDR = re.compile(r"^--- !u!(\d+) &(-?\d+)")


def split_docs(text):
    """-> list of (class_id, file_id, body_lines) for a multi-document Unity file."""
    docs, cur = [], None
    for ln in text.split("\n"):
        m = _HDR.match(ln)
        if m:
            cur = (int(m.group(1)), int(m.group(2)), [])
            docs.append(cur)
        elif cur is not None and not ln.startswith("%"):
            cur[2].append(ln)
    return docs


def _split_top(s, sep=","):
    out, depth, q, cur = [], 0, None, ""
    for ch in s:
        if q:
            cur += ch
            if ch == q:
                q = None
            continue
        if ch in "'\"":
            q = ch; cur += ch; continue
        if ch in "{[":
            depth += 1
        elif ch in "}]":
            depth -= 1
        if ch == sep and depth == 0:
            out.append(cur); cur = ""
        else:
            cur += ch
    if cur.strip():
        out.append(cur)
    return out


def _scalar(s):
    s = s.strip()
    if len(s) >= 2 and s[0] == s[-1] and s[0] in "'\"":
        return s[1:-1].replace("''", "'")
    return s


def parse_flow(s):
    s = s.strip()
    if s.startswith("{") and s.endswith("}"):
        d = {}
        for part in _split_top(s[1:-1]):
            k, _, v = part.partition(":")
            d[k.strip()] = parse_flow(v)
        return d
    if s.startswith("[") and s.endswith("]"):
        return [parse_flow(p) for p in _split_top(s[1:-1])]
    return _scalar(s)


def _prep(lines):
    out = []
    for ln in lines:
        if not ln.strip() or ln.lstrip().startswith("#"):
            continue
        ind = len(ln) - len(ln.lstrip(" "))
        out.append([ind, ln.strip()])
    return out


def _kv(text):
    # key: value  (key never contains ': ' in Unity output)
    m = re.match(r"^([^\s:][^:]*?):(?: (.*))?$", text)
    if not m:
        return None, None
    return m.group(1), (m.group(2) or "")


def _block(ls, i, ind):
    if i >= len(ls):
        return None, i
    if ls[i][1] == "-" or ls[i][1].startswith("- "):
        return _seq(ls, i, ls[i][0])
    return _map(ls, i, ls[i][0])


def _seq(ls, i, ind):
    out = []
    while i < len(ls) and ls[i][0] == ind and (ls[i][1] == "-" or ls[i][1].startswith("- ")):
        rest = ls[i][1][1:].lstrip()
        if not rest:
            val, i = _block(ls, i + 1, ind + 1) if i + 1 < len(ls) and ls[i + 1][0] > ind else (None, i + 1)
        else:
            k, v = _kv(rest)
            if k is not None and not rest.startswith(("{", "[", "'", '"')):
                # virtual map line at indent+2
                ls[i] = [ind + 2, rest]
                val, i = _map(ls, i, ind + 2)
            else:
                val, i = parse_flow(rest), i + 1
        out.append(val)
    return out, i


def _map(ls, i, ind):
    d = {}
    while i < len(ls) and ls[i][0] == ind and not (ls[i][1] == "-" or ls[i][1].startswith("- ")):
        k, v = _kv(ls[i][1])
        if k is None:
            i += 1
            continue
        if v.strip():
            d[k] = parse_flow(v)
            i += 1
        else:
            nxt = ls[i + 1] if i + 1 < len(ls) else None
            if nxt and nxt[0] > ind:
                d[k], i = _block(ls, i + 1, nxt[0])
            elif nxt and nxt[0] == ind and (nxt[1] == "-" or nxt[1].startswith("- ")):
                d[k], i = _seq(ls, i + 1, ind)
            else:
                d[k] = ""
                i += 1
    return d, i


def parse_lines(lines):
    ls = _prep(lines)
    if not ls:
        return {}
    val, _ = _block(ls, 0, ls[0][0])
    return val


def parse_asset(path):
    """Single-document asset (.asset/.prefab with one MonoBehaviour) -> dict of its first doc body."""
    text = open(path, encoding="utf8", errors="ignore").read()
    docs = split_docs(text)
    return [(c, f, parse_lines(b)) for c, f, b in docs]


def num(v, default=0):
    try:
        return int(v)
    except (TypeError, ValueError):
        try:
            return float(v)
        except (TypeError, ValueError):
            return default
