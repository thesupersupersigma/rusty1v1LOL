//! The original's game sounds and music (Task 18, `docs/port/client.md` "Audio (Task 18)"): `audio18/audio.ron` and
//! the clips next to it, written by `tools/scripts/audio_assets.py` from the MasterAudio sound groups and playlists of
//! the original's scenes. **Optional**: without the folder the game plays the classic kit's 18 clips
//! (`boot::SOUNDS`) for the sounds that have one, and no music.
//!
//! The original plays every sound by a MasterAudio group's name (`AudioManager.PlayClip`, `DEC/AudioManager.cs`) and
//! its music as MasterAudio playlists (`StartPlaylist`); the game-sound slider is `MasterVolumeLevel` (here Bevy's
//! `GlobalVolume`, `settings.rs`), the music slider `PlaylistMasterVolume` (here [`Music`], which sets its sinks'
//! volume itself). This module decides what plays when, from the sim's events, the match state, the menu flow and
//! the UI; `edit.rs` and `pieces.rs` call [`Sounds::play`] for the editor's and the build preview's own sounds.
//!
//! Loading stays out of the boot: `audio.ron` is read once the game has booted, its clips are fetched then (sound
//! effects) or when a song first plays (music).
use bevy::audio::{AudioSinkPlayback, Volume};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rusty1v1_sim::data::modes::{GameModeType, GameStartTransitionType};
use rusty1v1_sim::event::{DamageCause, Target};
use rusty1v1_sim::game::Phase as MatchPhase;
use rusty1v1_sim::player::Dive;
use rusty1v1_sim::SimEvent;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use crate::ability_art::{heard, SoundDef};
use crate::boot::{Game, Library, TextFile};
use crate::menu::{Flow, Phase as FlowPhase};
use crate::scene::{MainCamera, SceneSet};
use crate::sim::Sim;
use crate::ui::nav::Screen;
use crate::ui::{Clickable, Clicked};

const FILE: &str = "audio18/audio.ron";
/// Task 20's rules and clips (`tools/scripts/audio20_assets.py`), optional.
const FILE20: &str = "audio20/audio.ron";
/// `MainMenuBackgroundMusicController._playlistName` and `ResultScreenManager._playlistName` (`MainMenu.unity`, every
/// map scene).
const LOBBY: &str = "Lobby background";
/// `BRWaitingPhaseBackgroundMusicController._playlistName` (BR scenes) and LOL Ball's 26 s `TimeRemainingEvent`.
const PLATFORM: &str = "In-Game Platform Phase Background";
/// `ResultScreenManager._victoryClip` / `_returnToMenuClip` (guids `ddcc134c…` / `2915b7c1…`).
const VICTORY_SONG: &str = "VictoryMusic";
const MENU_SONG: &str = "JPMainLoopVersion";
/// `_audioFadeoutTimeOnStop` of both music controllers (0.5 in every scene).
const MUSIC_FADE: f32 = 0.5;
/// `GameStartingHUD._startCountingDownFrom` and `ClashUIController._startCountingDownFrom` (3 in every scene).
const COUNT_FROM: u32 = 3;
/// `TimerCounter._countdownStartTime` (10 in every scene).
const TIMER_COUNT_FROM: f32 = 10.0;
/// `LOLBallUIManager._timeRemainingEvents`: the one with a playlist (`LOLBall_City.unity`).
const BALL_MUSIC_AT: f32 = 26.0;
/// `OurPlayerDiveSoundsController` (BR scenes): `_playerFastDiveStrengthThreshold`, `_glideSoundLoopDelayAfterGlideStart`.
const FAST_DIVE: f32 = 0.3;
const GLIDE_LOOP_DELAY: f32 = 0.3;
/// `PlayerController.Mine`'s `FootStepTrigger` bones (`GameObject/PolyPlayer.prefab`).
const FEET: [&str; 2] = ["Ball_L", "Ball_R"];

/// `audio.ron` (field meanings: `audio_assets.py`).
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct AudioFile {
    pub sounds: HashMap<String, SoundDef>,
    pub playlists: HashMap<String, Vec<Song>>,
    /// Each weapon's `WeaponSoundSettings`, by `WeaponDef::id`.
    pub weapons: HashMap<String, WeaponSounds>,
    pub footsteps: Footsteps,
    /// MasterAudio `crossFadeTime` (playlists use the master setting, `crossfadeMode` 0).
    pub crossfade: f32,
    /// From `audio20/audio.ron` (Task 20): each group's play rules, the buses' voice limits, per weapon what its
    /// `WeaponSoundSettings` do not say, the Seeker lock-on HUD's groups.
    #[serde(skip)]
    pub rules: HashMap<String, Rules>,
    #[serde(skip)]
    pub buses: HashMap<String, Bus>,
    #[serde(skip)]
    pub extras: HashMap<String, WeaponExtras>,
    #[serde(skip)]
    pub lock_on: LockOn,
}

/// `audio20/audio.ron` (field meanings: `audio20_assets.py`).
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Audio20 {
    pub version: u32,
    pub sounds: HashMap<String, SoundDef>,
    pub rules: HashMap<String, Rules>,
    pub buses: HashMap<String, Bus>,
    pub weapons: HashMap<String, WeaponExtras>,
    pub lock_on: LockOn,
    pub footsteps: Footsteps,
}

/// What a weapon plays beyond `WeaponSoundSettings`: one shot sound while it fires (`ContinuousWeaponEffects`), the
/// trail shot (`HitscanWeaponEffects._trailShotSound` with `UseTrailEffect`), the railgun's `_chargeUpSound` and
/// `_fireSound`.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct WeaponExtras {
    pub continuous: bool,
    pub trail_shot: String,
    pub charge: String,
    pub fire: String,
}

/// `SeekerLockOnHUD`: `_lockingOnSound` (played `_lockingOnSoundCount` times over the lock-on), `_lockedOnSound`.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct LockOn {
    pub locking: String,
    pub locked: String,
    pub count: u32,
}

#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Song {
    pub name: String,
    pub clip: String,
    pub volume: f32,
    pub looped: bool,
}

/// Group names; "" is `AudioClipType.None` (no sound).
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct WeaponSounds {
    pub swap: String,
    pub shoot: String,
    pub empty: String,
    pub reload: String,
    pub zoom_in: String,
    pub zoom_out: String,
    pub hit: String,
    pub pickup: String,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Footsteps {
    pub cooldown: f32,
    pub volume: f32,
    pub volume_me: f32,
    pub feet: Vec<Foot>,
    /// `_stepLayers` by name (`audio20/`; empty in `audio18/`).
    pub layers: Vec<String>,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Foot {
    pub bone: String,
    pub radius: f32,
    /// The sphere's `m_Center` in the bone's frame (Unity space; `audio20/`).
    pub center: [f32; 3],
}

/// The classic kit's clips (`boot::SOUNDS`) standing in for the groups they were taken from (`docs/port/assets.md`
/// "Audio") when `audio18/` is missing.
const CLASSIC: [(&str, &[&str]); 15] = [
    ("SingleShotNineMillimeterPistol", &["audio/shot_pistol"]),
    ("SingleShotAssaultRifle", &["audio/shot_ar"]),
    ("SingleShotShotgun", &["audio/shot_shotgun"]),
    ("SingleShotSniper", &["audio/shot_sniper"]),
    (
        "MeleeSwing",
        &["audio/melee_swing_1", "audio/melee_swing_2"],
    ),
    ("MeleeHit", &["audio/melee_hit"]),
    ("BulletHitEffect", &["audio/hit_body"]),
    ("HeadShotEffect", &["audio/hit_head"]),
    (
        "BulletHitBuilding",
        &["audio/hit_building_1", "audio/hit_building_2"],
    ),
    ("BulletHitMe", &["audio/hit_me_1", "audio/hit_me_2"]),
    ("BuildingPlace", &["audio/build_place"]),
    ("BuildingDestruction", &["audio/build_destroy"]),
    ("EditStart", &["audio/edit_start"]),
    ("EditTile", &["audio/edit_tile"]),
    ("EditFinish", &["audio/edit_finish"]),
];

/// The sounds once loaded, and where they are heard from.
#[derive(Resource, Default)]
pub struct GameAudio {
    /// Shared so a system can read it while it plays sounds.
    pub file: Arc<AudioFile>,
    clips: HashMap<String, Handle<AudioSource>>,
    /// The camera this frame: 3D sounds are heard from it.
    listener: Vec3,
    seed: u32,
    loading: Option<Handle<TextFile>>,
    loading20: Option<Handle<TextFile>>,
    /// MasterAudio's voices (Task 20), the time and frame they are counted in.
    voices: Voices,
    now: f32,
    frame: u64,
}

/// Plays sound groups: what systems ask for a sound with.
#[derive(SystemParam)]
pub struct Sounds<'w> {
    audio: ResMut<'w, GameAudio>,
    lib: Option<Res<'w, Library>>,
    server: Res<'w, AssetServer>,
}

impl Sounds<'_> {
    /// Plays group `name` (`MasterAudio.PlaySound`): at `at` in 3D (heard from the camera with the group's rolloff),
    /// or 2D; `scale` is the call's volume (`PlayClip(.., volume)`). A looped group's entity is returned for its
    /// owner to despawn; a one-shot despawns itself. Unknown names and "" play nothing.
    pub fn play(
        &mut self,
        commands: &mut Commands,
        name: &str,
        at: Option<Vec3>,
        scale: f32,
    ) -> Option<Entity> {
        if name.is_empty() {
            return None;
        }
        let a = &mut *self.audio;
        a.seed = a.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let pick = (a.seed >> 16) as usize;
        let mut seed = a.seed;
        let mut random = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        // The proof a sound was asked for in headless runs (no audio device): `RUST_LOG=rusty1v1::audio=debug`.
        debug!("sound {name}");
        let mut chosen = None;
        let (source, volume, looped, pitch) = if let Some(def) = a.file.sounds.get(name) {
            // MasterAudio's rules (looping groups are their owners': they start and stop them).
            let rules = a.file.rules.get(name).filter(|_| !def.looped);
            let (i, pitch, random_volume) = match rules {
                Some(r) => {
                    let p = a.voices.pick(
                        name,
                        r,
                        &a.file.buses,
                        a.now,
                        a.frame,
                        a.listener,
                        &mut random,
                    )?;
                    for e in &p.stop {
                        commands.entity(*e).try_despawn();
                    }
                    chosen = Some((
                        p.source,
                        r.variations.get(p.variation).map_or(0.0, |v| v.length),
                    ));
                    (p.variation, p.pitch, p.volume)
                }
                None => (pick % def.clips.len().max(1), 1.0, None),
            };
            let clip = def.clips.get(i)?;
            let source = a
                .clips
                .entry(clip.clone())
                .or_insert_with(|| self.server.load(clip.clone()))
                .clone();
            let d = at.map(|p| p.distance(a.listener));
            let base = def.volumes.get(i).copied().unwrap_or(1.0);
            let v = random_volume.map_or(base, |(mode, r)| if mode == 0 { base + r } else { r });
            let v = volume(def, i, scale, d) * if base > 0.0 { v / base } else { 1.0 };
            (source, v, def.looped, pitch)
        } else {
            let (_, names) = CLASSIC.iter().find(|c| c.0 == name)?;
            let (source, v) = self.lib.as_ref()?.sound(names[pick % names.len()])?;
            (source, v * scale, false, 1.0)
        };
        let mode = if looped {
            PlaybackSettings::LOOP
        } else {
            PlaybackSettings::DESPAWN
        };
        let e = commands
            .spawn((
                AudioPlayer::new(source),
                mode.with_volume(Volume::Linear(volume)).with_speed(pitch),
            ))
            .id();
        if let Some((s, length)) = chosen {
            a.voices
                .started(name, s, e, a.now, length / pitch.max(0.01), at);
        }
        // `PlaySoundAtVolume`: the linked start groups play with it.
        let linked = (a.file.rules.get(name))
            .map(|r| linked(&r.start_linked, r.start_one, pick))
            .unwrap_or_default();
        for g in linked {
            self.play(commands, &g, at, scale);
        }
        Some(e)
    }

    /// Stops `entity`, a voice of group `name`, and plays its linked end groups at `at`
    /// (`SoundGroupVariation.Stop` → `PlayEndLinkedGroups`).
    pub fn stop(&mut self, commands: &mut Commands, name: &str, entity: Entity, at: Option<Vec3>) {
        commands.entity(entity).try_despawn();
        let a = &mut *self.audio;
        a.seed = a.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let pick = (a.seed >> 16) as usize;
        let linked = (a.file.rules.get(name))
            .map(|r| linked(&r.end_linked, r.end_one, pick))
            .unwrap_or_default();
        for g in linked {
            self.play(commands, &g, at, 1.0);
        }
    }

    pub fn file(&self) -> Arc<AudioFile> {
        self.audio.file.clone()
    }
}

/// The linked groups to play: all of them, or the `pick`-th (modulo) when only one at random plays.
pub fn linked(groups: &[String], one: bool, pick: usize) -> Vec<String> {
    match (one, groups.len()) {
        (_, 0) => Vec::new(),
        (true, n) => vec![groups[pick % n].clone()],
        (false, _) => groups.to_vec(),
    }
}

/// A group's volume for variation `i` heard `d` metres away (`None`: 2D): the group's volume (x its bus) x the
/// variation's x the call's x Unity's rolloff blended by the spatial blend.
pub fn volume(def: &SoundDef, i: usize, scale: f32, d: Option<f32>) -> f32 {
    let variation = def.volumes.get(i).copied().unwrap_or(1.0);
    def.volume * variation * scale * d.map_or(1.0, |d| heard(def, d))
}

// ------------------------------------------------------------------------------------------------------------ voices

/// A MasterAudio group's play rules (`MasterAudioGroup`; `audio20_assets.py`): `limitMode` 0 none, 1 frame-based
/// (`limitPerXFrames`), 2 time-based (`minimumTimeBetween`); `voiceLimitCount` when `limitPolyphony` (0: off);
/// `retriggerPercentage`; `curVariationSequence` 0 randomized, 1 top to bottom; `useNoRepeatRefill`; the bus;
/// the variations in `clips` order.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Rules {
    pub limit_mode: u8,
    pub per_frames: u32,
    pub min_time: f32,
    pub polyphony: u32,
    pub retrigger: u32,
    pub sequence: u8,
    pub no_repeat: bool,
    /// Linked groups (`childSoundGroups`, `endLinkedGroups`): played with it, and when it stops; all, or one at
    /// random (`start_one`, `end_one`).
    pub start_linked: Vec<String>,
    pub end_linked: Vec<String>,
    pub start_one: bool,
    pub end_one: bool,
    pub bus: String,
    pub variations: Vec<Variation>,
}

/// A `SoundGroupVariation`: `weight` (its clones: voices), random pitch (`randomPitchMode` 0 added to the clip's
/// pitch 1, 1 instead of it) and volume (0 added to the variation's volume, 1 instead), `probabilityToPlay`, the
/// clip's length in seconds.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Variation {
    pub weight: u32,
    pub random_pitch: bool,
    pub pitch_mode: u8,
    pub pitch_min: f32,
    pub pitch_max: f32,
    pub random_volume: bool,
    pub volume_mode: u8,
    pub volume_min: f32,
    pub volume_max: f32,
    pub probability: u32,
    pub length: f32,
}

/// A bus's `voiceLimit` (0 or less: none) and `busVoiceLimitExceededMode` (0 do not play, 1 stop the oldest, 2 the
/// farthest, 3 the least important).
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Bus {
    pub voices: i32,
    pub mode: u8,
}

impl Rules {
    /// The group's sources: each variation `weight` times (`MasterAudio.Awake` clones them).
    fn sources(&self) -> Vec<usize> {
        let w = |v: &Variation| v.weight.max(1) as usize;
        (self.variations.iter().enumerate())
            .flat_map(|(i, v)| std::iter::repeat_n(i, w(v)))
            .collect()
    }
}

/// A voice playing: its source, entity, when it started and ends, where.
#[derive(Clone, Debug)]
struct Playing {
    source: usize,
    entity: Entity,
    start: f32,
    end: f32,
    at: Option<Vec3>,
}

#[derive(Default, Debug)]
struct GroupState {
    bus: String,
    /// `_randomizer`: the sources still to play before the pool refills.
    pool: Vec<usize>,
    last: Option<usize>,
    playing: Vec<Playing>,
    last_time: Option<f32>,
    last_frame: Option<u64>,
}

/// The voices MasterAudio plays, per group (`MasterAudio.PlaySoundAtVolume`).
#[derive(Default, Debug)]
pub struct Voices {
    groups: HashMap<String, GroupState>,
}

/// What [`Voices::pick`] chose: the variation and its source, the pitch, the random volume (mode, value) and the
/// voices to stop for it.
#[derive(Debug, PartialEq)]
pub struct Pick {
    pub variation: usize,
    pub source: usize,
    pub pitch: f32,
    pub volume: Option<(u8, f32)>,
    pub stop: Vec<Entity>,
}

impl Voices {
    /// Which source of group `name` plays now, or none: `IsReplayLimited`, `IsGroupPolyphonyLimited` (a voice past
    /// `retriggerPercentage` of its clip is restarted, else nothing plays), the bus's voice limit (nothing, or
    /// its oldest or farthest voice stops; the least important **(inferred)** as the oldest), then the pool: the
    /// next source of the shuffled sources (refilled when empty, not starting with the last one played under
    /// `useNoRepeatRefill`; in order top to bottom), skipping a source still playing below the retrigger
    /// percentage (`TryPlayVariationOrOtherMatches`), its `probabilityToPlay`, its random pitch and volume.
    #[allow(clippy::too_many_arguments)]
    pub fn pick(
        &mut self,
        name: &str,
        r: &Rules,
        buses: &HashMap<String, Bus>,
        now: f32,
        frame: u64,
        listener: Vec3,
        random: &mut impl FnMut() -> f32,
    ) -> Option<Pick> {
        for g in self.groups.values_mut() {
            g.playing.retain(|p| p.end > now);
        }
        let sources = r.sources();
        if sources.is_empty() {
            return None;
        }
        // The bus's voices, and the one to stop when it is full.
        let mut bus_stop: Option<(String, Entity)> = None;
        if let Some(b) = buses
            .get(&r.bus)
            .filter(|b| b.voices > 0 && !r.bus.is_empty())
        {
            let on_bus = || {
                (self.groups.iter())
                    .filter(|(_, g)| g.bus == r.bus)
                    .flat_map(|(n, g)| g.playing.iter().map(move |p| (n, p)))
            };
            if on_bus().count() as i32 >= b.voices {
                let far = |p: &Playing| p.at.map_or(0.0, |a| a.distance(listener));
                let victim = match b.mode {
                    0 => return None,
                    2 => on_bus().max_by(|x, y| far(x.1).total_cmp(&far(y.1))),
                    _ => on_bus().min_by(|x, y| x.1.start.total_cmp(&y.1.start)),
                };
                bus_stop = victim.map(|(n, p)| (n.clone(), p.entity));
            }
        }
        let g = self.groups.entry(name.to_owned()).or_default();
        g.bus.clone_from(&r.bus);
        match r.limit_mode {
            1 if g
                .last_frame
                .is_some_and(|f| frame.saturating_sub(f) < u64::from(r.per_frames)) =>
            {
                return None
            }
            2 if r.min_time > 0.0 && g.last_time.is_some_and(|t| now < t + r.min_time) => {
                return None
            }
            _ => {}
        }
        let played = |p: &Playing| {
            let len = p.end - p.start;
            if len > 0.0 {
                (now - p.start) / len * 100.0
            } else {
                100.0
            }
        };
        let retrigger = r.retrigger as f32;
        let mut first: Option<usize> = None;
        if r.polyphony > 0 && g.playing.len() >= r.polyphony as usize {
            first = Some(g.playing.iter().find(|p| played(p) >= retrigger)?.source);
        }
        if sources.len() == 1 {
            first = Some(0);
        }
        if g.pool.is_empty() {
            refill(g, &sources, r, random);
        }
        let from_pool = first.is_none();
        let mut order: Vec<usize> = first.into_iter().collect();
        if from_pool {
            order.extend(g.pool.iter().copied());
        }
        let mut chosen = None;
        for (k, &s) in order.iter().enumerate() {
            if k == 0 {
                let v = &r.variations[sources[s]];
                if v.probability < 100 && random() * 100.0 >= v.probability as f32 {
                    return None;
                }
            }
            let busy = g.playing.iter().any(|p| {
                p.source == s
                    && bus_stop.as_ref().is_none_or(|b| b.1 != p.entity)
                    && played(p) < retrigger
            });
            if !busy {
                chosen = Some(s);
                break;
            }
        }
        let s = chosen?;
        let mut stop: Vec<Entity> = g
            .playing
            .iter()
            .filter(|p| p.source == s)
            .map(|p| p.entity)
            .collect();
        g.playing.retain(|p| p.source != s);
        if from_pool {
            g.pool.retain(|&x| x != s);
        }
        g.last = Some(s);
        if g.pool.is_empty() {
            refill(g, &sources, r, random);
        }
        g.last_time = Some(now);
        g.last_frame = Some(frame);
        if let Some((n, e)) = bus_stop {
            stop.push(e);
            if let Some(b) = self.groups.get_mut(&n) {
                b.playing.retain(|p| p.entity != e);
            }
        }
        let v = &r.variations[sources[s]];
        let between = |lo: f32, hi: f32, k: f32| lo + (hi - lo) * k;
        let pitch = if v.random_pitch {
            let p = between(v.pitch_min, v.pitch_max, random());
            if v.pitch_mode == 0 {
                1.0 + p
            } else {
                p
            }
        } else {
            1.0
        };
        let volume = v
            .random_volume
            .then(|| (v.volume_mode, between(v.volume_min, v.volume_max, random())));
        Some(Pick {
            variation: sources[s],
            source: s,
            pitch,
            volume,
            stop,
        })
    }

    /// A voice of `name` began on source `source` as `entity` and lasts `length` seconds.
    pub fn started(
        &mut self,
        name: &str,
        source: usize,
        entity: Entity,
        now: f32,
        length: f32,
        at: Option<Vec3>,
    ) {
        if length > 0.0 {
            let g = self.groups.entry(name.to_owned()).or_default();
            g.playing.push(Playing {
                source,
                entity,
                start: now,
                end: now + length,
                at,
            });
        }
    }
}

/// `RefillSoundGroupPool`: every source again, shuffled (top to bottom: in order); with `useNoRepeatRefill` the
/// source played last does not come first.
fn refill(g: &mut GroupState, sources: &[usize], r: &Rules, random: &mut impl FnMut() -> f32) {
    g.pool = (0..sources.len()).collect();
    if r.sequence == 1 {
        return;
    }
    for i in (1..g.pool.len()).rev() {
        let j = ((random() * (i + 1) as f32) as usize).min(i);
        g.pool.swap(i, j);
    }
    if r.no_repeat && g.pool.len() > 1 && g.pool.first() == g.last.as_ref() {
        let n = g.pool.len() - 1;
        g.pool.swap(0, n);
    }
}

/// `WeaponEffectsUtils.GetAttackHitClipType` for a hit of mine: buildings, props and barriers sound as a building;
/// a player with armor as a shield hit, or its break when the damage takes all of it (`PlayerController.TakeDamage`:
/// `CurrentArmor - Damage <= 0`); without armor as a body or head shot.
pub fn hit_sound(target: &Target, armor_before: i32, damage: i32, headshot: bool) -> &'static str {
    match target {
        // `HitType.Building`, `Prop`, `Barrier` (the decoy is a barrier; constructs **(inferred)** the same).
        Target::Piece(_) | Target::Prop(_) | Target::Construct(_) | Target::Decoy(_) => {
            "BulletHitBuilding"
        }
        Target::Avatar(_) if armor_before > 0 => {
            if armor_before - damage <= 0 {
                "ShieldBreak"
            } else {
                "BulletHitShield"
            }
        }
        Target::Avatar(_) if headshot => "HeadShotEffect",
        Target::Avatar(_) => "BulletHitEffect",
        Target::World => "",
    }
}

/// A weapon's shot group without `audio18/`: its type's classic clip (the 18-clip kit's choice).
fn classic_shot(def: &rusty1v1_sim::data::combat::WeaponDef) -> &'static str {
    use rusty1v1_sim::data::combat::WeaponType;
    match def.weapon_type {
        WeaponType::Melee => "MeleeSwing",
        WeaponType::Shotgun => "SingleShotShotgun",
        WeaponType::SniperRifle => "SingleShotSniper",
        WeaponType::Pistol => "SingleShotNineMillimeterPistol",
        _ => "SingleShotAssaultRifle",
    }
}

/// `SeekerLockOnHUD.PlayLockingOnSound`: how many locking-on sounds have played `held` seconds into a lock-on of
/// `time` seconds: one at once, then one every `time / count` while not locked.
pub fn lock_beeps(held: f32, time: f32, count: u32) -> u32 {
    if count == 0 || time <= 0.0 {
        return 0;
    }
    let interval = time / count as f32;
    // The k-th sound (from 0) plays at k x interval, which is before the lock for k < count.
    ((held / interval).floor() as u32 + 1).min(count)
}

/// A countdown's tick (`GameStartingHUD.Update`, `ClashUIController`, `TimerCounter`): the shown number changed to
/// one in `1..=from`.
pub fn tick(prev: Option<u32>, now: u32, from: u32) -> bool {
    prev != Some(now) && (1..=from).contains(&now)
}

/// `LOLBallSoundManager.OnBallPickedUp`: the group for `team` taking the ball while `owner` had it last.
pub fn ball_pick(owner: Option<u8>, team: Option<u8>, mine: Option<u8>, me: bool) -> &'static str {
    if team == owner {
        return if me { "LOLBallYouHaveBall" } else { "" };
    }
    if me {
        "LOLBallYouHaveBall"
    } else if team.is_some() && team == mine {
        "LOLBallAllyHasBall"
    } else {
        "LOLBallEnemyHasBall"
    }
}

/// A sound effects' counter other modules bump without the ECS (`account.rs`'s claims).
static CLAIMS: AtomicU32 = AtomicU32::new(0);

/// A reward claim was sent (quests, battle pass, events: `ChallengeScreenItem._claimSoundFX`,
/// `BattlePassScreenManager._claimAndPurchaseSound`, both `Success1`).
pub fn claimed() {
    CLAIMS.fetch_add(1, Ordering::Relaxed);
}

// ------------------------------------------------------------------------------------------------------------- music

/// One song playing (or fading): MasterAudio's `PlaylistController` crossfades between two.
#[derive(Debug, Clone, PartialEq)]
pub struct Voice {
    pub song: Song,
    pub entity: Option<Entity>,
    pub gain: f32,
    /// Where the gain goes, and how fast (per second).
    pub target: f32,
    pub rate: f32,
}

/// The playlist controller (`AudioManager`'s playlist calls): the voices, the current one last.
#[derive(Resource, Debug, Default)]
pub struct Music {
    pub voices: Vec<Voice>,
    pub playlist: String,
    pub queued: Option<String>,
    /// Voices taken off, for the system to despawn.
    pub gone: Vec<Entity>,
}

impl Music {
    /// `IsPlaylistPlaying`.
    pub fn playing(&self) -> bool {
        self.current().is_some()
    }

    pub fn current(&self) -> Option<&str> {
        self.voices
            .last()
            .filter(|v| v.target > 0.0)
            .map(|v| v.song.name.as_str())
    }

    /// `StartPlaylist` (from its first song: `isShuffle` 0) / `StartPlaylistOnClip`: crossfades from what plays.
    pub fn start(&mut self, file: &AudioFile, playlist: &str, song: Option<&str>) {
        let Some(songs) = file.playlists.get(playlist) else {
            return;
        };
        let Some(s) = songs
            .iter()
            .find(|s| song.is_none_or(|n| s.name == n))
            .cloned()
        else {
            return;
        };
        self.playlist = playlist.to_owned();
        self.queued = None;
        self.switch(s, file.crossfade);
    }

    /// `QueuePlaylistClip`: the song after the current one ends.
    pub fn queue(&mut self, song: &str) {
        self.queued = Some(song.to_owned());
    }

    /// `StopPlaylist(fade)` (`FadeToVolume(0, fade)`, then stop) and `StopPlaylistImmediately` (0).
    pub fn stop(&mut self, fade: f32) {
        for v in &mut self.voices {
            v.target = 0.0;
            v.rate = if fade > 0.0 {
                v.gain / fade
            } else {
                f32::INFINITY
            };
        }
        self.queued = None;
    }

    fn switch(&mut self, song: Song, crossfade: f32) {
        let fading = self.playing() && crossfade > 0.0;
        for v in &mut self.voices {
            v.target = 0.0;
            v.rate = if fading {
                1.0 / crossfade
            } else {
                f32::INFINITY
            };
        }
        // The first song comes in at once (`fadeInFirstSong` 0); a song replacing another crossfades in.
        let (gain, rate) = if fading {
            (0.0, 1.0 / crossfade)
        } else {
            (1.0, 0.0)
        };
        self.voices.push(Voice {
            song,
            entity: None,
            gain,
            target: 1.0,
            rate,
        });
    }

    /// The current song ended (non-looping): the queued song, else the next of the playlist (`isAutoAdvance` 1,
    /// `loopPlaylist` 1).
    pub fn ended(&mut self, file: &AudioFile) {
        let Some(last) = self.voices.pop() else {
            return;
        };
        self.gone.extend(last.entity);
        let songs = file
            .playlists
            .get(&self.playlist)
            .map_or(&[][..], Vec::as_slice);
        let next = match self.queued.take() {
            Some(q) => songs.iter().find(|s| s.name == q),
            None => songs
                .iter()
                .position(|s| s.name == last.song.name)
                .and_then(|i| songs.get((i + 1) % songs.len())),
        };
        if let Some(s) = next.cloned() {
            self.voices.push(Voice {
                song: s,
                entity: None,
                gain: 1.0,
                target: 1.0,
                rate: 0.0,
            });
        }
    }

    /// Moves every gain `dt` seconds on; silent voices that were stopping go.
    pub fn step(&mut self, dt: f32) {
        for v in &mut self.voices {
            let d = v.rate * dt;
            v.gain = if v.gain < v.target {
                (v.gain + d).min(v.target)
            } else {
                (v.gain - d).max(v.target)
            };
        }
        let (keep, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.voices)
            .into_iter()
            .partition(|v| v.target > 0.0 || v.gain > 0.0);
        self.voices = keep;
        self.gone.extend(gone.into_iter().filter_map(|v| v.entity));
    }
}

// ----------------------------------------------------------------------------------------------------------- systems

fn start(
    server: Res<AssetServer>,
    game: Option<Res<Game>>,
    mut audio: ResMut<GameAudio>,
    mut started: Local<bool>,
) {
    if *started || game.is_none() {
        return;
    }
    *started = true;
    audio.loading = Some(server.load(FILE));
    audio.loading20 = Some(server.load(FILE20));
}

fn finish(server: Res<AssetServer>, files: Res<Assets<TextFile>>, mut audio: ResMut<GameAudio>) {
    let (Some(h), Some(h20)) = (audio.loading.clone(), audio.loading20.clone()) else {
        return;
    };
    if server.load_state(h.id()).is_loading() || server.load_state(h20.id()).is_loading() {
        return;
    }
    audio.loading = None;
    audio.loading20 = None;
    let Some(mut file) = files.get(&h).and_then(|f| {
        ron::from_str::<AudioFile>(&f.0)
            .map_err(|e| warn!("{FILE}: {e}"))
            .ok()
    }) else {
        info!("no {FILE} (tools/scripts/audio_assets.py): the classic kit's sounds only, no music");
        return;
    };
    // Clips are named from the asset root on (each file's are relative to its folder).
    let rooted = |sounds: &mut HashMap<String, SoundDef>, folder: &str| {
        for def in sounds.values_mut() {
            for c in &mut def.clips {
                *c = format!("{folder}/{c}");
            }
        }
    };
    rooted(&mut file.sounds, "audio18");
    match files.get(&h20).and_then(|f| {
        ron::from_str::<Audio20>(&f.0)
            .map_err(|e| warn!("{FILE20}: {e}"))
            .ok()
    }) {
        Some(mut more) => {
            rooted(&mut more.sounds, "audio20");
            file.sounds.extend(more.sounds);
            (file.rules, file.buses, file.extras, file.lock_on) =
                (more.rules, more.buses, more.weapons, more.lock_on);
            if !more.footsteps.feet.is_empty() {
                file.footsteps = more.footsteps;
            }
        }
        None => {
            info!("no {FILE20} (tools/scripts/audio20_assets.py): no voice limits or random pitch")
        }
    }
    // The sound effects now (small, wanted at once); songs when they first play.
    for def in file.sounds.values() {
        for c in &def.clips {
            audio
                .clips
                .entry(c.clone())
                .or_insert_with(|| server.load(c.clone()));
        }
    }
    info!(
        "{FILE}: {} sounds, {} playlists, {} weapons",
        file.sounds.len(),
        file.playlists.len(),
        file.weapons.len()
    );
    audio.file = Arc::new(file);
}

fn listen(
    camera: Option<Single<&GlobalTransform, With<MainCamera>>>,
    time: Res<Time>,
    mut audio: ResMut<GameAudio>,
) {
    audio.now = time.elapsed_secs();
    audio.frame += 1;
    if let Some(c) = camera {
        audio.listener = c.translation();
    }
}

/// Per match: what the polled state was last frame, the looping sounds and who had the ball.
#[derive(Default)]
struct Seen {
    tick: Option<u64>,
    count: Option<u32>,
    timer: Option<u32>,
    showdown: bool,
    ball_music: bool,
    ball_owner: Option<u8>,
    aiming: bool,
    dive: Dive,
    fast: bool,
    glide_in: Option<f32>,
    dive_loops: Vec<Entity>,
    reloads: HashMap<u32, Entity>,
    fuses: Vec<bool>,
    /// A continuous weapon's shot sound per player: its entity, the last shot, the delay to stop, its group.
    streams: HashMap<u32, (Entity, f32, f32, String)>,
    /// The railgun's charge per player.
    charges: HashMap<u32, Entity>,
    /// My Seeker's lock (target, start tick), its locking-on sounds played and the locked sound.
    lock: Option<(u32, u64)>,
    beeps: u32,
    locked: bool,
}

/// The sim's events and the match's state as sounds (`DEC` call sites in `docs/port/client.md` "Audio (Task 18)").
#[allow(clippy::too_many_arguments)]
fn events(
    mut commands: Commands,
    sim: Res<Sim>,
    time: Res<Time>,
    mut sounds: Sounds,
    mut music: ResMut<Music>,
    mut seen: Local<Seen>,
) {
    let w = sim.world();
    let me = sim.me;
    // A new match (or a reconnect that went back in time): start over.
    if seen.tick.is_some_and(|t| w.tick < t) {
        stop_loops(&mut commands, &mut seen);
        stop_weapons(&mut commands, &mut seen);
        *seen = Seen::default();
    }
    let first = seen.tick.is_none();
    seen.tick = Some(w.tick);
    let now = time.elapsed_secs();
    let pos = |id: u32| w.avatar(id).map(|a| a.pos);
    let mine = w.avatar(me);
    let my_pos = mine.map(|a| a.pos);
    let weapon = |player: u32, slot: u8| {
        let a = w.avatar(player)?;
        w.cfg.kit.get(a.weapons.get(usize::from(slot))?.def)
    };
    let file = sounds.file();
    let file = &*file;
    // By id: `audio_assets.py` keys the table by `WeaponStats.Id` (B-19: it was looked up by the asset's name).
    let sfx = |def: &rusty1v1_sim::data::combat::WeaponDef| file.weapons.get(&def.id).cloned();
    let extras = |def: &rusty1v1_sim::data::combat::WeaponDef| file.extras.get(&def.id);
    let mode = &w.cfg.mode;
    let team = |id: u32| w.game.as_ref().and_then(|g| g.team_of(id));
    let mut piece_hit: Option<Vec3> = None;
    let platform = mode.game_start_transition_type == GameStartTransitionType::Countdown;
    for e in &sim.events {
        match e {
            SimEvent::ShotFired { player, slot, .. } => {
                let Some(def) = weapon(*player, *slot) else {
                    continue;
                };
                let x = extras(def);
                let name = match (sfx(def), x) {
                    // `HitscanWeaponEffects.PlayFireSoundEffects` with `UseTrailEffect`.
                    (_, Some(x)) if !x.trail_shot.is_empty() => x.trail_shot.clone(),
                    (Some(s), _) => s.shoot,
                    (None, _) => classic_shot(def).to_owned(),
                };
                if x.is_some_and(|x| x.continuous) {
                    // `ContinuousWeaponEffects`: one shot sound while it fires, stopped two shot intervals after
                    // the last shot (`StopEffectsAfterDelay(DelayBetweenShots * 2)`).
                    let delay = rusty1v1_sim::combat::fire_interval(def) * 2.0;
                    match seen.streams.get_mut(player) {
                        Some(s) => s.1 = now,
                        None => {
                            if let Some(e) = sounds.play(&mut commands, &name, pos(*player), 1.0) {
                                seen.streams.insert(*player, (e, now, delay, name.clone()));
                            }
                        }
                    }
                } else {
                    sounds.play(&mut commands, &name, pos(*player), 1.0);
                }
                // `RailgunWeaponEffects.PlayRailgunShotEffects`: `_fireSound` at the fire origin as well.
                if let Some(x) = x.filter(|x| !x.fire.is_empty()) {
                    sounds.play(&mut commands, &x.fire, pos(*player), 1.0);
                }
            }
            // `WeaponsController.TryFireWeapon` on an empty magazine with no ammo left: `PlayEmptyClipEffects`, the
            // weapon's `EmptyClipSound` at its attack source.
            SimEvent::DryFire { player, slot } => {
                if let Some(s) = weapon(*player, *slot).and_then(sfx) {
                    sounds.play(&mut commands, &s.empty, pos(*player), 1.0);
                }
            }
            // `RailgunWeaponEffects.ToggleBeamState`: the charge plays while the railgun channels.
            SimEvent::ChannelStarted { player, slot } => {
                let def = weapon(*player, *slot);
                let charge = def
                    .filter(|d| d.channel_type == rusty1v1_sim::data::combat::ChannelType::Railgun)
                    .and_then(extras)
                    .map(|x| x.charge.clone());
                if let Some(e) =
                    charge.and_then(|c| sounds.play(&mut commands, &c, pos(*player), 1.0))
                {
                    if let Some(old) = seen.charges.insert(*player, e) {
                        commands.entity(old).try_despawn();
                    }
                }
            }
            SimEvent::ChannelEnded { player, .. } => {
                if let Some(e) = seen.charges.remove(player) {
                    commands.entity(e).try_despawn();
                }
            }
            SimEvent::Hit {
                shooter,
                slot,
                target,
                point,
                headshots,
                damage,
                ..
            } => {
                let def = weapon(*shooter, *slot);
                // `WeaponEffects.PlayHitSound`: the weapon's own hit sound at its user, then (mine) the hit's kind.
                let own = match def.map(|d| (sfx(d), d)) {
                    Some((Some(s), _)) => s.hit,
                    Some((None, d)) if rusty1v1_sim::combat::is_melee(d) => "MeleeHit".into(),
                    _ => String::new(),
                };
                sounds.play(&mut commands, &own, pos(*shooter), 1.0);
                if *shooter != me {
                    continue;
                }
                if matches!(target, Target::Piece(_)) {
                    piece_hit = Some(*point);
                }
                // The armor before this hit: what its `Damaged` left plus what it took.
                let armor = match target {
                    Target::Avatar(v) => sim
                        .events
                        .iter()
                        .find_map(|e| match e {
                            SimEvent::Damaged {
                                victim,
                                armor,
                                armor_lost,
                                ..
                            } if victim == v => Some(armor + armor_lost),
                            _ => None,
                        })
                        .or_else(|| w.avatar(*v).map(|a| a.armor))
                        .unwrap_or(0),
                    _ => 0,
                };
                sounds.play(
                    &mut commands,
                    hit_sound(target, armor, *damage, *headshots > 0),
                    None,
                    1.0,
                );
            }
            // `PlayerHealth.TakeDamage` / `ApplyHit`: any damage to me but the storm's and the bleed's.
            SimEvent::Damaged {
                victim,
                cause,
                health_lost,
                armor_lost,
                ..
            } if *victim == me
                && health_lost + armor_lost > 0
                && !matches!(cause, DamageCause::Storm | DamageCause::Bleed) =>
            {
                sounds.play(&mut commands, "BulletHitMe", my_pos, 1.0);
            }
            // `PlayerEffects.ApplyDeathSoundEffects`.
            SimEvent::Killed { victim, killer, .. } => {
                if *victim == me {
                    sounds.play(&mut commands, "PlayerDeath", my_pos, 1.0);
                } else if *killer == Some(me) {
                    sounds.play(&mut commands, "EnemyKilled", my_pos, 1.0);
                }
                if let Some(e) = seen.reloads.remove(victim) {
                    commands.entity(e).try_despawn();
                }
                if let Some((e, .., g)) = seen.streams.remove(victim) {
                    sounds.stop(&mut commands, &g, e, pos(*victim));
                }
                if let Some(e) = seen.charges.remove(victim) {
                    commands.entity(e).try_despawn();
                }
            }
            // `WeaponEffects.PlayEquipEffects` (and `StopReloadEffects`: a switch cancels the reload).
            SimEvent::WeaponSwitched { player, slot } => {
                if let Some(e) = seen.reloads.remove(player) {
                    commands.entity(e).try_despawn();
                }
                // `ContinuousWeaponEffects.PlayUnequipEffects`, `RailgunWeaponEffects.PlayUnequipEffects`.
                if let Some((e, .., g)) = seen.streams.remove(player) {
                    sounds.stop(&mut commands, &g, e, pos(*player));
                }
                if let Some(e) = seen.charges.remove(player) {
                    commands.entity(e).try_despawn();
                }
                if let Some(s) = weapon(*player, *slot).and_then(sfx) {
                    sounds.play(&mut commands, &s.swap, pos(*player), 1.0);
                }
            }
            SimEvent::ReloadStarted { player, slot } => {
                if let Some(s) = weapon(*player, *slot).and_then(sfx) {
                    if let Some(e) = sounds.play(&mut commands, &s.reload, pos(*player), 1.0) {
                        if let Some(old) = seen.reloads.insert(*player, e) {
                            commands.entity(old).try_despawn();
                        }
                    }
                }
            }
            SimEvent::Jumped { player } => {
                sounds.play(&mut commands, "PlayerJump", pos(*player), 1.0);
            }
            SimEvent::Landed { player, .. } => {
                sounds.play(&mut commands, "PlayerLand", pos(*player), 1.0);
            }
            SimEvent::PieceBuilt { pos, .. } => {
                sounds.play(&mut commands, "BuildingPlace", Some(*pos), 1.0);
            }
            // `Building.TakeHit`: only the player who broke it hears it, at a quarter volume.
            SimEvent::PieceDamaged {
                attacker, health, ..
            } if *attacker == me && *health <= 0 => {
                sounds.play(&mut commands, "BuildingDestruction", piece_hit, 0.25);
            }
            // `DoorOption.Interact`: closing when it was open.
            SimEvent::DoorToggled {
                piece, angle_deg, ..
            } => {
                let name = if *angle_deg == 0.0 {
                    "DoorClose"
                } else {
                    "DoorOpen"
                };
                let at = w.pieces.get(piece).map(|p| p.pos);
                sounds.play(&mut commands, name, at, 1.0);
            }
            // `SupplyCrate.OpenCrateCoroutine`: `_openBoxSound` (`ChestLootOpen` in every scene).
            SimEvent::CrateOpened { index } => {
                let at = w
                    .cfg
                    .map
                    .loot
                    .as_ref()
                    .and_then(|l| l.crates.get(*index as usize))
                    .map(|c| c.position);
                sounds.play(&mut commands, "ChestLootOpen", at, 1.0);
            }
            // `WeaponPickup`: the weapon's `PickUpSound` (`PickUp` for every weapon) for the player who took it;
            // other pickups **(inferred)** the same.
            SimEvent::PickedUp { player, .. } if *player == me => {
                sounds.play(&mut commands, "PickUp", None, 1.0);
            }
            // **(inferred)**: the scenes' `Explosion` group (no code names it; the projectile and prop prefabs do).
            SimEvent::Exploded {
                pos, visible: true, ..
            } => {
                sounds.play(&mut commands, "Explosion", Some(*pos), 1.0);
            }
            // `ClashUIController.OnRoundReset` / `OnRoundStarted`.
            SimEvent::RoundCountdown { round, .. }
                if mode.game_mode_type == GameModeType::Clash && *round > 0 =>
            {
                sounds.play(&mut commands, "Pre Round Sound", None, 1.0);
            }
            SimEvent::RoundStarted { .. } if mode.game_mode_type == GameModeType::Clash => {
                sounds.play(&mut commands, "Start Battle Sound", None, 1.0);
            }
            // `BRWaitingPhaseBackgroundMusicController.OnGameStarted`: fade the platform music out, `_startGameSound`.
            SimEvent::RoundStarted { .. } if platform => {
                music.stop(MUSIC_FADE);
                sounds.play(&mut commands, "Start Battle Sound", None, 1.0);
            }
            // `GameManager.GameEnded` (the server's event: the predicted world may end differently): the BR music
            // stops at once; `ResultScreenManager.DisplayResultsCoroutine` plays the jingle, and on a win
            // (`MatchResult.Win`; a tie **(inferred)** is not one, or a parkour mode) the victory song with the
            // menu's after it.
            SimEvent::RoundEnded { winners, tie, .. } => {
                if platform {
                    music.stop(0.0);
                }
                let won = (winners.contains(&me) && !tie) || mode.is_parkour_mode;
                if won {
                    music.start(file, LOBBY, Some(VICTORY_SONG));
                    music.queue(MENU_SONG);
                }
                let jingle = if won { "VictoryJingle" } else { "DefeatJingle" };
                sounds.play(&mut commands, jingle, None, 1.0);
            }
            // `LOLBallSoundManager` and `LOLBallGoal.GoalMade`.
            SimEvent::BallPickedUp { player } => {
                let name = ball_pick(seen.ball_owner, team(*player), team(me), *player == me);
                sounds.play(&mut commands, name, None, 1.0);
                seen.ball_owner = team(*player);
            }
            SimEvent::BallDropped { player } if !w.avatar(*player).is_some_and(|a| a.alive) => {
                let ours = *player == me || (team(*player).is_some() && team(*player) == team(me));
                let name = if ours {
                    "LOLBallAllyDropBall"
                } else {
                    "LOLBallEnemyDropBall"
                };
                sounds.play(&mut commands, name, None, 1.0);
                seen.ball_owner = None;
            }
            SimEvent::GoalScored { .. } => {
                sounds.play(&mut commands, "LOLBallGoal", None, 1.0);
                sounds.play(&mut commands, "LOLBallScore", None, 1.0);
            }
            SimEvent::BallReset { .. } => {
                sounds.play(&mut commands, "LOLBallRoundStart", None, 1.0);
            }
            _ => {}
        }
    }

    // `StopEffectsAfterDelay`: a continuous weapon's sound stops two shot intervals after its last shot.
    let quiet: Vec<u32> = (seen.streams.iter())
        .filter(|(_, s)| now - s.1 >= s.2)
        .map(|(p, _)| *p)
        .collect();
    for p in quiet {
        if let Some((e, .., g)) = seen.streams.remove(&p) {
            sounds.stop(&mut commands, &g, e, pos(p));
        }
    }

    // --- the match's state
    let phase = w.game.as_ref().map(|g| g.phase);
    let dt = w.cfg.dt;
    // `BRWaitingPhaseBackgroundMusicController.OnScreenTransitionEnded`: the match scene is up.
    if first && platform {
        music.start(file, PLATFORM, None);
    }
    // Countdowns: the start's (`GameStartingHUD`, `ClashUIController`) and a timed match's last ten seconds
    // (`TimerCounter`, modes with `DoesTimeEndWithCountdown`).
    let count = match phase {
        Some(MatchPhase::Starting { ticks }) => Some((ticks as f32 * dt).ceil() as u32),
        _ => None,
    };
    if let Some(n) = count {
        if tick(seen.count, n, COUNT_FROM) {
            sounds.play(&mut commands, "GameCountdownTick", None, 1.0);
        }
    }
    seen.count = count;
    let left = match phase {
        Some(MatchPhase::InProgress { ticks: Some(t) }) => Some(t as f32 * dt),
        _ => None,
    };
    let timer = left
        .filter(|l| mode.does_time_end_with_countdown && *l <= TIMER_COUNT_FROM)
        .map(|l| (l % 60.0).floor() as u32);
    if let Some(n) = timer {
        if tick(seen.timer, n, TIMER_COUNT_FROM as u32) {
            sounds.play(&mut commands, "GameCountdownTick", None, 1.0);
        }
    }
    seen.timer = timer;
    if mode.game_mode_type == GameModeType::LOLBall
        && !seen.ball_music
        && left.is_some_and(|l| l <= BALL_MUSIC_AT)
    {
        seen.ball_music = true;
        music.start(file, PLATFORM, None);
    }
    // `ZoneCircle.CheckForFinalShowdown`: `_finalShowdownSound`, and the BR music again.
    let showdown = w.zone.as_ref().is_some_and(|z| z.showdown);
    if showdown && !seen.showdown && !first {
        sounds.play(&mut commands, "Showdown Sound", None, 1.0);
        if platform {
            music.start(file, PLATFORM, None);
        }
    }
    seen.showdown = showdown;
    // `WeaponsController.ToggleAimingRemote`: the held weapon's zoom-in sound for me.
    let aiming = mine.is_some_and(|a| a.aim.aiming);
    if aiming && !seen.aiming {
        if let Some(s) = mine.and_then(|a| weapon(me, a.slot)).and_then(sfx) {
            sounds.play(&mut commands, &s.zoom_in, my_pos, 1.0);
        }
    }
    seen.aiming = aiming;
    // `SeekerLockOnHUD` (mine): `OnAttemptingToLockOn` plays `_lockingOnSound` every `TimeToLockOn / count` until
    // locked, `OnLockedOn` `_lockedOnSound` (2D).
    let lock = w.projectiles.as_ref().and_then(|p| {
        p.locks
            .iter()
            .find(|l| l.player == me)
            .and_then(|l| Some((l.target?, l.since, l.slot)))
    });
    match lock {
        Some((target, since, slot)) => {
            if seen.lock != Some((target, since)) {
                (seen.lock, seen.beeps, seen.locked) = (Some((target, since)), 0, false);
            }
            let time = weapon(me, slot)
                .and_then(|d| rusty1v1_sim::projectile::table().projectile(&d.id))
                .and_then(|p| p.lock_on)
                .map_or(0.0, |l| l[3]);
            let held = w.tick.saturating_sub(since) as f32 * dt;
            let lo = &file.lock_on;
            while seen.beeps < lock_beeps(held, time, lo.count) {
                seen.beeps += 1;
                sounds.play(&mut commands, &lo.locking, None, 1.0);
            }
            if held >= time && !seen.locked {
                seen.locked = true;
                sounds.play(&mut commands, &lo.locked, None, 1.0);
            }
        }
        None => seen.lock = None,
    }
    // `ExplosiveProp`: `_explosionPrimedSound` (`Siphon`) when its fuse starts.
    if let (Some(st), Some(sp)) = (&w.projectiles, rusty1v1_sim::projectile::scene(w)) {
        seen.fuses.resize(st.props.len(), false);
        for (i, p) in st.props.iter().enumerate() {
            let lit = p.fuse.is_some();
            if lit && !seen.fuses[i] {
                let at = sp.explosive.get(i).map(|d| d.center);
                sounds.play(&mut commands, "Siphon", at, 1.0);
            }
            seen.fuses[i] = lit;
        }
    }
    // `OurPlayerDiveSoundsController` (my drop only).
    let dive = mine.filter(|a| a.alive).map_or(Dive::None, |a| a.dive);
    match (seen.dive, dive) {
        (Dive::None | Dive::Gliding, Dive::Diving { .. }) => {
            stop_loops(&mut commands, &mut seen);
            seen.fast = false;
            let e = sounds.play(&mut commands, "PlayerRegularDive", None, 1.0);
            seen.dive_loops.extend(e);
        }
        (Dive::Diving { .. } | Dive::None, Dive::Gliding) => {
            stop_loops(&mut commands, &mut seen);
            seen.fast = false;
            sounds.play(&mut commands, "PlayerGlideStart", None, 1.0);
            seen.glide_in = Some(GLIDE_LOOP_DELAY);
        }
        (Dive::Diving { .. } | Dive::Gliding, Dive::None) => {
            stop_loops(&mut commands, &mut seen);
            seen.glide_in = None;
            if mine.is_some_and(|a| a.alive) {
                sounds.play(&mut commands, "PlayerDiveLanding", None, 1.0);
            }
        }
        _ => {}
    }
    if let Dive::Diving { strength } = dive {
        let fast = strength >= FAST_DIVE;
        if fast && !seen.fast {
            let e = sounds.play(&mut commands, "PlayerFastDive", None, 1.0);
            seen.dive_loops.extend(e);
        } else if !fast && seen.fast {
            // The fast loop is the last one started.
            if seen.dive_loops.len() > 1 {
                if let Some(e) = seen.dive_loops.pop() {
                    commands.entity(e).try_despawn();
                }
            }
        }
        seen.fast = fast;
    }
    if let Some(t) = &mut seen.glide_in {
        *t -= time.delta_secs();
        if *t <= 0.0 {
            seen.glide_in = None;
            if dive == Dive::Gliding {
                let e = sounds.play(&mut commands, "PlayerGlide", None, 1.0);
                seen.dive_loops.extend(e);
            }
        }
    }
    seen.dive = dive;
}

fn stop_loops(commands: &mut Commands, seen: &mut Seen) {
    for e in seen.dive_loops.drain(..) {
        commands.entity(e).try_despawn();
    }
}

/// A new match: the weapons' running sounds stop.
fn stop_weapons(commands: &mut Commands, seen: &mut Seen) {
    let streams = seen.streams.drain().map(|(_, s)| s.0);
    for e in streams.chain(seen.charges.drain().map(|(_, e)| e)) {
        commands.entity(e).try_despawn();
    }
}

/// A `FootStepTrigger` bone of avatar `.0`'s model, whose root entity is `.1`.
#[derive(Component)]
struct FootBone(u32, Entity, usize);

fn tag_feet(
    mut commands: Commands,
    added: Query<(Entity, &Name), Added<Name>>,
    parents: Query<&ChildOf>,
    models: Query<&crate::character::Model>,
) {
    for (e, name) in &added {
        let Some(i) = FEET.iter().position(|f| *f == name.as_str()) else {
            continue;
        };
        if let Some(root) = parents.iter_ancestors(e).find(|a| models.contains(*a)) {
            let id = models.get(root).expect("found").0;
            commands.entity(e).insert(FootBone(id, root, i));
        }
    }
}

/// The map's colliders on the step layers (not triggers, not scene builds: those are pieces), for one map.
#[derive(Default)]
struct StepSolids {
    map: String,
    /// Each with its box ([`boxed`]): every foot asks every one of them every frame.
    solids: Vec<(Aabb, rusty1v1_sim::collide::Solid)>,
}

/// The smallest and the greatest corner.
type Aabb = (Vec3, Vec3);

fn step_solids(
    map: &rusty1v1_sim::data::map::MapLayout,
    layers: &[String],
) -> Vec<(Aabb, rusty1v1_sim::collide::Solid)> {
    use rusty1v1_sim::collide::{Obb, Solid, TriMesh};
    let on = |layer: &str, trigger: bool, build: Option<u32>| {
        !trigger && build.is_none() && layers.iter().any(|l| l == layer)
    };
    let boxes = (map.ground.iter().map(|g| &g.collider).chain(&map.colliders))
        .filter(|b| on(&b.layer, b.is_trigger, b.build))
        .map(|b| Solid::Box(Obb::new(b.center, b.half_extents, b.rotation)));
    let meshes = (map.meshes.iter())
        .filter(|m| on(&m.layer, m.is_trigger, m.build))
        .map(|m| {
            let v = |i: u32| m.vertices[i as usize];
            Solid::Mesh(TriMesh::new(m.triangles.iter().map(|t| t.map(v)).collect()))
        });
    let capsules = (map.capsules.iter())
        .filter(|c| on(&c.layer, c.is_trigger, c.build))
        .map(|c| Solid::Capsule {
            a: c.a,
            b: c.b,
            r: c.radius,
        });
    (boxes.chain(meshes).chain(capsules))
        .map(|s| (s.aabb(), s))
        .collect()
}

/// What a foot sphere at `c` (radius `r`) touches: the step-layer map colliders by index, the build pieces' solid
/// parts (walls, floors, ramps, roofs: step layers; not the `BuildingEdit` part) by piece id offset past them.
fn touching(
    statics: &[(Aabb, rusty1v1_sim::collide::Solid)],
    pieces: &[(u64, &rusty1v1_sim::building::Shape)],
    c: Vec3,
    r: f32,
) -> Vec<u64> {
    let near = |(lo, hi): Aabb| (c + r).cmpge(lo).all() && (c - r).cmple(hi).all();
    let n = statics.len() as u64;
    let map = (statics.iter().enumerate())
        .filter(|(_, (b, s))| near(*b) && s.sphere_contact(c, r).is_some())
        .map(|(i, _)| i as u64);
    let pieces = pieces.iter().filter_map(|(pid, sh)| {
        let hit = near(sh.aabb)
            && sh
                .solids
                .iter()
                .any(|s| s.blocks_shots && s.solid.sphere_contact(c, r).is_some());
        hit.then_some(n + *pid)
    });
    map.chain(pieces).collect()
}

/// `FootStepManager.SteppedOnSomething`: a foot's trigger sphere (`FootStepTrigger.OnTriggerEnter`) entering a
/// collider on `_stepLayers` (`Ground` and the building layers: the map's ground and builds, not its props) plays
/// `FootstepSound` there, then none for `_cooldown`, never while crouched. Without `audio20/` (no centres or
/// layers) the ground is the avatar's feet height **(inferred, Task 18's stand-in)**.
#[allow(clippy::too_many_arguments)]
fn footsteps(
    mut commands: Commands,
    sim: Res<Sim>,
    time: Res<Time>,
    mut sounds: Sounds,
    feet: Query<(&FootBone, &GlobalTransform)>,
    roots: Query<&GlobalTransform>,
    mut state: Local<HashMap<(u32, usize), Vec<u64>>>,
    mut cooldown: Local<HashMap<u32, f32>>,
    mut statics: Local<StepSolids>,
) {
    let fs = sounds.file().footsteps.clone();
    if fs.feet.is_empty() {
        return;
    }
    let w = sim.world();
    if statics.map != w.cfg.map.scene {
        *statics = StepSolids {
            map: w.cfg.map.scene.clone(),
            solids: step_solids(&w.cfg.map, &fs.layers),
        };
    }
    let now = time.elapsed_secs();
    let pieces: Vec<_> = (w.piece_shapes())
        .map(|(pid, s)| (u64::from(*pid), s))
        .collect();
    for (FootBone(id, root, i), at) in &feet {
        let (Some(a), Ok(r)) = (w.avatar(*id), roots.get(*root)) else {
            continue;
        };
        let foot = fs.feet.get(*i);
        let radius = foot.map_or(0.07, |f| f.radius);
        let p = at.translation();
        // The trigger's colliders now, and whether one is new (`OnTriggerEnter` is per collider).
        let now_in = if fs.layers.is_empty() {
            if foot_down(p.y, radius, r.translation().y) {
                vec![0]
            } else {
                Vec::new()
            }
        } else {
            let c = foot.map_or(Vec3::ZERO, |f| Vec3::from(f.center));
            // The skeleton is the GLB's: Unity's local X is mirrored (`docs/port/coordinates.md`).
            let centre = at.transform_point(Vec3::new(-c.x, c.y, c.z));
            let scale = at.compute_transform().scale.max_element();
            touching(&statics.solids, &pieces, centre, radius * scale)
        };
        let before = state.insert((*id, *i), now_in.clone());
        let entered = before.is_some_and(|b| now_in.iter().any(|k| !b.contains(k)));
        let down = entered;
        let ready = cooldown.get(id).is_none_or(|t| now >= *t);
        if down && ready && a.alive && !a.crouched && (a.grounded || !fs.layers.is_empty()) {
            cooldown.insert(*id, now + fs.cooldown);
            // `PlayClip(audioSource, FootstepSound)` passes no volume: `_volume` / `_volumeMe` set the trigger's own
            // `AudioSource`, which MasterAudio does not play through, so every step is at the group's volume.
            sounds.play(&mut commands, "FootstepSound", Some(p), 1.0);
        }
    }
}

/// The foot's sphere touches the ground at height `ground`.
pub fn foot_down(bone_y: f32, radius: f32, ground: f32) -> bool {
    bone_y - radius <= ground
}

/// The menu's music (`MainMenuBackgroundMusicController`), the match-found sound (`MatchmakerGameStarter.OnJoinedRoom`)
/// and the UI's sounds (`ButtonBehaviourOnAction`: hover on enter, click on release over the button).
#[allow(clippy::too_many_arguments)]
fn menu(
    mut commands: Commands,
    flow: Option<Res<Flow>>,
    mut sounds: Sounds,
    mut music: ResMut<Music>,
    mut clicked: MessageReader<Clicked>,
    buttons: Query<&Clickable>,
    mut last: Local<Option<FlowPhase>>,
) {
    let Some(flow) = flow else { return };
    let phase = flow.phase;
    let in_menu = matches!(phase, FlowPhase::Menu | FlowPhase::Queue);
    // `ShouldScreenHaveMusic`: every screen but `PracticeBattle` and `EnterName` (the port has no practice screen).
    let wanted = in_menu && flow.nav.current() != Screen::EnterName;
    let file = sounds.file();
    let file = &*file;
    if wanted && !music.playing() {
        music.start(file, LOBBY, None);
    } else if in_menu && !wanted && music.playing() {
        music.stop(0.0);
    }
    if *last != Some(phase) {
        if phase == FlowPhase::Match && last.is_some_and(|p| p != FlowPhase::Match) {
            // `OnGameStarted` / `OnSyncedSceneLoaded`: fade out (the menu's playlist only: the match's own music
            // starts once its scene is up, after this in the original).
            if music.playlist == LOBBY {
                music.stop(MUSIC_FADE);
            }
            if *last == Some(FlowPhase::Queue) {
                sounds.play(&mut commands, "MatchFoundSound", None, 1.0);
            }
        }
        *last = Some(phase);
    }
    // The UI bus plays at most one at a time per frame here (its `voiceLimit` is 3).
    if buttons.iter().any(|c| c.entered) {
        sounds.play(&mut commands, "MouseButtonHover", None, 1.0);
    }
    if clicked.read().count() > 0 {
        sounds.play(&mut commands, "MouseButtonClick", None, 1.0);
    }
    if CLAIMS.swap(0, Ordering::Relaxed) > 0 {
        sounds.play(&mut commands, "Success1", None, 1.0);
    }
}

/// Plays the music's voices: spawns them, sets their volume (song x fade x the music slider; the game-sound slider
/// does not touch music, `AudioManager.SetMusicVolume`), advances finished songs.
#[allow(clippy::too_many_arguments)]
fn play_music(
    mut commands: Commands,
    time: Res<Time>,
    profile: Res<crate::profile::Profile>,
    audio: Res<GameAudio>,
    server: Res<AssetServer>,
    mut music: ResMut<Music>,
    mut sinks: Query<&mut AudioSink>,
    exists: Query<(), With<AudioPlayer>>,
) {
    music.step(time.delta_secs());
    for e in std::mem::take(&mut music.gone) {
        commands.entity(e).try_despawn();
    }
    // A non-looping song that played out despawned itself.
    if music
        .voices
        .last()
        .and_then(|v| v.entity)
        .is_some_and(|e| !exists.contains(e))
    {
        music.ended(&audio.file);
    }
    let slider = profile.settings.music_volume;
    for v in &mut music.voices {
        let level = v.song.volume * v.gain * slider;
        match v.entity {
            None => {
                let mode = if v.song.looped {
                    PlaybackSettings::LOOP
                } else {
                    PlaybackSettings::DESPAWN
                };
                debug!("music {}", v.song.name);
                v.entity = Some(
                    commands
                        .spawn((
                            AudioPlayer::<AudioSource>::new(
                                server.load(format!("audio18/{}", v.song.clip)),
                            ),
                            mode.with_volume(Volume::Linear(level)),
                        ))
                        .id(),
                );
            }
            Some(e) => {
                if let Ok(mut sink) = sinks.get_mut(e) {
                    sink.set_volume(Volume::Linear(level));
                }
            }
        }
    }
}

pub struct AudioPlugin;

impl Plugin for AudioPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GameAudio>()
            .init_resource::<Music>()
            .add_systems(Update, (start, finish, listen, menu, play_music).chain())
            .add_systems(
                Update,
                (tag_feet, events.before(crate::fx::events), footsteps)
                    .in_set(SceneSet::Frame)
                    .run_if(resource_exists::<Sim>),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(volume: f32, spatial: f32) -> SoundDef {
        SoundDef {
            clips: vec!["a".into(), "b".into()],
            volume,
            volumes: vec![0.5, 1.0],
            spatial,
            min_distance: 2.0,
            max_distance: 50.0,
            rolloff: 0,
            ..default()
        }
    }

    #[test]
    fn volume_is_group_times_variation_times_call_times_rolloff() {
        let d = def(0.8, 1.0);
        // 2D: 0.8 x 0.5 x 1 = 0.4; the second variation 0.8 x 1.0 x 0.25 = 0.2.
        assert_eq!(volume(&d, 0, 1.0, None), 0.4);
        assert_eq!(volume(&d, 1, 0.25, None), 0.2);
        // Logarithmic rolloff: min / d = 2 / 8 = 0.25 at 8 m, full inside the min distance: 0.8 x 0.5 x 0.25 = 0.1.
        assert!((volume(&d, 0, 1.0, Some(8.0)) - 0.1).abs() < 1e-6);
        assert_eq!(volume(&d, 0, 1.0, Some(1.0)), 0.4);
        // Half 3D: 1 - 0.5 + 0.5 x 0.25 = 0.625 of 0.4 = 0.25.
        let half = def(0.8, 0.5);
        assert!((volume(&half, 0, 1.0, Some(8.0)) - 0.25).abs() < 1e-6);
        // No per-variation volumes (the abilities' file): the group's.
        let mut flat = def(0.7, 0.0);
        flat.volumes.clear();
        assert_eq!(volume(&flat, 1, 1.0, Some(100.0)), 0.7);
    }

    #[test]
    fn hit_kinds_follow_get_attack_hit_clip_type() {
        let p = Target::Avatar(1);
        assert_eq!(hit_sound(&p, 0, 30, false), "BulletHitEffect");
        assert_eq!(hit_sound(&p, 0, 30, true), "HeadShotEffect");
        // 50 armor - 30 = 20 > 0: a shield hit; 50 - 50 = 0: the break (`<= 0`).
        assert_eq!(hit_sound(&p, 50, 30, true), "BulletHitShield");
        assert_eq!(hit_sound(&p, 50, 50, false), "ShieldBreak");
        assert_eq!(
            hit_sound(&Target::Piece(3), 0, 10, false),
            "BulletHitBuilding"
        );
        assert_eq!(
            hit_sound(&Target::Decoy(3), 0, 10, false),
            "BulletHitBuilding"
        );
        assert_eq!(hit_sound(&Target::World, 0, 10, false), "");
    }

    #[test]
    fn countdown_ticks_on_each_new_number_up_to_three() {
        assert!(!tick(None, 5, 3));
        assert!(!tick(Some(5), 4, 3));
        assert!(tick(Some(4), 3, 3));
        assert!(!tick(Some(3), 3, 3), "same number: no tick");
        assert!(tick(Some(3), 2, 3));
        assert!(!tick(Some(1), 0, 3), "0 is not shown");
        assert!(tick(None, 1, 3), "joining during the count");
    }

    #[test]
    fn ball_pick_sounds() {
        // Team 0 is mine. Nobody had it: an enemy takes it, an ally, me.
        assert_eq!(
            ball_pick(None, Some(1), Some(0), false),
            "LOLBallEnemyHasBall"
        );
        assert_eq!(
            ball_pick(None, Some(0), Some(0), false),
            "LOLBallAllyHasBall"
        );
        assert_eq!(
            ball_pick(None, Some(0), Some(0), true),
            "LOLBallYouHaveBall"
        );
        // Passed within a team: only the taker hears it, if it is me.
        assert_eq!(ball_pick(Some(1), Some(1), Some(0), false), "");
        assert_eq!(
            ball_pick(Some(0), Some(0), Some(0), true),
            "LOLBallYouHaveBall"
        );
    }

    fn rules(variations: Vec<Variation>, retrigger: u32) -> Rules {
        Rules {
            retrigger,
            no_repeat: true,
            bus: "Weapons".into(),
            variations,
            ..default()
        }
    }

    fn var(weight: u32, length: f32) -> Variation {
        Variation {
            weight,
            probability: 100,
            length,
            ..default()
        }
    }

    /// A fixed sequence of "random" numbers.
    fn seq(values: &[f32]) -> impl FnMut() -> f32 + '_ {
        let mut i = 0;
        move || {
            i += 1;
            values[(i - 1) % values.len()]
        }
    }

    #[test]
    fn a_retrigger_of_zero_restarts_a_playing_voice() {
        // One variation of weight 1: one voice; a second play cuts the first (`retriggerPercentage` 0: any
        // playing voice is past 0 % of its clip).
        let r = rules(vec![var(1, 2.0)], 0);
        let mut v = Voices::default();
        let mut rnd = seq(&[0.5]);
        let e1 = Entity::from_raw_u32(1).unwrap();
        let p = v
            .pick("g", &r, &HashMap::new(), 0.0, 0, Vec3::ZERO, &mut rnd)
            .unwrap();
        assert_eq!((p.variation, p.pitch, p.stop.len()), (0, 1.0, 0));
        v.started("g", p.source, e1, 0.0, 2.0, None);
        let p = v
            .pick("g", &r, &HashMap::new(), 0.5, 1, Vec3::ZERO, &mut rnd)
            .unwrap();
        assert_eq!(p.stop, vec![e1]);
    }

    #[test]
    fn a_retrigger_of_100_plays_only_on_free_voices() {
        // Weight 2: two clones. Both play (2 s clips): a third play at 1 s finds none free (50 % < 100 %).
        let r = rules(vec![var(2, 2.0)], 100);
        let mut v = Voices::default();
        let mut rnd = seq(&[0.25, 0.75]);
        let b = HashMap::new();
        for (k, t) in [(1u32, 0.0f32), (2, 0.1)] {
            let p = v.pick("g", &r, &b, t, 0, Vec3::ZERO, &mut rnd).unwrap();
            assert!(p.stop.is_empty());
            v.started(
                "g",
                p.source,
                Entity::from_raw_u32(k).unwrap(),
                t,
                2.0,
                None,
            );
        }
        assert!(v.pick("g", &r, &b, 1.0, 0, Vec3::ZERO, &mut rnd).is_none());
        // At 2.0 s the first clip has ended: free again.
        assert!(v.pick("g", &r, &b, 2.0, 0, Vec3::ZERO, &mut rnd).is_some());
    }

    #[test]
    fn a_full_bus_stops_its_farthest_or_oldest_voice() {
        let r = rules(vec![var(4, 5.0)], 0);
        let mut rnd = seq(&[0.1, 0.6, 0.3, 0.9]);
        let e = |k| Entity::from_raw_u32(k).unwrap();
        // `Weapons` holds 2 voices and stops the farthest (mode 2); 4 clones, so the group itself has room.
        let mut buses = HashMap::from([("Weapons".to_owned(), Bus { voices: 2, mode: 2 })]);
        let mut v = Voices::default();
        let near = Some(Vec3::new(1.0, 0.0, 0.0));
        let far = Some(Vec3::new(30.0, 0.0, 0.0));
        for (k, at) in [(1, far), (2, near)] {
            let p = v
                .pick("g", &r, &buses, 0.0, 0, Vec3::ZERO, &mut rnd)
                .unwrap();
            v.started("g", p.source, e(k), 0.0, 5.0, at);
        }
        let p = v
            .pick("g", &r, &buses, 1.0, 1, Vec3::ZERO, &mut rnd)
            .unwrap();
        assert!(p.stop.contains(&e(1)), "{:?}", p.stop);
        // Mode 0: the new sound does not play.
        buses.get_mut("Weapons").unwrap().mode = 0;
        v.started("g", p.source, e(3), 1.0, 5.0, near);
        assert!(v
            .pick("g", &r, &buses, 1.5, 2, Vec3::ZERO, &mut rnd)
            .is_none());
    }

    #[test]
    fn the_pool_plays_every_source_before_repeating() {
        // Three variations, weight 1, randomized: three plays use all three, whatever the order.
        let r = rules(vec![var(1, 0.0), var(1, 0.0), var(1, 0.0)], 0);
        let mut v = Voices::default();
        let mut rnd = seq(&[0.9, 0.2, 0.6, 0.4]);
        let mut got: Vec<usize> = (0..3)
            .map(|i| {
                v.pick("g", &r, &HashMap::new(), i as f32, i, Vec3::ZERO, &mut rnd)
                    .unwrap()
                    .variation
            })
            .collect();
        got.sort();
        assert_eq!(got, vec![0, 1, 2]);
        // Top to bottom: in order.
        let mut top = rules(vec![var(1, 0.0), var(1, 0.0)], 0);
        top.sequence = 1;
        let mut v = Voices::default();
        let order: Vec<usize> = (0..4)
            .map(|i| {
                v.pick(
                    "t",
                    &top,
                    &HashMap::new(),
                    i as f32,
                    i,
                    Vec3::ZERO,
                    &mut rnd,
                )
                .unwrap()
                .variation
            })
            .collect();
        assert_eq!(order, vec![0, 1, 0, 1]);
    }

    #[test]
    fn limits_random_pitch_and_probability() {
        let mut r = rules(vec![var(1, 0.0)], 0);
        // `SoundGroupVariation.useRandomPitch`, mode 0 (added to the clip's pitch 1): -0.1..0.1 at 0.75 = 1.05.
        r.variations[0].random_pitch = true;
        (r.variations[0].pitch_min, r.variations[0].pitch_max) = (-0.1, 0.1);
        let mut v = Voices::default();
        let p = v
            .pick(
                "g",
                &r,
                &HashMap::new(),
                0.0,
                0,
                Vec3::ZERO,
                &mut seq(&[0.75]),
            )
            .unwrap();
        assert!((p.pitch - 1.05).abs() < 1e-6);
        // Mode 1 (instead of it): 0.95.
        r.variations[0].pitch_mode = 1;
        (r.variations[0].pitch_min, r.variations[0].pitch_max) = (0.9, 1.1);
        let p = v
            .pick(
                "g",
                &r,
                &HashMap::new(),
                1.0,
                1,
                Vec3::ZERO,
                &mut seq(&[0.25]),
            )
            .unwrap();
        assert!((p.pitch - 0.95).abs() < 1e-6);
        // Time-based limit (`minimumTimeBetween` 0.1): 0.05 s after a play nothing, 0.1 s after it plays.
        r.limit_mode = 2;
        r.min_time = 0.1;
        let mut v = Voices::default();
        let mut rnd = seq(&[0.5]);
        assert!(v
            .pick("g", &r, &HashMap::new(), 0.0, 0, Vec3::ZERO, &mut rnd)
            .is_some());
        assert!(v
            .pick("g", &r, &HashMap::new(), 0.05, 1, Vec3::ZERO, &mut rnd)
            .is_none());
        assert!(v
            .pick("g", &r, &HashMap::new(), 0.1, 2, Vec3::ZERO, &mut rnd)
            .is_some());
        // Frame-based (`limitPerXFrames` 2): the next frame no, two frames on yes.
        r.limit_mode = 1;
        r.per_frames = 2;
        let mut v = Voices::default();
        assert!(v
            .pick("g", &r, &HashMap::new(), 0.0, 10, Vec3::ZERO, &mut rnd)
            .is_some());
        assert!(v
            .pick("g", &r, &HashMap::new(), 0.0, 11, Vec3::ZERO, &mut rnd)
            .is_none());
        assert!(v
            .pick("g", &r, &HashMap::new(), 0.0, 12, Vec3::ZERO, &mut rnd)
            .is_some());
        // `probabilityToPlay` 30: a roll of 0.5 (50 >= 30) plays nothing, 0.2 plays.
        r.limit_mode = 0;
        r.variations[0].probability = 30;
        let mut v = Voices::default();
        assert!(v
            .pick(
                "g",
                &r,
                &HashMap::new(),
                0.0,
                0,
                Vec3::ZERO,
                &mut seq(&[0.5])
            )
            .is_none());
        assert!(v
            .pick(
                "g",
                &r,
                &HashMap::new(),
                0.0,
                0,
                Vec3::ZERO,
                &mut seq(&[0.2])
            )
            .is_some());
        // Polyphony 1 with retrigger 100: a second voice waits for the first to end.
        let mut r = rules(vec![var(3, 1.0)], 100);
        r.polyphony = 1;
        let mut v = Voices::default();
        let p = v
            .pick("g", &r, &HashMap::new(), 0.0, 0, Vec3::ZERO, &mut rnd)
            .unwrap();
        v.started(
            "g",
            p.source,
            Entity::from_raw_u32(9).unwrap(),
            0.0,
            1.0,
            None,
        );
        assert!(v
            .pick("g", &r, &HashMap::new(), 0.5, 1, Vec3::ZERO, &mut rnd)
            .is_none());
    }

    #[test]
    fn linked_groups_play_all_or_one() {
        // The flamethrower's shot: `childSoundGroups` [FlamethrowerStart], selection All.
        let g = vec!["FlamethrowerStart".to_owned()];
        assert_eq!(linked(&g, false, 7), g);
        // One at random of two: the pick modulo two.
        let two = vec!["a".to_owned(), "b".to_owned()];
        assert_eq!(linked(&two, true, 3), vec!["b".to_owned()]);
        assert!(linked(&[], false, 0).is_empty());
    }

    #[test]
    fn the_seeker_beeps_three_times_before_it_locks() {
        // `_timeToLockOn` 0.6, `_lockingOnSoundCount` 3: sounds at 0, 0.2, 0.4; the lock at 0.6.
        assert_eq!(lock_beeps(0.0, 0.6, 3), 1);
        assert_eq!(lock_beeps(0.19, 0.6, 3), 1);
        assert_eq!(lock_beeps(0.2, 0.6, 3), 2);
        assert_eq!(lock_beeps(0.45, 0.6, 3), 3);
        assert_eq!(lock_beeps(5.0, 0.6, 3), 3);
        assert_eq!(lock_beeps(1.0, 0.6, 0), 0);
    }

    #[test]
    fn the_extracted_files_name_weapons_by_id() {
        // B-19: `audio18/audio.ron` keys the weapons by `WeaponStats.Id`, which is `WeaponDef::id`.
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ignored/assets");
        let Ok(text) = std::fs::read_to_string(format!("{dir}/audio18/audio.ron")) else {
            return; // the folders are optional
        };
        let f: AudioFile = ron::from_str(&text).unwrap();
        assert!(f.weapons.contains_key("lol.1v1.weapons.9mmpistol_br_1"));
        assert_eq!(
            f.weapons["lol.1v1.weapons.flamethrower"].shoot,
            "SingleShotFlamethrower"
        );
        let Ok(text) = std::fs::read_to_string(format!("{dir}/audio20/audio.ron")) else {
            return;
        };
        let more: Audio20 = ron::from_str(&text).unwrap();
        assert!(more.weapons["lol.1v1.weapons.flamethrower"].continuous);
        assert_eq!(more.lock_on.count, 3);
        let flame = &more.rules["SingleShotFlamethrower"];
        assert_eq!(
            (flame.start_linked.as_slice(), flame.end_linked.as_slice()),
            (
                &["FlamethrowerStart".to_owned()][..],
                &["FlamethrowerEnd".to_owned()][..]
            )
        );
        // Every group with rules is a group of audio18 or a new one, with as many variations as clips.
        for (name, r) in &more.rules {
            let def = f
                .sounds
                .get(name)
                .or_else(|| more.sounds.get(name))
                .unwrap();
            assert_eq!(def.clips.len(), r.variations.len(), "{name}");
        }
    }

    #[test]
    fn a_foot_steps_when_its_sphere_reaches_the_ground() {
        // Bone 0.10 above the ground, radius 0.07: 0.03 clear; at 0.07 it touches.
        assert!(!foot_down(0.10, 0.07, 0.0));
        assert!(foot_down(0.07, 0.07, 0.0));
        assert!(foot_down(5.05, 0.07, 5.0));
    }

    fn file() -> AudioFile {
        let song = |n: &str, looped| Song {
            name: n.into(),
            clip: format!("music/{n}.ogg"),
            volume: 0.5,
            looped,
        };
        AudioFile {
            playlists: HashMap::from([
                (
                    LOBBY.to_owned(),
                    vec![song(MENU_SONG, true), song(VICTORY_SONG, false)],
                ),
                (PLATFORM.to_owned(), vec![song("PlatformMusic", true)]),
            ]),
            crossfade: 1.0,
            ..default()
        }
    }

    #[test]
    fn music_starts_crossfades_stops_and_queues() {
        let f = file();
        let mut m = Music::default();
        m.start(&f, LOBBY, None);
        assert_eq!(m.current(), Some(MENU_SONG));
        assert_eq!(
            m.voices[0].gain, 1.0,
            "the first song starts at full volume"
        );
        // Another playlist crossfades over 1 s: after 0.5 s both at 0.5.
        m.start(&f, PLATFORM, None);
        m.step(0.5);
        assert_eq!((m.voices[0].gain, m.voices[1].gain), (0.5, 0.5));
        m.step(0.5);
        assert_eq!(m.voices.len(), 1);
        assert_eq!(m.current(), Some("PlatformMusic"));
        // `StopPlaylist(0.5)`: 1 -> 0 in 0.5 s, then it is gone.
        m.stop(0.5);
        m.step(0.25);
        assert_eq!(m.voices[0].gain, 0.5);
        assert!(!m.playing());
        m.step(0.25);
        assert!(m.voices.is_empty());
        // Victory: the victory song, then the queued menu song once it ends.
        m.start(&f, LOBBY, Some(VICTORY_SONG));
        m.queue(MENU_SONG);
        assert_eq!(m.current(), Some(VICTORY_SONG));
        m.ended(&f);
        assert_eq!(m.current(), Some(MENU_SONG));
        // Nothing queued: the next song of the playlist (wrapping).
        m.start(&f, LOBBY, Some(VICTORY_SONG));
        m.ended(&f);
        assert_eq!(m.current(), Some(MENU_SONG));
        // Stopping at once.
        m.stop(0.0);
        m.step(0.0);
        assert!(m.voices.is_empty());
    }
}
