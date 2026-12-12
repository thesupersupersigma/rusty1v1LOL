//! The Box family (`docs/port/modes-box.md`): the BoxFight modes on the box maps and the Clash Box
//! rounds (`rusty1v1_sim::clash`). Rules tests, then one deterministic match per mode.
mod common;
use common::*;
use glam::Vec3;
use rusty1v1_sim::clash::{self, Stage};
use rusty1v1_sim::data::building::BuildingType;
use rusty1v1_sim::data::combat::WeaponType;
use rusty1v1_sim::game::Phase;
use rusty1v1_sim::zone::Stage as ZoneStage;
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};

const BOX_MODES: [&str; 7] = [
    "BoxFight_1v1",
    "BoxFight_1v1_Competitive",
    "BoxFight_Big",
    "BoxFight_Big_Custom",
    "BoxFight_Custom",
    "BoxFight_Teams_2v2",
    "MiniBoxFight_Custom",
];
const CLASH_MODES: [&str; 4] = [
    "1v1_Clash_Box",
    "2v2_Clash_Box",
    "3v3_Clash_Box",
    "4v4_Clash_Box",
];

fn idle(w: &World, p: EntityId) -> PlayerInput {
    let a = w.avatar(p).unwrap();
    PlayerInput {
        player: p,
        yaw: a.yaw,
        pitch: a.pitch,
        ..Default::default()
    }
}

/// A room of `n` players.
fn room(mode: &str, n: usize, seed: u64) -> (World, Vec<EntityId>) {
    let mut w = World::new(data(), mode, seed).unwrap();
    let mut ev = Vec::new();
    let ps = (0..n).map(|_| w.add_player(&mut ev)).collect();
    (w, ps)
}

/// One step, `p` doing `input`, everyone else idle.
fn step_with(w: &mut World, ps: &[EntityId], input: Option<PlayerInput>) -> Vec<SimEvent> {
    let inputs: Vec<PlayerInput> = ps
        .iter()
        .map(|&q| match input {
            Some(i) if i.player == q => i,
            _ => idle(w, q),
        })
        .collect();
    w.step(&inputs)
}

fn steps(w: &mut World, ps: &[EntityId], n: usize) -> Vec<SimEvent> {
    (0..n).flat_map(|_| step_with(w, ps, None)).collect()
}

fn phase(w: &World) -> Phase {
    w.game.as_ref().unwrap().phase
}

/// Steps until the match is in progress (and, in Clash, the first round has started).
fn start(w: &mut World, ps: &[EntityId]) -> Vec<SimEvent> {
    let mut ev = Vec::new();
    for _ in 0..400 {
        ev.extend(step_with(w, ps, None));
        if matches!(phase(w), Phase::InProgress { .. }) {
            return ev;
        }
    }
    panic!("the match did not start");
}

/// `killer` shoots `victim` (put 4 m in front of it, with 1 health left) until it dies.
fn kill(w: &mut World, ps: &[EntityId], killer: EntityId, victim: EntityId) -> Vec<SimEvent> {
    let at = w.avatar(killer).unwrap().pos;
    let centre = (w.cfg.map.bounds.min + w.cfg.map.bounds.max) / 2.0;
    let toward = Vec3::new(centre.x - at.x, 0.0, centre.z - at.z).normalize_or(Vec3::X);
    let v = &mut w.avatars[victim as usize];
    v.pos = at + toward * 4.0;
    v.vel = Vec3::ZERO;
    let mut ev = step_with(
        w,
        ps,
        Some(PlayerInput {
            slot: Some(1),
            ..idle(w, killer)
        }),
    );
    for _ in 0..400 {
        let v = &mut w.avatars[victim as usize];
        (v.health, v.armor, v.immune_ticks) = (1, 0, 0);
        let target = v.pos + Vec3::Y;
        let fire = PlayerInput {
            fire: true,
            ..aim_input(w, killer, target)
        };
        let step = step_with(w, ps, Some(fire));
        let died = step
            .iter()
            .any(|e| matches!(e, SimEvent::Killed { victim: d, .. } if *d == victim));
        ev.extend(step);
        if died {
            return ev;
        }
    }
    panic!("{killer} did not kill {victim}");
}

fn ended(ev: &[SimEvent]) -> Option<(Vec<EntityId>, bool, bool)> {
    ev.iter().find_map(|e| match e {
        SimEvent::RoundEnded {
            winners,
            tie,
            timed_out,
            ..
        } => Some((winners.clone(), *tie, *timed_out)),
        _ => None,
    })
}

fn team(w: &World, p: EntityId) -> Option<u8> {
    w.game.as_ref().unwrap().team_of(p)
}

fn enemies(w: &World, ps: &[EntityId], p: EntityId) -> Vec<EntityId> {
    ps.iter()
        .copied()
        .filter(|&q| q != p && (team(w, q).is_none() || team(w, q) != team(w, p)))
        .collect()
}

fn clash_stage(w: &World) -> Stage {
    w.clash.as_ref().unwrap().stage
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn every_box_mode_is_on_its_box_map() {
    for (mode, scene) in [
        ("BoxFight_1v1", "BoxFight"),
        ("BoxFight_1v1_Competitive", "BoxFight"),
        ("MiniBoxFight_Custom", "BoxFight"),
        ("1v1_Clash_Box", "BoxFight"),
        ("BoxFight_Custom", "BoxFight_Teams"),
        ("BoxFight_Teams_2v2", "BoxFight_Teams"),
        ("2v2_Clash_Box", "BoxFight_Teams"),
        ("BoxFight_Big", "BoxFight_Big"),
        ("BoxFight_Big_Custom", "BoxFight_Big"),
        ("3v3_Clash_Box", "BoxFight_Big"),
        ("4v4_Clash_Box", "BoxFight_Big"),
    ] {
        let w = World::new(data(), mode, 1).unwrap();
        assert_eq!(w.cfg.map.scene, format!("Maps/{scene}"), "{mode}");
        // Only the ground stops a player: the `Plane` walls collide with remote players only and
        // the `NonBuildable` ones not with `OurPlayer` (the layer matrix).
        assert_eq!(w.cfg.static_solids.len(), 1, "{mode}");
        assert!(w.zone.is_some(), "{mode}: the scene's ZoneWall");
        assert_eq!(w.clash.is_some(), CLASH_MODES.contains(&mode), "{mode}");
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_box_clamp_holds_players_in_box_modes_only() {
    // BoxFight_1v1 (`IsBoxMode`): held at the map's X bound (57.6).
    let (mut w, ps) = room("BoxFight_1v1", 2, 3);
    start(&mut w, &ps);
    let walk = |w: &World| PlayerInput {
        move_y: 1.0,
        yaw: -std::f32::consts::FRAC_PI_2, // facing +X
        ..idle(w, ps[1])
    };
    for _ in 0..200 {
        let i = walk(&w);
        step_with(&mut w, &ps, Some(i));
    }
    let x = w.avatar(ps[1]).unwrap().pos.x;
    assert!((x - 57.6).abs() < 1e-3, "{x}");
    // The scene's Z bounds are its X bounds (`_mapMinZ` 37.4, `_mapMaxZ` 57.6), but the box is Unity
    // z 37..53: towards Unity +z (our -Z) the clamp lets a player through the visual wall and off the
    // ground (it ends at 56.7), and below the map's floor back to the spawn.
    let mut ev = Vec::new();
    for _ in 0..200 {
        let i = PlayerInput {
            move_y: 1.0,
            yaw: 0.0, // facing -Z
            ..idle(&w, ps[0])
        };
        ev.extend(step_with(&mut w, &ps, Some(i)));
    }
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::LeftBoundaries { player, .. } if *player == ps[0])));
    // MiniBoxFight_Custom (same scene, `IsBoxMode` 0): through the visual walls and off the ground,
    // then back to the spawn below the map's floor (`PlayerBoundaries`).
    let (mut w, ps) = room("MiniBoxFight_Custom", 2, 3);
    start(&mut w, &ps);
    let mut ev = Vec::new();
    for _ in 0..200 {
        let i = walk(&w);
        ev.extend(step_with(&mut w, &ps, Some(i)));
    }
    assert!(
        ev.iter()
            .any(|e| matches!(e, SimEvent::LeftBoundaries { player, .. } if *player == ps[1])),
        "walked off the box"
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn box_fights_have_no_sniper() {
    let sniper = |w: &World, p: EntityId| {
        w.avatar(p)
            .unwrap()
            .weapons
            .iter()
            .any(|s| w.cfg.kit[s.def].weapon_type == WeaponType::SniperRifle)
    };
    for mode in BOX_MODES {
        let (mut w, ps) = room(mode, 2, 1);
        steps(&mut w, &ps, 1);
        // The sniper stays in its slot (the HUD hides it, `HudManager.cs:243`), but its key (slot 4)
        // does nothing (`WeaponsController.cs:1558`).
        let held = w.avatar(ps[0]).unwrap().slot;
        let i = PlayerInput {
            slot: Some(3),
            ..idle(&w, ps[0])
        };
        step_with(&mut w, &ps, Some(i));
        assert_eq!(w.avatar(ps[0]).unwrap().slot, held, "{mode}");
    }
    let (mut w, ps) = room("1v1_Clash_Box", 2, 1);
    steps(&mut w, &ps, 1);
    assert!(sniper(&w, ps[0]), "AllowSniper is on in Clash Box");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_box_zone_closes_on_the_corners_before_the_time_out() {
    // BoxFight's ZoneWall runs from `GameStarted` with the scene's values (not a zone mode): no wait,
    // one 120 s shrink from R 40 at 10 % a second; the 90 s match times out first, but the corner
    // (min X, max Z: 14.7 m from the centre) is outside after ~77 s.
    let (mut w, ps) = room("BoxFight_1v1", 2, 5);
    start(&mut w, &ps);
    let b = w.cfg.map.bounds;
    let y = w.avatar(ps[0]).unwrap().pos.y;
    w.avatars[ps[0] as usize].pos = Vec3::new(b.min.x, y, b.max.z);
    let z = w.zone.as_ref().unwrap();
    assert_eq!(
        (z.stage, z.time_to_shrink),
        (ZoneStage::WaitingToShrink, 120.0)
    );
    let ev = steps(&mut w, &ps, 1800);
    let storm: Vec<i32> = ev
        .iter()
        .filter_map(|e| match e {
            SimEvent::Damaged {
                victim,
                cause: rusty1v1_sim::event::DamageCause::Storm,
                health_lost,
                ..
            } if *victim == ps[0] => Some(*health_lost),
            _ => None,
        })
        .collect();
    assert!((9..=13).contains(&storm.len()), "{storm:?}");
    assert!(storm.iter().all(|&d| d == 10));
    // The storm pierces armor: ten 10 % ticks kill the cornered player just before the time-out.
    assert_eq!(ended(&ev), Some((vec![ps[1]], false, false)));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn clash_rounds_reset_and_the_second_round_point_wins() {
    let (mut w, ps) = room("1v1_Clash_Box", 2, 7);
    let (a, b) = (ps[0], ps[1]);
    assert!(matches!(phase(&w), Phase::Starting { ticks: 140 }), "7 s");
    // Frozen through the countdown although Clash lets players move while waiting.
    let spawn = w.avatar(a).unwrap().pos;
    for _ in 0..100 {
        let i = PlayerInput {
            move_y: 1.0,
            build: Some(BuildingType::Wall),
            place: true,
            ..idle(&w, a)
        };
        step_with(&mut w, &ps, Some(i));
    }
    let now = w.avatar(a).unwrap().pos;
    assert_eq!((now.x, now.z), (spawn.x, spawn.z));
    assert!(w.pieces.is_empty());
    start(&mut w, &ps);
    assert_eq!(clash_stage(&w), Stage::Playing);
    let z = w.zone.as_ref().unwrap();
    assert_eq!(
        (z.time_until_closing_starts, z.time_to_shrink),
        (90.0, 20.0)
    );
    assert_eq!(w.avatar(a).unwrap().immune_ticks, 20, "1 s");
    // A builds, then kills B: A's point, the zone stops, 3 s to the reset.
    let i = PlayerInput {
        build: Some(BuildingType::Floor),
        place: true,
        ..idle(&w, a)
    };
    step_with(&mut w, &ps, Some(i));
    assert!(!w.pieces.is_empty());
    let ev = kill(&mut w, &ps, a, b);
    assert_eq!(ended(&ev), None);
    let g = w.game.as_ref().unwrap();
    assert_eq!((g.score_of(a), g.score_of(b)), (1, 0), "kills do not score");
    assert_eq!(clash_stage(&w), Stage::Over { ticks: 60 });
    assert_eq!(w.zone.as_ref().unwrap().stage, ZoneStage::Idle);
    let ev = steps(&mut w, &ps, 60);
    let c = w.clash.as_ref().unwrap();
    assert_eq!((c.round, c.results.clone()), (2, vec![Some(a)]));
    assert_eq!(c.stage, Stage::Waiting { ticks: Some(140) });
    assert!(w.pieces.is_empty());
    assert!(ps.iter().all(|&p| w.avatar(p).unwrap().alive));
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::Respawned { player, .. } if *player == b)));
    // `SpawnPoints[(PlayerId + Round) % 2]` with actor numbers 1, 2 and Round 1.
    let single = &w.cfg.map.spawns.single;
    assert_eq!(w.avatar(a).unwrap().pos, single[0].position);
    assert_eq!(w.avatar(b).unwrap().pos, single[1].position);
    assert!(clash::frozen(&w, a));
    steps(&mut w, &ps, 140);
    assert_eq!(clash_stage(&w), Stage::Playing);
    assert!(matches!(phase(&w), Phase::InProgress { ticks: Some(1800) }));
    let ev = kill(&mut w, &ps, a, b);
    assert_eq!(ended(&ev), Some((vec![a], false, false)));
    // No win/defeat transition in Clash: the result screen after `DelayBeforeResultScreenDisplay` (5 s).
    assert_eq!(phase(&w), Phase::Ending { ticks: 100 });
    assert_eq!(w.clash.as_ref().unwrap().results, [Some(a), Some(a)]);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn clash_zone_closes_after_the_game_length_and_a_double_death_scores_nobody() {
    // Both stand where the closing wall reaches them on the same tick: both die to the storm, nobody
    // survives, nobody scores, round 2 comes all the same.
    let (mut w, ps) = room("1v1_Clash_Box", 2, 9);
    start(&mut w, &ps);
    let c = w.zone.as_ref().unwrap().center;
    let y = w.avatar(ps[0]).unwrap().pos.y;
    w.avatars[ps[0] as usize].pos = Vec3::new(c.x - 9.0, y, c.z);
    w.avatars[ps[1] as usize].pos = Vec3::new(c.x + 9.0, y, c.z);
    let mut ev = Vec::new();
    for _ in 0..3000 {
        ev.extend(steps(&mut w, &ps, 1));
        if w.clash.as_ref().unwrap().round == 2 {
            break;
        }
    }
    let first_storm = ev.iter().position(|e| {
        matches!(
            e,
            SimEvent::Damaged {
                cause: rusty1v1_sim::event::DamageCause::Storm,
                ..
            }
        )
    });
    // Not before the 90 s wait plus most of the 20 s shrink (the wall passes 9.3 m at ~15 s).
    assert!(first_storm.is_some());
    let c = w.clash.as_ref().unwrap();
    assert_eq!((c.round, c.results.clone()), (2, vec![None]));
    let g = w.game.as_ref().unwrap();
    assert_eq!(g.scores.iter().map(|s| s.1).sum::<i32>(), 0);
    assert_eq!(w.zone.as_ref().unwrap().stage, ZoneStage::Idle);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn clash_teams_swap_spawn_groups_each_reset_after_the_first() {
    let (mut w, ps) = room("2v2_Clash_Box", 4, 11);
    start(&mut w, &ps);
    let groups = w.cfg.map.spawns.teams.clone();
    let group_of = |w: &World, p: EntityId| {
        let pos = w.avatar(p).unwrap().pos;
        groups.iter().position(|g| {
            g.points
                .iter()
                .any(|s| (s.position.x, s.position.z) == (pos.x, pos.z))
        })
    };
    let a = ps[0];
    let ta = team(&w, a).unwrap() as usize;
    assert_eq!(group_of(&w, a), Some(ta));
    for round in 1..=2u32 {
        let foes = enemies(&w, &ps, a);
        for f in foes {
            kill(&mut w, &ps, a, f);
        }
        let g = w.game.as_ref().unwrap();
        assert_eq!(
            g.team_scores[ta], round as i32,
            "the team scores, once per round"
        );
        if round == 2 {
            assert!(g.decided());
            break;
        }
        steps(&mut w, &ps, 60 + 140);
        // Reset after round 1: offset Round - 1 = 0, the same groups.
        assert_eq!(group_of(&w, a), Some(ta));
    }
}

/// Plays `mode` with `n` players: player 0's side kills everyone else (in Clash, twice), and
/// returns the final hash and the outcome.
fn play(mode: &str, n: usize, seed: u64) -> (u64, (Vec<EntityId>, bool, bool)) {
    let (mut w, ps) = room(mode, n, seed);
    let mut ev = start(&mut w, &ps);
    let a = ps[0];
    for _ in 0..3 {
        for f in enemies(&w, &ps, a) {
            if w.game.as_ref().unwrap().decided() {
                break;
            }
            if w.avatar(f).unwrap().alive {
                ev.extend(kill(&mut w, &ps, a, f));
            }
        }
        if w.game.as_ref().unwrap().decided() {
            break;
        }
        // Clash: through the reset and the start delay.
        ev.extend(steps(&mut w, &ps, 60 + 140));
    }
    ev.extend(steps(&mut w, &ps, 150));
    assert_eq!(phase(&w), Phase::Ended, "{mode}");
    (w.state_hash(), ended(&ev).expect("the match ended"))
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn every_box_mode_plays_to_a_winner_deterministically() {
    for (mode, n) in [
        ("BoxFight_1v1", 2),
        ("BoxFight_1v1_Competitive", 2),
        ("BoxFight_Big", 8),
        ("BoxFight_Big_Custom", 5),
        ("BoxFight_Custom", 3),
        ("BoxFight_Teams_2v2", 4),
        ("MiniBoxFight_Custom", 4),
        ("1v1_Clash_Box", 2),
        ("2v2_Clash_Box", 4),
        ("3v3_Clash_Box", 6),
        ("4v4_Clash_Box", 8),
    ] {
        let (h1, (winners, tie, timed_out)) = play(mode, n, 21);
        let (h2, _) = play(mode, n, 21);
        assert_eq!(h1, h2, "{mode}: same inputs, same state");
        assert!(!tie && !timed_out, "{mode}");
        assert!(winners.contains(&0), "{mode}: {winners:?}");
        let w = World::new(data(), mode, 21).unwrap();
        let team_size = if w.cfg.mode.is_teams && w.cfg.mode.number_of_teams == 2 {
            n / 2
        } else {
            1
        };
        assert_eq!(winners.len(), team_size, "{mode}: {winners:?}");
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn walls_against_the_box_walls() {
    // The `NonBuildable` boxes (`BoxOutside`, the same volumes as the `Plane` walls) refuse a piece whose
    // slot is within `non_buildable_overlap_radius` of them (`BuildingManager.IsOk`).
    let (mut w, ps) = room("BoxFight_1v1", 2, 3);
    start(&mut w, &ps);
    let y = w.avatar(ps[0]).unwrap().pos.y;
    let mut at = |x: f32| {
        let a = &mut w.avatars[ps[0] as usize];
        a.pos = Vec3::new(x, y, -45.0);
        (a.yaw, a.pitch) = (-std::f32::consts::FRAC_PI_2, 0.0);
        let p = w.placement(ps[0], BuildingType::Wall).unwrap();
        (p.pos.x, p.reject)
    };
    let edge = at(56.0);
    let inside = at(50.0);
    assert_eq!(
        edge.1,
        Some(rusty1v1_sim::event::BuildReject::NonBuildable),
        "{edge:?}"
    );
    assert_eq!(inside.1, None, "{inside:?}");
}
