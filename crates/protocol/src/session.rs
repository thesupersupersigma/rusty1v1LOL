//! The client side of a match: sends the local player's commands, keeps the server's
//! authoritative states and turns them into the world to draw.
//!
//! - **Prediction:** the local player's commands are applied at once to a copy of the newest
//!   authoritative state ([`Session::world`]), with the same deterministic sim the server runs.
//! - **Reconciliation:** each new snapshot replaces that state; the commands the server has not
//!   used yet are replayed on top, so a wrong guess is corrected within one round trip.
//! - **Interpolation:** other players are drawn in the past, between two snapshots, instead of
//!   being guessed: at a tick the caller picks ([`Session::show_remote_at`],
//!   [`Session::remote_pose`]), else [`INTERP_DELAY`] ticks behind the newest snapshot.
//! - **Clock:** the server reports how early each command arrived (`Snapshot::lead`); the
//!   caller runs its clock a little faster or slower ([`Session::time_scale`]), and the session
//!   sends extra commands when they are late and skips one when they are far ahead.
//!
//! Events and the scoreboard come only from the server, never from prediction.
use glam::Vec3;
use rusty1v1_data::DataPack;
use rusty1v1_sim::player::AvatarKind;
use rusty1v1_sim::world::WorldState;
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};
use std::collections::VecDeque;

use crate::room::HISTORY;
use crate::transport::Transport;
use crate::{decode, encode, ClientMsg, RosterEntry, ServerMsg, MAX_INPUTS, PROTOCOL_VERSION};

/// Other players are shown this many ticks (100 ms) behind the newest snapshot, unless the caller
/// picks the tick ([`Session::show_remote_at`]).
pub const INTERP_DELAY: u64 = 2;
/// A remote player that moved further than this between two snapshots was put there (spawn,
/// respawn, back into the map): it is not drawn sliding there.
const TELEPORT: f32 = 5.0;
/// Ticks between two clock corrections (longer than a round trip, so one is seen before the next).
const STEER_COOLDOWN: u32 = 10;
/// Lead reports the smooth clock looks at: the last second.
const LEAD_WINDOW: usize = 20;
/// Commands kept for replay at most (6.4 s): beyond that the server is not listening anyway.
const MAX_PENDING: usize = 128;

/// Traffic counters, for the debug overlay.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Counters {
    pub bytes_in: u64,
    pub bytes_out: u64,
    /// Snapshots taken (not counting ones overtaken or without their baseline).
    pub snapshots: u64,
    /// The newest snapshot's `lead`.
    pub lead: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Connecting,
    /// In the matchmaking queue: `players` of the `max` a room needs.
    Queued {
        players: u32,
        max: u32,
    },
    Playing,
    Closed(String),
}

pub struct Session {
    transport: Box<dyn Transport>,
    data: DataPack,
    status: Status,
    me: Option<EntityId>,
    /// Built from the server's mode and seed once welcomed; holds the prediction.
    world: Option<World>,
    /// Authoritative states, oldest first, newest = the server's latest.
    history: VecDeque<WorldState>,
    pending: VecDeque<(u64, PlayerInput)>,
    next_label: u64,
    last_event: u64,
    events: Vec<SimEvent>,
    roster: Vec<RosterEntry>,
    lead: i32,
    /// The lead commands should arrive with: 0 when the server steps right after we send
    /// (in-process), 1 over a network so one lost message is covered by the next.
    min_lead: i32,
    cooldown: u32,
    /// The tick other players are shown at in [`Session::world`]; `None`: INTERP_DELAY behind.
    remote_tick: Option<u64>,
    counters: Counters,
    /// (tick, lead) of snapshots taken since the last [`Session::take_arrivals`].
    arrivals: Vec<(u64, i32)>,
    /// The caller runs its clock at [`Session::time_scale`]; only big errors need jumps.
    smooth_clock: bool,
    /// The last [`LEAD_WINDOW`] leads reported.
    leads: VecDeque<i32>,
    /// Offline in an external game mode: the world is built from this instead of the mode's map.
    setup: Option<rusty1v1_sim::WorldSetup>,
}

impl Session {
    /// Says hello over `transport`, wearing `skin`, for the server's default mode. `data` must be the
    /// server's data pack.
    pub fn connect(
        transport: Box<dyn Transport>,
        data: DataPack,
        name: &str,
        skin: &str,
        min_lead: i32,
    ) -> Self {
        Self::queue(transport, data, name, (skin, "", ""), "", None, min_lead)
    }

    /// [`Session::connect`] for the matchmaking queue of `mode` (`docs/port/netcode.md` §11), wearing
    /// `(skin, pickaxe, champion)`.
    pub fn queue(
        mut transport: Box<dyn Transport>,
        data: DataPack,
        name: &str,
        (skin, pickaxe, champion): (&str, &str, &str),
        mode: &str,
        team: Option<u8>,
        min_lead: i32,
    ) -> Self {
        let hello = encode(&ClientMsg::Hello {
            version: PROTOCOL_VERSION,
            name: name.to_owned(),
            skin: skin.to_owned(),
            mode: mode.to_owned(),
            team,
            pickaxe: pickaxe.to_owned(),
            champion: champion.to_owned(),
        });
        let counters = Counters {
            bytes_out: hello.len() as u64,
            ..Counters::default()
        };
        transport.send(hello);
        Self {
            counters,
            transport,
            data,
            status: Status::Connecting,
            me: None,
            world: None,
            history: VecDeque::new(),
            pending: VecDeque::new(),
            next_label: 0,
            last_event: 0,
            events: Vec::new(),
            roster: Vec::new(),
            lead: min_lead,
            min_lead,
            cooldown: 0,
            remote_tick: None,
            arrivals: Vec::new(),
            smooth_clock: false,
            leads: VecDeque::new(),
            setup: None,
        }
    }

    /// Offline, before joining: the room's world is `setup`'s ([`crate::room::Room::local`]), so this one is too.
    pub fn with_setup(mut self, setup: Option<rusty1v1_sim::WorldSetup>) -> Self {
        self.setup = setup;
        self
    }

    /// The caller steps at [`Session::time_scale`] times its rate from now on, so the clock is
    /// steered smoothly and commands are only sent in bursts or skipped when far off. Only for a
    /// clock that is not the server's (a remote server, not an in-process one).
    pub fn steer_smoothly(&mut self) {
        self.smooth_clock = true;
    }

    /// How fast the caller should run its clock now (with [`Session::steer_smoothly`]): a little
    /// faster while commands arrived late or just in time in the last second, a little slower
    /// while all were a tick or more earlier than needed, else 1.
    pub fn time_scale(&self) -> f64 {
        if !self.smooth_clock || self.leads.len() < LEAD_WINDOW {
            return 1.0;
        }
        let low = self.leads.iter().copied().min().unwrap_or(self.min_lead);
        if low < self.min_lead {
            1.0 + 0.03 * f64::from((self.min_lead - low).min(3))
        } else if low > self.min_lead {
            0.98
        } else {
            1.0
        }
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    pub fn counters(&self) -> Counters {
        self.counters
    }

    /// The label of the next command to send: the tick the predicted world shows.
    pub fn next_label(&self) -> u64 {
        self.next_label
    }

    /// The local player, once welcomed.
    pub fn me(&self) -> Option<EntityId> {
        self.me
    }

    /// The world to draw: authoritative state + predicted local commands + interpolated remote
    /// players. `None` until the first snapshot.
    pub fn world(&self) -> Option<&World> {
        self.world.as_ref().filter(|_| !self.history.is_empty())
    }

    /// The predicted world, for client-side tools that read it (scripts look at it).
    pub fn world_mut(&mut self) -> Option<&mut World> {
        self.world.as_mut().filter(|_| !self.history.is_empty())
    }

    /// The newest authoritative state.
    pub fn authoritative(&self) -> Option<&WorldState> {
        self.history.back()
    }

    pub fn roster(&self) -> &[RosterEntry] {
        &self.roster
    }

    /// (tick, lead) of every snapshot taken since the last call, oldest first; its state is
    /// [`Session::state_at`] while in the history.
    pub fn take_arrivals(&mut self) -> Vec<(u64, i32)> {
        std::mem::take(&mut self.arrivals)
    }

    /// The authoritative state of `tick`, while it is in the history.
    pub fn state_at(&self, tick: u64) -> Option<&WorldState> {
        self.history.iter().rev().find(|s| s.tick == tick)
    }

    /// New server events since the last call, in order.
    pub fn take_events(&mut self) -> Vec<SimEvent> {
        std::mem::take(&mut self.events)
    }

    /// Other players are shown at the newest snapshot not after `tick` from the next update on.
    pub fn show_remote_at(&mut self, tick: u64) {
        self.remote_tick = Some(tick);
    }

    /// The tick of the newest snapshot.
    pub fn newest_tick(&self) -> Option<u64> {
        self.history.back().map(|s| s.tick)
    }

    /// Feet, yaw and pitch of player `id` at the fractional tick `at`, between the snapshots
    /// around it; never guessed past the newest snapshot or before the oldest one kept.
    pub fn remote_pose(&self, id: EntityId, at: f64) -> Option<(Vec3, f32, f32)> {
        let (first, last) = (self.history.front()?, self.history.back()?);
        let at = at.clamp(first.tick as f64, last.tick as f64);
        let a = self.history.iter().rev().find(|h| h.tick as f64 <= at)?;
        let pa = a.avatars.get(id as usize)?;
        let Some((b, pb)) = self
            .history
            .iter()
            .find(|h| h.tick > a.tick)
            .and_then(|h| Some((h, h.avatars.get(id as usize)?)))
        else {
            return Some((pa.pos, pa.yaw, pa.pitch));
        };
        // Lost snapshots: across the gap.
        let f = ((at - a.tick as f64) / (b.tick - a.tick) as f64) as f32;
        if pa.alive != pb.alive || pa.pos.distance(pb.pos) > TELEPORT {
            let p = if f < 0.5 { pa } else { pb };
            return Some((p.pos, p.yaw, p.pitch));
        }
        let turn = (pb.yaw - pa.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        Some((
            pa.pos.lerp(pb.pos, f),
            pa.yaw + turn * f,
            pa.pitch + (pb.pitch - pa.pitch) * f,
        ))
    }

    /// How many commands to send this tick: 1, or 0..=6 while the clock is being corrected.
    pub fn commands_due(&mut self) -> usize {
        if self.status != Status::Playing {
            return 0;
        }
        self.cooldown = self.cooldown.saturating_sub(1);
        if self.cooldown > 0 {
            return 1;
        }
        // A smoothly steered clock only jumps when commands are late, not just short of slack.
        let slack = i32::from(self.smooth_clock);
        if self.lead < self.min_lead - slack {
            let behind = (self.min_lead - self.lead).clamp(0, 5) as usize;
            self.cooldown = STEER_COOLDOWN;
            self.lead = self.min_lead; // until the server reports the effect
            return 1 + behind;
        }
        if self.lead > self.min_lead + 3 + slack {
            self.cooldown = STEER_COOLDOWN;
            self.lead = self.min_lead;
            return 0;
        }
        1
    }

    /// Sends the command for the next tick (with every command not confirmed yet).
    pub fn send(&mut self, input: PlayerInput) {
        let Some(me) = self.me.filter(|_| self.status == Status::Playing) else {
            return;
        };
        self.pending.push_back((
            self.next_label,
            PlayerInput {
                player: me,
                ..input
            },
        ));
        self.next_label += 1;
        while self.pending.len() > MAX_PENDING {
            self.pending.pop_front();
        }
        let skip = self.pending.len().saturating_sub(MAX_INPUTS);
        let Some(&(first, _)) = self.pending.get(skip) else {
            return;
        };
        let msg = encode(&ClientMsg::Input {
            ack: self.history.back().map(|s| s.tick),
            first,
            inputs: self.pending.iter().skip(skip).map(|p| p.1).collect(),
        });
        self.counters.bytes_out += msg.len() as u64;
        self.transport.send(msg);
    }

    /// Reads every message that has arrived, then rebuilds the predicted world.
    pub fn update(&mut self) {
        while let Some(bytes) = self.transport.recv() {
            self.counters.bytes_in += bytes.len() as u64;
            match decode::<ServerMsg>(&bytes) {
                Ok(m) => self.handle(m),
                Err(e) => self.close(format!("server sent garbage: {e}")),
            }
        }
        if let (Some(why), Status::Connecting | Status::Queued { .. } | Status::Playing) =
            (self.transport.closed(), &self.status)
        {
            self.status = Status::Closed(format!("disconnected: {why}"));
        }
        self.predict();
    }

    /// Leaves on purpose.
    pub fn leave(&mut self) {
        if matches!(self.status, Status::Playing | Status::Queued { .. }) {
            self.transport.send(encode(&ClientMsg::Bye));
        }
        self.close("left".into());
    }

    fn close(&mut self, why: String) {
        self.transport.close();
        if !matches!(self.status, Status::Closed(_)) {
            self.status = Status::Closed(why);
        }
    }

    fn handle(&mut self, msg: ServerMsg) {
        match msg {
            ServerMsg::Welcome {
                version,
                player,
                mode,
                seed,
                tick,
            } if matches!(self.status, Status::Connecting | Status::Queued { .. }) => {
                if version != crate::PROTOCOL_VERSION {
                    return self.close(format!("server speaks protocol {version}"));
                }
                let world = match &self.setup {
                    Some(s) => World::with_setup(&self.data, &mode, seed, s),
                    None => World::new(&self.data, &mode, seed),
                };
                match world {
                    Ok(w) => self.world = Some(w),
                    Err(e) => return self.close(format!("cannot build the server's world: {e}")),
                }
                (self.me, self.next_label, self.last_event) = (Some(player), tick, tick);
                self.status = Status::Playing;
            }
            ServerMsg::Rejected { reason } => self.close(format!("rejected: {reason}")),
            ServerMsg::Queued { players, max }
                if matches!(self.status, Status::Connecting | Status::Queued { .. }) =>
            {
                self.status = Status::Queued { players, max };
            }
            ServerMsg::Snapshot(s) if self.status == Status::Playing => {
                if self.history.back().is_some_and(|b| b.tick >= s.tick) {
                    return; // overtaken by a newer one
                }
                let base = s
                    .baseline
                    .and_then(|t| self.history.iter().find(|h| h.tick == t));
                let Ok(state) = s.state(base) else {
                    return; // its baseline is gone; a later snapshot will use a newer one
                };
                for (t, e) in &s.events {
                    if *t > self.last_event {
                        self.events.push(e.clone());
                    }
                }
                self.last_event = self.last_event.max(s.tick);
                if let Some(r) = s.roster {
                    self.roster = r;
                }
                self.lead = s.lead;
                self.leads.push_back(s.lead);
                if self.leads.len() > LEAD_WINDOW {
                    self.leads.pop_front();
                }
                (self.counters.lead, self.counters.snapshots) =
                    (s.lead, self.counters.snapshots + 1);
                self.arrivals.push((state.tick, s.lead));
                if self.arrivals.len() > HISTORY {
                    self.arrivals.remove(0);
                }
                self.pending.retain(|p| p.0 >= state.tick);
                // A server far ahead (we were paused): jump to its tick.
                self.next_label = self.next_label.max(state.tick);
                self.history.push_back(state);
                if self.history.len() > HISTORY {
                    self.history.pop_front();
                }
            }
            _ => {}
        }
    }

    fn predict(&mut self) {
        let (Some(world), Some(auth), Some(me)) = (&mut self.world, self.history.back(), self.me)
        else {
            return;
        };
        world.set_state(auth.clone());
        for (_, input) in self.pending.iter().filter(|p| p.0 >= auth.tick) {
            world.step(&[*input]);
        }
        // Other humans: as they were at the tick they are shown at.
        let at = self
            .remote_tick
            .unwrap_or_else(|| auth.tick.saturating_sub(INTERP_DELAY));
        let Some(then) = self
            .history
            .iter()
            .rev()
            .find(|h| h.tick <= at)
            .or(self.history.front())
        else {
            return;
        };
        for (id, a) in world.avatars.iter_mut().enumerate() {
            if a.kind != AvatarKind::Human || id as EntityId == me {
                continue;
            }
            if let Some(n) = then.avatars.get(id) {
                *a = n.clone();
            }
        }
    }
}
