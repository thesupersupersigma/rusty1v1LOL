#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
usage: tools/build-linux.sh [--help]

Release build of the client and the server for this Linux x86_64 machine into dist/linux/
(rusty1v1, rusty1v1-server, assets/, data/). Run it with: dist/linux/rusty1v1
USAGE
}
case "${1:-}" in
  "") ;;
  -h | --help) usage; exit 0 ;;
  *) usage >&2; exit 2 ;;
esac

. "$(dirname "$0")/dist-common.sh"
cargo build --release -p rusty1v1-client -p rusty1v1-server
mkdir -p dist/linux
cp "$TARGET_DIR/release/rusty1v1" "$TARGET_DIR/release/rusty1v1-server" dist/linux/
copy_payload "$ROOT/dist/linux"
du -sh dist/linux
