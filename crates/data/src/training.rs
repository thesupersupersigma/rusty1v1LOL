//! `training.rs`: what the offline training scenes place besides the map (`docs/port/modes-training.md`):
//! AimTrainer's and WeaponTest's targets (`BotController` with `_isStaticBot`, their `NodePath`s), and the
//! tutorials' `TutorialManager` sequence, bots and scripted effects (`Tutorial/*`). Positions in Bevy space.
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TrainingFile {
    pub scenes: Vec<TrainingScene>,
}

impl TrainingFile {
    /// The entry of a scene (`ScenePool` name: `AimTrainer`, `ShortTutorial`...).
    pub fn scene(&self, scene: &str) -> Option<&TrainingScene> {
        self.scenes
            .iter()
            .find(|s| s.scene.rsplit('/').next() == Some(scene))
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TrainingScene {
    /// Scene path, as the map file names it (`Maps/Offline/AimTrainer`).
    pub scene: String,
    /// The `BotController`s with `_isStaticBot` (AimTrainer targets), in hierarchy-path order.
    pub targets: Vec<Target>,
    pub tutorial: Option<Tutorial>,
}

/// A static `BotController` on a `PolyPlayer` (`DEC/BotController.cs`): never attacks; walks its
/// `NodePath` if it has one (`NavigateToNode`), else stands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Target {
    /// Hierarchy path of the `PolyPlayer`.
    pub source: String,
    pub position: Vec3,
    pub rotation: Quat,
    /// The `_path`'s nodes (`NodePath.GetNodes`: its child Transforms), world positions; empty: no path.
    pub path: Vec<Vec3>,
    /// `_shouldDieInOneHit` (`PlayerHealth.IsTargetMode`).
    pub die_in_one_hit: bool,
    /// `_respawnTime` when `_shouldRespawn`.
    pub respawn_delay: Option<f32>,
    /// `initalSleepTime`: seconds before the first `Navigate`.
    pub initial_sleep: f32,
    /// `_rotationSpeed` (`LookAtTarget`'s lerp factor per second).
    pub rotation_speed: f32,
}

/// `TutorialManager` and what its instructions drive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tutorial {
    /// `_instructionDelay`: seconds between an instruction's completion and the next one.
    pub instruction_delay: f32,
    /// `_blackScreenAnimationTime`.
    pub black_screen_time: f32,
    pub instructions: Vec<Instruction>,
    /// The scene's non-static `BotController`s (tutorial bots), in hierarchy-path order.
    pub bots: Vec<TutorialBot>,
    /// `SpawnWeaponPickup`: where a spawned weapon appears and its throw (`_dropDirection.normalized *
    /// _dropForce`).
    pub weapon_spawn: Option<(Vec3, Vec3)>,
    /// `DecreasePlayerHealth`, while its GameObject is active.
    pub hurt: Option<Hurt>,
}

/// A `TutorialInstruction` (`DEC/Tutorial/TutorialInstruction.cs`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Instruction {
    /// Hierarchy path of its GameObject.
    pub source: String,
    /// `LocalizedText._defaultString`.
    pub text: String,
    /// What calls its `Complete` (the scene's UnityEvents).
    pub done: Done,
    /// `_objectsToActivate` then `OnActivate`.
    pub on_activate: Vec<Effect>,
    /// `_objectsToDeactivate` then `OnDeactivate`.
    pub on_deactivate: Vec<Effect>,
}

/// The completion condition: the component whose event calls `TutorialInstruction.Complete`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Done {
    /// `Rewired.ComponentControls.TouchPad._onValueChanged` (the look pad).
    Look,
    /// `TouchJoystick._onValueChanged` (the move stick).
    Move,
    /// `MonitorPickedUpLoot.OnAllPicked`: every item dropped since it started is picked up.
    PickUp,
    /// `MonitorObjectsActivation.OnObjectsDeactivated`: every one of these GameObjects is inactive.
    Gone(Vec<String>),
    /// `TriggerManager._onTriggerEnter` of the trigger at this path.
    Enter(String),
    /// `MonitorBuildingUse.OnBuildingUsed`: the player has placed a build.
    Build,
    /// `HealingInstruction`: a healing item's ammo changes (it is used).
    Heal,
    /// `MonitorUsedWeapon.OnWeaponUsed`: the held weapon is of this `WeaponType`.
    Hold(i32),
}

/// What an instruction does when it starts or ends (its UnityEvents and object lists), world side only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Effect {
    /// `GameObject.SetActive(true)`.
    Activate(String),
    /// `GameObject.SetActive(false)`.
    Deactivate(String),
    /// `SpawnWeaponPickup.SpawnWeapon(id)`.
    SpawnWeapon(String),
    /// `DecreasePlayerHealth.DecreaseHealth(damage)`.
    Hurt(i32),
    /// `BotController.enabled` of the bot at this path.
    BotBrain(String, bool),
    /// `InfiniteHealth.enabled` of the bot at this path (`SetPlayerImmunity`).
    BotImmune(String, bool),
    /// `PlayerHealth.RestoreHealthToMaxLocally` of the bot at this path.
    BotFullHealth(String),
    /// `DestroyBuildings.DestroyAllBuildings`: every build placed since the tutorial started.
    ClearBuilds,
    /// `TutorialLocalPlayerOperations.SetWeaponControllerState`.
    Weapons(bool),
}

/// A tutorial `BotController` (`_isStaticBot` 0, `_canMove` 0): turns to the closest player.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TutorialBot {
    /// Hierarchy path of the `PolyPlayer`.
    pub source: String,
    pub position: Vec3,
    pub rotation: Quat,
    pub initial_sleep: f32,
    pub rotation_speed: f32,
    /// An enabled `InfiniteHealth` on it (immune from activation).
    pub immune: bool,
}

/// `DecreasePlayerHealth` (`DEC/Tutorial/DecreasePlayerHealth.cs`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hurt {
    /// Its GameObject: it runs from when that is activated until it is deactivated.
    pub source: String,
    pub damage: i32,
    pub delay: f32,
    pub min_between: f32,
    pub max_between: f32,
    pub min_health: i32,
}
