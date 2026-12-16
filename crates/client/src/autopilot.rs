//! `--auto <steps>` (web: `&auto=`): a test driver for the menus and the match flow, so that screenshots
//! and the two-client online flow can run unattended (`docs/port/ui.md` §9). Steps, separated by `;`:
//!
//! * `click:<screen>/<path>` waits until that node of a converted screen is shown and enabled, then clicks
//!   it (`<path>` relative to the screen's root; `click:<screen>/` + a bare name finds it anywhere below)
//! * `type:<text>` types into the text field that is shown
//! * `field:<screen>/<path>=<text>` types into that text field and leaves it (its end of edit)
//! * `until:<screen>/<path>` waits until the node is shown; `until:match` until a match runs
//! * `wait:<seconds>`, `shot:<file.png>` (waits for the frame to be written), `quit`
//! * `bot:shooter` / `bot:builder` lets a scripted player (`rusty1v1_protocol::bot`) play the match
//! * `release` lets go of the mouse (the pause menu comes up)
//!
//! A step that waits more than 180 s fails the run.
use bevy::input::gamepad::{
    GamepadConnection, GamepadConnectionEvent, RawGamepadAxisChangedEvent,
    RawGamepadButtonChangedEvent, RawGamepadEvent,
};
use bevy::prelude::*;
use bevy::render::view::screenshot::{save_to_disk, Screenshot, ScreenshotCaptured};
use bevy::window::{CursorGrabMode, CursorOptions};
use rusty1v1_protocol::bot::{Bot, Role};
use std::time::Duration;

use crate::sim::Sim;
use crate::ui::{shown, Clicked, Disabled, TextField, Tree, UiPart};

const PATIENCE: Duration = Duration::from_secs(180);

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Click(String, String),
    Type(String),
    /// `field:<screen>/<path>=<text>`: that field focused with `text` for a frame, then left (`m_OnEndEdit`).
    Field(String, String, String),
    Until(String, String),
    UntilMatch,
    Wait(f32),
    /// `shot:<file>` after the screen settled (1.5 s); `snap:<file>` at once (a screen that is gone soon).
    Shot(String, bool),
    Bot(Role),
    Release,
    Quit,
    Dump(String, String),
    /// `mode:<name>`: the mode the lobby plays, as a mode card click sets it (`ModeInfo` name).
    Mode(String),
    /// `pad:` connects a virtual gamepad; `pad:<button>` presses one (`RightTrigger`, Rewired names,
    /// `pad.rs`), `pad:-<button>` lets it go (Task 18: the gamepad without a device); `pad:LeftStickY=-1` sets a
    /// stick axis (Task 20).
    Pad(String),
}

pub fn parse(s: &str) -> Result<Vec<Step>, String> {
    s.split(';')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| {
            let (k, v) = x.split_once(':').unwrap_or((x, ""));
            let node = || {
                v.split_once('/')
                    .map(|(a, b)| (a.to_owned(), b.to_owned()))
                    .ok_or_else(|| format!("--auto {x:?}: expected <screen>/<path>"))
            };
            Ok(match k {
                "click" => {
                    let (a, b) = node()?;
                    Step::Click(a, b)
                }
                "until" if v == "match" => Step::UntilMatch,
                "until" => {
                    let (a, b) = node()?;
                    Step::Until(a, b)
                }
                "type" => Step::Type(v.to_owned()),
                "field" => {
                    let (at, text) = v
                        .split_once('=')
                        .ok_or_else(|| format!("--auto {x:?}: expected <screen>/<path>=<text>"))?;
                    let (a, b) = at
                        .split_once('/')
                        .ok_or_else(|| format!("--auto {x:?}: expected <screen>/<path>=<text>"))?;
                    Step::Field(a.to_owned(), b.to_owned(), text.to_owned())
                }
                "wait" => Step::Wait(v.parse().map_err(|e| format!("--auto {x:?}: {e}"))?),
                "shot" => Step::Shot(v.to_owned(), true),
                "snap" => Step::Shot(v.to_owned(), false),
                "bot" => Step::Bot(match v {
                    "shooter" => Role::Shooter,
                    "builder" => Role::Builder,
                    _ => return Err(format!("--auto {x:?}: bot:shooter or bot:builder")),
                }),
                "release" => Step::Release,
                "dump" => {
                    let (a, b) = node()?;
                    Step::Dump(a, b)
                }
                "quit" => Step::Quit,
                "mode" => Step::Mode(v.to_owned()),
                "pad" => Step::Pad(v.to_owned()),
                _ => return Err(format!("--auto: unknown step {x:?}")),
            })
        })
        .collect()
}

#[derive(Resource)]
pub struct Autopilot {
    steps: Vec<Step>,
    at: usize,
    /// Time spent on the current step.
    waited: Duration,
    shot_pending: bool,
    shot_done: std::sync::Arc<std::sync::atomic::AtomicBool>,
    bot: Option<Role>,
    pad: Option<Entity>,
    /// A `field:` step has typed and focused its field (the next frame leaves it).
    typing: bool,
}

impl Autopilot {
    pub fn new(steps: Vec<Step>) -> Self {
        Self {
            steps,
            at: 0,
            waited: Duration::ZERO,
            shot_pending: false,
            shot_done: Default::default(),
            bot: None,
            pad: None,
            typing: false,
        }
    }
}

/// The shown node at `screen`/`path` (a path without `/` matches a node of that name anywhere).
fn find(
    trees: &Query<(Entity, &Tree)>,
    nodes: &Query<(&Node, Option<&Visibility>, Option<&ChildOf>)>,
    screen: &str,
    path: &str,
) -> Option<Entity> {
    // A copy spawned as a tree of its own (`choose_mode/Casual/SmallButtons/extra5`): its nodes by the full path.
    let full = format!("{screen}/{path}");
    let copies = trees.iter().filter_map(|(_, t)| {
        let rest = full.strip_prefix(t.screen.as_str())?.strip_prefix('/')?;
        t.get(rest)
    });
    trees
        .iter()
        .filter(|(_, t)| t.screen == screen)
        .flat_map(|(_, t)| {
            t.get(path)
                .into_iter()
                .chain(
                    if path.contains('/') {
                        None
                    } else {
                        Some(t.named(path))
                    }
                    .into_iter()
                    .flatten()
                    .map(|x| x.1),
                )
                .collect::<Vec<_>>()
        })
        .chain(copies)
        .find(|&e| shown(e, nodes))
}

#[allow(clippy::too_many_arguments)]
fn drive(
    mut commands: Commands,
    mut pilot: ResMut<Autopilot>,
    time: Res<Time<Real>>,
    trees: Query<(Entity, &Tree)>,
    nodes: Query<(&Node, Option<&Visibility>, Option<&ChildOf>)>,
    parts: Query<(&UiPart, Has<Disabled>)>,
    mut fields: Query<(Entity, &mut TextField)>,
    sim: Option<ResMut<Sim>>,
    mut cursor: Query<&mut CursorOptions>,
    computed: Query<&ComputedNode>,
    mut clicked: MessageWriter<Clicked>,
    mut exit: MessageWriter<AppExit>,
    mut profile: ResMut<crate::profile::Profile>,
    mut raw: MessageWriter<RawGamepadEvent>,
    mut connect: MessageWriter<GamepadConnectionEvent>,
) {
    let mut sim = sim;
    if let (Some(role), Some(s)) = (pilot.bot, sim.as_mut()) {
        if s.bot.is_none() {
            s.bot = Some(Bot::new(role));
        }
    }
    let Some(step) = pilot.steps.get(pilot.at).cloned() else {
        return;
    };
    pilot.waited += time.delta();
    if pilot.waited > PATIENCE {
        error!(
            "--auto: step {} ({step:?}) did not happen in {PATIENCE:?}",
            pilot.at + 1
        );
        exit.write(AppExit::error());
        pilot.at = usize::MAX;
        return;
    }
    let done = match &step {
        Step::Click(screen, path) => {
            match find(&trees, &nodes, screen, path).filter(|e| !parts.get(*e).is_ok_and(|p| p.1)) {
                Some(e) => {
                    let part = parts.get(e).map(|p| p.0.path.clone()).unwrap_or_default();
                    info!("--auto: click {screen}/{part}");
                    clicked.write(Clicked {
                        screen: screen.clone(),
                        path: part,
                        entity: e,
                    });
                    true
                }
                None => false,
            }
        }
        Step::Until(screen, path) => find(&trees, &nodes, screen, path).is_some(),
        Step::UntilMatch => sim.is_some(),
        Step::Mode(m) => {
            profile.mode.clone_from(m);
            true
        }
        Step::Pad(b) if b.is_empty() => {
            let e = commands.spawn_empty().id();
            pilot.pad = Some(e);
            let connected = GamepadConnection::Connected {
                name: "autopilot".into(),
                vendor_id: None,
                product_id: None,
            };
            // As `bevy_gilrs` does: `gamepad_connection_system` makes it a `Gamepad`.
            connect.write(GamepadConnectionEvent::new(e, connected));
            true
        }
        // `pad:LeftStickY=-1`: a stick axis (Task 20, the menus' navigation).
        Step::Pad(b) if b.contains('=') => {
            let (name, v) = b.split_once('=').unwrap_or_default();
            let axis = [
                ("LeftStickX", GamepadAxis::LeftStickX),
                ("LeftStickY", GamepadAxis::LeftStickY),
                ("RightStickX", GamepadAxis::RightStickX),
                ("RightStickY", GamepadAxis::RightStickY),
            ]
            .into_iter()
            .find(|a| a.0 == name);
            if let (Some(e), Some((_, axis)), Ok(v)) = (pilot.pad, axis, v.parse()) {
                let event = RawGamepadAxisChangedEvent::new(e, axis, v);
                raw.write(RawGamepadEvent::Axis(event));
            }
            true
        }
        Step::Pad(b) => {
            let (name, value) = b.strip_prefix('-').map_or((b.as_str(), 1.0), |n| (n, 0.0));
            if let (Some(e), Some(button)) = (pilot.pad, crate::pad::button(name)) {
                let event = RawGamepadButtonChangedEvent::new(e, button, value);
                raw.write(RawGamepadEvent::Button(event));
            }
            true
        }
        Step::Type(text) => {
            let target = fields.iter().map(|f| f.0).find(|&e| shown(e, &nodes));
            if let Some((_, mut f)) = target.and_then(|e| fields.get_mut(e).ok()) {
                f.value = text.clone();
                true
            } else {
                false
            }
        }
        Step::Field(screen, path, text) => {
            let target = find(&trees, &nodes, screen, path);
            match target.and_then(|e| fields.get_mut(e).ok()) {
                Some((_, mut f)) if pilot.typing => {
                    f.focused = false;
                    pilot.typing = false;
                    true
                }
                Some((_, mut f)) => {
                    info!("--auto: field {screen}/{path} = {text}");
                    f.value = text.clone();
                    f.focused = true;
                    pilot.typing = true;
                    false
                }
                None => false,
            }
        }
        Step::Wait(s) => pilot.waited.as_secs_f32() >= *s,
        Step::Shot(file, settle) => {
            if !pilot.shot_pending || cfg!(target_arch = "wasm32") {
                // Let the screen settle (layout, images, the frame after a click) first.
                if *settle && pilot.waited < Duration::from_millis(1500) {
                    return;
                }
                // The browser cannot write files: the test harness (tools/web-smoke.mjs) takes the
                // picture when it reads this line, and gets 2 s for it.
                if cfg!(target_arch = "wasm32") {
                    if pilot.waited < Duration::from_millis(3500) {
                        if !pilot.shot_pending {
                            info!("--auto: mark {file}");
                            pilot.shot_pending = true;
                        }
                        return;
                    }
                    pilot.shot_pending = false;
                    pilot.at += 1;
                    pilot.waited = Duration::ZERO;
                    return;
                }
                let path = std::path::PathBuf::from(file);
                if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::remove_file(&path);
                let done = pilot.shot_done.clone();
                done.store(false, std::sync::atomic::Ordering::Relaxed);
                let mut save = save_to_disk(path);
                commands.spawn(Screenshot::primary_window()).observe(
                    move |shot: On<ScreenshotCaptured>| {
                        save(shot);
                        done.store(true, std::sync::atomic::Ordering::Relaxed);
                    },
                );
                info!("--auto: screenshot {file}");
                pilot.shot_pending = true;
                false
            } else if pilot.shot_done.load(std::sync::atomic::Ordering::Relaxed) {
                pilot.shot_pending = false;
                true
            } else {
                false
            }
        }
        Step::Bot(role) => {
            pilot.bot = Some(*role);
            if let Some(s) = sim.as_mut() {
                s.bot = Some(Bot::new(*role));
            }
            true
        }
        Step::Release => {
            for mut c in &mut cursor {
                c.grab_mode = CursorGrabMode::None;
                c.visible = true;
            }
            true
        }
        Step::Dump(screen, path) => {
            let mut at = trees
                .iter()
                .find(|(_, t)| t.screen == *screen)
                .and_then(|(_, t)| t.get(path));
            while let Some(e) = at {
                let (n, v, p) = nodes.get(e).map_or((None, None, None), |(n, v, p)| {
                    (
                        Some((n.display, n.width, n.height)),
                        v.copied(),
                        p.map(ChildOf::parent),
                    )
                });
                let c = computed.get(e).ok().map(|c| (c.size(), c.is_empty()));
                info!("--auto: dump {e} node {n:?} vis {v:?} computed {c:?}");
                at = p;
            }
            true
        }
        Step::Quit => {
            info!("--auto: done");
            exit.write(AppExit::Success);
            true
        }
    };
    if done {
        pilot.at += 1;
        pilot.waited = Duration::ZERO;
    }
}

pub struct AutopilotPlugin;

impl Plugin for AutopilotPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            drive
                .run_if(resource_exists::<Autopilot>)
                .before(crate::menu::MenuSet),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_parse() {
        let s = parse("click:lobby/BottomPanel/PlayButtonParent/PlayButton; type:Super;wait:1.5;until:match;bot:shooter;shot:a/b.png;release;quit").unwrap();
        assert_eq!(s.len(), 8);
        assert_eq!(
            s[0],
            Step::Click(
                "lobby".into(),
                "BottomPanel/PlayButtonParent/PlayButton".into()
            )
        );
        assert_eq!(s[3], Step::UntilMatch);
        assert_eq!(s[4], Step::Bot(Role::Shooter));
        assert!(parse("click:nopath").is_err() && parse("fly:1").is_err());
        assert_eq!(
            parse("field:lobby/A/Champ Level=7").unwrap(),
            [Step::Field(
                "lobby".into(),
                "A/Champ Level".into(),
                "7".into()
            )]
        );
        assert!(parse("field:lobby/A").is_err());
    }
}
