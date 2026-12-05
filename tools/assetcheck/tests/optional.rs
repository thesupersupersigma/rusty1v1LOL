//! A manifest entry marked `optional: true` (a file built later) may be missing.

use std::path::Path;
use std::process::Command;

/// Runs `assetcheck` on a folder holding a one-entry manifest and, if given, the entry's file.
fn check(name: &str, extra: &str, file: Option<&[u8]>) -> (bool, String) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(dir.join("player")).unwrap();
    let manifest = format!(
        r#"[(name: "player/character", path: "player/character.glb", source: "x", kind: SkinnedMesh, note: ""{extra})]"#
    );
    std::fs::write(dir.join("manifest.ron"), manifest).unwrap();
    if let Some(bytes) = file {
        std::fs::write(dir.join("player/character.glb"), bytes).unwrap();
    }
    let o = Command::new(env!("CARGO_BIN_EXE_assetcheck"))
        .arg("--dir")
        .arg(&dir)
        .output()
        .unwrap();
    (
        o.status.success(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
    )
}

#[test]
fn a_missing_optional_file_is_not_an_error() {
    let (ok, out) = check("optional", ", optional: true", None);
    assert!(
        ok && out.contains("optional player/character") && out.contains("0 missing"),
        "{out}"
    );
}

#[test]
fn a_missing_required_file_still_is() {
    let (ok, out) = check("required", "", None);
    assert!(!ok && out.contains("MISSING player/character"), "{out}");
}

#[test]
fn an_optional_file_that_is_there_is_checked() {
    let (ok, out) = check("broken", ", optional: true", Some(b"not a glb"));
    assert!(!ok && out.contains("glTF parse failed"), "{out}");
}
