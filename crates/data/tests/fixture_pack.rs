//! A small made-up data pack (`tests/fixtures/pack/`: every list one entry long, made-up numbers and names, nothing
//! from the original game), so loading and validation are tested where `data/original` is not (CI, a fresh clone).
use rusty1v1_data::{files, DataPack};
use std::path::{Path, PathBuf};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pack")
}

fn read(name: &str) -> String {
    std::fs::read_to_string(dir().join(name)).unwrap()
}

#[test]
fn loads_and_validates() {
    let pack = DataPack::load_dir(&dir()).unwrap();
    pack.validate().unwrap();
    assert_eq!(pack.maps.len(), files::MAPS.len());
}

#[test]
fn a_missing_file_is_named() {
    let err = DataPack::load_dir(&dir().join("nowhere")).unwrap_err();
    assert!(err.to_string().contains(files::MODES), "{err}");
}

#[test]
fn cross_rules_reject_a_weapon_that_does_not_exist() {
    let modes = read(files::MODES);
    let pack = DataPack::load_with(|name| {
        Ok(if name == files::MODES {
            modes.replacen(
                "starting_weapons: []",
                "starting_weapons: [\"no.such.weapon\"]",
                1,
            )
        } else {
            read(name)
        })
    })
    .unwrap();
    let err = pack.validate().unwrap_err();
    assert!(err.to_string().contains("no.such.weapon"), "{err}");
}
