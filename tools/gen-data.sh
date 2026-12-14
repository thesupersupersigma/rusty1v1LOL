#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
usage: tools/gen-data.sh [--game <dir>] [--bake <dir>] [--fresh]

Makes data/original/ (the game's numbers: modes, weapons, maps, menus ...) from your own copy of
1v1.LOL. The repository ships none of it. Steps (docs/port/datapack.md):

  1. AssetRipper exports the game as a Unity project -> ignored/ripped/unity/
  2. the game's code is decompiled (to read a few constants) -> ignored/decompiled/
  3. tools/scripts/*.py turn both into tables -> ignored/re/
  4. datagen writes data/original/ from the tables

  --game <dir>  the game's install folder, the one holding 1v1_LOL.exe and 1v1_LOL_Data/
                (the Steam build; default ignored/1v1.LOL). Linked as ignored/1v1.LOL.
  --bake <dir>  the Unity bake output with character.json (docs/port/character.md; default
                ignored/unity-bake-output): how fast each animation walks.
  --fresh       export and decompile again even if ignored/ripped/ and ignored/decompiled/ exist.

Needs bash, curl, tar with xz, Python 3.8+ with venv, a .NET SDK 8 or later, and Rust (cargo).
Downloads, once: AssetRipper 2.0.0 (github.com/AssetRipper/AssetRipper/releases, checksum checked)
into tools/AssetRipper_<os>_<arch>/; ICSharpCode.Decompiler 11.2.0.10050 (nuget.org, by dotnet);
UnityPy 1.25.4 and its dependencies (pypi.org) into target/venv/. About 15 minutes and 6 GB.
USAGE
}

ROOT=$(cd "$(dirname "$0")/.." && pwd)
game="" bake="" fresh=""
while [ $# -gt 0 ]; do
  case "$1" in
    -h | --help) usage; exit 0 ;;
    --game) [ $# -ge 2 ] || { usage >&2; exit 2; }; game=$2; shift 2 ;;
    --bake) [ $# -ge 2 ] || { usage >&2; exit 2; }; bake=$2; shift 2 ;;
    --fresh) fresh=1; shift ;;
    *) usage >&2; exit 2 ;;
  esac
done
die() { echo "error: $*" >&2; exit 1; }
step() { echo "== $*"; }
cd "$ROOT"

# ---- what must be there before anything is downloaded
for c in curl tar xz python3 dotnet cargo; do
  command -v $c >/dev/null || die "$c is missing (see tools/gen-data.sh --help)"
done
dotnet --list-sdks | grep -qE '^([89]|[1-9][0-9])\.' || die "no .NET SDK 8 or later (dotnet --list-sdks): https://dotnet.microsoft.com/download"
# The scripts read both from fixed places under ignored/: link the folders given there.
link() { # <folder given> <ignored/ path>
  [ -n "$1" ] || return 0
  local dir
  dir=$(cd "$1" && pwd -P) || die "no folder $1"
  if [ -e "$2" ] || [ -L "$2" ]; then
    [ "$(cd "$2" && pwd -P)" = "$dir" ] || die "$2 already exists and is another folder"
  else
    mkdir -p ignored
    ln -s "$dir" "$2"
  fi
}
link "$game" ignored/1v1.LOL
link "$bake" ignored/unity-bake-output
DATA=ignored/1v1.LOL/1v1_LOL_Data
[ -f $DATA/Managed/1v1.dll ] || die "no $DATA/Managed/1v1.dll: give the game's install folder with --game <dir>"
[ -f ignored/unity-bake-output/character.json ] ||
  die "no ignored/unity-bake-output/character.json: the Unity bake's output (docs/port/character.md), --bake <dir>"

# ---- 1. AssetRipper: the game as a Unity project (the same version and default settings as the first export)
EXPORT=ignored/ripped/unity/AssetRipper_export_20261111_234728 # the folder name every script expects
case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) ar=linux_x64 sum=6f5d4352d36795b944243eb3ec790ec37dbca6d6756e52605bc8616e042d384e ;;
  Linux-aarch64) ar=linux_arm64 sum=8031752621d7fb27addab6108bad8bfbd43546bbb07b36912a987dfb4029c914 ;;
  Darwin-x86_64) ar=mac_x64 sum=1b3836f135d16845cb57595fadff5739cbb86d28caaf621005b4301dba9b5a56 ;;
  Darwin-arm64) ar=mac_arm64 sum=237a6da404bf089c5e5c71a5a9a698c2ea580872292dfa5ce21e25fd1dbe9045 ;;
  *) die "no AssetRipper build for $(uname -s) $(uname -m)" ;;
esac
if [ -n "$fresh" ] || [ ! -d $EXPORT/ExportedProject ]; then
  bin=tools/AssetRipper_$ar/AssetRipper.GUI.Free
  if [ ! -x $bin ]; then
    step "downloading AssetRipper 2.0.0 ($ar)"
    mkdir -p target
    curl -fL --retry 3 -o target/AssetRipper_$ar.tar.xz \
      https://github.com/AssetRipper/AssetRipper/releases/download/2.0.0/AssetRipper_$ar.tar.xz
    got=$( (sha256sum 2>/dev/null || shasum -a 256) < target/AssetRipper_$ar.tar.xz | cut -d' ' -f1)
    [ "$got" = $sum ] || die "AssetRipper download checksum mismatch ($got)"
    mkdir -p tools/AssetRipper_$ar
    tar -xJf target/AssetRipper_$ar.tar.xz -C tools/AssetRipper_$ar
    chmod +x $bin
  fi
  step "exporting the game with AssetRipper (about 10 minutes)"
  rm -rf $EXPORT
  mkdir -p "$(dirname $EXPORT)"
  port=18765
  $bin --headless --port $port --log --log-path "$ROOT/target/assetripper.log" > target/assetripper.out 2>&1 &
  arpid=$!
  trap 'kill $arpid 2>/dev/null || true' EXIT
  curl -fsS -o /dev/null --retry 120 --retry-connrefused --retry-delay 1 http://127.0.0.1:$port/ \
    || die "AssetRipper did not start (target/assetripper.out)"
  # Both calls return when the work is done.
  curl -fsS -o /dev/null -X POST --data-urlencode "Path=$ROOT/ignored/1v1.LOL" http://127.0.0.1:$port/LoadFolder
  curl -fsS -o /dev/null -X POST --data-urlencode "Path=$ROOT/$EXPORT" http://127.0.0.1:$port/Export/UnityProject
  kill $arpid
  trap - EXIT
  [ -f $EXPORT/ExportedProject/Assets/Resources/ModesProperties.asset ] || die "the export is incomplete (target/assetripper.log)"
fi

# ---- 2. the game's code, decompiled (and its type list), with a small .NET project per tool
dotnet_tool() { # <name> <cs file> <package reference or ""> -- args
  local name=$1 cs=$2 pkg=$3
  local dir=target/dotnet/$name
  shift 4
  mkdir -p $dir
  cat > $dir/$name.csproj <<CSPROJ
<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup><OutputType>Exe</OutputType><TargetFramework>net8.0</TargetFramework><RollForward>Major</RollForward>
    <ImplicitUsings>enable</ImplicitUsings></PropertyGroup>
  <ItemGroup><Compile Include="$ROOT/$cs" />$pkg</ItemGroup>
</Project>
CSPROJ
  dotnet run --project $dir -- "$@"
}
if [ -n "$fresh" ] || [ ! -f ignored/decompiled/1v1/CameraManager.cs ]; then
  step "decompiling the game's code"
  rm -rf ignored/decompiled
  dotnet_tool decompile tools/scripts/decompile.cs \
    '<PackageReference Include="ICSharpCode.Decompiler" Version="11.2.0.10050" />' -- \
    "$ROOT/$DATA/Managed" "$ROOT/ignored/decompiled" 1v1 1v1.DevSettings Assembly-CSharp Assembly-CSharp-firstpass Lol.OneVsOne.Helpers
fi
mkdir -p ignored/re/{modes/scene_components,player,combat,building,character,skins,ui,render}
dotnet_tool list_types tools/scripts/list_types.cs "" -- "$ROOT/$DATA/Managed" "$ROOT/ignored/re/types_all.csv"

# ---- 3. the tables (ignored/re/), in dependency order
if ! target/venv/bin/python -c 'import UnityPy' 2>/dev/null; then
  step "making target/venv with UnityPy"
  python3 -m venv target/venv || die "python3 -m venv failed (on Debian/Ubuntu: sudo apt install python3-venv)"
  target/venv/bin/pip install -q UnityPy==1.25.4
fi
py() {
  echo "   $1"
  target/venv/bin/python -B "tools/scripts/$@" > target/gen-data-step.log 2>&1 || { cat target/gen-data-step.log >&2; die "tools/scripts/$1 failed"; }
}
step "making the tables in ignored/re/"
EXP=$EXPORT/ExportedProject/Assets
py build_script_guids.py
py parse_modes.py
py modes_decode.py
py decode_catalog.py $DATA/StreamingAssets/aa/catalog.json ignored/re/addressables_catalog.csv
py player_params.py
py player_layers.py
py player_rewired.py
py player_prefab_dump.py
py player_hit_colliders.py
py combat_weapons.py
py combat_armor.py
py combat_abilities.py
py building_prefab_dump.py
py building_tables.py
py building_edit_tables.py
py building_intersection_points.py
py building_nonbuildable_boxes.py
py building_weapon_damage.py
py extract_animator_graph.py
py extract_weapon_grips.py
py extract_avatar_masks.py
py extract_clip_speeds.py
py extract_skins.py
# The scene dumps: every map's managers, spawners and pickups.
classes=GameManager,Map,LOLBallManager,GameScoreManager,PickupableManager,ClashModeManager,ZoneCircle,BotsManager,Node,DiveStateTrigger,WeaponPickupRandomizer,Graph,SupplyCrate,NodePath,WeaponPickup,MovingPlatform,LOLBallGoal,LOLBallFieldBall,BallManager,PumpkinBallGameManager,ZombiesModeManager,BotController,TutorialManager
while IFS= read -r scene; do
  py modes_scene_extract.py "$scene" "ignored/re/modes/scene_components/$(basename "$(dirname "$scene")")__$(basename "$scene" .unity).jsonl" $classes
done < <(find $EXP/Scenes -name '*.unity' ! -name MainMenu.unity ! -name InitialScene.unity | LC_ALL=C sort)
py modes_practice_targets.py
# Every scene's light, ambient probe and sky, from the build's own level files (Task 20).
py render_tables.py $DATA
py ui_tree.py $EXP/Scenes/InitialScene.unity $EXP/Scenes/MainMenu.unity $EXP/Scenes/Maps/NormalMap.unity \
  $EXP/Scenes/Maps/Zombies.unity $EXP/Prefabs/GachaSkins/Canvas_Roullete.prefab $EXP/GameObject/LockerRowPlaceHolder.prefab \
  $EXP/GameObject/Row.prefab $EXP/GameObject/ScrollerItem.prefab

# The curve test's reference samples (the original's curves, so not in git either).
py curve_samples.py ignored/re/player/curves.json crates/data/tests/fixtures/curve_samples.ron

# ---- 4. the data pack
step "writing data/original/"
cargo run -q -p datagen
cargo run -q -p datagen -- --check
echo "done: data/original/ is made from your copy of the game. Check it with: cargo test --workspace"
