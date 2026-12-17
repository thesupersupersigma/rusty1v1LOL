# Shared by the tools/build-*.sh scripts and tools/package.sh. Source it; do not run it.
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
TARGET_DIR=${CARGO_TARGET_DIR:-$ROOT/target}
# The bundled SQLite of the server's backend uses GetTickCount64, which older mingw headers hide below Windows Vista's
# API level: ask for Windows 7's.
export CFLAGS_x86_64_pc_windows_gnu=${CFLAGS_x86_64_pc_windows_gnu:--D_WIN32_WINNT=0x0601}
cd "$ROOT"

die() {
  echo "error: $*" >&2
  exit 1
}

need_target() {
  rustup target list --installed | grep -qx "$1" || die "rustup target $1 is missing: rustup target add $1"
}

# Release build of the browser client (the `web` profile: LTO, one codegen unit) into the existing
# folder $1: index.html and the wasm-bindgen output of each variant, WebGL2 (rusty1v1.js, rusty1v1_bg.wasm) and
# WebGPU (rusty1v1_webgpu.*: Bevy's `webgpu` feature, which turns WebGL2 off in that build); the page picks one at
# run time. $2 = webgl2 or webgpu builds only that one and removes the other's files (quick tests); default both.
# Installs the matching wasm-bindgen-cli into target/tools and runs wasm-opt -O if installed (target/tools/bin,
# else PATH: `cargo install wasm-opt --locked --root target/tools`).
build_web() {
  local dest=$1 only=${2:-} version bindgen variant name start
  case $only in "" | webgl2 | webgpu) ;; *) die "no web variant $only (webgl2 or webgpu)" ;; esac
  need_target wasm32-unknown-unknown

  # wasm-bindgen's command line tool must be exactly the version of the library in Cargo.lock.
  version=$(awk '$0 == "name = \"wasm-bindgen\"" { getline; gsub(/version = |"/, ""); print; exit }' Cargo.lock)
  [ -n "$version" ] || die "wasm-bindgen is not in Cargo.lock"
  bindgen=$TARGET_DIR/tools/bin/wasm-bindgen
  if [ "$("$bindgen" --version 2>/dev/null || true)" != "wasm-bindgen $version" ]; then
    cargo install wasm-bindgen-cli --version "=$version" --locked --force --root "$TARGET_DIR/tools"
  fi
  local opt=$TARGET_DIR/tools/bin/wasm-opt
  [ -x "$opt" ] || opt=$(command -v wasm-opt || true)
  [ -n "$opt" ] || echo "wasm-opt is not installed; skipping size optimisation"

  for variant in webgl2 webgpu; do
    name=rusty1v1
    [ $variant = webgl2 ] || name=rusty1v1_$variant
    rm -f "$dest/$name.js" "$dest/${name}_bg.wasm" "$dest/$name.js".{gz,br} "$dest/${name}_bg.wasm".{gz,br}
    [ -z "$only" ] || [ "$only" = $variant ] || continue
    start=$SECONDS
    # Both variants live side by side in target/: cargo keeps a crate built with other features apart.
    if [ $variant = webgpu ]; then
      cargo build --profile web -p rusty1v1-client --target wasm32-unknown-unknown --features bevy/webgpu
    else
      cargo build --profile web -p rusty1v1-client --target wasm32-unknown-unknown
    fi
    # wasm-bindgen drops the names itself.
    "$bindgen" --target web --no-typescript --remove-name-section --remove-producers-section --out-dir "$dest" --out-name $name \
      "$TARGET_DIR/wasm32-unknown-unknown/web/rusty1v1.wasm"
    if [ -n "$opt" ]; then
      # The wasm features Rust's wasm32 target enables by default.
      "$opt" -O --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext \
        --enable-mutable-globals --enable-reference-types --enable-multivalue \
        -o "$dest/${name}_bg.opt.wasm" "$dest/${name}_bg.wasm"
      mv "$dest/${name}_bg.opt.wasm" "$dest/${name}_bg.wasm"
    fi
    echo "built the $variant variant in $((SECONDS - start)) s"
  done
  cp crates/client/web/index.html "$dest/"
}

# Dies if the mingw-built exe $1 needs a mingw runtime DLL: it has to run on a clean Windows.
check_mingw_exe() {
  if x86_64-w64-mingw32-objdump -p "$1" | grep -iE 'DLL Name: lib(gcc|stdc\+\+|winpthread)'; then
    die "$(basename "$1") depends on a mingw runtime DLL"
  fi
}

# Puts the data pack (data/original, made by tools/gen-data.sh) into $1/data, where the client looks for it.
copy_data() {
  [ -f "$ROOT/data/original/modes.ron" ] || die "no data/original: make it from your copy of the game with tools/gen-data.sh"
  rm -rf "$1/data"
  mkdir -p "$1/data"
  cp -r "$ROOT/data/original/." "$1/data/"
}

# Puts assets/ and data/ into the dist folder $1. For local builds only: releases never carry assets.
# From the asset folder only what the client can use is copied (meshes, textures, sounds named in
# manifest.ron, the character GLB when the Unity bake has made one, the skin GLBs, the UI and map folders);
# other skinned meshes and the Unity YAML stay out.
copy_payload() {
  # RUSTY1V1_ASSETS: another assets tree (a test build with its own ui/ from UI_ASSETS_OUT), else ignored/assets.
  local dest=$1 assets=${RUSTY1V1_ASSETS:-$ROOT/ignored/assets} path name kind count=0
  [ -f "$assets/manifest.ron" ] || die "no $assets/manifest.ron (see docs/port/assets.md)"
  rm -rf "$dest/assets"
  mkdir -p "$dest/assets"
  cp "$assets/manifest.ron" "$dest/assets/"
  while IFS=' ' read -r kind name path; do
    if [ ! -f "$assets/$path" ]; then
      # The character and the skins are optional: without them the game draws capsules, or falls back to
      # the default skin (docs/port/skins.md).
      case "$name" in
        player/character) echo "no $path: players will be capsules"; continue ;;
        player/skin/*) echo "no $path: that skin falls back to the default one"; continue ;;
      esac
      die "manifest.ron names a missing file: $path"
    fi
    mkdir -p "$dest/assets/$(dirname "$path")"
    cp "$assets/$path" "$dest/assets/$path"
    count=$((count + 1))
  done < <(awk '/^ *name: "/ { n = $0; sub(/^ *name: "/, "", n); sub(/",?$/, "", n) }
                /^ *path: "/ { p = $0; sub(/^ *path: "/, "", p); sub(/",?$/, "", p) }
                /^ *kind: (Mesh|Texture|Audio),?$/ { print "asset", n, p }
                /^ *kind: SkinnedMesh,?$/ && (n == "player/character" || n ~ /^player\/skin\//) { print "skinned", n, p }' "$assets/manifest.ron")
  [ "$count" -gt 0 ] || die "no assets found in manifest.ron"
  # The original's UI art and English texts (tools/scripts/ui_assets.py, docs/port/ui.md); without them
  # the menus draw plain shapes and no texts.
  if [ -d "$assets/ui" ]; then
    cp -rL "$assets/ui" "$dest/assets/ui"
    echo "copied the UI art and texts ($(find "$dest/assets/ui" -type f | wc -l) files)"
  else
    echo "no $assets/ui: the menus will have no art or texts (run tools/scripts/ui_assets.py)"
  fi
  # The maps' meshes and textures (tools/scripts/map_assets.py, zone_assets.py; docs/port/client.md).
  if [ -d "$assets/maps" ]; then
    cp -rL "$assets/maps" "$dest/assets/maps"
    echo "copied the map art ($(find "$dest/assets/maps" -type f | wc -l) files)"
  else
    echo "no $assets/maps: the maps other than NormalMap will be grey (run tools/scripts/map_assets.py)"
  fi
  # The abilities' sounds, effects and models (tools/scripts/ability_assets.py, docs/port/abilities.md).
  if [ -d "$assets/abilities" ]; then
    cp -rL "$assets/abilities" "$dest/assets/abilities"
    echo "copied the ability art ($(find "$dest/assets/abilities" -type f | wc -l) files)"
  else
    echo "no $assets/abilities: abilities will be silent with stand-in effects (run tools/scripts/ability_assets.py)"
  fi
  # The building pieces' and the skins' effects (tools/scripts/building_fx_assets.py, skin_fx_assets.py; Task 20).
  for fx in fx_building fx_skins; do
    if [ -d "$assets/$fx" ]; then
      cp -rL "$assets/$fx" "$dest/assets/$fx"
      echo "copied $fx ($(find "$dest/assets/$fx" -type f | wc -l) files)"
    else
      echo "no $assets/$fx: its effects will not be drawn (run tools/scripts/building_fx_assets.py and skin_fx_assets.py)"
    fi
  done
  # The game's sounds and music (tools/scripts/audio_assets.py, docs/port/client.md "Audio (Task 18)"); loaded after
  # the boot, never part of it.
  if [ -d "$assets/audio18" ]; then
    cp -rL "$assets/audio18" "$dest/assets/audio18"
    echo "copied the game's sounds and music ($(find "$dest/assets/audio18" -type f | wc -l) files)"
  else
    echo "no $assets/audio18: only the classic kit's sounds, no music (run tools/scripts/audio_assets.py)"
  fi
  # The scenes' skies (tools/scripts/render_assets.py, docs/port/client.md "Rendering (Task 20)"); loaded when a
  # match's scene appears, never part of the boot.
  if [ -d "$assets/render20" ]; then
    cp -rL "$assets/render20" "$dest/assets/render20"
    echo "copied the skies ($(find "$dest/assets/render20" -type f | wc -l) files)"
  else
    echo "no $assets/render20: no sky behind the maps (run tools/scripts/render_assets.py)"
  fi
  # The weapons' effects, Task 20's sound rules, the UI's particles, the railgun's charge and the Tesla Cannon's bolts
  # (tools/scripts/weapon_fx_assets.py, audio20_assets.py, ui_particle_assets.py, special_weapon_assets.py).
  for extra in fx_weapons audio20 fx_hud fx_special; do
    if [ -d "$assets/$extra" ]; then
      cp -rL "$assets/$extra" "$dest/assets/$extra"
      echo "copied $extra ($(find "$dest/assets/$extra" -type f | wc -l) files)"
    else
      echo "no $assets/$extra: placeholder weapon effects / no voice limits / no UI particles / no railgun charge or Tesla bolts (run tools/scripts/weapon_fx_assets.py, audio20_assets.py, ui_particle_assets.py, special_weapon_assets.py)"
    fi
  done
  copy_data "$dest"
  echo "copied $count asset files and the data pack into ${dest#"$ROOT"/}"
}
