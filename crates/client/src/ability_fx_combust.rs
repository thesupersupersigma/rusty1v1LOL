//! Combust's body tints and its HUD effect, and Dash's tint (Task 20, `docs/port/abilities.md` "Combust"): the
//! white flash on Pyro at each tick bomb (`CombustBehaviour.ApplyBombTintEffect`), the orange tint of a burning
//! player (`BurnStatus.OnApply` / `OnUpdate`), the `Burning` HUD effect on the burning player's own screen
//! (`HudManager.Effects.PlayEffect(HUDEffectType.Burning)`), and `DashBehaviour`'s tint. The tints play through
//! `skin_fx.rs` (`PlayerEffects.PlayTintEffect`); the numbers come from `Combust UX.asset`, `Dash UX.asset` and
//! the match scene's `HUDEffects/Burning` through `tools/scripts/skin_fx_assets.py` (`fx_skins/skins.ron`).
//! `--without ability-fx` switches all of it off.
//!
//! The HUD effect is self-contained (the HUD effects' general machinery is the HUD's): `HUDEffect.SetEffectState`
//! plays the effect's start or end clip (the `Background` image's alpha) and starts or stops its UI particle
//! system. The image is a UI node; the particles, a `UIParticle` in the original's canvas, are drawn on a plane
//! close in front of the camera, sized so that a canvas pixel there is a canvas pixel on the screen.
use bevy::prelude::*;
use bevy::ui::widget::NodeImageMode;
use rusty1v1_sim::abilities::{mobility, AbilityEvent, StatusKind};
use rusty1v1_sim::event::{DamageCause, SimEvent};
use rusty1v1_sim::world::EntityId;
use std::collections::{HashMap, HashSet};

use crate::ability_art::{AbilityArt, Follow, Stop};
use crate::particles::hermite;
use crate::scene::{MainCamera, SceneSet};
use crate::sim::Sim;
use crate::skin_fx::{SkinFx, Tints};

/// How far in front of the camera the HUD's particles are drawn, metres: past the near plane, nearer than
/// anything the camera can come to.
const HUD_PLANE: f32 = 0.3;

/// The tick bombs passed between two ages of the heat wave (`CombustBehaviour.Update`: each
/// `TickBombIntervals` time once, as the wave's clock passes it).
pub fn ticks_passed(ticks: &[(f32,)], before: f32, now: f32) -> usize {
    ticks.iter().filter(|t| before < t.0 && t.0 <= now).count()
}

#[derive(Resource, Default)]
struct State {
    /// Each heat wave's age last frame, by its owner.
    waves: HashMap<EntityId, f32>,
    burning: HashSet<EntityId>,
}

fn on(without: &Option<Res<crate::cli::Without>>) -> bool {
    without.as_ref().is_none_or(|w| w.on("ability-fx"))
}

/// The abilities' tints: Combust's tick bombs on its owner, the burn on its victims (when it starts and at each
/// of its ticks: ability damage to a burning player), Dash on its user.
fn tints(
    sim: Res<Sim>,
    fx: Res<SkinFx>,
    without: Option<Res<crate::cli::Without>>,
    mut tints: ResMut<Tints>,
    mut state: ResMut<State>,
) {
    let (Some(data), true) = (fx.data.as_ref(), on(&without)) else {
        return;
    };
    let w = sim.world();
    let Some(st) = w.abilities.as_ref() else {
        return;
    };
    let tint = |name: &str| data.tints.get(name).copied();
    if let Some(t) = tint("combust_tick") {
        for au in &st.offence.auras {
            let before = state.waves.insert(au.owner, au.age).unwrap_or(0.0);
            if ticks_passed(&data.combust_ticks, before, au.age) > 0 {
                tints.play(au.owner, t);
            }
        }
    }
    state
        .waves
        .retain(|p, _| st.offence.auras.iter().any(|a| a.owner == *p));
    let burning: HashSet<EntityId> = st
        .kits
        .iter()
        .filter(|(_, k)| k.statuses.iter().any(|s| s.kind == StatusKind::Burn))
        .map(|(&p, _)| p)
        .collect();
    if let Some(t) = tint("burn") {
        // `BurnStatus.OnApply`.
        for &p in burning.difference(&state.burning) {
            tints.play(p, t);
        }
        // `BurnStatus.OnUpdate`: each damage tick.
        for e in &sim.events {
            if let SimEvent::Damaged {
                victim,
                cause: DamageCause::Ability { .. },
                ..
            } = e
            {
                if burning.contains(victim) && state.burning.contains(victim) {
                    tints.play(*victim, t);
                }
            }
        }
    }
    state.burning = burning;
    if let Some(t) = tint("dash") {
        for e in &sim.events {
            // `DashBehaviour.cs:77`.
            if let SimEvent::Ability {
                player,
                what: AbilityEvent::Mobility(mobility::Event::Dash { on: true }),
            } = e
            {
                tints.play(*player, t);
            }
        }
    }
}

/// The `Burning` HUD effect's image.
#[derive(Component)]
struct BurnImage;

/// The `Burning` HUD effect's particles.
#[derive(Component)]
struct BurnParticles;

/// Where the HUD effect is in its clips: seconds into the start clip, or into the end clip.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum Hud {
    #[default]
    Off,
    On(f32),
    Ending(f32),
}

impl Hud {
    /// A frame of `dt` with the effect wanted or not (`PlayEffect` / `StopEffect`); the end clip lasts `end`.
    pub fn step(self, wanted: bool, dt: f32, end: f32) -> Self {
        match (self, wanted) {
            (Hud::Off | Hud::Ending(_), true) => Hud::On(0.0),
            (Hud::On(t), true) => Hud::On(t + dt),
            (Hud::On(_), false) => Hud::Ending(0.0),
            (Hud::Ending(t), false) if t + dt < end => Hud::Ending(t + dt),
            _ => Hud::Off,
        }
    }

    /// The `Background` image's alpha: the start clip's curve, or the end clip's.
    pub fn alpha(self, start: &[[f32; 4]], end: &[[f32; 4]]) -> f32 {
        match self {
            Hud::Off => 0.0,
            Hud::On(t) => hermite(start, t),
            Hud::Ending(t) => hermite(end, t),
        }
    }
}

/// The local player's `Burning` HUD effect: on while he burns (`BurnStatus.OnApply` .. `OnRemove`, `IsMine`).
#[allow(clippy::too_many_arguments)]
fn burning_hud(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<Sim>,
    fx: Res<SkinFx>,
    server: Res<AssetServer>,
    without: Option<Res<crate::cli::Without>>,
    lockstep: Option<Res<crate::scene::Lockstep>>,
    camera: Option<Single<(Entity, &Projection), With<MainCamera>>>,
    window: Option<Single<&Window>>,
    mut art: ResMut<AbilityArt>,
    mut hud: Local<Hud>,
    mut images: Query<(Entity, &mut ImageNode), With<BurnImage>>,
    mut particles: Query<(Entity, &mut Follow), With<BurnParticles>>,
) {
    let Some(b) = fx.data.as_ref().map(|d| &d.burning) else {
        return;
    };
    let w = sim.world();
    let burns = on(&without)
        && w.avatar(sim.me).is_some_and(|a| a.alive)
        && rusty1v1_sim::abilities::has_status(w, sim.me, StatusKind::Burn);
    let dt = if lockstep.is_some_and(|l| l.0) {
        w.cfg.dt
    } else {
        time.delta_secs()
    };
    let end = b.end.last().map_or(0.0, |k| k[0]);
    let was = *hud;
    *hud = hud.step(burns, dt, end);
    let color = |a: f32| Color::srgba(b.color[0], b.color[1], b.color[2], a);
    let alpha = hud.alpha(&b.start, &b.end);
    match (*hud, images.single_mut()) {
        (Hud::Off, Ok((e, _))) => commands.entity(e).despawn(),
        (Hud::Off, Err(_)) => {}
        (_, Ok((_, mut image))) => image.color = color(alpha),
        (_, Err(_)) => {
            // `Background`: the sliced `white_vignette` over the whole screen, under the HUD. A corner's texture
            // pixel is `corner` canvas pixels, and the canvas is as wide as the screen.
            let scale = window.as_ref().map_or(1.0, |w| w.width() / b.canvas_width);
            commands.spawn((
                BurnImage,
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                ImageNode {
                    image: server.load("ui/sprites/white_vignette.png"),
                    color: color(alpha),
                    image_mode: NodeImageMode::Sliced(TextureSlicer {
                        // Unity's border is left, bottom, right, top.
                        border: BorderRect {
                            min_inset: Vec2::new(b.border[0], b.border[3]),
                            max_inset: Vec2::new(b.border[2], b.border[1]),
                        },
                        max_corner_scale: b.corner * scale,
                        ..default()
                    }),
                    ..default()
                },
                GlobalZIndex(-10),
            ));
        }
    }
    // The particles: started with the effect, stopped with it, gone when the end clip switches them off.
    let Some(camera) = camera else { return };
    let (eye, projection) = *camera;
    let Projection::Perspective(p) = projection else {
        return;
    };
    // One canvas pixel on the plane: the plane's width over the canvas's.
    let width = 2.0 * HUD_PLANE * (p.fov / 2.0).tan() * p.aspect_ratio;
    let place = Transform::from_xyz(0.0, 0.0, -HUD_PLANE)
        .with_scale(Vec3::splat(b.scale * width / b.canvas_width));
    for (_, mut f) in &mut particles {
        f.1 = place;
    }
    match (was, *hud) {
        (Hud::Off | Hud::Ending(_), Hud::On(_)) => {
            for (e, _) in &particles {
                commands.entity(e).try_despawn();
            }
            if let Some(e) = art.effect(&mut commands, &b.effect, Transform::IDENTITY, 1.0) {
                commands
                    .entity(e)
                    .insert((BurnParticles, Follow(eye, place, None)));
            }
        }
        (Hud::On(_), Hud::Ending(_)) => {
            for (e, _) in &particles {
                commands.entity(e).try_insert(Stop);
            }
        }
        (Hud::Ending(_), Hud::Off) => {
            for (e, _) in &particles {
                commands.entity(e).try_despawn();
            }
        }
        _ => {}
    }
}

/// A match over: its HUD effect goes with it.
fn clear(
    mut commands: Commands,
    images: Query<Entity, With<BurnImage>>,
    particles: Query<Entity, With<BurnParticles>>,
) {
    for e in images.iter().chain(&particles) {
        commands.entity(e).try_despawn();
    }
}

pub struct AbilityFxCombustPlugin;

impl Plugin for AbilityFxCombustPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<State>()
            .add_systems(
                Update,
                (
                    tints.in_set(SceneSet::Sync),
                    burning_hud.in_set(SceneSet::Draw),
                )
                    .run_if(resource_exists::<Sim>),
            )
            .add_systems(Update, clear.run_if(resource_removed::<Sim>));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_systems_can_run() {
        crate::ability_art::assert_no_conflicts(tints);
        crate::ability_art::assert_no_conflicts(burning_hud);
        crate::ability_art::assert_no_conflicts(clear);
    }

    #[test]
    fn tick_bombs_fire_as_the_wave_passes_them() {
        let ticks = [1.0, 1.5, 2.0, 2.25, 2.5, 2.6, 2.7, 2.8, 2.9].map(|t| (t,));
        // 20 Hz: the step from 0.95 to 1.0 s passes the first bomb, the next step none.
        assert_eq!(ticks_passed(&ticks, 0.95, 1.0), 1);
        assert_eq!(ticks_passed(&ticks, 1.0, 1.05), 0);
        // A long frame passes several: 2.45 -> 2.75 holds 2.5, 2.6 and 2.7.
        assert_eq!(ticks_passed(&ticks, 2.45, 2.75), 3);
        assert_eq!(ticks_passed(&ticks, 2.9, 3.0), 0);
    }

    #[test]
    fn the_burning_hud_plays_its_clips() {
        // `ElectricityStart`: alpha 0 -> 0.25 over 1/6 s (flat tangents); `ElectricityEnd`: back in 1/6 s.
        let start = [[0.0, 0.0, 0.0, 0.0], [1.0 / 6.0, 0.25, 0.0, 0.0]];
        let end = [[0.0, 0.25, 0.0, 0.0], [1.0 / 6.0, 0.0, 0.0, 0.0]];
        let mut h = Hud::Off;
        assert_eq!(h.alpha(&start, &end), 0.0);
        h = h.step(true, 0.05, 1.0 / 6.0);
        assert_eq!(h, Hud::On(0.0));
        // Half way through the clip a flat-tangent Hermite is half way: 0.125.
        h = h.step(true, 1.0 / 12.0, 1.0 / 6.0);
        assert!((h.alpha(&start, &end) - 0.125).abs() < 1e-5);
        // Held past the clip's end: 0.25.
        h = h.step(true, 1.0, 1.0 / 6.0);
        assert!((h.alpha(&start, &end) - 0.25).abs() < 1e-6);
        // Stopped: the end clip from its start, then off after 1/6 s.
        h = h.step(false, 0.05, 1.0 / 6.0);
        assert_eq!(h, Hud::Ending(0.0));
        assert!((h.alpha(&start, &end) - 0.25).abs() < 1e-6);
        h = h.step(false, 0.1, 1.0 / 6.0);
        assert_eq!(h, Hud::Ending(0.1));
        h = h.step(false, 0.1, 1.0 / 6.0);
        assert_eq!(h, Hud::Off);
        // Burning again while it ends starts over.
        assert_eq!(Hud::Ending(0.1).step(true, 0.05, 1.0 / 6.0), Hud::On(0.0));
    }
}
