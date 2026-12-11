#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
usage: tools/build-web.sh [--out DIR] [--help]

Release build of the client for the browser (wasm + WebGL2) into dist/web/ (or DIR): index.html, the
wasm-bindgen output, assets/ and data/. Installs the matching wasm-bindgen-cli into target/tools if
needed and runs wasm-opt if it is installed, and puts a .gz next to every file worth compressing.
Serve it with rusty1v1-server --web-root dist/web, or tools/serve-web.sh; put it on the live site with
tools/publish-web.sh (docs/port/deploy.md §1a). It contains the original game's assets, from ignored/assets
or RUSTY1V1_ASSETS (a test tree, e.g. with its own ui/ written by UI_ASSETS_OUT=... ui_assets.py).
USAGE
}
OUT=
case "${1:-}" in
  "") ;;
  --out) OUT=${2:?--out needs a folder} ;;
  -h | --help) usage; exit 0 ;;
  *) usage >&2; exit 2 ;;
esac

[ -z "$OUT" ] || OUT=$(realpath -m "$OUT")
. "$(dirname "$0")/dist-common.sh"
OUT=${OUT:-$ROOT/dist/web}
mkdir -p "$OUT"
build_web "$OUT"
copy_payload "$OUT"
# Precompressed copies for `rusty1v1-server --web-root` (served when the browser accepts gzip): the
# wasm, scripts, data and meshes; images and sounds are compressed already.
find "$OUT" -type f \( -name '*.wasm' -o -name '*.js' -o -name '*.html' -o -name '*.ron' -o -name '*.glb' \) \
  -exec gzip -k -f -9 {} +
ls -l "$OUT/rusty1v1_bg.wasm"
du -sh "$OUT"
