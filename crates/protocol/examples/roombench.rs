//! Server CPU per room (`docs/port/netcode.md` §9): one room of `mode` with `humans` scripted players
//! (`bot::Bot`, alternately builder and shooter) over in-memory connections, stepped lock-step as fast as it
//! goes; prints the time of each `Host::tick` (read, step, snapshots, encoding: the server thread's work for
//! the room) and the bytes sent. The clients' own prediction runs outside the timed part.
//!
//!   cargo run --release -p rusty1v1-protocol --example roombench -- <mode> <humans> <ticks>
use rusty1v1_data::DataPack;
use rusty1v1_protocol::bot::{Bot, Role};
use rusty1v1_protocol::room::{Host, Room};
use rusty1v1_protocol::session::Session;
use rusty1v1_protocol::transport::pair;
use std::path::Path;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map_or("1v1", String::as_str);
    let humans: usize = args.get(1).and_then(|n| n.parse().ok()).unwrap_or(2);
    let ticks: usize = args.get(2).and_then(|n| n.parse().ok()).unwrap_or(2400);
    let data =
        DataPack::load_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original"))
            .expect("data/original");
    let opened = Instant::now();
    let mut room = Room::new(&data, mode, 1, humans.max(1)).expect("mode");
    let opened = opened.elapsed().as_micros();
    room.expect_players(humans);
    let mut host = Host::new(room);
    let mut clients: Vec<(Session, Bot)> = (0..humans)
        .map(|i| {
            let (server_end, client_end) = pair(None, i as u64);
            host.add(Box::new(server_end));
            let s = Session::connect(
                Box::new(client_end),
                data.clone(),
                &format!("P{i}"),
                &data.skins.default,
                1,
            );
            let role = if i % 2 == 0 {
                Role::Shooter
            } else {
                Role::Builder
            };
            (s, Bot::new(role))
        })
        .collect();
    let mut times = Vec::with_capacity(ticks);
    for _ in 0..ticks {
        for (s, bot) in &mut clients {
            s.update();
            for _ in 0..s.commands_due() {
                let input = match (s.world(), s.me()) {
                    (Some(w), Some(me)) => bot.input(w, me),
                    _ => Default::default(),
                };
                s.send(input);
            }
        }
        let t = Instant::now();
        host.tick();
        times.push(t.elapsed().as_micros() as u64);
    }
    let w = host.room.world();
    let alive = w.avatars.iter().filter(|a| a.alive).count();
    let total: u64 = times.iter().sum();
    let mut sorted = times.clone();
    sorted.sort_unstable();
    let pct = |p: f64| sorted[((sorted.len() - 1) as f64 * p) as usize];
    println!(
        "{mode} humans={humans} ticks={ticks} open {opened} us avatars={} alive={alive} pieces={} | tick us: mean {:.0} p50 {} p99 {} max {} over 50 ms {} | {:.2} % of one core at 20 Hz | {:.0} B/tick sent",
        w.avatars.len(),
        w.pieces.len(),
        total as f64 / ticks as f64,
        pct(0.5),
        pct(0.99),
        sorted[sorted.len() - 1],
        times.iter().filter(|&&t| t > 50_000).count(),
        total as f64 / ticks as f64 / 50_000.0 * 100.0,
        host.bytes_sent as f64 / ticks as f64
    );
}
