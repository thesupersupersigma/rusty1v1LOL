//! The third-person camera and aiming down sights (`vThirdPersonCamera` + `CameraManager`,
//! `docs/map/player.md` §4). The original takes every aim ray from the camera (shots, building,
//! editing, doors), so the sim computes the camera itself and client and server agree.
//!
//! The rig is `pivot + normalize(-forward + right_offset * right) * distance`, looking along
//! `forward`: the point it looks at 2 m ahead carries the same sideways offset, so the view axis
//! is parallel to the look direction (`CameraMovement`, `vThirdPersonCamera.cs:339-393`). With the
//! default values the camera therefore sits 2.52 m behind and 0.50 m right of the pivot.
//!
//! The camera is pulled in when something is between the pivot and its near plane ([`collide`]).
//! The original's upward sphere cast does nothing: it only updates `cullingHeight`, which nothing
//! else reads. Its pivot under the camera therefore never moves down under a ceiling.
//!
//! The original moves the camera once per rendered frame. Its frame-rate dependent lerps run
//! here in 60 Hz sub-steps of the tick, (inferred) a typical frame rate.
use glam::{Vec2, Vec3};
use rusty1v1_data::combat::{WeaponDef, ZoomSettings};
use rusty1v1_data::player::CameraParams;

use crate::rng::Rng;
use crate::world::{ticks, Hasher};

/// The camera sub-step, seconds.
pub const FRAME: f32 = 1.0 / 60.0;

/// Sub-steps in a tick of `dt` seconds.
pub fn frames(dt: f32) -> u32 {
    ticks(dt, FRAME).max(1)
}

/// `CameraZoomSettings`: what a zoom changes about the camera.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Zoom {
    /// `defaultDistance`: distance from the pivot when nothing is in the way, metres.
    pub distance: f32,
    pub right_offset: f32,
    /// Vertical field of view, degrees.
    pub fov_deg: f32,
}

impl Zoom {
    /// The camera when not aiming.
    pub fn default_of(c: &CameraParams) -> Self {
        Self {
            distance: c.distance,
            right_offset: c.right_offset,
            fov_deg: c.fov_deg,
        }
    }

    pub fn of(z: &ZoomSettings) -> Self {
        Self {
            distance: z.distance,
            right_offset: z.right_offset,
            fov_deg: z.field_of_view,
        }
    }

    /// `Mathf.Lerp` on each value (`CameraManager.LerpCameraValues`).
    pub fn lerp(self, to: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let l = |a: f32, b: f32| a + (b - a) * t;
        Self {
            distance: l(self.distance, to.distance),
            right_offset: l(self.right_offset, to.right_offset),
            fov_deg: l(self.fov_deg, to.fov_deg),
        }
    }
}

/// Everything a camera pose is computed from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Eye {
    pub pivot: Vec3,
    /// The player's look, radians, without recoil.
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: Zoom,
    /// [`Kick::recoil`] and [`Kick::shake`].
    pub recoil: Vec2,
    pub shake: Vec2,
}

/// The view of a look with a recoil offset in degrees (`CameraMovement`: pitch within 89.9).
pub fn kicked(yaw: f32, pitch: f32, recoil: Vec2) -> (f32, f32) {
    let limit = 89.9f32.to_radians();
    (
        yaw + recoil.x.to_radians(),
        (pitch + recoil.y.to_radians()).clamp(-limit, limit),
    )
}

/// What shooting does to the camera. Recoil is an angle offset on the view, so it moves the aim
/// (the shot rays come from the camera) and the body's heading with it; shake jitters the
/// camera's position, and with it the shot origin.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Kick {
    /// Recoil offset, degrees: +x turns the view left, +y up.
    pub recoil: Vec2,
    target: Vec2,
    /// `_recoilTimeLeft`, `_currentRecoilDuration`, `_currentReturnForce`.
    left: f32,
    duration: f32,
    back: f32,
    /// Shake offset, metres along the camera's right and up.
    pub shake: Vec2,
    intensity: f32,
    shake_duration: f32,
    shake_elapsed: f32,
}

impl Kick {
    /// `WeaponModel.ExecuteAttack`: `AddRecoil(normalize(rand(-0.5, 0.5), 1) * force, ..)`.
    pub fn recoil(&mut self, force: f32, duration: f32, back: f32, rng: &mut Rng) {
        self.target = self.recoil + Vec2::new(rng.range(0.5), 1.0).normalize() * force;
        self.left = duration;
        self.duration = duration;
        self.back = back;
    }

    /// `CameraShake(intensity, duration)`.
    pub fn shake(&mut self, intensity: f32, duration: f32) {
        self.intensity = intensity;
        self.shake_duration = duration;
        self.shake_elapsed = 0.0;
    }

    /// One tick: the recoil frame by frame (`CameraMovement`: towards the kicked offset while
    /// the recoil lasts, then back to zero at `returnForce`); the shake once a tick.
    pub fn advance(&mut self, dt: f32, rng: &mut Rng) {
        for _ in 0..frames(dt) {
            if self.left > 0.0 {
                let t = (self.duration - self.left) / self.duration;
                self.recoil = self.recoil.lerp(self.target, t.clamp(0.0, 1.0));
                self.left -= FRAME;
            } else if self.back != 0.0 {
                self.recoil = self.recoil.lerp(Vec2::ZERO, (FRAME * self.back).min(1.0));
            }
        }
        self.shake = Vec2::ZERO;
        if self.shake_elapsed < self.shake_duration {
            // `HandleCameraShake`: a random offset, faded out over the duration.
            let i = self.intensity;
            let to = Vec2::new(rng.range(i), rng.range(i));
            self.shake = to.lerp(Vec2::ZERO, self.shake_elapsed / self.shake_duration);
            self.shake_elapsed += dt;
        }
    }

    pub fn hash_into(&self, h: &mut Hasher) {
        for v in [self.recoil, self.target, self.shake] {
            h.f32(v.x);
            h.f32(v.y);
        }
        for v in [self.left, self.duration, self.back] {
            h.f32(v);
        }
        for v in [self.intensity, self.shake_duration, self.shake_elapsed] {
            h.f32(v);
        }
    }
}

/// Where the camera is and where it looks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub position: Vec3,
    /// View axis: the screen centre.
    pub forward: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    /// Vertical field of view, degrees.
    pub fov_deg: f32,
}

impl Camera {
    /// The point `offset` metres along the view axis: where the aim rays start
    /// (`CameraManager`'s `RayPose` / `ShootRay` children).
    pub fn on_axis(&self, offset: f32) -> Vec3 {
        self.position + self.forward * offset
    }
}

/// Forward, right and up of a look (radians, `PlayerInput` convention).
pub fn axes(yaw: f32, pitch: f32) -> (Vec3, Vec3, Vec3) {
    let (sy, cy) = crate::math::sin_cos(yaw);
    let (sp, cp) = crate::math::sin_cos(pitch);
    let forward = Vec3::new(-sy * cp, sp, -cy * cp);
    let right = Vec3::new(cy, 0.0, -sy);
    (forward, right, right.cross(forward))
}

/// Yaw and pitch that look along `d`.
pub fn angles(d: Vec3) -> (f32, f32) {
    let d = d.normalize_or(Vec3::NEG_Z);
    (
        crate::math::atan2(-d.x, -d.z),
        crate::math::asin(d.y.clamp(-1.0, 1.0)),
    )
}

/// The camera on its rig around `pivot`.
pub fn rig(pivot: Vec3, yaw: f32, pitch: f32, zoom: Zoom) -> Camera {
    let (forward, right, up) = axes(yaw, pitch);
    let arm = (-forward + right * zoom.right_offset).normalize();
    Camera {
        position: pivot + arm * zoom.distance,
        forward,
        right,
        up,
        fov_deg: zoom.fov_deg,
    }
}

/// Camera collision (`CullingRayCast`): four rays from the pivot towards the corners of the near
/// plane the camera would have at `zoom.distance`, each at most `zoom.distance` long. If any
/// hits, the camera moves to the nearest hit minus `collision_margin` along its arm. `ray(o, d,
/// max)` is the distance to the first camera obstacle.
pub fn collide(
    camera: &mut Camera,
    pivot: Vec3,
    zoom: Zoom,
    c: &CameraParams,
    ray: impl Fn(Vec3, Vec3, f32) -> Option<f32>,
) {
    let half_h = c.near * crate::math::tan(camera.fov_deg.to_radians() / 2.0);
    let half_w = half_h * c.aspect;
    let near = camera.position + camera.forward * c.near;
    let hit = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
        .iter()
        .filter_map(|&(x, y)| {
            let corner = near + camera.right * (x * half_w) + camera.up * (y * half_h);
            ray(pivot, (corner - pivot).normalize(), zoom.distance)
        })
        .min_by(f32::total_cmp);
    if let Some(h) = hit {
        let arm = (camera.position - pivot).normalize_or_zero();
        camera.position = pivot + arm * (h - c.collision_margin).clamp(0.0, zoom.distance);
    }
}

/// Aiming down sights: `WeaponsController._isAiming` and `CameraManager`'s zoom lerp.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Aim {
    /// `IsZoomIn` / `_isAiming`: aiming spread, the zoomed ray origin, zooming in.
    pub aiming: bool,
    /// `_timeInAiming`, ticks.
    pub time: u32,
    /// Ticks the aim button has been down; 0 when up.
    pub held: u32,
    /// The camera values now.
    pub zoom: Zoom,
    target: Zoom,
    /// `zoomTime` of the running lerp, its duration, and whether it has arrived.
    t: f32,
    duration: f32,
    settled: bool,
}

impl Aim {
    pub fn new(c: &CameraParams) -> Self {
        let zoom = Zoom::default_of(c);
        Self {
            zoom,
            target: zoom,
            settled: true,
            ..Self::default()
        }
    }

    fn lerp_to(&mut self, target: Zoom, duration: f32) {
        self.target = target;
        self.duration = duration;
        self.t = 0.0;
        self.settled = false;
    }

    /// `CameraManager.SetActiveZoomInfo` / `ResetActiveZoomInfo` (abilities, Task 16): when not aiming the camera
    /// lerps to `target` over `duration`. Aiming later returns to the default camera, not to `target` (inferred: the
    /// original keeps it as `_activeZoomInfo`, which this rig has no place for).
    pub fn zoom_to(&mut self, target: Zoom, duration: f32) {
        if !self.aiming {
            self.lerp_to(target, duration);
        }
    }

    /// Stops aiming and zooms back to the default camera over `duration` seconds.
    pub fn stop(&mut self, c: &CameraParams, duration: f32) {
        if self.aiming {
            self.aiming = false;
            self.time = 0;
            self.lerp_to(Zoom::default_of(c), duration);
        }
    }

    /// `WeaponsController.UpdateZoomState` for one tick. `weapon`: the held weapon if it can be
    /// aimed right now (`CanZoom`, not reloading, not building). Pressing aims; letting go stops,
    /// but not before Rewired's short press time; holding re-aims after a reload.
    pub fn update(&mut self, held: bool, weapon: Option<&WeaponDef>, c: &CameraParams, dt: f32) {
        let short = ticks(c.aim_short_press, dt);
        let pressed = held && self.held == 0;
        self.held = if held { self.held.saturating_add(1) } else { 0 };
        if self.aiming {
            self.time = self.time.saturating_add(1);
            if weapon.is_none() || (!held && self.time >= short) {
                self.stop(c, c.zoom_out_duration);
            }
        } else if let Some(w) = weapon {
            if pressed || self.held >= short.max(1) {
                self.aiming = true;
                self.time = 0;
                self.lerp_to(Zoom::of(&w.zoom), w.zoom.zoom_duration);
            }
        }
    }

    /// One tick of `CameraManager.ZoomCoroutine`: each frame lerps from the current values
    /// towards the target by `zoomTime`, which grows by `frame / duration`.
    pub fn advance(&mut self, dt: f32) {
        for _ in 0..frames(dt) {
            if self.settled {
                return;
            }
            self.zoom = self.zoom.lerp(self.target, self.t);
            if self.t >= 1.0 || self.duration <= 0.0 {
                self.zoom = self.target;
                self.settled = true;
            }
            self.t += FRAME / self.duration;
        }
    }

    /// `GetZoomPercentage` > 0.5 while aiming a scoped weapon: the scope overlay is up
    /// (`UpdateScopeState`).
    pub fn scoped(&self, w: &WeaponDef, c: &CameraParams) -> bool {
        let span = w.zoom.distance - c.distance;
        self.aiming
            && w.zoom.has_scope
            && span != 0.0
            && (self.zoom.distance - c.distance) / span > 0.5
    }

    pub fn hash_into(&self, h: &mut Hasher) {
        h.bool(self.aiming);
        h.u64(self.time as u64);
        h.u64(self.held as u64);
        for z in [self.zoom, self.target] {
            h.f32(z.distance);
            h.f32(z.right_offset);
            h.f32(z.fov_deg);
        }
        h.f32(self.t);
        h.f32(self.duration);
        h.bool(self.settled);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rig_matches_the_original_formula() {
        // facing -Z: behind is +Z, right is +X; rightOffset 0.2 is a weight, not metres
        let zoom = Zoom {
            distance: 2.57,
            right_offset: 0.2,
            fov_deg: 50.0,
        };
        let c = rig(Vec3::ZERO, 0.0, 0.0, zoom);
        let n = 1.04f32.sqrt();
        assert!(c
            .position
            .abs_diff_eq(Vec3::new(0.2 / n * 2.57, 0.0, 2.57 / n), 1e-5));
        assert_eq!(c.forward, Vec3::NEG_Z);
        assert_eq!(c.up, Vec3::Y);
        // pitched down the camera rises behind the pivot and the view axis follows the look
        let c = rig(Vec3::ZERO, 0.0, -0.5, zoom);
        assert!(c.position.y > 1.0 && (c.forward.y + 0.5f32.sin()).abs() < 1e-6);
        assert!(c.right.dot(c.forward).abs() < 1e-6 && c.up.dot(c.forward).abs() < 1e-6);
    }

    #[test]
    fn recoil_kicks_up_and_returns() {
        let (mut k, mut rng) = (Kick::default(), Rng::new(1));
        k.recoil(0.7, 0.1, 2.6, &mut rng); // 9mm Pistol
        assert_eq!(k.recoil, Vec2::ZERO);
        k.advance(0.05, &mut rng);
        k.advance(0.05, &mut rng);
        let peak = k.recoil;
        // up by most of 0.7 * 1/sqrt(1 + x^2) with x in +-0.5, sideways by at most a third
        assert!((0.55..=0.7).contains(&peak.y), "{peak}");
        assert!(peak.x.abs() < 0.35, "{peak}");
        for _ in 0..40 {
            k.advance(0.05, &mut rng);
        }
        assert!(k.recoil.length() < 0.01, "{}", k.recoil);
        // the Railgun's shake stays within its intensity and ends
        k.shake(0.06, 0.5);
        for i in 0..12 {
            k.advance(0.05, &mut rng);
            assert!(k.shake.abs().max_element() <= 0.06);
            assert!(i < 10 || k.shake == Vec2::ZERO);
        }
    }

    #[test]
    fn angles_invert_axes() {
        for (y, p) in [(0.3, 0.2), (-2.0, -1.2), (3.0, 1.4)] {
            let (yaw, pitch) = angles(axes(y, p).0);
            assert!((yaw - y).abs() < 1e-5 && (pitch - p).abs() < 1e-5);
        }
    }
}
