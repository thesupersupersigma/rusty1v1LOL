//! LOL Ball (`sim::ball`, `docs/port/modes-ball.md`): the field ball, pick-up, the throw, goals, the round
//! reset and the match end, played through `World` on LOLBall_Arena; the scenario runs twice for the same
//! `state_hash`. Rules: `ignored/decompiled/1v1/Justplay/Gameplay/LOLBall/*.cs`.
mod common;
use common::*;
use glam::Vec3;
use rusty1v1_sim::ball::{self, Ball};
use rusty1v1_sim::data::building::BuildingType;
use rusty1v1_sim::game::Phase;
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};

/// Goal `g`'s hoop centre (`LOLBallGoal[ (1)]/BallColliders`, z mirrored).
const HOOP: [Vec3; 2] = [
    Vec3::new(75.0, 26.83, -104.87),
    Vec3::new(75.0, 26.83, -15.13),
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

fn step(w: &mut World, players: &[EntityId], cmd: Option<PlayerInput>) -> Vec<SimEvent> {
    let inputs: Vec<PlayerInput> = players
        .iter()
        .map(|&p| match cmd {
            Some(c) if c.player == p => c,
            _ => idle(w, p),
        })
        .collect();
    w.step(&inputs)
}

fn steps(w: &mut World, players: &[EntityId], n: usize) -> Vec<SimEvent> {
    (0..n).flat_map(|_| step(w, players, None)).collect()
}

fn started(mode: &str, n: usize, seed: u64) -> (World, Vec<EntityId>, Vec<SimEvent>) {
    let mut w = World::new(data(), mode, seed).unwrap();
    w.game.as_mut().unwrap().expected = n as u32;
    let mut ev = Vec::new();
    let players: Vec<EntityId> = (0..n).map(|_| w.add_player(&mut ev)).collect();
    for _ in 0..200 {
        ev.extend(step(&mut w, &players, None));
        if matches!(w.game.as_ref().unwrap().phase, Phase::InProgress { .. }) {
            return (w, players, ev);
        }
    }
    panic!("{mode} never started");
}

fn b(w: &World) -> &Ball {
    w.ball.as_ref().unwrap().ball.as_ref().unwrap()
}

fn bm(w: &mut World) -> &mut Ball {
    w.ball.as_mut().unwrap().ball.as_mut().unwrap()
}

fn put(w: &mut World, p: EntityId, at: Vec3) {
    let a = &mut w.avatars[p as usize];
    (a.pos, a.vel, a.grounded) = (at, Vec3::ZERO, false);
}

fn team(w: &World, p: EntityId) -> u8 {
    w.game.as_ref().unwrap().team_of(p).unwrap()
}

fn has(ev: &[SimEvent], f: impl Fn(&SimEvent) -> bool) -> bool {
    ev.iter().any(f)
}

/// `p` walks into the resting ball: it is theirs.
fn take(w: &mut World, players: &[EntityId], p: EntityId) -> Vec<SimEvent> {
    let at = b(w).pos;
    put(w, p, at - Vec3::Y * 0.5);
    let ev = step(w, players, None);
    assert_eq!(b(w).holder, Some(p), "{ev:?}");
    ev
}

/// `p` holds the ball, stands on the floor 10 m in front of goal `g` and throws it at the hoop; the
/// steps until the goal (or 60).
fn shoot(w: &mut World, players: &[EntityId], p: EntityId, g: usize) -> Vec<SimEvent> {
    let mut ev = take(w, players, p);
    let dz = if g == 0 { 10.0 } else { -10.0 };
    put(w, p, Vec3::new(75.0, 18.0, HOOP[g].z + dz));
    ev.extend(steps(w, players, 10));
    let aim = aim_input(w, p, HOOP[g]);
    ev.extend(step(w, players, Some(PlayerInput { fire: true, ..aim })));
    for _ in 0..60 {
        let s = step(w, players, None);
        let goal = has(&s, |e| matches!(e, SimEvent::GoalScored { .. }));
        ev.extend(s);
        if goal {
            break;
        }
    }
    ev
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_modes_have_the_originals_values() {
    for mode in ["LOLBall", "LOLBall_Custom"] {
        let w = World::new(data(), mode, 1).unwrap();
        let m = &w.cfg.mode;
        assert_eq!(w.cfg.map.scene, "Maps/LOL_Ball/LOLBall_Arena");
        assert_eq!(
            (
                m.score_to_win,
                m.game_length,
                m.respawn_delay,
                m.immunity_time
            ),
            (3, 240, 7, 3.0)
        );
        assert!(m.is_teams && m.has_target_score && m.respawn_on_death);
        // The ball rests at the centre, on the centre's floor (7.0 + its radius).
        assert_eq!(b(&w).pos, ball::START);
        let floor = w.solid_ray(ball::START, Vec3::NEG_Y, 10.0).unwrap();
        assert!((floor - 0.31).abs() < 0.01, "{floor}");
        assert!(b(&w).kinematic && !b(&w).can_score);
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn scoring_starts_with_the_match() {
    let (w, _, ev) = started("LOLBall_Custom", 2, 3);
    assert!(has(&ev, |e| matches!(
        e,
        SimEvent::BallReset { start: true }
    )));
    assert!(b(&w).can_score && b(&w).kinematic && b(&w).active);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn touching_the_ball_takes_it_and_locks_building_and_guns() {
    let (mut w, ps, _) = started("LOLBall_Custom", 2, 3);
    let p = ps[0];
    let ev = take(&mut w, &ps, p);
    assert!(has(
        &ev,
        |e| matches!(e, SimEvent::BallPickedUp { player } if *player == p)
    ));
    assert_eq!(b(&w).owner, Some(p));
    // No building while holding it (`CanChangeState = false`).
    let build = PlayerInput {
        build: Some(BuildingType::Wall),
        ..idle(&w, p)
    };
    let ev = step(&mut w, &ps, Some(build));
    assert!(w.avatar(p).unwrap().building.is_none());
    assert!(!has(&ev, |e| matches!(e, SimEvent::PieceBuilt { .. })));
    // The trigger does nothing during the hand ball's 0.3 s equip delay, and fires no gun.
    let fire = PlayerInput {
        fire: true,
        ..idle(&w, p)
    };
    let ev = step(&mut w, &ps, Some(fire));
    assert!(!has(&ev, |e| matches!(e, SimEvent::ShotFired { .. })));
    assert_eq!(b(&w).holder, Some(p));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_throw_is_an_impulse_of_40_towards_the_aim() {
    let (mut w, ps, _) = started("LOLBall_Custom", 2, 3);
    let p = ps[0];
    take(&mut w, &ps, p);
    steps(&mut w, &ps, 20);
    let aim = aim_input(&w, p, ball::START + Vec3::new(0.0, 5.0, 30.0));
    let ev = step(&mut w, &ps, Some(PlayerInput { fire: true, ..aim }));
    assert!(has(
        &ev,
        |e| matches!(e, SimEvent::BallDropped { player } if *player == p)
    ));
    assert!(!has(&ev, |e| matches!(e, SimEvent::ShotFired { .. })));
    let ball = b(&w);
    assert_eq!(
        (ball.holder, ball.prev_holder, ball.owner),
        (None, Some(p), Some(p))
    );
    // One step of gravity and drag after the impulse.
    let speed = ball.vel.length();
    assert!((speed - 40.0 * (1.0 - 0.05 * 1.5)).abs() < 0.6, "{speed}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_dropper_waits_0_7_s_others_do_not() {
    let (mut w, ps, _) = started("LOLBall_Custom", 2, 3);
    let (p, q) = (ps[0], ps[1]);
    take(&mut w, &ps, p);
    // Let go of right where it stands (a test shortcut for a throw that falls short).
    {
        let ball = bm(&mut w);
        ball.holder = None;
        ball.prev_holder = Some(p);
        (ball.since_dropped, ball.kinematic, ball.vel) = (0, true, Vec3::ZERO);
        ball.touching.clear();
    }
    let spot = b(&w).pos - Vec3::Y * 0.5;
    put(&mut w, p, spot);
    step(&mut w, &ps, None);
    assert_eq!(b(&w).holder, None, "the dropper within 0.7 s");
    put(&mut w, p, spot + Vec3::new(0.0, 0.0, 10.0));
    step(&mut w, &ps, None);
    put(&mut w, q, spot);
    step(&mut w, &ps, None);
    assert_eq!(b(&w).holder, Some(q), "anyone else at once");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn death_drops_the_ball_at_the_bodys_centre() {
    let (mut w, ps, _) = started("LOLBall_Custom", 2, 3);
    let p = ps[0];
    take(&mut w, &ps, p);
    steps(&mut w, &ps, 5);
    let feet = w.avatars[p as usize].pos;
    w.avatars[p as usize].alive = false;
    let ev = step(&mut w, &ps, None);
    assert!(has(
        &ev,
        |e| matches!(e, SimEvent::BallDropped { player } if *player == p)
    ));
    let ball = b(&w);
    assert!(ball.holder.is_none() && !ball.kinematic);
    let centre = feet + Vec3::Y * 1.5026411 * 0.5;
    assert!(ball.pos.distance(centre) < 0.2, "{:?} {centre:?}", ball.pos);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_throw_through_the_hoop_scores_for_the_other_team_and_resets_after_4_s() {
    let (mut w, ps, _) = started("LOLBall_Custom", 2, 5);
    let p = ps[0];
    // `p` attacks the goal that is not its team's.
    let g = 1 - team(&w, p) as usize;
    let ev = shoot(&mut w, &ps, p, g);
    let scored = ev.iter().find_map(|e| match e {
        SimEvent::GoalScored { team, scorer } => Some((*team, *scorer)),
        _ => None,
    });
    assert_eq!(scored, Some((team(&w, p), p)), "{ev:?}");
    let g_ = w.game.as_ref().unwrap();
    assert_eq!(g_.team_scores[team(&w, p) as usize], 1);
    assert_eq!(w.ball.as_ref().unwrap().objective, [(p, 1)]);
    // Hidden, no scoring until `ResetRound` 4 s (80 steps) later.
    assert!(!b(&w).active && !b(&w).can_score);
    let ev = steps(&mut w, &ps, 79);
    assert!(!has(&ev, |e| matches!(e, SimEvent::BallReset { .. })));
    let ev = steps(&mut w, &ps, 1);
    assert!(has(&ev, |e| matches!(
        e,
        SimEvent::BallReset { start: false }
    )));
    assert_eq!(b(&w).pos, ball::START);
    assert!(b(&w).active && b(&w).can_score && b(&w).kinematic);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn an_own_goal_scores_for_the_rivals_and_costs_objective() {
    let (mut w, ps, _) = started("LOLBall_Custom", 2, 5);
    let p = ps[0];
    let own = team(&w, p) as usize;
    shoot(&mut w, &ps, p, own);
    let rivals = 1 - own;
    assert_eq!(w.game.as_ref().unwrap().team_scores[rivals], 1);
    assert_eq!(w.ball.as_ref().unwrap().objective, [(p, -1)]);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_goal_waits_0_325_s_and_a_pick_up_calls_it_off() {
    let (mut w, ps, _) = started("LOLBall_Custom", 2, 3);
    let (p, q) = (ps[0], ps[1]);
    take(&mut w, &ps, p);
    put(&mut w, p, Vec3::new(60.0, 18.0, -60.0));
    // The loose ball, owned by `p`, appears inside goal 0's hoop.
    {
        let ball = bm(&mut w);
        ball.holder = None;
        ball.prev_holder = Some(p);
        (ball.pos, ball.vel, ball.kinematic) = (HOOP[0], Vec3::ZERO, false);
    }
    step(&mut w, &ps, None);
    assert!(b(&w).trying[0].is_some());
    // `q` takes it 3 steps later, from beside the hoop: no goal.
    steps(&mut w, &ps, 2);
    let at = b(&w).pos;
    put(&mut w, q, at + Vec3::new(0.0, -0.5, 0.6));
    let ev = steps(&mut w, &ps, 20);
    assert_eq!(b(&w).holder, Some(q));
    assert!(!has(&ev, |e| matches!(e, SimEvent::GoalScored { .. })));
    // Without the pick-up the goal comes 7 steps (0.325 s) after the ball enters.
    let ball = bm(&mut w);
    (ball.holder, ball.owner) = (None, Some(p));
    (ball.pos, ball.vel, ball.kinematic) = (HOOP[0] + Vec3::Z * 3.0, Vec3::ZERO, true);
    put(&mut w, q, Vec3::new(60.0, 18.0, -60.0));
    step(&mut w, &ps, None);
    bm(&mut w).pos = HOOP[0];
    let mut n = 0;
    loop {
        n += 1;
        let ev = step(&mut w, &ps, None);
        if has(&ev, |e| matches!(e, SimEvent::GoalScored { team: 1, .. })) {
            break;
        }
        assert!(n < 20);
    }
    assert_eq!(n, 7);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn carrying_the_ball_into_the_hoop_scores() {
    let (mut w, ps, _) = started("LOLBall_Custom", 2, 3);
    let p = ps[0];
    take(&mut w, &ps, p);
    let g = 1 - team(&w, p) as usize;
    let mut ev = Vec::new();
    for _ in 0..10 {
        put(&mut w, p, HOOP[g] - Vec3::Y * 0.7);
        ev.extend(step(&mut w, &ps, None));
    }
    assert!(has(
        &ev,
        |e| matches!(e, SimEvent::GoalScored { scorer, .. } if *scorer == p)
    ));
    assert!(b(&w).holder.is_none() && !b(&w).active);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_ball_comes_back_from_out_of_bounds_after_1_5_s() {
    let (mut w, ps, _) = started("LOLBall_Custom", 2, 3);
    let p = ps[0];
    take(&mut w, &ps, p);
    {
        let ball = bm(&mut w);
        ball.holder = None;
        ball.prev_holder = Some(p);
        (ball.since_dropped, ball.kinematic) = (0, false);
        (ball.pos, ball.vel) = (Vec3::new(300.0, 50.0, -60.0), Vec3::ZERO);
    }
    steps(&mut w, &ps, 28);
    assert!(b(&w).pos.x > 200.0);
    steps(&mut w, &ps, 2);
    let ball = b(&w);
    assert!(ball.pos.distance(ball::START) < 0.5, "{:?}", ball.pos);
    assert!(!ball.kinematic, "`ResetBallPosition` keeps it loose");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_loose_ball_bounces_and_comes_to_rest_on_the_floor() {
    let (mut w, ps, _) = started("LOLBall_Custom", 2, 3);
    let p = ps[0];
    take(&mut w, &ps, p);
    put(&mut w, p, Vec3::new(60.0, 18.0, -60.0));
    {
        let ball = bm(&mut w);
        ball.holder = None;
        ball.prev_holder = Some(p);
        (ball.kinematic, ball.pos, ball.vel) = (false, ball::START + Vec3::Y * 5.0, Vec3::ZERO);
    }
    let mut ys = Vec::new();
    for _ in 0..200 {
        step(&mut w, &ps, None);
        ys.push(b(&w).pos.y);
    }
    let low = ys.iter().copied().fold(f32::MAX, f32::min);
    assert!(low > 7.0 + 0.2, "never through the floor: {low}");
    // It bounced: went up again after the first fall.
    let first = ys.iter().position(|&y| y < 7.4).unwrap();
    assert!(ys[first..].iter().any(|&y| y > 8.0), "{ys:?}");
    assert!((b(&w).pos.y - 7.25).abs() < 0.05 && b(&w).vel.length() < 0.5);
}

/// `n` players (LOLBall: 6, 3 v 3); one team scores three times: the match ends with that team's win.
fn three_goals(mode: &str, n: usize, seed: u64) -> u64 {
    let (mut w, ps, _) = started(mode, n, seed);
    let p = ps[0];
    let mine = team(&w, p);
    let mut ev = Vec::new();
    for _ in 0..3 {
        ev.extend(shoot(&mut w, &ps, p, 1 - mine as usize));
        ev.extend(steps(&mut w, &ps, 80));
    }
    let g = w.game.as_ref().unwrap();
    assert_eq!(g.team_scores[mine as usize], 3);
    let won = ev.iter().find_map(|e| match e {
        SimEvent::RoundEnded { winners, tie, .. } => Some((winners.clone(), *tie)),
        _ => None,
    });
    let mates: Vec<EntityId> = ps
        .iter()
        .copied()
        .filter(|&q| team(&w, q) == mine)
        .collect();
    assert_eq!(won, Some((mates, false)));
    w.state_hash()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn first_to_three_goals_wins_and_replays_identically() {
    assert_eq!(three_goals("LOLBall", 6, 11), three_goals("LOLBall", 6, 11));
    let custom = || three_goals("LOLBall_Custom", 2, 12);
    assert_eq!(custom(), custom());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_scripted_striker_scores_on_both_ends() {
    for k in 0..2 {
        let (mut w, ps, _) = started("LOLBall_Custom", 2, 3);
        let p = ps[k];
        let mut ev = Vec::new();
        for _ in 0..2400 {
            let cmd = ball::striker(&w, p);
            let s = step(&mut w, &ps, cmd);
            let goal = has(&s, |e| matches!(e, SimEvent::GoalScored { .. }));
            ev.extend(s);
            if goal {
                break;
            }
        }
        let mine = team(&w, p);
        assert!(
            has(
                &ev,
                |e| matches!(e, SimEvent::GoalScored { scorer, team } if *scorer == p && *team == mine)
            ),
            "{p} at {:?}, ball {:?}",
            w.avatar(p).unwrap().pos,
            b(&w).pos
        );
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_pit_pads_throw_players_up_the_corner_pads_across() {
    let (mut w, ps, _) = started("LOLBall_Custom", 2, 3);
    let p = ps[0];
    // `Bouncepad_hex (8)`: 800 up on the 40 kg body.
    put(&mut w, p, Vec3::new(91.25, 7.06, -60.0));
    step(&mut w, &ps, None);
    let v = w.avatar(p).unwrap().vel;
    assert!(v.y > 15.0, "{v:?}");
    // `Bouncepad_hex (3)`: 3000 along Unity -z (here +z, towards the field) and 800 up.
    put(&mut w, p, Vec3::new(105.0, 17.51, -100.0));
    step(&mut w, &ps, None);
    let v = w.avatar(p).unwrap().vel;
    assert!(v.z > 30.0 && v.y > 10.0, "{v:?}");
}

/// LOLBall_Arena's 18 `PickupableSpawner`s (`PickupableSpawner.cs`, `RestorativePickup.cs`): every pickup out
/// from the start, a health pack heals 75 % of the max only below it, the spawner puts a new one out 30 s
/// after it was taken. Returns the state hash.
fn spawner_run(seed: u64) -> u64 {
    use rusty1v1_sim::items::PickupKind;
    let (mut w, ps, _) = started("LOLBall_Custom", 2, seed);
    steps(&mut w, &ps, 10);
    let defs = w.cfg.map.pickup_spawners.clone();
    assert_eq!(defs.len(), 18);
    let kinds: Vec<PickupKind> = {
        let s = &w.ball.as_ref().unwrap().spawners;
        let items = &w.items.as_ref().unwrap().pickups;
        s.iter()
            .map(|(id, _)| items[&id.unwrap()].kind.clone())
            .collect()
    };
    let count = |f: &dyn Fn(&PickupKind) -> bool| kinds.iter().filter(|k| f(k)).count();
    let health = PickupKind::Restorative {
        health: 75.0,
        armor: 0.0,
    };
    let armor = PickupKind::Restorative {
        health: 0.0,
        armor: 75.0,
    };
    assert_eq!(count(&|k| *k == health), 8);
    assert_eq!(count(&|k| *k == armor), 2);
    assert_eq!(count(&|k| *k == PickupKind::Materials(0)), 4);
    assert_eq!(count(&|k| *k == PickupKind::PowerCube), 4);
    let i = kinds.iter().position(|k| *k == health).unwrap();
    let j = kinds.iter().rposition(|k| *k == health).unwrap();
    let (p, q) = (ps[0], ps[1]);
    // Full health: the pack stays. Hurt: 10 + 75.
    put(&mut w, q, defs[j].position);
    w.avatars[p as usize].health = 10;
    put(&mut w, p, defs[i].position);
    step(&mut w, &ps, None);
    let s = w.ball.as_ref().unwrap().spawners.clone();
    assert_eq!(w.avatar(p).unwrap().health, 85);
    assert_eq!(s[i].0, None, "taken");
    assert!(s[j].0.is_some(), "a full player leaves it");
    let taken = s[i].1;
    put(&mut w, p, defs[i].position + Vec3::new(20.0, 0.0, 0.0));
    while w.ball.as_ref().unwrap().spawners[i].0.is_none() {
        step(&mut w, &ps, None);
        assert!(w.tick <= taken + 601, "back after 30 s");
    }
    // Taken during the step of tick `taken`, out again during the step of tick `taken + 600` (30 s).
    assert_eq!(w.ball.as_ref().unwrap().spawners[i].1, taken + 600);
    let id = w.ball.as_ref().unwrap().spawners[i].0.unwrap();
    let back = &w.items.as_ref().unwrap().pickups[&id];
    assert_eq!((back.pos, &back.kind), (defs[i].position, &health));
    w.state_hash()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_arenas_spawners_put_out_packs_and_bring_them_back_after_30_s() {
    assert_eq!(spawner_run(21), spawner_run(21));
}
