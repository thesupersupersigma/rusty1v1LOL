//! The match flow of mode `1v1` (`sim::game`; docs/map/modes.md §3.2, §4; docs/port/sim.md
//! "Match flow").
mod common;
use common::*;
use rusty1v1_sim::data::building::BuildingType;
use rusty1v1_sim::game::Phase;
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};

fn idle(w: &World, p: EntityId) -> PlayerInput {
    let a = w.avatar(p).unwrap();
    PlayerInput {
        player: p,
        yaw: a.yaw,
        pitch: a.pitch,
        ..Default::default()
    }
}

/// Two players in `1v1`, through the 3 s countdown; `a` walked into the countdown and built.
fn started() -> (World, EntityId, EntityId, Vec<SimEvent>) {
    let mut w = World::new(data(), "1v1", 4).unwrap();
    let mut ev = Vec::new();
    let a = w.add_player(&mut ev);
    assert!(ev.contains(&SimEvent::WaitingForPlayers));
    let b = w.add_player(&mut ev);
    assert!(ev.contains(&SimEvent::RoundCountdown {
        round: 1,
        ticks: 60
    }));
    // `CanPlayersAct` is false while starting: walking and building do nothing.
    for _ in 0..59 {
        let walk = PlayerInput {
            move_y: 1.0,
            build: Some(BuildingType::Wall),
            place: true,
            ..idle(&w, a)
        };
        ev.extend(w.step(&[walk, idle(&w, b)]));
    }
    assert!(w.pieces.is_empty());
    assert_eq!(w.game.as_ref().unwrap().phase, Phase::Starting { ticks: 1 });
    ev.extend(w.step(&[idle(&w, a), idle(&w, b)]));
    assert!(ev.contains(&SimEvent::RoundStarted { round: 1 }));
    (w, a, b, ev)
}

/// `a` shoots `b` with the shotgun until `b` dies.
fn kill(w: &mut World, a: EntityId, b: EntityId) -> Vec<SimEvent> {
    let mut ev = Vec::new();
    ev.extend(w.step(&[
        PlayerInput {
            slot: Some(1),
            ..idle(w, a)
        },
        idle(w, b),
    ]));
    for _ in 0..400 {
        let target = w.avatar(b).unwrap().pos + glam::Vec3::Y;
        let fire = PlayerInput {
            fire: true,
            ..aim_input(w, a, target)
        };
        let step = w.step(&[fire, idle(w, b)]);
        let died = step
            .iter()
            .any(|e| matches!(e, SimEvent::Killed { victim, .. } if *victim == b));
        ev.extend(step);
        if died {
            return ev;
        }
    }
    panic!("no kill");
}

#[test]
fn a_kill_ends_the_match_and_a_rematch_resets_it() {
    let (mut w, a, b, _) = started();
    // Build something to see it cleared later.
    let place = PlayerInput {
        build: Some(BuildingType::Wall),
        place: true,
        ..idle(&w, a)
    };
    w.step(&[place, idle(&w, b)]);
    assert!(!w.pieces.is_empty(), "built during the match");
    let ev = kill(&mut w, a, b);
    let ended = ev.iter().find_map(|e| match e {
        SimEvent::RoundEnded {
            winners,
            tie,
            timed_out,
            ..
        } => Some((winners.clone(), *tie, *timed_out)),
        _ => None,
    });
    assert_eq!(ended, Some((vec![a], false, false)));
    let g = w.game.as_ref().unwrap();
    assert_eq!((g.wins_of(a), g.wins_of(b)), (1, 0));
    // `respawn_on_death: false`: b stays dead; the result screen after 1.5 + 1 s (50 ticks).
    let mut ev = Vec::new();
    for _ in 0..50 {
        ev.extend(w.step(&[idle(&w, a), idle(&w, b)]));
    }
    assert!(!w.avatar(b).unwrap().alive);
    assert!(ev.contains(&SimEvent::ResultScreen { round: 1 }));
    assert_eq!(w.game.as_ref().unwrap().phase, Phase::Ended);
    // One rematch request is not enough; both start match 2 in a fresh arena.
    let again = |w: &World, p| PlayerInput {
        rematch: true,
        ..idle(w, p)
    };
    let ev = w.step(&[again(&w, a), idle(&w, b)]);
    assert!(ev.contains(&SimEvent::RematchAsked { player: a }));
    assert_eq!(w.game.as_ref().unwrap().phase, Phase::Ended);
    let ev = w.step(&[idle(&w, a), again(&w, b)]);
    assert!(ev.contains(&SimEvent::RoundCountdown {
        round: 2,
        ticks: 60
    }));
    assert!(w.pieces.is_empty(), "builds cleared");
    let spawns = &w.cfg.map.spawns.single;
    for (i, p) in [a, b].into_iter().enumerate() {
        let av = w.avatar(p).unwrap();
        assert!(av.alive && av.health == 100 && av.armor == 100);
        assert_eq!(av.spawn, spawns[i].position);
    }
    assert_eq!(w.game.as_ref().unwrap().wins_of(a), 1, "wins carry over");
}

#[test]
fn a_leaver_loses_and_a_time_out_ties() {
    let (mut w, a, b, _) = started();
    let mut ev = Vec::new();
    w.remove_player_with(b, &mut ev);
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::RoundEnded { winners, tie: false, .. } if winners == &[a]
    )));

    // 100 s with nobody dying: a tie (`DoesGameEndOnTimeOut`).
    let (mut w, a, b, _) = started();
    let mut ev = Vec::new();
    for _ in 0..2000 {
        ev.extend(w.step(&[idle(&w, a), idle(&w, b)]));
    }
    let ended = ev.iter().find_map(|e| match e {
        SimEvent::RoundEnded { tie, timed_out, .. } => Some((*tie, *timed_out)),
        _ => None,
    });
    assert_eq!(ended, Some((true, true)));
}

#[test]
fn a_new_opponent_after_a_leaver_starts_a_fresh_match() {
    let (mut w, a, b, _) = started();
    let mut ev = Vec::new();
    w.remove_player_with(b, &mut ev);
    for _ in 0..60 {
        w.step(&[idle(&w, a)]);
    }
    assert_eq!(w.game.as_ref().unwrap().phase, Phase::Ended);
    let mut ev = Vec::new();
    let c = w.add_player(&mut ev);
    assert!(ev.contains(&SimEvent::RoundCountdown {
        round: 2,
        ticks: 60
    }));
    assert!(w.avatar(a).unwrap().alive && w.avatar(c).unwrap().alive);
    assert_eq!(w.game.as_ref().unwrap().players, [a, c]);
}

#[test]
fn practice_has_no_match_flow() {
    let (w, _) = world_with_player("Practice", 0);
    assert!(w.game.is_none());
}
