//! The defence family (Task 16 Part B, `abilities/defence.rs`): Barrier Shockwave + Protective Armor (Sentinel),
//! Royal Decree + City Of Gold (Caesar), Snowball + Frosty Recovery (Frosty), every champion at level 10. Numbers
//! from `abilities.ron` (`docs/map/combat.md` §3.6); the arithmetic is in each test. One tick is 0.05 s.
mod common;

use common::*;
use glam::Vec3;
use rusty1v1_sim::abilities::defence::Event;
use rusty1v1_sim::abilities::{self, AbilityEvent, StatusKind};
use rusty1v1_sim::data::building::BuildingType;
use rusty1v1_sim::event::Target;
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};
use std::f32::consts::FRAC_PI_2;

const EAST: f32 = -FRAC_PI_2; // +X
const WEST: f32 = FRAC_PI_2; // -X
/// A spot on the Practice ground (the builder's cell of `building.rs`).
const X0: f32 = 40.0;
const Z0: f32 = -50.0;

/// A Practice world with `champion` at (`X0`, `Z0`) facing +X and a second player `dx` metres east facing it,
/// the AR (slot 2) in both hands and its equip time waited (10 ticks), spawn immunity off.
fn duel(champion: &str, dx: f32) -> (World, EntityId, EntityId) {
    let (mut w, p) = world_with_player("Practice", 7);
    let mut ev = Vec::new();
    let e = w.add_player(&mut ev);
    w.set_champion(p, champion, 10);
    place(&mut w, p, X0, Z0);
    place(&mut w, e, X0 + dx, Z0);
    w.avatars[e as usize].yaw = WEST;
    // No spawn immunity in the duel.
    w.avatars[p as usize].immune_ticks = 0;
    w.avatars[e as usize].immune_ticks = 0;
    let slot = |pl, yaw| PlayerInput {
        player: pl,
        yaw,
        slot: Some(2),
        ..Default::default()
    };
    w.step(&[slot(p, EAST), slot(e, WEST)]);
    for _ in 0..10 {
        w.step(&[idle(p, EAST), idle(e, WEST)]);
    }
    (w, p, e)
}

fn idle(p: EntityId, yaw: f32) -> PlayerInput {
    PlayerInput {
        player: p,
        yaw,
        ..Default::default()
    }
}

fn press(p: EntityId, yaw: f32) -> PlayerInput {
    PlayerInput {
        ability: Some(0),
        ..idle(p, yaw)
    }
}

/// `shooter` fires once at `to` (the screen centre on it).
fn fire_at(w: &mut World, shooter: EntityId, to: Vec3, other: PlayerInput) -> Vec<SimEvent> {
    let i = PlayerInput {
        fire: true,
        ..aim_input(w, shooter, to)
    };
    w.step(&[i, other])
}

/// `shooter` fires once at `target`'s centre.
fn shoot(w: &mut World, shooter: EntityId, target: EntityId, other: PlayerInput) -> Vec<SimEvent> {
    let to = centre(w, target);
    fire_at(w, shooter, to, other)
}

fn centre(w: &World, p: EntityId) -> Vec3 {
    rusty1v1_sim::ball::center(w, p)
}

fn total(w: &World, p: EntityId) -> i32 {
    let a = w.avatar(p).unwrap();
    a.health + a.armor
}

fn defence(w: &World) -> &abilities::defence::State {
    &w.abilities.as_ref().unwrap().defence
}

fn has(ev: &[SimEvent], f: impl Fn(&Event) -> bool) -> bool {
    ev.iter()
        .any(|e| matches!(e, SimEvent::Ability { what: AbilityEvent::Defence(d), .. } if f(d)))
}

fn hit_on(ev: &[SimEvent]) -> Option<(Target, i32)> {
    ev.iter().find_map(|e| match e {
        SimEvent::Hit { target, damage, .. } => Some((*target, *damage)),
        _ => None,
    })
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn barrier_soaks_enemy_shots_and_the_shockwave_returns_them() {
    // Sentinel level 10: ChannelDuration 0.5 s, Duration 4 s, BarrierDistance 1.5, DamageSoakedMultiplier 0.3,
    // BaseDamagePercent 10, the box 6.5 x 3 x 6, knockback 400 forward + 150 up, Cooldown 13 s.
    let (mut w, s, e) = duel("lol.1v1.champions.sentinel", 5.0);
    let t0 = w.tick;
    let ev = w.step(&[press(s, EAST), idle(e, WEST)]);
    assert!(has(&ev, |d| matches!(d, Event::BarrierUp { .. })));
    let b = defence(&w).barriers[0].clone();
    // 4 s = 80 ticks; the barrier stands 1.5 m ahead of the centre (+0.5 up), facing the aim (+X).
    assert_eq!(b.blast_at, t0 + 80);
    assert!((b.pos - (centre(&w, s) + b.dir * 1.5 + Vec3::Y * 0.5)).length() < 1e-4);
    assert!(b.dir.x > 0.95, "{:?}", b.dir);
    // Facing `PlayerIK.AimPosition`: camera + forward x 100, not where the camera ray hits (the enemy 5 m away).
    let cam = w.camera(s).unwrap();
    let aim = (cam.position + cam.forward * 100.0 - centre(&w, s)).normalize();
    assert!((b.dir - aim).length() < 1e-4, "{:?} {aim:?}", b.dir);
    // The channel: 0.5 s with no shooting, `PowerUp` off (`playAnimation: false`).
    let k = abilities::kit(&w, s).unwrap();
    assert!(k.channel > 0.0 && !k.power_up);
    // The enemy's AR shot at Sentinel's chest hits the barrier: 30 soaked, Sentinel untouched.
    let ev = shoot(&mut w, e, s, idle(s, EAST));
    assert_eq!(hit_on(&ev), Some((Target::Construct(b.id), 30)));
    assert_eq!(total(&w, s), 200);
    assert_eq!(
        (defence(&w).barriers[0].soaked, defence(&w).barriers[0].hits),
        (30, 1)
    );
    assert!(has(&ev, |d| matches!(
        d,
        Event::Absorbed {
            damage: 30,
            hits: 1,
            ..
        }
    )));
    // Sentinel's own shot (after the channel) passes his barrier (`HasHitBarrier`) and hits the enemy: 30.
    for _ in 0..10 {
        w.step(&[idle(s, EAST), idle(e, WEST)]);
    }
    let ev = shoot(&mut w, s, e, idle(e, WEST));
    assert_eq!(hit_on(&ev), Some((Target::Avatar(e), 30)));
    assert_eq!(total(&w, e), 170);
    // At tick t0 + 80 the shockwave: round(30 * 0.3) = 9 + ceil((0 * 0.4 + 200) * 0.1) = 20 -> 29 on the enemy 5 m
    // ahead (inside the 6 m box), and the knockback lifts him.
    let mut ev = Vec::new();
    while w.tick <= t0 + 80 {
        ev.extend(w.step(&[idle(s, EAST), idle(e, WEST)]));
    }
    assert!(has(&ev, |d| matches!(d, Event::Shockwave { .. })));
    assert!(defence(&w).barriers.is_empty());
    assert_eq!(total(&w, e), 170 - 29);
    assert!(w.avatar(e).unwrap().vel.x > 0.0);
    // The slot's cooldown started with the duration's end: 13 s.
    let slot = &abilities::kit(&w, s).unwrap().slots[0];
    assert!(!slot.activated && slot.stock == 0 && (slot.cooldown - 13.0).abs() < 0.06);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn protective_armor_comes_out_of_combat_and_lingers_after_a_hit() {
    // Level 10: TimeOutOfCombatUntilTrigger 6 s, DamageReductionPercentage 90, LingerDuration 0.5 s.
    let (mut w, s, e) = duel("lol.1v1.champions.sentinel", 5.0);
    let armored = |w: &World| abilities::has_status(w, s, StatusKind::Defence);
    // 11 ticks have passed since the spawn (0.55 s): none yet. 6 s = 120 ticks; it comes when the clock is past 6 s
    // (`>`), the 121st tick (f32 sums land within one tick of it).
    assert!(!armored(&w));
    while w.tick < 118 {
        w.step(&[idle(s, EAST), idle(e, WEST)]);
    }
    assert!(!armored(&w));
    for _ in 0..4 {
        w.step(&[idle(s, EAST), idle(e, WEST)]);
    }
    assert!(armored(&w));
    // An AR shot: 30 * (1 - 0.9) = 3.
    let ev = shoot(&mut w, e, s, idle(s, EAST));
    assert_eq!(hit_on(&ev), Some((Target::Avatar(s), 3)));
    assert_eq!(total(&w, s), 197);
    // It lingers 0.5 s (10 ticks), then goes; the next shot is whole.
    for _ in 0..9 {
        w.step(&[idle(s, EAST), idle(e, WEST)]);
    }
    assert!(armored(&w));
    w.step(&[idle(s, EAST), idle(e, WEST)]);
    assert!(!armored(&w));
    let ev = shoot(&mut w, e, s, idle(s, EAST));
    assert_eq!(hit_on(&ev), Some((Target::Avatar(s), 30)));
    // The hits reset the clock: 6 s more without combat before it returns.
    for _ in 0..100 {
        w.step(&[idle(s, EAST), idle(e, WEST)]);
    }
    assert!(!armored(&w));
    for _ in 0..25 {
        w.step(&[idle(s, EAST), idle(e, WEST)]);
    }
    assert!(armored(&w));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn royal_decree_builds_a_soldier_that_throws_javelins_and_can_be_shot_down() {
    // Caesar level 10: ChannelTime 0.8, SpawnDistance 3, TimeToConstruct 3 s, ConstructionCompleteDelay 0.9 s,
    // HPMult 1 (x MaxHealth 100), DetectionRadius 42, FirePerSecond 2, DamageMultiplier 0.05, javelin speed 55.
    let (mut w, c, e) = duel("lol.1v1.champions.caesar", 20.0);
    let ev = w.step(&[press(c, EAST), idle(e, WEST)]);
    assert!(has(&ev, |d| matches!(d, Event::Summoned { .. })));
    let s0 = defence(&w).soldiers[0].clone();
    // 3 m ahead of the feet on the ground, facing back at Caesar; the channel is 0.8 s; health starts at 0.
    let feet = w.avatar(c).unwrap().pos;
    assert!((s0.pos.x - (feet.x + 3.0)).abs() < 1e-3 && (s0.pos.z - Z0).abs() < 1e-3);
    assert_eq!((s0.hp, s0.max_hp, s0.progress), (0.0, 100.0, 0.0));
    assert!(abilities::kit(&w, c).unwrap().channel > 0.0);
    // Built after 3 s: 60 ticks of dt / 3 (61 if the f32 sum stops just short of 1); full health.
    let mut ev = Vec::new();
    for _ in 0..61 {
        ev.extend(w.step(&[idle(c, EAST), idle(e, WEST)]));
    }
    assert!(has(&ev, |d| matches!(d, Event::Built { .. })));
    let s1 = defence(&w).soldiers[0].clone();
    assert_eq!(s1.hp, 100.0);
    assert!(s1.target.is_none());
    // It gets up for 0.9 s (18 ticks), then finds the enemy, turns to him and throws: the javelin leaves 0.209 s
    // (4 ticks) after the `Fire` trigger, flies 55 m/s, and hits for ceil(200 * 0.05) = 10.
    let mut ev = Vec::new();
    let mut hit_tick = None;
    for t in 0..60 {
        let step = w.step(&[idle(c, EAST), idle(e, WEST)]);
        if hit_tick.is_none()
            && step
                .iter()
                .any(|x| matches!(x, SimEvent::Damaged { victim, .. } if *victim == e))
        {
            hit_tick = Some(t);
        }
        ev.extend(step);
    }
    assert!(has(&ev, |d| matches!(d, Event::Fire { .. })));
    assert!(has(&ev, |d| matches!(d, Event::Javelin { .. })));
    assert_eq!(defence(&w).soldiers[0].target, Some(e));
    assert!(hit_tick.is_some());
    let thrown = ev
        .iter()
        .filter(|x| {
            matches!(
                x,
                SimEvent::Ability {
                    what: AbilityEvent::Defence(Event::Javelin { .. }),
                    ..
                }
            )
        })
        .count() as i32;
    let landed = ev
        .iter()
        .filter(|x| matches!(x, SimEvent::Ability { what: AbilityEvent::Hit { target, damage: 10 }, .. } if *target == e))
        .count() as i32;
    assert!(landed >= 1 && landed <= thrown);
    assert_eq!(total(&w, e), 200 - 10 * landed);
    // The enemy shoots it: 30 a shot, 100 -> 70 -> 40 -> 10, still standing at 10; the 4th takes it below 0.
    let sid = s1.id;
    let at = s1.pos + Vec3::Y;
    for left in [70.0, 40.0, 10.0] {
        let ev = fire_at(&mut w, e, at, idle(c, EAST));
        assert_eq!(hit_on(&ev), Some((Target::Construct(sid), 30)));
        assert_eq!(defence(&w).soldiers[0].hp, left);
        for _ in 0..4 {
            w.step(&[idle(c, EAST), idle(e, WEST)]);
        }
    }
    let ev = fire_at(&mut w, e, at, idle(c, EAST));
    assert!(has(&ev, |d| matches!(d, Event::SoldierDied { .. })));
    // It dissolves for DeathAnimationTime 1 s (20 ticks), then is gone.
    for _ in 0..20 {
        w.step(&[idle(c, EAST), idle(e, WEST)]);
    }
    assert!(defence(&w).soldiers.is_empty());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn royal_decree_soldiers_block_players() {
    // `RoyalDecree.prefab`: a solid capsule (r 0.5) on a rigidbody on layer `Player`, which the physics matrix makes
    // collide with `OurPlayer` and `BotPlayer`. Caesar walks east into his own soldier (3 m ahead): he stops with
    // his body (r 0.3 x scale 0.95 = 0.285) against it, centres 0.5 + 0.285 = 0.785 apart. The same walk without a
    // soldier goes past its place. The enemy stands 30 m west, behind Caesar.
    let walk = |summon: bool| {
        let (mut w, c, e) = duel("lol.1v1.champions.caesar", -30.0);
        let start = w.avatar(c).unwrap().pos.x;
        if summon {
            w.step(&[press(c, EAST), idle(e, WEST)]);
        }
        // The 0.8 s channel (16 ticks), then 3 s forward.
        for _ in 0..16 {
            w.step(&[idle(c, EAST), idle(e, WEST)]);
        }
        let fwd = PlayerInput {
            move_y: 1.0,
            ..idle(c, EAST)
        };
        for _ in 0..60 {
            w.step(&[fwd, idle(e, WEST)]);
        }
        let soldier = defence(&w).soldiers.first().map(|s| s.pos.x);
        (start, w.avatar(c).unwrap().pos, soldier)
    };
    let (start, at, soldier) = walk(true);
    let soldier = soldier.unwrap();
    assert!((soldier - (start + 3.0)).abs() < 1e-3);
    assert!(
        (soldier - 0.785 - at.x).abs() < 0.01,
        "{} {}",
        at.x,
        soldier
    );
    assert!((at.z - Z0).abs() < 1e-3);
    let (_, free, none) = walk(false);
    assert!(none.is_none());
    assert!(free.x > soldier + 1.0, "{}", free.x);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn royal_decree_keeps_two_soldiers_and_two_stocks() {
    // MaxStock 2 with ReuseDelay 0.8 s (16 ticks); MaxCapacity 2: a third soldier removes the oldest. The mode's
    // cooldown multiplier at 0 refills the stocks at once so the third summon need not wait 12 s.
    let (mut w, c, e) = duel("lol.1v1.champions.caesar", 20.0);
    w.step(&[press(c, EAST), idle(e, WEST)]);
    // Within the reuse delay the second press fails.
    let ev = w.step(&[press(c, EAST), idle(e, WEST)]);
    assert!(ev.iter().any(|x| matches!(
        x,
        SimEvent::Ability {
            what: AbilityEvent::Failed { .. },
            ..
        }
    )));
    for _ in 0..16 {
        w.step(&[idle(c, EAST), idle(e, WEST)]);
    }
    w.step(&[press(c, EAST), idle(e, WEST)]);
    assert_eq!(defence(&w).soldiers.len(), 2);
    assert_eq!(abilities::kit(&w, c).unwrap().slots[0].stock, 0);
    w.cfg.mode.ability_cooldown_multiplier = 0.0;
    abilities::kit_mut(&mut w, c).unwrap().slots[0].cooldown = 0.0;
    for _ in 0..17 {
        w.step(&[idle(c, EAST), idle(e, WEST)]);
    }
    let first = defence(&w).soldiers[0].id;
    let ev = w.step(&[press(c, EAST), idle(e, WEST)]);
    assert!(has(&ev, |d| *d == Event::SoldierDied { id: first }));
    let alive = defence(&w)
        .soldiers
        .iter()
        .filter(|s| s.dead_until.is_none())
        .count();
    assert_eq!(alive, 2);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn city_of_gold_builds_with_more_health() {
    // Caesar level 10: BonusHPPercentage 60 -> `HPMultiplier` 1.6 on his builds (`Building.SetBuildingMaterial`:
    // RoundToInt(material health x 1.6)). A Quick player's builds keep theirs.
    let build = |champion: &str| {
        let (mut w, p) = world_with_player("Practice", 2);
        w.set_champion(p, champion, 10);
        place(&mut w, p, 40.0, -50.0);
        let ev = w.step(&[PlayerInput {
            player: p,
            yaw: EAST,
            build: Some(BuildingType::Wall),
            place: true,
            ..Default::default()
        }]);
        let id = ev
            .iter()
            .find_map(|e| match e {
                SimEvent::PieceBuilt { piece, .. } => Some(*piece),
                _ => None,
            })
            .expect("a wall");
        let def = w.cfg.piece(BuildingType::Wall).unwrap();
        let base = def.health_default as f32 * w.cfg.building.constants.hp_multiplier;
        (w.pieces[&id].max_health, base)
    };
    let (gold, base) = build("lol.1v1.champions.caesar");
    assert_eq!(gold, (base * 1.6).round() as i32);
    let (plain, base) = build("lol.1v1.champions.quick");
    assert_eq!(plain, base.round() as i32);
    assert!(gold > plain);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn snowball_rolls_grows_and_bursts() {
    // Frosty level 10: SnowballHPMult 1 (100), InitializeSize 2, MaxSize 5, MovementForce 20,
    // SizeIncreasePerDistance 0.2, SpeedToGrowThreshold 0.5, ExplosionRadiusMult 1.2, damage x 0.1 .. 0.5 by size,
    // ExplosionUpForce 175, grace 0.2 s (4 ticks), Cooldown 13 s.
    let (mut w, f, e) = duel("lol.1v1.champions.frosty", 2.6);
    let ev = w.step(&[press(f, EAST), idle(e, WEST)]);
    assert!(has(&ev, |d| matches!(d, Event::Rolling { .. })));
    let b = defence(&w).snowballs[0].clone();
    assert_eq!((b.scale, b.hp), (2.0, 100.0));
    let k = abilities::kit(&w, f).unwrap();
    assert!(k.channel_held && k.slots[0].activated);
    // Q again within the grace does nothing (`_canExplode` false).
    w.step(&[press(f, EAST), idle(e, WEST)]);
    assert_eq!(defence(&w).snowballs.len(), 1);
    // The enemy's shot at Frosty hits the ball: 100 - 30 = 70, Frosty untouched.
    let ev = shoot(&mut w, e, f, idle(f, EAST));
    assert_eq!(hit_on(&ev), Some((Target::Construct(b.id), 30)));
    assert_eq!(defence(&w).snowballs[0].hp, 70.0);
    assert_eq!(total(&w, f), 200);
    // After the grace Q bursts it at size 2: radius 2 x 1.2 = 2.4, multiplier 0.1 -> ceil(200 x 0.1) = 20 on the
    // enemy 2.6 m away (his body is within reach); Frosty is thrown up; the cooldown starts.
    w.step(&[idle(f, EAST), idle(e, WEST)]);
    let ev = w.step(&[press(f, EAST), idle(e, WEST)]);
    assert!(has(
        &ev,
        |d| matches!(d, Event::Crashed { radius, .. } if (*radius - 2.4).abs() < 1e-5)
    ));
    assert!(ev
        .iter()
        .any(|x| matches!(x, SimEvent::Exploded { radius, .. } if (*radius - 2.4).abs() < 1e-5)));
    assert_eq!(total(&w, e), 200 - 20);
    assert!(defence(&w).snowballs.is_empty());
    let k = abilities::kit(&w, f).unwrap();
    assert!(!k.channel_held && !k.slots[0].activated && k.slots[0].stock == 0);
    assert!((k.slots[0].cooldown - 13.0).abs() < 0.06);
    assert!(w.avatar(f).unwrap().vel.y > 0.0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn snowball_velocity_lerps_and_it_grows_with_the_squared_step() {
    // `MoveRigidbody`: v = lerp(v, 20, 0.05): 1.0, then 1.95. `GrowInSize` on the second step: the first physics step
    // moved 1.0 x 0.05 = 0.05 m, so scale += 0.05^2 x 0.2^2 = 0.0001.
    let (mut w, f) = world_with_player("Practice", 3);
    w.set_champion(f, "lol.1v1.champions.frosty", 10);
    place(&mut w, f, X0, Z0);
    w.step(&[press(f, EAST)]);
    let fwd = PlayerInput {
        move_y: 1.0,
        ..idle(f, EAST)
    };
    let x0 = defence(&w).snowballs[0].pos.x;
    w.step(&[fwd]);
    let b = defence(&w).snowballs[0].clone();
    assert!((b.vel.x - 1.0).abs() < 1e-5, "{:?}", b.vel);
    assert!((b.pos.x - x0 - 0.05).abs() < 1e-5);
    assert_eq!(b.scale, 2.0);
    w.step(&[fwd]);
    let b = defence(&w).snowballs[0].clone();
    assert!((b.vel.x - 1.95).abs() < 1e-5);
    assert!((b.scale - 2.0001).abs() < 1e-6, "{}", b.scale);
    // The rider's centre is the ball's centre.
    assert!((centre(&w, f) - b.pos).length() < 1e-5);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn frosty_recovery_drops_goo_that_heals_its_dropper() {
    // Level 10: Cooldown 25 s, Duration 10 s, HealPercentage 50; the chunk leaves the centre with 4 m/s level and
    // 8 m/s up under GravityScale 10, and lies after `_pickupDelay` 0.5 s.
    let (mut w, f, e) = duel("lol.1v1.champions.frosty", 6.0);
    let ev = shoot(&mut w, e, f, idle(f, EAST));
    assert_eq!(hit_on(&ev), Some((Target::Avatar(f), 30)));
    assert!(has(&ev, |d| matches!(d, Event::Ice { .. })));
    let shot = defence(&w).shots[0].clone();
    let level = Vec3::new(shot.vel.x, 0.0, shot.vel.z).length();
    assert!((level - 4.0).abs() < 1e-4 && shot.vel.y == 8.0 && shot.gravity == 10.0);
    // A second hit within the 25 s cooldown throws nothing.
    for _ in 0..4 {
        w.step(&[idle(f, EAST), idle(e, WEST)]);
    }
    let ev = shoot(&mut w, e, f, idle(f, EAST));
    assert!(!has(&ev, |d| matches!(d, Event::Ice { .. })));
    // It lands within 2 s (8t - 5t^2 = -0.7 at t = 1.68 s) and becomes goo.
    let mut ev = Vec::new();
    for _ in 0..40 {
        ev.extend(w.step(&[idle(f, EAST), idle(e, WEST)]));
    }
    assert!(has(&ev, |d| matches!(d, Event::Goo { .. })));
    let g = defence(&w).goo[0].clone();
    // Frosty, hurt to 40 health, steps on it: ceil(100 x 0.5) = 50 back -> 90.
    {
        let a = &mut w.avatars[f as usize];
        a.health = 40;
        a.pos = Vec3::new(g.pos.x, a.pos.y, g.pos.z);
    }
    for _ in 0..10 {
        w.step(&[idle(f, EAST), idle(e, WEST)]);
    }
    assert!(defence(&w).goo.is_empty());
    assert_eq!(w.avatar(f).unwrap().health, 90);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn an_enemy_takes_the_goo_away_and_it_times_out() {
    let (mut w, f, e) = duel("lol.1v1.champions.frosty", 6.0);
    shoot(&mut w, e, f, idle(f, EAST));
    for _ in 0..40 {
        w.step(&[idle(f, EAST), idle(e, WEST)]);
    }
    let g = defence(&w).goo[0].clone();
    // The enemy on it: it goes, nobody heals (`OnPickUpEffect` does nothing for him, `CanPickUp` lets him).
    w.avatars[f as usize].health = 40;
    let y = w.avatars[e as usize].pos.y;
    w.avatars[e as usize].pos = Vec3::new(g.pos.x, y, g.pos.z);
    let mut ev = Vec::new();
    for _ in 0..10 {
        ev.extend(w.step(&[idle(f, EAST), idle(e, WEST)]));
    }
    assert!(has(
        &ev,
        |d| matches!(d, Event::GooTaken { by, heal: 0, .. } if *by == e)
    ));
    assert_eq!(w.avatar(f).unwrap().health, 40);
    // Untouched goo goes after Duration 10 s (200 ticks from landing).
    let (mut w, f, e) = duel("lol.1v1.champions.frosty", 6.0);
    shoot(&mut w, e, f, idle(f, EAST));
    let mut landed = None;
    for t in 0..300 {
        let ev = w.step(&[idle(f, EAST), idle(e, WEST)]);
        if has(&ev, |d| matches!(d, Event::Goo { .. })) {
            landed = Some(t);
        }
        if has(&ev, |d| matches!(d, Event::GooGone { .. })) {
            assert_eq!(t - landed.unwrap(), 200);
            return;
        }
    }
    panic!("the goo stayed");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn defence_abilities_are_deterministic_and_restore() {
    // Two worlds with the same inputs agree tick by tick; a state restored mid-ability carries on alike.
    let script = |w: &mut World, f: EntityId, e: EntityId, t: u64| {
        let fi = match t {
            0 | 30 => press(f, EAST),
            _ => PlayerInput {
                move_y: 1.0,
                ..idle(f, EAST)
            },
        };
        w.step(&[fi, idle(e, WEST)]);
    };
    let (mut a, f, e) = duel("lol.1v1.champions.frosty", 8.0);
    let (mut b, _, _) = duel("lol.1v1.champions.frosty", 8.0);
    for t in 0..20 {
        script(&mut a, f, e, t);
        script(&mut b, f, e, t);
        assert_eq!(a.state_hash(), b.state_hash());
    }
    let mut c = World::new(data(), "Practice", 7).unwrap();
    c.set_state(a.state());
    assert_eq!(c.state_hash(), a.state_hash());
    for t in 20..40 {
        script(&mut a, f, e, t);
        script(&mut c, f, e, t);
        assert_eq!(a.state_hash(), c.state_hash());
    }
}
