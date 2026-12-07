//! `--screenshot`, `--screenshot-at` and `--exit-at`, and the frame time of such a run.
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::view::screenshot::{save_to_disk, Screenshot, ScreenshotCaptured};
use std::path::PathBuf;

use crate::sim::Sim;

/// Frames to wait for outstanding screenshots after the last tick before giving up.
const PATIENCE: u32 = 600;
/// Frames left out of the timing: pipelines and uploads happen in them.
const WARMUP: usize = 5;

#[derive(Resource, Default)]
pub struct Capture {
    /// Still to be taken.
    shots: Vec<(PathBuf, u64)>,
    exit_at: Option<u64>,
    requested: u32,
    saved: u32,
    waited: u32,
    last_frame: Option<Instant>,
    /// Milliseconds per frame since the match started.
    frames: Vec<f64>,
}

impl Capture {
    pub fn new(shots: Vec<(PathBuf, u64)>, exit_at: Option<u64>) -> Self {
        Self {
            shots,
            exit_at,
            ..default()
        }
    }

    pub fn exit_at(&self) -> Option<u64> {
        self.exit_at
    }

    /// The sim must not step past `--exit-at`.
    pub fn finished(&self, tick: u64) -> bool {
        self.exit_at.is_some_and(|e| tick >= e)
    }

    /// Files whose tick has been reached, removed from the list.
    fn due(&mut self, tick: u64) -> Vec<PathBuf> {
        let (due, later) = std::mem::take(&mut self.shots)
            .into_iter()
            .partition(|s| s.1 <= tick);
        self.shots = later;
        let due: Vec<(PathBuf, u64)> = due;
        due.into_iter().map(|s| s.0).collect()
    }
}

fn summary(frames: &[f64]) -> Option<String> {
    let mut f = frames
        .get(WARMUP.min(frames.len().saturating_sub(1))..)?
        .to_vec();
    f.sort_by(f64::total_cmp);
    let (first, last) = (*f.first()?, *f.last()?);
    let mean = f.iter().sum::<f64>() / f.len() as f64;
    Some(format!("frame time over {} frames: mean {mean:.1} ms, median {:.1} ms, min {first:.1} ms, max {last:.1} ms", f.len(), f[f.len() / 2]))
}

fn capture(
    mut commands: Commands,
    sim: Res<Sim>,
    mut c: ResMut<Capture>,
    mut exit: MessageWriter<AppExit>,
) {
    let tick = sim.played();
    if tick == 0 {
        return;
    }
    let now = Instant::now();
    if let Some(last) = c.last_frame.replace(now) {
        if !c.finished(tick) {
            c.frames.push((now - last).as_secs_f64() * 1000.0);
        }
    }
    for path in c.due(tick) {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            if let Err(e) = std::fs::create_dir_all(dir) {
                error!("{}: {e}", dir.display());
            }
        }
        // The file must be new, or an old picture would pass for this one.
        let _ = std::fs::remove_file(&path);
        info!("screenshot at tick {tick}: {}", path.display());
        c.requested += 1;
        // One observer, so that the file is written before it is counted.
        let (written, mut save) = (path.clone(), save_to_disk(path));
        commands.spawn(Screenshot::primary_window()).observe(
            move |shot: On<ScreenshotCaptured>, mut c: ResMut<Capture>| {
                save(shot);
                if written.is_file() {
                    c.saved += 1;
                }
            },
        );
    }
    if !c.finished(tick) {
        return;
    }
    let done = c.saved == c.requested;
    c.waited += 1;
    if done || c.waited > PATIENCE {
        if let Some(s) = summary(&c.frames) {
            info!("{s}");
        }
        info!(
            "exit at tick {tick}: {} of {} screenshots saved, state hash {:016x}",
            c.saved,
            c.requested,
            sim.world().state_hash()
        );
        exit.write(if done {
            AppExit::Success
        } else {
            AppExit::error()
        });
    }
}

pub struct CapturePlugin;

impl Plugin for CapturePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Capture>()
            .add_systems(Last, capture.run_if(resource_exists::<Sim>));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shots_come_due_once_and_the_run_ends() {
        let mut c = Capture::new(vec![("a".into(), 3), ("b".into(), 9)], Some(9));
        assert!(c.due(2).is_empty());
        assert_eq!(c.due(4), [PathBuf::from("a")]);
        assert!(c.due(4).is_empty() && !c.finished(8) && c.finished(9));
        assert_eq!(c.due(9), [PathBuf::from("b")]);
        assert!(!Capture::default().finished(u64::MAX));
    }

    #[test]
    fn frame_times_skip_the_warm_up() {
        let mut f = vec![1000.0; WARMUP];
        f.extend([10.0, 30.0, 20.0]);
        let s = summary(&f).unwrap();
        assert!(
            s.contains("over 3 frames: mean 20.0 ms, median 20.0 ms, min 10.0 ms, max 30.0 ms"),
            "{s}"
        );
        assert!(summary(&[]).is_none());
    }
}
