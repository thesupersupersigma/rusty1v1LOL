//! Emotes and stickers (Task 13, `docs/port/skins.md` §8): who is emoting, decided here so that every
//! peer agrees (the original sends `PlayEmoteInGame` / `StopEmoteInGame` to all, `DEC/EmoteManager.cs`).
//! The dance itself (the `FullBodyOverride` animator layer) and the sticker over the head are drawn by
//! the client from [`Avatar::emote`](crate::player::Avatar::emote).
//!
//! Rules, `DEC/` = `ignored/decompiled/1v1/`:
//! * **Start** (`EmotePressed` → `PlayEmoteInGame`, `EmoteManager.cs:147-198`): any emote of `locker.ron`
//!   while alive (`ChoiceWheelManager.CanShowWheel`: not dead; `PlayEmoteInGame` needs the player active).
//!   A dance is refused while diving or gliding (`CanPlayEmote`, `:207-214`: `IsDiving`, which stays on while
//!   gliding, `vThirdPersonMotor.cs:621`); a sticker never is. A new emote replaces the one playing.
//! * **End**: a dance when its animation is done (`WaitForAnimation` / `IsAnimationDoneById`: `locker.ron`'s
//!   `duration`, the state chain up to its exit transition); a sticker after `_stickerDisplayTime`
//!   (`DisplayAndHideSticker`, `:260-272`).
//! * **Stop** (`StopEmote`): moving (`vThirdPersonInput.cs:116`: any move input), firing a weapon
//!   (`WeaponsController.cs:1076`, a swing or shot), a reload starting or ending (`:1449`, `:1469`), the zoom
//!   toggling (`:1654`), dying (`OnDisable` → `StopEmoteInGame`), and a bot's own `StopEmote`
//!   ([`PlayerInput::stop_emote`]).
use serde::{Deserialize, Serialize};

use crate::input::PlayerInput;
use crate::player::Dive;
use crate::world::World;
use crate::SimEvent;
use rusty1v1_data::locker::EmoteKind;

/// An emote playing: which (an index into `locker.ron`'s `emotes`) and its ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playing {
    pub emote: u16,
    /// The tick it started on (the client starts the animation from it).
    pub start: u64,
    /// The first tick it is over.
    pub end: u64,
}

/// Taken before the avatars act: who was aiming (a change is a zoom toggle).
pub fn before(w: &World) -> Vec<bool> {
    w.avatars.iter().map(|a| a.aim.aiming).collect()
}

/// After the avatars acted: stops, ends and starts.
pub fn after_step(
    w: &mut World,
    cmd: &[Option<PlayerInput>],
    aiming: &[bool],
    events: &[SimEvent],
) {
    let tick = w.tick;
    for id in 0..w.avatars.len() {
        let input = cmd.get(id).copied().flatten();
        let a = &w.avatars[id];
        if a.emote.is_none() && input.and_then(|i| i.emote).is_none() {
            continue;
        }
        let me = a.id;
        let acted = events.iter().any(|e| match *e {
            SimEvent::ShotFired { player, .. }
            | SimEvent::ReloadStarted { player, .. }
            | SimEvent::Reloaded { player, .. } => player == me,
            _ => false,
        });
        let stop = !a.alive
            || acted
            || aiming.get(id).is_some_and(|&was| was != a.aim.aiming)
            || a.emote.is_some_and(|e| tick >= e.end)
            || input.is_some_and(|i| i.stop_emote || i.move_x != 0.0 || i.move_y != 0.0);
        if stop {
            w.avatars[id].emote = None;
        }
        if let Some(i) = input.and_then(|i| i.emote) {
            start(w, id, i);
        }
    }
}

fn start(w: &mut World, id: usize, emote: u16) {
    let Some(def) = w.cfg.emotes.get(usize::from(emote)) else {
        return;
    };
    let a = &w.avatars[id];
    if !a.alive || (def.kind == EmoteKind::Dance && a.dive != Dive::None) {
        return;
    }
    let ticks = crate::world::ticks(def.duration, w.cfg.dt).max(1);
    w.avatars[id].emote = Some(Playing {
        emote,
        start: w.tick,
        end: w.tick + u64::from(ticks),
    });
}
