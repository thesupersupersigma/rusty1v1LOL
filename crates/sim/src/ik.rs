//! The original's `PlayerIK` (`DEC/PlayerIK.cs`) and the `vIKSolver` it uses (`DEC/Invector/IK/vIKSolver.cs`):
//! after the animation has posed the body, the right upper arm and hand are turned until the weapon points at
//! the aim, and the left hand is put on the weapon's grip. This is what makes aiming up and down show on the
//! body (the clips hold one aim pose). The client draws with it and [`crate::rig`] stands the arms' hit
//! colliders with it (Task 23; until then this file was the client's).
//!
//! Everything is done on the bones' transforms in the character's own (mirrored GLB) space, with the same
//! recipe as the original in Unity's space: a mirror turns Euler angles into their negatives per axis, which
//! scaling and wrapping commute with, so the results are the mirror images of the original's.
use glam::{EulerRot, Quat, Vec3};
use rusty1v1_data::animator::{PlayerIk, Pose, WeaponGrip};
use std::f32::consts::PI;

/// A transform with a scale per axis, combined as Bevy's `Transform` (and Unity's, for uniform scales).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trs {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Trs {
    pub const IDENTITY: Self = Self {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    pub fn transform_point(&self, p: Vec3) -> Vec3 {
        self.translation + self.rotation * (self.scale * p)
    }

    /// `child`, given under this one, in this one's parent.
    pub fn mul_transform(&self, child: Self) -> Self {
        Self {
            translation: self.transform_point(child.translation),
            rotation: self.rotation * child.rotation,
            scale: self.scale * child.scale,
        }
    }
}

/// The prefab root's scale, 0.95 (on the model's top node). A weapon keeps world scale 1 in the hand:
/// it is created unparented and `SetParent` keeps the world scale (`WeaponModel.cs:204`) **(inferred)**.
const PLAYER_SCALE: f32 = 0.95;

/// A transform inside a weapon's prefab, in the character's mirrored GLB space.
pub fn mirrored(p: &Pose) -> Trs {
    let turn = Quat::from_rotation_y(PI);
    Trs {
        translation: turn * Vec3::from_array(p.position),
        rotation: turn * Quat::from_array(p.rotation) * turn.inverse(),
        scale: Vec3::ONE,
    }
}

/// Where a weapon's root sits under the hand socket for `grip`: its transform converted into the
/// character's mirrored GLB space, and the scale that undoes the model's 0.95.
pub fn hold(grip: &WeaponGrip) -> Trs {
    Trs {
        scale: Vec3::splat(1.0 / PLAYER_SCALE),
        ..mirrored(&grip.in_hand)
    }
}

/// The aim point is this far along the camera's forward (`PlayerIK.Update`).
pub const AIM_DISTANCE: f32 = 100.0;

/// `GameUtils.NormalizeAngle` on each component of an Euler angle in degrees: into (-180, 180].
pub fn normalize_angle(e: Vec3) -> Vec3 {
    e.map(|a| {
        let a = a.rem_euclid(360.0);
        if a > 180.0 {
            a - 360.0
        } else {
            a
        }
    })
}

/// `Quaternion.Euler(NormalizeAngle(q.eulerAngles) * s)`: the rotation `q` as three angles, scaled by `s`,
/// turned back into a rotation. (Unity applies Z, then X, then Y: glam's `YXZ`.)
pub fn euler_scaled(q: Quat, s: f32) -> Quat {
    let (y, x, z) = q.to_euler(EulerRot::YXZ);
    let e = normalize_angle(Vec3::new(x, y, z).map(f32::to_degrees)) * s;
    Quat::from_euler(
        EulerRot::YXZ,
        e.y.to_radians(),
        e.x.to_radians(),
        e.z.to_radians(),
    )
}

/// `Quaternion.FromToRotation`: the shortest turn taking `from` to `to`; none for a zero vector.
pub fn from_to(from: Vec3, to: Vec3) -> Quat {
    match (from.try_normalize(), to.try_normalize()) {
        (Some(a), Some(b)) => Quat::from_rotation_arc(a, b),
        _ => Quat::IDENTITY,
    }
}

/// Which hand holds the weapon in the aim pose and what it aims at: everything one frame of IK needs
/// about the weapon, in the character's space.
#[derive(Debug, Clone, Copy)]
pub struct Aim {
    /// The aim point in world space (`PlayerIK._aimPosition`).
    pub point: Vec3,
    /// `IsAiming || IsAimingPoseActive`.
    pub posed: bool,
    /// The weapon root's transform under the hand socket (its grip).
    pub hold: Trs,
    /// `_aimReference` and `_handIKTarget`, inside the weapon root.
    pub aim_reference: Trs,
    pub hand_ik_target: Trs,
    pub align_hand: bool,
    pub align_arm: bool,
    /// `UseIKOnAiming && !DisableIKOnShot`: the left hand goes to `hand_ik_target`.
    pub support: bool,
    /// The facing of the body (world), for the head-forward limit.
    pub forward: Vec3,
    /// Normalised time of the UpperBody layer's state, clamped to 0..1.
    pub upper_time: f32,
    pub dt: f32,
}

/// What `PlayerIK` remembers from frame to frame (its private fields).
#[derive(Debug, Clone, Copy)]
pub struct State {
    /// `_armAlignmentWeight`.
    arm_weight: f32,
    /// `_upperArmRotation`, `_handRotation`: the smoothed turns, and the last good alignments
    /// (`__upperArmRotationAlignment`, `__handRotationAlignment`).
    arm_turn: Quat,
    hand_turn: Quat,
    arm_goal: Quat,
    hand_goal: Quat,
    /// `_supportIKWeight`.
    support_weight: f32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            arm_weight: 0.0,
            arm_turn: Quat::IDENTITY,
            hand_turn: Quat::IDENTITY,
            arm_goal: Quat::IDENTITY,
            hand_goal: Quat::IDENTITY,
            support_weight: 0.0,
        }
    }
}

/// Settings of `PlayerIK` on `PolyPlayer.prefab` (`animator.ron` `ik`).
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    pub max_aim_angle: f32,
    pub smooth_arm_ik_rotation: f32,
    pub smooth_arm_align_weight: f32,
}

impl Settings {
    pub fn new(ik: &PlayerIk) -> Self {
        Self {
            max_aim_angle: ik.max_aim_angle,
            smooth_arm_ik_rotation: ik.smooth_arm_ik_rotation,
            smooth_arm_align_weight: ik.smooth_arm_align_weight,
        }
    }
}

/// A chain of nodes from an avatar's root down to a bone, with the world transform of each.
#[derive(Debug, Clone)]
pub struct Chain {
    pub local: Vec<Trs>,
    world: Vec<Trs>,
}

impl Chain {
    pub fn new(local: Vec<Trs>) -> Self {
        let mut c = Self {
            world: Vec::with_capacity(local.len()),
            local,
        };
        c.update(0);
        c
    }

    /// World transforms from node `from` down, after a local change there.
    pub fn update(&mut self, from: usize) {
        self.world.truncate(from);
        for i in from..self.local.len() {
            let w = match i {
                0 => self.local[0],
                _ => self.world[i - 1].mul_transform(self.local[i]),
            };
            self.world.push(w);
        }
    }

    pub fn world(&self, i: usize) -> Trs {
        self.world[i]
    }

    /// Turns node `i` so that its world rotation is `q`.
    pub fn set_world_rotation(&mut self, i: usize, q: Quat) {
        let parent = if i == 0 {
            Quat::IDENTITY
        } else {
            self.world[i - 1].rotation
        };
        self.local[i].rotation = (parent.inverse() * q).normalize();
        self.update(i);
    }
}

/// `PlayerIK.RotateAimArm` / `RotateAimHand` for the bone `i` of `chain`: turn it so that the
/// weapon's aim reference points at `aim.point`. `socket` is the node the weapon hangs from.
#[allow(clippy::too_many_arguments)]
fn align(
    chain: &mut Chain,
    i: usize,
    socket: usize,
    aim: &Aim,
    settings: &Settings,
    state: &mut (Quat, Quat),
    weight: f32,
    within: bool,
) {
    let weapon = chain.world(socket).mul_transform(aim.hold);
    let reference = weapon.mul_transform(aim.aim_reference);
    // The reference's forward: +Z, which a mirror along X leaves where it is.
    let forward = reference.rotation * Vec3::Z;
    let direction = aim.point - reference.translation;
    let bone = chain.world(i).rotation.inverse();
    let goal = from_to(bone * forward, bone * direction);
    if !goal.is_nan() {
        state.1 = goal;
    }
    if within {
        let t = (settings.smooth_arm_ik_rotation * (0.001 + aim.dt)).min(1.0);
        state.0 = state.0.lerp(state.1, t);
    }
    if !state.0.is_nan() {
        let turn = euler_scaled(state.0, weight * aim.upper_time);
        chain.local[i].rotation = (chain.local[i].rotation * turn).normalize();
        chain.update(i);
    }
}

/// `vIKSolver.GetHintPosition`: the elbow for a two-bone chain whose hand has to reach `end`.
fn hint(root: Vec3, end: Vec3, l1: f32, l2: f32, bend: Vec3) -> Vec3 {
    let mut v = end - root;
    let mut d = v.length();
    let longest = (l1 + l2) * 0.999;
    if d > longest {
        v = v.normalize() * longest;
        d = longest;
    }
    let shortest = (l1 - l2).abs() * 1.001;
    if d < shortest {
        v = v.normalize_or(Vec3::X) * shortest;
        d = shortest;
    }
    let along = (d * d + l1 * l1 - l2 * l2) * 0.5 / d;
    let off = (l1 * l1 - along * along).max(0.0).sqrt();
    let side = v.cross(bend.cross(v));
    root + along * v.normalize_or(Vec3::X) + off * side.normalize_or(Vec3::Y)
}

/// `vIKSolver.SetIKPosition` + `SetIKRotation`: the upper arm `root`, forearm `mid` and hand `end` of
/// `chain` reach for `target` (position and rotation) with `weight`.
fn reach(chain: &mut Chain, [root, mid, end]: [usize; 3], target: Trs, weight: f32) {
    if weight <= 0.0 {
        return;
    }
    let p = |c: &Chain, i: usize| c.world(i).translation;
    let (r, m, e) = (p(chain, root), p(chain, mid), p(chain, end));
    // Without a hint object the bend points where the arm already bends.
    let bend = (e - r).cross((e - r).cross(e - m));
    let (l1, l2) = ((m - r).length(), (e - m).length());
    let elbow = hint(r, target.translation, l1, l2, bend);
    let q = chain.world(root).rotation;
    let goal = from_to(m - r, elbow - r) * q;
    if !goal.is_nan() {
        chain.set_world_rotation(root, q.slerp(goal, weight));
        let q = chain.world(mid).rotation;
        let goal = from_to(p(chain, end) - p(chain, mid), target.translation - elbow) * q;
        chain.set_world_rotation(mid, q.slerp(goal, weight));
    }
    let q = chain.world(end).rotation;
    chain.set_world_rotation(end, q.slerp(target.rotation, weight));
}

/// One frame of `PlayerIK.LateUpdate` for one avatar. `right` is the chain down to the hand socket (its
/// last node), with the upper arm, forearm and hand at `right_arm`; `left` the left arm's chain, bones at
/// `left_arm`. Both chains hold the animated pose on entry and the corrected one on exit.
#[allow(clippy::too_many_arguments)]
pub fn step(
    state: &mut State,
    aim: &Aim,
    settings: &Settings,
    right: &mut Chain,
    right_arm: [usize; 3],
    left: &mut Chain,
    left_arm: [usize; 3],
) {
    let socket = right.local.len() - 1;
    // `LateUpdate` only runs the IK while the aim pose is on; nothing is touched, and nothing is
    // remembered anew, otherwise (so the corrections go at once when the pose ends and the weights
    // stay where they were, as in the original).
    if !aim.posed {
        return;
    }
    state.arm_weight +=
        (1.0 - state.arm_weight) * (settings.smooth_arm_align_weight * aim.dt).min(1.0);
    // The aim has to be within `_maxAimAngle` of where the body faces (the original measures from the head).
    let upper = right.world(right_arm[0]).translation;
    let within =
        (aim.point - upper).angle_between(aim.forward).to_degrees() <= settings.max_aim_angle;
    let active = state.arm_weight > 0.1;
    if active && aim.align_arm {
        let mut s = (state.arm_turn, state.arm_goal);
        align(
            right,
            right_arm[0],
            socket,
            aim,
            settings,
            &mut s,
            state.arm_weight,
            within,
        );
        (state.arm_turn, state.arm_goal) = s;
    } else {
        state.arm_turn = Quat::IDENTITY;
    }
    if active && aim.align_hand {
        let mut s = (state.hand_turn, state.hand_goal);
        align(
            right,
            right_arm[2],
            socket,
            aim,
            settings,
            &mut s,
            state.arm_weight,
            within,
        );
        (state.hand_turn, state.hand_goal) = s;
    } else {
        state.hand_turn = Quat::IDENTITY;
    }
    // `UpdateArmsIK`: the weight rises at 10 and falls at 25 per second.
    let rate = if aim.support { 10.0 } else { 25.0 };
    let goal = f32::from(u8::from(aim.support));
    state.support_weight += (goal - state.support_weight) * (rate * aim.dt).min(1.0);
    if state.support_weight > 0.0 {
        let weapon = right.world(socket).mul_transform(aim.hold);
        let target = weapon.mul_transform(aim.hand_ik_target);
        left.update(0);
        reach(left, left_arm, target, state.support_weight);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        a.abs_diff_eq(b, 1e-3)
    }

    #[test]
    fn angles_wrap_into_half_a_turn() {
        let e = normalize_angle(Vec3::new(350.0, 190.0, -190.0));
        assert!(close(e, Vec3::new(-10.0, -170.0, 170.0)), "{e}");
        assert!(close(
            normalize_angle(Vec3::new(180.0, 0.0, -180.0)),
            Vec3::new(180.0, 0.0, 180.0)
        ));
    }

    #[test]
    fn scaling_the_euler_angles_scales_the_turn() {
        let q = Quat::from_euler(EulerRot::YXZ, 0.4, -0.3, 0.2);
        assert!(euler_scaled(q, 1.0).angle_between(q) < 1e-4);
        assert!(euler_scaled(q, 0.0).angle_between(Quat::IDENTITY) < 1e-6);
        // Half the angles of a single-axis turn is half the turn.
        let half = euler_scaled(Quat::from_rotation_y(1.0), 0.5);
        assert!(half.angle_between(Quat::from_rotation_y(0.5)) < 1e-5);
    }

    #[test]
    fn a_zero_vector_has_no_turn() {
        assert_eq!(from_to(Vec3::ZERO, Vec3::X), Quat::IDENTITY);
        assert!(from_to(Vec3::X, Vec3::Y)
            .mul_vec3(Vec3::X)
            .abs_diff_eq(Vec3::Y, 1e-5));
    }

    fn at(x: f32, y: f32, z: f32) -> Trs {
        Trs {
            translation: Vec3::new(x, y, z),
            ..Trs::IDENTITY
        }
    }

    /// A made-up arm: root at the origin, a shoulder, a slightly bent elbow and a hand a metre apart, the
    /// weapon socket at the hand; the weapon's aim reference points along +Z.
    fn arm() -> Chain {
        Chain::new(vec![
            Trs::IDENTITY,
            Trs::IDENTITY,
            at(1.0, 0.0, 0.0),
            at(1.0, 0.0, 0.3),
            at(1.0, 0.0, 0.0),
        ])
    }

    fn aim_at(point: Vec3) -> Aim {
        Aim {
            point,
            posed: true,
            hold: Trs::IDENTITY,
            aim_reference: Trs::IDENTITY,
            hand_ik_target: at(0.0, 0.0, 0.0),
            align_hand: false,
            align_arm: true,
            support: false,
            forward: Vec3::Z,
            upper_time: 1.0,
            dt: 1.0,
        }
    }

    const SETTINGS: Settings = Settings {
        max_aim_angle: 90.0,
        smooth_arm_ik_rotation: 30.0,
        smooth_arm_align_weight: 4.0,
    };

    #[test]
    fn the_upper_arm_turns_the_weapon_onto_the_aim() {
        // Aim up and ahead; weight 1 and no smoothing (a long frame) so the turn lands at once.
        let aim = aim_at(Vec3::new(0.0, 50.0, 50.0));
        let mut state = State {
            arm_weight: 1.0,
            ..State::default()
        };
        let mut right = arm();
        let mut left = arm();
        step(
            &mut state,
            &aim,
            &SETTINGS,
            &mut right,
            [2, 3, 4],
            &mut left,
            [2, 3, 4],
        );
        let reference = right.world(4).mul_transform(aim.aim_reference);
        let forward = reference.rotation * Vec3::Z;
        let want = (aim.point - reference.translation).normalize();
        assert!(forward.angle_between(want) < 0.05, "{forward} vs {want}");
    }

    #[test]
    fn nothing_is_turned_without_the_aim_pose() {
        let mut aim = aim_at(Vec3::new(0.0, 50.0, 50.0));
        aim.posed = false;
        let (mut right, mut left) = (arm(), arm());
        let before = right.local.clone();
        let mut state = State {
            arm_weight: 1.0,
            ..State::default()
        };
        step(
            &mut state,
            &aim,
            &SETTINGS,
            &mut right,
            [2, 3, 4],
            &mut left,
            [2, 3, 4],
        );
        assert_eq!(right.local, before);
        assert_eq!(state.arm_weight, 1.0, "the weight stays where it was");
    }

    #[test]
    fn an_aim_behind_the_body_is_not_followed() {
        // 180 degrees from where the body faces: past the 90 degree limit, the turn stays where it was.
        let aim = aim_at(Vec3::new(0.0, 0.0, -50.0));
        let (mut right, mut left) = (arm(), arm());
        let mut state = State {
            arm_weight: 1.0,
            ..State::default()
        };
        step(
            &mut state,
            &aim,
            &SETTINGS,
            &mut right,
            [2, 3, 4],
            &mut left,
            [2, 3, 4],
        );
        assert_eq!(state.arm_turn, Quat::IDENTITY);
    }

    #[test]
    fn the_support_hand_reaches_the_grip() {
        // A target within reach of the left arm, off to the side.
        let mut aim = aim_at(Vec3::Z);
        aim.align_arm = false;
        aim.support = true;
        aim.hand_ik_target = at(-1.0, 0.5, 0.5);
        let (mut right, mut left) = (arm(), arm());
        let mut state = State {
            arm_weight: 1.0,
            support_weight: 1.0,
            ..State::default()
        };
        step(
            &mut state,
            &aim,
            &SETTINGS,
            &mut right,
            [2, 3, 4],
            &mut left,
            [2, 3, 4],
        );
        let hand = left.world(4).translation;
        let weapon = right.world(4).mul_transform(aim.hold);
        let target = weapon.mul_transform(aim.hand_ik_target).translation;
        assert!(hand.distance(target) < 0.05, "{hand} vs {target}");
    }
}
