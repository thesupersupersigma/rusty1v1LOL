//! DogTags (`sim::ball`, `docs/port/modes-ball.md`): a tag on every death, enemy tags score for the taker's
//! team, allied ones are only taken away; first to 20. The scenario runs twice for the same `state_hash`.
//! Rules: `ignored/decompiled/1v1/Justplay/Gameplay/Modes/DogTagsModeManager.cs`, `DogTagPickup.cs`.
mod common;
use common::*;
use glam::Vec3;
use rusty1v1_sim::game::Phase;
use rusty1v1_sim::items::PickupKind;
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

fn started(mode: &str, n: usize, seed: u64) -> (World, Vec<EntityId>) {
    let mut w = World::new(data(), mode, seed).unwrap();
    w.game.as_mut().unwrap().expected = n as u32;
    let mut ev = Vec::new();
    let players: Vec<EntityId> = (0..n).map(|_| w.add_player(&mut ev)).collect();
    for _ in 0..200 {
        step(&mut w, &players, None);
        if matches!(w.game.as_ref().unwrap().phase, Phase::InProgress { .. }) {
            return (w, players);
        }
    }
    panic!("{mode} never started");
}

fn team(w: &World, p: EntityId) -> u8 {
    w.game.as_ref().unwrap().team_of(p).unwrap()
}

/// `a` shoots `b` with the shotgun from 3 m until it dies (waiting out a respawn and its immunity).
fn kill(w: &mut World, players: &[EntityId], a: EntityId, b: EntityId) -> Vec<SimEvent> {
    let mut ev = step(
        w,
        players,
        Some(PlayerInput {
            slot: Some(1),
            ..idle(w, a)
        }),
    );
    for _ in 0..800 {
        let target = w.avatar(b).unwrap().pos;
        let sa = &mut w.avatars[a as usize];
        sa.pos = target + Vec3::new(3.0, 0.0, 0.0);
        sa.vel = Vec3::ZERO;
        let fire = PlayerInput {
            fire: w.avatar(b).unwrap().alive,
            ..aim_input(w, a, target + Vec3::Y)
        };
        let s = step(w, players, Some(fire));
        let died = s
            .iter()
            .any(|e| matches!(e, SimEvent::Killed { victim, .. } if *victim == b));
        ev.extend(s);
        if died {
            return ev;
        }
    }
    panic!("{a} never killed {b}");
}

/// The tag `b` dropped: its pickup id and where it is.
fn tag_of(w: &World, b: EntityId) -> (u32, Vec3) {
    let items = w.items.as_ref().unwrap();
    items
        .pickups
        .iter()
        .find(|(_, p)| matches!(p.kind, PickupKind::DogTag { dropper, .. } if dropper == b))
        .map(|(&id, p)| (id, p.pos))
        .expect("a tag")
}

/// `p` walks onto the tag of `b` once it can be taken (0.5 s); the steps' events.
fn collect(w: &mut World, players: &[EntityId], p: EntityId, b: EntityId) -> Vec<SimEvent> {
    let mut ev = Vec::new();
    for _ in 0..40 {
        let (_, at) = tag_of(w, b);
        let a = &mut w.avatars[p as usize];
        (a.pos, a.vel) = (at, Vec3::ZERO);
        let s = step(w, players, None);
        let took = s
            .iter()
            .any(|e| matches!(e, SimEvent::TagCollected { player, .. } if *player == p));
        ev.extend(s);
        if took {
            return ev;
        }
    }
    panic!("{p} never took the tag of {b}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_modes_have_the_originals_values() {
    let mut scenes = std::collections::BTreeSet::new();
    for (i, mode) in ["TeamDogTags", "TeamDogTags_Custom"]
        .iter()
        .cycle()
        .take(20)
        .enumerate()
    {
        let w = World::new(data(), mode, i as u64).unwrap();
        let m = &w.cfg.mode;
        scenes.insert(w.cfg.map.scene.clone());
        assert_eq!(
            (
                m.score_to_win,
                m.game_length,
                m.respawn_delay,
                m.immunity_time
            ),
            (20, 240, 5, 3.0)
        );
        assert!(m.is_teams && m.has_target_score && m.respawn_on_death);
        // No field ball in DogTags (`LOLBallManager.Start` disables itself).
        assert!(w.ball.as_ref().unwrap().ball.is_none());
    }
    // The pool: LOLBall_Western and LOLBall_City, weight 1 each.
    assert_eq!(
        scenes.into_iter().collect::<Vec<_>>(),
        [
            "Maps/LOL_Ball/LOLBall_City",
            "Maps/LOL_Ball/LOLBall_Western"
        ]
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_death_drops_a_tag_at_the_body_tossed_up() {
    let (mut w, ps) = started("TeamDogTags_Custom", 2, 7);
    let (a, b) = (ps[0], ps[1]);
    let ev = kill(&mut w, &ps, a, b);
    assert!(ev.iter().any(|e| matches!(e, SimEvent::Killed { .. })));
    let items = w.items.as_ref().unwrap();
    let (_, p) = items
        .pickups
        .iter()
        .find(|(_, p)| matches!(p.kind, PickupKind::DogTag { .. }))
        .unwrap();
    let PickupKind::DogTag { dropper, team: t } = p.kind else {
        unreachable!()
    };
    assert_eq!((dropper, t), (b, Some(team(&w, b))));
    let centre = w.avatars[b as usize].pos + Vec3::Y * 1.5026411 * 0.5;
    assert!(p.pos.distance(centre) < 0.2, "{:?} {centre:?}", p.pos);
    assert!(p.vel.y > 2.0 && p.vel.y <= 3.0, "{:?}", p.vel);
    // A kill gives the killer a point but no team score (`GameScoreManager.cs:149`).
    let g = w.game.as_ref().unwrap();
    assert_eq!(g.team_scores, [0, 0]);
    assert_eq!(g.score_of(a), 1);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn an_enemy_tag_scores_an_allied_one_is_only_saved() {
    let (mut w, ps) = started("TeamDogTags_Custom", 2, 7);
    let (a, b) = (ps[0], ps[1]);
    kill(&mut w, &ps, a, b);
    let ev = collect(&mut w, &ps, a, b);
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::TagCollected { player, scored: true } if *player == a)));
    let mut want = [0, 0];
    want[team(&w, a) as usize] = 1;
    assert_eq!(w.game.as_ref().unwrap().team_scores, want);
    assert_eq!(w.ball.as_ref().unwrap().objective, [(a, 1)]);
    // `a` dies too; `a` takes its own tag back (once it is alive again): no score, the tag is gone.
    kill(&mut w, &ps, b, a);
    for _ in 0..200 {
        if w.avatar(a).unwrap().alive {
            break;
        }
        step(&mut w, &ps, None);
    }
    let (id, _) = tag_of(&w, a);
    let ev = collect(&mut w, &ps, a, a);
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::TagCollected { player, scored: false } if *player == a)));
    assert!(!w.items.as_ref().unwrap().pickups.contains_key(&id));
    assert_eq!(w.game.as_ref().unwrap().team_scores, want);
    assert!(w.ball.as_ref().unwrap().tags.is_empty());
}

/// `n` players (TeamDogTags: 8 for 4 v 4, `TeamUtils` fills teams of `MaxPlayers / 2`); one team kills the
/// other's players and takes `tags` of their tags; at 20 it wins.
fn tags(mode: &str, n: usize, tags: usize, seed: u64) -> u64 {
    let (mut w, ps) = started(mode, n, seed);
    let a = ps[0];
    let mine = team(&w, a);
    let rivals: Vec<EntityId> = ps
        .iter()
        .copied()
        .filter(|&p| team(&w, p) != mine)
        .collect();
    let mut ev = Vec::new();
    for k in 0..tags {
        let b = rivals[k % rivals.len()];
        ev.extend(kill(&mut w, &ps, a, b));
        ev.extend(collect(&mut w, &ps, a, b));
    }
    let g = w.game.as_ref().unwrap();
    assert_eq!(g.team_scores[mine as usize], tags as i32);
    let won = ev.iter().find_map(|e| match e {
        SimEvent::RoundEnded { winners, tie, .. } => Some((winners.clone(), *tie)),
        _ => None,
    });
    let mates: Vec<EntityId> = ps
        .iter()
        .copied()
        .filter(|&q| team(&w, q) == mine)
        .collect();
    assert_eq!(won, (tags == 20).then_some((mates, false)));
    w.state_hash()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn twenty_enemy_tags_win_and_replay_identically() {
    assert_eq!(
        tags("TeamDogTags", 8, 20, 21),
        tags("TeamDogTags", 8, 20, 21)
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn custom_tags_replay_identically() {
    // The custom room balances the lobby's picks: 1 v 1 (a 1 v 1 to 20 is slow to play out here).
    let custom = || tags("TeamDogTags_Custom", 2, 4, 22);
    assert_eq!(custom(), custom());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn city_parasols_bounce_along_their_surface() {
    // A City match (the pool's pick by seed).
    let seed = (0..20)
        .find(|&s| {
            World::new(data(), "TeamDogTags_Custom", s)
                .unwrap()
                .cfg
                .map
                .scene
                .ends_with("LOLBall_City")
        })
        .unwrap();
    let (mut w, ps) = started("TeamDogTags_Custom", 2, seed);
    let p = ps[0];
    let m = w
        .cfg
        .map
        .meshes
        .iter()
        .find(|m| m.path.ends_with("/ENV_Parasol_Red_rework"))
        .unwrap();
    let top = m
        .vertices
        .iter()
        .copied()
        .fold(Vec3::MIN, |a, v| if v.y > a.y { v } else { a });
    let mut bounced = 0.0f32;
    let a = &mut w.avatars[p as usize];
    (a.pos, a.vel, a.grounded) = (top + Vec3::Y * 1.0, Vec3::ZERO, false);
    for _ in 0..20 {
        step(&mut w, &ps, None);
        bounced = bounced.max(w.avatar(p).unwrap().vel.y);
    }
    // `_bounceForce` 1000 on the 40 kg body: about 25 m/s away from the canopy.
    assert!(bounced > 15.0, "{bounced}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_scripted_tag_hunter_collects() {
    let (mut w, ps) = started("TeamDogTags_Custom", 2, 7);
    let (a, b) = (ps[0], ps[1]);
    kill(&mut w, &ps, a, b);
    let mut ev = Vec::new();
    for _ in 0..200 {
        let cmd = rusty1v1_sim::ball::tag_hunter(&w, a);
        ev.extend(step(&mut w, &ps, cmd));
        if w.ball.as_ref().unwrap().tags.is_empty() {
            break;
        }
    }
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::TagCollected { player, scored: true } if *player == a)));
}
