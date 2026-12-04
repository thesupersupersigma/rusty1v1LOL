#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
usage: tools/build-web.sh [--help]

Release build of the client for the browser (wasm + WebGL2) into dist/web/: index.html, the
wasm-bindgen output, assets/ and data/. Installs the matching wasm-bindgen-cli into target/tools if
needed and runs wasm-opt if it is installed. Serve it with tools/serve-web.sh.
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
ls -l dist/web/rusty1v1_bg.wasm
du -sh dist/web
