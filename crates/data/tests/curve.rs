//! `Curve::evaluate` vs the independent Python reference (tools/scripts/curve_samples.py).
use rusty1v1_data::curve::{Curve, Keyframe, WrapMode};
use rusty1v1_data::io;
use rusty1v1_data::player::PlayerFile;
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
struct Sample {
    curve: String,
    t: f32,
    value: f64,
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn matches_python_reference() {
    let p: PlayerFile = io::load(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/original/player.ron"
    )))
    .unwrap();
    let samples: Vec<Sample> = io::load(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/curve_samples.ron"
    )))
    .unwrap();
    let mut per_curve = [0; 3];
    for s in &samples {
        let (i, c) = match s.curve.as_str() {
            "PlayerHealth._fallDamageCurve" => (0, &p.fall_damage.curve),
            "LookAccelerationSettings._animationCurve" => (1, &p.look_acceleration.curve),
            "LegacyMagneticAimAssist._aimDirectionAssistanceCurve" => {
                (2, &p.aim_assist.direction_assistance_curve)
            }
            other => panic!("unknown curve {other}"),
        };
        per_curve[i] += 1;
        let got = f64::from(c.evaluate(s.t));
        assert!(
            (got - s.value).abs() < 1e-5,
            "{} at {}: rust {got} python {}",
            s.curve,
            s.t,
            s.value
        );
    }
    assert!(
        per_curve.iter().all(|&n| n >= 5),
        "samples per curve: {per_curve:?}"
    );
}

fn key(time: f32, value: f32, slope: f32) -> Keyframe {
    Keyframe {
        time,
        value,
        in_tangent: slope,
        out_tangent: slope,
        in_weight: 0.0,
        out_weight: 0.0,
        weighted_mode: 0,
        tangent_mode: 0,
    }
}

#[test]
fn edge_cases() {
    let curve = |keys| Curve {
        keys,
        pre_wrap: WrapMode::Clamp,
        post_wrap: WrapMode::Clamp,
    };
    assert_eq!(curve(vec![]).evaluate(3.0), 0.0);
    assert_eq!(curve(vec![key(1.0, 7.0, 2.0)]).evaluate(-5.0), 7.0);
    assert_eq!(curve(vec![key(1.0, 7.0, 2.0)]).evaluate(5.0), 7.0);
    // Infinite (constant) tangent steps: holds the left key's value inside the segment.
    let step = curve(vec![key(0.0, 1.0, f32::INFINITY), key(1.0, 3.0, 0.0)]);
    assert_eq!(step.evaluate(0.9), 1.0);
    assert_eq!(step.evaluate(1.0), 3.0);
    // Linear tangents reproduce a straight line.
    assert!((curve(vec![key(0.0, 0.0, 2.0), key(2.0, 4.0, 2.0)]).evaluate(0.5) - 1.0).abs() < 1e-6);
}

#[test]
fn validate_rejects_unsupported() {
    let mut c = Curve {
        keys: vec![key(0.0, 0.0, 1.0), key(1.0, 1.0, 1.0)],
        pre_wrap: WrapMode::Clamp,
        post_wrap: WrapMode::Clamp,
    };
    c.validate().unwrap();
    c.post_wrap = WrapMode::Loop;
    assert!(c.validate().is_err());
    c.post_wrap = WrapMode::Clamp;
    c.keys[1].weighted_mode = 3;
    assert!(c.validate().is_err());
    c.keys[1].weighted_mode = 0;
    c.keys[1].time = 0.0;
    assert!(c.validate().is_err());
}
