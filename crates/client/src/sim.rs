//! The client's hold on the authoritative sim: steps it at its fixed rate, feeds it one
//! `PlayerInput` per tick (live or scripted) and keeps the previous positions for rendering
//! between ticks. No rules live here.
use bevy::prelude::*;
use rusty1v1_sim::camera::{Camera as SimCamera, Eye, Zoom};
use rusty1v1_sim::script::Script;
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World as SimWorld};

#[derive(Resource)]
pub struct Sim {
    pub world: SimWorld,
    pub me: EntityId,
    script: Option<Script>,
    /// Feet positions before the last tick, by avatar id.
    previous: Vec<Vec3>,
    /// My camera zoom and recoil before the last tick.
    previous_zoom: Zoom,
    previous_recoil: Vec2,
    /// Events since the renderer last drained them.
    pub events: Vec<SimEvent>,
}

impl Sim {
    /// Joins one human to a fresh world. `script` replaces live input.
    pub fn new(mut world: SimWorld, script: Option<Vec<rusty1v1_sim::script::Step>>) -> Self {
        let mut events = Vec::new();
        let me = world.add_player(&mut events);
        let yaw = world.avatar(me).map_or(0.0, |a| a.yaw);
        let previous = world.avatars.iter().map(|a| a.pos).collect();
        let previous_zoom = world.avatar(me).map_or_else(Zoom::default, |a| a.aim.zoom);
        Self {
            me,
            previous,
            previous_zoom,
            previous_recoil: Vec2::ZERO,
            events,
            script: script.map(|s| Script::new(s, yaw)),
            world,
        }
    }

    pub fn scripted(&self) -> bool {
        self.script.is_some()
    }

    /// One fixed step. `live` is ignored when a script drives the player; a finished script
    /// leaves the player standing, looking where it last looked.
    pub fn step(&mut self, live: PlayerInput) {
        self.previous = self.world.avatars.iter().map(|a| a.pos).collect();
        let me = &self.world.avatars[self.me as usize];
        (self.previous_zoom, self.previous_recoil) = (me.aim.zoom, me.kick.recoil);
        let input = match &mut self.script {
            None => PlayerInput {
                player: self.me,
                ..live
            },
            Some(script) => match script.next_tick(&mut self.world, self.me) {
                Some(t) => {
                    for n in &t.notes {
                        info!("script: {n}");
                    }
                    if t.teleported {
                        self.previous[self.me as usize] = self.world.avatars[self.me as usize].pos;
                    }
                    t.input
                }
                None => {
                    let (yaw, pitch) = script.look();
                    PlayerInput {
                        player: self.me,
                        yaw,
                        pitch,
                        ..default()
                    }
                }
            },
        };
        let events = self.world.step(&[input]);
        for e in &events {
            debug!("tick {}: {e:?}", self.world.tick);
            // A (re)spawn or a way back into the map is a jump, not a movement: do not draw the
            // way there.
            if let SimEvent::Spawned { player, pos }
            | SimEvent::Respawned { player, pos }
            | SimEvent::LeftBoundaries { player, to: pos } = *e
            {
                self.previous[player as usize] = pos;
                if player == self.me {
                    let me = &self.world.avatars[player as usize];
                    (self.previous_zoom, self.previous_recoil) = (me.aim.zoom, me.kick.recoil);
                }
            }
        }
        self.events.extend(events);
    }

    /// My view for this frame: this frame's look with the recoil, the zoom `alpha` of the way
    /// between the last two ticks, and the sim's rig and collision around `pivot`.
    pub fn camera(&self, pivot: Vec3, yaw: f32, pitch: f32, alpha: f32) -> SimCamera {
        let a = &self.world.avatars[self.me as usize];
        let alpha = alpha.clamp(0.0, 1.0);
        let eye = Eye {
            pivot,
            yaw,
            pitch,
            zoom: self.previous_zoom.lerp(a.aim.zoom, alpha),
            recoil: self.previous_recoil.lerp(a.kick.recoil, alpha),
            shake: a.kick.shake,
        };
        self.world.camera_at(self.me, &eye)
    }

    /// Is my scope overlay up (`WeaponsController.UpdateScopeState`)?
    pub fn scoped(&self) -> bool {
        let a = &self.world.avatars[self.me as usize];
        let held = a
            .weapons
            .get(usize::from(a.slot))
            .filter(|_| a.alive && a.building.is_none());
        let cfg = &self.world.cfg;
        held.is_some_and(|w| a.aim.scoped(&cfg.kit[w.def], &cfg.player.camera))
    }

    /// Feet position of an avatar `alpha` (0..=1) of the way from the previous tick to the last.
    pub fn feet(&self, id: EntityId, alpha: f32) -> Vec3 {
        let now = self.world.avatars[id as usize].pos;
        self.previous
            .get(id as usize)
            .map_or(now, |p| p.lerp(now, alpha.clamp(0.0, 1.0)))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rusty1v1_data::DataPack;
    use rusty1v1_sim::script::{Scenario, Step};
    use std::path::Path;

    pub(crate) fn data() -> DataPack {
        DataPack::load_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original"))
            .unwrap()
    }

    fn sim(script: Option<Vec<Step>>) -> Sim {
        let mut s = Sim::new(SimWorld::new(&data(), "Practice", 1).unwrap(), script);
        for _ in 0..40 {
            s.step(PlayerInput::default()); // spawn drop
        }
        s
    }

    #[test]
    fn interpolates_between_the_last_two_ticks() {
        let mut s = sim(None);
        let before = s.world.avatar(s.me).unwrap().pos;
        s.step(PlayerInput {
            move_y: 1.0,
            ..default()
        });
        let after = s.world.avatar(s.me).unwrap().pos;
        assert!(before.distance(after) > 0.1, "did not move");
        assert_eq!(s.feet(s.me, 0.0), before);
        assert_eq!(s.feet(s.me, 1.0), after);
        assert!(s.feet(s.me, 0.5).abs_diff_eq(before.lerp(after, 0.5), 1e-5));
        assert_eq!(s.feet(s.me, 7.0), after);
    }

    #[test]
    fn script_drives_the_player_and_teleports_do_not_smear() {
        let to = Vec3::new(63.0, 0.5, -50.0);
        let steps = vec![
            Step {
                ticks: 40,
                ..default()
            },
            Step {
                ticks: 1,
                teleport: Some(to),
                yaw: Some(-90.0),
                ..default()
            },
            Step {
                ticks: 10,
                input: PlayerInput {
                    move_y: 1.0,
                    ..default()
                },
                ..default()
            },
        ];
        let mut s = sim(Some(steps)); // 40 ticks: the whole first step
        assert!(s.scripted());
        s.step(PlayerInput {
            move_y: -1.0,
            ..default()
        }); // live input is ignored
        assert!(
            s.feet(s.me, 0.0).distance(to) < 0.5,
            "interpolated across the teleport"
        );
        for _ in 0..10 {
            s.step(default());
        }
        assert!(
            s.world.avatar(s.me).unwrap().pos.x > to.x + 2.0,
            "did not walk east"
        );
        s.step(default()); // script over: still facing east
        assert!((s.world.avatar(s.me).unwrap().yaw - (-90f32).to_radians()).abs() < 1e-6);
    }

    #[test]
    fn shipped_scenarios_parse() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/simcli/scenarios");
        let files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert!(files.len() >= 5);
        for f in files {
            ron::from_str::<Scenario>(&std::fs::read_to_string(&f).unwrap())
                .unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        }
    }
}
