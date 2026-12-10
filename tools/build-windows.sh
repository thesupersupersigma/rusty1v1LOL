#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
usage: tools/build-windows.sh [--help]

Cross-compiles the client and the server for Windows x86_64 (mingw) into dist/windows/
(rusty1v1.exe, rusty1v1-server.exe, assets/, data/), zips it to dist/rusty1v1-windows-x86_64.zip and, where the SMB share exists, copies the zip
to /storage/actuallyStorage/rusty1v1LOL-builds/.
USAGE
}
case "${1:-}" in
  "") ;;
  -h | --help) usage; exit 0 ;;
  *) usage >&2; exit 2 ;;
esac

. "$(dirname "$0")/dist-common.sh"
need_target x86_64-pc-windows-gnu
command -v x86_64-w64-mingw32-gcc >/dev/null || die "mingw is missing: sudo apt install mingw-w64"
command -v zip >/dev/null || die "zip is missing: sudo apt install zip"

cargo build --release -p rusty1v1-client -p rusty1v1-server --target x86_64-pc-windows-gnu
rm -rf dist/windows
mkdir -p dist/windows
cp "$TARGET_DIR/x86_64-pc-windows-gnu/release/rusty1v1.exe" "$TARGET_DIR/x86_64-pc-windows-gnu/release/rusty1v1-server.exe" dist/windows/
check_mingw_exe dist/windows/rusty1v1.exe
check_mingw_exe dist/windows/rusty1v1-server.exe
copy_payload "$ROOT/dist/windows"
zip_file=$ROOT/dist/rusty1v1-windows-x86_64.zip
rm -f "$zip_file"
(cd dist/windows && zip -qr "$zip_file" .)
ls -l "$zip_file"

share=/storage/actuallyStorage/rusty1v1LOL-builds
if [ -d "$(dirname "$share")" ]; then
  mkdir -p "$share"
  cp "$zip_file" "$share/"
  ls -l "$share"
else
  echo "no $(dirname "$share") on this machine; the zip stays in dist/"
fi
