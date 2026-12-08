//! Arena family rules beyond the shared match flow (`docs/port/modes-plan.md` §1, `docs/port/modes-arena.md`):
//! the two pads of `Custom1v1Map` (modes `1v1_Custom`, `Arena`). Called at the end of every
//! [`World::step`]; on maps without the pads it does nothing (Practice and `1v1` hash as before).
//!
//! * `Custom1v1Map/Bouncepad`: `BouncePad` (`ignored/decompiled/1v1/BouncePad.cs:35-64`), scene values
//!   (`EXP/Scenes/Maps/Custom1v1Map.unity`, MonoBehaviour &45156): `_bounceForce` 2000,
//!   `_additionalYForce` 0, `_usingNormalDirection` 0, `_bounceDirection` (0, 1, 0). On a player's
//!   `OnCollisionEnter`: `AddForce(dir.normalized * force + up * additionalY, Impulse)` on the 40 kg body,
//!   so +50 m/s up.
//! * `Custom1v1Map/DeleteBuildingsButton`: `TriggerEventOnCollision` (`TriggerEventOnCollision.cs:9-15`,
//!   &41430) → `BuildingNetworkController.KillAllBuildings(false)` (`BuildingNetworkController.cs:198-217`):
//!   every building that is not a scene building dies (this map has none).
//!
//! `OnCollisionEnter` fires once per contact; the sim keeps no contact state of its own, so **(inferred)**
//! the bounce fires when a player touches the pad while not moving up (a landing; the pad's 0.1 s
//! `BOUNCE_PAD_COOLDOWN` is then always over), and the button clears the builds whenever a player
//! touches it and there are any (a player standing on it clears new builds at once; the original only on
//! the next contact).
use glam::Vec3;

use crate::collide::Obb;
use crate::event::{PieceEnd, SimEvent};
use crate::player::{body_spheres, AvatarKind};
use crate::world::World;

/// `BouncePad._bounceForce` on `Custom1v1Map/Bouncepad` (N·s, `ForceMode.Impulse`).
pub const BOUNCE_FORCE: f32 = 2000.0;
/// `BouncePad._bounceDirection` (`_usingNormalDirection` is off).
pub const BOUNCE_DIRECTION: Vec3 = Vec3::Y;
/// `BouncePad._additionalYForce`.
pub const BOUNCE_ADDITIONAL_Y_FORCE: f32 = 0.0;
/// How close the body must be to a pad to touch it (the ground snap keeps a standing body on the face).
/// **(inferred)**
const CONTACT_SLOP: f32 = 0.02;

const BOUNCE_PAD: &str = "/Bouncepad";
const DELETE_BUTTON: &str = "/DeleteBuildingsButton";

pub fn after_step(w: &mut World, events: &mut Vec<SimEvent>) {
    let pad = |suffix: &str| {
        w.cfg
            .map
            .colliders
            .iter()
            .find(|c| !c.is_trigger && c.path.ends_with(suffix))
            .map(|c| Obb::new(c.center, c.half_extents, c.rotation))
    };
    let (bounce, delete) = (pad(BOUNCE_PAD), pad(DELETE_BUTTON));
    if bounce.is_none() && delete.is_none() {
        return;
    }
    let mut clear = false;
    for i in 0..w.avatars.len() {
        let a = &w.avatars[i];
        if !a.alive || a.kind != AvatarKind::Human {
            continue;
        }
        let (spheres, r) = body_spheres(&w.cfg, a.crouched);
        let touches = |b: &Option<Obb>| {
            b.is_some_and(|b| {
                spheres
                    .iter()
                    .any(|&s| b.sphere_contact(a.pos + s, r + CONTACT_SLOP).is_some())
            })
        };
        clear |= touches(&delete);
        if touches(&bounce) && a.vel.y <= 0.0 {
            let mass = w.cfg.player.body.mass;
            let impulse =
                BOUNCE_DIRECTION.normalize() * BOUNCE_FORCE + Vec3::Y * BOUNCE_ADDITIONAL_Y_FORCE;
            let a = &mut w.avatars[i];
            a.vel += impulse / mass;
            a.grounded = false;
            a.jump_ticks = 0;
        }
    }
    if clear && !w.pieces.is_empty() {
        // `set_state` drops the colliders of removed pieces with them.
        let mut s = w.state();
        let gone: Vec<_> = std::mem::take(&mut s.pieces).into_keys().collect();
        w.set_state(s);
        events.extend(gone.into_iter().map(|piece| SimEvent::PieceRemoved {
            piece,
            why: PieceEnd::Destroyed,
        }));
    }
}
