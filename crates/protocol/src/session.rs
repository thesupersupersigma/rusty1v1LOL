//! The client side of a match: sends the local player's commands, keeps the server's
//! authoritative states and turns them into the world to draw.
//!
//! - **Prediction:** the local player's commands are applied at once to a copy of the newest
//!   authoritative state ([`Session::world`]), with the same deterministic sim the server runs.
//! - **Reconciliation:** each new snapshot replaces that state; the commands the server has not
//!   used yet are replayed on top, so a wrong guess is corrected within one round trip.
//! - **Interpolation:** other players are drawn [`INTERP_DELAY`] ticks in the past, between two
//!   snapshots, instead of being guessed.
//! - **Clock:** the server reports how early each command arrived (`Snapshot::lead`); the
//!   session sends extra commands when they are late and skips one when they are far ahead.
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

/// Other players are shown this many ticks (100 ms) behind the newest snapshot.
pub const INTERP_DELAY: u64 = 2;
/// Ticks between two clock corrections (longer than a round trip, so one is seen before the next).
const STEER_COOLDOWN: u32 = 10;
/// Commands kept for replay at most (6.4 s): beyond that the server is not listening anyway.
const MAX_PENDING: usize = 128;

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Connecting,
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
    /// Remote players' feet one tick before the drawn one, by id.
    remote_previous: Vec<Option<Vec3>>,
}

impl Session {
    /// Says hello over `transport`. `data` must be the server's data pack.
    pub fn connect(
        mut transport: Box<dyn Transport>,
        data: DataPack,
        name: &str,
        min_lead: i32,
    ) -> Self {
        transport.send(encode(&ClientMsg::Hello {
            version: PROTOCOL_VERSION,
            name: name.to_owned(),
        }));
        Self {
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
            remote_previous: Vec::new(),
        }
    }

    pub fn status(&self) -> &Status {
        &self.status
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

    /// New server events since the last call, in order.
    pub fn take_events(&mut self) -> Vec<SimEvent> {
        std::mem::take(&mut self.events)
    }

    /// Where a remote player's feet were one tick before the drawn state (`None`: not remote).
    pub fn remote_previous(&self, id: EntityId) -> Option<Vec3> {
        self.remote_previous.get(id as usize).copied().flatten()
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
        if self.lead < self.min_lead {
            let behind = (self.min_lead - self.lead).clamp(0, 5) as usize;
            self.cooldown = STEER_COOLDOWN;
            self.lead = self.min_lead; // until the server reports the effect
            return 1 + behind;
        }
        if self.lead > self.min_lead + 3 {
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
        self.transport.send(encode(&ClientMsg::Input {
            ack: self.history.back().map(|s| s.tick),
            first,
            inputs: self.pending.iter().skip(skip).map(|p| p.1).collect(),
        }));
    }

    /// Reads every message that has arrived, then rebuilds the predicted world.
    pub fn update(&mut self) {
        while let Some(bytes) = self.transport.recv() {
            match decode::<ServerMsg>(&bytes) {
                Ok(m) => self.handle(m),
                Err(e) => self.close(format!("server sent garbage: {e}")),
            }
        }
        if let (Some(why), Status::Connecting | Status::Playing) =
            (self.transport.closed(), &self.status)
        {
            self.status = Status::Closed(format!("disconnected: {why}"));
        }
        self.predict();
    }

    /// Leaves on purpose.
    pub fn leave(&mut self) {
        if self.status == Status::Playing {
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
            } if self.status == Status::Connecting => {
                if version != crate::PROTOCOL_VERSION {
                    return self.close(format!("server speaks protocol {version}"));
                }
                match World::new(&self.data, &mode, seed) {
                    Ok(w) => self.world = Some(w),
                    Err(e) => return self.close(format!("cannot build the server's world: {e}")),
                }
                (self.me, self.next_label, self.last_event) = (Some(player), tick, tick);
                self.status = Status::Playing;
            }
            ServerMsg::Rejected { reason } => self.close(format!("rejected: {reason}")),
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
        // Other humans: between the two snapshots INTERP_DELAY ticks back.
        let at = auth.tick.saturating_sub(INTERP_DELAY);
        let state_at = |t: u64| self.history.iter().rev().find(|h| h.tick <= t);
        self.remote_previous.clear();
        self.remote_previous.resize(world.avatars.len(), None);
        let (Some(now), Some(before)) = (state_at(at), state_at(at.saturating_sub(1))) else {
            return;
        };
        for (id, a) in world.avatars.iter_mut().enumerate() {
            if a.kind != AvatarKind::Human || id as EntityId == me {
                continue;
            }
            if let Some(n) = now.avatars.get(id) {
                *a = n.clone();
                self.remote_previous[id] = Some(before.avatars.get(id).map_or(n.pos, |b| b.pos));
            }
        }
    }
}
