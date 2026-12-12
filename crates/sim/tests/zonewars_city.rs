//! Zone Wars on CityMap (`docs/port/modes-clashmaps.md` §3): `City_ZoneWars_Custom` and `Teams_City_ZoneWars`
//! (`ModeInfo._scenePool` CityMap:1). The rules are the shared core's (`docs/port/modes-zone.md`: Zone Wars has
//! no code of its own, `DEC/ZoneWars.cs` is an empty connector); here: the modes' values, the CityMap zone
//! (R 70, one 110 s shrink sliding to its target), the map holds, walks and builds, and one deterministic
//! match per mode.
mod common;
use common::*;
use glam::Vec3;
use rusty1v1_sim::data::building::BuildingType;
use rusty1v1_sim::data::modes::SpawnPointsType;
use rusty1v1_sim::game::Phase;
use rusty1v1_sim::zone::Stage;
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};

const MODES: [&str; 2] = ["City_ZoneWars_Custom", "Teams_City_ZoneWars"];

fn idle(w: &World, p: EntityId) -> PlayerInput {
    let a = w.avatar(p).unwrap();
    PlayerInput {
        player: p,
        yaw: a.yaw,
        pitch: a.pitch,
        ..Default::default()
    }
}

/// A room of `n` players that starts when all are in (the lobby's `Room::expect_players`), stepped up
/// to `RoundStarted` (`GameStarted`: the zone starts).
fn started(mode: &str, n: usize, seed: u64) -> (World, Vec<EntityId>) {
    let mut w = World::new(data(), mode, seed).unwrap();
    w.game.as_mut().unwrap().expected = n as u32;
    let mut ev = Vec::new();
    let ps: Vec<EntityId> = (0..n).map(|_| w.add_player(&mut ev)).collect();
    for _ in 0..200 {
        if step_with(&mut w, &ps, None)
            .iter()
            .any(|e| matches!(e, SimEvent::RoundStarted { .. }))
        {
            return (w, ps);
        }
    }
    panic!("{mode} did not start");
}

fn step_with(w: &mut World, ps: &[EntityId], input: Option<PlayerInput>) -> Vec<SimEvent> {
    let inputs: Vec<PlayerInput> = ps
        .iter()
        .map(|&q| match input {
            Some(i) if i.player == q => i,
            _ => idle(w, q),
        })
        .collect();
    w.step(&inputs)
}

fn team(w: &World, p: EntityId) -> Option<u8> {
    w.game.as_ref().unwrap().team_of(p)
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn both_city_modes_are_zone_wars_on_citymap() {
    for mode in MODES {
        let w = World::new(data(), mode, 1).unwrap();
        let m = &w.cfg.mode;
        assert_eq!(w.cfg.map.scene, "Maps/ZoneWars/CityMap");
        // `RE/modes/modes_decoded.csv`: as the Cubes Zone Wars (`modes-zone.md` §1), 300 s with a time-out,
        // siphon 50, immunity 2 s, no respawn, the scene's zone values.
        assert_eq!(
            (m.game_length, m.does_game_end_on_time_out, m.siphon),
            (300, true, 50),
            "{mode}"
        );
        assert_eq!(
            (m.immunity_time, m.respawn_on_death),
            (2.0, false),
            "{mode}"
        );
        assert_eq!(
            (m.zone_start_close_time, m.zone_time_to_shrink),
            (-1.0, -1.0),
            "{mode}"
        );
        let (spawns, teams) = match mode {
            "City_ZoneWars_Custom" => (SpawnPointsType::FFA, 8),
            _ => (SpawnPointsType::Teams, 4),
        };
        assert_eq!((m.spawn_points_type, m.number_of_teams), (spawns, teams));
        // The CityMap `ZoneWall` (`EXP/Scenes/Maps/ZoneWars/CityMap.unity`): R 70, no wait, one 110 s shrink at
        // 10 %/s, visible from the start, sliding from its place to `_primaryTargetPoint` (Unity 115, 0, 60).
        let z = w.cfg.map.zone.as_ref().unwrap();
        assert_eq!(
            (
                z.radius,
                z.time_until_closing_starts,
                z.time_to_shrink,
                z.tick_damage
            ),
            (70.0, 0.0, 110.0, 10.0)
        );
        assert!(z.is_zone_visible_on_start);
        assert_eq!(z.primary_target_point, Vec3::new(115.0, 0.0, -60.0));
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn citymap_collision_is_what_the_player_meets() {
    // `CityMap.unity`: 534 box colliders, 66 mesh colliders (all convex, layer 16); two of them, on
    // `Building_House_08` and `_07`, have no mesh (`m_Mesh: {fileID: 0}`: they collide with nothing). The 47
    // capsules are the scenery's sphere and capsule colliders (those of moving things are left out).
    let w = World::new(data(), MODES[0], 1).unwrap();
    let map = &w.cfg.map;
    assert_eq!(
        (map.colliders.len(), map.meshes.len(), map.capsules.len()),
        (534, 64, 47)
    );
    assert!(
        w.cfg.static_solids.len() > 600,
        "{}",
        w.cfg.static_solids.len()
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn citymap_holds_a_full_room_at_its_spawns() {
    for mode in MODES {
        let (mut w, ps) = started(mode, 8, 3);
        let mut ev = Vec::new();
        for _ in 0..60 {
            ev.extend(step_with(&mut w, &ps, None));
        }
        assert!(!ev
            .iter()
            .any(|e| matches!(e, SimEvent::LeftBoundaries { .. } | SimEvent::Killed { .. })));
        for &p in &ps {
            let a = w.avatar(p).unwrap();
            assert!(a.alive && a.grounded, "{mode}: {p} at {}", a.pos);
            for &q in ps.iter().filter(|&&q| q > p) {
                assert!(
                    a.pos.distance(w.avatar(q).unwrap().pos) > 1.0,
                    "{mode}: {p} {q}"
                );
            }
        }
        if mode == "Teams_City_ZoneWars" {
            // 4 teams of 2 (`MaxPlayers / NumberOfTeams`), each in its own `TeamN` group.
            for &p in &ps {
                let mate = ps
                    .iter()
                    .find(|&&q| q != p && team(&w, q) == team(&w, p))
                    .unwrap();
                let d = w
                    .avatar(p)
                    .unwrap()
                    .pos
                    .distance(w.avatar(*mate).unwrap().pos);
                assert!(d < 10.0, "{p} and {mate}: {d}");
            }
        }
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_citymap_zone_slides_to_its_target_over_110_s() {
    let (mut w, ps) = started("City_ZoneWars_Custom", 2, 5);
    let z = w.zone.as_ref().unwrap();
    assert_eq!((z.stage, z.scale), (Stage::WaitingToShrink, 70.0));
    let (from, to) = (z.center, Vec3::new(115.0, 0.0, -60.0));
    let at = |w: &mut World, secs: f32| {
        for _ in 0..(secs / 0.05) as usize + 40 {
            let z = w.zone.as_ref().unwrap();
            if z.waited + z.shrunk >= secs || z.stage == Stage::FinishedShrinking {
                break;
            }
            let c = z.center;
            // Both hover over the wall's centre, inside it.
            for (i, &p) in ps.iter().enumerate() {
                let a = &mut w.avatars[p as usize];
                a.pos = Vec3::new(c.x + i as f32 * 0.2, 30.0, c.z);
                a.vel = Vec3::ZERO;
            }
            step_with(w, &ps, None);
        }
        let z = w.zone.as_ref().unwrap();
        (z.center, z.scale)
    };
    let (c, r) = at(&mut w, 55.0);
    assert!((r - 35.0).abs() < 0.5, "{r}");
    assert!(c.distance(from.lerp(to, 0.5)) < 0.5, "{c}");
    let (c, r) = at(&mut w, 111.0);
    assert!(r < 0.01 && c.distance(to) < 0.01, "{c} {r}");
    assert_eq!(w.zone.as_ref().unwrap().stage, Stage::FinishedShrinking);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn players_walk_and_build_on_citymap() {
    let (mut w, ps) = started("Teams_City_ZoneWars", 4, 7);
    let from = w.avatar(ps[0]).unwrap().pos;
    for _ in 0..40 {
        let walk = PlayerInput {
            move_y: 1.0,
            ..idle(&w, ps[0])
        };
        step_with(&mut w, &ps, Some(walk));
    }
    let walked = w.avatar(ps[0]).unwrap().pos.distance(from);
    assert!(walked > 8.0, "{walked}");
    let floor = PlayerInput {
        build: Some(BuildingType::Floor),
        place: true,
        ..idle(&w, ps[0])
    };
    let ev = step_with(&mut w, &ps, Some(floor));
    assert!(
        ev.iter()
            .any(|e| matches!(e, SimEvent::PieceBuilt { creator, .. } if *creator == ps[0])),
        "{ev:?}"
    );
}

/// `killer` shoots `victim`, put 3 m in front of it with 1 health left, until it dies.
fn kill(w: &mut World, ps: &[EntityId], killer: EntityId, victim: EntityId) -> Vec<SimEvent> {
    let k = w.avatar(killer).unwrap();
    let (at, yaw) = (k.pos, k.yaw);
    let v = &mut w.avatars[victim as usize];
    v.pos = at + Vec3::new(-yaw.sin(), 0.0, -yaw.cos()) * 3.0;
    v.vel = Vec3::ZERO;
    let mut ev = Vec::new();
    for _ in 0..400 {
        let v = &mut w.avatars[victim as usize];
        (v.health, v.armor, v.immune_ticks) = (1, 0, 0);
        let target = v.pos + Vec3::Y;
        let fire = PlayerInput {
            fire: true,
            slot: Some(1),
            ..aim_input(w, killer, target)
        };
        let step = step_with(w, ps, Some(fire));
        let died = step
            .iter()
            .any(|e| matches!(e, SimEvent::Killed { victim: d, .. } if *d == victim));
        ev.extend(step);
        if died {
            return ev;
        }
    }
    panic!("{killer} did not kill {victim}");
}

/// Player 0 (and its team) shoots every other side down: the last player or team standing.
fn play(mode: &str, n: usize, seed: u64) -> (u64, Vec<EntityId>, bool) {
    let (mut w, ps) = started(mode, n, seed);
    let mut ev = Vec::new();
    let foes: Vec<EntityId> = ps
        .iter()
        .copied()
        .filter(|&q| q != ps[0] && (team(&w, q).is_none() || team(&w, q) != team(&w, ps[0])))
        .collect();
    for f in foes {
        ev.extend(kill(&mut w, &ps, ps[0], f));
    }
    for _ in 0..60 {
        ev.extend(step_with(&mut w, &ps, None));
    }
    assert_eq!(w.game.as_ref().unwrap().phase, Phase::Ended, "{mode}");
    let (winners, tie) = ev
        .iter()
        .find_map(|e| match e {
            SimEvent::RoundEnded { winners, tie, .. } => Some((winners.clone(), *tie)),
            _ => None,
        })
        .expect("decided");
    (w.state_hash(), winners, tie)
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn both_city_modes_play_to_a_winner_deterministically() {
    for (mode, n, winners) in [
        ("City_ZoneWars_Custom", 5, vec![0]),
        // `TeamUtils.UpdateTeams` without ranks: 0 and the last joined (7) are a team.
        ("Teams_City_ZoneWars", 8, vec![0, 7]),
    ] {
        let (h1, w1, tie) = play(mode, n, 11);
        let (h2, ..) = play(mode, n, 11);
        assert_eq!(h1, h2, "{mode}: same inputs, same state");
        assert!(!tie, "{mode}");
        assert_eq!(w1, winners, "{mode}");
    }
}

/// CityMap's `MeshCollider`s are all `m_Convex` 1: the data holds each one's convex hull (datagen), closed and
/// convex, so a recess of the render mesh (`Building_House_08 #3`, 6.2 m deep) is solid as in Unity.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn citymap_mesh_colliders_are_their_convex_hulls() {
    let (w, _) = world_with_player("City_ZoneWars_Custom", 1);
    let meshes = &w.cfg.map.meshes;
    assert!(meshes.iter().filter(|m| m.convex).count() >= 60);
    for m in meshes.iter().filter(|m| m.convex) {
        let mut edges = std::collections::HashSet::new();
        for t in &m.triangles {
            for e in 0..3 {
                assert!(
                    edges.insert((t[e], t[(e + 1) % 3])),
                    "{}: an edge twice",
                    m.path
                );
            }
        }
        let size = m
            .vertices
            .iter()
            .fold(0.0f32, |s, v| s.max(v.distance(m.vertices[0])));
        let mid = m.vertices.iter().copied().sum::<Vec3>() / m.vertices.len() as f32;
        for t in &m.triangles {
            assert!(edges.contains(&(t[1], t[0])), "{}: open", m.path);
            let [a, b, c] = t.map(|i| m.vertices[i as usize]);
            let n = (b - a).cross(c - a);
            if n.length() < 1e-4 {
                continue; // a sliver
            }
            let n = n.normalize();
            assert!(n.dot(a - mid) > 0.0, "{}: a face looks inwards", m.path);
            for v in &m.vertices {
                assert!(
                    n.dot(*v - a) < 2e-3 * size.max(1.0),
                    "{}: not convex",
                    m.path
                );
            }
        }
    }
    // The house: from every side a shot at its middle stops on the hull, as on a solid block.
    let house = meshes
        .iter()
        .find(|m| m.path == "CityMap/Environment/Buildings/Building_House_08 #3")
        .unwrap();
    let mid = house.vertices.iter().copied().sum::<Vec3>() / house.vertices.len() as f32;
    for d in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z, Vec3::NEG_Y] {
        let from = mid - d * 40.0;
        let t = w.solid_ray(from, d, 40.0).expect("hits the house");
        assert!(t < 40.0 - 1.0, "{d}: {t}");
    }
}
