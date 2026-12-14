//! Golden values of data/original/player.ron and input_actions.ron (Task 01, docs/map/player.md).
use rusty1v1_data::curve::WrapMode;
use rusty1v1_data::input::{ActionKind, InputActionsFile};
use rusty1v1_data::io;
use rusty1v1_data::player::{Axis, PlayerFile};
use serde::{de::DeserializeOwned, Serialize};
use std::path::Path;

/// Loads `path` and asserts load -> save is byte-identical.
fn load<T: DeserializeOwned + Serialize>(path: &str) -> T {
    let text = std::fs::read_to_string(path).unwrap();
    let v: T = io::from_ron(&text, Path::new(path)).unwrap();
    assert_eq!(
        io::to_ron(&v).unwrap(),
        text,
        "{path}: round trip is not byte-identical"
    );
    v
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn player() {
    let p: PlayerFile = load(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/original/player.ron"
    ));
    p.validate().unwrap();

    // docs/map/player.md §0.5 / §3.2: standing 6.0, crouched 4.5, crawling 1.3 m/s.
    assert_eq!(p.movement.strafe_sprint_speed, 6.0);
    assert_eq!(p.movement.strafe_running_speed, 4.5);
    assert_eq!(p.movement.crawl_speed, 1.3);
    // docs/map/player.md §3.2: jump velocity 5.5 m/s held 0.2 s; extra gravity -10.
    assert_eq!(p.movement.jump_height, 5.5);
    assert_eq!(p.movement.jump_timer, 0.2);
    assert_eq!(p.movement.extra_gravity, -10.0);
    // docs/map/player.md §3.2: air control lerp 0.15, ground lerp 20*dt.
    assert_eq!(p.movement.air_control_power, 0.15);
    assert_eq!(p.movement.ground_velocity_lerp_rate, 20.0);
    // docs/map/player.md §0.4 / §3.1 / §14: fixed timestep 0.05 s, gravity -9.81.
    assert_eq!(p.time.fixed_delta_time, 0.05);
    assert_eq!(p.time.gravity_y, -9.81);
    // docs/map/player.md §3.1 / §14: capsule r 0.3 h 1.50, scale 0.95, mass 40; crawl capsule along Z.
    assert_eq!(p.body.capsule.radius, 0.3);
    assert_eq!(p.body.capsule.height, 1.5026411);
    assert_eq!(p.body.root_scale, 0.95);
    assert_eq!(p.body.mass, 40.0);
    assert_eq!(p.body.crawl_capsule.direction, Axis::Z);
    // docs/map/player.md §3.2 / docs/map/README.md §7: knockback loss of control 0.0005 s per unit force.
    assert_eq!(p.knockback.loss_of_control_mult, 0.0005);
    // docs/map/player.md §6.1 / §14: 100/100, bleed 5, revive 5 s at 1.32 m, min respawn 2 s.
    assert_eq!((p.health.max_health, p.health.max_armor), (100, 100));
    assert_eq!(p.health.downed_bleed_per_second, 5);
    assert_eq!(p.health.time_to_revive, 5.0);
    assert_eq!(p.health.revive_radius, 1.32);
    assert_eq!(p.health.min_respawn_time, 2.0);
    // docs/map/player.md §3.4: free up to 12.6 m, lethal at 22.5 m; curve 9 keys, 11 % at 0, 100 % at 1.
    assert_eq!(p.fall_damage.damage_distance, 12.6);
    assert_eq!(p.fall_damage.death_distance, 22.5);
    let fall = &p.fall_damage.curve;
    assert!((fall.evaluate(0.0) - 0.111).abs() < 1e-3);
    assert_eq!(fall.evaluate(1.0), 1.0);

    // docs/map/player.md §4: camera pivot 1.5 above the feet, crouch 1.0 (`_crouchHeight = Height - 0.5`)
    assert_eq!((p.aim.camera_height, p.aim.crouch_camera_drop), (1.5, 0.5));
    // The hit colliders (Task 20, `tools/scripts/player_hit_colliders.py`): 16 standing (the root capsule, legs,
    // crawl, 10 bone capsules, 2 feet, the head), 15 crouched and downed (no root capsule).
    let h = &p.hit;
    assert_eq!(
        h.stances().map(|(_, s)| s.colliders.len()),
        [16, 15, 15, 16, 16]
    );
    // `HeadCollider`: radius 16 x its scale 0.008105263 x the root's 0.95 = 0.1232 m; height 45 → the segment's
    // half length (22.5 - 16) x 0.0077 = 0.05 m. The only collider tagged `Head` that a shot can reach.
    let head = h.standing.colliders.iter().find(|c| c.head).unwrap();
    assert_eq!((head.name.as_str(), head.layer), ("HeadCollider", 21));
    assert!((head.radius - 16.0 * 0.008105263 * 0.95).abs() < 1e-5);
    assert!((head.a.distance(head.b) - 2.0 * 6.5 * 0.008105263 * 0.95).abs() < 1e-4);
    // The root capsule as the body's (radius 0.3 x 0.95, centre 0.6963 x 0.95), on layer Player.
    let root = &h.standing.colliders[0];
    assert_eq!((root.name.as_str(), root.layer), ("PolyPlayer", 8));
    assert!((root.radius - 0.285).abs() < 1e-5);
    assert!(((root.a.y + root.b.y) / 2.0 - 0.6963224 * 0.95).abs() < 1e-4);
    assert!(h.crouched.colliders.iter().all(|c| c.name != "PolyPlayer"));
    // `LegsCollider`: its object sits 0.164 lower and is 1.02875 times larger, so its bottom
    // (0.4121 - 0.4629) is level with the root capsule's (0.6963 - 0.7513) to 4 mm: crouching does not sink.
    let legs = &p.body.legs_capsule;
    assert!((legs.radius - 0.3 * 1.0287498).abs() < 1e-6);
    assert!((legs.center.y - (0.56 * 1.0287498 - 0.164)).abs() < 1e-6);
    let bottom = |c: &rusty1v1_data::player::Capsule| c.center.y - c.height / 2.0;
    assert!((bottom(legs) - bottom(&p.body.capsule)).abs() < 0.005);
    // The melee prefabs' bot box and the `MeleeSwingHit` event of `swing left.anim`.
    assert_eq!(p.aim.melee_bot_box_half, glam::Vec3::new(0.6, 0.3, 1.4));
    assert!((p.aim.melee_hit_time - 0.12990196).abs() < 1e-7);
    // docs/map/player.md §4: the camera rig of NormalMap.unity; `CameraManager`'s aim-ray children
    // (RayPose 0.5, ShootRay 1.65, ShootRayZoom 1.15 along the camera's forward axis).
    let c = &p.camera;
    assert_eq!(
        (c.fov_deg, c.distance, c.right_offset, c.near),
        (50.53402, 2.57, 0.2, 0.1)
    );
    assert_eq!(
        (
            c.build_ray_offset,
            c.shot_ray_offset,
            c.aimed_shot_ray_offset
        ),
        (0.5, 1.65, 1.15)
    );
    assert_eq!(
        (c.collision_margin, c.zoom_out_duration, c.aim_short_press),
        (0.1, 0.5, 0.25)
    );
    // PolyPlayer.prefab `MeleeHitOrigin` (Unity z -0.338: behind) and the pickaxe prefabs' box cast.
    assert_eq!(p.aim.melee_origin, glam::Vec3::new(0.0, 1.199, 0.338));
    assert_eq!(p.aim.melee_box_half, glam::Vec3::new(0.4, 0.3, 1.2));
    // the stand-in muzzle (inferred) stays inside the capsule's radius
    let m = p.aim.muzzle * p.body.root_scale;
    assert!(m.x.hypot(m.z) < p.body.capsule.radius * p.body.root_scale);
    // docs/map/player.md §3.4 (fall, 9 keys), §4 (look accel), §12 q5 (aim assist); key counts 9 / 13 / 3 from ignored/re/player/curves.json; all Clamp.
    let curves = [
        &p.fall_damage.curve,
        &p.look_acceleration.curve,
        &p.aim_assist.direction_assistance_curve,
    ];
    assert_eq!(curves.map(|c| c.keys.len()), [9, 13, 3]);
    assert!(curves
        .iter()
        .all(|c| c.pre_wrap == WrapMode::Clamp && c.post_wrap == WrapMode::Clamp));
    // docs/map/player.md §4: look acceleration delta factor 4, acceleration factor 1.
    assert_eq!(
        (
            p.look_acceleration.delta_factor,
            p.look_acceleration.acceleration_factor
        ),
        (4.0, 1.0)
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn input_actions() {
    let f: InputActionsFile = load(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/original/input_actions.ron"
    ));
    f.validate().unwrap();
    // docs/map/player.md §5: 49 Rewired actions.
    assert_eq!(f.actions.len(), 49);
    // docs/map/player.md §5: Jump is action 0, Space on keyboard, A on gamepad.
    let jump = &f.actions[0];
    assert_eq!(
        (jump.id, jump.name.as_str(), jump.kind),
        (0, "Jump", ActionKind::Button)
    );
    assert_eq!(jump.bindings.keyboard, ["Space{pos}"]);
    assert_eq!(jump.bindings.gamepad_default, ["A/Cross"]);
    // docs/map/player.md §5: Crouch 26 on Left Shift; Move X/Y 14/15 are axes on A/D and W/S.
    let by_id = |id| f.actions.iter().find(|a| a.id == id).unwrap();
    assert_eq!(
        (by_id(26).name.as_str(), by_id(26).bindings.keyboard.clone()),
        ("Crouch", vec!["LeftShift{pos}".to_owned()])
    );
    assert_eq!(by_id(14).kind, ActionKind::Axis);
    assert_eq!(by_id(14).bindings.keyboard, ["A{neg}", "D{pos}"]);
    assert_eq!(by_id(15).bindings.keyboard, ["W{pos}", "S{neg}"]);
}
