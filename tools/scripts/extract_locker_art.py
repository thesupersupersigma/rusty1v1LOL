#!/usr/bin/env python3
"""Copies the locker's item pictures (pickaxes, emotes, stickers) out of the AssetRipper export.

`data/original/locker.ron` names each item's `thumbnail` (its Addressables key) and `thumbnail_path` (the
asset the key names, from `ignored/re/addressables_catalog.csv`). This copies every one to
`<assets>/ui/locker/<thumbnail>.png`, where the client loads it (`emote_view::thumbnail`). The pictures are
art: they go to `ignored/assets`, never into git.

    cd /home/thesupersupersigma/rusty1v1LOL && python3 -I tools/scripts/extract_locker_art.py [--assets DIR]
"""
import argparse
import pathlib
import re
import shutil
import sys

# Not resolve(): on Windows that turns the setup's short drive letter back into a path over 260 characters.
ROOT = pathlib.Path(__file__).absolute().parents[2]
EXPORT = ROOT / "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--assets", type=pathlib.Path, default=ROOT / "ignored/assets")
    ap.add_argument("--export", type=pathlib.Path, default=EXPORT)
    args = ap.parse_args()
    text = (ROOT / "data/original/locker.ron").read_text()
    pairs = re.findall(r'thumbnail: "([^"]*)",\s*thumbnail_path: "([^"]*)"', text)
    if not pairs:
        print("locker.ron: no thumbnails", file=sys.stderr)
        return 1
    out = args.assets / "ui/locker"
    out.mkdir(parents=True, exist_ok=True)
    missing = 0
    done = set()
    for key, path in pairs:
        if key in done:
            continue
        done.add(key)
        src = args.export / path
        if not src.is_file():
            print(f"missing: {src}", file=sys.stderr)
            missing += 1
            continue
        shutil.copyfile(src, out / f"{key}.png")
    print(f"{len(done) - missing} pictures in {out}, {missing} missing")
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main())
