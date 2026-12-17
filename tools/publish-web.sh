#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
usage: tools/publish-web.sh [--from DIR] [--to DIR] [--rollback]

Publishes a finished site (tools/build-site.sh: the landing page at /, the game at /play/app/) or a bare web build (the
game at /) unchanged to the folder the live server reads (docs/port/deploy.md §1):
  DIR_TO/web          the live site (the container's /srv/live/web, read-only)
  DIR_TO/web.prev     the version before it, for --rollback
  DIR_TO/profanity.txt  the name filter's word list, copied from the rip if it changed
The build is copied to DIR_TO/web.new first and swapped in with two renames, so players never see a half-copied
folder. Refuses a build that is missing a file or whose wasm and .gz copies don't match (still building?).

  --from DIR   the site or build to publish (default: dist/web of this checkout)
  --to DIR     the live folder (default: /storage/rusty1v1)
  --rollback   swap web and web.prev back (run it again to undo the rollback)
USAGE
}

ROOT=$(cd "$(dirname "$0")/.." && pwd)
FROM=$ROOT/dist/web
TO=/storage/rusty1v1
ROLLBACK=
while [ $# -gt 0 ]; do
  case "$1" in
    --from) FROM=${2:?--from needs a folder}; shift 2 ;;
    --to) TO=${2:?--to needs a folder}; shift 2 ;;
    --rollback) ROLLBACK=1; shift ;;
    -h | --help) usage; exit 0 ;;
    *) usage >&2; exit 2 ;;
  esac
done
PROFANITY=$ROOT/ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets/TextAsset/base-list-of-bad-words_text-file_2018_07_30.txt

die() {
  echo "error: $*" >&2
  exit 1
}

[ -d "$TO" ] || die "$TO does not exist (docs/port/deploy.md §1 makes it once)"
FROM=$(realpath -m "$FROM")
cd "$TO"

if [ -n "$ROLLBACK" ]; then
  [ -d web.prev ] || die "$TO/web.prev does not exist: nothing to roll back to"
  [ -d web ] || die "$TO/web does not exist"
  rm -rf web.swap
  mv -T web web.swap
  mv -T web.prev web
  mv -T web.swap web.prev
  echo "rolled back: $TO/web is the previous version now (the newer one is web.prev)"
  exit 0
fi

# A complete build (tools/build-web.sh): the page, the wasm-bindgen output of both builds (WebGL2, WebGPU), assets, the data pack, and the .gz
# copies it writes last, each at least as new as its file and intact. In a site it is under play/app/.
[ -d "$FROM" ] || die "$FROM does not exist"
[ -s "$FROM/index.html" ] || die "$FROM/index.html is missing or empty"
GAME=$FROM
[ ! -d "$FROM/play/app" ] || GAME=$FROM/play/app
for f in index.html rusty1v1.js rusty1v1_bg.wasm rusty1v1_webgpu.js rusty1v1_webgpu_bg.wasm data/modes.ron; do
  [ -s "$GAME/$f" ] || die "$GAME/$f is missing or empty: not a finished build"
  [ -s "$GAME/$f.gz" ] || die "$GAME/$f.gz is missing: the build did not finish"
  [ ! "$GAME/$f.gz" -ot "$GAME/$f" ] || die "$GAME/$f.gz is older than $f: the build did not finish"
  gzip -t "$GAME/$f.gz" || die "$GAME/$f.gz is damaged"
done
[ -n "$(ls -A "$GAME/assets" 2>/dev/null)" ] || die "$GAME/assets is missing or empty"
[ "$(realpath "$FROM")" != "$(realpath -m web)" ] || die "--from is the live folder itself"

rm -rf web.new
cp -a "$FROM" web.new
if [ -d web ]; then
  rm -rf web.prev
  mv -T web web.prev
fi
# Between these two renames (microseconds) a request finds no web/ and gets a 404.
mv -T web.new web

if [ -f "$PROFANITY" ] && ! cmp -s "$PROFANITY" profanity.txt; then
  cp "$PROFANITY" profanity.txt.new && mv -f profanity.txt.new profanity.txt
  echo "updated $TO/profanity.txt"
fi
echo "published $FROM to $TO/web ($(du -sh web | cut -f1)); the previous version is $TO/web.prev"
