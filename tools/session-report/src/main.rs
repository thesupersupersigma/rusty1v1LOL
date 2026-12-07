//! `session-report <recording.jsonl>`: reads a session recording (`rusty1v1 --record`, F4 in the
//! web build; format in `rusty1v1_protocol::record`) and prints a plain-English report: frame-time
//! spikes, how often and how far the own player and the camera jumped, corrections, snapshot gaps,
//! clock drift, the other players' jitter, and which known causes the numbers point to
//! (`docs/port/client.md`, "Debug overlay and session recordings").
#![forbid(unsafe_code)]

use glam::Vec3;
use rusty1v1_protocol::record::Record;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path] = args.as_slice() else {
        eprintln!("usage: session-report <recording.jsonl>");
        return ExitCode::from(2);
    };
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("session-report: {path}: {e}");
            return ExitCode::from(2);
        }
    };
    let mut records = Vec::new();
    for (i, line) in text.lines().enumerate().filter(|l| !l.1.trim().is_empty()) {
        match Record::parse(line) {
            Ok(r) => records.push(r),
            Err(e) => {
                eprintln!("session-report: {path}:{}: {e}", i + 1);
                return ExitCode::from(2);
            }
        }
    }
    print!("{}", report(&records));
    ExitCode::SUCCESS
}

/// Sorted copy; `q` in 0..=1.
fn quantile(v: &[f32], q: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(f32::total_cmp);
    s[((s.len() - 1) as f32 * q).round() as usize]
}

fn mean(v: &[f32]) -> f32 {
    v.iter().sum::<f32>() / v.len().max(1) as f32
}

fn flat(v: Vec3) -> Vec3 {
    Vec3::new(v.x, 0.0, v.z)
}

/// How a drawn point moved frame by frame.
#[derive(Debug, Default, PartialEq)]
struct Motion {
    /// Frames in which it moved more than 1 cm.
    moving: usize,
    /// Per-frame speed spread while moving (std / mean).
    spread: f32,
    /// Frames where it moved more than 3x its median speed and over 20 cm: a visible jump.
    jumps: usize,
    largest_jump: f32,
    /// Frames where it went back against the way it had just moved.
    backwards: usize,
    /// Frames where it stopped dead between two moving frames.
    stalls: usize,
}

fn motion(points: &[(f32, Vec3)]) -> Motion {
    let steps: Vec<(f32, Vec3)> = points
        .windows(2)
        .map(|w| (w[1].0, flat(w[1].1 - w[0].1)))
        .collect();
    let speeds: Vec<f32> = steps
        .iter()
        .filter(|s| s.1.length() > 0.01 && s.0 > 0.0)
        .map(|s| s.1.length() / s.0)
        .collect();
    let mut m = Motion {
        moving: speeds.len(),
        ..Motion::default()
    };
    if speeds.is_empty() {
        return m;
    }
    let avg = mean(&speeds);
    let var = speeds.iter().map(|s| (s - avg).powi(2)).sum::<f32>() / speeds.len() as f32;
    m.spread = var.sqrt() / avg;
    let median = quantile(&speeds, 0.5);
    for (dt, s) in &steps {
        let len = s.length();
        if len > 0.2 && len > 3.0 * median * dt {
            m.jumps += 1;
            m.largest_jump = m.largest_jump.max(len);
        }
    }
    for w in steps.windows(3) {
        let (a, b, c) = (w[0].1, w[1].1, w[2].1);
        if a.length() > 0.01 && b.length() > 0.01 && a.dot(b) < 0.0 {
            m.backwards += 1;
        }
        if a.length() > 0.01 && b.length() < 1e-4 && c.length() > 0.01 {
            m.stalls += 1;
        }
    }
    m
}

struct Frame {
    t: f64,
    dt: f32,
    ticks: u32,
    camera: Vec3,
    yaw: f32,
    local: Vec3,
    remote: Vec<(u32, Vec3)>,
    focused: bool,
}

fn report(records: &[Record]) -> String {
    let mut out = String::new();
    let o = &mut out;
    let mut frames = Vec::new();
    let mut snaps = Vec::new();
    let mut inputs = 0usize;
    let mut tick_dt = 0.05f32;
    for r in records {
        match r {
            Record::Start {
                version,
                platform,
                online,
                me,
                tick_dt: dt,
            } => {
                tick_dt = *dt;
                let _ = writeln!(
                    o,
                    "Recording of rusty1v1 {version} on {platform}, {}, player {me}.",
                    if *online { "online" } else { "offline" }
                );
            }
            Record::Frame {
                t,
                dt,
                ticks,
                camera,
                yaw,
                local,
                remote,
                focused,
                ..
            } => frames.push(Frame {
                t: *t,
                dt: *dt,
                ticks: *ticks,
                camera: *camera,
                yaw: *yaw,
                local: *local,
                remote: remote.clone(),
                focused: *focused,
            }),
            Record::Input { .. } => inputs += 1,
            Record::Snapshot {
                t,
                tick,
                lead,
                predicted,
                server,
                correction,
            } => snaps.push((
                *t,
                *tick,
                *lead,
                predicted.map(|p| p.distance(*server)),
                *correction,
            )),
        }
    }
    let (Some(first), Some(last)) = (frames.first(), frames.last()) else {
        let _ = writeln!(o, "No frames recorded.");
        return out;
    };
    let secs = (last.t - first.t).max(1e-6);
    // Play starts with the first frame that ran a tick (before it: "Starting...", the clock still).
    let started = frames.iter().find(|f| f.ticks > 0).map_or(first.t, |f| f.t);
    let _ = writeln!(
        o,
        "{:.1} s: {} frames, {} commands sent, {} snapshots received.\n",
        secs,
        frames.len(),
        inputs,
        snaps.len()
    );
    let mut causes: Vec<String> = Vec::new();

    // Frame times.
    let ms: Vec<f32> = frames.iter().skip(1).map(|f| f.dt * 1000.0).collect();
    let median = quantile(&ms, 0.5);
    let spike = (2.0 * median).max(50.0);
    let (starting, spikes): (Vec<&Frame>, Vec<&Frame>) = frames
        .iter()
        .skip(1)
        .filter(|f| f.dt * 1000.0 > spike)
        .partition(|f| f.t < started);
    let _ = writeln!(
        o,
        "FRAMES: {:.0} fps on average; frame time median {median:.1} ms, 99th percentile {:.1} ms, worst {:.1} ms.",
        frames.len() as f64 / secs,
        quantile(&ms, 0.99),
        quantile(&ms, 1.0)
    );
    let _ = writeln!(
        o,
        "  {} frames took over {spike:.0} ms{}",
        spikes.len(),
        if spikes.is_empty() {
            ".".to_string()
        } else {
            format!(
                ", at {}.",
                spikes
                    .iter()
                    .take(8)
                    .map(|f| format!("{:.1} s ({:.0} ms)", f.t - first.t, f.dt * 1000.0))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
    );
    if !starting.is_empty() {
        let _ = writeln!(
            o,
            "  While starting (before the first tick, behind \"Starting...\"): {} slow frames, the longest {:.0} ms.",
            starting.len(),
            starting.iter().map(|f| f.dt * 1000.0).fold(0.0, f32::max)
        );
    }
    let unfocused = frames.iter().filter(|f| !f.focused).count();
    let gaps = frames.iter().filter(|f| f.dt > 0.25).count();
    if unfocused == frames.len() {
        let _ = writeln!(
            o,
            "  The window never had the focus (a headless run?); {gaps} pauses over 250 ms."
        );
    } else if unfocused > 0 || gaps > 0 {
        let _ = writeln!(
            o,
            "  The window was unfocused for {unfocused} frames; {gaps} pauses over 250 ms (a hidden tab draws nothing)."
        );
        causes.push(format!(
            "6 (background tab): {unfocused} unfocused frames, {gaps} pauses over 250 ms."
        ));
    }
    let mut per_frame = BTreeMap::new();
    for f in &frames {
        *per_frame.entry(f.ticks.min(3)).or_insert(0usize) += 1;
    }
    let fast = median < 0.8 * tick_dt * 1000.0;
    let doubles = frames.iter().filter(|f| f.ticks >= 2).count();
    let _ = writeln!(
        o,
        "  Sim ticks per frame: {}.",
        per_frame
            .iter()
            .map(|(k, v)| format!("{}{k}: {v}", if *k == 3 { ">=" } else { "" }))
            .collect::<Vec<_>>()
            .join(", ")
    );
    if fast && doubles > frames.len() / 100 + 1 {
        causes.push(format!(
            "5 (frame pacing): {doubles} frames ran 2 or more ticks although frames are faster than ticks."
        ));
    }
    if !spikes.is_empty() {
        let early = spikes.iter().filter(|f| f.t - started < 3.0).count();
        causes.push(format!(
            "5 (frame pacing): {} frame-time spikes during play ({early} in its first 3 s: loading or shader compilation).",
            spikes.len()
        ));
    }

    // Own player and camera.
    let local = motion(&frames.iter().map(|f| (f.dt, f.local)).collect::<Vec<_>>());
    let camera = motion(&frames.iter().map(|f| (f.dt, f.camera)).collect::<Vec<_>>());
    let _ = writeln!(
        o,
        "\nOWN PLAYER (as drawn): moving in {} frames; speed spread {:.0} %; {} jumps (largest {:.2} m), {} steps backwards, {} stalls.",
        local.moving,
        local.spread * 100.0,
        local.jumps,
        local.largest_jump,
        local.backwards,
        local.stalls
    );
    let _ = writeln!(
        o,
        "CAMERA: speed spread {:.0} %; {} jumps (largest {:.2} m), {} steps backwards, {} stalls.",
        camera.spread * 100.0,
        camera.jumps,
        camera.largest_jump,
        camera.backwards,
        camera.stalls
    );
    let turned: Vec<&[Frame]> = frames
        .windows(2)
        .filter(|w| (w[1].yaw - w[0].yaw).abs() > 1e-5)
        .collect();
    let turned_without_tick = turned.iter().filter(|w| w[1].ticks == 0).count();
    let tickless = frames.iter().filter(|f| f.ticks == 0).count();
    let _ = writeln!(
        o,
        "  The view turned in {} frames, {} of them without a sim tick.",
        turned.len(),
        turned_without_tick
    );
    if turned.len() > 20 && tickless > frames.len() / 4 && turned_without_tick == 0 {
        causes.push(
            "1 (mouse look at tick rate): the view only turned on frames with a sim tick.".into(),
        );
    }
    if local.jumps + local.backwards + local.stalls > 0 {
        causes.push(format!(
            "2 (own player snapping): {} jumps, {} backward steps, {} stalls of the drawn own player.",
            local.jumps, local.backwards, local.stalls
        ));
    }

    // Snapshots.
    if !snaps.is_empty() {
        let errors: Vec<f32> = snaps.iter().filter_map(|s| s.3).collect();
        let wrong = errors.iter().filter(|&&e| e > 0.0).count();
        let corr: Vec<f32> = snaps.iter().map(|s| s.4).filter(|&c| c > 0.0).collect();
        let _ = writeln!(
            o,
            "\nPREDICTION: {} of {} snapshots disagreed with the prediction for their tick (largest {:.3} m, over 1 cm: {}, over 10 cm: {}).",
            wrong,
            errors.len(),
            quantile(&errors, 1.0),
            errors.iter().filter(|&&e| e > 0.01).count(),
            errors.iter().filter(|&&e| e > 0.1).count()
        );
        let _ = writeln!(
            o,
            "  Corrections of the drawn own player: {} ({:.2} per second), mean {:.3} m, largest {:.3} m.",
            corr.len(),
            corr.len() as f64 / secs,
            mean(&corr),
            quantile(&corr, 1.0)
        );
        if wrong as f64 / secs > 0.2 {
            causes.push(format!(
                "3 (reconciliation churn): {:.2} mispredicted snapshots per second.",
                wrong as f64 / secs
            ));
        }
        let gaps: Vec<f32> = snaps
            .windows(2)
            .map(|w| ((w[1].0 - w[0].0) * 1000.0) as f32)
            .collect();
        let skipped: u64 = snaps
            .windows(2)
            .map(|w| w[1].1.saturating_sub(w[0].1).saturating_sub(1))
            .sum();
        // Commands are late while joining and starting; count those apart.
        let settled = started + 2.0;
        let late = snaps.iter().filter(|s| s.2 < 0 && s.0 >= settled).count();
        let late_start = snaps.iter().filter(|s| s.2 < 0 && s.0 < settled).count();
        let leads: Vec<f32> = snaps
            .iter()
            .filter(|s| s.0 >= settled)
            .map(|s| s.2 as f32)
            .collect();
        let _ = writeln!(
            o,
            "SNAPSHOTS: {:.1} per second; gap between arrivals median {:.0} ms, 99th percentile {:.0} ms, longest {:.0} ms; {} server ticks never arrived.",
            snaps.len() as f64 / secs,
            quantile(&gaps, 0.5),
            quantile(&gaps, 0.99),
            quantile(&gaps, 1.0),
            skipped
        );
        let _ = writeln!(
            o,
            "  Input lead once playing (ticks my commands were early): min {:.0}, mean {:.1}, max {:.0}; {} snapshots say a command was late ({} more while joining and starting).",
            quantile(&leads, 0.0),
            mean(&leads),
            quantile(&leads, 1.0),
            late,
            late_start
        );
        if late > snaps.len() / 50 {
            causes.push(format!(
                "3/5 (late commands): {late} snapshots report a late command; the server guessed those ticks."
            ));
        }
        // Clock drift: server ticks against arrival time, least squares, after the last pause
        // (a pause piles snapshots up and bends the line).
        let calm_from = frames
            .iter()
            .filter(|f| f.dt > 0.25)
            .map(|f| f.t)
            .fold(settled, f64::max);
        let calm: Vec<_> = snaps.iter().filter(|s| s.0 >= calm_from).collect();
        let n = calm.len() as f64;
        if n > 20.0 {
            let (mt, mk) = (
                calm.iter().map(|s| s.0).sum::<f64>() / n,
                calm.iter().map(|s| s.1 as f64).sum::<f64>() / n,
            );
            let cov: f64 = calm.iter().map(|s| (s.0 - mt) * (s.1 as f64 - mk)).sum();
            let var: f64 = calm.iter().map(|s| (s.0 - mt).powi(2)).sum();
            let rate = cov / var.max(1e-9);
            let drift = (rate * f64::from(tick_dt) - 1.0) * 1e6;
            let _ = writeln!(
                o,
                "  Server clock: {rate:.3} ticks per second of client time ({drift:+.0} ppm against the client's clock)."
            );
        }
        if quantile(&gaps, 0.99) > 3.0 * tick_dt * 1000.0 {
            causes.push(format!(
                "8/network: snapshots arrive unevenly (99th percentile gap {:.0} ms).",
                quantile(&gaps, 0.99)
            ));
        }
    }

    // Other players.
    let mut remotes: BTreeMap<u32, Vec<(f32, Vec3)>> = BTreeMap::new();
    for f in &frames {
        for (id, p) in &f.remote {
            remotes.entry(*id).or_default().push((f.dt, *p));
        }
    }
    for (id, points) in &remotes {
        let m = motion(points);
        let _ = writeln!(
            o,
            "\nOTHER PLAYER {id} (as drawn): moving in {} frames; speed spread {:.0} %; {} jumps (largest {:.2} m), {} steps backwards, {} stalls.",
            m.moving,
            m.spread * 100.0,
            m.jumps,
            m.largest_jump,
            m.backwards,
            m.stalls
        );
        if m.jumps + m.backwards + m.stalls > m.moving / 100 + 1 {
            causes.push(format!(
                "4 (remote players): player {id} jumped {} times, stepped back {} times, stalled {} times.",
                m.jumps, m.backwards, m.stalls
            ));
        }
    }

    let _ = writeln!(
        o,
        "\nWHAT THE NUMBERS POINT TO (causes as numbered in docs/port/client.md):"
    );
    if causes.is_empty() {
        let _ = writeln!(o, "  Nothing: this session looks smooth.");
    }
    for c in causes {
        let _ = writeln!(o, "  - cause {c}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty1v1_protocol::record::Record;

    fn frame(t: f64, ticks: u32, local: Vec3, remote: Vec3) -> Record {
        Record::Frame {
            t,
            dt: 1.0 / 60.0,
            alpha: 0.0,
            ticks,
            tick: 0,
            camera: local + Vec3::Y,
            yaw: t as f32,
            pitch: 0.0,
            local,
            remote: vec![(1, remote)],
            focused: true,
        }
    }

    fn session(remote_back_every: Option<usize>) -> Vec<Record> {
        let mut r = vec![Record::Start {
            version: "0.7.0".into(),
            platform: "linux".into(),
            online: true,
            me: 0,
            tick_dt: 0.05,
        }];
        for i in 0..600 {
            let t = i as f64 / 60.0;
            let x = t as f32 * 7.5;
            let rx = match remote_back_every {
                Some(n) if i % n == 0 => x - 0.3,
                _ => x,
            };
            r.push(frame(
                t,
                u32::from(i % 3 == 0),
                Vec3::new(x, 0.0, 0.0),
                Vec3::new(rx, 0.0, 5.0),
            ));
            if i % 3 == 0 {
                r.push(Record::Snapshot {
                    t,
                    tick: i as u64 / 3,
                    lead: 1,
                    server: Vec3::ZERO,
                    predicted: Some(Vec3::ZERO),
                    correction: 0.0,
                });
            }
        }
        r
    }

    #[test]
    fn a_smooth_session_points_nowhere() {
        let text = report(&session(None));
        assert!(
            text.contains("Nothing: this session looks smooth"),
            "{text}"
        );
        assert!(text.contains("20.0 per second"), "{text}");
        assert!(text.contains("0 jumps"), "{text}");
    }

    #[test]
    fn a_popping_other_player_is_named() {
        let text = report(&session(Some(10)));
        assert!(text.contains("cause 4 (remote players)"), "{text}");
        assert!(!text.contains("cause 2"), "{text}");
    }

    #[test]
    fn motion_counts_jumps_backwards_and_stalls() {
        let dt = 0.1;
        let mut pts: Vec<(f32, Vec3)> = (0..20).map(|i| (dt, Vec3::X * i as f32)).collect();
        pts[5].1.x = 3.0; // back
        pts[10].1.x = 9.0; // stall (same as 9)
        pts[15].1.x = 25.0; // jump
        let m = motion(&pts);
        assert!(m.backwards >= 1 && m.stalls >= 1 && m.jumps >= 1, "{m:?}");
    }
}
