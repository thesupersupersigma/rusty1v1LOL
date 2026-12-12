//! The offence family (Task 16 B2, `abilities/offence.rs`): Combust + Inescapable Heat, Electro Orb +
//! Conductivity, Dragon's Grasp + Spiritual Presence, Aqua Cannon + Ocean's Fury, Electrostorm, Smoke Cloud.
//! Champion ids: Pyro = `magma`, Electro = `tron`, Jade Dragon = `jade`. Level-10 numbers from `abilities.ron` (`docs/map/combat.md` §3.6); ability damage =
//! `ceil(200 * multiplier)` at power score 0 (`CombatHelper.CalculateAbilityDamage`). 20 ticks a second.
mod common;

use common::*;
use glam::Vec3;
use rusty1v1_sim::abilities::{self, offence, AbilityEvent, StatusKind};
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};

/// A Practice world: `champion`'s player at the origin facing +X and a champion-less player `b` at (`dx`, 0).
fn duel(champion: &str, dx: f32) -> (World, EntityId, EntityId) {
    let (mut w, p) = world_with_player("Practice", 1);
    let mut ev = Vec::new();
    let b = w.add_player(&mut ev);
    w.set_champion(p, champion, 10);
    place(&mut w, p, 0.0, 0.0);
    place(&mut w, b, dx, 0.0);
    // No spawn immunity (`ImmunityTime`) in the way.
    for a in &mut w.avatars {
        a.immune_ticks = 0;
    }
    (w, p, b)
}

fn idle(p: EntityId) -> PlayerInput {
    PlayerInput {
        player: p,
        ..Default::default()
    }
}

/// `p`'s input looking at `b`'s chest, with `ability` pressed or not.
fn aim(w: &World, p: EntityId, b: EntityId, ability: Option<u8>) -> PlayerInput {
    let to = w.avatars[b as usize].pos + Vec3::Y * 0.9;
    PlayerInput {
        ability,
        ..aim_input(w, p, to)
    }
}

/// One tick of `p` doing `i` and `b` standing still.
fn step(w: &mut World, i: PlayerInput, b: EntityId) -> Vec<SimEvent> {
    w.step(&[i, idle(b)])
}

fn lost(w: &World, b: EntityId) -> i32 {
    let a = &w.avatars[b as usize];
    a.max_health + a.max_armor - a.health - a.armor
}

fn has(w: &World, p: EntityId, kind: StatusKind) -> bool {
    abilities::has_status(w, p, kind)
}

fn amount(w: &World, p: EntityId, kind: StatusKind) -> Option<f32> {
    abilities::kit(w, p)?
        .statuses
        .iter()
        .find(|s| s.kind == kind)
        .map(|s| s.amount)
}

fn offence_events(ev: &[SimEvent]) -> Vec<offence::Event> {
    ev.iter()
        .filter_map(|e| match e {
            SimEvent::Ability {
                what: AbilityEvent::Offence(o),
                ..
            } => Some(*o),
            _ => None,
        })
        .collect()
}

fn index(w: &World, id: &str) -> u16 {
    w.cfg.abilities.by_id(id).unwrap().0 as u16
}

/// Puts ability `id` in `p`'s first slot (an unused ability: no champion has it).
fn give(w: &mut World, p: EntityId, id: &str) {
    let a = index(w, id);
    abilities::kit_mut(w, p).unwrap().slots[0].ability = Some(a);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn combust_burns_whoever_enters_then_blows_up() {
    // Pyro at 10: heat wave 7.5 m for 3 s; burn = ceil(200 * 10 * 0.01) = 20 dps, (int)(20 * 0.5) = 10 every
    // 0.5 s for 3 s, refreshed every 1 s inside; blast at 3 s: multiplier 40 * 0.01 = 0.4 -> ceil(200 * 0.4) = 80.
    let (mut w, p, b) = duel("lol.1v1.champions.magma", 3.0);
    let ev = step(
        &mut w,
        PlayerInput {
            ability: Some(0),
            ..idle(p)
        },
        b,
    );
    assert!(offence_events(&ev).contains(&offence::Event::Combust { player: p }));
    // Entering (the trigger at tick 0) burns: the burn ticks at 0.5 s (tick 10).
    assert!(has(&w, b, StatusKind::Burn));
    // `ChannelAbility(1.25)`: no shooting for 25 ticks, without `PowerUp`.
    let k = abilities::kit(&w, p).unwrap();
    assert!(k.channel > 1.0 && !k.power_up);
    for _ in 1..10 {
        step(&mut w, idle(p), b);
    }
    assert_eq!(lost(&w, b), 0, "nothing before the first tick");
    step(&mut w, idle(p), b);
    assert_eq!(lost(&w, b), 10, "tick 10: the first burn tick");
    // Ticks 10..=50 burn: 5 x 10; tick 60 burns (6th) and then the blast: + 80.
    while w.tick < 60 {
        step(&mut w, idle(p), b);
    }
    assert_eq!(lost(&w, b), 50);
    let ev = step(&mut w, idle(p), b);
    assert!(ev.iter().any(|e| matches!(e, SimEvent::Exploded { .. })));
    assert_eq!(lost(&w, b), 60 + 80, "6 burn ticks and the 0.4 blast");
    // The last reapplication (2 s, tick 40) lasts 3 s: ticks at 70, 80, 90, 100, then the burn is gone at 101
    // (3 - 60 x 0.05 leaves 2e-6 at tick 100).
    while w.tick < 101 {
        step(&mut w, idle(p), b);
    }
    assert_eq!(lost(&w, b), 140 + 40);
    assert!(has(&w, b, StatusKind::Burn));
    step(&mut w, idle(p), b);
    assert!(!has(&w, b, StatusKind::Burn));
    assert_eq!(lost(&w, b), 180);
    // The user is never burnt nor hurt by his own blast.
    assert_eq!(lost(&w, p), 0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn combust_spares_who_is_outside_and_its_blast_ends_the_slot() {
    // At 9 m (beyond 7.5 m + the capsule) nothing; the slot is activated for `HeatWaveDuration` 3 s, then
    // cools down 11 s.
    let (mut w, p, b) = duel("lol.1v1.champions.magma", 9.5);
    step(
        &mut w,
        PlayerInput {
            ability: Some(0),
            ..idle(p)
        },
        b,
    );
    assert!(abilities::kit(&w, p).unwrap().slots[0].activated);
    while w.tick < 61 {
        step(&mut w, idle(p), b);
    }
    assert_eq!(lost(&w, b), 0);
    let s = &abilities::kit(&w, p).unwrap().slots[0];
    assert!(!s.activated && s.stock == 0 && s.cooldown > 10.0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn inescapable_heat_speeds_every_holder_on_any_new_burn() {
    // Inescapable Heat 10: +35 % speed for 3 s whenever a burn is applied anywhere (static `OnBurnApplied`):
    // the burning Pyro and a second Pyro far away both get it; a refresh of the burn does not.
    let (mut w, p, b) = duel("lol.1v1.champions.magma", 3.0);
    let mut ev = Vec::new();
    let c = w.add_player(&mut ev);
    w.set_champion(c, "lol.1v1.champions.magma", 10);
    place(&mut w, c, -40.0, 0.0);
    w.avatars[c as usize].immune_ticks = 0;
    w.step(&[
        PlayerInput {
            ability: Some(0),
            ..idle(p)
        },
        idle(b),
        idle(c),
    ]);
    assert_eq!(amount(&w, p, StatusKind::Speed), Some(35.0));
    assert_eq!(amount(&w, c, StatusKind::Speed), Some(35.0));
    assert_eq!(amount(&w, b, StatusKind::Speed), None);
    // Added at tick 0, 3 s: still there at tick 60 (2e-6 left), gone at 61, though the burn was refreshed at
    // 1 s and 2 s.
    while w.tick < 61 {
        w.step(&[idle(p), idle(b), idle(c)]);
    }
    assert!(has(&w, p, StatusKind::Speed));
    w.step(&[idle(p), idle(b), idle(c)]);
    assert!(!has(&w, p, StatusKind::Speed) && !has(&w, c, StatusKind::Speed));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn electro_orb_zone_hurts_and_slows_every_tick_interval() {
    // Electro Orb 10: the orb (15 m/s, +2 m/s^2) leaves 0.19 s (4 ticks) after the press; where it touches, a
    // 6.5 m zone for 4 s: ZoneDamageMultiplier * ZoneTickInterval = 0.1 * 0.25 = 0.025 -> ceil(200 * 0.025) = 5
    // per tick, and a -30 % slow for 0.5 s. The tick cooldown 0.25 counts down by 0.05: 0.25 - 5 x 0.05 leaves
    // 7e-9 (> 0), so a player is hit every 6 ticks (0.3 s) at 20 Hz.
    let (mut w, p, b) = duel("lol.1v1.champions.tron", 10.0);
    let i = aim(&w, p, b, Some(0));
    step(&mut w, i, b);
    let mut fired = None;
    let mut zone = None;
    for _ in 0..40 {
        let i = aim(&w, p, b, None);
        let ev = step(&mut w, i, b);
        for e in offence_events(&ev) {
            match e {
                offence::Event::OrbFired { .. } => fired = Some(w.tick - 1),
                offence::Event::Zone { radius, storm, .. } => {
                    assert_eq!((radius, storm), (6.5, false));
                    zone = Some(w.tick - 1);
                }
                _ => {}
            }
        }
        if zone.is_some() {
            break;
        }
    }
    assert_eq!(fired, Some(4), "AnimationDelay 0.19 s = 4 ticks");
    let z = zone.expect("the orb reached b");
    // The zone's first update hit b at once: 5 and the slow.
    assert_eq!(lost(&w, b), 5);
    assert_eq!(amount(&w, b, StatusKind::Speed), Some(-30.0));
    // Hits at z, z+6, ..., z+78 (the zone goes at z+80): 14 x 5 = 70; the last slow ends 0.5 s after z+78.
    while w.tick <= z + 90 {
        step(&mut w, idle(p), b);
    }
    assert_eq!(lost(&w, b), 70);
    assert!(w.abilities.as_ref().unwrap().offence.zones.is_empty());
    // Out of the zone the 0.5 s slow is gone too.
    assert!(!has(&w, b, StatusKind::Speed));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn conductivity_heals_the_owner_in_his_own_zone() {
    // Conductivity 10: per zone tick on its owner, ceil(MaxArmor * (6 / ZoneDuration 4) * 0.01) =
    // ceil(100 * 0.015) = 2 armour (`ConductivityBehaviour.OnPlayerHit`); his own zone does not hurt him.
    let (mut w, p, b) = duel("lol.1v1.champions.tron", 3.0);
    w.avatars[p as usize].armor = 50;
    let i = aim(&w, p, b, Some(0));
    step(&mut w, i, b);
    let mut zone = None;
    for _ in 0..20 {
        let i = aim(&w, p, b, None);
        let ev = step(&mut w, i, b);
        if offence_events(&ev)
            .iter()
            .any(|e| matches!(e, offence::Event::Zone { .. }))
        {
            zone = Some(w.tick - 1);
            break;
        }
    }
    let z = zone.expect("the orb hit b 3 m away");
    assert_eq!(w.avatars[p as usize].armor, 52);
    assert_eq!(w.avatars[p as usize].health, 100);
    assert!(!has(&w, p, StatusKind::Speed), "the owner is not slowed");
    // Every 6 ticks for 4 s: 14 heals of 2.
    while w.tick <= z + 85 {
        step(&mut w, idle(p), b);
    }
    assert_eq!(w.avatars[p as usize].armor, 50 + 14 * 2);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn dragons_grasp_catches_immobilises_and_pulls() {
    // Dragon's Grasp 10: the chain (65 m/s, 0.65 s, a 1.5 m sphere against players) hits b 20 m away: b is
    // immobilised 0.5 s (10 ticks), takes ceil(200 * 10 * 0.01) = 20, then is pulled to 2 m in front of and 0.5 m
    // right of the grasper over what is left of 0.5 + 0.4 s. Spiritual Presence 10: the grasper takes x(1 - 0.6)
    // = 0.4 damage for 5 s.
    let (mut w, p, b) = duel("lol.1v1.champions.jade", 20.0);
    let i = aim(&w, p, b, Some(0));
    step(&mut w, i, b);
    let mut caught = None;
    for _ in 0..14 {
        let i = aim(&w, p, b, None);
        let ev = step(&mut w, i, b);
        if offence_events(&ev).contains(&offence::Event::Grasped {
            player: p,
            victim: b,
        }) {
            caught = Some(w.tick - 1);
            break;
        }
    }
    let h = caught.expect("the chain reaches 20 m in 0.65 s");
    assert!(has(&w, b, StatusKind::Immobilize));
    assert_eq!(lost(&w, b), 20);
    // 1 - 60 * 0.01 in f32 is 0.40000004.
    assert_eq!(amount(&w, p, StatusKind::Defence), Some(1.0 - 60.0 * 0.01));
    assert!((abilities::damage_mult(&w, None, p) - 0.4).abs() < 1e-6);
    // Immobilised: b does not move (velocity zero, no gravity) for 10 ticks.
    let at = w.avatars[b as usize].pos;
    while w.tick < h + 10 {
        step(&mut w, idle(p), b);
    }
    assert!(w.avatars[b as usize].pos.distance(at) < 1e-3);
    // Then the pull: 8 ticks (0.4 s) to (2, 0.5 right) of the grasper facing +X: (2, y, 0.5).
    let mut pulled = false;
    while w.tick < h + 25 {
        let ev = step(&mut w, idle(p), b);
        pulled |= offence_events(&ev).contains(&offence::Event::Pulled {
            player: p,
            victim: b,
        });
    }
    assert!(pulled);
    let end = w.avatars[b as usize].pos;
    let (fwd, right) = w.avatars[p as usize].basis();
    let want = w.avatars[p as usize].pos + fwd * 2.0 + right * 0.5;
    assert!(
        Vec3::new(end.x - want.x, 0.0, end.z - want.z).length() < 0.3,
        "{end} vs {want}"
    );
    // The cooldown (11 s) was not refunded.
    assert!(abilities::kit(&w, p).unwrap().slots[0].cooldown > 9.0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn dragons_grasp_refunds_its_cooldown_on_a_miss() {
    // A miss (lifetime over, nothing hit): `ReduceCooldown(RefundOnMiss 5.5)`. Between the two ticks the cooldown
    // drops by the step's 0.05 and the 5.5.
    let (mut w, p, b) = duel("lol.1v1.champions.jade", 0.0);
    place(&mut w, b, 0.0, 30.0);
    let i = PlayerInput {
        ability: Some(0),
        yaw: -std::f32::consts::FRAC_PI_2,
        pitch: 0.3,
        ..idle(p)
    };
    step(&mut w, i, b);
    let mut prev = abilities::kit(&w, p).unwrap().slots[0].cooldown;
    let mut missed = false;
    for _ in 0..20 {
        let ev = step(&mut w, PlayerInput { ability: None, ..i }, b);
        let c = abilities::kit(&w, p).unwrap().slots[0].cooldown;
        if offence_events(&ev)
            .iter()
            .any(|e| matches!(e, offence::Event::GraspMissed { .. }))
        {
            assert!((prev - c - 5.55).abs() < 1e-3, "{prev} -> {c}");
            missed = true;
            break;
        }
        prev = c;
    }
    assert!(missed);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn aqua_cannon_roots_then_beams_every_fire_rate() {
    // Aqua Cannon 10: rooted and channelling 0.5 + 5 s; from 0.5 s (tick 10) every FireRate 0.1 s (2 ticks)
    // each enemy on the beam takes DpsPercentage * FireRate = 0.8 * 0.1 -> 200 * 0.080000006 = 16.000002 ->
    // ceil 17 (the float product rounds up). b (200) dies on the 12th hit (12 x 17 = 204), tick 32.
    let (mut w, p, b) = duel("lol.1v1.champions.poseidon", 10.0);
    let i = aim(&w, p, b, Some(0));
    let ev = step(&mut w, i, b);
    assert!(offence_events(&ev).contains(&offence::Event::CannonCharge { player: p }));
    assert!(has(&w, p, StatusKind::Immobilize));
    assert!(abilities::channeling(&w, p));
    while w.tick < 10 {
        let i = aim(&w, p, b, None);
        step(&mut w, i, b);
    }
    assert_eq!(lost(&w, b), 0, "charging");
    let i = aim(&w, p, b, None);
    step(&mut w, i, b);
    assert_eq!(lost(&w, b), 17, "the first hit at once (tick 10)");
    let i = aim(&w, p, b, None);
    step(&mut w, i, b);
    assert_eq!(lost(&w, b), 17);
    let i = aim(&w, p, b, None);
    step(&mut w, i, b);
    assert_eq!(lost(&w, b), 34, "tick 12");
    while w.tick < 33 {
        let i = aim(&w, p, b, None);
        step(&mut w, i, b);
    }
    assert!(!w.avatars[b as usize].alive, "12 hits");
    // The slot's duration is `Duration` 5 s (tick 100); the beam and the rooting last to 5.5 s (tick 110).
    while w.tick < 101 {
        step(&mut w, idle(p), b);
    }
    assert!(!abilities::kit(&w, p).unwrap().slots[0].activated);
    assert!(has(&w, p, StatusKind::Immobilize));
    while w.tick < 111 {
        step(&mut w, idle(p), b);
    }
    assert!(!has(&w, p, StatusKind::Immobilize));
    assert!(w.abilities.as_ref().unwrap().offence.cannons.is_empty());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn aqua_cannon_cancels_on_a_second_press() {
    // `Ability1` pressed while it runs: `CancelActiveAbility` → the cooldown starts and the slot deactivates at once
    // (`SuppressCancellationThrow`), the cannon, rooting and channel end.
    let (mut w, p, b) = duel("lol.1v1.champions.poseidon", 10.0);
    step(
        &mut w,
        PlayerInput {
            ability: Some(0),
            ..idle(p)
        },
        b,
    );
    while w.tick < 20 {
        step(&mut w, idle(p), b);
    }
    let ev = step(
        &mut w,
        PlayerInput {
            ability: Some(0),
            ..idle(p)
        },
        b,
    );
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Ability {
            what: AbilityEvent::Cancelled { slot: 0 },
            ..
        }
    )));
    let s = &abilities::kit(&w, p).unwrap().slots[0];
    assert!(!s.activated && s.stock == 0);
    assert!(!has(&w, p, StatusKind::Immobilize));
    assert!(!abilities::channeling(&w, p));
    assert!(offence_events(&ev).contains(&offence::Event::CannonEnd { player: p }));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_grasp_interrupts_a_firing_aqua_cannon() {
    // `InterruptAbilities` stops the cannon; the grasp's `ImmobilizeStatus` (same id) only refreshes the cannon's,
    // which the cannon then removes: the pull starts the next tick.
    let (mut w, j, q) = duel("lol.1v1.champions.jade", 15.0);
    w.set_champion(q, "lol.1v1.champions.poseidon", 10);
    w.step(&[
        idle(j),
        PlayerInput {
            ability: Some(0),
            ..idle(q)
        },
    ]);
    for _ in 0..12 {
        w.step(&[idle(j), idle(q)]);
    }
    assert_eq!(w.abilities.as_ref().unwrap().offence.cannons.len(), 1);
    let i = aim(&w, j, q, Some(0));
    w.step(&[i, idle(q)]);
    let mut caught = false;
    for _ in 0..10 {
        let i = aim(&w, j, q, None);
        let ev = w.step(&[i, idle(q)]);
        if offence_events(&ev).contains(&offence::Event::Grasped {
            player: j,
            victim: q,
        }) {
            caught = true;
            assert!(offence_events(&ev).contains(&offence::Event::CannonEnd { player: q }));
            break;
        }
    }
    assert!(caught);
    assert!(w.abilities.as_ref().unwrap().offence.cannons.is_empty());
    assert!(!has(&w, q, StatusKind::Immobilize));
    let ev = w.step(&[idle(j), idle(q)]);
    assert!(offence_events(&ev).contains(&offence::Event::Pulled {
        player: j,
        victim: q
    }));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn oceans_fury_turns_on_below_half_health() {
    // Ocean's Fury 10: at health / max <= 0.5, damage taken x (1 - 0.4) = 0.6 and dealt x 1.4; off again above.
    let (mut w, p, b) = duel("lol.1v1.champions.poseidon", 5.0);
    let dash = index(&w, "lol.1v1.abilities.dash");
    let mut ev = Vec::new();
    // 160 flat: armour 100 -> 0, health 100 -> 40: 0.4 <= 0.5.
    abilities::hit_player(&mut w, b, p, dash, 0.0, 160.0, &mut ev);
    assert_eq!(w.avatars[p as usize].health, 40);
    assert!(offence_events(&ev).contains(&offence::Event::Fury {
        player: p,
        on: true
    }));
    assert!((abilities::damage_mult(&w, Some(b), p) - 0.6).abs() < 1e-6);
    assert!((abilities::damage_mult(&w, Some(p), b) - 1.4).abs() < 1e-6);
    // 10 flat now takes (int)(10 * 0.6) = 6.
    abilities::hit_player(&mut w, b, p, dash, 0.0, 10.0, &mut ev);
    assert_eq!(w.avatars[p as usize].health, 34);
    // Death ends it (the statuses go with the player).
    abilities::hit_player(&mut w, b, p, dash, 0.0, 100.0, &mut ev);
    assert!(!w.avatars[p as usize].alive);
    assert!(w.abilities.as_ref().unwrap().offence.fury.is_empty());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn spiritual_presence_needs_the_grasp_to_hurt() {
    // `OnDealtDamage` with `DamageSourceID == TriggerAbility` (the grasp) only: another ability's hit gives nothing.
    let (mut w, p, b) = duel("lol.1v1.champions.jade", 5.0);
    let dash = index(&w, "lol.1v1.abilities.dash");
    let grasp = index(&w, "lol.1v1.abilities.dragons_grasp");
    let mut ev = Vec::new();
    abilities::hit_player(&mut w, p, b, dash, 0.1, 0.0, &mut ev);
    assert!(!has(&w, p, StatusKind::Defence));
    abilities::hit_player(&mut w, p, b, grasp, 0.1, 0.0, &mut ev);
    assert_eq!(amount(&w, p, StatusKind::Defence), Some(1.0 - 60.0 * 0.01));
    let left = abilities::kit(&w, p).unwrap().statuses[0]
        .remaining
        .unwrap();
    assert_eq!(left, 5.0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn electrostorm_follows_its_user_and_never_hurts() {
    // Electrostorm (no champion has it): channel 0.7 s with `PowerUp`, the storm 0.2 s (4 ticks) later, 7 m
    // around its user for 4 s. Its ability is no `IDamagingAbility`, so `DamagingAreaBehaviour.ApplyDamage` throws
    // and nobody is hurt.
    let (mut w, p, b) = duel("lol.1v1.champions.quick", 3.0);
    give(&mut w, p, "lol.1v1.abilities.electrostorm");
    step(
        &mut w,
        PlayerInput {
            ability: Some(0),
            ..idle(p)
        },
        b,
    );
    let k = abilities::kit(&w, p).unwrap();
    assert!(k.power_up && (k.channel - 0.65).abs() < 1e-4);
    let mut storm = None;
    for _ in 0..6 {
        let ev = step(&mut w, idle(p), b);
        if offence_events(&ev).iter().any(
            |e| matches!(e, offence::Event::Zone { storm: true, radius, .. } if *radius == 7.0),
        ) {
            storm = Some(w.tick - 1);
        }
    }
    let s = storm.expect("the storm");
    assert_eq!(s, 4);
    // Walk away: the storm follows.
    for _ in 0..20 {
        step(
            &mut w,
            PlayerInput {
                move_y: 1.0,
                yaw: -std::f32::consts::FRAC_PI_2,
                ..idle(p)
            },
            b,
        );
    }
    let z = &w.abilities.as_ref().unwrap().offence.zones[0];
    assert!(z.pos.distance(w.avatars[p as usize].pos) < 1e-3);
    while w.tick < s + 81 {
        step(&mut w, idle(p), b);
    }
    assert!(w.abilities.as_ref().unwrap().offence.zones.is_empty());
    assert_eq!(lost(&w, b), 0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn smoke_cloud_sits_at_the_feet_for_its_duration() {
    // Smoke Cloud at 10 (no champion has it): a cloud of `CloudRadius` 10 at the user's feet for `CloudDuration`
    // 9 s (180 ticks); the slot is activated as long (`IDurationAbility`), then cools down 11 s.
    let (mut w, p, b) = duel("lol.1v1.champions.quick", 3.0);
    give(&mut w, p, "lol.1v1.abilities.smoke_cloud");
    let feet = w.avatars[p as usize].pos;
    let ev = step(
        &mut w,
        PlayerInput {
            ability: Some(0),
            ..idle(p)
        },
        b,
    );
    assert!(offence_events(&ev).contains(&offence::Event::Cloud {
        player: p,
        pos: feet,
        radius: 10.0
    }));
    while w.tick < 180 {
        step(&mut w, idle(p), b);
    }
    assert_eq!(w.abilities.as_ref().unwrap().offence.clouds.len(), 1);
    assert!(abilities::kit(&w, p).unwrap().slots[0].activated);
    step(&mut w, idle(p), b);
    assert!(w.abilities.as_ref().unwrap().offence.clouds.is_empty());
    let s = &abilities::kit(&w, p).unwrap().slots[0];
    assert!(!s.activated && (s.cooldown - 11.0).abs() < 0.06);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn offence_abilities_are_deterministic() {
    // Same inputs, same hashes (every family state is hashed and restored).
    let run = || {
        let (mut w, p, b) = duel("lol.1v1.champions.tron", 8.0);
        let mut hashes = Vec::new();
        for t in 0..120 {
            let i = aim(&w, p, b, (t == 0).then_some(0));
            step(&mut w, i, b);
            hashes.push(w.state_hash());
        }
        hashes
    };
    assert_eq!(run(), run());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn dragons_grasp_pulls_a_practice_dummy() {
    // Dummies do not run the movement step: the pull moves their body directly (inferred). From 17.7 m (the
    // `ability_dragons_grasp` scenario) dummy #0 ends 2 m in front of and 0.5 m right of the player.
    let (mut w, p) = world_with_player("Practice", 4);
    w.set_champion(p, "lol.1v1.champions.jade", 10);
    place(&mut w, p, 50.0, -50.0);
    w.avatars[p as usize].immune_ticks = 0;
    let d = w
        .avatars
        .iter()
        .position(|a| a.pos.distance(Vec3::new(67.68, a.pos.y, -50.0)) < 0.5)
        .expect("dummy #0") as EntityId;
    let to = w.avatars[d as usize].pos + Vec3::Y * 0.9;
    let i = PlayerInput {
        ability: Some(0),
        ..aim_input(&w, p, to)
    };
    w.step(&[i]);
    for _ in 0..40 {
        w.step(&[PlayerInput { ability: None, ..i }]);
    }
    let (fwd, right) = w.avatars[p as usize].basis();
    let want = w.avatars[p as usize].pos + fwd * 2.0 + right * 0.5;
    let at = w.avatars[d as usize].pos;
    assert!(
        Vec3::new(at.x - want.x, 0.0, at.z - want.z).length() < 0.3,
        "{at} vs {want}"
    );
}
