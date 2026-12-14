//! Build pieces: the placed ones, the placement ghost and the edit overlay. Shapes, positions and
//! refusals all come from the sim.
use bevy::asset::RenderAssetUsages;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use rusty1v1_data::building::{BuildPieceDef, BuildingType};
use rusty1v1_sim::building::{self as bld, Piece};
use rusty1v1_sim::collide::{Obb, Solid, TriMesh};
use rusty1v1_sim::event::BuildReject;
use rusty1v1_sim::world::Config;
use rusty1v1_sim::world::PieceId;
use std::collections::hash_map::{Entry, HashMap};
use std::collections::HashSet;
use std::f32::consts::PI;

use crate::boot::{Library, Part};
use crate::building_fx::{self, Fx, PieceColor, Slide};
use crate::edit::Editor;
use crate::scene::SceneSet;
use crate::sim::Sim;

/// Which shape option an edit mask shows, and the option node's transform in the piece.
pub fn shape(def: &BuildPieceDef, mask: u32) -> (usize, Transform) {
    let pattern = def.edit_patterns.iter().find(|e| e.mask == mask);
    let option = pattern.map_or(0, |e| usize::from(e.option));
    let Some(o) = def.options.get(option) else {
        return (0, Transform::IDENTITY);
    };
    let t = Transform {
        translation: o.local_pos,
        // The edit table replaces the option's authored rotation (`Building.SetShapeState`).
        rotation: pattern.map_or(o.local_rot, |e| {
            Quat::from_rotation_y(e.rotation_y_deg.to_radians())
        }),
        scale: pattern.map_or(Vec3::ONE, |e| e.scale),
    };
    (option, t)
}

#[derive(Resource)]
pub struct PieceMats {
    pub cube: Handle<Mesh>,
    brick: Handle<StandardMaterial>,
    ghost_ok: Handle<StandardMaterial>,
    ghost_bad: Handle<StandardMaterial>,
    editing: Handle<StandardMaterial>,
    tile_solid: Handle<StandardMaterial>,
    tile_removed: Handle<StandardMaterial>,
    tile_hovered: Handle<StandardMaterial>,
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut see_through = |r: f32, g: f32, b: f32, a: f32| {
        materials.add(StandardMaterial {
            base_color: Color::srgba(r, g, b, a),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        })
    };
    // Preview colours of `PolyPlayer.prefab` (`building.md` §7).
    let ghost_ok = see_through(0.48, 0.52, 0.97, 0.43);
    let ghost_bad = see_through(0.8, 0.0, 0.0, 0.43);
    let editing = see_through(1.0, 1.0, 1.0, 0.24);
    let tile_solid = see_through(0.55, 0.8, 1.0, 0.45);
    let tile_removed = see_through(1.0, 0.25, 0.2, 0.16);
    let tile_hovered = see_through(1.0, 1.0, 1.0, 0.7);
    commands.insert_resource(PieceMats {
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        brick: materials.add(StandardMaterial {
            base_color: Color::srgb(0.66, 0.4, 0.28),
            perceptual_roughness: 0.9,
            ..default()
        }),
        ghost_ok,
        ghost_bad,
        editing,
        tile_solid,
        tile_removed,
        tile_hovered,
    });
}

fn boxed(
    commands: &mut Commands,
    mats: &PieceMats,
    b: &Obb,
    material: &Handle<StandardMaterial>,
) -> Entity {
    let t = Transform {
        translation: b.center,
        rotation: b.rot,
        scale: b.half * 2.0,
    };
    commands
        .spawn((
            Mesh3d(mats.cube.clone()),
            MeshMaterial3d(material.clone()),
            t,
        ))
        .id()
}

/// A flat-shaded mesh of a collision mesh, for the placeholder.
fn triangles(mesh: &TriMesh) -> Mesh {
    let positions: Vec<[f32; 3]> = mesh
        .triangles()
        .iter()
        .flatten()
        .map(|v| v.to_array())
        .collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_computed_flat_normals()
}

/// Spawns the meshes of `parts` under the option node `local`, below `parent`.
fn spawn_parts(
    commands: &mut Commands,
    parent: Entity,
    local: Transform,
    parts: &[Part],
    paint: Option<&Handle<StandardMaterial>>,
) {
    let node = commands
        .spawn((local, Visibility::default(), ChildOf(parent)))
        .id();
    // GLB models are mirrored: turn them half round (`docs/port/coordinates.md`).
    let fix = commands
        .spawn((
            Transform::from_rotation(Quat::from_rotation_y(PI)),
            Visibility::default(),
            ChildOf(node),
        ))
        .id();
    for p in parts {
        let mut part = commands.spawn((Mesh3d(p.mesh.clone()), p.transform, ChildOf(fix)));
        match (paint, &p.toon) {
            (None, Some(toon)) => part.insert(MeshMaterial3d(toon.clone())),
            _ => part.insert(MeshMaterial3d(paint.unwrap_or(&p.material).clone())),
        };
    }
}

/// Spawns the model of `piece` in its current shape and door state; `paint` overrides the
/// materials. Without a model, the sim's colliders are drawn. Returns the root entity.
fn spawn_shape(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    lib: &Library,
    mats: &PieceMats,
    cfg: &Config,
    piece: &Piece,
    paint: Option<&Handle<StandardMaterial>>,
) -> Option<Entity> {
    let def = cfg.piece(piece.kind)?;
    let (option, local) = shape(def, piece.mask);
    let parts = lib.piece(piece.kind, option);
    if parts.is_empty() {
        let root = commands
            .spawn((Transform::default(), Visibility::default()))
            .id();
        let material = paint.unwrap_or(&mats.brick);
        for s in bld::shape(def, piece).solids {
            let child = match &s.solid {
                Solid::Box(b) => boxed(commands, mats, b, material),
                Solid::Mesh(m) => commands
                    .spawn((
                        Mesh3d(meshes.add(triangles(m))),
                        MeshMaterial3d(material.clone()),
                    ))
                    .id(),
                // Pieces have no capsules (map colliders only).
                Solid::Capsule { .. } => continue,
            };
            commands.entity(root).add_child(child);
        }
        return Some(root);
    }
    let turn = Quat::from_rotation_y(piece.yaw_deg.to_radians());
    let root = commands
        .spawn((
            Transform::from_translation(piece.pos).with_rotation(turn),
            Visibility::default(),
        ))
        .id();
    spawn_parts(commands, root, local, parts, paint);
    if let Some(door) = def.options.get(option).and_then(|o| o.door) {
        // The panel turns about the vertical through its hinge, like the sim's collider.
        let pivot = local.transform_point(door.pivot);
        let rotation = Quat::from_rotation_y(piece.door_deg.to_radians());
        let hinge = commands
            .spawn((
                Transform::from_translation(pivot - rotation * pivot).with_rotation(rotation),
                Visibility::default(),
                ChildOf(root),
            ))
            .id();
        spawn_parts(commands, hinge, local, lib.door(piece.kind, option), paint);
    }
    Some(root)
}

/// A piece that does not exist yet, for drawing a preview of one.
fn imagined(def: &BuildPieceDef, kind: BuildingType, pos: Vec3, yaw_deg: f32, mask: u32) -> Piece {
    let option = shape(def, mask).0 as u8;
    Piece {
        id: PieceId::MAX,
        kind,
        pos,
        yaw_deg,
        creator: 0,
        health: 1,
        max_health: 1,
        mask,
        option,
        created: 0,
        collapse_ticks: None,
        door_deg: 0.0,
    }
}

#[derive(Resource, Default)]
pub(crate) struct PieceViews {
    /// Entity and the shape it was drawn with.
    placed: HashMap<PieceId, (Entity, PlacedKey)>,
    ghost: Option<(Entity, GhostKey)>,
    overlay: Option<(Vec<Entity>, OverlayKey)>,
    /// Task 20 (`building_fx.rs`): pieces the own hit broke this frame, and the drawn roots of such pieces once
    /// they are gone from the world, kept for their fade.
    pub(crate) fade: HashSet<PieceId>,
    pub(crate) fading: Vec<(Entity, BuildingType)>,
    /// The kind each drawn piece is.
    kinds: HashMap<PieceId, BuildingType>,
}

/// Edit mask and door swing.
type PlacedKey = (u32, u32);

impl PieceViews {
    /// The drawn root of a placed piece (City Of Gold paints it, `ability_fx_defence.rs`).
    pub(crate) fn root(&self, id: PieceId) -> Option<Entity> {
        self.placed.get(&id).map(|v| v.0)
    }
}
type GhostKey = (BuildingType, bool, [u32; 4]);
type OverlayKey = (
    PieceId,
    u32,
    Option<usize>,
    Option<[bool; 8]>,
    Option<[bld::Arrow; 8]>,
);

#[allow(clippy::too_many_arguments)]
pub(crate) fn placed(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    sim: Res<Sim>,
    lib: Res<Library>,
    mats: Res<PieceMats>,
    editor: Res<Editor>,
    fx: Option<Res<Fx>>,
    mut views: ResMut<PieceViews>,
    mut visibility: Query<&mut Visibility>,
) {
    let pieces = &sim.world().pieces;
    let drawn = |p: &Piece| (p.mask, p.door_deg.to_bits());
    let views = &mut *views;
    views.placed.retain(|id, (entity, key)| {
        let keep = pieces.get(id).is_some_and(|p| drawn(p) == *key);
        if !keep {
            // `Building.Die`: a piece the own hit broke stays to fade out (`building_fx.rs`).
            match views.kinds.get(id) {
                Some(&kind) if !pieces.contains_key(id) && views.fade.remove(id) => {
                    views.fading.push((*entity, kind));
                }
                _ => commands.entity(*entity).despawn(),
            }
        }
        keep
    });
    views.fade.clear();
    views.kinds.retain(|id, _| pieces.contains_key(id));
    let fx_on = fx.as_ref().is_some_and(|f| f.on().is_some());
    // Scene builds draw as the map's own props (`scene.rs`).
    for p in pieces.values().filter(|p| !p.is_scene()) {
        if let Entry::Vacant(view) = views.placed.entry(p.id) {
            let cfg = &sim.world().cfg;
            if let Some(e) = spawn_shape(&mut commands, &mut meshes, &lib, &mats, cfg, p, None) {
                view.insert((e, drawn(p)));
                views.kinds.insert(p.id, p.kind);
            }
        }
    }
    // The piece being edited is replaced by its tiles; with the building visuals only a wall is
    // (`Building.SetEditing`: the others stay, see-through).
    let hidden = editor
        .0
        .as_ref()
        .map(|e| e.piece)
        .filter(|id| !fx_on || views.kinds.get(id) == Some(&BuildingType::Wall));
    for (id, (entity, _)) in &views.placed {
        if let Ok(mut v) = visibility.get_mut(*entity) {
            v.set_if_neq(if hidden == Some(*id) {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn ghost(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    sim: Res<Sim>,
    lib: Res<Library>,
    mats: Res<PieceMats>,
    editor: Res<Editor>,
    fx: Option<Res<Fx>>,
    transforms: Query<&Transform>,
    mut views: ResMut<PieceViews>,
    mut sounds: crate::audio::Sounds,
) {
    let wanted = sim
        .world()
        .avatar(sim.me)
        .filter(|a| a.alive && editor.0.is_none())
        .and_then(|a| a.building)
        .and_then(|kind| {
            let p = sim.world().placement(sim.me, kind)?;
            // A mode without building draws nothing.
            (p.reject != Some(BuildReject::Disabled)).then_some((kind, p))
        });
    let key = wanted.map(|(kind, p)| {
        (
            kind,
            p.reject.is_some(),
            [p.pos.x, p.pos.y, p.pos.z, p.yaw_deg].map(f32::to_bits),
        )
    });
    if views.ghost.as_ref().map(|g| g.1) == key {
        return;
    }
    // `Building.MoveRenderer`: the same piece's silhouette moved or turned.
    if let (Some((_, (k0, _, p0))), Some((k1, _, p1))) = (&views.ghost, &key) {
        if k0 == k1 && p0 != p1 {
            sounds.play(&mut commands, "BuildingSilhouetteMove", None, 1.0);
        }
    }
    // Where the preview is drawn now, for its slide (`BuildingManager`: `lastBuildingPosition` is the renderer's
    // place while it is still moving).
    let last = views
        .ghost
        .as_ref()
        .and_then(|(e, (k, ..))| Some((*k, *transforms.get(*e).ok()?)));
    if let Some((e, _)) = views.ghost.take() {
        commands.entity(e).despawn();
    }
    let (Some((kind, p)), Some(key)) = (wanted, key) else {
        return;
    };
    let cfg = &sim.world().cfg;
    let Some(def) = cfg.piece(kind) else { return };
    let piece = imagined(def, kind, p.pos, p.yaw_deg, bld::full_mask(def));
    let paint = if p.reject.is_some() {
        &mats.ghost_bad
    } else {
        &mats.ghost_ok
    };
    // Task 20: the preview is the piece's own model in `buildingRightColor` / `buildingWrongColor`
    // (`Building.SetBuildingPossibleColor`), sliding from where it was (`Building.MoveRenderer`).
    let look = fx
        .as_ref()
        .and_then(|f| f.on())
        .filter(|_| !lib.piece(kind, usize::from(piece.option)).is_empty());
    let Some(root) = spawn_shape(
        &mut commands,
        &mut meshes,
        &lib,
        &mats,
        cfg,
        &piece,
        look.is_none().then_some(paint),
    ) else {
        return;
    };
    if let Some(fx) = look {
        let color = if p.reject.is_some() {
            fx.wrong
        } else {
            fx.right
        };
        commands.entity(root).insert(PieceColor(color));
        let to = Transform::from_translation(piece.pos)
            .with_rotation(Quat::from_rotation_y(piece.yaw_deg.to_radians()));
        if let Some((_, from)) = last.filter(|(k, _)| *k == kind && fx.slide > 0.0) {
            commands
                .entity(root)
                .insert((from, Slide { from, to, t: 0.0 }));
        }
    }
    views.ghost = Some((root, key));
}

/// The colour of edit tile `i` (`ToggleableBuildingPart`): a solid tile is `toggledColor`, or `errorColor` while
/// the pattern is no shape (`OnToggled`, `OnErrorChange`); a removed one `untoggledColor`. A roof's tiles
/// (`PyramidToggleableBuildingPart.OnErrorChange`, whose `lift` is not zero) are all `toggledColor`, or all
/// `untoggledColor` while the pattern is no shape.
fn tile_color(t: &building_fx::Tile, solid: bool, valid: bool) -> [f32; 4] {
    let pyramid = t.lift != [0.0; 3];
    match (pyramid, solid, valid) {
        (true, _, true) | (false, true, true) => t.toggled,
        (true, _, false) | (false, false, _) => t.untoggled,
        (false, true, false) => t.error,
    }
}

/// The edit layout as the prefab has it (Task 20): each tile a cube at its place in its colour, a roof's removed
/// tiles moved by their `diff`, a ramp's arrow tiles with their arrow turned to its direction
/// (`ToggleableBuildingPart.Direction`: shown for LEFT, RIGHT, UP, DOWN).
#[allow(clippy::too_many_arguments)]
fn fx_tiles(
    commands: &mut Commands,
    materials: &mut Assets<StandardMaterial>,
    fx: &mut Fx,
    cube: &Handle<Mesh>,
    piece: &Piece,
    solid: &dyn Fn(usize) -> bool,
    arrows: Option<&[bld::Arrow; 8]>,
    valid: bool,
) -> Option<Entity> {
    let turns = fx.on()?.arrow_turn;
    let tiles: Vec<_> = fx
        .piece(piece.kind)?
        .1
        .tiles
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let mut at = building_fx::trs(t.pos, t.rot, t.scale);
            if !solid(i) {
                at.translation += Vec3::from(t.lift);
            }
            let arrow = t.arrow.as_ref().and_then(|a| {
                let turn = match arrows?[i] {
                    bld::Arrow::Left => turns[2],
                    bld::Arrow::Right => turns[3],
                    bld::Arrow::Up => turns[4],
                    bld::Arrow::Down => turns[5],
                    bld::Arrow::None | bld::Arrow::Empty => return None,
                };
                let node = Transform {
                    translation: Vec3::from(a.pos),
                    rotation: Quat::from_rotation_z(turn.to_radians()),
                    scale: Vec3::from(a.scale),
                };
                Some((node, a.quad.transform()))
            });
            (at, tile_color(t, solid(i), valid), arrow)
        })
        .collect();
    let root = commands
        .spawn((
            Transform::from_translation(piece.pos)
                .with_rotation(Quat::from_rotation_y(piece.yaw_deg.to_radians())),
            Visibility::default(),
        ))
        .id();
    for (at, color, arrow) in tiles {
        let material = fx.tile_material(materials, color);
        let tile = commands
            .spawn((
                Mesh3d(cube.clone()),
                MeshMaterial3d(material),
                at,
                ChildOf(root),
            ))
            .id();
        if let Some((node, quad)) = arrow {
            let node = commands
                .spawn((node, Visibility::default(), ChildOf(tile)))
                .id();
            commands.spawn((
                Mesh3d(fx.arrow_mesh.clone()),
                MeshMaterial3d(fx.arrow_mat.clone()),
                quad,
                ChildOf(node),
            ));
        }
    }
    Some(root)
}

#[allow(clippy::too_many_arguments)]
fn overlay(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    sim: Res<Sim>,
    lib: Res<Library>,
    mats: Res<PieceMats>,
    editor: Res<Editor>,
    mut fx: Option<ResMut<Fx>>,
    mut views: ResMut<PieceViews>,
) {
    let key = editor.0.as_ref().map(|e| {
        (
            e.piece,
            e.mask,
            e.hovered,
            e.ramp.as_ref().map(|r| r.on),
            e.ramp.as_ref().map(|r| r.dir),
        )
    });
    if views.overlay.as_ref().map(|o| o.1) == key {
        return;
    }
    for e in views.overlay.take().map(|o| o.0).unwrap_or_default() {
        commands.entity(e).despawn();
    }
    let Some(key @ (id, mask, hovered, ramp, arrows)) = key else {
        return;
    };
    let cfg = &sim.world().cfg;
    let Some(piece) = sim.world().pieces.get(&id) else {
        return;
    };
    let Some(def) = cfg.piece(piece.kind) else {
        return;
    };
    let valid = def.edit_patterns.iter().any(|e| e.mask == mask);
    let slots = def.mask_slots.len() as u32;
    let solid = |i: usize| ramp.map_or(mask >> (slots - 1 - i as u32) & 1 == 1, |on| on[i]);
    if let Some(root) = fx.as_deref_mut().and_then(|fx| {
        fx_tiles(
            &mut commands,
            &mut materials,
            fx,
            &mats.cube,
            piece,
            &solid,
            arrows.as_ref(),
            valid,
        )
    }) {
        views.overlay = Some((vec![root], key));
        return;
    }
    let tiles = bld::tiles(&cfg.building.constants, def, piece);
    let mut spawned = Vec::new();
    if ramp.is_some() {
        // Ramps: show the shape the current arrow pattern would give.
        let preview = imagined(def, piece.kind, piece.pos, piece.yaw_deg, mask);
        spawned.extend(spawn_shape(
            &mut commands,
            &mut meshes,
            &lib,
            &mats,
            cfg,
            &preview,
            Some(&mats.editing),
        ));
    }
    let n = def.mask_slots.len() as u32;
    for (i, tile) in tiles.iter().enumerate() {
        let solid = ramp.map_or(mask >> (n - 1 - i as u32) & 1 == 1, |on| on[i]);
        let material = if hovered == Some(i) {
            &mats.tile_hovered
        } else if solid && valid {
            &mats.tile_solid
        } else {
            &mats.tile_removed
        };
        // Thicker than the piece and a little smaller than the cell, so the grid reads.
        let half =
            Vec3::from_array(
                tile.half
                    .to_array()
                    .map(|h| if h > 0.1 { h - 0.04 } else { h + 0.03 }),
            );
        spawned.push(boxed(
            &mut commands,
            &mats,
            &Obb { half, ..*tile },
            material,
        ));
    }
    views.overlay = Some((spawned, key));
}

pub struct PiecesPlugin;

impl Plugin for PiecesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PieceViews>()
            .add_systems(Startup, setup)
            .add_systems(Update, (placed, ghost, overlay).in_set(SceneSet::Draw));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_systems_can_run() {
        crate::ability_art::assert_no_conflicts(placed);
        crate::ability_art::assert_no_conflicts(ghost);
        crate::ability_art::assert_no_conflicts(overlay);
    }

    #[test]
    fn edit_tiles_take_the_prefabs_colours() {
        let t = building_fx::Tile {
            toggled: [0.1, 0.4, 0.75, 1.0],
            untoggled: [0.64, 0.64, 0.64, 1.0],
            error: [0.98, 0.04, 0.14, 1.0],
            ..default()
        };
        // A wall, floor or ramp tile: solid blue, removed grey, solid in a pattern that is no shape red.
        assert_eq!(tile_color(&t, true, true), t.toggled);
        assert_eq!(tile_color(&t, false, true), t.untoggled);
        assert_eq!(tile_color(&t, true, false), t.error);
        assert_eq!(tile_color(&t, false, false), t.untoggled);
        // A roof tile: blue while the pattern is a shape, grey while it is not, solid or not.
        let roof = building_fx::Tile {
            lift: [0.0, 0.2, 0.0],
            ..t
        };
        assert_eq!(tile_color(&roof, false, true), roof.toggled);
        assert_eq!(tile_color(&roof, true, false), roof.untoggled);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn masks_pick_their_shape() {
        let data = crate::sim::tests::data();
        let wall = &data.building.pieces[0];
        let (full, t) = shape(wall, bld::full_mask(wall));
        assert_eq!((full, t.scale), (0, Vec3::ONE));
        assert_eq!(t.translation, Vec3::new(0.0, -1.75, 0.05));
        assert_eq!(wall.options[shape(wall, 493).0].name, "CenterDoor");
        // a mirrored shape keeps the sign of its scale
        assert_eq!(shape(wall, 6).1.scale.x, -1.0);
    }
}
