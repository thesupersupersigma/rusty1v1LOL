//! The skins' effects and the player's body effects (Task 20, `docs/port/skins.md` §6): what the original's
//! `SkinPack.SpecialEffectsDictionary`, `PlayerEffects` and `DissolveEffect` draw on a character. A Mythic skin
//! carries its particle systems on its bones (sparks, lava, snow, smoke, lightning) and the Jade Dragon its
//! dragon on a path; a body tints (`PlayTintEffect`) and dissolves in when it spawns and out when it dies. The
//! numbers come from the skin packs and the player prefab through `tools/scripts/skin_fx_assets.py`
//! (`fx_skins/skins.ron`, its particle systems in `fx_skins/fx.ron`); without the files, or with
//! `--without skin-fx`, characters look as before.
use bevy::prelude::*;
use bevy::world_serialization::WorldAssetRoot;
use rusty1v1_sim::event::SimEvent;
use rusty1v1_sim::world::EntityId;
use serde::Deserialize;
use std::collections::HashMap;

use crate::ability_art::{AbilityArt, Follow, LineFx};
use crate::boot::TextFile;
use crate::character::{Model, Rigs};
use crate::scene::{Avatars, SceneSet};
use crate::sim::Sim;
use crate::skins::Skins;
use crate::toon::ToonMaterial;

const FILE: &str = "fx_skins/skins.ron";
const VERSION: u32 = 1;

/// `skins.ron` (field meanings: `skin_fx_assets.py`).
#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct SkinTable {
    pub version: u32,
    /// By body part (`SkinPack.SpecialEffectsDictionary`'s keys; `skins.ron`'s `body`).
    pub parts: HashMap<String, Vec<Attach>>,
    pub player: PlayerFx,
    /// `TintEffectParams` by use: `combust_tick`, `burn`, `dash`.
    pub tints: HashMap<String, Tint>,
    /// `Combust UX.asset` `TickBombIntervals`.
    pub combust_ticks: Vec<(f32,)>,
    pub burning: Burning,
}

/// One GameObject of a part's effects: its place under `bone` (in the skin's GLB), its particle systems
/// (`effect`, of `fx_skins/fx.ron`); `menu`: under `MenuSpecialEffectContainer`, shown in the menus only;
/// `upright`: held at this world rotation (`StaticTransform._freezeRotation`).
#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct Attach {
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: [f32; 3],
    pub bone: String,
    pub effect: String,
    pub menu: bool,
    pub upright: Option<[f32; 4]>,
    pub dragon: Option<Dragon>,
}

/// `JadeDragonSkinVFX`: the head follows `path` (a closed polyline in the effect's frame) at `speed` m/s
/// (`PathFollower`); the line behind it holds the head's last `points` places, one every `spacing` metres
/// (`LocalTrailRenderer`).
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Dragon {
    pub path: Vec<[f32; 3]>,
    pub closed: bool,
    pub speed: f32,
    pub spacing: f32,
    pub points: usize,
    pub line: String,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct PlayerFx {
    pub dissolve: DissolveDef,
    /// `PlayerEffects._ultimateReadyTintEffect` (no champion has an ultimate: never played).
    pub ultimate: Tint,
    pub spawn: Option<Placed>,
    pub death: Option<Placed>,
}

/// `PlayerEffects._dissolveLength` and `PlayerDissolve_0.mat`: `_EdgeColor` (HDR), `_EdgeWidth`, the noise scale
/// and the mask texture.
#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct DissolveDef {
    pub length: f32,
    pub edge: [f32; 3],
    pub width: f32,
    pub noise_scale: f32,
    pub mask: Option<String>,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct Placed {
    pub effect: String,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: [f32; 3],
}

/// `TintEffectParams`.
#[derive(Deserialize, Default, Debug, Clone, Copy, PartialEq)]
#[serde(default)]
pub struct Tint {
    pub color: [f32; 4],
    pub ease_in: f32,
    pub ease_out: f32,
    pub instant: bool,
}

/// The `Burning` HUD effect (`ability_fx_combust.rs`).
#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct Burning {
    pub color: [f32; 3],
    pub start: Vec<[f32; 4]>,
    pub end: Vec<[f32; 4]>,
    pub effect: String,
    /// `UIParticle.m_Scale3D`: canvas pixels per particle unit.
    pub scale: f32,
    /// The background sprite's border (left, bottom, right, top; texture pixels), how many canvas pixels one
    /// of them is, and the canvas's width (`CanvasScaler`: it scales with the screen's width).
    pub border: [f32; 4],
    pub corner: f32,
    pub canvas_width: f32,
}

/// `PlayerEffects.PlayTintEffect`: how much of the tint shows `age` seconds after it started (x the colour's
/// alpha), `None` once it is over. It eases in over `EaseInDuration` (`age / in`), then out over
/// `EaseOutDuration` (`1 - (age - in) / out`); `IsInstant` rounds the way in up and the way out down, so the
/// tint is full for the whole ease-in and gone when the ease-out ends.
pub fn tint_amount(t: &Tint, age: f32) -> Option<f32> {
    if age <= t.ease_in {
        let k = if t.ease_in <= 0.0 {
            1.0
        } else {
            age / t.ease_in
        };
        return Some(if t.instant { k.ceil() } else { k });
    }
    let out = age - t.ease_in;
    if out > t.ease_out {
        return None;
    }
    let k = if t.ease_out <= 0.0 {
        1.0
    } else {
        out / t.ease_out
    };
    Some(1.0 - if t.instant { k.floor() } else { k })
}

/// `DissolveEffect.CalcPhase`: the phase `age` seconds into a dissolve of `length` (0 whole, 1 gone); an
/// appearing one runs backwards. `None` once it is over.
pub fn dissolve_phase(age: f32, length: f32, appearing: bool) -> Option<f32> {
    if age >= length {
        return None;
    }
    let k = if length > 0.0 { age / length } else { 1.0 };
    Some(if appearing { 1.0 - k } else { k })
}

/// The point `dist` metres along a polyline (closed: the last point joins the first, and the distance wraps:
/// `VertexPath.GetPointAtDistance` with `EndOfPathInstruction.Loop`), and the direction there.
pub fn along(path: &[Vec3], closed: bool, dist: f32) -> (Vec3, Vec3) {
    let n = path.len();
    if n < 2 {
        return (path.first().copied().unwrap_or(Vec3::ZERO), Vec3::Z);
    }
    let segments = if closed { n } else { n - 1 };
    let seg = |i: usize| (path[i], path[(i + 1) % n]);
    let total: f32 = (0..segments).map(|i| seg(i).0.distance(seg(i).1)).sum();
    let mut left = if closed {
        dist.rem_euclid(total.max(1e-6))
    } else {
        dist.clamp(0.0, total)
    };
    for i in 0..segments {
        let (a, b) = seg(i);
        let len = a.distance(b);
        if left <= len || i == segments - 1 {
            let dir = (b - a).normalize_or(Vec3::Z);
            return (a + dir * left.min(len), dir);
        }
        left -= len;
    }
    (path[0], Vec3::Z)
}

/// `LocalTrailRenderer`: the line's points. The last point is where the head is; a new one is added when the
/// head is more than `spacing` from the last added place; only the newest `max` are kept (0: all).
#[derive(Default, Debug)]
pub struct Trail {
    pub points: Vec<Vec3>,
    last: Vec3,
}

impl Trail {
    pub fn update(&mut self, head: Vec3, spacing: f32, max: usize) {
        if self.points.is_empty() {
            self.points.push(head);
            self.last = head;
            return;
        }
        if let Some(p) = self.points.last_mut() {
            *p = head;
        }
        if head.distance(self.last) > spacing {
            self.points.push(head);
            if max > 0 && self.points.len() > max {
                let extra = self.points.len() - max;
                self.points.drain(..extra);
            }
            self.last = head;
        }
    }
}

/// What the skins' effects draw with, once loaded. `data` is `None` without the file.
#[derive(Resource, Default)]
pub struct SkinFx {
    pub data: Option<SkinTable>,
    /// `--without skin-fx`.
    off: bool,
    mask: Option<Handle<Image>>,
}

impl SkinFx {
    /// The numbers, when the skins' effects are on.
    pub fn on(&self) -> Option<&SkinTable> {
        self.data.as_ref().filter(|_| !self.off)
    }
}

/// The tints playing, by avatar (`PlayerEffects._tintCts`: a new one replaces the one before).
#[derive(Resource, Default)]
pub struct Tints(HashMap<EntityId, (Tint, f32)>);

impl Tints {
    /// `PlayerEffects.PlayTintEffect(tint)` on avatar `id`.
    pub fn play(&mut self, id: EntityId, tint: Tint) {
        self.0.insert(id, (tint, 0.0));
    }
}

/// The dissolves running, by avatar: seconds in, appearing (a spawn) or not (a death). `scene.rs` keeps a dead
/// body drawn while it is here.
#[derive(Resource, Default)]
pub struct Fading(pub HashMap<EntityId, (f32, bool)>);

#[derive(Resource)]
struct Loading(Handle<TextFile>);

fn start(
    mut commands: Commands,
    server: Res<AssetServer>,
    without: Option<Res<crate::cli::Without>>,
) {
    commands.insert_resource(Loading(server.load(FILE)));
    commands.insert_resource(SkinFx {
        off: without.is_some_and(|w| !w.on("skin-fx")),
        ..default()
    });
}

fn finish(
    mut commands: Commands,
    server: Res<AssetServer>,
    loading: Option<Res<Loading>>,
    files: Res<Assets<TextFile>>,
    mut fx: ResMut<SkinFx>,
) {
    let Some(l) = loading else { return };
    if server.load_state(l.0.id()).is_loading() {
        return;
    }
    commands.remove_resource::<Loading>();
    let parsed = files.get(&l.0).and_then(|f| {
        ron::from_str::<SkinTable>(&f.0)
            .map_err(|e| warn!("{FILE}: {e}"))
            .ok()
            .filter(|d| d.version == VERSION)
    });
    let Some(data) = parsed else {
        info!("no {FILE} (tools/scripts/skin_fx_assets.py): skins are drawn without their effects");
        return;
    };
    fx.mask = data
        .player
        .dissolve
        .mask
        .as_ref()
        .map(|m| server.load(format!("fx_skins/textures/{m}.png")));
    info!("{FILE}: {} skin parts with effects", data.parts.len());
    fx.data = Some(data);
}

/// The model's effects are attached.
#[derive(Component)]
struct Attached;

/// A skin effect of avatar `.0`, hidden with its bone.
#[derive(Component)]
struct SkinEffect;

/// The dragon's line, of head `.0`.
#[derive(Component)]
struct DragonLine(Entity);

/// The dragon's head: where it is on its path, its line.
#[derive(Component)]
struct DragonFx {
    def: Dragon,
    path: Vec<Vec3>,
    dist: f32,
    trail: Trail,
    /// The effect's root under the bone.
    base: Transform,
    line: Entity,
}

/// A model whose rig is ready gets its body part's effects (`SkinPack.InitSpecialEffects`): each on its bone.
/// Those under `MenuSpecialEffectContainer` show in the menus only (`InitSkinPack`: `player == null`).
#[allow(clippy::too_many_arguments)]
fn attach(
    mut commands: Commands,
    fx: Res<SkinFx>,
    skins: Option<Res<Skins>>,
    rigs: Res<Rigs>,
    sim: Option<Res<Sim>>,
    mut art: ResMut<AbilityArt>,
    models: Query<(Entity, &Model, &WorldAssetRoot), Without<Attached>>,
    children: Query<&Children>,
    names: Query<&Name>,
) {
    let (Some(data), Some(skins)) = (fx.on(), skins) else {
        return;
    };
    for (model, id, scene) in &models {
        if !rigs.0.contains_key(&id.0) {
            continue;
        }
        let Some(list) = skins.body_of(&scene.0).and_then(|b| data.parts.get(b)) else {
            commands.entity(model).insert(Attached);
            continue;
        };
        // The particle tables arrive on their own: wait for them.
        if !list.iter().all(|a| art.has_effect(&a.effect)) {
            continue;
        }
        commands.entity(model).insert(Attached);
        for a in list.iter().filter(|a| !a.menu || sim.is_none()) {
            let Some(bone) = children
                .iter_descendants(model)
                .find(|&e| names.get(e).is_ok_and(|n| n.as_str() == a.bone))
            else {
                warn!("skin effect {}: no bone {}", a.effect, a.bone);
                continue;
            };
            let base = crate::building_fx::trs(a.pos, a.rot, a.scale);
            let upright = a.upright.map(|q| Quat::from_array(q).normalize());
            let Some(effect) = art.effect(&mut commands, &a.effect, Transform::IDENTITY, 1.0)
            else {
                continue;
            };
            commands
                .entity(effect)
                .insert((Follow(bone, base, upright), SkinEffect));
            if let Some(d) = &a.dragon {
                let path: Vec<Vec3> = d.path.iter().map(|&p| Vec3::from(p)).collect();
                if let Some(line) = art.line(&mut commands, &d.line, Vec3::ZERO, Vec3::ZERO) {
                    commands.entity(line).insert(DragonLine(effect));
                    commands.entity(effect).insert(DragonFx {
                        def: d.clone(),
                        path,
                        dist: 0.0,
                        trail: Trail::default(),
                        base,
                        line,
                    });
                }
            }
        }
    }
}

/// The dragon's head moves along its path (`PathFollower.Update`: `distanceTravelled += speed * dt`, the
/// position and the rotation of the path there) and its line follows (`LocalTrailRenderer.Update`).
fn dragons(
    time: Res<Time>,
    lockstep: Option<Res<crate::scene::Lockstep>>,
    sim: Option<Res<Sim>>,
    helper: TransformHelper,
    mut heads: Query<(&mut DragonFx, &mut Follow)>,
    mut lines: Query<&mut LineFx>,
) {
    let dt = match (lockstep.is_some_and(|l| l.0), &sim) {
        (true, Some(sim)) => sim.world().cfg.dt,
        _ => time.delta_secs().min(0.1),
    };
    for (mut d, mut follow) in &mut heads {
        let d = &mut *d;
        d.dist += d.def.speed * dt;
        let (at, dir) = along(&d.path, d.def.closed, d.dist);
        // The head looks along the path (`GetRotationAtDistance`; its normal taken as up, inferred).
        let head = Transform::from_translation(at).looking_to(dir, Vec3::Y);
        follow.1 = d.base * head;
        d.trail.update(at, d.def.spacing, d.def.points);
        let Ok(root) = helper.compute_global_transform(follow.0) else {
            continue;
        };
        let root = root.mul_transform(d.base);
        if let Ok(mut line) = lines.get_mut(d.line) {
            line.path = d
                .trail
                .points
                .iter()
                .map(|&p| root.transform_point(p))
                .collect();
            line.keep = true;
        }
    }
}

/// A skin effect is drawn while its bone is (a dead or hidden body's effects go with it); the dragon's line
/// goes and hides with its head.
fn visible(
    mut commands: Commands,
    mut effects: Query<(&Follow, &mut Visibility), With<SkinEffect>>,
    mut lines: Query<(Entity, &DragonLine, &mut Visibility), Without<SkinEffect>>,
    shown: Query<&InheritedVisibility>,
) {
    for (f, mut v) in &mut effects {
        let on = shown.get(f.0).is_ok_and(|i| i.get());
        v.set_if_neq(if on {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    for (line, head, mut v) in &mut lines {
        match effects.get(head.0) {
            Ok((_, head)) => {
                v.set_if_neq(*head);
            }
            Err(_) => commands.entity(line).try_despawn(),
        }
    }
}

/// `_EdgeColor` is HDR and the original's project blends in gamma space: brought to linear light per channel
/// (inferred).
fn edge(c: [f32; 3]) -> Vec3 {
    Vec3::from(c.map(|v| v.max(0.0).powf(2.2)))
}

/// Spawns and deaths (`PlayerEffects.ApplyCreationEffect` / `ApplyDestroyEffect`): the body dissolves in over
/// `_dissolveLength` with `_spawnEffect`, or out with `_deathEffectPrefab` following it.
fn events(
    mut commands: Commands,
    sim: Res<Sim>,
    fx: Res<SkinFx>,
    avatars: Option<Res<Avatars>>,
    mut art: ResMut<AbilityArt>,
    mut fading: ResMut<Fading>,
) {
    let (Some(data), Some(avatars)) = (fx.on(), avatars) else {
        return;
    };
    let root = |id: EntityId| avatars.views.get(id as usize).map(|v| v.root);
    let mut play = |commands: &mut Commands, id: EntityId, p: &Option<Placed>| {
        let (Some(p), Some(root)) = (p, root(id)) else {
            return;
        };
        if let Some(e) = art.effect(commands, &p.effect, Transform::IDENTITY, 1.0) {
            let at = crate::building_fx::trs(p.pos, p.rot, p.scale);
            commands.entity(e).insert(Follow(root, at, None));
        }
    };
    for e in &sim.events {
        match *e {
            SimEvent::Spawned { player, .. } | SimEvent::Respawned { player, .. } => {
                fading.0.insert(player, (0.0, true));
                play(&mut commands, player, &data.player.spawn);
            }
            SimEvent::Killed { victim, .. } => {
                fading.0.insert(victim, (0.0, false));
                play(&mut commands, victim, &data.player.death);
            }
            _ => {}
        }
    }
}

/// The tints and dissolves advance and are written to the bodies' materials (`SetRenderersTintState`,
/// `DissolveEffect.SetPhase`).
#[allow(clippy::too_many_arguments)]
fn bodies(
    time: Res<Time>,
    fx: Res<SkinFx>,
    lockstep: Option<Res<crate::scene::Lockstep>>,
    sim: Option<Res<Sim>>,
    rigs: Res<Rigs>,
    mut tints: ResMut<Tints>,
    mut fading: ResMut<Fading>,
    mut toons: ResMut<Assets<ToonMaterial>>,
) {
    let dt = match (lockstep.is_some_and(|l| l.0), &sim) {
        (true, Some(sim)) => sim.world().cfg.dt,
        _ => time.delta_secs(),
    };
    let mut each = |id: EntityId, f: &mut dyn FnMut(&mut ToonMaterial)| {
        for h in rigs.0.get(&id).iter().flat_map(|r| &r.toons) {
            if let Some(mut m) = toons.get_mut(h) {
                f(&mut m);
            }
        }
    };
    tints.0.retain(|&id, (tint, age)| {
        let amount = tint_amount(tint, *age);
        *age += dt;
        let c = tint.color;
        each(id, &mut |m| {
            m.set_tint([c[0], c[1], c[2]], c[3] * amount.unwrap_or(0.0))
        });
        amount.is_some()
    });
    let Some(d) = fx.on().map(|t| &t.player.dissolve) else {
        fading.0.clear();
        return;
    };
    fading.0.retain(|&id, (age, appearing)| {
        *age += dt;
        let phase = dissolve_phase(*age, d.length, *appearing);
        each(id, &mut |m| {
            m.set_dissolve(
                phase.unwrap_or(0.0),
                d.width,
                d.noise_scale,
                edge(d.edge),
                fx.mask.clone(),
            )
        });
        phase.is_some()
    });
}

pub struct SkinFxPlugin;

impl Plugin for SkinFxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Tints>()
            .init_resource::<Fading>()
            .add_systems(Startup, start)
            .add_systems(Update, (finish, attach, visible))
            .add_systems(
                Update,
                events.in_set(SceneSet::Sync).run_if(resource_exists::<Sim>),
            )
            .add_systems(Update, bodies.in_set(SceneSet::Draw))
            .add_systems(
                PostUpdate,
                dragons
                    .after(bevy::app::AnimationSystems)
                    .before(crate::ability_art::follow),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_systems_can_run() {
        crate::ability_art::assert_no_conflicts(attach);
        crate::ability_art::assert_no_conflicts(dragons);
        crate::ability_art::assert_no_conflicts(visible);
        crate::ability_art::assert_no_conflicts(events);
        crate::ability_art::assert_no_conflicts(bodies);
    }

    #[test]
    fn a_tint_eases_in_and_out() {
        // Burn: 0.5 s in, 0.5 s out.
        let burn = Tint {
            color: [1.0, 0.317, 0.0, 1.0],
            ease_in: 0.5,
            ease_out: 0.5,
            instant: false,
        };
        assert_eq!(tint_amount(&burn, 0.0), Some(0.0));
        assert_eq!(tint_amount(&burn, 0.25), Some(0.5));
        assert_eq!(tint_amount(&burn, 0.5), Some(1.0));
        assert_eq!(tint_amount(&burn, 0.75), Some(0.5));
        assert_eq!(tint_amount(&burn, 1.0), Some(0.0));
        assert_eq!(tint_amount(&burn, 1.01), None);
        // Combust's tick bomb: instant, 0.05 s in, nothing out: ceil(age / 0.05) is 0 at the start and 1 until
        // 0.05 s; then the ease-out of 0 s is floor(1) = 1 gone.
        let tick = Tint {
            color: [1.0; 4],
            ease_in: 0.05,
            ease_out: 0.0,
            instant: true,
        };
        assert_eq!(tint_amount(&tick, 0.0), Some(0.0));
        assert_eq!(tint_amount(&tick, 0.01), Some(1.0));
        assert_eq!(tint_amount(&tick, 0.05), Some(1.0));
        assert_eq!(tint_amount(&tick, 0.06), None);
        // The ultimate's: no ease-in (full at once), 0.5 s out.
        let ult = Tint {
            color: [1.0; 4],
            ease_in: 0.0,
            ease_out: 0.5,
            instant: false,
        };
        assert_eq!(tint_amount(&ult, 0.0), Some(1.0));
        assert_eq!(tint_amount(&ult, 0.25), Some(0.5));
    }

    #[test]
    fn a_body_dissolves_over_its_length() {
        // 0.75 s: a death goes 0 -> 1, a spawn 1 -> 0.
        assert_eq!(dissolve_phase(0.0, 0.75, false), Some(0.0));
        assert_eq!(dissolve_phase(0.375, 0.75, false), Some(0.5));
        assert_eq!(dissolve_phase(0.375, 0.75, true), Some(0.5));
        assert_eq!(dissolve_phase(0.15, 0.75, true), Some(0.8));
        assert_eq!(dissolve_phase(0.75, 0.75, false), None);
    }

    #[test]
    fn the_dragon_walks_its_path_by_distance() {
        // A 1 m square, closed: 4 m round. 0.5 m is half way along the first side, 1.5 m half way up the second,
        // 4.5 m is 0.5 m again.
        let square = [Vec3::ZERO, Vec3::X, Vec3::new(1.0, 1.0, 0.0), Vec3::Y];
        assert_eq!(
            along(&square, true, 0.5),
            (Vec3::new(0.5, 0.0, 0.0), Vec3::X)
        );
        assert_eq!(
            along(&square, true, 1.5),
            (Vec3::new(1.0, 0.5, 0.0), Vec3::Y)
        );
        assert_eq!(along(&square, true, 4.5).0, Vec3::new(0.5, 0.0, 0.0));
        // The closing side: 3.5 m is half way back down from (0, 1) to the start.
        assert_eq!(along(&square, true, 3.5).0, Vec3::new(0.0, 0.5, 0.0));
        // Open: it stops at the end.
        assert_eq!(along(&square, false, 9.0).0, Vec3::Y);
    }

    #[test]
    fn the_dragons_line_keeps_its_newest_points() {
        let mut t = Trail::default();
        // The head moves 0.06 m a step along x; a point is added when it is more than 0.1 m from the last added.
        for i in 0..=10 {
            t.update(Vec3::X * 0.06 * i as f32, 0.1, 3);
        }
        // `LocalTrailRenderer.Update` first moves the last point to the head, then adds one past 0.1 m: so each
        // added point is the head's place when the next one is added. Added at 0.12, 0.24, .., 0.6 (the newest at
        // 0.6 twice: the one the head moved and the new one); the newest three are 0.48, 0.6, 0.6.
        assert_eq!(t.points.len(), 3);
        assert!((t.points[2].x - 0.6).abs() < 1e-6 && (t.points[1].x - 0.6).abs() < 1e-6);
        assert!((t.points[0].x - 0.48).abs() < 1e-6);
        // Between two additions the last point follows the head.
        t.update(Vec3::X * 0.65, 0.1, 3);
        assert!((t.points[2].x - 0.65).abs() < 1e-6 && t.points.len() == 3);
    }

    #[test]
    #[cfg_attr(
        not(game_data),
        ignore = "needs ignored/assets/fx_skins (skin_fx_assets.py)"
    )]
    fn the_extracted_file_parses() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../ignored/assets/fx_skins/skins.ron"
        );
        let Ok(text) = std::fs::read_to_string(path) else {
            eprintln!("skipped: no {path}");
            return;
        };
        let t: SkinTable = ron::from_str(&text).unwrap();
        assert_eq!(t.version, VERSION);
        assert_eq!(t.parts["Character_Rock_Golem_Mythic"].len(), 7);
        let jade = t.parts["Character_Samurai_Warrior_Mythic"][0]
            .dragon
            .as_ref()
            .unwrap();
        assert_eq!((jade.speed, jade.points, jade.closed), (1.5, 15, true));
        assert_eq!(t.combust_ticks.len(), 9);
        assert_eq!(t.tints["dash"].ease_out, 0.5);
        assert_eq!(t.player.dissolve.length, 0.75);
    }
}
