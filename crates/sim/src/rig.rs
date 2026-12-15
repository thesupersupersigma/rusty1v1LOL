//! Where the animation puts a body (Task 23, `docs/port/sim.md` "Hitboxes"). [`Anim`] runs the player's Animator
//! for one avatar from the sim's state and events: the client draws what it gives, and [`step`] poses the bones
//! with it every tick and stands the hit colliders on them, as the original's bone colliders follow its Animator
//! and `PlayerIK` frame by frame.
//!
//! The poses are the world's own ([`crate::World::rigs`]), not part of [`crate::world::WorldState`]: nothing but
//! hits reads them, and hits are the server's (`docs/port/netcode.md` §5), so they are neither sent nor hashed. A
//! client's world animates its own, for its prediction.
use glam::{Quat, Vec2, Vec3};
use rusty1v1_data::animator::{AnimatorFile, WeaponGrip};
use rusty1v1_data::combat::ChannelType;
use rusty1v1_data::hit_poses::{nlerp, HitPosesFile};
use rusty1v1_data::locker::{Emote, EmoteKind};
use rusty1v1_data::DataPack;
use std::f32::consts::PI;
use std::sync::{Arc, OnceLock};

use crate::animator::{self, Animator, Body, Cue, Driver, Graph, Params};
use crate::event::SimEvent;
use crate::ik::{self, Chain, Trs};
use crate::player::{Avatar, AvatarKind, HitCapsule};
use crate::world::{EntityId, World};

/// One avatar's Animator with what drives it.
#[derive(Debug, Clone, PartialEq)]
pub struct Anim {
    pub animator: Animator,
    pub params: Params,
    pub driver: Driver,
    /// The emote (`locker.ron` index, start tick) the animator last started (Task 13).
    emote: Option<(u16, u64)>,
}

/// This tick's animation cues per avatar from the sim's events, and who (re)spawned: a new `PolyPlayer`
/// (`player.md` §6.2), so a fresh animator.
pub fn cues(w: &World, events: &[SimEvent]) -> (Vec<(EntityId, Cue)>, Vec<EntityId>) {
    let (mut cues, mut fresh) = (Vec::new(), Vec::new());
    for e in events {
        match *e {
            // An ability performed: its trigger on the Abilities layer (`animator::ability_trigger`).
            SimEvent::Ability {
                player,
                what: crate::abilities::AbilityEvent::Used { slot },
            } => {
                let class = crate::abilities::kit(w, player)
                    .and_then(|k| k.slots.get(usize::from(slot))?.ability)
                    .and_then(|a| crate::abilities::class_of(w, a));
                if let Some(c) = class {
                    cues.push((player, Cue::Ability(c)));
                }
            }
            SimEvent::ShotFired { player, .. } => cues.push((player, Cue::Shot)),
            SimEvent::ReloadStarted { player, .. } => cues.push((player, Cue::Reload)),
            SimEvent::Jumped { player } => cues.push((player, Cue::Jump)),
            SimEvent::ChannelStarted { player, .. } if !charging(w, player) => {
                cues.push((player, Cue::Drink))
            }
            // The railgun's shot keeps its pose.
            SimEvent::ChannelEnded { player, used, .. } if !(used && charges(w, player)) => {
                cues.push((player, Cue::ChannelEnd))
            }
            SimEvent::Respawned { player, .. } | SimEvent::Spawned { player, .. } => {
                fresh.push(player)
            }
            _ => {}
        }
    }
    (cues, fresh)
}

/// The weapon in `a`'s hands (an index of `cfg.kit`): none while building or downed.
pub fn held(a: &Avatar) -> Option<usize> {
    a.weapons
        .get(usize::from(a.slot))
        .filter(|_| a.building.is_none() && a.downed.is_none())
        .map(|s| s.def)
}

/// Does `id` hold a weapon that charges (the railgun)?
fn charges(w: &World, id: EntityId) -> bool {
    let def = w.avatar(id).and_then(held).map(|d| &w.cfg.kit[d]);
    def.is_some_and(|d| d.has_channel_time && d.channel_type == ChannelType::Railgun)
}

/// Is `id`'s railgun charging?
pub fn charging(w: &World, id: EntityId) -> bool {
    w.avatar(id).is_some_and(|a| a.channel.is_some()) && charges(w, id)
}

impl Anim {
    pub fn new(g: &Graph) -> Self {
        Self {
            animator: Animator::new(g),
            params: g.defaults(),
            driver: Driver::default(),
            emote: None,
        }
    }

    /// `dt` seconds of avatar `a`, which faces `yaw`.
    pub fn advance(&mut self, g: &Graph, w: &World, a: &Avatar, yaw: f32, cues: &[Cue], dt: f32) {
        let turn = Quat::from_rotation_y(yaw);
        let (fwd, right) = (turn * Vec3::NEG_Z, turn * Vec3::X);
        let kit = crate::abilities::kit(w, a.id);
        let body = Body {
            local_vel: Vec2::new(a.vel.dot(right), a.vel.dot(fwd)),
            vertical_vel: a.vel.y,
            // Dummies are static targets the sim never grounds (`sim.md`, (inferred) list).
            grounded: a.grounded || a.kind != AvatarKind::Human,
            crouched: a.crouched,
            crawling: a.downed.is_some(),
            weapon: held(a).map(|d| (d, &w.cfg.kit[d].animation)),
            aiming: a.aim.aiming,
            sprint_speed: w.cfg.player.movement.strafe_sprint_speed,
            power_up: kit.is_some_and(|k| k.power_up) && crate::abilities::channeling(w, a.id),
            aqua_cannon: kit.is_some_and(|k| {
                k.slots.iter().any(|s| {
                    s.activated
                        && s.ability.and_then(|x| crate::abilities::class_of(w, x))
                            == Some(crate::abilities::Class::AquaCannon)
                })
            }),
            dive: a.dive,
            charging: charging(w, a.id),
            reviving: w.avatars.iter().any(|v| {
                v.downed
                    .and_then(|d| d.revive)
                    .is_some_and(|(by, _)| by == a.id)
            }),
        };
        if let Some((state, fade)) =
            animator::drive(g, &mut self.params, &mut self.driver, &body, cues, dt)
        {
            self.animator.cross_fade(g, 0, state, fade);
        }
        let playing = a.emote.map(|e| (e.emote, e.start));
        if playing != self.emote {
            self.emote = playing;
            let def = a.emote.and_then(|e| w.cfg.emotes.get(usize::from(e.emote)));
            self.emote(g, def, true);
        }
        let speed = Vec2::new(a.vel.x, a.vel.z).length();
        let rate = animator::locomotion_rate(speed, self.animator.ground_speed(g, &self.params));
        self.animator.step(g, &mut self.params, dt, rate);
    }

    /// The emotes layer when the emote changes (`EmoteManager`, `docs/port/skins.md` §8): a dance starts
    /// at once (`EmoteUtils.PlayEmote`: `Animator.Play(MainAnimationName, 5, 0)`; in a match a sticker plays no
    /// animation, it shows over the head, the client's `emote_view.rs`); the emote over, the layer gets `StopEmote`
    /// unless it is back in `Default` already (`WaitForAnimationToStart`, `EmoteManager.cs:240-252`).
    pub fn emote(&mut self, g: &Graph, def: Option<&Emote>, in_match: bool) {
        let Some(l) = g.layer("FullBodyOverride") else {
            return;
        };
        match def {
            Some(d) if !in_match || d.kind == EmoteKind::Dance => {
                self.animator.cross_fade(g, l, &d.state, 0.0);
            }
            Some(_) => {}
            None => {
                if g.state_path(l, self.animator.state(l)) != "Default" {
                    self.params.trigger(g, "StopEmote");
                }
            }
        }
    }
}

/// The layers from the bottom up as Unity blends them: [`animator::LAYERS`] keeps Abilities, its layer 2, last.
const ORDER: [&str; 6] = [
    "Base Layer",
    "UpperBody",
    "Abilities",
    "PickaxeLayer",
    "Shot",
    "FullBodyOverride",
];

/// What every avatar's pose is made of, from the data pack; read-only, shared by the config's copies.
#[derive(Debug)]
pub struct Def {
    pub graph: Graph,
    poses: Arc<HitPosesFile>,
    /// The clip of each of the graph's leaves.
    clips: Vec<usize>,
    /// Each bone's body part ([`animator::part`]).
    parts: Vec<u32>,
    /// [`ORDER`] as indices of the graph's layers.
    order: Vec<usize>,
    /// Each bone collider's Unity layer and whether it is the head (`player.hit`).
    kinds: Vec<(u8, bool)>,
    /// The bones from the hips to the weapon's socket and to the left hand, and the arms' places in them.
    right: Vec<usize>,
    left: Vec<usize>,
    arms: [[usize; 3]; 2],
    grips: Vec<WeaponGrip>,
    ik: ik::Settings,
}

impl Def {
    pub fn new(data: &DataPack) -> Result<Self, String> {
        let (anim, poses) = (&data.animator, data.hit_poses.clone());
        let graph = Graph::new(anim, &animator::LAYERS)?;
        let clips = graph
            .leaves
            .iter()
            .map(|l| {
                let name = l.asset();
                poses
                    .clip(&name)
                    .ok_or_else(|| format!("hit_poses: no clip {name:?}"))
            })
            .collect::<Result<_, _>>()?;
        let mut parts: Vec<u32> = Vec::new();
        for b in &poses.bones {
            parts.push(animator::part(&b.name, b.parent.map(|p| parts[p])));
        }
        let order = ORDER
            .iter()
            .map(|l| {
                graph
                    .layer(l)
                    .ok_or_else(|| format!("animator: no layer {l}"))
            })
            .collect::<Result<_, _>>()?;
        let kinds = poses
            .colliders
            .iter()
            .map(|c| {
                let mut known = data.player.hit.standing.colliders.iter();
                known
                    .find(|h| h.name == c.name)
                    .map(|h| (h.layer, h.head))
                    .ok_or_else(|| format!("hit_poses: player.hit has no collider {}", c.name))
            })
            .collect::<Result<_, _>>()?;
        let bone = |name: &str| {
            poses
                .bone(name)
                .ok_or_else(|| format!("hit_poses: no bone {name}"))
        };
        let chain = |last: usize| {
            let mut up = vec![last];
            while let Some(p) = poses.bones[up[up.len() - 1]].parent {
                up.push(p);
            }
            up.reverse();
            up
        };
        let (right, left) = (chain(bone("defaultHandler")?), chain(bone("Hand_L")?));
        let arm = |chain: &[usize], side: &str| -> Result<[usize; 3], String> {
            let mut out = [0; 3];
            for (o, name) in out.iter_mut().zip(["Shoulder", "Elbow", "Hand"]) {
                let b = bone(&format!("{name}_{side}"))?;
                // The chains start with the body itself.
                *o = 1 + chain
                    .iter()
                    .position(|&c| c == b)
                    .ok_or_else(|| format!("hit_poses: {name}_{side} is not above the hand"))?;
            }
            Ok(out)
        };
        let arms = [arm(&right, "R")?, arm(&left, "L")?];
        Ok(Self {
            clips,
            parts,
            order,
            kinds,
            right,
            left,
            arms,
            grips: anim.grips.clone(),
            ik: ik::Settings::new(&anim.ik),
            graph,
            poses,
        })
    }

    /// The bones' rotations under their parents and the hips' place, for the clips `anim` plays.
    fn pose(&self, anim: &Anim) -> (Vec<Quat>, Vec3) {
        let file = &*self.poses;
        let n = file.bones.len();
        let playing = anim.animator.poses(&self.graph, &anim.params);
        let (mut turns, mut hips) = (vec![Quat::IDENTITY; n], Vec3::ZERO);
        for &l in &self.order {
            let layer = &self.graph.layers[l];
            let mine = || {
                playing
                    .iter()
                    .filter(|p| self.graph.leaves[p.leaf].layer == l)
            };
            let total: f32 = mine().map(|p| p.weight).sum();
            if total <= 1e-4 {
                continue;
            }
            // The layer's own clips: their rotations averaged by weight, the same way round.
            let (mut sum, mut place) = (vec![Quat::from_xyzw(0.0, 0.0, 0.0, 0.0); n], Vec3::ZERO);
            for p in mine() {
                let clip = &file.clips[self.clips[p.leaf]];
                let k = p.weight / total;
                let mut from = Vec::new();
                let mut start = Vec3::ZERO;
                if layer.additive {
                    start = clip.sample(file, 0.0, |_, q| from.push(q));
                }
                let at = clip.sample(file, p.seconds, |i, q| {
                    let q = from.get(i).map_or(q, |f| q * f.inverse());
                    let q = if sum[i].dot(q) < 0.0 { -q } else { q };
                    sum[i] += q * k;
                });
                place += (at - start) * k;
            }
            let (weight, has) = (total.min(1.0), |part: u32| {
                l == self.order[0] || layer.mask.iter().any(|&m| m as u32 == part)
            });
            for i in (0..n).filter(|&i| has(self.parts[i])) {
                let q = sum[i].normalize();
                turns[i] = if layer.additive {
                    (nlerp(Quat::IDENTITY, q, weight) * turns[i]).normalize()
                } else {
                    nlerp(turns[i], q, weight)
                };
            }
            if has(self.parts[0]) {
                hips = if layer.additive {
                    hips + place * weight
                } else {
                    hips.lerp(place, weight)
                };
            }
        }
        (turns, hips)
    }

    /// The skeleton's root in the body's frame: it faces +Z in its mirrored space (`docs/port/coordinates.md`).
    fn body(&self) -> Trs {
        Trs {
            rotation: Quat::from_rotation_y(PI),
            scale: Vec3::splat(self.poses.scale),
            ..Trs::IDENTITY
        }
    }

    /// Bone `b` under its parent.
    fn local(&self, turns: &[Quat], hips: Vec3, b: usize) -> Trs {
        let rest = self.poses.bones[b].position;
        Trs {
            translation: if b == 0 { hips } else { rest },
            rotation: turns[b],
            scale: Vec3::ONE,
        }
    }

    /// Every bone in the body's frame.
    fn world(&self, turns: &[Quat], hips: Vec3) -> Vec<Trs> {
        let mut world: Vec<Trs> = Vec::with_capacity(turns.len());
        for (i, b) in self.poses.bones.iter().enumerate() {
            let parent = b.parent.map_or(self.body(), |p| world[p]);
            world.push(parent.mul_transform(self.local(turns, hips, i)));
        }
        world
    }

    /// Every collider of `a` in the body's frame, its bones in that pose.
    fn colliders(&self, w: &World, a: &Avatar, turns: &[Quat], hips: Vec3) -> Vec<HitCapsule> {
        // The colliders of the body itself (the root's, the legs', the crawl's) stand by the stance.
        (a.hit_stance(&w.cfg).colliders.iter())
            .filter(|c| !self.poses.colliders.iter().any(|b| b.name == c.name))
            .map(HitCapsule::from)
            .chain(self.on_bones(&self.world(turns, hips)))
            .collect()
    }

    /// The bone colliders on those bones.
    fn on_bones<'a>(&'a self, world: &'a [Trs]) -> impl Iterator<Item = HitCapsule> + 'a {
        let all = self.poses.colliders.iter().zip(&self.kinds);
        all.map(|(c, &(layer, head))| HitCapsule {
            a: world[c.bone].transform_point(c.a),
            b: world[c.bone].transform_point(c.b),
            r: c.radius,
            head,
            layer,
        })
    }
}

/// No collider of a body in any clip reaches further than this from [`MIDDLE`] above its transform (test
/// `no_pose_reaches_past_the_sphere_casts_look_in`): casts that stay out of that sphere need no pose.
pub const REACH: f32 = 2.0;
pub const MIDDLE: f32 = 0.75;

/// One avatar's pose.
#[derive(Debug, Clone)]
pub struct Rig {
    anim: Anim,
    ik: ik::State,
    /// Every collider a shot can hit, from the body's transform, facing -Z (turned with the body's yaw when it
    /// is read: the body follows the camera). Worked out when the first cast of the tick comes near, or at once
    /// while the aim IK runs, which remembers.
    colliders: OnceLock<Vec<HitCapsule>>,
}

/// The rigs by avatar id, and the tick they were last stepped for.
#[derive(Debug, Clone, Default)]
pub struct Rigs {
    tick: u64,
    rigs: Vec<Rig>,
}

impl Rigs {
    pub fn get(&self, id: EntityId) -> Option<&Rig> {
        self.rigs.get(id as usize)
    }
}

/// After everyone acted: every living avatar's animation goes on by one tick, and its colliders with it.
pub fn step(w: &mut World, events: &[SimEvent]) {
    // A client's prediction runs the same ticks again and again: the animation takes each once.
    if w.tick < w.rigs.tick {
        return;
    }
    let mut rigs = std::mem::take(&mut w.rigs.rigs);
    let def = w.cfg.rig.clone();
    let new = || Rig {
        anim: Anim::new(&def.graph),
        ik: ik::State::default(),
        colliders: OnceLock::new(),
    };
    rigs.resize_with(w.avatars.len(), new);
    let (cues, fresh) = cues(w, events);
    for (a, rig) in w.avatars.iter().zip(&mut rigs) {
        if fresh.contains(&a.id) {
            *rig = new();
        }
        if !a.alive {
            continue;
        }
        let mine: Vec<Cue> = cues.iter().filter(|c| c.0 == a.id).map(|c| c.1).collect();
        let yaw = a.view().0;
        rig.anim.advance(&def.graph, w, a, yaw, &mine, w.cfg.dt);
        rig.colliders = OnceLock::new();
        rig.aim(&def, w, a, yaw);
    }
    (w.rigs.rigs, w.rigs.tick) = (rigs, w.tick + 1);
}

impl Rig {
    /// The colliders of `a`, whose rig this is, on the bones of the last tick's pose.
    pub fn colliders(&self, def: &Def, w: &World, a: &Avatar) -> &[HitCapsule] {
        self.colliders.get_or_init(|| {
            let (turns, hips) = def.pose(&self.anim);
            def.colliders(w, a, &turns, hips)
        })
    }

    /// `PlayerIK` runs after the animation, only while the aim pose is on.
    fn aim(&mut self, def: &Def, w: &World, a: &Avatar, yaw: f32) {
        if !self.anim.driver.aim_pose() {
            return;
        }
        // Without the camera's collision, which would move a point 100 m away by a metre or two, mostly along
        // the view (inferred: under a degree at the arm).
        let eye = a.camera_eye(&w.cfg);
        let (look, pitch) = a.view();
        let view = crate::camera::rig(eye.pivot, look, pitch, eye.zoom);
        let Some(mut aim) = aim(
            w, a, &view, yaw, &def.grips, &self.anim, &def.graph, w.cfg.dt,
        ) else {
            return;
        };
        // Into the body's own frame.
        let back = Quat::from_rotation_y(-yaw);
        (aim.point, aim.forward) = (back * (aim.point - a.pos), Vec3::NEG_Z);
        let (mut turns, hips) = def.pose(&self.anim);
        let chain = |ids: &[usize]| {
            let locals = ids.iter().map(|&b| def.local(&turns, hips, b));
            Chain::new(std::iter::once(def.body()).chain(locals).collect())
        };
        let (mut right, mut left) = (chain(&def.right), chain(&def.left));
        let [ra, la] = def.arms;
        ik::step(&mut self.ik, &aim, &def.ik, &mut right, ra, &mut left, la);
        for (chain, ids, arm) in [(&right, &def.right, ra), (&left, &def.left, la)] {
            for i in arm {
                turns[ids[i - 1]] = chain.local[i].rotation;
            }
        }
        self.colliders = def.colliders(w, a, &turns, hips).into();
    }
}

/// What `PlayerIK` needs of `a`'s weapon and aim in world space, `None` when the held weapon has no IK. The aim
/// point is a long way along the forward of the avatar's camera, `view` (`PlayerIK.Update`), which the body
/// follows at `yaw`.
#[allow(clippy::too_many_arguments)]
pub fn aim(
    w: &World,
    a: &Avatar,
    view: &crate::camera::Camera,
    yaw: f32,
    grips: &[WeaponGrip],
    anim: &Anim,
    g: &Graph,
    dt: f32,
) -> Option<ik::Aim> {
    let def = &w.cfg.kit[held(a)?];
    let prefab = AnimatorFile::grip_prefab(def.weapon_type)?;
    let grip = grips.iter().find(|g| g.prefab == prefab)?;
    let flags = &def.animation;
    if !(flags.align_right_hand_to_aim
        || flags.align_right_upper_arm_to_aim
        || flags.use_ik_on_aiming)
    {
        return None;
    }
    Some(ik::Aim {
        point: view.position + view.forward * ik::AIM_DISTANCE,
        posed: anim.driver.aim_pose(),
        hold: ik::hold(grip),
        aim_reference: ik::mirrored(&grip.aim_reference),
        hand_ik_target: ik::mirrored(&grip.hand_ik_target),
        align_hand: flags.align_right_hand_to_aim,
        align_arm: flags.align_right_upper_arm_to_aim,
        support: flags.use_ik_on_aiming && !flags.disable_ik_on_shot,
        forward: Quat::from_rotation_y(yaw) * Vec3::NEG_Z,
        upper_time: g
            .layer("UpperBody")
            .map_or(1.0, |l| anim.animator.time(l))
            .clamp(0.0, 1.0),
        dt,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> DataPack {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/original");
        DataPack::load_dir(std::path::Path::new(dir)).unwrap()
    }

    /// `player.hit` was placed by another program (`tools/scripts/player_hit_colliders.py`) from the same bake:
    /// the first frame of each stance's clip must put every collider where it did.
    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn the_bones_stand_where_the_reference_poses_have_them() {
        let d = data();
        let def = Def::new(&d).unwrap();
        for (clip, stance) in [
            ("IdleUnarmed", &d.player.hit.standing),
            ("Crouch_Idle", &d.player.hit.crouched),
            ("crawling_idle", &d.player.hit.downed),
            ("DiveFast", &d.player.hit.diving),
            ("Gliding", &d.player.hit.gliding),
        ] {
            let file = &def.poses;
            let mut turns = Vec::new();
            let hips = file.clips[file.clip(clip).unwrap()].sample(file, 0.0, |_, q| turns.push(q));
            let world = def.world(&turns, hips);
            for (c, got) in file.colliders.iter().zip(def.on_bones(&world)) {
                let want = stance.colliders.iter().find(|h| h.name == c.name).unwrap();
                let off = got.a.distance(want.a).max(got.b.distance(want.b));
                assert!(off < 2e-3, "{clip} {}: off by {off}", c.name);
                assert!((got.r - want.radius).abs() < 1e-4, "{clip} {}", c.name);
            }
        }
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn no_pose_reaches_past_the_sphere_casts_look_in() {
        let d = data();
        let def = Def::new(&d).unwrap();
        let file = &def.poses;
        let mut far = (0.0, "");
        for c in &file.clips {
            for f in 0..c.frames {
                let mut turns = Vec::new();
                let hips = c.sample(file, f32::from(f) / file.fps, |_, q| turns.push(q));
                for h in def.on_bones(&def.world(&turns, hips)) {
                    let off = |p: Vec3| p.distance(Vec3::Y * MIDDLE) + h.r;
                    let at = off(h.a).max(off(h.b));
                    if at > far.0 {
                        far = (at, &c.name);
                    }
                }
            }
        }
        // The aim IK stretches an arm at most as far as a clip does: a hand's breadth to spare.
        println!("furthest {far:?}");
        assert!(far.0 < REACH - 0.1, "{far:?}");
    }
}
