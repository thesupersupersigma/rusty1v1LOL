//! Geometry for the sim: oriented boxes (map colliders, build pieces), sphere contacts for the
//! character controller and ray casts for weapons and building. Pure f32, no engine.
use glam::{Quat, Vec3};

/// Oriented box: `center`, half extents along its own axes, rotation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Obb {
    pub center: Vec3,
    pub half: Vec3,
    pub rot: Quat,
}

impl Obb {
    pub fn new(center: Vec3, half: Vec3, rot: Quat) -> Self {
        Self { center, half, rot }
    }

    fn local(&self, p: Vec3) -> Vec3 {
        self.rot.inverse() * (p - self.center)
    }

    /// Closest point of the box to `p` (`p` itself when inside).
    pub fn closest_point(&self, p: Vec3) -> Vec3 {
        self.center + self.rot * self.local(p).clamp(-self.half, self.half)
    }

    /// Push-out normal and depth for a sphere overlapping the box, `None` when apart.
    /// A centre inside the box leaves along the face of least penetration.
    pub fn sphere_contact(&self, c: Vec3, r: f32) -> Option<(Vec3, f32)> {
        let l = self.local(c);
        let q = l.clamp(-self.half, self.half);
        let d = l - q;
        let d2 = d.length_squared();
        if d2 >= r * r {
            return None;
        }
        if d2 > 1e-12 {
            let dist = d2.sqrt();
            return Some((self.rot * (d / dist), r - dist));
        }
        let pen = self.half - l.abs();
        let axis = if pen.x <= pen.y && pen.x <= pen.z {
            0
        } else if pen.y <= pen.z {
            1
        } else {
            2
        };
        let mut n = Vec3::ZERO;
        n[axis] = if l[axis] < 0.0 { -1.0 } else { 1.0 };
        Some((self.rot * n, pen[axis] + r))
    }

    /// Entry distance of the ray `o + t d` (`d` unit) with `0 <= t <= max`. Like Unity's
    /// `Physics.Raycast`, a ray starting inside the box does not hit it.
    pub fn ray(&self, o: Vec3, d: Vec3, max: f32) -> Option<f32> {
        let inv = self.rot.inverse();
        let (lo, ld) = (inv * (o - self.center), inv * d);
        let (mut t0, mut t1) = (f32::NEG_INFINITY, f32::INFINITY);
        for i in 0..3 {
            if ld[i].abs() < 1e-9 {
                if lo[i].abs() > self.half[i] {
                    return None;
                }
            } else {
                let a = (-self.half[i] - lo[i]) / ld[i];
                let b = (self.half[i] - lo[i]) / ld[i];
                t0 = t0.max(a.min(b));
                t1 = t1.min(a.max(b));
            }
        }
        (t0 <= t1 && t0 >= 0.0 && t0 <= max).then_some(t0)
    }

    /// World-space bounding box (min, max).
    pub fn aabb(&self) -> (Vec3, Vec3) {
        let m = glam::Mat3::from_quat(self.rot);
        let e = Vec3::new(
            m.row(0).abs().dot(self.half),
            m.row(1).abs().dot(self.half),
            m.row(2).abs().dot(self.half),
        );
        (self.center - e, self.center + e)
    }
}

/// Entry distance of a ray into a sphere (`None` if it starts inside or misses).
pub fn ray_sphere(o: Vec3, d: Vec3, c: Vec3, r: f32, max: f32) -> Option<f32> {
    let m = o - c;
    let c2 = m.length_squared() - r * r;
    if c2 <= 0.0 {
        return None;
    }
    let b = m.dot(d);
    let disc = b * b - c2;
    if b > 0.0 || disc < 0.0 {
        return None;
    }
    let t = -b - disc.sqrt();
    (t <= max).then_some(t)
}

/// Entry distance of a ray into a capsule with segment `a`-`b` and radius `r`.
pub fn ray_capsule(o: Vec3, d: Vec3, a: Vec3, b: Vec3, r: f32, max: f32) -> Option<f32> {
    let axis = b - a;
    let len = axis.length();
    let u = axis / len;
    // Infinite cylinder, then clip to the segment; the caps are spheres.
    let (m, dd) = (o - a, d - u * d.dot(u));
    let mm = m - u * m.dot(u);
    let (qa, qb, qc) = (dd.dot(dd), 2.0 * dd.dot(mm), mm.dot(mm) - r * r);
    let mut best: Option<f32> = None;
    if qc > 0.0 && qa > 1e-12 {
        let disc = qb * qb - 4.0 * qa * qc;
        if disc >= 0.0 {
            let t = (-qb - disc.sqrt()) / (2.0 * qa);
            let s = (o + d * t - a).dot(u);
            if t >= 0.0 && t <= max && (0.0..=len).contains(&s) {
                best = Some(t);
            }
        }
    }
    for c in [a, b] {
        if let Some(t) = ray_sphere(o, d, c, r, max) {
            best = Some(best.map_or(t, |x| x.min(t)));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sphere_on_box_pushes_up() {
        let b = Obb::new(Vec3::ZERO, Vec3::new(1.0, 0.5, 1.0), Quat::IDENTITY);
        let (n, d) = b.sphere_contact(Vec3::new(0.0, 0.7, 0.0), 0.3).unwrap();
        assert!((n - Vec3::Y).length() < 1e-6 && (d - 0.1).abs() < 1e-6);
        assert!(b.sphere_contact(Vec3::new(0.0, 0.9, 0.0), 0.3).is_none());
        // centre inside: out through the nearest face
        let (n, _) = b.sphere_contact(Vec3::new(0.0, 0.4, 0.0), 0.3).unwrap();
        assert_eq!(n, Vec3::Y);
    }

    #[test]
    fn rays() {
        let b = Obb::new(Vec3::new(5.0, 0.0, 0.0), Vec3::splat(1.0), Quat::IDENTITY);
        assert_eq!(b.ray(Vec3::ZERO, Vec3::X, 100.0), Some(4.0));
        assert_eq!(b.ray(Vec3::ZERO, Vec3::X, 3.0), None);
        assert_eq!(b.ray(Vec3::ZERO, -Vec3::X, 100.0), None);
        assert_eq!(b.ray(Vec3::new(5.0, 0.0, 0.0), Vec3::X, 100.0), None);
        assert_eq!(
            ray_sphere(Vec3::ZERO, Vec3::X, Vec3::new(3.0, 0.0, 0.0), 1.0, 10.0),
            Some(2.0)
        );
        let t = ray_capsule(
            Vec3::ZERO,
            Vec3::X,
            Vec3::new(3.0, -1.0, 0.0),
            Vec3::new(3.0, 1.0, 0.0),
            0.5,
            10.0,
        );
        assert!((t.unwrap() - 2.5).abs() < 1e-5);
        // hits the top cap only
        let t = ray_capsule(
            Vec3::new(0.0, 1.3, 0.0),
            Vec3::X,
            Vec3::new(3.0, -1.0, 0.0),
            Vec3::new(3.0, 1.0, 0.0),
            0.5,
            10.0,
        );
        assert!((t.unwrap() - 2.6).abs() < 1e-5);
        let tilted = Obb::new(
            Vec3::ZERO,
            Vec3::new(1.0, 0.1, 1.0),
            Quat::from_rotation_z(0.3),
        );
        let (lo, hi) = tilted.aabb();
        assert!(lo.y < -0.1 && hi.y > 0.1);
    }
}
