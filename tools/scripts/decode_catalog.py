"""Decodes an Addressables catalog.json (ContentCatalogData) into a flat CSV of locations.
Usage: python decode_catalog.py <catalog.json> <out.csv>"""
import base64, csv, json, struct, sys

cat = json.load(open(sys.argv[1], encoding="utf8"))
b = lambda s: base64.b64decode(s)
keyd, bucketd, entryd = b(cat["m_KeyDataString"]), b(cat["m_BucketDataString"]), b(cat["m_EntryDataString"])
extrad = b(cat["m_ExtraDataString"])
ids, provs, types = cat["m_InternalIds"], cat["m_ProviderIds"], cat["m_resourceTypes"]

def read_obj(buf, off):
    t = buf[off]; off += 1
    if t == 0:  n = buf[off]; return buf[off+1:off+1+n].decode("ascii", "replace"), off + 1 + n  # (rare variant)
    return None, off

# keys: count, then per key: kind byte + payload
def parse_keys():
    n = struct.unpack_from("<i", keyd, 0)[0]; off = 4; out = []
    # keys are addressed by byte offset in the bucket table, so keep offset->value
    off = 0
    keys = {}
    pos = 0
    count = struct.unpack_from("<i", keyd, 0)[0]
    pos = 4
    # Unity stores keys back-to-back; bucket.keyOffset points to the start of a key record
    # Walk the whole blob to build offset->value map.
    while pos < len(keyd):
        start = pos - 0
        kind = keyd[pos]; pos += 1
        if kind in (0, 1):  # ascii / unicode string, length-prefixed (len byte count)
            ln = struct.unpack_from("<i", keyd, pos)[0] if False else keyd[pos]
            ln = struct.unpack_from("<i", keyd, pos)[0]; pos += 4
            raw = keyd[pos:pos+ln]; pos += ln
            val = raw.decode("ascii" if kind == 0 else "utf-16-le", "replace")
        elif kind == 2: val = struct.unpack_from("<H", keyd, pos)[0]; pos += 2
        elif kind == 3: val = struct.unpack_from("<I", keyd, pos)[0]; pos += 4
        elif kind == 4: val = struct.unpack_from("<i", keyd, pos)[0]; pos += 4
        elif kind == 5:
            ln = keyd[pos]; pos += 1; val = keyd[pos:pos+ln].decode("ascii", "replace"); pos += ln
        elif kind == 6:
            ln = keyd[pos]; pos += 1; val = keyd[pos:pos+ln].hex(); pos += ln
        elif kind == 7:
            ln = keyd[pos]; pos += 1; val = "<json %d>" % ln; pos += ln
        else:
            raise ValueError(f"unknown key kind {kind} at {start}")
        keys[start] = val
    return keys

keys = parse_keys()
key_list = list(keys.values())
nb = struct.unpack_from("<i", bucketd, 0)[0]; pos = 4
buckets = []
for _ in range(nb):
    ko, ec = struct.unpack_from("<ii", bucketd, pos); pos += 8
    es = list(struct.unpack_from("<%di" % ec, bucketd, pos)); pos += 4 * ec
    buckets.append((ko, es))
ne = struct.unpack_from("<i", entryd, 0)[0]; pos = 4
entries = []
for i in range(ne):
    ii, pi, dk, dh, di, pk, ti = struct.unpack_from("<7i", entryd, pos); pos += 28
    entries.append((ii, pi, dk, dh, di, pk, ti))
# key(s) per entry via buckets
ekeys = {}
for ko, es in buckets:
    kv = keys.get(ko, f"?{ko}")
    for e in es: ekeys.setdefault(e, []).append(kv)
rt = [f'{t.get("m_ClassName")}' if isinstance(t, dict) else str(t) for t in types]
with open(sys.argv[2], "w", newline="", encoding="utf8") as fh:
    w = csv.writer(fh); w.writerow(["entry", "internal_id", "provider", "resource_type", "keys", "dependency_bucket_key", "primary_key"])
    for i, (ii, pi, dk, dh, di, pk, ti) in enumerate(entries):
        dep = keys.get(buckets[dk][0], "") if 0 <= dk < len(buckets) else ""
        w.writerow([i, ids[ii], provs[pi].split(".")[-1], rt[ti] if 0 <= ti < len(rt) else "", "|".join(map(str, ekeys.get(i, []))), dep, ""])
print(len(entries), "entries,", len(buckets), "buckets,", len(keys), "keys")
