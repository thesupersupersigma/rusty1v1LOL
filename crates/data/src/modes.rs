//! `modes.ron`: the 85 `ModeInfo` entries of `ModesProperties.asset`, plus the
//! starting-weapon (`UsesLoadout`) rule. Map: `docs/map/modes.md` §1, §8.1.
//!
//! Sources: `ignored/re/modes/modes_decoded.csv` (every field, enum names, family)
//! cross-checked by datagen against `ignored/re/modes.csv`,
//! `ignored/re/player/mode_player_params.csv` and
//! `ignored/re/building/mode_building_params.csv`; all from
//! `EXP/Resources/ModesProperties.asset` (class `ignored/decompiled/1v1/ModeInfo.cs`).
//! Remote-config overrides (`ModeInfoOverrides`) are not applied: these are the asset defaults.
use crate::error::{ensure, ensure_finite};
use crate::DataError;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Unity int enum: known variants by name, anything else kept in `Unknown`.
macro_rules! int_enum {
    ($(#[$m:meta])* $name:ident { $($v:ident = $n:literal,)* }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name {
            $($v,)*
            /// Serialized value not in the original enum, preserved as-is.
            Unknown(i32),
        }
        impl From<i32> for $name {
            fn from(n: i32) -> Self {
                match n {
                    $($n => Self::$v,)*
                    n => Self::Unknown(n),
                }
            }
        }
    };
}

int_enum!(
    /// `ignored/decompiled/1v1/GameModeType.cs`.
    GameModeType { Standard = 0, BattleRoyale = 1, Clash = 2, LOLBall = 3, DogTags = 4, }
);
int_enum!(
    /// `ignored/decompiled/1v1/WinConditionType.cs`.
    WinConditionType { LastPlayersStanding = 0, ScoreBased = 1, Race = 2, Zombies = 3, Undefined = 99, }
);
int_enum!(
    /// `ignored/decompiled/1v1/SpawnPointsType.cs`: which child group of `Map` supplies spawns.
    SpawnPointsType { Single = 0, FFA = 1, Teams = 2, }
);
int_enum!(
    /// `ignored/decompiled/1v1/GameStartTransitionType.cs`.
    GameStartTransitionType { StartInstantly = 0, Countdown = 1, Clash = 2, }
);
int_enum!(
    /// `ignored/decompiled/1v1/MatchmakingType.cs`.
    MatchmakingType { Photon = 0, PhotonRanked = 1, UnityMatchmaker = 2, }
);
int_enum!(
    /// `ignored/decompiled/1v1/RankedGameType.cs` (field `ModeInfo.RankType`).
    RankedGameType { OneVsOne = 0, TwoVsTwo = 1, BoxOneVsOne = 2, }
);
int_enum!(
    /// `ignored/decompiled/1v1/RespawnGameType.cs` (field `ModeInfo.RespawnType`).
    RespawnGameType { Unlimited = 0, Elimination = 1, Custom = 2, }
);
int_enum!(
    /// `ignored/decompiled/1v1/GameModeAnalyticsType.cs`.
    GameModeAnalyticsType { Default = 0, BattleRoyal = 1, }
);

/// Whole `modes.ron`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModesFile {
    /// Respawn floor in seconds: the wait is `max(ModeInfo.RespawnDelay, this)`.
    /// `PlayersManager._minimumRespawnTime` (`ignored/decompiled/1v1/PlayersManager.cs:496`),
    /// read from `EXP/Scenes/Maps/NormalMap.unity` (2 in all 29 map scenes). `docs/map/modes.md` §1.2.
    pub min_respawn_time: f32,
    /// Seconds in `Starting` before a match begins, unless `ModeInfo.CustomGameStartDelay >= 0`:
    /// `GameManager._gameStartDelay` (`ignored/decompiled/1v1/Assets/Scripts/GameManager.cs:253,
    /// 830-833`), read from `EXP/Scenes/Maps/NormalMap.unity` (3; 1 in most other scenes).
    /// `docs/map/modes.md` §3.2.
    pub game_start_delay: f32,
    /// Seconds of the win/defeat transition before the result screen (`Ending` → `Ended` also waits
    /// `ModeInfo.DelayBeforeResultScreenDisplay`): `ResultScreenManager._transitionDurationInSeconds`
    /// (`ignored/decompiled/1v1/ResultScreenManager.cs:491-503`), NormalMap value 1.5.
    pub result_transition_duration: f32,
    /// Starting-weapon selection inputs; see [`ModesFile::starting_weapons`].
    pub loadout: LoadoutRule,
    /// `ModesProperties._modes`, in `ignored/re/modes.csv` row order (= asset order);
    /// `mode_name` is unique.
    pub modes: Vec<ModeInfo>,
}

/// The two weapon-id families and which one a mode starts with
/// (`WeaponsController.GetStartingWeapons`, `ignored/decompiled/1v1/WeaponsController.cs:875`;
/// `docs/map/README.md` §4, `docs/map/combat.md` starting weapons, `docs/map/modes.md` §8.1).
/// All ids are full weapon `Id`s (`lol.1v1.weapons.*`, column `Id` of `ignored/re/combat/weapons.csv`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoadoutRule {
    /// Remote flag `FirebaseEquipmentData.AreLoadoutsEnabled`; `ModeInfo.UsesLoadout` =
    /// `_usesLoadout && this`. Live value is remote-only; client code default with no remote
    /// data is `false`, which is what we ship (`brainstorm.md` §1.16, decided 2026-11-12): Practice
    /// gets the classic kit pickaxe + shotgun + AR + sniper. `true` gives pickaxe + 9mm + SCAR.
    pub loadouts_enabled: bool,
    /// `WeaponStatsDatabase._loadoutMeleeWeapon`: put in slot 0 when the loadout applies.
    pub loadout_melee_weapon: String,
    /// `WeaponStatsDatabase._defaultLoadout`: used when the account has no equipped weapons.
    pub default_loadout: Vec<String>,
    /// `WeaponStatsDatabase._startingWeapons`: the classic kit when no loadout and the mode's
    /// `StartingWeapons` is empty. (inferred): the null branch of
    /// `PUNPlayerLoadoutSlot.ToLoadoutSlotArray` was not decompiled (`docs/map/modes.md` §13.6).
    pub default_kit: Vec<String>,
}

/// One weighted scene of `ModeInfo._scenePool` (`GameModesInfo/ScenePool.cs`, weighted pick in
/// `PickRandomSceneFromPool`), in asset key order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScenePoolEntry {
    /// Scene name, e.g. `NormalMap`.
    pub scene: String,
    pub weight: i32,
    /// Whether the scene's `.unity` exists in the shipped install (Task 01 column
    /// `ScenesExistInInstall`, not a C# field).
    pub exists_in_install: bool,
}

/// One game mode. Source row: `ignored/re/modes/modes_decoded.csv`; class
/// `ignored/decompiled/1v1/ModeInfo.cs`. Each field doc names the C# field it mirrors
/// (snake_case of it); meanings per `docs/map/modes.md` §1.2. Times are seconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModeInfo {
    /// `ModeName` (unique key).
    pub mode_name: String,
    /// Task 01 family label (`modes_decoded.csv` `Family`, `docs/map/modes.md` §2); not a C# field.
    pub family: String,
    /// `GameModeType`.
    pub game_mode_type: GameModeType,
    /// `WinConditionType`.
    pub win_condition_type: WinConditionType,
    /// `_scenePool` (`ScenePool` = `SerializableDictionary<string,int>`).
    pub scene_pool: Vec<ScenePoolEntry>,
    /// `IsOffline`.
    pub is_offline: bool,
    /// `IsCustomGame`.
    pub is_custom_game: bool,
    /// `IsSpecialPartyMode`.
    pub is_special_party_mode: bool,
    /// `ScoreIcon`: the sprite's name in the export, `None` for `{fileID: 0}` (from `ignored/re/modes.csv`).
    pub score_icon: Option<String>,
    /// `SubModes[].ModeName` (icon/localized name omitted: UI only).
    pub sub_modes: Vec<String>,
    /// `MinPlayers` (byte).
    pub min_players: u8,
    /// `MaxPlayers` (byte).
    pub max_players: u8,
    /// `SpawnPointsType`.
    pub spawn_points_type: SpawnPointsType,
    /// `UsesDynamicSpawnPoints`.
    pub uses_dynamic_spawn_points: bool,
    /// `DynamicSpawnPointCount`.
    pub dynamic_spawn_point_count: i32,
    /// `DoPlayersStartInDiveState`.
    pub do_players_start_in_dive_state: bool,
    /// `CanPlayersMoveWhileWaiting`.
    pub can_players_move_while_waiting: bool,
    /// `GameStartTransitionType`.
    pub game_start_transition_type: GameStartTransitionType,
    /// `CustomGameStartDelay`; -1 = use the scene's `GameManager._gameStartDelay`.
    pub custom_game_start_delay: f32,
    /// `StartingHealth`.
    pub starting_health: i32,
    /// `StartingArmor`.
    pub starting_armor: i32,
    /// `StartingBotHealth`.
    pub starting_bot_health: i32,
    /// `StartingBotArmor`.
    pub starting_bot_armor: i32,
    /// `Siphon`: hp healed to the killer on a kill.
    pub siphon: i32,
    /// `IsFallDamageEnabled`.
    pub is_fall_damage_enabled: bool,
    /// `MaxWeaponSlots`.
    pub max_weapon_slots: i32,
    /// `_usesLoadout` (serialized flag only; effective value also needs
    /// [`LoadoutRule::loadouts_enabled`]).
    pub uses_loadout: bool,
    /// `StartingWeapons`: weapon `Id`s (`lol.1v1.weapons.*`).
    pub starting_weapons: Vec<String>,
    /// `IsWeaponAmmoUnlimited`.
    pub is_weapon_ammo_unlimited: bool,
    /// `StartingWeaponAmmoPercentage` (0..100).
    pub starting_weapon_ammo_percentage: f32,
    /// `IsWeaponHotbarAdjustable`.
    pub is_weapon_hotbar_adjustable: bool,
    /// `DoWeaponsDropOnDeath`.
    pub do_weapons_drop_on_death: bool,
    /// `DoWeaponsDropFromBoxes`.
    pub do_weapons_drop_from_boxes: bool,
    /// `DoPowerCoresDrop`.
    pub do_power_cores_drop: bool,
    /// `DoAmmoAndMaterialsDropOnDeath`.
    pub do_ammo_and_materials_drop_on_death: bool,
    /// `MaxPowerCoreDropsOnDeath`.
    pub max_power_core_drops_on_death: i32,
    /// `AllowSniper`.
    pub allow_sniper: bool,
    /// `CanDropWeapons`.
    pub can_drop_weapons: bool,
    /// `DelayUntilAutoshootIsAvailable` (C# double).
    pub delay_until_autoshoot_is_available: f32,
    /// `DelayUntilAmmoIsConsumed` (C# double).
    pub delay_until_ammo_is_consumed: f32,
    /// `AbilityCooldownMultiplier`.
    pub ability_cooldown_multiplier: f32,
    /// `UltimateChargeRate`.
    pub ultimate_charge_rate: f32,
    /// `IsBuildingAmmoUnlimited`.
    pub is_building_ammo_unlimited: bool,
    /// `StartingBuildingMaterialAmount`.
    pub starting_building_material_amount: i32,
    /// `DefaultBuildingMaterialsPerBuilding`.
    pub default_building_materials_per_building: i32,
    /// `BuildsDisabled`.
    pub builds_disabled: bool,
    /// `IsMinimapVisible`.
    pub is_minimap_visible: bool,
    /// `UsesSoundDirectionalIndicators`.
    pub uses_sound_directional_indicators: bool,
    /// `CanSeePlayerList`.
    pub can_see_player_list: bool,
    /// `ShouldShowZoneWarnings`.
    pub should_show_zone_warnings: bool,
    /// `HasFinalShowdown`.
    pub has_final_showdown: bool,
    /// `ShowDeathCam`.
    pub show_death_cam: bool,
    /// `UseSoloMatchResultScreen`.
    pub use_solo_match_result_screen: bool,
    /// `ShowDefeatAnimationUponLoss`.
    pub show_defeat_animation_upon_loss: bool,
    /// `DelayBeforeResultScreenDisplay`.
    pub delay_before_result_screen_display: f32,
    /// `ShowTeammateHud`.
    pub show_teammate_hud: bool,
    /// `ShowRoundAnimation`.
    pub show_round_animation: bool,
    /// `MatchmakingType`.
    pub matchmaking_type: MatchmakingType,
    /// `IsCompetitive`.
    pub is_competitive: bool,
    /// `MaxWaitTimeUntilAutostart`.
    pub max_wait_time_until_autostart: f32,
    /// `MaxWaitTimeBeforeHardIncrease`.
    pub max_wait_time_before_hard_increase: i32,
    /// `HardIncreaseFactor`.
    pub hard_increase_factor: i32,
    /// `InitialRange`.
    pub initial_range: i32,
    /// `RangeIncreaseTime`.
    pub range_increase_time: i32,
    /// `RangeIncreaseFactorDefault`.
    pub range_increase_factor_default: f32,
    /// `LowPopulationDefault`.
    pub low_population_default: i32,
    /// `ShouldUpdateRank`.
    pub should_update_rank: bool,
    /// `RankType`.
    pub rank_type: RankedGameType,
    /// `MaxPlayersForParty`.
    pub max_players_for_party: i32,
    /// `MaxPlayersPerTeam`.
    pub max_players_per_team: i32,
    /// `ShouldGainTrophiesForKills`.
    pub should_gain_trophies_for_kills: bool,
    /// `IsTeams`.
    pub is_teams: bool,
    /// `ShouldShowTeammatesOnEndScreen`.
    pub should_show_teammates_on_end_screen: bool,
    /// `NumberOfTeams`.
    pub number_of_teams: i32,
    /// `IsNumberOfTeamsConstant`.
    pub is_number_of_teams_constant: bool,
    /// `ResetPlayersPerTeam`.
    pub reset_players_per_team: i32,
    /// `ExitSpectateIfTeamDead`.
    pub exit_spectate_if_team_dead: bool,
    /// `CanSelectTeamsInMode`.
    pub can_select_teams_in_mode: bool,
    /// `CanTimeOut`.
    pub can_time_out: bool,
    /// `GameLength`.
    pub game_length: i32,
    /// `DoesGameEndOnTimeOut`.
    pub does_game_end_on_time_out: bool,
    /// `DoesTimeEndWithCountdown`.
    pub does_time_end_with_countdown: bool,
    /// `IsScoreBased`.
    pub is_score_based: bool,
    /// `ShouldRaiseScoreOnDeath`.
    pub should_raise_score_on_death: bool,
    /// `HasTargetScore`.
    pub has_target_score: bool,
    /// `ScoreToWin`.
    pub score_to_win: i32,
    /// `SpectateAfterPressingContinue`.
    pub spectate_after_pressing_continue: bool,
    /// `HasSpectate`.
    pub has_spectate: bool,
    /// `IsBoxMode`.
    pub is_box_mode: bool,
    /// `IsZoneMode`.
    pub is_zone_mode: bool,
    /// `ZoneTimeToShrink`; -1 = scene value.
    pub zone_time_to_shrink: f32,
    /// `ZoneStartCloseTime`; -1 = scene value.
    pub zone_start_close_time: f32,
    /// `IsParkourMode`.
    pub is_parkour_mode: bool,
    /// `IsZombiesMode`.
    pub is_zombies_mode: bool,
    /// `ArePlayerColorsStatic`.
    pub are_player_colors_static: bool,
    /// `IsPlayerCustomColor`.
    pub is_player_custom_color: bool,
    /// `IsBRBotsMode`.
    pub is_br_bots_mode: bool,
    /// `RespawnOnDeath`.
    pub respawn_on_death: bool,
    /// `RespawnDelay`; the real wait is at least [`ModesFile::min_respawn_time`].
    pub respawn_delay: i32,
    /// `RespawnType`.
    pub respawn_type: RespawnGameType,
    /// `RespawnStartingArmor`.
    pub respawn_starting_armor: i32,
    /// `ImmunityTime`: spawn immunity.
    pub immunity_time: f32,
    /// `ShowImmunityBubble`.
    pub show_immunity_bubble: bool,
    /// `HasDownedState`.
    pub has_downed_state: bool,
    /// `GameModeAnalyticsType`.
    pub game_mode_analytics_type: GameModeAnalyticsType,
    /// `ChallengeID`; `None` when empty.
    pub challenge_id: Option<String>,
}

impl ModesFile {
    pub fn mode(&self, name: &str) -> Option<&ModeInfo> {
        self.modes.iter().find(|m| m.mode_name == name)
    }

    /// Weapon ids a player without an equipped account loadout spawns with in `mode`
    /// (`WeaponsController.GetStartingWeapons`; equipped weapons, when present, replace
    /// `default_loadout`).
    pub fn starting_weapons<'a>(&'a self, mode: &'a ModeInfo) -> Vec<&'a str> {
        let l = &self.loadout;
        if mode.uses_loadout && l.loadouts_enabled && !mode.do_weapons_drop_from_boxes {
            std::iter::once(&l.loadout_melee_weapon)
                .chain(&l.default_loadout)
                .map(String::as_str)
                .collect()
        } else if !mode.starting_weapons.is_empty() {
            mode.starting_weapons.iter().map(String::as_str).collect()
        } else {
            l.default_kit.iter().map(String::as_str).collect() // (inferred)
        }
    }

    pub fn validate(&self) -> Result<(), DataError> {
        ensure_finite(self.min_respawn_time, || "modes.min_respawn_time".into())?;
        ensure(self.min_respawn_time >= 0.0, || {
            "modes.min_respawn_time < 0".into()
        })?;
        for (v, what) in [
            (self.game_start_delay, "game_start_delay"),
            (
                self.result_transition_duration,
                "result_transition_duration",
            ),
        ] {
            ensure(v.is_finite() && v >= 0.0, || format!("modes.{what} {v}"))?;
        }
        let l = &self.loadout;
        ensure(!l.loadout_melee_weapon.is_empty(), || {
            "modes.loadout.loadout_melee_weapon is empty".into()
        })?;
        for id in l.default_loadout.iter().chain(&l.default_kit) {
            ensure(!id.is_empty(), || "modes.loadout: empty weapon id".into())?;
        }

        let names: HashSet<&str> = self.modes.iter().map(|m| m.mode_name.as_str()).collect();
        ensure(names.len() == self.modes.len(), || {
            "modes: duplicate mode_name".into()
        })?;
        for m in &self.modes {
            let n = &m.mode_name;
            ensure(!n.is_empty(), || "modes: empty mode_name".into())?;
            // `true`: -1 is allowed and means "use the scene value".
            for (what, v, sentinel) in [
                ("custom_game_start_delay", m.custom_game_start_delay, true),
                ("zone_time_to_shrink", m.zone_time_to_shrink, true),
                ("zone_start_close_time", m.zone_start_close_time, true),
                (
                    "starting_weapon_ammo_percentage",
                    m.starting_weapon_ammo_percentage,
                    false,
                ),
                (
                    "delay_until_autoshoot_is_available",
                    m.delay_until_autoshoot_is_available,
                    false,
                ),
                (
                    "delay_until_ammo_is_consumed",
                    m.delay_until_ammo_is_consumed,
                    false,
                ),
                (
                    "ability_cooldown_multiplier",
                    m.ability_cooldown_multiplier,
                    false,
                ),
                ("ultimate_charge_rate", m.ultimate_charge_rate, false),
                (
                    "delay_before_result_screen_display",
                    m.delay_before_result_screen_display,
                    false,
                ),
                (
                    "max_wait_time_until_autostart",
                    m.max_wait_time_until_autostart,
                    false,
                ),
                (
                    "range_increase_factor_default",
                    m.range_increase_factor_default,
                    false,
                ),
                ("immunity_time", m.immunity_time, false),
            ] {
                ensure_finite(v, || format!("mode {n}: {what}"))?;
                ensure(v >= 0.0 || (sentinel && v == -1.0), || {
                    format!("mode {n}: {what} = {v} is negative")
                })?;
            }
            for (what, v) in [
                ("dynamic_spawn_point_count", m.dynamic_spawn_point_count),
                ("starting_armor", m.starting_armor),
                ("starting_bot_armor", m.starting_bot_armor),
                ("siphon", m.siphon),
                (
                    "max_power_core_drops_on_death",
                    m.max_power_core_drops_on_death,
                ),
                (
                    "starting_building_material_amount",
                    m.starting_building_material_amount,
                ),
                (
                    "default_building_materials_per_building",
                    m.default_building_materials_per_building,
                ),
                ("max_players_for_party", m.max_players_for_party),
                ("number_of_teams", m.number_of_teams),
                ("reset_players_per_team", m.reset_players_per_team),
                ("respawn_delay", m.respawn_delay),
                ("respawn_starting_armor", m.respawn_starting_armor),
            ] {
                ensure(v >= 0, || format!("mode {n}: {what} = {v} is negative"))?;
            }
            for (what, v) in [
                ("starting_health", m.starting_health),
                ("starting_bot_health", m.starting_bot_health),
                ("max_weapon_slots", m.max_weapon_slots),
                ("max_players_per_team", m.max_players_per_team),
                ("game_length", m.game_length),
                ("score_to_win", m.score_to_win),
            ] {
                ensure(v > 0, || format!("mode {n}: {what} = {v} must be > 0"))?;
            }
            ensure(m.starting_weapon_ammo_percentage <= 100.0, || {
                format!("mode {n}: starting_weapon_ammo_percentage > 100")
            })?;
            ensure(1 <= m.min_players && m.min_players <= m.max_players, || {
                format!(
                    "mode {n}: players {}..{} is not 1 <= min <= max",
                    m.min_players, m.max_players
                )
            })?;
            ensure(!m.scene_pool.is_empty(), || {
                format!("mode {n}: empty scene_pool")
            })?;
            let mut scenes = HashSet::new();
            for s in &m.scene_pool {
                ensure(!s.scene.is_empty() && s.weight > 0, || {
                    format!("mode {n}: bad scene_pool entry {s:?}")
                })?;
                ensure(scenes.insert(&s.scene), || {
                    format!("mode {n}: scene {} twice in scene_pool", s.scene)
                })?;
            }
            for s in &m.sub_modes {
                ensure(names.contains(s.as_str()), || {
                    format!("mode {n}: sub_mode {s:?} is not a mode")
                })?;
            }
            ensure(m.starting_weapons.iter().all(|w| !w.is_empty()), || {
                format!("mode {n}: empty starting weapon id")
            })?;
            let start = self.starting_weapons(m).len();
            ensure(start as i32 <= m.max_weapon_slots, || {
                format!(
                    "mode {n}: {start} starting weapons exceed {} slots",
                    m.max_weapon_slots
                )
            })?;
        }
        Ok(())
    }
}
