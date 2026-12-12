//! Champions wear only their own skins (Task 17, Super's decision of 2026-12-11, brainstorm 1.30;
//! `docs/port/abilities.md` §5.2): the rule shared by the client (the champion screens, the locker, the lobby
//! character), the room (what a player wears in a match) and the backend (the stored profile and its migration).
//!
//! * `PlayerSkinManager.IsInvalidChampionSkin` → `ChangeSkin` (`DEC/PlayerSkinManager.cs:162-167, 243-251`): a
//!   player with a champion wears a skin only if it is one of the champion's (`ChampionProductData.Skins`), else the
//!   champion's `DefaultSkin`. A player without one (a bot) wears what it asks for: so `Default` and the two zombie
//!   skins, which belong to no champion, are worn by bots only (the zombies), as in the original.
//! * Which skins are a champion's is remote config there (`ChampionProductData.Skins`, `ChampionsUtils.
//!   GetChampionBySkin`); here it follows the skin ids **(inferred)**: `lol.1v1.playerskins.pack.<champion>.<variant>`
//!   for the five packs named after a champion, and [`NUMBERED`] for the six numbered Mythic skins.
//! * Every skin stays unlocked: the rule only says which champion wears it.
use super::Cosmetics;
use rusty1v1_data::combat::{AbilitiesFile, ChampionDef};
use rusty1v1_data::skins::{Skin, SkinsFile};

const CHAMPION_START: &str = "lol.1v1.champions.";
const SKIN_START: &str = "lol.1v1.playerskins.pack.";

/// The numbered Mythic skins and their champion **(inferred)**: each skin's name carries a champion's internal name,
/// the one its ability icons are named after (`ui.ron` `ability_icons`: `Midas_Active_0` is Royal Decree's,
/// `Voltage_*` Electro Orb's, `Blaze_*` Combust's, `Ryujin_*` Dragon's Grasp's, `Shadow_*` Shadow Clone's, `Frost_*`
/// Snowball's), and four of their packs' animators too (`MidasAnimator`, `VoltageAnimator`, `ShadowAnimator`,
/// `FrostAnimator`, `docs/port/skins.md` §2). They are exactly the six champions no other skin is named after.
pub const NUMBERED: [(&str, &str); 6] = [
    ("lol.1v1.playerskins.pack.65", "lol.1v1.champions.caesar"), // Leader (Midas)
    ("lol.1v1.playerskins.pack.66", "lol.1v1.champions.tron"),   // Cyborg Ninja (Voltage)
    ("lol.1v1.playerskins.pack.67", "lol.1v1.champions.magma"),  // Rock Golem (Blaze)
    ("lol.1v1.playerskins.pack.68", "lol.1v1.champions.jade"),   // Samurai Warrior (Ryujin)
    ("lol.1v1.playerskins.pack.69", "lol.1v1.champions.shadow"), // Ninja (Shadow)
    ("lol.1v1.playerskins.pack.293", "lol.1v1.champions.frosty"), // Snowman (Frost)
];

/// `ChampionsUtils.GetChampionBySkin`: the champion a skin id belongs to (`None`: `Default`, the zombies, unknown).
pub fn champion_of<'a>(a: &'a AbilitiesFile, skin: &str) -> Option<&'a ChampionDef> {
    if let Some((_, c)) = NUMBERED.iter().find(|(s, _)| *s == skin) {
        return a.champion(c).map(|(_, c)| c);
    }
    let (champion, _variant) = skin.strip_prefix(SKIN_START)?.split_once('.')?;
    a.champion(&format!("{CHAMPION_START}{champion}"))
        .map(|(_, c)| c)
}

/// `ChampionProductData.Skins`: the champion's skins, in `skins.ron`'s order.
pub fn skins_of<'a>(
    a: &'a AbilitiesFile,
    s: &'a SkinsFile,
    champion: &'a str,
) -> impl Iterator<Item = &'a Skin> + 'a {
    s.skins
        .iter()
        .filter(move |k| champion_of(a, &k.id).is_some_and(|c| c.id == champion))
}

/// `ChampionProductData.DefaultSkin` **(inferred)**: its `.default` pack skin, else its first (the numbered
/// champions have one skin each).
pub fn default_of<'a>(
    a: &'a AbilitiesFile,
    s: &'a SkinsFile,
    champion: &'a str,
) -> Option<&'a Skin> {
    skins_of(a, s, champion)
        .find(|k| k.id.ends_with(".default"))
        .or_else(|| skins_of(a, s, champion).next())
}

/// `IsInvalidChampionSkin` → `ChangeSkin`: what a player of `champion` asking for `skin` wears. No champion (`""`, a
/// bot) or one without skins: the skin as asked.
pub fn wear<'a>(
    a: &'a AbilitiesFile,
    s: &'a SkinsFile,
    champion: &'a str,
    skin: &'a str,
) -> &'a str {
    if champion.is_empty() || champion_of(a, skin).is_some_and(|c| c.id == champion) {
        return skin;
    }
    default_of(a, s, champion).map_or(skin, |k| k.id.as_str())
}

/// Brings a stored look under the rule (Task 17's migration of v0.16.0 accounts and local profiles, and what
/// `PUT /me/profile` keeps) **(inferred**: the original never had a look that broke it, the backend kept it valid):
/// * `champion_skins`: only the champion's own skins stay (by id; a name or short id becomes the id).
/// * `skin` (what v0.16.0's locker equipped, worn with any champion) of another champion: that champion becomes
///   the one played, so the player keeps the look they chose; a skin of the played champion is kept as its
///   equipped skin. A skin of no champion (`Default`, a zombie) cannot be worn with one (the original replaced it
///   with the champion's default): the played champion's own skin is worn instead.
/// * `skin` then names what is worn (`ServerSkinsEntry.EquippedChampionSkin`), unless it was unset and that is the
///   starting default.
///
/// Unknown champion ids are left to the caller (the backend refuses them). Returns whether anything changed.
pub fn fix(a: &AbilitiesFile, s: &SkinsFile, c: &mut Cosmetics) -> bool {
    let before = c.clone();
    if let Some(map) = &mut c.champion_skins {
        map.retain(|champion, skin| match s.find(skin) {
            Some(k) if champion_of(a, &k.id).is_some_and(|x| &x.id == champion) => {
                skin.clone_from(&k.id);
                true
            }
            _ => false,
        });
    }
    let played = c
        .champion
        .as_deref()
        .and_then(|id| a.champion(id))
        .or_else(|| a.champion(&a.default_champion))
        .map(|(_, p)| p.id.clone());
    let Some(mut played) = played else {
        return *c != before;
    };
    let chosen = c.skin.as_deref().and_then(|k| s.find(k));
    if let Some((k, owner)) = chosen.and_then(|k| Some((k, champion_of(a, &k.id)?))) {
        if owner.id != played {
            c.champion = Some(owner.id.clone());
            played.clone_from(&owner.id);
        }
        c.champion_skins
            .get_or_insert_with(Default::default)
            .insert(played.clone(), k.id.clone());
    }
    let worn = c
        .champion_skins
        .as_ref()
        .and_then(|m| m.get(&played))
        .map(String::as_str)
        .or_else(|| default_of(a, s, &played).map(|k| k.id.as_str()))
        .unwrap_or(&s.default)
        .to_owned();
    if c.skin.is_some() || worn != s.default {
        c.skin = Some(worn);
    }
    *c != before
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn data() -> rusty1v1_data::DataPack {
        rusty1v1_data::DataPack::load_dir(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original"),
        )
        .unwrap()
    }

    const QUICK: &str = "lol.1v1.champions.quick";
    const VIOLET: &str = "lol.1v1.champions.violet";
    const SHADOW: &str = "lol.1v1.champions.shadow";

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn a_champion_wears_only_its_own_skins() {
        let d = data();
        let (a, s) = (&d.abilities, &d.skins);
        // Its own: as asked; another champion's or none's: its default; no champion (a bot): as asked.
        let dark = "lol.1v1.playerskins.pack.violet.dark";
        assert_eq!(wear(a, s, VIOLET, dark), dark);
        assert_eq!(
            wear(a, s, QUICK, dark),
            "lol.1v1.playerskins.pack.quick.default"
        );
        assert_eq!(wear(a, s, SHADOW, "Default"), "lol.1v1.playerskins.pack.69");
        assert_eq!(
            wear(
                a,
                s,
                "lol.1v1.champions.caesar",
                "lol.1v1.playerskins.pack.13"
            ),
            "lol.1v1.playerskins.pack.65"
        );
        assert_eq!(
            wear(a, s, "", "lol.1v1.playerskins.pack.13"),
            "lol.1v1.playerskins.pack.13"
        );
        // Every champion has a default, and it is its own.
        for c in &a.champions {
            let k = default_of(a, s, &c.id).unwrap();
            assert_eq!(champion_of(a, &k.id).unwrap().id, c.id);
        }
        assert_eq!(skins_of(a, s, QUICK).count(), 10);
        assert_eq!(skins_of(a, s, VIOLET).count(), 3);
        // The plain default and the two zombies belong to no champion.
        let none: Vec<&str> = s
            .skins
            .iter()
            .filter(|k| champion_of(a, &k.id).is_none())
            .map(|k| k.id.as_str())
            .collect();
        assert_eq!(
            none,
            [
                "Default",
                "lol.1v1.playerskins.pack.13",
                "lol.1v1.playerskins.pack.16"
            ]
        );
    }

    fn look(skin: Option<&str>, champion: Option<&str>, skins: &[(&str, &str)]) -> Cosmetics {
        Cosmetics {
            skin: skin.map(Into::into),
            champion: champion.map(Into::into),
            champion_skins: (!skins.is_empty()).then(|| {
                skins
                    .iter()
                    .map(|(c, k)| (c.to_string(), k.to_string()))
                    .collect::<BTreeMap<_, _>>()
            }),
            ..Default::default()
        }
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn old_looks_are_brought_under_the_rule() {
        let d = data();
        let (a, s) = (&d.abilities, &d.skins);
        // A new account: nothing to do.
        let mut c = Cosmetics::default();
        assert!(!fix(a, s, &mut c));
        assert_eq!(c, Cosmetics::default());
        // v0.16.0: Quick played, the Ninja (Shadow's) from the locker: Shadow becomes the one played, in the Ninja.
        let ninja = "lol.1v1.playerskins.pack.69";
        let mut c = look(Some(ninja), None, &[]);
        assert!(fix(a, s, &mut c));
        assert_eq!(c, look(Some(ninja), Some(SHADOW), &[(SHADOW, ninja)]));
        // Already valid: unchanged (a second run changes nothing).
        assert!(!fix(a, s, &mut c));
        // Violet played in Quick's Cyber, Violet's panel had Dark Violet: Quick is played, in Cyber; Violet keeps
        // Dark Violet; a wrong entry (a Quick skin kept for Fang) and an unknown skin are dropped.
        let (cyber, dark) = (
            "lol.1v1.playerskins.pack.quick.cyber",
            "lol.1v1.playerskins.pack.violet.dark",
        );
        let fang = "lol.1v1.champions.fang";
        let mut c = look(
            Some(cyber),
            Some(VIOLET),
            &[(VIOLET, dark), (fang, cyber), (QUICK, "gone")],
        );
        assert!(fix(a, s, &mut c));
        assert_eq!(
            c,
            look(Some(cyber), Some(QUICK), &[(QUICK, cyber), (VIOLET, dark)])
        );
        // The played champion's own skin, by name: kept as its equipped skin, as an id.
        let mut c = look(
            Some("Dark Violet"),
            Some(VIOLET),
            &[(VIOLET, "lol.1v1.playerskins.pack.violet.rainbow")],
        );
        fix(a, s, &mut c);
        assert_eq!(c, look(Some(dark), Some(VIOLET), &[(VIOLET, dark)]));
        // A skin of no champion with Violet: Violet's own (its equipped one, else its default).
        let mut c = look(Some("Default"), Some(VIOLET), &[]);
        assert!(fix(a, s, &mut c));
        assert_eq!(
            c,
            look(
                Some("lol.1v1.playerskins.pack.violet.default"),
                Some(VIOLET),
                &[]
            )
        );
        let mut c = look(
            Some("lol.1v1.playerskins.pack.16"),
            Some(VIOLET),
            &[(VIOLET, dark)],
        );
        fix(a, s, &mut c);
        assert_eq!(c, look(Some(dark), Some(VIOLET), &[(VIOLET, dark)]));
        // No skin set, Violet played: what is worn is named.
        let mut c = look(None, Some(VIOLET), &[]);
        assert!(fix(a, s, &mut c));
        assert_eq!(
            c.skin.as_deref(),
            Some("lol.1v1.playerskins.pack.violet.default")
        );
    }
}
