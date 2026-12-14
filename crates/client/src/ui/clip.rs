//! Plays `ui.ron`'s animation clips (Task 18, `docs/port/ui.md` §18) on a spawned tree: Unity's `Animator` /
//! `Animation` moving, turning, scaling, fading, showing and hiding the converted nodes under the animated object.
//! A moved node is placed again from its converted rect with the clip's values in it ([`super::layout::place`]),
//! so anchors and pivots work as in Unity. Clips in a [`ClipPlayer`]'s queue play one after the other (an
//! `Animator`'s states chained by exit time 1); a clip's events are kept for the screen to read. A player is an
//! entity of its own naming its tree; it goes when the tree goes.
use bevy::prelude::*;
use rusty1v1_data::ui::{UiClip, UiLayout, UiNode, UiRect};
use std::collections::{HashMap, VecDeque};

use super::{layout, Label, Tree, Ui, ART};

/// Plays clips on the nodes of `tree` (an entity with a [`Tree`]: a spawned screen or copy).
#[derive(Component, Debug)]
pub struct ClipPlayer {
    pub tree: Entity,
    /// Seconds to wait before the first clip (`LootBoxRewardItem.SetAnimationDelay`).
    pub delay: f32,
    /// The `ui.ron` screen whose converted nodes the tree is (the base the curves change).
    pub screen: String,
    /// The animated object's path in that screen (`""`: its root).
    pub root: String,
    /// Clips to play, the current one first.
    pub queue: VecDeque<String>,
    /// Seconds into the current clip.
    pub t: f32,
    /// Playback speed (`AnimationState.speed`).
    pub speed: f32,
    /// Runs on real time (an `Animator` with `m_UpdateMode` 2, unscaled: the result screens' during the slow
    /// motion), not the game clock.
    pub unscaled: bool,
    /// `m_Alpha` is a `CanvasGroup`'s: it fades everything under the node (Task 20). Off, the node's own image
    /// and text only (Task 18's screens, kept as they were).
    pub group: bool,
    /// Events reached so far (`m_Events` function names), in order.
    pub fired: Vec<String>,
    /// Every clip played to its end.
    pub done: bool,
    /// The current clip's next event.
    next_event: usize,
    /// Converted nodes by path, without their children (the base of every frame).
    base: HashMap<String, Option<(UiNode, Option<UiLayout>)>>,
}

impl ClipPlayer {
    pub fn new(tree: Entity, screen: &str, root: &str, clips: &[&str]) -> Self {
        Self {
            tree,
            delay: 0.0,
            screen: screen.to_owned(),
            root: root.to_owned(),
            queue: clips.iter().map(|c| c.to_string()).collect(),
            t: 0.0,
            speed: 1.0,
            unscaled: false,
            group: false,
            fired: Vec::new(),
            done: false,
            next_event: 0,
            base: HashMap::new(),
        }
    }

    fn base(&mut self, ui: &Ui, path: &str) -> Option<&(UiNode, Option<UiLayout>)> {
        let screen = &self.screen;
        self.base
            .entry(path.to_owned())
            .or_insert_with(|| {
                let n = ui.node(screen, path)?;
                let parent = path.rsplit_once('/').map_or("", |p| p.0);
                let layout = (!path.is_empty())
                    .then(|| ui.node(screen, parent).and_then(|p| p.layout.clone()))
                    .flatten();
                let mut n = n.clone();
                n.children.clear();
                Some((n, layout))
            })
            .as_ref()
    }
}

/// A clip's rect values applied to `r` (the node's converted rect); `false` if none of them changes the rect.
pub fn apply_rect(clip: &UiClip, path: &str, t: f32, r: &mut UiRect) -> bool {
    let mut q = None::<[f32; 4]>;
    let mut moved = false;
    for c in clip.curves.iter().filter(|c| c.path == path) {
        let v = UiClip::sample(c, t);
        let slot = match c.prop.as_str() {
            "pos.x" | "m_AnchoredPosition.x" => &mut r.pos[0],
            "pos.y" | "m_AnchoredPosition.y" => &mut r.pos[1],
            "m_SizeDelta.x" => &mut r.size[0],
            "m_SizeDelta.y" => &mut r.size[1],
            "scale.x" => &mut r.scale[0],
            "scale.y" => &mut r.scale[1],
            // `m_EulerCurves`: degrees about the screen normal, counter-clockwise.
            "euler.z" => &mut r.rotation,
            p if p.starts_with("rot.") => {
                let i = "xyzw".find(&p[4..]).unwrap_or(0);
                q.get_or_insert([0.0, 0.0, 0.0, 1.0])[i] = v;
                continue;
            }
            _ => continue,
        };
        *slot = v;
        moved = true;
    }
    if let Some([_, _, z, w]) = q {
        // A rotation about the screen normal (the UI turns about z only): 2 atan2(z, w), counter-clockwise.
        r.rotation = (2.0 * z.atan2(w)).to_degrees();
        moved = true;
    }
    moved
}

/// A graphic's own alpha, before a `CanvasGroup` above it faded it ([`Fade`]).
#[derive(Component)]
pub struct GroupBase(f32);

/// A `CanvasGroup`'s alpha over a subtree (the clips' `m_Alpha` with [`ClipPlayer::group`]; the HUD's crosshair
/// and kill feed, `hud.rs`).
#[derive(bevy::ecs::system::SystemParam)]
pub struct Fade<'w, 's> {
    commands: Commands<'w, 's>,
    pub images: Query<'w, 's, &'static mut ImageNode>,
    pub colors: Query<'w, 's, &'static mut TextColor>,
    /// A sprite-less `Image` is drawn as its node's background colour (`ui::spawn`).
    backgrounds: Query<'w, 's, &'static mut BackgroundColor>,
    kids: Query<'w, 's, &'static Children>,
    bases: Query<'w, 's, &'static GroupBase>,
}

impl Fade<'_, '_> {
    /// The colour of the `Image` drawn at `e`: its sprite's tint, or the background colour of one without a sprite.
    pub fn graphic(&mut self, e: Entity) -> Option<Mut<'_, Color>> {
        if self.images.contains(e) {
            return self
                .images
                .get_mut(e)
                .ok()
                .map(|i| i.map_unchanged(|i| &mut i.color));
        }
        let b = self.backgrounds.get_mut(e).ok()?;
        Some(b.map_unchanged(|b| &mut b.0))
    }

    /// Every image and text at or under `e` at its own alpha times `v`. A graphic's own alpha is the one it has
    /// the first time it is faded (other code may set it back each frame: the result is the same).
    pub fn group(&mut self, e: Entity, v: f32) {
        let mut stack = vec![e];
        while let Some(x) = stack.pop() {
            if let Ok(c) = self.kids.get(x) {
                stack.extend(c.iter());
            }
            let base = self.bases.get(x).ok().map(|b| b.0);
            let own = if let Some(mut c) = self.graphic(x) {
                let own = base.unwrap_or(c.alpha());
                if c.alpha() != own * v {
                    c.set_alpha(own * v);
                }
                own
            } else if let Ok(mut t) = self.colors.get_mut(x) {
                let own = base.unwrap_or(t.0.alpha());
                if t.0.alpha() != own * v {
                    t.0.set_alpha(own * v);
                }
                own
            } else {
                continue;
            };
            if base.is_none() {
                self.commands.entity(x).insert(GroupBase(own));
            }
        }
    }
}

/// Puts a node where `n` (its converted node with a changed rect) says, as [`layout::place`] does at spawn.
pub fn replace(
    node: &mut Node,
    transform: &mut UiTransform,
    n: &UiNode,
    parent: Option<&UiLayout>,
) {
    let (placed, tf) = layout::place(n, parent);
    node.position_type = placed.position_type;
    (node.left, node.right, node.top, node.bottom) =
        (placed.left, placed.right, placed.top, placed.bottom);
    (node.width, node.height, node.margin) = (placed.width, placed.height, placed.margin);
    *transform = tf;
}

/// What a clip paints.
#[derive(bevy::ecs::system::SystemParam)]
struct Paint<'w, 's> {
    fade: Fade<'w, 's>,
    labels: Query<'w, 's, &'static Label>,
    shown: Query<'w, 's, &'static mut Visibility>,
    server: Res<'w, AssetServer>,
}

impl Paint<'_, '_> {
    /// One channel (0 red, 1 green, 2 blue) of an image's colour, or of a text's (`font`).
    fn channel(&mut self, e: Entity, font: bool, i: usize, v: f32) {
        let set = |c: &mut Color| {
            let mut s = c.to_srgba();
            *[&mut s.red, &mut s.green, &mut s.blue][i] = v;
            *c = s.into();
        };
        if font {
            let label = self.labels.get(e).ok().map(|l| l.0);
            if let Some(mut t) = label.and_then(|l| self.fade.colors.get_mut(l).ok()) {
                set(&mut t.0);
            }
        } else if let Some(mut c) = self.fade.graphic(e) {
            set(&mut c);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn play(
    mut commands: Commands,
    time: Res<Time>,
    real: Res<Time<Real>>,
    ui: Option<Res<Ui>>,
    mut players: Query<(Entity, &mut ClipPlayer)>,
    trees: Query<&Tree>,
    mut nodes: Query<(&mut Node, &mut UiTransform)>,
    mut paint: Paint,
) {
    let Some(ui) = ui else { return };
    for (pe, mut p) in &mut players {
        let Ok(tree) = trees.get(p.tree) else {
            commands.entity(pe).despawn();
            continue;
        };
        if p.done {
            continue;
        }
        let dt = if p.unscaled {
            real.delta_secs()
        } else {
            time.delta_secs()
        };
        if p.delay > 0.0 {
            p.delay -= dt;
            continue;
        }
        let Some(name) = p.queue.front().cloned() else {
            p.done = true;
            continue;
        };
        let Some(clip) = ui.file.clips.iter().find(|c| c.name == name) else {
            warn!("ui clip {name:?} not in ui.ron");
            p.queue.pop_front();
            continue;
        };
        p.t += dt * p.speed;
        let t = p.t.min(clip.length);
        while let Some((at, f)) = clip.events.get(p.next_event) {
            if *at > t {
                break;
            }
            p.fired.push(f.clone());
            p.next_event += 1;
        }
        let mut paths: Vec<&str> = clip.curves.iter().map(|c| c.path.as_str()).collect();
        paths.dedup();
        let root = p.root.clone();
        let full = |cp: &str| match (root.as_str(), cp) {
            ("", c) => c.to_owned(),
            (r, "") => r.to_owned(),
            (r, c) => format!("{r}/{c}"),
        };
        // Sprite swaps: the last key at or before now.
        for (cp, keys) in &clip.sprites {
            let Some(e) = tree.get(&full(cp)) else {
                continue;
            };
            let at = keys.partition_point(|k| k.0 <= t).max(1) - 1;
            if let (Some((_, name)), Ok(mut img)) = (keys.get(at), paint.fade.images.get_mut(e)) {
                let h = paint.server.load(format!("{ART}/sprites/{name}.png"));
                if img.image != h {
                    img.image = h;
                }
            }
        }
        for cp in paths {
            let path = full(cp);
            let Some(e) = tree.get(&path) else { continue };
            let Some((base, parent)) = p.base(&ui, &path).cloned() else {
                continue;
            };
            let mut n = base;
            if apply_rect(clip, cp, t, &mut n.rect) {
                if let Ok((mut node, mut transform)) = nodes.get_mut(e) {
                    replace(&mut node, &mut transform, &n, parent.as_ref());
                }
            }
            for c in clip.curves.iter().filter(|c| c.path == cp) {
                let v = UiClip::sample(c, t);
                match c.prop.as_str() {
                    "m_IsActive" => {
                        if let Ok((mut node, _)) = nodes.get_mut(e) {
                            let d = if v > 0.5 {
                                Display::Flex
                            } else {
                                Display::None
                            };
                            if node.display != d {
                                node.display = d;
                            }
                        }
                    }
                    "m_Alpha" if p.group => paint.fade.group(e, v),
                    "m_Color.a" | "m_Alpha" | "m_fontColor.a" => {
                        if c.prop != "m_fontColor.a" {
                            if let Some(mut color) = paint.fade.graphic(e) {
                                color.set_alpha(v);
                            }
                        }
                        let image = paint.fade.graphic(e).is_some();
                        if c.prop != "m_Color.a" || !image {
                            let label = paint.labels.get(e).ok().map(|l| l.0);
                            if let Some(mut tc) =
                                label.and_then(|l| paint.fade.colors.get_mut(l).ok())
                            {
                                tc.0.set_alpha(v);
                            }
                        }
                    }
                    // An `Image`'s `enabled` (the HUD effects' backgrounds, childless): drawn or not.
                    // shortcut: hides the node's children too, until a clip disables an image with children.
                    "m_Enabled" => {
                        if let Ok(mut vis) = paint.shown.get_mut(e) {
                            vis.set_if_neq(if v > 0.5 {
                                Visibility::Inherited
                            } else {
                                Visibility::Hidden
                            });
                        }
                    }
                    "m_Color.r" | "m_Color.g" | "m_Color.b" | "m_fontColor.r" | "m_fontColor.g"
                    | "m_fontColor.b" => {
                        let i = "rgb".find(&c.prop[c.prop.len() - 1..]).unwrap_or(0);
                        paint.channel(e, c.prop.starts_with("m_font"), i, v);
                    }
                    _ => {}
                }
            }
        }
        if p.t >= clip.length {
            if p.queue.len() > 1 {
                p.t -= clip.length;
                p.queue.pop_front();
                p.next_event = 0;
            } else if clip.looping {
                p.t %= clip.length;
                p.next_event = 0;
            } else {
                p.done = true;
            }
        }
    }
}

pub struct ClipPlugin;

impl Plugin for ClipPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, play.before(bevy::ui::UiSystems::Layout));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty1v1_data::ui::UiCurve;

    #[test]
    fn a_clip_moves_and_turns_a_rect() {
        // Half a turn over 1 s: the quaternion's z goes 0 → 1, w 1 → 0 (flat slopes); at 0.5 s both are
        // 0.5, so the angle is 2 atan2(0.5, 0.5) = 90 degrees. The y position steps from 0 to -179.
        let k = |a: f32, b: f32| vec![[0.0, a, 0.0, 0.0], [1.0, b, 0.0, 0.0]];
        let curve = |prop: &str, keys| UiCurve {
            path: "Box".into(),
            prop: prop.into(),
            keys,
        };
        let clip = UiClip {
            name: "x".into(),
            length: 1.0,
            looping: false,
            curves: vec![
                curve("rot.z", k(0.0, 1.0)),
                curve("rot.w", k(1.0, 0.0)),
                curve(
                    "m_AnchoredPosition.y",
                    vec![
                        [0.0, 0.0, f32::INFINITY, f32::INFINITY],
                        [0.5, -179.0, 0.0, 0.0],
                    ],
                ),
                curve("m_IsActive", k(0.0, 1.0)),
            ],
            events: vec![],
            sprites: vec![],
        };
        let mut r = UiRect {
            anchor_min: [0.5; 2],
            anchor_max: [0.5; 2],
            pos: [24.0, 10.0],
            size: [100.0; 2],
            pivot: [0.5; 2],
            scale: [1.0; 2],
            rotation: 0.0,
        };
        assert!(apply_rect(&clip, "Box", 0.5, &mut r));
        assert!((r.rotation - 90.0).abs() < 1e-3, "{}", r.rotation);
        assert_eq!(r.pos, [24.0, -179.0]);
        assert!(!apply_rect(&clip, "Other", 0.5, &mut r));
    }
}
