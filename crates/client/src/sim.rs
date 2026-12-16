//! The client's hold on the match: a protocol [`Session`] that sends one `PlayerInput` per tick
//! (live or scripted) and draws the world it predicts from the server's snapshots. Offline the
//! server's room runs in this process behind an in-memory pipe ([`Host`]), so offline and online
//! share one path (`docs/port/netcode.md`). Keeps the previous positions for rendering between
//! ticks. No rules live here.
use bevy::prelude::*;
use rusty1v1_data::DataPack;
use rusty1v1_protocol::record::Record;
use rusty1v1_protocol::room::{Host, Room};
use rusty1v1_protocol::session::{Counters, Session, Status};
use rusty1v1_protocol::transport::{pair, NetSim, Transport};
use rusty1v1_protocol::RosterEntry;
use rusty1v1_sim::camera::{Camera as SimCamera, Eye, Zoom};
use rusty1v1_sim::player::AvatarKind;
use rusty1v1_sim::script::{Script, Step};
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World as SimWorld};
use std::collections::VecDeque;
use std::time::Duration;

/// Seconds of history the probe keeps for the overlay.
const PROBE_WINDOW: f64 = 5.0;
/// Snapshot arrivals the interpolation delay is fitted to (2 s).
const LAG_WINDOW: usize = 40;
/// Ticks of slack on top of the latest arrival seen, so frame timing does not catch up.
const LAG_MARGIN: f64 = 0.25;
/// A correction of the own player is faded out with this time constant (95 % gone in ~100 ms)...
const CORRECTION_FADE: f64 = 0.035;
/// ...unless it is this big (metres): then it is drawn at once.
const CORRECTION_SNAP: f32 = 2.0;

/// Measurements for the debug overlay (F3) and the session recorder, taken as the sim runs.
#[derive(Debug, Default)]
pub struct Probe {
    /// The own player's feet as predicted, by tick.
    predicted: VecDeque<(u64, Vec3)>,
    /// When each command was sent, by label.
    sent: VecDeque<(u64, f64)>,
    /// Arrival times of snapshots.
    pub arrivals: VecDeque<f64>,
    /// (time, round trip in seconds): newest command held by the server, sent to seen.
    pub rtt: VecDeque<(f64, f64)>,
    /// (time, metres) per snapshot: the server's own player against the prediction for that tick.
    pub errors: VecDeque<(f64, f32)>,
    /// (time, metres) per snapshot that moved the drawn own player.
    pub corrections: VecDeque<(f64, f32)>,
    /// Sim ticks run in the current frame.
    pub ticks: u32,
    pub recording: bool,
    /// Records not yet written.
    pub records: Vec<Record>,
}

fn trim<T>(q: &mut VecDeque<(f64, T)>, now: f64) {
    while q.front().is_some_and(|e| e.0 < now - PROBE_WINDOW) {
        q.pop_front();
    }
}

impl Probe {
    pub fn record(&mut self, r: impl FnOnce() -> Record) {
        if self.recording {
            self.records.push(r());
        }
    }
}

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
    /// in-memory pipe to try prediction locally. `look` is the (skin, pickaxe, champion) worn.
    #[allow(clippy::too_many_arguments)]
    pub fn offline(
        data: &DataPack,
        mode: &str,
        seed: u64,
        script: Option<Vec<Step>>,
        netsim: Option<NetSim>,
        name: &str,
        look: (&str, &str, &str),
        setup: Option<rusty1v1_sim::WorldSetup>,
    ) -> Result<Self, String> {
        let room = Room::local(data, mode, seed, setup.as_ref()).map_err(|e| e.to_string())?;
        let mut local = Host::new(room);
        let (server_end, client_end) = pair(netsim, seed);
        local.add(Box::new(server_end));
        let min_lead = i32::from(netsim.is_some());
        let session = Session::queue(
            Box::new(client_end),
            data.clone(),
            name,
            look,
            "",
            None,
            min_lead,
        )
        .with_setup(setup);
        Ok(Self {
            session,
            local: Some(local),
            script,
            server: None,
        })
    }

    /// Offline: the in-process room gives `champion` (empty: the default) this level (`--champion-level`).
    pub fn champion_level(&mut self, data: &DataPack, champion: &str, level: u8) {
        let a = &data.abilities;
        let id = a
            .champion(champion)
            .or_else(|| a.champion(&a.default_champion))
            .map(|(_, c)| c.id.clone());
        if let (Some(local), Some(id)) = (self.local.as_mut(), id) {
            local.room.set_next_levels([(id, level)].into());
        }
    }

    /// Online over `transport`, to the server at `url`, queueing for `mode` (empty: the server's).
    #[allow(clippy::too_many_arguments)]
    pub fn online(
        transport: Box<dyn Transport>,
        data: &DataPack,
        name: &str,
        look: (&str, &str, &str),
        url: &str,
        mode: &str,
        team: Option<u8>,
        script: Option<Vec<Step>>,
    ) -> Self {
        Self {
            session: Session::queue(transport, data.clone(), name, look, mode, team, 1),
            local: None,
            script,
            server: Some(url.to_owned()),
        }
    }

    /// Offline, before the first [`Joining::poll`]: the in-process room plays the player's champion at these levels
    /// (champion id → level: the signed-in account's last known, `wallet::Purse`; **inferred**: the original's
    /// offline modes used the logged-in user's champion level, `PlayerChampion`'s `ChampionLevel` property). Unset:
    /// `abilities::DEFAULT_LEVEL`, as online without an account. Online the server reads the account itself.
    pub fn set_levels(&mut self, levels: std::collections::BTreeMap<String, u8>) {
        if let Some(h) = &mut self.local {
            h.room.set_next_levels(levels);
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

    /// Leaves the queue or the room before the match started.
    pub fn leave(&mut self) {
        self.session.leave();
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
    /// Real seconds since the start, set each frame.
    now: f64,
    pub probe: Probe,
    /// Fixed-step clock: game time not stepped yet, the length of a tick, and how far the last
    /// frame was between the last two ticks.
    owed: Duration,
    tick_len: Duration,
    alpha: f32,
    /// Other players are drawn at `remote_at` (fractional tick), `delay` ticks behind the local
    /// clock; `lags`: how far behind the local clock recent snapshots arrived.
    remote_at: f64,
    delay: Option<f64>,
    lags: VecDeque<f64>,
    /// This frame's moment on the local clock (ticks): what snapshot arrivals are timed by.
    frame_time: f64,
    /// Added to the own player's drawn position: what is left of recent corrections.
    error: Vec3,
    /// `--auto` test runs: a scripted player plays this one (`rusty1v1_protocol::bot`).
    pub bot: Option<rusty1v1_protocol::bot::Bot>,
}

impl Sim {
    fn new(
        mut session: Session,
        local: Option<Host>,
        script: Option<Vec<Step>>,
        server: Option<String>,
    ) -> Self {
        if local.is_none() {
            // Online the server's clock is not ours: run ours a little faster or slower.
            session.steer_smoothly();
        }
        let world = session.world().expect("joined");
        let me = session.me().expect("joined");
        // The same Duration as Bevy's fixed timestep (`boot.rs`), so lockstep frames are whole ticks.
        let tick_len = Duration::from_secs_f64(f64::from(world.cfg.dt));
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
            now: 0.0,
            probe: Probe::default(),
            owed: Duration::ZERO,
            tick_len,
            alpha: 0.0,
            remote_at: 0.0,
            delay: None,
            lags: VecDeque::new(),
            frame_time: 0.0,
            error: Vec3::ZERO,
            bot: None,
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

    pub fn counters(&self) -> Counters {
        self.session.counters()
    }

    /// How far behind the own player's clock other players are drawn, in ticks.
    pub fn interp_delay(&self) -> f64 {
        self.delay.unwrap_or(0.0)
    }

    /// The tick the own player is drawn at (fractional: between the last two).
    fn local_time(&self) -> f64 {
        self.session.next_label() as f64 - 1.0
            + self.owed.as_secs_f64() / self.tick_len.as_secs_f64()
    }

    /// Reads the network between ticks, so a snapshot is drawn the frame it arrives, then moves
    /// the other players' clock: `delay` behind ours, just enough that the snapshots they are
    /// drawn between have arrived. It grows quickly when snapshots come later than before
    /// (they slow down for a moment) and shrinks slowly (they speed up a little); never ahead of
    /// the newest snapshot, so nothing is guessed.
    fn poll(&mut self, dt: Duration) {
        self.sync();
        let Some(&worst) = self.lags.iter().max_by(|a, b| a.total_cmp(b)) else {
            return;
        };
        // Until the next snapshot comes in, the clock moves on one tick more than the lag it had.
        let target = worst + 1.0 + LAG_MARGIN;
        let ticks = dt.as_secs_f64() / self.tick_len.as_secs_f64();
        self.delay = Some(match self.delay {
            None => target,
            Some(d) if d < target => (d + 0.1 * ticks).min(target),
            Some(d) => (d - 0.02 * ticks).max(target),
        });
        // Out of snapshots: wait for the next one where we are, and go on from there when it
        // comes (a longer delay) instead of jumping ahead to catch up.
        let newest = self.session.newest_tick().unwrap_or(0) as f64;
        let local = self.local_time();
        let delay = self.delay.unwrap_or(target).max(local - newest);
        self.delay = Some(delay);
        self.remote_at = local - delay;
    }

    pub fn online(&self) -> bool {
        self.local.is_none()
    }

    /// The frame's time, real seconds since the start.
    pub fn set_now(&mut self, now: f64) {
        self.now = now;
        for q in [&mut self.probe.errors, &mut self.probe.corrections] {
            trim(q, now);
        }
        trim(&mut self.probe.rtt, now);
        while self
            .probe
            .arrivals
            .front()
            .is_some_and(|&t| t < now - PROBE_WINDOW)
        {
            self.probe.arrivals.pop_front();
        }
    }

    /// Reads the network now. A snapshot that moves the own player's predicted position for the
    /// tick on screen is a correction: the drawn player is shifted back by it and the difference
    /// fades out over ~100 ms (`error`), unless it is a big one (then the player snaps).
    fn sync(&mut self) {
        let me = self.me as usize;
        let pose = |s: &Session| s.world().map(|w| (w.tick, w.avatars[me].pos));
        let before = pose(&self.session);
        self.session.show_remote_at(self.remote_at.max(0.0) as u64);
        self.session.update();
        let mut moved = 0.0;
        if let (Some((t0, p0)), Some((t1, p1))) = (before, pose(&self.session)) {
            let d = p1 - p0;
            moved = d.length();
            // A different tick: the server was far ahead and the prediction jumped to it.
            if t0 == t1 && moved > 0.0 && moved < CORRECTION_SNAP {
                if let Some(p) = self.previous.get_mut(me) {
                    *p += d;
                }
                self.error -= d;
            }
        }
        self.absorb(moved);
    }

    /// After the session read the network: measures a new snapshot and notes the prediction.
    /// `moved`: how far that moved the drawn own player.
    fn observe(&mut self, moved: f32) {
        let (now, me, local) = (self.now, self.me, self.frame_time);
        let p = &mut self.probe;
        let arrivals = self.session.take_arrivals();
        if moved > 0.0 {
            p.corrections.push_back((now, moved));
        }
        for (i, &(tick, lead)) in arrivals.iter().enumerate() {
            self.lags.push_back(local - tick as f64);
            if self.lags.len() > LAG_WINDOW {
                self.lags.pop_front();
            }
            p.arrivals.push_back(now);
            let Some(auth) = self.session.state_at(tick) else {
                continue;
            };
            let server = auth.avatars.get(me as usize).map_or(Vec3::ZERO, |a| a.pos);
            let predicted = p.predicted.iter().find(|e| e.0 == tick).map(|e| e.1);
            let error = predicted.map_or(0.0, |q| q.distance(server));
            p.errors.push_back((now, error));
            let newest = tick.saturating_add_signed(i64::from(lead));
            if let Some(&(_, at)) = p.sent.iter().find(|e| e.0 == newest) {
                p.rtt.push_back((now, now - at));
            }
            p.record(|| Record::Snapshot {
                t: now,
                tick,
                lead,
                server,
                predicted,
                correction: if i + 1 == arrivals.len() { moved } else { 0.0 },
            });
        }
        if let Some(w) = self.session.world() {
            if let Some(a) = w.avatars.get(me as usize) {
                if p.predicted.back().is_some_and(|e| e.0 >= w.tick) {
                    p.predicted.retain(|e| e.0 < w.tick);
                }
                p.predicted.push_back((w.tick, a.pos));
                while p.predicted.len() > 64 {
                    p.predicted.pop_front();
                }
            }
        }
    }

    /// Commands sent since joining: what `--screenshot-at` and `--exit-at` count. Offline that is
    /// the world tick; online a slow client can skip ticks, and a script moves with the commands.
    pub fn played(&self) -> u64 {
        self.sent
    }

    pub fn scripted(&self) -> bool {
        self.script.is_some() || self.bot.is_some()
    }

    /// Leaves the match on purpose (the server hands it to the others).
    pub fn leave(&mut self) {
        self.session.leave();
    }

    /// One frame of `dt` game time: runs the ticks that are due (stopping once `played` reaches
    /// `stop_at`), each with a command from `input`, then reads the network. Online the clock runs
    /// at the session's time scale, so it follows the server's without jumps.
    pub fn advance(
        &mut self,
        dt: Duration,
        stop_at: Option<u64>,
        mut input: impl FnMut() -> PlayerInput,
    ) {
        self.error *= (-dt.as_secs_f64() / CORRECTION_FADE).exp() as f32;
        let scale = self.session.time_scale();
        self.owed += if scale == 1.0 { dt } else { dt.mul_f64(scale) };
        // Where the local clock will be once the ticks due have run.
        self.frame_time = self.local_time();
        while self.owed >= self.tick_len {
            self.owed -= self.tick_len;
            if stop_at.is_some_and(|s| self.sent >= s) {
                self.owed = Duration::ZERO;
                break;
            }
            self.step(input());
        }
        self.alpha = (self.owed.as_secs_f64() / self.tick_len.as_secs_f64()) as f32;
        self.poll(dt);
    }

    /// Queues a player hook (`docs/port/external-modes.md`) on the in-process room, applied at the start of the next
    /// tick; `to`: a player, or every player. Online there is no room here and a server refuses them anyway: `Err`.
    pub fn hook(
        &mut self,
        to: Option<EntityId>,
        hook: rusty1v1_sim::hooks::PlayerHook,
    ) -> Result<(), rusty1v1_protocol::room::HooksRefused> {
        let local = self
            .local
            .as_mut()
            .ok_or(rusty1v1_protocol::room::HooksRefused)?;
        local.room.hook(to, hook)?;
        // The drawn world's solids follow at once: they are not in snapshots.
        if let rusty1v1_sim::hooks::PlayerHook::SolidGroup(g, on) = hook {
            if let Some(w) = self.session.world_mut() {
                w.set_solid_group(g, on);
            }
        }
        Ok(())
    }

    /// How far between the last two ticks this frame is (0..1).
    pub fn alpha(&self) -> f32 {
        self.alpha
    }

    /// One fixed step. `live` is ignored when a script drives the player; a finished script
    /// leaves the player standing, looking where it last looked.
    pub fn step(&mut self, live: PlayerInput) {
        self.sync();
        let world = self.session.world().expect("joined");
        let me = &world.avatars[self.me as usize];
        (self.previous_zoom, self.previous_recoil) = (me.aim.zoom, me.kick.recoil);
        self.previous = world.avatars.iter().map(|a| a.pos).collect();
        self.probe.ticks += 1;
        for _ in 0..self.session.commands_due() {
            let input = self.next_input(live);
            let (now, label) = (self.now, self.session.next_label());
            self.session.send(input);
            self.sent += 1;
            let p = &mut self.probe;
            p.sent.push_back((label, now));
            while p.sent.len() > 64 {
                p.sent.pop_front();
            }
            p.record(|| Record::Input {
                t: now,
                label,
                input,
            });
        }
        if let Some(h) = &mut self.local {
            h.tick();
        }
        self.session.show_remote_at(self.remote_at.max(0.0) as u64);
        self.session.update();
        self.absorb(0.0);
    }

    /// After the session read the network: measures, and takes the server's events.
    fn absorb(&mut self, moved: f32) {
        self.observe(moved);
        let events = self.session.take_events();
        let world = self.session.world().expect("joined");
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
                    self.error = Vec3::ZERO;
                }
            }
        }
        self.events.extend(events);
    }

    fn next_input(&mut self, live: PlayerInput) -> PlayerInput {
        let me = self.me;
        if let (Some(bot), Some(world)) = (&mut self.bot, self.session.world()) {
            return bot.input(world, me);
        }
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

    /// Another human player, drawn from the snapshots (`None`: me, or not a player).
    fn remote(&self, id: EntityId) -> Option<(Vec3, f32, f32)> {
        let a = self.world().avatars.get(id as usize)?;
        (id != self.me && a.kind == AvatarKind::Human)
            .then(|| self.session.remote_pose(id, self.remote_at))
            .flatten()
    }

    /// Where an avatar looks this frame: my look is the caller's; others' between snapshots.
    pub fn look_of(&self, id: EntityId) -> (f32, f32) {
        let a = &self.world().avatars[id as usize];
        self.remote(id).map_or((a.yaw, a.pitch), |r| (r.1, r.2))
    }

    /// Feet position of an avatar this frame: mine and the dummies' `alpha` (0..=1) of the way
    /// from the previous tick to the last, other players' between their snapshots.
    pub fn feet(&self, id: EntityId, alpha: f32) -> Vec3 {
        if let Some((pos, ..)) = self.remote(id) {
            return pos;
        }
        let now = self.world().avatars[id as usize].pos;
        let error = if id == self.me {
            self.error
        } else {
            Vec3::ZERO
        };
        self.previous
            .get(id as usize)
            .map_or(now, |p| p.lerp(now, alpha.clamp(0.0, 1.0)))
            + error
    }
}

#[cfg(test)]
mod smooth;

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
        let data = data();
        let skin = data.skins.default.clone();
        let mut j = Joining::offline(
            &data,
            "Practice",
            seed,
            script,
            None,
            "Player",
            (&skin, "", ""),
            None,
        )
        .unwrap();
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
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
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
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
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

    /// Offline Practice through the in-process loopback ends in the same state as the bare sim
    /// (what `simcli` runs) for every shipped scenario.
    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn loopback_matches_the_bare_sim_on_every_scenario() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/simcli/scenarios");
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        files.sort();
        for f in files {
            let sc: Scenario = ron::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
            let mut data = data();
            sc.configure(&mut data);
            let ticks: u64 = sc.steps.iter().map(|s| u64::from(s.ticks)).sum();
            // The bare sim, as simcli plays it, with the champion the room gives (the default one, Task 16).
            let mut w = SimWorld::new(&data, &sc.mode, sc.seed).unwrap();
            let p = w.add_player(&mut Vec::new());
            let champion = sc.champion.as_deref().unwrap_or_default();
            w.set_champion(p, champion, rusty1v1_sim::abilities::DEFAULT_LEVEL);
            let mut script = Script::new(sc.steps.clone(), w.avatar(p).unwrap().yaw);
            while let Some(t) = script.next_tick(&mut w, p) {
                w.step(&[t.input]);
            }
            let mut j = Joining::offline(
                &data,
                &sc.mode,
                sc.seed,
                Some(sc.steps.clone()),
                None,
                "Player",
                (&data.skins.default, "", champion),
                None,
            )
            .unwrap();
            assert!(j.poll());
            let mut s = j.into_sim();
            while s.played() < ticks {
                s.step(PlayerInput::default());
            }
            let name = f.file_name().unwrap().to_string_lossy().into_owned();
            eprintln!(
                "{name} bare {:016x} loopback {:016x}",
                w.state_hash(),
                s.world().state_hash()
            );
            assert_eq!(w.state_hash(), s.world().state_hash(), "{name}");
        }
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn offline_plays_the_accounts_level() {
        let d = data();
        let look = (d.skins.default.as_str(), "", "lol.1v1.champions.violet");
        let level = |levels: Option<&[(&str, u8)]>| {
            let mut j =
                Joining::offline(&d, "Practice", 0, None, None, "Player", look, None).unwrap();
            if let Some(l) = levels {
                j.set_levels(l.iter().map(|(c, n)| (c.to_string(), *n)).collect());
            }
            while !j.poll() {}
            let s = j.into_sim();
            rusty1v1_sim::abilities::kit(s.world(), s.me).unwrap().level
        };
        assert_eq!(level(None), rusty1v1_sim::abilities::DEFAULT_LEVEL);
        assert_eq!(level(Some(&[("lol.1v1.champions.violet", 3)])), 3);
        // Another champion's level is not Violet's.
        assert_eq!(level(Some(&[("lol.1v1.champions.quick", 7)])), 0);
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
