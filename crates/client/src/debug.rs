//! Measuring what a player feels: the F3 debug overlay (frame times, ticks, ping, snapshots,
//! prediction errors, traffic, focus) and the session recorder (`--record <file>` natively, F4 in
//! the browser), read by `tools/session-report` (`docs/port/client.md`, "Debug overlay").
use bevy::prelude::*;
use rusty1v1_protocol::record::Record;
use rusty1v1_sim::player::AvatarKind;
use std::collections::VecDeque;

use crate::scene::{Alpha, MainCamera, SceneSet};
use crate::sim::Sim;

/// Frame times are summarised over this many seconds.
const WINDOW: f64 = 5.0;

#[derive(Component)]
struct Overlay;

/// Frame times and traffic, for the overlay.
#[derive(Resource, Default)]
struct Frames {
    /// (real time, frame seconds).
    times: VecDeque<(f64, f32)>,
    /// (real time, bytes in, bytes out) once a second, for the rates.
    traffic: VecDeque<(f64, u64, u64)>,
    /// (when it ended, seconds) of the last frame over half a second: a hidden tab draws nothing.
    pause: Option<(f64, f32)>,
}

/// Where recordings go.
#[derive(Resource, Default)]
pub struct Recorder {
    /// Native: `--record <file>`.
    path: Option<std::path::PathBuf>,
    #[cfg(not(target_arch = "wasm32"))]
    file: Option<std::io::BufWriter<std::fs::File>>,
    /// Web: the recording so far.
    #[cfg(target_arch = "wasm32")]
    text: String,
}

impl Recorder {
    pub fn new(path: Option<std::path::PathBuf>) -> Self {
        Self { path, ..default() }
    }
}

fn start_record(sim: &Sim) -> Record {
    Record::Start {
        version: env!("CARGO_PKG_VERSION").into(),
        platform: if cfg!(target_arch = "wasm32") {
            "web".into()
        } else {
            std::env::consts::OS.into()
        },
        online: sim.online(),
        me: sim.me,
        tick_dt: sim.world().cfg.dt,
    }
}

fn setup(mut commands: Commands, mut sim: ResMut<Sim>, mut rec: ResMut<Recorder>) {
    commands.spawn((
        Overlay,
        Text::new(""),
        TextFont::from_font_size(13.0),
        Node {
            position_type: PositionType::Absolute,
            left: px(8),
            top: px(40),
            padding: UiRect::all(px(6)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.7)),
        Visibility::Hidden,
    ));
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(path) = rec.path.clone() {
        match std::fs::File::create(&path) {
            Ok(f) => {
                info!("recording the session to {}", path.display());
                rec.file = Some(std::io::BufWriter::new(f));
                sim.probe.recording = true;
                let start = start_record(&sim);
                sim.probe.records.push(start);
            }
            Err(e) => error!("--record {}: {e}", path.display()),
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (&mut sim, &mut rec);
}

/// Frame bookkeeping before the sim's ticks: the clock and the tick count.
fn begin(time: Res<Time<Real>>, mut sim: ResMut<Sim>, mut frames: ResMut<Frames>) {
    let now = time.elapsed_secs_f64();
    sim.set_now(now);
    sim.probe.ticks = 0;
    frames.times.push_back((now, time.delta_secs()));
    if time.delta_secs() > 0.5 {
        frames.pause = Some((now, time.delta_secs()));
    }
    while frames.times.front().is_some_and(|f| f.0 < now - WINDOW) {
        frames.times.pop_front();
    }
    let c = sim.counters();
    if frames.traffic.back().is_none_or(|t| now - t.0 >= 1.0) {
        frames.traffic.push_back((now, c.bytes_in, c.bytes_out));
        while frames.traffic.len() > 6 {
            frames.traffic.pop_front();
        }
    }
}

/// Average, 99th percentile and worst frame time in milliseconds.
fn frame_stats(times: &VecDeque<(f64, f32)>) -> (f32, f32, f32) {
    let mut ms: Vec<f32> = times.iter().map(|f| f.1 * 1000.0).collect();
    if ms.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    ms.sort_by(f32::total_cmp);
    let avg = ms.iter().sum::<f32>() / ms.len() as f32;
    let p99 = ms[((ms.len() - 1) as f32 * 0.99).round() as usize];
    (avg, p99, ms[ms.len() - 1])
}

fn text(sim: &Sim, frames: &Frames, now: f64, focused: bool, recording: &str) -> String {
    let (avg, p99, worst) = frame_stats(&frames.times);
    let p = &sim.probe;
    let span = |q: usize| q as f64 / WINDOW.min(now.max(0.001));
    let ping = p.rtt.iter().map(|r| r.1).fold(f64::INFINITY, f64::min);
    let ping = if ping.is_finite() {
        format!("{:.0} ms", ping * 1000.0)
    } else {
        "-".into()
    };
    let newest = p
        .arrivals
        .back()
        .map_or("-".into(), |t| format!("{:.0} ms", (now - t) * 1000.0));
    let last_error = p.errors.back().map_or(0.0, |e| e.1);
    let max_error = p.errors.iter().map(|e| e.1).fold(0.0, f32::max);
    let n = p.corrections.len();
    let mean = p.corrections.iter().map(|c| c.1).sum::<f32>() / n.max(1) as f32;
    let (bin, bout) = match (frames.traffic.front(), frames.traffic.back()) {
        (Some(a), Some(b)) if b.0 > a.0 => (
            (b.1 - a.1) as f64 / (b.0 - a.0) / 1000.0,
            (b.2 - a.2) as f64 / (b.0 - a.0) / 1000.0,
        ),
        _ => (0.0, 0.0),
    };
    let dt = f64::from(sim.world().cfg.dt);
    let delay = sim.interp_delay();
    format!(
        "{} fps   frame avg {avg:.1} / p99 {p99:.1} / worst {worst:.1} ms ({WINDOW:.0} s)\n\
         tick {}   ticks this frame {}\n\
         ping {ping}   input lead {} ticks\n\
         snapshots {:.1}/s   newest {newest} old\n\
         interpolation delay {delay:.2} ticks ({:.0} ms)\n\
         prediction error {last_error:.3} m (max {max_error:.3})\n\
         corrections {:.1}/s, mean {mean:.3} m\n\
         traffic in {bin:.1} KB/s, out {bout:.1} KB/s\n\
         {}{}   recording {recording}",
        if avg > 0.0 { 1000.0 / avg } else { 0.0 }.round(),
        sim.world().tick,
        p.ticks,
        sim.counters().lead,
        span(p.arrivals.len()),
        delay * dt * 1000.0,
        span(n),
        if focused {
            "window focused"
        } else {
            "WINDOW NOT FOCUSED (tab inactive?)"
        },
        frames.pause.map_or(String::new(), |(at, secs)| format!(
            "\nTAB WAS INACTIVE: no frames for {secs:.1} s, {:.0} s ago",
            now - at
        )),
    )
}

#[allow(clippy::too_many_arguments)]
fn overlay(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Real>>,
    sim: Res<Sim>,
    frames: Res<Frames>,
    rec: Res<Recorder>,
    window: Single<&Window>,
    adapter: Option<Res<bevy::render::renderer::RenderAdapterInfo>>,
    mut shown: Local<bool>,
    panel: Single<(&mut Text, &mut Visibility), With<Overlay>>,
) {
    if keys.just_pressed(KeyCode::F3) {
        *shown = !*shown;
    }
    let (mut t, mut v) = panel.into_inner();
    v.set_if_neq(if *shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if *shown {
        let recording = match (sim.probe.recording, &rec.path) {
            (true, Some(p)) => format!("to {}", p.display()),
            (true, None) => "on (F4 stops and downloads)".into(),
            (false, _) if cfg!(target_arch = "wasm32") => "off (F4)".into(),
            (false, _) => "off (--record)".into(),
        };
        t.0 = text(
            &sim,
            &frames,
            time.elapsed_secs_f64(),
            window.focused,
            &recording,
        );
        if let Some(a) = adapter {
            let backend = crate::render20::backend_name(a.backend.to_str());
            t.0 += &format!("\ngraphics {backend} ({})", a.name);
        }
    }
}

/// Notes what was drawn this frame and writes the records out.
#[allow(clippy::too_many_arguments)]
fn record(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Real>>,
    alpha: Res<Alpha>,
    window: Single<&Window>,
    camera: Single<&Transform, With<MainCamera>>,
    mut sim: ResMut<Sim>,
    mut rec: ResMut<Recorder>,
) {
    #[cfg(target_arch = "wasm32")]
    if keys.just_pressed(KeyCode::F4) {
        if sim.probe.recording {
            sim.probe.recording = false;
            let text = std::mem::take(&mut rec.text);
            let name = format!(
                "rusty1v1-{}.jsonl",
                String::from(js_sys::Date::new_0().to_iso_string()).replace(':', "-")
            );
            if let Err(e) = web::download(&name, &text) {
                error!("recording download failed: {e:?}");
            }
        } else {
            sim.probe.recording = true;
            let start = start_record(&sim);
            sim.probe.records.push(start);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = &keys;
    if !sim.probe.recording {
        return;
    }
    let me = sim.me;
    let world = sim.world();
    let remote = world
        .avatars
        .iter()
        .filter(|a| a.id != me && a.kind == AvatarKind::Human && a.alive)
        .map(|a| (a.id, sim.feet(a.id, alpha.0)))
        .collect();
    let (yaw, pitch) = rusty1v1_sim::camera::angles(*camera.forward());
    let frame = Record::Frame {
        t: time.elapsed_secs_f64(),
        dt: time.delta_secs(),
        alpha: alpha.0,
        ticks: sim.probe.ticks,
        tick: world.tick,
        camera: camera.translation,
        yaw,
        pitch,
        local: sim.feet(me, alpha.0),
        remote,
        focused: window.focused,
    };
    sim.probe.records.push(frame);
    let records = std::mem::take(&mut sim.probe.records);
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(f) = &mut rec.file {
        use std::io::Write;
        let mut ok = records
            .iter()
            .all(|r| writeln!(f, "{}", r.to_line()).is_ok());
        ok &= f.flush().is_ok();
        if !ok {
            error!("--record: cannot write; recording stopped");
            rec.file = None;
            sim.probe.recording = false;
        }
    }
    #[cfg(target_arch = "wasm32")]
    for r in records {
        rec.text.push_str(&r.to_line());
        rec.text.push('\n');
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::{JsCast, JsValue};

    /// Saves `text` as a file through the browser's download.
    pub fn download(name: &str, text: &str) -> Result<(), JsValue> {
        let parts = js_sys::Array::of1(&JsValue::from_str(text));
        let opts = web_sys::BlobPropertyBag::new();
        opts.set_type("application/x-ndjson");
        let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &opts)?;
        let url = web_sys::Url::create_object_url_with_blob(&blob)?;
        let document = web_sys::window()
            .and_then(|w| w.document())
            .ok_or("no document")?;
        let a: web_sys::HtmlAnchorElement = document.create_element("a")?.dyn_into()?;
        a.set_href(&url);
        a.set_download(name);
        a.click();
        web_sys::Url::revoke_object_url(&url)
    }
}

pub struct DebugPlugin;

impl Plugin for DebugPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Frames>()
            .init_resource::<Recorder>()
            .add_systems(Update, setup.run_if(resource_added::<Sim>))
            .add_systems(
                PreUpdate,
                begin
                    .after(bevy::input::InputSystems)
                    .run_if(resource_exists::<Sim>),
            )
            .add_systems(
                Update,
                (overlay, record)
                    .after(crate::scene::camera)
                    .in_set(SceneSet::Draw),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_times_summarise() {
        let times: VecDeque<(f64, f32)> = (0..100)
            .map(|i| (f64::from(i), if i == 50 { 0.1 } else { 0.01 }))
            .collect();
        let (avg, p99, worst) = frame_stats(&times);
        assert!((avg - 10.9).abs() < 1e-3, "{avg}");
        assert_eq!((p99, worst), (10.0, 100.0));
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn overlay_shows_every_measure() {
        let mut sim = crate::sim::tests::offline(1, None);
        sim.set_now(1.0);
        sim.step(default());
        let frames = Frames {
            pause: Some((0.5, 3.0)),
            ..default()
        };
        let t = text(&sim, &frames, 1.0, false, "off");
        for want in [
            "fps",
            "p99",
            "tick ",
            "ticks this frame 1",
            "ping",
            "input lead",
            "snapshots",
            "interpolation delay",
            "prediction error",
            "corrections",
            "traffic in",
            "NOT FOCUSED",
            "no frames for 3.0 s",
            "recording off",
        ] {
            assert!(t.contains(want), "{want} missing:\n{t}");
        }
    }
}
