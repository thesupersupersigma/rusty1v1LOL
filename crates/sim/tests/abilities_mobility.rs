//! The mobility family (Task 16 B1, `abilities/mobility.rs`): Dash and On The Run, Leap and Death From Above, Bat
//! Swarm and The Thirst, Shadow Clone and Ambush, Sprint, Slice. Level-10 numbers from `abilities.ron`, worked out by
//! hand in each test (f32 sums of `dt` = 0.05 checked where a threshold depends on them).
mod common;

use common::*;
use glam::Vec3;
use rusty1v1_sim::abilities::{self, mobility, AbilityEvent, StatusKind};
use rusty1v1_sim::event::Target;
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};
use std::f32::consts::FRAC_PI_2;

/// Facing +X (`place`'s yaw).
const EAST: f32 = -FRAC_PI_2;

fn champ(id: &str) -> (World, EntityId) {
    let (mut w, p) = world_with_player("Practice", 1);
    w.set_champion(p, id, 10);
    place(&mut w, p, 0.0, 0.0);
    (w, p)
}

fn inp(p: EntityId) -> PlayerInput {
    PlayerInput {
        player: p,
        yaw: EAST,
        ..Default::default()
    }
}

fn press(p: EntityId) -> PlayerInput {
    PlayerInput {
        ability: Some(0),
        ..inp(p)
    }
}

fn mob(ev: &[SimEvent], want: mobility::Event) -> bool {
    ev.iter().any(
        |e| matches!(e, SimEvent::Ability { what: AbilityEvent::Mobility(m), .. } if *m == want),
    )
}

fn state(w: &World, p: EntityId) -> mobility::Player {
    w.abilities.as_ref().unwrap().mobility.players[&p].clone()
}

/// A second player standing at `x` on the ground, facing `yaw`, without spawn immunity.
fn other(w: &mut World, x: f32, yaw: f32) -> EntityId {
    let q = w.add_player(&mut Vec::new());
    place(w, q, x, 0.0);
    let a = &mut w.avatars[q as usize];
    a.immune_ticks = 0;
    a.yaw = yaw;
    q
}

/// Puts ability `id` of `abilities.ron` in slot 0 (Sprint and Slice belong to no champion).
fn give(w: &mut World, p: EntityId, id: &str) {
    let a = data().abilities.by_id(id).unwrap().0 as u16;
    let s = &mut abilities::kit_mut(w, p).unwrap().slots[0];
    (s.ability, s.stock, s.max_stock) = (Some(a), 1, 1);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn dash_moves_nine_and_three_quarter_metres_then_keeps_the_input() {
    // Dash level 10: Distance 9, Speed 65 → 9 / 65 = 0.138 s; `UpdateDuration` ends it once 3 ticks have passed
    // (0.15 >= 0.138): 3 x 65 x 0.05 = 9.75 m. Moving right (move_x 1) facing +X: the direction is the body's right,
    // +Z, and the dash ends with the velocity `TransformDirection(1, 0, 0)` = (0, 0, 1).
    let (mut w, p) = champ("lol.1v1.champions.quick");
    let z0 = w.avatars[p as usize].pos.z;
    let right = PlayerInput {
        move_x: 1.0,
        ..inp(p)
    };
    let ev = w.step(&[PlayerInput {
        ability: Some(0),
        ..right
    }]);
    assert!(mob(&ev, mobility::Event::Dash { on: true }));
    let a = &w.avatars[p as usize];
    assert!((a.pos.z - z0 - 3.25).abs() < 1e-3, "{}", a.pos.z);
    assert!((a.vel - Vec3::new(0.0, 0.0, 65.0)).length() < 1e-3);
    w.step(&[right]);
    let ev = w.step(&[right]);
    assert!(mob(&ev, mobility::Event::Dash { on: false }));
    let a = &w.avatars[p as usize];
    assert!((a.pos.z - z0 - 9.75).abs() < 1e-3, "{}", a.pos.z);
    assert!((a.vel - Vec3::Z).length() < 1e-5, "{:?}", a.vel);
    // Without input: the body's forward (+X), and it ends at rest.
    let (mut w, p) = champ("lol.1v1.champions.quick");
    run(&mut w, press(p), 1);
    run(&mut w, inp(p), 2);
    let a = &w.avatars[p as usize];
    assert!((a.pos.x - 9.75).abs() < 1e-3, "{}", a.pos.x);
    assert!(a.vel.length() < 1e-5);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn on_the_run_after_six_seconds_out_of_combat_until_a_shot() {
    // On The Run level 10: TimeUntilTrigger 6 s, SpeedMultiplier 45 %. Both clocks start at 0 with the player and
    // count 0.05 a step: the f32 sum reaches 6.0 at step 120.
    let (mut w, p) = champ("lol.1v1.champions.quick");
    let boosted = |w: &World| abilities::has_status(w, p, StatusKind::Speed);
    run(&mut w, inp(p), 119);
    assert!(!boosted(&w));
    let ev = w.step(&[inp(p)]);
    assert!(mob(&ev, mobility::Event::Boost { on: true }));
    let k = abilities::kit(&w, p).unwrap();
    assert_eq!(k.statuses[0].amount, 45.0);
    // A shot (`FireWeaponRemote`: `TimeSinceAttacked = 0`) puts the player back in combat: the next step drops it.
    run(
        &mut w,
        PlayerInput {
            slot: Some(2),
            ..inp(p)
        },
        20,
    );
    let fire = PlayerInput {
        fire: true,
        ..inp(p)
    };
    let mut ev = Vec::new();
    for _ in 0..40 {
        ev.extend(w.step(&[fire]));
        if mob(&ev, mobility::Event::Boost { on: false }) {
            break;
        }
    }
    assert!(ev.iter().any(|e| matches!(e, SimEvent::ShotFired { .. })));
    assert!(mob(&ev, mobility::Event::Boost { on: false }));
    assert!(!boosted(&w));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn leap_launches_and_refills_the_magazines_without_fall_damage() {
    // Leap level 10: LeapHeight 22.5, LeapDistance 4, ReloadPercentage 100, `_airControlOverrideDuration` 0.8 s.
    let (mut w, p) = fall_damage_world(1);
    w.set_champion(p, "lol.1v1.champions.violet", 10);
    place(&mut w, p, 0.0, 0.0);
    for s in &mut w.avatars[p as usize].weapons {
        s.magazine = 0;
    }
    let (y0, h0) = (w.avatars[p as usize].pos.y, w.avatars[p as usize].health);
    let ev = w.step(&[press(p)]);
    assert!(mob(&ev, mobility::Event::Leap));
    // `CustomJump`: velocity (4, 22.5, 0) facing +X, then one step of gravity and extra gravity:
    // 22.5 + (-9.81 - 10) x 0.05 = 21.5095; up 21.5095 x 0.05 = 1.0755 m, east 4 x 0.05 = 0.2 m.
    let a = &w.avatars[p as usize];
    assert!((a.vel.y - 21.5095).abs() < 1e-3, "{}", a.vel.y);
    assert!((a.pos.y - y0 - 1.0755).abs() < 1e-3);
    assert!((a.pos.x - 0.2).abs() < 1e-4);
    // `ForceReload(100)`: min(size - 0, floor(size x 1.0)) = a full magazine (unlimited ammo in Practice).
    for s in &a.weapons {
        let d = &w.cfg.kit[s.def];
        if d.uses_ammo {
            assert_eq!(
                s.magazine,
                rusty1v1_sim::combat::level(d).ammo.magazine_size
            );
        }
    }
    // Air control 0 for 16 ticks: the 4 m/s holds whatever the input (here backwards).
    let back = PlayerInput {
        move_y: -1.0,
        ..inp(p)
    };
    run(&mut w, back, 10);
    assert_eq!(w.avatars[p as usize].vel.x, 4.0);
    run(&mut w, back, 10);
    assert!(w.avatars[p as usize].vel.x < 4.0, "air control is back");
    // The ~12.8 m high arc lands without fall damage (`ResetLastYPosition`).
    let mut landed = false;
    for _ in 0..120 {
        let ev = w.step(&[inp(p)]);
        landed |= ev.iter().any(|e| matches!(e, SimEvent::Landed { .. }));
    }
    assert!(landed);
    assert_eq!(w.avatars[p as usize].health, h0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn death_from_above_slows_a_fall_while_aiming() {
    // Level 10: GravityMultiplier 0.015, SpeedMultiplier 0.15, SlowDownDuration 3 s, PlayerKnockbackMultiplier 0.1.
    let (mut w, p) = champ("lol.1v1.champions.violet");
    // The rifle out, a step on the ground (the landing makes the slow fall available), then the leap.
    run(
        &mut w,
        PlayerInput {
            slot: Some(2),
            ..inp(p)
        },
        20,
    );
    assert!(state(&w, p).slow_ready);
    w.step(&[press(p)]);
    run(&mut w, inp(p), 2);
    let before = w.avatars[p as usize].vel;
    let aim = PlayerInput {
        aim: true,
        ..inp(p)
    };
    let ev = w.step(&[aim]);
    assert!(mob(&ev, mobility::Event::SlowFall { on: true }));
    // The step's motion first, then `velocity *= 0.15` when the aim starts.
    let v = w.avatars[p as usize].vel;
    assert!((v.x - before.x * 0.15).abs() < 1e-4, "{v:?} {before:?}");
    // Then only the extra gravity, x 0.015, pulls: -10 x 0.015 x 0.05 = -0.0075 a step; air control 0.
    w.step(&[aim]);
    let v2 = w.avatars[p as usize].vel;
    assert!((v2.y - (v.y - 0.0075)).abs() < 1e-5, "{} {}", v.y, v2.y);
    assert_eq!(v2.x, v.x);
    assert_eq!(mobility::knockback_multiplier(&w, p), 0.1);
    // A knockback is a tenth: force 100 up on mass m adds 10 / m.
    let m = w.cfg.player.body.mass * 1.0;
    let k = w.cfg.player.knockback.multiplier;
    let vy = w.avatars[p as usize].vel.y;
    rusty1v1_sim::projectile::knockback(&mut w, p, Vec3::new(0.0, 100.0, 0.0));
    let keep = w.cfg.player.knockback.air_velocity_keep;
    assert!((w.avatars[p as usize].vel.y - (vy * keep + 100.0 * k * 0.1 / m)).abs() < 1e-4);
    // `_slowDownTimer`: 3.0 minus 0.05 a step reaches <= 0 at the 61st step after it started (f32: 60 leave 1.7e-6);
    // one step ran above.
    run(&mut w, aim, 59);
    assert!(state(&w, p).slow);
    w.step(&[aim]);
    assert!(!state(&w, p).slow);
    // Used up until the next landing: aiming again in the air does nothing.
    run(&mut w, inp(p), 1);
    let ev = run(&mut w, aim, 1);
    assert!(!mob(&ev, mobility::Event::SlowFall { on: true }));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn death_from_above_ends_when_the_aim_stops() {
    let (mut w, p) = champ("lol.1v1.champions.violet");
    run(
        &mut w,
        PlayerInput {
            slot: Some(2),
            ..inp(p)
        },
        20,
    );
    w.step(&[press(p)]);
    let aim = PlayerInput {
        aim: true,
        ..inp(p)
    };
    run(&mut w, aim, 3);
    assert!(state(&w, p).slow);
    // Rewired's short press holds the aim a few ticks after the release, then `AimStateChanged(false)`.
    let ev = run(&mut w, inp(p), 10);
    assert!(mob(&ev, mobility::Event::SlowFall { on: false }));
    assert!(!state(&w, p).slow);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn bat_swarm_flies_immune_and_cancels_on_its_key() {
    // Level 10: Duration 4 s, FlySpeedBonusPercent 65, InitialSpeedBurstPercent 100 over 1 s; strafeSprintSpeed 6:
    // target 1.65 x 6 = 9.9 m/s, start 9.9 + 6 = 15.9 m/s, `Lerp(15.9, 9.9, time)`.
    let (mut w, p) = champ("lol.1v1.champions.fang");
    let q = other(&mut w, 20.0, EAST);
    let fwd = PlayerInput {
        move_y: 1.0,
        ..inp(p)
    };
    let ev = w.step(&[PlayerInput {
        ability: Some(0),
        ..fwd
    }]);
    assert!(mob(&ev, mobility::Event::Swarm { on: true }));
    // Step 1 at 15.9: 0.795 m; step 2 at 15.9 - 6 x 0.05 = 15.6: 0.78 m. Gravity off, the height kept.
    let (x1, y1) = (w.avatars[p as usize].pos.x, w.avatars[p as usize].pos.y);
    assert!((x1 - 0.795).abs() < 1e-4, "{x1}");
    w.step(&[fwd]);
    assert!((w.avatars[p as usize].pos.x - x1 - 0.78).abs() < 1e-4);
    assert_eq!(w.avatars[p as usize].pos.y, y1);
    // Looking 30 deg up flies up the camera's forward: 15.3 x sin 30 = 7.65 m/s up.
    w.step(&[PlayerInput {
        pitch: 30f32.to_radians(),
        ..fwd
    }]);
    assert!((w.avatars[p as usize].vel.y - 15.3 * 0.5).abs() < 1e-3);
    // Immune, intangible to shots, not a bot's target, weapons away (`ChannelAbility`).
    assert!(abilities::immune(&w, p));
    assert!(mobility::intangible(&w, p) && !mobility::targettable(&w, p));
    assert!(abilities::channeling(&w, p));
    let swarm = abilities::kit(&w, p).unwrap().slots[0].ability.unwrap();
    assert_eq!(
        abilities::hit_player(&mut w, q, p, swarm, 1.0, 0.0, &mut Vec::new()),
        0
    );
    // `Ability1` again: `ActiveAbilityFailed` and `CancelActiveAbility`; the cooldown (12 s) starts at once.
    let ev = w.step(&[press(p)]);
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Ability {
            what: AbilityEvent::Failed { slot: 0 },
            ..
        }
    )));
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Ability {
            what: AbilityEvent::Cancelled { slot: 0 },
            ..
        }
    )));
    assert!(mob(&ev, mobility::Event::Swarm { on: false }));
    let s = &abilities::kit(&w, p).unwrap().slots[0];
    assert_eq!((s.activated, s.stock, s.cooldown), (false, 0, 12.0));
    assert!(!abilities::immune(&w, p) && mobility::targettable(&w, p));
    assert!(!abilities::channeling(&w, p));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn bat_swarm_ends_after_its_duration() {
    // 4 s = 80 ticks: performed at tick 0, it ends in the step of tick 80 with the slot.
    let (mut w, p) = champ("lol.1v1.champions.fang");
    w.step(&[press(p)]);
    let mut ended = None;
    for _ in 0..100 {
        let ev = w.step(&[inp(p)]);
        if mob(&ev, mobility::Event::Swarm { on: false }) {
            ended = Some(w.tick - 1);
            break;
        }
    }
    assert_eq!(ended, Some(80));
    assert!(!mobility::intangible(&w, p));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_thirst_heals_fifteen_percent_of_the_hit() {
    // DamageSiphonPercent 15: Max(RoundToInt(damage x 0.15), 1), banker's rounding, health only.
    let (mut w, p) = champ("lol.1v1.champions.fang");
    let q = other(&mut w, 5.0, EAST);
    let id = abilities::kit(&w, p).unwrap().slots[0].ability.unwrap();
    w.avatars[p as usize].health = 50;
    let hit = |w: &mut World, flat: f32| {
        abilities::hit_player(w, p, q, id, 0.0, flat, &mut Vec::new());
        w.avatars[p as usize].health
    };
    // 20 x 0.15 = 3 → 53; 5 x 0.15 = 0.75 → 1 → 54; 10 → 1.5 → 2 → 56; 30 → 4.5 → 4 (to even) → 60.
    assert_eq!(hit(&mut w, 20.0), 53);
    assert_eq!(hit(&mut w, 5.0), 54);
    assert_eq!(hit(&mut w, 10.0), 56);
    assert_eq!(hit(&mut w, 30.0), 60);
    // The hit's damage counts, not what was left: 30 on 10 health and no armor still heals 4.
    let v = &mut w.avatars[q as usize];
    (v.health, v.armor) = (10, 0);
    assert_eq!(hit(&mut w, 30.0), 64);
    // Up to the max health, never into the armor.
    w.avatars[p as usize].health = w.avatars[p as usize].max_health - 1;
    let q2 = other(&mut w, -5.0, EAST);
    let armor = w.avatars[p as usize].armor;
    abilities::hit_player(&mut w, p, q2, id, 0.0, 40.0, &mut Vec::new());
    assert_eq!(
        w.avatars[p as usize].health,
        w.avatars[p as usize].max_health
    );
    assert_eq!(w.avatars[p as usize].armor, armor);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn shadow_clone_teleports_hides_and_leaves_a_decoy() {
    // Level 10: TeleportDistance 7, InvisibilityDuration 1.5 s (30 ticks), SpeedMultiplier 30, DecoyDuration 3 s
    // (60 ticks), ReappearDuration 0.5 s (the channel: 2 s).
    let (mut w, p) = champ("lol.1v1.champions.shadow");
    let ev = w.step(&[press(p)]);
    let decoy = w.abilities.as_ref().unwrap().mobility.decoys[0].clone();
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Ability {
            what: AbilityEvent::Mobility(mobility::Event::Teleport { decoy: 0, .. }),
            ..
        }
    )));
    // Standing still: the forward (+X), nothing in the way: 7 m.
    assert!((w.avatars[p as usize].pos.x - 7.0).abs() < 1e-3);
    assert!(decoy.pos.x.abs() < 1e-3);
    assert!(abilities::has_status(&w, p, StatusKind::Invisible));
    assert!(!mobility::targettable(&w, p));
    let k = abilities::kit(&w, p).unwrap();
    assert!(k
        .statuses
        .iter()
        .any(|s| s.kind == StatusKind::Speed && s.amount == 30.0));
    assert!((k.channel - (2.0 - 0.05)).abs() < 1e-4);
    // The owner's own shots pass through the decoy; an enemy's ray hits it.
    let q = other(&mut w, 0.0, EAST);
    w.avatars[q as usize].pos.z = 10.0;
    let c = decoy.pos + Vec3::Y;
    assert!(mobility::decoy_ray(&w, p, c - Vec3::Z * 5.0, Vec3::Z, 20.0).is_none());
    assert!(mobility::decoy_ray(&w, q, c + Vec3::Z * 5.0, -Vec3::Z, 20.0).is_some());
    // Visible again in the step of tick 30.
    let ev = run(&mut w, inp(p), 30);
    assert!(mob(&ev, mobility::Event::Reappear));
    assert!(!abilities::has_status(&w, p, StatusKind::Invisible));
    assert!(mobility::targettable(&w, p));
    // The decoy dissipates at tick 60.
    let ev = run(&mut w, inp(p), 30);
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Ability {
            what: AbilityEvent::Mobility(mobility::Event::Dissipate { decoy: 0, .. }),
            ..
        }
    )));
    assert!(w.abilities.as_ref().unwrap().mobility.decoys.is_empty());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn an_enemy_shot_dissipates_the_decoy() {
    let (mut w, p) = champ("lol.1v1.champions.shadow");
    let q = other(&mut w, 0.0, EAST);
    w.avatars[q as usize].pos.z = 8.0;
    w.step(&[press(p), inp(q)]);
    let c = w.abilities.as_ref().unwrap().mobility.decoys[0].pos + Vec3::Y;
    run(
        &mut w,
        PlayerInput {
            slot: Some(2),
            ..inp(q)
        },
        20,
    );
    let shoot = PlayerInput {
        fire: true,
        ..aim_input(&w, q, c)
    };
    let mut ev = Vec::new();
    for _ in 0..10 {
        ev.extend(w.step(&[inp(p), shoot]));
    }
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Hit {
            target: Target::Decoy(0),
            ..
        }
    )));
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Ability {
            what: AbilityEvent::Mobility(mobility::Event::Dissipate { decoy: 0, .. }),
            ..
        }
    )));
    assert!(w.abilities.as_ref().unwrap().mobility.decoys.is_empty());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn ambush_adds_thirty_percent_from_behind() {
    // BonusDamageMultiplier 0.3 within BackAttackAngle 60 deg of the victim's back.
    let (mut w, p) = champ("lol.1v1.champions.shadow");
    let behind = other(&mut w, 6.0, EAST);
    let facing = other(&mut w, 6.0, -EAST);
    w.avatars[facing as usize].pos.z = 3.0;
    let hit = |v: EntityId| w.avatars[v as usize].pos + Vec3::Y;
    // 20 + round(20 x 0.3 = 6) = 26; 2 + ceil(0.6) = 3 (below 1 it is ceil).
    assert_eq!(abilities::damage_bonus(&w, p, behind, hit(behind), 20), 26);
    assert_eq!(abilities::damage_bonus(&w, p, behind, hit(behind), 2), 3);
    // From the front: nothing.
    let at = hit(facing);
    assert_eq!(abilities::damage_bonus(&w, p, facing, at, 20), 20);
    // Not the victim's passive: a Shadow hit from behind by a Quick player gets nothing.
    assert_eq!(abilities::damage_bonus(&w, behind, p, hit(p), 20), 20);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn sprint_is_faster_for_four_seconds() {
    // Sprint level 10: SpeedBonusPercentage 160 for SpeedDuration 4 s (80 ticks); `IDurationAbility`.
    let (mut w, p) = champ("lol.1v1.champions.quick");
    give(&mut w, p, "lol.1v1.abilities.sprint");
    let ev = w.step(&[press(p)]);
    assert!(mob(&ev, mobility::Event::Sprint { on: true }));
    let speed = |w: &World| {
        abilities::kit(w, p)
            .unwrap()
            .statuses
            .iter()
            .find(|s| s.kind == StatusKind::Speed && s.amount == 160.0)
            .is_some()
    };
    assert!(speed(&w));
    run(&mut w, inp(p), 79);
    assert!(speed(&w));
    let ev = w.step(&[inp(p)]);
    assert!(mob(&ev, mobility::Event::Sprint { on: false }));
    assert!(!speed(&w));
    assert!(!abilities::kit(&w, p).unwrap().slots[0].activated);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn slice_cuts_the_players_its_casts_reach() {
    // Slice level 10: Distance 10, Speed 70 (3 ticks: 10.5 m), SliceHitboxSize 1, PostDashActionDelay 0.35. The casts start one step ahead (3.5 m) and reach 7 m: a player
    // 5 m ahead is cut, one 1.5 m ahead is not (the original's `_previousPosition` never moves).
    let (mut w, p) = champ("lol.1v1.champions.quick");
    give(&mut w, p, "lol.1v1.abilities.slice");
    let far = other(&mut w, 5.0, EAST);
    let near = other(&mut w, 1.5, EAST);
    w.avatars[near as usize].pos.z = 0.0;
    let ev = w.step(&[press(p), inp(far), inp(near)]);
    assert!(mob(&ev, mobility::Event::SliceHit { target: far }));
    // The cut deals nothing: `SliceAbility` is no `IDamagingAbility`, the original's damage call throws on the null.
    assert!(!ev.iter().any(|e| matches!(
        e,
        SimEvent::Ability {
            what: AbilityEvent::Hit { .. },
            ..
        }
    )));
    assert!(w.avatars[far as usize].alive);
    // The first slice channels the last one's 0 s + 0.35 s.
    assert!((abilities::kit(&w, p).unwrap().channel - 0.35).abs() < 1e-6);
    run(&mut w, inp(p), 2);
    assert!(w.avatars[near as usize].alive);
    let a = &w.avatars[p as usize];
    assert!((a.pos.x - 10.5).abs() < 1e-3, "{}", a.pos.x);
    assert_eq!(a.vel, Vec3::ZERO);
    assert!((state(&w, p).slice_duration - 10.0 / 70.0).abs() < 1e-6);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn bots_skip_an_invisible_player() {
    let (mut w, p) = champ("lol.1v1.champions.shadow");
    assert!(mobility::targettable(&w, p));
    w.step(&[press(p)]);
    assert!(!mobility::targettable(&w, p));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn mobility_is_deterministic_and_restored_from_the_state() {
    let script = |w: &mut World, ids: &[EntityId]| {
        for t in 0..140u32 {
            let inputs: Vec<PlayerInput> = ids
                .iter()
                .map(|&p| PlayerInput {
                    ability: (t % 23 == 0).then_some(0),
                    move_y: 1.0,
                    aim: t % 30 > 15,
                    ..inp(p)
                })
                .collect();
            w.step(&inputs);
        }
    };
    let make = || {
        let (mut w, p) = champ("lol.1v1.champions.shadow");
        let mut ids = vec![p];
        for (i, c) in ["fang", "violet", "quick"].iter().enumerate() {
            let q = other(&mut w, 0.0, EAST);
            w.avatars[q as usize].pos.z = 4.0 * (i + 1) as f32;
            w.set_champion(q, &format!("lol.1v1.champions.{c}"), 10);
            ids.push(q);
        }
        (w, ids)
    };
    let (mut a, ids) = make();
    let (mut b, _) = make();
    script(&mut a, &ids);
    script(&mut b, &ids);
    assert_eq!(a.state_hash(), b.state_hash());
    let (mut c, _) = make();
    c.set_state(a.state());
    assert_eq!(c.state_hash(), a.state_hash());
    let next: Vec<PlayerInput> = ids.iter().map(|&p| press(p)).collect();
    a.step(&next);
    c.step(&next);
    assert_eq!(c.state_hash(), a.state_hash());
}
