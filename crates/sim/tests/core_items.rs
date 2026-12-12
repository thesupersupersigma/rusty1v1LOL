//! The Task 12 core: loot, crates, pickups, death drops, bots, navigation, capsule colliders.
mod common;

use common::*;
use glam::Vec3;
use rusty1v1_sim::bot::{self, BotKind, Nav};
use rusty1v1_sim::collide::Solid;
use rusty1v1_sim::game::Phase;
use rusty1v1_sim::items::{CrateState, PickupKind};
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};

/// A `BattleRoyaleFirstMatch` (BR_City) world with a player and an idle bot (one player alone would have
/// won at once), stepped into the match.
fn br_city() -> (World, EntityId) {
    let mut w = World::new(data(), "BattleRoyaleFirstMatch", 4).unwrap();
    w.game.as_mut().unwrap().expected = 2;
    let mut ev = Vec::new();
    let p = w.add_player(&mut ev);
    w.add_bot(BotKind::Br { index: 0 }, "Bot 1", &mut ev);
    for _ in 0..200 {
        w.step(&[]);
        if matches!(w.game.as_ref().unwrap().phase, Phase::InProgress { .. }) {
            break;
        }
    }
    (w, p)
}

fn put(w: &mut World, p: EntityId, at: Vec3) {
    let a = &mut w.avatars[p as usize];
    (a.pos, a.vel, a.grounded) = (at, Vec3::ZERO, false);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn br_city_rolls_a_weapon_for_every_placed_pickup() {
    let (w, _) = br_city();
    let loot = w.cfg.map.loot.as_ref().unwrap();
    assert_eq!(loot.weapon_pickups.len(), 73, "`RE/loot_summary.csv`");
    assert_eq!(loot.crates.len(), 49);
    assert_eq!(
        loot.weapon_pools
            .iter()
            .map(|p| p.drop_rate)
            .collect::<Vec<_>>(),
        [44.0, 30.0, 19.0, 5.0, 2.0]
    );
    let items = w.items.as_ref().unwrap();
    assert_eq!(items.pickups.len(), 73);
    assert!(items
        .pickups
        .values()
        .all(|p| matches!(p.kind, PickupKind::Weapon { .. }) && !p.on_touch));
    assert_eq!(items.crates, vec![CrateState::Closed; 49]);
    // Every rolled weapon is a BR tier weapon of the kit.
    for p in items.pickups.values() {
        let PickupKind::Weapon { def, .. } = p.kind else {
            unreachable!()
        };
        let id = &w.cfg.kit[def].id;
        assert!(id.contains("_br_") || id.ends_with("itemmed"), "{id}");
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_crate_opens_after_its_time_and_drops_on_a_ring() {
    let (mut w, p) = br_city();
    let c = w.cfg.map.loot.as_ref().unwrap().crates[0].clone();
    assert_eq!(
        (c.open_radius, c.time_to_open, c.proximity_radius),
        (2.0, 0.75, 15.0)
    );
    let before = w.items.as_ref().unwrap().pickups.len();
    put(&mut w, p, c.position + Vec3::new(0.5, 0.2, 0.0));
    let mut ev = Vec::new();
    for _ in 0..40 {
        ev.extend(w.step(&[]));
        put(&mut w, p, c.position + Vec3::new(0.5, 0.2, 0.0));
    }
    let opened = ev
        .iter()
        .position(|e| matches!(e, SimEvent::CrateOpened { index: 0 }));
    assert!(opened.is_some(), "opened");
    // BR_City crates: 1 weapon, 1 restorative, 1 ammo (100 %), no materials (0 %), no power cube
    // outside the Showdown family.
    let after = w.items.as_ref().unwrap().pickups.len();
    assert_eq!(after - before, 3);
    for _ in 0..40 {
        w.step(&[]);
    }
    assert_eq!(w.items.as_ref().unwrap().crates[0], CrateState::Gone);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_interact_key_takes_a_weapon_into_an_empty_slot() {
    let (mut w, p) = br_city();
    let (id, pos) = {
        let items = w.items.as_ref().unwrap();
        let (id, pk) = items.pickups.iter().next().unwrap();
        (*id, pk.pos)
    };
    let slots = w.avatars[p as usize].weapons.len();
    put(&mut w, p, pos + Vec3::new(1.0, 0.0, 0.0));
    let ev = w.step(&[PlayerInput {
        player: p,
        interact: true,
        ..PlayerInput::default()
    }]);
    assert!(
        ev.contains(&SimEvent::PickedUp {
            player: p,
            pickup: id
        }),
        "{ev:?} phase {:?} me {} pickup {} alive {}",
        w.game.as_ref().unwrap().phase,
        w.avatars[p as usize].pos,
        pos,
        w.avatars[p as usize].alive
    );
    assert_eq!(w.avatars[p as usize].weapons.len(), slots + 1);
    assert!(!w.items.as_ref().unwrap().pickups.contains_key(&id));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_dead_player_drops_its_weapons_ammo_and_materials() {
    let (mut w, p) = br_city();
    let def = rusty1v1_sim::items::kit_index(&w, "shotgun_br_3").unwrap();
    rusty1v1_sim::items::give(&mut w, p, def, 5, 0);
    w.avatars[p as usize].materials = 30;
    let before = w.items.as_ref().unwrap().pickups.len();
    // A fall kills (fall damage is on in the BR modes).
    w.avatars[p as usize].immune_ticks = 0;
    let a = &mut w.avatars[p as usize];
    a.health = 1;
    a.armor = 0;
    let at = w.cfg.map.loot.as_ref().unwrap().weapon_pickups[0].position;
    put(&mut w, p, at + Vec3::Y * 40.0);
    let mut killed = false;
    for _ in 0..100 {
        killed |= w
            .step(&[])
            .iter()
            .any(|e| matches!(e, SimEvent::Killed { .. }));
        if killed {
            break;
        }
    }
    assert!(killed, "the fall kills");
    let items = w.items.as_ref().unwrap();
    let dropped: Vec<_> = items
        .pickups
        .values()
        .skip(before)
        .map(|p| p.kind.clone())
        .collect();
    assert!(dropped
        .iter()
        .any(|k| matches!(k, PickupKind::Weapon { def: d, .. } if *d == def)));
    assert!(dropped.contains(&PickupKind::Ammo));
    assert!(dropped.contains(&PickupKind::Materials(30)));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn bots_are_players_with_the_bot_health_and_armor() {
    let mut w = World::new(data(), "BotsPracticeMatch", 3).unwrap();
    assert_eq!(bot::fill_count(&w.cfg.mode, 1), bot::OFFLINE_BR_BOTS);
    let mut ev = Vec::new();
    let b = w.add_bot(BotKind::Br { index: 0 }, "Bot 1", &mut ev);
    assert_eq!(w.bots.len(), 1);
    assert!(w.game.as_ref().unwrap().players.contains(&b));
    let m = &w.cfg.mode;
    let a = w.avatar(b).unwrap();
    assert_eq!(a.armor, a.max_armor * m.starting_bot_armor / 100);
    // Not a BR bots mode: no fill.
    let one = data().modes.mode("1v1").unwrap();
    assert_eq!(bot::fill_count(one, 1), 0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_waypoint_graph_finds_a_path_and_bots_see_and_steer() {
    let (w, p) = br_city();
    let nav = Nav::of(&w).expect("BR_City has a bot graph");
    assert_eq!(nav.graph.nodes.len(), 94);
    let far = (0..nav.graph.nodes.len() as u32)
        .max_by(|&a, &b| {
            nav.pos(0)
                .distance(nav.pos(a))
                .total_cmp(&nav.pos(0).distance(nav.pos(b)))
        })
        .unwrap();
    let path = nav.path(0, far).expect("connected");
    assert_eq!((path[0], *path.last().unwrap()), (0, far));
    assert!(path
        .windows(2)
        .all(|s| nav.graph.nodes[s[0] as usize].links.contains(&s[1])));
    // Open sky: a clear line; through the ground: blocked.
    let up = w.avatar(p).unwrap().pos + Vec3::Y * 300.0;
    assert!(bot::line_of_sight(&w, up, up + Vec3::X * 20.0));
    assert!(!bot::line_of_sight(
        &w,
        Vec3::new(75.0, 5.0, -75.0),
        Vec3::new(75.0, -10.0, -75.0)
    ));
    let i = bot::steer(&w, p, w.avatar(p).unwrap().pos + Vec3::NEG_Z * 10.0, 1.0);
    assert!((i.yaw - 0.0).abs() < 1e-4 && i.move_y == 1.0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn capsules_push_spheres_out() {
    let c = Solid::Capsule {
        a: Vec3::ZERO,
        b: Vec3::Y * 2.0,
        r: 0.5,
    };
    let (n, depth) = c.sphere_contact(Vec3::new(0.8, 1.0, 0.0), 0.4).unwrap();
    assert!((n - Vec3::X).length() < 1e-5 && (depth - 0.1).abs() < 1e-5);
    assert!(c.sphere_contact(Vec3::new(1.0, 1.0, 0.0), 0.4).is_none());
    assert_eq!(
        c.ray(Vec3::new(5.0, 1.0, 0.0), Vec3::NEG_X, 10.0),
        Some(4.5)
    );
    // Farm's trees: capsule colliders the players bump into.
    let farm = data().map("Farm").unwrap();
    assert!(farm
        .capsules
        .iter()
        .any(|c| !c.is_trigger && c.radius > 0.0));
}
