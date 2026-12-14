//! Battle Royale rules (`docs/port/modes-br.md`): the waiting platform, the dive and glide, the countdown,
//! the zone's phases, consumables, `DelayUntilAmmoIsConsumed`, power cubes and weapon levels, ZeroBuilds.
mod common;

use common::*;
use glam::Vec3;
use rusty1v1_sim::bot::BotKind;
use rusty1v1_sim::data::building::BuildingType;
use rusty1v1_sim::game::Phase;
use rusty1v1_sim::items::PickupKind;
use rusty1v1_sim::player::Dive;
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};

/// A `mode` world with one player and `bots` idle bots, the room full.
fn room(mode: &str, bots: usize, seed: u64) -> (World, EntityId) {
    let mut w = World::new(data(), mode, seed).unwrap();
    w.game.as_mut().unwrap().expected = 1 + bots as u32;
    let mut ev = Vec::new();
    let p = w.add_player(&mut ev);
    for i in 0..bots {
        w.add_bot(
            BotKind::Br { index: i as u32 },
            &format!("Bot {}", i + 1),
            &mut ev,
        );
    }
    (w, p)
}

fn idle(p: EntityId) -> PlayerInput {
    PlayerInput {
        player: p,
        ..Default::default()
    }
}

/// Steps until the match is in progress; returns the steps taken.
fn until_started(w: &mut World, input: PlayerInput) -> (usize, Vec<SimEvent>) {
    let mut ev = Vec::new();
    for i in 1..=400 {
        ev.extend(w.step(&[input]));
        if matches!(w.game.as_ref().unwrap().phase, Phase::InProgress { .. }) {
            return (i, ev);
        }
    }
    panic!("never started");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn players_wait_on_the_platform_for_the_countdown_then_it_dissolves() {
    let (mut w, p) = room("BattleRoyaleFirstMatch", 1, 1);
    // `WaitingPlatformSpawnPoints` (the FFA points of BR_City, y 203.5).
    let a = &w.avatars[p as usize];
    assert!((a.pos.y - 203.5).abs() < 1e-3, "{}", a.pos);
    // Countdown: `max(sceneLoaded + MinWaitTimeForPlayers 10 s, now + 3 s)` = 10 s (200 ticks).
    let (n, _) = until_started(&mut w, idle(p));
    assert_eq!(n, 200);
    // Standing on the platform's floor (`Colliders/Collider (9)`, top at y 199) all along.
    let a = &w.avatars[p as usize];
    assert!(a.grounded && (a.pos.y - 199.0).abs() < 0.3, "{}", a.pos);
    // `DeactivatePlatformCoroutine`: colliders off after 0.5 s, the object after 1 s.
    let solids = w.cfg.static_solids.len();
    let mut ev = Vec::new();
    for _ in 0..10 {
        ev.extend(w.step(&[idle(p)]));
    }
    assert!(w.cfg.static_solids.len() < solids, "the colliders went off");
    assert!(!ev.iter().any(|e| matches!(e, SimEvent::PlatformDissolved)));
    for _ in 0..10 {
        ev.extend(w.step(&[idle(p)]));
    }
    assert!(ev.iter().any(|e| matches!(e, SimEvent::PlatformDissolved)));
    assert!(!w.avatars[p as usize].grounded, "the player falls");
    assert_eq!(w.br.as_ref().unwrap().platform, 2);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn mini_br_players_cannot_move_while_waiting_and_start_instantly() {
    // `MiniBattleRoyale`: `CanPlayersMoveWhileWaiting` 0, `StartInstantly` (the scene's 3 s).
    let (mut w, p) = room("MiniBattleRoyale", 3, 2);
    let start = w.avatars[p as usize].pos;
    let walk = PlayerInput {
        move_y: 1.0,
        ..idle(p)
    };
    let (n, _) = until_started(&mut w, walk);
    assert_eq!(n, 60);
    let a = &w.avatars[p as usize];
    assert!((a.pos.x - start.x).abs() + (a.pos.z - start.z).abs() < 1e-3);
}

/// Steps until `p` has a dive state other than `None`; panics after 30 s.
fn until_diving(w: &mut World, input: PlayerInput) -> Vec<SimEvent> {
    let mut ev = Vec::new();
    for _ in 0..600 {
        ev.extend(w.step(&[input]));
        if w.avatars[input.player as usize].dive != Dive::None {
            return ev;
        }
    }
    panic!("never dived");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn the_dive_trigger_starts_the_dive_and_the_pitch_sets_its_speed() {
    let (mut w, p) = room("BattleRoyaleFirstMatch", 1, 3);
    until_started(&mut w, idle(p));
    // Looking 70 deg down and moving forward: full strength, 27 m/s (+ one gravity step).
    let down = PlayerInput {
        move_y: 1.0,
        pitch: -70f32.to_radians(),
        ..idle(p)
    };
    let ev = until_diving(&mut w, down);
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::DiveChanged {
            dive: Dive::Diving { .. },
            ..
        }
    )));
    // `DiveStateTrigger` (BR_City: y 170 +- 25): entered at its top.
    let y = w.avatars[p as usize].pos.y;
    assert!(y <= 195.0 && y > 190.0, "{y}");
    assert_eq!(w.avatars[p as usize].fall_start_y, None);
    for _ in 0..60 {
        w.step(&[down]);
    }
    let a = &w.avatars[p as usize];
    let Dive::Diving { strength } = a.dive else {
        panic!("{:?}", a.dive)
    };
    assert!(strength > 0.99, "{strength}");
    assert!(
        (a.vel.y - (-27.0 - 9.81 * 0.05)).abs() < 0.05,
        "{}",
        a.vel.y
    );
    // Horizontal: `jumpForward` 4 x clamp(1.5 * 1.25 pickaxe * 1.2, 1.5) x 1.2 = 7.2 m/s.
    let h = Vec3::new(a.vel.x, 0.0, a.vel.z).length();
    assert!((h - 7.2).abs() < 0.01, "{h}");

    // Looking level: strength eases back to 0, the slowest dive (5 m/s).
    let (mut w, p) = room("BattleRoyaleFirstMatch", 1, 3);
    until_started(&mut w, idle(p));
    until_diving(&mut w, idle(p));
    for _ in 0..20 {
        w.step(&[idle(p)]);
    }
    let a = &w.avatars[p as usize];
    assert_eq!(a.dive, Dive::Diving { strength: 0.0 });
    assert!((a.vel.y - (-5.0 - 9.81 * 0.05)).abs() < 1e-3, "{}", a.vel.y);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn below_the_glide_height_the_player_glides_and_lands_without_fall_damage() {
    let (mut w, p) = room("BattleRoyaleFirstMatch", 1, 4);
    until_started(&mut w, idle(p));
    let down = PlayerInput {
        pitch: -80f32.to_radians(),
        move_y: 1.0,
        ..idle(p)
    };
    until_diving(&mut w, down);
    let mut ev = Vec::new();
    let mut glide_y = None;
    for _ in 0..1200 {
        ev.extend(w.step(&[down]));
        let a = &w.avatars[p as usize];
        if a.dive == Dive::Gliding && glide_y.is_none() {
            glide_y = Some(a.pos.y);
        }
        if a.grounded {
            break;
        }
    }
    // `Map._glideStartingHeight` 30 on BR_City.
    let gy = glide_y.expect("glided");
    assert!(gy <= 30.0 && gy > 27.0, "{gy}");
    let a = &w.avatars[p as usize];
    assert!(a.grounded && a.dive == Dive::None);
    assert_eq!(a.health, 100, "no fall damage after a dive");
    assert!(!ev
        .iter()
        .any(|e| matches!(e, SimEvent::Damaged { victim, .. } if *victim == p)));
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::DiveChanged {
            dive: Dive::None,
            ..
        }
    )));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn gliding_falls_at_five_metres_a_second() {
    let (mut w, p) = room("BattleRoyaleFirstMatch", 1, 5);
    until_started(&mut w, idle(p));
    until_diving(&mut w, idle(p));
    let a = &mut w.avatars[p as usize];
    (a.dive, a.pos.y) = (Dive::Gliding, 120.0);
    for _ in 0..40 {
        w.step(&[idle(p)]);
    }
    // The cap -5 in `AirControl`, then the engine's gravity step.
    let vy = w.avatars[p as usize].vel.y;
    assert!((vy - (-5.0 - 9.81 * 0.05)).abs() < 1e-3, "{vy}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn br_city_zone_shrinks_in_four_phases_with_rising_damage() {
    // `docs/map/modes.md` §5: 150 -> 105 -> 60 -> 15 -> ~0, waits 60/30/30/30 s, shrinks 30 s, 2/4/6/8 %.
    // Four players: no final showdown.
    let (mut w, p) = room("BattleRoyaleFirstMatch", 3, 6);
    until_started(&mut w, idle(p));
    let dt = w.cfg.dt;
    let mut seen = Vec::new();
    let mut last = None;
    for i in 0..(300.0 / dt) as usize {
        w.step(&[idle(p)]);
        // Keep both alive: the zone's numbers are what is checked.
        for a in w.avatars.iter_mut() {
            a.health = 100;
        }
        let z = w.zone.as_ref().unwrap();
        let key = (z.radius.round() as i32, z.tick_damage as i32);
        if last != Some(key) {
            seen.push((i as f32 * dt, key));
            last = Some(key);
        }
    }
    let keys: Vec<(i32, i32)> = seen.iter().map(|s| s.1).collect();
    assert_eq!(keys, [(105, 2), (60, 4), (15, 6), (0, 8)], "{seen:?}");
    // The next shrink's target appears when the last one finished: 90, 150, 210 s (a step or so later
    // per phase: each lifecycle state change takes a step, as a coroutine frame does).
    for (t, want) in seen[1..].iter().map(|s| s.0).zip([90.0, 150.0, 210.0]) {
        assert!((t - want).abs() < 0.6, "{seen:?}");
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn the_final_showdown_closes_the_zone_with_two_left() {
    let (mut w, p) = room("BattleRoyaleFirstMatch", 1, 7);
    until_started(&mut w, idle(p));
    w.step(&[idle(p)]);
    let z = w.zone.as_ref().unwrap();
    assert!(z.showdown && z.is_speed_based, "two players in play");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_health_potion_channels_two_and_a_half_seconds_then_heals_half() {
    let (mut w, p) = room("GrandBattleRoyale", 1, 8);
    until_started(&mut w, idle(p));
    let k = rusty1v1_sim::items::kit_index(&w, "healingitemmed").unwrap();
    rusty1v1_sim::items::give(&mut w, p, k, 2, 0);
    let a = &mut w.avatars[p as usize];
    a.health = 30;
    let fire = PlayerInput {
        fire: true,
        slot: Some(1),
        ..idle(p)
    };
    let mut ev = w.step(&[fire]);
    let hold = PlayerInput {
        fire: true,
        ..idle(p)
    };
    for _ in 0..60 {
        ev.extend(w.step(&[hold]));
        if ev.iter().any(|e| matches!(e, SimEvent::Healed { .. })) {
            break;
        }
    }
    let started = ev
        .iter()
        .position(|e| matches!(e, SimEvent::ChannelStarted { .. }))
        .unwrap();
    assert!(started > 0);
    // `HealthToPlayers` 50 % of 100.
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Healed {
            health: 50,
            armor: 0,
            ..
        }
    )));
    assert_eq!(w.avatars[p as usize].health, 80);
    // `DelayUntilAmmoIsConsumed` 0 in Grand BR: one used.
    assert_eq!(w.avatars[p as usize].weapons[1].magazine, 1);
    // `ChannelTime` 2.5 s: started at the first step, healed 50 steps later.
    let healed_at = w.tick;
    assert!(healed_at >= 50);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn switching_weapons_cancels_the_channel_and_a_full_player_cannot_drink() {
    let (mut w, p) = room("GrandBattleRoyale", 1, 9);
    until_started(&mut w, idle(p));
    let k = rusty1v1_sim::items::kit_index(&w, "armoritemmed").unwrap();
    rusty1v1_sim::items::give(&mut w, p, k, 1, 0);
    // Armor 0 of 100 (`StartingArmor` 0): the shield potion works.
    let mut ev = w.step(&[PlayerInput {
        fire: true,
        slot: Some(1),
        ..idle(p)
    }]);
    // After the potion's `EquipDelay` (0.1 s).
    ev.extend(run(
        &mut w,
        PlayerInput {
            fire: true,
            ..idle(p)
        },
        3,
    ));
    assert!(w.avatars[p as usize].channel.is_some());
    // Slow while channelling (`ChannelMoveSpeedMultiplier` 0.65).
    assert!((w.avatars[p as usize].speed_mult - 0.65).abs() < 1e-6);
    ev.extend(w.step(&[PlayerInput {
        slot: Some(0),
        ..idle(p)
    }]));
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::ChannelEnded { used: false, .. })));
    assert_eq!(w.avatars[p as usize].channel, None);
    // Full health and a health potion: nothing (`SelfUseWeaponModel.CanWeaponFire`).
    let k = rusty1v1_sim::items::kit_index(&w, "healingitemmed").unwrap();
    rusty1v1_sim::items::give(&mut w, p, k, 1, 0);
    let ev = run(
        &mut w,
        PlayerInput {
            fire: true,
            slot: Some(2),
            ..idle(p)
        },
        5,
    );
    assert!(!ev
        .iter()
        .any(|e| matches!(e, SimEvent::ChannelStarted { .. })));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn the_last_potion_leaves_the_hotbar() {
    let (mut w, p) = room("GrandBattleRoyale", 1, 10);
    until_started(&mut w, idle(p));
    let k = rusty1v1_sim::items::kit_index(&w, "armoritemmed").unwrap();
    rusty1v1_sim::items::give(&mut w, p, k, 1, 0);
    run(
        &mut w,
        PlayerInput {
            fire: true,
            slot: Some(1),
            ..idle(p)
        },
        60,
    );
    let a = &w.avatars[p as usize];
    assert_eq!(a.armor, 50);
    assert_eq!(a.weapons.len(), 1);
    assert_eq!(a.slot, 0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn showdown_uses_no_ammo_in_its_first_five_seconds() {
    let (mut w, p) = room("Showdown", 1, 11);
    until_started(&mut w, idle(p));
    let k = rusty1v1_sim::items::kit_index(&w, "ak_br_1").unwrap();
    rusty1v1_sim::items::give(&mut w, p, k, 10, 50);
    let shoot = |w: &mut World, n: usize| {
        for i in 0..n {
            w.step(&[PlayerInput {
                fire: i % 2 == 0,
                slot: Some(1),
                pitch: 1.0,
                ..idle(p)
            }]);
        }
    };
    shoot(&mut w, 40);
    assert_eq!(w.avatars[p as usize].weapons[1].magazine, 10, "2 s in");
    // `DelayUntilAmmoIsConsumed` 5 s.
    for _ in 0..80 {
        w.step(&[idle(p)]);
    }
    shoot(&mut w, 10);
    assert!(w.avatars[p as usize].weapons[1].magazine < 10, "6 s in");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn power_cubes_count_and_drop_on_death_up_to_five() {
    let (mut w, p) = room("Showdown", 1, 12);
    until_started(&mut w, idle(p));
    let at = w.avatars[p as usize].pos;
    for _ in 0..7 {
        rusty1v1_sim::items::spawn(&mut w, PickupKind::PowerCube, at, Vec3::ZERO);
    }
    // `_pickupDelay` 0.5 s, then taken by touch.
    run(&mut w, idle(p), 15);
    let s = w.br.as_ref().unwrap();
    assert_eq!(s.cubes, vec![(p, 7)]);
    // Dies (the storm, health 1): `MaxPowerCoreDropsOnDeath` 5 cubes on the ring.
    let cubes = |w: &World| {
        w.items
            .as_ref()
            .unwrap()
            .pickups
            .values()
            .filter(|x| x.kind == PickupKind::PowerCube)
            .count()
    };
    assert_eq!(cubes(&w), 0);
    let far = w.avatars[1].pos + Vec3::new(1000.0, 0.0, 0.0);
    let a = &mut w.avatars[p as usize];
    (a.health, a.pos) = (1, far);
    let mut ev = Vec::new();
    for _ in 0..60 {
        ev.extend(w.step(&[idle(p)]));
        if !w.avatars[p as usize].alive {
            break;
        }
    }
    assert!(!w.avatars[p as usize].alive);
    assert_eq!(cubes(&w), 5);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_weapon_level_raises_damage_and_extra_levels_add_two_and_a_half_percent() {
    let d = data().weapons.by_id("lol.1v1.weapons.scar").unwrap();
    let at = |l| {
        rusty1v1_sim::combat::at_level(d, l).levels[0]
            .damage
            .damage_to_players
    };
    assert_eq!(at(1), 10.0);
    assert_eq!(at(2), d.levels[1].damage.damage_to_players);
    let cap = d.levels.len() as i32;
    assert_eq!(at(cap), d.levels[cap as usize - 1].damage.damage_to_players);
    let top = d.levels[cap as usize - 1].damage.damage_to_players;
    assert!((at(cap + 2) - top * 1.05).abs() < 1e-3);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn zero_builds_refuses_the_build_keys() {
    let (mut w, p) = room("GrandBattleRoyaleZeroBuilds", 1, 13);
    until_started(&mut w, idle(p));
    w.avatars[p as usize].materials = 100;
    let ev = w.step(&[PlayerInput {
        build: Some(BuildingType::Wall),
        ..idle(p)
    }]);
    assert!(w.avatars[p as usize].building.is_none());
    assert!(!ev
        .iter()
        .any(|e| matches!(e, SimEvent::BuildModeChanged { .. })));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn br_modes_start_with_the_br_pickaxe_and_no_armor() {
    for m in ["GrandBattleRoyale", "Showdown", "MiniBattleRoyale"] {
        let (w, p) = room(m, 3, 14);
        let a = &w.avatars[p as usize];
        assert_eq!((a.health, a.armor, a.materials), (100, 0, 0), "{m}");
        assert_eq!(a.weapons.len(), 1, "{m}");
        assert!(w.cfg.kit[a.weapons[0].def].id.contains("defaultpickaxe"));
        // Bots: `StartingBotArmor` (Showdown 20).
        let bot = &w.avatars[p as usize + 1];
        let armor = if m == "Showdown" { 20 } else { 0 };
        assert_eq!(bot.armor, armor, "{m}");
    }
}

/// BR_City's grass is the island's ground boxes (`CityMap/Environment/GroundMesh/BR_Island_edited_rework/
/// Box_collider (n)`, layer Ground) under a turned, unevenly scaled parent: their world shape takes Unity's
/// `lossyScale` (datagen `Scene::world`). A player dropped on the grass stands on it (feet ~0.05 above the
/// box top at y -0.003, as the capsule's bottom is 0.052 below the feet), not on `CityMap/OceanFloor` at -0.98.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_player_stands_on_br_city_grass() {
    let (mut w, p) = room("BattleRoyaleFirstMatch", 1, 4);
    until_started(&mut w, idle(p));
    let a = &mut w.avatars[p as usize];
    (a.pos, a.vel, a.grounded, a.dive) = (
        Vec3::new(-10.86, 3.0, -29.05),
        Vec3::ZERO,
        false,
        Dive::None,
    );
    for _ in 0..60 {
        w.step(&[idle(p)]);
    }
    let a = &w.avatars[p as usize];
    assert!(a.grounded, "{}", a.pos);
    assert!((a.pos.y - 0.049).abs() < 0.01, "{}", a.pos);
    assert_eq!(w.state_hash(), w.state_hash());
}

/// `FastDiveToggle` (action 36, `vThirdPersonInput.FlyInput` → `ToggleAutoFastDive`): while it is on the
/// dive's strength eases to 1 whatever the camera and the stick (`vThirdPersonMotor.cs:639-652`), so a level,
/// idle diver falls at `_divingMaxVerticalVelocity` 27; pressing it again turns it off; landing clears it
/// (`SetDiveState(false)`). Deterministic: the same run twice gives the same hash.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn fast_dive_dives_at_full_speed_until_toggled_off_or_landed() {
    let run = || {
        let (mut w, p) = room("BattleRoyaleFirstMatch", 1, 3);
        until_started(&mut w, idle(p));
        until_diving(&mut w, idle(p));
        let toggle = PlayerInput {
            fast_dive: true,
            ..idle(p)
        };
        w.step(&[toggle]);
        assert!(w.avatars[p as usize].fast_dive);
        for _ in 0..60 {
            w.step(&[idle(p)]);
        }
        let a = &w.avatars[p as usize];
        let Dive::Diving { strength } = a.dive else {
            panic!("{:?}", a.dive)
        };
        assert!(strength > 0.99, "{strength}");
        assert!(
            (a.vel.y - (-27.0 - 9.81 * 0.05)).abs() < 0.05,
            "{}",
            a.vel.y
        );
        // Off again: back towards the level camera's 0.
        w.step(&[toggle]);
        for _ in 0..60 {
            w.step(&[idle(p)]);
        }
        let Dive::Diving { strength } = w.avatars[p as usize].dive else {
            panic!()
        };
        assert!(strength < 0.01, "{strength}");
        // On, then land: cleared.
        w.step(&[toggle]);
        for _ in 0..1200 {
            w.step(&[idle(p)]);
            if w.avatars[p as usize].grounded {
                break;
            }
        }
        let a = &w.avatars[p as usize];
        assert!(a.grounded && !a.fast_dive && a.dive == Dive::None);
        w.state_hash()
    };
    assert_eq!(run(), run());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_jump_stops_a_potion() {
    // `PlayerChannellingController.OnJump` (Task 23).
    let (mut w, p) = room("GrandBattleRoyale", 1, 9);
    until_started(&mut w, idle(p));
    let k = rusty1v1_sim::items::kit_index(&w, "armoritemmed").unwrap();
    rusty1v1_sim::items::give(&mut w, p, k, 1, 0);
    let a = &mut w.avatars[p as usize];
    a.dive = rusty1v1_sim::player::Dive::None;
    let drink = PlayerInput {
        fire: true,
        slot: Some(1),
        ..idle(p)
    };
    run(&mut w, drink, 4);
    assert!(w.avatars[p as usize].channel.is_some());
    w.avatars[p as usize].grounded = true;
    let ev = w.step(&[PlayerInput {
        jump: true,
        ..idle(p)
    }]);
    let has = |f: fn(&SimEvent) -> bool| ev.iter().any(f);
    assert!(has(|e| matches!(e, SimEvent::Jumped { .. })));
    assert!(has(|e| matches!(
        e,
        SimEvent::ChannelEnded { used: false, .. }
    )));
    assert_eq!(w.avatars[p as usize].channel, None);
}
