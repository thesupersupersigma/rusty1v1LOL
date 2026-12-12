//! The Battle Royale team modes' downed state and revive (`HasDownedState`, `br.rs`; `DEC/PlayerHealth.cs`,
//! `DEC/PlayerRevive.cs`): knocked down instead of dying while a teammate is up, crawling at 1.3 m/s,
//! bleeding 5 a second, revived by a teammate standing still by it for 5 s, and dead with the team.
mod common;

use common::*;
use glam::Vec3;
use rusty1v1_sim::event::DamageCause;
use rusty1v1_sim::game::Phase;
use rusty1v1_sim::player::Dive;
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};

/// Four players in `Showdown_Duos` on BR_City, the match running, everyone standing on the grass far apart.
/// Returns the world, two teammates and an enemy.
fn duos(seed: u64) -> (World, EntityId, EntityId, EntityId) {
    let mut w = World::new(data(), "Showdown_Duos", seed).unwrap();
    w.game.as_mut().unwrap().expected = 4;
    let mut ev = Vec::new();
    let ps: Vec<EntityId> = (0..4).map(|_| w.add_player(&mut ev)).collect();
    for _ in 0..400 {
        w.step(&[]);
        if matches!(w.game.as_ref().unwrap().phase, Phase::InProgress { .. }) {
            break;
        }
    }
    let g = w.game.as_ref().unwrap();
    let a = ps[0];
    let b = *ps
        .iter()
        .find(|&&p| p != a && g.team_of(p) == g.team_of(a))
        .unwrap();
    let e = *ps.iter().find(|&&p| g.team_of(p) != g.team_of(a)).unwrap();
    for (i, &p) in ps.iter().enumerate() {
        stand(&mut w, p, Vec3::new(-10.86 + 8.0 * i as f32, 0.05, -29.05));
    }
    for _ in 0..10 {
        w.step(&[]);
    }
    (w, a, b, e)
}

fn stand(w: &mut World, p: EntityId, at: Vec3) {
    let a = &mut w.avatars[p as usize];
    (a.pos, a.vel, a.grounded, a.dive) = (at, Vec3::ZERO, false, Dive::None);
    a.fall_start_y = None;
    a.immune_ticks = 0;
}

/// A fall from 40 m with 1 health left: the hit that would kill.
fn fall(w: &mut World, p: EntityId) -> Vec<SimEvent> {
    let at = w.avatars[p as usize].pos;
    let a = &mut w.avatars[p as usize];
    (a.health, a.armor) = (1, 30);
    stand(w, p, at + Vec3::Y * 40.0);
    let mut ev = Vec::new();
    for _ in 0..80 {
        ev.extend(w.step(&[]));
        if w.avatars[p as usize].grounded {
            break;
        }
    }
    ev
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_player_with_a_teammate_up_is_downed_crawls_and_bleeds_out() {
    let (mut w, a, _, _) = duos(1);
    let ev = fall(&mut w, a);
    assert!(ev.contains(&SimEvent::Downed {
        victim: a,
        attacker: None
    }));
    assert!(!ev.iter().any(|e| matches!(e, SimEvent::Killed { .. })));
    let p = &w.avatars[a as usize];
    // `MaxDownedHealth` = `_maxHealth`; the armor stays; 1 s of immunity.
    assert!(p.alive && p.downed.is_some() && p.crouched);
    assert_eq!((p.health, p.armor), (100, 30));
    assert!(p.immune_ticks > 0 && p.immune_ticks <= 20);
    // Crawling: 1.3 m/s, no jump, no fire.
    let crawl = PlayerInput {
        player: a,
        move_y: 1.0,
        jump: true,
        fire: true,
        ..Default::default()
    };
    let x0 = w.avatars[a as usize].pos;
    let mut ev = Vec::new();
    for _ in 0..40 {
        ev.extend(w.step(&[crawl]));
    }
    let speed = (w.avatars[a as usize].pos - x0).length() / 2.0;
    assert!((speed - 1.3).abs() < 0.1, "{speed}");
    assert!(!ev
        .iter()
        .any(|e| matches!(e, SimEvent::Jumped { .. } | SimEvent::ShotFired { .. })));
    // `HealthBleed`: 5 every second, then dead after 20 s in all (2 s gone already).
    let mut died = None;
    for t in 0..400 {
        for e in w.step(&[]) {
            if let SimEvent::Killed { victim, cause, .. } = e {
                if victim == a {
                    died = Some((t, cause));
                }
            }
        }
        if died.is_some() {
            break;
        }
    }
    let (t, cause) = died.expect("bled out");
    assert_eq!(cause, DamageCause::Bleed);
    assert!((355..=362).contains(&t), "{t}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_teammate_standing_still_by_it_revives_in_five_seconds() {
    let run = || {
        let (mut w, a, b, _) = duos(2);
        fall(&mut w, a);
        assert!(w.avatars[a as usize].downed.is_some());
        let at = w.avatars[a as usize].pos;
        stand(&mut w, b, at + Vec3::new(1.0, 0.0, 0.0));
        let mut ev = Vec::new();
        for _ in 0..10 {
            ev.extend(w.step(&[]));
        }
        assert!(ev.contains(&SimEvent::Reviving {
            player: a,
            reviver: Some(b)
        }));
        // Walking away breaks it; the bleed's wait starts again.
        let walk = PlayerInput {
            player: b,
            move_x: 1.0,
            ..Default::default()
        };
        let ev = w.step(&[walk]);
        assert!(ev.contains(&SimEvent::Reviving {
            player: a,
            reviver: None
        }));
        stand(&mut w, b, at + Vec3::new(1.0, 0.0, 0.0));
        let health = w.avatars[a as usize].health;
        let mut revived = None;
        for t in 0..140 {
            if w.step(&[]).contains(&SimEvent::Revived {
                player: a,
                reviver: b,
            }) {
                revived = Some(t);
                break;
            }
        }
        let t = revived.expect("revived");
        assert!((100..=103).contains(&t), "{t}");
        // No bleed while being revived; up again with `_reviveHealthPercent` 100 of the health.
        assert!(w.avatars[a as usize].health >= health - 5);
        let p = &w.avatars[a as usize];
        assert!(p.downed.is_none() && !p.crouched);
        assert_eq!(p.health, 100);
        w.state_hash()
    };
    assert_eq!(run(), run());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_last_one_up_dies_and_takes_the_downed_teammate_along() {
    let (mut w, a, b, _) = duos(3);
    fall(&mut w, a);
    assert!(w.avatars[a as usize].downed.is_some());
    // Nobody up to revive `b`: it dies, and `CheckIfTeamWiped` kills `a`.
    let ev = fall(&mut w, b);
    let killed: Vec<_> = ev
        .iter()
        .filter_map(|e| match e {
            SimEvent::Killed { victim, .. } => Some(*victim),
            _ => None,
        })
        .collect();
    assert_eq!(killed, [b, a]);
    assert!(!ev
        .iter()
        .any(|e| matches!(e, SimEvent::Downed { victim, .. } if *victim == b)));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn modes_without_the_downed_state_kill_at_once() {
    let mut w = World::new(data(), "Showdown", 4).unwrap();
    w.game.as_mut().unwrap().expected = 2;
    let mut ev = Vec::new();
    let a = w.add_player(&mut ev);
    w.add_player(&mut ev);
    for _ in 0..400 {
        w.step(&[]);
    }
    stand(&mut w, a, Vec3::new(-10.86, 0.05, -29.05));
    let ev = fall(&mut w, a);
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::Killed { victim, .. } if *victim == a)));
}
