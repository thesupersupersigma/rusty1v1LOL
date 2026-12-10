//! Per-player, per-tick commands. One `PlayerInput` per player per `World::step`; a player with
//! no input this tick stands still. Mirrors the Rewired actions the sim needs
//! (`docs/map/player.md` §5, `data/original/input_actions.ron`); camera, UI and device details
//! stay in the client.
use rusty1v1_data::building::BuildingType;
use serde::{Deserialize, Serialize};

use crate::world::EntityId;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerInput {
    /// Which player this command drives.
    pub player: EntityId,
    /// `Move X` (action 14), -1 (left) .. 1 (right).
    pub move_x: f32,
    /// `Move Y` (action 15), -1 (back) .. 1 (forward). Diagonals longer than 1 are normalised.
    pub move_y: f32,
    /// Look yaw, radians, Bevy convention: 0 faces -Z, positive turns left (counter-clockwise
    /// seen from above). The body yaw follows the camera yaw (`RotateWithAnotherTransform`).
    pub yaw: f32,
    /// Look pitch, radians, positive looks up; clamped to the camera limits
    /// (`vThirdPersonCamera` -89..80 deg, `player.md` §4) by the client.
    pub pitch: f32,
    /// `Jump` (0), pressed this tick.
    pub jump: bool,
    /// `Crouch` (26) pressed this tick: toggles crouch. There is no sprint or walk key: sprint is
    /// always on (`player.md` §0.5).
    pub crouch: bool,
    /// `Shoot` (18) held (combat state).
    pub fire: bool,
    /// `Aim` (19) held: aiming spread and ADS.
    pub aim: bool,
    /// `Reload` (20) pressed.
    pub reload: bool,
    /// Hotbar slot pressed (`Slot1` = 0 = pickaxe, then 21/22/27/34/35): also leaves building.
    pub slot: Option<u8>,
    /// Build hotkey pressed (`Wall` 2 / `Floor` 3 / `Ramp` 4 / `Roof` 5): enters building with it.
    pub build: Option<BuildingType>,
    /// `Place` (16) held (building state; one piece per tick at most).
    pub place: bool,
    /// `Rotate` (10) pressed: ramps turn 90 deg.
    pub rotate: bool,
    /// `Interact` (9) pressed: opens or closes the door under the crosshair.
    pub interact: bool,
    /// Confirm an edit of the piece under the crosshair to this toggled-tile mask (the tile drag of
    /// `Edit` 7 / `Place` / `ResetEdit` 8 is client UX; the server validates the final mask against
    /// the piece's edit table, `building.md` §5.1). The full mask resets the piece.
    pub edit: Option<u32>,
    /// The pause menu's "Destroy All Buildings" (`PartyIngameSettings.DestroyAllBuildings`): only the room's
    /// first player in a party mode has it.
    pub clear_builds: bool,
    /// `DropWeapon` (48) pressed: drops the held weapon where the mode allows it (`items.rs`).
    pub drop_weapon: bool,
    /// An emote or sticker picked on the wheel (`OpenWheel` 32 released, `EmoteManager.EmotePressed`): an
    /// index into `locker.ron`'s `emotes` (`emote.rs`).
    pub emote: Option<u16>,
    /// `EmoteManager.StopEmote` from code (bots: `BotWaitingPlatform.StopEmote`); players stop by moving,
    /// shooting, reloading or aiming (`emote.rs`).
    pub stop_emote: bool,
    /// `FastDiveToggle` (36) pressed: toggles diving at full speed (`vThirdPersonInput.FlyInput`). The
    /// original binds it to a touch button only (`input_actions.ron`).
    pub fast_dive: bool,
    /// `Ability1` (52, Q) = slot 0 or `Ability2` (54, T) = slot 1 pressed this tick
    /// (`PlayerAbilities.HandleInputs`, Task 16).
    pub ability: Option<u8>,
}

impl Default for PlayerInput {
    fn default() -> Self {
        Self {
            player: 0,
            move_x: 0.0,
            move_y: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            jump: false,
            crouch: false,
            fire: false,
            aim: false,
            reload: false,
            slot: None,
            build: None,
            place: false,
            rotate: false,
            interact: false,
            edit: None,
            clear_builds: false,
            drop_weapon: false,
            emote: None,
            stop_emote: false,
            fast_dive: false,
            ability: None,
        }
    }
}
