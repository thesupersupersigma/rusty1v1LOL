//! Runs `charbake` on the made-up bake in `fixtures/mini` (see `fixtures/make_fixture.py`) and
//! reads the GLB back with the `gltf` crate.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mini")
}

fn scratch(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn run(input: &Path, out: &Path, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_charbake"))
        .arg(input)
        .arg("--out")
        .arg(out)
        .args(extra)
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

struct Glb {
    doc: gltf::Document,
    buffers: Vec<gltf::buffer::Data>,
    images: usize,
    log: String,
}

fn convert(name: &str, extra: &[&str]) -> Glb {
    let out = scratch(name);
    let o = run(&fixture(), &out, extra);
    assert!(o.status.success(), "{}", text(&o));
    let (doc, buffers, images) = gltf::import(&out).unwrap();
    Glb {
        doc,
        buffers,
        images: images.len(),
        log: text(&o),
    }
}

impl Glb {
    fn node(&self, name: &str) -> gltf::Node<'_> {
        self.doc
            .nodes()
            .find(|n| n.name() == Some(name))
            .unwrap_or_else(|| panic!("no node {name}"))
    }

    fn parent(&self, name: &str) -> Option<String> {
        let index = self.node(name).index();
        self.doc
            .nodes()
            .find(|n| n.children().any(|c| c.index() == index))
            .and_then(|n| n.name().map(str::to_owned))
    }

    /// Key times and values (3 or 4 numbers each) of one channel.
    fn channel(&self, clip: &str, node: &str, path: &str) -> Option<(Vec<f32>, Vec<Vec<f32>>)> {
        use gltf::animation::util::ReadOutputs;
        let animation = self.doc.animations().find(|a| a.name() == Some(clip))?;
        animation.channels().find_map(|c| {
            if c.target().node().name() != Some(node) {
                return None;
            }
            let r = c.reader(|b| Some(&self.buffers[b.index()]));
            let values: Vec<Vec<f32>> = match (path, r.read_outputs().unwrap()) {
                ("rotation", ReadOutputs::Rotations(v)) => {
                    v.into_f32().map(|q| q.to_vec()).collect()
                }
                ("translation", ReadOutputs::Translations(v)) => v.map(|t| t.to_vec()).collect(),
                ("scale", ReadOutputs::Scales(v)) => v.map(|s| s.to_vec()).collect(),
                _ => return None,
            };
            Some((r.read_inputs().unwrap().collect(), values))
        })
    }
}

#[track_caller]
fn close(actual: &[f32], expected: &[f32]) {
    assert!(
        actual.len() == expected.len()
            && actual
                .iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 1e-5),
        "{actual:?} != {expected:?}"
    );
}

const HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;

#[test]
fn skeleton_and_skin() {
    let g = convert("skin.glb", &["--validate"]);
    assert!(g.log.contains("validate: OK"), "{}", g.log);
    let skin = g.doc.skins().next().unwrap();
    let joints: Vec<_> = skin
        .joints()
        .map(|j| j.name().unwrap().to_owned())
        .collect();
    assert_eq!(
        (g.doc.skins().count(), joints),
        (1, vec!["Hips".into(), "Arm".into()])
    );

    // The character node carries the prefab's scale; the bake's nodes hang below it.
    close(&g.node("Dummy").transform().decomposed().2, &[0.95; 3]);
    assert_eq!(g.parent("Rig").as_deref(), Some("Dummy"));
    assert_eq!(g.parent("Arm").as_deref(), Some("Hips"));
    close(
        &g.node("Hips").transform().decomposed().0,
        &[-0.1, 1.0, 0.2],
    );

    // Inverse bind matrices, mirrored in X like the node transforms (column-major).
    let r = skin.reader(|b| Some(&g.buffers[b.index()]));
    let ibm: Vec<_> = r.read_inverse_bind_matrices().unwrap().collect();
    close(&ibm[0][3], &[0.1, -1.0, -0.2, 1.0]);
    close(&ibm[1][3], &[0.6, -1.2, -0.2, 1.0]);
    close(&ibm[0][0], &[1.0, 0.0, 0.0, 0.0]);

    // The skinned mesh sits at the scene root, with the skin.
    let scene = g.doc.default_scene().unwrap();
    let body = scene.nodes().find(|n| n.name() == Some("body")).unwrap();
    assert!(body.skin().is_some() && body.mesh().is_some());
}

#[test]
fn mesh_data_follows_the_ripped_glbs() {
    let g = convert("mesh.glb", &[]);
    let mesh = g.doc.meshes().find(|m| m.name() == Some("body")).unwrap();
    let primitive = mesh.primitives().next().unwrap();
    let r = primitive.reader(|b| Some(&g.buffers[b.index()]));
    let positions: Vec<_> = r.read_positions().unwrap().collect();
    close(&positions[0], &[-1.0, 0.0, 0.0]);
    close(&positions[3], &[-1.0, 1.0, 0.0]);
    close(
        &r.read_normals().unwrap().next().unwrap(),
        &[-1.0, 0.0, 0.0],
    );
    let tangents: Vec<_> = r.read_tangents().unwrap().collect();
    close(&tangents[0], &[0.0, 0.0, 1.0, -1.0]);
    close(&tangents[1], &[-1.0, 0.0, 0.0, 1.0]);
    let uvs: Vec<_> = r.read_tex_coords(0).unwrap().into_f32().collect();
    close(&uvs[0], &[0.0, 1.0]);
    close(&uvs[2], &[0.25, 0.25]);
    let indices: Vec<_> = r.read_indices().unwrap().into_u32().collect();
    assert_eq!(indices, [0, 2, 1, 1, 2, 3]);

    let weights: Vec<_> = r.read_weights(0).unwrap().into_f32().collect();
    assert_eq!(weights.len(), 4);
    for w in &weights {
        assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-6, "{w:?}");
    }
    close(&weights[2], &[0.25, 0.75, 0.0, 0.0]);
    close(&weights[3], &[0.5, 0.5, 0.0, 0.0]);
    let joints: Vec<_> = r.read_joints(0).unwrap().into_u16().collect();
    assert_eq!(
        joints[3],
        [0, 1, 0, 0],
        "a joint without weight is written as 0"
    );

    // The face is a plain mesh on its own node under the arm.
    assert_eq!(g.node("Face").mesh().unwrap().name(), Some("face"));
    assert!(g.node("Face").skin().is_none());
    assert_eq!(g.parent("Face").as_deref(), Some("Arm"));
    close(&g.node("Face").transform().decomposed().2, &[2.0; 3]);

    let materials: Vec<_> = g.doc.materials().collect();
    let body = materials[0].pbr_metallic_roughness();
    // Unity's colours are sRGB, glTF's factor is linear (alpha is linear in both).
    close(
        &body.base_color_factor(),
        &[1.0, 0.214_041_1, 0.050_876_1, 1.0],
    );
    assert!(body.base_color_texture().is_some() && body.metallic_factor() == 0.0);
    assert_eq!(materials[0].alpha_mode(), gltf::material::AlphaMode::Opaque);
    assert_eq!(materials[1].alpha_mode(), gltf::material::AlphaMode::Blend);
    assert_eq!(g.images, 1);
}

#[test]
fn clips_keyframes_and_converted_rotations() {
    let g = convert("clips.glb", &[]);
    let names: Vec<_> = g
        .doc
        .animations()
        .map(|a| a.name().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["idle", "turn"]);

    let (times, hips) = g.channel("turn", "Hips", "rotation").unwrap();
    close(&times, &[0.0, 1.0 / 30.0, 2.0 / 30.0, 0.1]);
    // Unity's +90 degrees about Y becomes -90 degrees under the X mirror.
    close(&hips[3], &[0.0, -HALF, 0.0, HALF]);
    // The bake flipped the sign of one key; neighbouring keys must stay on the same side.
    for pair in hips.windows(2) {
        let dot: f32 = pair[0].iter().zip(&pair[1]).map(|(a, b)| a * b).sum();
        assert!(dot > 0.9, "{pair:?}");
    }
    let (_, arm) = g.channel("turn", "Arm", "rotation").unwrap();
    close(&arm[0], &[0.5, -0.5, -0.5, 0.5]);
    let (_, moved) = g.channel("turn", "Hips", "translation").unwrap();
    close(&moved[3], &[-0.4, 1.0, 0.2]);

    // Every clip drives every joint, so a clip never inherits another clip's pose.
    let (times, rest) = g.channel("idle", "Arm", "rotation").unwrap();
    close(&times, &[0.0, 1.0 / 30.0, 0.05]);
    close(&rest[2], &[0.0, 0.0, 0.0, 1.0]);
    close(
        &g.channel("idle", "Hips", "translation").unwrap().1[0],
        &[-0.1, 1.0, 0.2],
    );
    // Nothing that never moves gets a channel, and root motion is not applied.
    assert!(g.channel("turn", "Arm", "translation").is_none());
    assert!(g.channel("turn", "Rig", "translation").is_none());
    assert!(g.channel("turn", "Hips", "scale").is_none());
}

#[test]
fn subset_resampling_and_no_textures() {
    let g = convert(
        "subset.glb",
        &[
            "--clips",
            "tu?n*",
            "--fps",
            "60",
            "--no-textures",
            "--validate",
        ],
    );
    assert_eq!(g.doc.animations().count(), 1);
    let (times, hips) = g.channel("turn", "Hips", "rotation").unwrap();
    assert_eq!(times.len(), 7);
    close(&times[..2], &[0.0, 1.0 / 60.0]);
    close(&times[6..], &[0.1]);
    // Half way between 0 and 30 degrees.
    let half = 7.5f32.to_radians();
    close(&hips[1], &[0.0, -half.sin(), 0.0, half.cos()]);
    assert_eq!((g.images, g.doc.textures().count()), (0, 0));
    assert!(g
        .doc
        .materials()
        .all(|m| m.pbr_metallic_roughness().base_color_texture().is_none()));
}

#[test]
fn report_prints_the_counts() {
    let g = convert("report.glb", &["--report"]);
    for line in [
        "nodes: 5, joints: 2",
        "clips: 2, frames: 7",
        "turn: 4 frames",
    ] {
        assert!(g.log.contains(line), "no {line:?} in\n{}", g.log);
    }
}

/// A copy of the fixture with one change.
fn broken(name: &str, change: impl Fn(&Path)) -> String {
    let dir = scratch(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("textures")).unwrap();
    for sub in ["", "textures"] {
        for file in std::fs::read_dir(fixture().join(sub)).unwrap() {
            let file = file.unwrap();
            if file.file_type().unwrap().is_file() {
                std::fs::copy(file.path(), dir.join(sub).join(file.file_name())).unwrap();
            }
        }
    }
    change(&dir);
    let out = scratch(&format!("{name}.glb"));
    let _ = std::fs::remove_file(&out); // left by an earlier run
    let o = run(&dir, &out, &[]);
    assert!(!o.status.success() && !out.exists(), "{}", text(&o));
    text(&o)
}

fn edit_json(dir: &Path, from: &str, to: &str) {
    let file = dir.join("character.json");
    let s = std::fs::read_to_string(&file).unwrap();
    assert!(s.contains(from), "{from}");
    std::fs::write(file, s.replacen(from, to, 1)).unwrap();
}

#[test]
fn broken_bakes_are_refused() {
    let e = broken("short", |d| {
        std::fs::write(d.join("mesh0_positions.bin"), [0u8; 44]).unwrap()
    });
    assert!(e.contains("mesh0_positions.bin"), "{e}");
    let e = broken("escape", |d| {
        edit_json(d, "\"mesh0_normals.bin\"", "\"../mini/mesh0_normals.bin\"")
    });
    assert!(e.contains("plain relative path"), "{e}");
    let e = broken("version", |d| {
        edit_json(d, "\"format_version\": 1", "\"format_version\": 2")
    });
    assert!(e.contains("format_version 2"), "{e}");
    // An index past the last vertex.
    let e = broken("index", |d| {
        let six: Vec<u8> = [0u32, 1, 2, 1, 3, 4]
            .iter()
            .flat_map(|i| i.to_le_bytes())
            .collect();
        std::fs::write(d.join("mesh0_sub0.bin"), six).unwrap()
    });
    assert!(e.contains("vertex 4"), "{e}");

    let out = scratch("nothing.glb");
    let o = run(&fixture(), &out, &["--clips", "jump*"]);
    assert!(
        !o.status.success() && text(&o).contains("matches no clip"),
        "{}",
        text(&o)
    );
}

#[test]
fn an_infinite_rest_rotation_is_refused() {
    let e = broken("infinite", |d| {
        let file = d.join("character.json");
        let mut bake: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        bake["nodes"][1]["rotation"][3] = 1e39.into(); // past the largest f32
        std::fs::write(file, bake.to_string()).unwrap();
    });
    assert!(e.contains("bad node list"), "{e}");
}

#[test]
fn an_endless_clip_is_refused() {
    // Resampling such a clip would run out of memory.
    let e = broken("endless", |d| {
        let mut data = std::fs::read(d.join("clip000.bin")).unwrap();
        data[8..12].copy_from_slice(&1e30f32.to_le_bytes()); // the last key time
        std::fs::write(d.join("clip000.bin"), data).unwrap();
    });
    assert!(e.contains("key times"), "{e}");
}
