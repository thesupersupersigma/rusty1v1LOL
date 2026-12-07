//! `rusty1v1-server`: one authoritative room over WebSocket (`docs/port/netcode.md`). No Bevy:
//! the room steps `rusty1v1-sim` at its fixed rate; clients only send their commands.
#![forbid(unsafe_code)]

use rusty1v1_data::DataPack;
use rusty1v1_protocol::bot::{Bot, Role};
use rusty1v1_protocol::room::{Host, Room};
use rusty1v1_protocol::session::{Session, Status};
use rusty1v1_protocol::ws;
use rusty1v1_sim::SimEvent;
use std::net::{SocketAddr, TcpListener};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Options {
    pub bind: SocketAddr,
    pub mode: String,
    pub seed: u64,
    pub max_players: usize,
    /// One log line per tick.
    pub tick_log: bool,
    /// Scripted players that join over WebSocket like real clients.
    pub bots: usize,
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

/// Runs the room until `stop` is set, then closes every connection and returns the host (tests
/// inspect it). `ready` gets the bound address once clients can connect.
pub fn serve(
    data: &DataPack,
    opts: &Options,
    stop: Arc<AtomicBool>,
    ready: Option<Sender<SocketAddr>>,
) -> Result<Host, String> {
    let start = Instant::now();
    let room =
        Room::new(data, &opts.mode, opts.seed, opts.max_players).map_err(|e| e.to_string())?;
    let dt = Duration::from_secs_f32(room.world().cfg.dt);
    let mut host = Host::new(room);
    let listener = TcpListener::bind(opts.bind).map_err(|e| format!("bind {}: {e}", opts.bind))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    log!(
        start,
        "info",
        "listening",
        addr = addr.to_string(),
        mode = &opts.mode,
        max_players = opts.max_players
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
                format!("ws://{addr}"),
                data.clone(),
                role,
                format!("bot{}", i + 1),
            )
        })
        .collect();

    // Connections are accepted on their own thread; handshakes may block up to 5 s, so each one
    // gets its own thread too. The loop below sleeps until the next tick or a new connection.
    let (new_conn, conns) = channel();
    let accepting = {
        let stop = stop.clone();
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
                thread::spawn(move || {
                    let _ = tx.send((peer, ws::accept(stream)));
                });
            }
        })
    };
    let mut next = Instant::now();
    let (mut window, mut window_bytes, mut window_busy) =
        (Instant::now(), host.bytes_sent, Duration::ZERO);
    let mut players: Vec<String> = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        let wait = next.saturating_duration_since(Instant::now());
        let got = conns.recv_timeout(wait);
        if let Err(RecvTimeoutError::Disconnected) = got {
            thread::sleep(wait); // the accepting thread is gone: just keep time
        }
        if let Ok((peer, t)) = got {
            match t {
                Ok(t) => {
                    let id = host.add(Box::new(t));
                    log!(start, "info", "connect", client = id, peer = peer);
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
        let before = host.bytes_sent;
        let r = host.tick();
        let busy = now.elapsed();
        window_busy += busy;
        let tick = host.room.world().tick;
        for (id, why) in &r.closed {
            log!(start, "info", "disconnect", client = *id, reason = why);
        }
        let roster = host.room.roster();
        for p in roster.iter().skip(players.len()) {
            log!(start, "info", "join", player = p.player, name = &p.name);
        }
        players = roster.iter().map(|p| p.name.clone()).collect();
        for e in &r.events {
            if let SimEvent::PieceBuilt {
                piece,
                kind,
                pos,
                creator,
                ..
            } = e
            {
                log!(
                    start,
                    "info",
                    "build",
                    tick = tick,
                    piece = *piece,
                    kind = *kind,
                    pos = pos.to_array(),
                    creator = *creator
                );
            }
            match e {
                SimEvent::RoundCountdown { round, .. } => {
                    log!(start, "info", "match_starting", tick = tick, round = *round)
                }
                SimEvent::RoundStarted { round } => {
                    log!(start, "info", "match_started", tick = tick, round = *round)
                }
                SimEvent::RoundEnded {
                    round,
                    winners,
                    tie,
                    timed_out,
                } => {
                    let names: Vec<_> = winners
                        .iter()
                        .filter_map(|w| roster.iter().find(|p| p.player == *w))
                        .map(|p| p.name.clone())
                        .collect();
                    log!(
                        start,
                        "info",
                        "match_ended",
                        tick = tick,
                        round = *round,
                        winners = names,
                        tie = *tie,
                        timed_out = *timed_out
                    )
                }
                SimEvent::WaitingForPlayers => log!(start, "info", "match_waiting", tick = tick),
                _ => {}
            }
            if let SimEvent::Killed { victim, killer, .. } = e {
                let name = |id: u32| {
                    roster
                        .iter()
                        .find(|p| p.player == id)
                        .map(|p| p.name.clone())
                };
                if let Some(v) = name(*victim) {
                    log!(
                        start,
                        "info",
                        "kill",
                        tick = tick,
                        victim = v,
                        killer = killer.and_then(name)
                    );
                }
            }
        }
        if opts.tick_log {
            log!(
                start,
                "debug",
                "tick",
                tick = tick,
                players = host.room.players(),
                bytes = host.bytes_sent - before,
                step_us = busy.as_micros() as u64
            );
        }
        if window.elapsed() >= Duration::from_secs(10) {
            let secs = window.elapsed().as_secs_f64();
            let bps = (host.bytes_sent - window_bytes) as f64 / secs;
            log!(
                start,
                "info",
                "stats",
                tick = tick,
                players = host.room.players(),
                bytes_per_s = bps.round() as u64,
                bytes_per_s_per_client = (bps / host.connections().max(1) as f64).round() as u64,
                busy_percent = (100.0 * window_busy.as_secs_f64() / secs * 100.0).round() / 100.0
            );
            (window, window_bytes, window_busy) = (Instant::now(), host.bytes_sent, Duration::ZERO);
        }
    }
    log!(start, "info", "shutdown", players = host.room.players());
    // Wake the accepting thread so it sees the stop.
    let _ = std::net::TcpStream::connect(addr);
    let _ = accepting.join();
    for b in bots {
        if let Err(e) = b.stop() {
            log!(start, "warn", "bot_failed", error = e);
        }
    }
    Ok(host)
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
