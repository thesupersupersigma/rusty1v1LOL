//! The Arena family (`docs/port/modes-arena.md`): every mode played with N players through `World`, its
//! outcome checked against the original's rules, and every scenario run twice for the same `state_hash`.
//! Win handlers: `ignored/decompiled/1v1/{LastManStanding,LastTeamStanding,ScoreBased,TeamScoreBased}
//! WinCondition.cs`; scores `GameScoreManager.cs:123-151`; respawn `PlayersManager.PlayerDiedRemote`
//! (`max(RespawnDelay, 2 s)`); spawns `PlayersManager.cs:395-443`; the pads `sim::arena`.
mod common;
use common::*;
use glam::Vec3;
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

/// One step with `cmd` for `p` (if any) and everyone else idle.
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

/// A room of `n` players in `mode` (the lobby's room size, `Room::expect_players`), through the start
/// delay into `InProgress`.
fn started(mode: &str, n: usize, seed: u64) -> (World, Vec<EntityId>, Vec<SimEvent>) {
    let mut w = World::new(data(), mode, seed).unwrap();
    w.game.as_mut().unwrap().expected = n as u32;
    let mut ev = Vec::new();
    let players: Vec<EntityId> = (0..n).map(|_| w.add_player(&mut ev)).collect();
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::RoundCountdown { round: 1, .. })));
    for _ in 0..200 {
        ev.extend(step(&mut w, &players, None));
        if matches!(w.game.as_ref().unwrap().phase, Phase::InProgress { .. }) {
            return (w, players, ev);
        }
    }
    panic!("{mode} never started");
}

/// `a` stands 3 m from `b` and shoots it with the shotgun until it dies (waiting out a respawn and the
/// spawn immunity); the events of those steps.
fn kill(w: &mut World, players: &[EntityId], a: EntityId, b: EntityId) -> Vec<SimEvent> {
    let mut ev = step(
        w,
        players,
        Some(PlayerInput {
            slot: Some(1),
            ..idle(w, a)
        }),
    );
    for _ in 0..600 {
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

/// `a` kills `b`; the kill's events and the steps from the kill to `b`'s respawn.
fn respawn_delay(
    w: &mut World,
    players: &[EntityId],
    a: EntityId,
    b: EntityId,
) -> (Vec<SimEvent>, u64) {
    let ev = kill(w, players, a, b);
    let died = w.tick - 1;
    for _ in 0..60 {
        let s = step(w, players, None);
        if s.iter()
            .any(|e| matches!(e, SimEvent::Respawned { player, .. } if *player == b))
        {
            return (ev, w.tick - 1 - died);
        }
    }
    panic!("{b} never respawned");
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

/// Runs the match `ticks` more steps by making `GameLength` run out now (`GameManager.cs:367-375`).
fn time_out(w: &mut World, players: &[EntityId]) -> Vec<SimEvent> {
    w.game.as_mut().unwrap().phase = Phase::InProgress { ticks: Some(2) };
    let mut ev = step(w, players, None);
    ev.extend(step(w, players, None));
    ev
}

fn twice(f: impl Fn() -> u64) {
    assert_eq!(f(), f(), "same seed and inputs, same state");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_modes_have_the_originals_values() {
    let m = |n: &str| data().modes.mode(n).unwrap().clone();
    // `modes_decoded.csv`: (win, teams, number of teams, respawn, target score, length, scene).
    let fields = |n: &str| {
        let x = m(n);
        (
            format!("{:?}", x.win_condition_type),
            x.is_teams,
            x.number_of_teams,
            x.respawn_on_death,
            x.has_target_score.then_some(x.score_to_win),
            x.game_length,
            x.scene_pool[0].scene.clone(),
        )
    };
    let lps = || "LastPlayersStanding".to_owned();
    let sb = || "ScoreBased".to_owned();
    let nm = || "NormalMap".to_owned();
    let c1 = || "Custom1v1Map".to_owned();
    assert_eq!(
        fields("1v1_Competitive"),
        (lps(), false, 0, false, None, 180, nm())
    );
    for (n, len) in [("2v2", 90), ("3v3", 90), ("4v4", 90), ("Teams_2v2", 600)] {
        assert_eq!(fields(n), (lps(), true, 2, false, None, len, nm()), "{n}");
    }
    assert_eq!(
        fields("FFA_Normal"),
        (sb(), false, 0, true, None, 120, nm())
    );
    assert_eq!(
        fields("FreeForAll"),
        (sb(), false, 2, true, Some(50), 600, nm())
    );
    assert_eq!(
        fields("Deathmatch_Custom"),
        (sb(), true, 8, true, None, 14400, nm())
    );
    assert_eq!(
        fields("1v1_Custom"),
        (sb(), true, 8, true, None, 14400, c1())
    );
    assert_eq!(fields("Arena"), (sb(), false, 2, true, None, 100, c1()));
    assert_eq!(
        fields("Party"),
        ("Undefined".to_owned(), false, 0, true, None, 14400, nm())
    );
    // `RespawnDelay` 0 everywhere: the 2 s floor (`GameModesData.MinRespawnTime`).
    assert_eq!(data().modes.min_respawn_time, 2.0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn one_v_one_competitive_last_player_standing() {
    let run = || {
        let (mut w, p, _) = started("1v1_Competitive", 2, 11);
        let ev = kill(&mut w, &p, p[0], p[1]);
        assert_eq!(ended(&ev), Some((vec![p[0]], false, false)));
        // No respawn (`RespawnOnDeath` 0): out of play for good.
        for _ in 0..100 {
            step(&mut w, &p, None);
        }
        assert!(!w.avatar(p[1]).unwrap().alive);
        assert_eq!(w.game.as_ref().unwrap().phase, Phase::Ended);
        w.state_hash()
    };
    twice(run);
}

/// Team rooms: team spawns, no friendly fire, the last team standing wins and every member of it wins
/// (also the dead ones, `LastTeamStandingWinCondition.GetWinners` reads `PlayerInfos`).
fn last_team_standing(mode: &str, seed: u64) -> u64 {
    let n = data().modes.mode(mode).unwrap().max_players as usize;
    let (mut w, p, _) = started(mode, n, seed);
    let g = w.game.clone().unwrap();
    let team = |t: u8| -> Vec<EntityId> {
        p.iter()
            .copied()
            .filter(|&x| g.team_of(x) == Some(t))
            .collect()
    };
    let (a, b) = (team(0), team(1));
    assert_eq!((a.len(), b.len()), (n / 2, n / 2), "{mode}: {:?}", g.teams);
    // `GetPlayerSpawnPoint`: team group `team % min(groups, NumberOfTeams)`, child = index in the team.
    let groups = &w.cfg.map.spawns.teams;
    for (t, members) in [(0usize, &a), (1, &b)] {
        for (i, &m) in members.iter().enumerate() {
            let sp = groups[t].points[i % groups[t].points.len()].position;
            let at = w.avatar(m).unwrap().pos;
            assert!(
                (at.x - sp.x).abs() < 0.01 && (at.z - sp.z).abs() < 0.01,
                "{mode}: {m} of team {t} at {at}, spawn {sp}"
            );
        }
    }
    // No friendly fire (`can_hit_allies` off for the classic kit).
    let mut ev = Vec::new();
    for _ in 0..80 {
        let target = w.avatar(a[1]).unwrap().pos;
        let s = &mut w.avatars[a[0] as usize];
        s.pos = target + Vec3::new(3.0, 0.0, 0.0);
        let fire = PlayerInput {
            fire: true,
            slot: Some(1),
            ..aim_input(&w, a[0], target + Vec3::Y)
        };
        ev.extend(step(&mut w, &p, Some(fire)));
    }
    assert!(!ev
        .iter()
        .any(|e| matches!(e, SimEvent::Damaged { victim, .. } if *victim == a[1])));
    // Team A loses one player, then wipes team B.
    let ev = kill(&mut w, &p, b[0], a[0]);
    assert_eq!(ended(&ev), None);
    let g = w.game.as_ref().unwrap();
    assert_eq!((g.score_of(b[0]), g.team_scores.clone()), (1, vec![0, 1]));
    let mut ev = Vec::new();
    for &victim in &b {
        assert_eq!(ended(&ev), None, "{mode}: over before the last of team B");
        ev = kill(&mut w, &p, a[1], victim);
    }
    let mut winners = a.clone();
    winners.sort_unstable();
    assert_eq!(ended(&ev), Some((winners, false, false)), "{mode}");
    assert!(!w.avatar(a[0]).unwrap().alive, "no respawn");
    w.state_hash()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn team_modes_last_team_standing() {
    for (mode, seed) in [("2v2", 1), ("3v3", 2), ("4v4", 3), ("Teams_2v2", 4)] {
        twice(|| last_team_standing(mode, seed));
    }
}

/// Score modes with respawn: kill +1, the victim back after `max(0, 2 s)` with fresh health and the
/// spawn immunity, at a random point; `GameLength` decides on the unique top score.
fn score_based(mode: &str, n: usize, seed: u64) -> u64 {
    let (mut w, p, _) = started(mode, n, seed);
    let (ev, delay) = respawn_delay(&mut w, &p, p[0], p[1]);
    assert_eq!(ended(&ev), None, "{mode}: a kill does not end it");
    // 2 s (`max(RespawnDelay 0, MinRespawnTime 2)`), one tick short when the killer's id is lower
    // (core issue, `respawn_takes_exactly_two_seconds_whoever_kills`).
    let two = (2.0 / w.cfg.dt).round() as u64;
    assert!(delay == two || delay == two - 1, "{mode}: {delay}");
    let b = w.avatar(p[1]).unwrap();
    assert!(b.alive && b.health == b.max_health && b.immune_ticks > 0);
    kill(&mut w, &p, p[0], p[1]);
    if n > 2 {
        kill(&mut w, &p, p[2], p[0]);
    }
    let g = w.game.as_ref().unwrap();
    assert_eq!(g.score_of(p[0]), 2, "{mode}");
    let ev = time_out(&mut w, &p);
    assert_eq!(ended(&ev), Some((vec![p[0]], false, true)), "{mode}");
    w.state_hash()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn score_modes_respawn_and_time_out_on_the_top_score() {
    for (mode, n, seed) in [
        ("FFA_Normal", 3, 5),
        ("FreeForAll", 3, 6),
        ("Deathmatch_Custom", 3, 7),
        ("1v1_Custom", 2, 8),
        ("Arena", 2, 9),
    ] {
        twice(|| score_based(mode, n, seed));
    }
}

/// The respawn comes 40 steps (2 s) after the death whoever kills (`PlayersManager.PlayerDiedRemote`:
/// `max(RespawnDelay, MinRespawnTime)`); until the master fixed it, a victim with a higher id than its
/// killer respawned a step early (the avatar loop ticked its timer in the step it died).
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn respawn_takes_exactly_two_seconds_whoever_kills() {
    let (mut w, p, _) = started("FFA_Normal", 2, 22);
    let two = (2.0 / w.cfg.dt).round() as u64;
    let (_, low_kills_high) = respawn_delay(&mut w, &p, p[0], p[1]);
    let (_, high_kills_low) = respawn_delay(&mut w, &p, p[1], p[0]);
    assert_eq!((low_kills_high, high_kills_low), (two, two));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn custom_team_modes_score_per_team_of_one() {
    // `NumberOfTeams` 8 and `MaxPlayers` 8: every player is a team of its own, so team scores are the
    // player's (`TeamScoreBasedWinCondition`).
    for mode in ["Deathmatch_Custom", "1v1_Custom"] {
        let (mut w, p, _) = started(mode, 2, 3);
        let g = w.game.as_ref().unwrap();
        assert_ne!(g.team_of(p[0]), g.team_of(p[1]), "{mode}");
        kill(&mut w, &p, p[1], p[0]);
        let g = w.game.as_ref().unwrap();
        let t = g.team_of(p[1]).unwrap() as usize;
        assert_eq!(g.team_scores[t], 1, "{mode}");
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_tie_on_time_out_names_the_top_scorers() {
    let run = || {
        let (mut w, p, _) = started("Arena", 2, 21);
        kill(&mut w, &p, p[0], p[1]);
        kill(&mut w, &p, p[1], p[0]);
        let ev = time_out(&mut w, &p);
        assert_eq!(ended(&ev), Some((vec![p[0], p[1]], true, true)));
        w.state_hash()
    };
    twice(run);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn free_for_all_ends_at_the_target_score() {
    let run = || {
        let (mut w, p, _) = started("FreeForAll", 4, 12);
        w.game.as_mut().unwrap().add_score(p[2], 49);
        let ev = kill(&mut w, &p, p[2], p[3]);
        // `HasTargetScore`, `ScoreToWin` 50: `PlayerScoreChanged` → `CheckForGameOver`.
        assert_eq!(ended(&ev), Some((vec![p[2]], false, false)));
        w.state_hash()
    };
    twice(run);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_score_mode_ends_when_the_opponents_leave() {
    let (mut w, p, _) = started("FFA_Normal", 3, 13);
    let mut ev = Vec::new();
    w.remove_player_with(p[1], &mut ev);
    assert_eq!(ended(&ev), None);
    w.remove_player_with(p[2], &mut ev);
    // `!DoOpposingPlayersExist()`: the controllers left win.
    assert_eq!(ended(&ev), Some((vec![p[0]], false, false)));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn party_never_ends() {
    let run = || {
        let (mut w, p, _) = started("Party", 3, 14);
        kill(&mut w, &p, p[0], p[1]);
        let ev = time_out(&mut w, &p);
        assert_eq!(ended(&ev), None, "Undefined: no win handler");
        let mut ev = Vec::new();
        w.remove_player_with(p[2], &mut ev);
        w.remove_player_with(p[1], &mut ev);
        assert_eq!(ended(&ev), None);
        assert!(matches!(
            w.game.as_ref().unwrap().phase,
            Phase::InProgress { .. }
        ));
        w.state_hash()
    };
    twice(run);
}

/// Custom1v1Map's `Bouncepad` throws a landing player up at 2000 / 40 = 50 m/s.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_bounce_pad_throws_players_up() {
    let run = || {
        let (mut w, p, _) = started("1v1_Custom", 2, 15);
        let pad = w
            .cfg
            .map
            .colliders
            .iter()
            .find(|c| c.path == "Custom1v1Map/Bouncepad")
            .unwrap()
            .center;
        let a = &mut w.avatars[p[0] as usize];
        a.pos = pad + Vec3::new(0.0, 2.0, 0.0);
        a.vel = Vec3::ZERO;
        a.grounded = false;
        let mut top = 0.0f32;
        let mut bounced = false;
        for _ in 0..200 {
            step(&mut w, &p, None);
            let a = w.avatar(p[0]).unwrap();
            if a.vel.y > 40.0 && !bounced {
                bounced = true;
                assert!((a.vel.y - 2000.0 / 40.0).abs() < 1e-3, "{}", a.vel.y);
            }
            top = top.max(a.pos.y);
        }
        assert!(bounced);
        // 50 m/s against gravity and the extra gravity: v² / 2g ≈ 63 m.
        assert!(top > 50.0, "apex {top}");
        w.state_hash()
    };
    twice(run);
}

/// Custom1v1Map's `DeleteBuildingsButton` kills every build when a player touches it.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_delete_buildings_button_clears_the_builds() {
    let (mut w, p, _) = started("1v1_Custom", 2, 16);
    let wall = PlayerInput {
        build: Some(BuildingType::Wall),
        place: true,
        ..idle(&w, p[1])
    };
    step(&mut w, &p, Some(wall));
    assert!(!w.pieces.is_empty());
    let button = w
        .cfg
        .map
        .colliders
        .iter()
        .find(|c| c.path == "Custom1v1Map/DeleteBuildingsButton")
        .unwrap()
        .center;
    let a = &mut w.avatars[p[0] as usize];
    a.pos = button + Vec3::new(0.0, 1.0, 0.0);
    a.vel = Vec3::ZERO;
    let mut ev = Vec::new();
    for _ in 0..20 {
        ev.extend(step(&mut w, &p, None));
    }
    assert!(w.pieces.is_empty());
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::PieceRemoved { .. })));
    // A new build after leaving the button stays.
    let a = &mut w.avatars[p[0] as usize];
    a.pos = Vec3::new(30.0, 1.0, -30.0);
    for _ in 0..10 {
        step(&mut w, &p, None);
    }
    let wall = PlayerInput {
        build: Some(BuildingType::Wall),
        place: true,
        ..idle(&w, p[1])
    };
    step(&mut w, &p, Some(wall));
    assert!(!w.pieces.is_empty());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_party_host_destroys_all_buildings() {
    let (mut w, p, _) = started("Party", 3, 17);
    let wall = PlayerInput {
        build: Some(BuildingType::Wall),
        place: true,
        ..idle(&w, p[1])
    };
    step(&mut w, &p, Some(wall));
    assert!(!w.pieces.is_empty());
    // Only `ActorNumber` 1 has the button: another player's press does nothing.
    let press = |w: &World, who| PlayerInput {
        clear_builds: true,
        ..idle(w, who)
    };
    let c = press(&w, p[2]);
    step(&mut w, &p, Some(c));
    assert!(!w.pieces.is_empty());
    let c = press(&w, p[0]);
    let ev = step(&mut w, &p, Some(c));
    assert!(w.pieces.is_empty());
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::PieceRemoved { .. })));
    // Not a party mode: the press is ignored.
    let (mut w, p, _) = started("FFA_Normal", 2, 18);
    let wall = PlayerInput {
        build: Some(BuildingType::Wall),
        place: true,
        ..idle(&w, p[1])
    };
    step(&mut w, &p, Some(wall));
    let c = press(&w, p[0]);
    step(&mut w, &p, Some(c));
    assert!(!w.pieces.is_empty());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn custom_team_modes_keep_the_lobby_picks() {
    // `TeamUtils.UpdateTeams` with `CanSelectTeamInLobby`: picks stay; no pick → `PartyInfo.GetOpenTeam`
    // (the first team with the fewest players).
    let mut w = World::new(data(), "1v1_Custom", 21).unwrap();
    let g = w.game.as_mut().unwrap();
    g.expected = 4;
    g.choose_team(0, 1);
    g.choose_team(1, 1);
    g.choose_team(3, 9); // a team the mode does not have: open team
    let mut ev = Vec::new();
    let p: Vec<EntityId> = (0..4).map(|_| w.add_player(&mut ev)).collect();
    let g = w.game.as_ref().unwrap();
    let teams: Vec<Option<u8>> = p.iter().map(|&x| g.team_of(x)).collect();
    assert_eq!(teams, [Some(1), Some(1), Some(0), Some(2)]);
    // A mode without `CanSelectTeamInLobby` ignores them.
    let mut w = World::new(data(), "2v2", 21).unwrap();
    let g = w.game.as_mut().unwrap();
    g.expected = 4;
    for i in 0..4 {
        g.choose_team(i, 0);
    }
    let p: Vec<EntityId> = (0..4).map(|_| w.add_player(&mut ev)).collect();
    let g = w.game.as_ref().unwrap();
    let on_zero = p.iter().filter(|&&x| g.team_of(x) == Some(0)).count();
    assert_eq!(on_zero, 2);
}
