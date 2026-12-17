#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
usage: tools/build-site.sh --game DIR --out DIR

Assembles the full site into DIR: the landing page (site/) at its root and a finished web build (tools/build-web.sh
--out ...) under play/app/. Publish the result with tools/publish-web.sh --from DIR (docs/port/deploy.md §1a).
A self-hoster who wants only the game at / skips this and serves the web build itself (docs/port/selfhost.md).
  --game DIR   the web build
  --out DIR    the site to write; replaced if it is an earlier site, refused if it is anything else
USAGE
}
GAME= OUT=
while [ $# -gt 0 ]; do
  case "$1" in
    --game) GAME=${2:?--game needs a folder}; shift 2 ;;
    --out) OUT=${2:?--out needs a folder}; shift 2 ;;
    -h | --help) usage; exit 0 ;;
    *) usage >&2; exit 2 ;;
  esac
done
[ -n "$GAME" ] && [ -n "$OUT" ] || { usage >&2; exit 2; }
die() {
  echo "error: $*" >&2
  exit 1
}

ROOT=$(cd "$(dirname "$0")/.." && pwd)
GAME=$(realpath -m "$GAME")
OUT=$(realpath -m "$OUT")
[ -s "$GAME/index.html" ] && [ -s "$GAME/rusty1v1_bg.wasm" ] || die "$GAME is not a web build (tools/build-web.sh --out $GAME)"
# The page picks WebGPU where it can: a site needs both builds (not a --only one).
[ -s "$GAME/rusty1v1_webgpu_bg.wasm" ] || die "$GAME has no WebGPU build (tools/build-web.sh without --only)"
[ ! -e "$GAME/play" ] || die "$GAME is a site already; --game takes the web build"
# rm -rf only what this script made before.
[ ! -e "$OUT" ] || [ -f "$OUT/play/app/index.html" ] || die "$OUT exists and is not a site this script made"

rm -rf "$OUT"
mkdir -p "$OUT/play"
cp -a "$ROOT/site/." "$OUT/"
cp -a "$GAME" "$OUT/play/app"
echo "built $OUT: the landing page at /, the game at /play/app/ ($(du -sh "$OUT" | cut -f1))"
