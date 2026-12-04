# Shared by the tools/build-*.sh scripts. Source it; do not run it.
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
TARGET_DIR=${CARGO_TARGET_DIR:-$ROOT/target}
cd "$ROOT"

die() {
  echo "error: $*" >&2
  exit 1
}

need_target() {
  rustup target list --installed | grep -qx "$1" || die "rustup target $1 is missing: rustup target add $1"
}

# Puts assets/ and data/ into the dist folder $1. From the asset folder only what the client can use
# is copied (meshes, textures, sounds named in manifest.ron): the skinned body, the animation clips
# and the Unity YAML (130 MB) wait for Task 07.
copy_payload() {
  local dest=$1 assets=$ROOT/ignored/assets path count=0
  [ -f "$assets/manifest.ron" ] || die "no $assets/manifest.ron (see docs/port/assets.md)"
  rm -rf "$dest/assets" "$dest/data"
  mkdir -p "$dest/assets" "$dest/data"
  cp "$assets/manifest.ron" "$dest/assets/"
  while IFS= read -r path; do
    [ -f "$assets/$path" ] || die "manifest.ron names a missing file: $path"
    mkdir -p "$dest/assets/$(dirname "$path")"
    cp "$assets/$path" "$dest/assets/$path"
    count=$((count + 1))
  done < <(awk '/^ *path: "/ { p = $0; sub(/^ *path: "/, "", p); sub(/",?$/, "", p) }
                /^ *kind: (Mesh|Texture|Audio),?$/ { print p }' "$assets/manifest.ron")
  [ "$count" -gt 0 ] || die "no assets found in manifest.ron"
  cp -r "$ROOT/data/original/." "$dest/data/"
  echo "copied $count asset files and the data pack into ${dest#"$ROOT"/}"
}
