//! `charbake skin` on the made-up skin in `fixtures/mini_skin`, bound to the made-up character in
//! `fixtures/mini` (see `fixtures/make_fixture.py`).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn scratch(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn skin(skins: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_charbake"))
        .arg("skin")
        .args(args)
        .arg("--skins")
        .arg(skins)
        .arg("--shared")
        .arg(fixtures().join("mini"))
        .output()
        .unwrap()
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

/// A copy of the skin fixture folder under `skins/<id>`, with one change to its `character.json`.
fn copy_skin(skins: &Path, id: &str, from: &str, to: &str) {
    let dir = skins.join(id);
    std::fs::create_dir_all(dir.join("textures")).unwrap();
    let src = fixtures().join("mini_skin");
    for sub in ["", "textures"] {
        for file in std::fs::read_dir(src.join(sub)).unwrap() {
            let file = file.unwrap();
            if file.file_type().unwrap().is_file() {
                std::fs::copy(file.path(), dir.join(sub).join(file.file_name())).unwrap();
            }
        }
    }
    let json = std::fs::read_to_string(dir.join("character.json")).unwrap();
    assert!(from.is_empty() || json.contains(from), "{from}");
    std::fs::write(dir.join("character.json"), json.replacen(from, to, 1)).unwrap();
}

fn fresh(name: &str) -> PathBuf {
    let dir = scratch(name);
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// The names of the joints of the first skin of a GLB, and of the shared character's joints.
fn joint_names(glb: &Path) -> Vec<String> {
    let (doc, _, _) = gltf::import(glb).unwrap();
    doc.skins()
        .next()
        .unwrap()
        .joints()
        .map(|j| j.name().unwrap().to_owned())
        .collect()
}

#[test]
fn a_skin_binds_to_the_shared_skeleton() {
    let skins = fresh("skins_ok");
    copy_skin(&skins, "mini", "", "");
    let out = scratch("skin_ok.glb");
    let o = skin(&skins, &["mini", "--out", out.to_str().unwrap()]);
    assert!(o.status.success(), "{}", text(&o));

    // Joint names resolve in the shared character, in the same number: Hips and Arm.
    let shared = fresh("shared.glb");
    let c = Command::new(env!("CARGO_BIN_EXE_charbake"))
        .arg(fixtures().join("mini"))
        .arg("--out")
        .arg(&shared)
        .output()
        .unwrap();
    assert!(c.status.success(), "{}", text(&c));
    let (mine, theirs) = (joint_names(&out), joint_names(&shared));
    assert_eq!(mine, ["Hips", "Arm"]);
    assert_eq!(mine, theirs);

    let (doc, _, _) = gltf::import(&out).unwrap();
    let node = |name: &str| doc.nodes().find(|n| n.name() == Some(name));
    // The sockets the weapons attach to, below the arm; the scale is the character's.
    assert!(node("defaultHandler").is_some() && node("LHandHolder").is_some());
    assert_eq!(node("Dummy").unwrap().transform().decomposed().2, [0.95; 3]);

    // A `rest` clip makes the skeleton an animation root: every joint is keyed once at rest.
    let rest = doc.animations().next().unwrap();
    assert_eq!(rest.name(), Some("rest"));
    let keyed: Vec<_> = rest
        .channels()
        .map(|c| c.target().node().name().unwrap().to_owned())
        .collect();
    assert_eq!(keyed, ["Hips", "Arm"]);
    assert_eq!(doc.animations().count(), 1);

    // The material keeps the shader and its numbers for the client's toon shading (read from the JSON
    // chunk: the `gltf` crate leaves `extras` out unless asked).
    let bytes = std::fs::read(&out).unwrap();
    let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let json: serde_json::Value = serde_json::from_slice(&bytes[20..20 + len]).unwrap();
    let material = &json["materials"][0];
    assert_eq!(material["doubleSided"], true, "_Cull 0 draws both sides");
    assert_eq!(material["extras"]["shader"], "PlayerToonShader");
    assert_eq!(material["extras"]["props"]["_RampThreshold"], 0.5);
}

#[test]
fn a_joint_the_shared_skeleton_lacks_is_refused() {
    let skins = fresh("skins_name");
    copy_skin(&skins, "odd", "\"name\": \"Arm\"", "\"name\": \"Elbow\"");
    let out = scratch("skin_name.glb");
    let _ = std::fs::remove_file(&out);
    let o = skin(&skins, &["odd", "--out", out.to_str().unwrap()]);
    assert!(!o.status.success() && !out.exists(), "{}", text(&o));
    assert!(
        text(&o).contains("\"Elbow\" is not in the shared skeleton"),
        "{}",
        text(&o)
    );
}

#[test]
fn a_joint_below_another_parent_is_refused() {
    let skins = fresh("skins_parent");
    // The arm (node 3) hangs below the root (node 1) instead of the hips.
    let dir = skins.join("odd");
    copy_skin(&skins, "odd", "", "");
    let file = dir.join("character.json");
    let mut bake: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    bake["nodes"][3]["parent"] = 1.into();
    std::fs::write(&file, bake.to_string()).unwrap();
    let o = skin(
        &skins,
        &["odd", "--out", scratch("skin_parent.glb").to_str().unwrap()],
    );
    assert!(!o.status.success(), "{}", text(&o));
    assert!(text(&o).contains("hangs below"), "{}", text(&o));
}

#[test]
fn all_skins_are_written_into_a_folder() {
    let skins = fresh("skins_all");
    copy_skin(&skins, "one", "", "");
    copy_skin(&skins, "two", "", "");
    let out = fresh("skins_all_out");
    let o = skin(&skins, &["--all", "--out", out.to_str().unwrap()]);
    assert!(o.status.success(), "{}", text(&o));
    for id in ["one", "two"] {
        assert!(
            out.join(format!("{id}.glb")).is_file(),
            "{id}: {}",
            text(&o)
        );
    }
    // An id and --all together, or neither, is a mistake.
    assert!(!skin(&skins, &["one", "--all"]).status.success());
    assert!(!skin(&skins, &[]).status.success());
}
