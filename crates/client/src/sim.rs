//! The client's hold on the match: a protocol [`Session`] that sends one `PlayerInput` per tick
//! (live or scripted) and draws the world it predicts from the server's snapshots. Offline the
//! server's room runs in this process behind an in-memory pipe ([`Host`]), so offline and online
//! share one path (`docs/port/netcode.md`). Keeps the previous positions for rendering between
//! ticks. No rules live here.
use bevy::prelude::*;
use rusty1v1_data::DataPack;
use rusty1v1_protocol::room::{Host, Room};
use rusty1v1_protocol::session::{Session, Status};
use rusty1v1_protocol::transport::{pair, NetSim, Transport};
use rusty1v1_protocol::RosterEntry;
use rusty1v1_sim::camera::{Camera as SimCamera, Eye, Zoom};
use rusty1v1_sim::script::{Script, Step};
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World as SimWorld};

/// A match being joined: becomes a [`Sim`] once the first snapshot is in.
#[derive(Resource)]
pub struct Joining {
    session: Session,
    local: Option<Host>,
    script: Option<Vec<Step>>,
    /// Where the server is (online), for the screens.
    pub server: Option<String>,
}

impl Joining {
    /// Offline: the room in this process, one player. `netsim` delays and drops messages on the
    /// in-memory pipe to try prediction locally.
    pub fn offline(
        data: &DataPack,
        mode: &str,
        seed: u64,
        script: Option<Vec<Step>>,
        netsim: Option<NetSim>,
    ) -> Result<Self, String> {
        let room = Room::new(data, mode, seed, 1).map_err(|e| e.to_string())?;
        let mut local = Host::new(room);
        let (server_end, client_end) = pair(netsim, seed);
        local.add(Box::new(server_end));
        let min_lead = i32::from(netsim.is_some());
        let session = Session::connect(Box::new(client_end), data.clone(), "Player", min_lead);
        Ok(Self {
            session,
            local: Some(local),
            script,
            server: None,
        })
    }

    /// Online over `transport`, to the server at `url`.
    pub fn online(
        transport: Box<dyn Transport>,
        data: &DataPack,
        name: &str,
        url: &str,
        script: Option<Vec<Step>>,
    ) -> Self {
        Self {
            session: Session::connect(transport, data.clone(), name, 1),
            local: None,
            script,
            server: Some(url.to_owned()),
        }
    }

    /// Exchanges messages; true once the world is there.
    pub fn poll(&mut self) -> bool {
        if let Some(h) = &mut self.local {
            h.exchange();
        }
        self.session.update();
        self.session.world().is_some()
    }

    pub fn status(&self) -> &Status {
        self.session.status()
    }

    pub fn into_sim(self) -> Sim {
        Sim::new(self.session, self.local, self.script, self.server)
    }
}

#[derive(Resource)]
pub struct Sim {
    session: Session,
    /// Offline: the server's room, stepped right after each command is sent.
    local: Option<Host>,
    pub me: EntityId,
    /// Commands sent since joining.
    sent: u64,
    script: Option<Script>,
    /// Feet positions before the last tick, by avatar id.
    previous: Vec<Vec3>,
    /// My camera zoom and recoil before the last tick.
    previous_zoom: Zoom,
    previous_recoil: Vec2,
    /// Events since the renderer last drained them.
    pub events: Vec<SimEvent>,
    /// Online: the server's address.
    pub server: Option<String>,
}

impl Sim {
    fn new(
        session: Session,
        local: Option<Host>,
        script: Option<Vec<Step>>,
        server: Option<String>,
    ) -> Self {
        let world = session.world().expect("joined");
        let me = session.me().expect("joined");
        let yaw = world.avatar(me).map_or(0.0, |a| a.yaw);
        let previous = world.avatars.iter().map(|a| a.pos).collect();
        let previous_zoom = world.avatar(me).map_or_else(Zoom::default, |a| a.aim.zoom);
        let mut sim = Self {
            me,
            sent: 0,
            previous,
            previous_zoom,
            previous_recoil: Vec2::ZERO,
            events: Vec::new(),
            script: script.map(|s| Script::new(s, yaw)),
            session,
            local,
            server,
        };
        sim.events = sim.session.take_events();
        sim
    }

    /// The world to draw: the server's state with my own commands predicted on top.
    pub fn world(&self) -> &SimWorld {
        self.session.world().expect("a Sim exists only once joined")
    }

    pub fn status(&self) -> &Status {
        self.session.status()
    }

    pub fn roster(&self) -> &[RosterEntry] {
        self.session.roster()
    }

    /// Commands sent since joining: what `--screenshot-at` and `--exit-at` count. Offline that is
    /// the world tick; online a slow client can skip ticks, and a script moves with the commands.
    pub fn played(&self) -> u64 {
        self.sent
    }

    pub fn scripted(&self) -> bool {
        self.script.is_some()
    }

    /// One fixed step. `live` is ignored when a script drives the player; a finished script
    /// leaves the player standing, looking where it last looked.
    pub fn step(&mut self, live: PlayerInput) {
        let world = self.session.world().expect("joined");
        let me = &world.avatars[self.me as usize];
        (self.previous_zoom, self.previous_recoil) = (me.aim.zoom, me.kick.recoil);
        self.previous = world.avatars.iter().map(|a| a.pos).collect();
        for _ in 0..self.session.commands_due() {
            let input = self.next_input(live);
            self.session.send(input);
            self.sent += 1;
        }
        if let Some(h) = &mut self.local {
            h.tick();
        }
        self.session.update();
        let events = self.session.take_events();
        let world = self.session.world().expect("joined");
        for (id, p) in self.previous.iter_mut().enumerate() {
            if let Some(before) = self.session.remote_previous(id as EntityId) {
                *p = before;
            }
        }
        for e in &events {
            debug!("tick {}: {e:?}", world.tick);
            // A (re)spawn or a way back into the map is a jump, not a movement: do not draw the
            // way there.
            if let SimEvent::Spawned { player, pos }
            | SimEvent::Respawned { player, pos }
            | SimEvent::LeftBoundaries { player, to: pos } = *e
            {
                if let Some(p) = self.previous.get_mut(player as usize) {
                    *p = pos;
                }
                if player == self.me {
                    let me = &world.avatars[player as usize];
                    (self.previous_zoom, self.previous_recoil) = (me.aim.zoom, me.kick.recoil);
                }
            }
        }
        self.events.extend(events);
    }

    fn next_input(&mut self, live: PlayerInput) -> PlayerInput {
        let me = self.me;
        let Some(script) = &mut self.script else {
            return live;
        };
        let world = self.session.world_mut().expect("joined");
        match script.next_tick(world, me) {
            Some(t) => {
                for n in &t.notes {
                    info!("script: {n}");
                }
                if t.teleported {
                    let to = world.avatars[me as usize].pos;
                    self.previous[me as usize] = to;
                    match &mut self.local {
                        Some(h) => h.room.teleport(me, to),
                        None => warn!("script: teleports only work offline"),
                    }
                }
                t.input
            }
            None => {
                let (yaw, pitch) = script.look();
                PlayerInput {
                    yaw,
                    pitch,
                    ..default()
                }
            }
        }
    }

    /// My view for this frame: this frame's look with the recoil, the zoom `alpha` of the way
    /// between the last two ticks, and the sim's rig and collision around `pivot`.
    pub fn camera(&self, pivot: Vec3, yaw: f32, pitch: f32, alpha: f32) -> SimCamera {
        let a = &self.world().avatars[self.me as usize];
        let alpha = alpha.clamp(0.0, 1.0);
        let eye = Eye {
            pivot,
            yaw,
            pitch,
            zoom: self.previous_zoom.lerp(a.aim.zoom, alpha),
            recoil: self.previous_recoil.lerp(a.kick.recoil, alpha),
            shake: a.kick.shake,
        };
        self.world().camera_at(self.me, &eye)
    }

    /// Is my scope overlay up (`WeaponsController.UpdateScopeState`)?
    pub fn scoped(&self) -> bool {
        let a = &self.world().avatars[self.me as usize];
        let held = a
            .weapons
            .get(usize::from(a.slot))
            .filter(|_| a.alive && a.building.is_none());
        let cfg = &self.world().cfg;
        held.is_some_and(|w| a.aim.scoped(&cfg.kit[w.def], &cfg.player.camera))
    }

    /// Feet position of an avatar `alpha` (0..=1) of the way from the previous tick to the last.
    pub fn feet(&self, id: EntityId, alpha: f32) -> Vec3 {
        let now = self.world().avatars[id as usize].pos;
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

    /// An offline Practice match, joined.
    pub(crate) fn offline(seed: u64, script: Option<Vec<Step>>) -> Sim {
        let mut j = Joining::offline(&data(), "Practice", seed, script, None).unwrap();
        assert!(j.poll(), "offline join takes one exchange");
        j.into_sim()
    }

    fn sim(script: Option<Vec<Step>>) -> Sim {
        let mut s = offline(1, script);
        for _ in 0..40 {
            s.step(PlayerInput::default()); // spawn drop
        }
        s
    }

    #[test]
    fn interpolates_between_the_last_two_ticks() {
        let mut s = sim(None);
        let before = s.world().avatar(s.me).unwrap().pos;
        s.step(PlayerInput {
            move_y: 1.0,
            ..default()
        });
        let after = s.world().avatar(s.me).unwrap().pos;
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
            s.world().avatar(s.me).unwrap().pos.x > to.x + 2.0,
            "did not walk east"
        );
        s.step(default()); // script over: still facing east
        assert!((s.world().avatar(s.me).unwrap().yaw - (-90f32).to_radians()).abs() < 1e-6);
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
