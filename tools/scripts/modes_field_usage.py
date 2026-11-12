"""modes: for every ModeInfo field/property, list the decompiled files that read it (via '.<Name>' tokens).

Output ignored/re/modes/modeinfo_field_usage.csv: field, tooltip, file_count, files(first 12). Reads only ignored/decompiled/1v1.
"""
import csv, os, re, collections
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
D = os.path.join(ROOT, "ignored/decompiled/1v1")
src = open(os.path.join(D, "ModeInfo.cs"), encoding="utf8").read()
fields, tip = [], {}
last_tip = ""
for ln in src.split("\n"):
    m = re.match(r'\s*\[Tooltip\("(.*)"\)\]', ln)
    if m: last_tip = m.group(1)
    m = re.match(r"\s*public (?!static)[\w<>\[\],\.\? ]+ (\w+)( =.*)?;\s*$", ln) or re.match(r"\s*private [\w<>\[\],\.\? ]+ (_\w+)( =.*)?;\s*$", ln)
    if m:
        fields.append(m.group(1)); tip[m.group(1)] = last_tip; last_tip = ""
    m = re.match(r"\s*public [\w<>\[\],\.\?\(\) ]+ (\w+)( =>|\s*$)", ln)
    if m and m.group(1) not in fields and m.group(1)[0].isupper() and "(" not in ln.split(m.group(1))[1][:2]:
        fields.append(m.group(1)); tip[m.group(1)] = ""
files = {}
for dp, _, fs in os.walk(D):
    for f in fs:
        if f.endswith(".cs"):
            p = os.path.join(dp, f)
            files[os.path.relpath(p, D).replace("\\", "/")] = open(p, encoding="utf8", errors="ignore").read()
rows = []
for fld in fields:
    pat = re.compile(r"\.\s*" + re.escape(fld.lstrip("_")) + r"\b")
    hit = [p for p, t in files.items() if p != "ModeInfo.cs" and pat.search(t)]
    rows.append({"field": fld, "tooltip": tip.get(fld, ""), "file_count": len(hit), "files": ";".join(sorted(hit)[:12]), "source_path": "ignored/decompiled/1v1/ModeInfo.cs"})
os.makedirs(os.path.join(ROOT, "ignored/re/modes"), exist_ok=True)
with open(os.path.join(ROOT, "ignored/re/modes/modeinfo_field_usage.csv"), "w", newline="", encoding="utf8") as fh:
    w = csv.DictWriter(fh, fieldnames=["field", "tooltip", "file_count", "files", "source_path"]); w.writeheader(); w.writerows(rows)
print(len(rows), "fields")
for r in rows:
    print(r["field"].ljust(36), str(r["file_count"]).rjust(3), r["files"][:150])
