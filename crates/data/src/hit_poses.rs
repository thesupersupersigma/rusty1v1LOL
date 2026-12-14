//! Where the animation puts the bones that carry the colliders a shot can hit (`hit_poses.ron`, Task 23,
//! `docs/port/sim.md` "Hitboxes"): the skeleton's chains down to those bones, the colliders in their bones' own
//! frames and every clip of the player's Animator as key frames, from the Unity bake (`docs/port/character.md` §5).
//! `sim::rig` poses them. Everything is in the space of `character.glb` (X mirrored, `docs/port/coordinates.md`),
//! so the sim and the client pose the same skeleton with the same code.
use crate::error::ensure;
use crate::DataError;
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HitPosesFile {
    /// The player root's scale (0.95).
    pub scale: f32,
    /// Key frames a second.
    pub fps: f32,
    /// Parents first; bone 0 is the hips, the only one that moves as well as turns.
    pub bones: Vec<PoseBone>,
    pub colliders: Vec<BoneCollider>,
    pub clips: Vec<PoseClip>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PoseBone {
    pub name: String,
    pub parent: Option<usize>,
    /// The bone's place under its parent (metres, without the root's scale) and its rest rotation.
    pub position: Vec3,
    pub rotation: Quat,
}

/// A collider in its bone's frame: a capsule (a sphere when `a == b`); `radius` in world metres.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoneCollider {
    /// As in `player.ron`'s `hit`.
    pub name: String,
    pub bone: usize,
    pub a: Vec3,
    pub b: Vec3,
    pub radius: f32,
}

/// One clip. Keys are flat lists, the fewest that keep every baked frame within `datagen`'s tolerance; frames are
/// `1 / fps` apart and the last one is at `length`. Rotations are in 1/10000, positions in 1/10 mm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PoseClip {
    /// The animation's name in `character.glb` (`Crouch_WalkLeft@mirror`).
    pub name: String,
    pub length: f32,
    pub frames: u16,
    /// `[frame, x, y, z, ...]` of the hips.
    pub hips: Vec<i16>,
    /// Per bone `[frame, x, y, z, w, ...]`; empty: the bone keeps its rest rotation.
    pub turns: Vec<Vec<i16>>,
}

/// The two keys around `frame` in a flat list of keys `N` values long, and how far between them it is.
fn around<const N: usize>(keys: &[i16], frame: f32) -> Option<([f32; N], [f32; N], f32)> {
    let (keys, _) = keys.as_chunks::<N>();
    let next = keys.partition_point(|k| f32::from(k[0]) <= frame);
    let a = keys.get(next.saturating_sub(1))?;
    let b = keys.get(next).unwrap_or(a);
    let span = f32::from(b[0]) - f32::from(a[0]);
    let t = if span > 0.0 {
        ((frame - f32::from(a[0])) / span).clamp(0.0, 1.0)
    } else {
        0.0
    };
    Some((a.map(f32::from), b.map(f32::from), t))
}

/// `a` to `b` the short way round, normalised (no trigonometry: every platform gets the same bits).
pub fn nlerp(a: Quat, b: Quat, t: f32) -> Quat {
    let b = if a.dot(b) < 0.0 { -b } else { b };
    (a * (1.0 - t) + b * t).normalize()
}

impl PoseClip {
    /// The hips' place and every bone's rotation `seconds` into the clip.
    pub fn sample(
        &self,
        file: &HitPosesFile,
        seconds: f32,
        mut turn: impl FnMut(usize, Quat),
    ) -> Vec3 {
        let frame = self.frame(file.fps, seconds);
        for (i, keys) in self.turns.iter().enumerate() {
            let q = around::<5>(keys, frame).map_or(file.bones[i].rotation, |(a, b, t)| {
                let q = |k: [f32; 5]| Quat::from_xyzw(k[1], k[2], k[3], k[4]).normalize();
                nlerp(q(a), q(b), t)
            });
            turn(i, q);
        }
        around::<4>(&self.hips, frame).map_or(file.bones[0].position, |(a, b, t)| {
            let p = |k: [f32; 4]| Vec3::new(k[1], k[2], k[3]) * 1e-4;
            p(a).lerp(p(b), t)
        })
    }

    /// Frames are evenly spaced but for the last, which is at `length`.
    fn frame(&self, fps: f32, seconds: f32) -> f32 {
        let last = f32::from(self.frames) - 1.0;
        let (f, whole) = (seconds.max(0.0) * fps, last - 1.0);
        if f <= whole {
            return f;
        }
        (whole + (f - whole) / (self.length * fps - whole).max(1e-3)).min(last)
    }
}

impl HitPosesFile {
    pub fn clip(&self, name: &str) -> Option<usize> {
        self.clips.iter().position(|c| c.name == name)
    }

    pub fn bone(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|b| b.name == name)
    }

    pub fn validate(&self) -> Result<(), DataError> {
        let n = self.bones.len();
        ensure(self.scale > 0.0 && self.fps > 0.0 && n > 0, || {
            "hit_poses: scale, fps or bones".into()
        })?;
        for (i, b) in self.bones.iter().enumerate() {
            ensure(
                b.parent.is_none_or(|p| p < i)
                    && b.position.is_finite()
                    && b.rotation.is_normalized(),
                || format!("hit_poses bone {}: parent, position or rotation", b.name),
            )?;
        }
        for c in &self.colliders {
            ensure(
                c.bone < n && c.a.is_finite() && c.b.is_finite() && c.radius > 0.0,
                || format!("hit_poses collider {}: not a capsule on a bone", c.name),
            )?;
        }
        for c in &self.clips {
            let sorted = |k: &[i16], size: usize| {
                k.len().is_multiple_of(size)
                    && k.chunks_exact(size)
                        .zip(k.chunks_exact(size).skip(1))
                        .all(|(a, b)| a[0] < b[0])
            };
            ensure(
                c.turns.len() == n
                    && c.length.is_finite()
                    && c.length >= 0.0
                    && c.frames > 0
                    && sorted(&c.hips, 4)
                    && c.turns.iter().all(|k| {
                        sorted(k, 5)
                            && k.as_chunks::<5>()
                                .0
                                .iter()
                                .all(|k| k[1..].iter().any(|&v| v != 0))
                    }),
                || format!("hit_poses clip {}: broken keys", c.name),
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_is_sampled_between_its_keys() {
        // Two bones: the hips rise 1 m over 2.5 frames (the last one comes early), the second turns 90 degrees.
        let bone = |parent| PoseBone {
            name: String::new(),
            parent,
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
        };
        let clip = PoseClip {
            name: "c".into(),
            length: 0.25,
            frames: 4,
            hips: vec![0, 0, 0, 0, 2, 0, 8000, 0, 3, 0, 10000, 0],
            turns: vec![vec![], vec![0, 0, 0, 0, 10000, 3, 0, 7071, 0, 7071]],
        };
        let file = HitPosesFile {
            scale: 1.0,
            fps: 10.0,
            bones: vec![bone(None), bone(Some(0))],
            colliders: vec![],
            clips: vec![clip.clone()],
        };
        file.validate().unwrap();
        let at = |t: f32| {
            let mut turn = Quat::IDENTITY;
            let y = clip.sample(&file, t, |i, q| {
                if i == 1 {
                    turn = q;
                }
            });
            (y.y, turn.to_axis_angle().1.to_degrees())
        };
        assert_eq!(at(0.0).0, 0.0);
        assert!((at(0.1).0 - 0.4).abs() < 1e-5);
        assert!(
            (at(0.225).0 - 0.9).abs() < 1e-5,
            "half way through the short last frame"
        );
        assert!((at(0.25).0 - 1.0).abs() < 1e-5 && (at(9.0).0 - 1.0).abs() < 1e-5);
        assert!((at(0.25).1 - 90.0).abs() < 0.01 && at(0.0).1 == 0.0);
    }
}
