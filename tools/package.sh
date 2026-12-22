#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
usage: tools/package.sh <target> [--out <dir>] [--help]

Release build of the client (and, except for the web, the server rusty1v1-server and the setup's
tools: datagen, charbake, setup/scripts/, setup/dotnet/) for one target, packed with a README.txt
into <dir>/rusty1v1-<version>-<target>.tar.gz or .zip (default dir: dist/release/). Never anything
from the original game: no assets, no data/. Needs a .NET SDK 8 or later except for the web.

Targets: x86_64-unknown-linux-gnu, aarch64-unknown-linux-gnu, x86_64-pc-windows-msvc,
aarch64-pc-windows-msvc, x86_64-pc-windows-gnu, universal-apple-darwin (macOS only),
wasm32-unknown-unknown (web).
USAGE
}
target="" out=""
while [ $# -gt 0 ]; do
  case "$1" in
    -h | --help) usage; exit 0 ;;
    --out) [ $# -ge 2 ] || { usage >&2; exit 2; }; out=$2; shift 2 ;;
    -*) usage >&2; exit 2 ;;
    *) [ -z "$target" ] || { usage >&2; exit 2; }; target=$1; shift ;;
  esac
done
case $target in
  x86_64-unknown-linux-gnu | aarch64-unknown-linux-gnu) kind=linux ;;
  x86_64-pc-windows-msvc | aarch64-pc-windows-msvc | x86_64-pc-windows-gnu) kind=windows ;;
  universal-apple-darwin) kind=macos ;;
  wasm32-unknown-unknown) kind=web ;;
  *) usage >&2; exit 2 ;;
esac
case $out in "" | /*) ;; *) out=$PWD/$out ;; esac # dist-common.sh changes directory

. "$(dirname "$0")/dist-common.sh"
version=$(awk '/^\[/ { section = $0 } section == "[workspace.package]" && /^version *=/ { gsub(/^[^"]*"|"[^"]*$/, ""); print; exit }' Cargo.toml)
[ -n "$version" ] || die "no [workspace.package] version in Cargo.toml"
case $kind in
  windows | web) command -v zip >/dev/null || command -v 7z >/dev/null || die "zip (or 7z) is missing" ;;
  macos) command -v lipo >/dev/null || die "$target can only be built on macOS (no lipo)" ;;
esac
[ $kind = web ] || command -v dotnet >/dev/null || die "dotnet is missing: a .NET SDK 8 or later (https://dotnet.microsoft.com/download)"

name=rusty1v1-$version-$target
stage=$TARGET_DIR/package/$name
rm -rf "$stage"
mkdir -p "$stage"

build() {
  need_target "$1"
  cargo build --release -p rusty1v1-client -p rusty1v1-server -p datagen -p charbake --target "$1"
}
# The programs of a package: the game, the server and the setup's two Rust tools (crates/setup runs them).
bins="rusty1v1 rusty1v1-server datagen charbake"
case $kind in
  linux)
    build "$target"
    for bin in $bins; do cp "$TARGET_DIR/$target/release/$bin" "$stage/"; done
    run="./rusty1v1  (needs the ALSA, X11 and xkbcommon-x11 libraries and a graphics driver)"
    ;;
  windows)
    case $target in
      *-msvc) export RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+crt-static" ;; # no VC++ redistributable
      *) command -v x86_64-w64-mingw32-gcc >/dev/null || die "mingw is missing: sudo apt install mingw-w64" ;;
    esac
    build "$target"
    for bin in $bins; do
      cp "$TARGET_DIR/$target/release/$bin.exe" "$stage/"
      [[ $target == *-msvc ]] || check_mingw_exe "$stage/$bin.exe"
    done
    run="rusty1v1.exe  (unsigned, so SmartScreen may ask first)"
    ;;
  macos)
    build x86_64-apple-darwin
    build aarch64-apple-darwin
    for bin in $bins; do
      lipo -create -output "$stage/$bin" \
        "$TARGET_DIR/x86_64-apple-darwin/release/$bin" "$TARGET_DIR/aarch64-apple-darwin/release/$bin"
    done
    run="./rusty1v1  (unsigned: first run 'xattr -dr com.apple.quarantine .' in this folder)"
    ;;
  web)
    build_web "$stage"
    run="serve this folder with a web server that sends .wasm as application/wasm; open index.html through it"
    ;;
esac
if [ $kind = web ]; then
  cat > "$stage/README.txt" <<README
rusty1v1LOL $version ($target)

In here: the game. NOT included: anything from the original 1v1.LOL. The game cannot start
without its data tables, and without the original art and sounds you get placeholder shapes
and no sound.

The data tables: make them from your own copy of 1v1.LOL (the Steam build is free) with the
source code's tools/gen-data.sh, which writes data/original/ (docs/port/datapack.md); then
copy it next to index.html and name it data/.

To supply the original assets:
copy your asset folder (the one with manifest.ron) next to index.html and name it assets/.
This folder then holds the original game's art: keep it private.

Run: $run
README
else
  # The setup (crates/setup) runs from datagen, charbake and setup/ next to the program.
  mkdir -p "$stage/setup/scripts"
  cp tools/scripts/*.py "$stage/setup/scripts/"
  # The setup screens' font is embedded in the program; its licence (SIL OFL 1.1) travels with it.
  cp crates/client/fonts/OFL.txt "$stage/FONT-LICENSE.txt"
  for program in decompile list_types; do
    DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1 \
      dotnet publish "tools/dotnet/$program/$program.csproj" -c Release --nologo -v q -o "$stage/setup/dotnet/$program"
  done
  cp tools/dotnet/THIRD-PARTY-NOTICES.txt "$stage/setup/dotnet/"
  cat > "$stage/README.txt" <<README
rusty1v1LOL $version ($target)

On its first start the game finds 1v1.LOL on your computer (install it from Steam, it is free)
and sets itself up from it, which takes about 10 to 30 minutes and 8 GB of temporary disk space.
Nothing from the original game is in this package, and the game's own folder is only read.
The datagen and charbake programs and the setup folder in here do that work: keep them.

Run: $run
README
  exe=rusty1v1-server
  [ $kind != windows ] || exe=rusty1v1-server.exe
  cat >> "$stage/README.txt" <<README

Also in here: the game server, $exe, for hosting your own (it needs no assets, only data/).
Make its data once from your copy of 1v1.LOL (into data/ next to it, or --data <dir>):
  $exe --setup "<the folder with 1v1_LOL.exe>"
Then:
  $exe --bind 0.0.0.0:9800 --udp-bind 0.0.0.0:9800 --db rusty1v1.sqlite
Open TCP and UDP port 9800; players join with udp://<your address>:9800 (or ws://<your address>:9800).
$exe --help lists every option; docs/port/selfhost.md in the source has the whole guide.
README
fi

# Releases carry nothing from the original game: refuse to pack anything that is not on this list.
extra=$(cd "$stage" && find . ! -type d ! -path ./README.txt ! -path ./FONT-LICENSE.txt \
  ! -path ./rusty1v1 ! -path ./rusty1v1.exe ! -path ./rusty1v1-server ! -path ./rusty1v1-server.exe ! -path ./index.html ! -path ./rusty1v1.js ! -path ./rusty1v1_bg.wasm \
  ! -path ./rusty1v1_webgpu.js ! -path ./rusty1v1_webgpu_bg.wasm \
  ! -path ./datagen ! -path ./datagen.exe ! -path ./charbake ! -path ./charbake.exe ! -path './setup/scripts/*.py' \
  ! -path ./setup/dotnet/THIRD-PARTY-NOTICES.txt ! -path './setup/dotnet/decompile/*.dll' ! -path './setup/dotnet/decompile/*.json' \
  ! -path './setup/dotnet/list_types/*.dll' ! -path './setup/dotnet/list_types/*.json')
[ -z "$extra" ] || die "unexpected files in the package: $extra"

out=${out:-$ROOT/dist/release}
mkdir -p "$out"
cd "$TARGET_DIR/package"
case $kind in
  windows | web)
    archive=$out/$name.zip
    rm -f "$archive"
    # Git Bash on the Windows runners has no zip, but 7-Zip is installed there.
    if command -v zip >/dev/null; then zip -qr "$archive" "$name"; else 7z a -tzip -bso0 -bsp0 "$archive" "$name"; fi
    ;;
  *)
    archive=$out/$name.tar.gz
    COPYFILE_DISABLE=1 tar -czf "$archive" "$name"
    ;;
esac
ls -l "$archive"
