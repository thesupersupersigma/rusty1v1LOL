//! The setup screens (Task 28): when the player's folder lacks the game's data and art, or they are out of
//! date, or with `--repair`, these come before the game loads anything ([`boot::Held`]): find 1v1.LOL, make
//! the files with `rusty1v1-setup`, then boot ([`boot::Boot`]). Our own plain design, as the original's art
//! and fonts are what the setup makes: one embedded font (Atkinson Hyperlegible, `fonts/OFL.txt`), big
//! high-contrast text, and every button reachable with the keyboard and a gamepad. Native only.
use bevy::clipboard::Clipboard;
use bevy::prelude::*;
use bevy::tasks::{futures::check_ready, IoTaskPool, Task};
use bevy::text::{FontSize, LineBreak};
use bevy::ui::RelativeCursorPosition;
use bevy::winit::{UpdateMode, WinitSettings};
use rusty1v1_setup::{self as engine, Estimate, Event, Failure, Found, Options, Progress, Running};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::boot;
use crate::cli::Cli;
use crate::oauth::open_browser;
use crate::ui::padnav::Repeat;

const DISCORD: &str = "https://discord.gg/trvtVNWzaf";
const STEAM: &str = "https://store.steampowered.com/search/?term=1v1.LOL";

const BACKGROUND: Color = Color::srgb(0.06, 0.07, 0.09);
const PANEL: Color = Color::srgb(0.11, 0.13, 0.16);
const TEXT: Color = Color::WHITE;
const MUTED: Color = Color::srgb(0.80, 0.84, 0.88);
const ACCENT: Color = Color::srgb(1.0, 0.82, 0.25);
const SECONDARY: Color = Color::srgb(0.20, 0.24, 0.30);
const TRACK: Color = Color::srgb(0.22, 0.25, 0.30);

/// Text sizes, in percent of the window's smaller side, so the screens fit a small window too.
const TITLE: f32 = 6.5;
const BODY: f32 = 3.8;
const SMALL: f32 = 3.2;

/// Whether the setup screens come first: always with `--repair`; else only for a player's own run (not
/// `unattended`: `--script`, `--auto`, screenshots, `--mode`) with no folders `given`, whose files would
/// come from the player's folder (`fallback`, `boot::roots`) and are not `ready` there.
fn needed(repair: bool, unattended: bool, given: bool, fallback: bool, ready: bool) -> bool {
    repair || !(unattended || given || !fallback || ready)
}

/// The setup screens' state when they come first ([`needed`]); `hooks_data`: `ClientHooks::data` is set.
pub fn wanted(cli: &Cli, hooks_data: bool, assets: &str, data: &str) -> Option<Setup> {
    let dir = engine::player_dir()?;
    let unattended =
        cli.script.is_some() || cli.auto.is_some() || cli.capturing() || cli.mode.is_some();
    let given = cli.data.is_some() || cli.assets.is_some() || hooks_data;
    let fallback = [assets, data]
        .iter()
        .any(|p| Path::new(p).starts_with(&dir));
    let ready = engine::ready(&dir, true);
    needed(cli.repair, unattended, given, fallback, ready).then(|| Setup::new(dir, cli.repair))
}

/// `--save-zip <file>`: the finished files as a zip, without a window.
pub fn save_headless(to: &Path) -> AppExit {
    let Some(dir) = engine::player_dir() else {
        eprintln!("rusty1v1: no folder for the game's files (no home folder?)");
        return AppExit::error();
    };
    match engine::wait(engine::save_zip(dir, to.into())) {
        Ok(()) => {
            println!("rusty1v1: saved {}", to.display());
            AppExit::Success
        }
        Err(why) => {
            eprintln!("rusty1v1: not saved: {why}");
            AppExit::error()
        }
    }
}

/// A zip of finished files ([`engine::save_zip`]) rather than the game's folder.
fn is_zip(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

const GAME_FIRST: &str =
    "Install 1v1.LOL with Steam first (it is free): a zip only saves you the setup";

/// `--setup <game folder or zip>`: the same steps without a window.
pub fn headless(game: &Path, fresh: bool) -> AppExit {
    let Some(dir) = engine::player_dir() else {
        eprintln!("rusty1v1: no folder for the game's files (no home folder?)");
        return AppExit::error();
    };
    let run = if is_zip(game) {
        match engine::find() {
            Found::Game(at) | Found::WrongBuild { dir: at, .. } => {
                engine::wait(engine::load_zip(game.into(), dir.clone(), at))
            }
            Found::NotFound => Err(GAME_FIRST.into()),
        }
    } else {
        engine::run_headless(options(&dir, game.into(), false, fresh))
    };
    match run {
        Ok(()) => {
            println!("rusty1v1: set up in {}", dir.display());
            AppExit::Success
        }
        Err(why) => {
            eprintln!("rusty1v1: setup stopped: {why}");
            AppExit::error()
        }
    }
}

/// Ten frames a second on the setup screens, more only while the player does something: drawing them at full speed
/// took a whole processor core from the tools that make the files.
pub fn calm() -> WinitSettings {
    WinitSettings {
        focused_mode: UpdateMode::reactive(Duration::from_millis(100)),
        unfocused_mode: UpdateMode::reactive_low_power(Duration::from_millis(250)),
    }
}

/// Settings, "Game files": the game again with `--repair` (this one then quits).
pub fn relaunch() -> std::io::Result<()> {
    let args = std::env::args_os().skip(1).filter(|a| a != "--repair");
    std::process::Command::new(std::env::current_exe()?)
        .args(args)
        .arg("--repair")
        .spawn()
        .map(drop)
}

fn options(dir: &Path, game: PathBuf, keep: bool, fresh: bool) -> Options {
    Options {
        game,
        data: dir.join("data"),
        assets: Some(dir.join("assets")),
        work: dir.join("setup-temp"),
        keep,
        fresh,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Screen {
    Found,
    NotFound,
    Running,
    Failed,
    /// `estimate` said the setup cannot run on this computer.
    Unsupported,
}

#[derive(Component, Clone, Copy, Debug, PartialEq)]
enum Act {
    SetUp,
    Pick,
    LoadZip,
    SaveZip,
    /// To the game, whose files are there.
    Back,
    Shortcuts,
    Keep,
    Check,
    Steam,
    Cancel,
    Retry,
    Copy,
    Discord,
}

/// What runs.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Job {
    SetUp,
    LoadZip,
    SaveZip,
}

#[derive(Resource)]
pub struct Setup {
    /// The player's folder: `data/`, `assets/`, `setup-temp/` go there.
    dir: PathBuf,
    /// `--repair`: every step again.
    fresh: bool,
    screen: Screen,
    game: Option<PathBuf>,
    /// A 1v1.LOL the setup does not know (another build): enough for a zip, whose files are made already.
    other: Option<PathBuf>,
    /// The game's files are there: this is a repair, and the player can go back.
    ready: bool,
    /// Go back to the game.
    leave: bool,
    estimate: Result<Estimate, String>,
    keep: bool,
    /// Add the shortcuts once the files are there (Windows).
    shortcuts: bool,
    /// Under the title: why a picked folder was not taken, "Copied", a browser that did not open.
    note: String,
    running: Option<Mutex<Running>>,
    job: Job,
    /// The zip being saved.
    zip: PathBuf,
    progress: Option<Progress>,
    /// When `progress` came: the clock on the screen runs on between two of them (minutes, in a long step).
    progress_at: Instant,
    cancelling: bool,
    log: Vec<String>,
    failure: Option<Failure>,
    /// The open file window and the button it is for.
    picker: Option<(Act, Task<Option<PathBuf>>)>,
    /// The last folder looked at was another version of the game.
    wrong_build: bool,
    /// Draw the screen again.
    dirty: bool,
    buttons: Vec<Entity>,
    focus: usize,
}

impl Setup {
    fn new(dir: PathBuf, fresh: bool) -> Self {
        let ready = engine::ready(&dir, true);
        let mut s = Setup {
            dir,
            other: None,
            ready,
            leave: false,
            shortcuts: !ready,
            job: Job::SetUp,
            zip: PathBuf::new(),
            fresh,
            screen: Screen::NotFound,
            game: None,
            estimate: engine::estimate(true),
            keep: false,
            note: String::new(),
            running: None,
            progress: None,
            progress_at: Instant::now(),
            cancelling: false,
            log: Vec::new(),
            failure: None,
            picker: None,
            wrong_build: false,
            dirty: true,
            buttons: Vec::new(),
            focus: 0,
        };
        s.found(engine::find());
        s
    }

    fn show(&mut self, screen: Screen) {
        self.screen = if self.estimate.is_err() && screen != Screen::Running {
            Screen::Unsupported
        } else {
            screen
        };
        self.dirty = true;
    }

    /// What `find` or `check` said; a folder that is not the game keeps the screen and says why.
    fn found(&mut self, found: Found) {
        self.note.clear();
        self.wrong_build = matches!(found, Found::WrongBuild { .. });
        match found {
            Found::Game(dir) => {
                self.game = Some(dir);
                self.show(Screen::Found);
            }
            Found::WrongBuild { dir, found } => {
                self.note = format!(
                    "The 1v1.LOL in {} is a different version (made with Unity {found}). This setup needs the version made with Unity {}.",
                    dir.display(),
                    engine::UNITY
                );
                self.other = Some(dir);
                self.show(self.screen);
            }
            Found::NotFound => self.show(self.screen),
        }
    }

    fn picked(&mut self, dir: &Path) {
        let found = engine::check(dir);
        let not_found = found == Found::NotFound;
        self.found(found);
        if not_found {
            self.note = format!(
                "No 1v1.LOL in {}. Choose the folder that holds 1v1_LOL_Data.",
                dir.display()
            );
        }
    }

    /// The first screen again.
    fn home(&mut self) {
        self.show(if self.game.is_some() {
            Screen::Found
        } else {
            Screen::NotFound
        });
    }

    fn begin(&mut self, job: Job, run: Running) {
        self.running = Some(Mutex::new(run));
        self.job = job;
        (self.progress, self.failure, self.cancelling) = (None, None, false);
        self.log.clear();
        self.note.clear();
        self.show(Screen::Running);
    }

    /// The file window's answer.
    fn chosen(&mut self, act: Act, path: PathBuf) {
        match act {
            Act::LoadZip => {
                if let Some(game) = self.game.clone().or_else(|| self.other.clone()) {
                    let run = engine::load_zip(path, self.dir.clone(), game);
                    self.begin(Job::LoadZip, run);
                }
            }
            Act::SaveZip => {
                self.zip = if path.extension().is_some() {
                    path
                } else {
                    path.with_extension("zip")
                };
                let run = engine::save_zip(self.dir.clone(), self.zip.clone());
                self.begin(Job::SaveZip, run);
            }
            _ => self.picked(&path),
        }
    }

    /// What the finished job means for the screens; true: the game's files are there, so it can start.
    fn done(&mut self) -> bool {
        self.running = None;
        if self.job != Job::SaveZip {
            return true;
        }
        let bytes = std::fs::metadata(&self.zip).map_or(0, |m| m.len());
        self.home();
        self.note = format!("Saved: {} ({})", self.zip.display(), size(bytes));
        false
    }

    fn act(&mut self, act: Act, clipboard: Option<&mut Clipboard>) {
        match act {
            Act::SetUp | Act::Retry => {
                let Some(game) = self.game.clone() else {
                    return;
                };
                let run = engine::start(options(&self.dir, game, self.keep, self.fresh));
                self.begin(Job::SetUp, run);
            }
            Act::LoadZip if self.game.is_none() && self.other.is_none() => {
                self.note = format!("{GAME_FIRST}.");
                self.dirty = true;
            }
            Act::Pick | Act::LoadZip | Act::SaveZip if self.picker.is_none() => {
                let task = IoTaskPool::get().spawn(async move {
                    let window = rfd::AsyncFileDialog::new();
                    let zip = |title| {
                        let window = rfd::AsyncFileDialog::new().set_title(title);
                        window.add_filter("Zip", &["zip"])
                    };
                    let chosen = match act {
                        Act::LoadZip => {
                            zip("Choose the zip with your game files").pick_file().await
                        }
                        Act::SaveZip => {
                            zip("Save your game files as a zip")
                                .set_file_name("rusty1v1LOL game files.zip")
                                .save_file()
                                .await
                        }
                        _ => {
                            window
                                .set_title("Choose the 1v1.LOL folder")
                                .pick_folder()
                                .await
                        }
                    };
                    chosen.map(|f| f.path().to_path_buf())
                });
                self.picker = Some((act, task));
            }
            Act::Pick | Act::LoadZip | Act::SaveZip => {}
            Act::Back => self.leave = true,
            Act::Shortcuts => {
                self.shortcuts = !self.shortcuts;
                self.dirty = true;
            }
            Act::Keep => {
                self.keep = !self.keep;
                self.dirty = true;
            }
            Act::Check => self.found(engine::find()),
            Act::Steam | Act::Discord => {
                let url = if act == Act::Steam { STEAM } else { DISCORD };
                if let Err(e) = open_browser(url) {
                    self.note = format!("{e}. The address is {url}");
                    self.dirty = true;
                }
            }
            Act::Cancel => {
                if let Some(r) = &self.running {
                    r.lock().expect("never poisoned").cancel();
                    self.cancelling = true;
                }
            }
            Act::Copy => {
                let failure = self.failure.as_ref();
                let details = [
                    failure.map(|f| f.plain.as_str()).unwrap_or_default(),
                    failure.map(|f| f.details.as_str()).unwrap_or_default(),
                ]
                .into_iter()
                .chain(self.log.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join("\n");
                self.note = match clipboard.map(|c| c.set_text(details)) {
                    Some(Ok(())) => "Copied. Paste it in your message on Discord.".into(),
                    Some(Err(e)) => format!("Could not copy: {e}"),
                    None => "Could not copy: no clipboard".into(),
                };
                self.dirty = true;
            }
        }
    }
}

#[derive(Resource)]
struct Fonts {
    regular: Handle<Font>,
    bold: Handle<Font>,
}

/// The screens' root.
#[derive(Component)]
struct Root;

/// Text that changes while the setup runs.
#[derive(Component)]
enum Live {
    Step,
    Time,
}

/// The progress bar's filled part.
#[derive(Component)]
struct Bar;

fn fonts(mut commands: Commands, mut fonts: ResMut<Assets<Font>>) {
    let mut add = |bytes: &[u8]| fonts.add(Font::from_bytes(bytes.to_vec()));
    let regular = add(include_bytes!("../fonts/AtkinsonHyperlegible-Regular.ttf"));
    let bold = add(include_bytes!("../fonts/AtkinsonHyperlegible-Bold.ttf"));
    commands.insert_resource(Fonts { regular, bold });
}

/// Keyboard (Tab, arrows, Enter, Space, Escape), gamepad (D-pad, left stick, A, B) and mouse.
#[allow(clippy::too_many_arguments)]
fn input(
    mut setup: ResMut<Setup>,
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    time: Res<Time<Real>>,
    mut repeat: Local<Repeat>,
    mouse: Res<ButtonInput<MouseButton>>,
    cursors: Query<(Entity, &RelativeCursorPosition, &Act)>,
    mut hovered: Local<Option<Entity>>,
    mut pointer: MessageReader<CursorMoved>,
    acts: Query<&Act>,
    mut clipboard: Option<ResMut<Clipboard>>,
) {
    let held = |k: [KeyCode; 2]| keys.any_pressed(k);
    let pressed = |k: &[KeyCode]| keys.any_just_pressed(k.iter().copied());
    let pad = |b: GamepadButton| pads.iter().any(|p| p.just_pressed(b));
    let stick = pads
        .iter()
        .map(|p| p.left_stick())
        .find(|s| *s != Vec2::ZERO);
    let moved = repeat.step(stick.unwrap_or_default(), time.elapsed_secs());
    let mut step = 0i32;
    if pressed(&[KeyCode::ArrowUp, KeyCode::ArrowLeft])
        || pad(GamepadButton::DPadUp)
        || pad(GamepadButton::DPadLeft)
        || moved.is_some_and(|d| d.y > 0.0 || d.x < 0.0)
    {
        step = -1;
    }
    if pressed(&[KeyCode::ArrowDown, KeyCode::ArrowRight])
        || pad(GamepadButton::DPadDown)
        || pad(GamepadButton::DPadRight)
        || moved.is_some_and(|d| d.y < 0.0 || d.x > 0.0)
    {
        step = 1;
    }
    if pressed(&[KeyCode::Tab]) {
        step = if held([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
            -1
        } else {
            1
        };
    }
    let n = setup.buttons.len();
    if step != 0 && n > 0 {
        setup.focus = (setup.focus as i32 + step).rem_euclid(n as i32) as usize;
    }
    let mut act = None;
    if pressed(&[KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space]) || pad(GamepadButton::South)
    {
        act = setup
            .buttons
            .get(setup.focus)
            .and_then(|e| acts.get(*e).ok())
            .copied();
    }
    // Escape and B go back: here the only way back is out of a running setup.
    if (pressed(&[KeyCode::Escape]) || pad(GamepadButton::East)) && setup.screen == Screen::Running
    {
        act = Some(Act::Cancel);
    }
    // The pointer moves the focus when it moves onto a button (one resting where a new screen puts a button
    // does not); a click is the release over it.
    let over = cursors.iter().find(|c| c.1.cursor_over());
    let moved = pointer.read().count() > 0;
    if moved && over.map(|c| c.0) != *hovered {
        *hovered = over.map(|c| c.0);
        let at = hovered.and_then(|e| setup.buttons.iter().position(|b| *b == e));
        setup.focus = at.unwrap_or(setup.focus);
    }
    if let Some((_, _, a)) = over.filter(|_| mouse.just_released(MouseButton::Left)) {
        act = Some(*a);
    }
    if let Some(a) = act {
        setup.act(a, clipboard.as_deref_mut());
    }
}

/// The setup screens go, the game loads its files.
fn start_game(
    commands: &mut Commands,
    roots: &Query<Entity, With<Root>>,
    winit: &mut WinitSettings,
) {
    roots.iter().for_each(|e| commands.entity(e).despawn());
    commands.remove_resource::<Setup>();
    commands.remove_resource::<boot::Held>();
    // The game at full speed again (an unattended run never slowed down).
    if winit.focused_mode == calm().focused_mode {
        *winit = WinitSettings::game();
    }
    commands.run_schedule(boot::Boot);
}

/// The file window's answer and the running job's events.
fn poll(
    mut commands: Commands,
    mut setup: ResMut<Setup>,
    roots: Query<Entity, With<Root>>,
    mut winit: ResMut<WinitSettings>,
) {
    if setup.leave {
        start_game(&mut commands, &roots, &mut winit);
        return;
    }
    let answer = setup
        .picker
        .as_mut()
        .and_then(|p| Some((p.0, check_ready(&mut p.1)?)));
    if let Some((act, picked)) = answer {
        setup.picker = None;
        match picked {
            Some(path) => setup.chosen(act, path),
            None if act != Act::Pick => {
                setup.note.clear();
                setup.dirty = true;
            }
            // Also what a system without a folder picker answers (Linux without the XDG portal or zenity).
            None => {
                setup.note = "No folder chosen. If no window opened to choose one, start the game with: rusty1v1 --setup <the 1v1.LOL folder>".into();
                setup.dirty = true;
            }
        }
    }
    let events = match &setup.running {
        Some(r) => r.lock().expect("never poisoned").poll(),
        None => return,
    };
    for event in events {
        match event {
            Event::Progress(p) => (setup.progress, setup.progress_at) = (Some(p), Instant::now()),
            Event::Line(line) => {
                debug!("setup: {line}");
                setup.log.push(line);
            }
            Event::Done if setup.done() => {
                info!("setup: done, the game boots");
                #[cfg(windows)]
                if setup.shortcuts {
                    let dir = setup.dir.clone();
                    std::thread::spawn(move || {
                        if let Err(e) = crate::shortcuts::add(&dir) {
                            warn!("no shortcuts: {e}");
                        }
                    });
                }
                start_game(&mut commands, &roots, &mut winit);
                return;
            }
            Event::Done => info!("setup: saved {}", setup.zip.display()),
            // A zip that is not good (or no place to save one): the first screen says why.
            Event::Failed(f) if setup.job != Job::SetUp => {
                warn!("setup: zip: {}\n{}", f.plain, f.details);
                setup.running = None;
                setup.home();
                setup.note = format!("{}.", f.plain);
            }
            Event::Failed(f) => {
                warn!("setup: stopped: {}\n{}", f.plain, f.details);
                setup.running = None;
                setup.failure = Some(f);
                setup.show(Screen::Failed);
            }
            Event::Cancelled => {
                setup.running = None;
                setup.home();
            }
        }
    }
}

fn text(s: impl Into<String>, font: &Handle<Font>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(s),
        TextFont {
            font: font.clone().into(),
            font_size: FontSize::VMin(size),
            ..default()
        },
        TextColor(color),
    )
}

fn button(
    p: &mut ChildSpawnerCommands,
    fonts: &Fonts,
    act: Act,
    label: &str,
    primary: bool,
) -> Entity {
    let (bg, fg, size) = if primary {
        (ACCENT, Color::BLACK, BODY * 1.25)
    } else {
        (SECONDARY, TEXT, BODY)
    };
    p.spawn((
        RelativeCursorPosition::default(),
        act,
        Node {
            padding: UiRect::axes(Val::VMin(size), Val::VMin(size * 0.45)),
            border_radius: BorderRadius::all(Val::VMin(1.0)),
            ..default()
        },
        BackgroundColor(bg),
        Outline::new(Val::VMin(0.6), Val::VMin(0.5), Color::NONE),
    ))
    .with_child(text(label, &fonts.bold, size, fg))
    .id()
}

fn row(p: &mut ChildSpawnerCommands, f: impl FnOnce(&mut ChildSpawnerCommands)) {
    p.spawn(Node {
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        column_gap: Val::VMin(3.0),
        row_gap: Val::VMin(2.0),
        margin: UiRect::top(Val::VMin(1.0)),
        ..default()
    })
    .with_children(f);
}

/// The screen's content; its buttons in focus order (the first is the one Enter presses at once).
fn content(p: &mut ChildSpawnerCommands, s: &Setup, fonts: &Fonts) -> Vec<Entity> {
    let mut buttons = Vec::new();
    let title = |p: &mut ChildSpawnerCommands, t: &str| {
        p.spawn(text(t, &fonts.bold, TITLE, TEXT));
    };
    let body = |p: &mut ChildSpawnerCommands, t: &str, color: Color| {
        p.spawn(text(t, &fonts.regular, BODY, color));
    };
    let note = |p: &mut ChildSpawnerCommands| {
        if !s.note.is_empty() {
            p.spawn((
                text(&s.note, &fonts.bold, BODY, ACCENT),
                TextLayout::linebreak(LineBreak::WordOrCharacter),
            ));
        }
    };
    match s.screen {
        Screen::Found => {
            let Ok(estimate) = &s.estimate else {
                return buttons;
            };
            title(
                p,
                if s.ready {
                    "Your game files"
                } else {
                    "Found 1v1.LOL"
                },
            );
            if let Some(game) = &s.game {
                p.spawn((
                    text(game.display().to_string(), &fonts.regular, SMALL, MUTED),
                    TextLayout::linebreak(LineBreak::WordOrCharacter),
                ));
            }
            if s.ready {
                body(
                    p,
                    "They are ready. Save them as a zip to skip the setup on another computer of yours, or make them again if something looks wrong.",
                    TEXT,
                );
            } else {
                body(
                    p,
                    &format!(
                        "Setup takes {} and needs {} of free space. It makes the game's files from your copy of 1v1.LOL.",
                        takes(estimate.minutes),
                        size(estimate.disk_bytes)
                    ),
                    TEXT,
                );
                p.spawn(text(downloads(estimate), &fonts.regular, SMALL, MUTED));
                p.spawn(text(
                    "Did the setup on another computer already? Choose the zip you saved there instead.",
                    &fonts.regular,
                    SMALL,
                    MUTED,
                ));
            }
            note(p);
            row(p, |p| {
                let mut add =
                    |act, label, primary| buttons.push(button(p, fonts, act, label, primary));
                if s.ready {
                    add(Act::Back, "Back to the game", true);
                    add(Act::SaveZip, "Save as a zip\u{2026}", false);
                }
                let set_up = if s.ready { "Make them again" } else { "Set up" };
                add(Act::SetUp, set_up, !s.ready);
                add(Act::LoadZip, "Choose a zip\u{2026}", false);
                add(Act::Pick, "Use a different folder\u{2026}", false);
            });
            if cfg!(windows) {
                let label = "Add shortcuts to the desktop and the Start menu";
                buttons.push(checkbox(p, fonts, Act::Shortcuts, s.shortcuts, label));
            }
            let label = format!("Keep the temporary files ({})", size(estimate.temp_bytes));
            buttons.push(checkbox(p, fonts, Act::Keep, s.keep, &label));
        }
        Screen::NotFound => {
            title(
                p,
                if s.wrong_build {
                    "A different version of 1v1.LOL"
                } else {
                    "Install location not found"
                },
            );
            body(
                p,
                "Install 1v1.LOL with Steam and press Check again, or choose the folder where 1v1.LOL is.",
                TEXT,
            );
            note(p);
            row(p, |p| {
                buttons.push(button(p, fonts, Act::Pick, "Choose folder\u{2026}", true));
                buttons.push(button(p, fonts, Act::Check, "Check again", false));
                buttons.push(button(
                    p,
                    fonts,
                    Act::LoadZip,
                    "Choose a zip\u{2026}",
                    false,
                ));
                buttons.push(button(p, fonts, Act::Steam, "How do I get 1v1.LOL?", false));
            });
        }
        Screen::Running => {
            title(
                p,
                match s.job {
                    Job::SetUp => "Setting up",
                    Job::LoadZip => "Loading your game files",
                    Job::SaveZip => "Saving your game files",
                },
            );
            p.spawn((text("", &fonts.regular, BODY, TEXT), Live::Step));
            p.spawn((
                Node {
                    width: percent(100),
                    height: Val::VMin(3.0),
                    border_radius: BorderRadius::all(Val::VMin(1.5)),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BackgroundColor(TRACK),
            ))
            .with_child((
                Bar,
                Node {
                    width: percent(0),
                    height: percent(100),
                    ..default()
                },
                BackgroundColor(ACCENT),
            ));
            p.spawn((text("", &fonts.regular, SMALL, MUTED), Live::Time));
            row(p, |p| {
                buttons.push(button(p, fonts, Act::Cancel, "Cancel", false));
            });
        }
        Screen::Failed => {
            title(p, "Setup stopped");
            let plain = s.failure.as_ref().map(|f| f.plain.as_str());
            body(p, plain.unwrap_or_default(), TEXT);
            note(p);
            row(p, |p| {
                buttons.push(button(p, fonts, Act::Retry, "Try again", true));
                buttons.push(button(p, fonts, Act::Copy, "Copy details", false));
                buttons.push(button(p, fonts, Act::Discord, "Get help on Discord", false));
            });
            p.spawn(text(DISCORD, &fonts.regular, SMALL, MUTED));
        }
        Screen::Unsupported => {
            title(p, "Setup cannot run on this computer");
            body(
                p,
                s.estimate.as_ref().err().map_or("", String::as_str),
                TEXT,
            );
            note(p);
            row(p, |p| {
                buttons.push(button(p, fonts, Act::LoadZip, "Choose a zip\u{2026}", true));
                buttons.push(button(p, fonts, Act::Discord, "Get help on Discord", false));
            });
            p.spawn(text(DISCORD, &fonts.regular, SMALL, MUTED));
        }
    }
    buttons
}

fn checkbox(
    p: &mut ChildSpawnerCommands,
    fonts: &Fonts,
    act: Act,
    on: bool,
    label: &str,
) -> Entity {
    p.spawn((
        RelativeCursorPosition::default(),
        act,
        Node {
            align_self: AlignSelf::FlexStart,
            align_items: AlignItems::Center,
            column_gap: Val::VMin(1.5),
            padding: UiRect::all(Val::VMin(0.8)),
            border_radius: BorderRadius::all(Val::VMin(1.0)),
            ..default()
        },
        Outline::new(Val::VMin(0.6), Val::VMin(0.5), Color::NONE),
    ))
    .with_children(|p| {
        p.spawn((
            Node {
                width: Val::VMin(3.2),
                height: Val::VMin(3.2),
                flex_shrink: 0.0,
                border: UiRect::all(Val::VMin(0.5)),
                padding: UiRect::all(Val::VMin(0.4)),
                ..default()
            },
            BorderColor::all(TEXT),
        ))
        .with_child((
            Node {
                width: percent(100),
                height: percent(100),
                ..default()
            },
            BackgroundColor(if on { ACCENT } else { Color::NONE }),
        ));
        p.spawn(text(label, &fonts.regular, SMALL, TEXT));
    })
    .id()
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    mut setup: ResMut<Setup>,
    fonts: Res<Fonts>,
    roots: Query<Entity, With<Root>>,
    mut outlines: Query<&mut Outline>,
    mut bars: Query<&mut Node, With<Bar>>,
    mut texts: Query<(&mut Text, &Live)>,
) {
    if setup.dirty {
        setup.dirty = false;
        roots.iter().for_each(|e| commands.entity(e).despawn());
        let mut buttons = Vec::new();
        commands
            .spawn((
                Root,
                Node {
                    width: percent(100),
                    height: percent(100),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(BACKGROUND),
                GlobalZIndex(100),
            ))
            .with_children(|r| {
                r.spawn((
                    Node {
                        width: percent(92),
                        max_width: Val::VMin(150.0),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::VMin(1.8),
                        padding: UiRect::all(Val::VMin(4.5)),
                        border_radius: BorderRadius::all(Val::VMin(2.0)),
                        ..default()
                    },
                    BackgroundColor(PANEL),
                ))
                .with_children(|p| buttons = content(p, &setup, &fonts));
            });
        // The same button keeps the focus when its screen is drawn again (a ticked box, a note).
        let focus =
            setup.buttons.get(setup.focus).is_some() && buttons.len() == setup.buttons.len();
        setup.focus = if focus { setup.focus } else { 0 };
        setup.buttons = buttons;
    }
    for (i, e) in setup.buttons.iter().enumerate() {
        if let Ok(mut o) = outlines.get_mut(*e) {
            o.color = if i == setup.focus { TEXT } else { Color::NONE };
        }
    }
    if setup.screen != Screen::Running {
        return;
    }
    let p = setup.progress.as_ref();
    for mut bar in &mut bars {
        bar.width = percent(100.0 * p.map_or(0.0, |p| p.fraction.clamp(0.0, 1.0)));
    }
    for (mut t, live) in &mut texts {
        let s = match (live, p) {
            (Live::Step, _) if setup.cancelling => "Cancelling\u{2026}".to_owned(),
            (Live::Step, Some(p)) => p.step.clone(),
            (Live::Step, None) => "Getting ready\u{2026}".to_owned(),
            (Live::Time, Some(p)) => times(&later(p, setup.progress_at.elapsed())),
            (Live::Time, None) => String::new(),
        };
        if t.0 != s {
            t.0 = s;
        }
    }
}

/// "about 10 to 30 minutes, depending on your computer": `slow` is what our slowest test computer needs, a 2022
/// laptop takes under half of it.
fn takes(slow: u32) -> String {
    let five = |m: f32| ((m / 5.0).round() as u32 * 5).max(5);
    let (from, to) = (five(slow as f32 * 0.4), five(slow as f32));
    format!("about {from} to {to} minutes, depending on your computer,")
}

/// "It downloads 118 MB of tools for that: Python 3.12 and .NET from github.com and example.com."
fn downloads(e: &Estimate) -> String {
    let bytes = e.downloads.iter().map(|d| d.bytes).sum();
    let list = |all: Vec<&str>| match all.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => all.concat(),
    };
    let what = |d: &'_ engine::Download| d.what.find(" (").unwrap_or(d.what.len());
    let mut from: Vec<&str> = e.downloads.iter().map(|d| d.from.as_str()).collect();
    from.sort();
    from.dedup();
    format!(
        "It downloads {} of tools for that: {}, from {}.",
        size(bytes),
        list(e.downloads.iter().map(|d| &d.what[..what(d)]).collect()),
        list(from)
    )
}

/// "about 12 minutes".
fn minutes(m: u32) -> String {
    match m {
        0 | 1 => "about a minute".into(),
        2..90 => format!("about {m} minutes"),
        _ => format!("about {} hours", (m + 30) / 60),
    }
}

/// Bytes as a player reads them: "6.2 GB", "350 MB".
fn size(bytes: u64) -> String {
    let (gb, mb) = (bytes as f64 / 1e9, bytes as f64 / 1e6);
    if gb >= 10.0 {
        format!("{gb:.0} GB")
    } else if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else if mb >= 1.0 {
        format!("{mb:.0} MB")
    } else {
        "less than 1 MB".into()
    }
}

/// The progress `since` after it came, when nothing newer did: the clock goes on, the step does not.
fn later(p: &Progress, since: Duration) -> Progress {
    Progress {
        elapsed: p.elapsed + since,
        remaining: p.remaining.map(|r| r.saturating_sub(since)),
        ..p.clone()
    }
}

/// "40% done · 3:05 so far · about 9 minutes left".
fn times(p: &Progress) -> String {
    let s = p.elapsed.as_secs();
    let left = match p.remaining {
        None => "working out the time left".into(),
        Some(d) if d < Duration::from_secs(60) => "less than a minute left".into(),
        Some(d) => format!("{} left", minutes(d.as_secs().div_ceil(60) as u32)),
    };
    let done = (p.fraction.clamp(0.0, 1.0) * 100.0).floor();
    format!(
        "{done}% done \u{b7} {}:{:02} so far \u{b7} {left}",
        s / 60,
        s % 60
    )
}

pub struct SetupPlugin;

impl Plugin for SetupPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, fonts.run_if(resource_exists::<Setup>))
            .add_systems(
                Update,
                // Each system asks: `poll` removes `Setup` when the setup is done.
                (input, poll, draw)
                    .chain()
                    .distributive_run_if(resource_exists::<Setup>),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screens_come_first_only_when_needed() {
        // A player's run whose files would come from the player's folder: only when they are not ready.
        assert!(needed(false, false, false, true, false));
        assert!(!needed(false, false, false, true, true));
        // Files next to the binary or in the repository, folders given, unattended runs: never.
        assert!(!needed(false, false, false, false, false));
        assert!(!needed(false, false, true, true, false));
        assert!(!needed(false, true, false, true, false));
        // `--repair`: always.
        assert!(needed(true, true, true, false, true));
    }

    #[test]
    fn unattended_runs_and_given_folders_skip_the_screens() {
        let Some(dir) = engine::player_dir() else {
            return;
        };
        let player = dir.join("data").to_string_lossy().into_owned();
        let cli = |s: &str| crate::cli::parse(s.split_whitespace().map(String::from)).unwrap();
        for c in ["--auto quit", "--mode Practice", "--exit-at 5", "--data /d"] {
            assert!(wanted(&cli(c), false, &player, &player).is_none(), "{c}");
        }
        assert!(wanted(&cli(""), true, &player, &player).is_none());
        assert!(wanted(&cli(""), false, "/elsewhere", "/elsewhere").is_none());
        assert!(wanted(&cli("--auto quit --repair"), false, "/a", "/d").is_some());
    }

    #[test]
    fn sizes_and_times_read_plainly() {
        assert_eq!(size(6_240_000_000), "6.2 GB");
        assert_eq!(size(12_600_000_000), "13 GB");
        assert_eq!(size(350_400_000), "350 MB");
        assert_eq!(size(20_000), "less than 1 MB");
        assert_eq!(minutes(1), "about a minute");
        assert_eq!(minutes(12), "about 12 minutes");
        assert_eq!(minutes(150), "about 3 hours");
        assert_eq!(
            takes(29),
            "about 10 to 30 minutes, depending on your computer,"
        );
        let d = |what: &str, from: &str| engine::Download {
            what: what.into(),
            from: from.into(),
            bytes: 10_000_000,
        };
        let e = Estimate {
            minutes: 1,
            disk_bytes: 1,
            temp_bytes: 1,
            downloads: vec![
                d("Python 3 (runs the converters)", "github.com"),
                d(".NET 10 (reads the code)", "example.com"),
                d("AssetRipper 2", "github.com"),
            ],
        };
        assert_eq!(
            downloads(&e),
            "It downloads 30 MB of tools for that: Python 3, .NET 10 and AssetRipper 2, from example.com and github.com."
        );
        let p = |fraction, elapsed, remaining: Option<u64>| Progress {
            fraction,
            step: String::new(),
            elapsed: Duration::from_secs(elapsed),
            remaining: remaining.map(Duration::from_secs),
        };
        assert_eq!(
            times(&p(0.405, 185, Some(500))),
            "40% done \u{b7} 3:05 so far \u{b7} about 9 minutes left"
        );
        assert_eq!(
            times(&p(0.0, 5, None)),
            "0% done \u{b7} 0:05 so far \u{b7} working out the time left"
        );
        assert_eq!(
            times(&p(0.99, 61, Some(30))),
            "99% done \u{b7} 1:01 so far \u{b7} less than a minute left"
        );
        // Between two reports the clock runs on.
        let wait = Duration::from_secs(90);
        assert_eq!(
            times(&later(&p(0.405, 185, Some(500)), wait)),
            "40% done \u{b7} 4:35 so far \u{b7} about 7 minutes left"
        );
        assert_eq!(
            later(&p(0.5, 1, Some(10)), wait).remaining,
            Some(Duration::ZERO)
        );
    }
}
