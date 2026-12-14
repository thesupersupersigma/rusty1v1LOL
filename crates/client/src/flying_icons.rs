//! The coins and tokens that fly to their meter when a reward is claimed (Task 20, `docs/port/ui.md` §20): the
//! original's `FlyingIconsEffectsActivator.DisplayFlyingIcons` (`DEC/UI/Effects/MainMenuFlyingIcons/`), its two
//! currency effects (`FlyingCoinsFillAnimation` #13, `FlyingTokensFillAnimation` #101: `FlyingIconsSpawner` +
//! `FlyingIconsEffect`) and their icons (`EXP/GameObject/FlyingCoin.prefab`, `FlyingToken.prefab`:
//! `FlyingCurrencyIcon`). The meter shows the old amount while the icons fly, then counts up
//! (`CurrencyMeterDisplay._progressValueTweener`). The trophy, pass XP, event XP and album effects are not ported.
use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;
use rusty1v1_data::ui::{UiClip, UiCurve};

use crate::menu::Screens;
use crate::ui::Tree;

/// `FlyingIconType.LOLCoins`, `LOLTokens`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Coins,
    Tokens,
}

/// `DisplayFlyingIcons`: `UniTask.Delay(0.1 s)` before the effect.
const DELAY: f32 = 0.1;
/// `FlyingIconsSpawner._maxFlyingIcons` (both effects).
const MAX_ICONS: u64 = 100;
/// `FlyingIconsEffect._progressBarAnimationStartTime` (both effects).
const METER_START: f32 = 1.45;
/// `LinearValueTweener._tweenTimeInSec` of both meters (#111199, #93653).
const METER_TWEEN: f32 = 0.4;
/// The prefabs' root (`m_SizeDelta`) and `Flash` child, reference pixels.
const SIZE: f32 = 60.8;
const FLASH: f32 = 100.0;
/// `FlyingIcon._expansionTime`, `_initialExpansionRadius`, `_maxRandomDelayToStartMoving`, `_travelTime`.
const EXPANSION_TIME: f32 = 0.69;
const RADIUS: f32 = 120.0;
const MAX_WAIT: f32 = 0.2;
const TRAVEL_TIME: f32 = 0.74;
/// `_expansionCurve` and `_travelCurve` (time, value, in slope, out slope; the same in both prefabs).
const EXPANSION: [[f32; 4]; 2] = [[0.0, 0.0, 3.106_531_1, 3.106_531_1], [1.0, 1.0, 0.0, 0.0]];
const TRAVEL: [[f32; 4]; 3] = [
    [0.0, 0.0, 0.031_446_543, 0.031_446_543],
    [0.496_676_4, 0.037_738_726, 0.262_983_8, 0.262_983_8],
    [1.0, 1.0, 5.094_345, 5.094_345],
];
/// The meters (`CurrencyManager._flyingCoinsTargetPosition` #119351, `_flyingTokensTargetPosition` #130034: each
/// meter's `coin` image) and the icons' sprites (the prefabs' `m_Sprite`).
const HOLDER: &str = "CurrenicesHolder";
const TARGETS: [&str; 2] = [
    "CurrenicesHolder/CoinMeter/Button/coin",
    "CurrenicesHolder/LoLTokensMeters/Button/coin",
];
const SPRITES: [&str; 2] = ["lol-coin", "lol-token"];

fn curve(keys: &[[f32; 4]]) -> UiCurve {
    UiCurve {
        path: String::new(),
        prop: String::new(),
        keys: keys.to_vec(),
    }
}

struct Burst {
    origin: Option<Entity>,
    start: u64,
    gained: u64,
    t: f32,
    spawned: bool,
}

#[derive(Resource)]
pub struct FlyingIcons {
    /// One running effect a kind (`DisplayAnimation` stops the one before).
    bursts: [Option<Burst>; 2],
    /// Where the icons spread to and how long they wait: looks only.
    seed: u32,
    expansion: UiCurve,
    travel: UiCurve,
}

impl Default for FlyingIcons {
    fn default() -> Self {
        Self {
            bursts: [None, None],
            seed: 0x9E37_79B9,
            expansion: curve(&EXPANSION),
            travel: curve(&TRAVEL),
        }
    }
}

impl FlyingIcons {
    /// `DisplayFlyingIcons(iconType, startingAmount, amountGained, startPosition)`: `gained` icons (100 at most)
    /// from `origin` (a UI node; `None`: the effect's default origin) to the meter, which had `start`.
    pub fn fly(&mut self, kind: Kind, origin: Option<Entity>, start: u64, gained: u64) {
        info!("flying icons: {kind:?} {start} + {gained}");
        self.bursts[kind as usize] = Some(Burst {
            origin,
            start,
            gained,
            t: 0.0,
            spawned: false,
        });
    }

    /// What the meter shows while an effect runs (`DisplayAnimationCoroutine`: the old amount, then from
    /// `_progressBarAnimationStartTime` a linear count to the new one, `UpdateProgressBarUI`: `(int)value`).
    pub fn meter(&self, kind: Kind) -> Option<u64> {
        let b = self.bursts[kind as usize].as_ref()?;
        Some(meter_value(b.start, b.gained, b.t - DELAY))
    }

    fn random(&mut self) -> f32 {
        // xorshift32: looks only, never the sim's.
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// The meter's number `t` seconds into the effect.
fn meter_value(start: u64, gained: u64, t: f32) -> u64 {
    let k = ((t - METER_START) / METER_TWEEN).clamp(0.0, 1.0);
    (start as f32 + gained as f32 * k) as u64
}

/// One icon's place `t` seconds after it appeared (`FlyingIcon.FlyingCoroutine`): from `origin` out to `spread`
/// along the expansion curve, a wait, then to `target` along the travel curve; `None` once it has arrived.
fn place(
    (expansion, travel): (&UiCurve, &UiCurve),
    (origin, spread, target): (Vec2, Vec2, Vec2),
    wait: f32,
    t: f32,
) -> Option<Vec2> {
    if t < EXPANSION_TIME {
        return Some(origin.lerp(spread, UiClip::sample(expansion, t / EXPANSION_TIME)));
    }
    let t = t - EXPANSION_TIME - wait;
    if t < 0.0 {
        return Some(spread);
    }
    (t < TRAVEL_TIME).then(|| spread.lerp(target, UiClip::sample(travel, t / TRAVEL_TIME)))
}

#[derive(Component)]
struct Icon {
    kind: Kind,
    origin: Vec2,
    spread: Vec2,
    wait: f32,
    t: f32,
    flash: Entity,
}

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    mut flying: ResMut<FlyingIcons>,
    time: Res<Time<Real>>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    places: Query<(&ComputedNode, &UiGlobalTransform)>,
    seen: Query<&InheritedVisibility>,
    mut icons: Query<(Entity, &mut Icon, &mut Node)>,
    window: Single<&Window>,
    server: Res<AssetServer>,
    mut flashes: Query<&mut BackgroundColor>,
) {
    let dt = time.delta_secs();
    let top = screens.get("top_panel").and_then(|e| trees.get(e).ok());
    // Reference pixels (what `Val::Px` of a root node means under `UiScale`) of a node's centre.
    let centre =
        |e: Entity| (places.get(e).ok()).map(|(n, g)| g.translation * n.inverse_scale_factor());
    // Drawn: laid out (no `Display::None` above it) and visible (Bevy's computed visibility).
    let meters_shown = top.and_then(|t| t.get(HOLDER)).is_some_and(|e| {
        places.get(e).is_ok_and(|(n, _)| n.size() != Vec2::ZERO)
            && seen.get(e).is_ok_and(|v| v.get())
    });
    let scale = top
        .and_then(|t| t.get(HOLDER))
        .and_then(|e| places.get(e).ok())
        .map_or(1.0, |(n, _)| n.inverse_scale_factor());
    for kind in [Kind::Coins, Kind::Tokens] {
        let i = kind as usize;
        let Some(b) = flying.bursts[i].as_mut() else {
            continue;
        };
        b.t += dt;
        let (t, spawned, origin, gained) = (b.t, b.spawned, b.origin, b.gained);
        if t >= DELAY + METER_START + METER_TWEEN {
            flying.bursts[i] = None;
            continue;
        }
        if spawned || t < DELAY {
            continue;
        }
        b.spawned = true;
        // `DisplayAnimationCoroutine`: a meter that is not shown just takes the new amount.
        if !meters_shown {
            info!("flying icons: the meters are not shown");
            flying.bursts[i] = None;
            continue;
        }
        // The default origin is the lobby's character (`_defaultIconsOriginTransform`: `MenuPlayer` #113899,
        // through the camera): the middle of the window **(inferred)**.
        let middle =
            Vec2::new(window.width(), window.height()) * window.scale_factor() * scale / 2.0;
        let from = origin.and_then(centre).unwrap_or(middle);
        for _ in 0..gained.min(MAX_ICONS) {
            // `Random.insideUnitCircle * _initialExpansionRadius`, `Random.Range(0, _maxRandomDelayToStartMoving)`.
            let (angle, r) = (
                flying.random() * std::f32::consts::TAU,
                flying.random().sqrt(),
            );
            let spread = from + Vec2::from_angle(angle) * r * RADIUS;
            let wait = flying.random() * MAX_WAIT;
            let flash = commands
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px((SIZE - FLASH) / 2.0),
                        top: Val::Px((SIZE - FLASH) / 2.0),
                        width: Val::Px(FLASH),
                        height: Val::Px(FLASH),
                        ..default()
                    },
                    BackgroundColor(Color::WHITE),
                ))
                .id();
            commands
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(from.x - SIZE / 2.0),
                        top: Val::Px(from.y - SIZE / 2.0),
                        width: Val::Px(SIZE),
                        height: Val::Px(SIZE),
                        ..default()
                    },
                    ImageNode::new(server.load(format!("ui/sprites/{}.png", SPRITES[i]))),
                    // Over every menu canvas (the prefab's own canvas sorts at 3, under `OverlayCanvas`).
                    GlobalZIndex(60),
                    Icon {
                        kind,
                        origin: from,
                        spread,
                        wait,
                        t: 0.0,
                        flash,
                    },
                ))
                .add_child(flash);
        }
    }
    let targets = TARGETS.map(|p| top.and_then(|t| t.get(p)).and_then(centre));
    for (e, mut icon, mut node) in &mut icons {
        icon.t += dt;
        let target = targets[icon.kind as usize];
        let at = target.filter(|_| meters_shown).and_then(|target| {
            let curves = (&flying.expansion, &flying.travel);
            place(
                curves,
                (icon.origin, icon.spread, target),
                icon.wait,
                icon.t,
            )
        });
        // Arrived, or the meters went away (`OnTargetGameObjectActiveStateChanged`).
        let Some(at) = at else {
            commands.entity(e).despawn();
            continue;
        };
        node.left = Val::Px(at.x - SIZE / 2.0);
        node.top = Val::Px(at.y - SIZE / 2.0);
        // `_flashImage.color`: white fading out along the expansion curve.
        if let Ok(mut c) = flashes.get_mut(icon.flash) {
            let k = UiClip::sample(&flying.expansion, (icon.t / EXPANSION_TIME).min(1.0));
            c.0 = Color::WHITE.with_alpha(1.0 - k.clamp(0.0, 1.0));
        }
    }
}

pub struct FlyingIconsPlugin;

impl Plugin for FlyingIconsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FlyingIcons>().add_systems(
            Update,
            run.after(crate::menu::MenuSet)
                .run_if(resource_exists::<Screens>),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_meter_waits_then_counts_up() {
        // 1,000 coins + 150: the old amount until 1.45 s, then linear over 0.4 s, truncated (`(int)value`).
        assert_eq!(meter_value(1000, 150, 0.0), 1000);
        assert_eq!(meter_value(1000, 150, 1.45), 1000);
        // 1.65 s: half of 0.4 s → 1000 + 75.
        assert_eq!(meter_value(1000, 150, 1.65), 1075);
        // 1.55 s: a quarter → 1037.5 → 1037.
        assert_eq!(meter_value(1000, 150, 1.55), 1037);
        assert_eq!(meter_value(1000, 150, 1.85), 1150);
        assert_eq!(meter_value(1000, 150, 9.0), 1150);
    }

    #[test]
    fn an_icon_spreads_waits_and_flies_to_the_meter() {
        let (e, t) = (curve(&EXPANSION), curve(&TRAVEL));
        let (origin, spread, target) = (Vec2::ZERO, Vec2::new(100.0, 0.0), Vec2::new(100.0, 500.0));
        let at = |time| place((&e, &t), (origin, spread, target), 0.2, time);
        assert_eq!(at(0.0), Some(origin));
        // Halfway through the expansion: Hermite from (0, 0, slope 3.1065311) to (1, 1, slope 0) at s = 0.5:
        // 0.5 x 1 + 0.125 x 3.1065311 = 0.8883 of the way out.
        let half = at(EXPANSION_TIME / 2.0).unwrap();
        assert!((half.x - 88.83).abs() < 0.01, "{half}");
        // Spread out and waiting (0.69 s .. 0.89 s).
        assert_eq!(at(0.8), Some(spread));
        // Travelling: the curve stays low for the first half (0.0377 at 0.4967), then rushes in.
        let slow = at(0.69 + 0.2 + TRAVEL_TIME * 0.496_676_4).unwrap();
        assert!((slow.y - 500.0 * 0.037_738_726).abs() < 0.01, "{slow}");
        // Arrived after 0.69 + 0.2 + 0.74 = 1.63 s.
        assert!(at(1.62).is_some());
        assert_eq!(at(1.63), None);
    }
}
