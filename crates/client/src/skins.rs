//! The player skins in the client (`docs/port/skins.md`): which skin file each avatar wears, loaded when
//! someone needs it, and what an avatar draws while its skin is missing.
//!
//! A skin is a GLB with its own skeleton (the shared joint names) and meshes; the clips of
//! `character.glb` drive any of them ([`crate::character`]). Drawing only: skins change no hitbox.
use bevy::gltf::Gltf;
use bevy::prelude::*;
use bevy::world_serialization::WorldAsset;
use rusty1v1_data::skins::SkinsFile;
use std::collections::HashMap;

/// What the client knows of one skin file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Has {
    Ready,
    Loading,
    /// No file in the manifest, or it failed to load.
    Missing,
}

/// What an avatar draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// The skin it asked for.
    Wanted,
    /// The default skin: the wanted one has no file.
    Default,
    /// The default body inside `character.glb`: no skin file at all.
    Character,
    /// A capsule: no character art either.
    Capsule,
    /// A skin file is still loading: draw nothing yet.
    Wait,
}

/// The fallback chain: the wanted skin, else the default skin, else the character's own default body,
/// else a capsule. `Wait` while a skin that has a file is on its way, so nobody pops from one look
/// to another.
pub fn pick(wanted: Has, default: Has, character: bool) -> Pick {
    match (wanted, default) {
        (Has::Ready, _) => Pick::Wanted,
        (Has::Loading, _) | (Has::Missing, Has::Loading) => Pick::Wait,
        (Has::Missing, Has::Ready) => Pick::Default,
        (Has::Missing, Has::Missing) if character => Pick::Character,
        (Has::Missing, Has::Missing) => Pick::Capsule,
    }
}

enum Slot {
    Loading(Handle<Gltf>),
    Ready(Handle<WorldAsset>),
    Missing,
}

/// The skins of the data pack, their files (`player/skin/<id>` in the manifest) and the ones loaded.
#[derive(Resource)]
pub struct Skins {
    pub data: SkinsFile,
    paths: HashMap<String, String>,
    slots: HashMap<String, Slot>,
}

impl Skins {
    pub fn new(data: SkinsFile, paths: HashMap<String, String>) -> Self {
        Self {
            data,
            paths,
            slots: HashMap::new(),
        }
    }

    /// Starts loading a skin that has a file and is not loading yet.
    pub fn request(&mut self, server: &AssetServer, id: &str) {
        if let (None, Some(path)) = (self.slots.get(id), self.paths.get(id)) {
            let handle = server.load::<Gltf>(path.clone());
            self.slots.insert(id.to_owned(), Slot::Loading(handle));
        }
    }

    /// A skin boot already started loading.
    pub fn adopt(&mut self, id: &str, handle: Handle<Gltf>) {
        self.slots.insert(id.to_owned(), Slot::Loading(handle));
    }

    /// Whether any of `ids`, or the default skin they fall back to, is still on its way.
    pub fn any_loading<'a>(&self, ids: impl IntoIterator<Item = &'a str>) -> bool {
        self.has(&self.data.default) == Has::Loading
            || ids.into_iter().any(|id| self.has(id) == Has::Loading)
    }

    pub fn has(&self, id: &str) -> Has {
        match self.slots.get(id) {
            Some(Slot::Ready(_)) => Has::Ready,
            Some(Slot::Loading(_)) => Has::Loading,
            Some(Slot::Missing) => Has::Missing,
            None if self.paths.contains_key(id) => Has::Loading,
            None => Has::Missing,
        }
    }

    /// The body part (`skins.ron` `body`) of the skin whose scene this is: what its effects are keyed by
    /// (`SkinPack.SpecialEffectsDictionary`, `skin_fx.rs`).
    pub fn body_of(&self, scene: &Handle<WorldAsset>) -> Option<&str> {
        let id = self.slots.iter().find_map(|(id, s)| match s {
            Slot::Ready(h) if h == scene => Some(id),
            _ => None,
        })?;
        self.data.by_id(id).map(|s| s.body.as_str())
    }

    /// What to draw for an avatar that wants skin `wanted`, and the scene and ground offset (metres)
    /// to draw it with: `None` for the character's own body (the caller has it) and for a capsule.
    pub fn choose(
        &self,
        wanted: &str,
        character: bool,
    ) -> (Pick, Option<(Handle<WorldAsset>, f32)>) {
        let default = self.data.default.as_str();
        let picked = pick(self.has(wanted), self.has(default), character);
        let id = match picked {
            Pick::Wanted => wanted,
            Pick::Default => default,
            _ => return (picked, None),
        };
        let offset = self.data.by_id(id).map_or(0.0, |s| s.ground_offset);
        match self.slots.get(id) {
            Some(Slot::Ready(scene)) => (picked, Some((scene.clone(), offset))),
            _ => (Pick::Wait, None),
        }
    }
}

/// Loading skins become scenes as their files arrive, or missing when they fail.
fn poll(server: Res<AssetServer>, gltfs: Res<Assets<Gltf>>, skins: Option<ResMut<Skins>>) {
    let Some(mut skins) = skins else { return };
    for (id, slot) in skins.slots.iter_mut() {
        let Slot::Loading(handle) = slot else {
            continue;
        };
        if server.load_state(handle.id()).is_failed() {
            warn!("skin {id} failed to load; using the default skin");
            *slot = Slot::Missing;
        } else if let Some(scene) = gltfs.get(handle).and_then(|g| g.scenes.first()) {
            *slot = Slot::Ready(scene.clone());
        }
    }
}

/// Every skin the match shows (the roster's, and the default for the ones without a file) starts loading
/// as soon as it is known.
fn request(server: Res<AssetServer>, sim: Res<crate::sim::Sim>, skins: Option<ResMut<Skins>>) {
    let Some(mut skins) = skins else { return };
    let default = skins.data.default.clone();
    skins.request(&server, &default);
    for r in sim.roster() {
        skins.request(&server, &r.skin);
    }
}

pub struct SkinsPlugin;

impl Plugin for SkinsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, poll)
            .add_systems(Update, request.run_if(resource_exists::<crate::sim::Sim>));
    }
}

#[cfg(test)]
mod tests {
    use super::Has::*;
    use super::*;

    #[test]
    fn the_fallback_chain() {
        // The wanted skin, whatever the rest is.
        assert_eq!(pick(Ready, Missing, false), Pick::Wanted);
        // No file for it: the default skin; none for that either: the character's body, then a capsule.
        assert_eq!(pick(Missing, Ready, true), Pick::Default);
        assert_eq!(pick(Missing, Missing, true), Pick::Character);
        assert_eq!(pick(Missing, Missing, false), Pick::Capsule);
        // A file on its way is waited for, never swapped for another look first.
        assert_eq!(pick(Loading, Ready, true), Pick::Wait);
        assert_eq!(pick(Loading, Missing, false), Pick::Wait);
        assert_eq!(pick(Missing, Loading, true), Pick::Wait);
    }

    #[test]
    fn a_skin_without_a_file_is_missing_and_one_with_a_file_loads() {
        let data = || SkinsFile {
            default: "d".into(),
            skins: vec![],
        };
        let paths = HashMap::from([("a".to_owned(), "player/skins/a.glb".to_owned())]);
        let s = Skins::new(data(), paths);
        assert_eq!((s.has("a"), s.has("b")), (Loading, Missing));
        // Nothing wanted and no default file: the capsule, or the character's body.
        assert_eq!(s.choose("b", false).0, Pick::Capsule);
        assert_eq!(s.choose("b", true).0, Pick::Character);
    }
}
