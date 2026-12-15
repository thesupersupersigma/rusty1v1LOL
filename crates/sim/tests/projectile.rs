//! Projectile weapons, explosions, explosive props and WeaponTest's moving platform (Task 13,
//! `crates/sim/src/projectile.rs`) against the original's numbers (`docs/map/combat.md` §3.1, §3.7).
mod common;
use common::*;
use glam::Vec3;
use rusty1v1_sim::combat::WeaponState;
use rusty1v1_sim::data::building::BuildingType;
use rusty1v1_sim::event::{DamageCause, Target};
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};

const DUMMY: EntityId = 0; // maps/practice.ron dummy 0 at (67.68, 0, -50)

/// Puts weapon `id` in a new hotbar slot of `p`, held and ready.
fn give(w: &mut World, p: EntityId, id: &str) -> u8 {
    let def = data().weapons.by_id(id).unwrap().clone();
    let i = match w.cfg.kit.iter().position(|d| d.id == id) {
        Some(i) => i,
        None => {
            w.cfg.kit.push(def);
            w.cfg.kit.len() - 1
        }
    };
    let ws = WeaponState::new(i, &w.cfg.kit[i], true, 100.0);
    let a = &mut w.avatars[p as usize];
    a.weapons.push(ws);
    a.slot = (a.weapons.len() - 1) as u8;
    a.immune_ticks = 0;
    a.slot
}

fn practice_with(id: &str, dist: f32) -> (World, EntityId) {
    let (mut w, p) = world_with_player("Practice", 31);
    let d = w.avatar(DUMMY).unwrap().pos;
    place(&mut w, p, d.x - dist, d.z);
    give(&mut w, p, id);
    (w, p)
}

/// Fires once at `to` and steps `n` ticks holding the look; returns every event.
fn fire_at(w: &mut World, p: EntityId, to: Vec3, n: usize) -> Vec<SimEvent> {
    let look = aim_input(w, p, to);
    let mut ev = w.step(&[PlayerInput { fire: true, ..look }]);
    ev.extend(run(w, look, n));
    ev
}

fn exploded(ev: &[SimEvent]) -> Vec<Vec3> {
    ev.iter()
        .filter_map(|e| match e {
            SimEvent::Exploded { pos, .. } => Some(*pos),
            _ => None,
        })
        .collect()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn rpg_flies_at_20_and_blasts_the_dummy() {
    let (mut w, p) = practice_with("lol.1v1.weapons.rpg", 10.0);
    let body = w.avatar(DUMMY).unwrap().pos + Vec3::Y;
    let look = aim_input(&w, p, body);
    let ev = w.step(&[PlayerInput { fire: true, ..look }]);
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::ProjectileFired { player, .. } if *player == p)));
    let s = w.projectiles.as_ref().unwrap().shots[0].clone();
    // `ProjectileData.Speed` 20: a tick later it is 1 m along.
    run(&mut w, look, 1);
    let s1 = &w.projectiles.as_ref().unwrap().shots[0];
    assert!((s1.pos.distance(s.start) - 1.0).abs() < 1e-4);
    let ev = run(&mut w, look, 12);
    let at = exploded(&ev);
    assert_eq!(at.len(), 1, "one blast");
    // Weapon damage 60, distance multiplier `1 - (clamp(d, 0, 5) - 0.1) / 119.9` from the blast to the root.
    let d = at[0].distance(w.avatar(DUMMY).unwrap().pos);
    let want = (60.0 * (1.0 - (d.clamp(0.0, 5.0) - 0.1) / 119.9)).round() as i32;
    assert!(ev.iter().any(|e| matches!(e,
        SimEvent::Hit { target: Target::Avatar(DUMMY), damage, .. } if *damage == want)));
    assert!(w.projectiles.as_ref().unwrap().shots.is_empty());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn rpg_at_the_feet_hurts_the_shooter_by_three_quarters_and_pushes() {
    let (mut w, p) = practice_with("lol.1v1.weapons.rpg", 10.0);
    let a = w.avatar(p).unwrap();
    let ground = a.pos + Vec3::new(2.0, 0.0, 0.0);
    let before = (a.health, a.armor);
    let ev = fire_at(&mut w, p, ground, 4);
    assert_eq!(exploded(&ev).len(), 1);
    let (hit, lost) = ev
        .iter()
        .find_map(|e| match e {
            SimEvent::Hit {
                target: Target::Avatar(v),
                damage,
                ..
            } if *v == p => Some(*damage),
            _ => None,
        })
        .zip(ev.iter().find_map(|e| match e {
            SimEvent::Damaged {
                victim,
                health_lost,
                armor_lost,
                cause: DamageCause::Weapon { .. },
                ..
            } if *victim == p => Some(health_lost + armor_lost),
            _ => None,
        }))
        .expect("the shooter is hit");
    // `TakeHit`: `CeilToInt(damage * DamageToSelfMult)`, 0.75 of 60 x the distance multiplier (>= 0.959).
    assert_eq!(lost, hit);
    assert!((44..=45).contains(&hit), "{hit}");
    let a = w.avatar(p).unwrap();
    assert_eq!(before.0 + before.1 - lost, a.health + a.armor);
    assert!(a.knockback > 0.0 || a.vel.y != 0.0, "knocked back");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn grenade_follows_its_closed_form_and_lands() {
    let (mut w, p) = practice_with("lol.1v1.weapons.grenade_launcher", 20.0);
    let far = w.avatar(p).unwrap().pos + Vec3::new(30.0, 3.0, 0.0);
    let look = aim_input(&w, p, far);
    w.step(&[PlayerInput { fire: true, ..look }]);
    let s = w.projectiles.as_ref().unwrap().shots[0].clone();
    run(&mut w, look, 10);
    let s10 = &w.projectiles.as_ref().unwrap().shots[0];
    // Speed 25, acceleration -6 (stops after 4.17 s), gravity 8: `v0 t + a t^2 / 2 - g t^2 / 2`.
    let t = 0.5f32;
    let want = s.start + s.dir * (25.0 * t - 3.0 * t * t) - Vec3::Y * (4.0 * t * t);
    assert!(s10.pos.distance(want) < 1e-3, "{:?} vs {want:?}", s10.pos);
    let ev = run(&mut w, look, 60);
    let at = exploded(&ev);
    assert_eq!(at.len(), 1);
    assert!(at[0].y < 0.3, "it came down on the ground: {:?}", at[0]);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn kunai_headshot_deals_two_and_a_half() {
    let (mut w, p) = practice_with("lol.1v1.weapons.kunai", 8.0);
    let ((ha, hb, hr), _) = w.hitboxes(w.avatar(DUMMY).unwrap());
    // The top of the head capsule: lower, the 0.2 m sphere touches the body capsule first.
    let top = if ha.y > hb.y { ha } else { hb };
    let ev = fire_at(&mut w, p, top + Vec3::Y * hr * 0.8, 6);
    // 18 x 2.5 = 45 within `MaxDamageDistance` 30.
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Hit {
            target: Target::Avatar(DUMMY),
            headshots: 1,
            damage: 45,
            ..
        }
    )));
    assert!(exploded(&ev).is_empty());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn rpg_breaks_a_wall() {
    let (mut w, p) = world_with_player("Practice", 2);
    place(&mut w, p, 40.0, -50.0);
    let yaw = w.avatar(p).unwrap().yaw;
    let ev = w.step(&[PlayerInput {
        player: p,
        yaw,
        build: Some(BuildingType::Wall),
        place: true,
        ..Default::default()
    }]);
    let (pid, at) = ev
        .iter()
        .find_map(|e| match e {
            SimEvent::PieceBuilt { piece, pos, .. } => Some((*piece, *pos)),
            _ => None,
        })
        .expect("a wall");
    // Back off and fire.
    place(&mut w, p, 30.0, -50.0);
    w.step(&[PlayerInput {
        player: p,
        yaw,
        slot: Some(1),
        ..Default::default()
    }]);
    give(&mut w, p, "lol.1v1.weapons.rpg");
    let max = w.pieces[&pid].max_health;
    let mut ev = Vec::new();
    for _ in 0..4 {
        if !w.pieces.contains_key(&pid) {
            break;
        }
        ev.extend(fire_at(&mut w, p, at + Vec3::Y * 1.5, 60));
    }
    let dmg: Vec<i32> = ev
        .iter()
        .filter_map(|e| match e {
            SimEvent::PieceDamaged { piece, damage, .. } if *piece == pid => Some(*damage),
            _ => None,
        })
        .collect();
    // `DamageToBuildings` 120 with the same distance multiplier (>= 0.959).
    assert!(dmg.iter().all(|&d| (115..=120).contains(&d)), "{dmg:?}");
    assert_eq!(dmg.len() as i32, (max + 119) / 120);
    assert!(!w.pieces.contains_key(&pid));
}

/// WeaponTest: the player at (40, -50) facing the barrels at x 32-32.5.
fn weapontest() -> (World, EntityId) {
    let (mut w, p) = world_with_player("WeaponTest", 13);
    let y = rusty1v1_sim::player::rest_height(&w.cfg, 0.0);
    let a = &mut w.avatars[p as usize];
    a.pos = Vec3::new(40.0, y, -50.0);
    a.vel = Vec3::ZERO;
    a.grounded = true;
    a.immune_ticks = 0;
    (w, p)
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn barrels_prime_explode_and_chain() {
    let (mut w, p) = weapontest();
    let look = aim_input(&w, p, Vec3::new(32.0, 0.6, -50.0));
    let solids = w.cfg.static_solids.len();
    // The AR (slot 2): 30 to buildings, the barrel has 50.
    w.step(&[PlayerInput {
        slot: Some(2),
        ..look
    }]);
    run(&mut w, look, 10);
    let mut ev = Vec::new();
    for _ in 0..30 {
        ev.extend(w.step(&[PlayerInput { fire: true, ..look }]));
        if ev.iter().any(|e| matches!(e, SimEvent::PropPrimed { .. })) {
            break;
        }
    }
    let hits: Vec<i32> = ev
        .iter()
        .filter_map(|e| match e {
            SimEvent::Hit {
                target: Target::Prop(1),
                damage,
                ..
            } => Some(*damage),
            _ => None,
        })
        .collect();
    assert_eq!(hits, vec![30, 30]);
    assert!(ev.iter().any(|e| matches!(e,
        SimEvent::PropPrimed { prop: 1, by: Some(b), ticks: 20 } if *b == p)));
    // `_explosionDelay` 1 s later: the blast (radius 5) primes the barrels 5 m away, which go 1 s after.
    let ev = run(&mut w, look, 50);
    let at = exploded(&ev);
    assert_eq!(at.len(), 3, "{at:?}");
    // Props in hierarchy-path order: 0 `Explosive_Barrel_01` (32.5, -55), 4 `(2)` (32.5, -45).
    for prop in [0, 4] {
        assert!(ev.iter().any(|e| matches!(e,
            SimEvent::PropPrimed { prop: q, by: Some(b), .. } if *q == prop && *b == p)));
    }
    let st = w.projectiles.as_ref().unwrap();
    assert!(st.props[0].gone && st.props[1].gone && st.props[4].gone);
    assert!(!st.props[2].gone);
    assert_eq!(w.cfg.static_solids.len(), solids - 3);
    // 8 m away: outside every blast.
    let a = w.avatar(p).unwrap();
    assert_eq!((a.health, a.armor), (100, 100));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn barrel_blast_damage_falls_off() {
    let (mut w, p) = weapontest();
    // Stand 2 m from barrel 6 (`(4)`, on the 0.09 m `Map/GroundFloor`), damage it to 0 by hand. The barrels
    // at y 0 lie under that zero-thick floor (layer Ground, an obstruction layer): their blasts never reach a
    // player standing on it (`IsTargetObscured`), only push.
    let y = rusty1v1_sim::player::rest_height(&w.cfg, 0.09);
    w.avatars[p as usize].pos = Vec3::new(17.0657, y, -50.3825);
    // `CenterPosition` where it stands when the blast comes (the knockback moves it after).
    let c = w.avatar(p).unwrap().pos + Vec3::Y * w.cfg.player.body.capsule.height * 0.5;
    let mut ev = Vec::new();
    rusty1v1_sim::projectile::damage_prop(&mut w, 6, None, 50, &mut ev);
    ev.extend(run(
        &mut w,
        PlayerInput {
            player: p,
            ..Default::default()
        },
        21,
    ));
    let origin = Vec3::new(15.0657, 0.09, -50.3825);
    // `GetExplosionDamage`: 100 % of max health less `dist * 0.25 / 5` of it, truncated.
    let want = (100.0 - 100.0 * (c.distance(origin) * 0.25 / 5.0)) as i32;
    let lost: i32 = ev
        .iter()
        .filter_map(|e| match e {
            SimEvent::Damaged {
                victim,
                cause: DamageCause::Explosion,
                health_lost,
                armor_lost,
                attacker: None,
                ..
            } if *victim == p => Some(health_lost + armor_lost),
            _ => None,
        })
        .sum();
    assert!(lost > 0);
    assert_eq!(lost, want.min(200));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn the_platform_carries_its_rider() {
    let (mut w, p) = weapontest();
    // On the platform's first waypoint (20, 0.5, -75), top at 0.55.
    let y = rusty1v1_sim::player::rest_height(&w.cfg, 0.55);
    let a = &mut w.avatars[p as usize];
    a.pos = Vec3::new(20.0, y, -75.0);
    let idle = PlayerInput {
        player: p,
        ..Default::default()
    };
    run(&mut w, idle, 41);
    let a = w.avatar(p).unwrap();
    // `_speed` 3 m/s towards (85, 0.5, -75): 2 s later about 6 m along.
    assert!((a.pos.x - 26.0).abs() < 0.3, "{:?}", a.pos);
    assert!((a.pos.z + 75.0).abs() < 0.05);
    assert!(a.grounded);
    assert_eq!(w.projectiles.as_ref().unwrap().riders, vec![(0, p)]);
    // Stepping off: the leave force, `3 * 1200 / 40 * 0.05` = 4.5 m/s along the path's direction.
    let a = &mut w.avatars[p as usize];
    a.pos.z += 10.0;
    a.vel = Vec3::ZERO;
    // In the air, so the ground's velocity lerp (`20 * dt` = 1 at the port's step) does not cancel it.
    a.pos.y += 1.0;
    a.grounded = false;
    w.step(&[idle]);
    assert!(w.projectiles.as_ref().unwrap().riders.is_empty());
    assert!(w.avatar(p).unwrap().vel.x > 0.0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_held_seeker_locks_on_and_curves_in() {
    let (mut w, p) = practice_with("lol.1v1.weapons.seeker", 15.0);
    let body = w.avatar(DUMMY).unwrap().pos + Vec3::Y;
    let look = aim_input(&w, p, body);
    // `_timeToLockOn` 0.6 s after the first detection.
    run(&mut w, look, 13);
    let l = &w.projectiles.as_ref().unwrap().locks[0];
    assert_eq!(l.target, Some(DUMMY));
    let ev = fire_at(&mut w, p, body, 20);
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Hit {
            target: Target::Avatar(DUMMY),
            damage: 9,
            ..
        }
    )));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn restoring_mid_flight_changes_nothing() {
    let (mut w, p) = weapontest();
    let slot = give(&mut w, p, "lol.1v1.weapons.rpg");
    let look = aim_input(&w, p, Vec3::new(32.0, 0.6, -50.0));
    w.step(&[PlayerInput {
        fire: true,
        slot: Some(slot),
        ..look
    }]);
    run(&mut w, look, 3);
    let mut fresh = World::new(data(), "WeaponTest", 999).unwrap();
    fresh.set_state(w.state());
    assert_eq!(fresh.state_hash(), w.state_hash());
    fresh.cfg.kit = w.cfg.kit.clone();
    let a = run(&mut w, look, 60);
    let b = run(&mut fresh, look, 60);
    assert_eq!(a, b);
    assert_eq!(fresh.state_hash(), w.state_hash());
}

/// The deterministic scenario: WeaponTest, an RPG into the barrels, a ride on the platform.
fn scenario(seed: u64) -> u64 {
    let (mut w, p) = world_with_player("WeaponTest", seed);
    let slot = give(&mut w, p, "lol.1v1.weapons.rpg");
    let y = rusty1v1_sim::player::rest_height(&w.cfg, 0.0);
    w.avatars[p as usize].pos = Vec3::new(40.0, y, -50.0);
    for k in 0..400u32 {
        let to = if k < 200 {
            Vec3::new(32.0, 0.6, -45.0 - (k % 20) as f32 * 0.5)
        } else {
            Vec3::new(20.0, 0.5, -75.0)
        };
        let look = aim_input(&w, p, to);
        w.step(&[PlayerInput {
            fire: k % 25 == 0,
            slot: (k == 0).then_some(slot),
            move_y: if k >= 200 { 1.0 } else { 0.0 },
            ..look
        }]);
    }
    w.state_hash()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn the_scenario_is_deterministic() {
    let h = scenario(41);
    assert_eq!(h, scenario(41));
    assert_eq!(h, SCENARIO_HASH, "{h:#018x}");
}

// Task 13 merge: the datagen transform fix (WeaponTestOffline rounding) and the grounding tolerance moved it.
// Task 18: players block each other; the walk to the platform now meets a target (`BotPlayer` layer) on the way.
// Task 23: the railgun and the Tesla Cannon lie on WeaponTest's floor too (two more pickups; `SCRIPT_HASH` as well).
const SCENARIO_HASH: u64 = 0x9686_8ee4_a056_5721;

/// `tests/weapons_rpg_barrels.ron` (a simcli scenario, kept out of `tools/simcli/scenarios/`: WeaponTest's
/// walking targets are moved by the room's brains, which the bare sim of simcli and of the client's loopback test
/// does not run), its world swapped every `every` ticks for a fresh one given its state (as a client
/// applies snapshots): the same end as played straight.
fn scripted(every: Option<u64>) -> u64 {
    let file =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/weapons_rpg_barrels.ron");
    let sc: rusty1v1_sim::script::Scenario =
        rusty1v1_sim::data::io::from_ron(&std::fs::read_to_string(&file).unwrap(), &file).unwrap();
    let mut data = data().clone();
    sc.configure(&mut data);
    let mut w = World::new(&data, &sc.mode, sc.seed).unwrap();
    let p = w.add_player(&mut Vec::new());
    let mut script = rusty1v1_sim::script::Script::new(sc.steps.clone(), w.avatar(p).unwrap().yaw);
    while let Some(t) = script.next_tick(&mut w, p) {
        if every.is_some_and(|n| w.tick % n == n - 1) {
            let mut fresh = World::new(&data, &sc.mode, sc.seed).unwrap();
            fresh.set_state(w.state());
            w = fresh;
        }
        w.step(&[t.input]);
    }
    w.state_hash()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn restoring_through_the_scenario_changes_nothing() {
    let straight = scripted(None);
    assert_eq!(straight, SCRIPT_HASH, "{straight:#018x}");
    for n in [1, 3, 7] {
        assert_eq!(scripted(Some(n)), straight, "restored every {n}");
    }
}

const SCRIPT_HASH: u64 = 0xf9df_90dd_9eba_ab91;
