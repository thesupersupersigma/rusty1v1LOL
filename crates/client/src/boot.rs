//! Loading: the data pack and the asset manifest as text (so the same code runs from a folder and
//! over HTTP), then the art and sounds the manifest names. Everything in the manifest is optional:
//! what is missing or broken gets a placeholder and a warning. A missing data pack is fatal.
use bevy::asset::{
    io::Reader, AssetLoader, LoadContext, RecursiveDependencyLoadState, UntypedAssetId,
};
use bevy::gltf::{Gltf, GltfMaterial, GltfMesh, GltfNode};
use bevy::image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use rusty1v1_data::building::BuildingType;
use rusty1v1_data::combat::{WeaponDef, WeaponType};
use rusty1v1_data::{files, DataError, DataPack};
use rusty1v1_protocol::session::Status;
use rusty1v1_protocol::transport::NetSim;
use rusty1v1_sim::script::Scenario;
use serde::Deserialize;
use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

use crate::input::{Keymap, Look};
use crate::sim::Joining;
use crate::skins::Skins;
use crate::toon::ToonMaterial;

/// Asset root and data folder: URLs next to `index.html` on the web.
#[cfg(target_arch = "wasm32")]
pub fn roots(
    _assets: Option<&std::path::Path>,
    _data: Option<&std::path::Path>,
) -> (String, String) {
    ("assets".into(), "data".into())
}

/// Asset root and data folder: `--assets` and `--data` (or `ClientHooks::data`), else the folders
/// shipped next to the binary (`dist/` builds), else the player's folder that the setup fills
/// (`rusty1v1_setup::player_dir`), else the repository's (found from `cargo run` or the current
/// directory); with none of them, the player's folder (the setup screens make it, `setup.rs`).
#[cfg(not(target_arch = "wasm32"))]
pub fn roots(assets: Option<&Path>, data: Option<&Path>) -> (String, String) {
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let player = rusty1v1_setup::player_dir();
    let repo = std::env::var_os("CARGO_MANIFEST_DIR").map(|d| PathBuf::from(d).join("../.."));
    let find = |dist: &str, source: &str| {
        let candidates = [
            exe.as_ref().map(|d| d.join(dist)),
            player.as_ref().map(|d| d.join(dist)),
            repo.as_ref().map(|d| d.join(source)),
            Some(source.into()),
        ];
        let found = candidates.iter().flatten().find(|p| p.is_dir()).cloned();
        found
            .or_else(|| player.as_ref().map(|d| d.join(dist)))
            .unwrap_or_else(|| source.into())
    };
    let assets = assets.map_or_else(|| find("assets", "ignored/assets"), Path::to_path_buf);
    // Bevy resolves relative roots against its own base directory, not the current one.
    let absolute = |p: PathBuf| {
        std::path::absolute(&p)
            .unwrap_or(p)
            .to_string_lossy()
            .into_owned()
    };
    let data = data.map_or_else(|| find("data", "data/original"), Path::to_path_buf);
    (absolute(assets), absolute(data))
}

#[derive(Asset, TypePath)]
pub struct TextFile(pub String);

/// A GLB file's bytes, for what Bevy's glTF loader does not keep (the raw animation keys the
/// additive clips are made from, `character.rs`).
#[derive(Asset, TypePath)]
pub struct GlbBytes(pub Vec<u8>);

#[derive(Default, TypePath)]
struct GlbBytesLoader;

impl AssetLoader for GlbBytesLoader {
    type Asset = GlbBytes;
    type Settings = ();
    type Error = std::io::Error;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<GlbBytes, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        Ok(GlbBytes(bytes))
    }

    fn extensions(&self) -> &[&str] {
        &["glb"]
    }
}

/// The character's model and clips, once loaded (`player/character` in the manifest).
#[derive(Clone)]
pub struct CharacterSource {
    pub gltf: Handle<Gltf>,
    pub bytes: Handle<GlbBytes>,
}

const CHARACTER: &str = "player/character";
/// Skin files are `player/skin/<id>` in the manifest.
const SKIN: &str = "player/skin/";

#[derive(Default, TypePath)]
struct TextLoader;

impl AssetLoader for TextLoader {
    type Asset = TextFile;
    type Settings = ();
    type Error = std::io::Error;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<TextFile, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        String::from_utf8(bytes)
            .map(TextFile)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }

    fn extensions(&self) -> &[&str] {
        &["ron"]
    }
}

/// What the command line asked of the match.
#[derive(Resource, Default)]
pub struct MatchSetup {
    pub mode: Option<String>,
    pub seed: Option<u64>,
    pub script: Option<Scenario>,
    /// Online: the server's `ws://` address; offline when `None`.
    pub connect: Option<String>,
    pub name: String,
    /// `--skin`, else the profile's at launch: what the player typed; `None` wears the default skin.
    pub skin: Option<String>,
    /// `--skin` alone: the menus play it over the profile's skin (which the locker and champion screens change).
    pub cli_skin: Option<String>,
    /// The profile's pickaxe (`locker.ron` id); `None` holds the default.
    pub pickaxe: Option<String>,
    /// `--champion`, else the profile's (`abilities.ron` id once boot checked it); `None` plays the default.
    pub champion: Option<String>,
    /// `--champion` alone: the menus play it over the profile's choice.
    pub cli_champion: Option<String>,
    /// `--champion-level`: offline, the level the in-process room gives the champion (Task 17).
    pub champion_level: Option<u8>,
    /// Offline: simulated network on the in-process pipe.
    pub netsim: Option<NetSim>,
    /// `--capsules`: no character model.
    pub capsules: bool,
    /// The original's menus decide what to play (`menu.rs`); false when the command line or the page
    /// URL already says (`--connect`, `--mode`, `--script`, unattended runs): developer overrides.
    pub menus: bool,
}

/// The data pack, once loaded: what the menus start matches with.
#[derive(Resource, Clone)]
pub struct Game {
    pub data: DataPack,
}

/// How much of the game's art has loaded (0..1), for the boot screen's bar.
#[derive(Resource, Default, Clone, Copy)]
pub struct LoadProgress(pub f32);

/// Why joining a match failed (menus show it instead of quitting).
#[derive(Resource, Debug, Clone)]
pub struct JoinFailed(pub String);

#[derive(Deserialize)]
struct ManifestEntry {
    name: String,
    path: String,
}

fn manifest(text: &str) -> Result<HashMap<String, String>, ron::error::SpannedError> {
    Ok(ron::from_str::<Vec<ManifestEntry>>(text)?
        .into_iter()
        .map(|e| (e.name, e.path))
        .collect())
}

const GROUND: &str = "textures/ground";
/// `_HColor` of `Builds_Brick.mat`.
const BRICK_TINT: Color = Color::srgb(0.639, 0.663, 0.749);
const PIECE_MODELS: [(BuildingType, &str); 4] = [
    (BuildingType::Wall, "building/wall_prefab"),
    (BuildingType::Floor, "building/floor_prefab"),
    (BuildingType::Ramp, "building/ramp_prefab"),
    (BuildingType::Roof, "building/roof_prefab"),
];
const WEAPON_MODELS: [&str; 5] = [
    "weapons/pickaxe",
    "weapons/shotgun",
    "weapons/assault_rifle",
    "weapons/sniper",
    "weapons/pistol_9mm",
];
/// Logical name and `AudioClipsMapping` volume (`docs/port/assets.md`). The abilities' sounds are
/// `ability_art.rs`'s (their own folder, `abilities/`).
pub const SOUNDS: [(&str, f32); 18] = [
    ("audio/shot_pistol", 0.2),
    ("audio/shot_ar", 0.2),
    ("audio/shot_shotgun", 0.2),
    ("audio/shot_sniper", 0.2),
    ("audio/melee_swing_1", 0.65),
    ("audio/melee_swing_2", 0.65),
    ("audio/melee_hit", 0.65),
    ("audio/hit_body", 0.45),
    ("audio/hit_head", 0.45),
    ("audio/hit_building_1", 0.35),
    ("audio/hit_building_2", 0.35),
    ("audio/hit_me_1", 0.35),
    ("audio/hit_me_2", 0.35),
    ("audio/build_place", 1.0),
    ("audio/build_destroy", 0.25),
    ("audio/edit_start", 0.3),
    ("audio/edit_tile", 0.1),
    ("audio/edit_finish", 0.15),
];

fn weapon_index(def: &WeaponDef) -> Option<usize> {
    Some(match def.weapon_type {
        WeaponType::Melee => 0,
        WeaponType::Shotgun => 1,
        WeaponType::AssaultRifle => 2,
        WeaponType::SniperRifle => 3,
        WeaponType::Pistol => 4,
        _ => return None,
    })
}

/// Manifest name of the model of a held weapon; `None` draws a placeholder.
pub fn weapon_model(def: &WeaponDef) -> Option<&'static str> {
    weapon_index(def).map(|i| WEAPON_MODELS[i])
}

/// The prefab the held weapon's model comes from (its parts are in that prefab's frame).
pub fn weapon_prefab(def: &WeaponDef) -> Option<&'static str> {
    rusty1v1_data::animator::AnimatorFile::grip_prefab(def.weapon_type)
}

/// One mesh of a model, placed relative to the model's (glTF space) origin.
#[derive(Clone)]
pub struct Part {
    pub mesh: Handle<Mesh>,
    pub material: Handle<StandardMaterial>,
    /// Building pieces are drawn toon-shaded; `material` stays for whatever has no toon material.
    pub toon: Option<Handle<ToonMaterial>>,
    pub transform: Transform,
}

#[derive(Resource, Default)]
pub struct Library {
    pub ground: Option<Handle<Image>>,
    pieces: HashMap<(BuildingType, usize), Vec<Part>>,
    doors: HashMap<(BuildingType, usize), Vec<Part>>,
    weapons: HashMap<&'static str, Vec<Part>>,
    /// Each pickaxe skin of `locker.ron`, by id: its `WeaponSkinPack` node of the pickaxe prefab (Task 13).
    pickaxes: HashMap<String, Vec<Part>>,
    sounds: HashMap<&'static str, Handle<AudioSource>>,
    /// `None` without the character GLB (CI builds) or with `--capsules`: capsules.
    pub character: Option<CharacterSource>,
    pub animator: rusty1v1_data::animator::AnimatorFile,
}

impl Library {
    /// Meshes of a piece shape (option index in `building.ron`), relative to the option node.
    pub fn piece(&self, kind: BuildingType, option: usize) -> &[Part] {
        self.pieces.get(&(kind, option)).map_or(&[], Vec::as_slice)
    }

    /// Meshes of a door shape's swinging panel, relative to the option node.
    pub fn door(&self, kind: BuildingType, option: usize) -> &[Part] {
        self.doors.get(&(kind, option)).map_or(&[], Vec::as_slice)
    }

    /// How the weapon's model sits in the hand and what the IK aims with.
    pub fn grip(&self, def: &WeaponDef) -> Option<&rusty1v1_data::animator::WeaponGrip> {
        let prefab = weapon_prefab(def)?;
        self.animator.grips.iter().find(|g| g.prefab == prefab)
    }

    pub fn weapon(&self, def: &WeaponDef) -> &[Part] {
        weapon_model(def)
            .and_then(|n| self.weapons.get(n))
            .map_or(&[], Vec::as_slice)
    }

    /// The meshes of pickaxe skin `id` (empty when its node is missing).
    pub fn pickaxe_parts(&self, id: &str) -> &[Part] {
        self.pickaxes.get(id).map_or(&[], Vec::as_slice)
    }

    /// The weapon as a player holds it: the pickaxe in the skin `pickaxe` (`WeaponSkinManager.InitSkin`
    /// turns that `WeaponSkinPack` on), anything else as [`Library::weapon`].
    pub fn held(&self, def: &WeaponDef, pickaxe: &str) -> &[Part] {
        match weapon_model(def) {
            Some("weapons/pickaxe") => self
                .pickaxes
                .get(pickaxe)
                .map_or_else(|| self.weapon(def), Vec::as_slice),
            _ => self.weapon(def),
        }
    }

    /// Every model part: pieces, doors and weapons.
    pub fn parts(&self) -> impl Iterator<Item = &Part> {
        let pieces = self.pieces.values().chain(self.doors.values());
        pieces
            .chain(self.weapons.values())
            .chain(self.pickaxes.values())
            .flatten()
    }

    pub fn sound(&self, name: &str) -> Option<(Handle<AudioSource>, f32)> {
        let volume = SOUNDS.iter().find(|s| s.0 == name)?.1;
        Some((self.sounds.get(name)?.clone(), volume))
    }
}

/// A map texture (`maps/textures/<name>.png`), repeating: materials tile it (`_BaseMap_ST`).
pub fn map_texture(server: &AssetServer, name: &str) -> Handle<Image> {
    repeating(server, &format!("maps/textures/{name}.png"))
}

/// A texture of the asset folder that repeats.
pub fn repeating(server: &AssetServer, path: &str) -> Handle<Image> {
    server
        .load_builder()
        .with_settings(|s: &mut ImageLoaderSettings| {
            s.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                address_mode_v: ImageAddressMode::Repeat,
                ..ImageSamplerDescriptor::linear()
            });
        })
        .load::<Image>(path.to_owned())
}

/// Keeps every map's art loaded for the whole session.
#[derive(Resource)]
struct MapArt(#[allow(dead_code)] Vec<UntypedHandle>);

#[derive(Resource)]
struct Loading {
    manifest: Handle<TextFile>,
    data: Vec<(&'static str, Handle<TextFile>)>,
    art: Option<Art>,
}

struct Art {
    data: DataPack,
    /// The skin the player wears (an id of `skins.ron`).
    skin: String,
    /// Skin files to have before the menus: the player's own and the default one; the others load
    /// on demand (`skins.rs`).
    skins: Vec<(String, Handle<Gltf>)>,
    /// Art to have before the menus (none: map art loads with its match).
    maps: Vec<UntypedHandle>,
    skin_paths: HashMap<String, String>,
    ground: Option<Handle<Image>>,
    models: Vec<(&'static str, Handle<Gltf>)>,
    sounds: Vec<(&'static str, Handle<AudioSource>)>,
    character: Option<CharacterSource>,
}

/// On-screen text while loading, or the reason it stopped.
#[derive(Component)]
pub struct LoadingText;

/// Starts loading the game's files: every plugin's first loads, run once at startup, or when the setup
/// screens have made the files (`setup.rs`).
#[derive(bevy::ecs::schedule::ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Boot;

/// Holds [`Boot`] back while the setup screens make the game's files.
#[derive(Resource)]
pub struct Held;

fn boot(world: &mut World) {
    if !world.contains_resource::<Held>() {
        world.run_schedule(Boot);
    }
}

fn start(mut commands: Commands, server: Res<AssetServer>) {
    commands.insert_resource(Loading {
        manifest: server.load("manifest.ron"),
        data: files::all()
            .map(|f| (f, server.load(format!("data://{f}"))))
            .collect(),
        art: None,
    });
    commands.spawn(loading_text("Loading..."));
}

/// The loading text's entity, saying `what`.
pub fn loading_text(what: &str) -> impl Bundle {
    (
        LoadingText,
        Text::new(what),
        Node {
            position_type: PositionType::Absolute,
            left: px(16),
            bottom: px(16),
            ..default()
        },
    )
}

/// Shows why the game cannot start; natively also quits with a failure code.
fn fail(
    why: &str,
    text: &mut Query<&mut Text, With<LoadingText>>,
    exit: &mut MessageWriter<AppExit>,
) {
    error!("{why}");
    for mut t in text.iter_mut() {
        t.0 = format!("Cannot start: {why}");
    }
    if cfg!(not(target_arch = "wasm32")) {
        exit.write(AppExit::error());
    }
}

fn read_data(loading: &Loading, texts: &Assets<TextFile>) -> Result<DataPack, DataError> {
    let data = DataPack::load_with(|name| {
        let handle = &loading
            .data
            .iter()
            .find(|(f, _)| *f == name)
            .expect("requested at start")
            .1;
        Ok(texts.get(handle).expect("checked as loaded").0.clone())
    })?;
    data.validate()?;
    data.share();
    Ok(data)
}

#[allow(clippy::too_many_arguments)]
fn texts_then_art(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut setup: ResMut<MatchSetup>,
    texts: Res<Assets<TextFile>>,
    loading: Option<ResMut<Loading>>,
    mut text: Query<&mut Text, With<LoadingText>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mut loading) = loading else { return };
    if loading.art.is_some() {
        return;
    }
    if let Some((file, _)) = loading
        .data
        .iter()
        .find(|(_, h)| server.load_state(h).is_failed())
    {
        let why = format!("data file {file} cannot be read");
        commands.remove_resource::<Loading>();
        return fail(&why, &mut text, &mut exit);
    }
    let manifest_failed = server.load_state(&loading.manifest).is_failed();
    if loading.data.iter().any(|(_, h)| !texts.contains(h))
        || !(manifest_failed || texts.contains(&loading.manifest))
    {
        return;
    }
    let data = match read_data(&loading, &texts) {
        Ok(d) => d,
        Err(e) => {
            commands.remove_resource::<Loading>();
            return fail(&format!("data pack: {e}"), &mut text, &mut exit);
        }
    };
    let names = match texts.get(&loading.manifest).map(|t| manifest(&t.0)) {
        Some(Ok(m)) => m,
        Some(Err(e)) => {
            warn!("manifest.ron: {e}; every asset is a placeholder");
            HashMap::new()
        }
        None => {
            warn!("no manifest.ron in the asset folder; every asset is a placeholder");
            HashMap::new()
        }
    };
    let path = |name: &str| {
        let p = names.get(name);
        if p.is_none() && !names.is_empty() {
            warn!("asset {name} is not in the manifest; using a placeholder");
        }
        p.cloned()
    };
    let ground = path(GROUND).map(|p| {
        server
            .load_builder()
            .with_settings(|s: &mut ImageLoaderSettings| {
                s.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                    address_mode_u: ImageAddressMode::Repeat,
                    address_mode_v: ImageAddressMode::Repeat,
                    ..ImageSamplerDescriptor::linear()
                });
            })
            .load::<Image>(p)
    });
    let models = PIECE_MODELS
        .iter()
        .map(|m| m.1)
        .chain(WEAPON_MODELS)
        .filter_map(|n| Some((n, server.load::<Gltf>(path(n)?))))
        .collect();
    let sounds = SOUNDS
        .iter()
        .filter_map(|&(n, _)| Some((n, server.load::<AudioSource>(path(n)?))))
        .collect();
    // `--skin` and `&skin=` take an id, an id without its common start or a name; a skin that does not exist is a mistake
    // to tell the player about, not to paper over.
    let skin = match setup.skin.as_deref() {
        None => data.skins.default.clone(),
        Some(key) => match data.skins.find(key) {
            Some(s) => s.id.clone(),
            None => {
                let ids: Vec<_> = data
                    .skins
                    .skins
                    .iter()
                    .map(|s| s.id.trim_start_matches("lol.1v1.playerskins.pack."))
                    .collect();
                commands.remove_resource::<Loading>();
                return fail(
                    &format!("no skin {key:?}; try one of: {}", ids.join(", ")),
                    &mut text,
                    &mut exit,
                );
            }
        },
    };
    // `--champion` and `&champion=` the same way (Task 16).
    if let Some(key) = setup.champion.clone() {
        let Some(id) = crate::champions::find(&data.abilities, &key).map(|c| c.id.clone()) else {
            let ids: Vec<_> = data
                .abilities
                .champions
                .iter()
                .map(|c| c.id.trim_start_matches(crate::champions::ID_START))
                .collect();
            commands.remove_resource::<Loading>();
            return fail(
                &format!("no champion {key:?}; try one of: {}", ids.join(", ")),
                &mut text,
                &mut exit,
            );
        };
        if setup.cli_champion.is_some() {
            setup.cli_champion = Some(id.clone());
        }
        setup.champion = Some(id);
    }
    let skin_paths: HashMap<String, String> = data
        .skins
        .skins
        .iter()
        .filter_map(|s| Some((s.id.clone(), names.get(&format!("{SKIN}{}", s.id))?.clone())))
        .collect();
    // Only the equipped skin and the default one at boot (Task 13: all 27 were ~23 MB before the
    // menus showed); the rest load when the locker shows them or a room's roster names them, behind
    // "Starting..." (`main.rs`), so still nothing loads mid-match.
    let mut skins = Vec::new();
    for id in [skin.as_str(), data.skins.default.as_str()] {
        if let (Some(p), false) = (skin_paths.get(id), skins.iter().any(|(i, _)| i == id)) {
            skins.push((id.to_owned(), server.load::<Gltf>(p.clone())));
        }
    }
    // Map art loads with its match (`scene.rs`), behind "Starting..." (`main.rs`): all of it is ~100 MB.
    let maps = Vec::new();
    // Optional: until the Unity bake exists (and in CI packages) players are capsules.
    let character = names
        .get(CHARACTER)
        .filter(|_| !setup.capsules)
        .map(|p| CharacterSource {
            gltf: server.load::<Gltf>(p.clone()),
            bytes: server.load::<GlbBytes>(p.clone()),
        });
    loading.art = Some(Art {
        data,
        skin,
        skins,
        maps,
        skin_paths,
        ground,
        models,
        sounds,
        character,
    });
}

/// The loaded glTF assets needed to pull meshes out of a model.
#[derive(bevy::ecs::system::SystemParam)]
struct Models<'w> {
    gltfs: Res<'w, Assets<Gltf>>,
    nodes: Res<'w, Assets<GltfNode>>,
    meshes: Res<'w, Assets<GltfMesh>>,
    gltf_materials: Res<'w, Assets<GltfMaterial>>,
    materials: ResMut<'w, Assets<StandardMaterial>>,
    toons: ResMut<'w, Assets<ToonMaterial>>,
}

/// A GLB material as drawn: the standard one and, for building pieces, the toon one.
type Materials = (Handle<StandardMaterial>, Option<Handle<ToonMaterial>>);

type RawPart = (Handle<Mesh>, Option<Handle<GltfMaterial>>, Transform);

impl Models<'_> {
    /// Nodes that are no other node's child.
    fn roots(&self, gltf: &Gltf) -> Vec<Handle<GltfNode>> {
        let children: Vec<_> = gltf
            .nodes
            .iter()
            .filter_map(|h| self.nodes.get(h))
            .flat_map(|n| n.children.iter().map(Handle::id))
            .collect();
        gltf.nodes
            .iter()
            .filter(|h| !children.contains(&h.id()))
            .cloned()
            .collect()
    }

    /// The node called `name` below `root`, and its transform inside `root` (the root's own left out).
    fn find_in(&self, root: &GltfNode, name: &str) -> Option<(&GltfNode, Transform)> {
        root.children
            .iter()
            .filter_map(|h| self.nodes.get(h))
            .find_map(|c| {
                if c.name == name {
                    Some((c, c.transform))
                } else {
                    let (n, at) = self.find_in(c, name)?;
                    Some((n, c.transform.mul_transform(at)))
                }
            })
    }

    /// Everything below `root`, in `root`'s space (its own transform and mesh left out).
    fn gather_children(&self, root: &GltfNode, out: &mut Vec<RawPart>) {
        for child in root.children.iter().filter_map(|h| self.nodes.get(h)) {
            self.gather(child, child.transform, out);
        }
    }

    fn gather(&self, node: &GltfNode, at: Transform, out: &mut Vec<RawPart>) {
        if let Some(mesh) = node.mesh.as_ref().and_then(|h| self.meshes.get(h)) {
            out.extend(
                mesh.primitives
                    .iter()
                    .map(|p| (p.mesh.clone(), p.material.clone(), at)),
            );
        }
        for child in node.children.iter().filter_map(|h| self.nodes.get(h)) {
            self.gather(child, at.mul_transform(child.transform), out);
        }
    }

    /// Converts to renderable parts. AssetRipper leaves glTF's default metalness 1, which renders
    /// black without an environment map, so every material is made matte.
    fn finish(
        &mut self,
        raw: Vec<RawPart>,
        building: bool,
        cache: &mut HashMap<AssetId<GltfMaterial>, Materials>,
    ) -> Vec<Part> {
        raw.into_iter()
            .map(|(mesh, material, transform)| {
                let id = material.as_ref().map_or_else(AssetId::default, Handle::id);
                let (material, toon) = cache
                    .entry(id)
                    .or_insert_with(|| {
                        let mut m = material
                            .as_ref()
                            .and_then(|h| self.gltf_materials.get(h))
                            .map_or_else(
                                StandardMaterial::default,
                                bevy::pbr::gltf::standard_material_from_gltf_material,
                            );
                        m.metallic = 0.0;
                        m.perceptual_roughness = 0.9;
                        m.reflectance = 0.2;
                        let mut toon = None;
                        if building {
                            // `Builds_Brick.mat` is `FadeToonShader`; the toon material draws it, this
                            // flat `_HColor` tint is left for nothing but a missing toon shader.
                            toon = Some(
                                self.toons
                                    .add(ToonMaterial::brick(m.base_color_texture.clone())),
                            );
                            m.base_color = BRICK_TINT;
                            // Edit shapes mirror pieces with a negative scale, which flips the winding.
                            m.cull_mode = None;
                            m.double_sided = true;
                        }
                        (self.materials.add(m), toon)
                    })
                    .clone();
                Part {
                    mesh,
                    material,
                    toon,
                    transform,
                }
            })
            .collect()
    }

    fn library(&mut self, art: &Art) -> Library {
        let mut lib = Library {
            ground: art.ground.clone(),
            sounds: art.sounds.iter().cloned().collect(),
            animator: art.data.animator.clone(),
            ..default()
        };
        let mut cache = HashMap::new();
        for &(name, ref handle) in &art.models {
            let Some(gltf) = self.gltfs.get(handle) else {
                continue;
            };
            let roots = self.roots(gltf);
            if let Some(&(kind, _)) = PIECE_MODELS.iter().find(|m| m.1 == name) {
                // Prefab layout: root node > one node per shape option > meshes; the brick material
                // marks the visible ones (the rest are collider meshes, edit tiles and health bar).
                let Some(def) = art
                    .data
                    .building
                    .pieces
                    .iter()
                    .find(|p| p.building_type == kind)
                else {
                    continue;
                };
                let brick = gltf.named_materials.get("Builds_Brick").cloned();
                let Some(root) = roots
                    .iter()
                    .filter_map(|h| self.nodes.get(h))
                    .find(|n| n.name == def.name)
                    .map(|n| n.children.clone())
                else {
                    warn!("{name}: no root node {:?}; using placeholders", def.name);
                    continue;
                };
                for (i, option) in def.options.iter().enumerate() {
                    let (mut raw, mut door) = (Vec::new(), Vec::new());
                    if let Some(node) = root
                        .iter()
                        .filter_map(|h| self.nodes.get(h))
                        .find(|n| n.name == option.name)
                    {
                        // The option node's own transform comes from `building.ron` instead.
                        if let Some(mesh) = node.mesh.as_ref().and_then(|h| self.meshes.get(h)) {
                            raw.extend(mesh.primitives.iter().map(|p| {
                                (p.mesh.clone(), p.material.clone(), Transform::IDENTITY)
                            }));
                        }
                        for child in node.children.iter().filter_map(|h| self.nodes.get(h)) {
                            // The door panel swings: it is kept apart.
                            let into = if child.name == "Door" {
                                &mut door
                            } else {
                                &mut raw
                            };
                            self.gather(child, child.transform, into);
                        }
                    }
                    door.retain(|p| p.1 == brick);
                    if !door.is_empty() {
                        let parts = self.finish(door, true, &mut cache);
                        lib.doors.insert((kind, i), parts);
                    }
                    raw.retain(|p| p.1 == brick);
                    if raw.is_empty() {
                        warn!(
                            "{name}: no mesh for shape {:?}; using a placeholder",
                            option.name
                        );
                        continue;
                    }
                    let parts = self.finish(raw, true, &mut cache);
                    lib.pieces.insert((kind, i), parts);
                }
            } else {
                let mut raw = Vec::new();
                // The weapon is placed with the prefab root's own transform dropped
                // (`WeaponModel.AddToPlayerLoadout` zeroes it), so parts start at the root's children.
                // Every pickaxe skin is a node of the pickaxe prefab; the default one is (inferred).
                if name == "weapons/pickaxe" {
                    for root in roots.iter().filter_map(|h| self.nodes.get(h)) {
                        if let Some((node, at)) = self.find_in(root, "Pickaxe_Default") {
                            self.gather(node, at, &mut raw);
                        }
                    }
                    // Every skin's node (`WeaponSkinPack._weaponSkinID`, `locker.ron`), for the locker and
                    // the other players' pickaxes.
                    for p in &art.data.locker.pickaxes {
                        let mut skin = Vec::new();
                        for root in roots.iter().filter_map(|h| self.nodes.get(h)) {
                            if let Some((node, at)) = self.find_in(root, &p.node) {
                                self.gather(node, at, &mut skin);
                            }
                        }
                        if !skin.is_empty() {
                            let parts = self.finish(skin, false, &mut cache);
                            lib.pickaxes.insert(p.id.clone(), parts);
                        }
                    }
                } else {
                    for node in roots.iter().filter_map(|h| self.nodes.get(h)) {
                        self.gather_children(node, &mut raw);
                    }
                }
                let parts = self.finish(raw, false, &mut cache);
                if let Some(n) = WEAPON_MODELS.iter().find(|n| **n == name) {
                    lib.weapons.insert(n, parts);
                }
            }
        }
        lib
    }
}

#[allow(clippy::too_many_arguments)]
fn finish(
    mut commands: Commands,
    server: Res<AssetServer>,
    loading: Option<Res<Loading>>,
    setup: Res<MatchSetup>,
    mut models: Models,
    mut fixed: ResMut<Time<Fixed>>,
    mut text: Query<&mut Text, With<LoadingText>>,
    mut exit: MessageWriter<AppExit>,
    ui: Option<Res<crate::ui::Ui>>,
    ui_failed: Option<Res<crate::ui::UiFailed>>,
    (modes, flow): (
        Res<crate::external::GameModes>,
        Option<ResMut<crate::menu::Flow>>,
    ),
) {
    let Some(loading) = loading else { return };
    let Some(art) = &loading.art else { return };
    if ui.is_none() && ui_failed.is_none() {
        return; // the screens' sprites are part of the wait
    }
    let sprites = ui.iter().flat_map(|u| &u.sprites);
    let handles = art.models.iter().map(|(n, h)| (*n, h.id().untyped()));
    let handles = handles.chain(art.sounds.iter().map(|(n, h)| (*n, h.id().untyped())));
    let handles: Vec<_> = handles
        .chain(art.ground.iter().map(|h| (GROUND, h.id().untyped())))
        .chain(art.character.iter().flat_map(|c| {
            [
                (CHARACTER, c.gltf.id().untyped()),
                (CHARACTER, c.bytes.id().untyped()),
            ]
        }))
        .chain(art.skins.iter().map(|(_, h)| ("a skin", h.id().untyped())))
        .chain(art.maps.iter().map(|h| ("a map mesh or texture", h.id())))
        .chain(sprites.map(|h| ("a UI sprite", h.id().untyped())))
        .collect();
    let state = |id: UntypedAssetId| server.recursive_dependency_load_state(id);
    let pending = handles
        .iter()
        .filter(|&&(_, id)| {
            !matches!(
                state(id),
                RecursiveDependencyLoadState::Loaded | RecursiveDependencyLoadState::Failed(_)
            )
        })
        .count();
    commands.insert_resource(LoadProgress(
        1.0 - pending as f32 / handles.len().max(1) as f32,
    ));
    if pending > 0 {
        return;
    }
    for &(name, id) in &handles {
        if matches!(state(id), RecursiveDependencyLoadState::Failed(_)) {
            warn!("asset {name} failed to load; using a placeholder");
        }
    }
    let mut lib = models.library(art);
    let mut skins = Skins::new(art.data.skins.clone(), art.skin_paths.clone());
    for (id, handle) in &art.skins {
        skins.adopt(id, handle.clone());
    }
    commands.insert_resource(skins);
    commands.insert_resource(MapArt(art.maps.clone()));
    lib.sounds
        .retain(|_, h| server.load_state(h.id()).is_loaded());
    lib.character = art.character.clone().filter(|c| {
        server.load_state(c.gltf.id()).is_loaded() && server.load_state(c.bytes.id()).is_loaded()
    });
    if lib
        .ground
        .as_ref()
        .is_some_and(|h| !server.load_state(h.id()).is_loaded())
    {
        lib.ground = None;
    }

    let script = setup.script.as_ref();
    let steps = script.map(|s| s.steps.clone());
    // A scenario's champion, else the profile's (Task 16).
    let champion = script
        .and_then(|s| s.champion.as_deref())
        .or(setup.champion.as_deref())
        .unwrap_or_default();
    let mut data = art.data.clone();
    fixed.set_timestep_seconds(f64::from(data.player.time.fixed_delta_time));
    commands.insert_resource(Game {
        data: art.data.clone(),
    });
    if setup.menus {
        // The menus take it from here (`menu.rs`).
        for mut t in &mut text {
            t.0.clear();
        }
        commands.insert_resource(Keymap::from_actions(&art.data.input_actions));
        commands.insert_resource(lib);
        commands.remove_resource::<Loading>();
        return;
    }
    let joining = if let Some(url) = &setup.connect {
        info!("joining {url} as {:?}", setup.name);
        Joining::online(
            crate::net::connect(url),
            &data,
            &setup.name,
            (
                &art.skin,
                setup.pickaxe.as_deref().unwrap_or_default(),
                champion,
            ),
            url,
            "",
            None,
            steps,
        )
    } else {
        let mode = setup
            .mode
            .clone()
            .or_else(|| script.map(|s| s.mode.clone()))
            .unwrap_or_else(|| "Practice".into());
        let seed = setup.seed.or_else(|| script.map(|s| s.seed)).unwrap_or(0);
        if let Some(s) = script {
            s.configure(&mut data);
        }
        // `--mode <id>` of an external game mode: its base row in its own world.
        let external = modes
            .get(&mode)
            .filter(|_| data.modes.mode(&mode).is_none());
        if let Some(mut f) = flow {
            f.mode.clone_from(&mode);
        }
        let room_mode = external.map_or(mode.as_str(), |e| e.base.as_str());
        match Joining::offline(
            &data,
            room_mode,
            seed,
            steps,
            setup.netsim,
            &setup.name,
            (
                &art.skin,
                setup.pickaxe.as_deref().unwrap_or_default(),
                champion,
            ),
            external.and_then(|e| modes.setup(&e.id)),
        ) {
            Ok(mut j) => {
                info!("match: mode {mode}, seed {seed}");
                if let Some(level) = setup.champion_level {
                    j.champion_level(&data, champion, level);
                }
                j
            }
            Err(e) => {
                commands.remove_resource::<Loading>();
                return fail(&e, &mut text, &mut exit);
            }
        }
    };
    for mut t in &mut text {
        t.0 = match &joining.server {
            Some(url) => format!("Connecting to {url}..."),
            None => "Starting...".into(),
        };
    }
    commands.insert_resource(joining);
    commands.insert_resource(Keymap::from_actions(&art.data.input_actions));
    commands.insert_resource(lib);
    commands.remove_resource::<Loading>();
}

/// Waits for the match to be joined, then starts it; shows why if it cannot be.
fn join(
    mut commands: Commands,
    joining: Option<ResMut<Joining>>,
    mut text: Query<&mut Text, With<LoadingText>>,
    lockstep: Res<crate::scene::Lockstep>,
    screen: Query<Entity, With<LoadingText>>,
    setup: Res<MatchSetup>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mut joining) = joining else { return };
    if joining.poll() {
        commands.queue(|world: &mut World| {
            let Some(sim) = world.remove_resource::<Joining>().map(Joining::into_sim) else {
                return;
            };
            if let Some(a) = sim.world().avatar(sim.me) {
                *world.resource_mut::<Look>() = Look {
                    yaw: a.yaw,
                    pitch: a.pitch,
                };
            }
            world.insert_resource(sim);
        });
        // The text stays up ("Starting...") until the first frames have been drawn (`main.rs`).
        for mut t in &mut text {
            t.0 = "Starting...".into();
        }
        if lockstep.0 {
            for e in &screen {
                commands.entity(e).despawn();
            }
        }
    } else if let Status::Closed(why) = joining.status() {
        let why = format!("could not join: {why}");
        commands.remove_resource::<Joining>();
        if setup.menus {
            warn!("{why}");
            commands.insert_resource(JoinFailed(why));
        } else {
            fail(&why, &mut text, &mut exit);
        }
    }
}

pub struct BootPlugin;

impl Plugin for BootPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<TextFile>()
            .init_asset_loader::<TextLoader>()
            .init_asset::<GlbBytes>()
            .init_asset_loader::<GlbBytesLoader>()
            .add_systems(Boot, start)
            .add_systems(Startup, boot)
            .add_systems(Update, (texts_then_art, finish, join).chain());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty1v1_sim::World as SimWorld;

    #[test]
    fn manifest_rows_keep_name_and_path() {
        let m = manifest(r#"[(name: "audio/shot_ar", path: "audio/Rifle_SingleShot.ogg", source: "x", kind: Audio, note: "n"),
            (name: "player/character", path: "player/character.glb", source: "x", kind: SkinnedMesh, note: "n", optional: true)]"#).unwrap();
        assert_eq!(m["audio/shot_ar"], "audio/Rifle_SingleShot.ogg");
        assert_eq!(m["player/character"], "player/character.glb");
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn classic_kit_has_models() {
        let data = crate::sim::tests::data();
        let kit = SimWorld::new(&data, "Practice", 0).unwrap().cfg.kit;
        let models: Vec<_> = kit.iter().map(weapon_model).collect();
        assert_eq!(
            models,
            [
                "weapons/pickaxe",
                "weapons/shotgun",
                "weapons/assault_rifle",
                "weapons/sniper"
            ]
            .map(Some)
        );
    }

    // The web build has no folders to look at: `roots` returns fixed URLs there.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn assets_flag_wins_and_is_absolute() {
        let (assets, data) = roots(Some(Path::new("some/dir")), None);
        assert!(Path::new(&assets).is_absolute() && Path::new(&assets).ends_with("some/dir"));
        assert!(Path::new(&data).join("modes.ron").is_file(), "{data}");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn data_flag_wins_and_is_absolute() {
        let (_, data) = roots(None, Some(Path::new("other/data")));
        assert!(Path::new(&data).is_absolute() && Path::new(&data).ends_with("other/data"));
    }
}
