//! `cargo run -p datagen [-- --re <dir>] [--out <dir>] [--check]`
//!
//! Reads the Task 01 tables in `ignored/re/` and writes one RON file per table to
//! `data/original/`. Output is deterministic; `--check` exits 1 if regenerating
//! would change any file (and writes nothing).
#![forbid(unsafe_code)]

mod animator;
mod bots;
mod building;
mod combat;
mod hit_poses;
mod hull;
mod locker;
mod map;
mod modes;
mod player;
mod prefab;
mod progression;
mod props;
mod scene;
mod skins;
mod training;
mod ui;
mod ui_clips;
mod util;
mod zombies;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Result type for generators: errors are plain messages naming file/row/column.
pub type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// One generated file: path relative to the output dir, and its full RON text.
pub struct Output {
    pub rel: &'static str,
    pub text: String,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("datagen: {e}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Res<ExitCode> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut re = root.join("ignored/re");
    let mut out = root.join("data/original");
    let mut check = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--re" => re = PathBuf::from(args.next().ok_or("--re needs a path")?),
            "--out" => out = PathBuf::from(args.next().ok_or("--out needs a path")?),
            "--check" => check = true,
            _ => {
                return Err(
                    format!("unknown argument {a:?} (use --re <dir> --out <dir> --check)").into(),
                )
            }
        }
    }

    let mut outputs = Vec::new();
    outputs.extend(modes::generate(&re)?);
    outputs.extend(combat::generate(&re)?);
    outputs.extend(building::generate(&re)?);
    outputs.extend(player::generate(&re)?);
    outputs.extend(map::generate(&re)?);
    outputs.extend(animator::generate(&re)?);
    outputs.extend(skins::generate(&re)?);
    outputs.extend(bots::generate(&re)?);
    outputs.extend(ui::generate(&re)?);
    outputs.extend(training::generate(&re)?);
    outputs.extend(zombies::generate(&re)?);
    outputs.extend(props::generate(&re)?);
    outputs.extend(progression::generate(&re)?);
    // The emotes' lengths come from the animator graph generated above.
    let anim = outputs
        .iter()
        .find(|o| o.rel == rusty1v1_data::files::ANIMATOR)
        .ok_or("no animator.ron output")?;
    let anim = rusty1v1_data::io::from_ron(&anim.text, Path::new(anim.rel))?;
    outputs.extend(locker::generate(&re, &anim)?);
    outputs.extend(hit_poses::generate(&re, &anim)?);

    let mut stale = 0;
    for o in &outputs {
        let path = out.join(o.rel);
        let same = std::fs::read_to_string(&path).is_ok_and(|old| old == o.text);
        if check {
            if !same {
                eprintln!("stale: {}", path.display());
                stale += 1;
            }
        } else if !same {
            std::fs::create_dir_all(path.parent().expect("output path has a parent"))?;
            std::fs::write(&path, &o.text)?;
            println!("wrote {}", path.display());
        } else {
            println!("unchanged {}", path.display());
        }
    }
    if check && stale > 0 {
        eprintln!("datagen --check: {stale} file(s) would change; run `cargo run -p datagen`");
        return Ok(ExitCode::FAILURE);
    }
    if check {
        println!("datagen --check: {} file(s) up to date", outputs.len());
    }
    Ok(ExitCode::SUCCESS)
}
