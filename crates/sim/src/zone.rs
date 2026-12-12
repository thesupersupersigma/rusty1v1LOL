//! The storm: `ZoneCircle` (`ignored/decompiled/1v1/ZoneCircle.cs`, `docs/map/modes.md` §5). Every map
//! scene with a `ZoneWall` runs it from `GameStarted`, whatever `IsZoneMode` says (`ZoneCircle.Start`
//! subscribes unconditionally). The trigger test is analytic: a body is safe while it touches the wall's
//! capsule, i.e. within `0.995 × scale + body radius` of its centre in XZ (the capsule is 390 m tall).
use glam::Vec3;
use rusty1v1_data::map::ZoneDef;
use rusty1v1_data::modes::ModeInfo;
use serde::{Deserialize, Serialize};

use crate::rng::Rng;
use crate::world::{EntityId, Hasher};

/// `ZoneLifecycleState`, plus `Idle` before `GameStarted`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    Idle,
    WaitingToShrink,
    Shrinking,
    FinishedShrinking,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    pub stage: Stage,
    /// `transform.position` and `localScale.x` (= z): the wall now.
    pub center: Vec3,
    pub scale: f32,
    /// `_radius`: the radius the current shrink ends at.
    pub radius: f32,
    pub time_until_closing_starts: f32,
    pub time_to_shrink: f32,
    pub tick_damage: f32,
    pub is_speed_based: bool,
    pub waited: f32,
    pub shrunk: f32,
    pub from_center: Vec3,
    pub from_scale: f32,
    pub to_center: Vec3,
    pub to_scale: f32,
    /// `_destinationPoints` (`zonePoints`).
    pub points: Vec<Vec3>,
    pub fully_shrunk: bool,
    /// `IsInShowdownState`.
    pub showdown: bool,
    /// `_localPlayersZoneStatus` / `_playerDamageTimePassed`: (player, safe, seconds since the last
    /// tick). A player is only tracked after the trigger saw them enter or leave.
    pub status: Vec<(EntityId, bool, f32)>,
}

/// What the zone wants done this step.
pub struct Tick {
    /// (player, damage) for the players hurt this step (`TakeHit("Zone", ..., Storm)`).
    pub hits: Vec<(EntityId, i32)>,
}

impl Zone {
    /// `InitZone`: the wall at its scene place, waiting for `GameStarted`.
    pub fn new(def: &ZoneDef) -> Self {
        Self {
            stage: Stage::Idle,
            center: def.center,
            scale: def.radius,
            radius: def.radius,
            time_until_closing_starts: def.time_until_closing_starts,
            time_to_shrink: def.time_to_shrink,
            tick_damage: def.tick_damage,
            is_speed_based: def.is_speed_based,
            waited: 0.0,
            shrunk: 0.0,
            from_center: def.center,
            from_scale: def.radius,
            to_center: def.center,
            to_scale: def.radius,
            points: Vec::new(),
            fully_shrunk: false,
            showdown: false,
            status: Vec::new(),
        }
    }

    /// `_minimumRadius`, or a tenth of the radius when it is not positive (`ZoneCircle.Start`).
    fn min_radius(def: &ZoneDef) -> f32 {
        if def.minimum_radius <= 0.0 {
            0.1 * def.radius
        } else {
            def.minimum_radius
        }
    }

    /// `StartGame` → `AddZoneSettingsToRoomProperties` (the mode's start time and shrink time when set,
    /// the destination points) → `GameStarted` → `StartZoneLifecycle`. `half_ground`:
    /// `Map.MaxGroundSize.x / 2`.
    pub fn start(&mut self, def: &ZoneDef, mode: &ModeInfo, half_ground: f32, rng: &mut Rng) {
        if mode.zone_start_close_time >= 0.0 {
            self.time_until_closing_starts = mode.zone_start_close_time;
        }
        if mode.zone_time_to_shrink >= 0.0 {
            self.time_to_shrink = mode.zone_time_to_shrink;
        }
        self.points = self.random_points(def, mode, half_ground, rng);
        if self.points.is_empty() {
            self.points.push(def.primary_target_point);
        }
        self.stage = Stage::WaitingToShrink;
        self.next_values(def);
    }

    /// `GenerateRandomZonePoints`: the primary point, or (`_randomizeSecondaryPoints`) a chain of random
    /// points, each inside the room the next circle leaves. `insideUnitCircle3D` is taken as a point in
    /// the unit disc on the ground plane (inferred).
    fn random_points(
        &self,
        def: &ZoneDef,
        mode: &ModeInfo,
        half_ground: f32,
        rng: &mut Rng,
    ) -> Vec<Vec3> {
        if !def.randomize_secondary_points {
            return vec![def.primary_target_point];
        }
        let disc = |rng: &mut Rng| loop {
            let (x, z) = (rng.range(1.0), rng.range(1.0));
            if x * x + z * z <= 1.0 {
                break Vec3::new(x, 0.0, z);
            }
        };
        let (r0, p) = (def.radius, def.shrink_percentage);
        let n = ((mode.game_length as f32 - self.time_until_closing_starts)
            / (self.time_to_shrink + def.time_between_shrinks))
            .ceil()
            .max(0.0) as usize;
        let mut list = vec![def.primary_target_point + disc(rng) * (half_ground - r0 * p)];
        while list.len() < n {
            let k = list.len() as f32;
            let r = r0 - r0 * ((1.0 - p) * k);
            let next = (r - (r0 - r0 * p)).max(Self::min_radius(def));
            let last = *list.last().expect("not empty");
            list.push(last + disc(rng) * (r - next));
            if r <= 0.0 {
                break;
            }
        }
        list
    }

    /// `CalculateNewStateValues`.
    fn next_values(&mut self, def: &ZoneDef) {
        let min = Self::min_radius(def);
        if self.radius <= min {
            return;
        }
        self.from_center = self.center;
        self.from_scale = self.scale;
        self.radius = (self.radius - def.radius * (1.0 - def.shrink_percentage)).max(min);
        self.to_scale = self.radius;
        self.to_center = if self.points.is_empty() {
            def.primary_target_point
        } else {
            self.points.remove(0)
        };
        self.waited = 0.0;
        self.shrunk = 0.0;
    }

    /// The trigger's world radius now.
    pub fn safe_radius(&self, def: &ZoneDef) -> f32 {
        self.scale * def.collider_radius
    }

    /// Whether a body of radius `body` at `pos` touches the trigger.
    pub fn touches(&self, def: &ZoneDef, pos: Vec3, body: f32) -> bool {
        let d = (pos - self.center) * Vec3::new(1.0, 0.0, 1.0);
        self.scale > 0.0 && d.length() <= self.safe_radius(def) + body
    }

    /// `CheckForFinalShowdown` (modes with `HasFinalShowdown`): with two players or teams left the wall
    /// closes to nothing at `_shrinkSpeed`.
    pub fn final_showdown(&mut self, sides_left: usize) {
        if !self.showdown && sides_left == 2 && self.stage != Stage::Idle {
            self.showdown = true;
            self.is_speed_based = true;
            self.to_scale = 0.0;
            self.start_shrinking();
        }
    }

    fn start_shrinking(&mut self) {
        self.stage = Stage::Shrinking;
        self.waited = 0.0;
        self.shrunk = 0.0;
    }

    /// One step of `ShrinkCoroutine` (`UpdateDamageTick` then `UpdateZoneLifecycle`). `bodies`: every
    /// living player (id, position, body radius, max health).
    pub fn step(&mut self, def: &ZoneDef, dt: f32, bodies: &[(EntityId, Vec3, f32, i32)]) -> Tick {
        let mut hits = Vec::new();
        if self.stage == Stage::Idle {
            return Tick { hits };
        }
        // The trigger: enter/exit events update the tracked status (not once fully shrunk).
        self.status.retain(|s| bodies.iter().any(|b| b.0 == s.0));
        for &(id, pos, body, _) in bodies {
            let inside = self.touches(def, pos, body);
            match self.status.iter_mut().find(|s| s.0 == id) {
                Some(s) if s.1 != inside && !self.fully_shrunk => *s = (id, inside, 0.0),
                Some(_) => {}
                // A body that appears inside the trigger enters it; one that appears outside is not seen.
                None if inside && !self.fully_shrunk => self.status.push((id, true, 0.0)),
                None => {}
            }
        }
        for s in self.status.iter_mut().filter(|s| !s.1) {
            if s.2 >= def.tick_rate {
                if let Some(b) = bodies.iter().find(|b| b.0 == s.0) {
                    hits.push((s.0, (b.3 as f32 * (self.tick_damage / 100.0)).ceil() as i32));
                }
                s.2 = 0.0;
            }
            s.2 += dt;
        }
        match self.stage {
            Stage::WaitingToShrink => {
                self.waited += dt;
                if self.waited >= self.time_until_closing_starts {
                    self.start_shrinking();
                }
            }
            Stage::Shrinking => self.shrink(def, dt),
            Stage::FinishedShrinking => {
                if self.radius > Self::min_radius(def) {
                    self.time_until_closing_starts = def.time_between_shrinks;
                    self.stage = Stage::WaitingToShrink;
                    self.tick_damage += def.tick_damage_increment_per_wave;
                } else {
                    self.fully_shrunk = true;
                }
                self.next_values(def);
            }
            Stage::Idle => {}
        }
        Tick { hits }
    }

    /// `UpdateShrinkingState`.
    fn shrink(&mut self, def: &ZoneDef, dt: f32) {
        if self.scale < 0.1 && self.scale != 0.0 {
            self.scale = 0.0;
            return;
        }
        if !self.is_speed_based {
            let t = self.shrunk / self.time_to_shrink;
            if t >= 1.0 {
                self.stage = Stage::FinishedShrinking;
            }
            let t = t.min(1.0);
            self.center = self.from_center.lerp(self.to_center, t);
            self.scale = self.from_scale + (self.to_scale - self.from_scale) * t;
        } else {
            let step = def.shrink_speed * dt;
            let d = self.to_center - self.center;
            self.center = if d.length() <= step {
                self.to_center
            } else {
                self.center + d.normalize() * step
            };
            self.scale = if (self.to_scale - self.scale).abs() <= step {
                self.to_scale
            } else {
                self.scale - step * (self.scale - self.to_scale).signum()
            };
        }
        if self.scale < def.minimum_radius {
            self.scale = def.minimum_radius;
        }
        self.shrunk += dt;
    }

    /// `ZoneCircle.GetRandomSpawnPoint`: a random point of the current circle clamped to the map's
    /// ground inset by `_spawnEdgeOffset` (`min`/`max`), or anywhere on that ground once the wall is
    /// gone (`Map.GetRandomPoint`); at `height`, facing the centre.
    pub fn random_spawn(&self, rng: &mut Rng, min: Vec3, max: Vec3, height: f32) -> (Vec3, Vec3) {
        if self.scale == 0.0 {
            let (x, z) = (rng.next_f32(), rng.next_f32());
            let p = Vec3::new(
                min.x + (max.x - min.x) * x,
                height,
                min.z + (max.z - min.z) * z,
            );
            return (p, self.center - p);
        }
        let p = loop {
            let (x, z) = (rng.range(1.0), rng.range(1.0));
            if x * x + z * z <= 1.0 {
                break self.center + Vec3::new(x, 0.0, z) * self.scale;
            }
        };
        let p = Vec3::new(p.x.clamp(min.x, max.x), height, p.z.clamp(min.z, max.z));
        (p, self.center - p)
    }

    pub fn hash_into(&self, h: &mut Hasher) {
        h.u64(self.stage as u64);
        for v in [
            self.center.x,
            self.center.z,
            self.scale,
            self.radius,
            self.waited,
            self.shrunk,
            self.tick_damage,
        ] {
            h.u64(v.to_bits().into());
        }
        h.bool(self.fully_shrunk);
        h.bool(self.showdown);
        for &(p, safe, t) in &self.status {
            h.u64(p.into());
            h.bool(safe);
            h.u64(t.to_bits().into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def() -> (ZoneDef, ModeInfo) {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/original");
        let d = rusty1v1_data::DataPack::load_dir(std::path::Path::new(dir)).unwrap();
        let m = d.modes.mode("BoxFight_1v1").unwrap().clone();
        (d.map("BoxFight").unwrap().zone.clone().unwrap(), m)
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn one_shrink_to_nothing_and_ten_percent_a_second() {
        // BoxFight: R 40, no wait, one 120 s shrink to the minimum, 10 % per 1 s tick.
        let (d, mode) = def();
        let mut z = Zone::new(&d);
        z.start(&d, &mode, 50.0, &mut Rng::new(1));
        let far = d.center + Vec3::new(30.0, 0.0, 0.0);
        let dt = 0.05;
        let mut hits = 0;
        let mut t = 0.0;
        while t < 125.0 {
            let tick = z.step(&d, dt, &[(0, far, 0.3, 100)]);
            for (_, dmg) in tick.hits {
                assert_eq!(dmg, 10);
                hits += 1;
            }
            t += dt;
        }
        assert!(z.scale <= 0.1 && z.fully_shrunk, "{}", z.scale);
        // Outside from 30 m: the wall (39.8 + 0.3) passes it after ~25 % of the shrink (~30 s), then a
        // hit 1 s after leaving and every second after.
        assert!((90..=97).contains(&hits), "{hits}");
    }
}
