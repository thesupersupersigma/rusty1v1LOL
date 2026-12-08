//! `zombies.ron`: the Zombies modes' waves and zombies (Task 12): `ZombiesModeManager` of
//! `EXP/Scenes/Maps/Zombies.unity` and the `BotController` / `vThirdPersonController` /
//! `WeaponsController` values of `EXP/Resources/{BasicZombie,FastZombie}.prefab`
//! (`docs/map/modes.md` §7.3, §9; `docs/port/modes-zombies.md`).
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ZombiesFile {
    /// `_waves`, in order (wave 1 first).
    pub waves: Vec<Wave>,
    /// `_wavesBreakTime`, seconds between `CallNextWaveRemote` and the wave's first zombie.
    pub waves_break_time: f32,
    /// `_webSpawnTimeFactor` (every platform but mobile offline, so ours).
    pub web_spawn_time_factor: f32,
    /// `_spawningCenters`: world position (Bevy space) and `Radius`.
    pub spawning_centers: Vec<SpawningPoint>,
    /// `_zombieTypes`, in order.
    pub zombie_types: Vec<ZombieType>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Wave {
    pub time_between_spawnings: f32,
    pub length: f32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SpawningPoint {
    pub position: Vec3,
    pub radius: f32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ZombieType {
    /// The prefab (`Resources/<prefab>.prefab`).
    pub prefab: String,
    pub appearance_factor: f32,
    /// `vThirdPersonController.alwaysWalk`: walk speed instead of run speed.
    pub always_walk: bool,
    /// `BotController._skinIdsOptions`.
    pub skins: Vec<String>,
    /// `WeaponsController` starting weapons (`ItemID`).
    pub weapons: Vec<String>,
    /// `BotController` (`DEC/BotController.cs`).
    pub initial_sleep_time: f32,
    pub rotation_speed: f32,
    pub search_distance: f32,
    pub max_navigation_distance: f32,
    pub should_wander: bool,
    pub is_sprinting: bool,
    pub shooting_distance: f32,
    pub shooting_offset: f32,
}
