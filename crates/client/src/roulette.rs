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
use crate::ui::clip::ClipPlayer;
use crate::ui::particles::UiParticles;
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

/// `IEnumerableExtensions.ToCircularPattern` (`DEC/IEnumerableExtensions.cs:18-43`): the items grouped by `key` (in
/// the order the keys first appear), each group a stack, dealt out one from each group in turn until they run out.
fn circular<K: PartialEq>(items: &[usize], key: impl Fn(usize) -> K) -> Vec<usize> {
    let mut groups: Vec<(K, Vec<usize>)> = Vec::new();
    for &i in items {
        match groups.iter_mut().find(|g| g.0 == key(i)) {
            Some(g) => g.1.push(i),
            None => groups.push((key(i), vec![i])),
        }
    }
    let mut out = vec![0; items.len()];
    let mut at = 0;
    while at < out.len() && !groups.is_empty() {
        let mut k = 0;
        while k < groups.len() {
            // An emptied stack leaves the list and the next one takes its place in this round.
            match groups[k].1.pop() {
                Some(i) => {
                    out[at + k] = i;
                    k += 1;
                }
                None => {
                    groups.remove(k);
                }
            }
        }
        at += groups.len();
    }
    out
}

/// `RouletteDataHelper.LootBoxContentToSegmentData` (`DEC/GachaSkins/Roulette/RouletteDataHelper.cs:13-21`): which
/// slice each of the wheel's 30 data items is. The slices fill 30 in turn (`DuplicateItemsToTargetCount`), then are
/// dealt out by rarity and by product type (`ToCircularPattern` twice), so the kinds alternate round the wheel.
/// **(inferred)**: the wheel's products were remote config, so every slice counts as Common and its reward kind
/// stands for the product type; `DuplicateToMaxType` (which would pad every kind to the largest and switch on the
/// original's conveyor of more items than segments, `RouletteController.FixedUpdate`) is left out.
pub fn order(wheel: &[Slice]) -> Vec<usize> {
    let n = wheel.len().max(1);
    let filled: Vec<usize> = (0..SEGMENTS).map(|i| i % n).collect();
    let by_rarity = circular(&filled, |_| ());
    circular(&by_rarity, |i| wheel.get(i).map(|s| s.reward.kind))
}

/// `OrderAccordingWinner` and `SetInitialSegmentData`: which slice each of the 30 segments shows (`data`: [`order`]),
/// and the segment that ends under the picker: the data shifted so the winner is where the spin ends.
pub fn layout(data: &[usize], winner: usize, spin: usize) -> ([usize; SEGMENTS], usize) {
    let (_, total, offset, start) = SPINS[spin];
    let turns = total.abs() / 360.0 + offset / 360.0;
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

/// A coin or token reward's art by its amount (`LocalProductsData.GetCoinSpriteByAmount`,
/// `GetLolTokenSpriteByAmount`, `DEC/LocalProductsData.cs:336-344`: the first row of `_coinImageByAmount` /
/// `_lolTokensImageByAmount` whose `CoinAmount` is over the amount; `EXP/Resources/LocalProductsData.asset`).
pub fn currency_art(kind: RewardType, amount: u32) -> Option<&'static str> {
    const COINS: [(u32, &str); 6] = [
        (0, "coins-1"),
        (200, "coins-2"),
        (500, "coins-3"),
        (770, "coins-4"),
        (1150, "coins-5"),
        (2_147_483_647, "coins-6"),
    ];
    const TOKENS: [(u32, &str); 2] = [
        (200, "lol-token-pack-1"),
        (2_147_483_647, "lol-token-pack-2"),
    ];
    let rows: &[(u32, &str)] = match kind {
        RewardType::LOLCoins => &COINS,
        RewardType::LOLTokens => &TOKENS,
        _ => return None,
    };
    rows.iter().find(|r| amount < r.0).map(|r| r.1)
}

/// A reward's picture. Coins and tokens: `RouletteDataHelper.GetProductSprite` is the pack's tier art
/// (`GetCoinsTiersDefinitionByTier(tier).Sprite`: `coins-1`..`6`, `lol-token-pack-1`/`2`); the tier was the remote
/// product's, so the original's own art-by-amount table picks it **(inferred)**. Shards and spins were never
/// products of the original's wheel: their reward icons **(inferred)**.
pub fn picture(r: &Reward) -> &'static str {
    match r.kind {
        RewardType::Blueprints => "BluePrints_Icon_Champion",
        k => currency_art(k, r.amount).unwrap_or("free-spin-icon-p1"),
    }
}

/// A reward's name: a currency's `LocalizedCurrencyName` (`GetSegmentTitleAccordingProduct`; `CoinsPackProductData`:
/// table `Products currency`, `cureency_name_lol_coins` "LOL Coins"; `LoLTokensProductData`: `currency_name_gems`
/// "Gems"). Shards and spins (not products of the original, which names every other slice by its rarity):
/// **(inferred)** names.
pub fn title(ui: &Ui, r: &Reward) -> String {
    let currency = |key, default: &str| {
        (ui.texts.entry("Products currency", key))
            .unwrap_or(default)
            .to_owned()
    };
    match r.kind {
        RewardType::LOLCoins => currency(671_300_612_096, "LOL Coins"),
        RewardType::LOLTokens => currency(107_212_861_440, "Gems"),
        RewardType::Blueprints => "Shards".to_owned(),
        _ => "Free Spin".to_owned(),
    }
}

/// `ProductType.IsCurrencyProduct` (Coins, LoLTokens): the slice's amount plate and `Image_Product_Resource`.
fn currency(r: &Reward) -> bool {
    matches!(r.kind, RewardType::LOLCoins | RewardType::LOLTokens)
}

/// A slice's colour: `GachaSkinsUIConfig._productUIConfig[type][rarity]._rouletteScreenConfig.
/// _segmentBackgroundColor` (`EXP/MonoBehaviour/GachaSkinsUIConfig.asset`, rarity Common **(inferred)**: the
/// product's was remote): Coins, LoLTokens; shards as Champion and spins as None **(inferred)**.
fn segment_color(r: &Reward) -> [f32; 4] {
    match r.kind {
        RewardType::LOLCoins => [0.976_470_65, 0.784_313_8, 0.0, 1.0],
        RewardType::LOLTokens => [0.792_156_9, 0.403_921_57, 0.819_607_85, 1.0],
        RewardType::Blueprints => [0.423_529_45, 0.741_176_5, 0.631_372_6, 1.0],
        _ => [0.450_980_4, 0.372_549_03, 1.0, 1.0],
    }
}

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    mut roulette: ResMut<Roulette>,
    mut results: ResMut<crate::spin_results::SpinResults>,
    mut clicked: MessageReader<Clicked>,
    mut players: Query<&mut ClipPlayer>,
    trees: Query<&Tree>,
    ui: Option<Res<Ui>>,
    server: Res<AssetServer>,
    time: Res<Time>,
    mut look: Look,
    mut particles: Query<&mut UiParticles>,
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
        let (segments, win) = layout(&order(&a.wheel), a.slice, a.clip);
        for (k, &d) in segments.iter().enumerate() {
            let Some(s) = a.wheel.get(d) else { continue };
            let seg = format!("{WHEEL}/RouletteSegment_{k}/Image_BG");
            // `RouletteView.SetData`.
            look.tint(at(&seg), segment_color(&s.reward));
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
                &title(&ui, &s.reward),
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
        // Each tick of the wheel (`FireEvent` → `UIParticle.Play`) starts the picker's hit and sparks over.
        if p.fired.drain(..).count() > 0 {
            let picker = at("RouletteHolder/RouletteAnchor/UIParticle");
            if let Some(mut fx) = picker.and_then(|e| particles.get_mut(e).ok()) {
                fx.restart();
            }
        }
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
        // `RouletteSpinHandler.SpinRoulette` (`DEC/GachaSkins/RouletteSpinHandler.cs:79`): the results screen.
        results.show(a.reward.clone());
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

    fn wheel() -> Vec<Slice> {
        // `rewards.ron`'s wheel: coins x3, tokens x2, shards x2, a spin.
        use RewardType::{Blueprints as B, LOLCoins as C, LOLTokens as T, Spin as S};
        [C, C, C, T, T, B, B, S]
            .into_iter()
            .map(|kind| Slice {
                reward: Reward {
                    kind,
                    amount: 1,
                    product: None,
                },
                weight: 1,
            })
            .collect()
    }

    #[test]
    fn the_winner_lands_under_the_picker() {
        let data = order(&wheel());
        // MegaSpin3: 831.9441 / 360 turns = 2.3110; 30 x 2.3110 = 69.33 → 69, 69 mod 30 = 9; starting segment 0:
        // segment 9 ends at the top (the clip's last rotation, -111.94 degrees, puts 12 x 9 - 111.94 = -3.94 there).
        for winner in 0..8 {
            let (segments, at) = layout(&data, winner, 2);
            assert_eq!(at, 9);
            assert_eq!(segments[at], winner, "slice {winner}");
        }
        // MegaSpin1: 30 x (974.0592 + 3.1798) / 360 = 81.44 → 81 mod 30 = 21, + 22 = segment 13.
        let (segments, at) = layout(&data, 5, 0);
        assert_eq!((at, segments[at]), (13, 5));
        // Every slice is on the wheel (30 segments, 8 slices: each 3 or 4 times).
        for s in 0..8 {
            let n = segments.iter().filter(|&&d| d == s).count();
            assert!((3..=4).contains(&n), "{s}: {n}");
        }
    }

    #[test]
    fn the_slices_are_dealt_out_by_kind() {
        // `ToCircularPattern`, three groups of 3, 2 and 1 (stacks: the last of each group first):
        // round 1: c, e, f; round 2: b, d (f's stack is empty and leaves); round 3: a (d's leaves).
        let key = |i: usize| [0, 0, 0, 1, 1, 2][i];
        assert_eq!(circular(&[0, 1, 2, 3, 4, 5], key), [2, 4, 5, 1, 3, 0]);
        // The wheel: 30 items are slices 0..7 in turn: coins (0-2) 12 times, tokens (3-4) 8, shards (5-6) 4 + 3 = 7,
        // the spin (7) 3. One rarity: the first pass only reverses them (5, 4, 3, 2, 1, 0, 7, 6, ...), so the kinds
        // first appear as shards, tokens, coins, spin. Dealt in turn: B T C S three times (the spins are out), B T C
        // four times (the shards are out, 7 tokens gone), T C once, then the last four coins.
        let wheel = wheel();
        let kinds: String = order(&wheel)
            .iter()
            .map(|&i| match wheel[i].reward.kind {
                RewardType::LOLCoins => 'C',
                RewardType::LOLTokens => 'T',
                RewardType::Blueprints => 'B',
                _ => 'S',
            })
            .collect();
        assert_eq!(kinds, "BTCSBTCSBTCSBTCBTCBTCBTCTCCCCC");
    }

    #[test]
    fn coins_and_tokens_wear_the_art_of_their_amount() {
        // `_coinImageByAmount`: 0, 200, 500, 770, 1150, int.MaxValue → coins-1..6; the first row over the amount
        // (so never coins-1: no amount is under 0).
        let coins = |n| currency_art(RewardType::LOLCoins, n).unwrap();
        assert_eq!([coins(0), coins(100), coins(199)], ["coins-2"; 3]);
        assert_eq!([coins(200), coins(250), coins(499)], ["coins-3"; 3]);
        assert_eq!([coins(500), coins(769)], ["coins-4"; 2]);
        assert_eq!(
            [coins(770), coins(1000), coins(1150)],
            ["coins-5", "coins-5", "coins-6"]
        );
        // `_lolTokensImageByAmount`: 200, int.MaxValue.
        let tokens = |n| currency_art(RewardType::LOLTokens, n).unwrap();
        assert_eq!([tokens(50), tokens(199)], ["lol-token-pack-1"; 2]);
        assert_eq!(tokens(200), "lol-token-pack-2");
        assert_eq!(currency_art(RewardType::Spin, 1), None);
    }
}
