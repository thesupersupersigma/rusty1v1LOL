//! The convex hull of a point set (incremental, f64): what Unity (PhysX) collides with for a
//! `MeshCollider` with `m_Convex` 1, instead of the mesh's own triangles.
use glam::DVec3;
use std::collections::HashMap;

/// The hull's triangles as indices into `points`, counter-clockwise seen from outside (outward normal
/// `(b - a) x (c - a)`). `None` when the points are flat (no volume). Points within `1e-6` of the size
/// of the set from a face count as on it; when rounding leaves the hull open, coarser tolerances (up to
/// `1e-3`, a millimetre on a metre) are tried.
pub fn hull(points: &[DVec3]) -> Option<Vec<[usize; 3]>> {
    [1e-6, 1e-5, 1e-4, 1e-3]
        .into_iter()
        .find_map(|rel| hull_with(points, rel))
}

fn hull_with(points: &[DVec3], rel: f64) -> Option<Vec<[usize; 3]>> {
    let (lo, hi) = points
        .iter()
        .fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(l, h), &p| {
            (l.min(p), h.max(p))
        });
    let eps = rel * (hi - lo).length().max(1e-3);
    // A first tetrahedron: the lowest x, the farthest from it, from their line, from their plane.
    let far = |f: &dyn Fn(DVec3) -> f64| {
        (0..points.len()).max_by(|&i, &j| f(points[i]).total_cmp(&f(points[j])))
    };
    let a = (0..points.len()).min_by(|&i, &j| points[i].x.total_cmp(&points[j].x))?;
    let b = far(&|p| p.distance(points[a]))?;
    let ab = points[b] - points[a];
    let c = far(&|p| ab.cross(p - points[a]).length())?;
    let n = ab.cross(points[c] - points[a]);
    if n.length() < eps * ab.length() {
        return None;
    }
    let d = far(&|p| n.normalize().dot(p - points[a]).abs())?;
    if n.normalize().dot(points[d] - points[a]).abs() < eps {
        return None;
    }
    let inside = (points[a] + points[b] + points[c] + points[d]) / 4.0;
    let mut h = Hull {
        points,
        faces: Vec::new(),
        edges: HashMap::new(),
    };
    for f in [[a, b, c], [a, b, d], [a, c, d], [b, c, d]] {
        let [p, q, r] = f.map(|i| points[i]);
        let out = (q - p).cross(r - p).dot(p - inside) > 0.0;
        h.add(if out { f } else { [f[0], f[2], f[1]] });
    }
    // Quickhull's order: always the point farthest outside the hull so far (an extreme point, so the faces
    // it sees are one patch); points inside for good leave the list.
    let mut rest: Vec<usize> = (0..points.len()).collect();
    loop {
        let mut best: Option<(f64, usize)> = None;
        rest.retain(|&i| {
            let d = h.outside(points[i]);
            if d > eps && best.is_none_or(|b| d > b.0) {
                best = Some((d, i));
            }
            d > eps
        });
        let Some((_, i)) = best else { break };
        rest.retain(|&j| j != i);
        h.insert(i, eps);
    }
    let tris: Vec<[usize; 3]> = h.faces.into_iter().flatten().map(|f| f.v).collect();
    // Closed: every edge has its twin (else the rounding broke it; the caller keeps the mesh then).
    let closed = tris
        .iter()
        .all(|t| (0..3).all(|e| h.edges.contains_key(&(t[(e + 1) % 3], t[e]))));
    // And around every point (a face's plane taken from its own corners, slivers left out).
    let around = points.iter().all(|&q| {
        tris.iter().all(|t| {
            let [a, b, c] = t.map(|i| points[i]);
            let n = (b - a).cross(c - a);
            n.length() < eps * (hi - lo).length() || n.normalize().dot(q - a) <= 2.0 * eps
        })
    });
    (closed && around).then_some(tris)
}

struct Face {
    v: [usize; 3],
    /// Unit outward normal and offset: the plane `n . x = d`.
    n: DVec3,
    d: f64,
}

struct Hull<'a> {
    points: &'a [DVec3],
    faces: Vec<Option<Face>>,
    /// Directed edge `(a, b)` -> the face that has it.
    edges: HashMap<(usize, usize), usize>,
}

impl Hull<'_> {
    fn add(&mut self, v: [usize; 3]) {
        let [p, q, r] = v.map(|i| self.points[i]);
        let n = (q - p).cross(r - p).normalize_or_zero();
        let k = self.faces.len();
        for e in 0..3 {
            self.edges.insert((v[e], v[(e + 1) % 3]), k);
        }
        self.faces.push(Some(Face { v, n, d: n.dot(p) }));
    }

    /// How far `p` lies outside the hull: its largest distance in front of a face.
    fn outside(&self, p: DVec3) -> f64 {
        self.faces
            .iter()
            .flatten()
            .map(|f| f.n.dot(p) - f.d)
            .fold(f64::MIN, f64::max)
    }

    /// Adds point `i` when it lies outside: the faces it sees go (the connected set around the one it sees
    /// best, so the hole stays one disc), and new ones join it to their horizon.
    fn insert(&mut self, i: usize, eps: f64) {
        let p = self.points[i];
        let dist = |f: &Face| f.n.dot(p) - f.d;
        let Some(start) = (0..self.faces.len())
            .filter(|&k| self.faces[k].as_ref().is_some_and(|f| dist(f) > eps))
            .max_by(|&a, &b| {
                let d = |k: usize| self.faces[k].as_ref().map_or(0.0, dist);
                d(a).total_cmp(&d(b))
            })
        else {
            return;
        };
        let mut visible = vec![start];
        let mut k = 0;
        while k < visible.len() {
            let v = self.faces[visible[k]].as_ref().expect("live face").v;
            k += 1;
            for e in 0..3 {
                let twin = self.edges.get(&(v[(e + 1) % 3], v[e])).copied();
                if let Some(t) = twin.filter(|t| !visible.contains(t)) {
                    if self.faces[t].as_ref().is_some_and(|f| dist(f) > eps) {
                        visible.push(t);
                    }
                }
            }
        }
        let mut horizon = Vec::new();
        for &k in &visible {
            let v = self.faces[k].as_ref().expect("visible faces exist").v;
            for e in 0..3 {
                let (a, b) = (v[e], v[(e + 1) % 3]);
                let twin = self.edges.get(&(b, a)).copied();
                if twin.is_none_or(|t| !visible.contains(&t)) {
                    horizon.push((a, b));
                }
            }
        }
        for &k in &visible {
            let v = self.faces[k].take().expect("visible faces exist").v;
            for e in 0..3 {
                self.edges.remove(&(v[e], v[(e + 1) % 3]));
            }
        }
        for (a, b) in horizon {
            self.add([a, b, i]);
        }
        // Drop the dead faces once they outnumber the live ones, so every point scans about the hull only.
        let live = self.faces.iter().flatten().count();
        if self.faces.len() > 2 * live + 64 {
            let faces: Vec<Face> = std::mem::take(&mut self.faces)
                .into_iter()
                .flatten()
                .collect();
            self.edges.clear();
            for f in faces {
                self.add(f.v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cube's corners and points inside and on its faces: 12 outward triangles over the 8 corners.
    #[test]
    fn cube_hull() {
        let mut pts: Vec<DVec3> = (0..8)
            .map(|i| DVec3::new((i & 1) as f64, (i >> 1 & 1) as f64, (i >> 2 & 1) as f64))
            .collect();
        pts.extend([
            DVec3::splat(0.5),
            DVec3::new(0.5, 0.5, 1.0),
            DVec3::new(0.2, 0.0, 0.3),
        ]);
        let tris = hull(&pts).unwrap();
        assert_eq!(tris.len(), 12);
        let mut used: Vec<usize> = tris.iter().flatten().copied().collect();
        used.sort_unstable();
        used.dedup();
        assert_eq!(used, (0..8).collect::<Vec<_>>());
        for t in &tris {
            let [a, b, c] = t.map(|i| pts[i]);
            let n = (b - a).cross(c - a);
            assert!(n.dot(a - DVec3::splat(0.5)) > 0.0, "outward");
        }
        assert!(hull(&[DVec3::ZERO, DVec3::X, DVec3::Y]).is_none(), "flat");
    }
}
