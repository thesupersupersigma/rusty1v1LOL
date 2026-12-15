//! modes.ron from `re/modes/modes_decoded.csv` (all fields) in `re/modes.csv` row order,
//! cross-checked against `re/modes.csv`, `re/player/mode_player_params.csv` and
//! `re/building/mode_building_params.csv`; loadout rule from `WeaponStatsDatabase.asset`,
//! respawn floor from `NormalMap.unity`. See `docs/map/modes.md`.
use crate::util::{read_csv, ron, Row, Table};
use crate::{Output, Res};
use rusty1v1_data::files;
use rusty1v1_data::modes::*;
use std::collections::{HashMap, HashSet};
use std::fmt::Debug;
use std::path::Path;

pub fn generate(re: &Path) -> Res<Vec<Output>> {
    let raw = read_csv(&re.join("modes.csv"))?;
    let dec = read_csv(&re.join("modes/modes_decoded.csv"))?;
    let by_name: HashMap<&str, &Row> = dec
        .rows
        .iter()
        .map(|r| Ok((r.str("ModeName")?, r)))
        .collect::<Res<_>>()?;
    if by_name.len() != dec.rows.len() || raw.rows.len() != dec.rows.len() {
        return Err(format!(
            "modes: {} raw rows, {} decoded rows, {} unique names",
            raw.rows.len(),
            dec.rows.len(),
            by_name.len()
        )
        .into());
    }
    // modes.csv flattened the YAML lists SubModes/StartingWeapons to "[]"; the decoded file has them.
    cross_check(&raw, "ModeName", &by_name, &["SubModes", "StartingWeapons"])?;
    cross_check(
        &read_csv(&re.join("player/mode_player_params.csv"))?,
        "ModeName",
        &by_name,
        &["source"],
    )?;
    cross_check(
        &read_csv(&re.join("building/mode_building_params.csv"))?,
        "mode",
        &by_name,
        &["source"],
    )?;

    let weapon_ids: HashSet<String> = read_csv(&re.join("combat/weapons.csv"))?
        .rows
        .iter()
        .map(|r| r.str("Id").map(str::to_owned))
        .collect::<Res<_>>()?;

    // Original YAML lives next to re/: <re>/../ripped/unity/<export>/ExportedProject/Assets.
    let assets =
        re.join("../ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets");
    let db = read_text(&assets.join("Resources/WeaponStatsDatabase.asset"))?;
    let loadout = LoadoutRule {
        loadouts_enabled: false, // decided: brainstorm.md §1.16 (classic kit)
        loadout_melee_weapon: yaml_scalar(&db, "_loadoutMeleeWeapon")?,
        default_loadout: yaml_list(&db, "_defaultLoadout")?,
        default_kit: yaml_list(&db, "_startingWeapons")?,
    };
    let scene = read_text(&assets.join("Scenes/Maps/NormalMap.unity"))?;
    let min_respawn_time: f32 = yaml_scalar(&scene, "_minimumRespawnTime")?.parse()?;
    let game_start_delay: f32 = yaml_scalar(&scene, "_gameStartDelay")?.parse()?;
    let result_transition_duration: f32 =
        yaml_scalar(&scene, "_transitionDurationInSeconds")?.parse()?;

    let sprites = crate::progression::sprite_names(&crate::util::export(re))?;
    let mut modes = Vec::new();
    for r in &raw.rows {
        let d = by_name[r.str("ModeName")?];
        let m = mode(d, r, &sprites)?;
        for w in m
            .starting_weapons
            .iter()
            .chain([&loadout.loadout_melee_weapon])
            .chain(&loadout.default_loadout)
            .chain(&loadout.default_kit)
        {
            if !weapon_ids.contains(w) {
                return Err(format!(
                    "mode {}: weapon {w:?} is not an Id in combat/weapons.csv",
                    m.mode_name
                )
                .into());
            }
        }
        modes.push(m);
    }
    let file = ModesFile {
        min_respawn_time,
        game_start_delay,
        result_transition_duration,
        loadout,
        modes,
    };
    file.validate()?;
    Ok(vec![Output {
        rel: files::MODES,
        text: ron(&file)?,
    }])
}

/// `d` = modes_decoded.csv row, `r` = the same mode's modes.csv row (only `ScoreIcon` lives there).
fn mode(d: &Row, r: &Row, sprites: &HashMap<String, String>) -> Res<ModeInfo> {
    let pools: Vec<&str> = list(d.str("ScenePool")?);
    let exists: Vec<&str> = list(d.str("ScenesExistInInstall")?);
    if pools.len() != exists.len() {
        return Err(format!(
            "{}:{}: ScenePool/ScenesExistInInstall length mismatch",
            dec_name(d),
            d.line
        )
        .into());
    }
    let scene_pool = pools
        .iter()
        .zip(&exists)
        .map(|(p, e)| {
            let (scene, w) = p
                .split_once(':')
                .ok_or_else(|| format!("bad ScenePool entry {p:?}"))?;
            let ok = match e.strip_prefix(scene) {
                Some("=yes") => true,
                Some("=NO") => false,
                _ => {
                    return Err(
                        format!("ScenesExistInInstall {e:?} does not match {scene:?}").into(),
                    )
                }
            };
            Ok(ScenePoolEntry {
                scene: scene.to_owned(),
                weight: w.parse()?,
                exists_in_install: ok,
            })
        })
        .collect::<Res<_>>()?;
    let icon = r.str("ScoreIcon")?;
    let score_icon = match icon {
        "{fileID: 0}" => None,
        _ => Some(
            icon.split("guid: ")
                .nth(1)
                .and_then(|s| sprites.get(s.split(',').next()?))
                .ok_or_else(|| format!("bad ScoreIcon {icon:?}"))?
                .clone(),
        ),
    };
    let owned = |c: &str| -> Res<Vec<String>> {
        Ok(list(d.str(c)?).into_iter().map(str::to_owned).collect())
    };
    let b = |c: &str| d.bool(c);
    Ok(ModeInfo {
        mode_name: d.str("ModeName")?.to_owned(),
        family: d.str("Family")?.to_owned(),
        game_mode_type: named(d, "GameModeType", "GameModeType_name")?,
        win_condition_type: named(d, "WinConditionType", "WinConditionType_name")?,
        scene_pool,
        is_offline: b("IsOffline")?,
        is_custom_game: b("IsCustomGame")?,
        is_special_party_mode: b("IsSpecialPartyMode")?,
        score_icon,
        sub_modes: owned("SubModes")?,
        min_players: d.parse("MinPlayers")?,
        max_players: d.parse("MaxPlayers")?,
        spawn_points_type: named(d, "SpawnPointsType", "SpawnPointsType_name")?,
        uses_dynamic_spawn_points: b("UsesDynamicSpawnPoints")?,
        dynamic_spawn_point_count: d.i32("DynamicSpawnPointCount")?,
        do_players_start_in_dive_state: b("DoPlayersStartInDiveState")?,
        can_players_move_while_waiting: b("CanPlayersMoveWhileWaiting")?,
        game_start_transition_type: named(
            d,
            "GameStartTransitionType",
            "GameStartTransitionType_name",
        )?,
        custom_game_start_delay: d.f32("CustomGameStartDelay")?,
        starting_health: d.i32("StartingHealth")?,
        starting_armor: d.i32("StartingArmor")?,
        starting_bot_health: d.i32("StartingBotHealth")?,
        starting_bot_armor: d.i32("StartingBotArmor")?,
        siphon: d.i32("Siphon")?,
        is_fall_damage_enabled: b("IsFallDamageEnabled")?,
        max_weapon_slots: d.i32("MaxWeaponSlots")?,
        uses_loadout: b("_usesLoadout")?,
        starting_weapons: owned("StartingWeapons")?,
        is_weapon_ammo_unlimited: b("IsWeaponAmmoUnlimited")?,
        starting_weapon_ammo_percentage: d.f32("StartingWeaponAmmoPercentage")?,
        is_weapon_hotbar_adjustable: b("IsWeaponHotbarAdjustable")?,
        do_weapons_drop_on_death: b("DoWeaponsDropOnDeath")?,
        do_weapons_drop_from_boxes: b("DoWeaponsDropFromBoxes")?,
        do_power_cores_drop: b("DoPowerCoresDrop")?,
        do_ammo_and_materials_drop_on_death: b("DoAmmoAndMaterialsDropOnDeath")?,
        max_power_core_drops_on_death: d.i32("MaxPowerCoreDropsOnDeath")?,
        allow_sniper: b("AllowSniper")?,
        can_drop_weapons: b("CanDropWeapons")?,
        delay_until_autoshoot_is_available: d.f32("DelayUntilAutoshootIsAvailable")?,
        delay_until_ammo_is_consumed: d.f32("DelayUntilAmmoIsConsumed")?,
        ability_cooldown_multiplier: d.f32("AbilityCooldownMultiplier")?,
        ultimate_charge_rate: d.f32("UltimateChargeRate")?,
        is_building_ammo_unlimited: b("IsBuildingAmmoUnlimited")?,
        starting_building_material_amount: d.i32("StartingBuildingMaterialAmount")?,
        default_building_materials_per_building: d.i32("DefaultBuildingMaterialsPerBuilding")?,
        builds_disabled: b("BuildsDisabled")?,
        is_minimap_visible: b("IsMinimapVisible")?,
        uses_sound_directional_indicators: b("UsesSoundDirectionalIndicators")?,
        can_see_player_list: b("CanSeePlayerList")?,
        should_show_zone_warnings: b("ShouldShowZoneWarnings")?,
        has_final_showdown: b("HasFinalShowdown")?,
        show_death_cam: b("ShowDeathCam")?,
        use_solo_match_result_screen: b("UseSoloMatchResultScreen")?,
        show_defeat_animation_upon_loss: b("ShowDefeatAnimationUponLoss")?,
        delay_before_result_screen_display: d.f32("DelayBeforeResultScreenDisplay")?,
        show_teammate_hud: b("ShowTeammateHud")?,
        show_round_animation: b("ShowRoundAnimation")?,
        matchmaking_type: named(d, "MatchmakingType", "MatchmakingType_name")?,
        is_competitive: b("IsCompetitive")?,
        max_wait_time_until_autostart: d.f32("MaxWaitTimeUntilAutostart")?,
        max_wait_time_before_hard_increase: d.i32("MaxWaitTimeBeforeHardIncrease")?,
        hard_increase_factor: d.i32("HardIncreaseFactor")?,
        initial_range: d.i32("InitialRange")?,
        range_increase_time: d.i32("RangeIncreaseTime")?,
        range_increase_factor_default: d.f32("RangeIncreaseFactorDefault")?,
        low_population_default: d.i32("LowPopulationDefault")?,
        should_update_rank: b("ShouldUpdateRank")?,
        rank_type: named(d, "RankType", "RankType_name")?,
        max_players_for_party: d.i32("MaxPlayersForParty")?,
        max_players_per_team: d.i32("MaxPlayersPerTeam")?,
        should_gain_trophies_for_kills: b("ShouldGainTrophiesForKills")?,
        is_teams: b("IsTeams")?,
        should_show_teammates_on_end_screen: b("ShouldShowTeammatesOnEndScreen")?,
        number_of_teams: d.i32("NumberOfTeams")?,
        is_number_of_teams_constant: b("IsNumberOfTeamsConstant")?,
        reset_players_per_team: d.i32("ResetPlayersPerTeam")?,
        exit_spectate_if_team_dead: b("ExitSpectateIfTeamDead")?,
        can_select_teams_in_mode: b("CanSelectTeamsInMode")?,
        can_time_out: b("CanTimeOut")?,
        game_length: d.i32("GameLength")?,
        does_game_end_on_time_out: b("DoesGameEndOnTimeOut")?,
        does_time_end_with_countdown: b("DoesTimeEndWithCountdown")?,
        is_score_based: b("IsScoreBased")?,
        should_raise_score_on_death: b("ShouldRaiseScoreOnDeath")?,
        has_target_score: b("HasTargetScore")?,
        score_to_win: d.i32("ScoreToWin")?,
        spectate_after_pressing_continue: b("SpectateAfterPressingContinue")?,
        has_spectate: b("HasSpectate")?,
        is_box_mode: b("IsBoxMode")?,
        is_zone_mode: b("IsZoneMode")?,
        zone_time_to_shrink: d.f32("ZoneTimeToShrink")?,
        zone_start_close_time: d.f32("ZoneStartCloseTime")?,
        is_parkour_mode: b("IsParkourMode")?,
        is_zombies_mode: b("IsZombiesMode")?,
        are_player_colors_static: b("ArePlayerColorsStatic")?,
        is_player_custom_color: b("IsPlayerCustomColor")?,
        is_br_bots_mode: b("IsBRBotsMode")?,
        respawn_on_death: b("RespawnOnDeath")?,
        respawn_delay: d.i32("RespawnDelay")?,
        respawn_type: named(d, "RespawnType", "RespawnType_name")?,
        respawn_starting_armor: d.i32("RespawnStartingArmor")?,
        immunity_time: d.f32("ImmunityTime")?,
        show_immunity_bubble: b("ShowImmunityBubble")?,
        has_downed_state: b("HasDownedState")?,
        game_mode_analytics_type: named(d, "GameModeAnalyticsType", "GameModeAnalyticsType_name")?,
        challenge_id: Some(d.str("ChallengeID")?.to_owned()).filter(|s| !s.is_empty()),
    })
}

fn dec_name(d: &Row) -> &str {
    d.str("ModeName").unwrap_or("?")
}

/// Enum from its int column; a known variant must match Task 01's decoded `_name` column.
fn named<E: From<i32> + Debug>(d: &Row, col: &str, name_col: &str) -> Res<E> {
    let v = E::from(d.i32(col)?);
    let dbg = format!("{v:?}");
    let name = d.str(name_col)?;
    if !dbg.starts_with("Unknown(") && dbg != name {
        return Err(format!(
            "mode {}: {col} decodes to {dbg} but {name_col} says {name:?}",
            dec_name(d)
        )
        .into());
    }
    Ok(v)
}

/// `a;b;c` -> `[a, b, c]`, empty cell -> `[]`.
fn list(s: &str) -> Vec<&str> {
    s.split(';').filter(|x| !x.is_empty()).collect()
}

/// Every column of `t` (except `key`/`skip`) must equal the decoded row of the same mode.
fn cross_check(t: &Table, key: &str, dec: &HashMap<&str, &Row>, skip: &[&str]) -> Res<()> {
    for r in &t.rows {
        let name = r.str(key)?;
        let d = dec.get(name).ok_or_else(|| {
            format!(
                "{}: mode {name:?} not in modes_decoded.csv",
                t.path.display()
            )
        })?;
        for c in t
            .headers
            .iter()
            .filter(|c| *c != key && !skip.contains(&c.as_str()))
        {
            // Columns only in the subset file (raw-only names like `_scenes`) are not compared.
            let Ok(want) = d.str(c) else { continue };
            if r.str(c)? != want {
                return Err(format!(
                    "{}:{}: {c} = {:?} but modes_decoded.csv has {want:?}",
                    t.path.display(),
                    r.line,
                    r.str(c)?
                )
                .into());
            }
        }
    }
    Ok(())
}

fn read_text(p: &Path) -> Res<String> {
    std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()).into())
}

/// The single `  key: value` line of a Unity YAML text.
fn yaml_scalar(text: &str, key: &str) -> Res<String> {
    let pre = format!("{key}: ");
    let mut hits = text
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix(pre.as_str()));
    match (hits.next(), hits.next()) {
        (Some(v), None) => Ok(v.trim().to_owned()),
        _ => Err(format!("YAML key {key:?} must occur exactly once").into()),
    }
}

/// The `- item` lines right after the single `key:` line of a Unity YAML text.
fn yaml_list(text: &str, key: &str) -> Res<Vec<String>> {
    let head = format!("{key}:");
    let mut lines = text.lines().skip_while(|l| l.trim() != head);
    lines
        .next()
        .ok_or_else(|| format!("YAML key {key:?} not found"))?;
    let items: Vec<String> = lines
        .map_while(|l| l.trim_start().strip_prefix("- "))
        .map(|s| s.trim().to_owned())
        .collect();
    if items.is_empty() {
        return Err(format!("YAML list {key:?} is empty").into());
    }
    Ok(items)
}
