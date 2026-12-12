//! The offline training modes (`docs/port/modes-training.md`): AimTrainer's and WeaponTest's targets, the
//! tutorials' sequence and bots, one seeded scenario per mode.
mod common;

use common::*;
use glam::Vec3;
use rusty1v1_sim::bot::{self, Brain};
use rusty1v1_sim::data::building::BuildingType;
use rusty1v1_sim::player::AvatarKind;
use rusty1v1_sim::training::{Source, State};
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};
use std::collections::BTreeMap;

/// Steps with the room's part: every bot's brain gives its command (`protocol::room::Room::step`).
struct Run {
    w: World,
    me: EntityId,
    brains: BTreeMap<EntityId, Box<dyn Brain>>,
}

impl Run {
    fn new(mode: &str, seed: u64) -> Self {
        let (w, me) = world_with_player(mode, seed);
        Self {
            w,
            me,
            brains: BTreeMap::new(),
        }
    }

    fn step(&mut self, mine: PlayerInput) -> Vec<SimEvent> {
        for b in &self.w.bots {
            self.brains
                .entry(b.id)
                .or_insert_with(|| bot::brain(&b.kind, 7 + b.id as u64));
        }
        let mut inputs = vec![PlayerInput {
            player: self.me,
            ..mine
        }];
        for (&id, brain) in &mut self.brains {
            inputs.push(brain.think(&self.w, id));
        }
        self.w.step(&inputs)
    }

    fn idle(&self) -> PlayerInput {
        let a = &self.w.avatars[self.me as usize];
        PlayerInput {
            player: self.me,
            yaw: a.yaw,
            pitch: a.pitch,
            ..Default::default()
        }
    }

    fn run(&mut self, n: usize) -> Vec<SimEvent> {
        (0..n).flat_map(|_| self.step(self.idle())).collect()
    }

    fn state(&self) -> &State {
        self.w.training.as_ref().unwrap()
    }

    fn bot(&self, source: Source) -> EntityId {
        self.state()
            .bots
            .iter()
            .find(|b| b.source == source)
            .unwrap()
            .id
    }

    fn index(&self) -> Option<u32> {
        self.state().tutorial.as_ref().unwrap().index
    }

    /// Holds the first gun of the hotbar (slot 0 is the pickaxe) once it is equipped.
    fn gun(&mut self) {
        let a = &self.w.avatars[self.me as usize];
        let slot = (1..a.weapons.len()).find(|&s| {
            let d = &self.w.cfg.kit[a.weapons[s].def];
            d.attack_type == rusty1v1_sim::data::combat::AttackType::Hitscan
        });
        if let Some(s) = slot.filter(|&s| s != a.slot as usize) {
            self.step(PlayerInput {
                slot: Some(s as u8),
                ..self.idle()
            });
            self.run(30);
        }
    }

    /// Kills avatar `v` with shots of the player's first gun from 4 m (its health first brought to 1).
    fn kill(&mut self, v: EntityId) {
        self.gun();
        for _ in 0..40 {
            let a = &mut self.w.avatars[v as usize];
            if !a.alive {
                return;
            }
            (a.health, a.armor, a.immune_ticks) = (1, 0, 0);
            let to = a.pos + Vec3::Y * 1.2;
            let me = &mut self.w.avatars[self.me as usize];
            (me.pos, me.vel, me.immune_ticks) = (to + Vec3::new(4.0, -1.2, 0.0), Vec3::ZERO, 0);
            let aim = aim_input(&self.w, self.me, to);
            self.step(PlayerInput { fire: true, ..aim });
            self.step(aim);
        }
        panic!("{v} still alive");
    }
}

/// `Maps/Offline/AimTrainer`: the 20 `PolyPlayer`s of the four "Moving Bots" clusters.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn aim_trainer_places_its_twenty_targets() {
    let mut r = Run::new("AimTrainer", 1);
    r.run(1);
    let dummies: Vec<_> =
        r.w.avatars
            .iter()
            .filter(|a| matches!(a.kind, AvatarKind::Dummy { .. }))
            .collect();
    assert_eq!(dummies.len(), 17);
    let one_hit = dummies
        .iter()
        .filter(|a| {
            matches!(
                a.kind,
                AvatarKind::Dummy {
                    die_in_one_hit: true,
                    ..
                }
            )
        })
        .count();
    assert_eq!(one_hit, 2, "`Moving Bots (3)`: `_shouldDieInOneHit`");
    assert!(dummies.iter().all(|a| matches!(
        a.kind,
        AvatarKind::Dummy {
            respawn_delay: Some(5.0),
            ..
        }
    )));
    // The three path walkers of `Moving Bots` (`_path` set), on their floors at y 0, 3.5 and 7.
    assert_eq!(r.w.bots.len(), 3);
    let mut ys: Vec<f32> =
        r.w.bots
            .iter()
            .map(|b| r.w.avatars[b.id as usize].pos.y)
            .collect();
    ys.sort_by(f32::total_cmp);
    assert!(
        (ys[0] - 0.0).abs() < 0.2 && (ys[1] - 3.5).abs() < 0.2 && (ys[2] - 7.0).abs() < 0.2,
        "{ys:?}"
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn practice_has_no_training_state() {
    let (w, _) = world_with_player("Practice", 1);
    assert!(w.training.is_none());
}

/// `NavigateToNode`: walks to node 0 (x 42.23), then node 1 (x 57.35), and back, staying on z -37.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn walker_walks_its_node_path() {
    let mut r = Run::new("AimTrainer", 2);
    r.run(1);
    let id = r.bot(Source::Target(19));
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for _ in 0..600 {
        r.run(1);
        let p = r.w.avatars[id as usize].pos;
        (lo, hi) = (lo.min(p.x), hi.max(p.x));
        assert!((p.z + 37.0).abs() < 0.5, "{p}");
    }
    assert!(lo < 43.3 && hi > 56.3, "{lo}..{hi}");
}

/// `initalSleepTime` (1, 2, 3 s): the walkers start one after the other.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn walkers_wait_their_initial_sleep() {
    let mut r = Run::new("AimTrainer", 3);
    r.run(1);
    let data = rusty1v1_sim::training::data(&r.w).unwrap();
    let start: Vec<(EntityId, Vec3)> = [17, 18, 19]
        .map(|i| r.bot(Source::Target(i)))
        .map(|id| (id, r.w.avatars[id as usize].pos))
        .to_vec();
    r.run(30); // 1.5 s
    for (k, (id, at)) in start.into_iter().enumerate() {
        let d = r.w.avatars[id as usize].pos - at;
        let moved = d.x.abs() + d.z.abs() > 0.1;
        let sleep = data.targets[17 + k].initial_sleep;
        assert_eq!(moved, sleep < 1.5, "sleep {sleep}");
    }
}

/// `OnBotDied` → `Respawn` after `_respawnTime` (5 s) where it died, not the mode's 2 s at a spawn point.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn walker_respawns_after_five_seconds_where_it_died() {
    let mut r = Run::new("AimTrainer", 4);
    r.run(1);
    let id = r.bot(Source::Target(17));
    r.run(60);
    r.kill(id);
    let at = r.w.avatars[id as usize].pos;
    // `kill` stepped once more after the death step: 98 + 1 = 100 steps (5 s) after it.
    r.run(98);
    assert!(!r.w.avatars[id as usize].alive, "not before 5 s");
    let ev = r.run(1);
    assert!(r.w.avatars[id as usize].alive);
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::Respawned { player, .. } if *player == id)));
    assert!(r.w.avatars[id as usize].pos.distance(at) < 0.5);
}

/// `_shouldDieInOneHit`: one hit kills; static targets respawn in place after 5 s.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn one_hit_target_dies_at_once_and_respawns_in_place() {
    let mut r = Run::new("AimTrainer", 5);
    r.run(1);
    let id =
        r.w.avatars
            .iter()
            .find(|a| {
                matches!(
                    a.kind,
                    AvatarKind::Dummy {
                        die_in_one_hit: true,
                        ..
                    }
                )
            })
            .unwrap()
            .id;
    let home = r.w.avatars[id as usize].pos;
    let to = home + Vec3::Y * 1.2;
    r.w.avatars[r.me as usize].pos = to + Vec3::new(0.0, 0.0, -5.0);
    r.gun();
    let mut shots = 0;
    while r.w.avatars[id as usize].alive {
        let aim = aim_input(&r.w, r.me, to);
        r.step(PlayerInput { fire: true, ..aim });
        r.step(aim);
        shots += 1;
        assert!(shots < 20);
    }
    assert!(r.w.avatars[id as usize].health <= 0);
    r.run(101);
    assert!(r.w.avatars[id as usize].alive);
    assert_eq!(r.w.avatars[id as usize].pos, home);
}

/// WeaponTest: AimTrainer's targets without `Moving Bots (3)` (18), no player respawn.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn weapon_test_places_eighteen_targets() {
    let mut r = Run::new("WeaponTest", 6);
    r.run(1);
    let dummies =
        r.w.avatars
            .iter()
            .filter(|a| matches!(a.kind, AvatarKind::Dummy { .. }))
            .count();
    assert_eq!((dummies, r.w.bots.len()), (15, 3));
    assert_eq!(r.w.cfg.mode.max_weapon_slots, 6);
    assert!(r.w.cfg.mode.can_drop_weapons);
    assert!(!r.w.cfg.mode.respawn_on_death);
    assert_eq!(r.w.cfg.map.loot.as_ref().unwrap().weapon_pickups.len(), 61);
}

/// `SequenceStart`: 0.5 s + the 0.7 s fade + 1 s before the first instruction.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn tutorial_starts_after_the_fade() {
    let mut r = Run::new("ShortTutorial", 7);
    r.run(43);
    assert_eq!(r.index(), None);
    r.run(1);
    assert_eq!(r.index(), Some(0));
}

/// The kit gets the spawned weapon as the requested core change would (`World::new` adding the tutorial's
/// weapons after the loot's).
fn add_to_kit(w: &mut World, id: &str) {
    let def = data().weapons.by_id(id).unwrap().clone();
    w.cfg.kit.push(def);
}

/// ShortTutorial: look, move, pick up the spawned AK, eliminate the two passive bots, finish.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn short_tutorial_plays_through() {
    let mut r = Run::new("ShortTutorial", 8);
    add_to_kit(&mut r.w, "lol.1v1.weapons.ak_br_4");
    r.run(45);
    assert_eq!(r.index(), Some(0), "Swipe to look around");
    let mut look = r.idle();
    look.yaw += 0.3;
    r.step(look);
    r.run(4); // `_instructionDelay` 0.2 s
    assert_eq!(r.index(), Some(1), "Drag to move");
    for _ in 0..5 {
        r.step(PlayerInput {
            move_y: 1.0,
            ..r.idle()
        });
    }
    r.run(5);
    assert_eq!(r.index(), Some(2), "Go and pick up the weapon");
    // `SpawnWeapon("lol.1v1.weapons.ak_br_4")` at `Map/WeaponSpawnPoint`, thrown up at 2 m/s.
    let t = r.state().tutorial.clone().unwrap();
    assert_eq!(t.tracked.len(), 1);
    r.run(40);
    let at = r.w.items.as_ref().unwrap().pickups[&t.tracked[0]].pos;
    r.w.avatars[r.me as usize].pos = at + Vec3::new(1.0, 0.0, 0.0);
    r.step(PlayerInput {
        interact: true,
        ..r.idle()
    });
    r.run(5);
    assert_eq!(
        r.index(),
        Some(3),
        "Drag to shoot and eliminate the enemies"
    );
    // The two `TutorialBot`s appear and turn to the player after their 1 s sleep.
    assert_eq!(r.w.bots.len(), 2);
    let me = r.w.avatars[r.me as usize].pos;
    r.run(40);
    for b in r.w.bots.clone() {
        let a = &r.w.avatars[b.id as usize];
        let to = me - a.pos;
        let want = rusty1v1_sim::math::atan2(-to.x, -to.z);
        assert!((a.yaw - want).abs() < 0.05, "{} vs {want}", a.yaw);
    }
    let slot = r.w.avatars[r.me as usize]
        .weapons
        .iter()
        .position(|s| r.w.cfg.kit[s.def].id.ends_with("ak_br_4"))
        .unwrap() as u8;
    r.step(PlayerInput {
        slot: Some(slot),
        ..r.idle()
    });
    r.run(20);
    for b in r.w.bots.clone() {
        r.kill(b.id);
    }
    r.run(5);
    assert!(r.state().tutorial.as_ref().unwrap().finished);
}

/// The pickup step spawns its weapon (`SpawnWeaponPickup`, `lol.1v1.weapons.ak_br_4`): the core puts the
/// tutorials' spawned weapons in the kit (`World::new`).
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn short_tutorial_spawns_its_weapon() {
    let mut r = Run::new("ShortTutorial", 9);
    r.run(45);
    let mut look = r.idle();
    look.yaw += 0.3;
    r.step(look);
    r.run(4);
    r.step(PlayerInput {
        move_y: 1.0,
        ..r.idle()
    });
    r.run(10);
    assert_eq!(r.index(), Some(2));
    assert!(!r.state().tutorial.as_ref().unwrap().tracked.is_empty());
}

/// Jumps the long tutorial to the end of instruction `i` (as if it had just been completed).
fn complete(r: &mut Run, i: u32) {
    let t = r.w.training.as_mut().unwrap().tutorial.as_mut().unwrap();
    (t.index, t.done, t.wait) = (Some(i), true, 1);
    r.run(1);
}

/// LongTutorial's build, healing, weapon and boss steps (`TutorialManager` #46639's instructions 7-10).
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn long_tutorial_build_heal_and_boss_steps() {
    let mut r = Run::new("LongTutorial", 10);
    r.run(45);
    assert_eq!(r.index(), Some(0));
    // From the bots' end on (the whole run: `long_tutorial_plays_through`).
    complete(&mut r, 5);
    assert_eq!(r.index(), Some(6), "Build a wall to protect yourself");
    // `BuildInstruction1` on: `LargeTutorialBot` appears with `InfiniteHealth`, `DecreasePlayerHealth` starts.
    assert_eq!(r.w.bots.len(), 1);
    let boss = r.w.bots[0].id;
    assert!(r.state().bots[0].immune);
    let full = {
        let a = &r.w.avatars[r.me as usize];
        a.health + a.armor
    };
    r.run(200);
    let a = &r.w.avatars[r.me as usize];
    assert_eq!(
        (a.health, a.armor),
        (50, 0),
        "hits of 30 until health <= 50 (from {full})"
    );
    // Build: `MonitorBuildingUse`.
    r.step(PlayerInput {
        build: Some(BuildingType::Wall),
        ..r.idle()
    });
    let ev = r.step(PlayerInput {
        place: true,
        ..r.idle()
    });
    assert!(ev.iter().any(|e| matches!(e, SimEvent::PieceBuilt { .. })));
    r.run(5);
    assert_eq!(r.index(), Some(7), "Use a healing potion");
    // Deactivate: the boss loses `InfiniteHealth` and its brain; `DecreaseHealth(150)` clamps to 0 here.
    assert!(!r.state().bots[0].immune && !r.state().bots[0].on);
    assert_eq!(r.w.avatars[r.me as usize].health, 50);
    // Without a healing item in the hotbar the step waits.
    r.run(60);
    assert_eq!(r.index(), Some(7));
    complete(&mut r, 7);
    assert_eq!(r.index(), Some(8), "hold the AR");
    assert!(r.state().bots[0].on, "`BotController.enabled` again");
    let ar = rusty1v1_sim::items::kit_index(&r.w, "ar.default.tutorial").unwrap();
    let w = &mut r.w;
    let st = rusty1v1_sim::combat::WeaponState::new(ar, &w.cfg.kit[ar], true, 100.0);
    w.avatars[r.me as usize].weapons.push(st);
    let slot = (w.avatars[r.me as usize].weapons.len() - 1) as u8;
    r.step(PlayerInput {
        slot: Some(slot),
        ..r.idle()
    });
    r.run(5);
    assert_eq!(r.index(), Some(9), "Now come fight me!");
    assert!(
        r.w.pieces.values().all(|p| p.is_scene()),
        "`DestroyAllBuildings`: the player's builds, not the scene's"
    );
    r.run(20);
    r.kill(boss);
    r.run(5);
    assert!(r.state().tutorial.as_ref().unwrap().finished);
}

/// Steering for the playthrough: walk at `to` (flat) until within `near`, at most `max` ticks.
fn walk_to(r: &mut Run, to: Vec3, near: f32, max: usize) {
    for _ in 0..max {
        let d = to - r.w.avatars[r.me as usize].pos;
        if Vec3::new(d.x, 0.0, d.z).length() < near {
            return;
        }
        let yaw = d.x.atan2(d.z) + std::f32::consts::PI;
        r.step(PlayerInput {
            yaw,
            pitch: 0.0,
            move_y: 1.0,
            ..r.idle()
        });
    }
    panic!("did not reach {to}: at {}", r.w.avatars[r.me as usize].pos);
}

/// Takes every pickup lying around (walking onto it, the interact key on weapons).
fn pick_up_all(r: &mut Run) {
    for _ in 0..20 {
        let Some(at) = r.w.items.as_ref().and_then(|i| {
            let me = r.w.avatars[r.me as usize].pos;
            i.pickups
                .values()
                .map(|p| p.pos)
                .min_by(|a, b| a.distance(me).total_cmp(&b.distance(me)))
        }) else {
            return;
        };
        walk_to(r, at, 0.5, 200);
        for _ in 0..30 {
            r.step(PlayerInput {
                interact: true,
                ..r.idle()
            });
        }
    }
}

/// The hotbar slot holding a weapon of this type.
fn slot_of(r: &Run, ty: rusty1v1_sim::data::combat::WeaponType) -> u8 {
    let a = &r.w.avatars[r.me as usize];
    a.weapons
        .iter()
        .position(|x| r.w.cfg.kit[x.def].weapon_type == ty)
        .unwrap_or_else(|| panic!("no {ty:?} in the hotbar")) as u8
}

/// Fires at avatar `v`'s chest until it dies.
fn shoot_down(r: &mut Run, v: EntityId, max: usize) {
    for _ in 0..max {
        let a = &r.w.avatars[v as usize];
        if !a.alive {
            return;
        }
        let aim = aim_input(&r.w, r.me, a.pos + Vec3::Y * 1.2);
        r.step(PlayerInput { fire: true, ..aim });
    }
    panic!("{v} still alive");
}

/// LongTutorial (`TutorialManager` #46639) played to "Tutorial Complete" with the player's inputs only: look,
/// walk, pickaxe the house's scene wall down, open the crate and take its loot, walk out to the balcony, shoot
/// the two bots, build, heal, take the AR, shoot the boss. Deterministic: the same hash twice.
fn long_tutorial_playthrough(seed: u64) -> u64 {
    use rusty1v1_sim::data::combat::WeaponType;
    let mut r = Run::new("LongTutorial", seed);
    r.run(45);
    assert_eq!(r.index(), Some(0), "Swipe to look around");
    let mut look = r.idle();
    look.pitch -= 0.2;
    r.step(look);
    r.run(5);
    assert_eq!(r.index(), Some(1), "Drag to move");
    walk_to(&mut r, Vec3::new(60.0, 0.0, -66.0), 0.3, 200);
    r.run(5);
    assert_eq!(r.index(), Some(2), "Destroy the wall");
    // The scene's `WallBuilding` (`MaxHealth` 150): two pickaxe swings of 75.
    let wall =
        r.w.cfg
            .map
            .scene_builds
            .iter()
            .position(|b| b.path.ends_with("(32) - destroy"))
            .unwrap() as u32;
    assert_eq!(r.w.pieces[&wall].health, 150);
    for _ in 0..100 {
        if !r.w.pieces.contains_key(&wall) {
            break;
        }
        let aim = aim_input(&r.w, r.me, Vec3::new(60.0, 11.5, -62.5));
        r.step(PlayerInput { fire: true, ..aim });
    }
    assert!(!r.w.pieces.contains_key(&wall), "the wall broke");
    r.run(5);
    assert_eq!(r.index(), Some(3), "Stand near loot crates");
    walk_to(&mut r, Vec3::new(60.3, 0.0, -58.6), 0.4, 200);
    for _ in 0..200 {
        if r.index() == Some(4) {
            break;
        }
        r.step(r.idle());
    }
    assert_eq!(r.index(), Some(4), "Walk outside");
    pick_up_all(&mut r);
    // Out through the door (`Door_Center_fixed_Brown_House`'s opening) onto the balcony.
    walk_to(&mut r, Vec3::new(55.0, 0.0, -54.5), 0.3, 300);
    walk_to(&mut r, Vec3::new(55.0, 0.0, -50.0), 0.3, 300);
    r.run(5);
    assert_eq!(r.index(), Some(5), "Drag to shoot");
    // `Block Door2` is up now, and the door wall gone.
    let door =
        r.w.cfg
            .map
            .scene_builds
            .iter()
            .position(|b| b.path == "Map/Walls/Door_Center_fixed_Brown_House")
            .unwrap() as u32;
    assert!(!r.w.pieces.contains_key(&door));
    let ar = slot_of(&r, WeaponType::AssaultRifle);
    r.step(PlayerInput {
        slot: Some(ar),
        ..r.idle()
    });
    r.run(20);
    for b in [Source::Tutor(0), Source::Tutor(1)] {
        r.run(25); // the bots' `initalSleepTime`
        let id = r.bot(b);
        shoot_down(&mut r, id, 600);
    }
    r.run(5);
    assert_eq!(r.index(), Some(6), "Build a wall");
    r.run(60); // `DecreasePlayerHealth`
    r.step(PlayerInput {
        build: Some(BuildingType::Wall),
        ..r.idle()
    });
    r.step(PlayerInput {
        place: true,
        ..r.idle()
    });
    r.run(5);
    assert_eq!(r.index(), Some(7), "Use a healing potion");
    let heal = slot_of(&r, WeaponType::Recovery);
    r.step(PlayerInput {
        slot: Some(heal),
        ..r.idle()
    });
    r.run(20);
    for _ in 0..200 {
        if r.index() == Some(8) {
            break;
        }
        r.step(PlayerInput {
            fire: true,
            ..r.idle()
        });
    }
    assert_eq!(r.index(), Some(8), "Now come fight me! (the AR)");
    let ar = slot_of(&r, WeaponType::AssaultRifle);
    r.step(PlayerInput {
        slot: Some(ar),
        ..r.idle()
    });
    r.run(20);
    assert_eq!(r.index(), Some(9), "Now come fight me! (the boss)");
    assert!(
        r.w.pieces.values().all(|p| p.is_scene()),
        "`DestroyAllBuildings`: the player's"
    );
    let boss = r.bot(Source::Tutor(2));
    shoot_down(&mut r, boss, 1200);
    r.run(10);
    assert!(
        r.state().tutorial.as_ref().unwrap().finished,
        "Tutorial Complete"
    );
    r.w.state_hash()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn long_tutorial_plays_through() {
    assert_eq!(long_tutorial_playthrough(11), long_tutorial_playthrough(11));
}

/// One seeded scenario per mode, run twice: same hashes.
fn scenario(mode: &str, seed: u64) -> u64 {
    let mut r = Run::new(mode, seed);
    if mode == "ShortTutorial" {
        add_to_kit(&mut r.w, "lol.1v1.weapons.ak_br_4");
    }
    for k in 0..400u32 {
        let a = &r.w.avatars[r.me as usize];
        r.step(PlayerInput {
            player: r.me,
            yaw: a.yaw + 0.01,
            pitch: a.pitch,
            move_y: if k % 80 < 40 { 1.0 } else { -1.0 },
            fire: k % 7 == 0,
            interact: k % 11 == 0,
            ..Default::default()
        });
    }
    r.w.state_hash()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn every_mode_is_deterministic() {
    for (mode, seed) in [
        ("AimTrainer", 21),
        ("WeaponTest", 22),
        ("ShortTutorial", 23),
        ("LongTutorial", 24),
    ] {
        assert_eq!(scenario(mode, seed), scenario(mode, seed), "{mode}");
    }
}

/// The sim's embedded `training.ron` is the data pack's.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn embedded_copy_matches_the_pack() {
    for (mode, scene) in [
        ("AimTrainer", 0),
        ("WeaponTest", 1),
        ("ShortTutorial", 2),
        ("LongTutorial", 3),
    ] {
        let (w, _) = world_with_player(mode, 1);
        assert_eq!(
            rusty1v1_sim::training::data(&w),
            Some(&data().training.scenes[scene])
        );
    }
}
