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

// ---------------------------------------------------------------- hitboxes from the real colliders

/// Practice: the shooter at (20, -20) (well inside the map) facing +X, a second player `dist` metres east of it,
/// facing the shooter (yaw +90 degrees: its forward is -X), without spawn immunity.
fn facing(dist: f32) -> (World, EntityId, EntityId) {
    let (mut w, p) = world_with_player("Practice", 2);
    place(&mut w, p, 20.0, -20.0);
    let q = w.add_player(&mut Vec::new());
    place(&mut w, q, 20.0 + dist, -20.0);
    let a = &mut w.avatars[q as usize];
    (a.immune_ticks, a.yaw) = (0, FRAC_PI_2);
    (w, p, q)
}

/// The sniper (slot 3), scoped on `at` until it fires once; the hit on `q`, if any: (headshots, damage). `q` is
/// given health to survive it first.
fn snipe(w: &mut World, p: EntityId, q: EntityId, at: Vec3) -> Option<(u32, i32)> {
    let a = &mut w.avatars[q as usize];
    (a.health, a.armor) = (1000, 1000);
    w.step(&[PlayerInput {
        slot: Some(3),
        ..idle(p)
    }]);
    for t in 0..200 {
        let look = PlayerInput {
            aim: true,
            fire: t > 20 && t % 2 == 0,
            ..aim_input(w, p, at)
        };
        let ev = w.step(&[look]);
        if ev.iter().any(|e| matches!(e, SimEvent::ShotFired { .. })) {
            return ev.iter().find_map(|e| match e {
                SimEvent::Hit {
                    target: rusty1v1_sim::event::Target::Avatar(v),
                    headshots,
                    damage,
                    ..
                } if *v == q => Some((*headshots, *damage)),
                _ => None,
            });
        }
    }
    panic!("the sniper never fired");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn the_hit_colliders_stand_in_the_stance_and_turn_with_the_body() {
    let (mut w, _, q) = facing(10.0);
    let a = w.avatars[q as usize].clone();
    // Standing: the root capsule, legs and crawl capsules, ten bone capsules, two feet, the head.
    assert_eq!(a.hit_colliders(&w.cfg).count(), 16);
    let head: Vec<_> = a.hit_colliders(&w.cfg).filter(|c| c.head).collect();
    assert_eq!(head.len(), 1);
    // `HeadCollider` in `IdleUnarmed`: its centre is 1.479 m above the transform, 4.8 cm in front of the body's
    // axis and 2.9 cm to its left (Unity (-0.0285, 1.4789, 0.0483) x the root's 0.95 already in). Facing -X, the
    // front is -X and the left is +Z.
    let mid = (head[0].a + head[0].b) / 2.0 - a.pos;
    assert!(
        (mid - Vec3::new(-0.0483, 1.4789, 0.0285)).length() < 1e-3,
        "{mid}"
    );
    assert!((head[0].r - 0.1232).abs() < 1e-4 && head[0].layer == 21);
    assert!((a.hitboxes(&w.cfg).0 .2 - 0.1232).abs() < 1e-4);
    // Turned to face +X (yaw -90 degrees): the same head, now in front towards +X and left towards -Z.
    w.avatars[q as usize].yaw = -FRAC_PI_2;
    let a = w.avatars[q as usize].clone();
    let h = a.hit_colliders(&w.cfg).find(|c| c.head).unwrap();
    let mid = (h.a + h.b) / 2.0 - a.pos;
    assert!(
        (mid - Vec3::new(0.0483, 1.4789, -0.0285)).length() < 1e-3,
        "{mid}"
    );
    // Crouched (`Crouch_Idle`) and crawling: no root capsule (15), the head at 0.90 m; diving and gliding have it.
    w.avatars[q as usize].crouched = true;
    let a = w.avatars[q as usize].clone();
    assert_eq!(a.hit_colliders(&w.cfg).count(), 15);
    let h = a.hit_colliders(&w.cfg).find(|c| c.head).unwrap();
    assert!(((h.a.y + h.b.y) / 2.0 - a.pos.y - 0.8986).abs() < 1e-3);
    let mut a = a;
    (a.crouched, a.dive) = (false, Dive::Gliding);
    assert_eq!(a.hit_colliders(&w.cfg).count(), 16);
    // The transform no longer sinks when crouching: the legs capsule's bottom is the root capsule's to 4 mm
    // ((0.4121 - 0.4629) x 0.95 = -0.0483 against (0.6963 - 0.7513) x 0.95 = -0.0522).
    let (s, r) = rusty1v1_sim::player::body_spheres(&w.cfg, true);
    assert!((s[0].y - r + 0.0483).abs() < 1e-3, "{}", s[0].y - r);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_shot_is_a_headshot_only_on_the_head_collider() {
    let (mut w, p, q) = facing(10.0);
    let at = |w: &World, x: f32, y: f32, z: f32| w.avatars[q as usize].pos + Vec3::new(x, y, z);
    // The head collider's centre: Default Sniper 125 x 2 = 250.
    let head = at(&w, -0.0483, 1.4789, 0.0285);
    assert_eq!(snipe(&mut w, p, q, head), Some((1, 250)));
    // The chest (the root capsule and the spine's capsule): 125, no headshot.
    let chest = at(&w, 0.0, 0.66, 0.0);
    assert_eq!(snipe(&mut w, p, q, chest), Some((0, 125)));
    // The left foot (`Ball_L`, a 6.3 cm sphere on layer Player at Unity (-0.2404, -0.0219, 0.1478)): outside the
    // root capsule, whose bottom cap is 13 cm wide at that height, and a hit all the same.
    let foot = at(&w, -0.1478, -0.0219, 0.2404);
    assert_eq!(snipe(&mut w, p, q, foot), Some((0, 125)));
    // 20 cm above the head's top (1.479 + 0.05 + 0.123 = 1.652) and half a metre beside the body: nothing.
    let above = at(&w, -0.0483, 1.85, 0.0285);
    assert_eq!(snipe(&mut w, p, q, above), None);
    let beside = at(&w, 0.0, 0.8, 0.6);
    assert_eq!(snipe(&mut w, p, q, beside), None);
    // Crouched, the head is 0.58 m lower: where it was is empty, where it is now is a headshot
    // (`Crouch_Idle`: Unity (0.0592, 0.8986, 0.1593)).
    w.avatars[q as usize].crouched = true;
    assert_eq!(snipe(&mut w, p, q, head), None);
    let low = at(&w, -0.1593, 0.8986, -0.0592);
    assert_eq!(snipe(&mut w, p, q, low), Some((1, 250)));
}

// ---------------------------------------------------------------- the pickaxe: lines, box cast, the swing's event

/// The pickaxe swung once with `at` in the screen centre; the ticks (0 = the swing's start) at which `q` was hit.
fn swing(
    w: &mut World,
    p: EntityId,
    q: EntityId,
    at: Vec3,
    then: impl Fn(u32, PlayerInput) -> PlayerInput,
) -> Vec<u32> {
    run(w, idle(p), 10);
    let mut hits = Vec::new();
    for t in 0..10 {
        let look = PlayerInput {
            fire: t == 0,
            ..aim_input(w, p, at)
        };
        let ev = w.step(&[then(t, look)]);
        if t == 0 {
            assert!(ev.iter().any(|e| matches!(e, SimEvent::ShotFired { .. })));
        }
        for e in ev {
            if let SimEvent::Hit {
                target: rusty1v1_sim::event::Target::Avatar(v),
                damage,
                ..
            } = e
            {
                // `DamageScalesWithPlayerHP`: (100 + 100) x 10 % = 20.
                assert_eq!((v, damage), (q, 20));
                hits.push(t);
            }
        }
    }
    hits
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_swing_hits_three_ticks_after_it_starts() {
    // `MeleeSwingHit` is 0.1299 s into `swing left` (0.1348 s into `swing right`): round(0.1299 / 0.05) = 3 ticks.
    let (mut w, p, q) = facing(1.5);
    let chest = w.avatars[q as usize].pos + Vec3::Y * 0.7;
    assert_eq!(swing(&mut w, p, q, chest, |_, i| i), [3]);
    // The event goes to the weapon in hand: with the rifle out by then, nothing happens.
    let (mut w, p, q) = facing(1.5);
    let hits = swing(&mut w, p, q, chest, |t, i| PlayerInput {
        slot: (t == 1).then_some(2),
        ..i
    });
    assert_eq!(hits, []);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn the_box_cast_sweeps_a_box_and_skips_what_it_starts_in() {
    // The casts start at `MeleeHitOrigin`, 0.32 m behind the player at 1.14 m; the five lines end 1.2 m further
    // (0.88 m ahead of the player), the box (0.4 x 0.3 x 1.2 half extents) then moves 3 m: its front reaches
    // 3.88 m ahead, its sides 0.4 m left and right of the swing.
    let ahead = |w: &World, p: EntityId| w.avatars[p as usize].pos + Vec3::new(3.0, 1.14, 0.0);
    // 3.5 m ahead (its front at 3.2 m): beyond the lines, inside the sweep.
    let (mut w, p, q) = facing(3.5);
    let at = ahead(&w, p);
    assert_eq!(swing(&mut w, p, q, at, |_, i| i), [3]);
    // 4.8 m ahead (its front at 4.5 m): out of reach.
    let (mut w, p, q) = facing(4.8);
    assert_eq!(swing(&mut w, p, q, at, |_, i| i), []);
    // 2.5 m ahead and 0.6 m to the side: its body (0.285 wide, nearer than 0.32 m to the swing's axis) is inside
    // the box's 0.4 m; at 0.8 m to the other side (its arm 0.47 m from the axis) the box passes it.
    let (mut w, p, q) = facing(2.5);
    w.avatars[q as usize].pos.z += 0.6;
    assert_eq!(swing(&mut w, p, q, at, |_, i| i), [3]);
    let (mut w, p, q) = facing(2.5);
    w.avatars[q as usize].pos.z -= 0.8;
    assert_eq!(swing(&mut w, p, q, at, |_, i| i), []);
    // 1 m behind the player: inside the box where it starts (it reaches 1.52 m back), so the sweep does not
    // report it, and the lines go forward.
    let (mut w, p, q) = facing(-1.0);
    assert_eq!(swing(&mut w, p, q, at, |_, i| i), []);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_bots_swing_overlaps_a_box_around_its_melee_origin() {
    // `HandleBotMeleeAttack`: `OverlapBox` of (0.6, 0.3, 1.4) half extents centred on `MeleeHitOrigin`, so it
    // reaches 1.08 m ahead of the bot and 1.72 m behind it: a player standing right behind a swinging bot is hit
    // (a player's own swing does not do that, see above).
    for (x, hit) in [(0.9, true), (-1.0, true), (1.6, false)] {
        let (mut w, _) = world_with_player("Practice", 2);
        let b = w.add_bot(
            rusty1v1_sim::bot::BotKind::Tutorial { index: 0 },
            "Bot",
            &mut Vec::new(),
        );
        place(&mut w, b, 20.0, -20.0);
        let q = w.add_player(&mut Vec::new());
        place(&mut w, q, 20.0 + x, -20.0);
        w.avatars[q as usize].immune_ticks = 0;
        let at = w.avatars[b as usize].pos + Vec3::new(3.0, 1.14, 0.0);
        let hits = swing(&mut w, b, q, at, |_, i| i);
        assert_eq!(hits, if hit { vec![3] } else { vec![] }, "{x} m ahead");
    }
}
