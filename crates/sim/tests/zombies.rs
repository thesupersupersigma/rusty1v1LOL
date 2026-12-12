//! Zombies (`docs/port/modes-zombies.md`): the waves of `ZombiesModeManager`, `ZombiesWinCondition` and the
//! zombies' `BotController` brain, run like the room runs them (a brain per bot, before every step).
mod common;

use std::collections::BTreeMap;

use common::data;
use rusty1v1_sim::bot::{self, BotKind, Brain};
use rusty1v1_sim::game::Phase;
use rusty1v1_sim::zombies::{self, Stage};
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};

/// The room's part: a brain for every bot (seeded by its id), its command, then the humans' commands.
struct Room {
    w: World,
    brains: BTreeMap<EntityId, Box<dyn Brain>>,
    humans: Vec<EntityId>,
}

impl Room {
    fn new(mode: &str, seed: u64, humans: usize) -> Self {
        let mut w = World::new(data(), mode, seed).expect("mode exists");
        let humans = (0..humans).map(|_| w.add_player(&mut Vec::new())).collect();
        Self {
            w,
            brains: BTreeMap::new(),
            humans,
        }
    }

    /// One step; the humans give `input` (their own look kept).
    fn step(&mut self, input: PlayerInput) -> Vec<SimEvent> {
        for b in &self.w.bots {
            self.brains
                .entry(b.id)
                .or_insert_with(|| bot::brain(&b.kind, 7 ^ u64::from(b.id) << 32));
        }
        let mut inputs: Vec<PlayerInput> = self
            .brains
            .iter_mut()
            .map(|(&id, b)| PlayerInput {
                player: id,
                ..b.think(&self.w, id)
            })
            .collect();
        for &h in &self.humans {
            let a = &self.w.avatars[h as usize];
            inputs.push(PlayerInput {
                player: h,
                yaw: a.yaw,
                pitch: a.pitch,
                ..input
            });
        }
        self.w.step(&inputs)
    }

    fn run(&mut self, n: usize) -> Vec<SimEvent> {
        (0..n)
            .flat_map(|_| self.step(PlayerInput::default()))
            .collect()
    }

    fn state(&self) -> &zombies::State {
        self.w.zombies.as_ref().expect("a Zombies mode")
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_scene_and_prefab_numbers() {
    let t = zombies::table();
    let waves: Vec<(f32, f32)> = t
        .waves
        .iter()
        .map(|w| (w.time_between_spawnings, w.length))
        .collect();
    assert_eq!(
        waves,
        [
            (3.0, 15.0),
            (2.7, 20.0),
            (2.0, 10.0),
            (2.0, 20.0),
            (1.7, 20.0),
            (1.5, 30.0),
            (1.3, 30.0),
            (1.0, 35.0),
            (0.85, 30.0),
            (0.9, 45.0)
        ]
    );
    assert_eq!((t.waves_break_time, t.web_spawn_time_factor), (10.0, 1.0));
    assert_eq!(t.spawning_centers.len(), 12);
    assert!(t
        .spawning_centers
        .iter()
        .all(|c| c.radius == 5.0 && c.position.y == 0.6));
    let (basic, fast) = (zombies::zombie_type(false), zombies::zombie_type(true));
    assert_eq!(
        (basic.prefab.as_str(), fast.prefab.as_str()),
        ("BasicZombie", "FastZombie")
    );
    assert_eq!(
        (basic.appearance_factor, fast.appearance_factor),
        (0.5, 0.5)
    );
    for z in [basic, fast] {
        assert_eq!(z.weapons, ["lol.1v1.weapons.melee.zombiepickaxe"]);
        assert_eq!(
            (z.initial_sleep_time, z.rotation_speed, z.search_distance),
            (1.0, 10.0, 300.0)
        );
        assert_eq!(
            (
                z.max_navigation_distance,
                z.shooting_distance,
                z.shooting_offset
            ),
            (1.5, 2.25, 0.25)
        );
        assert!(!z.should_wander && !z.is_sprinting);
    }
    // Only Zombies modes have the state.
    for (m, has) in [
        ("Zombies", true),
        ("Zombies_Co-op", true),
        ("Zombies_Custom", true),
    ] {
        assert_eq!(World::new(data(), m, 1).unwrap().zombies.is_some(), has);
    }
    for m in ["1v1_Clash", "Farm", "Practice", "1v1"] {
        assert!(World::new(data(), m, 1).unwrap().zombies.is_none(), "{m}");
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn first_wave_after_the_start_and_a_break() {
    let mut r = Room::new("Zombies", 3, 1);
    assert_eq!(r.state().stage, Stage::Idle);
    // Start delay 1 s (`_gameStartDelay` of the scene), then `GameStarted` → `NextWave` in the same step.
    let ev = r.run(20);
    assert!(matches!(
        r.w.game.as_ref().unwrap().phase,
        Phase::InProgress { .. }
    ));
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::RoundStarted { .. })));
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::ZombieWave { wave: 0 })));
    assert_eq!((r.state().wave, r.state().counter()), (0, 0));
    let Stage::Break { until } = r.state().stage else {
        panic!("a break first")
    };
    // 10 s of break, then the first zombie at once.
    let left = until - r.w.tick;
    assert_eq!(left, 200);
    r.run(left as usize - 1);
    assert_eq!(r.w.bots.len(), 0);
    let ev = r.run(1);
    assert_eq!((r.w.bots.len(), r.state().counter()), (1, 1));
    let z = r.w.bots[0].id;
    let pos = ev
        .iter()
        .find_map(|e| match e {
            SimEvent::Spawned { player, pos } if *player == z => Some(*pos),
            _ => None,
        })
        .expect("spawned");
    // At a spawn centre, within its ±5 m square.
    let near = zombies::table()
        .spawning_centers
        .iter()
        .any(|c| (pos.x - c.position.x).abs() <= 5.0 && (pos.z - c.position.z).abs() <= 5.0);
    assert!(near, "{pos}");
    let a = &r.w.avatars[z as usize];
    // `StartingBotHealth` / `StartingBotArmor`, no spawn immunity.
    assert_eq!((a.health, a.armor, a.immune_ticks), (100, 100, 0));
    // Wave 1: every 3 s, 5 zombies in all.
    r.run(59);
    assert_eq!(r.w.bots.len(), 1);
    r.run(1);
    assert_eq!(r.w.bots.len(), 2);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn zombies_chase_and_hit_a_standing_player() {
    let mut r = Room::new("Zombies", 5, 1);
    let p = r.humans[0];
    r.run(21 + 200);
    let z = r.w.bots[0].id;
    let start = r.w.avatars[p as usize]
        .pos
        .distance(r.w.avatars[z as usize].pos);
    // The 1 s sleep: it stands.
    let before = r.w.avatars[z as usize].pos;
    r.run(19);
    let slept = r.w.avatars[z as usize].pos;
    assert!((slept.x - before.x).abs() < 1e-3 && (slept.z - before.z).abs() < 1e-3);
    // They come close and swing; the closest any zombie got while the player lived.
    let (mut hits, mut closest) = (0, f32::MAX);
    for _ in 0..600 {
        for e in r.step(PlayerInput::default()) {
            if let SimEvent::Damaged { victim, .. } = e {
                hits += u32::from(victim == p);
            }
        }
        if !r.w.avatars[p as usize].alive {
            break;
        }
        for b in &r.w.bots {
            let d = r.w.avatars[p as usize]
                .pos
                .distance(r.w.avatars[b.id as usize].pos);
            closest = closest.min(d);
        }
    }
    assert!(closest < 2.25 && closest < start, "{start} -> {closest}");
    assert!(hits > 0, "the zombie hit the player");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn walk_and_run_speeds() {
    // A BasicZombie walks at 2 m/s, a FastZombie runs at 4.5 m/s (times the pickaxe's speed bonus).
    for fast in [false, true] {
        let mut r = Room::new("Zombies", 9, 1);
        r.run(21);
        let z = r.w.add_bot(BotKind::Zombie { fast }, "z", &mut Vec::new());
        let p = r.humans[0];
        // Far apart on open ground, zombie looking at the player already.
        r.w.avatars[p as usize].pos = glam::Vec3::new(20.0, 2.0, 0.0);
        r.w.avatars[z as usize].pos = glam::Vec3::new(-15.0, 2.0, 0.0);
        r.w.avatars[z as usize].yaw = -std::f32::consts::FRAC_PI_2;
        r.run(60);
        let x0 = r.w.avatars[z as usize].pos.x;
        r.run(20);
        let v = r.w.avatars[z as usize].pos.x - x0;
        let mult = r.w.avatars[z as usize].speed_mult;
        let want = if fast { 4.5 } else { 2.0 } * mult;
        assert!((v - want).abs() < 0.1, "fast {fast}: {v} m/s, want {want}");
    }
}

/// Clears every wave by killing its zombies as they come: the players win when wave 10 is cleared.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn ten_waves_cleared_win() {
    let mut r = Room::new("Zombies", 11, 1);
    let mut per_wave = Vec::new();
    let mut ended = None;
    for _ in 0..40_000 {
        // Out of the zombies' way: they never reach the player in this test.
        for b in r.w.bots.clone() {
            let a = &mut r.w.avatars[b.id as usize];
            if a.alive {
                (a.alive, a.health) = (false, 0);
            }
        }
        for e in r.step(PlayerInput::default()) {
            match e {
                SimEvent::ZombieWave { wave } => per_wave.push((wave, r.state().spawned)),
                SimEvent::RoundEnded { winners, tie, .. } => ended = Some((winners, tie)),
                _ => {}
            }
        }
        if ended.is_some() {
            break;
        }
    }
    assert_eq!(ended, Some((r.humans.clone(), false)));
    // Zombies per wave (`ceil(Length / TimeBetweenSpawnings)` with the coroutine's f32 count).
    let counts: Vec<u32> = per_wave.windows(2).map(|w| w[1].1 - w[0].1).collect();
    assert_eq!(counts, [5, 8, 5, 10, 12, 20, 24, 35, 36, 50]);
    assert_eq!(per_wave.last().unwrap().0, 10);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_last_player_dying_is_a_defeat() {
    let mut r = Room::new("Zombies", 2, 1);
    r.run(30);
    let p = r.humans[0];
    let a = &mut r.w.avatars[p as usize];
    (a.alive, a.health) = (false, 0);
    let ev = r.run(1);
    let ended = ev.iter().find_map(|e| match e {
        SimEvent::RoundEnded { winners, tie, .. } => Some((winners.clone(), *tie)),
        _ => None,
    });
    assert_eq!(ended, Some((Vec::new(), false)));
    assert_eq!(r.state().stage, Stage::Over);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn co_op_goes_on_while_one_player_lives() {
    for mode in ["Zombies_Co-op", "Zombies_Custom"] {
        let mut r = Room::new(mode, 4, 2);
        r.run(30);
        let g = r.w.game.as_ref().unwrap();
        assert!(matches!(g.phase, Phase::InProgress { .. }), "{mode}");
        // One team for all players (`NumberOfTeams` 1).
        assert_eq!(g.team_of(r.humans[0]), g.team_of(r.humans[1]));
        let a = &mut r.w.avatars[r.humans[0] as usize];
        (a.alive, a.health) = (false, 0);
        r.run(5);
        assert!(!r.w.game.as_ref().unwrap().decided(), "{mode}");
        let a = &mut r.w.avatars[r.humans[1] as usize];
        (a.alive, a.health) = (false, 0);
        r.run(1);
        assert!(r.w.game.as_ref().unwrap().decided(), "{mode}");
    }
}

/// One seeded match per mode, played twice: the same state hash.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn deterministic_matches() {
    for (mode, humans) in [("Zombies", 1), ("Zombies_Co-op", 2), ("Zombies_Custom", 3)] {
        let play = || {
            let mut r = Room::new(mode, 42, humans);
            r.run(21 + 200 + 400);
            (r.w.state_hash(), r.w.bots.len())
        };
        let (a, b) = (play(), play());
        assert_eq!(a, b, "{mode}");
        assert!(a.1 > 0, "{mode}: zombies came");
    }
}

/// `PlayersManager.PlayerInfos` (what the kill feed, the "Eliminated by" notice and the player list read): the
/// players and the BR bots, never a zombie (`SpawnBot` registers none).
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn zombies_have_no_player_info() {
    let mut w = rusty1v1_sim::World::new(data(), "Zombies_Co-op", 1).unwrap();
    let mut ev = Vec::new();
    let p = w.add_player(&mut ev);
    let z = w.add_bot(BotKind::Zombie { fast: true }, "FastZombie", &mut ev);
    let b = w.add_bot(BotKind::Br { index: 0 }, "Aspect", &mut ev);
    use rusty1v1_sim::bot::has_player_info;
    assert!(has_player_info(&w, p) && has_player_info(&w, b));
    assert!(!has_player_info(&w, z));
}
