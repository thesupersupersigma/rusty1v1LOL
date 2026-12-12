//! Whole data pack: `data/original` loads, validates (including cross-file rules) and every
//! file round-trips byte-identically through its struct.

use rusty1v1_data::{files, io, DataPack};
use std::path::{Path, PathBuf};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original")
}

fn pack() -> DataPack {
    DataPack::load_dir(&dir()).expect("load data/original")
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn loads_and_validates() {
    pack().validate().expect("validate");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn every_file_round_trips() {
    let p = pack();
    let out = [
        (files::MODES, io::to_ron(&p.modes)),
        (files::WEAPONS, io::to_ron(&p.weapons)),
        (files::ARMOR, io::to_ron(&p.armor)),
        (files::ABILITIES, io::to_ron(&p.abilities)),
        (files::BUILDING, io::to_ron(&p.building)),
        (files::PLAYER, io::to_ron(&p.player)),
        (files::INPUT_ACTIONS, io::to_ron(&p.input_actions)),
        (files::PRACTICE_MAP, io::to_ron(&p.practice_map)),
        (files::SKINS, io::to_ron(&p.skins)),
        (files::LOCKER, io::to_ron(&p.locker)),
    ];
    let maps = files::MAPS
        .iter()
        .zip(&p.maps)
        .map(|(f, m)| (*f, io::to_ron(m)));
    for (rel, text) in out.into_iter().chain(maps) {
        let disk = std::fs::read_to_string(dir().join(rel)).unwrap();
        assert!(
            text.unwrap() == disk,
            "{rel} does not round-trip byte-identically"
        );
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn cross_file_rules_reject_mistakes() {
    let base = pack();
    let bad = |needle: &str, edit: &dyn Fn(&mut DataPack)| {
        let mut p = base.clone();
        edit(&mut p);
        let e = p
            .validate()
            .expect_err("broken pack must not validate")
            .to_string();
        assert!(e.contains(needle), "expected {needle:?} in {e:?}");
    };
    // Asset name instead of weapon id (the other id family).
    bad("not an id in weapons.ron", &|p| {
        p.modes.modes[0].starting_weapons = vec!["SCAR".into()]
    });
    bad("not an id in weapons.ron", &|p| {
        p.modes.loadout.default_kit[0] = "Default Pickaxe".into()
    });
    // Lists that exist in both files drift apart.
    bad("disagree", &|p| p.weapons.default_loadout.reverse());
    bad("min_respawn_time", &|p| {
        p.player.health.min_respawn_time = 3.0
    });
    bad("not in modes.ron", &|p| {
        p.practice_map.mode = "NoSuchMode".into()
    });
    bad("scene_pool", &|p| {
        p.practice_map.scene = "Maps/BR_City".into()
    });
    bad("in building.ron", &|p| {
        p.practice_map
            .layers
            .iter_mut()
            .find(|l| l.name == "Ground")
            .unwrap()
            .index = 15
    });
}
