//! Geometry for the sim: oriented boxes and triangle meshes (map colliders, build pieces), sphere
//! contacts for the character controller, ray casts and box overlaps. Pure f32, no engine.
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

    /// Does the capsule `a`-`b` of radius `r` reach into the box? (The distance along the segment is convex.)
    pub fn touches_capsule(&self, a: Vec3, b: Vec3, r: f32) -> bool {
        let dist = |t: f32| {
            let p = a.lerp(b, t);
            p.distance(self.closest_point(p))
        };
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..40 {
            let (m1, m2) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
            if dist(m1) < dist(m2) {
                hi = m2;
            } else {
                lo = m1;
            }
        }
        dist((lo + hi) / 2.0).min(dist(0.0)).min(dist(1.0)) <= r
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

/// The triangles of a collision mesh in world space, front faces counter-clockwise (closed or
/// nearly so).
#[derive(Debug, Clone, PartialEq)]
pub struct TriMesh {
    tris: Vec<[Vec3; 3]>,
    aabb: (Vec3, Vec3),
}

/// Closest point of triangle `t` to `p`, and whether it is inside the face (not on an edge or
/// corner). Ericson, Real-Time Collision Detection §5.1.5.
fn closest_on_triangle(p: Vec3, [a, b, c]: [Vec3; 3]) -> (Vec3, bool) {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, false);
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (b, false);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return (a + ab * (d1 / (d1 - d3)), false);
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (c, false);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return (a + ac * (d2 / (d2 - d6)), false);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return (b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6))), false);
    }
    let den = 1.0 / (va + vb + vc);
    (a + ab * (vb * den) + ac * (vc * den), true)
}

fn normal([a, b, c]: [Vec3; 3]) -> Vec3 {
    (b - a).cross(c - a).normalize_or_zero()
}

impl TriMesh {
    pub fn new(tris: Vec<[Vec3; 3]>) -> Self {
        let aabb = tris
            .iter()
            .flatten()
            .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), &v| {
                (lo.min(v), hi.max(v))
            });
        Self { tris, aabb }
    }

    pub fn triangles(&self) -> &[[Vec3; 3]] {
        &self.tris
    }

    /// Nearest triangle to `p`: (distance, closest point, in the face, triangle).
    fn nearest(&self, p: Vec3) -> Option<(f32, Vec3, bool, [Vec3; 3])> {
        self.tris
            .iter()
            .map(|&t| {
                let (q, face) = closest_on_triangle(p, t);
                (p.distance(q), q, face, t)
            })
            // on a tie a face beats an edge
            .min_by(|x, y| x.0.total_cmp(&y.0).then(y.2.cmp(&x.2)))
    }

    /// Push-out of a sphere from the nearest triangle. A centre within `r` behind a face it is
    /// nearest to is inside the solid and leaves through that face.
    pub fn sphere_contact(&self, c: Vec3, r: f32) -> Option<(Vec3, f32)> {
        if !aabb_near(self.aabb, c, r) {
            return None;
        }
        let (dist, q, face, t) = self.nearest(c)?;
        if dist >= r {
            return None;
        }
        let n = normal(t);
        if face && (c - q).dot(n) < 0.0 {
            Some((n, r + dist))
        } else if dist > 1e-6 {
            Some(((c - q) / dist, r - dist))
        } else {
            Some((n, r))
        }
    }

    /// First front face hit by `o + t d` with `0 <= t <= max`. Like Unity's mesh colliders,
    /// back faces are not hit.
    pub fn ray(&self, o: Vec3, d: Vec3, max: f32) -> Option<f32> {
        self.tris
            .iter()
            .filter_map(|&[a, b, c]| {
                let (e1, e2) = (b - a, c - a);
                let p = d.cross(e2);
                let det = e1.dot(p);
                if det < 1e-9 {
                    return None; // back face or edge-on
                }
                let s = o - a;
                let u = s.dot(p) / det;
                let q = s.cross(e1);
                let v = d.dot(q) / det;
                let t = e2.dot(q) / det;
                let slack = 1e-5;
                (u >= -slack && v >= -slack && u + v <= 1.0 + slack && t >= 0.0 && t <= max)
                    .then_some(t)
            })
            .min_by(f32::total_cmp)
    }
}

fn aabb_near((lo, hi): (Vec3, Vec3), p: Vec3, r: f32) -> bool {
    p.cmpge(lo - r).all() && p.cmple(hi + r).all()
}

/// Whether the ray `o + t d`, `0 <= t <= max`, passes the box `lo`..`hi` (a cheap pre-check;
/// unlike a collider, starting inside counts).
pub fn ray_near(o: Vec3, d: Vec3, max: f32, (lo, hi): (Vec3, Vec3)) -> bool {
    let (mut t0, mut t1) = (0.0f32, max);
    for i in 0..3 {
        if d[i].abs() < 1e-9 {
            if o[i] < lo[i] - 1e-3 || o[i] > hi[i] + 1e-3 {
                return false;
            }
        } else {
            let (a, b) = ((lo[i] - 1e-3 - o[i]) / d[i], (hi[i] + 1e-3 - o[i]) / d[i]);
            t0 = t0.max(a.min(b));
            t1 = t1.min(a.max(b));
        }
    }
    t0 <= t1
}

/// Whether the box `lo`..`hi` comes within `r` of `c`, with room for the solids' own tests: a ray's hit on a
/// mesh may lie up to 1e-5 of a triangle's size outside it ([`TriMesh::ray`]'s slack), and rounding. A
/// pre-check that never drops a solid a ray from `c` no longer than `r` can hit, or a sphere at `c` of radius `r` touch.
pub fn box_near((lo, hi): (Vec3, Vec3), c: Vec3, r: f32) -> bool {
    // The sum of the sides is at least the diagonal, without a square root.
    let size = hi - lo;
    let reach = r + 1e-3 + 1e-4 * (size.x + size.y + size.z) + 1e-5 * r;
    c.max(lo).min(hi).distance_squared(c) <= reach * reach
}

/// [`ray_near`] for a solid, its box grown as in [`box_near`]: never drops a solid the ray hits.
pub fn ray_may_hit(o: Vec3, d: Vec3, max: f32, s: &Solid) -> bool {
    let (lo, hi) = s.aabb();
    let size = hi - lo;
    let m = Vec3::splat(1e-4 * (size.x + size.y + size.z) + 1e-5 * max);
    ray_near(o, d, max, (lo - m, hi + m))
}

/// Separating axis test of two convex point sets.
fn separated(a: &[Vec3], b: &[Vec3], axes: impl IntoIterator<Item = Vec3>) -> bool {
    let span = |points: &[Vec3], n: Vec3| {
        points.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| {
            let d = p.dot(n);
            (lo.min(d), hi.max(d))
        })
    };
    axes.into_iter()
        .filter(|n| n.length_squared() > 1e-10)
        .any(|n| {
            let (x, y) = (span(a, n), span(b, n));
            x.1 < y.0 || y.1 < x.0
        })
}

fn corners(center: Vec3, half: Vec3, rot: Quat) -> [Vec3; 8] {
    std::array::from_fn(|i| {
        let s = |bit: usize| if i >> bit & 1 == 1 { 1.0 } else { -1.0 };
        center + rot * (half * Vec3::new(s(0), s(1), s(2)))
    })
}

/// A solid collider.
#[derive(Debug, Clone, PartialEq)]
pub enum Solid {
    Box(Obb),
    Mesh(TriMesh),
    /// A map `CapsuleCollider` / `SphereCollider`: segment `a`-`b`, radius `r` (Task 12).
    Capsule {
        a: Vec3,
        b: Vec3,
        r: f32,
    },
}

/// The point of segment `a`-`b` nearest to `p`.
pub fn closest_on_segment(p: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 < 1e-12 {
        return a;
    }
    a + ab * ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
}

impl Solid {
    pub fn aabb(&self) -> (Vec3, Vec3) {
        match self {
            Self::Box(b) => b.aabb(),
            Self::Mesh(m) => m.aabb,
            Self::Capsule { a, b, r } => (a.min(*b) - Vec3::splat(*r), a.max(*b) + Vec3::splat(*r)),
        }
    }

    pub fn ray(&self, o: Vec3, d: Vec3, max: f32) -> Option<f32> {
        match self {
            Self::Box(b) => b.ray(o, d, max),
            Self::Mesh(m) => m.ray(o, d, max),
            Self::Capsule { a, b, r } => ray_capsule(o, d, *a, *b, *r, max),
        }
    }

    pub fn sphere_contact(&self, c: Vec3, r: f32) -> Option<(Vec3, f32)> {
        match self {
            Self::Box(b) => b.sphere_contact(c, r),
            Self::Mesh(m) => m.sphere_contact(c, r),
            Self::Capsule { a, b, r: cr } => {
                let q = closest_on_segment(c, *a, *b);
                let d = c - q;
                let (dist, reach) = (d.length(), r + cr);
                (dist < reach).then(|| {
                    let n = if dist > 1e-6 { d / dist } else { Vec3::Y };
                    (n, reach - dist)
                })
            }
        }
    }

    /// The parts of this solid that can be ground under a sphere at `c`: those whose nearest
    /// surface lies below it on a slope of at most `acos(walkable)`. A box is taken whole, a
    /// mesh face by face (so a rim beside a floor does not hide the floor).
    pub fn ground_parts(&self, c: Vec3, walkable: f32, out: &mut Vec<Solid>) {
        let below = |q: Vec3| (c - q).normalize_or_zero().y >= walkable;
        match self {
            Self::Box(b) => {
                if below(b.closest_point(c)) {
                    out.push(Self::Box(*b));
                }
            }
            Self::Mesh(m) => {
                let faces: Vec<_> = m
                    .tris
                    .iter()
                    .copied()
                    .filter(|&t| normal(t).y >= walkable && below(closest_on_triangle(c, t).0))
                    .collect();
                if !faces.is_empty() {
                    out.push(Self::Mesh(TriMesh::new(faces)));
                }
            }
            Self::Capsule { a, b, .. } => {
                if below(closest_on_segment(c, *a, *b)) {
                    out.push(self.clone());
                }
            }
        }
    }

    /// Does the solid touch the oriented box? (`Physics.OverlapBox`, a step of `Physics.BoxCast`: the melee
    /// casts, Task 20.) Separating axes for boxes and triangles, the exact distance for a capsule.
    pub fn overlaps_obb(&self, o: &Obb) -> bool {
        let ((lo, hi), (blo, bhi)) = (self.aabb(), o.aabb());
        if !(lo.cmple(bhi).all() && hi.cmpge(blo).all()) {
            return false;
        }
        let a = corners(o.center, o.half, o.rot);
        let axes = [Vec3::X, Vec3::Y, Vec3::Z].map(|n| o.rot * n);
        match self {
            Self::Box(b) => {
                let own = [Vec3::X, Vec3::Y, Vec3::Z].map(|n| b.rot * n);
                let crosses = axes.into_iter().flat_map(move |u| own.map(|v| u.cross(v)));
                !separated(
                    &a,
                    &corners(b.center, b.half, b.rot),
                    axes.into_iter().chain(own).chain(crosses),
                )
            }
            Self::Mesh(m) => m.tris.iter().any(|&t| {
                let edges = [t[1] - t[0], t[2] - t[1], t[0] - t[2]];
                let crosses = axes
                    .into_iter()
                    .flat_map(move |u| edges.map(|e| u.cross(e)));
                !separated(&a, &t, axes.into_iter().chain([normal(t)]).chain(crosses))
            }),
            Self::Capsule { a: p, b: q, r } => o.touches_capsule(*p, *q, *r),
        }
    }

    /// The solid's point nearest to `p` (a capsule's: on its surface).
    pub fn closest_point(&self, p: Vec3) -> Vec3 {
        match self {
            Self::Box(b) => b.closest_point(p),
            Self::Mesh(m) => m.nearest(p).map_or(p, |n| n.1),
            Self::Capsule { a, b, r } => {
                let q = closest_on_segment(p, *a, *b);
                q + (p - q).normalize_or_zero() * *r
            }
        }
    }

    /// Does the solid touch the axis-aligned box? (`Physics.OverlapBox`.)
    pub fn overlaps_aabb(&self, center: Vec3, half: Vec3) -> bool {
        let (lo, hi) = self.aabb();
        if !(lo.cmple(center + half).all() && hi.cmpge(center - half).all()) {
            return false;
        }
        let a = corners(center, half, Quat::IDENTITY);
        let world = [Vec3::X, Vec3::Y, Vec3::Z];
        match self {
            Self::Box(b) => {
                let own = world.map(|n| b.rot * n);
                let crosses = world.into_iter().flat_map(move |u| own.map(|v| u.cross(v)));
                !separated(
                    &a,
                    &corners(b.center, b.half, b.rot),
                    world.into_iter().chain(own).chain(crosses),
                )
            }
            Self::Mesh(m) => m.tris.iter().any(|&t| {
                let edges = [t[1] - t[0], t[2] - t[1], t[0] - t[2]];
                let crosses = world
                    .into_iter()
                    .flat_map(move |u| edges.map(|e| u.cross(e)));
                !separated(&a, &t, world.into_iter().chain([normal(t)]).chain(crosses))
            }),
            Self::Capsule { a: p, b: q, r } => {
                // The segment's nearest point to the box, then a sphere test (close enough for builds).
                let near = closest_on_segment(center, *p, *q);
                let k = near.clamp(center - half, center + half);
                k.distance_squared(near) <= r * r
            }
        }
    }
}

/// The map's colliders a player collides with that `keep` (path, scene build) takes, each with the scene
/// build it belongs to: not triggers, on a layer the `OurPlayer` layer collides with (the local player's
/// layer, whose controller moves it in the original). Boxes (the ground first), then meshes (a convex one is
/// already its hull in the data), then capsules, each in the map's order.
pub fn map_solids(
    map: &rusty1v1_data::map::MapLayout,
    keep: impl Fn(&str, Option<u32>) -> bool,
) -> Vec<(Option<u32>, Solid)> {
    let player = map.layers.iter().find(|l| l.name == "OurPlayer");
    let solid = |layer: &str, trigger: bool| {
        !trigger && player.is_none_or(|p| p.collides_with.iter().any(|l| l == layer))
    };
    let boxes = map
        .ground
        .iter()
        .map(|g| &g.collider)
        .chain(&map.colliders)
        .filter(|b| solid(&b.layer, b.is_trigger) && keep(&b.path, b.build))
        .map(|b| {
            (
                b.build,
                Solid::Box(Obb::new(b.center, b.half_extents, b.rotation)),
            )
        });
    let meshes = map
        .meshes
        .iter()
        .filter(|m| solid(&m.layer, m.is_trigger) && keep(&m.path, m.build))
        .map(|m| {
            let v = |i: u32| m.vertices[i as usize];
            let tris = m.triangles.iter().map(|t| t.map(v)).collect();
            (m.build, Solid::Mesh(TriMesh::new(tris)))
        });
    let capsules = map
        .capsules
        .iter()
        .filter(|c| solid(&c.layer, c.is_trigger) && keep(&c.path, c.build))
        .map(|c| {
            let (a, b, r) = (c.a, c.b, c.radius);
            (c.build, Solid::Capsule { a, b, r })
        });
    boxes.chain(meshes).chain(capsules).collect()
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
    if len < 1e-6 {
        return ray_sphere(o, d, a, r, max);
    }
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
    fn mesh_contacts_rays_and_overlaps() {
        // a unit square floor facing up, as two triangles
        let (a, b, c, d) = (
            Vec3::new(-1.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, -1.0),
            Vec3::new(-1.0, 0.0, -1.0),
        );
        let m = TriMesh::new(vec![[a, b, c], [a, c, d]]);
        let (n, depth) = m.sphere_contact(Vec3::new(0.2, 0.2, 0.0), 0.3).unwrap();
        assert!(n.abs_diff_eq(Vec3::Y, 1e-6) && (depth - 0.1).abs() < 1e-6);
        // a centre just behind a face leaves through it
        let (n, depth) = m.sphere_contact(Vec3::new(0.5, -0.05, 0.3), 0.3).unwrap();
        assert!(n.abs_diff_eq(Vec3::Y, 1e-6) && (depth - 0.35).abs() < 1e-6);
        assert!(m.sphere_contact(Vec3::new(0.0, 0.4, 0.0), 0.3).is_none());
        assert_eq!(m.ray(Vec3::new(0.1, 2.0, 0.1), Vec3::NEG_Y, 5.0), Some(2.0));
        assert_eq!(m.ray(Vec3::new(0.1, -2.0, 0.1), Vec3::Y, 5.0), None); // back face
        let s = Solid::Mesh(m);
        assert!(s.overlaps_aabb(Vec3::new(0.0, 0.5, 0.0), Vec3::splat(0.6)));
        assert!(!s.overlaps_aabb(Vec3::new(0.0, 0.5, 0.0), Vec3::splat(0.4)));
        let b = Solid::Box(Obb::new(
            Vec3::ZERO,
            Vec3::new(1.0, 0.1, 1.0),
            Quat::from_rotation_z(0.5),
        ));
        assert!(b.overlaps_aabb(Vec3::new(0.8, 0.5, 0.0), Vec3::splat(0.1)));
        assert!(!b.overlaps_aabb(Vec3::new(0.8, -0.2, 0.0), Vec3::splat(0.1)));
        assert!(ray_near(
            Vec3::ZERO,
            Vec3::X,
            1.0,
            (Vec3::splat(-0.5), Vec3::splat(0.5))
        ));
        assert!(!ray_near(
            Vec3::ZERO,
            Vec3::X,
            1.0,
            (Vec3::splat(2.0), Vec3::splat(3.0))
        ));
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
