//! The first window fits the screen. 1280x720 at 200 % scaling is 2560x1440 pixels: on a 2560x1600 laptop the
//! system's place for a new window left its right side, close button and bottom off the screen. Native only.
use bevy::prelude::*;
use bevy::window::{Monitor, MonitorSelection, PrimaryMonitor, PrimaryWindow, WindowPosition};

/// How much of the monitor's width and height the window may take; the title bar and the taskbar need the rest.
const SHARE: f32 = 0.85;

/// The size with the same shape that fits, or `None` when the window fits as it is (both in logical pixels).
fn fitted(window: Vec2, monitor: Vec2) -> Option<Vec2> {
    let scale = (monitor * SHARE / window).min_element();
    (scale > 0.0 && scale < 1.0).then(|| (window * scale).floor())
}

/// Once, as soon as the window and the monitor are known.
fn fit(
    mut done: Local<bool>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    monitors: Query<&Monitor, With<PrimaryMonitor>>,
) {
    if *done {
        return;
    }
    let (Ok(mut window), Ok(monitor)) = (windows.single_mut(), monitors.single()) else {
        return;
    };
    *done = true;
    let screen = monitor.physical_size().as_vec2() / monitor.scale_factor as f32;
    if let Some(size) = fitted(window.size(), screen) {
        window.resolution.set(size.x, size.y);
        window.position = WindowPosition::Centered(MonitorSelection::Primary);
    }
}

pub struct WindowFitPlugin;

impl Plugin for WindowFitPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, fit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_window_too_big_for_the_screen_shrinks() {
        let window = Vec2::new(1280.0, 720.0);
        assert_eq!(fitted(window, Vec2::new(1920.0, 1080.0)), None);
        // A 2560x1600 laptop at 200 %, and a 1920x1080 one at 150 %.
        for monitor in [Vec2::new(1280.0, 800.0), Vec2::new(1280.0, 720.0)] {
            let size = fitted(window, monitor).unwrap();
            assert!(size.cmple(monitor * SHARE).all(), "{size}");
            assert!((size.x / size.y - 16.0 / 9.0).abs() < 0.01, "{size}");
        }
        assert_eq!(fitted(window, Vec2::ZERO), None, "no size known");
    }
}
