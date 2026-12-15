//! The player's Animator, run from data: `animator.ron`'s `PlayerAnimator` graph (states, blend
//! trees, transitions, layer masks; `docs/port/character.md` §2) with the parameters the original
//! sets from gameplay, driven here from the sim state and its events. Two users: the client draws its
//! output (clip weights and times per layer) with a Bevy animation graph, and [`crate::rig`] stands the hit
//! colliders where it puts the bones (Task 23; until then this file was the client's).
//!
//! Unity rules followed (Mecanim): Any State transitions are checked before the current state's,
//! the first whose conditions hold wins; a transition with neither conditions nor an exit time
//! never fires (Unity ignores it); triggers stay set until a transition uses them; while a
//! transition runs nothing interrupts it (every transition here has `interruption_source` 0);
//! a blend tree's length is its children's lengths averaged by weight.
use glam::Vec2;
use rusty1v1_data::animator::{
    AnimatorFile, BlendType, BodyPart, Condition, ConditionMode, Motion, ParameterValue, Transition,
};
use rusty1v1_data::combat::WeaponAnimation;
use std::collections::HashMap;

/// Layers this port runs. FullBodyOverride plays the emotes (Task 13); Abilities the champions' poses (Task 16:
/// `PowerUp` while channelling, one trigger per ability, [`ability_trigger`]). Abilities comes last here so the
/// other layers keep their indices; the character's graph puts it between UpperBody and the layers above it, as
/// Unity's layer 2 (`character.rs`).
pub const LAYERS: [&str; 6] = [
    "Base Layer",
    "UpperBody",
    "Shot",
    "PickaxeLayer",
    "FullBodyOverride",
    "Abilities",
];

/// One clip under one state (a blend tree's leaf): the unit the renderer weighs and times.
#[derive(Debug, Clone, PartialEq)]
pub struct Leaf {
    /// Index into [`Graph::layers`].
    pub layer: usize,
    pub clip: String,
    pub time_scale: f32,
    pub cycle_offset: f32,
    /// A mirrored blend-tree child: it plays the clip's mirror image, `<clip>@mirror` in `character.glb`
    /// (Bevy cannot mirror a clip at run time; `charbake --mirror` makes the copies).
    pub mirror: bool,
    pub length: f32,
    pub looping: bool,
    pub ground_speed: f32,
}

impl Leaf {
    /// The animation in `character.glb` this leaf plays.
    pub fn asset(&self) -> String {
        if self.mirror {
            format!("{}@mirror", self.clip)
        } else {
            self.clip.clone()
        }
    }
}

#[derive(Debug, Clone)]
struct Cond {
    param: usize,
    mode: ConditionMode,
    threshold: f32,
}

#[derive(Debug, Clone)]
struct Trans {
    conds: Vec<Cond>,
    to: Vec<(Vec<Cond>, usize)>,
    duration: f32,
    fixed: bool,
    offset: f32,
    exit_time: Option<f32>,
    to_self: bool,
}

#[derive(Debug, Clone)]
enum Node {
    Leaf(usize),
    Tree {
        kind: BlendType,
        x: usize,
        y: Option<usize>,
        children: Vec<(Node, f32, Vec2)>,
    },
}

#[derive(Debug, Clone)]
struct State {
    path: String,
    motion: Option<Node>,
    speed: f32,
    speed_param: Option<usize>,
    transitions: Vec<Trans>,
}

#[derive(Debug, Clone)]
pub struct Layer {
    pub name: String,
    pub additive: bool,
    pub mask: Vec<rusty1v1_data::animator::BodyPart>,
    states: Vec<State>,
    default: usize,
    any: Vec<Trans>,
}

/// The compiled graph, shared by every character.
#[derive(Debug, Clone)]
pub struct Graph {
    pub layers: Vec<Layer>,
    pub leaves: Vec<Leaf>,
    params: Vec<(String, ParameterValue)>,
    index: HashMap<String, usize>,
}

impl Graph {
    /// Compiles `layers` of `file`; errors name what is missing.
    pub fn new(file: &AnimatorFile, layers: &[&str]) -> Result<Self, String> {
        let params: Vec<_> = file
            .parameters
            .iter()
            .map(|p| (p.name.clone(), p.value))
            .collect();
        let index: HashMap<_, _> = params
            .iter()
            .enumerate()
            .map(|(i, p)| (p.0.clone(), i))
            .collect();
        let param = |n: &str| {
            index
                .get(n)
                .copied()
                .ok_or_else(|| format!("animator: no parameter {n:?}"))
        };
        let conds = |c: &[Condition]| -> Result<Vec<Cond>, String> {
            c.iter()
                .map(|c| {
                    Ok(Cond {
                        param: param(&c.parameter)?,
                        mode: c.mode,
                        threshold: c.threshold,
                    })
                })
                .collect()
        };
        let mut g = Graph {
            layers: Vec::new(),
            leaves: Vec::new(),
            params: params.clone(),
            index: index.clone(),
        };
        for &name in layers {
            let l = file
                .layer(name)
                .ok_or_else(|| format!("animator: no layer {name:?}"))?;
            let li = g.layers.len();
            let m = &l.machine;
            let state_index = |p: &str| {
                m.states
                    .iter()
                    .position(|s| s.path == p)
                    .ok_or_else(|| format!("animator: no state {p:?}"))
            };
            let trans = |t: &Transition| -> Result<Trans, String> {
                Ok(Trans {
                    conds: conds(&t.conditions)?,
                    to: t
                        .to
                        .iter()
                        .map(|x| Ok((conds(&x.conditions)?, state_index(&x.state)?)))
                        .collect::<Result<_, String>>()?,
                    duration: t.duration,
                    fixed: t.fixed_duration,
                    offset: t.offset,
                    exit_time: t.exit_time,
                    to_self: t.can_transition_to_self,
                })
            };
            let mut states = Vec::new();
            for s in &m.states {
                let motion = match &s.motion {
                    Some(mo) => Some(g.node(file, li, mo, 1.0, 0.0, false, &param)?),
                    None => None,
                };
                states.push(State {
                    path: s.path.clone(),
                    motion,
                    speed: s.speed,
                    speed_param: s.speed_parameter.as_deref().map(param).transpose()?,
                    transitions: s.transitions.iter().map(trans).collect::<Result<_, _>>()?,
                });
            }
            g.layers.push(Layer {
                name: l.name.clone(),
                additive: l.blending == rusty1v1_data::animator::LayerBlending::Additive,
                mask: l.body_mask.clone(),
                default: state_index(&m.default_state)?,
                any: m.any_state.iter().map(trans).collect::<Result<_, _>>()?,
                states,
            });
        }
        Ok(g)
    }

    #[allow(clippy::too_many_arguments)]
    fn node(
        &mut self,
        file: &AnimatorFile,
        layer: usize,
        m: &Motion,
        time_scale: f32,
        cycle_offset: f32,
        mirror: bool,
        param: &dyn Fn(&str) -> Result<usize, String>,
    ) -> Result<Node, String> {
        Ok(match m {
            Motion::Clip(c) => {
                let info = file
                    .clip(c)
                    .ok_or_else(|| format!("animator: no clip {c:?}"))?;
                self.leaves.push(Leaf {
                    layer,
                    clip: c.clone(),
                    time_scale,
                    cycle_offset,
                    mirror,
                    length: info.length,
                    looping: info.looping,
                    ground_speed: info.ground_speed,
                });
                Node::Leaf(self.leaves.len() - 1)
            }
            Motion::BlendTree(t) => {
                if !matches!(
                    t.blend_type,
                    BlendType::Simple1D | BlendType::FreeformCartesian2D
                ) {
                    return Err(format!("animator: blend type {:?}", t.blend_type));
                }
                let mut children = Vec::new();
                for c in &t.children {
                    let n = self.node(
                        file,
                        layer,
                        &c.motion,
                        time_scale * c.time_scale,
                        cycle_offset + c.cycle_offset,
                        mirror ^ c.mirror,
                        param,
                    )?;
                    children.push((n, c.threshold, Vec2::from(c.position)));
                }
                Node::Tree {
                    kind: t.blend_type,
                    x: param(&t.parameter)?,
                    y: (!t.parameter_y.is_empty())
                        .then(|| param(&t.parameter_y))
                        .transpose()?,
                    children,
                }
            }
        })
    }

    pub fn param(&self, name: &str) -> Option<usize> {
        self.index.get(name).copied()
    }

    /// Parameter values at their defaults (triggers unset).
    pub fn defaults(&self) -> Params {
        Params(
            self.params
                .iter()
                .map(|(_, v)| match *v {
                    ParameterValue::Float(f) => f,
                    ParameterValue::Int(i) => i as f32,
                    ParameterValue::Bool(b) => f32::from(u8::from(b)),
                    ParameterValue::Trigger => 0.0,
                })
                .collect(),
        )
    }

    fn is_trigger(&self, p: usize) -> bool {
        self.params[p].1 == ParameterValue::Trigger
    }

    /// Path of a layer's state.
    pub fn state_path(&self, layer: usize, state: usize) -> &str {
        &self.layers[layer].states[state].path
    }

    /// The index of the layer called `name`.
    pub fn layer(&self, name: &str) -> Option<usize> {
        self.layers.iter().position(|l| l.name == name)
    }
}

/// Parameter values by index; bools and triggers are 0 or 1.
#[derive(Debug, Clone, PartialEq)]
pub struct Params(pub Vec<f32>);

impl Params {
    pub fn set(&mut self, g: &Graph, name: &str, v: f32) {
        if let Some(i) = g.param(name) {
            self.0[i] = v;
        }
    }

    pub fn get(&self, g: &Graph, name: &str) -> f32 {
        g.param(name).map_or(0.0, |i| self.0[i])
    }

    /// `SetTrigger`; an empty name (a weapon without that animation) does nothing.
    pub fn trigger(&mut self, g: &Graph, name: &str) {
        self.set(g, name, 1.0);
    }

    fn holds(&self, c: &Cond) -> bool {
        let v = self.0[c.param];
        match c.mode {
            ConditionMode::If => v != 0.0,
            ConditionMode::IfNot => v == 0.0,
            ConditionMode::Greater => v > c.threshold,
            ConditionMode::Less => v < c.threshold,
            ConditionMode::Equals => v == c.threshold,
            ConditionMode::NotEqual => v != c.threshold,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Playing {
    state: usize,
    /// Normalised time, not wrapped (loops count up).
    time: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Fade {
    to: Playing,
    elapsed: f32,
    duration: f32,
}

#[derive(Debug, Clone, PartialEq)]
struct LayerRun {
    now: Playing,
    fade: Option<Fade>,
}

/// One character's animator state.
#[derive(Debug, Clone, PartialEq)]
pub struct Animator {
    layers: Vec<LayerRun>,
}

/// A leaf's share this frame: `weight` within its layer (a layer's weights sum to its own weight,
/// 0..=1) and the clip time in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub leaf: usize,
    pub weight: f32,
    pub seconds: f32,
}

impl Animator {
    pub fn new(g: &Graph) -> Self {
        Self {
            layers: g
                .layers
                .iter()
                .map(|l| LayerRun {
                    now: Playing {
                        state: l.default,
                        time: 0.0,
                    },
                    fade: None,
                })
                .collect(),
        }
    }

    /// The state a layer is in (the destination while fading).
    pub fn state(&self, layer: usize) -> usize {
        let l = &self.layers[layer];
        l.fade.map_or(l.now.state, |f| f.to.state)
    }

    /// Normalised time of the state a layer is in (`AnimatorStateInfo.normalizedTime` of the current
    /// state: the one being left while a transition runs); not wrapped, loops count up.
    pub fn time(&self, layer: usize) -> f32 {
        self.layers[layer].now.time
    }

    /// The state a layer is leaving and, while it fades, the one it is entering: `OnStateEnter` of the
    /// second and `OnStateExit` of the first are what `MeleeSwingBehaviour` reports.
    pub fn running(&self, layer: usize) -> (usize, Option<usize>) {
        let l = &self.layers[layer];
        (l.now.state, l.fade.map(|f| f.to.state))
    }

    /// `Animator.CrossFadeInFixedTime(state, duration)` on a layer: started from code, like the
    /// jumps (`vThirdPersonController.cs:194-204`).
    pub fn cross_fade(&mut self, g: &Graph, layer: usize, path: &str, duration: f32) {
        let Some(state) = g.layers[layer].states.iter().position(|s| s.path == path) else {
            return;
        };
        let to = Playing { state, time: 0.0 };
        let l = &mut self.layers[layer];
        if let Some(f) = l.fade.take() {
            l.now = f.to;
        }
        l.fade = Some(Fade {
            to,
            elapsed: 0.0,
            duration,
        });
    }

    /// One frame: transitions, then time. `rate` scales base-layer playback (feet matching the
    /// sim's speed, [`locomotion_rate`]).
    pub fn step(&mut self, g: &Graph, p: &mut Params, dt: f32, rate: f32) {
        for (li, (run, layer)) in self.layers.iter_mut().zip(&g.layers).enumerate() {
            if run.fade.is_none() {
                if let Some((t, to)) = pick(layer, run.now, p) {
                    for c in &t.conds {
                        if g.is_trigger(c.param) {
                            p.0[c.param] = 0.0;
                        }
                    }
                    let from_len = length(g, layer.states[run.now.state].motion.as_ref(), p);
                    let duration = if t.fixed {
                        t.duration
                    } else {
                        t.duration * from_len
                    };
                    let to = Playing {
                        state: to,
                        time: t.offset,
                    };
                    if duration <= 0.0 {
                        run.now = to;
                    } else {
                        run.fade = Some(Fade {
                            to,
                            elapsed: 0.0,
                            duration,
                        });
                    }
                }
            }
            let scale = if li == 0 { rate } else { 1.0 };
            let advance = |pl: &mut Playing| {
                let s = &layer.states[pl.state];
                let len = length(g, s.motion.as_ref(), p);
                let speed = s.speed * s.speed_param.map_or(1.0, |i| p.0[i]) * scale;
                if len > 0.0 {
                    pl.time += dt * speed / len;
                }
            };
            advance(&mut run.now);
            if let Some(f) = &mut run.fade {
                advance(&mut f.to);
                f.elapsed += dt;
                if f.elapsed >= f.duration {
                    run.now = f.to;
                    run.fade = None;
                }
            }
        }
    }

    /// Every leaf with weight this frame.
    pub fn poses(&self, g: &Graph, p: &Params) -> Vec<Pose> {
        let mut out = Vec::new();
        for (run, layer) in self.layers.iter().zip(&g.layers) {
            let (a, b) = match run.fade {
                Some(f) => {
                    let k = (f.elapsed / f.duration).clamp(0.0, 1.0);
                    (1.0 - k, Some((f.to, k)))
                }
                None => (1.0, None),
            };
            for (pl, w) in std::iter::once((run.now, a)).chain(b) {
                if let Some(m) = &layer.states[pl.state].motion {
                    let mut leaves = Vec::new();
                    weights(m, p, w, &mut leaves);
                    for (leaf, weight) in leaves {
                        if weight > 1e-4 {
                            out.push(Pose {
                                leaf,
                                weight,
                                seconds: clip_time(&g.leaves[leaf], pl.time),
                            });
                        }
                    }
                }
            }
        }
        out
    }

    /// How fast the base layer's current motion moves the feet at speed 1 (m/s).
    pub fn ground_speed(&self, g: &Graph, p: &Params) -> f32 {
        let s = &g.layers[0].states[self.state(0)];
        let mut leaves = Vec::new();
        if let Some(m) = &s.motion {
            weights(m, p, 1.0, &mut leaves);
        }
        leaves
            .iter()
            .map(|&(i, w)| w * g.leaves[i].ground_speed * g.leaves[i].time_scale.abs())
            .sum::<f32>()
            * s.speed
    }
}

/// The transition a layer takes now, if any, and its destination.
fn pick<'a>(layer: &'a Layer, now: Playing, p: &Params) -> Option<(&'a Trans, usize)> {
    let fires = |t: &Trans| {
        // Unity ignores a transition with neither conditions nor an exit time.
        if t.conds.is_empty() && t.exit_time.is_none() {
            return false;
        }
        t.exit_time.is_none_or(|e| now.time >= e) && t.conds.iter().all(|c| p.holds(c))
    };
    let target = |t: &Trans| {
        t.to.iter()
            .find(|(c, _)| c.iter().all(|c| p.holds(c)))
            .map(|x| x.1)
    };
    for t in &layer.any {
        if fires(t) {
            if let Some(to) = target(t).filter(|&to| t.to_self || to != now.state) {
                return Some((t, to));
            }
        }
    }
    for t in &layer.states[now.state].transitions {
        if fires(t) {
            if let Some(to) = target(t) {
                return Some((t, to));
            }
        }
    }
    None
}

/// Seconds of a leaf's clip at a state's normalised time.
fn clip_time(l: &Leaf, t: f32) -> f32 {
    let mut n = t * l.time_scale.signum() + l.cycle_offset;
    n = if l.looping {
        n.rem_euclid(1.0)
    } else {
        n.clamp(0.0, 1.0)
    };
    if l.time_scale < 0.0 && !l.looping {
        n = 1.0 - n.clamp(0.0, 1.0);
    }
    n * l.length
}

/// A motion's length in seconds at these parameters (blend trees: weighted by their children).
fn length(g: &Graph, m: Option<&Node>, p: &Params) -> f32 {
    let Some(m) = m else { return 0.0 };
    let mut leaves = Vec::new();
    weights(m, p, 1.0, &mut leaves);
    leaves
        .iter()
        .map(|&(i, w)| w * g.leaves[i].length / g.leaves[i].time_scale.abs().max(1e-3))
        .sum()
}

fn weights(n: &Node, p: &Params, w: f32, out: &mut Vec<(usize, f32)>) {
    match n {
        Node::Leaf(i) => out.push((*i, w)),
        Node::Tree {
            kind,
            x,
            y,
            children,
        } => {
            let ws = match kind {
                BlendType::Simple1D => {
                    let t: Vec<f32> = children.iter().map(|c| c.1).collect();
                    blend_1d(&t, p.0[*x])
                }
                _ => {
                    let pts: Vec<Vec2> = children.iter().map(|c| c.2).collect();
                    let at = Vec2::new(p.0[*x], y.map_or(0.0, |y| p.0[y]));
                    blend_cartesian(&pts, at)
                }
            };
            for ((child, _, _), cw) in children.iter().zip(ws) {
                if cw > 0.0 {
                    weights(child, p, w * cw, out);
                }
            }
        }
    }
}

/// `Simple1D`: linear between the two thresholds around `v`, clamped at the ends.
pub fn blend_1d(thresholds: &[f32], v: f32) -> Vec<f32> {
    let mut w = vec![0.0; thresholds.len()];
    let mut order: Vec<usize> = (0..thresholds.len()).collect();
    order.sort_by(|&a, &b| thresholds[a].total_cmp(&thresholds[b]));
    let (Some(&first), Some(&last)) = (order.first(), order.last()) else {
        return w;
    };
    if v <= thresholds[first] {
        w[first] = 1.0;
    } else if v >= thresholds[last] {
        w[last] = 1.0;
    } else {
        for pair in order.windows(2) {
            let (a, b) = (thresholds[pair[0]], thresholds[pair[1]]);
            if v >= a && v <= b {
                let k = if b > a { (v - a) / (b - a) } else { 0.0 };
                w[pair[0]] = 1.0 - k;
                w[pair[1]] = k;
                break;
            }
        }
    }
    w
}

/// `FreeformCartesian2D`: gradient band interpolation (Johansen 2009, what Unity documents for
/// this blend type): each point's influence is the smallest of `1 - (p - pi)·(pj - pi)/|pj - pi|²`
/// over the other points, clamped at 0, then normalised.
pub fn blend_cartesian(points: &[Vec2], at: Vec2) -> Vec<f32> {
    let mut w: Vec<f32> = points
        .iter()
        .enumerate()
        .map(|(i, &pi)| {
            points
                .iter()
                .enumerate()
                .filter(|&(j, &pj)| j != i && pj != pi)
                .map(|(_, &pj)| {
                    let d = pj - pi;
                    1.0 - (at - pi).dot(d) / d.length_squared()
                })
                .fold(1.0f32, f32::min)
                .max(0.0)
        })
        .collect();
    let sum: f32 = w.iter().sum();
    if sum > 0.0 {
        w.iter_mut().for_each(|x| *x /= sum);
    }
    w
}

/// Base-layer playback rate so the feet move at the sim's speed (the clips play in place and the
/// sim moves the body): the sim's horizontal speed over the motion's ground speed at rate 1, kept
/// within 0.5..2 **(inferred)**; 1 when either is nearly still (idle, in the air).
pub fn locomotion_rate(sim_speed: f32, motion_speed: f32) -> f32 {
    if sim_speed < 0.3 || motion_speed < 0.3 {
        1.0
    } else {
        (sim_speed / motion_speed).clamp(0.5, 2.0)
    }
}

/// Mask groups: Unity's humanoid body parts (bit = `BodyPart` order), and one for the rig's other
/// nodes, which no mask removes.
pub const OTHER: u32 = 13;

/// The body part a rig node belongs to, from its name and its parent's part.
pub fn part(name: &str, parent: Option<u32>) -> u32 {
    let side = |l: BodyPart, r: BodyPart| if name.ends_with("_L") { l } else { r };
    let p = match name {
        "Hips" | "Spine_01" | "Spine_02" | "Spine_03" => Some(BodyPart::Body),
        "Neck" | "Head" => Some(BodyPart::Head),
        _ if name.starts_with("UpperLeg_")
            || name.starts_with("LowerLeg_")
            || name.starts_with("Ankle_")
            || name.starts_with("Ball_")
            || name.starts_with("Toes_") =>
        {
            Some(side(BodyPart::LeftLeg, BodyPart::RightLeg))
        }
        _ if ["Clavicle_", "Shoulder_", "Elbow_", "Hand_"]
            .iter()
            .any(|p| name.starts_with(p)) =>
        {
            Some(side(BodyPart::LeftArm, BodyPart::RightArm))
        }
        _ => None,
    };
    if let Some(p) = p {
        return p as u32;
    }
    // Fingers hang under a hand; their names say nothing about the side on the right hand.
    let arm = |g| g == BodyPart::LeftArm as u32 || g == BodyPart::RightArm as u32;
    match parent {
        Some(g) if (name.contains("Finger") || name.contains("Thumb")) && arm(g) => {
            if g == BodyPart::LeftArm as u32 {
                BodyPart::LeftFingers as u32
            } else {
                BodyPart::RightFingers as u32
            }
        }
        Some(g) => g,
        None => OTHER,
    }
}

/// What the client knows about one avatar this frame (the local player's predicted state, or
/// another player's interpolated one plus its events).
#[derive(Debug, Clone, Copy, Default)]
pub struct Body<'a> {
    /// Horizontal velocity in the body's frame: x right, y forward (m/s).
    pub local_vel: Vec2,
    pub vertical_vel: f32,
    pub grounded: bool,
    pub crouched: bool,
    /// Downed (Battle Royale teams): `IsCrawling` (`vThirdPersonController.SetCrawling`).
    pub crawling: bool,
    /// The held weapon's `AnimationSettings`; `None` while building or unarmed.
    pub weapon: Option<(usize, &'a WeaponAnimation)>,
    /// The aim button (`IsZoomIn`).
    pub aiming: bool,
    /// The sim's sprint speed (`strafeSprintSpeed`, 6 m/s).
    pub sprint_speed: f32,
    /// `PlayerAbilities.ChannelAbility(.., playAnimation: true)`: the `PowerUp` bool while it lasts (`Kit::power_up`
    /// and channelling).
    pub power_up: bool,
    /// `AquaCannonBehaviour`: the `AquaCannon` bool (`FireAnimation`) from `Perform` to its end (`:136, :190`), i.e.
    /// while an Aqua Cannon slot is activated.
    pub aqua_cannon: bool,
    /// `IsDiving` (on while gliding too) with `DivingStrength`, and `IsGliding` (`vThirdPersonMotor.cs:153, 221-224`).
    pub dive: crate::player::Dive,
    /// The railgun charges: in the aim pose until it is over (`WeaponsController.cs:424, 2263-2275`).
    pub charging: bool,
    /// `PlayerRevive.ToggleRevivingAnimation`: the `IsReviving` bool while picking a teammate up.
    pub reviving: bool,
}

/// One-off things that happened to the avatar (sim events).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    Shot,
    Reload,
    Jump,
    /// `TriggerChannelAnimation(ChannelAnimationTrigger)`: a potion's `Drinking` (`Healing Potion.asset`, `Shield
    /// Potion.asset`; the railgun's is its aiming trigger: [`Body::charging`]), and the idle one when a channel ends.
    Drink,
    ChannelEnd,
    /// `AbilityEvent::Used`: the slot's ability (its class) was performed.
    Ability(crate::abilities::Class),
}

/// The trigger an ability's `Perform` sets on the Abilities layer, at once (`SetTrigger` with the name in its UX
/// asset): Dragon's Grasp `DragonsGrasp` (`DragonsGraspBehaviour.cs:102`), Electro Orb `FireOrb`
/// (`ElectroOrbAbility.PlayFireFX`, `:76`), Royal Decree `Charge` (`RoyalDecreeBehaviour.cs:46`, `SummonAnimation`),
/// Combust `Combust` (`CombustBehaviour.cs:84`), Barrier Shockwave `BarrierAppear` (`BarrierShockwaveBehaviour.cs:108`).
/// The others set none: Dash's and Slice's bools are named by UX assets whose name is empty or missing
/// (`DashBehaviour.cs:73`, `SliceBehaviour.cs:107`), `Visor` is the unshipped Lock-On Visor ultimate's, `ThrowBall` is
/// LOL Ball's (`LOLBallHandBall`), Aqua Cannon holds a bool ([`Body::aqua_cannon`]) and Bat Swarm the `PowerUp` channel.
pub fn ability_trigger(c: crate::abilities::Class) -> Option<&'static str> {
    use crate::abilities::Class::*;
    Some(match c {
        DragonsGrasp => "DragonsGrasp",
        ElectroOrb => "FireOrb",
        RoyalDecree => "Charge",
        Combust => "Combust",
        BarrierShockwave => "BarrierAppear",
        _ => return None,
    })
}

/// What the parameter driver remembers between frames (`WeaponsController`'s aim-pose timer, the
/// held weapon, the damped floats).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Driver {
    held: Option<Option<usize>>,
    /// Seconds the aim pose stays on (`_aimPoseTimer`, 1 s after the last shot or aim,
    /// `WeaponsController.cs:34, 425-436`).
    pose_left: f32,
    posed: bool,
}

impl Driver {
    /// `IsAiming || IsAimingPoseActive`: the aim pose is on (`PlayerIK` runs only then).
    pub fn aim_pose(&self) -> bool {
        self.posed
    }
}

/// `SetFloat(name, value, dampTime, dt)`: moves towards the value with time constant `damp`
/// (Unity's damper; exponential here **(inferred)**).
fn damp(current: f32, target: f32, damp: f32, dt: f32) -> f32 {
    current + (target - current) * (1.0 - libm::expf(-dt / damp))
}

/// Sets every parameter the original sets from gameplay, from the sim (`docs/port/character.md`
/// §2 "Parameters and what drives them"). Returns a jump cross-fade to start, if any.
pub fn drive(
    g: &Graph,
    p: &mut Params,
    d: &mut Driver,
    b: &Body,
    cues: &[Cue],
    dt: f32,
) -> Option<(&'static str, f32)> {
    // Locomotion (`vThirdPersonAnimator.UpdateAnimator`): the motor's speed and direction, where
    // full forward input sprinting is 1.5 (`Motor.cs:468-477`); from the sim's velocity here, so
    // remote players animate from their interpolated state: 1.5 at the sprint speed.
    let k = 1.5 / b.sprint_speed.max(0.1);
    let (h, v) = (b.local_vel.x * k, b.local_vel.y * k);
    let vertical = damp(p.get(g, "InputVertical"), v, 0.1, dt);
    let horizontal = damp(p.get(g, "InputHorizontal"), h, 0.1, dt);
    p.set(g, "InputVertical", vertical);
    p.set(g, "InputHorizontal", horizontal);
    p.set(g, "InputMagnitude", Vec2::new(h, v).length().min(1.5));
    p.set(g, "IsStrafing", 1.0); // strafe-only locomotion (`Motor.cs:329-331`)
    p.set(g, "IsGrounded", f32::from(u8::from(b.grounded)));
    // `SetCrawling` clears `isCrouching` (the sim keeps the crouched collider for the crawl).
    p.set(
        g,
        "IsCrouching",
        f32::from(u8::from(b.crouched && !b.crawling)),
    );
    p.set(g, "IsCrawling", f32::from(u8::from(b.crawling)));
    // Only read by `GroundDistance > -0.2` (Any State → Falling): any distance >= 0 passes.
    p.set(g, "GroundDistance", if b.grounded { 0.0 } else { 1.0 });
    p.set(g, "VerticalVelocity", b.vertical_vel);
    // The drop of the Battle Royale modes (`vThirdPersonAnimator.cs:75-81`).
    use crate::player::Dive;
    let flag = |on: bool| f32::from(u8::from(on));
    p.set(g, "IsDiving", flag(b.dive != Dive::None));
    p.set(g, "IsGliding", flag(b.dive == Dive::Gliding));
    if let Dive::Diving { strength } = b.dive {
        p.set(g, "DivingStrength", strength);
    }
    p.set(g, "IsReviving", flag(b.reviving)); // `PlayerRevive.cs:137-141`

    // Weapons (`WeaponsController`): on equip the idle trigger and `WeaponId` (`:1340-1341`);
    // nothing held (building) is `Unarmed` (`:1329, 1414`).
    let held = b.weapon.map(|w| w.0);
    if d.held != Some(held) {
        d.held = Some(held);
        d.pose_left = 0.0;
        d.posed = false;
        match b.weapon {
            Some((_, w)) => {
                p.trigger(g, &w.idle_trigger);
                p.set(g, "WeaponId", w.shoot_animation_type as f32);
            }
            None => p.trigger(g, "Unarmed"),
        }
    }
    let mut jump = None;
    if let Some((_, w)) = b.weapon {
        let shot = cues.contains(&Cue::Shot);
        // The aim pose: on while aiming, and for 1 s after the last shot or aim; firing from the
        // hip raises it (`:1247-1253`), aiming raises it (`:2104`), its end sets idle (`:425-436`).
        if b.aiming || shot || b.charging {
            if !d.posed && !w.aiming_trigger.is_empty() {
                p.trigger(g, &w.aiming_trigger);
            }
            d.posed = true;
            d.pose_left = 1.0;
        } else if d.posed {
            d.pose_left -= dt;
            if d.pose_left <= 0.0 {
                d.posed = false;
                p.trigger(g, &w.idle_trigger);
            }
        }
        let moveset = if d.posed { w.moveset_id as f32 } else { 0.0 };
        let m = damp(p.get(g, "MovesetId"), moveset, 0.1, dt); // `:445-453`, damp 0.1 s
        p.set(g, "MovesetId", m);
        if shot {
            p.trigger(g, &w.shoot_trigger); // `Shoot` or `PickaxeHitTrigger` (`:1245-1246`)
        }
        if cues.contains(&Cue::Reload) {
            p.trigger(g, &w.reload_trigger); // `:2287-2288`
        }
        if cues.contains(&Cue::Drink) {
            p.trigger(g, "Drinking"); // `:1083`
        }
        if cues.contains(&Cue::ChannelEnd) {
            p.trigger(g, &w.idle_trigger); // `:1199-1205`
        }
    } else {
        let m = damp(p.get(g, "MovesetId"), 0.0, 0.1, dt);
        p.set(g, "MovesetId", m);
    }
    // Champions (`PlayerAbilities.ChannelAbility`, the abilities' behaviours).
    p.set(g, "PowerUp", f32::from(u8::from(b.power_up)));
    p.set(g, "AquaCannon", f32::from(u8::from(b.aqua_cannon)));
    for c in cues {
        if let Cue::Ability(class) = c {
            if let Some(t) = ability_trigger(*class) {
                p.trigger(g, t);
            }
        }
    }
    if cues.contains(&Cue::Jump) {
        // `CrossFadeInFixedTime("Jump", 0.1)` below 1 m/s, else `("JumpMove", 0.2)`
        // (`vThirdPersonController.cs:194-204`).
        jump = Some(if b.local_vel.length() < 1.0 {
            ("Airborne/Jump/Jump", 0.1)
        } else {
            ("Airborne/Jump/JumpMove", 0.2)
        });
    }
    jump
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty1v1_data::DataPack;

    fn data() -> DataPack {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/original");
        DataPack::load_dir(std::path::Path::new(dir)).unwrap()
    }

    fn graph(d: &DataPack) -> Graph {
        Graph::new(&d.animator, &LAYERS).unwrap()
    }

    fn rifle(d: &DataPack) -> WeaponAnimation {
        d.weapons
            .by_id("lol.1v1.weapons.ar.default")
            .unwrap()
            .animation
            .clone()
    }

    fn body(w: &WeaponAnimation) -> Body<'_> {
        Body {
            grounded: true,
            weapon: Some((2, w)),
            sprint_speed: 6.0,
            ..Default::default()
        }
    }

    /// Runs `secs` of frames at 60 Hz with the same body.
    fn run(g: &Graph, a: &mut Animator, p: &mut Params, dr: &mut Driver, b: &Body, secs: f32) {
        for _ in 0..(secs * 60.0) as usize {
            drive(g, p, dr, b, &[], 1.0 / 60.0);
            a.step(g, p, 1.0 / 60.0, 1.0);
        }
    }

    fn layer_weight(g: &Graph, poses: &[Pose], layer: &str) -> f32 {
        let li = g.layers.iter().position(|l| l.name == layer).unwrap();
        poses
            .iter()
            .filter(|x| g.leaves[x.leaf].layer == li)
            .map(|x| x.weight)
            .sum()
    }

    #[test]
    fn blends() {
        assert_eq!(blend_1d(&[0.0, 0.5, 1.0, 1.5], 0.75), [0.0, 0.5, 0.5, 0.0]);
        assert_eq!(blend_1d(&[0.0, 1.0], 3.0), [0.0, 1.0]);
        let star = [Vec2::ZERO, Vec2::Y, Vec2::NEG_Y, Vec2::X, Vec2::NEG_X];
        let w = blend_cartesian(&star, Vec2::Y);
        assert!((w[1] - 1.0).abs() < 1e-6, "{w:?}");
        let w = blend_cartesian(&star, Vec2::new(0.0, 0.5));
        assert!(
            (w[0] - 0.5).abs() < 1e-6 && (w[1] - 0.5).abs() < 1e-6,
            "{w:?}"
        );
        assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-6);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn parameters_from_the_sim() {
        let d = data();
        let g = graph(&d);
        let w = rifle(&d);
        let (mut p, mut dr) = (g.defaults(), Driver::default());
        // Sprinting forward at 6 m/s is the original's InputVertical 1.5 (after the 0.1 s damping).
        let b = Body {
            local_vel: Vec2::new(0.0, 6.0),
            ..body(&w)
        };
        for _ in 0..60 {
            drive(&g, &mut p, &mut dr, &b, &[], 1.0 / 60.0);
        }
        assert!((p.get(&g, "InputVertical") - 1.5).abs() < 0.01);
        assert_eq!(p.get(&g, "InputMagnitude"), 1.5);
        assert_eq!(p.get(&g, "IsStrafing"), 1.0);
        assert_eq!(p.get(&g, "WeaponId"), 1.0); // rifle
        assert_eq!(
            p.get(&g, "IdleRifle"),
            1.0,
            "equipping sets the idle trigger"
        );
        // Aiming: the aiming trigger and MovesetId towards 1; a shot: `Shoot`.
        let aim = Body { aiming: true, ..b };
        drive(&g, &mut p, &mut dr, &aim, &[Cue::Shot], 1.0 / 60.0);
        assert_eq!(p.get(&g, "AimingRifle"), 1.0);
        assert_eq!(p.get(&g, "Shoot"), 1.0);
        assert!(p.get(&g, "MovesetId") > 0.0);
        // A jump while moving cross-fades to JumpMove; standing still to Jump.
        assert_eq!(
            drive(&g, &mut p, &mut dr, &b, &[Cue::Jump], 0.01),
            Some(("Airborne/Jump/JumpMove", 0.2))
        );
        // Building: Unarmed.
        let build = Body { weapon: None, ..b };
        drive(&g, &mut p, &mut dr, &build, &[], 0.01);
        assert_eq!(p.get(&g, "Unarmed"), 1.0);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn locomotion_follows_the_sim() {
        let d = data();
        let g = graph(&d);
        let w = rifle(&d);
        let (mut a, mut p, mut dr) = (Animator::new(&g), g.defaults(), Driver::default());
        let base = |a: &Animator| g.state_path(0, a.state(0)).to_owned();
        run(&g, &mut a, &mut p, &mut dr, &body(&w), 0.5);
        // IsStrafing: Free Movement → Strafing Movement.
        assert_eq!(base(&a), "Locomotion/Strafing Movement");
        let crouch = Body {
            crouched: true,
            ..body(&w)
        };
        run(&g, &mut a, &mut p, &mut dr, &crouch, 0.5);
        assert_eq!(base(&a), "Locomotion/Strafing Crouch");
        let air = Body {
            grounded: false,
            ..body(&w)
        };
        run(&g, &mut a, &mut p, &mut dr, &air, 0.3);
        assert_eq!(base(&a), "Airborne/Falling/Falling");
        run(&g, &mut a, &mut p, &mut dr, &body(&w), 0.6);
        assert_eq!(base(&a), "Locomotion/Strafing Movement", "landed and back");
        // Downed: `IsCrawling` takes the base layer to the crawl, and standing up brings it back.
        let downed = Body {
            crouched: true,
            crawling: true,
            ..body(&w)
        };
        run(&g, &mut a, &mut p, &mut dr, &downed, 1.0);
        assert_eq!(base(&a), "Locomotion/Crawling/Crawling");
        run(&g, &mut a, &mut p, &mut dr, &body(&w), 3.0);
        assert_eq!(base(&a), "Locomotion/Strafing Movement", "revived and up");
        // Sprinting forward plays the sprint clip at about rate 1 (its feet move at 5.9 m/s).
        let sprint = Body {
            local_vel: Vec2::new(0.0, 6.0),
            ..body(&w)
        };
        run(&g, &mut a, &mut p, &mut dr, &sprint, 1.0);
        let poses = a.poses(&g, &p);
        let top = poses
            .iter()
            .filter(|x| g.leaves[x.leaf].layer == 0)
            .max_by(|x, y| x.weight.total_cmp(&y.weight))
            .unwrap();
        assert_eq!(g.leaves[top.leaf].clip, "SprintUnarmed");
        let rate = locomotion_rate(6.0, a.ground_speed(&g, &p));
        assert!((0.95..1.1).contains(&rate), "{rate}");
    }

    #[test]
    fn rig_nodes_get_their_body_parts() {
        let p = |name: &str, parent: Option<BodyPart>| part(name, parent.map(|p| p as u32));
        assert_eq!(p("Hips", None), BodyPart::Body as u32);
        assert_eq!(p("Spine_03", Some(BodyPart::Body)), BodyPart::Body as u32);
        assert_eq!(p("Neck", Some(BodyPart::Body)), BodyPart::Head as u32);
        assert_eq!(p("Jaw", Some(BodyPart::Head)), BodyPart::Head as u32);
        assert_eq!(
            p("Clavicle_L", Some(BodyPart::Body)),
            BodyPart::LeftArm as u32
        );
        assert_eq!(
            p("Hand_R", Some(BodyPart::RightArm)),
            BodyPart::RightArm as u32
        );
        // Right-hand fingers carry no side in their names.
        assert_eq!(
            p("IndexFinger_01 1", Some(BodyPart::RightArm)),
            BodyPart::RightFingers as u32
        );
        assert_eq!(
            p("Thumb_L_02", Some(BodyPart::LeftFingers)),
            BodyPart::LeftFingers as u32
        );
        assert_eq!(
            p("defaultHandler", Some(BodyPart::RightArm)),
            BodyPart::RightArm as u32
        );
        assert_eq!(
            p("Toes_R", Some(BodyPart::RightLeg)),
            BodyPart::RightLeg as u32
        );
        assert_eq!(p("QUICK", None), OTHER);
    }

    /// The three mirrored children of `Strafing Crouch` (character.md "Mirrored clips") play copies.
    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn mirrored_leaves_play_mirror_copies() {
        let d = data();
        let g = graph(&d);
        let mut mirrored: Vec<String> = g
            .leaves
            .iter()
            .filter(|l| l.mirror)
            .map(Leaf::asset)
            .collect();
        mirrored.sort();
        assert_eq!(
            mirrored,
            [
                "Crouch_WalkBackRight@mirror",
                "Crouch_WalkLeft@mirror",
                "Crouch_WalkLeftForward@mirror"
            ]
        );
        assert!(g
            .leaves
            .iter()
            .filter(|l| !l.mirror)
            .all(|l| l.asset() == l.clip));
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn upper_body_reload_leaves_the_legs_running() {
        let d = data();
        let g = graph(&d);
        let w = rifle(&d);
        let (mut a, mut p, mut dr) = (Animator::new(&g), g.defaults(), Driver::default());
        let walk = Body {
            local_vel: Vec2::new(0.0, 4.5),
            ..body(&w)
        };
        run(&g, &mut a, &mut p, &mut dr, &walk, 1.0);
        drive(&g, &mut p, &mut dr, &walk, &[Cue::Reload], 1.0 / 60.0);
        run(&g, &mut a, &mut p, &mut dr, &walk, 0.5);
        assert_eq!(g.state_path(1, a.state(1)), "ReloadRifle");
        let poses = a.poses(&g, &p);
        // Both layers play: the base layer fully, the UpperBody layer fully on its mask.
        assert!((layer_weight(&g, &poses, "Base Layer") - 1.0).abs() < 1e-3);
        assert!((layer_weight(&g, &poses, "UpperBody") - 1.0).abs() < 1e-3);
        use rusty1v1_data::animator::BodyPart as Part;
        let upper = &g.layers[1].mask;
        assert!(!upper.contains(&Part::LeftLeg) && !upper.contains(&Part::RightLeg));
        assert!(upper.contains(&Part::RightArm));
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn abilities_play_on_their_layer() {
        use crate::abilities::Class;
        let d = data();
        let g = graph(&d);
        let l = g.layer("Abilities").unwrap();
        let w = rifle(&d);
        let (mut a, mut p, mut dr) = (Animator::new(&g), g.defaults(), Driver::default());
        run(&g, &mut a, &mut p, &mut dr, &body(&w), 0.2);
        assert_eq!(g.state_path(l, a.state(l)), "New State");
        // Combust's trigger: Any State → Combust (0.25 s), its clip on the layer, then back at exit time.
        drive(
            &g,
            &mut p,
            &mut dr,
            &body(&w),
            &[Cue::Ability(Class::Combust)],
            1.0 / 60.0,
        );
        a.step(&g, &mut p, 1.0 / 60.0, 1.0);
        assert_eq!(g.state_path(l, a.state(l)), "Combust");
        let clips: Vec<_> = a
            .poses(&g, &p)
            .iter()
            .filter(|x| g.leaves[x.leaf].layer == l)
            .map(|x| g.leaves[x.leaf].clip.clone())
            .collect();
        assert_eq!(clips, ["CombustAppear"]);
        run(&g, &mut a, &mut p, &mut dr, &body(&w), 3.0);
        assert_eq!(g.state_path(l, a.state(l)), "New State");
        // `PowerUp` holds its pose while the bool is on and leaves when it goes off.
        let up = Body {
            power_up: true,
            ..body(&w)
        };
        run(&g, &mut a, &mut p, &mut dr, &up, 0.5);
        assert_eq!(g.state_path(l, a.state(l)), "PowerUp");
        run(&g, &mut a, &mut p, &mut dr, &body(&w), 0.5);
        assert_eq!(g.state_path(l, a.state(l)), "New State");
        // Which abilities set a trigger.
        assert_eq!(ability_trigger(Class::ElectroOrb), Some("FireOrb"));
        assert_eq!(ability_trigger(Class::RoyalDecree), Some("Charge"));
        assert_eq!(ability_trigger(Class::Dash), None);
        for t in [
            "DragonsGrasp",
            "FireOrb",
            "Charge",
            "Combust",
            "BarrierAppear",
        ] {
            assert!(g.param(t).is_some(), "{t} is no parameter");
        }
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn pickaxe_swings_alternate_and_shots_kick() {
        let d = data();
        let g = graph(&d);
        let pick = d
            .weapons
            .by_id("lol.1v1.weapons.melee.defaultpickaxe")
            .unwrap()
            .animation
            .clone();
        let (mut a, mut p, mut dr) = (Animator::new(&g), g.defaults(), Driver::default());
        let b = Body {
            weapon: Some((0, &pick)),
            ..body(&pick)
        };
        run(&g, &mut a, &mut p, &mut dr, &b, 0.2);
        let swing = |a: &mut Animator, p: &mut Params, dr: &mut Driver| {
            drive(&g, p, dr, &b, &[Cue::Shot], 1.0 / 60.0);
            a.step(&g, p, 1.0 / 60.0, 1.0);
            g.state_path(3, a.state(3)).to_owned()
        };
        assert_eq!(swing(&mut a, &mut p, &mut dr), "SwingLeft");
        run(&g, &mut a, &mut p, &mut dr, &b, 0.3);
        assert_eq!(swing(&mut a, &mut p, &mut dr), "SwingRight");
        // Shot layer: a rifle shot plays ShotOccured, then leaves it at exit time 0.9.
        let w = rifle(&d);
        let (mut a, mut p, mut dr) = (Animator::new(&g), g.defaults(), Driver::default());
        run(&g, &mut a, &mut p, &mut dr, &body(&w), 0.2);
        drive(&g, &mut p, &mut dr, &body(&w), &[Cue::Shot], 1.0 / 60.0);
        a.step(&g, &mut p, 1.0 / 60.0, 1.0);
        assert_eq!(g.state_path(2, a.state(2)), "ShotOccured");
        let poses = a.poses(&g, &p);
        let kick: Vec<_> = poses
            .iter()
            .filter(|x| g.leaves[x.leaf].layer == 2)
            .map(|x| g.leaves[x.leaf].clip.as_str())
            .collect();
        assert_eq!(kick, ["Shot_Rifle"]); // 1D(WeaponId) at 1
        run(&g, &mut a, &mut p, &mut dr, &body(&w), 0.5);
        assert_eq!(g.state_path(2, a.state(2)), "Default");
    }
}
