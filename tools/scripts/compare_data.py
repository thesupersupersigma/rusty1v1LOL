"""Compares two outputs of tools/gen-data.sh: two data/original/ trees, or two ignored/assets/ trees.

Usage:  python3 tools/scripts/compare_data.py <old dir> <new dir>      (--test: the self-check)
Text (.ron): numbers and names (strings, identifiers) are compared apart, value by value, with the field each belongs
to. Names that changed are listed as old -> new, and a name that became two different ones is an error: an id that
changed has to change everywhere alike. Pictures: by their pixels; GLB files without the name of the program that wrote
them; OGG files without their stream numbers; Unity YAML without GUIDs; everything else by its bytes.
Exit code 0: the same numbers, files, pixels and bytes (names may differ, consistently); 1: anything else.
"""
import collections, hashlib, json, os, re, struct, sys

TOKEN = re.compile(r'"(?:[^"\\]|\\.)*"|[-+]?(?:\d+(?:\.\d+)?(?:[eE][-+]?\d+)?|inf|NaN)\b|(?:r#)?[A-Za-z_]\w*|[^\s\w]')
SHOWN = 12  # differences printed per file


def tokens(text):
    """[(kind, text, the field it is the value of)]: kind is "number", "name" or "" (fields and punctuation)."""
    out, field = [], ""
    found = TOKEN.findall(text)
    for t, after in zip(found, found[1:] + [""]):
        if after == ":" and not t.startswith('"') and t[0] not in "-+0123456789":
            field = t
            out.append(("", t, field))
        elif t in ("inf", "NaN") or re.match(r"[-+]?\d|[-+]inf", t):
            out.append(("number", t, field))
        else:
            out.append(("name" if t[0] == '"' or t[0].isalpha() or t[0] == "_" else "", t, field))
    return out


def same_number(a, b):
    try:
        return a == b or float(a) == float(b)
    except ValueError:
        return False


def compare_text(a, b, renames):
    """[differences that count], how many names differ."""
    ta, tb = tokens(a), tokens(b)
    bad, names = [], 0
    for (ka, va, fa), (kb, vb, fb) in zip(ta, tb):
        if (ka, fa) != (kb, fb) or (ka == "" and va != vb):
            return bad + [f"another structure from {fa}: {va} / {fb}: {vb} on"], names
        if ka == "number" and not same_number(va, vb):
            bad.append(f"number {fa}: {va} -> {vb}")
        elif ka == "name" and va != vb:
            names += 1
            renames[fa, va][vb] += 1
    if len(ta) != len(tb):
        bad.append(f"another length: {len(ta)} / {len(tb)} tokens")
    return bad, names


def digest(path):
    if path.lower().endswith((".png", ".jpg", ".tga")):
        from PIL import Image
        with Image.open(path) as im:
            return hashlib.sha256(repr(im.size).encode() + im.convert("RGBA").tobytes()).digest()
    with open(path, "rb") as fh:
        data = bytearray(fh.read())
    if path.endswith(".glb") and data[:4] == b"glTF":  # without the name and version of the program that wrote it
        size = struct.unpack_from("<I", data, 12)[0]
        head = json.loads(bytes(data[20:20 + size]))
        head.get("asset", {}).pop("generator", None)
        data = json.dumps(head, sort_keys=True).encode() + data[20 + size:]
    elif path.endswith((".prefab", ".controller", ".asset", ".anim", ".mat", ".unity")):  # Unity YAML: GUIDs are per export
        data = re.sub(rb"guid: [0-9a-f]{32}", b"guid", bytes(data))
    elif path.endswith(".ogg"):  # without each page's stream number (ffmpeg picks one at random) and checksum
        at = 0
        while data[at:at + 4] == b"OggS" and at + 27 <= len(data):
            data[at + 14:at + 18] = data[at + 22:at + 26] = b"\0\0\0\0"
            at += 27 + data[at + 26] + sum(data[at + 27:at + 27 + data[at + 26]])
    return hashlib.sha256(data).digest()


def files(root):
    return {os.path.relpath(os.path.join(d, f), root).replace("\\", "/") for d, _, fs in os.walk(root) for f in fs}


def main(old, new):
    fa, fb = files(old), files(new)
    renames, wrong, named = collections.defaultdict(collections.Counter), 0, 0
    for what, only in (("only in " + old, fa - fb), ("only in " + new, fb - fa)):
        wrong += len(only)
        for f in sorted(only):
            print(f"{what}: {f}")
    for f in sorted(fa & fb):
        a, b = os.path.join(old, f), os.path.join(new, f)
        if digest(a) == digest(b):
            continue
        if f.endswith(".ron"):
            with open(a, encoding="utf-8") as x, open(b, encoding="utf-8") as y:
                bad, names = compare_text(x.read(), y.read(), renames)
            named += names
            if names:
                print(f"{f}: {names} names differ")
        else:
            bad = ["other content"]
        wrong += len(bad)
        for line in bad[:SHOWN]:
            print(f"{f}: {line}")
        if len(bad) > SHOWN:
            print(f"{f}: ... {len(bad) - SHOWN} more")
    for (field, name), to in sorted(renames.items()):
        print(f"renamed, {field}: {name} -> {', '.join(to)}" + ("  INCONSISTENT" if len(to) > 1 else ""))
        wrong += len(to) > 1
    print(f"{len(fa & fb)} files in both, {wrong} differences that count, {named} names that differ")
    return 1 if wrong else 0


def test():
    def run(a, b):
        r = collections.defaultdict(collections.Counter)
        return compare_text(a, b, r), r
    assert run('(a: 1.0, b: ["x", Some("y")])', '(a: 1, b: ["x", Some("y")])')[0] == ([], 0)
    assert run("(a: 1.5e-7)", "(a: -1.5e-7)")[0] == (["number a: 1.5e-7 -> -1.5e-7"], 0)
    (bad, names), r = run('(s: "p_3", t: "p_3")', '(s: "p_2", t: "p_2")')
    assert (bad, names) == ([], 2) and r["s", '"p_3"'] == {'"p_2"': 1}
    assert "structure" in run("(a: 1)", "(b: 1)")[0][0][0] and "length" in run("[1", "[1]")[0][0][0]
    assert "structure" in run("(a: 1)", '(a: "1")')[0][0][0]
    print("ok")


if __name__ == "__main__":
    if sys.argv[1:] == ["--test"]:
        test()
    elif len(sys.argv) == 3:
        sys.exit(main(*sys.argv[1:]))
    else:
        sys.exit(__doc__)
