//! World snapshots. The server sends one to every client after every tick: the whole
//! [`WorldState`] (full), or only what changed since a state the client confirmed it holds
//! (delta), plus the events and scoreboard the client has not confirmed yet.
use rusty1v1_sim::building::Piece;
use rusty1v1_sim::game::Match;
use rusty1v1_sim::player::Avatar;
use rusty1v1_sim::rng::Rng;
use rusty1v1_sim::world::{PieceId, WorldState};
use rusty1v1_sim::zone::Zone;
use rusty1v1_sim::SimEvent;
use serde::{Deserialize, Serialize};

use crate::{ProtocolError, RosterEntry};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// World tick after the step this describes.
    pub tick: u64,
    /// The tick of the state this is a delta against; `None`: full snapshot.
    pub baseline: Option<u64>,
    /// Newest of this client's input commands the server has stepped with (`None`: none yet).
    pub last_input: Option<u64>,
    /// At the step: the newest command the server held from this client minus the tick it
    /// needed. Below 0 the command came too late and the previous one was repeated. The client
    /// steers its own tick with it (clock sync).
    pub lead: i32,
    pub rng: Rng,
    pub next_piece: PieceId,
    pub avatar_count: u32,
    /// Avatars that differ from the baseline (every avatar in a full snapshot).
    pub avatars: Vec<Avatar>,
    /// Pieces that are new or differ from the baseline.
    pub pieces: Vec<Piece>,
    /// Pieces of the baseline that are gone.
    pub removed: Vec<PieceId>,
    /// Events of the ticks the client has not confirmed, with their tick, oldest first.
    pub events: Vec<(u64, SimEvent)>,
    /// The scoreboard, when it changed since the client's confirmed tick.
    pub roster: Option<Vec<RosterEntry>>,
    /// The match flow's state (small, so always whole).
    pub game: Option<Match>,
    /// The zone (small, so always whole).
    pub zone: Option<Zone>,
    /// Clash rounds (small, so always whole).
    pub clash: Option<rusty1v1_sim::clash::Clash>,
    /// Task 12's state (`World::items`, `bots` and the families'), each only when it changed since the
    /// baseline: pickups can be many, and most of the time they lie still.
    pub ext: Option<Box<Ext>>,
}

/// The parts of [`WorldState`] Task 12 added, sent whole when one changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ext {
    pub items: Option<rusty1v1_sim::items::Items>,
    pub bots: Vec<rusty1v1_sim::bot::Bot>,
    pub br: Option<rusty1v1_sim::br::State>,
    pub ball: Option<rusty1v1_sim::ball::State>,
    pub zombies: Option<rusty1v1_sim::zombies::State>,
    pub training: Option<rusty1v1_sim::training::State>,
    /// Task 13: projectiles, explosive props, platform riders, lock-ons.
    pub projectiles: Option<rusty1v1_sim::projectile::State>,
    /// Task 16: champions, ability slots, statuses and the abilities' constructs.
    pub abilities: Option<rusty1v1_sim::abilities::State>,
}

impl Ext {
    fn of(s: &WorldState) -> Self {
        Self {
            items: s.items.clone(),
            bots: s.bots.clone(),
            br: s.br.clone(),
            ball: s.ball.clone(),
            zombies: s.zombies.clone(),
            training: s.training.clone(),
            projectiles: s.projectiles.clone(),
            abilities: s.abilities.clone(),
        }
    }
}

impl Snapshot {
    /// The state part of a snapshot of `now`, against `base` or full. The caller fills in
    /// `last_input`, `lead`, `events` and `roster`.
    pub fn of(now: &WorldState, base: Option<&WorldState>) -> Self {
        let (baseline, avatars, pieces, removed) = match base {
            None => (
                None,
                now.avatars.clone(),
                now.pieces.values().cloned().collect(),
                Vec::new(),
            ),
            Some(b) => (
                Some(b.tick),
                now.avatars
                    .iter()
                    .enumerate()
                    .filter(|(i, a)| b.avatars.get(*i) != Some(a))
                    .map(|(_, a)| a.clone())
                    .collect(),
                now.pieces
                    .iter()
                    .filter(|(id, p)| b.pieces.get(id) != Some(p))
                    .map(|(_, p)| p.clone())
                    .collect(),
                b.pieces
                    .keys()
                    .filter(|id| !now.pieces.contains_key(id))
                    .copied()
                    .collect(),
            ),
        };
        let ext = Ext::of(now);
        let ext = match base {
            Some(b) if Ext::of(b) == ext => None,
            _ => Some(Box::new(ext)),
        };
        Self {
            ext,
            tick: now.tick,
            baseline,
            last_input: None,
            lead: 0,
            rng: now.rng.clone(),
            next_piece: now.next_piece,
            avatar_count: now.avatars.len() as u32,
            avatars,
            pieces,
            removed,
            events: Vec::new(),
            roster: None,
            game: now.game.clone(),
            zone: now.zone.clone(),
            clash: now.clash.clone(),
        }
    }

    /// The full state this snapshot describes. `base` must be the state of tick `baseline`
    /// (ignored for a full snapshot).
    pub fn state(&self, base: Option<&WorldState>) -> Result<WorldState, ProtocolError> {
        let bad = |why: &str| {
            Err(ProtocolError::Decode(format!(
                "snapshot {}: {why}",
                self.tick
            )))
        };
        let mut s = match (self.baseline, base) {
            (None, _) => WorldState {
                tick: 0,
                rng: self.rng.clone(),
                avatars: Vec::new(),
                pieces: Default::default(),
                next_piece: 0,
                game: None,
                zone: None,
                clash: None,
                items: None,
                bots: Vec::new(),
                br: None,
                ball: None,
                zombies: None,
                training: None,
                projectiles: None,
                abilities: None,
            },
            (Some(t), Some(b)) if b.tick == t => b.clone(),
            (Some(t), _) => return Err(ProtocolError::MissingBaseline(t)),
        };
        let n = self.avatar_count as usize;
        if n < s.avatars.len() {
            return bad("fewer avatars than the baseline");
        }
        let mut slots: Vec<Option<Avatar>> = s.avatars.drain(..).map(Some).collect();
        slots.resize(n, None);
        for a in &self.avatars {
            match slots.get_mut(a.id as usize) {
                Some(slot) => *slot = Some(a.clone()),
                None => return bad("avatar id out of range"),
            }
        }
        let Some(avatars) = slots.into_iter().collect::<Option<Vec<_>>>() else {
            return bad("an avatar is missing");
        };
        s.avatars = avatars;
        for id in &self.removed {
            s.pieces.remove(id);
        }
        for p in &self.pieces {
            s.pieces.insert(p.id, p.clone());
        }
        (s.tick, s.rng, s.next_piece, s.game, s.zone, s.clash) = (
            self.tick,
            self.rng.clone(),
            self.next_piece,
            self.game.clone(),
            self.zone.clone(),
            self.clash.clone(),
        );
        if let Some(e) = &self.ext {
            let e = (**e).clone();
            (s.items, s.bots, s.br, s.ball, s.zombies, s.training) =
                (e.items, e.bots, e.br, e.ball, e.zombies, e.training);
            (s.projectiles, s.abilities) = (e.projectiles, e.abilities);
        }
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{decode, encode, ServerMsg};
    use rusty1v1_data::DataPack;
    use rusty1v1_sim::data::building::BuildingType;
    use rusty1v1_sim::{PlayerInput, World};
    use std::path::Path;

    pub fn data() -> DataPack {
        DataPack::load_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original"))
            .unwrap()
    }

    /// Two players; one walks and builds, then a wall gets edited away.
    fn states() -> Vec<WorldState> {
        let mut w = World::new(&data(), "1v1", 3).unwrap();
        let mut ev = Vec::new();
        let (a, b) = (w.add_player(&mut ev), w.add_player(&mut ev));
        // The match's 3 s countdown (`sim::game`) first: nobody can act before it.
        for _ in 0..60 {
            w.step(&[]);
        }
        let mut out = vec![w.state()];
        for t in 0..120 {
            let ia = PlayerInput {
                player: a,
                move_y: 1.0,
                build: (t == 45).then_some(BuildingType::Wall),
                place: t > 45,
                yaw: t as f32 * 0.05,
                ..PlayerInput::default()
            };
            let ib = PlayerInput {
                player: b,
                move_x: if t < 60 { 1.0 } else { 0.0 },
                ..PlayerInput::default()
            };
            w.step(&[ia, ib]);
            out.push(w.state());
        }
        out
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn full_and_delta_rebuild_every_state() {
        let s = states();
        assert!(s.last().unwrap().pieces.len() > 2, "the run built nothing");
        let (mut full_bytes, mut delta_bytes) = (0, 0);
        for (i, now) in s.iter().enumerate() {
            let full = Snapshot::of(now, None);
            let wire: ServerMsg = decode(&encode(&ServerMsg::Snapshot(Box::new(full)))).unwrap();
            let ServerMsg::Snapshot(full) = wire else {
                unreachable!()
            };
            assert_eq!(&full.state(None).unwrap(), now);
            for back in [1, 5, 40] {
                let Some(base) = i.checked_sub(back).map(|j| &s[j]) else {
                    continue;
                };
                let d = Snapshot::of(now, Some(base));
                assert_eq!(&d.state(Some(base)).unwrap(), now, "tick {i} - {back}");
                if back == 1 {
                    (full_bytes, delta_bytes) = (
                        full_bytes + encode(&full).len(),
                        delta_bytes + encode(&d).len(),
                    );
                }
            }
        }
        // Unchanged pieces are left out of a delta (both avatars move every tick here).
        assert!(delta_bytes < full_bytes, "{delta_bytes} vs {full_bytes}");
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn a_delta_needs_its_baseline() {
        let s = states();
        let d = Snapshot::of(&s[10], Some(&s[9]));
        assert_eq!(
            d.state(Some(&s[8])),
            Err(ProtocolError::MissingBaseline(s[9].tick))
        );
        assert_eq!(
            d.state(None),
            Err(ProtocolError::MissingBaseline(s[9].tick))
        );
        let mut broken = Snapshot::of(&s[10], None);
        broken.avatars.pop();
        assert!(broken.state(None).is_err());
    }
}
