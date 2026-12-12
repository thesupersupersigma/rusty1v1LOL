//! Farm, Farm_2v2, Farm_Custom (`docs/port/modes-zombies.md`): last player (team) standing on the Farm map with
//! its zone (`ZoneCircle` R 55, one 75 s shrink, 10 %/s, visible from the start) and the modes' zone overrides
//! (`ZoneStartCloseTime` / `ZoneTimeToShrink`: Farm 30 / 30, Farm_2v2 5 / 5, Farm_Custom the scene's 0 / 75).
mod common;

use common::data;
use glam::Vec3;
use rusty1v1_sim::game::Phase;
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};

fn match_of(mode: &str, seed: u64, n: usize) -> (World, Vec<EntityId>) {
    let mut w = World::new(data(), mode, seed).expect("mode exists");
    let ps = (0..n).map(|_| w.add_player(&mut Vec::new())).collect();
    (w, ps)
}

fn idle(w: &mut World, ps: &[EntityId], n: usize) -> Vec<SimEvent> {
    let mut ev = Vec::new();
    for _ in 0..n {
        let inputs: Vec<PlayerInput> = ps
            .iter()
            .map(|&p| PlayerInput {
                player: p,
                yaw: w.avatars[p as usize].yaw,
                ..Default::default()
            })
            .collect();
        ev.extend(w.step(&inputs));
    }
    ev
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_map_and_its_zone() {
    let (mut w, ps) = match_of("Farm", 1, 2);
    assert_eq!(w.cfg.map.scene, "Maps/Farm");
    let def = w.cfg.map.zone.clone().expect("Farm has a zone");
    assert_eq!(
        (
            def.radius,
            def.time_until_closing_starts,
            def.time_to_shrink
        ),
        (55.0, 0.0, 75.0)
    );
    assert_eq!((def.tick_damage, def.shrink_percentage), (10.0, 0.0));
    assert!(def.is_zone_visible_on_start);
    assert!(!w.cfg.map.capsules.is_empty());
    // Start delay 1 s, then the zone starts with the mode's values.
    idle(&mut w, &ps, 21);
    assert!(matches!(
        w.game.as_ref().unwrap().phase,
        Phase::InProgress { .. }
    ));
    let z = w.zone.as_ref().unwrap();
    assert_eq!(
        (z.time_until_closing_starts, z.time_to_shrink),
        (30.0, 30.0)
    );
    // The players stand on the farm's ground inside its bounds (`Single` points 1 and 2).
    idle(&mut w, &ps, 40);
    let b = w.cfg.map.bounds;
    for &p in &ps {
        let a = &w.avatars[p as usize];
        assert!(a.grounded, "{:?}", a.pos);
        assert!(a.pos.x > b.min.x && a.pos.x < b.max.x && a.pos.z > b.min.z && a.pos.z < b.max.z);
    }
    for (mode, wait, shrink) in [("Farm_2v2", 5.0, 5.0), ("Farm_Custom", 0.0, 75.0)] {
        let n = if mode == "Farm_2v2" { 4 } else { 2 };
        let (mut w, ps) = match_of(mode, 1, n);
        idle(&mut w, &ps, 21);
        let z = w.zone.as_ref().unwrap();
        assert_eq!(
            (z.time_until_closing_starts, z.time_to_shrink),
            (wait, shrink),
            "{mode}"
        );
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn trees_are_solid() {
    // `SM_Env_Tree_Plum_01 (1)`: trunk capsule at (25.04, -32.52), r 0.28.
    let (mut w, ps) = match_of("Farm", 1, 2);
    idle(&mut w, &ps, 21);
    let p = ps[0];
    let trunk = Vec3::new(25.04, 0.0, -32.52);
    w.avatars[p as usize].pos = Vec3::new(21.0, 1.0, -32.52);
    idle(&mut w, &ps, 20);
    let walk = PlayerInput {
        player: p,
        yaw: -std::f32::consts::FRAC_PI_2,
        move_y: 1.0,
        ..Default::default()
    };
    // The body slides around the round trunk, never into it.
    let body = w.cfg.player.body.capsule.radius * w.cfg.player.body.root_scale;
    let mut closest = f32::MAX;
    for _ in 0..40 {
        let other = PlayerInput {
            player: ps[1],
            ..Default::default()
        };
        w.step(&[walk, other]);
        let a = &w.avatars[p as usize].pos;
        closest = closest.min(Vec3::new(a.x - trunk.x, 0.0, a.z - trunk.z).length());
    }
    assert!(w.avatars[p as usize].pos.x > trunk.x, "it got past");
    assert!(closest > 0.28 + body - 0.02, "into the tree: {closest}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn last_player_and_team_standing() {
    let (mut w, ps) = match_of("Farm", 3, 2);
    idle(&mut w, &ps, 30);
    let a = &mut w.avatars[ps[0] as usize];
    (a.alive, a.health) = (false, 0);
    w.remove_player(ps[0]);
    let ended = w.game.as_ref().unwrap().outcome.clone().expect("decided");
    assert_eq!((ended.winners, ended.tie), (vec![ps[1]], false));

    let (mut w, ps) = match_of("Farm_2v2", 3, 4);
    idle(&mut w, &ps, 30);
    let g = w.game.as_ref().unwrap();
    let team = g.team_of(ps[0]);
    let foes: Vec<EntityId> = ps
        .iter()
        .copied()
        .filter(|&p| g.team_of(p) != team)
        .collect();
    assert_eq!(foes.len(), 2);
    w.remove_player(foes[0]);
    assert!(w.game.as_ref().unwrap().outcome.is_none());
    w.remove_player(foes[1]);
    let o = w.game.as_ref().unwrap().outcome.clone().expect("decided");
    let mut mates: Vec<EntityId> = ps.iter().copied().filter(|p| !foes.contains(p)).collect();
    mates.sort_unstable();
    assert_eq!((o.winners, o.tie), (mates, false));
}

/// One seeded match per mode, played twice: players stand still until the zone has closed (Farm: 30 s
/// wait, 30 s shrink; the match times out at 90 s).
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn deterministic_matches() {
    for (mode, n) in [("Farm", 2), ("Farm_2v2", 4), ("Farm_Custom", 3)] {
        let play = || {
            let (mut w, ps) = match_of(mode, 42, n);
            let ev = idle(&mut w, &ps, 21 + 20 * 95);
            let storm = ev
                .iter()
                .filter(|e| {
                    matches!(
                        e,
                        SimEvent::Damaged {
                            cause: rusty1v1_sim::event::DamageCause::Storm,
                            ..
                        }
                    )
                })
                .count();
            (w.state_hash(), storm, w.game.as_ref().unwrap().decided())
        };
        let (a, b) = (play(), play());
        assert_eq!(a, b, "{mode}");
        assert!(
            a.1 > 0 && a.2,
            "{mode}: the zone hurt and the match ended: {a:?}"
        );
    }
}
