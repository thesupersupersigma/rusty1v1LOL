//! `locker.ron`: the locker's other categories, pickaxes, emotes and stickers (`docs/port/skins.md` §8).
//!
//! Source, all offline (the build's own data; no backend): `EXP/Assets/Resources/LocalProductsData.asset`
//! (`_emotes`: 24 dances and 76 stickers, `_weaponSkinsProducts`: the pickaxes), the pickaxe prefab
//! `EXP/Assets/GameObject/Pickaxe_0.prefab` (one `WeaponSkinPack` node per pickaxe), `GameProperties.asset`
//! (`_defaultOfflineEmotesNumber`), `EmotesData.asset`, the animator graph (`animator.ron`) for how long a
//! dance plays, and `ignored/re/addressables_catalog.csv` for where each thumbnail is. Names and rarities
//! come from the backend's catalog in the original (`LockerRemoteProductData.Name`, `.Rarity`): the names
//! here are made from the asset names **(inferred)**, and every item is `Common` **(inferred)**.
use crate::error::{ensure, ensure_finite};
use crate::DataError;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LockerFile {
    /// `WeaponSkinManager._defaultSkinPack` of the pickaxe prefab: what a player without an equipped
    /// pickaxe (and every bot, `WeaponModel.InitWeaponSkin`) holds.
    pub default_pickaxe: String,
    /// The pickaxe skins, `_weaponSkinsProducts` order: the `melee.pickaxe` entries with a thumbnail
    /// whose id is a `WeaponSkinPack` of the pickaxe prefab.
    pub pickaxes: Vec<Pickaxe>,
    /// `LocalProductsData._emotes` in order: dances and stickers (`EmoteType`). An index into this list
    /// is what the sim's `PlayerInput::emote` carries.
    pub emotes: Vec<Emote>,
    /// `GameProperties._defaultOfflineEmotesNumber`: the wheel's slots (`ChoiceWheelManager`).
    pub wheel_slots: u8,
    /// The wheel of a player who never changed it. The original's comes from the backend
    /// (`FirebaseProductsData.DefaultProducts`; offline its wheel is empty): here the first six dances
    /// and two stickers **(inferred)**.
    pub default_wheel: Vec<String>,
    /// `EmotesData` (`EXP/Assets/Resources/EmotesData.asset`).
    pub settings: EmoteSettings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pickaxe {
    /// `LocalWeaponSkinProductData.Id` = `WeaponSkinPack._weaponSkinID`.
    pub id: String,
    /// Made from the node's name **(inferred)**.
    pub name: String,
    /// The `WeaponSkinPack`'s node in the pickaxe prefab (under `Pickaxe/Renders`).
    pub node: String,
    /// `ThumbnailAdress` (an Addressables key) and the asset it names.
    pub thumbnail: String,
    pub thumbnail_path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EmoteKind {
    Dance,
    Sticker,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Emote {
    pub id: String,
    /// Made from the animation (dances) or the picture's name (stickers) **(inferred)**.
    pub name: String,
    pub kind: EmoteKind,
    /// `MainAnimationName`: the `FullBodyOverride` state `Animator.Play` starts (`EmoteUtils.PlayEmote`).
    pub state: String,
    pub thumbnail: String,
    pub thumbnail_path: String,
    /// `ScaleSize` (`StickerScaleSize`: Small, Medium, Big) → `EmotesData._scaleValues`.
    pub scale: f32,
    /// Seconds the emote lasts: a dance, until its last state's exit transition starts (each state's
    /// clip length / speed × exit time, along the chain of exit transitions, e.g. Flair → Flair2); a
    /// sticker, `_stickerDisplayTime`.
    pub duration: f32,
}

/// `EmotesData`'s serialized fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmoteSettings {
    /// `_normalColor`, `_selectedColor`: a wheel option's background (`WheelOption`).
    pub normal_color: [f32; 4],
    pub selected_color: [f32; 4],
    /// `_emotesAnimationLayer`: the animator layer emotes play on in a match.
    pub animation_layer: u8,
    /// `_stickerDisplayTime`: how long a sticker shows.
    pub sticker_display_time: f32,
    /// `_wheelOptionScaleOnClick`, `_wheelOptionTimeBeforePressed`.
    pub option_scale_on_click: f32,
    pub option_time_before_pressed: f32,
    /// `_stopEmoteTrigger`.
    pub stop_trigger: String,
    /// `PolyPlayer.prefab` `InGameSticker`'s local position (Unity space, metres above the feet).
    pub sticker_offset: [f32; 3],
}

impl LockerFile {
    pub fn pickaxe(&self, id: &str) -> Option<&Pickaxe> {
        self.pickaxes.iter().find(|p| p.id == id)
    }

    /// The pickaxe a room gives for `id`: it, or the default (unknown ids are not loaded by others).
    pub fn resolve_pickaxe(&self, id: &str) -> &Pickaxe {
        self.pickaxe(id).unwrap_or_else(|| {
            self.pickaxe(&self.default_pickaxe)
                .expect("checked by validate: the default is a pickaxe")
        })
    }

    pub fn emote(&self, id: &str) -> Option<usize> {
        self.emotes.iter().position(|e| e.id == id)
    }

    pub fn validate(&self) -> Result<(), DataError> {
        let mut ids = HashSet::new();
        for p in &self.pickaxes {
            ensure(ids.insert(p.id.as_str()), || {
                format!("locker: pickaxe {:?} twice", p.id)
            })?;
            ensure(!p.node.is_empty() && !p.thumbnail.is_empty(), || {
                format!("locker: pickaxe {:?} without node or thumbnail", p.id)
            })?;
        }
        ensure(self.pickaxe(&self.default_pickaxe).is_some(), || {
            format!(
                "locker: default pickaxe {:?} not listed",
                self.default_pickaxe
            )
        })?;
        ensure(self.emotes.len() < usize::from(u16::MAX), || {
            "locker: too many emotes for a u16".into()
        })?;
        for e in &self.emotes {
            ensure(ids.insert(e.id.as_str()), || {
                format!("locker: emote {:?} twice", e.id)
            })?;
            ensure_finite(e.duration, || format!("locker: emote {:?} duration", e.id))?;
            ensure(e.duration > 0.0 && e.duration < 60.0, || {
                format!("locker: emote {:?} lasts {} s", e.id, e.duration)
            })?;
            ensure(!e.state.is_empty() && !e.thumbnail.is_empty(), || {
                format!("locker: emote {:?} without state or thumbnail", e.id)
            })?;
        }
        ensure(
            self.default_wheel.len() <= usize::from(self.wheel_slots)
                && self.default_wheel.iter().all(|id| self.emote(id).is_some()),
            || "locker: the default wheel names unknown emotes or too many".into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn the_shipped_file_validates() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original/locker.ron");
        let f: LockerFile =
            ron::from_str(&std::fs::read_to_string(path).unwrap()).expect("locker.ron");
        f.validate().unwrap();
        assert_eq!(f.emotes.len(), 100);
        assert_eq!(
            f.emotes
                .iter()
                .filter(|e| e.kind == EmoteKind::Dance)
                .count(),
            24
        );
        assert_eq!(f.resolve_pickaxe("nope").id, f.default_pickaxe);
    }
}
