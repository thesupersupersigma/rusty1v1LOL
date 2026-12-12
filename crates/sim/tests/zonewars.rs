//! The Zone family (`docs/port/modes-zone.md`): `BattleRoyale`, `BattleRoyale_Custom`,
//! `BattleRoyale_Teams_2v2`, `Teams_2v2_Competitive` (NormalMapZone) and `BattleRoyale_ZoneWars`,
//! `Zone_Custom` (Cubes). The zone timeline per mode (`ZoneCircle.cs`, `ModeInfo.ZoneStartCloseTime` /
//! `ZoneTimeToShrink`, `docs/map/modes.md` §5), the storm's damage, `Teams_2v2_Competitive`'s
//! Elimination respawn, and one deterministic match per mode.
mod common;
use common::*;
use glam::Vec3;
use rusty1v1_sim::game::{Outcome, Phase};
use rusty1v1_sim::zone::Stage;
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};

const DT: f32 = 0.05;

fn idle(w: &World, p: EntityId) -> PlayerInput {
    let a = w.avatar(p).unwrap();
    PlayerInput {
        player: p,
        yaw: a.yaw,
        pitch: a.pitch,
        ..Default::default()
    }
}

/// A full room of `mode` stepped up to `RoundStarted` (`GameStarted`: the zone starts).
fn started(mode: &str, seed: u64) -> (World, Vec<EntityId>) {
    let mut w = World::new(data(), mode, seed).unwrap();
    let mut ev = Vec::new();
    let n = w.cfg.mode.min_players.max(1);
    let ps: Vec<EntityId> = (0..n).map(|_| w.add_player(&mut ev)).collect();
    for _ in 0..200 {
        if step(&mut w, &ps, |_| {})
            .iter()
            .any(|e| matches!(e, SimEvent::RoundStarted { .. }))
        {
            return (w, ps);
        }
    }
    panic!("{mode} did not start");
}

/// One step with everyone idle; `before` may move players first (a test's stand-in for walking).
fn step(w: &mut World, ps: &[EntityId], before: impl Fn(&mut World)) -> Vec<SimEvent> {
    before(w);
    let inputs: Vec<PlayerInput> = ps.iter().map(|&p| idle(w, p)).collect();
    w.step(&inputs)
}

/// Keeps player `p` hovering over the zone's centre (inside it until the wall is gone).
fn camp(w: &mut World, p: EntityId, offset: f32) {
    let c = w.zone.as_ref().unwrap().center;
    let a = &mut w.avatars[p as usize];
    if a.alive {
        a.pos = Vec3::new(c.x + offset, 30.0, c.z);
        a.vel = Vec3::ZERO;
    }
}

/// Steps until the match is decided (at most `secs`), returning the outcome and the seconds taken.
fn play(w: &mut World, ps: &[EntityId], secs: f32, before: impl Fn(&mut World)) -> (Outcome, f32) {
    for i in 1..=(secs / DT) as u32 {
        for e in step(w, ps, &before) {
            if let SimEvent::RoundEnded {
                winners,
                tie,
                timed_out,
                ..
            } = e
            {
                let o = Outcome {
                    winners,
                    tie,
                    timed_out,
                };
                return (o, i as f32 * DT);
            }
        }
    }
    panic!("not decided in {secs} s");
}

/// (seconds after `GameStarted`, expected scale ±0.1, expected centre x ±0.2) of the wall. The
/// shrink starts a step after `GameStarted` and the lerp lags a step (`ShrinkCoroutine`).
fn timeline(mode: &str, points: &[(f32, f32, f32)]) {
    let (mut w, ps) = started(mode, 1);
    let mut t = 0.0;
    for &(at, scale, x) in points {
        while t + DT / 2.0 < at {
            let ps2 = ps.clone();
            step(&mut w, &ps, |w| {
                for (i, &p) in ps2.iter().enumerate() {
                    camp(w, p, i as f32 * 0.5);
                }
            });
            t += DT;
        }
        let z = w.zone.as_ref().unwrap();
        assert!(
            (z.scale - scale).abs() < 0.1 && (z.center.x - x).abs() < 0.2,
            "{mode} at {at} s: scale {} centre {:?}",
            z.scale,
            z.center
        );
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn normal_map_zone_closes_once_over_120_s() {
    // NormalMapZone's `ZoneWall`: R 75 at (50, 2.1, 50) (Bevy z -50), `_timeUntilClosingStarts` 0,
    // `_timeToShrink` 120, `_shrinkPercentage` 0 → one shrink to `_minimumRadius` (0.0001) at the
    // primary point (the same place). These three modes keep the scene's times (`ZoneStartCloseTime`
    // and `ZoneTimeToShrink` are -1).
    for mode in [
        "BattleRoyale",
        "BattleRoyale_Custom",
        "BattleRoyale_Teams_2v2",
    ] {
        let (w, _) = started(mode, 1);
        let z = w.zone.as_ref().unwrap();
        assert_eq!(w.cfg.map.scene, "Maps/NormalMapZone");
        assert_eq!(
            (z.time_until_closing_starts, z.time_to_shrink, z.scale),
            (0.0, 120.0, 75.0)
        );
        timeline(
            mode,
            &[(30.0, 56.25, 50.0), (60.0, 37.5, 50.0), (110.0, 6.25, 50.0)],
        );
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn teams_2v2_competitive_waits_155_s_then_shrinks_for_155_s() {
    // `ModeInfo.ZoneStartCloseTime` = `ZoneTimeToShrink` = 155 override the scene
    // (`ZoneCircle.AddZoneSettingsToRoomProperties`, `ZoneCircle.cs:230-239`); the match times out at
    // `GameLength` 300 s with the wall at 75 × (1 - 145/155) ≈ 4.8.
    let (w, _) = started("Teams_2v2_Competitive", 1);
    let z = w.zone.as_ref().unwrap();
    assert_eq!(
        (z.time_until_closing_starts, z.time_to_shrink),
        (155.0, 155.0)
    );
    timeline(
        "Teams_2v2_Competitive",
        &[
            (154.0, 75.0, 50.0),
            (232.5, 37.5, 50.0),
            (299.0, 5.32, 50.0),
        ],
    );
    let (mut w, ps) = started("Teams_2v2_Competitive", 1);
    assert_eq!(w.zone.as_ref().unwrap().stage, Stage::WaitingToShrink);
    let ps2 = ps.clone();
    let (o, at) = play(&mut w, &ps, 400.0, |w| {
        for (i, &p) in ps2.iter().enumerate() {
            camp(w, p, i as f32 * 0.5);
        }
    });
    // Everyone still inside at the time-out: `LastTeamStandingWinCondition` ties the teams alive.
    assert!(
        o.tie && o.timed_out && (299.9..300.1).contains(&at),
        "{o:?} {at}"
    );
    assert_eq!(w.zone.as_ref().unwrap().stage, Stage::Shrinking);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn cubes_zone_moves_to_its_target_point_over_110_s() {
    // Cubes' `Zone`: R 50 at (13.6, 2.1, 49.5), `_primaryTargetPoint` (150, 0, 50), shrink 110 s from
    // the start: the centre slides 136.4 m east while the wall closes (Zone Wars).
    for mode in ["BattleRoyale_ZoneWars", "Zone_Custom"] {
        let (w, _) = started(mode, 1);
        let z = w.zone.as_ref().unwrap();
        assert_eq!(w.cfg.map.scene, "Maps/ZoneWars/Cubes");
        assert_eq!(
            (z.time_until_closing_starts, z.time_to_shrink),
            (0.0, 110.0)
        );
        assert_eq!(z.to_center, Vec3::new(150.0, 0.0, -50.0));
        timeline(
            mode,
            &[
                (0.0, 50.0, 13.6),
                (55.0, 25.0, 81.8),
                (110.0, 0.0001, 150.0),
            ],
        );
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_storm_takes_a_tenth_of_max_health_a_second_through_armor() {
    // `UpdateDamageTick`: `ceil(MaxHealth × 10 / 100)` every `_tickRate` (1 s) once outside;
    // `TakeHit(..., DamagerType.Storm)` pierces armor (`PlayerHealth.cs:806`).
    let (mut w, ps) = started("BattleRoyale_ZoneWars", 3);
    let p = ps[0];
    // The spawns (x -17) are inside; the wall's trailing edge passes them after ~11 s.
    let mut hits = Vec::new();
    for i in 0..(25.0 / DT) as u32 {
        for e in step(&mut w, &ps, |_| {}) {
            if let SimEvent::Damaged {
                victim,
                cause: rusty1v1_sim::event::DamageCause::Storm,
                health_lost,
                armor_lost,
                ..
            } = e
            {
                if victim == p {
                    hits.push((i, health_lost, armor_lost));
                }
            }
        }
    }
    assert_eq!(hits.len(), 10, "{hits:?}");
    assert!(hits.iter().all(|h| h.1 == 10 && h.2 == 0), "{hits:?}");
    assert!(hits
        .windows(2)
        .all(|h| (19..=21).contains(&(h[1].0 - h[0].0))));
    assert!(!w.avatar(p).unwrap().alive);
    assert_eq!(w.avatar(p).unwrap().armor, 100);
}

/// `a` shoots `b` (moved 3 m in front of `a`) with the shotgun until `b` dies.
fn kill(w: &mut World, ps: &[EntityId], a: EntityId, b: EntityId) {
    let ap = w.avatar(a).unwrap().pos;
    w.avatars[b as usize].pos = ap + Vec3::new(3.0, 0.0, 0.0);
    w.avatars[b as usize].vel = Vec3::ZERO;
    for i in 0..400 {
        let target = w.avatar(b).unwrap().pos + Vec3::Y;
        let mut inputs: Vec<PlayerInput> = ps
            .iter()
            .filter(|&&p| p != a)
            .map(|&p| idle(w, p))
            .collect();
        inputs.push(PlayerInput {
            slot: (i == 0).then_some(1),
            fire: i > 0,
            ..aim_input(w, a, target)
        });
        if w.step(&inputs)
            .iter()
            .any(|e| matches!(e, SimEvent::Killed { victim, .. } if *victim == b))
        {
            return;
        }
    }
    panic!("no kill");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn elimination_respawns_inside_the_zone_after_20_s_and_a_wiped_team_loses() {
    // `Teams_2v2_Competitive`: `RespawnOnDeath`, `RespawnType` Elimination, `RespawnDelay` 20,
    // `RespawnStartingArmor` 0. Dead: out of play (`UpdatePlayerInfoOnDeath`, PlayersManager.cs:519);
    // back after max(20, 2) s (`StartLocalPlayerRespawn`) at a random point of the zone at
    // `Map.SpawnHeight` 5 (`GetPlayerSpawnPoint`, PlayersManager.cs:404-407).
    let (mut w, ps) = started("Teams_2v2_Competitive", 2);
    let team = |w: &World, p| w.game.as_ref().unwrap().team_of(p).unwrap();
    let (a, b) = (
        ps[0],
        *ps.iter()
            .find(|&&p| team(&w, p) != team(&w, ps[0]))
            .unwrap(),
    );
    let mate = *ps
        .iter()
        .find(|&&p| p != b && team(&w, p) == team(&w, b))
        .unwrap();
    for _ in 0..(2.1 / DT) as u32 {
        step(&mut w, &ps, |_| {}); // spawn immunity (`ImmunityTime` 2)
    }
    kill(&mut w, &ps, a, b);
    assert!(w.game.as_ref().unwrap().out_of_play.contains(&b));
    assert!(matches!(
        w.game.as_ref().unwrap().phase,
        Phase::InProgress { .. }
    ));
    let mut back = None;
    for i in 1..=400 {
        for e in step(&mut w, &ps, |_| {}) {
            if let SimEvent::Respawned { player, pos } = e {
                assert_eq!(player, b);
                back = Some((i, pos));
            }
        }
    }
    let (at, pos) = back.expect("respawned");
    // 20 s; a step less when the victim's id comes after the killer's (its respawn timer starts
    // counting in the step it died).
    assert!((399..=400).contains(&at), "{at}");
    let z = w.zone.as_ref().unwrap();
    let flat = (pos - z.center) * Vec3::new(1.0, 0.0, 1.0);
    assert!(flat.length() <= z.scale && pos.y == 5.0, "{pos}");
    let rb = w.avatar(b).unwrap();
    assert_eq!((rb.health, rb.armor), (100, 0));
    assert!(!w.game.as_ref().unwrap().out_of_play.contains(&b));
    // Both of b's team down within 20 s: the other team wins.
    for _ in 0..(2.1 / DT) as u32 {
        step(&mut w, &ps, |_| {});
    }
    kill(&mut w, &ps, a, b);
    kill(&mut w, &ps, a, mate);
    let o = w.game.as_ref().unwrap().outcome.clone().expect("decided");
    let mut won: Vec<EntityId> = ps
        .iter()
        .copied()
        .filter(|&p| team(&w, p) == team(&w, a))
        .collect();
    won.sort_unstable();
    assert_eq!((o.winners, o.tie), (won, false));
}

/// One match of `mode`, `campers` kept at the zone's centre and the rest idle at their spawn:
/// the storm decides it. Returns the outcome, when, and the final state hash.
fn scenario(mode: &str, campers: &[usize]) -> (Outcome, f32, u64) {
    let (mut w, ps) = started(mode, 11);
    let campers: Vec<EntityId> = campers.iter().map(|&i| ps[i]).collect();
    let (o, at) = play(&mut w, &ps, 400.0, |w| {
        for (i, &p) in campers.iter().enumerate() {
            camp(w, p, i as f32 * 0.5);
        }
    });
    for _ in 0..100 {
        step(&mut w, &ps, |_| {}); // on to the result screen
    }
    assert_eq!(w.game.as_ref().unwrap().phase, Phase::Ended);
    (o, at, w.state_hash())
}

fn deterministic(mode: &str, campers: &[usize]) -> (Outcome, f32) {
    let (o, at, h) = scenario(mode, campers);
    assert_eq!(
        scenario(mode, campers).2,
        h,
        "{mode}: same inputs, same hash"
    );
    (o, at)
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn battle_royale_alone_ends_when_the_storm_kills_or_the_time_runs_out() {
    // MinPlayers = MaxPlayers = 1: the room starts with one player and nobody to beat;
    // `CheckForGameOver` only runs on a death, a leave or the time-out (`WinConditionHandler.cs`,
    // `LastManStandingWinCondition.cs`), so the match lasts until the storm kills the player: a tie
    // (`GetWinners` and `GetTiedPlayers` see no controller).
    let (o, at) = deterministic("BattleRoyale", &[]);
    assert!(o.tie && !o.timed_out, "{o:?}");
    assert!((75.0..90.0).contains(&at), "{at}");
    // Standing on the final point: the wall ends at `_minimumRadius` 0.0001, which still touches a
    // body there, and once fully shrunk the trigger ignores everything (`ZoneCircle.cs:362-372`,
    // `:407`): no storm, the time-out at 300 s, and the lone player wins (`GetWinners` = the
    // controllers when nobody opposes).
    let (o, at) = deterministic("BattleRoyale", &[0]);
    assert!(!o.tie && o.timed_out && o.winners == [0], "{o:?}");
    assert!((299.9..300.1).contains(&at), "{at}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn battle_royale_custom_last_one_inside_wins() {
    let (o, _) = deterministic("BattleRoyale_Custom", &[1]);
    assert_eq!((o.winners, o.tie), (vec![1], false));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn battle_royale_teams_2v2_last_team_inside_wins() {
    let (w, ps) = started("BattleRoyale_Teams_2v2", 11);
    let g = w.game.as_ref().unwrap();
    let t0 = g.team_of(ps[0]);
    let mates: Vec<usize> = (0..ps.len()).filter(|&i| g.team_of(ps[i]) == t0).collect();
    let (o, _) = deterministic("BattleRoyale_Teams_2v2", &mates);
    assert_eq!(
        (o.winners, o.tie),
        (mates.iter().map(|&i| ps[i]).collect(), false)
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn teams_2v2_competitive_last_team_inside_wins() {
    let (w, ps) = started("Teams_2v2_Competitive", 11);
    let g = w.game.as_ref().unwrap();
    let t0 = g.team_of(ps[0]);
    let mates: Vec<usize> = (0..ps.len()).filter(|&i| g.team_of(ps[i]) == t0).collect();
    let (o, at) = deterministic("Teams_2v2_Competitive", &mates);
    assert_eq!(
        (o.winners, o.tie),
        (mates.iter().map(|&i| ps[i]).collect(), false)
    );
    // The idle team at its spawn (~30 m out) is caught late in the 155 s shrink.
    assert!((240.0..300.0).contains(&at), "{at}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn zone_wars_last_one_inside_the_moving_zone_wins() {
    for (mode, n) in [("BattleRoyale_ZoneWars", 4), ("Zone_Custom", 2)] {
        let (o, at) = deterministic(mode, &[n - 1]);
        assert_eq!(
            (o.winners, o.tie),
            (vec![n as EntityId - 1], false),
            "{mode}"
        );
        // The idle players at the spawn structure (x -17) fall behind within ~25 s.
        assert!(at < 30.0, "{mode} {at}");
    }
}
