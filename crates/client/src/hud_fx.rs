//! The HUD's moving parts (Task 20, `docs/port/ui.md` §21): the crosshair's spread (`CrosshairController`), the
//! kill feed items' clips, the fire-cooldown ring's fill (`hud.rs` owns those nodes and calls in here), and the
//! **HUD effects**: the original's `HUDEffectsManager` ([`HudEffects`]: any code plays or stops an effect by its
//! [`HudEffectType`]), what plays them in the original ([`triggers`]) and the damage vignette (`VignetteManager`).
//! The numbers come from `ui.ron` (`crosshairs`, `clips`).
use bevy::prelude::*;
use rusty1v1_data::ui::{UiClip, UiCrosshair};
use rusty1v1_sim::abilities::{self, mobility, offence, AbilityEvent, Class};
use rusty1v1_sim::SimEvent;
use std::collections::HashMap;

use crate::cli::Without;
use crate::matchui::MatchUi;
use crate::scene::SceneSet;
use crate::sim::Sim;
use crate::ui::clip::ClipPlayer;
use crate::ui::particles::UiParticles;
use crate::ui::{Tree, Ui, UiPart};

/// The original changes the crosshair once per rendered frame (`CrosshairController.Update`,
/// `WeaponsController.Update`), whatever the frame rate. Here: 60 times a second (inferred: its default frame
/// cap on PC, `SettingsPanel.FpsArray`), so the spread is the same on every machine.
pub const FRAME: f32 = 1.0 / 60.0;

/// What `WeaponsController.UpdateCrosshairState` (`DEC/WeaponsController.cs:1726-1748`) sees of the camera
/// with a weapon without a scope in hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aim {
    /// `!IsZoomIn`: `SpreadToDefault()`.
    Hip,
    /// `IsZoomIn && !IsZoomed`, the camera on its way in: `SpreadIn(isFast: true)`.
    ZoomingIn,
    /// Zoomed in and aiming: `SpreadIn()`. (Zoomed in without `_isAiming`, the last branch, needs the phone's
    /// auto-aim: not reachable on PC.)
    Zoomed,
}

/// `Mathf.Approximately`.
fn approximately(a: f32, b: f32) -> bool {
    (b - a).abs() < (1e-6 * a.abs().max(b.abs())).max(f32::EPSILON * 8.0)
}

/// A `CrosshairController`'s state (`DEC/CrosshairController.cs`): its `sizeDelta` and what moves it.
#[derive(Debug, Clone, PartialEq)]
pub struct Spread {
    /// `_crosshair.sizeDelta`.
    pub size: Vec2,
    /// `_defaultSpread`: the width in the scene (`Start`).
    default: f32,
    /// `_isSpreadInToDefault`: the lower limit is the default, not `_minSpread`. (`SpreadOut` sets this one
    /// too, and nothing sets `_isSpreadOutToDefault`: the upper limit is always `_maxSpread`.)
    in_to_default: bool,
    /// `_timeLeft` and `_isSpreadFast` of `SpreadOutOverTime`.
    time_left: f32,
    fast: bool,
    /// Time not yet turned into frames.
    owed: f32,
}

impl Spread {
    pub fn new(size: Vec2) -> Self {
        Self {
            size,
            default: size.x,
            in_to_default: false,
            time_left: 0.0,
            fast: false,
            owed: 0.0,
        }
    }

    /// `SetSpread`.
    fn add(&mut self, d: &UiCrosshair, v: f32) {
        if !d.fixed {
            self.size += Vec2::splat(v);
        }
    }

    /// My shot: `SpreadOutOverTime(SpreadSettings.SpreadOutTime, isFast: true)` (`WeaponsController.cs:1289`).
    pub fn fired(&mut self, time: f32) {
        self.in_to_default = false;
        self.time_left = time;
        self.fast = true;
    }

    /// One frame of the original: the controller's `Update` (the limits, the timed spread), then the weapon
    /// controller's (`aim`; `None` without a weapon in hand or with a scoped one). The order of the two is Unity's
    /// (inferred: the controller first; the other way round the drawn size differs by one step at a limit).
    pub fn frame(&mut self, d: &UiCrosshair, aim: Option<Aim>, dt: f32) {
        if !d.fixed {
            let min = if self.in_to_default {
                self.default
            } else {
                d.min
            };
            self.size = self.size.max(Vec2::splat(min)).min(Vec2::splat(d.max));
            if self.time_left > 0.0 {
                self.time_left -= dt;
                self.add(d, if self.fast { d.fast } else { d.slow });
            }
        }
        match aim {
            Some(Aim::ZoomingIn) => {
                self.in_to_default = false;
                self.add(d, d.fast_in);
            }
            // `SpreadToDefault`: in or out towards the default, slowly.
            Some(Aim::Hip) => {
                let at_rest = approximately(self.size.x, self.default)
                    && approximately(self.size.y, self.default);
                if !at_rest {
                    self.in_to_default = true;
                    let wide = self.size.x > self.default || self.size.y > self.default;
                    self.add(d, if wide { d.slow_in } else { d.slow });
                }
            }
            Some(Aim::Zoomed) => {
                self.in_to_default = false;
                self.add(d, d.slow_in);
            }
            None => {}
        }
    }

    /// `dt` seconds of frames.
    pub fn step(&mut self, d: &UiCrosshair, aim: Option<Aim>, dt: f32) {
        self.owed += dt;
        while self.owed >= FRAME {
            self.owed -= FRAME;
            self.frame(d, aim, FRAME);
        }
    }
}

/// `SetCrossHairActive` as the weapon's events leave it (`WeaponsController.OnAmmoQuantityChanged`,
/// `OnStartedReloading`, `OnStoppedReloading`, `:1439-1476`): 0.3 (`_disabledAlpha`) while reloading, unless the
/// reload is gradual and there is ammo left to load (`CurrentAmmo`, the reserve); else 1.
pub fn crosshair_alpha(reloading: bool, gradual: bool, reserve: i32) -> f32 {
    if reloading && !(gradual && reserve > 0) {
        0.3
    } else {
        1.0
    }
}

/// `HudManager.UpdateCooldown` (`DEC/HudManager.cs:560-567`, from `WeaponModel.AttackCooldownCoroutine`): the
/// ring's `fillAmount` while a gradual-reload weapon waits `left` of its `total` seconds between shots; `None`:
/// the ring is off.
pub fn cooldown_fill(gradual: bool, left: f32, total: f32) -> Option<f32> {
    (gradual && left > 0.0 && total > 0.0).then(|| (1.0 - left / total).clamp(0.0, 1.0) * 0.25)
}

/// `KillFeed.FeedItemDisplayTime`, then `KillFeedItem._disappearDuration` (`KillFeed` #5105, `KillFeedItem`
/// #10795).
pub const FEED_SHOWN: f32 = 5.0;
pub const FEED_GONE: f32 = 0.117;

/// A kill feed item's `Container` at `age` seconds (`KillFeedItem.controller`: the `Appear` trigger plays
/// `KillItemAppear` and goes on to `KillItemDefault` at its end; after the display time the `Disappear` trigger
/// plays `KillItemDisappear`): its anchored position and its `CanvasGroup`'s alpha.
pub fn feed_pose(clips: &[UiClip], age: f32) -> (Vec2, f32) {
    let (name, t) = if age >= FEED_SHOWN {
        ("KillItemDisappear", age - FEED_SHOWN)
    } else {
        ("KillItemAppear", age)
    };
    let Some(clip) = clips.iter().find(|c| c.name == name) else {
        return (Vec2::ZERO, 1.0);
    };
    let at = |prop: &str, rest: f32| {
        let c = clip
            .curves
            .iter()
            .find(|c| c.path == "Container" && c.prop == prop);
        c.map_or(rest, |c| UiClip::sample(c, t.min(clip.length)))
    };
    (
        Vec2::new(
            at("m_AnchoredPosition.x", 0.0),
            at("m_AnchoredPosition.y", 0.0),
        ),
        at("m_Alpha", 1.0),
    )
}

// ---------------------------------------------------------------- HUD effects

/// `HUDEffectType` (`DEC/HUDEffectType.cs`), without `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HudEffectType {
    SpeedLines = 1,
    ShadowStealth,
    Vignette,
    Visor,
    ElectricityDamage,
    ShieldHeal,
    Burning,
    DamageReduction,
    Chains,
    LockOnVisor,
}

impl HudEffectType {
    pub const ALL: [Self; 10] = [
        Self::SpeedLines,
        Self::ShadowStealth,
        Self::Vignette,
        Self::Visor,
        Self::ElectricityDamage,
        Self::ShieldHeal,
        Self::Burning,
        Self::DamageReduction,
        Self::Chains,
        Self::LockOnVisor,
    ];

    /// The effect's `HUDEffect` under `HUDEffects` #9957 (`HUDEffectsManager._hudEffects`) and its
    /// `_defaultAnimationClip`, `_playAnimationClip`, `_stopAnimationClip`.
    pub fn clips(self) -> (&'static str, [&'static str; 3]) {
        const STEALTH: [&str; 3] = [
            "StealthHUDDefault",
            "StealthHUDActivated",
            "StealthHUDDeactivated",
        ];
        const ELECTRICITY: [&str; 3] = ["ElectricityDefault", "ElectricityStart", "ElectricityEnd"];
        const REDUCTION: [&str; 3] = [
            "DamageReductionHUDDefault",
            "DamageReductionHUDActivated",
            "DamageReductionHUDDeactivated",
        ];
        match self {
            Self::SpeedLines => (
                "SpeedLines",
                ["SpeedLinesEnd", "SpeedLinesStart", "SpeedLinesEnd"],
            ),
            Self::ShadowStealth => ("StealthHUDEffect", STEALTH),
            Self::Vignette => ("Vignette", STEALTH),
            Self::Visor => (
                "Visor",
                [
                    "VisorHUDDefault",
                    "VisorHUDActivated",
                    "VisorHUDDeactivated",
                ],
            ),
            Self::ElectricityDamage => ("Electricity", ELECTRICITY),
            Self::ShieldHeal => ("ElectricityHeal", ELECTRICITY),
            Self::Burning => ("Burning", ELECTRICITY),
            Self::DamageReduction => ("DamageReduction", REDUCTION),
            Self::Chains => (
                "Chains",
                [
                    "ChainsHUDDefault",
                    "ChainsHUDActivated",
                    "ChainsHUDDeactivate",
                ],
            ),
            Self::LockOnVisor => ("LockOnVisor", REDUCTION),
        }
    }
}

enum Ask {
    Play(HudEffectType, f32),
    Stop(HudEffectType),
    StopAll,
}

/// `HUDEffectsManager` (`DEC/HUDEffectsManager.cs`): the one place to play a full-screen HUD effect from.
/// Any system takes `ResMut<HudEffects>` and calls [`play`](Self::play) / [`stop`](Self::stop); the effect's
/// clips (and the switch `hud-fx`) are this module's business.
#[derive(Resource, Default)]
pub struct HudEffects {
    asked: Vec<Ask>,
    /// `_activeEffects`: the effects playing, a timed one with its seconds left.
    active: HashMap<HudEffectType, Option<f32>>,
}

impl HudEffects {
    /// `PlayEffect(type, duration)`: on now; off again after `duration` seconds of game time, or with
    /// `duration` 0 when someone stops it.
    pub fn play(&mut self, effect: HudEffectType, duration: f32) {
        self.asked.push(Ask::Play(effect, duration));
    }

    /// `StopEffect(type)`.
    pub fn stop(&mut self, effect: HudEffectType) {
        self.asked.push(Ask::Stop(effect));
    }

    /// `StopAllEffects()` (my death, `HudManager.OnPlayerDied`): every effect that is playing.
    pub fn stop_all(&mut self) {
        self.asked.push(Ask::StopAll);
    }

    #[allow(dead_code)] // for the other areas' code
    pub fn is_active(&self, effect: HudEffectType) -> bool {
        self.active.contains_key(&effect)
    }

    /// What was asked since the last frame, then `dt` seconds of the timers: the `SetEffectState(type, on)`
    /// calls in order. Playing an effect again restarts it and replaces its timer; stopping one that is not
    /// playing still plays its stop clip, as the original does.
    fn advance(&mut self, dt: f32) -> Vec<(HudEffectType, bool)> {
        let mut out = Vec::new();
        for ask in std::mem::take(&mut self.asked) {
            match ask {
                Ask::Play(t, d) => {
                    self.active.insert(t, (d > 0.0).then_some(d));
                    out.push((t, true));
                }
                Ask::Stop(t) => {
                    self.active.remove(&t);
                    out.push((t, false));
                }
                Ask::StopAll => {
                    let mut all: Vec<_> = self.active.drain().map(|a| a.0).collect();
                    all.sort_by_key(|t| *t as u8);
                    out.extend(all.into_iter().map(|t| (t, false)));
                }
            }
        }
        let mut over = Vec::new();
        for (t, left) in &mut self.active {
            if let Some(l) = left {
                *l -= dt;
                if *l <= 0.0 {
                    over.push(*t);
                }
            }
        }
        over.sort_by_key(|t| *t as u8);
        for t in over {
            self.active.remove(&t);
            out.push((t, false));
        }
        out
    }
}

/// The clip players of the effects of one HUD.
#[derive(Default)]
struct Players {
    tree: Option<Entity>,
    by_effect: HashMap<HudEffectType, Entity>,
}

/// Plays the effects' clips on the HUD (`HUDEffect.OnEnable`: the default clip; `SetEffectState`: the play or the
/// stop clip, `PlayMode.StopAll`).
#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    mut fx: ResMut<HudEffects>,
    time: Res<Time>,
    without: Res<Without>,
    trees: Query<(Entity, &Tree)>,
    mut players: Local<Players>,
    mut particles: Query<(&UiPart, &mut UiParticles)>,
    mut images: Query<&mut ImageNode>,
    mut masked: Query<(&mut Node, &BackgroundColor)>,
) {
    let Some((tree, parts)) = trees.iter().find(|(_, t)| t.screen == "hud") else {
        return;
    };
    let on = without.on("hud-fx");
    let mut spawn = |players: &mut Players, effect: HudEffectType, clip: usize| {
        if let Some(old) = players.by_effect.remove(&effect) {
            commands.entity(old).try_despawn();
        }
        let (node, clips) = effect.clips();
        let mut p = ClipPlayer::new(tree, "hud", &format!("HUDEffects/{node}"), &[clips[clip]]);
        p.group = true;
        players.by_effect.insert(effect, commands.spawn(p).id());
    };
    if players.tree != Some(tree) {
        // A new match's HUD: nothing plays, every effect at its default clip.
        *players = Players {
            tree: Some(tree),
            by_effect: HashMap::new(),
        };
        *fx = HudEffects::default();
        // Its `Background` is a `SoftMask`: the full-screen `Image` in it shows through the vignette's alpha only.
        // Here the vignette itself takes the image's colour. (`LockOnVisor` is built so too; nothing plays it.)
        const MASK: &str = "HUDEffects/DamageReduction/Background";
        if let Some((mask, image)) = parts.get(MASK).zip(parts.get(&format!("{MASK}/Image"))) {
            if let (Ok(mut m), Ok((mut n, c))) = (images.get_mut(mask), masked.get_mut(image)) {
                m.color = c.0;
                n.display = Display::None;
            }
        }
        if on {
            for effect in HudEffectType::ALL {
                spawn(&mut players, effect, 0);
            }
        }
    }
    for (effect, state) in fx.advance(time.delta_secs()) {
        if on {
            spawn(&mut players, effect, if state { 1 } else { 2 });
        }
        // `_particleSystem.Play` / `Stop` (the clip shows and hides the `UIParticle`).
        let node = format!("HUDEffects/{}/", effect.clips().0);
        for (_, mut p) in particles.iter_mut().filter(|p| p.0.path.starts_with(&node)) {
            p.stopped = !state;
        }
    }
}

/// The electro zones I stand in and what each one plays, and whether Spiritual Presence is on me.
#[derive(Default)]
struct Seen {
    zones: Vec<(u32, bool, bool)>,
    presence: bool,
}

/// What plays the effects in the original, from the sim's events and state, for my own player (`IsMine`):
///
/// | Effect | When | Original |
/// |---|---|---|
/// | SpeedLines | On The Run's boost on / off | `OnTheRunBehaviour.SetBoostState` |
/// | ShadowStealth | Shadow Clone, for `InvisibilityDuration` | `ShadowCloneBehaviour.cs:60` |
/// | Vignette | Bat Swarm, for its `Duration` (`Bat Swarm UX.asset` `HudEffectType` 3) | `BatSwarmBehaviour.cs:72` |
/// | Visor | Death From Above's slow fall on / off (`Death From Above UX.asset` `HUDEffect` 4) | `DeathFromAboveBehaviour.cs:113, 125` |
/// | ElectricityDamage | in an electro zone of another team (`ElectroField.prefab` `_hudEffectType` 5) | `ElectroOrbZone.OnPlayerEnter / Exit` |
/// | ShieldHeal | in any electro zone with the Conductivity passive (`Conductivity UX.asset` `HUDEffect` 6) | `ConductivityBehaviour.OnPlayerEnter / Exit` |
/// | DamageReduction | Spiritual Presence's status on / off | `SpiritualPresenceStatus.OnApply / OnRemove` |
/// | Chains | grasped by Dragon's Grasp, 0.78 s (`Dragons Grasp UX.asset` `ChainsEffectDuration`) | `DragonsGraspBehaviour.cs:128` |
///
/// Burning (Combust's `BurnHUDEffect` 7) is played by the burn's own code (`ability_fx_combust.rs`). Not in the port's sim, so
/// nothing plays them: Hyper Mode (`HyperModeStatus`: Vignette for its duration) and the Lock-On Visor
/// (`LockOnVisorStatus`: LockOnVisor). My death stops them all (`HudManager.OnPlayerDied`).
/// Bat Swarm ending early does not stop its vignette: the original's cancelled wait never calls `StopEffect`
/// (`HUDEffectsManager.PlayEffect`), so it stays until the next death, as there.
fn triggers(sim: Res<Sim>, mut fx: ResMut<HudEffects>, mut seen: Local<Seen>) {
    let w = sim.world();
    let me = sim.me;
    if sim.is_added() {
        *seen = Seen::default();
    }
    let level = abilities::kit(w, me).map_or(0, |k| k.level);
    // An ability's value at my level, by its class.
    let value = |class: Class, key: &str| {
        let defs = &w.cfg.abilities.abilities;
        defs.iter()
            .find(|d| Class::of(&d.class) == Some(class))
            .map_or(0.0, |d| d.value(level, key))
    };
    for e in &sim.events {
        match *e {
            SimEvent::Ability { player, what } if player == me => match what {
                AbilityEvent::Mobility(mobility::Event::Boost { on }) => {
                    if on {
                        fx.play(HudEffectType::SpeedLines, 0.0);
                    } else {
                        fx.stop(HudEffectType::SpeedLines);
                    }
                }
                AbilityEvent::Mobility(mobility::Event::Teleport { .. }) => fx.play(
                    HudEffectType::ShadowStealth,
                    value(Class::ShadowClone, "InvisibilityDuration"),
                ),
                AbilityEvent::Mobility(mobility::Event::Swarm { on: true }) => {
                    fx.play(HudEffectType::Vignette, value(Class::BatSwarm, "Duration"));
                }
                AbilityEvent::Mobility(mobility::Event::SlowFall { on }) => {
                    if on {
                        fx.play(HudEffectType::Visor, 0.0);
                    } else {
                        fx.stop(HudEffectType::Visor);
                    }
                }
                _ => {}
            },
            SimEvent::Ability {
                what: AbilityEvent::Offence(offence::Event::Grasped { victim, .. }),
                ..
            } if victim == me => fx.play(HudEffectType::Chains, CHAINS_TIME),
            SimEvent::Killed { victim, .. } if victim == me => fx.stop_all(),
            _ => {}
        }
    }
    let Some(state) = w.abilities.as_ref() else {
        return;
    };
    // `ElectroOrbZone.ShouldPlayHUDEffect`: mine, not on the source's team, not the source.
    // `ConductivityBehaviour.ShouldPlayHUDEffect`: the passive's own player, in any zone.
    let team = |p| w.game.as_ref().and_then(|g| g.team_of(p));
    let conductive = abilities::kit(w, me)
        .and_then(|k| k.passive)
        .and_then(|p| w.cfg.abilities.abilities.get(usize::from(p)))
        .is_some_and(|d| Class::of(&d.class) == Some(Class::Conductivity));
    let now: Vec<(u32, bool, bool)> = state
        .offence
        .zones
        .iter()
        .filter(|z| z.contacts.contains(&me))
        .map(|z| {
            let mate = z.owner == me || (team(me).is_some() && team(me) == team(z.owner));
            (z.id, !mate, conductive)
        })
        .collect();
    for &(_, damage, heal) in now.iter().filter(|z| !seen.zones.contains(z)) {
        if damage {
            fx.play(HudEffectType::ElectricityDamage, 0.0);
        }
        if heal {
            fx.play(HudEffectType::ShieldHeal, 0.0);
        }
    }
    // Leaving a zone (inferred: a zone that ends lets go of who is in it, `OnTriggerExit`'s job).
    for &(_, damage, heal) in seen.zones.iter().filter(|z| !now.contains(z)) {
        if damage {
            fx.stop(HudEffectType::ElectricityDamage);
        }
        if heal {
            fx.stop(HudEffectType::ShieldHeal);
        }
    }
    seen.zones = now;
    let presence = spiritual_presence(w, me);
    if presence != seen.presence {
        seen.presence = presence;
        if presence {
            fx.play(HudEffectType::DamageReduction, 0.0);
        } else {
            fx.stop(HudEffectType::DamageReduction);
        }
    }
}

/// Is `SpiritualPresenceStatus` on `player`?
pub fn spiritual_presence(w: &rusty1v1_sim::World, player: rusty1v1_sim::world::EntityId) -> bool {
    abilities::kit(w, player).is_some_and(|k| {
        k.statuses.iter().any(|s| {
            let def = w.cfg.abilities.abilities.get(usize::from(s.ability));
            def.is_some_and(|d| Class::of(&d.class) == Some(Class::SpiritualPresence))
        })
    })
}

/// `Dragons Grasp UX.asset` `ChainsEffectDuration`.
const CHAINS_TIME: f32 = 0.78;

// ---------------------------------------------------------------- the damage vignette

/// `DirectionalIndicator.LookAtTarget`'s `LookAtAngle` for damage from `from` (`DEC/DirectionalIndicator.cs:55-66`):
/// degrees in 0..360, 0 = from behind, 90 = from my right, 180 = from the front, 270 = from my left
/// (`forward`, `right`: my body's, level).
pub fn damage_angle(forward: Vec3, right: Vec3, me: Vec3, from: Vec3) -> f32 {
    let to = from - me;
    let (front, side) = (to.dot(forward), to.dot(right));
    side.atan2(-front).to_degrees().rem_euclid(360.0)
}

/// `VignetteManager.ActivateDamageVignette` (`DEC/VignetteManager.cs:33-51`): the alpha each of the eight images
/// (S, SE, E, NE, N, NW, W, SW: `i` x 45 degrees) is set to, `None`: left as it is. `InverseLerp(45, 0, |angle - i x
/// 45|)`, without wrapping past 360 (as there: from just left of behind only SW lights).
pub fn vignette_alphas(angle: f32) -> [Option<f32>; 8] {
    std::array::from_fn(|i| {
        let a = ((45.0 - (angle - i as f32 * 45.0).abs()) / 45.0).clamp(0.0, 1.0);
        (a > 0.0).then_some(a)
    })
}

/// `_damageVignetteFadeSpeed`: each frame `alpha = Lerp(alpha, 0, dt x 3)`.
const VIGNETTE_FADE: f32 = 3.0;
/// `_damageVignetteImages` in order (`DamageVignette` #2685).
const VIGNETTE_IMAGES: [&str; 8] = ["S", "SE", "E", "NE", "N", "NW", "W", "SW"];

/// The spawned `damage_vignette` screen and its images' alphas.
#[derive(Resource)]
struct DamageVignette {
    root: Entity,
    tree: Entity,
    alpha: [f32; 8],
}

fn vignette_spawn(
    mut commands: Commands,
    sim: Res<Sim>,
    ui: Res<Ui>,
    server: Res<AssetServer>,
    old: Option<Res<DamageVignette>>,
    trees: Query<(), With<Tree>>,
) {
    if !sim.is_added() && old.is_some_and(|o| trees.contains(o.tree)) {
        return;
    }
    // Its own canvas under the HUD's (`DirectionalIndicatorManager` #9169).
    let root = commands
        .spawn((
            Name::new("DamageVignette"),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            GlobalZIndex(4),
        ))
        .id();
    if let Some(tree) = ui.spawn(&mut commands, &server, "damage_vignette", root, true) {
        commands.insert_resource(DamageVignette {
            root,
            tree,
            alpha: [0.0; 8],
        });
    }
}

/// Damage with a source lights the vignette towards it (`PlayerHealth.cs:572-575` → `DirectionalIndicatorManager.
/// CreateDamageIndicator` → `VignetteManager.OnIndicatorCreated`), then it fades.
#[allow(clippy::too_many_arguments)]
fn vignette(
    sim: Res<Sim>,
    state: Res<MatchUi>,
    time: Res<Time>,
    without: Res<Without>,
    vignette: Option<ResMut<DamageVignette>>,
    trees: Query<&Tree>,
    mut images: Query<(&mut ImageNode, &mut Visibility)>,
    mut roots: Query<&mut Node>,
) {
    let Some(mut v) = vignette else { return };
    let Ok(tree) = trees.get(v.tree) else { return };
    let w = sim.world();
    let me = sim.me;
    let on = without.on("hud-fx");
    for e in &sim.events {
        if let SimEvent::Damaged {
            victim,
            attacker: Some(a),
            health_lost,
            armor_lost,
            ..
        } = *e
        {
            let (Some(mine), Some(from)) = (w.avatar(me), w.avatar(a)) else {
                continue;
            };
            if victim != me || health_lost + armor_lost <= 0 || !on {
                continue;
            }
            let (forward, right, _) = rusty1v1_sim::camera::axes(sim.look_of(me).0, 0.0);
            let angle = damage_angle(forward, right, mine.pos, from.pos);
            for (i, a) in vignette_alphas(angle).into_iter().enumerate() {
                if let Some(a) = a {
                    v.alpha[i] = a;
                }
            }
        }
    }
    // `MainCanvasManager.SetVisibility` (inferred: with the HUD, its canvas is under the same `MainCanvas`).
    let hidden = state.paused || state.result || state.spectating.is_some();
    if let Ok(mut n) = roots.get_mut(v.root) {
        let d = if hidden { Display::None } else { Display::Flex };
        if n.display != d {
            n.display = d;
        }
    }
    let k = 1.0 - (time.delta_secs() * VIGNETTE_FADE).clamp(0.0, 1.0);
    for (i, name) in VIGNETTE_IMAGES.iter().enumerate() {
        let Some(Ok((mut img, mut vis))) = tree.get(name).map(|e| images.get_mut(e)) else {
            continue;
        };
        // The images are off until lit (`image.enabled`); the fade never reaches 0 exactly, so it ends below
        // what a display can show (inferred).
        let a = v.alpha[i];
        vis.set_if_neq(if a > 0.002 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if img.color.alpha() != a {
            img.color.set_alpha(a);
        }
        v.alpha[i] = if a > 0.002 { a * k } else { 0.0 };
    }
}

pub struct HudFxPlugin;

impl Plugin for HudFxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HudEffects>().add_systems(
            Update,
            (
                vignette_spawn.run_if(resource_exists::<Ui>),
                // Before `fx` takes the frame's events (`SceneSet::Frame`).
                (triggers, vignette).chain().in_set(SceneSet::Sync),
                run.in_set(SceneSet::Draw),
            )
                .run_if(resource_exists::<Sim>),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty1v1_data::ui::UiCurve;

    /// `ARCrosshair` #2706: 20 wide, powers 2 / 4, decrease -0.25 / -1, limits 13..30.
    fn ar() -> UiCrosshair {
        UiCrosshair {
            node: "ARCrosshair".into(),
            slow: 2.0,
            fast: 4.0,
            slow_in: -0.25,
            fast_in: -1.0,
            max: 30.0,
            min: 13.0,
            fixed: false,
        }
    }

    #[test]
    fn a_shot_spreads_the_crosshair_and_it_comes_back() {
        let d = ar();
        let mut s = Spread::new(Vec2::splat(20.0));
        s.frame(&d, Some(Aim::Hip), FRAME);
        assert_eq!(s.size.x, 20.0, "at rest nothing moves");
        // 0.04 s of spreading is three frames (0.04 > 0, 0.0233 > 0, 0.0067 > 0, then -0.01): +4 each, and the
        // hip state takes 0.25 back each frame: 23.75, 27.5, 31.25 (over the limit until the next frame).
        s.fired(0.04);
        let mut seen = Vec::new();
        for _ in 0..4 {
            s.frame(&d, Some(Aim::Hip), FRAME);
            seen.push(s.size.x);
        }
        // Frame 4: cut to 30, no more spreading, -0.25.
        assert_eq!(seen, [23.75, 27.5, 31.25, 29.75]);
        // (29.75 - 20) / 0.25 = 39 more frames back to the default, then it rests.
        for _ in 0..38 {
            s.frame(&d, Some(Aim::Hip), FRAME);
        }
        assert_eq!(s.size.x, 20.25);
        for _ in 0..5 {
            s.frame(&d, Some(Aim::Hip), FRAME);
        }
        assert_eq!(s.size, Vec2::splat(20.0));
    }

    #[test]
    fn aiming_narrows_it_and_letting_go_snaps_back() {
        let d = ar();
        let mut s = Spread::new(Vec2::splat(20.0));
        // Zooming in: -1 a frame; 7 frames reach the minimum 13, the 8th draws 12 (cut to 13, then -1).
        for _ in 0..8 {
            s.frame(&d, Some(Aim::ZoomingIn), FRAME);
        }
        assert_eq!(s.size.x, 12.0);
        // Zoomed: cut to 13, -0.25.
        s.frame(&d, Some(Aim::Zoomed), FRAME);
        assert_eq!(s.size.x, 12.75);
        // Let go: first cut to the minimum 13, narrower than the default, so +2 = 15; the next frame's lower
        // limit is the default.
        s.frame(&d, Some(Aim::Hip), FRAME);
        assert_eq!(s.size.x, 15.0);
        s.frame(&d, Some(Aim::Hip), FRAME);
        assert_eq!(s.size.x, 20.0);
        // A static crosshair never moves; frames come 60 a second.
        let fixed = UiCrosshair {
            fixed: true,
            ..ar()
        };
        let mut f = Spread::new(Vec2::new(26.0, 20.0));
        f.fired(1.0);
        f.step(&fixed, Some(Aim::ZoomingIn), 0.5);
        assert_eq!(f.size, Vec2::new(26.0, 20.0));
        let mut s = Spread::new(Vec2::splat(20.0));
        s.step(&d, Some(Aim::ZoomingIn), 0.051); // three frames (0.05 s) and a rest
        assert_eq!(s.size.x, 17.0);
    }

    #[test]
    fn the_crosshair_dims_while_reloading_and_the_ring_fills() {
        assert_eq!(crosshair_alpha(false, false, 0), 1.0);
        assert_eq!(crosshair_alpha(true, false, 90), 0.3);
        assert_eq!(crosshair_alpha(true, true, 5), 1.0, "a shell can still go");
        assert_eq!(crosshair_alpha(true, true, 0), 0.3);
        // 0.3 s left of 1.2 s: (1 - 0.25) x 0.25 = 0.1875 of the circle.
        assert_eq!(cooldown_fill(true, 0.3, 1.2), Some(0.1875));
        assert_eq!(cooldown_fill(true, 0.0, 1.2), None);
        assert_eq!(cooldown_fill(false, 0.3, 1.2), None);
    }

    #[test]
    fn a_feed_item_slides_in_and_fades_out() {
        // The original's two clips, linear here: in 0.1 s from x 50 and alpha 0; out in 0.1 s to y 30, alpha 0.
        let curve = |prop: &str, a: f32, b: f32| UiCurve {
            path: "Container".into(),
            prop: prop.into(),
            keys: vec![
                [0.0, a, (b - a) / 0.1, (b - a) / 0.1],
                [0.1, b, (b - a) / 0.1, 0.0],
            ],
        };
        let clip = |name: &str, curves| UiClip {
            name: name.into(),
            length: 0.1,
            looping: false,
            curves,
            events: vec![],
            sprites: vec![],
        };
        let clips = [
            clip(
                "KillItemAppear",
                vec![
                    curve("m_AnchoredPosition.x", 50.0, 0.0),
                    curve("m_Alpha", 0.0, 1.0),
                ],
            ),
            clip(
                "KillItemDisappear",
                vec![
                    curve("m_AnchoredPosition.y", 0.0, 30.0),
                    curve("m_Alpha", 1.0, 0.0),
                ],
            ),
        ];
        let close = |a: (Vec2, f32), b: (Vec2, f32)| {
            assert!(
                (a.0 - b.0).length() < 1e-3 && (a.1 - b.1).abs() < 1e-4,
                "{a:?} {b:?}"
            );
        };
        close(feed_pose(&clips, 0.0), (Vec2::new(50.0, 0.0), 0.0));
        close(feed_pose(&clips, 0.05), (Vec2::new(25.0, 0.0), 0.5));
        close(feed_pose(&clips, 2.0), (Vec2::ZERO, 1.0));
        // 5.05 s: half way out.
        close(feed_pose(&clips, 5.05), (Vec2::new(0.0, 15.0), 0.5));
        close(feed_pose(&clips, 5.117), (Vec2::new(0.0, 30.0), 0.0));
        // Without the clips (an older `ui.ron`): in place.
        close(feed_pose(&[], 0.0), (Vec2::ZERO, 1.0));
    }

    #[test]
    fn effects_play_stop_and_time_out() {
        use HudEffectType::*;
        let mut fx = HudEffects::default();
        // Chains for 0.78 s: on at once, off when the time is up (0.5 + 0.3 > 0.78).
        fx.play(Chains, 0.78);
        fx.play(SpeedLines, 0.0);
        assert_eq!(fx.advance(0.0), [(Chains, true), (SpeedLines, true)]);
        assert_eq!(fx.advance(0.5), []);
        assert!(fx.is_active(Chains));
        assert_eq!(fx.advance(0.3), [(Chains, false)]);
        assert!(
            !fx.is_active(Chains) && fx.is_active(SpeedLines),
            "no duration: until stopped"
        );
        // Played again while playing: restarted, the new time counts (1 s from now, not 0.4 left of the first).
        fx.play(Vignette, 0.5);
        fx.advance(0.1);
        fx.play(Vignette, 1.0);
        assert_eq!(fx.advance(0.0), [(Vignette, true)]);
        assert_eq!(fx.advance(0.9), []);
        assert_eq!(fx.advance(0.2), [(Vignette, false)]);
        // Stopping what does not play still plays its stop clip; stop-all only what plays.
        fx.stop(Visor);
        assert_eq!(fx.advance(0.0), [(Visor, false)]);
        fx.play(Burning, 0.0);
        fx.stop_all();
        assert_eq!(
            fx.advance(0.0),
            [(Burning, true), (SpeedLines, false), (Burning, false)]
        );
        assert_eq!(fx.advance(1.0), []);
        // Every effect names its node and three clips.
        for e in HudEffectType::ALL {
            let (node, clips) = e.clips();
            assert!(!node.is_empty() && clips.iter().all(|c| !c.is_empty()));
        }
    }

    #[test]
    fn the_damage_vignette_points_at_the_damage() {
        // Looking down -Z (yaw 0): forward (0, 0, -1), right (1, 0, 0).
        let (f, r, _) = rusty1v1_sim::camera::axes(0.0, 0.0);
        let at = |x: f32, z: f32| damage_angle(f, r, Vec3::ZERO, Vec3::new(x, 0.0, z));
        assert!((at(0.0, -5.0) - 180.0).abs() < 1e-3, "from the front");
        assert!((at(5.0, 0.0) - 90.0).abs() < 1e-3, "from the right");
        assert!(at(0.0, 5.0).abs() < 1e-3, "from behind");
        assert!((at(-5.0, 0.0) - 270.0).abs() < 1e-3, "from the left");
        // 100 degrees: E (90) at 1 - 10/45 = 0.7778, NE (135) at 1 - 35/45 = 0.2222, the others untouched.
        let a = vignette_alphas(100.0);
        assert!((a[2].unwrap() - 0.7778).abs() < 1e-4 && (a[3].unwrap() - 0.2222).abs() < 1e-4);
        assert_eq!(a.iter().filter(|x| x.is_some()).count(), 2);
        // Exactly from the front: N alone. 350 degrees: only SW (315) at 1 - 35/45, S does not wrap.
        assert_eq!(vignette_alphas(180.0)[4], Some(1.0));
        let a = vignette_alphas(350.0);
        assert!(a[0].is_none() && (a[7].unwrap() - 0.2222).abs() < 1e-4);
    }
}
