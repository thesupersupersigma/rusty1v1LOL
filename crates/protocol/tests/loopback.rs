//! A scripted 1v1 between two in-process clients and a room over the in-memory pipe, with and
//! without the network simulator: both clients must end up with the server's state.
use rusty1v1_data::DataPack;
use rusty1v1_protocol::bot::{Bot, Role};
use rusty1v1_protocol::room::{Host, Room};
use rusty1v1_protocol::session::{Session, Status};
use rusty1v1_protocol::transport::{pair, NetSim};
use rusty1v1_sim::SimEvent;
use std::path::Path;
use std::time::Duration;

fn data() -> DataPack {
    DataPack::load_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original")).unwrap()
}

struct Outcome {
    host: Host,
    clients: Vec<Session>,
    kills: usize,
    built: usize,
    /// One client's match events (`sim::game`).
    rounds: Vec<SimEvent>,
}

/// `ticks` of the bots fighting in `mode`, then `settle` ticks of nobody pressing anything.
fn play(mode: &str, netsim: Option<NetSim>, period: Duration, ticks: u32, settle: u32) -> Outcome {
    let data = data();
    let mut host = Host::new(Room::new(&data, mode, 7, 2).unwrap());
    let min_lead = if netsim.is_some() { 1 } else { 0 };
    let mut clients: Vec<(Session, Bot)> = [Role::Builder, Role::Shooter]
        .into_iter()
        .enumerate()
        .map(|(i, role)| {
            let (server_end, client_end) = pair(netsim, i as u64 + 1);
            host.add(Box::new(server_end));
            let s = Session::connect(
                Box::new(client_end),
                data.clone(),
                &format!("{role:?}"),
                &data.skins.default,
                min_lead,
            );
            (s, Bot::new(role))
        })
        .collect();
    let (mut kills, mut built, mut rounds) = (0, 0, Vec::new());
    for t in 0..ticks + settle {
        for (s, bot) in &mut clients {
            s.update();
            let players: Vec<_> = s.roster().iter().map(|r| r.player).collect();
            for e in s.take_events() {
                // Count on one client only; the other must agree through the roster.
                if bot.role == Role::Builder {
                    kills += usize::from(
                        matches!(e, SimEvent::Killed { victim, .. } if players.contains(&victim)),
                    );
                    built += usize::from(matches!(e, SimEvent::PieceBuilt { .. }));
                    if matches!(
                        e,
                        SimEvent::RoundCountdown { .. }
                            | SimEvent::RoundStarted { .. }
                            | SimEvent::RoundEnded { .. }
                            | SimEvent::ResultScreen { .. }
                    ) {
                        rounds.push(e);
                    }
                }
            }
            for _ in 0..s.commands_due() {
                let (Some(w), Some(me)) = (s.world(), s.me()) else {
                    break;
                };
                let input = if t < ticks {
                    bot.input(w, me)
                } else {
                    Default::default()
                };
                s.send(input);
            }
        }
        host.tick();
        if !period.is_zero() {
            std::thread::sleep(period);
        }
    }
    // Let the last snapshots arrive.
    std::thread::sleep(netsim.map_or(Duration::ZERO, |n| n.latency * 3));
    for (s, _) in &mut clients {
        s.update();
    }
    Outcome {
        host,
        clients: clients.into_iter().map(|c| c.0).collect(),
        kills,
        built,
        rounds,
    }
}

fn assert_converged(o: &Outcome, tolerance: f32) {
    let server = o.host.room.world();
    for s in &o.clients {
        assert_eq!(s.status(), &Status::Playing);
        let auth = s.authoritative().unwrap();
        // The newest snapshot the client holds is exactly the server's state of that tick.
        assert_eq!(
            Some(auth),
            o.host.room.state_at(auth.tick),
            "authoritative state differs"
        );
        // What the client draws: its own player where the server has it, same pieces.
        let me = s.me().unwrap() as usize;
        let drawn = s.world().unwrap();
        let d = drawn.avatars[me].pos.distance(server.avatars[me].pos);
        assert!(d < tolerance, "own player {d} m off");
        let ids = |w: &rusty1v1_sim::World| -> Vec<_> {
            w.pieces
                .values()
                .map(|p| (p.id, p.kind, p.pos, p.mask))
                .collect()
        };
        assert_eq!(ids(drawn), ids(server), "piece sets differ");
        assert_eq!(s.roster(), o.host.room.roster(), "scoreboards differ");
        // The match state is part of the authoritative state compared above; the drawn world is
        // predicted ahead, so its timers run a tick or two early.
        assert_eq!(
            drawn.game.as_ref().map(|g| g.round),
            server.game.as_ref().map(|g| g.round)
        );
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn loopback_1v1_converges() {
    let o = play("Practice", None, Duration::ZERO, 600, 60);
    assert!(
        o.built >= 3 && o.kills >= 1,
        "built {}, kills {}",
        o.built,
        o.kills
    );
    assert!(o.host.room.roster().iter().map(|r| r.kills).sum::<u32>() as usize == o.kills);
    assert_converged(&o, 1e-4);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn netsim_1v1_converges() {
    // 20 ms ticks, so 80 ms of latency is 4 ticks: harsher than the real 20 Hz (1.6 ticks).
    let n = NetSim::parse("latency=80ms,jitter=20ms,loss=2%").unwrap();
    let o = play("Practice", Some(n), Duration::from_millis(20), 600, 80);
    assert!(
        o.built >= 3 && o.kills >= 1,
        "built {}, kills {}",
        o.built,
        o.kills
    );
    assert_converged(&o, 0.05);
}

/// Mode `1v1` through the in-process server: the match flow reaches both clients, a kill ends the
/// match and both get the result screen; the room plays one match (since v0.10.0 "Play again" goes
/// back to the lobby, `lobby.rs`, instead of a rematch in place).
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_1v1_match_flow_reaches_both_clients() {
    let o = play("1v1", None, Duration::ZERO, 900, 10);
    let count = |f: fn(&SimEvent) -> bool| o.rounds.iter().filter(|e| f(e)).count();
    assert_eq!(
        count(|e| matches!(e, SimEvent::RoundEnded { tie: false, .. })),
        1,
        "{:?}",
        o.rounds
    );
    assert!(o.rounds.contains(&SimEvent::ResultScreen { round: 1 }));
    assert_eq!(
        count(|e| matches!(e, SimEvent::RoundCountdown { .. })),
        1,
        "one match: {:?}",
        o.rounds
    );
    assert_eq!(o.host.room.world().game.as_ref().unwrap().players.len(), 2);
    assert_converged(&o, 1e-4);
}

/// A player leaving mid-match loses it; the other client hears so.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_leaver_hands_the_match_to_the_other() {
    let mut o = play("1v1", None, Duration::ZERO, 70, 0);
    let stayer = o.clients[0].me().unwrap();
    assert!(matches!(
        o.host.room.world().game.as_ref().unwrap().phase,
        rusty1v1_sim::game::Phase::InProgress { .. }
    ));
    drop(o.clients.pop()); // the shooter closes the game
    let mut events = Vec::new();
    for _ in 0..3 {
        o.host.tick();
        o.clients[0].update();
        events.extend(o.clients[0].take_events());
    }
    assert!(
        events.iter().any(|e| matches!(
            e,
            SimEvent::RoundEnded { winners, tie: false, .. } if winners == &[stayer]
        )),
        "{events:?}"
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn remote_players_are_drawn_between_snapshots_never_past_them() {
    let o = play("Practice", None, Duration::ZERO, 200, 0);
    let s = &o.clients[0];
    let other = o.clients[1].me().unwrap();
    let newest = s.newest_tick().unwrap();
    let state = |t: u64| s.state_at(t).unwrap().avatars[other as usize].clone();
    let (a, b) = (state(newest - 3), state(newest - 2));
    let pose = |at: f64| s.remote_pose(other, at).unwrap();
    assert_eq!(pose((newest - 3) as f64).0, a.pos);
    let (mid, yaw, _) = pose((newest - 3) as f64 + 0.5);
    if a.pos.distance(b.pos) < 5.0 {
        assert!(mid.abs_diff_eq(a.pos.lerp(b.pos, 0.5), 1e-4));
        // Yaw takes the short way round.
        let turn = (b.yaw - a.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        assert!((yaw - (a.yaw + turn * 0.5)).abs() < 1e-5);
    }
    // Never guessed past the newest snapshot.
    assert_eq!(pose(newest as f64 + 3.0).0, state(newest).pos);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_silent_client_stops_after_a_moment() {
    use rusty1v1_protocol::room::HOLD_MISSING;
    use rusty1v1_sim::PlayerInput;
    let data = data();
    let mut host = Host::new(Room::new(&data, "Practice", 3, 2).unwrap());
    let (server_end, client_end) = pair(None, 1);
    host.add(Box::new(server_end));
    let skin = data.skins.default.clone();
    let mut s = Session::connect(Box::new(client_end), data, "tab", &skin, 0);
    let walk = PlayerInput {
        move_y: 1.0,
        ..Default::default()
    };
    for _ in 0..60 {
        s.update();
        if s.me().is_some() {
            s.send(walk);
        }
        host.tick();
    }
    let me = s.me().unwrap() as usize;
    let pos = |h: &Host| h.room.world().avatars[me].pos;
    // The tab goes to the background: no more commands.
    let mut trail = vec![pos(&host)];
    for _ in 0..HOLD_MISSING + 4 {
        host.tick();
        trail.push(pos(&host));
    }
    let moved = |a: usize, b: usize| {
        let d = trail[b] - trail[a];
        (d.x * d.x + d.z * d.z).sqrt()
    };
    assert!(
        moved(0, 1) > 0.2,
        "a late command is covered: still walking"
    );
    let n = HOLD_MISSING as usize;
    assert!(
        moved(n + 2, n + 4) < 1e-3,
        "still walking after {} ticks",
        n + 2
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn players_see_each_others_skins() {
    let data = data();
    let cyber = "lol.1v1.playerskins.pack.quick.cyber";
    let mut host = Host::new(Room::new(&data, "Practice", 5, 2).unwrap());
    // The second player asks for a skin that does not exist: the room gives it the default.
    let mut sessions: Vec<Session> = [cyber, "no such skin"]
        .iter()
        .enumerate()
        .map(|(i, skin)| {
            let (server_end, client_end) = pair(None, i as u64 + 1);
            host.add(Box::new(server_end));
            Session::connect(Box::new(client_end), data.clone(), "p", skin, 0)
        })
        .collect();
    for _ in 0..10 {
        host.tick();
        for s in &mut sessions {
            s.update();
        }
    }
    let want = [cyber.to_owned(), data.skins.default.clone()];
    assert_eq!(
        host.room
            .roster()
            .iter()
            .map(|r| r.skin.clone())
            .collect::<Vec<_>>(),
        want
    );
    for s in &sessions {
        let seen: Vec<_> = s.roster().iter().map(|r| r.skin.clone()).collect();
        assert_eq!(seen, want, "every client sees both skins");
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn an_offline_bots_practice_room_fills_with_bots_that_play() {
    // `BotsManager.UpdateNumberOfBots` offline: 15, counted among the players the match waits for; the
    // room runs their brains and every client sees them (`World::bots`, the roster).
    let data = data();
    let mut host = Host::new(Room::new(&data, "BotsPracticeMatch", 5, 1).unwrap());
    let (server_end, client_end) = pair(None, 1);
    host.add(Box::new(server_end));
    let skin = data.skins.default.clone();
    let mut s = Session::connect(Box::new(client_end), data.clone(), "me", &skin, 0);
    for _ in 0..80 {
        s.update();
        host.tick();
    }
    let w = host.room.world();
    assert_eq!(w.bots.len(), 15);
    assert_eq!(w.game.as_ref().unwrap().expected, 16);
    assert_eq!(w.game.as_ref().unwrap().players.len(), 16);
    // Names from `NicknamesGenerator`, skins from the scene's `BotSkins` (BR_Western), the same on the client.
    let bots: Vec<_> = host
        .room
        .roster()
        .iter()
        .filter(|r| w.bots.iter().any(|b| b.id == r.player))
        .collect();
    assert_eq!(bots.len(), 15);
    let m = data
        .bots
        .managers
        .iter()
        .find(|m| m.scene == w.cfg.map.scene)
        .unwrap();
    for (i, r) in bots.iter().enumerate() {
        assert!(data.bots.nicknames.contains(&r.name), "{}", r.name);
        let listed = &m.bots[i].skins;
        assert!(
            listed.contains(&r.skin)
                || (r.skin == skin
                    && (listed.is_empty() || listed.iter().any(|s| data.skins.by_id(s).is_none()))),
            "{} {listed:?}",
            r.skin
        );
    }
    assert!(
        bots.iter().any(|r| r.skin != skin),
        "not all the default skin"
    );
    let names = |v: &[&rusty1v1_protocol::RosterEntry]| {
        v.iter()
            .map(|r| (r.player, r.name.clone(), r.skin.clone()))
            .collect::<Vec<_>>()
    };
    let client: Vec<_> = s
        .roster()
        .iter()
        .filter(|r| w.bots.iter().any(|b| b.id == r.player))
        .collect();
    assert_eq!(
        names(&client),
        names(&bots),
        "every client sees the bots' names and skins"
    );
    let seen = s.world().unwrap();
    assert_eq!(
        seen.bots.len(),
        15,
        "the client knows which avatars are bots"
    );
}
