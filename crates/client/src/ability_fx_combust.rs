//! Combust's body tints and its HUD effect, and Dash's tint (Task 20, `docs/port/abilities.md` "Combust"): the
//! white flash on Pyro at each tick bomb (`CombustBehaviour.ApplyBombTintEffect`), the orange tint of a burning
//! player (`BurnStatus.OnApply` / `OnUpdate`), the `Burning` HUD effect on the burning player's own screen
//! (`HudManager.Effects.PlayEffect(HUDEffectType.Burning)`: `hud_fx.rs` plays it), and `DashBehaviour`'s tint. The
//! tints play through `skin_fx.rs` (`PlayerEffects.PlayTintEffect`); the numbers come from `Combust UX.asset` and
//! `Dash UX.asset` through `tools/scripts/skin_fx_assets.py` (`fx_skins/skins.ron`). `--without ability-fx` switches
//! all of it off.
use bevy::prelude::*;
use rusty1v1_sim::abilities::{mobility, AbilityEvent, StatusKind};
use rusty1v1_sim::event::{DamageCause, SimEvent};
use rusty1v1_sim::world::EntityId;
use std::collections::{HashMap, HashSet};

use crate::hud_fx::{HudEffectType, HudEffects};
use crate::scene::SceneSet;
use crate::sim::Sim;
use crate::skin_fx::{SkinFx, Tints};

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
    mut hud: ResMut<HudEffects>,
) {
    if !on(&without) {
        return;
    }
    if sim.is_added() {
        *state = State::default();
    }
    let w = sim.world();
    let Some(st) = w.abilities.as_ref() else {
        return;
    };
    let burning: HashSet<EntityId> = st
        .kits
        .iter()
        .filter(|(_, k)| k.statuses.iter().any(|s| s.kind == StatusKind::Burn))
        .map(|(&p, _)| p)
        .collect();
    let was = std::mem::replace(&mut state.burning, burning.clone());
    // `BurnStatus.OnApply` / `OnRemove`, `IsMine`.
    match (was.contains(&sim.me), burning.contains(&sim.me)) {
        (false, true) => hud.play(HudEffectType::Burning, 0.0),
        (true, false) => hud.stop(HudEffectType::Burning),
        _ => {}
    }
    let Some(data) = fx.data.as_ref() else {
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
    if let Some(t) = tint("burn") {
        // `BurnStatus.OnApply`.
        for &p in burning.difference(&was) {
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
                if burning.contains(victim) && was.contains(victim) {
                    tints.play(*victim, t);
                }
            }
        }
    }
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

pub struct AbilityFxCombustPlugin;

impl Plugin for AbilityFxCombustPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<State>().add_systems(
            Update,
            tints.in_set(SceneSet::Sync).run_if(resource_exists::<Sim>),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_systems_can_run() {
        crate::ability_art::assert_no_conflicts(tints);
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
}
