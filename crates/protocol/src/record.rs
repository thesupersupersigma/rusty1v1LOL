//! Session recordings: what the client drew and what the network did, for `tools/session-report`.
//! The native client writes one with `--record <file>`, the web client records while F4 is on and
//! downloads the file when it is switched off.
//!
//! Format: JSON lines, one [`Record`] per line, tagged by `"k"`. Times are seconds since the
//! recording started (the client's real clock); positions are metres in Bevy space. A `start`
//! line comes first. Example:
//!
//! ```text
//! {"k":"start","version":"0.7.0","platform":"linux","online":true,"me":0,"tick_dt":0.05}
//! {"k":"input","t":0.051,"label":812,"input":{"player":0,"move_x":0.0,"move_y":1.0,...}}
//! {"k":"snapshot","t":0.06,"tick":811,"lead":1,"server":[1.0,0.59,2.0],"predicted":[1.0,0.59,2.0],"correction":0.0}
//! {"k":"frame","t":0.066,"dt":0.0167,"alpha":0.31,"ticks":1,"tick":812,"camera":[...],"yaw":1.2,"pitch":0.1,"local":[...],"remote":[[1,[...]]],"focused":true}
//! ```
use glam::Vec3;
use rusty1v1_sim::{EntityId, PlayerInput};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "k", rename_all = "snake_case")]
pub enum Record {
    Start {
        /// Client version.
        version: String,
        /// `linux`, `windows`, `macos` or `web`.
        platform: String,
        online: bool,
        /// The own player.
        me: EntityId,
        /// Seconds per sim tick.
        tick_dt: f32,
    },
    /// One drawn frame.
    Frame {
        t: f64,
        /// Seconds since the previous frame.
        dt: f32,
        /// How far between the last two ticks the frame was drawn (0..=1).
        alpha: f32,
        /// Sim ticks run during this frame.
        ticks: u32,
        /// The newest predicted tick.
        tick: u64,
        camera: Vec3,
        /// Camera look, radians.
        yaw: f32,
        pitch: f32,
        /// Where the own player's feet were drawn.
        local: Vec3,
        /// Where the other players' feet were drawn.
        remote: Vec<(EntityId, Vec3)>,
        /// The window (or browser tab) had the focus.
        focused: bool,
    },
    /// A command sent to the server, for the step that starts at tick `label`.
    Input {
        t: f64,
        label: u64,
        input: PlayerInput,
    },
    /// A snapshot that arrived.
    Snapshot {
        t: f64,
        /// The server tick it shows.
        tick: u64,
        /// How many ticks early the server held my newest command (`Snapshot::lead`).
        lead: i32,
        /// The own player's feet in it.
        server: Vec3,
        /// Where the client had predicted them for that tick, if it still knew.
        predicted: Option<Vec3>,
        /// How far the drawn own player was moved because of it (m); 0 when the prediction held.
        correction: f32,
    },
}

impl Record {
    /// One line of the file, without the newline.
    pub fn to_line(&self) -> String {
        serde_json::to_string(self).expect("records always serialize")
    }

    pub fn parse(line: &str) -> Result<Self, String> {
        serde_json::from_str(line).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_round_trip() {
        let all = [
            Record::Start {
                version: "0.7.0".into(),
                platform: "web".into(),
                online: true,
                me: 1,
                tick_dt: 0.05,
            },
            Record::Frame {
                t: 1.5,
                dt: 0.016,
                alpha: 0.25,
                ticks: 1,
                tick: 30,
                camera: Vec3::new(1.0, 2.0, 3.0),
                yaw: 0.5,
                pitch: -0.1,
                local: Vec3::X,
                remote: vec![(0, Vec3::Z)],
                focused: false,
            },
            Record::Input {
                t: 1.5,
                label: 31,
                input: PlayerInput {
                    move_y: 1.0,
                    jump: true,
                    ..Default::default()
                },
            },
            Record::Snapshot {
                t: 1.6,
                tick: 30,
                lead: 1,
                server: Vec3::Y,
                predicted: None,
                correction: 0.0,
            },
        ];
        for r in all {
            let line = r.to_line();
            assert!(line.starts_with("{\"k\":"), "{line}");
            assert_eq!(Record::parse(&line).unwrap(), r);
        }
        assert!(Record::parse("{\"k\":\"nope\"}").is_err());
    }
}
