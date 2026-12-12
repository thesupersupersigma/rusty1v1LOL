//! Golden values of data/original/skins.ron: the 27 skins of `LocalProductsData._skinPackProducts`
//! in 11 skin packs, and the default of `GameProperties._startingDefaultSkins` (docs/port/skins.md).
use rusty1v1_data::io;
use rusty1v1_data::skins::{Rarity, Rig, SkinsFile};
use std::collections::BTreeSet;
use std::path::Path;

fn skins() -> (SkinsFile, String) {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/original/skins.ron");
    let text = std::fs::read_to_string(path).unwrap();
    (io::from_ron(&text, Path::new(path)).unwrap(), text)
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_skins_of_the_build() {
    let (s, text) = skins();
    assert_eq!(
        io::to_ron(&s).unwrap(),
        text,
        "round trip is not byte-identical"
    );
    s.validate().unwrap();

    assert_eq!(s.skins.len(), 27);
    let packs: BTreeSet<_> = s.skins.iter().map(|k| k.pack.as_str()).collect();
    assert_eq!(
        packs.into_iter().collect::<Vec<_>>(),
        [
            "ANCIENT_EMPIRE",
            "APOCALYPSE",
            "DEFAULT",
            "DUNGEONS",
            "FANG",
            "POSEIDON",
            "QUICK",
            "SAMURAI",
            "SCI-FI_CITY",
            "SENTINEL",
            "VIOLET"
        ]
    );

    // A new player gets Quick (`GameProperties._startingDefaultSkins`), a body and its face.
    let q = s.default_skin();
    assert_eq!(q.id, "lol.1v1.playerskins.pack.quick.default");
    assert_eq!(
        (q.body.as_str(), q.pack.as_str()),
        ("SM_Chr_Quick_01", "QUICK")
    );
    assert_eq!((q.rig, q.ground_offset), (Rig::Exact, 0.0));
    assert_eq!(q.extras, ["SM_Chr_QuickFace_01"]);

    // The plain one: the `Default` product, body `DefaultSkin` of the `DEFAULT` pack (label `Props`),
    // a dummy with no accessory mesh.
    let plain = s.find("Default").unwrap();
    assert_eq!(
        (plain.body.as_str(), plain.label.as_str()),
        ("DefaultSkin", "Props")
    );
    assert!(plain.extras.is_empty());

    // Quick has ten skins; the six Mythic ones say so in their asset names.
    assert_eq!(s.skins.iter().filter(|k| k.pack == "QUICK").count(), 10);
    assert_eq!(
        s.skins
            .iter()
            .filter(|k| k.rarity == Some(Rarity::Mythic))
            .count(),
        6
    );

    // The rig check (docs/port/skins.md): ten Quick skins and two Fang skins are bound exactly like the
    // baked character; the other 15 have the same bones in other proportions.
    let exact = s.skins.iter().filter(|k| k.rig == Rig::Exact).count();
    assert_eq!((exact, s.skins.len() - exact), (12, 15));

    assert_eq!(
        s.find("cyber quick").unwrap().id,
        "lol.1v1.playerskins.pack.quick.cyber"
    );
    assert_eq!(s.find("violet.dark").unwrap().body, "SM_Chr_DarkViolet_01");
    assert_eq!(s.resolve("made up").id, s.default);
}
