//! Task 20 gameplay rows (`docs/port/sim.md` "Task 20"): god mode while waiting to dive, the Shadow Clone decoy's
//! knockback, the reload of an empty magazine and the dry-fire click. Expectations worked out by hand in each test.
mod common;

use common::*;
use glam::Vec3;
use rusty1v1_sim::abilities::{mobility, AbilityEvent};
use rusty1v1_sim::data::combat::{ExplosionData, ExplosionVfxType};
use rusty1v1_sim::game::Phase;
use rusty1v1_sim::player::Dive;
use rusty1v1_sim::projectile::{self, Blast};
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};
use std::f32::consts::FRAC_PI_2;

fn idle(p: EntityId) -> PlayerInput {
    PlayerInput {
        player: p,
        ..Default::default()
    }
}

// ---------------------------------------------------------------- auto-reload and the dry fire

/// Practice with finite ammo, the AR (slot 2: magazine 30, reload 2.24 s = 45 ticks) in hand, looking up.
fn rifle(magazine: i32, reserve: i32) -> (World, EntityId, PlayerInput) {
    let (mut w, p) = world_with_player("Practice", 3);
    w.cfg.mode.is_weapon_ammo_unlimited = false;
    place(&mut w, p, 0.0, 0.0);
    let up = PlayerInput {
        pitch: 1.2,
        ..idle(p)
    };
    w.step(&[PlayerInput {
        slot: Some(2),
        ..up
    }]);
    run(&mut w, up, 10); // the equip delay
    let wpn = &mut w.avatars[p as usize].weapons[2];
    (wpn.magazine, wpn.reserve, wpn.reload_ticks) = (magazine, reserve, None);
    (w, p, up)
}

fn count(ev: &[SimEvent], f: impl Fn(&SimEvent) -> bool) -> usize {
    ev.iter().filter(|e| f(e)).count()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn the_shot_that_empties_the_magazine_starts_the_reload() {
    // `WeaponModel.Fire` (`WeaponModel.cs:287-291`): after `ExecuteAttack`, `CurrentMagazine <= 0` → `Reload()`.
    let (mut w, p, up) = rifle(1, 5);
    let ev = w.step(&[PlayerInput { fire: true, ..up }]);
    assert_eq!(count(&ev, |e| matches!(e, SimEvent::ShotFired { .. })), 1);
    assert_eq!(
        count(&ev, |e| matches!(e, SimEvent::ReloadStarted { .. })),
        1,
        "{ev:?}"
    );
    // 45 ticks later the 5 rounds left are in: the step above started it, 44 more count it down.
    let ev = run(&mut w, up, 44);
    assert!(!ev.iter().any(|e| matches!(e, SimEvent::Reloaded { .. })));
    let ev = run(&mut w, up, 1);
    assert!(ev.contains(&SimEvent::Reloaded {
        player: p,
        slot: 2,
        magazine: 5
    }));
    assert_eq!(w.avatars[p as usize].weapons[2].reserve, 0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn an_empty_weapon_reloads_when_it_is_equipped() {
    // `WeaponModel.Equip` (`WeaponModel.cs:251-260`): `CurrentMagazine <= 0` → `Reload()`; `Unequip` cancels it.
    let (mut w, p, up) = rifle(0, 60);
    let ev = w.step(&[PlayerInput {
        slot: Some(1),
        ..up
    }]);
    assert!(!ev
        .iter()
        .any(|e| matches!(e, SimEvent::ReloadStarted { .. })));
    let ev = w.step(&[PlayerInput {
        slot: Some(2),
        ..up
    }]);
    assert!(
        ev.contains(&SimEvent::ReloadStarted { player: p, slot: 2 }),
        "{ev:?}"
    );
    // Away and back: the reload was cancelled and starts again from the beginning.
    w.step(&[PlayerInput {
        slot: Some(1),
        ..up
    }]);
    assert_eq!(w.avatars[p as usize].weapons[2].reload_ticks, None);
    let ev = w.step(&[PlayerInput {
        slot: Some(2),
        ..up
    }]);
    assert!(ev.contains(&SimEvent::ReloadStarted { player: p, slot: 2 }));
    // 2.24 s = 45 ticks from the equip: 44 more steps do not finish it, the 45th does.
    let ev = run(&mut w, up, 44);
    assert!(!ev.iter().any(|e| matches!(e, SimEvent::Reloaded { .. })));
    let ev = run(&mut w, up, 1);
    assert!(ev.contains(&SimEvent::Reloaded {
        player: p,
        slot: 2,
        magazine: 30
    }));
    // A weapon with rounds left does not reload on equip.
    let (mut w, p, up) = rifle(7, 60);
    w.step(&[PlayerInput {
        slot: Some(1),
        ..up
    }]);
    let ev = w.step(&[PlayerInput {
        slot: Some(2),
        ..up
    }]);
    assert!(!ev.contains(&SimEvent::ReloadStarted { player: p, slot: 2 }));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_click_on_an_empty_weapon_without_ammo_dry_fires_once_per_press() {
    // `TryFireWeapon` (`WeaponsController.cs:1059-1075`): magazine 0 and no ammo → `PlayEmptyClipEffects` on the
    // first click only; with ammo left the pull reloads instead.
    let (mut w, p, up) = rifle(0, 0);
    let fire = PlayerInput { fire: true, ..up };
    let ev = run(&mut w, fire, 10);
    assert_eq!(
        count(&ev, |e| *e == SimEvent::DryFire { player: p, slot: 2 }),
        1,
        "held: one click"
    );
    assert!(!ev.iter().any(|e| matches!(
        e,
        SimEvent::ShotFired { .. } | SimEvent::ReloadStarted { .. }
    )));
    run(&mut w, up, 1);
    let ev = run(&mut w, fire, 1);
    assert_eq!(count(&ev, |e| matches!(e, SimEvent::DryFire { .. })), 1);
    // Ammo left: no click, the reload starts.
    let (mut w, p, up) = rifle(0, 12);
    let ev = w.step(&[PlayerInput { fire: true, ..up }]);
    assert!(!ev.iter().any(|e| matches!(e, SimEvent::DryFire { .. })));
    assert!(ev.contains(&SimEvent::ReloadStarted { player: p, slot: 2 }));
}

// ---------------------------------------------------------------- god mode while waiting to dive

/// A Battle Royale room of one whose mode has `DoPlayersStartInDiveState` (no mode of the build has it).
fn dive_room() -> (World, EntityId) {
    let mut w = World::new(data(), "BattleRoyaleFirstMatch", 1).unwrap();
    w.cfg.mode.do_players_start_in_dive_state = true;
    w.game.as_mut().unwrap().expected = 1;
    let p = w.add_player(&mut Vec::new());
    (w, p)
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn god_mode_hovers_and_flies_until_the_game_starts() {
    let (mut w, p) = dive_room();
    assert!(w.god_mode());
    let a = &w.avatars[p as usize];
    // `vThirdPersonController.Start`: `SetDiveState(true)`; `ShouldStartWithInvincibility` is false: not immune.
    assert_eq!(a.dive, Dive::Diving { strength: 0.0 });
    assert_eq!(a.immune_ticks, 0);
    let start = a.pos;
    assert!((start.y - 203.5).abs() < 1e-3, "{start}");
    // `SetGodMode(true)`: `useGravity` off and `ControlFlyBehaviour` writes the velocity: without input it hovers.
    run(&mut w, idle(p), 20);
    let a = &w.avatars[p as usize];
    assert_eq!(a.pos, start);
    assert!(!a.grounded && a.dive != Dive::None);
    // Forward, looking level along -Z (yaw 0): `flySpeed` 10 m/s times the pickaxe's speed bonus 1.25 =
    // 12.5 m/s; 4 ticks = 0.2 s → 2.5 m, no height change.
    assert_eq!(a.speed_mult, 1.25);
    run(
        &mut w,
        PlayerInput {
            move_y: 1.0,
            ..idle(p)
        },
        4,
    );
    let a = &w.avatars[p as usize];
    assert!(
        (a.pos - (start - Vec3::Z * 2.5)).length() < 1e-3,
        "{}",
        a.pos
    );
    // Jump is up, crouch is down, one tick each: 12.5 x 0.05 = 0.625 m; neither jumps nor crouches.
    let ev = w.step(&[PlayerInput {
        jump: true,
        ..idle(p)
    }]);
    assert!((w.avatars[p as usize].pos.y - (start.y + 0.625)).abs() < 1e-3);
    assert!(ev.is_empty(), "{ev:?}");
    let ev = w.step(&[PlayerInput {
        crouch: true,
        ..idle(p)
    }]);
    assert!((w.avatars[p as usize].pos.y - start.y).abs() < 1e-3);
    assert!(!w.avatars[p as usize].crouched && ev.is_empty(), "{ev:?}");
    // Looking 30 degrees down while flying forward: the camera's forward, so it sinks sin(30) x 12.5 x 0.05.
    w.step(&[PlayerInput {
        move_y: 1.0,
        pitch: -30f32.to_radians(),
        ..idle(p)
    }]);
    assert!((w.avatars[p as usize].pos.y - (start.y - 0.3125)).abs() < 1e-3);
    // `GameStarted`: god mode off; gravity is back and the player, still in the dive state, falls.
    let mut steps = 0;
    while !matches!(w.game.as_ref().unwrap().phase, Phase::InProgress { .. }) {
        w.step(&[idle(p)]);
        steps += 1;
        assert!(steps < 400);
    }
    assert!(!w.god_mode());
    let y = w.avatars[p as usize].pos.y;
    run(&mut w, idle(p), 5);
    let a = &w.avatars[p as usize];
    assert!(a.pos.y < y - 0.5, "{} from {y}", a.pos.y);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn no_god_mode_without_the_flag_or_after_the_start() {
    // Every mode of the build: gravity while waiting (the player lands on the platform), spawn immunity on.
    let mut w = World::new(data(), "BattleRoyaleFirstMatch", 1).unwrap();
    w.game.as_mut().unwrap().expected = 1;
    let p = w.add_player(&mut Vec::new());
    assert!(!w.god_mode());
    assert_eq!(w.avatars[p as usize].dive, Dive::None);
    assert_eq!(w.avatars[p as usize].immune_ticks, 100); // ImmunityTime 5 s
    run(&mut w, idle(p), 40);
    assert!(w.avatars[p as usize].grounded);
    // Offline modes have no match flow: they count as started.
    let (mut w, _) = world_with_player("Practice", 1);
    w.cfg.mode.do_players_start_in_dive_state = true;
    assert!(!w.god_mode());
}

// ---------------------------------------------------------------- the decoy's knockback

/// Shadow (level 10) at the origin facing +X, the clone made: the player is 7 m east, the decoy at the origin.
fn decoy_world() -> (World, EntityId) {
    let (mut w, p) = world_with_player("Practice", 1);
    w.set_champion(p, "lol.1v1.champions.shadow", 10);
    place(&mut w, p, 0.0, 0.0);
    w.step(&[PlayerInput {
        yaw: -FRAC_PI_2,
        ability: Some(0),
        ..idle(p)
    }]);
    assert_eq!(w.abilities.as_ref().unwrap().mobility.decoys.len(), 1);
    (w, p)
}

/// The RPG's blast numbers (`combat.md` §3.3): radius 3, force 300, up force 300.
fn rpg() -> ExplosionData {
    ExplosionData {
        radius: 3.0,
        force: 300.0,
        up_force: 300.0,
        damage_to_players: 0.0,
        damage_to_buildings: 0.0,
        damage_fall_off: 0.25,
        vfx_type: ExplosionVfxType::Invisible,
        is_percentage_damage: false,
        is_source_immune_to_force: false,
    }
}

fn dissipated(ev: &[SimEvent]) -> bool {
    ev.iter().any(|e| {
        matches!(
            e,
            SimEvent::Ability {
                what: AbilityEvent::Mobility(mobility::Event::Dissipate { .. }),
                ..
            }
        )
    })
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn the_owners_blast_knocks_the_decoy_back_without_dissipating_it() {
    let (mut w, p) = decoy_world();
    let weapon = w.cfg.kit[0].clone();
    let d = w.abilities.as_ref().unwrap().mobility.decoys[0].clone();
    assert!(d.grounded && d.vel == Vec3::ZERO);
    // A blast 1 m west of the decoy's root, at its height: `GetExplosionKnockbackVector` = direction (1, 0, 0)
    // x 300 x curve(1 / 3) + up 300 x 1, all x0.75 on the ground. `ApplyKnockback`: velocity x0.2 (it stands:
    // 0), plus the impulse on the decoy's mass of 1; `|force| x 0.0005` s without control.
    let curve = projectile::table()
        .explosions
        .knockback_falloff
        .evaluate(1.0 / 3.0);
    let force = Vec3::new(300.0 * curve, 300.0, 0.0) * 0.75;
    let mut ev = Vec::new();
    projectile::explode(
        &mut w,
        Some(p),
        Blast::Weapon(0, &weapon),
        d.pos - Vec3::X,
        &rpg(),
        &mut ev,
    );
    assert!(!dissipated(&ev));
    let k = w.abilities.as_ref().unwrap().mobility.decoys[0].clone();
    assert!((k.vel - force).length() < 1e-3, "{} want {force}", k.vel);
    assert!((k.vel.y - 225.0).abs() < 1e-3);
    assert!((k.knockback - force.length() * 0.0005).abs() < 1e-6);
    assert!(!k.grounded);
    // It flies: one step later it is up and east of where it stood.
    w.step(&[idle(p)]);
    let k = &w.abilities.as_ref().unwrap().mobility.decoys[0];
    assert!(
        k.pos.y > d.pos.y + 5.0 && k.pos.x > d.pos.x + 5.0,
        "{}",
        k.pos
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn an_enemys_or_a_props_blast_dissipates_the_decoy() {
    // An enemy's weapon blast: `ApplyDamage` → `TakeDamage` → `Dissipate`.
    let (mut w, _) = decoy_world();
    let q = w.add_player(&mut Vec::new());
    let weapon = w.cfg.kit[0].clone();
    let at = w.abilities.as_ref().unwrap().mobility.decoys[0].pos - Vec3::X;
    let mut ev = Vec::new();
    projectile::explode(
        &mut w,
        Some(q),
        Blast::Weapon(0, &weapon),
        at,
        &rpg(),
        &mut ev,
    );
    assert!(dissipated(&ev));
    // A prop's blast (no weapon or ability: `ShouldProcessDamage` is true), whoever set it off.
    for by_owner in [false, true] {
        let (mut w, p) = decoy_world();
        let mut ev = Vec::new();
        projectile::explode(
            &mut w,
            by_owner.then_some(p),
            Blast::Prop,
            at,
            &rpg(),
            &mut ev,
        );
        assert!(dissipated(&ev), "by the owner: {by_owner}");
    }
    // Out of reach (radius 3 + the capsule's 0.285): nothing.
    let (mut w, p) = decoy_world();
    let weapon = w.cfg.kit[0].clone();
    let far = at - Vec3::X * 2.5;
    let mut ev = Vec::new();
    projectile::explode(
        &mut w,
        Some(p),
        Blast::Weapon(0, &weapon),
        far,
        &rpg(),
        &mut ev,
    );
    let k = &w.abilities.as_ref().unwrap().mobility.decoys[0];
    assert!(!dissipated(&ev) && k.vel == Vec3::ZERO);
}
