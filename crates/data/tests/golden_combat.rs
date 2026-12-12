//! Golden values for weapons.ron / armor.ron / abilities.ron against the Task 01 maps.
use rusty1v1_data::combat::{AbilitiesFile, ArmorFile, AttackType, WeaponsFile};
use rusty1v1_data::io;
use serde::{de::DeserializeOwned, Serialize};
use std::path::Path;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/original/");

/// Loads a file and checks RON -> struct -> RON is byte-identical.
fn load<T: DeserializeOwned + Serialize>(name: &str) -> T {
    let path = format!("{DIR}{name}");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let value: T = io::from_ron(&text, Path::new(&path)).unwrap();
    assert!(
        io::to_ron(&value).unwrap() == text,
        "{name}: round trip is not byte-identical"
    );
    value
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn weapons() {
    let w: WeaponsFile = load("weapons.ron");
    w.validate().unwrap();
    // docs/map/combat.md §0: 97 WeaponBaseData assets.
    assert_eq!(w.weapons.len(), 97);

    // docs/map/combat.md §3.2 (WeaponStatsDatabase): classic kit, default loadout, loadout pickaxe.
    assert_eq!(
        w.starting_weapons,
        [
            "lol.1v1.weapons.melee.defaultpickaxe",
            "lol.1v1.weapons.shotgun.default",
            "lol.1v1.weapons.ar.default",
            "lol.1v1.weapons.sniper.default"
        ]
    );
    assert_eq!(
        w.default_loadout,
        ["lol.1v1.weapons.9mmpistol", "lol.1v1.weapons.scar"]
    );
    assert_eq!(
        w.loadout_melee_weapon,
        "lol.1v1.weapons.melee.defaultpickaxe_loadout"
    );

    // docs/map/README.md §7: both id families resolve, by id and by asset name.
    assert_eq!(
        w.by_asset("Default Assault Rifle").unwrap().id,
        "lol.1v1.weapons.ar.default"
    );
    assert_eq!(
        w.by_asset("Pump Shotgun").unwrap().id,
        "lol.1v1.weapons.pump_shotgun"
    );
    assert_eq!(w.by_id("lol.1v1.weapons.scar").unwrap().asset, "SCAR");

    // docs/map/building.md §11 / combat.md §8: Default Pickaxe (classic kit) 75 vs buildings, levelled Pickaxe 30.
    let pickaxe = w.by_id("lol.1v1.weapons.melee.defaultpickaxe").unwrap();
    assert_eq!(pickaxe.attack_type, AttackType::Melee);
    assert_eq!(pickaxe.levels[0].damage.damage_to_buildings, 75.0);
    assert_eq!(
        w.by_asset("Pickaxe").unwrap().levels[0]
            .damage
            .damage_to_buildings,
        30.0
    );
    // docs/map/combat.md §3.1: Default Pickaxe deals 10 % of (max HP + max armour) to players.
    assert!(pickaxe.damage_scales_with_player_hp);
    assert_eq!(pickaxe.levels[0].damage.damage_to_players, 10.0);

    // docs/map/building.md §11 / combat.md §8: Default Sniper 1000 vs buildings, 125 dmg, x2 head, 1 round, reload 3 s.
    let sniper = w.by_id("lol.1v1.weapons.sniper.default").unwrap();
    assert_eq!(sniper.asset, "Default Sniper");
    let l = &sniper.levels[0];
    assert_eq!(l.damage.damage_to_buildings, 1000.0);
    assert_eq!(l.damage.damage_to_players, 125.0);
    assert_eq!(l.damage.headshot_multiplier, 2.0);
    assert_eq!((l.ammo.magazine_size, l.ammo.reload_time), (1, 3.0));

    // docs/map/combat.md §8: Default AR 30 dmg, x2 head, 30 mag, reload 2.24, range 180, falloff 45->90.
    let ar = w.by_asset("Default Assault Rifle").unwrap();
    let l = &ar.levels[0];
    assert_eq!(
        (l.damage.damage_to_players, l.damage.headshot_multiplier),
        (30.0, 2.0)
    );
    assert_eq!(
        (l.ammo.magazine_size, l.ammo.reload_time, ar.range),
        (30, 2.24, 180.0)
    );
    assert_eq!(
        (l.damage.max_damage_distance, l.damage.min_damage_distance),
        (45.0, 90.0)
    );

    // docs/map/combat.md §8: Default Shotgun 10 pellets x 10, gradual reload 0.6 per shell, 5 mag.
    let sg = w.by_asset("Default Shotgun").unwrap();
    let l = &sg.levels[0];
    assert_eq!((sg.rounds_per_shot, l.damage.damage_to_players), (10, 10.0));
    assert!(l.ammo.is_reload_gradual);
    assert_eq!((l.ammo.reload_time, l.ammo.magazine_size), (0.6, 5));

    // docs/map/combat.md §0: 26 gacha weapons have 50 levels, the other 71 have one.
    assert_eq!(
        w.weapons.iter().filter(|w| w.levels.len() == 50).count(),
        26
    );
    assert_eq!(w.weapons.iter().filter(|w| w.levels.len() == 1).count(), 71);
    // docs/map/combat.md §3.1: SCAR 10 -> Lv50 83.5 (+15 % of level 1 per level); building damage flat 22.
    let scar = w.by_id("lol.1v1.weapons.scar").unwrap();
    assert_eq!(scar.levels[0].damage.damage_to_players, 10.0);
    assert!((scar.levels[49].damage.damage_to_players - 83.5).abs() < 1e-3);
    assert!(scar
        .levels
        .iter()
        .all(|l| l.damage.damage_to_buildings == 22.0));

    // docs/map/combat.md §3.1 (Hybrid): Silver Bullet zoomed: 80 RPM, x2 damage, 2 ammo per shot.
    let sb = w.by_asset("Silver Bullet").unwrap();
    let z = sb.zoomed_in_stats.as_ref().unwrap();
    assert_eq!(
        (
            z.rounds_per_minute,
            z.ammo.ammo_per_shot,
            sb.zoomed_in_damage_multiplier
        ),
        (80.0, 2, Some(2.0))
    );
}

/// The classic kit's `AnimationSettings` (`docs/port/character.md` §2 "The Practice weapons").
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn weapon_animation() {
    let f: WeaponsFile = load("weapons.ron");
    let a = |id: &str| {
        let w = &f.by_id(id).unwrap().animation;
        let t = [
            &w.idle_trigger,
            &w.aiming_trigger,
            &w.reload_trigger,
            &w.shoot_trigger,
        ];
        (w.moveset_id, w.shoot_animation_type, t.map(String::as_str))
    };
    assert_eq!(
        a("lol.1v1.weapons.melee.defaultpickaxe"),
        (0, 0, ["IdlePickaxe", "", "", "PickaxeHitTrigger"])
    );
    let shotgun = ["IdleShotgun", "AimingShotgun", "ReloadShotgun", "Shoot"];
    assert_eq!(a("lol.1v1.weapons.shotgun.default"), (1, 2, shotgun));
    assert_eq!(
        a("lol.1v1.weapons.ar.default"),
        (1, 1, ["IdleRifle", "AimingRifle", "ReloadRifle", "Shoot"])
    );
    assert_eq!(a("lol.1v1.weapons.sniper.default"), (1, 1, shotgun));
    assert_eq!(
        a("lol.1v1.weapons.9mmpistol"),
        (
            1,
            2,
            ["IdlePistol", "AimingPistol", "ReloadPistol", "Shoot"]
        )
    );
}

/// `PlayerIK` (docs/port/character.md "Aim IK"): the guns of the classic kit turn the right upper arm
/// and hand to the aim and put the left hand on their grip; the pickaxe does neither. None of them
/// sets a state rotation, so the models keep the rotation of their prefab.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn weapon_ik_flags() {
    let f: WeaponsFile = load("weapons.ron");
    for id in [
        "lol.1v1.weapons.shotgun.default",
        "lol.1v1.weapons.ar.default",
        "lol.1v1.weapons.sniper.default",
        "lol.1v1.weapons.9mmpistol",
        "lol.1v1.weapons.scar",
    ] {
        let w = &f.by_id(id).unwrap().animation;
        assert!(
            w.align_right_hand_to_aim
                && w.align_right_upper_arm_to_aim
                && w.use_ik_on_aiming
                && !w.disable_ik_on_shot,
            "{id}"
        );
        assert_eq!(
            [w.idle_rotation, w.aiming_rotation, w.reload_rotation],
            [[0.0; 3]; 3],
            "{id}"
        );
    }
    let pickaxe = &f
        .by_id("lol.1v1.weapons.melee.defaultpickaxe")
        .unwrap()
        .animation;
    assert!(!pickaxe.align_right_hand_to_aim && !pickaxe.align_right_upper_arm_to_aim);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn validate_rejects_mistakes() {
    let w: WeaponsFile = load("weapons.ron");
    let mut bad = w.clone();
    bad.default_loadout.push("lol.1v1.weapons.nope".into());
    assert!(bad.validate().is_err(), "dangling loadout id");
    let mut bad = w.clone();
    bad.weapons[1].id = bad.weapons[0].id.clone();
    assert!(bad.validate().is_err(), "duplicate id");
    let mut bad = w;
    bad.weapons[0].levels[0].damage.damage_to_players = f32::NAN;
    assert!(bad.validate().is_err(), "NaN damage");
    let mut a: ArmorFile = load("armor.ron");
    a.armors[0].levels[1].health_bonus = 0;
    assert!(a.validate().is_err(), "bonus lower than previous level");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn armor() {
    let a: ArmorFile = load("armor.ron");
    a.validate().unwrap();
    // docs/map/combat.md §0 / §3.5: 10 armors, 50 levels each.
    assert_eq!(a.armors.len(), 10);
    assert!(a.armors.iter().all(|a| a.levels.len() == 50));

    let range = |lvl: usize, f: fn(&rusty1v1_data::combat::ArmorLevel) -> i32| {
        let v: Vec<i32> = a.armors.iter().map(|a| f(&a.levels[lvl])).collect();
        (*v.iter().min().unwrap(), *v.iter().max().unwrap())
    };
    // docs/map/README.md §7 and player.md §14: HealthBonus 62-73 at L1, 518-610 at L50.
    assert_eq!(range(0, |l| l.health_bonus), (62, 73));
    assert_eq!(range(49, |l| l.health_bonus), (518, 610));
    // docs/map/README.md §7 and player.md §14: ShieldBonus 50-84 at L1, 418-702 at L50.
    assert_eq!(range(0, |l| l.shield_bonus), (50, 84));
    assert_eq!(range(49, |l| l.shield_bonus), (418, 702));
    // docs/map/README.md §7: max HP = base 100 + best L50 HealthBonus 610 = 710.
    assert_eq!(100 + range(49, |l| l.health_bonus).1, 710);

    // docs/map/combat.md §3.5 / §8: Basic Armor L1 +70/+70, L50 +585/+585; Energy Armor shield regen 0.1.
    let basic = a
        .armors
        .iter()
        .find(|a| a.id == "lol.1v1.armors.body.basic")
        .unwrap();
    assert_eq!(
        (basic.levels[0].health_bonus, basic.levels[0].shield_bonus),
        (70, 70)
    );
    assert_eq!(
        (basic.levels[49].health_bonus, basic.levels[49].shield_bonus),
        (585, 585)
    );
    let energy = a.armors.iter().find(|a| a.asset == "Energy Armor").unwrap();
    assert_eq!(
        energy.levels[0].player_stat_modifier.bonus_shield_regen,
        0.1
    );
    // docs/map/combat.md §3.5: Medic Armor gives Recovery +3 ammo capacity.
    let medic = a.armors.iter().find(|a| a.asset == "Medic Armor").unwrap();
    assert_eq!(
        medic.levels[0].weapon_stat_modifiers[0].bonus_ammo_capacity,
        3
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn abilities() {
    let a: AbilitiesFile = load("abilities.ron");
    a.validate().unwrap();
    // docs/map/combat.md §0: 26 ability assets, 11 levels each (champion level 0..10).
    assert_eq!(a.abilities.len(), 26);
    assert!(a.abilities.iter().all(|x| x.levels.len() == 11));
    // docs/map/combat.md §3.6: ability damage = ceil((PowerScore * 0.4 + 200) * mult).
    assert_eq!(
        (
            a.base_ability_damage_modifier,
            a.base_ability_power_score_multiplier
        ),
        (200.0, 0.4)
    );
    // docs/map/combat.md §0 / §6 Q2: 24 registered; Poseidon's two are not.
    assert_eq!(a.abilities.iter().filter(|x| x.registered).count(), 24);
    let get = |id: &str| a.abilities.iter().find(|x| x.id == id).unwrap();
    assert!(
        !get("lol.1v1.abilities.aqua_cannon").registered
            && !get("lol.1v1.abilities.oceans_fury").registered
    );
    // docs/map/combat.md §3.6: Dash cooldown 9 -> 5, distance 7.5 -> 9, 3 stocks.
    let dash = get("lol.1v1.abilities.dash");
    assert_eq!(
        (dash.levels[0]["Cooldown"], dash.levels[10]["Cooldown"]),
        (9.0, 5.0)
    );
    assert_eq!(
        (
            dash.levels[0]["Distance"],
            dash.levels[10]["Distance"],
            dash.levels[0]["MaxStock"]
        ),
        (7.5, 9.0, 3.0)
    );
    // docs/map/combat.md §3.6: Combust explosion radius 6 -> 7.5, 150 to buildings.
    let c = get("lol.1v1.abilities.combust");
    assert_eq!(
        (
            c.levels[0]["ExplosionData.Radius"],
            c.levels[10]["ExplosionData.Radius"]
        ),
        (6.0, 7.5)
    );
    assert_eq!(c.levels[0]["ExplosionData.DamageToBuildings"], 150.0);
    // docs/map/combat.md §3.6: Spiritual Presence triggers on Dragon's Grasp hits.
    assert_eq!(
        get("lol.1v1.abilities.spiritual_presence")
            .trigger_ability
            .as_deref(),
        Some("lol.1v1.abilities.dragons_grasp")
    );
    assert!(get("lol.1v1.abilities.ambush").passive && !dash.passive);
}
