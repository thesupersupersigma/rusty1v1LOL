//! Emotes and stickers (`emote.rs`, Task 13): when one starts, ends and is stopped, and the Battle Royale bots'
//! emotes on the waiting platform (`BotWaitingPlatform`).
mod common;

use common::*;
use rusty1v1_sim::bot::{BotKind, Brain};
use rusty1v1_sim::brbots::{self, BrBot};
use rusty1v1_sim::player::Dive;
use rusty1v1_sim::{EntityId, PlayerInput, World};

fn emote(id: &str) -> u16 {
    data().locker.emote(id).expect("in locker.ron") as u16
}

fn flair() -> u16 {
    emote("lol.1v1.playeremotes.pack.1")
}

fn gg() -> u16 {
    emote("lol.1v1.playerstickers.pack.16")
}

fn press(p: EntityId, e: u16) -> PlayerInput {
    PlayerInput {
        player: p,
        emote: Some(e),
        ..Default::default()
    }
}

fn idle(p: EntityId) -> PlayerInput {
    PlayerInput {
        player: p,
        ..Default::default()
    }
}

/// `emote::after_step` alone, with `input` for its player.
fn after(w: &mut World, input: PlayerInput) {
    let mut cmd = vec![None; w.avatars.len()];
    cmd[input.player as usize] = Some(input);
    let aiming = rusty1v1_sim::emote::before(w);
    rusty1v1_sim::emote::after_step(w, &cmd, &aiming, &[]);
}

fn practice() -> (World, EntityId) {
    let (mut w, p) = world_with_player("Practice", 7);
    place(&mut w, p, 0.0, 0.0);
    // Through the spawn immunity and the first settle.
    run(&mut w, idle(p), 5);
    (w, p)
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_dance_lasts_its_animation() {
    let (mut w, p) = practice();
    let t0 = w.tick;
    w.step(&[press(p, flair())]);
    let e = w.avatars[p as usize].emote.expect("dancing");
    // Flair (0.85 of its clip) then Flair2 (0.899 of its own): 3.69 s, 74 ticks.
    let len = data().locker.emotes[flair() as usize].duration;
    assert!((len - 3.6916).abs() < 1e-3, "{len}");
    assert_eq!((e.emote, e.start, e.end), (flair(), t0, t0 + 74));
    run(&mut w, idle(p), 73);
    assert!(w.avatars[p as usize].emote.is_some(), "still dancing");
    w.step(&[idle(p)]);
    assert_eq!(w.avatars[p as usize].emote, None, "done");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn moving_swinging_and_aiming_stop_it() {
    // Moving (`vThirdPersonInput.cs:116`).
    let (mut w, p) = practice();
    w.step(&[press(p, flair())]);
    w.step(&[PlayerInput {
        move_y: 1.0,
        ..idle(p)
    }]);
    assert_eq!(w.avatars[p as usize].emote, None, "moving stops it");
    // A pickaxe swing (`WeaponsController.cs:1076`).
    let (mut w, p) = practice();
    w.step(&[press(p, flair())]);
    let ev = run(
        &mut w,
        PlayerInput {
            fire: true,
            ..idle(p)
        },
        2,
    );
    assert!(ev
        .iter()
        .any(|e| matches!(e, rusty1v1_sim::SimEvent::ShotFired { .. })));
    assert_eq!(w.avatars[p as usize].emote, None, "swinging stops it");
    // The zoom toggling (`:1654`), with a gun out.
    let (mut w, p) = practice();
    run(
        &mut w,
        PlayerInput {
            slot: Some(2),
            ..idle(p)
        },
        1,
    );
    run(&mut w, idle(p), 10);
    w.step(&[press(p, flair())]);
    run(
        &mut w,
        PlayerInput {
            aim: true,
            ..idle(p)
        },
        12,
    );
    assert!(w.avatars[p as usize].aim.aiming);
    assert_eq!(w.avatars[p as usize].emote, None, "aiming stops it");
    // Standing still and looking around does not.
    let (mut w, p) = practice();
    w.step(&[press(p, flair())]);
    run(
        &mut w,
        PlayerInput {
            yaw: 1.0,
            pitch: 0.3,
            ..idle(p)
        },
        20,
    );
    assert!(w.avatars[p as usize].emote.is_some());
    // A bot's own stop.
    w.step(&[PlayerInput {
        stop_emote: true,
        ..idle(p)
    }]);
    assert_eq!(w.avatars[p as usize].emote, None);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn stickers_show_for_their_time_and_while_diving() {
    let (mut w, p) = practice();
    let t0 = w.tick;
    w.step(&[press(p, gg())]);
    // `_stickerDisplayTime` 2.5 s = 50 ticks.
    assert_eq!(w.avatars[p as usize].emote.map(|e| e.end), Some(t0 + 50));
    // A new one replaces it.
    w.step(&[press(p, flair())]);
    assert_eq!(w.avatars[p as usize].emote.map(|e| e.emote), Some(flair()));
    // Diving: no dance (`CanPlayEmote`), stickers still.
    let (mut w, p) = practice();
    w.avatars[p as usize].dive = Dive::Diving { strength: 0.5 };
    w.avatars[p as usize].emote = None;
    // The sim's dive ends on the ground: check the rule on the tick it is pressed.
    after(&mut w, press(p, flair()));
    assert_eq!(w.avatars[p as usize].emote, None, "no dance while diving");
    after(&mut w, press(p, gg()));
    assert!(w.avatars[p as usize].emote.is_some(), "a sticker is fine");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn unknown_emotes_and_the_dead_do_nothing() {
    let (mut w, p) = practice();
    w.step(&[press(p, 9999)]);
    assert_eq!(w.avatars[p as usize].emote, None);
    w.step(&[press(p, flair())]);
    w.avatars[p as usize].alive = false;
    after(&mut w, idle(p));
    assert_eq!(w.avatars[p as usize].emote, None, "dying stops it");
    after(&mut w, press(p, flair()));
    assert_eq!(w.avatars[p as usize].emote, None, "the dead do not emote");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn emotes_work_while_waiting_for_players() {
    // `1v1` waits for its second player: only the look and the wheel go through.
    let (mut w, p) = world_with_player("1v1", 3);
    run(&mut w, idle(p), 5);
    w.step(&[press(p, flair())]);
    assert!(w.avatars[p as usize].emote.is_some());
}

/// A seeded script (emote, stand, sticker, move, emote, swing) hashes the same every time; the hash is the
/// scenario's (`docs/port/skins.md` §8).
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn the_emote_scenario_hashes_the_same() {
    let hash = || {
        let (mut w, p) = practice();
        w.step(&[press(p, flair())]);
        run(&mut w, idle(p), 30);
        w.step(&[press(p, gg())]);
        run(&mut w, idle(p), 60);
        w.step(&[press(p, emote("lol.1v1.playeremotes.pack.22"))]);
        run(
            &mut w,
            PlayerInput {
                move_x: 1.0,
                ..idle(p)
            },
            3,
        );
        w.step(&[press(p, emote("lol.1v1.playeremotes.pack.7"))]);
        run(&mut w, idle(p), 5);
        let playing = w.avatars[p as usize].emote;
        run(
            &mut w,
            PlayerInput {
                fire: true,
                ..idle(p)
            },
            3,
        );
        (playing.map(|e| e.emote), w.state_hash())
    };
    let (playing, h) = hash();
    assert_eq!(playing, Some(emote("lol.1v1.playeremotes.pack.7")));
    assert_eq!(hash().1, h);
    // Task 20: the 3 ticks of fire start a pickaxe swing whose hit is still to come (`Avatar::swing`); before, the
    // swing resolved at once and the hash was 0xe60a_06ab_58ae_d949.
    assert_eq!(h, 0x6149_c0af_20a7_e488, "scenario hash {h:016x}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn br_bots_emote_at_the_player_they_walked_to() {
    let mode = "BotsPracticeMatch";
    let seed = (0..200)
        .find(|&s| {
            rusty1v1_sim::world::pick_scene(data().modes.mode(mode).unwrap(), s)
                .ends_with("BR_City")
        })
        .unwrap();
    let mut w = World::new(data(), mode, seed).unwrap();
    brbots::extend_kit(&mut w, data());
    if let Some(g) = &mut w.game {
        g.expected = 2;
    }
    let mut ev = Vec::new();
    let human = w.add_player(&mut ev);
    let bot = w.add_bot(BotKind::Br { index: 0 }, "bot", &mut ev);
    brbots::init_bot(&mut w, bot);
    let mut brain = BrBot::new(0, 11);
    // The human stands 3 m from the bot: it is there at once (`_emoteStartingDistance` 5 m).
    let near = w.avatars[bot as usize].pos + glam::Vec3::new(3.0, 0.0, 0.0);
    w.avatars[human as usize].pos = near;
    let allowed: Vec<u16> = data().bots.managers[0].bots[0]
        .emotes
        .iter()
        .map(|id| emote(id))
        .collect();
    let mut first = None;
    let mut stopped_at = None;
    for t in 0..200u64 {
        let i = brain.think(&w, bot);
        w.step(&[idle(human), i]);
        brbots::after_step(&mut w);
        let e = w.avatars[bot as usize].emote;
        match (first, e) {
            (None, Some(e)) => first = Some((t, e)),
            (Some(_), None) if stopped_at.is_none() => stopped_at = Some(t),
            _ => {}
        }
    }
    let (t, e) = first.expect("the bot emotes");
    // 0.1-1.5 s after reaching its target, one of its `BotEmotes`.
    assert!((1..=31).contains(&t), "after {t} ticks");
    assert!(allowed.contains(&e.emote), "{} not in {allowed:?}", e.emote);
    // It stops (its dance ends, or the next target 3-5 s later stops it).
    assert!(stopped_at.is_some());
}
