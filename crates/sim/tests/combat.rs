//! Health, armor, weapons and dummies against docs/map/combat.md and player.md numbers.
mod common;
use common::*;
use glam::Vec3;
use rusty1v1_sim::event::{DamageCause, Target};
use rusty1v1_sim::{PlayerInput, SimEvent, World};

const DUMMY: u32 = 0; // maps/practice.ron dummy 0 at (67.68, 0, -50)

fn dummy_pos(w: &World) -> Vec3 {
    w.avatar(DUMMY).unwrap().pos
}

/// Player `dist` metres in front of dummy 0 (on -X side), slot selected and equip delay waited.
fn duel(slot: u8, dist: f32) -> (World, u32) {
    let (mut w, p) = world_with_player("Practice", 11);
    let d = dummy_pos(&w);
    place(&mut w, p, d.x - dist, d.z);
    let yaw = w.avatar(p).unwrap().yaw;
    w.step(&[PlayerInput {
        player: p,
        yaw,
        slot: Some(slot),
        ..Default::default()
    }]);
    run(
        &mut w,
        PlayerInput {
            player: p,
            yaw,
            ..Default::default()
        },
        10,
    );
    (w, p)
}

/// Fires at `target_y` above the dummy's feet until it dies; returns (shots fired, ticks from the
/// first shot to the kill, kill headshot flag, damages of the hits on the dummy).
fn shoot_until_dead(
    w: &mut World,
    p: u32,
    target_y: f32,
    aim: bool,
    max_ticks: usize,
) -> (usize, usize, bool, Vec<i32>) {
    let to = dummy_pos(w) + Vec3::Y * target_y;
    let input = PlayerInput {
        fire: true,
        aim,
        ..aim_input(w, p, to)
    };
    let a = w.avatar(p).unwrap();
    let tap = !w.cfg.kit[a.weapons[a.slot as usize].def].can_hold_to_fire;
    let (mut shots, mut first, mut dmg) = (0, None, Vec::new());
    for t in 0..max_ticks {
        // tap-to-fire weapons: press on even ticks, release on odd ones
        let fire = !tap || t % 2 == 0;
        for e in w.step(&[PlayerInput { fire, ..input }]) {
            match e {
                SimEvent::ShotFired { .. } => {
                    shots += 1;
                    first.get_or_insert(t);
                }
                SimEvent::Hit {
                    target: Target::Avatar(DUMMY),
                    damage,
                    ..
                } => dmg.push(damage),
                SimEvent::Killed {
                    victim: DUMMY,
                    headshot,
                    ..
                } => return (shots, t - first.unwrap(), headshot, dmg),
                _ => {}
            }
        }
    }
    panic!("dummy survived {max_ticks} ticks: {shots} shots, damages {dmg:?}");
}

const CHEST: f32 = 0.66; // body capsule centre (0.6963 * 0.95)
const HEAD: f32 = 1.40; // head sphere (inferred) centre 1.375, radius 0.152

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn classic_kit_in_practice() {
    // brainstorm.md §1.16 / combat.md §3.2: pickaxe, Default Shotgun, Default AR, Default Sniper; 4 slots
    let (w, p) = world_with_player("Practice", 1);
    let ids: Vec<&str> = w.cfg.kit.iter().map(|d| d.asset.as_str()).collect();
    assert_eq!(
        ids,
        [
            "Default Pickaxe",
            "Default Shotgun",
            "Default Assault Rifle",
            "Default Sniper"
        ]
    );
    let a = w.avatar(p).unwrap();
    // modes.md §8.1: health/armor 100/100
    assert_eq!(
        (a.health, a.armor, a.max_health, a.max_armor),
        (100, 100, 100, 100)
    );
    assert_eq!(
        a.weapons.iter().map(|w| w.magazine).collect::<Vec<_>>(),
        [0, 5, 30, 1]
    );
    // dummies: StartingBotHealth / StartingBotArmor 100 %
    assert_eq!(
        (
            w.avatar(DUMMY).unwrap().health,
            w.avatar(DUMMY).unwrap().armor
        ),
        (100, 100)
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn ar_body_ttk() {
    // combat.md §8: Default AR 30 dmg, 333.33 RPM (0.18 s); 200 HP+armor -> 7 body shots, 6 intervals
    // = 1.08 s, quantised to the 0.05 s step with the cooldown remainder carried: 22 ticks.
    let (mut w, p) = duel(2, 5.0);
    let (shots, ticks, head, dmg) = shoot_until_dead(&mut w, p, CHEST, false, 200);
    assert_eq!((shots, ticks, head), (7, 22, false));
    assert!(dmg.iter().all(|&d| d == 30), "{dmg:?}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn ar_headshot_ttk() {
    // headshot x2 = 60 -> 4 shots, 3 intervals = 0.54 s -> 11 ticks
    let (mut w, p) = duel(2, 5.0);
    let (shots, ticks, head, dmg) = shoot_until_dead(&mut w, p, HEAD, true, 200);
    assert_eq!((shots, ticks, head), (4, 11, true));
    assert_eq!(dmg, [60, 60, 60, 60]);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn ar_falloff_at_range() {
    // combat.md §3.4: AR range 180, full damage to 45 m; at 60 m mult = 1 - 15/135 = 0.889 -> 26.67 -> 27
    let (mut w, p) = duel(2, 60.0);
    let to = dummy_pos(&w) + Vec3::Y * CHEST;
    let i = PlayerInput {
        fire: true,
        aim: true,
        ..aim_input(&w, p, to)
    };
    let ev = run(&mut w, i, 1);
    let hit = ev.iter().find_map(|e| match e {
        SimEvent::Hit {
            target: Target::Avatar(DUMMY),
            damage,
            distance,
            ..
        } => Some((*damage, *distance)),
        _ => None,
    });
    let (dmg, dist) = hit.expect("hit at 60 m");
    assert!((dist - 59.75).abs() < 0.3, "{dist}");
    assert_eq!(dmg, 27);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn shotgun_ttk() {
    // combat.md §8: Default Shotgun 10 pellets x 10, full damage to 5.7 m; 2 shots, 60/46.15 = 1.3 s = 26 ticks
    let (mut w, p) = duel(1, 3.0);
    let (shots, ticks, _, dmg) = shoot_until_dead(&mut w, p, CHEST, false, 200);
    assert_eq!((shots, ticks), (2, 26));
    assert_eq!(dmg, [100, 100]);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn sniper_ttk() {
    // combat.md §8: Default Sniper 125, x2 head, 1-round magazine, reload 3 s.
    // Body: 2 shots with a 3 s reload in between (60 ticks); head: 250 one-shots.
    let (mut w, p) = duel(3, 20.0);
    let (shots, ticks, _, dmg) = shoot_until_dead(&mut w, p, CHEST, true, 400);
    assert_eq!((shots, ticks), (2, 60));
    assert_eq!(dmg, [125, 125]);
    let (mut w, p) = duel(3, 20.0);
    let (shots, ticks, head, dmg) = shoot_until_dead(&mut w, p, HEAD, true, 50);
    assert_eq!((shots, ticks, head, dmg), (1, 0, true, vec![250]));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn pickaxe_ttk() {
    // combat.md §3.1: DamageScalesWithPlayerHP: (100 + 100) * 10 / 100 = 20 per swing, 100 RPM (0.6 s)
    // -> 10 swings, 9 intervals = 5.4 s = 108 ticks
    let (mut w, p) = duel(0, 1.5);
    let (shots, ticks, _, dmg) = shoot_until_dead(&mut w, p, CHEST, false, 400);
    assert_eq!((shots, ticks), (10, 108));
    assert!(dmg.iter().all(|&d| d == 20));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn armor_absorbs_first() {
    // player.md §6.1: armor first, overflow into health
    let (mut w, p) = duel(2, 5.0);
    let to = dummy_pos(&w) + Vec3::Y * CHEST;
    let i = PlayerInput {
        fire: true,
        ..aim_input(&w, p, to)
    };
    let ev = run(&mut w, i, 16);
    let dmg: Vec<(i32, i32, i32, i32)> = ev
        .iter()
        .filter_map(|e| match e {
            SimEvent::Damaged {
                victim: DUMMY,
                health_lost,
                armor_lost,
                health,
                armor,
                ..
            } => Some((*health_lost, *armor_lost, *health, *armor)),
            _ => None,
        })
        .collect();
    assert_eq!(
        &dmg[..4],
        &[
            (0, 30, 100, 70),
            (0, 30, 100, 40),
            (0, 30, 100, 10),
            (20, 10, 80, 0)
        ]
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn dummy_respawns_after_5_s() {
    // modes.md §8.2: AimTrainer dummies `_shouldRespawn` after 5 s = 100 ticks, back at full health
    let (mut w, p) = duel(3, 20.0);
    let to = dummy_pos(&w) + Vec3::Y * HEAD;
    let mut killed = None;
    for t in 0..200 {
        for e in w.step(&[PlayerInput {
            fire: t == 0,
            aim: true,
            ..aim_input(&w, p, to)
        }]) {
            match e {
                SimEvent::Killed { victim: DUMMY, .. } => killed = Some(t),
                SimEvent::Respawned { player: DUMMY, pos } => {
                    assert_eq!(t - killed.unwrap(), 100);
                    assert_eq!(pos, Vec3::new(67.68, 0.0, -50.0));
                    let d = w.avatar(DUMMY).unwrap();
                    assert!(d.alive && d.health == 100 && d.armor == 100);
                    return;
                }
                _ => {}
            }
        }
        assert!(killed.is_none() || !w.avatar(DUMMY).unwrap().alive || t == killed.unwrap() + 100);
    }
    panic!("no respawn");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn shots_stop_at_the_ground_and_tap_fire_needs_a_new_press() {
    let (mut w, p) = duel(3, 20.0);
    let down = PlayerInput {
        fire: true,
        aim: true,
        pitch: -1.2,
        yaw: w.avatar(p).unwrap().yaw,
        player: p,
        ..Default::default()
    };
    let ev = run(&mut w, down, 80);
    let shots = ev
        .iter()
        .filter(|e| matches!(e, SimEvent::ShotFired { .. }))
        .count();
    // Default Sniper `can_hold_to_fire` false: holding fires once
    assert_eq!(shots, 1);
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Hit {
            target: Target::World,
            damage: 0,
            ..
        }
    )));
}

/// Teleports `p` to height `y` above the ground (not grounded) and returns the events until it lands.
fn drop_from(w: &mut World, p: u32, y: f32) -> Vec<SimEvent> {
    let a = &mut w.avatars[p as usize];
    a.pos.y = y;
    a.grounded = false;
    a.fall_start_y = Some(y);
    let yaw = a.yaw;
    let mut ev = Vec::new();
    for _ in 0..200 {
        ev.extend(w.step(&[PlayerInput {
            player: p,
            yaw,
            ..Default::default()
        }]));
        if ev.iter().any(|e| matches!(e, SimEvent::Landed { .. })) {
            break;
        }
    }
    ev
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn fall_damage_follows_the_curve_and_pierces_armor() {
    // player.md §3.4: free to 12.6 m; damage = (int)(curve((drop - 12.6) / 9.9) * 100), pierces armor.
    // Fall damage on (65 modes have it; Practice not).
    let (mut w, p) = fall_damage_world(5);
    assert!(w.cfg.mode.is_fall_damage_enabled);
    run(
        &mut w,
        PlayerInput {
            player: p,
            ..Default::default()
        },
        45,
    ); // land + 2 s immunity
    let rest = w.avatar(p).unwrap().pos.y;
    let ev = drop_from(&mut w, p, rest + 17.55);
    let drop = ev
        .iter()
        .find_map(|e| {
            if let SimEvent::Landed { drop, .. } = e {
                Some(*drop)
            } else {
                None
            }
        })
        .unwrap();
    assert!((drop - 17.55).abs() < 1e-3, "{drop}");
    let f = &w.cfg.player.fall_damage;
    let want = (f.curve.evaluate((drop - 12.6) / 9.9) * 100.0) as i32;
    assert!((49..=51).contains(&want), "{want}"); // curve(0.5) ~ 0.50
    assert!(ev.contains(&SimEvent::Damaged {
        victim: p,
        attacker: None,
        cause: DamageCause::Fall,
        health_lost: want,
        armor_lost: 0,
        health: 100 - want,
        armor: 100
    }));
    // 12 m: free
    let rest = w.avatar(p).unwrap().pos.y;
    let ev = drop_from(&mut w, p, rest + 12.0);
    assert!(!ev.iter().any(|e| matches!(e, SimEvent::Damaged { .. })));
    // Practice: off
    let (mut w, p) = world_with_player("Practice", 5);
    run(
        &mut w,
        PlayerInput {
            player: p,
            ..Default::default()
        },
        45,
    );
    let ev = drop_from(&mut w, p, 40.0);
    assert!(!ev.iter().any(|e| matches!(e, SimEvent::Damaged { .. })));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn lethal_fall_respawn_after_2_s_with_immunity() {
    // player.md §6.2: respawn after max(RespawnDelay, 2 s); immunity `ImmunityTime` after (re)spawn
    let (mut w, p) = fall_damage_world(5);
    let idle = PlayerInput {
        player: p,
        ..Default::default()
    };
    // spawn immunity (2 s = 40 ticks) ignores a lethal fall (26 m lands after ~32 ticks)
    let ev = drop_from(&mut w, p, 26.0);
    assert!(!ev.iter().any(|e| matches!(e, SimEvent::Damaged { .. })));
    let ev = run(&mut w, idle, 40);
    assert!(ev.contains(&SimEvent::ImmunityEnded { player: p }));
    let ev = drop_from(&mut w, p, 40.0);
    assert!(ev.iter().any(|e| matches!(e, SimEvent::Killed { victim, cause: DamageCause::Fall, killer: None, .. } if *victim == p)));
    let wait =
        rusty1v1_sim::world::ticks((w.cfg.mode.respawn_delay as f32).max(2.0), 0.05) as usize;
    let ev = run(&mut w, idle, wait - 1);
    assert!(!ev.iter().any(|e| matches!(e, SimEvent::Respawned { .. })));
    let ev = run(&mut w, idle, 1);
    assert!(
        ev.iter()
            .any(|e| matches!(e, SimEvent::Respawned { player, .. } if *player == p)),
        "{ev:?}"
    );
    let a = w.avatar(p).unwrap();
    assert_eq!(
        (a.health, a.armor, a.immune_ticks),
        (100, w.cfg.mode.respawn_starting_armor, 40)
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn reload_refills_and_unlimited_ammo_keeps_reserve() {
    // combat.md §3.2: unlimited ammo in Practice; AR reload 2.24 s (45 ticks at 0.05 s)
    let (mut w, p) = duel(2, 5.0);
    let up = PlayerInput {
        fire: true,
        pitch: 1.2,
        yaw: w.avatar(p).unwrap().yaw,
        player: p,
        ..Default::default()
    };
    let ev = run(&mut w, up, 200);
    let fired = ev
        .iter()
        .filter(|e| matches!(e, SimEvent::ShotFired { .. }))
        .count();
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::Reloaded { magazine: 30, .. })));
    assert!(fired > 30, "{fired}");
    let wpn = &w.avatar(p).unwrap().weapons[2];
    assert_eq!(wpn.reserve, 270);
}
