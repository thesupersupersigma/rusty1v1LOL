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
    /// Each weapon's `WeaponSoundSettings`, by `WeaponDef::asset`.
    pub weapons: HashMap<String, WeaponSounds>,
    pub footsteps: Footsteps,
    /// MasterAudio `crossFadeTime` (playlists use the master setting, `crossfadeMode` 0).
    pub crossfade: f32,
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
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Foot {
    pub bone: String,
    pub radius: f32,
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
        // The proof a sound was asked for in headless runs (no audio device): `RUST_LOG=rusty1v1::audio=debug`.
        debug!("sound {name}");
        let (source, volume, looped) = if let Some(def) = a.file.sounds.get(name) {
            let i = pick % def.clips.len().max(1);
            let clip = def.clips.get(i)?;
            let source = a
                .clips
                .entry(clip.clone())
                .or_insert_with(|| self.server.load(format!("audio18/{clip}")))
                .clone();
            let d = at.map(|p| p.distance(a.listener));
            (source, volume(def, i, scale, d), def.looped)
        } else {
            let (_, names) = CLASSIC.iter().find(|c| c.0 == name)?;
            let (source, v) = self.lib.as_ref()?.sound(names[pick % names.len()])?;
            (source, v * scale, false)
        };
        let mode = if looped {
            PlaybackSettings::LOOP
        } else {
            PlaybackSettings::DESPAWN
        };
        Some(
            commands
                .spawn((
                    AudioPlayer::new(source),
                    mode.with_volume(Volume::Linear(volume)),
                ))
                .id(),
        )
    }

    pub fn file(&self) -> Arc<AudioFile> {
        self.audio.file.clone()
    }
}

/// A group's volume for variation `i` heard `d` metres away (`None`: 2D): the group's volume (x its bus) x the
/// variation's x the call's x Unity's rolloff blended by the spatial blend.
pub fn volume(def: &SoundDef, i: usize, scale: f32, d: Option<f32>) -> f32 {
    let variation = def.volumes.get(i).copied().unwrap_or(1.0);
    def.volume * variation * scale * d.map_or(1.0, |d| heard(def, d))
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
}

fn finish(server: Res<AssetServer>, files: Res<Assets<TextFile>>, mut audio: ResMut<GameAudio>) {
    let Some(h) = audio.loading.clone() else {
        return;
    };
    if server.load_state(h.id()).is_loading() {
        return;
    }
    audio.loading = None;
    let Some(file) = files.get(&h).and_then(|f| {
        ron::from_str::<AudioFile>(&f.0)
            .map_err(|e| warn!("{FILE}: {e}"))
            .ok()
    }) else {
        info!("no {FILE} (tools/scripts/audio_assets.py): the classic kit's sounds only, no music");
        return;
    };
    // The sound effects now (small, wanted at once); songs when they first play.
    for def in file.sounds.values() {
        for c in &def.clips {
            audio
                .clips
                .entry(c.clone())
                .or_insert_with(|| server.load(format!("audio18/{c}")));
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
    mut audio: ResMut<GameAudio>,
) {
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
        *seen = Seen::default();
    }
    let first = seen.tick.is_none();
    seen.tick = Some(w.tick);
    let pos = |id: u32| w.avatar(id).map(|a| a.pos);
    let mine = w.avatar(me);
    let my_pos = mine.map(|a| a.pos);
    let weapon = |player: u32, slot: u8| {
        let a = w.avatar(player)?;
        w.cfg.kit.get(a.weapons.get(usize::from(slot))?.def)
    };
    let file = sounds.file();
    let file = &*file;
    let sfx = |def: &rusty1v1_sim::data::combat::WeaponDef| file.weapons.get(&def.asset).cloned();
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
                let name = match sfx(def) {
                    Some(s) => s.shoot,
                    None => classic_shot(def).to_owned(),
                };
                sounds.play(&mut commands, &name, pos(*player), 1.0);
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
            }
            // `WeaponEffects.PlayEquipEffects` (and `StopReloadEffects`: a switch cancels the reload).
            SimEvent::WeaponSwitched { player, slot } => {
                if let Some(e) = seen.reloads.remove(player) {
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

/// `FootStepManager.SteppedOnSomething`: a foot's trigger sphere entering the ground plays `FootstepSound` there,
/// then none for `_cooldown`, never while crouched. The ground is the avatar's feet height **(inferred: the original
/// tests the step layers' colliders)**.
#[allow(clippy::too_many_arguments)]
fn footsteps(
    mut commands: Commands,
    sim: Res<Sim>,
    time: Res<Time>,
    mut sounds: Sounds,
    feet: Query<(&FootBone, &GlobalTransform)>,
    roots: Query<&GlobalTransform>,
    mut state: Local<HashMap<(u32, usize), bool>>,
    mut cooldown: Local<HashMap<u32, f32>>,
) {
    let fs = sounds.file().footsteps.clone();
    if fs.feet.is_empty() {
        return;
    }
    let now = time.elapsed_secs();
    for (FootBone(id, root, i), at) in &feet {
        let (Some(a), Ok(r)) = (sim.world().avatar(*id), roots.get(*root)) else {
            continue;
        };
        let radius = fs.feet.get(*i).map_or(0.07, |f| f.radius);
        let p = at.translation();
        let down = foot_down(p.y, radius, r.translation().y);
        let was = state.insert((*id, *i), down).unwrap_or(true);
        let ready = cooldown.get(id).is_none_or(|t| now >= *t);
        if down && !was && ready && a.alive && a.grounded && !a.crouched {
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
