//! `rusty1v1-server`: a lobby of authoritative rooms over WebSocket (`docs/port/netcode.md` §11). No
//! Bevy: clients queue for a mode, every full queue gets a room that steps `rusty1v1-sim` at its fixed
//! rate, and clients only send their commands.
#![forbid(unsafe_code)]

pub mod http;

use rusty1v1_data::DataPack;
use rusty1v1_protocol::bot::{Bot, Role};
use rusty1v1_protocol::lobby::{Lobby, Signed};
use rusty1v1_protocol::session::{Session, Status};
use rusty1v1_protocol::ws;
use rusty1v1_sim::SimEvent;
use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Options {
    pub bind: SocketAddr,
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
}

impl Default for Options {
    fn default() -> Self {
        Self {
            bind: ([127, 0, 0, 1], rusty1v1_protocol::DEFAULT_PORT).into(),
            mode: "1v1".into(),
            seed: 0,
            max_players: 0,
            tick_log: false,
            bots: 0,
            web_root: None,
            backend: None,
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
    log!(
        start,
        "info",
        "listening",
        addr = addr.to_string(),
        mode = &opts.mode,
        room_size = opts.max_players,
        web_root = opts.web_root.as_ref().map(|p| p.display().to_string()),
        db = opts.backend.as_ref().map(|b| b.db.display().to_string()),
        access = opts.backend.as_ref().is_some_and(|b| b.access.is_some()),
        dev_accounts = opts.backend.as_ref().is_some_and(|b| b.dev_accounts)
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
    let (new_conn, conns) = channel();
    let accepting = {
        let stop = stop.clone();
        let root = opts.web_root.clone();
        let backend = backend.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let peer = stream
                    .peer_addr()
                    .map_or_else(|_| "?".into(), |p| p.to_string());
                let tx = new_conn.clone();
                let root = root.clone();
                let backend = backend.clone();
                thread::spawn(move || {
                    if let Some(game) =
                        http::handle(stream, root.as_deref(), start, &peer, backend.as_deref())
                    {
                        let _ = tx.send((peer, game));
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
                    let account = who.as_ref().map(|a| a.id);
                    // The party it queues with, if its leader pressed Play (`docs/port/backend.md` §9.3).
                    let signed = who.map(|a| Signed {
                        account: a.id,
                        party: backend
                            .as_deref()
                            .and_then(|b| rusty1v1_backend::social::queued(b, a.id)),
                        name: a.name,
                    });
                    let party = signed.as_ref().and_then(|s| s.party);
                    let id = lobby.add_signed(Box::new(t), signed);
                    log!(
                        start,
                        "info",
                        "connect",
                        conn = id,
                        peer = peer,
                        account = account,
                        party = party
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
        let t = ws::connect(&url)?;
        let dt = Duration::from_secs_f32(data.player.time.fixed_delta_time);
        let skin = data.skins.default.clone();
        let mut s = Session::connect(Box::new(t), data, &name, &skin, 1);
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
