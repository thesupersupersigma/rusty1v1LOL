//! The finished files as a zip, to skip the setup on another computer of the player's or after a reinstall:
//! [`save`] writes `data/` and `assets/` of the player folder into one, [`load`] checks one and puts it in place.
//!
//! A zip may come from anywhere, so `load` takes nothing on trust: only the game's own kinds of files below `data/`
//! and `assets/`, no path that leaves the folder, no program, no more than the limits below. Everything is unpacked
//! next to the old files first, which stay as they are unless the whole zip is good.
use crate::run::{fail, replace, Stop};
use crate::{Event, Progress, Saved, FORMAT};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// The zip's own note: which files these are, and how many, so a zip with some missing is told apart.
const NOTE: &str = "rusty1v1-files.ron";
/// Every kind of file the setup makes.
const KINDS: [&str; 10] = [
    "ron",
    "png",
    "glb",
    "ogg",
    "wav",
    "ttf",
    "anim",
    "asset",
    "controller",
    "prefab",
];
/// Many times what the setup makes (about 1,700 files, 380 MB): a zip beyond it is not ours.
const MAX_FILES: usize = 20_000;
const MAX_BYTES: u64 = 4_000_000_000;

#[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Note {
    /// [`FORMAT`] of the files.
    format: u32,
    files: usize,
    bytes: u64,
}

const BROKEN: &str = "That zip is broken or not finished: copy or download it again";
const NOT_OURS: &str =
    "That zip does not hold rusty1v1LOL's game files: choose one made with \"Save as a zip\"";

/// A job's way to say how far it is and to hear that the player cancelled.
pub(crate) struct Job {
    pub tx: Sender<Event>,
    pub cancel: Arc<AtomicBool>,
    pub started: Instant,
    last: Option<Instant>,
}

impl Job {
    pub fn new(tx: Sender<Event>, cancel: Arc<AtomicBool>) -> Self {
        Job {
            tx,
            cancel,
            started: Instant::now(),
            last: None,
        }
    }

    fn at(&mut self, step: &str, fraction: f32) -> Result<(), Stop> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(Stop::Cancelled);
        }
        if self
            .last
            .is_some_and(|l| l.elapsed() < Duration::from_millis(100))
        {
            return Ok(());
        }
        self.last = Some(Instant::now());
        let elapsed = self.started.elapsed();
        let remaining = (fraction > 0.05).then(|| elapsed.mul_f32((1.0 - fraction) / fraction));
        let _ = self.tx.send(Event::Progress(Progress {
            fraction,
            step: step.into(),
            elapsed,
            remaining,
        }));
        Ok(())
    }

    /// Copies all of `from`, `done` of `total` bytes into the job so far. Stops when there is more than `limit`.
    fn copy(
        &mut self,
        step: &str,
        from: &mut impl Read,
        to: &mut impl Write,
        limit: u64,
        done: &mut u64,
        total: u64,
    ) -> Result<(), Stop> {
        let mut buffer = vec![0; 1 << 18];
        let mut copied = 0u64;
        loop {
            self.at(step, (*done as f64 / total.max(1) as f64).min(1.0) as f32)?;
            // The zip crate checks each file's CRC at its end: a damaged one is an error here.
            let n = from
                .read(&mut buffer)
                .map_err(|e| fail(BROKEN, e.to_string()))?;
            if n == 0 {
                return if copied == limit {
                    Ok(())
                } else {
                    Err(fail(BROKEN, format!("{copied} bytes, expected {limit}")))
                };
            }
            copied += n as u64;
            if copied > limit {
                return Err(fail(BROKEN, format!("more than {limit} bytes")));
            }
            to.write_all(&buffer[..n])
                .map_err(|e| fail(CANNOT_WRITE, e.to_string()))?;
            *done += n as u64;
        }
    }
}

const CANNOT_WRITE: &str = "Could not write the files: check the free disk space and try again";

/// One part of a path that is a plain file or folder name on every system.
fn plain(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    !part.is_empty()
        && !device
        && !part.ends_with(['.', ' '])
        && !part.contains(['<', '>', ':', '"', '|', '?', '*', '\\', '/'])
        && !part.contains(char::is_control)
}

/// What systems add to a zip or a folder by themselves.
fn junk(name: &str) -> bool {
    name.split('/').any(|p| {
        p == "__MACOSX"
            || p == ".DS_Store"
            || p.eq_ignore_ascii_case("thumbs.db")
            || p.eq_ignore_ascii_case("desktop.ini")
    })
}

/// Where the file `name` (with `/`, inside the zip's `prefix`) goes below the player folder; `None`: not a file of
/// the game's, so the zip is refused.
fn place(name: &str, prefix: &str) -> Option<PathBuf> {
    let parts: Vec<&str> = name.strip_prefix(prefix)?.split('/').collect();
    let kind = parts.last()?.rsplit_once('.')?.1.to_ascii_lowercase();
    let ok = parts.len() >= 2
        && matches!(parts[0], "data" | "assets")
        && parts.iter().all(|p| plain(p))
        && KINDS.contains(&kind.as_str());
    ok.then(|| parts.iter().collect())
}

/// Every file below `dir/top`, as `top/...` with `/`, sorted.
fn files(dir: &Path, top: &str, out: &mut Vec<(String, u64)>) -> std::io::Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir.join(top))?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = format!("{top}/{}", e.file_name().to_string_lossy());
        let kind = e.file_type()?;
        if kind.is_dir() {
            files(dir, &name, out)?;
        } else if kind.is_file() && place(&name, "").is_some() {
            out.push((name, e.metadata()?.len()));
        }
    }
    Ok(())
}

/// Writes the finished files of the player folder `dir` into the zip `to` (replaced only once it is complete).
pub(crate) fn save(dir: &Path, to: &Path, job: &mut Job) -> Result<(), Stop> {
    let step = "Saving your game files as a zip";
    if !crate::ready(dir, true) {
        return Err(fail(
            "There are no finished game files to save yet: press Set up first",
            dir.display().to_string(),
        ));
    }
    let mut list = Vec::new();
    for top in ["data", "assets"] {
        files(dir, top, &mut list)
            .map_err(|e| fail("Your game files could not be read", e.to_string()))?;
    }
    let total: u64 = list.iter().map(|f| f.1).sum();
    let mut part = to.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let result = (|| {
        let write = |e: std::io::Error| fail(CANNOT_WRITE, e.to_string());
        let zipped = |e: zip::result::ZipError| fail(CANNOT_WRITE, e.to_string());
        let file = std::fs::File::create(&part).map_err(write)?;
        let mut zip = ZipWriter::new(std::io::BufWriter::new(file));
        let small = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        // Compressed already.
        let as_is = small.compression_method(CompressionMethod::Stored);
        let note = Note {
            format: FORMAT,
            files: list.len(),
            bytes: total,
        };
        let note = ron::to_string(&note).map_err(|e| fail(CANNOT_WRITE, e.to_string()))?;
        zip.start_file(NOTE, small).map_err(zipped)?;
        zip.write_all(note.as_bytes()).map_err(write)?;
        let mut done = 0;
        for (name, bytes) in &list {
            let packed = name.ends_with(".png") || name.ends_with(".ogg");
            zip.start_file(name.as_str(), if packed { as_is } else { small })
                .map_err(zipped)?;
            let mut from = std::fs::File::open(dir.join(name))
                .map_err(|e| fail("Your game files could not be read", format!("{name}: {e}")))?;
            job.copy(step, &mut from, &mut zip, *bytes, &mut done, total)?;
        }
        let mut out = zip.finish().map_err(zipped)?;
        out.flush().map_err(write)?;
        drop(out);
        std::fs::rename(&part, to).map_err(write)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// Checks the zip `from` and puts its files into the player folder `dir`, for the player's 1v1.LOL in `game`.
pub(crate) fn load(from: &Path, dir: &Path, game: &Path, job: &mut Job) -> Result<(), Stop> {
    let temp = dir.join("zip-temp");
    let _ = std::fs::remove_dir_all(&temp);
    let result = unpack(from, dir, &temp, job).and_then(|()| {
        for top in ["data", "assets"] {
            replace(&temp.join(top), &dir.join(top)).map_err(|e| fail(CANNOT_WRITE, e))?;
        }
        Saved {
            game: Some(game.to_path_buf()),
            format: Some(FORMAT),
        }
        .save(dir)
        .map_err(|e| fail(CANNOT_WRITE, e.to_string()))
    });
    let _ = std::fs::remove_dir_all(&temp);
    result
}

fn unpack(from: &Path, dir: &Path, temp: &Path, job: &mut Job) -> Result<(), Stop> {
    let broken = |e: zip::result::ZipError| fail(BROKEN, e.to_string());
    job.at("Checking the zip", 0.0)?;
    let file = std::fs::File::open(from).map_err(|e| {
        fail(
            "That zip could not be opened",
            format!("{}: {e}", from.display()),
        )
    })?;
    let mut zip = ZipArchive::new(std::io::BufReader::new(file)).map_err(broken)?;

    // The whole list first: one wrong name and nothing is unpacked.
    let mut entries = Vec::new();
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(broken)?;
        // Some Windows programs write `\`.
        let name = f.name().map_err(broken)?.replace('\\', "/");
        if f.is_dir() || name.ends_with('/') || junk(&name) {
            continue;
        }
        if f.is_symlink() {
            return Err(foreign(&name));
        }
        entries.push((i, name, f.size()));
    }
    // The files may be in a folder of their own, as when a folder was zipped.
    let prefix = entries
        .iter()
        .filter_map(|(_, n, _)| n.strip_suffix("data/modes.ron"))
        .filter(|p| p.is_empty() || p.ends_with('/'))
        .min_by_key(|p| p.len())
        .ok_or_else(|| fail(NOT_OURS, "no data/modes.ron"))?
        .to_owned();
    let (mut note, mut saved) = (None, None);
    let mut list = Vec::new();
    for (i, name, size) in entries {
        let inside = name.strip_prefix(&prefix);
        if inside == Some(NOTE) || inside == Some("setup.ron") {
            let mut text = String::new();
            let f = zip.by_index(i).map_err(broken)?;
            f.take(64 << 10)
                .read_to_string(&mut text)
                .map_err(|e| fail(BROKEN, e.to_string()))?;
            if inside == Some(NOTE) {
                note = ron::from_str::<Note>(&text).ok();
            } else {
                // A player folder zipped by hand.
                saved = ron::from_str::<Saved>(&text).ok().and_then(|s| s.format);
            }
            continue;
        }
        let at = place(&name, &prefix).ok_or_else(|| foreign(&name))?;
        list.push((i, at, size));
    }
    let total: u64 = list.iter().fold(0, |t, f| t.saturating_add(f.2));
    if list.len() > MAX_FILES || total > MAX_BYTES {
        return Err(fail(
            NOT_OURS,
            format!("{} files, {total} bytes", list.len()),
        ));
    }
    match note.as_ref().map(|n| n.format).or(saved) {
        Some(FORMAT) => {}
        Some(other) => return Err(fail(
            "That zip was made by another version of rusty1v1LOL: save it again with this version",
            format!("format {other}, needs {FORMAT}"),
        )),
        None => return Err(fail(NOT_OURS, format!("no {NOTE}"))),
    }
    let whole = note.is_none_or(|n| n.files == list.len() && n.bytes == total);
    let art = list.iter().any(|f| f.1 == Path::new("assets/manifest.ron"));
    if !whole || !art {
        return Err(fail(BROKEN, "files are missing"));
    }
    std::fs::create_dir_all(temp).map_err(|e| fail(CANNOT_WRITE, e.to_string()))?;
    let needed = total + 100_000_000;
    if let Ok(free) = fs4::available_space(dir) {
        if free < needed {
            return Err(fail(
                &format!(
                    "Not enough disk space: free {} MB and try again",
                    (needed - free).div_ceil(1_000_000)
                ),
                format!("needed {needed}, free {free}"),
            ));
        }
    }
    let mut done = 0;
    for (i, at, size) in list {
        let to = temp.join(at);
        let write = |e: std::io::Error| fail(CANNOT_WRITE, format!("{}: {e}", to.display()));
        std::fs::create_dir_all(to.parent().unwrap_or(temp)).map_err(write)?;
        // New: two entries that are one file here (`a.ron`, `A.ron`) are not our zip.
        let mut out = std::fs::File::create_new(&to).map_err(write)?;
        let mut f = zip.by_index(i).map_err(broken)?;
        job.copy(
            "Unpacking the zip",
            &mut f,
            &mut out,
            size,
            &mut done,
            total,
        )?;
    }
    Ok(())
}

fn foreign(name: &str) -> Stop {
    fail(
        &format!(
            "Nothing was unpacked: that zip holds something that is not one of the game's files ({name}). Only use zips you made yourself"
        ),
        name,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rusty1v1-setup-zip-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn job() -> Job {
        Job::new(
            std::sync::mpsc::channel().0,
            Arc::new(AtomicBool::new(false)),
        )
    }

    /// A player folder with finished files, `mark` in one of them.
    fn player(dir: &Path, mark: &str) {
        for (name, text) in [
            ("data/modes.ron", "()"),
            ("data/maps/box.ron", mark),
            ("assets/manifest.ron", "[]"),
            ("assets/ui/Some Name (1).png", "png"),
            ("assets/player/anims/idle_0.anim", "anim"),
        ] {
            let at = dir.join(name);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
        Saved {
            game: Some("old".into()),
            format: Some(FORMAT),
        }
        .save(dir)
        .unwrap();
    }

    fn zip_of(at: &Path, files: &[(&str, &str)]) {
        let mut z = ZipWriter::new(std::fs::File::create(at).unwrap());
        for (name, text) in files {
            z.start_file(*name, SimpleFileOptions::default()).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    fn plain_of(r: Result<(), Stop>) -> String {
        match r {
            Err(Stop::Failed(f)) => f.plain,
            Err(Stop::Cancelled) => "cancelled".into(),
            Ok(()) => "ok".into(),
        }
    }

    const GOOD: [(&str, &str); 3] = [
        ("setup.ron", "(game: None, format: Some(1))"),
        ("data/modes.ron", "()"),
        ("assets/manifest.ron", "[]"),
    ];

    #[test]
    fn saved_and_loaded_again() {
        let t = temp("round");
        let (a, b) = (t.join("a"), t.join("b"));
        player(&a, "from a");
        // What is not a file of the game's stays out of the zip.
        std::fs::write(a.join("data/notes.txt"), "mine").unwrap();
        let zip = t.join("files.zip");
        assert_eq!(plain_of(save(&a, &zip, &mut job())), "ok");
        assert!(!t.join("files.zip.part").exists());
        player(&b, "from b");
        std::fs::write(b.join("data/old.ron"), "()").unwrap();
        assert_eq!(
            plain_of(load(&zip, &b, Path::new("/game"), &mut job())),
            "ok"
        );
        assert!(crate::ready(&b, true));
        assert_eq!(Saved::load(&b).game, Some("/game".into()));
        let read = |p: &str| std::fs::read_to_string(b.join(p)).unwrap();
        assert_eq!(read("data/maps/box.ron"), "from a");
        assert_eq!(read("assets/ui/Some Name (1).png"), "png");
        assert!(
            !b.join("data/old.ron").exists(),
            "the old files are replaced, not mixed"
        );
        assert!(!b.join("zip-temp").exists());
        // Into a folder with nothing there yet.
        let c = t.join("c/rusty1v1LOL");
        assert_eq!(
            plain_of(load(&zip, &c, Path::new("/game"), &mut job())),
            "ok"
        );
        assert!(crate::ready(&c, true));
        std::fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn a_folder_zipped_by_hand() {
        let t = temp("hand");
        let zip = t.join("z.zip");
        zip_of(
            &zip,
            &[
                ("rusty1v1LOL\\setup.ron", GOOD[0].1),
                ("rusty1v1LOL\\data\\modes.ron", "()"),
                ("rusty1v1LOL/assets/manifest.ron", "[]"),
                ("rusty1v1LOL/assets/ui/Thumbs.db", "x"),
                ("__MACOSX/rusty1v1LOL/data/._modes.ron", "x"),
            ],
        );
        let to = t.join("p");
        assert_eq!(plain_of(load(&zip, &to, Path::new("/g"), &mut job())), "ok");
        assert!(crate::ready(&to, true) && !to.join("assets/ui").exists());
        std::fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn a_bad_zip_changes_nothing() {
        let t = temp("bad");
        let (zip, to) = (t.join("z.zip"), t.join("p"));
        player(&to, "mine");
        let check = |files: &[(&str, &str)], says: &str| {
            zip_of(&zip, files);
            let got = plain_of(load(&zip, &to, Path::new("/g"), &mut job()));
            assert!(got.contains(says), "{files:?}: {got}");
            let mine = std::fs::read_to_string(to.join("data/maps/box.ron")).unwrap();
            assert_eq!(mine, "mine", "{files:?}");
            assert!(!to.join("zip-temp").exists() && crate::ready(&to, true));
            assert_eq!(Saved::load(&to).game, Some("old".into()));
        };
        for name in [
            "rusty1v1.exe",
            "data/run.bat",
            "data/no_kind",
            "assets/ui/a.png.exe",
            "../data/x.ron",
            "data/../../x.ron",
            "data/../x.ron",
            "/data/x.ron",
            "C:/data/x.ron",
            "data/C:/x.ron",
            "data/x.ron:hidden.ron",
            "data/con.ron",
            "data/x .ron/y.ron ",
            "data//x.ron",
            "..\\x.ron",
            "other/x.ron",
        ] {
            check(&[GOOD[0], GOOD[1], GOOD[2], (name, "x")], "not one of");
        }
        check(&[("readme.txt", "hi")], "does not hold");
        check(&GOOD[1..], "does not hold");
        check(&GOOD[..2], "broken");
        let other = ("setup.ron", "(game: None, format: Some(999))");
        check(&[other, GOOD[1], GOOD[2]], "another version");
        let note = (NOTE, "(format: 1, files: 9, bytes: 4)");
        check(&[note, GOOD[1], GOOD[2]], "broken");
        #[cfg(windows)]
        check(
            &[GOOD[0], GOOD[1], GOOD[2], ("data/MODES.ron", "x")],
            "Could not write",
        );

        // Not a zip, half a zip, a zip with a flipped byte.
        std::fs::write(&zip, "hello").unwrap();
        assert!(plain_of(load(&zip, &to, Path::new("/g"), &mut job())).contains("broken"));
        assert_eq!(plain_of(save(&to, &zip, &mut job())), "ok");
        let whole = std::fs::read(&zip).unwrap();
        std::fs::write(&zip, &whole[..whole.len() / 2]).unwrap();
        assert!(plain_of(load(&zip, &to, Path::new("/g"), &mut job())).contains("broken"));
        let mut flipped = whole.clone();
        let at = whole.windows(3).position(|w| w == b"png").unwrap();
        // The first "png" is the name's end, its content follows.
        let at = at
            + 3
            + whole[at + 3..]
                .windows(3)
                .position(|w| w == b"png")
                .unwrap();
        flipped[at] ^= 1;
        std::fs::write(&zip, flipped).unwrap();
        assert!(plain_of(load(&zip, &to, Path::new("/g"), &mut job())).contains("broken"));
        assert!(crate::ready(&to, true));
        assert_eq!(
            std::fs::read_to_string(to.join("data/maps/box.ron")).unwrap(),
            "mine"
        );
        std::fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn nothing_to_save_and_cancel() {
        let t = temp("cancel");
        let zip = t.join("z.zip");
        assert!(plain_of(save(&t, &zip, &mut job())).contains("no finished"));
        let p = t.join("p");
        player(&p, "mine");
        std::fs::write(&zip, "an older zip").unwrap();
        let mut stopped = job();
        stopped.cancel.store(true, Ordering::Relaxed);
        assert_eq!(plain_of(save(&p, &zip, &mut stopped)), "cancelled");
        assert_eq!(std::fs::read_to_string(&zip).unwrap(), "an older zip");
        assert!(!t.join("z.zip.part").exists());
        assert_eq!(plain_of(save(&p, &zip, &mut job())), "ok");
        assert_eq!(
            plain_of(load(&zip, &p, Path::new("/g"), &mut stopped)),
            "cancelled"
        );
        assert!(crate::ready(&p, true) && !p.join("zip-temp").exists());
        std::fs::remove_dir_all(&t).unwrap();
    }
}
