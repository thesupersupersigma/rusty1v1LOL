//! Edit mode: picking tiles on a piece and confirming the mask. This is only the UI; the sim says
//! which piece is targeted, whether it is yours and in range, and whether the shape exists.
use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::prelude::*;
use rusty1v1_data::building::{BuildPieceDef, BuildingType};
use rusty1v1_sim::building as bld;
use rusty1v1_sim::collide::Obb;
use rusty1v1_sim::event::EditReject;
use rusty1v1_sim::world::PieceId;

use crate::audio::Sounds;
use crate::fx::Toast;
use crate::input::{Action, Controls, Grab, Keymap, Look, BUILD_ORDER};
use crate::profile::Profile;
use crate::scene::SceneSet;
use crate::sim::Sim;

pub struct Editing {
    pub piece: PieceId,
    pub mask: u32,
    /// Tile under the crosshair.
    pub hovered: Option<usize>,
    /// While the mouse is held: whether the drag adds or removes tiles (set by the first one).
    drag: Option<bool>,
    /// Ramps: the arrow tiles (`DirectionalEditableBuilding`).
    pub ramp: Option<bld::RampEdit>,
}

#[derive(Resource, Default)]
pub struct Editor(pub Option<Editing>);

fn bit(def: &BuildPieceDef, slot: usize) -> u32 {
    1 << (def.mask_slots.len() - 1 - slot)
}

/// `mask` with tile `slot` solid or removed (walls, floors, roofs: one bit per tile).
fn set_tile(def: &BuildPieceDef, mask: u32, slot: usize, solid: bool) -> u32 {
    if solid {
        mask | bit(def, slot)
    } else {
        mask & !bit(def, slot)
    }
}

/// Nearest tile the ray enters.
fn under_ray(tiles: &[Obb], origin: Vec3, dir: Vec3) -> Option<usize> {
    let hits = tiles
        .iter()
        .enumerate()
        .filter_map(|(i, t)| Some((i, t.ray(origin, dir, 100.0)?)));
    hits.min_by(|a, b| a.1.total_cmp(&b.1)).map(|h| h.0)
}

fn refusal(r: EditReject) -> &'static str {
    match r {
        EditReject::NoTarget => "Nothing to edit: look at your piece from close up",
        EditReject::NotOwner => "That is not your piece",
        EditReject::InvalidMask => "That shape does not exist",
    }
}

#[allow(clippy::too_many_arguments)]
fn edit_mode(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    keymap: Res<Keymap>,
    grab: Res<Grab>,
    look: Res<Look>,
    mut sounds: Sounds,
    sim: Res<Sim>,
    mut editor: ResMut<Editor>,
    mut controls: ResMut<Controls>,
    mut toast: ResMut<Toast>,
    profile: Res<Profile>,
    wheel: Res<AccumulatedMouseScroll>,
    pad: Res<crate::pad::Pad>,
) {
    if sim.scripted() {
        return;
    }
    let pressed =
        |a: Action| grab.captured && (keymap.just_pressed(a, &keys, &mouse) || pad.just_pressed(a));
    let Some(me) = sim.world().avatar(sim.me) else {
        return;
    };
    let Some(mut edit) = editor.0.take() else {
        controls.editing = false;
        if pressed(Action::Edit) && me.alive {
            match sim.world().edit_target(sim.me) {
                Ok(piece) => {
                    let p = &sim.world().pieces[&piece];
                    editor.0 = Some(Editing {
                        piece,
                        mask: p.mask,
                        hovered: None,
                        drag: None,
                        ramp: (p.kind == BuildingType::Ramp).then(|| bld::RampEdit::new(p.mask)),
                    });
                    controls.editing = true;
                    // `Building.StartEditing`.
                    sounds.play(&mut commands, "EditStart", None, 1.0);
                }
                Err(r) => toast.show(refusal(r)),
            }
        }
        return;
    };

    let cancelled = BUILD_ORDER.iter().any(|&k| pressed(Action::Build(k)))
        || (0..6).any(|i| pressed(Action::Slot(i)));
    // `in_edit_range` is also false once the piece is gone.
    if cancelled || !me.alive || !sim.world().in_edit_range(sim.me, edit.piece) {
        controls.editing = false;
        toast.show("Edit cancelled");
        return;
    }
    let cfg = &sim.world().cfg;
    let piece = &sim.world().pieces[&edit.piece];
    let Some(def) = cfg.piece(piece.kind) else {
        return;
    };
    let tiles = bld::tiles(&cfg.building.constants, def, piece);
    // The sim's view ray (camera, recoil and all), with this frame's look.
    let view = sim.camera(me.eye(cfg), look.yaw, look.pitch, 1.0);
    let origin = view.on_axis(cfg.player.camera.build_ray_offset);
    edit.hovered = under_ray(&tiles, origin, view.forward);
    let before = edit.mask;
    let s = &profile.settings;
    let released = |a: Action| {
        grab.captured && (keymap.just_released(a, &keys, &mouse) || pad.released.contains(&a))
    };
    // With a gamepad the shoot button edits too (`EditingManager.cs:92-99`) and the Controller tab's
    // "Edit on release" and "Reset edit choice" apply (`:257, 266`).
    let either =
        |f: &dyn Fn(Action) -> bool| f(Action::Place) || (pad.connected && f(Action::Fire));
    let (on_release, reset_confirms) = if pad.connected {
        (s.pad.edit_on_release, s.pad.reset_edit_without_confirm)
    } else {
        (s.edit_on_release, s.reset_edit_without_confirm)
    };
    // "Scroll wheel reset": the wheel resets the piece and confirms (`EditingManager.
    // CheckScrollWheelReset` / `ResetBuild`, `EditingManager.cs:409-431`).
    let wheel_reset = grab.captured && s.scroll_wheel_reset && wheel.delta.y != 0.0;
    if pressed(Action::ResetEdit) || wheel_reset {
        edit.mask = bld::reset_mask(def, piece.mask);
        if edit.ramp.is_some() {
            edit.ramp = Some(bld::RampEdit::new(edit.mask));
        }
    }
    // "Edit on release" confirms when the place button goes up, "Reset edit choice" when the reset
    // button does (`EditingManager.cs:257-273`).
    let confirm = pressed(Action::Edit)
        || wheel_reset
        || (on_release && either(&released))
        || (reset_confirms && released(Action::ResetEdit));
    let held = grab.captured
        && (keymap.pressed(Action::Place, &keys, &mouse) || either(&|a| pad.held.contains(&a)));
    if let Some(ramp) = &mut edit.ramp {
        // `EditingManager.cs:100-157`: each frame the button is down, the tile under the
        // crosshair; its release ends the drag
        match (held, edit.hovered) {
            (true, Some(h)) => ramp.toggle(h),
            (true, None) => {}
            (false, _) => ramp.finish(),
        }
        edit.mask = ramp.mask();
    } else {
        if either(&pressed) {
            edit.drag = edit.hovered.map(|h| edit.mask & bit(def, h) == 0);
        }
        if !held {
            edit.drag = None;
        }
        if let (Some(solid), Some(h)) = (edit.drag, edit.hovered) {
            edit.mask = set_tile(def, edit.mask, h, solid);
        }
    }
    if edit.mask != before {
        // `ToggleableBuildingPart.Toggle`.
        sounds.play(&mut commands, "EditTile", None, 1.0);
    }
    if confirm {
        // The sim applies an edit to the piece (or edit tile) under the crosshair: only this one.
        if sim.world().edit_confirm_target(sim.me) == Ok(edit.piece) {
            if edit.mask != piece.mask {
                // `Building.FinishToggling`: `EditFinish` when the shape changed (`IsEdited`).
                sounds.play(&mut commands, "EditFinish", None, 1.0);
                controls.edit = Some(edit.mask);
            }
            controls.editing = false;
            return;
        }
        toast.show("Look at the piece or its tiles to confirm");
    }
    editor.0 = Some(edit);
}

pub struct EditPlugin;

impl Plugin for EditPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Editor>()
            .add_systems(Update, edit_mode.in_set(SceneSet::Frame));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn tiles_toggle_into_the_sims_masks() {
        let data = crate::sim::tests::data();
        let wall = &data.building.pieces[0];
        let full = bld::full_mask(wall);
        // removing the middle and bottom middle tiles is the centre door
        let door = set_tile(wall, set_tile(wall, full, 4, false), 7, false);
        assert_eq!(door, 493);
        assert_eq!(set_tile(wall, set_tile(wall, door, 4, true), 7, true), full);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn the_ray_picks_the_nearest_tile() {
        let data = crate::sim::tests::data();
        let wall = &data.building.pieces[0];
        let piece = bld::Piece {
            id: 0,
            kind: wall.building_type,
            pos: Vec3::new(0.0, 1.75, -2.5),
            yaw_deg: 0.0,
            creator: 0,
            health: 1,
            max_health: 1,
            mask: bld::full_mask(wall),
            option: 0,
            created: 0,
            collapse_ticks: None,
            door_deg: 0.0,
        };
        let tiles = bld::tiles(&data.building.constants, wall, &piece);
        assert_eq!(tiles.len(), 9);
        assert_eq!(
            under_ray(&tiles, Vec3::new(0.0, 1.75, 0.0), Vec3::NEG_Z),
            Some(4)
        );
        assert_eq!(
            under_ray(&tiles, Vec3::new(-1.6, 3.0, 0.0), Vec3::NEG_Z),
            Some(0)
        );
        assert_eq!(
            under_ray(&tiles, Vec3::new(0.0, 9.0, 0.0), Vec3::NEG_Z),
            None
        );
    }
}
