//! `charbake <BakeOutput dir> --out <file.glb>`: turns the Unity character bake
//! (`docs/port/character.md`) into a skinned, animated glTF binary; `charbake skin` does the same for a
//! player skin read from the build (`docs/port/skins.md`).
#![forbid(unsafe_code)]

mod bake;
mod glb;
mod skin;

use bake::Character;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: charbake <BakeOutput dir> --out <file.glb> [options]
  --mirror <glob>  also write the clips that match as their mirror images, named <clip>@mirror (repeatable)
  --clips <glob>   only the clips whose name matches (* and ?)
  --fps <n>        resample the clips (default: as baked)
  --no-textures    leave the textures out
  --report         print joint, clip and frame counts
  --validate       load the result back and check it before writing

       charbake skin <skin id> --out <file.glb> [--skins <dir>] [--shared <BakeOutput dir>]
       charbake skin --all [--out <dir>] [--skins <dir>] [--shared <BakeOutput dir>]
  a skin, bound to the joints of the shared skeleton, from `tools/scripts/extract_skins.py`
  --skins <dir>    the extracted skins (default ignored/re/skins)
  --shared <dir>   the Unity bake of the default character (default ignored/unity-bake-output)
  --out <dir>      with --all: where the GLBs go (default ignored/assets/player/skins)";

#[derive(Default)]
struct Options {
    input: PathBuf,
    out: PathBuf,
    clips: Option<String>,
    mirror: Vec<String>,
    fps: Option<f32>,
    no_textures: bool,
    report: bool,
    validate: bool,
}

fn options(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut o = Options::default();
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--out" => o.out = value()?.into(),
            "--clips" => o.clips = Some(value()?),
            "--mirror" => o.mirror.push(value()?),
            "--fps" => {
                let fps: Result<f32, _> = value()?.parse();
                o.fps = Some(
                    fps.ok()
                        .filter(|f| (1.0..=240.0).contains(f))
                        .ok_or("--fps takes a number from 1 to 240")?,
                );
            }
            "--no-textures" => o.no_textures = true,
            "--report" => o.report = true,
            "--validate" => o.validate = true,
            _ if !a.starts_with('-') && o.input.as_os_str().is_empty() => {
                o.input = PathBuf::from(&a)
            }
            _ => return Err(format!("unknown argument {a}\n{USAGE}")),
        }
    }
    if o.input.as_os_str().is_empty() || o.out.as_os_str().is_empty() {
        return Err(USAGE.to_owned());
    }
    Ok(o)
}

/// Adds a mirror image `<name>@mirror` of every clip that matches one of `patterns`. The reflection is its
/// own inverse, so mirroring the copy must give the clip back; a rig that breaks this is refused.
fn mirror_clips(c: &mut Character, patterns: &[String]) -> Result<(), String> {
    let partner = bake::partners(&c.nodes)?;
    let mut added = Vec::new();
    for clip in c
        .clips
        .iter()
        .filter(|k| patterns.iter().any(|p| matches(p, &k.name)))
    {
        let mirrored = clip.mirrored(&c.nodes, &partner, format!("{}@mirror", clip.name));
        let back = mirrored.mirrored(&c.nodes, &partner, clip.name.clone());
        let error = clip.difference(&back);
        if error > 1e-3 {
            return Err(format!("mirroring {:?} twice is off by {error}", clip.name));
        }
        added.push(mirrored);
    }
    if added.is_empty() {
        return Err(format!("--mirror {patterns:?} matches no clip"));
    }
    c.clips.extend(added);
    Ok(())
}

/// `*` matches any run of characters, `?` any one of them.
fn matches(pattern: &str, name: &str) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = (pattern.chars().collect(), name.chars().collect());
    let (mut i, mut j, mut star) = (0, 0, None);
    while j < n.len() {
        if p.get(i) == Some(&'*') {
            star = Some((i, j));
            i += 1;
        } else if p.get(i).is_some_and(|&c| c == '?' || c == n[j]) {
            (i, j) = (i + 1, j + 1);
        } else if let Some((s, from)) = star {
            star = Some((s, from + 1));
            (i, j) = (s + 1, from + 1);
        } else {
            return false;
        }
    }
    p[i..].iter().all(|&c| c == '*')
}

fn report(c: &Character) -> String {
    let skins = || c.meshes.iter().filter_map(|m| m.skin.as_ref());
    let vertices: usize = c.meshes.iter().map(|m| m.positions.len()).sum();
    let triangles: usize = c
        .meshes
        .iter()
        .flat_map(|m| &m.submeshes)
        .map(|s| s.1.len() / 3)
        .sum();
    let mut out = format!(
        "{}: baked by Unity {} at {} fps\nnodes: {}, joints: {}\nmeshes: {} ({} skinned), vertices: {vertices}, triangles: {triangles}\nmaterials: {}, textured: {}\nclips: {}, frames: {}\n",
        c.name,
        c.unity_version,
        c.fps,
        c.nodes.len(),
        skins().map(|s| s.joints.len()).sum::<usize>(),
        c.meshes.len(),
        skins().count(),
        c.materials.len(),
        c.materials.iter().filter(|m| m.texture.is_some()).count(),
        c.clips.len(),
        c.clips.iter().map(|k| k.times.len()).sum::<usize>(),
    );
    for k in &c.clips {
        let length = k.times[k.times.len() - 1] - k.times[0];
        out += &format!("  {}: {} frames, {length:.3} s", k.name, k.times.len());
        if k.looping {
            out += ", loops";
        }
        if k.root_distance() > 0.005 {
            out += &format!(", root motion {:.2} m (not applied)", k.root_distance());
        }
        out += "\n";
    }
    out
}

fn run(o: Options) -> Result<(), String> {
    let mut c = bake::load(&o.input, !o.no_textures, true)?;
    if !o.mirror.is_empty() {
        mirror_clips(&mut c, &o.mirror)?;
    }
    if let Some(pattern) = &o.clips {
        c.clips.retain(|k| matches(pattern, &k.name));
        if c.clips.is_empty() {
            return Err(format!("--clips {pattern:?} matches no clip"));
        }
    }
    if let Some(fps) = o.fps {
        c.clips.iter_mut().for_each(|k| k.resample(fps));
    }
    if o.report {
        print!("{}", report(&c));
    }
    let glb = glb::build(&c, false)?;
    if o.validate {
        println!("{}", glb::check(&glb, c.clips.len())?);
    }
    write(&o.out, &glb)?;
    println!("wrote {} ({} bytes)", o.out.display(), glb.len());
    Ok(())
}

/// Through a temporary file, so a failed write never leaves half a GLB for the client.
fn write(out: &Path, glb: &[u8]) -> Result<(), String> {
    let part = out.with_extension("glb.part");
    out.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&part, glb))
        .and_then(|()| std::fs::rename(&part, out))
        .map_err(|e| format!("{}: {e}", out.display()))
}

#[derive(Default)]
struct SkinOptions {
    id: Option<String>,
    all: bool,
    out: Option<PathBuf>,
    skins: Option<PathBuf>,
    shared: Option<PathBuf>,
}

fn skin_options(mut args: impl Iterator<Item = String>) -> Result<SkinOptions, String> {
    let mut o = SkinOptions::default();
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--all" => o.all = true,
            "--out" => o.out = Some(value()?.into()),
            "--skins" => o.skins = Some(value()?.into()),
            "--shared" => o.shared = Some(value()?.into()),
            _ if !a.starts_with('-') && o.id.is_none() => o.id = Some(a),
            _ => return Err(format!("unknown argument {a}\n{USAGE}")),
        }
    }
    if o.all == o.id.is_some() || (!o.all && o.out.is_none()) {
        return Err(format!("give a skin id and --out, or --all\n{USAGE}"));
    }
    Ok(o)
}

fn run_skin(o: SkinOptions) -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let skins = o.skins.unwrap_or_else(|| root.join("ignored/re/skins"));
    let shared = o
        .shared
        .unwrap_or_else(|| root.join("ignored/unity-bake-output"));
    let ids = match o.id {
        Some(id) => vec![id],
        None => {
            let mut ids: Vec<String> = std::fs::read_dir(&skins)
                .map_err(|e| format!("{}: {e}", skins.display()))?
                .filter_map(Result::ok)
                .filter(|d| d.path().join("character.json").is_file())
                .filter_map(|d| d.file_name().into_string().ok())
                .collect();
            ids.sort();
            ids
        }
    };
    if ids.is_empty() {
        return Err(format!("no skin in {}", skins.display()));
    }
    let out_dir = o
        .out
        .clone()
        .unwrap_or_else(|| root.join("ignored/assets/player/skins"));
    for id in &ids {
        let (glb, line) =
            skin::build(&skins.join(id), &shared).map_err(|e| format!("skin {id}: {e}"))?;
        let out = if o.all {
            out_dir.join(format!("{id}.glb"))
        } else {
            out_dir.clone()
        };
        write(&out, &glb)?;
        println!("{id}: {line}");
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let result = if args.first().map(String::as_str) == Some("skin") {
        skin_options(args.into_iter().skip(1)).and_then(run_skin)
    } else {
        options(args.into_iter()).and_then(run)
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("charbake: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn clip_globs() {
        assert!(matches("*", "swing left") && matches("Aim*@*", "Aiming@Rifle"));
        assert!(matches("*Walk*", "AimedWalkBack") && matches("S?", "SE"));
        assert!(!matches("S?", "S") && !matches("Walk", "WalkForward") && !matches("*x", "Idle"));
    }
}
