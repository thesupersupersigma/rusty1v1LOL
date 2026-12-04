//! Unity `AnimationCurve`: keyframes with Hermite tangents, evaluated like Unity.
//!
//! Source: the serialized `m_Curve` / `m_PreInfinity` / `m_PostInfinity` of each curve
//! (`ignored/re/player/curves.json` + the original YAML; see `docs/map/player.md` §3.4, §4).
//! Supported because it occurs in the data: non-weighted keys and Clamp wrapping.
//! Weighted keys and Loop/PingPong wrapping are rejected by [`Curve::validate`].
use crate::error::{ensure, ensure_finite};
use crate::DataError;
use serde::{Deserialize, Serialize};

/// One Unity `Keyframe` (serializedVersion 3).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    /// `Keyframe.time`.
    pub time: f32,
    /// `Keyframe.value`.
    pub value: f32,
    /// `Keyframe.inSlope` (dvalue/dtime arriving at the key). +-inf = constant (step) tangent.
    pub in_tangent: f32,
    /// `Keyframe.outSlope` (dvalue/dtime leaving the key). +-inf = constant (step) tangent.
    pub out_tangent: f32,
    /// `Keyframe.inWeight`; only used when `weighted_mode` is In/Both.
    pub in_weight: f32,
    /// `Keyframe.outWeight`; only used when `weighted_mode` is Out/Both.
    pub out_weight: f32,
    /// `Keyframe.weightedMode` raw int (Unity `WeightedMode`: 0 None, 1 In, 2 Out, 3 Both).
    /// Only 0 occurs in the data, so only 0 is accepted.
    pub weighted_mode: i32,
    /// `Keyframe.tangentMode` raw int (editor-only tangent flags; does not affect evaluation).
    pub tangent_mode: i32,
}

/// Serialized `AnimationCurve.m_PreInfinity` / `m_PostInfinity` (Unity's internal
/// enum, not the public `WrapMode`): 0 PingPong, 1 Loop (repeat), 2 Clamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WrapMode {
    PingPong,
    Loop,
    Clamp,
    Unknown(i32),
}

impl From<i32> for WrapMode {
    fn from(v: i32) -> Self {
        match v {
            0 => Self::PingPong,
            1 => Self::Loop,
            2 => Self::Clamp,
            v => Self::Unknown(v),
        }
    }
}

/// A Unity `AnimationCurve`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Curve {
    /// `m_Curve`, in source order (strictly increasing `time`).
    pub keys: Vec<Keyframe>,
    /// `m_PreInfinity`: behaviour before the first key.
    pub pre_wrap: WrapMode,
    /// `m_PostInfinity`: behaviour after the last key.
    pub post_wrap: WrapMode,
}

impl Curve {
    /// Value at `t`, following Unity: empty curve -> 0, one key -> its value,
    /// outside the key range -> clamped to the end key (Clamp), else cubic Hermite
    /// between the two surrounding keys with tangents scaled by the segment length.
    pub fn evaluate(&self, t: f32) -> f32 {
        let (Some(first), Some(last)) = (self.keys.first(), self.keys.last()) else {
            return 0.0;
        };
        if t <= first.time {
            return first.value;
        }
        if t >= last.time {
            return last.value;
        }
        let i = self.keys.partition_point(|k| k.time <= t);
        let (a, b) = (&self.keys[i - 1], &self.keys[i]);
        // (inferred) Unity steps when either tangent of the segment is infinite; no key in the data has one.
        if !a.out_tangent.is_finite() || !b.in_tangent.is_finite() {
            return a.value;
        }
        // f64 inside so the result is within half an f32 ulp of the exact Hermite value.
        let dt = f64::from(b.time) - f64::from(a.time);
        let s = (f64::from(t) - f64::from(a.time)) / dt;
        let (s2, s3) = (s * s, s * s * s);
        let m0 = f64::from(a.out_tangent) * dt;
        let m1 = f64::from(b.in_tangent) * dt;
        let v = (2.0 * s3 - 3.0 * s2 + 1.0) * f64::from(a.value)
            + (s3 - 2.0 * s2 + s) * m0
            + (s3 - s2) * m1
            + (-2.0 * s3 + 3.0 * s2) * f64::from(b.value);
        v as f32
    }

    /// Finite times/values/weights, NaN-free tangents, strictly increasing times,
    /// no weighted keys, Clamp wrapping only (the only cases `evaluate` implements).
    pub fn validate(&self) -> Result<(), DataError> {
        for (i, k) in self.keys.iter().enumerate() {
            for (name, v) in [
                ("time", k.time),
                ("value", k.value),
                ("in_weight", k.in_weight),
                ("out_weight", k.out_weight),
            ] {
                ensure_finite(v, || format!("curve key {i} {name}"))?;
            }
            ensure(!k.in_tangent.is_nan() && !k.out_tangent.is_nan(), || {
                format!("curve key {i}: NaN tangent")
            })?;
            ensure(k.weighted_mode == 0, || {
                format!(
                    "curve key {i}: weighted_mode {} (weighted keys are not supported)",
                    k.weighted_mode
                )
            })?;
        }
        for (i, w) in self.keys.windows(2).enumerate() {
            ensure(w[0].time < w[1].time, || {
                format!(
                    "curve key {}: time {} not after {}",
                    i + 1,
                    w[1].time,
                    w[0].time
                )
            })?;
        }
        for (name, w) in [("pre_wrap", self.pre_wrap), ("post_wrap", self.post_wrap)] {
            ensure(w == WrapMode::Clamp, || {
                format!("curve {name} {w:?}: only Clamp is supported")
            })?;
        }
        Ok(())
    }
}
