//! The authoritative side of one match: owns the [`World`], takes each client's input commands,
//! steps at the sim's fixed rate and answers every client with a snapshot. It never takes a
//! client's word for anything but its own buttons and look: positions, hits, damage and builds
//! all come out of the sim. Transport-agnostic (bytes in, bytes out), so the dedicated server
//! and offline Practice (`LocalServer` in the client) share it.
use glam::Vec3;
use rusty1v1_data::locker::LockerFile;
use rusty1v1_data::skins::SkinsFile;
use rusty1v1_data::DataPack;
use rusty1v1_sim::hooks::PlayerHook;
use rusty1v1_sim::world::WorldState;
use rusty1v1_sim::{EntityId, PlayerInput, SimError, SimEvent, World, WorldSetup};
use std::collections::{BTreeMap, VecDeque};

use crate::snapshot::Snapshot;
use crate::transport::Transport;
use crate::{clean_name, decode, encode, ClientMsg, RosterEntry, ServerMsg, PROTOCOL_VERSION};

/// A connection, as the room numbers them.
pub type ClientId = u64;

/// States kept as delta baselines: 3.2 s at 20 Hz.
pub const HISTORY: usize = 64;
/// Ticks of events kept for clients that have not confirmed them: 10 s.
const EVENT_LOG: u64 = 200;
/// Commands further ahead than this are dropped (bounds memory per client).
const MAX_AHEAD: u64 = 128;
/// After this many ticks without a command (250 ms) the player lets go of everything: a hidden
/// browser tab or a frozen client sends nothing, and must not keep running for the others.
pub const HOLD_MISSING: u32 = 5;

#[derive(Default)]
struct Client {
    /// `None` until a `Hello` was accepted.
    player: Option<EntityId>,
    joined: u64,
    inputs: BTreeMap<u64, PlayerInput>,
    newest: Option<u64>,
    /// The command used last step: repeated (held buttons only) when the next one is late.
    last: Option<PlayerInput>,
    /// Ticks in a row without the client's command.
    missed: u32,
    last_input: Option<u64>,
    /// Presses of commands that came too late for their tick, applied with the next step.
    late: Option<PlayerInput>,
    /// Newest late command already merged into `late` (they are resent until confirmed).
    late_upto: Option<u64>,
    lead: i32,
    ack: Option<u64>,
    outbox: Vec<Vec<u8>>,
    close: bool,
}

pub struct Room {
    world: World,
    mode: String,
    seed: u64,
    max_players: usize,
    /// The skins a player may ask for (`skins.ron`); anything else becomes the default.
    skins: SkinsFile,
    /// The pickaxes likewise (`locker.ron`).
    locker: LockerFile,
    clients: BTreeMap<ClientId, Client>,
    next_client: ClientId,
    history: VecDeque<WorldState>,
    log: VecDeque<(u64, SimEvent)>,
    /// Events from between steps (joins), logged with the next step's.
    between: Vec<SimEvent>,
    roster: Vec<RosterEntry>,
    roster_tick: u64,
    /// The bots' brains (`World::bots`, `sim::bot`), made when a bot appears: the room is where the
    /// original's master client runs them.
    brains: BTreeMap<EntityId, Box<dyn rusty1v1_sim::bot::Brain>>,
    /// Bots the room adds once its human players are in (`sim::bot::fill_count`), and whether it did.
    fill: usize,
    filled: bool,
    /// The next player's champion levels (champion id → level: the backend's account, Task 17), set by the lobby
    /// just before its hello ([`Room::set_next_levels`]); none: every champion at `abilities::DEFAULT_LEVEL`.
    next_levels: BTreeMap<String, u8>,
    /// Made by [`Room::local`]: the player's own process holds it.
    local: bool,
    /// Hooks for the next tick ([`Room::hook`]).
    hooks: Vec<(Option<EntityId>, PlayerHook)>,
}

/// [`Room::hook`] on a room other players can join: hooks are offline only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HooksRefused;

impl std::fmt::Display for HooksRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "player hooks are offline only: a network room refuses them"
        )
    }
}

/// The presses of `late` (a command that missed its tick) added to `now`, so a jump, build or
/// weapon switch is late instead of lost.
fn with_presses(now: PlayerInput, late: PlayerInput) -> PlayerInput {
    PlayerInput {
        jump: now.jump || late.jump,
        crouch: now.crouch != late.crouch,
        reload: now.reload || late.reload,
        slot: now.slot.or(late.slot),
        build: now.build.or(late.build),
        rotate: now.rotate || late.rotate,
        interact: now.interact || late.interact,
        edit: now.edit.or(late.edit),
        clear_builds: now.clear_builds || late.clear_builds,
        drop_weapon: now.drop_weapon || late.drop_weapon,
        ability: now.ability.or(late.ability),
        ..now
    }
}

/// A late command's stand-in: the last one with only its held buttons (move, look, fire, aim,
/// place); presses are not repeated.
pub fn held(i: PlayerInput) -> PlayerInput {
    PlayerInput {
        jump: false,
        crouch: false,
        reload: false,
        slot: None,
        build: None,
        rotate: false,
        interact: false,
        edit: None,
        clear_builds: false,
        drop_weapon: false,
        ability: None,
        ..i
    }
}

/// A silent client's stand-in once [`HOLD_MISSING`] ticks have passed: looking where it looked,
/// pressing and holding nothing.
pub fn neutral(i: PlayerInput) -> PlayerInput {
    PlayerInput {
        yaw: i.yaw,
        pitch: i.pitch,
        ..PlayerInput::default()
    }
}

impl Room {
    pub fn new(
        data: &DataPack,
        mode: &str,
        seed: u64,
        max_players: usize,
    ) -> Result<Self, SimError> {
        Self::with_world(World::new(data, mode, seed)?, data, mode, seed, max_players)
    }

    /// Offline: the room in the player's own process, for one player, in a [`WorldSetup`]'s world when one
    /// is given (an external game mode, `docs/port/external-modes.md`).
    pub fn local(
        data: &DataPack,
        mode: &str,
        seed: u64,
        setup: Option<&WorldSetup>,
    ) -> Result<Self, SimError> {
        let world = match setup {
            Some(s) => World::with_setup(data, mode, seed, s)?,
            None => World::new(data, mode, seed)?,
        };
        let mut room = Self::with_world(world, data, mode, seed, 1)?;
        room.local = true;
        Ok(room)
    }

    fn with_world(
        mut world: World,
        data: &DataPack,
        mode: &str,
        seed: u64,
        max_players: usize,
    ) -> Result<Self, SimError> {
        // The bots count among the players the match waits for.
        // (`expected` 0 waits for `MinPlayers`.)
        let humans = world.game.as_ref().map_or(0, |g| {
            (g.expected as usize).max(world.cfg.mode.min_players.max(1) as usize)
        });
        let fill = rusty1v1_sim::bot::fill_count(&world.cfg.mode, humans);
        if let (Some(g), true) = (&mut world.game, fill > 0) {
            g.expected = (humans + fill) as u32;
        }
        Ok(Self {
            fill,
            filled: false,
            history: VecDeque::from([world.state()]),
            world,
            mode: mode.to_owned(),
            seed,
            max_players,
            skins: data.skins.clone(),
            locker: data.locker.clone(),
            clients: BTreeMap::new(),
            next_client: 0,
            log: VecDeque::new(),
            between: Vec::new(),
            next_levels: BTreeMap::new(),
            roster: Vec::new(),
            roster_tick: 0,
            brains: BTreeMap::new(),
            local: false,
            hooks: Vec::new(),
        })
    }

    /// Battle Royale bots (`BotsManager.CreateBot`) once the room's humans are in, named by
    /// `NicknamesGenerator` (`sim::brbots::nickname`).
    fn fill_bots(&mut self) {
        self.filled = true;
        let names = rusty1v1_sim::brbots::file();
        let mut rng = rusty1v1_sim::rng::Rng::new(self.seed ^ 0x6e69_636b);
        for i in 0..self.fill {
            let name = rusty1v1_sim::brbots::nickname(names, &mut rng)
                .unwrap_or_else(|| format!("Bot {}", i + 1));
            let kind = rusty1v1_sim::bot::BotKind::Br { index: i as u32 };
            self.world.add_bot(kind, &name, &mut self.between);
        }
    }

    /// Brains for bots that appeared (and their roster rows), none for bots that are gone.
    fn sync_bots(&mut self) {
        let bots = self.world.bots.clone();
        self.brains.retain(|id, _| bots.iter().any(|b| b.id == *id));
        for b in bots {
            if self.brains.contains_key(&b.id) {
                continue;
            }
            let seed = self.seed ^ (u64::from(b.id) << 32) ^ 0xb075;
            self.brains
                .insert(b.id, rusty1v1_sim::bot::brain(&b.kind, seed));
            // Zombies come by the hundred and have no row in the original's player list.
            let zombie = matches!(b.kind, rusty1v1_sim::bot::BotKind::Zombie { .. });
            if !zombie && !self.roster.iter().any(|r| r.player == b.id) {
                // A BR bot's skin (`BattleRoyaleBotController.UpdateSkin`); one this build lacks is the default.
                let skin = match b.kind {
                    rusty1v1_sim::bot::BotKind::Br { index } => rusty1v1_sim::brbots::skin(
                        rusty1v1_sim::brbots::file(),
                        &self.world,
                        index,
                        &mut rusty1v1_sim::rng::Rng::new(seed ^ 0x736b_696e),
                    ),
                    _ => None,
                };
                let skin = self.skins.resolve(skin.as_deref().unwrap_or("")).id.clone();
                self.roster.push(RosterEntry {
                    player: b.id,
                    name: b.name.clone(),
                    skin,
                    // `WeaponModel.InitWeaponSkin`: a bot's weapons wear their default skin.
                    pickaxe: self.locker.default_pickaxe.clone(),
                    champion: String::new(),
                    kills: 0,
                    deaths: 0,
                    connected: true,
                });
                self.roster_tick = self.world.tick + 1;
            }
        }
    }

    /// The match waits for `n` players before it starts (the lobby's room, `World::game`).
    pub fn expect_players(&mut self, n: usize) {
        self.fill = rusty1v1_sim::bot::fill_count(&self.world.cfg.mode, n);
        if let Some(g) = &mut self.world.game {
            g.expected = (n + self.fill) as u32;
        }
    }

    /// The next player to join comes with party `party` (the lobby's signed-in party): the match keeps a party
    /// on one team.
    pub fn set_next_party(&mut self, party: Option<u64>) {
        if let Some(g) = &mut self.world.game {
            g.next_party = party;
        }
    }

    /// The next player to join plays each champion at the account's level (`UserChampions.GetChampionLevel`, the
    /// original's `ChampionLevel` player property: `Connector.cs:360-400`); a client never sends a level.
    pub fn set_next_levels(&mut self, levels: BTreeMap<String, u8>) {
        self.next_levels = levels;
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    /// The state after tick `tick`, while it is in the recent history.
    pub fn state_at(&self, tick: u64) -> Option<&WorldState> {
        self.history.iter().find(|s| s.tick == tick)
    }

    pub fn roster(&self) -> &[RosterEntry] {
        &self.roster
    }

    /// Players in the match now.
    pub fn players(&self) -> usize {
        self.clients.values().filter(|c| c.player.is_some()).count()
    }

    /// The player a connection plays (once its hello was accepted).
    pub fn player_of(&self, c: ClientId) -> Option<EntityId> {
        self.clients.get(&c).and_then(|c| c.player)
    }

    pub fn connect(&mut self) -> ClientId {
        let id = self.next_client;
        self.next_client += 1;
        self.clients.insert(id, Client::default());
        id
    }

    /// The connection is gone: the player's body leaves the match.
    pub fn disconnect(&mut self, c: ClientId) {
        let Some(player) = self.clients.remove(&c).and_then(|c| c.player) else {
            return;
        };
        // What the match does about it goes out with the next step's events.
        self.world.remove_player_with(player, &mut self.between);
        if let Some(r) = self.roster.iter_mut().find(|r| r.player == player) {
            r.connected = false;
        }
        self.roster_tick = self.world.tick + 1;
    }

    /// Messages for `c` since the last call, and whether to close its connection after them.
    pub fn drain(&mut self, c: ClientId) -> (Vec<Vec<u8>>, bool) {
        self.clients.get_mut(&c).map_or((Vec::new(), true), |c| {
            (std::mem::take(&mut c.outbox), c.close)
        })
    }

    /// One message from `c`. A message that breaks the protocol closes the connection.
    pub fn receive(&mut self, c: ClientId, bytes: &[u8]) -> Result<(), String> {
        let msg = decode::<ClientMsg>(bytes);
        let joined = self
            .clients
            .get(&c)
            .ok_or("unknown client")?
            .player
            .is_some();
        let result = match (msg, joined) {
            (Err(e), _) => Err(e.to_string()),
            (
                Ok(ClientMsg::Hello {
                    version,
                    name,
                    skin,
                    team,
                    pickaxe,
                    champion,
                    ..
                }),
                false,
            ) => {
                self.hello(c, version, &name, (&skin, &pickaxe, &champion), team);
                Ok(())
            }
            (Ok(ClientMsg::Input { ack, first, inputs }), true) => {
                self.input(c, ack, first, inputs);
                Ok(())
            }
            (Ok(ClientMsg::Bye), _) => Err("left".into()),
            (Ok(m), _) => Err(format!("unexpected {m:?}")),
        };
        if result.is_err() {
            if let Some(cl) = self.clients.get_mut(&c) {
                cl.close = true;
            }
        }
        result
    }

    fn hello(
        &mut self,
        c: ClientId,
        version: u16,
        name: &str,
        (skin, pickaxe, champion): (&str, &str, &str),
        team: Option<u8>,
    ) {
        let reject = if version != PROTOCOL_VERSION {
            Some(format!(
                "protocol version {version}, the server speaks {PROTOCOL_VERSION}"
            ))
        } else if self.players() >= self.max_players {
            Some(format!("the match is full ({} players)", self.max_players))
        } else {
            clean_name(name).is_none().then(|| "empty name".into())
        };
        let cl = self.clients.get_mut(&c).expect("checked by receive");
        if let Some(reason) = reject {
            cl.outbox.push(encode(&ServerMsg::Rejected { reason }));
            cl.close = true;
            return;
        }
        let player = self.world.add_player(&mut self.between);
        // `PlayerChampion.Awake`: the player's `ChampionID` (the default when empty or unknown), at the account's
        // level for it (the lobby's `set_next_levels`), else the server's default.
        let levels = std::mem::take(&mut self.next_levels);
        let a = &self.world.cfg.abilities;
        let level = a
            .champion(champion)
            .or_else(|| a.champion(&a.default_champion))
            .and_then(|(_, c)| levels.get(&c.id).copied())
            .unwrap_or(rusty1v1_sim::abilities::DEFAULT_LEVEL);
        self.world.set_champion(player, champion, level);
        let champion = rusty1v1_sim::abilities::champion(&self.world, player)
            .map(|c| c.id.clone())
            .unwrap_or_default();
        if let (Some(t), Some(g)) = (team, &mut self.world.game) {
            g.choose_team(player, t);
        }
        let cl = self.clients.get_mut(&c).expect("checked by receive");
        (cl.player, cl.joined) = (Some(player), self.world.tick);
        let cl = self.clients.get_mut(&c).expect("checked by receive");
        cl.outbox.push(encode(&ServerMsg::Welcome {
            version: PROTOCOL_VERSION,
            player,
            mode: self.mode.clone(),
            seed: self.seed,
            tick: self.world.tick,
        }));
        // `PlayerSkinManager.IsInvalidChampionSkin`: only the champion's own skins, else its default (Task 17).
        let skin = crate::api::champion_skins::wear(
            &self.world.cfg.abilities,
            &self.skins,
            &champion,
            &self.skins.resolve(skin).id,
        )
        .to_owned();
        self.roster.push(RosterEntry {
            player,
            name: clean_name(name).expect("checked above"),
            skin,
            pickaxe: self.locker.resolve_pickaxe(pickaxe).id.clone(),
            champion,
            kills: 0,
            deaths: 0,
            connected: true,
        });
        self.roster_tick = self.world.tick + 1;
        // The room's humans are in: its bots join (they count among the players the match waits for).
        let want = self.world.game.as_ref().map_or(0, |g| g.expected as usize);
        if !self.filled && self.fill > 0 && self.players() + self.fill >= want {
            self.fill_bots();
            self.sync_bots();
        }
        // The world as it is now, so the client can draw (and offline Practice step) before
        // the next tick. History keeps the tick's state from before the join: a delta against
        // it always carries the new avatar, so it is right for this client and the others.
        let mut snap = Snapshot::of(&self.world.state(), None);
        snap.roster = Some(self.roster.clone());
        let cl = self.clients.get_mut(&c).expect("checked by receive");
        cl.outbox.push(encode(&ServerMsg::Snapshot(Box::new(snap))));
    }

    fn input(&mut self, c: ClientId, ack: Option<u64>, first: u64, inputs: Vec<PlayerInput>) {
        let tick = self.world.tick;
        let cl = self.clients.get_mut(&c).expect("checked by receive");
        for (label, i) in (first..).zip(inputs) {
            let used = cl.last_input.is_some_and(|u| label <= u);
            if label < tick && !used && cl.late_upto.is_none_or(|u| label > u) {
                cl.late = Some(cl.late.map_or(i, |l| with_presses(l, i)));
                cl.late_upto = Some(label);
            }
            if label >= tick && label <= tick + MAX_AHEAD {
                cl.inputs.entry(label).or_insert(i);
                cl.newest = cl.newest.max(Some(label));
            }
        }
        if let Some(a) = ack.filter(|&a| a <= tick) {
            cl.ack = cl.ack.max(Some(a));
        }
    }

    /// Queues `hook` for player `to` (every player when `None`), applied at the start of the next tick. Only a
    /// [`Room::local`] room takes hooks: they are never part of the protocol.
    pub fn hook(&mut self, to: Option<EntityId>, hook: PlayerHook) -> Result<(), HooksRefused> {
        if !self.local {
            return Err(HooksRefused);
        }
        self.hooks.push((to, hook));
        Ok(())
    }

    /// Moves a player's feet (offline scenario scripts only; no message asks for this).
    pub fn teleport(&mut self, player: EntityId, to: Vec3) {
        if let Some(a) = self.world.avatars.get_mut(player as usize) {
            (a.pos, a.vel, a.grounded) = (to, Vec3::ZERO, false);
        }
    }

    /// One fixed step with every joined client's command for this tick, then a snapshot each.
    /// Returns the step's events (and joins since the last step).
    pub fn step(&mut self) -> Vec<SimEvent> {
        let tick = self.world.tick;
        let mut inputs = Vec::new();
        self.sync_bots();
        for (&id, brain) in &mut self.brains {
            inputs.push(PlayerInput {
                player: id,
                ..brain.think(&self.world, id)
            });
        }
        for cl in self.clients.values_mut() {
            let Some(player) = cl.player else { continue };
            let now = match cl.inputs.remove(&tick) {
                Some(i) => {
                    cl.last_input = Some(tick);
                    cl.missed = 0;
                    Some(i)
                }
                None => {
                    cl.missed += 1;
                    cl.last.map(|l| {
                        if cl.missed > HOLD_MISSING {
                            neutral(l)
                        } else {
                            held(l)
                        }
                    })
                }
            };
            cl.inputs.retain(|&k, _| k > tick);
            cl.lead = cl
                .newest
                .map_or(-1, |n| (n as i64 - tick as i64).clamp(-1000, 1000) as i32);
            let now = match (now, cl.late.take()) {
                (Some(i), Some(late)) => Some(with_presses(i, late)),
                (now, late) => now.or(late),
            };
            if let Some(i) = now {
                cl.last = Some(i);
                inputs.push(PlayerInput { player, ..i });
            }
        }
        for (to, h) in std::mem::take(&mut self.hooks) {
            self.world.hook(to, h);
        }
        let events = self.world.step(&inputs);
        // What happened, for the brains that react to it (a bot shoots back, `BotAttacking`).
        for (&id, b) in &mut self.brains {
            b.hear(&self.world, id, &events);
        }
        let t = self.world.tick;
        for e in self.between.drain(..).chain(events) {
            // Only players count: dummies (Practice rules) are targets, not opponents.
            let human = |id| self.roster.iter().any(|r| r.player == id);
            if let SimEvent::Killed { victim, killer, .. } = e {
                if human(victim) {
                    for r in &mut self.roster {
                        r.deaths += u32::from(r.player == victim);
                        r.kills += u32::from(Some(r.player) == killer && killer != Some(victim));
                    }
                    self.roster_tick = t;
                }
            }
            self.log.push_back((t, e));
        }
        while self.log.front().is_some_and(|e| e.0 + EVENT_LOG < t) {
            self.log.pop_front();
        }
        let now = self.world.state();
        for cl in self.clients.values_mut() {
            if cl.player.is_none() || cl.close {
                continue;
            }
            let base = cl
                .ack
                .and_then(|a| self.history.iter().find(|s| s.tick == a));
            let since = cl.ack.unwrap_or(cl.joined);
            let mut snap = Snapshot::of(&now, base);
            snap.last_input = cl.last_input;
            snap.lead = cl.lead;
            snap.events = self.log.iter().filter(|e| e.0 > since).cloned().collect();
            snap.roster =
                (self.roster_tick > since || cl.ack.is_none()).then(|| self.roster.clone());
            cl.outbox.push(encode(&ServerMsg::Snapshot(Box::new(snap))));
        }
        self.history.push_back(now);
        if self.history.len() > HISTORY {
            self.history.pop_front();
        }
        self.log
            .iter()
            .filter(|e| e.0 == t)
            .map(|e| e.1.clone())
            .collect()
    }
}

/// A room with its connections: what the dedicated server runs, and offline play with one
/// in-memory connection.
pub struct Host {
    pub room: Room,
    conns: Vec<(ClientId, Box<dyn Transport>)>,
    /// Bytes sent to clients since the start.
    pub bytes_sent: u64,
}

/// What happened to connections during one [`Host::tick`].
#[derive(Debug, Default)]
pub struct TickReport {
    pub events: Vec<SimEvent>,
    /// (client, why) of connections closed this tick.
    pub closed: Vec<(ClientId, String)>,
}

impl Host {
    pub fn new(room: Room) -> Self {
        Self {
            room,
            conns: Vec::new(),
            bytes_sent: 0,
        }
    }

    pub fn add(&mut self, t: Box<dyn Transport>) -> ClientId {
        let id = self.room.connect();
        self.conns.push((id, t));
        id
    }

    pub fn connections(&self) -> usize {
        self.conns.len()
    }

    /// Reads every connection, steps the room once and sends the answers.
    pub fn tick(&mut self) -> TickReport {
        self.run(true)
    }

    /// Reads every connection and sends the answers, without a step (a join's welcome).
    pub fn exchange(&mut self) -> TickReport {
        self.run(false)
    }

    fn run(&mut self, step: bool) -> TickReport {
        let mut report = TickReport::default();
        for (id, t) in &mut self.conns {
            while let Some(m) = t.recv() {
                if let Err(e) = self.room.receive(*id, &m) {
                    report.closed.push((*id, e));
                    break;
                }
            }
            if let Some(why) = t.closed() {
                report.closed.push((*id, why));
            }
        }
        if step {
            report.events = self.room.step();
        }
        let room = &mut self.room;
        let sent = &mut self.bytes_sent;
        self.conns.retain_mut(|(id, t)| {
            let (msgs, close) = room.drain(*id);
            for m in msgs {
                *sent += m.len() as u64;
                t.send(m);
            }
            let gone = close || t.closed().is_some();
            if gone {
                t.close();
                room.disconnect(*id);
                if !report.closed.iter().any(|c| c.0 == *id) {
                    report.closed.push((*id, "closed by the server".into()));
                }
            }
            !gone
        });
        report
    }
}
