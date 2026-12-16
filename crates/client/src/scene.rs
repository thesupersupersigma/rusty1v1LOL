//! The arena, the avatars with their held weapons, and the third-person camera. Everything drawn
//! here is read from the sim. Avatars are the character model when it is loaded
//! ([`crate::character`]), else capsules (`--capsules`, builds without the art).
use bevy::camera::PerspectiveProjection;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::gltf::Gltf;
use bevy::prelude::*;
use bevy::world_serialization::WorldAsset;
use rusty1v1_sim::player::{body_spheres, Avatar, AvatarKind};
use rusty1v1_sim::world::Config;
use rusty1v1_sim::EntityId;
use std::f32::consts::PI;

use crate::boot::Library;
use crate::character::{self, CharacterArt, Rigs};
use crate::input::Look;
use crate::sim::Sim;
use crate::skins::{Pick, Skins};
use crate::toon::ToonMaterial;

/// `smoothFollowCrouch`.
const CROUCH_LERP_RATE: f32 = 20.0;
/// Where the weapon sits on the capsule: right of the body, this far under the camera pivot.
const GRIP: Vec3 = Vec3::new(0.34, -0.55, -0.15);

/// `PlayerEffects._bodyDissappearDistance` (`PolyPlayer.prefab`): the own player and weapon are
/// hidden while the camera is closer than this to the head.
const BODY_HIDE_DISTANCE: f32 = 0.7;

/// The own player is not drawn this frame (camera too close).
#[derive(Resource, Default)]
pub struct Hidden(pub bool);

/// How far between the previous and the last tick this frame is.
#[derive(Resource, Default)]
pub struct Alpha(pub f32);

/// A map mesh (`MapLayout::props` index): `fx.rs` hides exploded props and moves platforms (Task 13).
#[derive(Component)]
pub struct MapProp(pub usize);

/// One tick per frame: render the tick itself.
#[derive(Resource)]
pub struct Lockstep(pub bool);

#[derive(Component)]
pub struct MainCamera;

fn grip(cfg: &Config, a: &Avatar) -> Vec3 {
    GRIP + Vec3::Y * (a.eye(cfg).y - a.pos.y)
}

/// Tip of the held weapon, for muzzle flashes and tracers.
pub fn muzzle(sim: &Sim, id: EntityId, alpha: f32, yaw: f32, pitch: f32) -> Vec3 {
    let a = &sim.world().avatars[id as usize];
    let turn = Quat::from_rotation_y(yaw);
    sim.feet(id, alpha)
        + turn * grip(&sim.world().cfg, a)
        + turn * Quat::from_rotation_x(pitch) * Vec3::new(0.0, 0.08, -0.7)
}

pub struct AvatarView {
    pub(crate) root: Entity,
    /// Capsule and head sphere; `None` with the character model.
    body: Option<Entity>,
    head: Option<Entity>,
    holder: Entity,
    /// The holder sits in the character's hand.
    in_hand: bool,
    /// The hand socket the holder is in, and the held weapon's transform under it (its grip).
    socket: Option<Entity>,
    hold: Transform,
    material: Handle<StandardMaterial>,
    color: Color,
    /// Seconds of hit flash left.
    pub flash: f32,
    crouched: bool,
    /// Kit index of the weapon model in the holder.
    weapon: Option<usize>,
    /// The pickaxe skin it was drawn in (the roster's, Task 13).
    pickaxe: String,
}

#[derive(Resource)]
pub struct Avatars {
    pub views: Vec<AvatarView>,
    /// Standing and crouched capsules, with their centre height above the feet.
    capsules: [(Handle<Mesh>, f32); 2],
    head: Handle<Mesh>,
    visor: (Handle<Mesh>, Handle<StandardMaterial>),
    placeholder_weapon: (Handle<Mesh>, Handle<StandardMaterial>),
}

impl Avatars {
    /// The entity the held weapon's model hangs from, and whether it is in the character's hand (`weapon_fx.rs`
    /// places the weapons' effects on it).
    pub(crate) fn holder(&self, id: EntityId) -> Option<(Entity, bool)> {
        self.views.get(id as usize).map(|v| (v.holder, v.in_hand))
    }
}

const PLAYER_COLOR: Color = Color::srgb(0.16, 0.38, 0.85);
/// The other players online.
const OTHER_PLAYER_COLOR: Color = Color::srgb(0.95, 0.78, 0.12);
const DUMMY_COLORS: [Color; 5] = [
    Color::srgb(0.85, 0.2, 0.18),
    Color::srgb(0.92, 0.52, 0.12),
    Color::srgb(0.55, 0.25, 0.75),
    Color::srgb(0.12, 0.62, 0.4),
    Color::srgb(0.8, 0.25, 0.55),
];

fn matte(color: Color) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        perceptual_roughness: 0.85,
        reflectance: 0.2,
        ..default()
    }
}

/// A map material as drawn (`MapLayout::materials`).
#[derive(Clone)]
enum PropMat {
    Toon(Handle<ToonMaterial>),
    Standard(Handle<StandardMaterial>),
}

impl PropMat {
    fn insert(&self, e: &mut EntityCommands) {
        match self {
            Self::Toon(h) => e.insert(MeshMaterial3d(h.clone())),
            Self::Standard(h) => e.insert(MeshMaterial3d(h.clone())),
        };
    }
}

/// Draws a map material with its own shader's model: the Toony Colors Pro 2 shaders (`BasicToonShader`,
/// `FadeToonShader`, `PlayerToonShader`...) with the toon material and the material's numbers; URP's unlit
/// and particle shaders unlit; URP Lit and anything else (shader graphs: inferred) as a lit standard
/// material with its colour, texture, metal, smoothness and emission.
fn prop_material(
    m: &rusty1v1_data::map::MapMaterial,
    server: &AssetServer,
    toons: &mut Assets<ToonMaterial>,
    materials: &mut Assets<StandardMaterial>,
) -> PropMat {
    let srgb = |c: [f32; 4]| Color::srgba(c[0], c[1], c[2], c[3]);
    let texture = m
        .texture
        .as_ref()
        .map(|t| crate::boot::map_texture(server, t));
    let emission = m
        .emission_texture
        .as_ref()
        .map(|t| crate::boot::map_texture(server, t));
    let [sx, sy, ox, oy] = m.texture_st;
    let transparent =
        m.floats.get("_Surface").is_some_and(|&v| v > 0.5) || m.shader.contains("Transparent");
    let toon = ["ToonShader", "Toony"].iter().any(|k| m.shader.contains(k));
    if toon {
        let mut props = serde_json::Map::new();
        for (k, v) in &m.floats {
            props.insert(k.clone(), serde_json::json!(v));
        }
        for (k, v) in &m.colors {
            props.insert(k.clone(), serde_json::json!(v));
        }
        let extras = serde_json::json!({ "shader": m.shader, "props": props });
        let mut t = ToonMaterial::from_extras(
            &extras,
            srgb(m.color).to_linear(),
            texture,
            emission,
            transparent,
        )
        .expect("props are set");
        t.toon.uv = Vec4::new(sx, sy, ox, oy);
        return PropMat::Toon(toons.add(t));
    }
    let unlit = m.shader.contains("Unlit") || m.shader.starts_with("UI_");
    let emissive = m
        .colors
        .get("_EmissionColor")
        .filter(|_| m.emission_texture.is_some())
        .map_or(LinearRgba::BLACK, |&c| srgb(c).to_linear());
    PropMat::Standard(materials.add(StandardMaterial {
        base_color: srgb(m.color),
        base_color_texture: texture,
        uv_transform: bevy::math::Affine2::from_scale_angle_translation(
            Vec2::new(sx, sy),
            0.0,
            Vec2::new(ox, oy),
        ),
        emissive,
        emissive_texture: emission,
        metallic: m.floats.get("_Metallic").copied().unwrap_or(0.0),
        perceptual_roughness: 1.0 - m.floats.get("_Smoothness").copied().unwrap_or(0.5),
        unlit,
        alpha_mode: if transparent {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        },
        ..default()
    }))
}

/// Drawn by scene build `i` (`MapLayout::scene_builds`): hidden once its piece is gone (destroyed, or
/// switched off by a tutorial).
#[derive(Component)]
struct ScenePart(u32);

fn scene_parts(sim: Res<Sim>, mut parts: Query<(&ScenePart, &mut Visibility)>) {
    let pieces = &sim.world().pieces;
    for (part, mut v) in &mut parts {
        v.set_if_neq(if pieces.contains_key(&part.0) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// A map prop waiting for its GLB ("Starting..." waits for these, `main.rs`).
#[derive(Component)]
pub(crate) struct PropMesh(Handle<Gltf>, PropMat, Option<[u32; 2]>);

/// Props get their mesh (every primitive of the file's first mesh) once the GLB is in.
fn prop_meshes(
    mut commands: Commands,
    q: Query<(Entity, &PropMesh)>,
    gltfs: Res<Assets<Gltf>>,
    gltf_meshes: Res<Assets<bevy::gltf::GltfMesh>>,
    server: Res<AssetServer>,
) {
    for (e, p) in &q {
        if server.load_state(p.0.id()).is_failed() {
            warn!("a map mesh failed to load; it is left out");
            commands.entity(e).remove::<PropMesh>();
            continue;
        }
        let Some(g) = gltfs.get(&p.0) else {
            continue;
        };
        // A batched renderer draws its sub-meshes of the combined mesh (one glTF mesh each), else the
        // file's first mesh.
        let [first, count] = p.2.unwrap_or([0, 1]);
        let picked: Vec<_> = g
            .meshes
            .iter()
            .skip(first as usize)
            .take(count as usize)
            .filter_map(|m| gltf_meshes.get(m))
            .collect();
        if picked.len() < count as usize && g.meshes.len() >= (first + count) as usize {
            continue; // still loading
        }
        commands.entity(e).remove::<PropMesh>();
        for m in picked {
            for prim in &m.primitives {
                let mut child = commands.spawn((Mesh3d(prim.mesh.clone()), ChildOf(e)));
                p.1.insert(&mut child);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn setup(
    mut commands: Commands,
    sim: Res<Sim>,
    lib: Res<Library>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut toons: ResMut<Assets<ToonMaterial>>,
    server: Res<AssetServer>,
    view: Res<crate::external::LiveEventView>,
) {
    let cfg = &sim.world().cfg;
    commands.spawn((
        MainCamera,
        Camera3d::default(),
        Camera {
            clear_color: view
                .clear
                .map_or(ClearColorConfig::Default, ClearColorConfig::Custom),
            ..default()
        },
        Projection::from(PerspectiveProjection {
            fov: cfg.player.camera.fov_deg.to_radians(),
            near: cfg.player.camera.near,
            far: view.far,
            ..default()
        }),
        Tonemapping::AcesFitted,
        msaa(),
        Transform::default(),
    ));
    // A sun from the south-west and above: the spawn views see lit sides. One is enough on every map (the
    // ambient light keeps the other sides readable); `render20` gives it the scene's own values (Task 20). An
    // external mode may bring its own lights instead (`LiveEventView::own_sun`).
    if !view.own_sun {
        commands.spawn((
            crate::render20::Sun,
            DirectionalLight {
                illuminance: 7_500.0,
                ..default()
            },
            Transform::from_rotation(Quat::from_euler(EulerRot::YXZ, -2.2, -0.9, 0.0)),
        ));
    }

    // The ground cube of NormalMap, toon-shaded with `Ground08.mat`'s numbers and tiling
    // (`docs/port/assets.md`).
    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    if let Some(ground) = &cfg.map.ground {
        let tint = if lib.ground.is_some() {
            Color::WHITE
        } else {
            Color::srgb(0.35, 0.55, 0.28)
        };
        let surface = ToonMaterial::ground(
            lib.ground.clone(),
            tint.to_linear(),
            Vec2::splat(10.0),
            Vec2::splat(0.25),
        );
        commands.spawn((
            Mesh3d(cube.clone()),
            MeshMaterial3d(toons.add(surface)),
            Transform {
                translation: ground.position,
                rotation: ground.rotation,
                scale: ground.scale,
            },
        ));
    }
    // The other maps' meshes (`MapLayout::props`): Unity's cube and plane built here, the rest from
    // `maps/meshes/<name>.glb` (AssetRipper's GLBs are mirrored on X: turned half round, like every
    // GLB here, `docs/port/coordinates.md`), each with its own material ([`prop_material`]).
    let plane = meshes.add(Plane3d::new(Vec3::Y, Vec2::splat(5.0)));
    let mats: Vec<PropMat> = cfg
        .map
        .materials
        .iter()
        .map(|m| prop_material(m, &server, &mut toons, &mut materials))
        .collect();
    let plain = PropMat::Standard(materials.add(matte(Color::WHITE)));
    for (index, p) in cfg.map.props.iter().enumerate() {
        let material = p
            .material
            .and_then(|i| mats.get(i as usize))
            .unwrap_or(&plain)
            .clone();
        let at = Transform {
            translation: p.position,
            rotation: p.rotation,
            scale: p.scale,
        };
        let parent = commands
            .spawn((at, Visibility::default(), MapProp(index)))
            .id();
        if let Some(b) = p.build {
            commands.entity(parent).insert(ScenePart(b));
        }
        match p.mesh.as_str() {
            "Cube" | "Plane" => {
                let mesh = if p.mesh == "Cube" { &cube } else { &plane };
                let mut e = commands.spawn((Mesh3d(mesh.clone()), ChildOf(parent)));
                material.insert(&mut e);
            }
            // A typed load: `boot::GlbBytesLoader` claims `.glb` too.
            name => {
                let gltf: Handle<Gltf> = server.load(format!("maps/meshes/{name}.glb"));
                commands.spawn((
                    PropMesh(gltf, material, p.submeshes),
                    Transform::from_rotation(Quat::from_rotation_y(std::f32::consts::PI)),
                    Visibility::default(),
                    ChildOf(parent),
                ));
            }
        }
    }
    let wall = materials.add(matte(Color::srgb(0.55, 0.55, 0.58)));
    // Maps without art: their solid boxes as grey blocks.
    let drawn = !cfg.map.props.is_empty();
    for c in cfg.map.colliders.iter().filter(|c| !c.is_trigger && !drawn) {
        let mut e = commands.spawn((
            Mesh3d(cube.clone()),
            MeshMaterial3d(wall.clone()),
            Transform {
                translation: c.center,
                rotation: c.rotation,
                scale: c.half_extents * 2.0,
            },
        ));
        if let Some(b) = c.build {
            e.insert(ScenePart(b));
        }
    }

    let capsules = [false, true].map(|crouched| {
        let (s, r) = body_spheres(cfg, crouched);
        (meshes.add(Capsule3d::new(r, s[2].y - s[0].y)), s[1].y)
    });
    // The placeholder's head: the head collider's radius (`player.hit`, already in world units).
    let head_radius = cfg.player.hit.standing.colliders.iter().find(|c| c.head);
    let head = meshes.add(Sphere::new(head_radius.map_or(0.12, |c| c.radius)));
    let visor = (
        meshes.add(Cuboid::new(0.22, 0.07, 0.08)),
        materials.add(matte(Color::srgb(0.05, 0.05, 0.08))),
    );
    let placeholder_weapon = (
        meshes.add(Cuboid::new(0.08, 0.14, 0.8)),
        materials.add(matte(Color::srgb(0.2, 0.2, 0.22))),
    );
    commands.insert_resource(Avatars {
        views: Vec::new(),
        capsules,
        head,
        visor,
        placeholder_weapon,
    });
}

/// The character model (or a capsule with a head) and a weapon holder for avatar `a` (players
/// join during a match).
fn spawn_view(
    commands: &mut Commands,
    materials: &mut Assets<StandardMaterial>,
    state: &Avatars,
    a: &Avatar,
    me: EntityId,
    model: Option<(Handle<WorldAsset>, f32)>,
) -> AvatarView {
    let color = match a.kind {
        AvatarKind::Human if a.id == me => PLAYER_COLOR,
        AvatarKind::Human => OTHER_PLAYER_COLOR,
        AvatarKind::Dummy { .. } => DUMMY_COLORS[a.id as usize % DUMMY_COLORS.len()],
    };
    let material = materials.add(matte(color));
    let root = commands
        .spawn((Transform::from_translation(a.pos), Visibility::default()))
        .id();
    let holder = commands
        .spawn((Transform::default(), Visibility::default(), ChildOf(root)))
        .id();
    if let Some((scene, offset)) = model {
        character::spawn_model(commands, scene, offset, root, a.id);
        return AvatarView {
            root,
            body: None,
            head: None,
            holder,
            in_hand: false,
            pickaxe: String::new(),
            socket: None,
            hold: Transform::IDENTITY,
            material,
            color,
            flash: 0.0,
            crouched: false,
            weapon: None,
        };
    }
    let body = commands
        .spawn((
            Mesh3d(state.capsules[0].0.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_xyz(0.0, state.capsules[0].1, 0.0),
            ChildOf(root),
        ))
        .id();
    // The head hit sphere is drawn so that headshots can be aimed.
    let head = commands
        .spawn((
            Mesh3d(state.head.clone()),
            MeshMaterial3d(material.clone()),
            Transform::default(),
            ChildOf(root),
        ))
        .id();
    commands.spawn((
        Mesh3d(state.visor.0.clone()),
        MeshMaterial3d(state.visor.1.clone()),
        Transform::from_xyz(0.0, 0.02, -0.13),
        ChildOf(head),
    ));
    AvatarView {
        root,
        body: Some(body),
        head: Some(head),
        holder,
        in_hand: false,
        pickaxe: String::new(),
        socket: None,
        hold: Transform::IDENTITY,
        material,
        color,
        flash: 0.0,
        crouched: false,
        weapon: None,
    }
}

/// Frame bookkeeping before anything is drawn.
fn begin_frame(
    sim: Res<Sim>,
    lockstep: Res<Lockstep>,
    mut alpha: ResMut<Alpha>,
    mut look: ResMut<Look>,
) {
    alpha.0 = if lockstep.0 { 1.0 } else { sim.alpha() };
    // A script owns the look; show the camera what it shows the sim.
    if sim.scripted() {
        if let Some(a) = sim.world().avatar(sim.me) {
            *look = Look {
                yaw: a.yaw,
                pitch: a.pitch,
            };
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn avatars(
    mut commands: Commands,
    hidden: Res<Hidden>,
    sim: Res<Sim>,
    lib: Res<Library>,
    alpha: Res<Alpha>,
    look: Res<Look>,
    time: Res<Time>,
    mut state: ResMut<Avatars>,
    mut transforms: Query<&mut Transform, Without<MainCamera>>,
    mut visibility: Query<&mut Visibility>,
    mut meshes: Query<&mut Mesh3d>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    art: Option<Res<CharacterArt>>,
    rigs: Res<Rigs>,
    // A system takes 16 parameters: these two share one.
    (skins, fading, live): (
        Option<Res<Skins>>,
        Option<Res<crate::skin_fx::Fading>>,
        Res<crate::external::LiveEventView>,
    ),
    mut toons: ResMut<Assets<crate::toon::ToonMaterial>>,
) {
    let cfg = &sim.world().cfg;
    // The character's graph is built the frame the art arrives; wait for it.
    if lib.character.is_some() && art.is_none() {
        return;
    }
    for a in sim.world().avatars.iter().skip(state.views.len()) {
        // The skin the roster says (a dummy wears the default), else the fallback chain
        // (`skins::pick`); an avatar whose skin file is still loading appears when it has arrived.
        let model = match (&art, &skins) {
            (Some(art), Some(skins)) => {
                // A zombie wears its prefab's skin (`BotController._skinIdsOptions`; it has no roster row).
                let zombie = sim.world().bots.iter().find_map(|b| match b.kind {
                    rusty1v1_sim::bot::BotKind::Zombie { fast } if b.id == a.id => Some(fast),
                    _ => None,
                });
                let zombie_skin = zombie
                    .and_then(|fast| rusty1v1_sim::zombies::zombie_type(fast).skins.first())
                    .and_then(|id| skins.data.find(id))
                    .map(|s| s.id.as_str());
                let wanted = zombie_skin.unwrap_or_else(|| {
                    sim.roster()
                        .iter()
                        .find(|r| r.player == a.id && a.kind == AvatarKind::Human)
                        .map_or(skins.data.default.as_str(), |r| r.skin.as_str())
                });
                match skins.choose(wanted, true) {
                    (Pick::Wait, _) => break,
                    (Pick::Character, _) => Some((art.scene.clone(), 0.0)),
                    (_, found) => found,
                }
            }
            (Some(art), None) => Some((art.scene.clone(), 0.0)),
            _ => None,
        };
        let view = spawn_view(&mut commands, &mut materials, &state, a, sim.me, model);
        state.views.push(view);
    }
    let Avatars {
        views,
        capsules,
        placeholder_weapon,
        ..
    } = &mut *state;
    for (a, view) in sim.world().avatars.iter().zip(views.iter_mut()) {
        let mine = a.id == sim.me;
        let (yaw, pitch) = if mine {
            (look.yaw, look.pitch)
        } else {
            sim.look_of(a.id)
        };
        if let Ok(mut t) = transforms.get_mut(view.root) {
            t.translation = sim.feet(a.id, alpha.0);
            t.rotation = Quat::from_rotation_y(yaw);
            // An external mode turns the own character over about its middle (Task 26; drawing only).
            if mine && live.body_upside_down {
                let middle = cfg.player.body.capsule.height * cfg.player.body.root_scale / 2.0;
                t.translation.y += 2.0 * middle;
                t.rotation *= Quat::from_rotation_z(std::f32::consts::PI);
            }
        }
        if let Ok(mut v) = visibility.get_mut(view.root) {
            // A dead body stays while it dissolves (`PlayerEffects.ApplyDestroyEffect`, Task 20).
            let dissolving = fading.as_ref().is_some_and(|f| f.0.contains_key(&a.id));
            v.set_if_neq(if (a.alive || dissolving) && !(mine && hidden.0) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
        if let Some(body) = view.body.filter(|_| a.crouched != view.crouched) {
            view.crouched = a.crouched;
            let (mesh, y) = &capsules[usize::from(a.crouched)];
            if let Ok(mut m) = meshes.get_mut(body) {
                m.0 = mesh.clone();
            }
            if let Ok(mut t) = transforms.get_mut(body) {
                t.translation.y = *y;
            }
        }
        if let Some(Ok(mut t)) = view.head.map(|h| transforms.get_mut(h)) {
            let (ha, hb, _) = sim.world().hitboxes(a).0;
            // The view's root turns with the body: the head's place in the body's own frame.
            t.translation = Quat::from_rotation_y(-a.view().0) * ((ha + hb) / 2.0 - a.pos);
        }
        let rig = rigs.0.get(&a.id);
        // The weapon goes into the character's hand once the model is there
        // (`WeaponModel.cs:206`: identity under `defaultHandler`).
        let respawn_weapon = match rig {
            Some(r) if !view.in_hand => {
                view.in_hand = true;
                view.socket = Some(r.hand);
                commands.entity(view.holder).insert(ChildOf(r.hand));
                true
            }
            _ => false,
        };
        // The pickaxe is in the left hand during its left swing.
        if let (Some(r), Some(art)) = (rig, art.as_deref()) {
            let socket = r.socket(art);
            if view.socket.is_some_and(|s| s != socket) {
                view.socket = Some(socket);
                commands.entity(view.holder).insert(ChildOf(socket));
            }
        }
        if let Ok(mut t) = transforms.get_mut(view.holder) {
            *t = if view.in_hand {
                view.hold
            } else {
                Transform::from_translation(grip(cfg, a))
                    .with_rotation(Quat::from_rotation_x(pitch))
            };
        }

        // Downed (Battle Royale teams): `UnequipAllWeapons`, nothing in hand.
        let held = a
            .weapons
            .get(usize::from(a.slot))
            .filter(|_| a.building.is_none() && a.downed.is_none())
            .map(|w| w.def);
        let pickaxe = sim
            .roster()
            .iter()
            .find(|r| r.player == a.id)
            .map_or("", |r| r.pickaxe.as_str());
        if held != view.weapon || respawn_weapon || pickaxe != view.pickaxe {
            view.weapon = held;
            view.pickaxe = pickaxe.to_owned();
            view.hold = held
                .and_then(|i| lib.grip(&cfg.kit[i]))
                .map_or(Transform::IDENTITY, character::hold);
            commands.entity(view.holder).despawn_related::<Children>();
            if let Some(def) = held.map(|i| &cfg.kit[i]) {
                let parts = lib.held(def, pickaxe);
                if parts.is_empty() {
                    commands.spawn((
                        Mesh3d(placeholder_weapon.0.clone()),
                        MeshMaterial3d(placeholder_weapon.1.clone()),
                        Transform::from_xyz(0.0, 0.0, -0.25),
                        ChildOf(view.holder),
                    ));
                } else {
                    // GLB models are mirrored: turn them half round (`docs/port/coordinates.md`);
                    // in the character's hand they already are, with the character.
                    let turn = if view.in_hand { 0.0 } else { PI };
                    let fix = commands
                        .spawn((
                            Transform::from_rotation(Quat::from_rotation_y(turn)),
                            Visibility::default(),
                            ChildOf(view.holder),
                        ))
                        .id();
                    for p in parts {
                        commands.spawn((
                            Mesh3d(p.mesh.clone()),
                            MeshMaterial3d(p.material.clone()),
                            p.transform,
                            ChildOf(fix),
                        ));
                    }
                }
            }
        }

        let flashing = view.flash > 0.0;
        view.flash = (view.flash - time.delta_secs()).max(0.0);
        if flashing {
            let on = view.flash > 0.0;
            let emissive = if on {
                LinearRgba::rgb(0.8, 0.8, 0.8)
            } else {
                LinearRgba::BLACK
            };
            if let Some(mut m) = materials.get_mut(&view.material) {
                m.base_color = if on { Color::WHITE } else { view.color };
                m.emissive = emissive;
            }
            for h in rig.iter().flat_map(|r| &r.materials) {
                if let Some(mut m) = materials.get_mut(h) {
                    m.emissive = emissive;
                }
            }
            for h in rig.iter().flat_map(|r| &r.toons) {
                if let Some(mut m) = toons.get_mut(h) {
                    m.set_flash(if on { 0.5 } else { 0.0 });
                }
            }
        }
    }
}

/// The sim's camera at this frame's interpolated position and look (`Sim::camera`).
#[allow(clippy::too_many_arguments)]
pub fn camera(
    sim: Res<Sim>,
    alpha: Res<Alpha>,
    look: Res<Look>,
    time: Res<Time>,
    mut height: Local<Option<f32>>,
    mut hidden: ResMut<Hidden>,
    held: Res<HeldCamera>,
    match_ui: Option<Res<crate::matchui::MatchUi>>,
    camera: Single<(&mut Transform, &mut Projection), With<MainCamera>>,
    (view, mut roll): (Res<crate::external::LiveEventView>, Local<Roll>),
) {
    // An external mode's camera (Task 26): its own place, or the rig turned about the view axis.
    if let Some((at, fov)) = view.camera_override {
        let (mut transform, mut projection) = camera.into_inner();
        *transform = at;
        if let Projection::Perspective(p) = &mut *projection {
            p.fov = fov.to_radians();
        }
        hidden.0 = view.hide_body;
        return;
    }
    let roll = roll.towards(view.camera_roll, time.delta_secs());
    // Spectating (Battle Royale, `SpectateManager.SetSpectateTarget` → `TPCamera.SetMainTarget`): the target's
    // own view (`SpectateCameraMode.FollowAim`, the scene's `_defaultCameraMode` 0), from the sim.
    let target = match_ui.and_then(|m| m.spectating);
    if let Some(view) = target.and_then(|t| sim.world().camera(t)) {
        let (mut transform, mut projection) = camera.into_inner();
        let (yaw, pitch) = rusty1v1_sim::camera::angles(view.forward);
        *transform = Transform::from_translation(view.position)
            .with_rotation(Look { yaw, pitch }.rotation());
        if let Projection::Perspective(p) = &mut *projection {
            p.fov = view.fov_deg.to_radians();
        }
        hidden.0 = false;
        return;
    }
    let Some(a) = sim.world().avatar(sim.me) else {
        return;
    };
    let target = a.eye(&sim.world().cfg).y - a.pos.y;
    let h = height.get_or_insert(target);
    *h += (target - *h) * (CROUCH_LERP_RATE * time.delta_secs()).min(1.0);
    let feet = sim.feet(sim.me, alpha.0);
    let pivot = feet + Vec3::Y * *h;
    let sight = sim.camera(pivot, look.yaw, look.pitch, alpha.0);
    let (ha, hb, _) = sim.world().hitboxes(a).0;
    let head = feet + ((ha + hb) / 2.0 - a.pos);
    // The sniper scope fades the player too (`UpdateScopeState`).
    hidden.0 = head.distance(sight.position) < BODY_HIDE_DISTANCE || sim.scoped();
    let (mut transform, mut projection) = camera.into_inner();
    let (yaw, pitch) = rusty1v1_sim::camera::angles(sight.forward);
    *transform =
        Transform::from_translation(sight.position).with_rotation(Look { yaw, pitch }.rotation());
    if let Some(held) = held.0 {
        *transform = held;
        hidden.0 = false;
    }
    if roll != 0.0 {
        transform.rotate_local_z(roll.to_radians());
    }
    hidden.0 |= view.hide_body;
    if let Projection::Perspective(p) = &mut *projection {
        p.fov = sight.fov_deg.to_radians();
    }
}

/// An external mode's view set or changed once the match is there (`LiveEventView`; `setup` reads it when the
/// match appears): the far plane, the clear colour, the client's sun.
fn live_view(
    mut commands: Commands,
    view: Res<crate::external::LiveEventView>,
    mut cameras: Query<(&mut Camera, &mut Projection), With<MainCamera>>,
    suns: Query<Entity, With<crate::render20::Sun>>,
) {
    for (mut camera, mut projection) in &mut cameras {
        camera.clear_color = view
            .clear
            .map_or(ClearColorConfig::Default, ClearColorConfig::Custom);
        if let Projection::Perspective(p) = &mut *projection {
            p.far = view.far;
        }
    }
    if view.own_sun {
        suns.iter().for_each(|s| commands.entity(s).despawn());
    }
}

/// The camera's roll on its way to `LiveEventView::camera_roll`: where it started, where it goes, the time taken.
#[derive(Default)]
pub struct Roll {
    from: f32,
    to: f32,
    secs: f32,
    t: f32,
}

impl Roll {
    /// The roll (degrees) this frame, `dt` later, for the target `(degrees, seconds)`.
    fn towards(&mut self, (to, secs): (f32, f32), dt: f32) -> f32 {
        if to != self.to {
            *self = Self {
                from: self.now(),
                to,
                secs,
                t: 0.0,
            };
        }
        self.t += dt;
        self.now()
    }

    fn now(&self) -> f32 {
        if self.secs <= 0.0 || self.t >= self.secs {
            return self.to;
        }
        self.from + (self.to - self.from) * self.t / self.secs
    }
}

/// Multisampling is too much for the Chromebook class of GPU the web build targets.
pub fn msaa() -> Msaa {
    if cfg!(target_arch = "wasm32") {
        Msaa::Off
    } else {
        Msaa::Sample4
    }
}

/// The ambient light of before Task 20 (`--without post`, packs without a `render` block).
pub fn old_ambient() -> GlobalAmbientLight {
    GlobalAmbientLight {
        color: Color::srgb(0.85, 0.9, 1.0),
        brightness: 1_700.0,
        ..default()
    }
}

/// The camera's far plane, metres, unless an external mode sets one (`LiveEventView::far`).
pub const FAR: f32 = 1000.0;

/// `--camera`: the camera stays where it was put, and the own player is drawn (screenshots).
#[derive(Resource, Default)]
pub struct HeldCamera(pub Option<Transform>);

/// Order of a frame once the match is running: bookkeeping, then events and UI state, then drawing.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum SceneSet {
    Sync,
    Frame,
    Draw,
}

pub struct ScenePlugin;

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Alpha>()
            .init_resource::<Hidden>()
            .init_resource::<HeldCamera>()
            .insert_resource(ClearColor(Color::srgb(0.46, 0.68, 0.92)))
            .insert_resource(old_ambient())
            .configure_sets(
                Update,
                (SceneSet::Sync, SceneSet::Frame, SceneSet::Draw)
                    .chain()
                    .run_if(resource_exists::<Avatars>),
            )
            .add_systems(Update, setup.run_if(resource_added::<Sim>))
            .add_systems(Update, begin_frame.in_set(SceneSet::Sync))
            .add_systems(Update, prop_meshes)
            .add_systems(
                Update,
                live_view
                    .in_set(SceneSet::Draw)
                    .run_if(resource_changed::<crate::external::LiveEventView>),
            )
            .add_systems(Update, scene_parts.in_set(SceneSet::Draw))
            // The camera first: it decides whether the own player is drawn.
            .add_systems(Update, (camera, avatars).chain().in_set(SceneSet::Draw));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_roll_gets_there_in_its_time() {
        let mut r = Roll::default();
        assert_eq!(r.towards((0.0, 0.5), 0.1), 0.0);
        assert_eq!(r.towards((30.0, 1.0), 0.25), 7.5);
        assert_eq!(r.towards((30.0, 1.0), 0.75), 30.0);
        assert_eq!(r.towards((30.0, 1.0), 0.75), 30.0);
        // Back from where it is, over the new time; no time is at once.
        assert_eq!(r.towards((0.0, 0.5), 0.25), 15.0);
        assert_eq!(r.towards((10.0, 0.0), 0.0), 10.0);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn frame_camera_is_the_sims() {
        let mut sim = crate::sim::tests::offline(1, None);
        for _ in 0..40 {
            sim.step(default()); // spawn drop
        }
        let a = sim.world().avatar(sim.me).unwrap();
        let (yaw, pitch, pivot) = (a.yaw, a.pitch, a.eye(&sim.world().cfg));
        let view = sim.camera(pivot, yaw, pitch, 1.0);
        assert_eq!(Some(view), sim.world().camera(sim.me));
        // the Bevy rotation of the look is the sim's view axis
        let rotation = Look { yaw, pitch }.rotation();
        assert!((rotation * Vec3::NEG_Z).abs_diff_eq(view.forward, 1e-5));
    }
}
