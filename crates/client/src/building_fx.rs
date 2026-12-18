//! Building visuals (Task 20, `docs/port/client.md` "Building visuals (Task 20)"): what the original's `Building`,
//! `BuildingEffects`, `FloatingHealthBar` and `BuildingManager` draw around a piece. A piece's opacity follows its
//! health, a piece broken by the own hit fades out, a pickaxe hit shakes it, placing it on the ground puffs dust,
//! a health bar floats over a damaged piece, and the placement preview is the piece itself, tinted, see-through
//! and sliding to its new slot. The numbers come from the piece prefabs through
//! `tools/scripts/building_fx_assets.py` (`fx_building/building.ron`); without the file, or with
//! `--without building-fx`, pieces look as before (`pieces.rs`).
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use rusty1v1_data::building::BuildingType;
use rusty1v1_sim::combat;
use rusty1v1_sim::event::{SimEvent, Target};
use rusty1v1_sim::world::PieceId;
use serde::Deserialize;
use std::collections::HashMap;

use crate::ability_art::AbilityArt;
use crate::boot::TextFile;
use crate::edit::Editor;
use crate::particles::hermite;
use crate::pieces::PieceViews;
use crate::scene::{MainCamera, SceneSet};
use crate::sim::Sim;
use crate::toon::ToonMaterial;

const FILE: &str = "fx_building/building.ron";
const VERSION: u32 = 1;

/// `building.ron` (field meanings: `building_fx_assets.py`). Colours are sRGB with alpha, as Unity keeps them.
#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct BuildingFx {
    pub version: u32,
    /// `PlayerBuildingManager.animationDuration` and `animationCurve`: the preview's slide to a new slot.
    pub slide: f32,
    pub slide_curve: Vec<[f32; 4]>,
    /// `buildingRightColor`, `buildingWrongColor`, `buildingEditingColor`, `buildingHitColor`.
    pub right: [f32; 4],
    pub wrong: [f32; 4],
    pub editing: [f32; 4],
    pub hit: [f32; 4],
    /// By prefab name (`Wall`, `Floor`, `Ramp`, `Roof`).
    pub pieces: HashMap<String, PieceFx>,
    /// `ToggleableBuildingPart.rotArr`: an arrow's turn (degrees about its z) per `ToggleDirection`.
    pub arrow_turn: [f32; 6],
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct PieceFx {
    /// `Building._minAlpha`, `_maxAlpha`: the opacity at no and at full health.
    pub min_alpha: f32,
    pub max_alpha: f32,
    /// `_destructionAnimationDelay`: how long a piece the own hit broke fades.
    pub destruction: f32,
    pub renderer_offset: [f32; 3],
    pub bar: Bar,
    pub creation: Option<Creation>,
    /// The `Shake` clip's scale curve (time, value, in, out) and length.
    pub shake: Vec<[f32; 4]>,
    pub shake_length: f32,
    pub tiles: Vec<Tile>,
}

/// `HealthBar`: where it floats in the piece, its size (x, y), `FloatingHealthBar._timeToShow`, and the two
/// colours of `greenred.png` (the filled part, the rest).
#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct Bar {
    pub pos: [f32; 3],
    pub scale: [f32; 3],
    pub show: f32,
    pub fill: [f32; 3],
    pub rest: [f32; 3],
}

/// `BuildingEffects._creationEffectParticles`: the effect (of `fx_building/fx.ron`) and its place in the piece.
#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct Creation {
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: [f32; 3],
    pub effect: String,
}

/// An edit tile (`ToggleableBuildingPart` on a cube): its place in the piece and its colours; `lift`: a roof's
/// tile moves by this while it is off (`PyramidToggleableBuildingPart.diff`); `arrow`: a ramp's arrow tile.
#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct Tile {
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: [f32; 3],
    pub name: String,
    pub toggled: [f32; 4],
    pub untoggled: [f32; 4],
    pub error: [f32; 4],
    pub lift: [f32; 3],
    pub arrow: Option<ArrowDef>,
}

/// The arrow of a ramp tile: the `Arrow` object under the tile (turned about its z per direction) and the plane
/// under it that shows `arrow.png`.
#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct ArrowDef {
    pub pos: [f32; 3],
    pub scale: [f32; 3],
    pub quad: Trs,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct Trs {
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: [f32; 3],
}

impl Trs {
    pub fn transform(&self) -> Transform {
        trs(self.pos, self.rot, self.scale)
    }
}

pub fn trs(pos: [f32; 3], rot: [f32; 4], scale: [f32; 3]) -> Transform {
    Transform {
        translation: Vec3::from(pos),
        rotation: Quat::from_array(rot).normalize(),
        scale: Vec3::from(scale),
    }
}

/// The prefab name of a piece kind (`building.ron`'s keys).
pub fn prefab(kind: BuildingType) -> &'static str {
    match kind {
        BuildingType::Wall => "Wall",
        BuildingType::Floor => "Floor",
        BuildingType::Ramp => "Ramp",
        BuildingType::Roof => "Roof",
        BuildingType::Unknown(_) => "",
    }
}

/// `Building.GetBuildingAlpha`: `Mathf.Lerp(_minAlpha, _maxAlpha, Health / MaxHealth)` (clamped as `Lerp` is).
pub fn health_alpha(p: &PieceFx, health: i32, max: i32) -> f32 {
    let k = (health as f32 / max.max(1) as f32).clamp(0.0, 1.0);
    p.min_alpha + (p.max_alpha - p.min_alpha) * k
}

/// The colour a placed piece is drawn in (`Building.SetPlacedColor` / `UpdateBuildingAlpha`: the creator's colour,
/// which `PlayerColors.GetBuildingColor` makes white, with the health's alpha; `SetEditing`: a wall being edited
/// is (0, 0, 0, 0), another piece `buildingEditingColor`).
pub fn piece_color(
    fx: &BuildingFx,
    p: &PieceFx,
    kind: BuildingType,
    health: i32,
    max: i32,
    editing: bool,
) -> [f32; 4] {
    match (editing, kind) {
        (true, BuildingType::Wall) => [0.0; 4],
        (true, _) => fx.editing,
        _ => [1.0, 1.0, 1.0, health_alpha(p, health, max)],
    }
}

/// `Building.DieAnimationCoroutine`: the alpha `t` seconds into the fade, from the alpha the last hit left
/// (`_minAlpha`: the health is 0) to nothing over `_destructionAnimationDelay`.
pub fn dying_alpha(p: &PieceFx, t: f32) -> f32 {
    p.min_alpha * (1.0 - (t / p.destruction.max(1e-6)).clamp(0.0, 1.0))
}

/// The `Shake` clip `t` seconds after a hit: the piece's scale (1 once the clip is over).
pub fn shake_scale(p: &PieceFx, t: f32) -> f32 {
    if t >= p.shake_length || p.shake.is_empty() {
        1.0
    } else {
        hermite(&p.shake, t)
    }
}

/// `Building.MoveRendererCoroutine`: how far along its slide the preview is `t` seconds after its slot changed
/// (`animationCurve` over `t / animationDuration`; `Vector3.Lerp` clamps).
pub fn slide_at(fx: &BuildingFx, t: f32) -> f32 {
    if fx.slide <= 0.0 || fx.slide_curve.is_empty() {
        return 1.0;
    }
    hermite(&fx.slide_curve, (t / fx.slide).min(1.0)).clamp(0.0, 1.0)
}

/// `FloatingHealthBar`: shown at every change while under the maximum, hidden `_timeToShow` after each change
/// (every change starts its own `DisplayForLimitedTimeCoroutine`, and an older one hides the bar even when a
/// newer change showed it again: kept as it is).
#[derive(Default, Debug)]
pub struct BarState {
    pub shown: bool,
    pub value: i32,
    hides: Vec<f32>,
}

impl BarState {
    /// `OnValueChanged(health)` at time `now`.
    pub fn changed(&mut self, health: i32, max: i32, now: f32, show: f32) {
        self.value = health;
        if health < max {
            self.shown = true;
            self.hides.push(now + show);
        } else {
            self.shown = false;
        }
    }

    /// The end of a frame at `now`: the coroutines whose time is up hide the bar.
    pub fn tick(&mut self, now: f32) {
        let before = self.hides.len();
        self.hides.retain(|&t| t > now);
        if self.hides.len() != before {
            self.shown = false;
        }
    }
}

/// What the building visuals draw with, once loaded. `data` is `None` without the file.
#[derive(Resource, Default)]
pub struct Fx {
    pub data: Option<BuildingFx>,
    /// `--without building-fx`.
    off: bool,
    pub arrow: Handle<Image>,
    pub arrow_mesh: Handle<Mesh>,
    quad: Handle<Mesh>,
    bar_fill: Handle<StandardMaterial>,
    bar_rest: Handle<StandardMaterial>,
    /// Tile and arrow materials by colour.
    pub tile_mats: HashMap<[u32; 4], Handle<StandardMaterial>>,
    pub arrow_mat: Handle<StandardMaterial>,
}

impl Fx {
    /// The numbers, when the visuals are on.
    pub fn on(&self) -> Option<&BuildingFx> {
        self.data.as_ref().filter(|_| !self.off)
    }

    pub fn piece(&self, kind: BuildingType) -> Option<(&BuildingFx, &PieceFx)> {
        let fx = self.on()?;
        Some((fx, fx.pieces.get(prefab(kind))?))
    }

    /// `Material/EditLayout Floor.mat` (`Shader Graphs/BuildingOpaqueShader`: lit, metallic 0.82, smoothness 1)
    /// in a tile's colour.
    pub fn tile_material(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        c: [f32; 4],
    ) -> Handle<StandardMaterial> {
        self.tile_mats
            .entry(c.map(f32::to_bits))
            .or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: Color::srgba(c[0], c[1], c[2], c[3]),
                    metallic: 0.82,
                    perceptual_roughness: 0.089,
                    ..default()
                })
            })
            .clone()
    }
}

/// Unity's built-in Plane (10 x 10 on XZ, facing +Y) as the arrow's plane uses it, mirrored into Bevy space: its
/// texture's u falls along +x and its v along Unity's +z (the built-in mesh's layout; `arrow.png` then points the
/// way `ToggleableBuildingPart.rotArr` names).
fn unity_plane() -> Mesh {
    let corners = [(-5.0, -5.0), (5.0, -5.0), (5.0, 5.0), (-5.0, 5.0)];
    let pos: Vec<[f32; 3]> = corners.iter().map(|&(x, z)| [x, 0.0, z]).collect();
    // Unity uv ((5 - x) / 10, (5 - z_unity) / 10) with z_unity = -z; Bevy's v runs down the image.
    let uv: Vec<[f32; 2]> = corners
        .iter()
        .map(|&(x, z)| [(5.0 - x) / 10.0, 1.0 - (5.0 + z) / 10.0])
        .collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 4])
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
    .with_inserted_indices(Indices::U32(vec![0, 2, 1, 0, 3, 2]))
}

#[derive(Resource)]
struct Loading(Handle<TextFile>);

fn load(mut commands: Commands, server: Res<AssetServer>) {
    commands.insert_resource(Loading(server.load(FILE)));
}

fn start(
    mut commands: Commands,
    without: Option<Res<crate::cli::Without>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    commands.insert_resource(Fx {
        off: without.is_some_and(|w| !w.on("building-fx")),
        arrow_mesh: meshes.add(unity_plane()),
        quad: meshes.add(Rectangle::new(1.0, 1.0)),
        ..default()
    });
}

fn finish(
    mut commands: Commands,
    server: Res<AssetServer>,
    loading: Option<Res<Loading>>,
    files: Res<Assets<TextFile>>,
    mut fx: ResMut<Fx>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(l) = loading else { return };
    if server.load_state(l.0.id()).is_loading() {
        return;
    }
    commands.remove_resource::<Loading>();
    let parsed = files.get(&l.0).and_then(|f| {
        ron::from_str::<BuildingFx>(&f.0)
            .map_err(|e| warn!("{FILE}: {e}"))
            .ok()
            .filter(|d| d.version == VERSION)
    });
    let Some(data) = parsed else {
        info!("no {FILE} (tools/scripts/building_fx_assets.py): pieces are drawn without their effects");
        return;
    };
    // `UI/HealthBar` over `greenred.png`: unlit, the two colours (inferred: the shader's code is not in the export).
    let flat = |c: [f32; 3]| StandardMaterial {
        base_color: Color::srgb(c[0], c[1], c[2]),
        unlit: true,
        cull_mode: None,
        ..default()
    };
    if let Some(bar) = data.pieces.values().next().map(|p| &p.bar) {
        fx.bar_fill = materials.add(flat(bar.fill));
        fx.bar_rest = materials.add(flat(bar.rest));
    }
    // `Material/arrow.mat`: Sprites/Default (unlit, alpha blended, both sides).
    fx.arrow = server.load("fx_building/textures/arrow.png");
    fx.arrow_mat = materials.add(StandardMaterial {
        base_color_texture: Some(fx.arrow.clone()),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        cull_mode: None,
        ..default()
    });
    info!("{FILE}: {} pieces", data.pieces.len());
    fx.data = Some(data);
}

/// The colour a piece's root is drawn in (`BuildingEffects.SetColor`): applied to the toon materials under it.
#[derive(Component, Clone, Copy, PartialEq, Debug)]
pub struct PieceColor(pub [f32; 4]);

/// The root's own copies of its parts' materials while its colour is not the plain one: (part, the shared material
/// it had, the copy).
#[derive(Component, Default)]
struct Painted(Vec<(Entity, Handle<ToonMaterial>, Handle<ToonMaterial>)>);

const PLAIN: [f32; 4] = [1.0; 4];

/// `BuildingEffects.SetColor` for every root with a [`PieceColor`]: its parts get their own material copies in
/// that colour (blended and writing depth when see-through); the plain colour gives the shared materials back.
/// A material swapped in from outside (City Of Gold paints after this) is copied anew.
fn paint(
    mut commands: Commands,
    mut roots: Query<(Entity, &PieceColor, Option<&mut Painted>)>,
    children: Query<&Children>,
    mut parts: Query<&mut MeshMaterial3d<ToonMaterial>>,
    mut toons: ResMut<Assets<ToonMaterial>>,
) {
    for (root, color, painted) in &mut roots {
        let plain = color.0 == PLAIN;
        let Some(mut painted) = painted else {
            if !plain {
                commands.entity(root).insert(Painted::default());
            }
            continue;
        };
        if plain {
            for (e, shared, copy) in painted.0.drain(..) {
                if let Ok(mut m) = parts.get_mut(e) {
                    if m.0 == copy {
                        m.0 = shared;
                    }
                }
                toons.remove(&copy);
            }
            commands.entity(root).remove::<Painted>();
            continue;
        }
        for e in children.iter_descendants(root) {
            let Ok(mut m) = parts.get_mut(e) else {
                continue;
            };
            let at = painted.0.iter().position(|p| p.0 == e);
            if at.is_some_and(|i| painted.0[i].2 == m.0) {
                continue;
            }
            // New here, or repainted by someone else: copy what it has now.
            let Some(src) = toons.get(&m.0).cloned() else {
                continue;
            };
            let copy = toons.add(src);
            let entry = (e, m.0.clone(), copy.clone());
            match at {
                Some(i) => {
                    toons.remove(&painted.0[i].2);
                    painted.0[i] = entry;
                }
                None => painted.0.push(entry),
            }
            m.0 = copy;
        }
        for (_, _, copy) in &painted.0 {
            if let Some(m) = toons.get(copy) {
                let l = Color::srgb(color.0[0], color.0[1], color.0[2]).to_linear();
                let want = Vec4::new(l.red, l.green, l.blue, color.0[3]);
                if m.toon.color != want {
                    if let Some(mut m) = toons.get_mut(copy) {
                        m.set_piece_color(color.0);
                    }
                }
            }
        }
    }
}

/// The preview sliding to its new slot (`Building.MoveRenderer`): from where it was drawn to its place.
#[derive(Component)]
pub struct Slide {
    pub from: Transform,
    pub to: Transform,
    pub t: f32,
}

fn slide(
    time: Res<Time>,
    fx: Res<Fx>,
    lockstep: Option<Res<crate::scene::Lockstep>>,
    sim: Option<Res<Sim>>,
    mut q: Query<(&mut Slide, &mut Transform)>,
) {
    let Some(data) = fx.on() else { return };
    let dt = match (lockstep.is_some_and(|l| l.0), &sim) {
        (true, Some(sim)) => sim.world().cfg.dt,
        _ => time.delta_secs(),
    };
    for (mut s, mut t) in &mut q {
        s.t += dt;
        let k = slide_at(data, s.t);
        t.translation = s.from.translation.lerp(s.to.translation, k);
        // `Quaternion.Lerp`.
        t.rotation = s.from.rotation.lerp(s.to.rotation, k);
    }
}

/// A piece the own hit broke, fading (`Building.DieAnimationCoroutine`).
#[derive(Component)]
struct Dying(f32, BuildingType);

/// A health bar's two parts (filled, rest), under the piece's bar node.
#[derive(Component)]
struct BarPart(bool);

/// Per placed piece: its shake's clock, its health bar and the health last seen.
#[derive(Default)]
struct Seen {
    health: i32,
    shake: Option<f32>,
    bar: BarState,
    bar_node: Option<Entity>,
}

#[derive(Resource, Default)]
struct State {
    seen: HashMap<PieceId, Seen>,
    now: f32,
}

/// Is the piece at `pos` touching the ground (`Building.IsTouchingGround`)? The sim's own test: a map collider
/// within `sizeXY / 2` of the slot (`World::on_ground`).
fn touches_ground(sim: &Sim, pos: Vec3) -> bool {
    let w = sim.world();
    let r = w.cfg.building.constants.size_xy / 2.0;
    let reach = Vec3::splat(r + 0.01);
    w.cfg
        .static_solids
        .near(pos - reach, pos + reach)
        .any(|s| s.sphere_contact(pos, r).is_some())
}

/// The sim's events: a piece placed on the ground puffs its creation effect (`BuildingEffects.ApplyCreationEffect`),
/// a pickaxe's hit shakes the piece (`TakeHit` with `playAnimation`: only the melee weapons have
/// `EffectsSettings.PlayHitAnimationForBuildings`), the own hit that breaks a piece marks it to fade (`Die`).
fn events(
    mut commands: Commands,
    sim: Res<Sim>,
    fx: Res<Fx>,
    mut art: ResMut<AbilityArt>,
    mut state: ResMut<State>,
    mut views: ResMut<PieceViews>,
) {
    if fx.on().is_none() {
        return;
    }
    let w = sim.world();
    for e in &sim.events {
        match e {
            SimEvent::PieceBuilt {
                kind, pos, yaw_deg, ..
            } => {
                let Some((_, p)) = fx.piece(*kind) else {
                    continue;
                };
                if let Some(c) = p.creation.as_ref().filter(|_| touches_ground(&sim, *pos)) {
                    let turn = Quat::from_rotation_y(yaw_deg.to_radians());
                    let at = Transform {
                        translation: *pos + turn * Vec3::from(c.pos),
                        rotation: turn * Quat::from_array(c.rot).normalize(),
                        scale: Vec3::ONE,
                    };
                    art.effect(&mut commands, &c.effect, at, c.scale[0]);
                }
            }
            SimEvent::Hit {
                shooter,
                slot,
                target: Target::Piece(id),
                ..
            } => {
                let melee = w
                    .avatar(*shooter)
                    .and_then(|a| w.cfg.kit.get(a.weapons.get(usize::from(*slot))?.def))
                    .is_some_and(combat::is_melee);
                if melee {
                    state.seen.entry(*id).or_default().shake = Some(0.0);
                }
            }
            SimEvent::PieceDamaged {
                piece,
                attacker,
                health,
                ..
            } if *attacker == sim.me => {
                // `HealthBar.OnValueChanged` runs for the own hits only (`isLocal`).
                if let Some(p) = w.pieces.get(piece) {
                    if let Some((_, def)) = fx.piece(p.kind) {
                        let now = state.now;
                        let seen = state.seen.entry(*piece).or_default();
                        seen.bar
                            .changed((*health).max(0), p.max_health, now, def.bar.show);
                    }
                }
                if *health <= 0 {
                    views.fade.insert(*piece);
                }
            }
            _ => {}
        }
    }
}

/// Every placed piece each frame: its colour from its health (or the edit), its shake, its health bar; the
/// pieces handed over to fade out.
#[allow(clippy::too_many_arguments)]
fn looks(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<Sim>,
    fx: Res<Fx>,
    editor: Res<Editor>,
    lockstep: Option<Res<crate::scene::Lockstep>>,
    camera: Option<Single<&GlobalTransform, With<MainCamera>>>,
    mut state: ResMut<State>,
    mut views: ResMut<PieceViews>,
    mut transforms: Query<&mut Transform, Without<BarPart>>,
    mut colors: Query<&mut PieceColor>,
    mut dying: Query<(Entity, &mut Dying)>,
    mut bar_parts: Query<(&BarPart, &ChildOf, &mut Transform)>,
) {
    if fx.on().is_none() {
        return;
    }
    let dt = if lockstep.is_some_and(|l| l.0) {
        sim.world().cfg.dt
    } else {
        time.delta_secs()
    };
    state.now += dt;
    let now = state.now;
    let w = sim.world();
    // Pieces the own hit broke: `pieces.rs` kept their entity; they fade and go.
    for (entity, kind) in views.fading.drain(..) {
        commands.entity(entity).insert(Dying(0.0, kind));
    }
    for (entity, mut d) in &mut dying {
        let Some((_, p)) = fx.piece(d.1) else {
            commands.entity(entity).try_despawn();
            continue;
        };
        d.0 += dt;
        if d.0 > p.destruction {
            commands.entity(entity).try_despawn();
            continue;
        }
        let c = PieceColor([1.0, 1.0, 1.0, dying_alpha(p, d.0)]);
        match colors.get_mut(entity) {
            Ok(mut have) => *have = c,
            Err(_) => {
                commands.entity(entity).insert(c);
            }
        }
    }
    let state = &mut *state;
    state.seen.retain(|id, seen| {
        let keep = w.pieces.contains_key(id);
        if !keep {
            if let Some(e) = seen.bar_node.take() {
                commands.entity(e).try_despawn();
            }
        }
        keep
    });
    let editing = editor.0.as_ref().map(|e| e.piece);
    let eye = camera.as_ref().map(|c| c.compute_transform());
    for piece in w.pieces.values().filter(|p| !p.is_scene()) {
        let (Some(root), Some((data, p))) = (views.root(piece.id), fx.piece(piece.kind)) else {
            continue;
        };
        let seen = state.seen.entry(piece.id).or_insert_with(|| Seen {
            health: piece.health,
            ..default()
        });
        // `Building.RestoreHealth`: a heal shows the bar to everyone.
        if piece.health > seen.health {
            seen.bar
                .changed(piece.health, piece.max_health, now, p.bar.show);
        }
        seen.health = piece.health;
        seen.bar.tick(now);
        // The colour.
        let want = PieceColor(piece_color(
            data,
            p,
            piece.kind,
            piece.health,
            piece.max_health,
            editing == Some(piece.id),
        ));
        match colors.get_mut(root) {
            Ok(mut have) => {
                if *have != want {
                    *have = want;
                }
            }
            Err(_) => {
                commands.entity(root).insert(want);
            }
        }
        // The shake: the clip scales the piece's root.
        if let Some(t) = seen.shake.as_mut() {
            *t += dt;
            let t = *t;
            if let Ok(mut tr) = transforms.get_mut(root) {
                tr.scale = Vec3::splat(shake_scale(p, t));
            }
            if t >= p.shake_length {
                seen.shake = None;
            }
        }
        // The health bar: a node at its place facing the camera (`AlignToCamera`), its two parts sized by `_Fill`.
        match (seen.bar.shown, seen.bar_node) {
            (true, None) => {
                let node = commands
                    .spawn((Transform::default(), Visibility::default()))
                    .id();
                for (filled, m) in [(true, &fx.bar_fill), (false, &fx.bar_rest)] {
                    commands.spawn((
                        BarPart(filled),
                        Mesh3d(fx.quad.clone()),
                        MeshMaterial3d(m.clone()),
                        Transform::default(),
                        ChildOf(node),
                    ));
                }
                seen.bar_node = Some(node);
            }
            (false, Some(node)) => {
                commands.entity(node).try_despawn();
                seen.bar_node = None;
            }
            _ => {}
        }
        if let (Some(node), Some(eye)) = (seen.bar_node, eye) {
            let turn = Quat::from_rotation_y(piece.yaw_deg.to_radians());
            let at = piece.pos + turn * Vec3::from(p.bar.pos);
            if let Ok(mut tr) = transforms.get_mut(node) {
                // `LookRotation(bar - camera, cross(that, camera.right))`: the bar's front to the camera.
                let away = (at - eye.translation).normalize_or(Vec3::NEG_Z);
                let up = eye.right().cross(away).normalize_or(Vec3::Y);
                *tr = Transform::from_translation(at).looking_to(away, up);
            }
            let fill = (seen.bar.value as f32 / piece.max_health.max(1) as f32).clamp(0.0, 1.0);
            for (part, parent, mut tr) in &mut bar_parts {
                if parent.parent() != node {
                    continue;
                }
                let (w, h) = (p.bar.scale[0], p.bar.scale[1]);
                // The filled part from the left edge, the rest after it.
                let (x, len) = if part.0 {
                    (-0.5 + fill / 2.0, fill)
                } else {
                    (0.5 - (1.0 - fill) / 2.0, 1.0 - fill)
                };
                *tr = Transform::from_xyz(x * w, 0.0, 0.0).with_scale(Vec3::new(
                    (len * w).max(1e-4),
                    h,
                    1.0,
                ));
            }
        }
    }
}

pub struct BuildingFxPlugin;

impl Plugin for BuildingFxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<State>()
            .add_systems(Startup, start)
            .add_systems(crate::boot::Boot, load)
            .add_systems(Update, finish)
            .add_systems(
                Update,
                (
                    events.before(crate::pieces::placed),
                    (looks, paint, slide).chain().after(crate::pieces::placed),
                )
                    .in_set(SceneSet::Draw)
                    .run_if(resource_exists::<Sim>),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_systems_can_run() {
        crate::ability_art::assert_no_conflicts(looks);
        crate::ability_art::assert_no_conflicts(paint);
        crate::ability_art::assert_no_conflicts(slide);
        crate::ability_art::assert_no_conflicts(events);
    }

    fn wall() -> PieceFx {
        PieceFx {
            min_alpha: 0.5,
            max_alpha: 1.0,
            destruction: 0.25,
            shake: vec![
                [0.0, 1.0, 0.0, 0.0],
                [0.033333, 0.95, 0.0, 0.0],
                [0.066667, 1.0, 1.5, 1.5],
                [0.1, 1.05, 0.0, 0.0],
                [0.133333, 1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0, 0.0],
            ],
            shake_length: 1.0,
            ..default()
        }
    }

    #[test]
    fn opacity_follows_health() {
        let p = wall();
        // Lerp(0.5, 1, h / max): full 1, half 0.75, a quarter 0.625, none 0.5; below 0 clamps.
        assert_eq!(health_alpha(&p, 150, 150), 1.0);
        assert_eq!(health_alpha(&p, 75, 150), 0.75);
        assert_eq!(health_alpha(&p, 50, 200), 0.625);
        assert_eq!(health_alpha(&p, 0, 150), 0.5);
        assert_eq!(health_alpha(&p, -20, 150), 0.5);
    }

    #[test]
    fn a_piece_takes_its_colour_from_health_or_the_edit() {
        let fx = BuildingFx {
            editing: [1.0, 1.0, 1.0, 0.235294],
            ..default()
        };
        let p = wall();
        let c = |kind, editing| piece_color(&fx, &p, kind, 75, 150, editing);
        assert_eq!(c(BuildingType::Wall, false), [1.0, 1.0, 1.0, 0.75]);
        // `SetEditing`: a wall disappears behind its tiles, the others turn see-through white.
        assert_eq!(c(BuildingType::Wall, true), [0.0; 4]);
        assert_eq!(c(BuildingType::Ramp, true), [1.0, 1.0, 1.0, 0.235294]);
    }

    #[test]
    fn a_broken_piece_fades_from_half_to_nothing() {
        let p = wall();
        // 0.5 x (1 - t / 0.25): 0.5 at 0, 0.3 at 0.1, 0 from 0.25 on.
        assert_eq!(dying_alpha(&p, 0.0), 0.5);
        assert!((dying_alpha(&p, 0.1) - 0.3).abs() < 1e-6);
        assert_eq!(dying_alpha(&p, 0.25), 0.0);
        assert_eq!(dying_alpha(&p, 1.0), 0.0);
    }

    #[test]
    fn the_shake_clip_squeezes_then_swells() {
        let p = wall();
        // The clip's keys: 0.95 at 1/30 s, 1.05 at 0.1 s, back to 1 at 0.133 s and after its end.
        assert!((shake_scale(&p, 0.0) - 1.0).abs() < 1e-6);
        assert!((shake_scale(&p, 0.033333) - 0.95).abs() < 1e-4);
        assert!((shake_scale(&p, 0.1) - 1.05).abs() < 1e-4);
        assert!((shake_scale(&p, 0.5) - 1.0).abs() < 1e-6);
        assert_eq!(shake_scale(&p, 1.0), 1.0);
    }

    #[test]
    fn the_preview_slides_along_its_curve() {
        let fx = BuildingFx {
            slide: 0.04,
            slide_curve: vec![
                [0.0, 0.0, 2.0, 2.0],
                [0.244733, 0.500618, 1.443064, 1.443064],
                [0.499275, 0.756266, 0.64816, 0.64816],
                [0.749377, 0.886943, 0.475829, 0.475829],
                [1.0, 1.0, 0.349562, 0.349562],
            ],
            ..default()
        };
        // At the keys: 0.5006 a quarter in (0.0098 s), 0.7563 half way (0.02 s), there at 0.04 s and after.
        assert_eq!(slide_at(&fx, 0.0), 0.0);
        assert!((slide_at(&fx, 0.244733 * 0.04) - 0.500618).abs() < 1e-4);
        assert!((slide_at(&fx, 0.499275 * 0.04) - 0.756266).abs() < 1e-4);
        assert_eq!(slide_at(&fx, 0.04), 1.0);
        assert_eq!(slide_at(&fx, 1.0), 1.0);
        // No data: no slide.
        assert_eq!(slide_at(&BuildingFx::default(), 0.01), 1.0);
    }

    #[test]
    fn the_health_bar_shows_for_two_seconds_after_a_change() {
        let mut b = BarState::default();
        // A hit at 1 s to 100 of 150: shown until 3 s.
        b.changed(100, 150, 1.0, 2.0);
        b.tick(1.0);
        assert!(b.shown && b.value == 100);
        b.tick(2.9);
        assert!(b.shown);
        b.tick(3.0);
        assert!(!b.shown);
        // Two changes: the first one's coroutine hides the bar at 2 s although the second showed it at 1 s
        // (the original's behaviour), and nothing shows it again.
        let mut b = BarState::default();
        b.changed(100, 150, 0.0, 2.0);
        b.changed(90, 150, 1.0, 2.0);
        b.tick(1.5);
        assert!(b.shown);
        b.tick(2.0);
        assert!(!b.shown);
        b.tick(3.0);
        assert!(!b.shown);
        // Back at full health: hidden at once.
        b.changed(100, 150, 4.0, 2.0);
        assert!(b.shown);
        b.changed(150, 150, 4.5, 2.0);
        assert!(!b.shown);
    }

    #[test]
    fn the_arrow_plane_keeps_unitys_layout() {
        let m = unity_plane();
        let Some(bevy::mesh::VertexAttributeValues::Float32x2(uv)) =
            m.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("no uv");
        };
        // The corner at x = +5 has u 0: the texture's u falls along +x.
        assert_eq!(uv[1][0], 0.0);
        assert_eq!(uv[0][0], 1.0);
    }

    #[test]
    #[cfg_attr(
        not(game_data),
        ignore = "needs ignored/assets/fx_building (building_fx_assets.py)"
    )]
    fn the_extracted_file_parses() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../ignored/assets/fx_building/building.ron"
        );
        let Ok(text) = std::fs::read_to_string(path) else {
            eprintln!("skipped: no {path}");
            return;
        };
        let fx: BuildingFx = ron::from_str(&text).unwrap();
        assert_eq!(fx.version, VERSION);
        assert_eq!(fx.slide, 0.04);
        let wall = &fx.pieces["Wall"];
        assert_eq!(
            (wall.min_alpha, wall.max_alpha, wall.destruction),
            (0.5, 1.0, 0.25)
        );
        assert_eq!(wall.tiles.len(), 9);
        assert_eq!(
            fx.pieces["Ramp"]
                .tiles
                .iter()
                .filter(|t| t.arrow.is_some())
                .count(),
            4
        );
        assert_eq!(fx.pieces["Roof"].tiles[0].lift, [0.0, 0.2, 0.0]);
    }
}
