//! The static solids with a uniform grid over them (Task 26): queries hand out only the solids near a box or
//! a ray, in list order, so a caller's own exact filter sees the same solids in the same order as a scan of
//! the whole list, and every result stays bit for bit what it was. The grid is over X and Z (the maps are
//! flat), made on the first query after a change and kept until the list changes again.
use glam::{Vec2, Vec3};
use std::sync::OnceLock;

use crate::collide::Solid;

/// Cell side, metres.
const CELL: f32 = 8.0;
/// At most this many cells; a bigger world gets bigger cells.
const MAX_CELLS: f32 = (1 << 20) as f32;
/// A solid covering more cells than this is in every query (a map's ground).
const BIG: usize = 256;
/// A solid sits in every cell its box comes within this margin of, plus `SIZE_MARGIN` of its size: more than
/// the slack the callers' own filters allow (`collide::box_near`, `collide::ray_may_hit`).
const MARGIN: f32 = 0.05;
const SIZE_MARGIN: f32 = 2e-4;
/// Below this many solids the grid would not pay: every query is the whole list.
const MIN_SOLIDS: usize = 32;

/// The static solids: a `Vec<Solid>` to read and change, with box and ray queries.
#[derive(Debug, Clone, Default)]
pub struct Solids {
    list: Vec<Solid>,
    grid: OnceLock<Option<Grid>>,
}

#[derive(Debug, Clone)]
struct Grid {
    origin: Vec2,
    cell: f32,
    nx: i64,
    nz: i64,
    cells: Vec<Vec<u32>>,
    /// In every query.
    big: Vec<u32>,
}

impl From<Vec<Solid>> for Solids {
    fn from(list: Vec<Solid>) -> Self {
        Self {
            list,
            grid: OnceLock::new(),
        }
    }
}

impl std::ops::Deref for Solids {
    type Target = Vec<Solid>;
    fn deref(&self) -> &Vec<Solid> {
        &self.list
    }
}

impl std::ops::DerefMut for Solids {
    /// A change to the list drops the grid.
    fn deref_mut(&mut self) -> &mut Vec<Solid> {
        self.grid = OnceLock::new();
        &mut self.list
    }
}

/// The box a solid is filed under: its own, grown by the margins.
fn filed((lo, hi): (Vec3, Vec3)) -> (Vec2, Vec2) {
    let size = hi - lo;
    let m = MARGIN + SIZE_MARGIN * (size.x + size.y + size.z);
    (Vec2::new(lo.x - m, lo.z - m), Vec2::new(hi.x + m, hi.z + m))
}

impl Grid {
    fn new(list: &[Solid]) -> Option<Self> {
        if list.len() < MIN_SOLIDS {
            return None;
        }
        let boxes: Vec<_> = list.iter().map(|s| filed(s.aabb())).collect();
        if boxes
            .iter()
            .any(|(lo, hi)| !lo.is_finite() || !hi.is_finite())
        {
            return None;
        }
        let lo = boxes.iter().fold(Vec2::MAX, |a, b| a.min(b.0));
        let hi = boxes.iter().fold(Vec2::MIN, |a, b| a.max(b.1));
        let span = (hi - lo).max(Vec2::splat(CELL));
        let cell = CELL.max((span.x * span.y / MAX_CELLS).sqrt());
        let (nx, nz) = (
            (span.x / cell).floor() as i64 + 1,
            (span.y / cell).floor() as i64 + 1,
        );
        let mut g = Self {
            origin: lo,
            cell,
            nx,
            nz,
            cells: vec![Vec::new(); (nx * nz) as usize],
            big: Vec::new(),
        };
        for (i, b) in boxes.iter().enumerate() {
            let ((x0, z0), (x1, z1)) = (g.at(b.0), g.at(b.1));
            if ((x1 - x0 + 1) * (z1 - z0 + 1)) as usize > BIG {
                g.big.push(i as u32);
                continue;
            }
            for z in z0..=z1 {
                for x in x0..=x1 {
                    g.cells[(z * nx + x) as usize].push(i as u32);
                }
            }
        }
        Some(g)
    }

    /// The cell a point is in, clamped to the grid.
    fn at(&self, p: Vec2) -> (i64, i64) {
        let c = (p - self.origin) / self.cell;
        (
            (c.x.floor() as i64).clamp(0, self.nx - 1),
            (c.y.floor() as i64).clamp(0, self.nz - 1),
        )
    }

    /// Indices filed in the cells `lo`..`hi` covers, sorted, each once.
    fn boxed(&self, lo: Vec2, hi: Vec2) -> Vec<u32> {
        let ((x0, z0), (x1, z1)) = (self.at(lo), self.at(hi));
        let mut out = self.big.clone();
        for z in z0..=z1 {
            for x in x0..=x1 {
                out.extend(&self.cells[(z * self.nx + x) as usize]);
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Indices filed in the cells the segment `a`-`b` crosses (a 2D grid walk, Amanatides & Woo), sorted.
    fn walked(&self, a: Vec2, b: Vec2) -> Vec<u32> {
        let (p, q) = ((a - self.origin) / self.cell, (b - self.origin) / self.cell);
        let (mut x, mut z) = (p.x.floor() as i64, p.y.floor() as i64);
        let (ex, ez) = (q.x.floor() as i64, q.y.floor() as i64);
        let d = q - p;
        let (sx, sz) = (d.x.signum() as i64, d.y.signum() as i64);
        let next = |c: f32, i: i64, d: f32| match d {
            d if d > 0.0 => (i as f32 + 1.0 - c) / d,
            d if d < 0.0 => (c - i as f32) / -d,
            _ => f32::INFINITY,
        };
        let (mut tx, mut tz) = (next(p.x, x, d.x), next(p.y, z, d.y));
        let (dx, dz) = (1.0 / d.x.abs(), 1.0 / d.y.abs());
        let mut out = self.big.clone();
        loop {
            if (0..self.nx).contains(&x) && (0..self.nz).contains(&z) {
                out.extend(&self.cells[(z * self.nx + x) as usize]);
            }
            // Each step moves one cell towards the end cell, never past it: the walk ends there whatever the
            // rounding (a crossing within rounding of a corner is covered by the filing margin).
            match (x == ex, z == ez) {
                (true, true) => break,
                (true, false) => (z, tz) = (z + sz, tz + dz),
                (false, true) => (x, tx) = (x + sx, tx + dx),
                (false, false) if tx < tz => (x, tx) = (x + sx, tx + dx),
                _ => (z, tz) = (z + sz, tz + dz),
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// `a`-`b` clipped to the grid's rectangle (slabs), if it crosses it.
    fn clip(&self, a: Vec2, b: Vec2) -> Option<(Vec2, Vec2)> {
        let (lo, hi) = (
            self.origin,
            self.origin + Vec2::new(self.nx as f32, self.nz as f32) * self.cell,
        );
        let d = b - a;
        let (mut t0, mut t1) = (0.0f32, 1.0f32);
        for i in 0..2 {
            if d[i] == 0.0 {
                if a[i] < lo[i] || a[i] > hi[i] {
                    return None;
                }
            } else {
                let (u, v) = ((lo[i] - a[i]) / d[i], (hi[i] - a[i]) / d[i]);
                t0 = t0.max(u.min(v));
                t1 = t1.min(u.max(v));
            }
        }
        (t0 <= t1).then(|| (a + d * t0, a + d * t1))
    }
}

impl Solids {
    /// The same list never given a grid: every query is the whole list (to compare, `tests/setup.rs`'s benchmark).
    /// A change through `DerefMut` gives it one again.
    pub fn flat(list: Vec<Solid>) -> Self {
        Self {
            list,
            grid: OnceLock::from(None),
        }
    }

    fn grid(&self) -> Option<&Grid> {
        self.grid.get_or_init(|| Grid::new(&self.list)).as_ref()
    }

    fn pick(&self, idx: Option<Vec<u32>>) -> impl Iterator<Item = &Solid> {
        let all = idx.is_none().then(|| self.list.iter());
        let some = idx.map(|v| v.into_iter().map(|i| &self.list[i as usize]));
        all.into_iter().flatten().chain(some.into_iter().flatten())
    }

    /// Every solid whose box overlaps `lo`..`hi` in X and Z (and maybe some others), in list order.
    pub fn near(&self, lo: Vec3, hi: Vec3) -> impl Iterator<Item = &Solid> {
        let idx = self
            .grid()
            .map(|g| g.boxed(Vec2::new(lo.x, lo.z), Vec2::new(hi.x, hi.z)));
        self.pick(idx)
    }

    /// Every solid whose box comes within 1 mm plus 1e-5 of `max` of the segment `o`..`o + d max` (`d` unit),
    /// and maybe some others, in list order: what `collide::ray_near` and `collide::ray_may_hit` can keep.
    pub fn along(&self, o: Vec3, d: Vec3, max: f32) -> impl Iterator<Item = &Solid> {
        let slack = 1e-3 + 1e-5 * max;
        let idx = self.grid().and_then(|g| {
            if !(max.is_finite() && slack < MARGIN && o.is_finite() && d.is_finite()) {
                return None;
            }
            let (a, b) = (o, o + d * max);
            let (a, b) = (Vec2::new(a.x, a.z), Vec2::new(b.x, b.z));
            Some(match g.clip(a, b) {
                Some((a, b)) => g.walked(a, b),
                None => g.big.clone(),
            })
        });
        self.pick(idx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collide::{self, Obb};
    use crate::rng::Rng;
    use glam::Quat;

    fn field(n: usize, rng: &mut Rng) -> Vec<Solid> {
        let mut f = |a: f32, b: f32| a + (b - a) * rng.next_f32();
        let mut v: Vec<Solid> = (0..n)
            .map(|i| {
                let c = Vec3::new(f(-300.0, 300.0), f(-5.0, 20.0), f(-300.0, 300.0));
                if i % 3 == 0 {
                    Solid::Capsule {
                        a: c,
                        b: c + Vec3::new(f(-2.0, 2.0), f(0.0, 3.0), f(-2.0, 2.0)),
                        r: f(0.2, 1.0),
                    }
                } else {
                    let rot = Quat::from_rotation_y(f(0.0, 6.0));
                    Solid::Box(Obb::new(
                        c,
                        Vec3::new(f(0.1, 6.0), f(0.1, 3.0), f(0.1, 6.0)),
                        rot,
                    ))
                }
            })
            .collect();
        // A ground under all of it.
        v.push(Solid::Box(Obb::new(
            Vec3::new(0.0, -10.0, 0.0),
            Vec3::new(400.0, 1.0, 400.0),
            Quat::IDENTITY,
        )));
        v
    }

    /// The queries keep every solid the callers' exact filters keep, in list order.
    #[test]
    fn queries_keep_what_a_scan_keeps() {
        let mut rng = Rng::new(26);
        let solids: Solids = field(3000, &mut rng).into();
        assert!(solids.grid().is_some());
        let mut f = |a: f32, b: f32| a + (b - a) * rng.next_f32();
        for _ in 0..2000 {
            let c = Vec3::new(f(-350.0, 350.0), f(-5.0, 20.0), f(-350.0, 350.0));
            let r = f(0.0, 10.0);
            let (lo, hi) = (c - r, c + r);
            let overlap = |(slo, shi): (Vec3, Vec3)| lo.cmple(shi).all() && hi.cmpge(slo).all();
            let scan: Vec<*const Solid> = solids
                .iter()
                .filter(|s| overlap(s.aabb()))
                .map(|s| s as _)
                .collect();
            let grid: Vec<*const Solid> = solids
                .near(lo, hi)
                .filter(|s| overlap(s.aabb()))
                .map(|s| s as _)
                .collect();
            assert_eq!(scan, grid);
            let near: Vec<*const Solid> = (solids.iter())
                .filter(|s| collide::box_near(s.aabb(), c, r))
                .map(|s| s as _)
                .collect();
            let grid: Vec<*const Solid> = (solids.near(c - (r + 0.01), c + (r + 0.01)))
                .filter(|s| collide::box_near(s.aabb(), c, r))
                .map(|s| s as _)
                .collect();
            assert_eq!(near, grid);

            let d = Vec3::new(f(-1.0, 1.0), f(-0.3, 0.3), f(-1.0, 1.0)).normalize_or(Vec3::X);
            let max = f(0.0, 1500.0);
            let scan: Vec<*const Solid> = (solids.iter())
                .filter(|s| collide::ray_may_hit(c, d, max, s))
                .map(|s| s as _)
                .collect();
            let grid: Vec<*const Solid> = (solids.along(c, d, max))
                .filter(|s| collide::ray_may_hit(c, d, max, s))
                .map(|s| s as _)
                .collect();
            assert_eq!(scan, grid);
        }
        // Axis-aligned and vertical rays, and rays along cell edges.
        for (o, d) in [
            (Vec3::new(0.0, 5.0, 0.0), Vec3::X),
            (Vec3::new(8.0, 5.0, -100.0), Vec3::Z),
            (Vec3::new(3.0, 50.0, 3.0), Vec3::NEG_Y),
            (
                Vec3::new(-299.0, 1.0, -299.0),
                Vec3::new(1.0, 0.0, 1.0).normalize(),
            ),
        ] {
            let scan: Vec<*const Solid> = (solids.iter())
                .filter(|s| collide::ray_may_hit(o, d, 700.0, s))
                .map(|s| s as _)
                .collect();
            let grid: Vec<*const Solid> = (solids.along(o, d, 700.0))
                .filter(|s| collide::ray_may_hit(o, d, 700.0, s))
                .map(|s| s as _)
                .collect();
            assert_eq!(scan, grid);
        }
    }

    #[test]
    fn a_change_drops_the_grid() {
        let mut solids: Solids = field(100, &mut Rng::new(1)).into();
        let far = Vec3::new(5000.0, 0.0, 5000.0);
        assert_eq!(solids.near(far, far).count(), 1, "only the ground");
        solids.push(Solid::Capsule {
            a: far,
            b: far,
            r: 1.0,
        });
        let n = solids.near(far, far).count();
        assert_eq!(n, 2);
        // A small list is scanned whole.
        let few: Solids = field(5, &mut Rng::new(1)).into();
        assert_eq!(few.near(far, far).count(), few.len());
    }
}
