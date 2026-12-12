//! The Battle Royale bots (`brbots.rs`, `docs/port/modes-bots.md`): data, setup, every state and transition,
//! targeting, aim rolls, path following, and a seeded match on BR_City and BR_Western.
//!
//! The harness plays the room (brains before each step, `hear` after it) and the hooks the core is asked to
//! call (`brbots::extend_kit`, `init_bot`, `after_step`); it stands in for the Battle Royale family's platform
//! dissolve and dive (the platform's colliders go at `GameStarted`, no fall damage).
mod common;

use common::*;
use glam::Vec3;
use rusty1v1_sim::bot::{BotKind, Brain, Nav};
use rusty1v1_sim::brbots::{self, Attack, BrBot, State};
use rusty1v1_sim::game::Phase;
use rusty1v1_sim::player::{Avatar, AvatarKind};
use rusty1v1_sim::rng::Rng;
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};

/// A `mode` world on `scene` (the first seed whose pick lands there), its kit extended.
fn world_on(mode: &str, scene: &str) -> World {
    let seed = (0..200)
        .find(|&s| {
            rusty1v1_sim::world::pick_scene(data().modes.mode(mode).unwrap(), s).ends_with(scene)
        })
        .expect("scene in the pool");
    let mut w = World::new(data(), mode, seed).unwrap();
    brbots::extend_kit(&mut w, data());
    w
}

struct Match {
    w: World,
    human: EntityId,
    bots: Vec<(EntityId, BrBot)>,
    events: Vec<SimEvent>,
}

impl Match {
    fn new(mode: &str, scene: &str, bots: usize, seed: u64) -> Self {
        let mut w = world_on(mode, scene);
        if let Some(g) = &mut w.game {
            g.expected = 1 + bots as u32;
        }
        let mut ev = Vec::new();
        let human = w.add_player(&mut ev);
        let bots: Vec<_> = (0..bots as u32)
            .map(|i| {
                let id = w.add_bot(BotKind::Br { index: i }, "bot", &mut ev);
                (id, BrBot::new(i, seed ^ ((id as u64) << 32)))
            })
            .collect();
        // After the last join (which may start the match and reset everyone).
        for (id, _) in &bots {
            brbots::init_bot(&mut w, *id);
        }
        Self {
            w,
            human,
            bots,
            events: ev,
        }
    }

    fn bot(&self, i: usize) -> &BrBot {
        &self.bots[i].1
    }

    fn id(&self, i: usize) -> EntityId {
        self.bots[i].0
    }

    fn step(&mut self, human: PlayerInput) -> Vec<SimEvent> {
        let mut inputs = vec![PlayerInput {
            player: self.human,
            ..human
        }];
        for (id, b) in &mut self.bots {
            inputs.push(b.think(&self.w, *id));
        }
        let ev = self.w.step(&inputs);
        brbots::after_step(&mut self.w);
        for e in &ev {
            match e {
                // The match start resets every avatar: the bots take their spawn and weapons again.
                SimEvent::RoundCountdown { .. } => {
                    for (id, _) in &self.bots {
                        brbots::init_bot(&mut self.w, *id);
                    }
                }
                // Stand-in for `br.rs`: the platform dissolves at `GameStarted`; diving and gliding land safely.
                SimEvent::RoundStarted { .. } => {
                    self.w.cfg.static_solids.retain(|s| s.aabb().0.y < 150.0);
                    self.w.cfg.mode.is_fall_damage_enabled = false;
                }
                _ => {}
            }
        }
        for (id, b) in &mut self.bots {
            b.hear(&self.w, *id, &ev);
        }
        self.events.extend(ev.iter().cloned());
        ev
    }

    fn run(&mut self, n: usize) {
        for _ in 0..n {
            self.step(PlayerInput::default());
        }
    }

    fn until(&mut self, n: usize, f: impl Fn(&Self) -> bool) -> bool {
        for _ in 0..n {
            if f(self) {
                return true;
            }
            self.step(PlayerInput::default());
        }
        f(self)
    }

    /// Until every bot dove and landed (`Wandering`).
    fn land(&mut self) {
        let n = self.bots.len();
        assert!(self.until(2000, |m| (0..n)
            .all(|i| matches!(m.bot(i).state, State::Wandering { .. }))));
    }

    fn in_progress(&self) -> bool {
        matches!(
            self.w.game.as_ref().unwrap().phase,
            Phase::InProgress { .. }
        )
    }
}

fn put(w: &mut World, p: EntityId, at: Vec3, yaw: f32) {
    let a = &mut w.avatars[p as usize];
    (a.pos, a.vel, a.yaw, a.grounded) = (at, Vec3::ZERO, yaw, false);
}

/// A ground spot of the bot graph (nodes lie on the walkable ground).
fn node(w: &World, i: u32) -> Vec3 {
    Nav::of(w).unwrap().pos(i)
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn bots_ron_holds_every_scenes_botsmanager() {
    let f = &data().bots;
    let scenes: Vec<&str> = f.managers.iter().map(|m| m.scene.as_str()).collect();
    assert_eq!(
        scenes,
        [
            "Maps/Battle_Royale/BR_City",
            "Maps/Battle_Royale/BR_Western",
            "Maps/Battle_Royale/BR_Dragons_Island",
            "Maps/Battle_Royale/BR_Practice_City"
        ]
    );
    for m in &f.managers {
        assert_eq!(
            (m.bots.len(), m.spawn_points.len()),
            (15, 15),
            "{}",
            m.scene
        );
        assert!(
            m.spawn_points.iter().all(|p| p.y > 199.0),
            "on the waiting platform"
        );
        assert!(m
            .bots
            .iter()
            .all(|b| !b.paths.is_empty() && b.paths.iter().all(|p| !p.is_empty())));
        let keys: Vec<i32> = m.loadouts.iter().map(|l| l.min_power_score).collect();
        assert_eq!(keys, [675, 550, 437, 325, 0], "`RE/bots.md` §2");
        assert_eq!(m.loadouts[4].weapons.len(), 4);
        assert_eq!(
            (
                m.loadout_level_mult,
                m.loadout_min_level,
                m.loadout_max_level
            ),
            (0.5, 1, 50)
        );
    }
    let default: Vec<u8> = f.managers.iter().map(|m| m.default_difficulty).collect();
    assert_eq!(default, [1, 1, 3, 1], "Hard on BR_Dragons_Island");
    let city = &f.managers[0];
    assert_eq!(
        city.bots[0].weapons,
        [
            "lol.1v1.weapons.melee.defaultpickaxe_br",
            "lol.1v1.weapons.9mmpistol_br_3"
        ]
    );
    assert_eq!(city.bots[14].weapons[1], "lol.1v1.weapons.autosniper_br_2");
    assert_eq!(
        brbots::LOADOUT_MELEE,
        data().modes.loadout.loadout_melee_weapon
    );
    assert_eq!(
        *brbots::file(),
        *f,
        "the compiled-in copy is the data pack's"
    );
    assert_eq!(
        brbots::loadout_level(city),
        1,
        "RoundToInt(1 * 0.5) = 0, clamped to 1"
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn init_bot_spawns_on_the_platform_with_its_weapons() {
    let m = Match::new("BotsPracticeMatch", "BR_City", 3, 1);
    let spawns = &data().bots.managers[0].spawn_points;
    for i in 0..3 {
        let a = &m.w.avatars[m.id(i) as usize];
        assert_eq!(a.pos, spawns[i]);
        let ids: Vec<&str> = a
            .weapons
            .iter()
            .map(|s| m.w.cfg.kit[s.def].id.as_str())
            .collect();
        assert_eq!(ids, data().bots.managers[0].bots[i].weapons, "bot {i}");
    }
    // Showdown (`UsesLoadout`): the loadout pickaxe and `WeaponPool[index % 4]` of the 0-power tier.
    let m = Match::new("Showdown_FTUE", "BR_City", 2, 1);
    let ids = |i: usize| -> Vec<String> {
        let a = &m.w.avatars[m.id(i) as usize];
        a.weapons
            .iter()
            .map(|s| m.w.cfg.kit[s.def].id.clone())
            .collect()
    };
    assert_eq!(ids(0), [brbots::LOADOUT_MELEE, "lol.1v1.weapons.9mmpistol"]);
    assert_eq!(ids(1), [brbots::LOADOUT_MELEE, "lol.1v1.weapons.scar"]);
    // BR_Practice_City's `BotsManager` has no graph: `InitBot` throws, the bot keeps the mode's weapons and
    // never gets a state machine.
    let mut m = Match::new("BotsPracticeMatchFTUE", "BR_Practice_City", 1, 1);
    assert_eq!(m.w.avatars[m.id(0) as usize].weapons.len(), 1);
    m.run(5);
    assert_eq!(m.bot(0).state, State::Uninitialized);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn bots_get_free_ammo_when_their_gun_is_empty() {
    let mut m = Match::new("BotsPracticeMatch", "BR_City", 1, 1);
    let id = m.id(0);
    let a = &mut m.w.avatars[id as usize];
    a.slot = 1;
    (a.weapons[1].magazine, a.weapons[1].reserve) = (0, 0);
    let mag = rusty1v1_sim::combat::level(&m.w.cfg.kit[a.weapons[1].def])
        .ammo
        .magazine_size;
    brbots::after_step(&mut m.w);
    assert_eq!(m.w.avatars[id as usize].weapons[1].reserve, 2 * mag);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn waiting_platform_walks_to_a_player_stops_then_landing_and_wandering() {
    let mut m = Match::new("BotsPracticeMatch", "BR_City", 1, 3);
    let (h, b) = (m.human, m.id(0));
    // Before the start: walk to the only other player until within 5 m, then stand.
    let target = m.w.avatars[b as usize].pos + Vec3::new(12.0, 0.0, 0.0);
    put(&mut m.w, h, target, 0.0);
    let i = m.bots[0].1.think(&m.w, b);
    assert!(matches!(m.bot(0).state, State::WaitingPlatform(_)));
    assert!(i.move_y > 0.5 || i.move_x.abs() > 0.5, "walks: {i:?}");
    let near = m.w.avatars[b as usize].pos + Vec3::new(3.0, 0.0, 0.0);
    put(&mut m.w, h, near, 0.0);
    let i = m.bots[0].1.think(&m.w, b);
    assert_eq!((i.move_x, i.move_y), (0.0, 0.0), "stops within 5 m");

    // The match starts, the platform goes: the bot falls through the dive trigger → Landing, steering to its
    // landing spot (the first node of its first path); on the ground → Wandering.
    assert!(m.until(400, |m| m.in_progress()));
    assert!(m.until(100, |m| matches!(m.bot(0).state, State::Landing { .. })));
    assert!(m.until(1200, |m| matches!(m.bot(0).state, State::Wandering { .. })));
    let a = &m.w.avatars[b as usize];
    // Landed: on the ground, or at rest on a ledge the sim's ground probe does not count (`brbots.rs`).
    let rest = a.grounded || a.vel.length_squared() < 1e-6;
    assert!(
        a.alive && rest && a.pos.y < 50.0,
        "{} {} {}",
        a.alive,
        a.grounded,
        a.pos
    );
    let landing = data().bots.managers[0].bots[0].paths[0][0];
    let d = Vec3::new(a.pos.x - landing.x, 0.0, a.pos.z - landing.z).length();
    assert!(d < 60.0, "lands toward its landing spot ({d} m off)");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn wandering_walks_its_node_loop_pausing_a_second_on_each() {
    let mut m = Match::new("BotsPracticeMatch", "BR_City", 1, 5);
    assert!(m.until(400, |m| m.in_progress()));
    let b = m.id(0);
    put(&mut m.w, m.human, Vec3::new(500.0, 0.0, 500.0), 0.0);
    m.land();
    // `InitPaths`: its first `NodePath` turned into a loop of graph nodes.
    let nav = Nav::of(&m.w).unwrap();
    let on_graph = |p: &Vec3| nav.graph.nodes.iter().any(|n| n.position == *p);
    assert!(m.bot(0).nodes.len() >= 3 && m.bot(0).nodes.iter().all(on_graph));
    // On a linked pair of nodes 10-25 m apart with nothing in the way, the loop is the pair.
    let clear = |a: Vec3, b: Vec3| {
        [0.3, 1.0, 1.7]
            .iter()
            .all(|&h| rusty1v1_sim::bot::line_of_sight(&m.w, a + Vec3::Y * h, b + Vec3::Y * h))
    };
    let (u, v) = (0..nav.graph.nodes.len() as u32)
        .flat_map(|u| {
            nav.graph.nodes[u as usize]
                .links
                .iter()
                .map(move |&v| (u, v))
        })
        .find(|&(u, v)| {
            let (a, b) = (nav.pos(u), nav.pos(v));
            (10.0..25.0).contains(&a.distance(b)) && a.y.abs() < 0.1 && clear(a, b)
        })
        .expect("an open edge");
    let pair = brbots::loop_through(&nav, &[nav.pos(u), nav.pos(v)]);
    let (pu, pv) = (nav.pos(u), nav.pos(v));
    assert_eq!(pair, [pu, pv]);
    let bot = &mut m.bots[0].1;
    // (No zone route left to drop: `_intermediateRouteNodesCount` 0.)
    (bot.nodes, bot.cur, bot.intermediate) = (pair, 0, 0);
    put(&mut m.w, b, pu + Vec3::Y * 0.5, 0.0);
    let mut reached = Vec::new();
    let mut last = m.bot(0).cur;
    let mut still = 0;
    for _ in 0..1600 {
        m.step(PlayerInput::default());
        let a = &m.w.avatars[b as usize];
        if a.grounded && Vec3::new(a.vel.x, 0.0, a.vel.z).length() < 0.05 {
            still += 1;
        }
        if m.bot(0).cur != last {
            let at = if last == 0 { pu } else { pv };
            assert!(Vec3::new(a.pos.x - at.x, 0.0, a.pos.z - at.z).length() < 1.0);
            reached.push(m.bot(0).cur);
            last = m.bot(0).cur;
        }
    }
    assert!(reached.len() >= 4, "walks node to node: {reached:?}");
    assert!(reached.windows(2).all(|w| w[0] != w[1]));
    // About 1 s on each node (the speed eases in and out, so a little less is still).
    assert!(
        still >= 15 * reached.len(),
        "pauses on each node ({still} still ticks, {} nodes)",
        reached.len()
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn targeting_by_distance_view_and_line_of_sight() {
    let mut w = world_on("BotsPracticeMatch", "BR_City");
    let mut ev = Vec::new();
    let h = w.add_player(&mut ev);
    let b = w.add_bot(BotKind::Br { index: 0 }, "bot", &mut ev);
    let d = brbots::difficulty(&data().bots, &w);
    assert_eq!(d.name, "Easy");
    let base = node(&w, 0) + Vec3::Y * 0.1;
    // Facing -Z (yaw 0): a player 20 m ahead is seen, 40 m ahead is beyond `TargetDetectionDistance` 35.
    put(&mut w, b, base, 0.0);
    let clear = |w: &World, at: Vec3| {
        rusty1v1_sim::bot::line_of_sight(
            w,
            base + Vec3::Y * brbots::CENTER,
            at + Vec3::Y * brbots::CENTER,
        )
    };
    // Find a clear direction around the node.
    let dir = (0..16)
        .map(|k| {
            let t = k as f32 * std::f32::consts::TAU / 16.0;
            Vec3::new(-t.sin(), 0.0, -t.cos())
        })
        .find(|&v| clear(&w, base + v * 30.0))
        .expect("a clear line from node 0");
    let yaw = rusty1v1_sim::math::atan2(-dir.x, -dir.z);
    put(&mut w, b, base, yaw);
    put(&mut w, h, base + dir * 20.0, 0.0);
    assert_eq!(brbots::viable_target(&w, b, &d), Some(h));
    put(&mut w, h, base + dir * 36.0, 0.0);
    assert_eq!(
        brbots::viable_target(&w, b, &d),
        None,
        "beyond detection distance"
    );
    // Behind: outside half of the 210 deg view.
    put(&mut w, h, base + dir * 20.0, 0.0);
    put(&mut w, b, base, yaw + std::f32::consts::PI);
    assert_eq!(brbots::viable_target(&w, b, &d), None, "behind the bot");
    put(&mut w, b, base, yaw + 1.7);
    assert_eq!(
        brbots::viable_target(&w, b, &d),
        Some(h),
        "97 deg to the side is within 105"
    );
    // Straight above (the vertical view is 140 deg): not seen.
    // (Right above, `Vector3.Angle` of a zero vector is 0: seen.)
    put(&mut w, h, base + dir * 2.0 + Vec3::Y * 20.0, 0.0);
    assert_eq!(brbots::viable_target(&w, b, &d), None);
    // A dead player is no target; nor is one behind a solid.
    put(&mut w, h, base + dir * 20.0, 0.0);
    put(&mut w, b, base, yaw);
    w.avatars[h as usize].alive = false;
    assert_eq!(brbots::viable_target(&w, b, &d), None);
    w.avatars[h as usize].alive = true;
    let hidden = (0..64)
        .map(|k| {
            let t = k as f32 * std::f32::consts::TAU / 64.0;
            base + Vec3::new(-t.sin(), 0.0, -t.cos()) * 25.0
        })
        .find(|&p| !clear(&w, p) && (p - base).normalize().dot(dir) > -0.2);
    if let Some(p) = hidden {
        put(&mut w, h, p, 0.0);
        let to = p - base;
        put(&mut w, b, base, rusty1v1_sim::math::atan2(-to.x, -to.z));
        assert_eq!(brbots::viable_target(&w, b, &d), None, "behind a solid");
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn aim_rolls_follow_the_difficultys_hit_chances() {
    let f = &data().bots;
    let mut rng = Rng::new(42);
    let n = 20_000;
    for d in &f.difficulties {
        for (hitscan, bot, want) in [
            (true, false, d.shooting_hit_chance),
            (true, true, d.shooting_hit_chance * 3.0),
            (false, false, d.melee_hit_chance),
        ] {
            let mut hits = 0;
            for _ in 0..n {
                let (hit, off) = brbots::aim_roll(&mut rng, d, hitscan, bot);
                if hit {
                    hits += 1;
                    assert!(off.abs().max_element() <= 0.1);
                } else {
                    assert!(off.abs().min_element() >= 0.8 && off.abs().max_element() <= 1.2);
                }
            }
            let got = hits as f32 / n as f32;
            assert!(
                (got - want.min(1.0)).abs() < 0.015,
                "{} {hitscan} {bot}: {got} vs {want}",
                d.name
            );
        }
    }
    // The offset lies across the line of sight: right, then up.
    let p = brbots::aim_offset(
        Vec3::ZERO,
        Vec3::new(0.0, 0.0, -10.0),
        Vec3::new(1.0, 0.0, 0.0),
    );
    assert!(
        (p - Vec3::new(1.0, 0.0, -10.0)).length() < 1e-4
            || (p - Vec3::new(-1.0, 0.0, -10.0)).length() < 1e-4
    );
}

/// A bot attacking the human on open ground: rush with the pickaxe, shoot inside `ShootingStartDistance`,
/// strafe inside `MinShootingDistance` (+ its offset), back to running beyond `ExitStrafeDistance`, and back to
/// wandering once the target is beyond `TargetLossDistance`.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn attacking_runs_shoots_strafes_and_gives_up() {
    let mut m = Match::new("BotsPracticeMatch", "BR_City", 1, 11);
    assert!(m.until(400, |m| m.in_progress()));
    let (h, b) = (m.human, m.id(0));
    // The human holds a gun (so the bot shoots and strafes) and stands still on the ground.
    let gun = m.w.avatars[b as usize].weapons[1].clone();
    m.w.avatars[h as usize].weapons.push(gun);
    m.w.avatars[h as usize].immune_ticks = u32::MAX / 2;
    put(&mut m.w, h, Vec3::new(500.0, 0.0, 500.0), 0.0);
    m.land();
    let base = node(&m.w, 0) + Vec3::Y * 0.1;
    put(&mut m.w, b, base, 0.0);
    // A clear line in front of the bot.
    let dir = (0..16)
        .map(|k| {
            let t = k as f32 * std::f32::consts::TAU / 16.0;
            Vec3::new(-t.sin(), 0.0, -t.cos())
        })
        .find(|&v| {
            rusty1v1_sim::bot::line_of_sight(&m.w, base + Vec3::Y, base + v * 32.0 + Vec3::Y)
                && m.w
                    .solid_ray(base + v * 32.0 + Vec3::Y * 3.0, Vec3::NEG_Y, 6.0)
                    .is_some()
        })
        .expect("clear ground");
    let yaw = rusty1v1_sim::math::atan2(-dir.x, -dir.z);
    put(&mut m.w, b, base, yaw);
    put(&mut m.w, h, base + dir * 30.0 + Vec3::Y, 0.0);
    // The 2 s check finds it.
    assert!(m.until(60, |m| matches!(m.bot(0).state, State::Attacking { .. })));
    assert_eq!(m.bot(0).target, Some(h));
    // 30 m > 25 m: running with the pickaxe toward it.
    let slot = |m: &Match| m.w.avatars[b as usize].slot;
    assert!(m.until(10, |m| slot(m) == 0));
    let d0 = m.w.avatars[b as usize]
        .pos
        .distance(m.w.avatars[h as usize].pos);
    // Inside 25 m it takes the gun out and fires.
    let mut shots = 0;
    let mut strafed = false;
    for _ in 0..400 {
        for e in m.step(PlayerInput::default()) {
            if matches!(e, SimEvent::ShotFired { player, .. } if player == b) {
                shots += 1;
            }
        }
        if matches!(
            m.bot(0).state,
            State::Attacking {
                sub: Attack::Strafe { .. },
                ..
            }
        ) {
            strafed = true;
        }
        if strafed && shots > 3 {
            break;
        }
    }
    let d1 = m.w.avatars[b as usize]
        .pos
        .distance(m.w.avatars[h as usize].pos);
    assert!(d1 < d0, "closed in: {d0} → {d1}");
    assert_eq!(slot(&m), 1, "holds its gun");
    assert!(shots > 0, "shot at the target");
    assert!(strafed, "strafes close in");
    // Far away (beyond 20 m flat) → running again; beyond 40 m → wandering, the pickaxe back in hand.
    let far = m.w.avatars[b as usize].pos + dir * 30.0 + Vec3::Y;
    put(&mut m.w, h, far, 0.0);
    assert!(m.until(40, |m| matches!(
        m.bot(0).state,
        State::Attacking {
            sub: Attack::Running { .. },
            ..
        }
    )));
    put(&mut m.w, h, Vec3::new(500.0, 0.0, 500.0), 0.0);
    assert!(m.until(40, |m| matches!(m.bot(0).state, State::Wandering { .. })));
    assert_eq!(m.bot(0).target, None);
    assert!(m.until(20, |m| slot(m) == 0));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn shoot_back_targets_the_attacker() {
    let mut m = Match::new("BotsPracticeMatch", "BR_City", 2, 13);
    assert!(m.until(400, |m| m.in_progress()));
    let b = m.id(0);
    put(&mut m.w, m.human, Vec3::new(500.0, 0.0, 500.0), 0.0);
    m.land();
    let n0 = node(&m.w, 0) + Vec3::Y * 0.1;
    put(&mut m.w, b, n0, 0.0);
    m.run(2);
    // The human hurts someone 10 m away (not seen: behind the bot) until the 50 % roll takes.
    let at = m.w.avatars[b as usize].pos + Vec3::new(0.0, 0.0, 10.0);
    put(&mut m.w, m.human, at, 0.0);
    let hit = SimEvent::Damaged {
        victim: m.id(1),
        attacker: Some(m.human),
        cause: rusty1v1_sim::event::DamageCause::Fall,
        health_lost: 1,
        armor_lost: 0,
        health: 99,
        armor: 0,
    };
    let mut tries = 0;
    while m.bot(0).target.is_none() && tries < 50 {
        m.bots[0].1.hear(&m.w, b, std::slice::from_ref(&hit));
        m.run(7); // more than 0.3 s apart
        tries += 1;
    }
    assert_eq!(m.bot(0).target, Some(m.human));
    // 0.6 s later it attacks.
    assert!(m.until(14, |m| matches!(m.bot(0).state, State::Attacking { .. })));
}

/// Fifteen bots and an idle human on BR_City and BR_Western: they leave the platform, land, wander, find
/// each other, shoot and kill; the same seed gives the same match.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_seeded_match_is_played_out_the_same_twice() {
    for scene in ["BR_City", "BR_Western"] {
        let play = || {
            let mut m = Match::new("BotsPracticeMatch", scene, 15, 77);
            let mut landed = vec![false; 15];
            let mut attacked = [false; 15];
            for _ in 0..(20 * 150) {
                m.step(PlayerInput::default());
                for i in 0..15 {
                    landed[i] |= matches!(
                        m.bot(i).state,
                        State::Wandering { .. } | State::Attacking { .. }
                    );
                    attacked[i] |= matches!(m.bot(i).state, State::Attacking { .. });
                }
            }
            for i in 0..15 {
                if !landed[i] {
                    let a = &m.w.avatars[m.id(i) as usize];
                    eprintln!(
                        "{scene} bot {i}: {:?} at {} grounded {} vel {}",
                        m.bot(i).state,
                        a.pos,
                        a.grounded,
                        a.vel
                    );
                }
            }
            let shots = m
                .events
                .iter()
                .filter(|e| matches!(e, SimEvent::ShotFired { .. }))
                .count();
            let kills = m
                .events
                .iter()
                .filter(|e| matches!(e, SimEvent::Killed { killer: Some(k), .. } if *k != m.human))
                .count();
            let spread = m
                .bots
                .iter()
                .filter(|(id, _)| m.w.avatars[*id as usize].pos.y < 150.0)
                .count();
            (
                m.w.state_hash(),
                landed,
                attacked.iter().filter(|&&x| x).count(),
                shots,
                kills,
                spread,
            )
        };
        let a = play();
        let b = play();
        assert_eq!(a.0, b.0, "{scene}: deterministic");
        assert_eq!(a.1, vec![true; 15], "{scene}: every bot landed");
        assert_eq!(a.5, 15, "{scene}: none left on the platform");
        assert!(a.2 >= 4, "{scene}: bots attacked ({})", a.2);
        assert!(a.3 > 20, "{scene}: shots fired ({})", a.3);
        assert!(a.4 >= 1, "{scene}: bots killed ({})", a.4);
        eprintln!(
            "{scene}: hash {:016x}, attackers {}, shots {}, kills {}",
            a.0, a.2, a.3, a.4
        );
    }
}

/// `NicknamesGenerator.GeneratedNickname` and `BattleRoyaleBotController.UpdateSkin`: names from the asset's 252,
/// skins from the scene's `BotSkins[index]`, the prefab's in a scene without a graph (`InitBot` throws first);
/// a seed gives the same picks.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn names_and_skins_from_the_original() {
    let f = brbots::file();
    assert_eq!(f.nicknames.len(), 252);
    assert_eq!(f.nicknames[0], "Aspect");
    assert!(
        f.nicknames.iter().any(|n| n == "Atomic "),
        "YAML quotes keep the space"
    );
    let names = |seed| {
        let mut rng = Rng::new(seed);
        (0..15)
            .map(|_| brbots::nickname(f, &mut rng).unwrap())
            .collect::<Vec<_>>()
    };
    let a = names(7);
    assert_eq!(a, names(7));
    assert!(a.iter().all(|n| f.nicknames.contains(n)));
    assert!(a.iter().collect::<std::collections::BTreeSet<_>>().len() > 10);
    let w = world_on("BotsPracticeMatch", "BR_Western");
    let m = brbots::manager(f, &w).unwrap();
    let mut rng = Rng::new(3);
    for (i, b) in m.bots.iter().enumerate() {
        let picks: std::collections::BTreeSet<_> = (0..200)
            .filter_map(|_| brbots::skin(f, &w, i as u32, &mut rng))
            .collect();
        assert_eq!(
            picks,
            b.skins.iter().cloned().collect(),
            "bot {i}: every listed skin, nothing else"
        );
    }
    let practice = world_on("BotsPracticeMatchFTUE", "BR_Practice_City");
    assert_eq!(brbots::skin(f, &practice, 0, &mut rng), None);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_bot_gets_past_a_player_standing_in_its_way() {
    // Players block each other (`DynamicsManager.asset` layer matrix: `BotPlayer` against `Player` and `BotPlayer`).
    // The original's bots have no avoidance: a body in the way slides the capsule round it, and `HandleBotMobility`
    // jumps when it moved under 0.4 m in 0.5 s. A body that is never a target (an AimTrainer dummy, also a
    // `BotPlayer`) stands on the straight line between the two nodes of the bot's loop; the bot still reaches the far
    // node without passing through it.
    let mut m = Match::new("BotsPracticeMatch", "BR_City", 1, 5);
    assert!(m.until(400, |m| m.in_progress()));
    let b = m.id(0);
    put(&mut m.w, m.human, Vec3::new(500.0, 0.0, 500.0), 0.0);
    m.land();
    let nav = Nav::of(&m.w).unwrap();
    let clear = |a: Vec3, b: Vec3| {
        [0.3, 1.0, 1.7]
            .iter()
            .all(|&h| rusty1v1_sim::bot::line_of_sight(&m.w, a + Vec3::Y * h, b + Vec3::Y * h))
    };
    let (u, v) = (0..nav.graph.nodes.len() as u32)
        .flat_map(|u| {
            nav.graph.nodes[u as usize]
                .links
                .iter()
                .map(move |&v| (u, v))
        })
        .find(|&(u, v)| {
            let (a, b) = (nav.pos(u), nav.pos(v));
            (10.0..25.0).contains(&a.distance(b)) && a.y.abs() < 0.1 && clear(a, b)
        })
        .expect("an open edge");
    let (pu, pv) = (nav.pos(u), nav.pos(v));
    let bot = &mut m.bots[0].1;
    (bot.nodes, bot.cur, bot.intermediate) = (brbots::loop_through(&nav, &[pu, pv]), 0, 0);
    put(&mut m.w, b, pu + Vec3::Y * 0.5, 0.0);
    let d = m.w.avatars.len() as EntityId;
    let kind = AvatarKind::Dummy {
        respawn_delay: None,
        die_in_one_hit: false,
    };
    m.w.avatars
        .push(Avatar::new(d, kind, pu.lerp(pv, 0.5), 0.0));
    // Closest approach of the two bodies' centres and whether the bot got to the far node.
    let (mut closest, mut reached) = (f32::MAX, false);
    for _ in 0..1200 {
        m.step(PlayerInput::default());
        let (h, a) = (m.w.avatars[d as usize].pos, m.w.avatars[b as usize].pos);
        closest = closest.min(h.distance(a));
        if Vec3::new(a.x - pv.x, 0.0, a.z - pv.z).length() < 1.0 {
            reached = true;
            break;
        }
    }
    // Two capsules of radius 0.285 never overlap: centres at least 0.57 apart (less a contact's slop), more when one
    // jumps over the other.
    assert!(closest > 0.55, "the bot walked through the body: {closest}");
    assert!(
        reached,
        "the bot never got past the body (closest {closest})"
    );
}
