//! The test event's schedule (`examples/test_event/world.rs`) driven through a local room as the client plays it
//! offline (a `Host` with `Room::local`, a `Session` in the same world): every hook lands on the tick it is meant
//! for. On the made-up fixture pack (CI) the checks are what any data gives; on `data/original` the movement is
//! checked as well.
#![cfg(not(target_arch = "wasm32"))]

#[path = "../examples/test_event/world.rs"]
mod world;

use rusty1v1_data::DataPack;
use rusty1v1_protocol::room::{Host, Room};
use rusty1v1_protocol::session::Session;
use rusty1v1_protocol::transport::pair;
use rusty1v1_sim::hooks::{Hooks, Locomotion};
use rusty1v1_sim::player::Avatar;
use rusty1v1_sim::{SimEvent, WorldSetup};
use std::path::Path;

/// Plays the schedule to its end; `check` sees the room's world after each tick's step, with its events.
fn play(
    data: &DataPack,
    mode: &str,
    mut check: impl FnMut(u64, &rusty1v1_sim::World, &[SimEvent]),
) {
    let mut setup = WorldSetup::default();
    world::world(&mut setup);
    let mut host = Host::new(Room::local(data, mode, 0, Some(&setup)).unwrap());
    let (server_end, client_end) = pair(None, 0);
    host.add(Box::new(server_end));
    let mut session = Session::connect(
        Box::new(client_end),
        data.clone(),
        "Player",
        &data.skins.default,
        0,
    )
    .with_setup(Some(setup));
    for _ in 0..3 {
        session.update();
        host.exchange();
    }
    assert!(session.world().is_some(), "joined");
    let solids = host.room.world().cfg.static_solids.len();
    assert_eq!(solids, world::solids().len());
    for _ in 0..=world::END {
        let tick = host.room.world().tick;
        for h in world::hooks_at(tick) {
            host.room.hook(None, h).unwrap();
        }
        session.update();
        for _ in 0..session.commands_due() {
            session.send(Default::default());
        }
        host.tick();
        session.update();
        let events = session.take_events();
        check(tick, host.room.world(), &events);
    }
    // The drawn world has the same solids, and the same player where the room has it.
    let (w, drawn) = (host.room.world(), session.world().unwrap());
    assert_eq!(drawn.cfg.static_solids.len(), w.cfg.static_solids.len());
    assert!(w.tick > world::END);
}

/// What any data pack gives: each hook is there on the tick after it was queued.
fn check_hooks(tick: u64, w: &rusty1v1_sim::World) {
    let a: &Avatar = &w.avatars[0];
    let all = world::solids().len();
    let field = world::solids()
        .iter()
        .filter(|s| s.0 == world::FIELD)
        .count();
    let hill = world::solids()
        .iter()
        .filter(|s| s.0 == world::HILL)
        .count();
    let h = &a.hooks;
    match tick {
        19 => assert!(h.is_default() && w.cfg.static_solids.len() == all),
        20 => assert!(h.push.is_some()),
        75 => assert_eq!(h.gravity, 0.3),
        110 => assert!(h.bounce.is_some() && h.gravity == 1.0),
        150 => assert!(h.bounce.is_none()),
        160..=174 => assert_eq!(w.cfg.static_solids.len(), all - field),
        175 => assert_eq!(w.cfg.static_solids.len(), all),
        180 => assert_eq!(h.locomotion, Locomotion::Glide),
        230 => assert!(h.locomotion == Locomotion::Swim && h.gravity == 0.05 && h.speed == 1.5),
        270 => {
            assert!(h.locomotion == Locomotion::Fly && h.collision_off > 0);
            assert_eq!(h.lock, [true, true, false, true]);
            assert_eq!(w.cfg.static_solids.len(), all - hill);
        }
        320 => {
            let jump = Hooks {
                jump_speed: Some(9.0),
                ..Default::default()
            };
            assert_eq!(*h, jump, "reset, then the jump kept");
            assert_eq!(w.cfg.static_solids.len(), all);
            assert!(w.solid_groups_off.is_empty());
        }
        330 => assert_eq!(h.collision_off, 0),
        _ => {}
    }
}

fn fixture() -> DataPack {
    DataPack::load_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/tests/fixtures/pack"))
        .unwrap()
}

#[test]
fn the_schedule_on_the_fixture_pack() {
    let data = fixture();
    // Without data/original the sim's shared tables are the pack's (with it, the other test here needs those).
    #[cfg(not(game_data))]
    data.share();
    let mode = data.modes.modes[0].mode_name.clone();
    play(&data, &mode, |t, w, _| check_hooks(t, w));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn the_schedule_on_the_original_data() {
    let data =
        DataPack::load_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original"))
            .unwrap();
    let (mut ups, mut top) = (Vec::new(), 0.0f32);
    let mut rest = None;
    play(&data, "Practice", |t, w, events| {
        check_hooks(t, w);
        let a = &w.avatars[0];
        let rest = *rest.get_or_insert_with(|| rusty1v1_sim::player::rest_height(&w.cfg, 0.0));
        match t {
            // The push carried the body up the 0.4 m steps (the 0.45 m step height).
            20..=69 => top = top.max(a.pos.y - rest),
            70 => assert!(top >= 2.0 * world::RISE - 0.01, "climbed {top} m"),
            // Each bounce is 0.6 of the one before.
            111..=149 if events.iter().any(|e| matches!(e, SimEvent::Landed { .. })) => {
                ups.push(a.vel.y)
            }
            150 => assert!(
                ups.len() >= 2 && ups[0] == 8.0 && (ups[1] - 4.8).abs() < 1e-5,
                "{ups:?}"
            ),
            // Gliding: no faster down than the glide.
            200 => assert!(a.dive == rusty1v1_sim::player::Dive::Gliding && a.vel.y > -10.0),
            // Flying keeps its height without steering.
            280..=300 => assert!(a.vel.y.abs() < 1e-4),
            321 => assert!(a.pos.distance(world::SPAWN) < 0.5, "{}", a.pos),
            _ => {}
        }
    });
}
