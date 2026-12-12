//! The Clash modes on their own maps (`docs/port/modes-clashmaps.md`): `1v1_Clash`, `1v1_Clash_Custom`,
//! `2v2_Clash`, `3v3_Clash`, `4v4_Clash`, `Clash_Custom` on Zombies, Clash_City and Clash_Western
//! (`ModeInfo._scenePool` Zombies:1, Clash_City:1, Clash_Western:1). The rounds are `clash.rs` (Box family,
//! Task 11, `crates/sim/tests/boxfight.rs`); here: the maps hold, walk, build and fight; each map's zone
//! in a round; the box clamp of the four non-custom modes; the kill scores of the two custom ones; one
//! deterministic match per mode.
mod common;
use common::*;
use glam::Vec3;
use rusty1v1_sim::clash::Stage;
use rusty1v1_sim::data::building::BuildingType;
use rusty1v1_sim::event::DamageCause;
use rusty1v1_sim::game::Phase;
use rusty1v1_sim::world::pick_scene;
use rusty1v1_sim::zone::Stage as ZoneStage;
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};

const DT: f32 = 0.05;
/// (mode, players in a full room).
const MODES: [(&str, usize); 6] = [
    ("1v1_Clash", 2),
    ("1v1_Clash_Custom", 2),
    ("2v2_Clash", 4),
    ("3v3_Clash", 6),
    ("4v4_Clash", 8),
    ("Clash_Custom", 8),
];
/// (scene, the `ZoneWall`'s `_radius`: `docs/map/modes.md` §5).
const SCENES: [(&str, f32); 3] = [
    ("Maps/Zombies", 40.0),
    ("Maps/1v1_Clash/Clash_City", 40.0),
    ("Maps/1v1_Clash/Clash_Western", 45.0),
];

/// The first seed whose scene pick is `scene`.
fn seed_for(mode: &str, scene: &str) -> u64 {
    let m = data().modes.mode(mode).unwrap();
    let name = scene.rsplit('/').next().unwrap();
    (0..256)
        .find(|&s| pick_scene(m, s) == name)
        .expect("picked")
}

fn idle(w: &World, p: EntityId) -> PlayerInput {
    let a = w.avatar(p).unwrap();
    PlayerInput {
        player: p,
        yaw: a.yaw,
        pitch: a.pitch,
        ..Default::default()
    }
}

/// A room of `n` players that starts when all are in (the lobby's `Room::expect_players`).
fn room(mode: &str, n: usize, seed: u64) -> (World, Vec<EntityId>) {
    let mut w = World::new(data(), mode, seed).unwrap();
    w.game.as_mut().unwrap().expected = n as u32;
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

fn stage(w: &World) -> Stage {
    w.clash.as_ref().unwrap().stage
}

fn decided(w: &World) -> bool {
    w.game.as_ref().unwrap().decided()
}

/// Steps until the first round is under way (the 7 s countdown over, players unfrozen).
fn start(w: &mut World, ps: &[EntityId]) -> Vec<SimEvent> {
    let mut ev = Vec::new();
    for _ in 0..400 {
        ev.extend(step_with(w, ps, None));
        if stage(w) == Stage::Playing {
            return ev;
        }
    }
    panic!("the round did not start");
}

/// `killer` shoots `victim`, put 3 m in front of it with 1 health left, until it dies.
fn kill(w: &mut World, ps: &[EntityId], killer: EntityId, victim: EntityId) -> Vec<SimEvent> {
    let k = w.avatar(killer).unwrap();
    let (at, yaw) = (k.pos, k.yaw);
    let ahead = Vec3::new(-yaw.sin(), 0.0, -yaw.cos());
    let v = &mut w.avatars[victim as usize];
    v.pos = at + ahead * 3.0;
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

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn clash_modes_play_rounds_on_their_three_maps() {
    for (mode, _) in MODES {
        let m = data().modes.mode(mode).unwrap();
        // `RE/modes/modes_decoded.csv`: the same rounds as Clash Box (`modes-box.md` §1).
        assert_eq!(
            (m.score_to_win, m.game_length, m.custom_game_start_delay),
            (2, 90, 7.0),
            "{mode}"
        );
        assert_eq!(m.zone_time_to_shrink, 20.0, "{mode}");
        // `IsBoxMode` 1 and `ShouldRaiseScoreOnDeath` 0, except in the two custom modes.
        let custom = mode.contains("Custom");
        assert_eq!(
            (m.is_box_mode, m.should_raise_score_on_death),
            (!custom, custom),
            "{mode}"
        );
        for (scene, r) in SCENES {
            let w = World::new(data(), mode, seed_for(mode, scene)).unwrap();
            assert_eq!(w.cfg.map.scene, scene);
            assert!(w.clash.is_some(), "{mode} {scene}");
            let z = w.zone.as_ref().unwrap();
            assert_eq!((z.stage, z.scale), (ZoneStage::Idle, r), "{mode} {scene}");
        }
    }
    // The Zombies scene's wall never closes by itself (`_timeUntilClosingStarts` Infinity): only Clash's
    // `SetStartCloseTime(GameLength)` makes it.
    let w = World::new(data(), "1v1_Clash", seed_for("1v1_Clash", "Maps/Zombies")).unwrap();
    assert!(w
        .cfg
        .map
        .zone
        .as_ref()
        .unwrap()
        .time_until_closing_starts
        .is_infinite());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn every_clash_map_holds_its_players_at_their_spawns() {
    for (mode, n) in MODES {
        for (scene, _) in SCENES {
            let (mut w, ps) = room(mode, n, seed_for(mode, scene));
            let ev = start(&mut w, &ps);
            assert!(
                !ev.iter()
                    .any(|e| matches!(e, SimEvent::LeftBoundaries { .. })),
                "{mode} {scene}"
            );
            for &p in &ps {
                let a = w.avatar(p).unwrap();
                assert!(a.alive && a.grounded, "{mode} {scene}: {p} at {}", a.pos);
                assert!(
                    a.pos.y < a.spawn.y && a.spawn.y - a.pos.y < 6.0,
                    "{mode} {scene}"
                );
                for &q in ps.iter().filter(|&&q| q > p) {
                    let d = a.pos.distance(w.avatar(q).unwrap().pos);
                    assert!(d > 1.0, "{mode} {scene}: {p} and {q} share a spawn");
                }
            }
            // The two sides start apart (team groups `Team1` / `Team2`, or the two single points).
            let (a, b) = (
                w.avatar(ps[0]).unwrap(),
                w.avatar(enemies(&w, &ps, ps[0])[0]).unwrap(),
            );
            assert!(a.pos.distance(b.pos) > 15.0, "{mode} {scene}");
        }
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn players_walk_build_and_fight_on_every_clash_map() {
    for (scene, _) in SCENES {
        let (mut w, ps) = room("1v1_Clash", 2, seed_for("1v1_Clash", scene));
        start(&mut w, &ps);
        // Walk 2 s towards the other player.
        let from = w.avatar(ps[0]).unwrap().pos;
        let to = w.avatar(ps[1]).unwrap().pos;
        for _ in 0..40 {
            let walk = PlayerInput {
                move_y: 1.0,
                ..aim_input(&w, ps[0], to)
            };
            step_with(&mut w, &ps, Some(walk));
        }
        let walked = w.avatar(ps[0]).unwrap().pos.distance(from);
        assert!(walked > 8.0, "{scene}: {walked}");
        // A wall in front.
        let wall = PlayerInput {
            build: Some(BuildingType::Wall),
            place: true,
            pitch: 0.0,
            ..idle(&w, ps[0])
        };
        let ev = step_with(&mut w, &ps, Some(wall));
        assert!(
            ev.iter()
                .any(|e| matches!(e, SimEvent::PieceBuilt { creator, .. } if *creator == ps[0])),
            "{scene}: {ev:?}"
        );
        // Turn away from the wall and shoot the other player: the round point and its reset.
        let a = &mut w.avatars[ps[0] as usize];
        a.yaw += std::f32::consts::PI;
        let mut ev = kill(&mut w, &ps, ps[0], ps[1]);
        assert!(matches!(stage(&w), Stage::Over { .. }), "{scene}");
        assert_eq!(w.game.as_ref().unwrap().score_of(ps[0]), 1, "{scene}");
        ev.extend(steps(&mut w, &ps, 61));
        assert!(
            ev.iter()
                .any(|e| matches!(e, SimEvent::PieceRemoved { .. })),
            "{scene}: builds go at the reset"
        );
        assert_eq!(w.clash.as_ref().unwrap().round, 2, "{scene}");
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn each_clash_maps_zone_waits_the_round_then_closes_in_20_s() {
    for (scene, r) in SCENES {
        let (mut w, ps) = room("1v1_Clash", 2, seed_for("1v1_Clash", scene));
        start(&mut w, &ps);
        let z = w.zone.as_ref().unwrap();
        // `StartRound`: `SetStartCloseTime(GameLength)`; the mode's `ZoneTimeToShrink` 20 s.
        assert_eq!(
            (z.stage, z.time_until_closing_starts, z.time_to_shrink),
            (ZoneStage::WaitingToShrink, 90.0, 20.0),
            "{scene}"
        );
        // Keep both players on the zone's centre so the round runs on.
        let c = z.center;
        let camp = |w: &mut World| {
            for (i, &p) in ps.iter().enumerate() {
                let a = &mut w.avatars[p as usize];
                a.pos = Vec3::new(c.x + i as f32 * 0.2, c.y + 20.0, c.z);
                a.vel = Vec3::ZERO;
            }
        };
        // Seconds since the round started.
        let mut t = 0.0;
        let mut at = |w: &mut World, secs: f32| {
            while t < secs - 1e-3 {
                camp(w);
                step_with(w, &ps, None);
                t += DT;
            }
            w.zone.as_ref().unwrap().scale
        };
        assert_eq!(at(&mut w, 89.0), r, "{scene}");
        let half = at(&mut w, 100.0);
        assert!((half - r / 2.0).abs() < r * 0.03, "{scene}: {half}");
        let end = at(&mut w, 110.5);
        assert!(end < 0.01, "{scene}: {end}");
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_box_clamp_holds_clash_players_inside_the_zombies_fence() {
    // `IsBoxMode` 1 (`1v1_Clash`): `PlayerBoundaries` holds a player at the Zombies `Map`'s `_mapMinX` -22;
    // the fences are on layer Plane (remote players only), so `1v1_Clash_Custom` (`IsBoxMode` 0) walks
    // through them.
    for (mode, held) in [("1v1_Clash", true), ("1v1_Clash_Custom", false)] {
        let (mut w, ps) = room(mode, 2, seed_for(mode, "Maps/Zombies"));
        start(&mut w, &ps);
        let mut ev = Vec::new();
        let mut min_x = f32::MAX;
        for _ in 0..120 {
            let walk = PlayerInput {
                move_y: 1.0,
                yaw: std::f32::consts::FRAC_PI_2, // facing -X
                ..idle(&w, ps[0])
            };
            ev.extend(step_with(&mut w, &ps, Some(walk)));
            min_x = min_x.min(w.avatar(ps[0]).unwrap().pos.x);
        }
        if held {
            assert!((min_x + 22.0).abs() < 1e-3, "{mode}: {min_x}");
        } else {
            assert!(min_x < -23.0, "{mode}: {min_x}");
        }
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_custom_clash_modes_also_score_kills() {
    // `1v1_Clash`: only the round point (1); the match goes on to round 2.
    let (mut w, ps) = room("1v1_Clash", 2, 4);
    start(&mut w, &ps);
    kill(&mut w, &ps, ps[0], ps[1]);
    assert_eq!(w.game.as_ref().unwrap().score_of(ps[0]), 1);
    assert!(!decided(&w));
    // `1v1_Clash_Custom` (`ShouldRaiseScoreOnDeath` 1): the kill (+1, `UpdateScoreOnPlayerDeath`) and the
    // round (+1, `EndRound`) reach `ScoreToWin` 2 in the first round.
    let (mut w, ps) = room("1v1_Clash_Custom", 2, 4);
    start(&mut w, &ps);
    let mut ev = kill(&mut w, &ps, ps[0], ps[1]);
    assert_eq!(w.game.as_ref().unwrap().score_of(ps[0]), 2);
    assert!(decided(&w));
    ev.extend(steps(&mut w, &ps, 101));
    assert_eq!(ended(&ev), Some((vec![ps[0]], false, false)));
    assert_eq!(w.game.as_ref().unwrap().phase, Phase::Ended);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_custom_clash_death_without_a_killer_scores_the_first_player_left() {
    // `Clash_Custom` 2v2: a fall death has no killer, so the point goes to the first controller
    // (`GameScoreManager.cs:129-147`), the lowest id alive (inferred): player 0's team.
    let (mut w, ps) = room("Clash_Custom", 4, 4);
    start(&mut w, &ps);
    let g = w.game.as_ref().unwrap();
    let victim = *enemies(&w, &ps, ps[0]).last().unwrap();
    let (t0, tv) = (g.team_of(ps[0]).unwrap(), g.team_of(victim).unwrap());
    let a = &mut w.avatars[victim as usize];
    (a.health, a.armor, a.immune_ticks) = (1, 0, 0);
    a.pos.y += 30.0;
    let mut ev = Vec::new();
    for _ in 0..100 {
        ev.extend(step_with(&mut w, &ps, None));
        if !w.avatar(victim).unwrap().alive {
            break;
        }
    }
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Killed { victim: v, killer: None, cause: DamageCause::Fall, .. } if *v == victim
    )));
    let g = w.game.as_ref().unwrap();
    assert_eq!(g.team_scores[t0 as usize], 1);
    assert_eq!(g.team_scores[tv as usize], 0);
    assert_eq!(g.score_of(ps[0]), 1);
    assert_eq!(
        stage(&w),
        Stage::Playing,
        "the victim's mate is still alive"
    );
}

/// Plays `mode` with `n` players: player 0's side kills everyone else each round, and returns the final
/// hash, the outcome and the rounds played.
fn play(mode: &str, n: usize, seed: u64) -> (u64, (Vec<EntityId>, bool, bool), u32) {
    let (mut w, ps) = room(mode, n, seed);
    let mut ev = start(&mut w, &ps);
    let a = ps[0];
    for _ in 0..3 {
        for f in enemies(&w, &ps, a) {
            if decided(&w) {
                break;
            }
            if w.avatar(f).unwrap().alive {
                ev.extend(kill(&mut w, &ps, a, f));
            }
        }
        if decided(&w) {
            break;
        }
        // Through the reset (3 s) and the start delay (7 s).
        ev.extend(steps(&mut w, &ps, 60 + 140));
    }
    ev.extend(steps(&mut w, &ps, 101));
    assert_eq!(w.game.as_ref().unwrap().phase, Phase::Ended, "{mode}");
    let rounds = w.clash.as_ref().unwrap().round;
    (w.state_hash(), ended(&ev).expect("the match ended"), rounds)
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn every_clash_mode_plays_to_a_winner_deterministically() {
    // Each mode on one of the three maps, so every map plays a whole match.
    for ((mode, n), scene, rounds) in [
        (MODES[0], "Maps/Zombies", 2),
        (MODES[1], "Maps/1v1_Clash/Clash_City", 1),
        (MODES[2], "Maps/1v1_Clash/Clash_Western", 2),
        (MODES[3], "Maps/1v1_Clash/Clash_City", 2),
        (MODES[4], "Maps/Zombies", 2),
        (MODES[5], "Maps/1v1_Clash/Clash_Western", 1),
    ] {
        let seed = seed_for(mode, scene);
        let (h1, (winners, tie, timed_out), r) = play(mode, n, seed);
        let (h2, ..) = play(mode, n, seed);
        assert_eq!(h1, h2, "{mode}: same inputs, same state");
        assert!(!tie && !timed_out, "{mode}");
        assert_eq!(r, rounds, "{mode}");
        let team = if n > 2 { n / 2 } else { 1 };
        assert!(winners.contains(&0), "{mode}: {winners:?}");
        assert_eq!(winners.len(), team, "{mode}: {winners:?}");
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_clash_round_on_zombies_is_ended_by_its_zone() {
    // Both idle at their spawns, 17.4 m (player 0 at `point1`) and 17.8 m (player 1 at `point2`) from the
    // Zombies wall's centre (2.3, 1.7): the wall passes player 1 first (~101 s into the round) and the storm
    // kills it ten 10 % ticks later; the round goes to player 0, whose own storm stops with the round
    // (`StopZoneShrinking`), and round 2 follows.
    let (mut w, ps) = room("1v1_Clash", 2, seed_for("1v1_Clash", "Maps/Zombies"));
    start(&mut w, &ps);
    let ev = steps(&mut w, &ps, (125.0 / DT) as usize);
    let storm: Vec<EntityId> = ev
        .iter()
        .filter_map(|e| match e {
            SimEvent::Killed {
                victim,
                cause: DamageCause::Storm,
                ..
            } => Some(*victim),
            _ => None,
        })
        .collect();
    assert_eq!(storm, [ps[1]]);
    let c = w.clash.as_ref().unwrap();
    assert_eq!((c.round, &c.results[..]), (2, &[Some(ps[0])][..]));
}

/// Clash_City's scene buildings (`BuildingNetworkController._sceneBuildings`, `docs/map/building.md` §3.3):
/// pieces with their serialized health that shots break, gone with their colliders; the round reset
/// (`KillAllBuildings(shouldKillSceneBuildings: false)`, `ClashModeManager.cs:146`) leaves them as they are,
/// the broken one broken.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_clash_city_scene_wall_is_shot_down_and_stays_down_across_rounds() {
    let scene = "Maps/1v1_Clash/Clash_City";
    let (mut w, ps) = room("1v1_Clash", 2, seed_for("1v1_Clash", scene));
    let builds = w.cfg.map.scene_builds.clone();
    assert_eq!(builds.len(), 72, "24 floors, 48 walls");
    assert_eq!(w.pieces.values().filter(|p| p.is_scene()).count(), 72);
    start(&mut w, &ps);
    // A plain 150-health wall (not a prop).
    let i = builds
        .iter()
        .position(|b| b.kind == BuildingType::Wall && !b.is_prop && b.max_health == 150)
        .unwrap();
    let (b, id) = (&builds[i], i as u32);
    assert_eq!(w.pieces[&id].health, 150);
    let centre = {
        let (lo, hi) = w.piece_shape(id).unwrap().aabb;
        (lo + hi) / 2.0
    };
    let normal = b.rotation * Vec3::Z;
    let mut ev = Vec::new();
    'sides: for side in [1.0, -1.0] {
        for _ in 0..120 {
            if !w.pieces.contains_key(&id) {
                break 'sides;
            }
            let a = &mut w.avatars[ps[0] as usize];
            (a.pos, a.vel, a.immune_ticks) =
                (centre + normal * side * 4.0 - Vec3::Y, Vec3::ZERO, 99);
            let fire = PlayerInput {
                fire: true,
                slot: Some(1),
                ..aim_input(&w, ps[0], centre)
            };
            ev.extend(step_with(&mut w, &ps, Some(fire)));
        }
    }
    assert!(!w.pieces.contains_key(&id), "the wall broke");
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::PieceDamaged { piece, attacker, .. } if *piece == id && *attacker == ps[0]
    )));
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::PieceRemoved { piece, .. } if *piece == id)));
    assert!(w.piece_shape(id).is_none(), "its colliders went with it");
    let left = w.pieces.values().filter(|p| p.is_scene()).count();
    // The round: a kill, the reset.
    let a = &mut w.avatars[ps[0] as usize];
    a.immune_ticks = 0;
    kill(&mut w, &ps, ps[0], ps[1]);
    steps(&mut w, &ps, 61);
    assert_eq!(w.clash.as_ref().unwrap().round, 2);
    assert!(!w.pieces.contains_key(&id), "still broken in round 2");
    assert_eq!(w.pieces.values().filter(|p| p.is_scene()).count(), left);
}
