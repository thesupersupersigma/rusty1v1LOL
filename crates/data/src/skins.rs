//! `skins.ron`: the player skins (`docs/port/skins.md`). Ids, names and numbers only; the meshes and
//! textures are art and stay in `ignored/assets/player/skins/`.
//!
//! Source: `ignored/re/skins/inventory.json`, written by `tools/scripts/extract_skins.py` from
//! `LocalProductsData._skinPackProducts` and the skin packs of the `skinpacks` Addressables bundle.
use crate::error::{ensure, ensure_finite};
use crate::DataError;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// `RarityType` (`DEC/RarityType.cs`). The build only names it in the backend's product data; the
/// skins that say it in their asset names are marked, the others stay `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Epic,
    Legendary,
    Mythic,
}

/// How the skin's skeleton compares with the baked character's, from the bind poses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rig {
    /// The same bones in the same places: the shared clips fit it exactly.
    Exact,
    /// The same bone names, parents and bind rotations, other bone lengths: the clips drive it with its
    /// own proportions (`ground_offset` keeps its feet on the ground).
    Proportions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkinsFile {
    /// What a new player gets: `GameProperties._startingDefaultSkins[0]`, the id `PlayerSkinManager.
    /// ChangeSkin` falls back to for an empty id.
    pub default: String,
    pub skins: Vec<Skin>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Skin {
    /// `LocalSkinPackProductData.Id`, the string the original sends in `ChangeSkinsRPC`.
    pub id: String,
    /// For people. The original's names come from the backend, so these follow the asset names
    /// **(inferred)**.
    pub name: String,
    /// The skin pack prefab (`Assets/Prefabs/SkinPacks/<pack>.prefab`) and its Addressables label.
    pub pack: String,
    pub label: String,
    /// The pack's `PlayerSkinPart` that is the body (`LocalSkinPackProductData.Body`).
    pub body: String,
    /// `ThumbnailAdress`, the menu picture (not shipped).
    pub thumbnail: String,
    pub rarity: Option<Rarity>,
    pub rig: Rig,
    /// Metres to move the model up (down when negative) so that its feet stand where the default
    /// skin's do: the clips lift the hips as high as the default skin's legs need, and the original's
    /// humanoid retarget scales that by each avatar's size. The skin's hips height with its soles on the
    /// ground, minus the default skin's.
    pub ground_offset: f32,
    /// Static meshes drawn with the body (the face), by node name: its accessories. Empty: a plain skin.
    pub extras: Vec<String>,
}

/// The shared prefix of the pack skins' ids.
const PREFIX: &str = "lol.1v1.playerskins.pack.";

impl SkinsFile {
    pub fn by_id(&self, id: &str) -> Option<&Skin> {
        self.skins.iter().find(|s| s.id == id)
    }

    /// The default skin.
    pub fn default_skin(&self) -> &Skin {
        self.by_id(&self.default)
            .expect("checked by validate: the default is a skin")
    }

    /// A skin by what a person types: its id, its id without `lol.1v1.playerskins.pack.`, or its name
    /// (any case), whichever names exactly one skin.
    pub fn find(&self, key: &str) -> Option<&Skin> {
        let key = key.trim();
        self.by_id(key)
            .or_else(|| self.by_id(&format!("{PREFIX}{key}")))
            .or_else(|| {
                let mut named = self
                    .skins
                    .iter()
                    .filter(|s| s.name.eq_ignore_ascii_case(key));
                named.next().filter(|_| named.next().is_none())
            })
    }

    /// The skin for an id that came over the wire or the command line: the default for an unknown or
    /// empty one, as `PlayerSkinManager.ChangeSkin` does for an empty id.
    pub fn resolve(&self, id: &str) -> &Skin {
        self.by_id(id).unwrap_or_else(|| self.default_skin())
    }

    /// Unique ids and names, the default exists, sane numbers.
    pub fn validate(&self) -> Result<(), DataError> {
        let (mut ids, mut names) = (HashSet::new(), HashSet::new());
        for s in &self.skins {
            let at = || format!("skin {:?}", s.id);
            ensure(!s.id.is_empty() && ids.insert(s.id.as_str()), || {
                format!("{}: empty or duplicate id", at())
            })?;
            ensure(
                !s.name.is_empty() && names.insert(s.name.to_ascii_lowercase()),
                || format!("{}: empty or duplicate name", at()),
            )?;
            ensure(
                [&s.pack, &s.label, &s.body, &s.thumbnail]
                    .iter()
                    .all(|v| !v.is_empty()),
                || format!("{}: empty pack, label, body or thumbnail", at()),
            )?;
            ensure_finite(s.ground_offset, || format!("{}: ground_offset", at()))?;
            ensure(s.ground_offset.abs() <= 0.5, || {
                format!(
                    "{}: ground_offset {} is not a body size",
                    at(),
                    s.ground_offset
                )
            })?;
            ensure(
                s.extras.iter().collect::<HashSet<_>>().len() == s.extras.len(),
                || format!("{}: an accessory twice", at()),
            )?;
        }
        ensure(self.by_id(&self.default).is_some(), || {
            format!("default skin {:?} is not in the list", self.default)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skin(id: &str, name: &str) -> Skin {
        Skin {
            id: format!("{PREFIX}{id}"),
            name: name.into(),
            pack: "P".into(),
            label: "P".into(),
            body: "B".into(),
            thumbnail: "T".into(),
            rarity: None,
            rig: Rig::Exact,
            ground_offset: 0.0,
            extras: vec![],
        }
    }

    fn file() -> SkinsFile {
        SkinsFile {
            default: format!("{PREFIX}quick.default"),
            skins: vec![
                skin("quick.default", "Quick"),
                skin("quick.red", "Red Quick"),
            ],
        }
    }

    #[test]
    fn a_skin_is_found_by_id_short_id_or_name() {
        let f = file();
        f.validate().unwrap();
        for key in [
            "lol.1v1.playerskins.pack.quick.red",
            "quick.red",
            "red quick",
            " Red Quick ",
        ] {
            assert_eq!(f.find(key).unwrap().name, "Red Quick", "{key}");
        }
        assert!(f.find("red").is_none() && f.find("").is_none());
    }

    #[test]
    fn an_unknown_id_resolves_to_the_default() {
        let f = file();
        assert_eq!(f.resolve("quick.red").name, "Quick"); // only full ids are on the wire
        assert_eq!(f.resolve(&f.skins[1].id).name, "Red Quick");
        assert_eq!(f.resolve("").name, "Quick");
        assert_eq!(f.resolve("no such skin").id, f.default);
    }

    #[test]
    fn mistakes_are_refused() {
        let mut f = file();
        f.skins[1].name = "QUICK".into();
        assert!(f.validate().is_err(), "a duplicate name");
        let mut f = file();
        f.default = "nope".into();
        assert!(f.validate().is_err(), "no such default");
        let mut f = file();
        f.skins[0].ground_offset = 3.0;
        assert!(f.validate().is_err(), "not a body size");
        let mut f = file();
        f.skins[0].ground_offset = f32::NAN;
        assert!(f.validate().is_err(), "not finite");
    }
}
