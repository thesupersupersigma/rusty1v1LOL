//! The daily spin's roulette (Task 18, `docs/port/ui.md` §18): `RouletteSpinHandler.SpinRoulette` →
//! `RouletteService.SpinRoulette` puts up `Canvas_Roullete` (`RouletteScreen`, `GachaSkinsRoulette`,
//! `RouletteController`), fills its 30 segments with the wheel's slices, turns them so the slice the server picked
//! lands under the picker at the end of one of the three spin animations (`_animations`, `OrderAccordingWinner`), plays
//! the winning segment's effect (`RouletteView.PlayWinEffect`) and closes. A click speeds the spin up
//! (`RouletteScreen.SpeedUp`). What the spin pays is the server's (`POST /me/spins/spin`); this only shows it.
use bevy::audio::{AudioSinkPlayback, Volume};
use bevy::prelude::*;
use rusty1v1_protocol::api::spins::Slice;
use rusty1v1_protocol::api::wallet::{Reward, RewardType};

use crate::boxes::Look;
use crate::social::Social;
use crate::ui::clip::ClipPlayer;
use crate::ui::{Clicked, Tree, Ui};

/// `GachaSkinsRoulette._segments`: `RouletteSegment_0` … `_29`, each turned 12 degrees more.
const SEGMENTS: usize = 30;
const WHEEL: &str = "RouletteHolder/RouletteAnchor/RouletteHolder";
/// `RouletteController._animations` (`Canvas_Roullete.prefab`): the clip, `_totalSpins`, `_angleOffset`,
/// `_startingSegment`.
const SPINS: [(&str, f32, f32, usize); 3] = [
    ("MegaSpin1", -974.0592, 3.179_830_8, 22),
    ("MegaSpin2", -971.6553, 2.905_959_6, 13),
    ("MegaSpin3", -831.9441, 0.0, 0),
];
/// `RouletteScreen`: `_speedUpTimeScale`, `_speedUpAnimationEndTime`.
const SPEED_UP: (f32, f32) = (15.0, 1.0);
/// `AnimationData._soundClip` of each of [`SPINS`] (MasterAudio groups: one clip as long as the spin, its ticks and
/// end in it).
const SPIN_SOUNDS: [&str; 3] = ["SpinSound1", "SpinSound2", "SpinSound3"];
/// `RouletteScreen._speedUpUnmuteTime`: a sped-up spin is silent until this far through.
const UNMUTE_AT: f32 = 0.95;

#[derive(Resource, Default)]
pub struct Roulette {
    queued: Option<(usize, Reward, Vec<Slice>)>,
    active: Option<Active>,
}

impl Roulette {
    /// Spins the wheel `wheel` to the slice `slice`, then tells `reward`.
    pub fn start(&mut self, slice: usize, reward: Reward, wheel: Vec<Slice>) {
        self.queued = Some((slice, reward, wheel));
    }
}

struct Active {
    holder: Entity,
    tree: Entity,
    started: bool,
    reward: Reward,
    slice: usize,
    wheel: Vec<Slice>,
    clip: usize,
    spin: Option<Entity>,
    /// The segment that ends under the picker, until its win effect starts.
    win: Option<usize>,
    /// `SpeedUp`: the spin's normalized time when the screen was pressed.
    speed_up: Option<f32>,
    /// The spin's sound.
    sound: Option<Entity>,
}

/// `OrderAccordingWinner` and `SetInitialSegmentData`: which slice each of the 30 segments shows, and the segment
/// that ends under the picker. The slices fill the segments in turn (`DuplicateItemsToTargetCount`; the original
/// then grouped them by rarity and type, **(inferred)** away here), shifted so the winner is where the spin ends.
pub fn layout(slices: usize, winner: usize, spin: usize) -> ([usize; SEGMENTS], usize) {
    let (_, total, offset, start) = SPINS[spin];
    let turns = total.abs() / 360.0 + offset / 360.0;
    let data: Vec<usize> = (0..SEGMENTS).map(|i| i % slices.max(1)).collect();
    let num = ((SEGMENTS as f32 * turns) % data.len() as f32).round() as usize;
    let win_at = data.iter().position(|&d| d == winner).unwrap_or(0);
    // `ShiftElements(targetShift)`: element i moves to (i + shift) mod n.
    let shift = (data.len() - win_at + num) % data.len();
    let mut shifted = [0; SEGMENTS];
    for (i, d) in data.iter().enumerate() {
        shifted[(i + shift) % SEGMENTS] = *d;
    }
    let mut segments = [0; SEGMENTS];
    for (i, d) in shifted.iter().enumerate() {
        segments[(i + start) % SEGMENTS] = *d;
    }
    let num3 = (SEGMENTS as f32 * turns).round() as usize % SEGMENTS;
    (segments, (num3 + start) % SEGMENTS)
}

/// A slice's picture (`RouletteDataHelper.GetProductSprite`: the coin and token packs' tier art **(inferred)** by
/// amount; shards and spins their reward icons).
fn picture(r: &Reward) -> &'static str {
    match r.kind {
        RewardType::LOLCoins if r.amount <= 100 => "coins-1",
        RewardType::LOLCoins if r.amount <= 250 => "coins-2",
        RewardType::LOLCoins => "coins-3",
        RewardType::LOLTokens => "lol-token-pack-1",
        RewardType::Blueprints => "BluePrints_Icon_Champion",
        _ => "free-spin-icon-p1",
    }
}

/// A slice's name (`GetSegmentTitleAccordingProduct`: a currency's name, else the product's rarity) **(inferred)**.
fn title(r: &Reward) -> &'static str {
    match r.kind {
        RewardType::LOLCoins => "LOL Coins",
        RewardType::LOLTokens => "LOL Tokens",
        RewardType::Blueprints => "Shards",
        _ => "Free Spin",
    }
}

fn currency(r: &Reward) -> bool {
    matches!(r.kind, RewardType::LOLCoins | RewardType::LOLTokens)
}

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    mut roulette: ResMut<Roulette>,
    mut social: ResMut<Social>,
    mut clicked: MessageReader<Clicked>,
    mut players: Query<&mut ClipPlayer>,
    trees: Query<&Tree>,
    ui: Option<Res<Ui>>,
    server: Res<AssetServer>,
    time: Res<Time>,
    mut look: Look,
    mut sounds: crate::audio::Sounds,
    mut sinks: Query<&mut AudioSink>,
    global: Res<GlobalVolume>,
) {
    let Some(ui) = ui else { return };
    if roulette.active.is_none() {
        if let Some((slice, reward, wheel)) = roulette.queued.take() {
            let holder = commands
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        width: Val::Percent(100.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                    GlobalZIndex(45),
                ))
                .id();
            if let Some(tree) = ui.spawn(&mut commands, &server, "roulette", holder, true) {
                roulette.active = Some(Active {
                    holder,
                    tree,
                    started: false,
                    reward,
                    slice,
                    wheel,
                    // `GetRandomAnimationData` (visual only): one of the three spins.
                    clip: (time.elapsed().as_millis() % 3) as usize,
                    spin: None,
                    win: None,
                    speed_up: None,
                    sound: None,
                });
            }
        }
    }
    let Some(a) = roulette.active.as_mut() else {
        clicked.clear();
        return;
    };
    let Ok(tree) = trees.get(a.tree) else { return };
    let at = |p: &str| tree.get(p);
    if !a.started {
        a.started = true;
        let (segments, win) = layout(a.wheel.len(), a.slice, a.clip);
        for (k, &d) in segments.iter().enumerate() {
            let Some(s) = a.wheel.get(d) else { continue };
            let seg = format!("{WHEEL}/RouletteSegment_{k}/Image_BG");
            // `RouletteView.SetData`.
            look.show(at(&format!("{seg}/Jackpot")), false);
            look.show(at(&format!("{seg}/ProductsImagesHolder/empty")), false);
            let res = format!("{seg}/ProductsImagesHolder/Image_Product_Resource");
            let skin = format!("{seg}/ProductsImagesHolder/Image_Product_Skin");
            let cur = currency(&s.reward);
            look.show(at(&res), cur);
            look.show(at(&skin), !cur);
            // The product images have no sprite in the prefab (`SetData` puts one in).
            let img = at(if cur { &res } else { &skin });
            look.put(&mut commands, img, picture(&s.reward));
            look.sprite(img, picture(&s.reward));
            look.show(at(&format!("{res}/txt-bg-bckup")), cur);
            look.show(at(&format!("{res}/txt-bg-bckup/TEXT_Sub")), cur);
            look.text(
                at(&format!("{res}/txt-bg-bckup/TEXT_Sub")),
                &s.reward.amount.to_string(),
            );
            look.text(
                at(&format!(
                    "{WHEEL}/Names/Text_Product_Anchor_{k}/Text_Product-1"
                )),
                title(&s.reward),
            );
        }
        look.text(at("Counter"), "");
        look.show(at("WinFx"), false);
        a.spin = Some(
            commands
                .spawn(ClipPlayer::new(
                    a.tree,
                    "roulette",
                    "RouletteHolder/RouletteAnchor",
                    &[SPINS[a.clip].0],
                ))
                .id(),
        );
        a.win = Some(win);
        // `RouletteController.Spin` → `PlaySound`: the spin's group at the animation's speed (1). The WebGL build
        // played the same clip through the screen's own `AudioSource` (volume 1; the game-sound slider sets it,
        // `SettingsPanel.OnGameSfxVolumeSliderChanged`) instead.
        a.sound = sounds.play(&mut commands, SPIN_SOUNDS[a.clip], None, 1.0);
        if let (true, Some(e)) = (cfg!(target_arch = "wasm32"), a.sound) {
            commands.entity(e).insert(PlaybackSettings::DESPAWN);
        }
        return;
    }
    // `OnPointerDown` → `SpeedUp`: from 15 times as fast back to normal by the end of the spin.
    if clicked.read().any(|c| c.screen == "roulette") && a.speed_up.is_none() {
        if let Some(p) = a.spin.and_then(|s| players.get(s).ok()) {
            a.speed_up = Some(p.t / clip_len(&ui, SPINS[a.clip].0));
        }
    }
    if let Some(mut p) = a.spin.and_then(|s| players.get_mut(s).ok()) {
        if let (Some(start), false) = (a.speed_up, p.done) {
            let n = p.t / clip_len(&ui, SPINS[a.clip].0);
            let k = ((n.clamp(start, SPEED_UP.1) - start) / (SPEED_UP.1 - start).max(1e-3))
                .clamp(0.0, 1.0);
            p.speed = SPEED_UP.0 + (1.0 - SPEED_UP.0) * k;
            // `ChangeSoundVolume` (0 until `UNMUTE_AT`, then the source's 1 x **(inferred)** the game-sound slider)
            // and `ChangeSoundTimescale` (the pitch follows the time scale, so the clip keeps up with the wheel).
            if let Some(mut sink) = a.sound.and_then(|e| sinks.get_mut(e).ok()) {
                sink.set_volume(Volume::Linear(sped_up_volume(n)) * global.volume);
                sink.set_speed(p.speed);
            }
        }
        if !p.done {
            return;
        }
    }
    // `PlayWiningAnimation`: the win effect on, the segment's `RouletteSegmentWin`, then the screen closes.
    if let Some(win) = a.win.take() {
        look.show(at("WinFx"), true);
        commands.spawn(ClipPlayer::new(
            a.tree,
            "roulette",
            &format!("{WHEEL}/RouletteSegment_{win}/Image_BG/ProductsImagesHolder"),
            &["RouletteSegmentWin"],
        ));
        a.spin = None;
        return;
    }
    let win_done = players.iter().filter(|p| p.tree == a.tree).all(|p| p.done);
    if a.spin.is_none() && win_done {
        // The results screen (`GachaSkinsResults`) is not converted: the toast says what the spin paid **(inferred)**.
        social.toast(format!(
            "You won {}!",
            crate::battle_pass::describe(&a.reward)
        ));
        commands.entity(a.holder).despawn();
        roulette.active = None;
    }
}

/// `RouletteScreen.SpeedUp`'s `ChangeSoundVolume`: silent until `UNMUTE_AT` of the spin (normalized time `n`).
fn sped_up_volume(n: f32) -> f32 {
    if n > UNMUTE_AT {
        1.0
    } else {
        0.0
    }
}

fn clip_len(ui: &Ui, name: &str) -> f32 {
    ui.file
        .clips
        .iter()
        .find(|c| c.name == name)
        .map_or(1.0, |c| c.length)
        .max(1e-3)
}

pub struct RoulettePlugin;

impl Plugin for RoulettePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Roulette>()
            .add_systems(Update, run.after(crate::menu::MenuSet));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sped_up_spin_is_heard_only_at_its_end() {
        // Pressed at 10 %: silent through 95 % (`>` 0.95), heard after.
        assert_eq!(sped_up_volume(0.1), 0.0);
        assert_eq!(sped_up_volume(0.95), 0.0);
        assert_eq!(sped_up_volume(0.951), 1.0);
        // Each spin animation has its own sound group.
        assert_eq!(SPIN_SOUNDS.len(), SPINS.len());
    }

    #[test]
    fn the_winner_lands_under_the_picker() {
        // MegaSpin3: 831.9441 / 360 turns = 2.3110; 30 x 2.3110 = 69.33 → 69, 69 mod 30 = 9; starting segment 0:
        // segment 9 ends at the top (the clip's last rotation, -111.94 degrees, puts 12 x 9 - 111.94 = -3.94 there).
        for winner in 0..8 {
            let (segments, at) = layout(8, winner, 2);
            assert_eq!(at, 9);
            assert_eq!(segments[at], winner, "slice {winner}");
        }
        // MegaSpin1: 30 x (974.0592 + 3.1798) / 360 = 81.44 → 81 mod 30 = 21, + 22 = segment 13.
        let (segments, at) = layout(8, 5, 0);
        assert_eq!((at, segments[at]), (13, 5));
        // Every slice is on the wheel (30 segments, 8 slices: each 3 or 4 times).
        for s in 0..8 {
            let n = segments.iter().filter(|&&d| d == s).count();
            assert!((3..=4).contains(&n), "{s}: {n}");
        }
    }
}
