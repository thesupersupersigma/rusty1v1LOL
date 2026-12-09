#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
usage: tools/build-web.sh [--help]

Release build of the client for the browser (wasm + WebGL2) into dist/web/: index.html, the
wasm-bindgen output, assets/ and data/. Installs the matching wasm-bindgen-cli into target/tools if
needed and runs wasm-opt if it is installed, and puts a .gz next to every file worth compressing.
Serve it with rusty1v1-server --web-root dist/web (docs/port/deploy.md), or tools/serve-web.sh.
dist/web/ contains the original game's assets: never put it on a public server.
USAGE
}
case "${1:-}" in
  "") ;;
  -h | --help) usage; exit 0 ;;
  *) usage >&2; exit 2 ;;
esac

. "$(dirname "$0")/dist-common.sh"
mkdir -p dist/web
build_web "$ROOT/dist/web"
copy_payload "$ROOT/dist/web"
# Precompressed copies for `rusty1v1-server --web-root` (served when the browser accepts gzip): the
# wasm, scripts, data and meshes; images and sounds are compressed already.
find dist/web -type f \( -name '*.wasm' -o -name '*.js' -o -name '*.html' -o -name '*.ron' -o -name '*.glb' \) \
  -exec gzip -k -f -9 {} +
ls -l dist/web/rusty1v1_bg.wasm
du -sh dist/web
