//! Unity (left-handed, Y-up, +Z forward) -> Bevy (right-handed, Y-up, -Z forward).
//!
//! Rule (see `docs/port/coordinates.md`): mirror Z, i.e. `S = diag(1, 1, -1)`.
//! Position `p_b = S p_u`; rotation `R_b = S R_u S`, which for a quaternion
//! `(x, y, z, w)` is `(-x, -y, z, w)`; scale is unchanged. A Unity object's
//! forward (+Z local) then becomes Bevy's `Transform::forward()` (-Z local).

use glam::{EulerRot, Quat, Vec3};

/// Unity world/local position -> Bevy. `+ 0.0` keeps a mirrored zero as `0.0`, not `-0.0`, in RON.
pub fn pos(p: Vec3) -> Vec3 {
    Vec3::new(p.x, p.y, -p.z + 0.0)
}

/// Unity rotation -> Bevy (same `-0.0` cleanup as [`pos`]).
pub fn rot(q: Quat) -> Quat {
    Quat::from_xyzw(-q.x + 0.0, -q.y + 0.0, q.z, q.w)
}

/// Unity Inspector Euler angles (degrees) -> Unity quaternion (still Unity space).
/// Unity applies Z, then X, then Y (extrinsic), i.e. `q = qy * qx * qz`.
pub fn unity_euler_deg(e: Vec3) -> Quat {
    Quat::from_euler(
        EulerRot::YXZ,
        e.y.to_radians(),
        e.x.to_radians(),
        e.z.to_radians(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-5
    }

    #[test]
    fn yaw_flips_sign() {
        // Unity yaw +90 turns +Z towards +X; in Bevy the same facing is yaw -90.
        let u = unity_euler_deg(Vec3::new(0.0, 90.0, 0.0));
        assert!(close(u * Vec3::Z, Vec3::X));
        let b = rot(u);
        assert!(close(b * Vec3::NEG_Z, pos(u * Vec3::Z)));
        let expect = Quat::from_rotation_y(-90f32.to_radians());
        for v in [Vec3::X, Vec3::Y, Vec3::Z] {
            assert!(close(b * v, expect * v));
        }
    }

    #[test]
    fn rotation_commutes_with_mirror() {
        // For any rotation and vector: S (R_u v) == R_b (S v).
        let u = unity_euler_deg(Vec3::new(30.0, -70.0, 15.0));
        let v = Vec3::new(1.0, 2.0, 3.0);
        assert!(close(pos(u * v), rot(u) * pos(v)));
    }

    #[test]
    fn mirrored_zero_is_positive() {
        assert!(pos(Vec3::ZERO).z.is_sign_positive());
        assert!(rot(Quat::IDENTITY).x.is_sign_positive());
    }

    #[test]
    fn euler_order_is_zxy() {
        // Unity: Euler(90, 90, 0) maps local +Z (forward) to world -Y? x=90 pitches +Z down to -Y,
        // then y=90 leaves -Y unchanged; local +X goes to world -Z after y=90.
        let u = unity_euler_deg(Vec3::new(90.0, 90.0, 0.0));
        assert!(close(u * Vec3::Z, Vec3::NEG_Y));
        assert!(close(u * Vec3::X, Vec3::NEG_Z));
    }
}
