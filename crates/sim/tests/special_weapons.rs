//! Task 23: the weapons no mode hands out: the railgun's charge and its piercing shot, the flamethrower's sphere and
//! the Tesla Cannon's box (`HitscanWeaponModel.cs:123-200`, `docs/port/sim.md` "Weapons that hit several targets").
mod common;

use common::*;
use glam::Vec3;
use rusty1v1_sim::combat::WeaponState;
use rusty1v1_sim::event::Target;
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};

/// Practice with `weapon` in hand at (20, -20) facing +X, and other players at the given places from there, alive
/// through anything.
fn line_up(weapon: &str, others: &[Vec3]) -> (World, EntityId, Vec<EntityId>) {
    let (mut w, p) = world_with_player("Practice", 5);
    let def = data()
        .weapons
        .by_id(&format!("lol.1v1.weapons.{weapon}"))
        .unwrap()
        .clone();
    w.cfg.kit.push(def);
    let k = w.cfg.kit.len() - 1;
    place(&mut w, p, 20.0, -20.0);
    let ids: Vec<EntityId> = others
        .iter()
        .map(|at| {
            let q = w.add_player(&mut Vec::new());
            place(&mut w, q, 20.0 + at.x, -20.0 + at.z);
            let a = &mut w.avatars[q as usize];
            (a.health, a.armor, a.immune_ticks) = (10_000, 0, 0);
            q
        })
        .collect();
    // In hand and ready.
    let ws = WeaponState::new(k, &w.cfg.kit[k], true, 100.0);
    let a = &mut w.avatars[p as usize];
    a.weapons.push(ws);
    a.slot = (a.weapons.len() - 1) as u8;
    a.immune_ticks = 0;
    (w, p, ids)
}

/// Who is hit by the shots of `ev`, in order.
fn struck(ev: &[SimEvent]) -> Vec<Target> {
    ev.iter()
        .filter_map(|e| match e {
            SimEvent::Hit { target, .. } => Some(*target),
            _ => None,
        })
        .collect()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn the_railgun_charges_for_a_second_and_a_half_and_goes_through_one_player() {
    // Near the aim point 20 m away: the shot comes from the camera, over the right shoulder.
    let at = |x: f32| Vec3::new(x, 0.0, 0.0);
    let (mut w, p, q) = line_up("railgun", &[at(15.0), at(17.0), at(19.0)]);
    let look = aim_input(&w, p, Vec3::new(40.0, 1.0, -20.0));
    let ev = w.step(&[PlayerInput { fire: true, ..look }]);
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::ChannelStarted { .. })));
    assert!(!ev.iter().any(|e| matches!(e, SimEvent::ShotFired { .. })));
    // A jump does not stop it, and it slows the player (`ChannelMoveSpeedMultiplier` 0.7).
    let mut ev = w.step(&[PlayerInput { jump: true, ..look }]);
    assert!((w.avatars[p as usize].speed_mult - 0.7).abs() < 1e-6);
    ev.extend(run(&mut w, look, 28));
    assert!(ev.iter().all(|e| !matches!(
        e,
        SimEvent::ShotFired { .. } | SimEvent::ChannelEnded { .. }
    )));
    // `ChannelTime` 1.5 s = 30 ticks after the trigger.
    let ev = w.step(&[look]);
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::ChannelEnded { used: true, .. })));
    assert!(ev.iter().any(|e| matches!(e, SimEvent::ShotFired { .. })));
    // `MaxTargetsHit` 2: the first two, not the third.
    assert_eq!(struck(&ev), [Target::Avatar(q[0]), Target::Avatar(q[1])]);
    // Its one round is gone: it reloads.
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::ReloadStarted { .. })));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn switching_stops_the_charge() {
    let (mut w, p, _) = line_up("railgun", &[]);
    let look = aim_input(&w, p, Vec3::new(40.0, 1.0, -20.0));
    run(&mut w, PlayerInput { fire: true, ..look }, 5);
    let mut ev = w.step(&[PlayerInput {
        slot: Some(0),
        ..look
    }]);
    ev.extend(run(&mut w, look, 40));
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::ChannelEnded { used: false, .. })));
    assert!(!ev.iter().any(|e| matches!(e, SimEvent::ShotFired { .. })));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn the_tesla_cannon_hits_everyone_in_its_box_and_nobody_past_its_range() {
    // `BoxCastSize` 5 x 3 over `Range` 6 m: 2 m to each side is in, 4 m is not.
    let (mut w, p, q) = line_up(
        "teslacannon",
        &[
            Vec3::new(4.0, 0.0, -2.0),
            Vec3::new(4.5, 0.0, 2.0),
            Vec3::new(4.0, 0.0, 4.0),
            Vec3::new(12.0, 0.0, 0.0),
        ],
    );
    let look = aim_input(&w, p, Vec3::new(40.0, 1.0, -20.0));
    let ev = w.step(&[PlayerInput { fire: true, ..look }]);
    let hit = struck(&ev);
    let players = |t: &&Target| matches!(t, Target::Avatar(_));
    assert_eq!(hit.iter().filter(players).count(), 2, "{hit:?}");
    assert!(hit.contains(&Target::Avatar(q[0])) && hit.contains(&Target::Avatar(q[1])));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn the_flamethrower_is_a_sphere_wide() {
    // 0.9 m beside the line: past a ray, within the 0.8 m sphere and the body's own width.
    let (mut w, p, q) = line_up("flamethrower", &[Vec3::new(3.0, 0.0, 0.9)]);
    let look = aim_input(&w, p, Vec3::new(40.0, 1.0, -20.0));
    let ev = w.step(&[PlayerInput { fire: true, ..look }]);
    assert!(struck(&ev).contains(&Target::Avatar(q[0])), "{ev:?}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn weapon_test_has_them_on_the_floor() {
    let (mut w, p) = world_with_player("WeaponTest", 1);
    run(&mut w, PlayerInput::default(), 5);
    for id in ["railgun", "teslacannon"] {
        let kit = rusty1v1_sim::items::kit_index(&w, id).unwrap();
        let items = w.items.as_ref().unwrap();
        let lies = |x: &&rusty1v1_sim::items::Pickup| matches!(x.kind, rusty1v1_sim::items::PickupKind::Weapon { def, .. } if def == kit);
        let at = items.pickups.values().find(lies).unwrap().pos;
        w.avatars[p as usize].pos = at + Vec3::Y * 0.2;
        let ev = run(
            &mut w,
            PlayerInput {
                player: p,
                interact: true,
                ..PlayerInput::default()
            },
            20,
        );
        let held = |w: &World| w.avatars[p as usize].weapons.iter().any(|x| x.def == kit);
        assert!(held(&w), "{id}: {ev:?}");
    }
}
