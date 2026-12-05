//! Golden values of data/original/animator.ron: the PlayerAnimator layer masks recovered from the
//! build (`resources.assets` path_id 741, `m_LayerArray[*].data.m_BodyMask`; docs/port/character.md
//! §2 and "Animator masks").
use rusty1v1_data::animator::{AnimatorFile, BodyPart::*, LayerBlending, ParameterValue};
use rusty1v1_data::io;
use std::path::Path;

#[test]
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
}
