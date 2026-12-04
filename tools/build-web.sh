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
need_target wasm32-unknown-unknown

# wasm-bindgen's command line tool must be exactly the version of the library in Cargo.lock.
version=$(awk '$0 == "name = \"wasm-bindgen\"" { getline; gsub(/version = |"/, ""); print; exit }' Cargo.lock)
[ -n "$version" ] || die "wasm-bindgen is not in Cargo.lock"
bindgen=$TARGET_DIR/tools/bin/wasm-bindgen
if [ "$("$bindgen" --version 2>/dev/null || true)" != "wasm-bindgen $version" ]; then
  cargo install wasm-bindgen-cli --version "=$version" --locked --force --root "$TARGET_DIR/tools"
fi

# Full stripping would also remove the wasm `target_features` section wasm-bindgen reads; it drops
# the names itself below.
CARGO_PROFILE_RELEASE_STRIP=debuginfo cargo build --release -p rusty1v1-client --target wasm32-unknown-unknown
mkdir -p dist/web
rm -f dist/web/rusty1v1.js dist/web/rusty1v1_bg.wasm
"$bindgen" --target web --no-typescript --remove-name-section --remove-producers-section --out-dir dist/web --out-name rusty1v1 \
  "$TARGET_DIR/wasm32-unknown-unknown/release/rusty1v1.wasm"
if command -v wasm-opt >/dev/null; then
  wasm-opt -O2 -o dist/web/rusty1v1_bg.opt.wasm dist/web/rusty1v1_bg.wasm
  mv dist/web/rusty1v1_bg.opt.wasm dist/web/rusty1v1_bg.wasm
else
  echo "wasm-opt is not installed; skipping size optimisation"
fi
cp crates/client/web/index.html dist/web/
copy_payload "$ROOT/dist/web"
ls -l dist/web/rusty1v1_bg.wasm
du -sh dist/web
