//! `rusty1v1-server`: a lobby of authoritative rooms over WebSocket, and optionally QUIC (`docs/port/netcode.md` §2a,
//! §11). No Bevy: clients queue for a mode, every full queue gets a room that steps `rusty1v1-sim` at its fixed
//! rate, and clients only send their commands. Public-safe (brainstorm 1.26): see [`Guard`].
#![forbid(unsafe_code)]

pub mod http;
pub mod quic;

use rusty1v1_backend::limit::{ip_key, Limiter, Proxies};
use rusty1v1_data::DataPack;
use rusty1v1_protocol::bot::{Bot, Role};
use rusty1v1_protocol::lobby::{Lobby, Signed};
use rusty1v1_protocol::session::{Session, Status};
use rusty1v1_protocol::transport::Transport;
use rusty1v1_protocol::{encode, ServerMsg};
use rusty1v1_sim::SimEvent;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Options {
    pub bind: SocketAddr,
    /// QUIC for native clients (`--udp-bind`, off by default).
    pub udp_bind: Option<SocketAddr>,
    /// Proxies whose `CF-Connecting-IP` is believed (`--trust-proxy`).
    pub trust_proxy: Proxies,
    /// Game connections at once (`--max-connections`), queues and rooms included: it also caps the rooms.
    pub max_connections: usize,
    /// The mode a hello without one queues for.
    pub mode: String,
    pub seed: u64,
    /// Players a room starts with (2 for the 1v1).
    pub max_players: usize,
    /// One log line per tick.
    pub tick_log: bool,
    /// Scripted players that join over WebSocket like real clients.
    pub bots: usize,
    /// The web build to serve over HTTP on the same port (`--web-root`); the game is on `/ws`.
    pub web_root: Option<PathBuf>,
    /// Our backend on the same port (`--db`, `/api/v1`, `docs/port/backend.md`); `None`: none, nobody signs in.
    pub backend: Option<rusty1v1_backend::Config>,
    /// The per-address rate limits' clock (tests stop it).
    pub clock: fn() -> Instant,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            bind: ([127, 0, 0, 1], rusty1v1_protocol::DEFAULT_PORT).into(),
            udp_bind: None,
            trust_proxy: Proxies::default(),
            max_connections: 256,
            mode: "1v1".into(),
            seed: 0,
            max_players: 0,
            tick_log: false,
            bots: 0,
            web_root: None,
            backend: None,
            clock: Instant::now,
        }
    }
}

/// Game connections one address may hold at once (a household behind one NAT plays a few at a time).
pub const MAX_PER_IP: usize = 8;
/// HTTP/WebSocket connections being served at once (a thread each); more are closed at once.
pub const MAX_HTTP: usize = 512;

/// What keeps a public server usable (`docs/port/backend.md` §3a): per-address rate limits on API requests, guest
/// accounts and game connects, and caps on game connections (in all, and per address). This machine (loopback: the
/// server's own bots, tests) is not rate limited per address.
pub struct Guard {
    pub proxies: Proxies,
    pub api: Limiter,
    pub guests: Limiter,
    pub connects: Limiter,
    pub clock: fn() -> Instant,
    slots: Arc<Slots>,
    /// HTTP connections being served.
    pub http_open: AtomicUsize,
}

#[derive(Default)]
struct Slots {
    max: usize,
    taken: Mutex<(usize, HashMap<String, usize>)>,
}

impl Guard {
    pub fn new(proxies: Proxies, max_connections: usize, clock: fn() -> Instant) -> Self {
        Self {
            proxies,
            clock,
            api: Limiter::new(10.0, 60.0),
            // 10 an hour, 5 at once (a family on one address).
            guests: Limiter::new(10.0 / 3600.0, 5.0),
            connects: Limiter::new(0.5, 10.0),
            slots: Arc::new(Slots {
                max: max_connections,
                ..Default::default()
            }),
            http_open: AtomicUsize::new(0),
        }
    }

    /// Who is asking (the tunnel's header only from a trusted proxy) and whether per-address limits apply.
    pub fn client(&self, peer: IpAddr, cf_connecting_ip: &str) -> (String, bool) {
        let ip = self.proxies.client(peer, cf_connecting_ip);
        (ip_key(ip), !ip.is_loopback())
    }

    /// A game connection from `key`, counted until the lobby drops it; refused (told why, then closed) when the
    /// server or that address is full.
    pub fn admit(
        &self,
        mut t: Box<dyn Transport>,
        key: String,
        limited: bool,
    ) -> Result<Box<dyn Transport>, String> {
        let mut g = self.slots.taken.lock().unwrap_or_else(|e| e.into_inner());
        let mine = g.1.get(&key).copied().unwrap_or(0);
        let why = if g.0 >= self.slots.max {
            "the server is full, try again later"
        } else if limited && mine >= MAX_PER_IP {
            "too many connections from your address"
        } else {
            g.0 += 1;
            *g.1.entry(key.clone()).or_default() += 1;
            return Ok(Box::new(Counted {
                t,
                key,
                slots: self.slots.clone(),
            }));
        };
        t.send(encode(&ServerMsg::Rejected { reason: why.into() }));
        Err(why.into())
    }

    /// Game connections now.
    pub fn connections(&self) -> usize {
        self.slots.taken.lock().unwrap_or_else(|e| e.into_inner()).0
    }
}

/// A game connection that gives its slot back when the lobby drops it.
struct Counted {
    t: Box<dyn Transport>,
    key: String,
    slots: Arc<Slots>,
}

impl Transport for Counted {
    fn send(&mut self, msg: Vec<u8>) {
        self.t.send(msg)
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        self.t.recv()
    }
    fn closed(&self) -> Option<String> {
        self.t.closed()
    }
    fn close(&mut self) {
        self.t.close()
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        let mut g = self.slots.taken.lock().unwrap_or_else(|e| e.into_inner());
        g.0 = g.0.saturating_sub(1);
        if let Some(n) = g.1.get_mut(&self.key) {
            *n -= 1;
            if *n == 0 {
                g.1.remove(&self.key);
            }
        }
    }
}

/// A structured log line: `t=<s> level=<l> event=<e> key=value...` on stderr.
#[macro_export]
macro_rules! log {
    ($start:expr, $level:literal, $event:literal $(, $k:ident = $v:expr)* $(,)?) => {
        eprintln!(
            concat!("t={:.3} level=", $level, " event=", $event $(, " ", stringify!($k), "={:?}")*),
            $start.elapsed().as_secs_f64() $(, $v)*
        )
    };
}

/// Runs the lobby until `stop` is set, then closes every connection and returns it (tests inspect
/// its rooms). `ready` gets the bound address once clients can connect.
pub fn serve(
    data: &DataPack,
    opts: &Options,
    stop: Arc<AtomicBool>,
    ready: Option<Sender<SocketAddr>>,
) -> Result<Lobby, String> {
    let start = Instant::now();
    if data.modes.mode(&opts.mode).is_none() {
        return Err(format!("no mode {:?} in modes.ron", opts.mode));
    }
    let dt = Duration::from_secs_f32(data.player.time.fixed_delta_time);
    let mut lobby = Lobby::new(data, &opts.mode, opts.seed, opts.max_players);
    let backend = match &opts.backend {
        Some(cfg) => Some(Arc::new(rusty1v1_backend::Backend::open(cfg, data)?)),
        None => None,
    };
    let listener = TcpListener::bind(opts.bind).map_err(|e| format!("bind {}: {e}", opts.bind))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let guard = Arc::new(Guard::new(
        opts.trust_proxy.clone(),
        opts.max_connections,
        opts.clock,
    ));
    let (new_conn, conns) = channel();
    let udp = match opts.udp_bind {
        Some(a) => Some(quic::listen(
            a,
            start,
            backend.clone(),
            guard.clone(),
            new_conn.clone(),
        )?),
        None => None,
    };
    log!(
        start,
        "info",
        "listening",
        addr = addr.to_string(),
        udp = udp.as_ref().map(|u| u.addr.to_string()),
        mode = &opts.mode,
        room_size = opts.max_players,
        web_root = opts.web_root.as_ref().map(|p| p.display().to_string()),
        db = opts.backend.as_ref().map(|b| b.db.display().to_string()),
        access = opts.backend.as_ref().is_some_and(|b| b.access.is_some()),
        guests = opts.backend.as_ref().is_some_and(|b| b.guests),
        // The sign-in providers that are on (names only).
        oauth = opts
            .backend
            .as_ref()
            .and_then(|b| b.oauth.as_ref())
            .map_or(String::new(), |o| o
                .providers
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>()
                .join(",")),
        trust_proxy = format!("{:?}", opts.trust_proxy),
        max_connections = opts.max_connections
    );
    if let Some(r) = ready {
        let _ = r.send(addr);
    }
    let bots: Vec<BotHandle> = (0..opts.bots)
        .map(|i| {
            let role = if i % 2 == 0 {
                Role::Builder
            } else {
                Role::Shooter
            };
            spawn_bot(
                format!("ws://{addr}/ws"),
                data.clone(),
                role,
                format!("bot{}", i + 1),
            )
        })
        .collect();

    // Connections are accepted on their own thread; handshakes may block up to 5 s, so each one
    // gets its own thread too, which also serves the web build's files over plain HTTP. The loop
    // below sleeps until the next tick or a new connection.
    let accepting = {
        let stop = stop.clone();
        let root = opts.web_root.clone();
        let backend = backend.clone();
        let guard = guard.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let Ok(peer) = stream.peer_addr() else {
                    continue;
                };
                // A flood of connections must not become a flood of threads.
                if guard.http_open.fetch_add(1, Ordering::Relaxed) >= MAX_HTTP {
                    guard.http_open.fetch_sub(1, Ordering::Relaxed);
                    continue;
                }
                let tx = new_conn.clone();
                let root = root.clone();
                let backend = backend.clone();
                let guard = guard.clone();
                thread::spawn(move || {
                    let game = http::handle(
                        stream,
                        root.as_deref(),
                        start,
                        peer,
                        backend.as_deref(),
                        &guard,
                    );
                    guard.http_open.fetch_sub(1, Ordering::Relaxed);
                    if let Some((who, game)) = game {
                        let _ = tx.send((who, game));
                    }
                });
            }
        })
    };
    let mut next = Instant::now();
    let (mut window, mut window_bytes, mut window_busy) =
        (Instant::now(), lobby.bytes_sent, Duration::ZERO);
    while !stop.load(Ordering::Relaxed) {
        let wait = next.saturating_duration_since(Instant::now());
        let got = conns.recv_timeout(wait);
        if let Err(RecvTimeoutError::Disconnected) = got {
            thread::sleep(wait); // the accepting thread is gone: just keep time
        }
        if let Ok((peer, t)) = got {
            match t {
                Ok((t, who)) => {
                    let t: Box<dyn Transport> = t;
                    let account = who.as_ref().map(|a| a.id);
                    // The party it queues with, if its leader pressed Play (`docs/port/backend.md` §9.3).
                    let signed = who.map(|a| Signed {
                        account: a.id,
                        party: backend
                            .as_deref()
                            .and_then(|b| rusty1v1_backend::social::queued(b, a.id)),
                        rating: backend
                            .as_deref()
                            .map_or(0, |b| rusty1v1_backend::progression::trophies(b, a.id)),
                        levels: backend
                            .as_deref()
                            .map(|b| rusty1v1_backend::wallet::levels(b, a.id))
                            .unwrap_or_default(),
                        // The party's friendly battle level, the leader's choice (`backend.md` §9.3).
                        friendly: backend
                            .as_deref()
                            .and_then(|b| rusty1v1_backend::social::friendly(b, a.id)),
                        name: a.name,
                    });
                    let party = signed.as_ref().and_then(|s| s.party);
                    let rating = signed.as_ref().map(|s| s.rating);
                    let id = lobby.add_signed(t, signed);
                    log!(
                        start,
                        "info",
                        "connect",
                        conn = id,
                        peer = peer,
                        account = account,
                        party = party,
                        rating = rating
                    );
                }
                Err(e) => log!(start, "warn", "handshake_failed", peer = peer, error = e),
            }
            continue;
        }
        let now = Instant::now();
        if now < next {
            continue;
        }
        // Behind by more than a second (suspended?): skip ahead instead of racing.
        next = if now - next > Duration::from_secs(1) {
            now + dt
        } else {
            next + dt
        };
        // How late this tick starts (`next` was already moved on by one `dt`).
        let late = now.saturating_duration_since(next - dt);
        let before = lobby.bytes_sent;
        let r = lobby.tick();
        let busy = now.elapsed();
        window_busy += busy;
        // A tick that started late or ran longer than a tick: a lag spike every client feels.
        if late + busy > dt {
            log!(
                start,
                "warn",
                "tick_overrun",
                late_us = late.as_micros() as u64,
                step_us = busy.as_micros() as u64,
                rooms = lobby.rooms().len(),
                connections = lobby.connections()
            );
        }
        for (id, why) in &r.left {
            log!(start, "info", "disconnect", conn = *id, reason = why);
        }
        for (id, mode, n) in &r.queued {
            log!(
                start,
                "info",
                "queued",
                conn = *id,
                mode = mode,
                waiting = *n
            );
        }
        for (room, mode, names) in &r.opened {
            log!(
                start,
                "info",
                "room_opened",
                room = *room,
                mode = mode,
                players = names
            );
        }
        for (room, tick_report) in &r.rooms {
            let Some(slot) = lobby.rooms().iter().find(|s| s.id == *room) else {
                continue;
            };
            log_room(start, *room, &slot.host.room, tick_report);
        }
        for room in &r.closed_rooms {
            log!(start, "info", "room_closed", room = *room);
        }
        // The game server writes the results (brainstorm 1.26), on this thread: a few small writes per match.
        for rec in &r.results {
            let (Some(b), Some(m)) = (&backend, data.modes.mode(&rec.mode)) else {
                continue;
            };
            let outcome = b.record(m, &rec.players).err();
            log!(
                start,
                "info",
                "results",
                room = rec.room,
                mode = &rec.mode,
                players = rec.players.len(),
                error = outcome
            );
        }
        let rooms = lobby.rooms().len();
        if opts.tick_log {
            log!(
                start,
                "debug",
                "tick",
                rooms = rooms,
                connections = lobby.connections(),
                bytes = lobby.bytes_sent - before,
                step_us = busy.as_micros() as u64
            );
        }
        if window.elapsed() >= Duration::from_secs(10) {
            let secs = window.elapsed().as_secs_f64();
            let bps = (lobby.bytes_sent - window_bytes) as f64 / secs;
            log!(
                start,
                "info",
                "stats",
                rooms = rooms,
                connections = lobby.connections(),
                bytes_per_s = bps.round() as u64,
                bytes_per_s_per_client = (bps / lobby.connections().max(1) as f64).round() as u64,
                busy_percent = (100.0 * window_busy.as_secs_f64() / secs * 100.0).round() / 100.0
            );
            (window, window_bytes, window_busy) =
                (Instant::now(), lobby.bytes_sent, Duration::ZERO);
        }
    }
    log!(
        start,
        "info",
        "shutdown",
        rooms = lobby.rooms().len(),
        connections = lobby.connections()
    );
    // Wake the accepting thread so it sees the stop.
    let _ = std::net::TcpStream::connect(addr);
    let _ = accepting.join();
    if let Some(u) = udp {
        u.stop();
    }
    for b in bots {
        if let Err(e) = b.stop() {
            log!(start, "warn", "bot_failed", error = e);
        }
    }
    Ok(lobby)
}

/// A room's step in the log: joins, builds, kills and the match flow, each with its room.
fn log_room(
    start: Instant,
    room: u64,
    r: &rusty1v1_protocol::room::Room,
    t: &rusty1v1_protocol::room::TickReport,
) {
    let tick = r.world().tick;
    let roster = r.roster();
    let name = |id: u32| {
        roster
            .iter()
            .find(|p| p.player == id)
            .map(|p| p.name.clone())
    };
    for (id, why) in &t.closed {
        log!(
            start,
            "info",
            "left_room",
            room = room,
            client = *id,
            reason = why
        );
    }
    for e in &t.events {
        match e {
            SimEvent::Spawned { player, .. } => {
                if let Some(n) = name(*player) {
                    log!(
                        start,
                        "info",
                        "join",
                        room = room,
                        player = *player,
                        name = n
                    );
                }
            }
            SimEvent::PieceBuilt {
                piece,
                kind,
                pos,
                creator,
                ..
            } => log!(
                start,
                "info",
                "build",
                room = room,
                tick = tick,
                piece = *piece,
                kind = *kind,
                pos = pos.to_array(),
                creator = *creator
            ),
            SimEvent::RoundCountdown { round, .. } => {
                log!(
                    start,
                    "info",
                    "match_starting",
                    room = room,
                    tick = tick,
                    round = *round
                )
            }
            SimEvent::RoundStarted { round } => {
                log!(
                    start,
                    "info",
                    "match_started",
                    room = room,
                    tick = tick,
                    round = *round
                )
            }
            SimEvent::RoundEnded {
                round,
                winners,
                tie,
                timed_out,
            } => {
                let names: Vec<_> = winners.iter().filter_map(|w| name(*w)).collect();
                log!(
                    start,
                    "info",
                    "match_ended",
                    room = room,
                    tick = tick,
                    round = *round,
                    winners = names,
                    tie = *tie,
                    timed_out = *timed_out
                )
            }
            SimEvent::WaitingForPlayers => {
                log!(start, "info", "match_waiting", room = room, tick = tick)
            }
            SimEvent::Killed { victim, killer, .. } => {
                if let Some(v) = name(*victim) {
                    log!(
                        start,
                        "info",
                        "kill",
                        room = room,
                        tick = tick,
                        victim = v,
                        killer = killer.and_then(name)
                    );
                }
            }
            _ => {}
        }
    }
}

/// A scripted client on its own thread. Phases: play, then idle, then stop (returns the session).
pub struct BotHandle {
    phase: Arc<AtomicU8>,
    join: JoinHandle<Result<Session, String>>,
}

impl BotHandle {
    /// Keep connected but press nothing.
    pub fn idle(&self) {
        self.phase.store(1, Ordering::Relaxed);
    }

    /// Stops, returning the session as it ended.
    pub fn stop(self) -> Result<Session, String> {
        self.phase.store(2, Ordering::Relaxed);
        self.join
            .join()
            .map_err(|_| "bot thread panicked".to_string())?
    }
}

/// Connects a [`Bot`] to `url` and runs it at the sim's rate.
pub fn spawn_bot(url: String, data: DataPack, role: Role, name: String) -> BotHandle {
    let phase = Arc::new(AtomicU8::new(0));
    let p = phase.clone();
    let join = thread::spawn(move || {
        let t = rusty1v1_protocol::connect(&url)?;
        let dt = Duration::from_secs_f32(data.player.time.fixed_delta_time);
        let skin = data.skins.default.clone();
        let mut s = Session::connect(t, data, &name, &skin, 1);
        s.steer_smoothly();
        let mut bot = Bot::new(role);
        let mut next = Instant::now();
        while p.load(Ordering::Relaxed) < 2 {
            s.update();
            s.take_events();
            if let Status::Closed(why) = s.status() {
                return Err(format!("{name}: {why}"));
            }
            for _ in 0..s.commands_due() {
                let (Some(w), Some(me)) = (s.world(), s.me()) else {
                    break;
                };
                let input = if p.load(Ordering::Relaxed) == 0 {
                    bot.input(w, me)
                } else {
                    Default::default()
                };
                s.send(input);
            }
            next += dt.div_f64(s.time_scale());
            thread::sleep(next.saturating_duration_since(Instant::now()));
        }
        Ok(s)
    });
    BotHandle { phase, join }
}
