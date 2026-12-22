//! The setup's steps (what `tools/gen_data.py` did), run from a work folder laid out like the repository, so the
//! scripts' `ROOT` is the work folder: `tools/scripts/`, `ignored/1v1.LOL` (a link to the game), `ignored/ripped/`,
//! `ignored/re/`, `ignored/assets/`, `data/original` (a link to the data folder).
use crate::pins::{Kind, Pin};
use crate::{fetch, Event, Failure, Options, Progress, Saved};
use std::collections::VecDeque;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Where the export lands: the name of the first export, which every script reads.
const EXPORT: &str =
    "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets";
const DATA: &str = "ignored/1v1.LOL/1v1_LOL_Data";
const BAKE: &str = "ignored/unity-bake-output";
const SCENE_CLASSES: &str = "GameManager,Map,LOLBallManager,GameScoreManager,PickupableManager,ClashModeManager,\
ZoneCircle,BotsManager,Node,DiveStateTrigger,WeaponPickupRandomizer,Graph,SupplyCrate,NodePath,WeaponPickup,\
MovingPlatform,LOLBallGoal,LOLBallFieldBall,BallManager,PumpkinBallGameManager,ZombiesModeManager,BotController,\
TutorialManager";
const TABLES: [&str; 19] = [
    "player_params",
    "player_layers",
    "player_rewired",
    "player_prefab_dump",
    "player_hit_colliders",
    "combat_weapons",
    "combat_armor",
    "combat_abilities",
    "building_prefab_dump",
    "building_tables",
    "building_edit_tables",
    "building_intersection_points",
    "building_nonbuildable_boxes",
    "building_weapon_damage",
    "extract_animator_graph",
    "extract_weapon_grips",
    "extract_avatar_masks",
    "extract_clip_speeds",
    "extract_skins",
];
const ART: [&str; 12] = [
    "select_assets",
    "map_assets",
    "zone_assets",
    "ui_assets",
    "extract_locker_art",
    "ability_assets",
    "building_fx_assets",
    "skin_fx_assets",
    "weapon_fx_assets",
    "ui_particle_assets",
    "special_weapon_assets",
    "render_assets",
];
const SOUNDS: [&str; 2] = ["audio_assets", "audio20_assets"];
/// Download speed assumed for the estimate (bytes per minute: 2 MB/s).
const DOWNLOAD_PER_MINUTE: f32 = 120e6;
const GB: u64 = 1_000_000_000;

/// A step: its marker's name, its name in plain words, the minutes it took on the slow test machine
/// (docs/port/datapack.md, Task 24 and Task 28) and the disk space it adds.
pub struct Step {
    pub id: &'static str,
    pub name: &'static str,
    pub minutes: f32,
    pub bytes: u64,
}

/// The steps of a setup: with `art` the client's, else a server's (data only).
pub fn steps(pins: &[Pin], art: bool) -> Vec<Step> {
    let download: u64 = pins.iter().map(|p| p.bytes).sum();
    let mut v = vec![
        // The archives, then the unpacked tools: AssetRipper 0.7 GB, Python with the packages 0.2 GB, .NET 0.1 GB.
        Step {
            id: "tools",
            name: "Downloading the tools",
            minutes: download as f32 / DOWNLOAD_PER_MINUTE + 0.5,
            bytes: download + GB,
        },
        Step {
            id: "export",
            name: "Reading the game's files",
            minutes: 25.0,
            bytes: 5_700_000_000,
        },
        Step {
            id: "code",
            name: "Reading the game's code",
            minutes: 1.5,
            bytes: 20_000_000,
        },
        Step {
            id: "bake",
            name: "Working out the animations",
            minutes: 0.5,
            bytes: 35_000_000,
        },
        Step {
            id: "tables",
            name: "Reading the game's numbers",
            minutes: 11.0,
            bytes: 250_000_000,
        },
        Step {
            id: "data",
            name: "Writing the game data",
            minutes: 2.0,
            bytes: 30_000_000,
        },
    ];
    if art {
        v.push(Step {
            id: "art",
            name: "Making the art",
            minutes: 5.0,
            bytes: 330_000_000,
        });
        v.push(Step {
            id: "sounds",
            name: "Converting sounds",
            minutes: 4.0,
            bytes: 30_000_000,
        });
    }
    v.push(Step {
        id: "finish",
        name: "Cleaning up",
        minutes: 0.5,
        bytes: 0,
    });
    v
}

/// This computer's downloads, or why the setup cannot run here.
pub fn pins() -> Result<&'static [Pin], String> {
    let key = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "linux-x64",
        ("macos", "x86_64") => "macos-x64",
        ("macos", "aarch64") => "macos-arm64",
        // Windows on ARM runs the x64 tools (emulated): not every package has an ARM build.
        ("windows", "x86_64" | "aarch64") => "windows-x64",
        ("linux", "aarch64") => return Err(
            "The setup does not run on Linux on ARM yet (one of its tools has no build for it): \
                make the game's files on a Windows, macOS or Linux PC and copy them here."
                .into(),
        ),
        (os, cpu) => return Err(format!("The setup does not run on {os} on {cpu}.")),
    };
    Ok(crate::pins::PINS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, p)| *p)
        .unwrap_or(&[]))
}

/// A developer's run (`tools/gen-data.sh`): the repository is the work folder, data and art stay where they are.
pub struct Dev {
    pub bake: Option<PathBuf>,
}

enum Stop {
    Cancelled,
    Failed(Failure),
}

fn fail(plain: &str, details: impl Into<String>) -> Stop {
    Stop::Failed(Failure {
        plain: plain.into(),
        details: details.into(),
    })
}

const FAILED_STEP: &str =
    "The setup stopped: press Try again. If it stops again, send the details to the developers";

pub struct Runner {
    o: Options,
    dev: Option<Dev>,
    tx: Sender<Event>,
    cancel: Arc<AtomicBool>,
    /// The work folder as the tools see it (on Windows a drive letter of its own: see `ShortRoot`).
    root: PathBuf,
    /// Downloaded tools and the step markers.
    tools: PathBuf,
    pins: &'static [Pin],
    plan: Vec<Step>,
    total: f32,
    done: f32,
    /// The fraction when this run began (after the steps a run before finished), for the time left.
    first: Option<f32>,
    current: usize,
    started: Instant,
    last_emit: Instant,
    command: String,
    tail: VecDeque<String>,
}

impl Runner {
    pub fn new(o: Options, dev: Option<Dev>, tx: Sender<Event>, cancel: Arc<AtomicBool>) -> Runner {
        let pins = pins().unwrap_or(&[]);
        let plan = steps(pins, o.assets.is_some());
        let tools = if dev.is_some() {
            o.work.join("target/setup-tools")
        } else {
            o.work.join("tools")
        };
        Runner {
            root: o.work.clone(),
            tools,
            o,
            dev,
            tx,
            cancel,
            pins,
            total: plan.iter().map(|s| s.minutes).sum(),
            plan,
            done: 0.0,
            first: None,
            current: 0,
            started: Instant::now(),
            last_emit: Instant::now(),
            command: String::new(),
            tail: VecDeque::new(),
        }
    }

    pub fn run(mut self) -> Event {
        match self.all() {
            Ok(()) => Event::Done,
            Err(Stop::Cancelled) => Event::Cancelled,
            Err(Stop::Failed(f)) => Event::Failed(f),
        }
    }

    fn all(&mut self) -> Result<(), Stop> {
        pins().map_err(|e| fail(&e, ""))?;
        std::fs::create_dir_all(&self.o.work)
            .map_err(|e| fail(&cannot_write(&self.o.work), e.to_string()))?;
        let short = ShortRoot::new(&self.o.work);
        if let Some(r) = &short.0 {
            self.root = r.clone();
        }
        let done_dir = self.tools.join("done");
        std::fs::create_dir_all(&done_dir)
            .map_err(|e| fail(&cannot_write(&self.tools), e.to_string()))?;
        // A run for another game folder (or a fresh one) starts over; the downloaded tools stay (they are pinned).
        let game = std::fs::canonicalize(&self.o.game).unwrap_or_else(|_| self.o.game.clone());
        let marker_game = std::fs::read_to_string(done_dir.join("game")).ok();
        if self.o.fresh || marker_game.as_deref() != Some(&*game.to_string_lossy()) {
            let _ = std::fs::remove_dir_all(&done_dir);
            std::fs::create_dir_all(&done_dir)
                .map_err(|e| fail(&cannot_write(&self.tools), e.to_string()))?;
            if self.o.fresh || self.dev.is_none() {
                let _ = std::fs::remove_dir_all(self.o.work.join("ignored/ripped"));
                let _ = std::fs::remove_dir_all(self.o.work.join("ignored/decompiled"));
            }
            let _ = std::fs::write(done_dir.join("game"), game.to_string_lossy().as_bytes());
        }
        self.disk_check(&done_dir)?;
        self.prepare()?;
        // What a run before finished (a developer's run repeats the tables, the data and the art, whose scripts
        // change; never the slow two). After the first step that runs, every later one runs too.
        let mut skip = vec![false; self.plan.len()];
        for (i, step) in self.plan.iter().enumerate().skip(1) {
            let resumable = self.dev.is_none() || matches!(step.id, "export" | "code");
            skip[i] = resumable
                && (i == 1 || skip[i - 1])
                && self.finished(step.id, &done_dir.join(step.id));
        }
        self.done = self
            .plan
            .iter()
            .zip(&skip)
            .filter(|(_, s)| **s)
            .map(|(s, _)| s.minutes)
            .sum();
        self.first = Some(self.done / self.total);
        for i in 0..self.plan.len() {
            if skip[i] {
                continue;
            }
            self.current = i;
            let id = self.plan[i].id;
            let marker = done_dir.join(id);
            let _ = std::fs::remove_file(&marker);
            self.emit(0.0, true);
            match id {
                // Always: each tool is only downloaded again when its pin changed.
                "tools" => self.download_tools()?,
                "export" => self.export()?,
                "code" => self.code()?,
                "bake" => self.bake()?,
                "tables" => self.tables()?,
                "data" => self.data()?,
                "art" => self.art()?,
                "sounds" => self.scripts(&SOUNDS, &[])?,
                _ => self.finish()?,
            }
            if id != "finish" {
                let _ = std::fs::write(&marker, b"");
            }
            self.done += self.plan[i].minutes;
        }
        self.emit(1.0, true);
        Ok(())
    }

    /// A marker says a step finished; a developer's export and decompiled code from before markers count too.
    fn finished(&self, id: &str, marker: &Path) -> bool {
        marker.is_file()
            || (self.dev.is_some()
                && match id {
                    "export" => {
                        self.root.join(EXPORT).is_dir()
                            && self.root.join("ignored/ripped/primary").is_dir()
                    }
                    "code" => self
                        .root
                        .join("ignored/decompiled/1v1/CameraManager.cs")
                        .is_file(),
                    _ => false,
                })
    }

    fn disk_check(&self, done_dir: &Path) -> Result<(), Stop> {
        let needed: u64 = self
            .plan
            .iter()
            .filter(|s| !done_dir.join(s.id).is_file())
            .map(|s| s.bytes)
            .sum();
        let mut at = self.o.work.as_path();
        while !at.exists() {
            at = at.parent().unwrap_or(Path::new("."));
        }
        let Ok(free) = fs4::available_space(at) else {
            return Ok(());
        };
        if free >= needed {
            return Ok(());
        }
        let more = (needed - free).div_ceil(GB).max(1);
        let place = match self.o.work.components().next() {
            Some(std::path::Component::Prefix(p)) => {
                format!("drive {}", p.as_os_str().to_string_lossy())
            }
            _ => format!("the disk of {}", at.display()),
        };
        Err(fail(
            &format!("Not enough disk space: free {more} GB on {place} and press Try again"),
            format!(
                "needed {:.1} GB in {}, free {:.1} GB",
                needed as f64 / 1e9,
                self.o.work.display(),
                free as f64 / 1e9
            ),
        ))
    }

    /// The scripts (a player's: from the package), the link to the game and, for the art, to the data.
    fn prepare(&mut self) -> Result<(), Stop> {
        let root = self.root.clone();
        if self.dev.is_none() {
            let shipped = shipped()?.join("setup/scripts");
            let scripts = root.join("tools/scripts");
            std::fs::create_dir_all(&scripts)
                .map_err(|e| fail(&cannot_write(&self.o.work), e.to_string()))?;
            for f in std::fs::read_dir(&shipped).map_err(|e| missing(&shipped, e))? {
                let f = f.map_err(|e| missing(&shipped, e))?.path();
                if f.extension().is_some_and(|e| e == "py") {
                    std::fs::copy(&f, scripts.join(f.file_name().unwrap_or_default()))
                        .map_err(|e| fail(&cannot_write(&self.o.work), e.to_string()))?;
                }
            }
            link(&self.o.game, &root.join("ignored/1v1.LOL"), true)?;
            std::fs::create_dir_all(&self.o.data)
                .map_err(|e| fail(&cannot_write(&self.o.data), e.to_string()))?;
            link(&self.o.data, &root.join("data/original"), true)?;
        } else {
            link(&self.o.game, &root.join("ignored/1v1.LOL"), false)?;
            if let Some(bake) = self.dev.as_ref().and_then(|d| d.bake.clone()) {
                if !bake.join("character.json").is_file() {
                    return Err(fail(
                        "--bake: no character.json in that folder",
                        bake.display().to_string(),
                    ));
                }
                link(&bake, &root.join(BAKE), false)?;
            }
        }
        if !root.join(DATA).join("Managed/1v1.dll").is_file() {
            return Err(fail(
                "1v1.LOL was not found in that folder: pick the folder that holds 1v1_LOL.exe",
                self.o.game.display().to_string(),
            ));
        }
        Ok(())
    }

    fn python(&self) -> PathBuf {
        let p = self.tools.join("python");
        if cfg!(windows) {
            p.join("python.exe")
        } else {
            p.join("bin/python3")
        }
    }

    fn download_tools(&mut self) -> Result<(), Stop> {
        let downloads = self.tools.join("downloads");
        std::fs::create_dir_all(&downloads)
            .map_err(|e| fail(&cannot_write(&self.tools), e.to_string()))?;
        // A developer builds the .NET programs with the SDK and runs them with it.
        let wanted: Vec<&Pin> = self
            .pins
            .iter()
            .filter(|p| !(self.dev.is_some() && p.kind == Kind::Dotnet))
            .collect();
        let total: u64 = wanted.iter().map(|p| p.bytes).sum();
        let mut so_far = 0u64;
        // Python first: it unpacks the .tar.xz and .zip archives of the others.
        for kind in [Kind::Python, Kind::Dotnet, Kind::AssetRipper, Kind::Package] {
            let pins: Vec<&&Pin> = wanted.iter().filter(|p| p.kind == kind).collect();
            if pins.is_empty() {
                continue;
            }
            let ok = self.tools.join(format!("{kind:?}.ok"));
            let shas: String = pins.iter().map(|p| p.sha256).collect::<Vec<_>>().join("\n");
            if std::fs::read_to_string(&ok).is_ok_and(|s| s == shas) {
                so_far += pins.iter().map(|p| p.bytes).sum::<u64>();
                continue;
            }
            let mut files = Vec::new();
            for pin in &pins {
                let name = file_name(pin.url);
                let file = downloads.join(&name);
                self.line(format!("downloading {}", pin.url));
                self.command = format!("GET {}", pin.url);
                let cancel = self.cancel.clone();
                let start = so_far;
                let mut emit = |n: u64| self.emit((start + n) as f32 / total.max(1) as f32, false);
                if !file.is_file()
                    || std::fs::metadata(&file).map(|m| m.len()).ok() != Some(pin.bytes)
                {
                    fetch::download(pin.url, pin.sha256, &file, &cancel, &mut emit).map_err(|e| {
                        if self.cancel.load(Ordering::Relaxed) {
                            Stop::Cancelled
                        } else if e.contains("SHA-256") {
                            fail("A downloaded tool was not the file expected, so it was not used: press Try again later", e)
                        } else {
                            fail("Could not download the tools: check the internet connection and press Try again", e)
                        }
                    })?;
                }
                so_far += pin.bytes;
                files.push(file);
            }
            match kind {
                Kind::Python => {
                    let dir = self.tools.join("python");
                    let _ = std::fs::remove_dir_all(&dir);
                    fetch::untar_gz(&files[0], &self.tools).map_err(|e| fail(FAILED_STEP, e))?;
                }
                Kind::Dotnet | Kind::AssetRipper => {
                    let dir = if kind == Kind::Dotnet {
                        self.tools.join("dotnet")
                    } else {
                        self.asset_ripper_dir()
                    };
                    let _ = std::fs::remove_dir_all(&dir);
                    let mut c = Command::new(self.python());
                    c.args(["-E", "-s", "-B", "-c", UNPACK])
                        .arg(&files[0])
                        .arg(&dir);
                    self.process(c, None)?;
                }
                Kind::Package => {
                    // The wheels, then what has none (tpk_ar), built with the setuptools just installed.
                    let (wheels, sources): (Vec<&PathBuf>, Vec<&PathBuf>) = files
                        .iter()
                        .partition(|f| f.extension().is_some_and(|e| e == "whl"));
                    for list in [wheels, sources] {
                        let mut c = Command::new(self.python());
                        c.args([
                            "-E",
                            "-s",
                            "-B",
                            "-m",
                            "pip",
                            "install",
                            "--no-index",
                            "--no-deps",
                            "--no-build-isolation",
                        ])
                        .args([
                            "--disable-pip-version-check",
                            "--no-warn-script-location",
                            "--no-cache-dir",
                        ])
                        .args(list);
                        self.process(c, None)?;
                    }
                    let mut c = Command::new(self.python());
                    c.args([
                        "-E",
                        "-s",
                        "-B",
                        "-m",
                        "pip",
                        "check",
                        "--disable-pip-version-check",
                    ]);
                    self.process(c, None)?;
                }
            }
            for f in &files {
                let _ = std::fs::remove_file(f);
            }
            let _ = std::fs::write(&ok, shas);
        }
        Ok(())
    }

    fn asset_ripper_dir(&self) -> PathBuf {
        let pin = self
            .pins
            .iter()
            .find(|p| p.kind == Kind::AssetRipper)
            .map_or("", |p| p.url);
        let name = file_name(pin);
        self.root
            .join("tools")
            .join(name.split('.').next().unwrap_or("AssetRipper"))
    }

    fn export(&mut self) -> Result<(), Stop> {
        let exe = self.asset_ripper_dir().join(if cfg!(windows) {
            "AssetRipper.GUI.Free.exe"
        } else {
            "AssetRipper.GUI.Free"
        });
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755));
        }
        let mut c = self.py("export_game.py", &[DATA, "ignored/ripped"]);
        c.env("ASSETRIPPER", &exe);
        self.process(c, Some(25.0 * 60.0)).map_err(|e| match e {
            Stop::Failed(f) => Stop::Failed(Failure {
                plain: "The game's files could not be read: check that 1v1.LOL is fully installed (Steam: \
                    Properties, Installed Files, Verify integrity) and press Try again"
                    .into(),
                details: f.details,
            }),
            s => s,
        })
    }

    fn code(&mut self) -> Result<(), Stop> {
        let root = self.root.clone();
        let managed = root.join(DATA).join("Managed");
        let _ = std::fs::remove_dir_all(root.join("ignored/decompiled"));
        for f in [
            "modes/scene_components",
            "player",
            "combat",
            "building",
            "character",
            "skins",
            "ui",
            "render",
        ] {
            std::fs::create_dir_all(root.join("ignored/re").join(f))
                .map_err(|e| fail(&cannot_write(&self.o.work), e.to_string()))?;
        }
        let mut c = self.dotnet("decompile")?;
        c.arg(&managed).arg(root.join("ignored/decompiled"));
        c.args([
            "1v1",
            "1v1.DevSettings",
            "Assembly-CSharp",
            "Assembly-CSharp-firstpass",
            "Lol.OneVsOne.Helpers",
        ]);
        self.process(c, None)?;
        self.emit(0.8, false);
        let mut c = self.dotnet("list_types")?;
        c.arg(&managed).arg(root.join("ignored/re/types_all.csv"));
        self.process(c, None)
    }

    /// `dotnet <program>.dll`: a player's runtime and published program, a developer's SDK and build.
    fn dotnet(&mut self, name: &str) -> Result<Command, Stop> {
        if self.dev.is_none() {
            let mut c = Command::new(self.tools.join("dotnet").join(if cfg!(windows) {
                "dotnet.exe"
            } else {
                "dotnet"
            }));
            let dll = shipped()?
                .join("setup/dotnet")
                .join(name)
                .join(format!("{name}.dll"));
            if !dll.is_file() {
                return Err(missing(&dll, "not there"));
            }
            c.arg(dll);
            return Ok(c);
        }
        let out = self.root.join("target/dotnet").join(name);
        let mut c = Command::new("dotnet");
        c.args(["publish", "-c", "Release", "--nologo", "-v", "q", "-o"])
            .arg(&out);
        c.arg(
            self.root
                .join("tools/dotnet")
                .join(name)
                .join(format!("{name}.csproj")),
        );
        self.process(c, None).map_err(|e| match e {
            Stop::Failed(f) => Stop::Failed(Failure {
                plain: "Could not build the .NET programs: install a .NET SDK 8 or later (https://dotnet.microsoft.com/download)".into(),
                details: f.details,
            }),
            s => s,
        })?;
        let mut c = Command::new("dotnet");
        c.arg(out.join(format!("{name}.dll")));
        Ok(c)
    }

    fn bake(&mut self) -> Result<(), Stop> {
        // A bake made in the Unity editor (`--bake`) is used as it is, never overwritten.
        let log =
            std::fs::read_to_string(self.root.join(BAKE).join("bake_log.txt")).unwrap_or_default();
        if log.lines().next().is_some_and(|l| l.contains(", Unity ")) {
            self.line(format!("using the Unity bake in {BAKE}"));
            return Ok(());
        }
        self.scripts(&["bake_character"], &[])
    }

    fn tables(&mut self) -> Result<(), Stop> {
        let mut list: Vec<(String, Vec<String>)> =
            ["build_script_guids", "parse_modes", "modes_decode"]
                .iter()
                .map(|s| (s.to_string(), vec![]))
                .collect();
        list.push((
            "decode_catalog".into(),
            vec![
                format!("{DATA}/StreamingAssets/aa/catalog.json"),
                "ignored/re/addressables_catalog.csv".into(),
            ],
        ));
        list.extend(TABLES.iter().map(|s| (s.to_string(), vec![])));
        // The scene dumps: every map's managers, spawners and pickups.
        let mut scenes = Vec::new();
        walk(
            &self.root.join(EXPORT).join("Scenes"),
            &format!("{EXPORT}/Scenes"),
            &mut scenes,
        );
        scenes.retain(|s| {
            s.ends_with(".unity")
                && !s.ends_with("/MainMenu.unity")
                && !s.ends_with("/InitialScene.unity")
        });
        scenes.sort();
        for scene in scenes {
            let parts: Vec<&str> = scene[..scene.len() - 6].rsplit('/').take(2).collect();
            let out = format!(
                "ignored/re/modes/scene_components/{}__{}.jsonl",
                parts[1], parts[0]
            );
            list.push((
                "modes_scene_extract".into(),
                vec![scene, out, SCENE_CLASSES.into()],
            ));
        }
        list.push(("modes_practice_targets".into(), vec![]));
        // Every scene's light, ambient probe and sky, from the build's own level files.
        list.push(("render_tables".into(), vec![DATA.into()]));
        let ui = [
            "Scenes/InitialScene.unity",
            "Scenes/MainMenu.unity",
            "Scenes/Maps/NormalMap.unity",
            "Scenes/Maps/Zombies.unity",
            "Prefabs/GachaSkins/Canvas_Roullete.prefab",
            "GameObject/LockerRowPlaceHolder.prefab",
            "GameObject/Row.prefab",
            "GameObject/ScrollerItem.prefab",
        ];
        list.push((
            "ui_tree".into(),
            ui.iter().map(|f| format!("{EXPORT}/{f}")).collect(),
        ));
        if self.dev.is_some() {
            // The curve test's reference samples (the original's curves, so not in git either).
            list.push((
                "curve_samples".into(),
                vec![
                    "ignored/re/player/curves.json".into(),
                    "crates/data/tests/fixtures/curve_samples.ron".into(),
                ],
            ));
        }
        let n = list.len();
        for (i, (script, args)) in list.into_iter().enumerate() {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let c = self.py(&format!("{script}.py"), &args);
            self.process(c, None)?;
            self.emit((i + 1) as f32 / n as f32, false);
        }
        Ok(())
    }

    fn data(&mut self) -> Result<(), Stop> {
        let re = self.root.join("ignored/re");
        if self.dev.is_some() {
            let mut c = cargo(&self.root, "datagen");
            c.arg("--re").arg(&re);
            self.process(c, None)?;
            let mut c = cargo(&self.root, "datagen");
            c.args(["--check", "--re"]).arg(&re);
            return self.process(c, None);
        }
        let mut c = Command::new(shipped()?.join(exe("datagen")));
        c.arg("--re").arg(re).arg("--out").arg(&self.o.data);
        self.process(c, None)
    }

    fn art(&mut self) -> Result<(), Stop> {
        let root = self.root.clone();
        let bake = root.join(BAKE);
        let mut c = self.charbake()?;
        c.arg(&bake)
            .arg("--out")
            .arg(root.join("ignored/assets/player/character.glb"))
            .arg("--validate");
        for clip in [
            "Crouch_WalkLeft",
            "Crouch_WalkLeftForward",
            "Crouch_WalkBackRight",
        ] {
            c.args(["--mirror", clip]);
        }
        self.process(c, None)?;
        let mut c = self.charbake()?;
        c.args(["skin", "--all", "--skins"])
            .arg(root.join("ignored/re/skins"))
            .arg("--shared")
            .arg(&bake);
        c.arg("--out").arg(root.join("ignored/assets/player/skins"));
        self.process(c, None)?;
        self.emit(0.1, false);
        self.scripts(&ART, &[])
    }

    fn charbake(&self) -> Result<Command, Stop> {
        Ok(if self.dev.is_some() {
            cargo(&self.root, "charbake")
        } else {
            Command::new(shipped()?.join(exe("charbake")))
        })
    }

    /// Runs `tools/scripts/<name>.py` for each name, the step's progress by their count.
    fn scripts(&mut self, names: &[&str], args: &[&str]) -> Result<(), Stop> {
        for (i, name) in names.iter().enumerate() {
            let c = self.py(&format!("{name}.py"), args);
            self.process(c, None)?;
            self.emit((i + 1) as f32 / names.len() as f32, false);
        }
        Ok(())
    }

    fn py(&self, script: &str, args: &[&str]) -> Command {
        let mut c = Command::new(self.python());
        // -E -s: nothing from the player's own Python settings; -B: no .pyc next to the scripts; -u: lines as they come.
        c.args(["-E", "-s", "-B", "-u", "-X", "utf8"])
            .arg(format!("tools/scripts/{script}"))
            .args(args);
        c
    }

    fn finish(&mut self) -> Result<(), Stop> {
        if self.dev.is_some() {
            return Ok(());
        }
        let work = self.o.work.clone();
        if let Some(assets) = self.o.assets.clone() {
            let made = work.join("ignored/assets");
            replace(&made, &assets).map_err(|e| fail(&cannot_write(&assets), e))?;
            // The player folder is where `data/` is (`<player dir>/data`).
            if let Some(dir) = self.o.data.parent() {
                let mut saved = Saved::load(dir);
                saved.game = Some(self.o.game.clone());
                saved.format = Some(crate::FORMAT);
                saved
                    .save(dir)
                    .map_err(|e| fail(&cannot_write(dir), e.to_string()))?;
            }
        }
        // The links first, so nothing can reach the game's or the data's folder through them.
        unlink(&work.join("ignored/1v1.LOL"));
        unlink(&work.join("data/original"));
        if !self.o.keep {
            self.line(format!("deleting {}", work.display()));
            let _ = std::fs::remove_dir_all(&work);
        }
        Ok(())
    }

    fn line(&mut self, line: String) {
        if self.tail.len() == 60 {
            self.tail.pop_front();
        }
        self.tail.push_back(line.clone());
        let _ = self.tx.send(Event::Line(line));
    }

    /// Progress: `within` (0 to 1) of the current step. Sent on a new step and at most four times a second.
    fn emit(&mut self, within: f32, force: bool) {
        if !force && self.last_emit.elapsed() < Duration::from_millis(250) {
            return;
        }
        self.last_emit = Instant::now();
        let step = &self.plan[self.current.min(self.plan.len() - 1)];
        let fraction =
            ((self.done + step.minutes * within.clamp(0.0, 1.0)) / self.total).clamp(0.0, 1.0);
        let first = *self.first.get_or_insert(fraction);
        let elapsed = self.started.elapsed();
        // The plan's minutes left, scaled by how fast this computer has been so far (after a minute).
        let planned = (1.0 - fraction) * self.total * 60.0;
        let speed = if elapsed.as_secs() >= 60 && fraction - first > 0.01 {
            (elapsed.as_secs_f32() / ((fraction - first) * self.total * 60.0)).clamp(0.25, 4.0)
        } else {
            1.0
        };
        let remaining = Some(Duration::from_secs_f32(planned * speed));
        let _ = self.tx.send(Event::Progress(Progress {
            fraction,
            step: step.name.into(),
            elapsed,
            remaining,
        }));
    }

    /// Runs a command in the work folder, its output as log lines; stops it (and what it started) on cancel.
    /// With `expected` seconds the step's progress follows the clock, short of its end.
    fn process(&mut self, mut c: Command, expected: Option<f32>) -> Result<(), Stop> {
        self.command = format!("{c:?}");
        self.line(format!("$ {}", self.command));
        c.current_dir(&self.root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        no_window(&mut c);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut c, 0);
        let mut child = c
            .spawn()
            .map_err(|e| fail(FAILED_STEP, format!("{}: {e}", self.command)))?;
        let (ltx, lrx) = std::sync::mpsc::channel();
        for out in [
            child
                .stdout
                .take()
                .map(|o| Box::new(o) as Box<dyn std::io::Read + Send>),
            child.stderr.take().map(|o| Box::new(o) as _),
        ]
        .into_iter()
        .flatten()
        {
            let ltx = ltx.clone();
            std::thread::spawn(move || {
                for line in std::io::BufReader::new(out).lines() {
                    let Ok(line) = line else { break };
                    if ltx.send(line).is_err() {
                        break;
                    }
                }
            });
        }
        drop(ltx);
        let start = Instant::now();
        let status = loop {
            match lrx.recv_timeout(Duration::from_millis(200)) {
                Ok(l) => self.line(l),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    std::thread::sleep(Duration::from_millis(100))
                }
            }
            if self.cancel.load(Ordering::Relaxed) {
                kill_tree(child.id());
                let _ = child.wait();
                return Err(Stop::Cancelled);
            }
            if let Some(e) = expected {
                self.emit((start.elapsed().as_secs_f32() / e).min(0.95), false);
            }
            match child.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) => {}
                Err(e) => return Err(fail(FAILED_STEP, e.to_string())),
            }
        };
        // What is left of the output (a grandchild may hold the pipes open: not longer than a second).
        let until = Instant::now() + Duration::from_secs(1);
        while let Ok(l) = lrx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            self.line(l);
        }
        if status.success() {
            return Ok(());
        }
        let tail: Vec<&str> = self.tail.iter().map(String::as_str).collect();
        Err(fail(
            &format!("{FAILED_STEP} (step: {})", self.plan[self.current].name),
            format!(
                "{}\nexited with {status}\n\n{}",
                self.command,
                tail.join("\n")
            ),
        ))
    }
}

/// Unpacks a `.tar.xz` or `.zip` (argv 1) into a folder (argv 2), with Python's own modules.
const UNPACK: &str = "import sys, tarfile, zipfile\n\
a, d = sys.argv[1:]\n\
if a.endswith('.zip'):\n    zipfile.ZipFile(a).extractall(d)\n\
else:\n    tarfile.open(a).extractall(d, filter='data')\n";

/// The last part of a URL, `%2B` as `+`.
fn file_name(url: &str) -> String {
    url.rsplit('/').next().unwrap_or(url).replace("%2B", "+")
}

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn cargo(root: &Path, package: &str) -> Command {
    let mut c = Command::new("cargo");
    c.args(["run", "-q", "--release", "-p", package, "--"])
        .current_dir(root);
    c
}

/// The folder of the running program, where a package keeps `datagen`, `charbake` and `setup/`.
fn shipped() -> Result<PathBuf, Stop> {
    std::env::current_exe()
        .ok()
        .and_then(|p| Some(p.parent()?.to_path_buf()))
        .ok_or_else(|| {
            fail(
                "The game's own setup files are missing: download the game again",
                "no current_exe",
            )
        })
}

fn missing(path: &Path, e: impl std::fmt::Display) -> Stop {
    fail(
        "The game's own setup files are missing next to the program: download the game again",
        format!("{}: {e}", path.display()),
    )
}

fn cannot_write(dir: &Path) -> String {
    format!(
        "Cannot write to {}: pick another folder or free some space, and press Try again",
        dir.display()
    )
}

/// Every file under `dir`, as `prefix/<relative path>` with `/`.
fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = format!("{prefix}/{}", e.file_name().to_string_lossy());
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            walk(&e.path(), &name, out);
        } else {
            out.push(name);
        }
    }
}

/// Links `place` to the folder `target`: a symlink, on Windows a junction (no administrator needed). Never writes
/// into `target`. `replace`: a link there to another folder is replaced, else that is an error (a developer's).
fn link(target: &Path, place: &Path, replace: bool) -> Result<(), Stop> {
    let target = std::fs::canonicalize(target).map_err(|e| {
        fail(
            "That folder cannot be read",
            format!("{}: {e}", target.display()),
        )
    })?;
    if std::fs::symlink_metadata(place).is_ok() {
        if std::fs::canonicalize(place).ok().as_ref() == Some(&target) {
            return Ok(());
        }
        if !replace {
            return Err(fail(
                &format!(
                    "{} already exists and is another folder: remove it first",
                    place.display()
                ),
                "",
            ));
        }
        unlink(place);
    }
    std::fs::create_dir_all(place.parent().unwrap_or(place))
        .map_err(|e| fail(&cannot_write(place), e.to_string()))?;
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&target, place).map_err(|e| e.to_string());
    #[cfg(windows)]
    let made = {
        // `canonicalize` gives `\\?\C:\...`, which mklink does not take.
        let t = target
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_string();
        // To mklink a `/` starts a switch (`ignored/1v1.LOL` was "Invalid switch"). The quotes keep a `&` in a
        // folder's name from ending the command; `arg` would only quote names with a space.
        let p = place.to_string_lossy().replace('/', r"\");
        let mut c = Command::new("cmd");
        std::os::windows::process::CommandExt::raw_arg(
            &mut c,
            format!("/C mklink /J \"{p}\" \"{t}\""),
        );
        no_window(&mut c);
        match c.output() {
            Ok(o) if o.status.success() => Ok(()),
            Ok(o) => Err(String::from_utf8_lossy(&o.stderr).into_owned()),
            Err(e) => Err(e.to_string()),
        }
    };
    made.map_err(|e| {
        fail(
            &cannot_write(place),
            format!("link {} -> {}: {e}", place.display(), target.display()),
        )
    })
}

/// Removes a link (symlink or junction) without touching what it points to.
fn unlink(place: &Path) {
    if std::fs::symlink_metadata(place).is_ok_and(|m| !m.is_dir() || m.file_type().is_symlink()) {
        let _ = std::fs::remove_file(place);
    }
    // A junction (Windows) is a directory to `remove_dir`, which removes the junction only.
    if std::fs::symlink_metadata(place).is_ok() {
        let _ = std::fs::remove_dir(place);
    }
}

/// Puts the folder `made` at `dest`, replacing what was there only once `made` is in place.
fn replace(made: &Path, dest: &Path) -> Result<(), String> {
    if !made.is_dir() {
        return Err(format!("{} was not made", made.display()));
    }
    let old = dest.with_extension("old");
    let _ = std::fs::remove_dir_all(&old);
    if let Some(p) = dest.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    if dest.exists() {
        std::fs::rename(dest, &old).map_err(|e| format!("{}: {e}", dest.display()))?;
    }
    // Another drive: copy, then delete.
    if std::fs::rename(made, dest).is_err() {
        copy_dir(made, dest)
            .map_err(|e| format!("{} -> {}: {e}", made.display(), dest.display()))?;
        let _ = std::fs::remove_dir_all(made);
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &to.join(e.file_name()))?;
        } else {
            std::fs::copy(e.path(), to.join(e.file_name()))?;
        }
    }
    Ok(())
}

/// Stops a process and everything it started: its process group (Unix), its tree (Windows).
fn kill_tree(pid: u32) {
    #[cfg(unix)]
    {
        let group = format!("-{pid}");
        let _ = Command::new("kill").args(["-TERM", "--", &group]).status();
        std::thread::sleep(Duration::from_secs(2));
        let _ = Command::new("kill")
            .args(["-KILL", "--", &group])
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(windows)]
    {
        let mut c = Command::new("taskkill");
        c.args(["/T", "/F", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        no_window(&mut c);
        let _ = c.status();
    }
}

/// No console window for a program started by the game's window (Windows).
pub fn no_window(c: &mut Command) {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(c, 0x0800_0000); // CREATE_NO_WINDOW
    let _ = c;
}

/// On Windows the work folder gets a drive letter of its own (`subst`, no administrator needed) for the run: the
/// export's deepest file is 224 characters below it, and Python on Windows cannot open paths longer than 260 unless
/// long paths are switched on for the whole computer. (inferred: not run on Windows yet)
struct ShortRoot(Option<PathBuf>);

impl ShortRoot {
    #[cfg(windows)]
    fn new(work: &Path) -> ShortRoot {
        if work.as_os_str().len() <= 30 {
            return ShortRoot(None);
        }
        for letter in ('M'..='Z').rev() {
            let drive = format!("{letter}:");
            if Path::new(&format!("{drive}\\")).exists() {
                continue;
            }
            let mut c = Command::new("subst");
            c.arg(&drive).arg(work);
            no_window(&mut c);
            if c.status().is_ok_and(|s| s.success()) {
                return ShortRoot(Some(PathBuf::from(format!("{drive}\\"))));
            }
        }
        ShortRoot(None)
    }
    #[cfg(not(windows))]
    fn new(_work: &Path) -> ShortRoot {
        ShortRoot(None)
    }
}

impl Drop for ShortRoot {
    fn drop(&mut self) {
        if let Some(drive) = &self.0 {
            let mut c = Command::new("subst");
            c.arg(drive.to_string_lossy().trim_end_matches('\\'))
                .arg("/D");
            no_window(&mut c);
            let _ = c.status();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_table() {
        for (key, pins) in crate::pins::PINS {
            for kind in [Kind::Python, Kind::Dotnet, Kind::AssetRipper] {
                assert_eq!(
                    pins.iter().filter(|p| p.kind == kind).count(),
                    1,
                    "{key} {kind:?}"
                );
            }
            assert_eq!(
                pins.iter().filter(|p| p.kind == Kind::Package).count(),
                14,
                "{key}"
            );
            for p in *pins {
                assert!(p.url.starts_with("https://"), "{}", p.url);
                assert!(
                    p.sha256.len() == 64 && p.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
                    "{}",
                    p.url
                );
                assert!(p.bytes > 1000, "{}", p.url);
                let host = p.url[8..].split('/').next().unwrap();
                let official = match p.kind {
                    Kind::Python | Kind::AssetRipper => "github.com",
                    Kind::Dotnet => "builds.dotnet.microsoft.com",
                    Kind::Package => "files.pythonhosted.org",
                };
                assert_eq!(host, official, "{}", p.url);
            }
        }
        assert!(pins().is_ok() || cfg!(not(any(target_arch = "x86_64", target_os = "macos"))));
    }

    #[test]
    fn weights() {
        let pins = pins().unwrap_or(crate::pins::PINS[0].1);
        let client = steps(pins, true);
        let server = steps(pins, false);
        let minutes = |s: &[Step]| s.iter().map(|s| s.minutes).sum::<f32>();
        assert!(
            (45.0..60.0).contains(&minutes(&client)),
            "{}",
            minutes(&client)
        );
        assert!(minutes(&server) < minutes(&client) - 8.0);
        assert!(server.iter().all(|s| s.id != "art" && s.id != "sounds"));
        assert_eq!(client.last().unwrap().id, "finish");
        let disk: u64 = client.iter().map(|s| s.bytes).sum();
        assert!((7 * GB..9 * GB).contains(&disk), "{disk}");
    }

    #[test]
    fn links_and_replace() {
        let t = std::env::temp_dir().join(format!("rusty1v1-setup-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let game = t.join("my games & more (x86)/game");
        std::fs::create_dir_all(game.join("sub")).unwrap();
        std::fs::write(game.join("sub/f"), b"x").unwrap();
        let place = t.join("work/ignored/1v1.LOL");
        assert!(link(&game, &place, true).is_ok());
        assert!(place.join("sub/f").is_file());
        assert!(link(&game, &place, false).is_ok(), "the same folder again");
        let other = t.join("other");
        std::fs::create_dir_all(&other).unwrap();
        assert!(
            link(&other, &place, false).is_err(),
            "a developer's link to another folder stays"
        );
        assert!(link(&other, &place, true).is_ok());
        unlink(&place);
        std::fs::remove_dir_all(t.join("work")).unwrap();
        assert!(
            game.join("sub/f").is_file(),
            "deleting the work folder never reaches the game"
        );

        let made = t.join("made");
        std::fs::create_dir_all(made.join("a")).unwrap();
        std::fs::write(made.join("a/new"), b"1").unwrap();
        let dest = t.join("assets");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("old"), b"0").unwrap();
        replace(&made, &dest).unwrap();
        assert!(dest.join("a/new").is_file() && !dest.join("old").exists() && !made.exists());
        assert!(
            replace(&made, &dest).is_err() && dest.join("a/new").is_file(),
            "nothing made: the old stays"
        );
        std::fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn names() {
        assert_eq!(
            file_name("https://github.com/x/cpython-3.12.16%2B20261215-x86_64-unknown-linux-gnu-install_only_stripped.tar.gz"),
            "cpython-3.12.16+20261215-x86_64-unknown-linux-gnu-install_only_stripped.tar.gz"
        );
    }
}
