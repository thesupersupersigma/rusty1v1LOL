//! The ability core (Task 16, `abilities/mod.rs`): champions, slots (stocks, cooldown, reuse delay, duration), presses,
//! statuses, the damage helpers and the hash. Numbers from `abilities.ron` (`docs/map/combat.md` §3.6), worked out
//! by hand in each test.
mod common;

use common::*;
use rusty1v1_sim::abilities::{self, AbilityEvent, Reapply, Status, StatusKind};
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};

fn quick(level: u8) -> (World, EntityId) {
    let (mut w, p) = world_with_player("Practice", 1);
    w.set_champion(p, "lol.1v1.champions.quick", level);
    place(&mut w, p, 0.0, 0.0);
    (w, p)
}

fn press(p: EntityId, slot: u8) -> PlayerInput {
    PlayerInput {
        player: p,
        ability: Some(slot),
        ..Default::default()
    }
}

fn idle(p: EntityId) -> PlayerInput {
    PlayerInput {
        player: p,
        ..Default::default()
    }
}

fn used(ev: &[SimEvent]) -> usize {
    ev.iter()
        .filter(|e| {
            matches!(
                e,
                SimEvent::Ability {
                    what: AbilityEvent::Used { .. },
                    ..
                }
            )
        })
        .count()
}

fn slot0(w: &World, p: EntityId) -> abilities::Slot {
    abilities::kit(w, p).unwrap().slots[0].clone()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_champion_fills_its_slots_like_setup_abilities() {
    let d = data();
    // Quick at level 10: Dash in slot 0 with 3 stocks (`DashLevelData.MaxStock`), On The Run as the passive, no ultimate.
    let (w, p) = quick(10);
    let k = abilities::kit(&w, p).unwrap();
    let dash = d.abilities.by_id("lol.1v1.abilities.dash").unwrap().0 as u16;
    assert_eq!(k.slots[0].ability, Some(dash));
    assert_eq!((k.slots[0].stock, k.slots[0].max_stock), (3, 3));
    assert_eq!(k.slots[1].ability, None);
    let otr = d.abilities.by_id("lol.1v1.abilities.on_the_run").unwrap().0 as u16;
    assert_eq!(k.passive, Some(otr));
    // Below level 3 no passive (`ChampionLevel >= 3`).
    let (w, p) = quick(2);
    assert_eq!(abilities::kit(&w, p).unwrap().passive, None);
    // An unknown champion is the default one (Quick); levels clamp to 10.
    let (mut w, p) = world_with_player("Practice", 1);
    w.set_champion(p, "nobody", 99);
    let k = abilities::kit(&w, p).unwrap();
    assert_eq!(d.abilities.champions[k.champion as usize].asset, "Quick");
    assert_eq!(k.level, 10);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn stocks_reuse_delay_and_cooldown_count_like_the_slot() {
    // Dash at level 10: 3 stocks, reuse delay 0.25 s (5 ticks), cooldown 5 s (100 ticks), one stock back per cooldown.
    let (mut w, p) = quick(10);
    let ev = w.step(&[press(p, 0)]);
    assert_eq!(used(&ev), 1);
    let s = slot0(&w, p);
    // `ApplyCooldown` on a full slot: the cooldown starts and a stock goes; then one tick counted (`Update`).
    assert_eq!(s.stock, 2);
    assert!((s.cooldown - (5.0 - 0.05)).abs() < 1e-4, "{}", s.cooldown);
    assert!(s.reuse > 0.0);
    // Within the reuse delay the press fails.
    let ev = w.step(&[press(p, 0)]);
    assert_eq!(used(&ev), 0);
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Ability {
            what: AbilityEvent::Failed { slot: 0 },
            ..
        }
    )));
    run(&mut w, idle(p), 5);
    assert_eq!(used(&w.step(&[press(p, 0)])), 1);
    run(&mut w, idle(p), 5);
    assert_eq!(used(&w.step(&[press(p, 0)])), 1);
    assert_eq!(slot0(&w, p).stock, 0);
    // No stock: fails until the cooldown (started at the first press, tick 1) gives one back at its 100th tick.
    run(&mut w, idle(p), 5);
    assert_eq!(used(&w.step(&[press(p, 0)])), 0);
    while slot0(&w, p).stock == 0 {
        w.step(&[idle(p)]);
    }
    assert_eq!(
        w.tick, 100,
        "the first stock is back 100 ticks after the first press"
    );
    assert_eq!(slot0(&w, p).stock, 1);
    // The cooldown runs on for the next stock, then stops at full.
    run(&mut w, idle(p), 210);
    let s = slot0(&w, p);
    assert_eq!((s.stock, s.cooldown), (3, 0.0));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_duration_ability_stays_activated_then_cools_down() {
    // Bat Swarm at level 10: duration 4 s (80 ticks, `IDurationAbility`), cooldown 12 s afterwards.
    let (mut w, p) = world_with_player("Practice", 1);
    w.set_champion(p, "lol.1v1.champions.fang", 10);
    place(&mut w, p, 0.0, 0.0);
    let d = &w.cfg.abilities.abilities[slot0(&w, p).ability.unwrap() as usize];
    assert_eq!(
        (d.value(10, "Duration"), d.value(10, "Cooldown")),
        (4.0, 12.0)
    );
    w.step(&[press(p, 0)]);
    let s = slot0(&w, p);
    assert!(s.activated);
    assert_eq!(
        (s.stock, s.cooldown),
        (1, 0.0),
        "no cooldown while it lasts"
    );
    // Pressed again while activated it fails, and Bat Swarm's key also cancels it (`abilities_mobility.rs`).
    w.step(&[idle(p)]);
    let mut ended = None;
    for _ in 0..100 {
        let ev = w.step(&[idle(p)]);
        if ev.iter().any(|e| {
            matches!(
                e,
                SimEvent::Ability {
                    what: AbilityEvent::Ended { slot: 0 },
                    ..
                }
            )
        }) {
            ended = Some(w.tick);
            break;
        }
    }
    // Performed in the step of tick 0, ends at tick 0 + 80: the step that runs at tick 80 (tick 81 after it).
    assert_eq!(ended, Some(81));
    let s = slot0(&w, p);
    assert!(!s.activated);
    assert_eq!(s.stock, 0);
    assert!((s.cooldown - (12.0 - 0.05)).abs() < 1e-4);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_respawn_and_a_dive_give_the_stocks_back() {
    let (mut w, p) = quick(10);
    w.step(&[press(p, 0)]);
    assert_eq!(slot0(&w, p).stock, 2);
    // A respawn is a new controller: full slots, no statuses.
    let dash = slot0(&w, p).ability.unwrap();
    let mut ev = Vec::new();
    abilities::add_status(
        &mut w,
        p,
        Status {
            kind: StatusKind::Speed,
            ability: dash,
            source: None,
            remaining: Some(1.0),
            stacks: 1,
            amount: 50.0,
            timer: 0.0,
        },
        Reapply::RefreshDuration,
        &mut ev,
    );
    w.avatars[p as usize].health = 1;
    let mut ev = Vec::new();
    abilities::hit_player(&mut w, p, p, dash, 1.0, 0.0, &mut ev);
    assert!(w.avatars[p as usize].alive, "an ability spares its owner");
    let (w2, p2) = (&mut w, p);
    let pos = w2.avatars[p2 as usize].pos;
    w2.avatars[p2 as usize].alive = false;
    w2.avatars[p2 as usize].respawn_ticks = Some(1);
    w2.step(&[idle(p2)]);
    assert!(w2.avatars[p2 as usize].alive);
    let _ = pos;
    let k = abilities::kit(&w, p).unwrap();
    assert_eq!((k.slots[0].stock, k.slots[0].cooldown), (3, 0.0));
    assert!(k.statuses.is_empty());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn ability_damage_and_the_multipliers() {
    // `CalculateAbilityDamage`: ceil((0 * 0.4 + 200) * m); every champion's power score is 0.
    let (mut w, a) = quick(10);
    assert_eq!(abilities::ability_damage(&w, a, 0.1), 20.0);
    assert_eq!(abilities::ability_damage(&w, a, 0.08), 16.0);
    assert_eq!(abilities::ability_damage(&w, a, 0.05), 10.0);
    let mut ev = Vec::new();
    let b = w.add_player(&mut ev);
    w.set_champion(b, "lol.1v1.champions.sentinel", 10);
    place(&mut w, b, 5.0, 0.0);
    w.avatars[b as usize].immune_ticks = 0;
    let dash = slot0(&w, a).ability.unwrap();
    let (h0, a0) = (w.avatars[b as usize].health, w.avatars[b as usize].armor);
    assert_eq!(
        abilities::hit_player(&mut w, a, b, dash, 0.1, 0.0, &mut ev),
        20
    );
    assert_eq!(
        w.avatars[b as usize].health + w.avatars[b as usize].armor,
        h0 + a0 - 20
    );
    // A 30 % damage reduction (`DefenceMultiplier` 0.7): 20 * 0.7 = 14 (`(int)`).
    abilities::add_status(
        &mut w,
        b,
        Status {
            kind: StatusKind::Defence,
            ability: dash,
            source: None,
            remaining: None,
            stacks: 1,
            amount: 0.7,
            timer: 0.0,
        },
        Reapply::AddAsNew,
        &mut ev,
    );
    assert_eq!(abilities::damage_mult(&w, Some(a), b), 0.7);
    assert_eq!(
        abilities::hit_player(&mut w, a, b, dash, 0.1, 0.0, &mut ev),
        14
    );
    // Offence 1.3 on the attacker: 20 * 0.7 * 1.3 = 18.2 → 18; not on oneself.
    abilities::add_status(
        &mut w,
        a,
        Status {
            kind: StatusKind::Offence,
            ability: dash,
            source: None,
            remaining: None,
            stacks: 1,
            amount: 1.3,
            timer: 0.0,
        },
        Reapply::AddAsNew,
        &mut ev,
    );
    assert_eq!(
        abilities::hit_player(&mut w, a, b, dash, 0.1, 0.0, &mut ev),
        18
    );
    assert_eq!(abilities::damage_mult(&w, Some(a), a), 1.0);
    // Immune: nothing.
    abilities::add_status(
        &mut w,
        b,
        Status {
            kind: StatusKind::Immune,
            ability: dash,
            source: None,
            remaining: Some(0.1),
            stacks: 1,
            amount: 0.0,
            timer: 0.0,
        },
        Reapply::AddAsNew,
        &mut ev,
    );
    assert_eq!(
        abilities::hit_player(&mut w, a, b, dash, 0.1, 0.0, &mut ev),
        0
    );
    // The status runs out after 0.1 s (2 ticks).
    run(&mut w, idle(a), 2);
    assert!(!abilities::immune(&w, b));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn speed_statuses_scale_the_walk_and_a_channel_holds_the_weapons() {
    // `MovementSpeedStatus` +50 % → the body walks 1.5 x as far in the same time.
    let walk = |pct: Option<f32>| {
        let (mut w, p) = quick(10);
        if let Some(pct) = pct {
            let mut ev = Vec::new();
            abilities::add_status(
                &mut w,
                p,
                Status {
                    kind: StatusKind::Speed,
                    ability: 0,
                    source: None,
                    remaining: None,
                    stacks: 1,
                    amount: pct,
                    timer: 0.0,
                },
                Reapply::RefreshDuration,
                &mut ev,
            );
        }
        let x0 = w.avatars[p as usize].pos;
        let input = PlayerInput {
            player: p,
            move_y: 1.0,
            yaw: w.avatars[p as usize].yaw,
            ..Default::default()
        };
        run(&mut w, input, 40);
        (w.avatars[p as usize].pos - x0).length()
    };
    let (base, fast) = (walk(None), walk(Some(50.0)));
    assert!((fast / base - 1.5).abs() < 0.02, "{base} {fast}");
    // `IsChannellingAbility`: no shots.
    let (mut w, p) = quick(10);
    abilities::channel(&mut w, p, 0.5, true);
    let fire = PlayerInput {
        player: p,
        fire: true,
        slot: Some(1),
        ..Default::default()
    };
    // 0.5 s = 10 ticks of no shots.
    let ev = run(&mut w, fire, 9);
    assert!(!ev.iter().any(|e| matches!(e, SimEvent::ShotFired { .. })));
    assert!(abilities::channeling(&w, p));
    run(&mut w, fire, 2);
    assert!(!abilities::channeling(&w, p));
    let ev = run(&mut w, fire, 60);
    assert!(ev.iter().any(|e| matches!(e, SimEvent::ShotFired { .. })));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn abilities_are_deterministic_and_restored_from_the_state() {
    let script = |w: &mut World, p: EntityId| {
        for t in 0..120 {
            let i = if t % 7 == 0 { press(p, 0) } else { idle(p) };
            w.step(&[i]);
        }
    };
    let (mut a, p) = quick(10);
    let (mut b, q) = quick(10);
    script(&mut a, p);
    script(&mut b, q);
    assert_eq!(a.state_hash(), b.state_hash());
    // A world restored from a snapshot's state continues the same.
    let (mut c, r) = quick(10);
    c.set_state(a.state());
    assert_eq!(c.state_hash(), a.state_hash());
    a.step(&[press(p, 0)]);
    c.step(&[press(r, 0)]);
    assert_eq!(c.state_hash(), a.state_hash());
    // Without a champion nothing changes: no ability state at all.
    let (w, _) = world_with_player("Practice", 1);
    assert!(w.abilities.is_none());
}
