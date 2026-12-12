//! Golden values for `data/original/modes.ron` (Task 01 numbers from `docs/map/*`).
use rusty1v1_data::io;
use rusty1v1_data::modes::*;
use std::path::Path;

const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/original/modes.ron");

fn load() -> (String, ModesFile) {
    let text = std::fs::read_to_string(PATH).expect("read modes.ron");
    let file: ModesFile = io::from_ron(&text, Path::new(PATH)).expect("parse modes.ron");
    file.validate().expect("modes.ron validates");
    (text, file)
}

fn count(f: &ModesFile, p: impl Fn(&ModeInfo) -> bool) -> usize {
    f.modes.iter().filter(|m| p(m)).count()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn round_trip_is_byte_identical() {
    let (text, file) = load();
    assert_eq!(io::to_ron(&file).unwrap(), text);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn aggregate_counts() {
    let (_, f) = load();
    assert_eq!(f.modes.len(), 85); // docs/map/modes.md §0
    assert_eq!(count(&f, |m| m.is_offline), 11); // docs/map/README.md §7
                                                 // docs/map/README.md §7: immunity 1/2/3/5 s in 10/51/4/20 modes
    for (s, n) in [(1.0, 10), (2.0, 51), (3.0, 4), (5.0, 20)] {
        assert_eq!(count(&f, |m| m.immunity_time == s), n, "immunity {s}");
    }
    // docs/map/README.md §7 / modes.md §1.1: matchmaking 22 Photon / 52 PhotonRanked / 11 UnityMatchmaker
    assert_eq!(
        count(&f, |m| m.matchmaking_type == MatchmakingType::Photon),
        22
    );
    assert_eq!(
        count(&f, |m| m.matchmaking_type == MatchmakingType::PhotonRanked),
        52
    );
    assert_eq!(
        count(&f, |m| m.matchmaking_type
            == MatchmakingType::UnityMatchmaker),
        11
    );
    assert_eq!(count(&f, |m| m.is_fall_damage_enabled), 65); // docs/map/README.md §7
    assert_eq!(count(&f, |m| m.max_weapon_slots == 4), 63); // docs/map/README.md §7
    assert_eq!(count(&f, |m| m.max_weapon_slots == 6), 22); // docs/map/README.md §7
    assert_eq!(count(&f, |m| m.builds_disabled), 9); // docs/map/README.md §7
    assert_eq!(count(&f, |m| m.uses_loadout), 73); // docs/map/player.md §6.1 (UsesLoadout in 73 of 85)
                                                   // no enum value fell outside the decompiled enums (docs/map/modes.md §1.1)
    assert!(!f
        .modes
        .iter()
        .any(|m| format!("{m:?}").contains("Unknown(")));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn practice() {
    let (_, f) = load();
    let p = f.mode("Practice").expect("Practice mode");
    // docs/map/modes.md §8.1
    assert!(p.is_offline);
    assert_eq!((p.min_players, p.max_players), (1, 1));
    assert_eq!(p.game_mode_type, GameModeType::Standard);
    assert_eq!(p.win_condition_type, WinConditionType::Undefined);
    assert_eq!(p.spawn_points_type, SpawnPointsType::Single);
    assert_eq!((p.starting_health, p.starting_armor), (100, 100));
    assert!(!p.is_fall_damage_enabled);
    assert_eq!(p.immunity_time, 2.0);
    assert!(p.is_weapon_ammo_unlimited);
    assert!(p.is_building_ammo_unlimited);
    assert!(!p.builds_disabled);
    assert!(p.allow_sniper);
    assert_eq!(p.max_weapon_slots, 4);
    assert!(!p.can_time_out);
    assert_eq!(p.game_length, 14400);
    assert!(p
        .scene_pool
        .iter()
        .any(|s| s.scene == "NormalMap" && s.exists_in_install));
    // docs/map/modes.md §8.1 + §1.2 Respawn: delay 0 raised to the 2 s floor, Unlimited
    assert!(p.respawn_on_death);
    assert_eq!(p.respawn_type, RespawnGameType::Unlimited);
    assert_eq!(f.min_respawn_time, 2.0);
    // GameManager._gameStartDelay and ResultScreenManager._transitionDurationInSeconds (NormalMap).
    assert_eq!(
        (f.game_start_delay, f.result_transition_duration),
        (3.0, 1.5)
    );
    assert_eq!((p.respawn_delay as f32).max(f.min_respawn_time), 2.0);
    // brainstorm.md §1.16 (decided 2026-11-12): loadouts_enabled = false, so Practice starts with the
    // classic kit (docs/map/combat.md §3.2 starting weapons; fallback (inferred), modes.md §13.6)
    assert!(p.uses_loadout);
    assert!(!f.loadout.loadouts_enabled);
    assert_eq!(
        f.starting_weapons(p),
        [
            "lol.1v1.weapons.melee.defaultpickaxe",
            "lol.1v1.weapons.shotgun.default",
            "lol.1v1.weapons.ar.default",
            "lol.1v1.weapons.sniper.default"
        ]
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn loadout_on_gives_9mm_and_scar() {
    let (_, mut f) = load();
    // docs/map/README.md §4 / modes.md §8.1: `_usesLoadout`, default loadout 9mm + SCAR + loadout pickaxe
    f.loadout.loadouts_enabled = true;
    let p = f.mode("Practice").unwrap();
    assert_eq!(
        f.starting_weapons(p),
        [
            "lol.1v1.weapons.melee.defaultpickaxe_loadout",
            "lol.1v1.weapons.9mmpistol",
            "lol.1v1.weapons.scar"
        ]
    );
    // docs/map/modes.md §1.2: GrandBattleRoyale has no loadout and starts with defaultpickaxe_br
    let g = f.mode("GrandBattleRoyale").unwrap();
    assert_eq!(
        f.starting_weapons(g),
        ["lol.1v1.weapons.melee.defaultpickaxe_br"]
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn validate_rejects_mistakes() {
    let (_, f) = load();
    let mut bad = f.clone();
    bad.modes[1].mode_name = bad.modes[0].mode_name.clone();
    assert!(bad.validate().is_err(), "duplicate name");
    let mut bad = f.clone();
    bad.modes[0].sub_modes.push("NoSuchMode".into());
    assert!(bad.validate().is_err(), "dangling sub_mode");
    let mut bad = f.clone();
    bad.modes[0].immunity_time = f32::NAN;
    assert!(bad.validate().is_err(), "NaN");
    let mut bad = f;
    bad.modes[0].min_players = 9;
    assert!(bad.validate().is_err(), "min > max");
}
