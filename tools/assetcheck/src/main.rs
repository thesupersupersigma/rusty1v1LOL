//! Validates the gitignored asset folder against `manifest.ron` (see docs/port/assets.md).
//!
//! `assetcheck [--dir <path>] [--allow-missing]`; default dir is `<workspace>/ignored/assets`.
//! Checks every entry's file exists and prints mesh/skin/joint/animation counts for glTF/GLB files.
//! An entry marked `optional: true` names a file built later: it may be missing, but is checked
//! like any other once it is there. Entries named `player/skin/<id>` (`docs/port/skins.md`) also get a
//! lineup: counts per skin and whether its joints resolve in the shared skeleton of `player/character`.
#![forbid(unsafe_code)]

use serde::Deserialize;
use std::collections::HashMap;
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

/// Node name to parent name (`None` for a root) of every named node of a glTF document.
fn node_parents(doc: &gltf::Document) -> HashMap<String, Option<String>> {
    let mut out = HashMap::new();
    for n in doc.nodes() {
        let name = |n: &gltf::Node| n.name().unwrap_or_default().to_owned();
        out.entry(name(&n)).or_insert(None);
        for c in n.children() {
            out.insert(name(&c), Some(name(&n)));
        }
    }
    out
}

/// The joints of `skin` that the shared skeleton lacks, or has below another parent (the shared
/// animation clips find their bones by name path, so such a joint would not move).
fn unresolved(
    skin: &[(String, Option<String>)],
    shared: &HashMap<String, Option<String>>,
) -> Vec<String> {
    skin.iter()
        .filter(|(name, parent)| shared.get(name) != Some(parent))
        .map(|(name, _)| name.clone())
        .collect()
}

/// One line of the skin lineup: joints, vertices, triangles, materials, images, size, skeleton check.
fn lineup_row(
    entry: &Entry,
    file: &Path,
    g: &gltf::Gltf,
    shared: Option<&HashMap<String, Option<String>>>,
) -> String {
    let doc = &g.document;
    let parents = node_parents(doc);
    let joints: Vec<(String, Option<String>)> = doc
        .skins()
        .flat_map(|s| s.joints().collect::<Vec<_>>())
        .map(|j| {
            let name = j.name().unwrap_or_default().to_owned();
            let parent = parents.get(&name).cloned().flatten();
            (name, parent)
        })
        .collect();
    let primitives = || {
        doc.meshes()
            .flat_map(|m| m.primitives().collect::<Vec<_>>())
    };
    // The primitives of a mesh share one position accessor: count each once.
    let positions: HashMap<usize, usize> = primitives()
        .filter_map(|p| p.get(&gltf::Semantic::Positions))
        .map(|a| (a.index(), a.count()))
        .collect();
    let vertices: usize = positions.values().sum();
    let triangles: usize = primitives()
        .filter_map(|p| p.indices())
        .map(|a| a.count() / 3)
        .sum();
    let size = std::fs::metadata(file).map_or(0, |m| m.len() / 1024);
    let skeleton = match shared {
        Some(s) => match unresolved(&joints, s).as_slice() {
            [] => "binds".to_owned(),
            bad => format!("UNRESOLVED {}", bad.join(",")),
        },
        None => "no character.glb to bind to".to_owned(),
    };
    format!(
        "  {:<42} {:>3} joints {:>5} vertices {:>5} triangles {} materials {} images {:>5} KB  {skeleton}",
        entry.name.trim_start_matches("player/skin/"),
        joints.len(),
        vertices,
        triangles,
        doc.materials().count(),
        doc.images().count(),
        size
    )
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
    // The skin lineup: every `player/skin/*` file that exists, bound against the shared skeleton.
    let character = entries
        .iter()
        .find(|e| e.name == "player/character")
        .and_then(|e| gltf::Gltf::open(dir.join(&e.path)).ok())
        .map(|g| node_parents(&g.document));
    let mut rows = Vec::new();
    let mut listed = 0;
    for e in entries
        .iter()
        .filter(|e| e.name.starts_with("player/skin/"))
    {
        listed += 1;
        let file = dir.join(&e.path);
        if let Ok(g) = gltf::Gltf::open(&file) {
            let row = lineup_row(e, &file, &g, character.as_ref());
            if row.contains("UNRESOLVED") {
                bad.push(format!(
                    "{}: joints do not bind to the shared skeleton",
                    e.name
                ));
            }
            rows.push(row);
        }
    }
    if listed > 0 {
        println!("skins: {} of {listed} built", rows.len());
        rows.iter().for_each(|r| println!("{r}"));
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
    fn joints_resolve_by_name_and_parent() {
        let shared: HashMap<String, Option<String>> = [
            ("Hips", Some("Root")),
            ("Hand_L", Some("Elbow_L")),
            ("Root", None),
        ]
        .into_iter()
        .map(|(n, p)| (n.to_owned(), p.map(str::to_owned)))
        .collect();
        let joint = |n: &str, p: &str| (n.to_owned(), Some(p.to_owned()));
        let ok = [joint("Hips", "Root"), joint("Hand_L", "Elbow_L")];
        assert!(unresolved(&ok, &shared).is_empty());
        // A joint the skeleton lacks, and one that hangs below another bone.
        let bad = [
            joint("Wing", "Root"),
            joint("Hips", "Spine"),
            joint("Hand_L", "Elbow_L"),
        ];
        assert_eq!(unresolved(&bad, &shared), ["Wing", "Hips"]);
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
