//! `rusty1v1-setup`: makes the game's data and art from a copy of 1v1.LOL on the command line (`--help`).
#![forbid(unsafe_code)]

use rusty1v1_setup::{check, run_dev, run_headless, Found, Options, UNITY};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: tools/gen-data.sh --game <dir> [--bake <dir>] [--fresh]
       rusty1v1-setup --game <dir> --data <dir> [--assets <dir>] --work <dir> [--keep] [--fresh]

Makes the game's data and art from your own copy of 1v1.LOL (the repository ships neither).

  --game <dir>  the game's folder, the one holding 1v1_LOL.exe and 1v1_LOL_Data/ (the Steam build, free), or a
                folder above it. Only read. Linked as ignored/1v1.LOL, so later runs do not need it.
  --bake <dir>  a bake made in the Unity editor (docs/port/character.md section 7) to use instead of
                tools/scripts/bake_character.py's. Optional: the two agree to a micrometre. Linked as
                ignored/unity-bake-output.
  --fresh       export and decompile the game again even if a run before did it.

In the repository (tools/gen-data.sh) it writes data/original/ (the numbers: modes, weapons, maps, menus ...) and
ignored/assets/ (the art and sounds the client loads); everything between goes to ignored/ and target/. Steps
(docs/port/datapack.md):
  1. downloads, once, pinned and checksum-checked: Python 3.12 and UnityPy's packages into target/setup-tools/,
     AssetRipper 2.0.0 into tools/
  2. AssetRipper exports the game                         -> ignored/ripped/
  3. the game's code is decompiled for a few constants    -> ignored/decompiled/
  4. tools/scripts/*.py turn both into tables             -> ignored/re/, ignored/unity-bake-output/
  5. datagen writes data/original/ (hit_poses.ron from the bone poses of step 4)
  6. tools/scripts/*_assets.py and charbake write the art -> ignored/assets/
Needs Rust (cargo) and a .NET SDK 8 or later (https://dotnet.microsoft.com/download); nothing else.

With --data and --work it runs a player's setup instead, as the game does on its first start: the tools next to
this program (a release package's datagen, charbake and setup/), the data into --data, the art into --assets
(none: a server's setup, data only), everything else in --work, deleted at the end unless --keep.";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rusty1v1-setup: {e}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<(), String> {
    let (mut game, mut bake, mut data, mut assets, mut work) = (None, None, None, None, None);
    let (mut fresh, mut keep) = (false, false);
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let mut value = || {
            args.next()
                .map(PathBuf::from)
                .ok_or_else(|| format!("{flag} needs a folder"))
        };
        match flag.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            "--game" => game = Some(value()?),
            "--bake" => bake = Some(value()?),
            "--data" => data = Some(value()?),
            "--assets" => assets = Some(value()?),
            "--work" => work = Some(value()?),
            "--fresh" => fresh = true,
            "--keep" => keep = true,
            _ => return Err(format!("unknown argument {flag:?}\n{USAGE}")),
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = std::fs::canonicalize(&root).unwrap_or(root);
    let game = match game {
        Some(g) => game_folder(&g)?,
        // A developer's later run: the link made before.
        None if data.is_none() && root.join("ignored/1v1.LOL").is_dir() => {
            root.join("ignored/1v1.LOL")
        }
        None => {
            return Err(format!(
                "give the game's folder: --game <the folder with 1v1_LOL.exe>\n\n{USAGE}"
            ))
        }
    };
    match (data, work) {
        (None, None) if assets.is_none() && !keep => run_dev(&root, &game, bake, fresh),
        (Some(data), Some(work)) if bake.is_none() => run_headless(Options {
            game,
            data,
            assets,
            work,
            keep,
            fresh,
        }),
        _ => Err(format!(
            "--data and --work go together, without --bake\n\n{USAGE}"
        )),
    }
}

/// The game's folder from what was given (the folder, its `1v1_LOL_Data`, or one above it).
fn game_folder(given: &Path) -> Result<PathBuf, String> {
    match check(given) {
        Found::Game(dir) => Ok(dir),
        Found::WrongBuild { dir, found } => Err(format!(
            "{} is 1v1.LOL built with Unity {found}; the setup was made for the Steam build's Unity {UNITY}",
            dir.display()
        )),
        Found::NotFound => Err(format!("no 1v1.LOL in {} (1v1_LOL.exe and 1v1_LOL_Data/)", given.display())),
    }
}
