//! Scripted matches: one human player driven by a list of steps. The format of
//! `tools/simcli/scenarios/*.ron`, shared by `simcli` and the client's `--script` so both play a
//! file the same way. Parsing the text is the caller's job.
use glam::Vec3;
use rusty1v1_data::DataPack;
use serde::Deserialize;

use crate::input::PlayerInput;
use crate::world::{EntityId, World};

#[derive(Debug, Clone, Deserialize)]
pub struct Scenario {
    pub name: String,
    /// `ModeInfo` name (`modes.ron`), e.g. `Practice`, `Arena`.
    #[serde(default = "practice")]
    pub mode: String,
    #[serde(default)]
    pub seed: u64,
    /// Start with the original's loadout kit (pickaxe, 9mm, SCAR; `loadouts_enabled`) instead of
    /// the classic kit.
    #[serde(default)]
    pub loadouts: bool,
    /// Turn fall damage on in the scenario's mode (Practice has it off; 65 modes have it on).
    #[serde(default)]
    pub fall_damage: bool,
    /// Turn the mode's unlimited ammo off (Practice has it on; Task 20's dry-fire scenario).
    #[serde(default)]
    pub finite_ammo: bool,
    /// Replace the mode's starting weapons with these weapon ids (e.g. the gacha `lol.1v1.weapons.rpg`,
    /// only reachable through loadouts otherwise; Task 13).
    #[serde(default)]
    pub weapons: Vec<String>,
    /// Override the mode's `MinPlayers`: a team mode (e.g. `MiniBattleRoyaleBotsTeams`, 2) then starts in a
    /// local room with one player and its bots.
    #[serde(default)]
    pub min_players: Option<u8>,
    /// The champion the player plays (an id of `abilities.ron`, Task 16), at `abilities::DEFAULT_LEVEL`. `simcli`
    /// gives none without it (as before Task 16); the client's game always has one (the default when unset).
    #[serde(default)]
    pub champion: Option<String>,
    pub steps: Vec<Step>,
}

impl Scenario {
    /// Applies the scenario's choices to the data pack before the world is made.
    pub fn configure(&self, data: &mut DataPack) {
        if self.loadouts {
            data.modes.loadout.loadouts_enabled = true;
        }
        if let Some(m) = data
            .modes
            .modes
            .iter_mut()
            .find(|m| m.mode_name == self.mode)
        {
            if !self.weapons.is_empty() {
                m.starting_weapons = self.weapons.clone();
            }
            if let Some(n) = self.min_players {
                m.min_players = n;
            }
            if self.finite_ammo {
                m.is_weapon_ammo_unlimited = false;
            }
        }
        if self.fall_damage {
            if let Some(m) = data
                .modes
                .modes
                .iter_mut()
                .find(|m| m.mode_name == self.mode)
            {
                m.is_fall_damage_enabled = true;
            }
        }
    }
}

fn practice() -> String {
    "Practice".into()
}

/// `ticks` steps with the same input. Held: move, fire, aim, place. Pressed on the step's first
/// tick only: jump, crouch, reload, slot, build, rotate, interact, edit, fast dive, ability. Look carries
/// over between steps.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Step {
    pub ticks: u32,
    /// Reported when the step starts.
    pub note: Option<String>,
    pub input: PlayerInput,
    /// Look yaw in degrees (0 = -Z, -90 = +X, 90 = -X, 180 = +Z).
    pub yaw: Option<f32>,
    /// Look pitch in degrees (positive up).
    pub pitch: Option<f32>,
    /// Put this point in the screen centre every tick of the step (overrides yaw/pitch).
    pub look_at: Option<Vec3>,
    /// Move the player's feet here before the step (not grounded; falls from there).
    pub teleport: Option<Vec3>,
}

/// What to do for the next tick.
#[derive(Debug, Clone)]
pub struct ScriptTick {
    pub input: PlayerInput,
    /// Notes of the steps that started with this tick.
    pub notes: Vec<String>,
    /// The script moved the player just now (renderers should not interpolate across it).
    pub teleported: bool,
}

/// Plays [`Step`]s one tick at a time.
#[derive(Debug, Clone)]
pub struct Script {
    steps: Vec<Step>,
    step: usize,
    /// Ticks already played of the current step.
    done: u32,
    yaw: f32,
    pitch: f32,
}

impl Script {
    /// `yaw`: the player's look before the first step (its spawn facing).
    pub fn new(steps: Vec<Step>, yaw: f32) -> Self {
        Self {
            steps,
            step: 0,
            done: 0,
            yaw,
            pitch: 0.0,
        }
    }

    /// The input for the next `World::step`, applying the effects of any step that starts now
    /// (teleport, look). `None` once the script is over.
    pub fn next_tick(&mut self, world: &mut World, player: EntityId) -> Option<ScriptTick> {
        let (mut notes, mut teleported) = (Vec::new(), false);
        loop {
            let step = self.steps.get(self.step)?;
            if self.done == 0 {
                if let Some(t) = step.teleport {
                    let a = &mut world.avatars[player as usize];
                    a.pos = t;
                    a.vel = Vec3::ZERO;
                    a.grounded = false;
                    teleported = true;
                }
                if let Some(y) = step.yaw {
                    self.yaw = y.to_radians();
                }
                if let Some(p) = step.pitch {
                    self.pitch = p.to_radians();
                }
                notes.extend(step.note.clone());
            }
            if self.done >= step.ticks {
                self.step += 1;
                self.done = 0;
                continue;
            }
            if let Some(to) = step.look_at {
                (self.yaw, self.pitch) = world.look_to(player, to)?;
            }
            let mut input = PlayerInput {
                player,
                yaw: self.yaw,
                pitch: self.pitch,
                ..step.input
            };
            if self.done > 0 {
                input = PlayerInput {
                    jump: false,
                    crouch: false,
                    reload: false,
                    slot: None,
                    build: None,
                    rotate: false,
                    interact: false,
                    edit: None,
                    fast_dive: false,
                    ability: None,
                    ..input
                };
            }
            self.done += 1;
            if self.done == step.ticks {
                self.step += 1;
                self.done = 0;
            }
            return Some(ScriptTick {
                input,
                notes,
                teleported,
            });
        }
    }

    /// Look (yaw, pitch) in radians of the last tick played.
    pub fn look(&self) -> (f32, f32) {
        (self.yaw, self.pitch)
    }
}
