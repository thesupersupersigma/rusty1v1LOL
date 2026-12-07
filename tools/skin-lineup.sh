#!/usr/bin/env bash
# A picture of every skin standing idle, seen from the front, then contact sheets of nine.
# Needs xvfb-run and ImageMagick's montage; the client binary is built by `cargo build -p rusty1v1-client`.
# Usage: tools/skin-lineup.sh [--bin <client binary>] [--out <dir>] [<skin> ...]
#   (default: every skin of data/original/skins.ron into ignored/screenshots/task09/lineup/)
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
BIN="$ROOT/target/debug/rusty1v1"
OUT="$ROOT/ignored/screenshots/task09/lineup"
SKINS=()
while [ $# -gt 0 ]; do
  case "$1" in
    --bin) BIN=$2; shift 2 ;;
    --out) OUT=$2; shift 2 ;;
    -h|--help) sed -n '2,6p' "$0"; exit 0 ;;
    *) SKINS+=("$1"); shift ;;
  esac
done
[ ${#SKINS[@]} -gt 0 ] || mapfile -t SKINS < <(grep -oP '^\s+id: "\K[^"]+' "$ROOT/data/original/skins.ron")
mkdir -p "$OUT"
for id in "${SKINS[@]}"; do
  # The player spawns at (40, y, -50) facing +X; the camera stands 2.6 m in front of it, looking back.
  WGPU_BACKEND=vulkan xvfb-run -a -s "-screen 0 1280x720x24" "$BIN" --assets "$ROOT/ignored/assets" \
    --windowed 480x600 --skin "$id" --camera 42.6,1.1,-50,90,-3 \
    --screenshot "$OUT/$id.png" --screenshot-at 60 --exit-at 61 >"$OUT/$id.log" 2>&1 \
    || { echo "$id: failed, see $OUT/$id.log" >&2; continue; }
  echo "$id"
done
cd "$OUT"
ls ./*.png | grep -v '^./sheet' | split -l 9 - .sheet_
n=1
for list in .sheet_*; do
  # shellcheck disable=SC2046
  montage $(cat "$list") -tile 3x3 -geometry 360x450+2+2 -background '#222' "sheet_$n.png"
  n=$((n + 1))
done
rm -f .sheet_*
echo "contact sheets in $OUT"
