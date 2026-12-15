"""Makes the game's data and art from your own copy of 1v1.LOL (the repository ships neither).

usage: tools/gen-data.sh --game <dir> [--bake <dir>] [--fresh]       (Windows: py tools/gen_data.py ...)

  --game <dir>  the game's install folder, the one holding 1v1_LOL.exe and 1v1_LOL_Data/ (the Steam build, free).
                Only read. Linked as ignored/1v1.LOL, so later runs do not need it.
  --bake <dir>  a bake made in the Unity editor (docs/port/character.md section 7) to use instead of
                tools/scripts/bake_character.py's. Optional: the two agree to a micrometre. Linked as
                ignored/unity-bake-output.
  --fresh       export and decompile the game again even if a run before did it.

It writes data/original/ (the numbers: modes, weapons, maps, menus ...) and ignored/assets/ (the art and sounds the
client loads); everything between goes to ignored/ and target/. Steps (docs/port/datapack.md):
  1. AssetRipper exports the game                         -> ignored/ripped/
  2. the game's code is decompiled for a few constants    -> ignored/decompiled/
  3. tools/scripts/*.py turn both into tables             -> ignored/re/, ignored/unity-bake-output/
  4. datagen writes data/original/ (hit_poses.ron from the bone poses of step 3)
  5. tools/scripts/*_assets.py and charbake write the art -> ignored/assets/

Needs Python 3.8+ (with venv), a .NET SDK 8 or later, ffmpeg and Rust (cargo): all are checked first.
Downloads, once: AssetRipper 2.0.0 (its GitHub release, checksum checked, 30-45 MB) into tools/; the packages
ICSharpCode.Decompiler 11.2.0.10050 (nuget.org) and UnityPy 1.25.4 (pypi.org, into target/venv/).
"""
import argparse, os, shutil, subprocess, sys, time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
WINDOWS = os.name == "nt"
VENV = os.path.join("target", "venv", *(("Scripts", "python.exe") if WINDOWS else ("bin", "python")))
DATA = "ignored/1v1.LOL/1v1_LOL_Data"
EXPORT = "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets"  # the name every script reads
BAKE = "ignored/unity-bake-output"
CHARACTER = "ignored/assets/player/character.glb"
LOG = "target/gen-data-step.log"
SCENE_CLASSES = ("GameManager,Map,LOLBallManager,GameScoreManager,PickupableManager,ClashModeManager,ZoneCircle,BotsManager,Node,"
                 "DiveStateTrigger,WeaponPickupRandomizer,Graph,SupplyCrate,NodePath,WeaponPickup,MovingPlatform,LOLBallGoal,"
                 "LOLBallFieldBall,BallManager,PumpkinBallGameManager,ZombiesModeManager,BotController,TutorialManager")
START = time.time()


def die(message):
    sys.exit(f"error: {message}")


def step(text):
    print(f"== [{(time.time() - START) / 60:.0f} min] {text}", flush=True)


def run(*command):
    """Runs a command in the repository; its output is shown only when it fails."""
    with open(LOG, "w") as log:
        if subprocess.run(command, stdout=log, stderr=log).returncode == 0:
            return
    with open(LOG, encoding="utf-8", errors="replace") as log:
        sys.stderr.write(log.read()[-5000:])
    die("failed: " + " ".join(command)[:300])


def py(script, *args):
    print("   " + script, flush=True)
    run(VENV, "-B", "-X", "utf8", "tools/scripts/" + script, *args)


def check_tools():
    for tool, where in (("dotnet", "a .NET SDK 8 or later: https://dotnet.microsoft.com/download"),
                        ("cargo", "Rust: https://rustup.rs"), ("ffmpeg", "https://ffmpeg.org/download.html"),
                        ("ffprobe", "it comes with ffmpeg: https://ffmpeg.org/download.html")):
        if not shutil.which(tool):
            die(f"{tool} is missing ({where})")
    sdks = subprocess.run(["dotnet", "--list-sdks"], stdout=subprocess.PIPE, universal_newlines=True).stdout.split("\n")
    if not any(line.split(".")[0].isdigit() and int(line.split(".")[0]) >= 8 for line in sdks):
        die("no .NET SDK 8 or later (dotnet --list-sdks shows none): https://dotnet.microsoft.com/download")


def link(folder, place, needs):
    """Links a folder given on the command line to the fixed place the scripts read it from."""
    folder = os.path.realpath(folder)
    if not os.path.isfile(os.path.join(folder, needs)):
        die(f"no {needs} in {folder}")
    if os.path.lexists(place):
        if os.path.realpath(place) != folder:
            die(f"{place} already exists and is another folder: remove it first")
        return
    os.makedirs("ignored", exist_ok=True)
    if WINDOWS:
        import _winapi
        _winapi.CreateJunction(folder, os.path.abspath(place))  # needs no administrator, unlike a symlink
    else:
        os.symlink(folder, place)


def unity_bake():
    """Whether ignored/unity-bake-output holds a bake made in the Unity editor (never overwritten)."""
    try:
        with open(os.path.join(BAKE, "bake_log.txt"), encoding="utf-8") as fh:
            return ", Unity " in fh.readline()
    except OSError:
        return False


def dotnet_tool(name, package, *args):
    """Builds and runs tools/scripts/<name>.cs."""
    folder = f"target/dotnet/{name}"
    os.makedirs(folder, exist_ok=True)
    with open(f"{folder}/{name}.csproj", "w", encoding="utf-8") as fh:
        fh.write(f"""<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup><OutputType>Exe</OutputType><TargetFramework>net8.0</TargetFramework><RollForward>Major</RollForward>
    <ImplicitUsings>enable</ImplicitUsings></PropertyGroup>
  <ItemGroup><Compile Include="{ROOT}/tools/scripts/{name}.cs" />{package}</ItemGroup>
</Project>
""")
    run("dotnet", "run", "--project", folder, "--", *args)


def make_venv():
    if subprocess.run([VENV, "-c", "import UnityPy"], stderr=subprocess.DEVNULL).returncode if os.path.exists(VENV) else 1:
        step("making target/venv with UnityPy")
        run(sys.executable, "-m", "venv", "target/venv")  # on Debian and Ubuntu: sudo apt install python3-venv
        run(VENV, "-m", "pip", "install", "UnityPy==1.25.4")


def tables():
    for script in ("build_script_guids", "parse_modes", "modes_decode"):
        py(script + ".py")
    py("decode_catalog.py", DATA + "/StreamingAssets/aa/catalog.json", "ignored/re/addressables_catalog.csv")
    for script in ("player_params", "player_layers", "player_rewired", "player_prefab_dump", "player_hit_colliders", "combat_weapons",
                   "combat_armor", "combat_abilities", "building_prefab_dump", "building_tables", "building_edit_tables",
                   "building_intersection_points", "building_nonbuildable_boxes", "building_weapon_damage", "extract_animator_graph",
                   "extract_weapon_grips", "extract_avatar_masks", "extract_clip_speeds", "extract_skins"):
        py(script + ".py")
    # The scene dumps: every map's managers, spawners and pickups.
    scenes = [os.path.join(d, f).replace("\\", "/") for d, _, files in os.walk(EXPORT + "/Scenes") for f in files
              if f.endswith(".unity") and f not in ("MainMenu.unity", "InitialScene.unity")]
    for scene in sorted(scenes):
        folder, name = scene[:-6].split("/")[-2:]
        py("modes_scene_extract.py", scene, f"ignored/re/modes/scene_components/{folder}__{name}.jsonl", SCENE_CLASSES)
    py("modes_practice_targets.py")
    # Every scene's light, ambient probe and sky, from the build's own level files.
    py("render_tables.py", DATA)
    py("ui_tree.py", *(f"{EXPORT}/{f}" for f in (
        "Scenes/InitialScene.unity", "Scenes/MainMenu.unity", "Scenes/Maps/NormalMap.unity", "Scenes/Maps/Zombies.unity",
        "Prefabs/GachaSkins/Canvas_Roullete.prefab", "GameObject/LockerRowPlaceHolder.prefab", "GameObject/Row.prefab",
        "GameObject/ScrollerItem.prefab")))
    # The curve test's reference samples (the original's curves, so not in git either).
    py("curve_samples.py", "ignored/re/player/curves.json", "crates/data/tests/fixtures/curve_samples.ron")


def art():
    run("cargo", "run", "-q", "--release", "-p", "charbake", "--", BAKE, "--out", CHARACTER, "--validate",
        "--mirror", "Crouch_WalkLeft", "--mirror", "Crouch_WalkLeftForward", "--mirror", "Crouch_WalkBackRight")
    run("cargo", "run", "-q", "--release", "-p", "charbake", "--", "skin", "--all")
    for script in ("select_assets", "map_assets", "zone_assets", "ui_assets", "extract_locker_art", "ability_assets", "building_fx_assets",
                   "skin_fx_assets", "weapon_fx_assets", "ui_particle_assets", "special_weapon_assets", "audio_assets",
                   "audio20_assets", "render_assets"):
        py(script + ".py")


def main():
    parser = argparse.ArgumentParser(usage=__doc__, add_help=False)
    parser.add_argument("--game")
    parser.add_argument("--bake")
    parser.add_argument("--fresh", action="store_true")
    parser.add_argument("-h", "--help", action="store_true")
    args = parser.parse_args()
    if args.help:
        print(__doc__)
        return
    given = {name: os.path.abspath(path) for name, path in (("game", args.game), ("bake", args.bake)) if path}
    os.chdir(ROOT)
    if "game" in given:
        link(given["game"], "ignored/1v1.LOL", "1v1_LOL_Data/Managed/1v1.dll")
    if not os.path.isfile(DATA + "/Managed/1v1.dll"):
        die("give the game's install folder: --game <the folder with 1v1_LOL.exe> (--help says more)")
    if "bake" in given:
        link(given["bake"], BAKE, "character.json")
    check_tools()
    os.makedirs("target", exist_ok=True)

    if args.fresh or not os.path.isdir(EXPORT) or not os.path.isdir("ignored/ripped/primary"):
        step("exporting the game with AssetRipper")
        if subprocess.run([sys.executable, "tools/scripts/export_game.py", DATA, "ignored/ripped"]).returncode:
            die("the export failed")
    if args.fresh or not os.path.isfile("ignored/decompiled/1v1/CameraManager.cs"):
        step("decompiling the game's code")
        shutil.rmtree("ignored/decompiled", ignore_errors=True)
        dotnet_tool("decompile", '<PackageReference Include="ICSharpCode.Decompiler" Version="11.2.0.10050" />',
                    f"{ROOT}/{DATA}/Managed", f"{ROOT}/ignored/decompiled", "1v1", "1v1.DevSettings", "Assembly-CSharp",
                    "Assembly-CSharp-firstpass", "Lol.OneVsOne.Helpers")
    for folder in ("modes/scene_components", "player", "combat", "building", "character", "skins", "ui", "render"):
        os.makedirs("ignored/re/" + folder, exist_ok=True)
    dotnet_tool("list_types", "", f"{ROOT}/{DATA}/Managed", f"{ROOT}/ignored/re/types_all.csv")
    make_venv()

    if unity_bake():
        step(f"using the Unity bake in {os.path.realpath(BAKE)}")
    else:
        step("turning the animations into bone poses")
        py("bake_character.py")
    step("making the tables in ignored/re/")
    tables()
    step("writing data/original/")
    run("cargo", "run", "-q", "-p", "datagen")
    run("cargo", "run", "-q", "-p", "datagen", "--", "--check")
    step("making the art in ignored/assets/")
    art()
    step("done: data/original/ and ignored/assets/ are made from your copy of the game. Check them: cargo test --workspace, "
         "cargo run -p assetcheck")


if __name__ == "__main__":
    main()
