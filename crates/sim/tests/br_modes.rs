//! One deterministic Battle Royale match per mode (`docs/port/modes-br.md`): the player waits on the platform,
//! dives, glides, lands, takes what lies around, and eliminates every opponent (idle bots: the Bots family's
//! brain is separate); the match ends with the player's side on top. Run twice: same events, same hash.
mod common;

use common::*;
use glam::Vec3;
use rusty1v1_sim::bot::BotKind;
use rusty1v1_sim::game::Phase;
use rusty1v1_sim::player::Dive;
use rusty1v1_sim::{EntityId, PlayerInput, World};

const MODES: [&str; 21] = [
    "Showdown",
    "Showdown_Custom",
    "Showdown_Duos",
    "Showdown_Trios",
    "Showdown_Squads",
    "ShowdownZeroBuilds",
    "ShowdownZeroBuilds_Duos",
    "Showdown_Offline",
    "Showdown_FTUE",
    "GrandBattleRoyale",
    "GrandBattleRoyale_Custom",
    "GrandBattleRoyale_Duos",
    "GrandBattleRoyaleZeroBuilds",
    "MiniBattleRoyale",
    "MiniBattleRoyale_Custom",
    "MiniBattleRoyale_Duos",
    "BattleRoyaleFirstMatch",
    "BotsPracticeMatch",
    "BotsPracticeMatchFTUE",
    "MiniBattleRoyaleBots",
    "MiniBattleRoyaleBotsTeams",
];

/// Players in the test room: enough for `MinPlayers` and, in team modes, two teams.
fn players(w: &World) -> usize {
    let m = &w.cfg.mode;
    // Two sides at least: teams of `ResetPlayersPerTeam` when the number of teams follows the players
    // (`Teams.ResetTeamsRequirements`), else of `MaxPlayers / NumberOfTeams`.
    let per_team = if !m.is_teams {
        1
    } else if m.is_number_of_teams_constant {
        (m.max_players.max(1) as usize / m.number_of_teams.max(1) as usize).max(1)
    } else {
        m.reset_players_per_team.max(1) as usize
    };
    (m.min_players.max(1) as usize).max(2 * per_team).max(3)
}

struct Played {
    log: Vec<String>,
    hash: u64,
    winners: Vec<EntityId>,
    me: EntityId,
    scene: String,
    dived: bool,
    glided: bool,
}

fn play(mode: &str, seed: u64) -> Played {
    let mut w = World::new(data(), mode, seed).unwrap();
    let n = players(&w);
    w.game.as_mut().unwrap().expected = n as u32;
    let mut ev = Vec::new();
    let me = w.add_player(&mut ev);
    for i in 1..n {
        w.add_bot(
            BotKind::Br {
                index: i as u32 - 1,
            },
            &format!("Bot {i}"),
            &mut ev,
        );
    }
    let mut log: Vec<String> = ev.iter().map(|e| format!("{e:?}")).collect();
    let step = |w: &mut World, i: PlayerInput, log: &mut Vec<String>| {
        let ev = w.step(&[i]);
        log.extend(ev.iter().map(|e| format!("{} {e:?}", w.tick)));
        ev
    };
    let idle = PlayerInput {
        player: me,
        ..Default::default()
    };
    // The platform: walk about while waiting (where the mode lets players move).
    for t in 0..400 {
        let walk = PlayerInput {
            move_y: if t % 40 < 20 { 1.0 } else { -1.0 },
            ..idle
        };
        step(&mut w, walk, &mut log);
        if matches!(w.game.as_ref().unwrap().phase, Phase::InProgress { .. }) {
            break;
        }
    }
    assert!(matches!(
        w.game.as_ref().unwrap().phase,
        Phase::InProgress { .. }
    ));
    // The drop: forward, looking down, until landed.
    let (mut dived, mut glided) = (false, false);
    for _ in 0..1600 {
        let dive = PlayerInput {
            move_y: 1.0,
            pitch: -60f32.to_radians(),
            ..idle
        };
        step(&mut w, dive, &mut log);
        let a = &w.avatars[me as usize];
        dived |= matches!(a.dive, Dive::Diving { .. });
        glided |= a.dive == Dive::Gliding;
        if a.grounded && dived {
            break;
        }
    }
    // Take the nearest weapon lying around (`Interact`), where there are some.
    let near = w.items.as_ref().and_then(|i| {
        let at = w.avatars[me as usize].pos;
        i.pickups
            .values()
            .filter(|p| !p.on_touch)
            .map(|p| p.pos)
            .min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)))
    });
    if let Some(p) = near {
        let a = &mut w.avatars[me as usize];
        (a.pos, a.vel) = (p + Vec3::Y * 0.5, Vec3::ZERO);
        for _ in 0..10 {
            step(
                &mut w,
                PlayerInput {
                    interact: true,
                    ..idle
                },
                &mut log,
            );
        }
    }
    // Eliminate the other side(s) with the pickaxe.
    let g = w.game.as_ref().unwrap();
    let mine = g.team_of(me);
    let foes: Vec<EntityId> = g
        .players
        .iter()
        .copied()
        .filter(|&p| p != me && (mine.is_none() || g.team_of(p) != mine))
        .collect();
    for f in foes {
        // Team modes with the downed state: the first blow knocks down (health back to 100, 1 s immune), the
        // next ones finish; 1 health keeps it short.
        for k in 0..80 {
            if !w.avatars[f as usize].alive {
                break;
            }
            w.avatars[f as usize].health = 1;
            let at = w.avatars[f as usize].pos;
            let ((fwd, _), vel) = (w.avatars[f as usize].basis(), w.avatars[f as usize].vel);
            let a = &mut w.avatars[me as usize];
            (a.pos, a.vel) = (at + fwd * 1.2, vel);
            let chest = at + Vec3::Y * 1.0;
            let (yaw, pitch) = w.look_to(me, chest).unwrap();
            let swing = PlayerInput {
                yaw,
                pitch,
                fire: k % 2 == 0,
                slot: Some(0),
                ..idle
            };
            step(&mut w, swing, &mut log);
        }
        assert!(!w.avatars[f as usize].alive, "{mode}: #{f} survived");
    }
    // The end: `Ending`, then the result screen.
    for _ in 0..400 {
        step(&mut w, idle, &mut log);
        if w.game.as_ref().unwrap().phase == Phase::Ended {
            break;
        }
    }
    let g = w.game.as_ref().unwrap();
    assert_eq!(g.phase, Phase::Ended, "{mode}");
    Played {
        log,
        hash: w.state_hash(),
        winners: g.outcome.as_ref().unwrap().winners.clone(),
        me,
        scene: w.cfg.map.scene.clone(),
        dived,
        glided,
    }
}

fn check(mode: &str) {
    let a = play(mode, 7);
    let b = play(mode, 7);
    assert_eq!(a.log, b.log, "{mode}: same events");
    assert_eq!(a.hash, b.hash, "{mode}: same state");
    assert!(a.dived && a.glided, "{mode}: dived and glided");
    assert!(a.winners.contains(&a.me), "{mode}: {:?}", a.winners);
    assert!(
        a.log.iter().any(|l| l.contains("PlatformDissolved")),
        "{mode}"
    );
    println!("{mode} on {}: hash {:016x}", a.scene, a.hash);
}

macro_rules! modes {
    ($($name:ident: $mode:literal,)*) => {
        $(
            #[test]
            #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
            fn $name() { check($mode); }
        )*
        #[test]
        fn the_list_is_the_family() {
            let names = [$($mode),*];
            assert_eq!(names, MODES);
        }
    };
}

modes! {
    showdown: "Showdown",
    showdown_custom: "Showdown_Custom",
    showdown_duos: "Showdown_Duos",
    showdown_trios: "Showdown_Trios",
    showdown_squads: "Showdown_Squads",
    showdown_zero_builds: "ShowdownZeroBuilds",
    showdown_zero_builds_duos: "ShowdownZeroBuilds_Duos",
    showdown_offline: "Showdown_Offline",
    showdown_ftue: "Showdown_FTUE",
    grand_battle_royale: "GrandBattleRoyale",
    grand_battle_royale_custom: "GrandBattleRoyale_Custom",
    grand_battle_royale_duos: "GrandBattleRoyale_Duos",
    grand_battle_royale_zero_builds: "GrandBattleRoyaleZeroBuilds",
    mini_battle_royale: "MiniBattleRoyale",
    mini_battle_royale_custom: "MiniBattleRoyale_Custom",
    mini_battle_royale_duos: "MiniBattleRoyale_Duos",
    battle_royale_first_match: "BattleRoyaleFirstMatch",
    bots_practice_match: "BotsPracticeMatch",
    bots_practice_match_ftue: "BotsPracticeMatchFTUE",
    mini_battle_royale_bots: "MiniBattleRoyaleBots",
    mini_battle_royale_bots_teams: "MiniBattleRoyaleBotsTeams",
}

/// The three maps of the big pools (`BR_Western`, `BR_City`, `BR_Dragons_Island`, 33 each): a match on each.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_match_on_every_br_map() {
    let m = data().modes.mode("GrandBattleRoyale").unwrap();
    for scene in ["BR_Western", "BR_City", "BR_Dragons_Island"] {
        let seed = (0..200u64)
            .find(|&s| rusty1v1_sim::world::pick_scene(m, s) == scene)
            .unwrap();
        let a = play("GrandBattleRoyale", seed);
        let b = play("GrandBattleRoyale", seed);
        assert_eq!((a.log, a.hash), (b.log, b.hash), "{scene}");
        assert!(a.scene.ends_with(scene) && a.dived && a.glided, "{scene}");
        assert!(a.winners.contains(&a.me), "{scene}");
    }
}
