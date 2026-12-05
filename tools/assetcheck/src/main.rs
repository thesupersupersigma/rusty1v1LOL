//! Validates the gitignored asset folder against `manifest.ron` (see docs/port/assets.md).
//!
//! `assetcheck [--dir <path>] [--allow-missing]`; default dir is `<workspace>/ignored/assets`.
//! Checks every entry's file exists and prints mesh/skin/joint/animation counts for glTF/GLB files.
//! An entry marked `optional: true` names a file built later: it may be missing, but is checked
//! like any other once it is there.
#![forbid(unsafe_code)]

use serde::Deserialize;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

/// One row of `ignored/assets/manifest.ron` (written by `ignored/assets/select_assets.py`).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    /// Logical name, e.g. `building/wall/Wall_New`; the list is sorted by it.
    name: String,
    /// File path relative to the asset dir.
    path: String,
    /// Original file, relative to `ignored/ripped/primary`.
    source: String,
    kind: Kind,
    #[allow(dead_code)] // human-only; declared so deny_unknown_fields still checks the schema
    note: String,
    #[serde(default)]
    optional: bool,
}

#[derive(Debug, Deserialize, PartialEq)]
enum Kind {
    Mesh,
    SkinnedMesh,
    Animation,
    Texture,
    Audio,
    /// Unity YAML kept as input for a later conversion (avatar, bind poses, controller).
    UnityYaml,
}

fn parse(text: &str) -> Result<Vec<Entry>, String> {
    ron::from_str(text).map_err(|e| format!("manifest.ron: {e}"))
}

/// Manifest mistakes that do not need the files: order, duplicates, escaping paths, kind/extension mismatch.
fn problems(entries: &[Entry]) -> Vec<String> {
    let mut out = Vec::new();
    for w in entries.windows(2) {
        if w[0].name >= w[1].name {
            out.push(format!(
                "not sorted or duplicate: {:?} then {:?}",
                w[0].name, w[1].name
            ));
        }
    }
    for e in entries {
        let p = Path::new(&e.path);
        if e.source.is_empty() || p.components().any(|c| !matches!(c, Component::Normal(_))) {
            out.push(format!(
                "{}: path must be relative without '..' and source must be set",
                e.name
            ));
        }
        let gltf = matches!(p.extension().and_then(|x| x.to_str()), Some("glb" | "gltf"));
        if gltf != matches!(e.kind, Kind::Mesh | Kind::SkinnedMesh) {
            out.push(format!(
                "{}: kind {:?} does not match file {}",
                e.name, e.kind, e.path
            ));
        }
    }
    out
}

fn main() -> ExitCode {
    let mut dir = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ignored/assets"));
    let mut allow_missing = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--dir" => match args.next() {
                Some(d) => dir = d.into(),
                None => return fail("--dir needs a path"),
            },
            "--allow-missing" => allow_missing = true,
            _ => {
                return fail(&format!(
                    "unknown argument {a}; usage: assetcheck [--dir <path>] [--allow-missing]"
                ))
            }
        }
    }

    let manifest = dir.join("manifest.ron");
    if !manifest.is_file() {
        let msg = format!(
            "no asset manifest at {} (run ignored/assets/select_assets.py)",
            manifest.display()
        );
        if allow_missing {
            println!("warning: {msg}; skipping");
            return ExitCode::SUCCESS;
        }
        return fail(&msg);
    }
    let entries = match std::fs::read_to_string(&manifest)
        .map_err(|e| e.to_string())
        .and_then(|t| parse(&t))
    {
        Ok(e) => e,
        Err(e) => return fail(&e),
    };

    let mut bad = problems(&entries);
    let (mut missing, mut gltfs, mut meshes, mut skins, mut joints, mut anims, mut channels) =
        (0, 0, 0, 0, 0, 0, 0);
    for e in &entries {
        let file = dir.join(&e.path);
        if !file.is_file() {
            if e.optional {
                println!("optional {} ({}) is not built yet", e.name, e.path);
            } else {
                println!("MISSING {} ({})", e.name, e.path);
                missing += 1;
            }
            continue;
        }
        if !matches!(e.kind, Kind::Mesh | Kind::SkinnedMesh) {
            continue;
        }
        match gltf::Gltf::open(&file) {
            Ok(g) => {
                let (m, s) = (g.meshes().count(), g.skins().count());
                let j: usize = g.skins().map(|s| s.joints().count()).sum();
                let (a, c) = (
                    g.animations().count(),
                    g.animations().map(|a| a.channels().count()).sum::<usize>(),
                );
                println!(
                    "{:<40} {:?}: meshes={m} skins={s} joints={j} animations={a} channels={c}",
                    e.name, e.kind
                );
                gltfs += 1;
                (meshes, skins, joints, anims, channels) =
                    (meshes + m, skins + s, joints + j, anims + a, channels + c);
            }
            Err(err) => bad.push(format!("{}: glTF parse failed: {err}", e.name)),
        }
    }
    for p in &bad {
        println!("ERROR {p}");
    }
    println!(
        "total: {} entries, {missing} missing, {} errors; {gltfs} glTF files: meshes={meshes} skins={skins} joints={joints} animations={anims} channels={channels}",
        entries.len(),
        bad.len()
    );
    if missing + bad.len() > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("assetcheck: {msg}");
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: &str = r#"(name: "{n}", path: "{p}", source: "Assets/x", kind: {k}, note: "")"#;
    fn row(n: &str, p: &str, k: &str) -> String {
        ROW.replace("{n}", n).replace("{p}", p).replace("{k}", k)
    }

    #[test]
    fn parses_and_flags_mistakes() {
        let ok = format!(
            "[{}, {}]",
            row("a/mesh", "a/m.glb", "SkinnedMesh"),
            row("b/clip", "b/c.anim", "Animation")
        );
        let e = parse(&ok).unwrap();
        assert_eq!(
            (e.len(), &e[0].kind, e[1].path.as_str()),
            (2, &Kind::SkinnedMesh, "b/c.anim")
        );
        assert!(problems(&e).is_empty());

        let bad = format!(
            "[{}, {}]",
            row("b", "../x.png", "Texture"),
            row("a", "a.png", "Mesh")
        );
        assert_eq!(problems(&parse(&bad).unwrap()).len(), 3); // unsorted, '..' path, Mesh kind on .png
        assert!(
            parse(r#"[(name: "a", path: "a", source: "s", kind: Mesh, note: "", extra: 1)]"#)
                .is_err()
        );
    }
}
