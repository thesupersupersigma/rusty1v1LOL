//! Golden values of data/original/animator.ron: the PlayerAnimator layer masks recovered from the
//! build (`resources.assets` path_id 741, `m_LayerArray[*].data.m_BodyMask`; docs/port/character.md
//! §2 and "Animator masks").
use rusty1v1_data::animator::{
    AnimatorFile, BlendType, BodyPart::*, ConditionMode, LayerBlending, Motion, ParameterValue,
};
use rusty1v1_data::io;
use std::path::Path;

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn animator() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/original/animator.ron"
    );
    let text = std::fs::read_to_string(path).unwrap();
    let a: AnimatorFile = io::from_ron(&text, Path::new(path)).unwrap();
    assert_eq!(
        io::to_ron(&a).unwrap(),
        text,
        "round trip is not byte-identical"
    );
    a.validate().unwrap();

    // character.md §2: 6 layers, 81 states, 47 parameters.
    let names: Vec<_> = a.layers.iter().map(|l| l.name.as_str()).collect();
    let want = [
        "Base Layer",
        "UpperBody",
        "Abilities",
        "Shot",
        "PickaxeLayer",
        "FullBodyOverride",
    ];
    assert_eq!(names, want);
    assert_eq!(a.layers.iter().map(|l| l.states.len()).sum::<usize>(), 81);
    assert_eq!(a.parameters.len(), 47);
    let p = |n: &str| a.parameters.iter().find(|p| p.name == n).unwrap().value;
    assert_eq!(p("IsGrounded"), ParameterValue::Bool(true)); // character.md: `IsGrounded` bool (1)

    // UpperBody: weapon poses on head, arms and hands; the legs (and spine) keep the base layer.
    let upper = a.layer("UpperBody").unwrap();
    assert_eq!(upper.blending, LayerBlending::Override);
    assert_eq!(
        upper.body_mask,
        [
            Head,
            LeftArm,
            RightArm,
            LeftFingers,
            RightFingers,
            LeftHandIK,
            RightHandIK
        ]
    );
    for l in ["UpperBody", "Shot", "PickaxeLayer"] {
        let m = &a.layer(l).unwrap().body_mask;
        assert!(
            !m.contains(&LeftLeg) && !m.contains(&RightLeg),
            "{l} must exclude the legs"
        );
    }
    // Shot is the one additive layer; Shot and PickaxeLayer share a mask with the spine in it.
    assert_eq!(a.layer("Shot").unwrap().blending, LayerBlending::Additive);
    assert_eq!(
        a.layer("Shot").unwrap().body_mask,
        [
            Root,
            Body,
            Head,
            LeftArm,
            RightArm,
            LeftFingers,
            RightFingers
        ]
    );
    assert_eq!(
        a.layer("PickaxeLayer").unwrap().body_mask,
        a.layer("Shot").unwrap().body_mask
    );
    // Base Layer, Abilities and FullBodyOverride have no mask; no layer has a transform mask.
    for l in ["Base Layer", "Abilities", "FullBodyOverride"] {
        assert_eq!(a.layer(l).unwrap().body_mask.len(), 13, "{l}");
    }
    assert!(a.layers.iter().all(|l| l.skeleton_mask.is_empty()));

    // The state graph (character.md §2 "Layers, states and transitions"): 135 state transitions
    // (`AnimatorStateTransition`); the 5 entry/exit transitions are folded into their targets.
    let transitions: usize = a
        .layers
        .iter()
        .map(|l| {
            l.machine.any_state.len()
                + l.machine
                    .states
                    .iter()
                    .map(|s| s.transitions.len())
                    .sum::<usize>()
        })
        .sum();
    assert_eq!(transitions, 135);
    let base = &a.layer("Base Layer").unwrap().machine;
    assert_eq!(base.default_state, "Locomotion/Free Movement");
    // Free Movement: 1D(InputVertical) idle 0, walk 0.5, run 1, sprint 1.5.
    let Some(Motion::BlendTree(free)) = &base.state("Locomotion/Free Movement").unwrap().motion
    else {
        panic!("Free Movement is a blend tree")
    };
    assert_eq!(
        (free.blend_type, free.parameter.as_str()),
        (BlendType::Simple1D, "InputVertical")
    );
    let t: Vec<_> = free.children.iter().map(|c| c.threshold).collect();
    assert_eq!(t, [0.0, 0.5, 1.0, 1.5]);
    assert_eq!(
        free.children[3].motion,
        Motion::Clip("SprintUnarmed".into())
    );
    // Landing leaves Airborne for Locomotion's entry: Strafing Movement if IsStrafing and not
    // crouching, else the default Free Movement [exit 0.2, 0.25 s].
    let land = &base.state("Airborne/Landing/LandLow").unwrap().transitions[0];
    assert_eq!((land.exit_time, land.duration), (Some(0.2), 0.25));
    assert_eq!(land.to.len(), 2);
    assert_eq!(land.to[0].state, "Locomotion/Strafing Movement");
    assert_eq!(land.to[0].conditions[1].mode, ConditionMode::IfNot);
    assert_eq!(land.to[1].state, "Locomotion/Free Movement");
    // Pickaxe swings alternate on the trigger.
    let pick = &a.layer("PickaxeLayer").unwrap().machine;
    let left = pick.state("SwingLeft").unwrap();
    assert_eq!(left.motion, Some(Motion::Clip("swing left".into())));
    assert!(
        left.transitions
            .iter()
            .any(|t| t.to[0].state == "SwingRight"
                && t.conditions[0].parameter == "PickaxeHitTrigger")
    );
}

/// `PlayerIK` on `PolyPlayer.prefab` and the weapon grips of the five weapon models
/// (docs/port/character.md "Aim IK" and "Weapon grips").
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn ik_and_grips() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/original/animator.ron"
    );
    let a: AnimatorFile =
        io::from_ron(&std::fs::read_to_string(path).unwrap(), Path::new(path)).unwrap();
    // The prefab overrides the script's 60 degrees with 90 and its lerp speed 10 with 12.
    let ik = &a.ik;
    assert_eq!(
        (
            ik.aim_position_lerp_speed,
            ik.max_aim_angle,
            ik.smooth_arm_ik_rotation,
            ik.smooth_arm_align_weight,
            ik.rotate_weapon_by_animation_speed
        ),
        (12.0, 90.0, 30.0, 4.0, 10.0)
    );
    let prefabs: Vec<_> = a.grips.iter().map(|g| g.prefab.as_str()).collect();
    assert_eq!(
        prefabs,
        ["ARPoly", "ShotgunPoly", "Sniper", "9mmPistol", "Pickaxe_0"]
    );
    let grip = |p: &str| a.grips.iter().find(|g| g.prefab == p).unwrap();
    // A gun sits at the hand's origin; the pickaxe by its LHand (Unity (-0.021, -0.364, 0.101), Z mirrored).
    assert_eq!(grip("ARPoly").in_hand.position, [0.0; 3]);
    assert_eq!(grip("Pickaxe_0").in_hand.position, [-0.021, -0.364, -0.101]);
    // The rifle's barrel: AimReference at (0.1007, 0.0735, -0.3454) in Unity.
    assert_eq!(
        grip("ARPoly").aim_reference.position,
        [0.1007, 0.0735, 0.3454]
    );
}
