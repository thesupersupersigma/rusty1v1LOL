#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
usage: tools/build-web.sh [--out DIR] [--only webgl2|webgpu] [--help]

Release build of the client for the browser into dist/web/ (or DIR): index.html, two wasm builds (WebGL2:
rusty1v1.js and rusty1v1_bg.wasm; WebGPU: rusty1v1_webgpu.*; the page picks one when it opens, docs/port/client.md
"WebGPU and WebGL2"), assets/ and data/, which both share. --only builds one of them (quick tests; the other's
files go, so open the page with ?gpu=<that one>). Installs the matching wasm-bindgen-cli into target/tools if
needed and runs wasm-opt if it is installed, recompresses the PNGs losslessly with oxipng if it is installed
(the same pixels; `cargo install oxipng --locked --root target/tools`), and puts a .gz and, with Node, a .br next
to every file worth compressing.
Serve it with rusty1v1-server --web-root dist/web, or tools/serve-web.sh; put it on the live site with
tools/publish-web.sh (docs/port/deploy.md §1a). It contains the original game's assets, from ignored/assets
or RUSTY1V1_ASSETS (a test tree, e.g. with its own ui/ written by UI_ASSETS_OUT=... ui_assets.py).
USAGE
}
OUT= ONLY=
while [ $# -gt 0 ]; do
  case "$1" in
    --out) OUT=${2:?--out needs a folder}; shift 2 ;;
    --only) ONLY=${2:?--only needs webgl2 or webgpu}; shift 2 ;;
    -h | --help) usage; exit 0 ;;
    *) usage >&2; exit 2 ;;
  esac
done

[ -z "$OUT" ] || OUT=$(realpath -m "$OUT")
. "$(dirname "$0")/dist-common.sh"
OUT=${OUT:-$ROOT/dist/web}
mkdir -p "$OUT"
build_web "$OUT" "$ONLY"
copy_payload "$OUT"
# Lossless PNG recompression: --nx keeps every PNG's colour type and bit depth (Bevy picks the texture format from
# them), so only the compressed bytes change. About 17 % off the UI sprites.
OXIPNG=$TARGET_DIR/tools/bin/oxipng
[ -x "$OXIPNG" ] || OXIPNG=$(command -v oxipng || true)
if [ -n "$OXIPNG" ]; then
  find "$OUT/assets" -type f -name '*.png' -print0 | xargs -0 -r "$OXIPNG" -o 2 --nx -q ${CARGO_BUILD_JOBS:+-t "$CARGO_BUILD_JOBS"}
else
  echo "oxipng is not installed; PNGs as they are"
fi
# Precompressed copies for `rusty1v1-server --web-root` (served when the browser accepts gzip): the
# wasm, scripts, data and meshes; images and sounds are compressed already.
find "$OUT" -type f \( -name '*.wasm' -o -name '*.js' -o -name '*.html' -o -name '*.ron' -o -name '*.glb' \) \
  -exec gzip -k -f -9 {} +
# Brotli (served first when the browser takes it; the wasm is ~40 % smaller than gzipped) with Node's zlib.
if command -v node >/dev/null; then
  find "$OUT" -type f \( -name '*.wasm' -o -name '*.js' -o -name '*.html' -o -name '*.ron' -o -name '*.glb' \) -print0 |
    node -e '
      const fs = require("fs"), z = require("zlib");
      for (const f of fs.readFileSync(0, "utf8").split("\0").filter(Boolean)) {
        const b = fs.readFileSync(f);
        const params = { [z.constants.BROTLI_PARAM_QUALITY]: 11, [z.constants.BROTLI_PARAM_SIZE_HINT]: b.length };
        fs.writeFileSync(f + ".br", z.brotliCompressSync(b, { params }));
      }'
else
  echo "node is not installed; no .br copies (gzip only)"
fi
# Each variant's wasm: raw, gzip and brotli.
ls -l "$OUT"/rusty1v1*_bg.wasm*
du -sh "$OUT"
