//! `data/inferred/rewards.ron` (hand-written): loads, validates, and a broken edit is refused.
use rusty1v1_data::rewards::RewardsFile;
use std::path::Path;

fn load() -> RewardsFile {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/inferred/rewards.ron");
    rusty1v1_data::io::from_ron(&std::fs::read_to_string(&p).unwrap(), &p).unwrap()
}

#[test]
fn rewards_load_and_validate() {
    let r = load();
    r.validate().unwrap();
    // Tier 0 at 0 XP, 31 tiers (the scene's), the win's placement XP first.
    assert_eq!(r.battle_pass.tiers.len(), 31);
    assert_eq!(r.battle_pass.placement_xp[0], 150);
}

#[test]
fn broken_edits_are_refused() {
    let mut r = load();
    r.battle_pass.placement_xp.truncate(1);
    assert!(
        r.validate().is_err(),
        "GetModeBattlePassXP needs two entries"
    );
    let mut r = load();
    r.battle_pass.tiers[2].xp = r.battle_pass.tiers[1].xp;
    assert!(r.validate().is_err(), "tiers must rise");
    let mut r = load();
    r.event.tiers[0].rewards[0] =
        rusty1v1_data::rewards::Reward::new(rusty1v1_data::rewards::RewardType::Blueprints, 5);
    assert!(r.validate().is_err(), "a tier's shards need a champion");
    let mut r = load();
    r.quests.daily.truncate(2);
    assert!(r.validate().is_err(), "a day shows three quests");
    let mut r = load();
    r.quests.seasonal[0].id = r.quests.daily[0].id.clone();
    assert!(r.validate().is_err(), "ids are unique");
}
