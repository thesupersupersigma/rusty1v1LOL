//! The server's lobby and rooms (`docs/port/netcode.md` §11): connections say hello with the mode
//! they want, wait in that mode's queue, and when enough are waiting they get a [`Room`] of their own.
//! Every room runs one match; players leave it (closing their connection) for the menu, and "Play
//! again" is a new connection in the queue, as the original leaves its Photon room and matchmakes
//! again (`MatchResultScreen.PlayAgainPressed`, `Connector.cs:404-414`). Rooms run side by side and
//! close when their last player has left. Transport-agnostic, like the room.
//!
//! Since Task 14 a connection may be signed in (the backend's account, `docs/port/backend.md`): it plays under the
//! account's display name, whatever its hello says, and when its match is decided the lobby reports every signed-in
//! player's result ([`LobbyReport::results`]) for the server to write. Results never come from a client.
use rusty1v1_data::modes::{MatchmakingType, ModeInfo};
use rusty1v1_data::DataPack;
use rusty1v1_sim::{EntityId, SimEvent};
use std::collections::{BTreeMap, VecDeque};

use crate::api::{self, PlayerResult};

use crate::room::{ClientId, Host, Room, TickReport};
use crate::transport::Transport;
use crate::{clean_name, decode, encode, ClientMsg, ServerMsg, PROTOCOL_VERSION};

/// A connection as the lobby numbers it (rooms number their own).
pub type ConnId = u64;
pub type RoomId = u64;

/// Rooms kept after they closed, for logs and tests.
const KEEP_CLOSED: usize = 8;

/// Seconds a party's first queued member waits for the others before the party goes without them
/// (`GameProperties._temporaryPartyWaitTimeout`, the original's wait for a party to gather in a room,
/// `PartyRoomConnector.WaitForTemporaryParty`; used here for every party, **inferred**).
const PARTY_WAIT: f32 = 10.0;

/// The backend's account behind a connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signed {
    pub account: u64,
    /// The display name; `None` until chosen (such a player cannot queue yet).
    pub name: Option<String>,
    /// The party it queues with and how many of its members the lobby waits for (the backend's party queue,
    /// `docs/port/backend.md` §9.3): they go into one room, never split.
    pub party: Option<(u64, usize)>,
    /// The matchmaking rating: the account's trophies (`GameModeConnector.GetUserRating`, `DEC/Assets/Scripts/
    /// GameModeConnector.cs:270-278`: the rank road's XP, the same for every mode). Unsigned connections have 0.
    pub rating: i32,
    /// Each champion's level (`api::wallet::Wallet::levels`, Task 17): what the room plays it at.
    pub levels: BTreeMap<String, u8>,
    /// The champion level of its party's friendly battle (the party room's `friendly` and `champLevel`, set by
    /// the party's leader and read from the backend, never from the client): in a custom game the party's room
    /// plays every champion at it (`PhotonUtils.IsFriendlyBattle`, `PlayerChampion.Awake`). `None`: not one.
    pub friendly: Option<u8>,
}

/// The decided match of a room, for the backend.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchRecord {
    pub room: RoomId,
    pub mode: String,
    pub players: Vec<PlayerResult>,
}

struct Waiting {
    id: ConnId,
    transport: Box<dyn Transport>,
    signed: Option<Signed>,
    /// The accepted `Hello` (as sent, the room reads it again) and the mode it queues for.
    hello: Option<(Vec<u8>, String, String)>,
    /// The lobby tick the hello came in (for the autostart wait).
    since: u64,
}

pub struct Slot {
    pub id: RoomId,
    pub mode: String,
    pub host: Host,
    /// Signed-in players of the room: (player, account).
    pub accounts: Vec<(EntityId, u64)>,
    /// The match's results were reported.
    pub recorded: bool,
    /// When each player last died (tick), for the placements ([`api::placement`]).
    pub deaths: Vec<(EntityId, u64)>,
}

/// What happened in one [`Lobby::tick`].
#[derive(Debug, Default)]
pub struct LobbyReport {
    /// Each room's step: its events and closed connections.
    pub rooms: Vec<(RoomId, TickReport)>,
    /// (room, mode, player names) of rooms opened this tick.
    pub opened: Vec<(RoomId, String, Vec<String>)>,
    pub closed_rooms: Vec<RoomId>,
    /// (connection, mode, queue length) for every queue change.
    pub queued: Vec<(ConnId, String, usize)>,
    /// (connection, why) of connections that left before a room.
    pub left: Vec<(ConnId, String)>,
    /// Matches decided this tick with signed-in players.
    pub results: Vec<MatchRecord>,
}

pub struct Lobby {
    data: DataPack,
    default_mode: String,
    /// `--max-players`: a fixed room size for every mode (testing); 0 = each mode's `MaxPlayers`.
    room_size: usize,
    seed: u64,
    ticks: u64,
    waiting: Vec<Waiting>,
    next_conn: ConnId,
    rooms: Vec<Slot>,
    next_room: RoomId,
    closed: VecDeque<Slot>,
    pub bytes_sent: u64,
}

impl Lobby {
    /// A mode's room holds its `MaxPlayers` (`room_size` > 0 overrides it, `--max-players`); room `n`
    /// gets seed `seed + n`.
    pub fn new(data: &DataPack, default_mode: &str, seed: u64, room_size: usize) -> Self {
        Self {
            data: data.clone(),
            default_mode: default_mode.to_owned(),
            room_size,
            seed,
            ticks: 0,
            waiting: Vec::new(),
            next_conn: 0,
            rooms: Vec::new(),
            next_room: 0,
            closed: VecDeque::new(),
            bytes_sent: 0,
        }
    }

    pub fn add(&mut self, transport: Box<dyn Transport>) -> ConnId {
        self.add_signed(transport, None)
    }

    /// A connection of a signed-in player (or not: `None`).
    pub fn add_signed(&mut self, transport: Box<dyn Transport>, signed: Option<Signed>) -> ConnId {
        let id = self.next_conn;
        self.next_conn += 1;
        self.waiting.push(Waiting {
            id,
            transport,
            signed,
            hello: None,
            since: 0,
        });
        id
    }

    /// (room size, players that may start it after the wait, the wait in ticks) of `mode`:
    /// `MaxPlayers`, `MinPlayers` and `MaxWaitTimeUntilAutostart` (`InGameGameStarter`: a room starts
    /// full, or with at least `MinPlayers` once the autostart time has passed).
    fn sizes(&self, mode: &str) -> (usize, usize, u64) {
        let m = self.data.modes.mode(mode);
        let max = if self.room_size > 0 {
            self.room_size
        } else {
            m.map_or(2, |m| m.max_players.max(1) as usize)
        };
        let min = m.map_or(max, |m| (m.min_players.max(1) as usize).min(max));
        let dt = self.data.player.time.fixed_delta_time;
        let wait = m.map_or(0.0, |m| m.max_wait_time_until_autostart.max(0.0));
        (max, min, (wait / dt).round() as u64)
    }

    pub fn rooms(&self) -> &[Slot] {
        &self.rooms
    }

    /// Rooms that closed, newest last (the last few).
    pub fn closed_rooms(&self) -> impl Iterator<Item = &Slot> {
        self.closed.iter()
    }

    /// Connections in the queue of `mode`.
    pub fn queued(&self, mode: &str) -> usize {
        self.waiting
            .iter()
            .filter(|w| w.hello.as_ref().is_some_and(|h| h.1 == mode))
            .count()
    }

    pub fn connections(&self) -> usize {
        self.waiting.len()
            + self
                .rooms
                .iter()
                .map(|r| r.host.connections())
                .sum::<usize>()
    }

    /// Why a hello is turned away, or the mode it queues for.
    fn check(
        data: &DataPack,
        default_mode: &str,
        version: u16,
        name: &str,
        mode: &str,
    ) -> Result<String, String> {
        if version != PROTOCOL_VERSION {
            return Err(format!(
                "protocol version {version}, the server speaks {PROTOCOL_VERSION}"
            ));
        }
        if clean_name(name).is_none() {
            return Err("empty name".into());
        }
        let mode = if mode.is_empty() { default_mode } else { mode };
        match data.modes.mode(mode) {
            None => Err(format!("no mode {mode:?}")),
            // An offline mode only if the server was started with it (`--mode Practice`, testing).
            Some(m) if m.is_offline && mode != default_mode => {
                Err(format!("{mode} is played offline"))
            }
            Some(_) => Ok(mode.to_owned()),
        }
    }

    /// Reads the queue, opens the rooms that are full, steps every room once and closes empty ones.
    pub fn tick(&mut self) -> LobbyReport {
        let mut report = LobbyReport::default();
        let mut changed: Vec<String> = Vec::new();
        // The queue: hellos, leavers.
        let mut i = 0;
        while i < self.waiting.len() {
            let mut gone = None;
            {
                let w = &mut self.waiting[i];
                while let Some(bytes) = w.transport.recv() {
                    match decode::<ClientMsg>(&bytes) {
                        Ok(ClientMsg::Hello {
                            version,
                            mut name,
                            skin,
                            mode,
                            team,
                            pickaxe,
                            champion,
                        }) if w.hello.is_none() => {
                            // A signed-in player is the account's name (`api`: names are unique).
                            let bytes = match &w.signed {
                                None => bytes,
                                Some(Signed { name: None, .. }) => Vec::new(),
                                Some(Signed { name: Some(n), .. }) => {
                                    name.clone_from(n);
                                    encode(&ClientMsg::Hello {
                                        version,
                                        name: name.clone(),
                                        skin,
                                        mode: mode.clone(),
                                        team,
                                        pickaxe,
                                        champion,
                                    })
                                }
                            };
                            let checked = if bytes.is_empty() {
                                Err("choose a display name first".to_owned())
                            } else {
                                Self::check(&self.data, &self.default_mode, version, &name, &mode)
                            };
                            match checked {
                                Ok(mode) => {
                                    changed.push(mode.clone());
                                    w.hello = Some((bytes, mode, name));
                                    w.since = self.ticks;
                                }
                                Err(reason) => {
                                    let m = encode(&ServerMsg::Rejected {
                                        reason: reason.clone(),
                                    });
                                    self.bytes_sent += m.len() as u64;
                                    w.transport.send(m);
                                    gone = Some(format!("rejected: {reason}"));
                                    break;
                                }
                            }
                        }
                        // Commands before a room are not possible with a real client; drop them.
                        Ok(ClientMsg::Input { .. }) => {}
                        Ok(ClientMsg::Bye) => {
                            gone = Some("left the queue".into());
                            break;
                        }
                        Ok(m) => {
                            gone = Some(format!("unexpected {m:?}"));
                            break;
                        }
                        Err(e) => {
                            gone = Some(e.to_string());
                            break;
                        }
                    }
                }
                if gone.is_none() {
                    gone = w.transport.closed();
                }
            }
            if let Some(why) = gone {
                let mut w = self.waiting.remove(i);
                w.transport.close();
                if let Some((_, mode, _)) = w.hello {
                    changed.push(mode);
                }
                report.left.push((w.id, why));
            } else {
                i += 1;
            }
        }
        // Full queues become rooms, oldest first; so do queues of `MinPlayers` whose oldest has waited
        // the autostart time. Parties go whole (`pick`).
        self.ticks += 1;
        let now = self.ticks;
        let mut modes: Vec<String> = self
            .waiting
            .iter()
            .filter_map(|w| w.hello.as_ref().map(|h| h.1.clone()))
            .collect();
        modes.sort();
        modes.dedup();
        for mode in &modes {
            while let Some((take, size)) = self.pick(mode, now) {
                self.open(mode, size, take, &mut report);
                changed.push(mode.clone());
            }
        }
        changed.sort();
        changed.dedup();
        for mode in &changed {
            let (max, _, _) = self.sizes(mode);
            let n = self.queued(mode);
            let msg = encode(&ServerMsg::Queued {
                players: n as u32,
                max: max as u32,
            });
            for w in self
                .waiting
                .iter_mut()
                .filter(|w| w.hello.as_ref().is_some_and(|h| &h.1 == mode))
            {
                self.bytes_sent += msg.len() as u64;
                w.transport.send(msg.clone());
                report.queued.push((w.id, mode.clone(), n));
            }
        }
        // The rooms.
        for slot in &mut self.rooms {
            let before = slot.host.bytes_sent;
            let r = slot.host.tick();
            self.bytes_sent += slot.host.bytes_sent - before;
            let room = &slot.host.room;
            for e in &r.events {
                match e {
                    SimEvent::Killed { victim: p, .. } | SimEvent::Respawned { player: p, .. } => {
                        slot.deaths.retain(|d| d.0 != *p);
                        if matches!(e, SimEvent::Killed { .. }) {
                            slot.deaths.push((*p, room.world().tick));
                        }
                    }
                    _ => {}
                }
            }
            report.rooms.push((slot.id, r));
            // `GameManager.PostGameUpdates`, once per match, for the players with an account.
            let game = room.world().game.as_ref().filter(|g| g.outcome.is_some());
            if let (false, Some(g), Some(m)) =
                (slot.recorded, game, self.data.modes.mode(&slot.mode))
            {
                slot.recorded = true;
                if !slot.accounts.is_empty() {
                    report.results.push(MatchRecord {
                        room: slot.id,
                        mode: slot.mode.clone(),
                        players: api::results(m, g, room.roster(), &slot.accounts, &slot.deaths),
                    });
                }
            }
        }
        let mut k = 0;
        while k < self.rooms.len() {
            if self.rooms[k].host.connections() == 0 {
                let slot = self.rooms.remove(k);
                report.closed_rooms.push(slot.id);
                self.closed.push_back(slot);
                if self.closed.len() > KEEP_CLOSED {
                    self.closed.pop_front();
                }
            } else {
                k += 1;
            }
        }
        report
    }

    /// The next room of `mode` if one opens now: the connections it takes (indices into `waiting`) and its size.
    /// The queue is read in units: a connection alone, or a party's queued members (at its first member's place),
    /// which wait for the whole party (or [`PARTY_WAIT`]) and go into one room or none (Photon reserved a room's
    /// slots for the whole party: `PartyGameConnector.JoinRoom`, `expectedUsers`). A party in a custom game gets
    /// a room of its own, its size (`PartyRoomConnector.PartyStartGamePrivate` → `PartyGameConnector`'s private
    /// room with `MaxPlayers` = the party).
    fn pick(&self, mode: &str, now: u64) -> Option<(Vec<usize>, usize)> {
        let (max, min, wait) = self.sizes(mode);
        let party_wait = (PARTY_WAIT / self.data.player.time.fixed_delta_time).round() as u64;
        // (members, party and its size, its rating: the first member's, as the party leader searched with his own,
        // `PartyGameConnector.GetUserRating`)
        type Unit = (Vec<usize>, Option<(u64, usize)>, i32);
        let mut units: Vec<Unit> = Vec::new();
        for (i, w) in self.waiting.iter().enumerate() {
            if !w.hello.as_ref().is_some_and(|h| h.1 == mode) {
                continue;
            }
            let party = w.signed.as_ref().and_then(|s| s.party);
            match units
                .iter_mut()
                .find(|u| party.is_some() && u.1.map(|p| p.0) == party.map(|p| p.0))
            {
                Some(u) => u.0.push(i),
                None => units.push((vec![i], party, w.signed.as_ref().map_or(0, |s| s.rating))),
            }
        }
        units.retain(|(m, party, _)| match party {
            None => true,
            Some((_, n)) => m.len() >= *n || now - self.waiting[m[0]].since >= party_wait,
        });
        if self.data.modes.mode(mode).is_some_and(|m| m.is_custom_game) {
            if let Some((m, _, _)) = units.iter().find(|u| u.1.is_some()) {
                return Some((m.clone(), m.len()));
            }
        }
        // Each unit, oldest first, is a room the others may join (`JoinRandomRoom` fills the open rooms): a unit fits
        // when its rating is in the room's window or the room's rating in its own (both wait here, both are rooms).
        // Unrated (not `ranked`) everyone fits, so the oldest unit's room is the only one tried.
        let m = self.data.modes.mode(mode);
        let online = self.connections();
        let ranked = m.is_some_and(|m| ranked(m, online));
        let dt = self.data.player.time.fixed_delta_time;
        let window = |u: &Unit| {
            m.map_or(0, |m| {
                rating_window(m, (now - self.waiting[u.0[0]].since) as f32 * dt, online)
            })
        };
        for (k, anchor) in units.iter().enumerate() {
            let fits = |u: &Unit| {
                !ranked || (u.2 - anchor.2).abs() as i64 <= window(anchor).max(window(u))
            };
            // shortcut: a party larger than the room (only with `--max-players`) never fits and waits.
            let mut take: Vec<usize> = Vec::new();
            for (m, _, _) in std::iter::once(anchor).chain(
                units
                    .iter()
                    .enumerate()
                    .filter(|&(j, u)| j != k && fits(u))
                    .map(|(_, u)| u),
            ) {
                if take.len() + m.len() <= max {
                    take.extend(m);
                }
            }
            let Some(oldest) = take.iter().map(|&i| self.waiting[i].since).min() else {
                continue;
            };
            if take.len() >= max || take.len() >= min && now - oldest >= wait {
                return Some((take, max));
            }
            if !ranked {
                break;
            }
        }
        None
    }

    /// A room of `size` for the queued connections `take` (indices into `waiting`).
    fn open(&mut self, mode: &str, size: usize, mut take: Vec<usize>, report: &mut LobbyReport) {
        let id = self.next_room;
        self.next_room += 1;
        let players = take.len().min(size);
        let room = match Room::new(&self.data, mode, self.seed + id, size) {
            Ok(mut r) => {
                r.expect_players(players);
                r
            }
            Err(e) => {
                // Checked in `check`; a mode the sim cannot build turns its queue away.
                for w in self
                    .waiting
                    .iter_mut()
                    .filter(|w| w.hello.as_ref().is_some_and(|h| h.1 == mode))
                {
                    w.transport.send(encode(&ServerMsg::Rejected {
                        reason: e.to_string(),
                    }));
                    w.transport.close();
                }
                self.waiting
                    .retain(|w| !w.hello.as_ref().is_some_and(|h| h.1 == mode));
                return;
            }
        };
        let mut host = Host::new(room);
        let mut names = Vec::new();
        let mut accounts = Vec::new();
        // In queue order.
        take.sort_unstable();
        let mut joining: Vec<Waiting> =
            take.iter().rev().map(|&i| self.waiting.remove(i)).collect();
        joining.reverse();
        // A friendly battle (`PhotonUtils.IsFriendlyBattle`: a custom game whose room has `friendly`; the room is
        // the party's own, `pick`): every player's champion at the leader's level (0..10,
        // `PartyFriendlyBattleUI.MAX_CHAMPION_LEVEL`) instead of the account's (`DEC/PlayerChampion.cs:26`).
        let custom = self.data.modes.mode(mode).is_some_and(|m| m.is_custom_game);
        let friendly = joining
            .first()
            .and_then(|w| w.signed.as_ref()?.friendly)
            .filter(|_| custom)
            .map(|l| l.min(10));
        for w in joining {
            let (hello, _, name) = w.hello.expect("queued");
            host.room
                .set_next_party(w.signed.as_ref().and_then(|s| s.party).map(|p| p.0));
            host.room.set_next_levels(match friendly {
                Some(l) => (self.data.abilities.champions.iter())
                    .map(|c| (c.id.clone(), l))
                    .collect(),
                None => w
                    .signed
                    .as_ref()
                    .map(|s| s.levels.clone())
                    .unwrap_or_default(),
            });
            let client = host.join(w.transport, &hello);
            if let (Some(s), Some(p)) = (w.signed, host.room.player_of(client)) {
                accounts.push((p, s.account));
            }
            names.push(name);
        }
        // Welcome and the first snapshot go out now, not with the next step.
        let before = host.bytes_sent;
        host.exchange();
        self.bytes_sent += host.bytes_sent - before;
        report.opened.push((id, mode.to_owned(), names));
        self.rooms.push(Slot {
            id,
            mode: mode.to_owned(),
            host,
            accounts,
            recorded: false,
            deaths: Vec::new(),
        });
    }
}

impl Host {
    /// Adds a connection whose `Hello` the lobby already read.
    pub fn join(&mut self, t: Box<dyn Transport>, hello: &[u8]) -> ClientId {
        let id = self.add(t);
        // A hello the lobby accepted is one the room accepts (the room is new and not full).
        let _ = self.room.receive(id, hello);
        id
    }
}

/// Whether `mode` matches by rating with `online` players connected (`GameModeConnector.ShouldUseRank`,
/// `DEC/Assets/Scripts/GameModeConnector.cs:419-430`): a competitive mode always; a `PhotonRanked` one only from
/// `LowPopulation` players online (below it everyone fills the first open room). The 11 `UnityMatchmaker` modes are all
/// competitive: their ticket rules were Unity's server's, so they take the Photon ones (**inferred**).
pub fn ranked(mode: &ModeInfo, online: usize) -> bool {
    mode.is_competitive
        || mode.matchmaking_type == MatchmakingType::PhotonRanked
            && online >= mode.low_population_default.max(0) as usize
}

/// How far from its rating a waiting room takes players after `waited` seconds (`ModeInfo.
/// GetRoomInitialRangeToUseByPlayerRating`, `GameModeConnector.RatingRangeIncCoroutine` / `IncreaseRoomRatingRange`,
/// `DEC/Assets/Scripts/GameModeConnector.cs:227-268`, `DEC/ModeInfo.cs:584-588, 660-688`): `InitialRange`, then every
/// `RangeIncreaseTime` seconds cycle `k` (from 1) widens it by `k × round(RangeIncreaseFactor / online)`, times
/// `HardIncreaseFactor` once `k × RangeIncreaseTime` ≥ `MaxWaitTimeBeforeHardIncrease`. The remote overrides
/// (`ModeInfoOverrides`) are not on disk: none (**inferred**).
pub fn rating_window(mode: &ModeInfo, waited: f32, online: usize) -> i64 {
    let step = mode.range_increase_time.max(1);
    // `Mathf.RoundToInt` rounds halves to even.
    let inc = (mode.range_increase_factor_default / online.max(1) as f32).round_ties_even() as i64;
    let cycles = (waited / step as f32).floor() as i64;
    (1..=cycles).fold(i64::from(mode.initial_range), |w, k| {
        let hard = if k * i64::from(step) >= i64::from(mode.max_wait_time_before_hard_increase) {
            i64::from(mode.hard_increase_factor)
        } else {
            1
        };
        w.saturating_add((inc * k).saturating_mul(hard))
    })
}

/// The events of a room's step that concern the lobby's log.
pub fn match_events(r: &TickReport) -> impl Iterator<Item = &SimEvent> {
    r.events.iter().filter(|e| {
        matches!(
            e,
            SimEvent::RoundCountdown { .. }
                | SimEvent::RoundStarted { .. }
                | SimEvent::RoundEnded { .. }
                | SimEvent::WaitingForPlayers
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{Session, Status};
    use crate::transport::pair;

    fn data() -> DataPack {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/original");
        DataPack::load_dir(std::path::Path::new(dir)).unwrap()
    }

    /// A client of `lobby` over an in-memory pipe, queueing for `mode`.
    fn join(lobby: &mut Lobby, data: &DataPack, name: &str, mode: &str) -> Session {
        let (client, server) = pair(None, 0);
        lobby.add(Box::new(server));
        Session::queue(
            Box::new(client),
            data.clone(),
            name,
            (&data.skins.default, "", ""),
            mode,
            None,
            0,
        )
    }

    /// A signed-in client (`account`, in `party` of that many members) queueing for `mode`.
    fn join_as(
        lobby: &mut Lobby,
        data: &DataPack,
        account: u64,
        party: Option<(u64, usize)>,
        mode: &str,
    ) -> Session {
        let (client, server) = pair(None, 0);
        let name = format!("p{account}");
        lobby.add_signed(
            Box::new(server),
            Some(Signed {
                account,
                name: Some(name.clone()),
                party,
                rating: 0,
                levels: BTreeMap::new(),
                friendly: None,
            }),
        );
        Session::queue(
            Box::new(client),
            data.clone(),
            &name,
            (&data.skins.default, "", ""),
            mode,
            None,
            0,
        )
    }

    /// A signed-in solo client with `rating` trophies queueing for `mode`.
    fn join_rated(
        lobby: &mut Lobby,
        data: &DataPack,
        account: u64,
        rating: i32,
        mode: &str,
    ) -> Session {
        join_party_rated(lobby, data, account, None, rating, mode)
    }

    fn join_party_rated(
        lobby: &mut Lobby,
        data: &DataPack,
        account: u64,
        party: Option<(u64, usize)>,
        rating: i32,
        mode: &str,
    ) -> Session {
        let (client, server) = pair(None, 0);
        let name = format!("p{account}");
        lobby.add_signed(
            Box::new(server),
            Some(Signed {
                account,
                name: Some(name.clone()),
                party,
                rating,
                levels: BTreeMap::new(),
                friendly: None,
            }),
        );
        Session::queue(
            Box::new(client),
            data.clone(),
            &name,
            (&data.skins.default, "", ""),
            mode,
            None,
            0,
        )
    }

    fn accounts(slot: &Slot) -> Vec<u64> {
        let mut a: Vec<u64> = slot.accounts.iter().map(|a| a.1).collect();
        a.sort_unstable();
        a
    }

    /// The team of `account` in `slot`'s match.
    fn team_of(slot: &Slot, account: u64) -> Option<u8> {
        let p = slot.accounts.iter().find(|a| a.1 == account)?.0;
        let g = slot.host.room.world().game.as_ref()?;
        g.teams.iter().find(|t| t.0 == p).map(|t| t.1)
    }

    fn run(lobby: &mut Lobby, clients: &mut [&mut Session], ticks: usize) {
        for _ in 0..ticks {
            for c in clients.iter_mut() {
                c.update();
                for _ in 0..c.commands_due() {
                    c.send(Default::default());
                }
            }
            lobby.tick();
        }
        for c in clients.iter_mut() {
            c.update();
        }
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn rooms_hold_the_modes_players_and_teams_start_full() {
        let d = data();
        let mut lobby = Lobby::new(&d, "1v1", 0, 0);
        let mut c: Vec<Session> = (0..3)
            .map(|i| join(&mut lobby, &d, &format!("p{i}"), "2v2"))
            .collect();
        let mut refs: Vec<&mut Session> = c.iter_mut().collect();
        run(&mut lobby, &mut refs, 5);
        assert_eq!(
            (lobby.rooms().len(), lobby.queued("2v2")),
            (0, 3),
            "2v2 needs 4"
        );
        let mut d4 = join(&mut lobby, &d, "p3", "2v2");
        refs.push(&mut d4);
        run(&mut lobby, &mut refs, 5);
        assert_eq!(lobby.rooms().len(), 1);
        let w = lobby.rooms()[0].host.room.world();
        let g = w.game.as_ref().unwrap();
        assert_eq!((g.players.len(), g.teams.len()), (4, 4));
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn a_signed_player_plays_its_champion_at_the_accounts_level() {
        let d = data();
        let mut lobby = Lobby::new(&d, "1v1", 0, 0);
        let mut c: Vec<Session> = [
            ("lol.1v1.champions.violet", 4u8),
            ("lol.1v1.champions.fang", 0),
        ]
        .iter()
        .enumerate()
        .map(|(i, &(champion, _))| {
            let (client, server) = pair(None, 0);
            // Account 1 has Violet at 4 (and Quick at 7, not played); account 2 nothing.
            let levels = if i == 0 {
                BTreeMap::from([
                    ("lol.1v1.champions.violet".to_owned(), 4),
                    ("lol.1v1.champions.quick".to_owned(), 7),
                ])
            } else {
                BTreeMap::new()
            };
            let name = format!("p{i}");
            lobby.add_signed(
                Box::new(server),
                Some(Signed {
                    account: i as u64 + 1,
                    name: Some(name.clone()),
                    party: None,
                    rating: 0,
                    levels,
                    friendly: None,
                }),
            );
            Session::queue(
                Box::new(client),
                d.clone(),
                &name,
                (&d.skins.default, "", champion),
                "1v1",
                None,
                0,
            )
        })
        .collect();
        let mut refs: Vec<&mut Session> = c.iter_mut().collect();
        run(&mut lobby, &mut refs, 5);
        let slot = &lobby.rooms()[0];
        let w = slot.host.room.world();
        let level = |account: u64| {
            let p = slot.accounts.iter().find(|a| a.1 == account).unwrap().0;
            rusty1v1_sim::abilities::kit(w, p).unwrap().level
        };
        assert_eq!(level(1), 4, "Violet at the account's 4, not Quick's 7");
        assert_eq!(level(2), rusty1v1_sim::abilities::DEFAULT_LEVEL);
    }

    /// Two accounts (1: Violet at 4; 2: Fang, nothing) in party 9 whose friendly battle is `friendly`, queued for
    /// `mode`; the levels their champions play at once the room is open.
    fn friendly_levels(mode: &str, friendly: Option<u8>, extra: usize) -> Vec<u8> {
        let d = data();
        let mut lobby = Lobby::new(&d, mode, 0, 0);
        let champions = ["lol.1v1.champions.violet", "lol.1v1.champions.fang"];
        let mut c: Vec<Session> = (0..2 + extra)
            .map(|i| {
                let (client, server) = pair(None, 0);
                let name = format!("p{i}");
                let levels = match i {
                    0 => BTreeMap::from([("lol.1v1.champions.violet".to_owned(), 4)]),
                    _ => BTreeMap::new(),
                };
                lobby.add_signed(
                    Box::new(server),
                    Some(Signed {
                        account: i as u64 + 1,
                        name: Some(name.clone()),
                        party: (i < 2).then_some((9, 2)),
                        rating: 0,
                        levels,
                        friendly: friendly.filter(|_| i < 2),
                    }),
                );
                let look = (d.skins.default.as_str(), "", champions[i % 2]);
                Session::queue(Box::new(client), d.clone(), &name, look, mode, None, 0)
            })
            .collect();
        let mut refs: Vec<&mut Session> = c.iter_mut().collect();
        run(&mut lobby, &mut refs, 5);
        let slot = &lobby.rooms()[0];
        let w = slot.host.room.world();
        (1..=2)
            .map(|account| {
                let p = slot.accounts.iter().find(|a| a.1 == account).unwrap().0;
                rusty1v1_sim::abilities::kit(w, p).unwrap().level
            })
            .collect()
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn a_friendly_battle_plays_everyone_at_the_leaders_level() {
        // `PlayerChampion.Awake`: `IsFriendlyBattle() ? GetCustomChampionLevel() : Owner.ChampionLevel`.
        // `1v1` is a custom game: both play at the party's 7 (Violet's own 4 and Fang's 0 are not used); level 0
        // is a level too (`MIN_CHAMPION_LEVEL`); a level over `MAX_CHAMPION_LEVEL` plays as 10.
        assert_eq!(friendly_levels("1v1", Some(7), 0), [7, 7]);
        assert_eq!(friendly_levels("1v1", Some(0), 0), [0, 0]);
        assert_eq!(friendly_levels("1v1", Some(200), 0), [10, 10]);
        // Not a friendly battle: the accounts' own levels.
        assert_eq!(friendly_levels("1v1", None, 0), [4, 0]);
        // `PhotonUtils.IsFriendlyBattle` needs `ModeInfo.IsCustomGame`: in `2v2` (matchmade, two strangers fill
        // the room) the party's setting does nothing.
        assert_eq!(friendly_levels("2v2", Some(7), 2), [4, 0]);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn a_player_wears_only_its_champions_skins() {
        // `PlayerSkinManager.IsInvalidChampionSkin`: Violet asking for Quick's Cyber wears Violet's default; Shadow
        // asking for its Ninja wears it.
        let d = data();
        let mut lobby = Lobby::new(&d, "1v1", 0, 0);
        let looks = [
            (
                "lol.1v1.champions.violet",
                "lol.1v1.playerskins.pack.quick.cyber",
            ),
            ("lol.1v1.champions.shadow", "lol.1v1.playerskins.pack.69"),
        ];
        let mut c: Vec<Session> = looks
            .iter()
            .enumerate()
            .map(|(i, &(champion, skin))| {
                let (client, server) = pair(None, 0);
                lobby.add(Box::new(server));
                let name = format!("p{i}");
                Session::queue(
                    Box::new(client),
                    d.clone(),
                    &name,
                    (skin, "", champion),
                    "1v1",
                    None,
                    0,
                )
            })
            .collect();
        let mut refs: Vec<&mut Session> = c.iter_mut().collect();
        run(&mut lobby, &mut refs, 5);
        let worn: Vec<(&str, &str)> = lobby.rooms()[0]
            .host
            .room
            .roster()
            .iter()
            .map(|r| (r.champion.as_str(), r.skin.as_str()))
            .collect();
        assert_eq!(
            worn,
            [
                (
                    "lol.1v1.champions.violet",
                    "lol.1v1.playerskins.pack.violet.default"
                ),
                ("lol.1v1.champions.shadow", "lol.1v1.playerskins.pack.69"),
            ]
        );
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn a_queue_of_min_players_starts_after_the_autostart_wait() {
        // FFA_Normal: 2-8 players, `MaxWaitTimeUntilAutostart` seconds.
        let d = data();
        let m = d.modes.mode("FFA_Normal").unwrap();
        let wait = (m.max_wait_time_until_autostart / d.player.time.fixed_delta_time) as usize;
        let mut lobby = Lobby::new(&d, "1v1", 0, 0);
        let mut a = join(&mut lobby, &d, "a", "FFA_Normal");
        let mut b = join(&mut lobby, &d, "b", "FFA_Normal");
        run(&mut lobby, &mut [&mut a, &mut b], wait - 5);
        assert_eq!(lobby.rooms().len(), 0);
        run(&mut lobby, &mut [&mut a, &mut b], 10);
        assert_eq!(lobby.rooms().len(), 1);
        let g = lobby.rooms()[0].host.room.world().game.clone().unwrap();
        assert_eq!(g.expected, 2);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn two_in_the_queue_get_a_room_and_a_third_waits() {
        let d = data();
        let mut lobby = Lobby::new(&d, "1v1", 0, 2);
        let mut a = join(&mut lobby, &d, "a", "1v1");
        run(&mut lobby, &mut [&mut a], 2);
        assert_eq!(a.status(), &Status::Queued { players: 1, max: 2 });
        let mut b = join(&mut lobby, &d, "b", "");
        run(&mut lobby, &mut [&mut a, &mut b], 3);
        assert_eq!(
            (a.status(), b.status()),
            (&Status::Playing, &Status::Playing)
        );
        assert_eq!(lobby.rooms().len(), 1);
        assert_eq!(lobby.rooms()[0].mode, "1v1", "an empty mode is the default");
        let mut c = join(&mut lobby, &d, "c", "1v1");
        run(&mut lobby, &mut [&mut a, &mut b, &mut c], 3);
        assert_eq!(c.status(), &Status::Queued { players: 1, max: 2 });
        assert_eq!(lobby.queued("1v1"), 1);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn rooms_run_side_by_side_and_close_when_empty() {
        let d = data();
        let mut lobby = Lobby::new(&d, "1v1", 0, 2);
        let mut s: Vec<Session> = (0..4)
            .map(|i| join(&mut lobby, &d, &format!("p{i}"), "1v1"))
            .collect();
        let mut refs: Vec<&mut Session> = s.iter_mut().collect();
        run(&mut lobby, &mut refs, 80);
        assert_eq!(lobby.rooms().len(), 2);
        let ticks: Vec<u64> = lobby
            .rooms()
            .iter()
            .map(|r| r.host.room.world().tick)
            .collect();
        assert!(ticks.iter().all(|&t| t > 60), "both rooms step: {ticks:?}");
        assert_ne!(lobby.rooms()[0].host.room.world().state_hash(), 0);
        // The first room's players leave: it closes, the other one plays on.
        let (first, rest) = s.split_at_mut(2);
        for c in first.iter_mut() {
            c.leave();
        }
        let mut refs: Vec<&mut Session> = rest.iter_mut().collect();
        run(&mut lobby, &mut refs, 3);
        assert_eq!(lobby.rooms().len(), 1);
        assert_eq!(lobby.closed_rooms().count(), 1);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn a_leaver_loses_in_a_room_and_leaves_the_queue_before_one() {
        let d = data();
        let mut lobby = Lobby::new(&d, "1v1", 0, 2);
        let mut a = join(&mut lobby, &d, "a", "1v1");
        run(&mut lobby, &mut [&mut a], 2);
        a.leave();
        run(&mut lobby, &mut [], 2);
        assert_eq!(lobby.queued("1v1"), 0, "left the queue");
        let mut b = join(&mut lobby, &d, "b", "1v1");
        let mut c = join(&mut lobby, &d, "c", "1v1");
        run(&mut lobby, &mut [&mut b, &mut c], 80); // past the 3 s start
        c.leave();
        run(&mut lobby, &mut [&mut b], 3);
        let room = &lobby.rooms()[0].host.room;
        let g = room.world().game.as_ref().unwrap();
        let o = g.outcome.as_ref().expect("decided");
        assert_eq!(o.winners, [b.me().unwrap()]);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn play_again_is_a_new_connection_matched_again() {
        let d = data();
        let mut lobby = Lobby::new(&d, "1v1", 0, 2);
        let mut a = join(&mut lobby, &d, "a", "1v1");
        let mut b = join(&mut lobby, &d, "b", "1v1");
        run(&mut lobby, &mut [&mut a, &mut b], 5);
        assert_eq!(lobby.rooms().len(), 1);
        // Both leave the result screen with "Play again": a new hello each, a new room.
        a.leave();
        b.leave();
        let mut a2 = join(&mut lobby, &d, "a", "1v1");
        let mut b2 = join(&mut lobby, &d, "b", "1v1");
        run(&mut lobby, &mut [&mut a2, &mut b2], 5);
        assert_eq!(lobby.rooms().len(), 1);
        assert_eq!(lobby.rooms()[0].id, 1, "a fresh room");
        assert_eq!(a2.status(), &Status::Playing);
        assert_eq!(lobby.closed_rooms().count(), 1);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn a_party_plays_on_one_team() {
        // Join order 1, 2, 3, 4: by rank alone the teams would be 1+4 and 2+3.
        let d = data();
        let mut lobby = Lobby::new(&d, "1v1", 0, 0);
        let party = Some((9, 2));
        let mut c: Vec<Session> = [(1, party), (2, party), (3, None), (4, None)]
            .into_iter()
            .map(|(a, p)| join_as(&mut lobby, &d, a, p, "2v2"))
            .collect();
        let mut refs: Vec<&mut Session> = c.iter_mut().collect();
        run(&mut lobby, &mut refs, 5);
        let slot = &lobby.rooms()[0];
        let t: Vec<_> = (1..=4).map(|a| team_of(slot, a).unwrap()).collect();
        assert_eq!(t[0], t[1], "the party together: {t:?}");
        assert_eq!(t[2], t[3]);
        assert_ne!(t[0], t[2]);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn a_party_waits_for_its_members_and_is_never_split() {
        let d = data();
        let mut lobby = Lobby::new(&d, "1v1", 0, 0);
        let party = Some((9, 2));
        let mut a = join_as(&mut lobby, &d, 1, party, "2v2");
        let mut s: Vec<Session> = (3..=5)
            .map(|i| join_as(&mut lobby, &d, i, None, "2v2"))
            .collect();
        let mut refs: Vec<&mut Session> = s.iter_mut().collect();
        refs.push(&mut a);
        run(&mut lobby, &mut refs, 10);
        // Four are queued, but the party's second member is not there yet.
        assert_eq!((lobby.rooms().len(), lobby.queued("2v2")), (0, 4));
        let mut b = join_as(&mut lobby, &d, 2, party, "2v2");
        refs.push(&mut b);
        run(&mut lobby, &mut refs, 5);
        let slot = &lobby.rooms()[0];
        let mut accounts: Vec<u64> = slot.accounts.iter().map(|a| a.1).collect();
        accounts.sort_unstable();
        assert_eq!(accounts, [1, 2, 3, 4], "the party and the oldest two");
        assert_eq!(team_of(slot, 1), team_of(slot, 2));
        assert_eq!(lobby.queued("2v2"), 1);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn a_party_that_never_gathers_goes_after_the_wait() {
        let d = data();
        let mut lobby = Lobby::new(&d, "1v1", 0, 0);
        let mut c: Vec<Session> = [(1, Some((9, 2))), (3, None), (4, None), (5, None)]
            .into_iter()
            .map(|(a, p)| join_as(&mut lobby, &d, a, p, "2v2"))
            .collect();
        let mut refs: Vec<&mut Session> = c.iter_mut().collect();
        let wait = (PARTY_WAIT / d.player.time.fixed_delta_time) as usize;
        run(&mut lobby, &mut refs, wait - 5);
        assert_eq!(lobby.rooms().len(), 0);
        run(&mut lobby, &mut refs, 10);
        assert_eq!(lobby.rooms().len(), 1);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn a_party_in_a_custom_game_gets_its_own_room() {
        // `1v1` is a custom game: the party plays it alone, the stranger keeps waiting.
        let d = data();
        let mut lobby = Lobby::new(&d, "1v1", 0, 0);
        let mut x = join_as(&mut lobby, &d, 7, None, "1v1");
        let mut a = join_as(&mut lobby, &d, 1, Some((9, 2)), "1v1");
        let mut b = join_as(&mut lobby, &d, 2, Some((9, 2)), "1v1");
        run(&mut lobby, &mut [&mut x, &mut a, &mut b], 5);
        assert_eq!(lobby.rooms().len(), 1);
        let mut accounts: Vec<u64> = lobby.rooms()[0].accounts.iter().map(|a| a.1).collect();
        accounts.sort_unstable();
        assert_eq!(accounts, [1, 2]);
        assert_eq!(x.status(), &Status::Queued { players: 1, max: 2 });
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn the_rating_window_widens_like_the_original() {
        // `BoxFight_1v1_Competitive`: InitialRange 10, RangeIncreaseTime 2, factor 6000, hard ×6 from 8 s.
        let d = data();
        let m = d.modes.mode("BoxFight_1v1_Competitive").unwrap();
        assert_eq!((m.initial_range, m.range_increase_time), (10, 2));
        // 2 online: inc = 6000 / 2 = 3000. 0-1.9 s: 10; 2 s (cycle 1): 10 + 3000; 4 s: + 6000 = 9010;
        // 6 s: + 9000 = 18010; 8 s (cycle 4, 4×2 ≥ 8: hard): + 12000×6 = 90010.
        let w = |t| rating_window(m, t, 2);
        assert_eq!((w(0.0), w(1.9), w(2.0)), (10, 10, 3010));
        assert_eq!((w(4.0), w(6.0), w(8.0)), (9010, 18010, 90010));
        // 1000 online: inc = 6; 1v1 (RangeIncreaseTime 1): 1 s 16, 2 s 28, ... 7 s 10 + 6×28 = 178,
        // 8 s (hard): 178 + 48×6 = 466. 7000 online: 6000/7000 = 0.857 → 1.
        let one = d.modes.mode("1v1").unwrap();
        assert_eq!(
            (rating_window(one, 1.0, 1000), rating_window(one, 2.0, 1000)),
            (16, 28)
        );
        assert_eq!(
            (rating_window(one, 7.0, 1000), rating_window(one, 8.0, 1000)),
            (178, 466)
        );
        assert_eq!(rating_window(one, 1.0, 7000), 11);
        // Which modes search by rating: competitive ones always; `1v1` (PhotonRanked) from 100 online.
        assert!(ranked(m, 1) && !ranked(one, 99) && ranked(one, 100));
        assert!(
            !ranked(d.modes.mode("Practice").unwrap(), 1000),
            "Photon, not ranked"
        );
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn close_ratings_match_at_once_and_far_ones_after_the_window_widens() {
        // Ranked (competitive). Four connected: inc = 6000 / 4 = 1500 every 2 s.
        let d = data();
        let mode = "BoxFight_1v1_Competitive";
        let mut lobby = Lobby::new(&d, "1v1", 0, 0);
        let mut a = join_rated(&mut lobby, &d, 1, 0, mode);
        let mut b = join_rated(&mut lobby, &d, 2, 2000, mode);
        let mut c = join_rated(&mut lobby, &d, 3, 8, mode);
        let mut e = join_rated(&mut lobby, &d, 4, 2005, mode);
        run(&mut lobby, &mut [&mut a, &mut b, &mut c, &mut e], 3);
        // Within the first window (10): 0 with 8, 2000 with 2005, not in queue order (0 with 2000).
        assert_eq!(lobby.rooms().len(), 2);
        assert_eq!(accounts(&lobby.rooms()[0]), [1, 3]);
        assert_eq!(accounts(&lobby.rooms()[1]), [2, 4]);
        // Two 2000 apart, alone in the queue (2 connected: inc 3000 every 2 s): no room for the first 2 s.
        let mut lobby = Lobby::new(&d, "1v1", 0, 0);
        let mut a = join_rated(&mut lobby, &d, 1, 0, mode);
        let mut b = join_rated(&mut lobby, &d, 2, 2000, mode);
        let two_s = (2.0 / d.player.time.fixed_delta_time) as usize;
        run(&mut lobby, &mut [&mut a, &mut b], two_s - 3);
        assert_eq!((lobby.rooms().len(), lobby.queued(mode)), (0, 2));
        run(&mut lobby, &mut [&mut a, &mut b], 5);
        assert_eq!(lobby.rooms().len(), 1, "the window is 3010 after 2 s");
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn below_low_population_a_ranked_mode_matches_first_come() {
        // `1v1` is PhotonRanked but not competitive: with fewer than 100 online, ratings do not matter.
        let d = data();
        let mut lobby = Lobby::new(&d, "1v1", 0, 0);
        let mut a = join_rated(&mut lobby, &d, 1, 0, "2v2");
        let mut s: Vec<Session> = (2..=4)
            .map(|i| join_rated(&mut lobby, &d, i, 5000 * i as i32, "2v2"))
            .collect();
        let mut refs: Vec<&mut Session> = s.iter_mut().collect();
        refs.push(&mut a);
        run(&mut lobby, &mut refs, 3);
        assert_eq!(lobby.rooms().len(), 1);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn a_party_searches_with_its_first_members_rating_and_stays_whole() {
        // `Teams_2v2_Competitive` (4 players, ranked): the party (0, 3000) searches with 0 and takes the two near 0.
        let d = data();
        let mode = "Teams_2v2_Competitive";
        let mut lobby = Lobby::new(&d, "1v1", 0, 0);
        let party = Some((9, 2));
        let mut c: Vec<Session> = [
            (1, party, 0),
            (2, party, 3000),
            (3, None, 5000),
            (4, None, 4),
            (5, None, 9),
        ]
        .into_iter()
        .map(|(a, p, r)| join_party_rated(&mut lobby, &d, a, p, r, mode))
        .collect();
        let mut refs: Vec<&mut Session> = c.iter_mut().collect();
        run(&mut lobby, &mut refs, 3);
        assert_eq!(lobby.rooms().len(), 1);
        let slot = &lobby.rooms()[0];
        assert_eq!(accounts(slot), [1, 2, 4, 5]);
        assert_eq!(team_of(slot, 1), team_of(slot, 2));
        assert_eq!(lobby.queued(mode), 1, "5000 waits");
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn bots_still_fill_a_rated_room() {
        // `MiniBattleRoyaleBots` (IsBRBotsMode, competitive): two humans far apart wait; once matched, bots fill the room.
        let d = data();
        let mode = "MiniBattleRoyaleBots";
        let m = d.modes.mode(mode).unwrap();
        assert!(m.is_br_bots_mode && m.is_competitive);
        let mut lobby = Lobby::new(&d, "1v1", 0, 0);
        let mut a = join_rated(&mut lobby, &d, 1, 0, mode);
        let mut b = join_rated(&mut lobby, &d, 2, 1000, mode);
        let wait = (m.max_wait_time_until_autostart / d.player.time.fixed_delta_time) as usize;
        run(&mut lobby, &mut [&mut a, &mut b], wait + 5);
        assert_eq!(lobby.rooms().len(), 1);
        run(&mut lobby, &mut [&mut a, &mut b], 40);
        let w = lobby.rooms()[0].host.room.world();
        assert!(!w.bots.is_empty(), "bots fill the free places");
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn bad_hellos_are_turned_away() {
        let d = data();
        let mut lobby = Lobby::new(&d, "1v1", 0, 2);
        let mut x = join(&mut lobby, &d, "x", "NoSuchMode");
        let mut p = join(&mut lobby, &d, "p", "Practice");
        let mut e = join(&mut lobby, &d, "  ", "1v1");
        run(&mut lobby, &mut [&mut x, &mut p, &mut e], 2);
        for (s, what) in [(&x, "no mode"), (&p, "offline"), (&e, "empty name")] {
            assert!(
                matches!(s.status(), Status::Closed(why) if why.contains(what)),
                "{:?}",
                s.status()
            );
        }
        assert_eq!(lobby.connections(), 0);
    }
}
