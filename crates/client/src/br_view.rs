//! Battle Royale drawing (`docs/port/modes-br.md`): the waiting platform's props dissolve
//! (`WaitingPlatform.OnGameStarted`: `DissolveEffect` over `_dissolveDuration` 1 s, then `SetActive(false)`) and
//! come back for a new match. Drawing only; the sim's `br::State` says when. With `--without storm` they just
//! vanish at the end, as before Task 20.
use bevy::asset::UntypedAssetId;
use bevy::prelude::*;
use rusty1v1_sim::br::DISSOLVE;
use std::collections::HashMap;

use crate::cli;
use crate::scene::Alpha;
use crate::sim::Sim;
use crate::storm::StormMaterial;
use crate::toon::ToonMaterial;

/// The waiting platform's scene object (`BR_Waiting_Platform`).
const PLATFORM: &str = "BR_Waiting_Platform/";

/// Whether the platform's props are shown now (`None`: not looked at yet), and the match (`Match::round`)
/// in which they went.
#[derive(Resource, Default)]
struct Shown(Option<bool>, Option<u32>);

/// Whether the platform shows: until it dissolves, and never again in that match. A prediction correction
/// can restore a state from before the dissolve for a frame (the session replays from the server's state);
/// the platform the player saw go stays gone. A new match (a higher round) brings it back.
fn wanted(platform: u8, round: u32, gone: &mut Option<u32>) -> bool {
    if platform >= 2 {
        *gone = Some(round);
    }
    platform < 2 && gone.is_none_or(|r| round > r)
}

/// The map's props are drawn by `scene.rs` as root entities at their `Prop` transform; the platform's are
/// found by theirs.
fn platform(
    sim: Res<Sim>,
    mut shown: ResMut<Shown>,
    mut roots: Query<(&Transform, &mut Visibility), Without<ChildOf>>,
) {
    let w = sim.world();
    let Some(s) = &w.br else { return };
    let round = w.game.as_ref().map_or(0, |g| g.round);
    let want = wanted(s.platform, round, &mut shown.1);
    if shown.0 == Some(want) {
        return;
    }
    let props: Vec<Transform> = w
        .cfg
        .map
        .props
        .iter()
        .filter(|p| p.path.starts_with(PLATFORM))
        .map(|p| Transform {
            translation: p.position,
            rotation: p.rotation,
            scale: p.scale,
        })
        .collect();
    let mut found = 0;
    for (t, mut v) in &mut roots {
        if props.contains(t) {
            *v = if want {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            found += 1;
        }
    }
    // The map spawns its props a frame after the match's world: wait for them.
    if found > 0 || props.is_empty() {
        shown.0 = Some(want);
    }
}

/// A platform surface's own material, put aside while it dissolves.
#[derive(Component)]
enum Kept {
    Toon(Handle<ToonMaterial>),
    Standard(Handle<StandardMaterial>),
}

/// `_DissolvePhase` now (`DissolveEffect.CalcPhase`: the time since `GameStarted` over the duration), `None`
/// before the start; `since` in seconds.
fn phase(since: Option<f32>) -> Option<f32> {
    since.map(|t| (t / DISSOLVE).clamp(0.0, 1.0))
}

/// `DissolveEffect.DissolveCoroutine` on every renderer of the platform: each surface gets the dissolve
/// material with its own texture and colour (`SwitchToDissolveMaterial`) and the phase of the moment; a new
/// match gives them their own back (`ResumeToOrigMaterial`). The dissolve's particles are not drawn.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn dissolve(
    mut commands: Commands,
    sim: Res<Sim>,
    alpha: Res<Alpha>,
    server: Res<AssetServer>,
    roots: Query<(Entity, &Transform), Without<ChildOf>>,
    children: Query<&Children>,
    surfaces: Query<(
        Option<&MeshMaterial3d<ToonMaterial>>,
        Option<&MeshMaterial3d<StandardMaterial>>,
        Option<&MeshMaterial3d<StormMaterial>>,
        Option<&Kept>,
    )>,
    toons: Res<Assets<ToonMaterial>>,
    standards: Res<Assets<StandardMaterial>>,
    mut storms: ResMut<Assets<StormMaterial>>,
    // The platform dissolves now, and the dissolve's copy of each of its materials (surfaces share them).
    mut on: Local<bool>,
    mut copies: Local<HashMap<UntypedAssetId, Handle<StormMaterial>>>,
) {
    let w = sim.world();
    let Some(s) = &w.br else { return };
    let since = s
        .started_at
        .map(|t0| (w.tick.saturating_sub(t0) as f32 + alpha.0) * w.cfg.dt);
    let now = phase(since).filter(|p| *p > 0.0 && s.platform < 2);
    if now.is_none() {
        copies.clear();
        if !*on || s.platform >= 2 {
            return;
        }
    }
    *on = now.is_some();
    let props: Vec<Transform> = w
        .cfg
        .map
        .props
        .iter()
        .filter(|p| p.path.starts_with(PLATFORM))
        .map(|p| Transform {
            translation: p.position,
            rotation: p.rotation,
            scale: p.scale,
        })
        .collect();
    // A colour as the material file has it: ours are kept linear.
    let authored = |c: LinearRgba| {
        let c = Srgba::from(c);
        Vec4::new(c.red, c.green, c.blue, c.alpha)
    };
    for (root, _) in roots.iter().filter(|(_, t)| props.contains(t)) {
        for e in children.iter_descendants(root) {
            let Ok((toon, standard, storm, kept)) = surfaces.get(e) else {
                continue;
            };
            match (now, storm, kept) {
                (Some(p), Some(storm), _) => {
                    // A material that is written goes to the GPU again: once a frame, not once a surface.
                    if storms.get(&storm.0).is_some_and(|m| m.phase() != p) {
                        if let Some(mut m) = storms.get_mut(&storm.0) {
                            m.set_phase(p);
                        }
                    }
                }
                (Some(p), None, _) => {
                    let noise = crate::boot::repeating(&server, "render20/death_texture.png");
                    let (mut m, kept) = if let Some(t) =
                        toon.and_then(|t| Some((t, toons.get(&t.0)?)))
                    {
                        let (h, t) = t;
                        let c = t.toon.color;
                        let color = authored(LinearRgba::new(c.x, c.y, c.z, c.w));
                        (
                            StormMaterial::dissolve(t.base.clone(), color, t.toon.uv, noise),
                            Kept::Toon(h.0.clone()),
                        )
                    } else if let Some((h, t)) =
                        standard.and_then(|t| Some((t, standards.get(&t.0)?)))
                    {
                        let color = authored(t.base_color.to_linear());
                        let uv = Vec4::new(1.0, 1.0, 0.0, 0.0);
                        (
                            StormMaterial::dissolve(t.base_color_texture.clone(), color, uv, noise),
                            Kept::Standard(h.0.clone()),
                        )
                    } else {
                        continue;
                    };
                    m.set_phase(p);
                    let own = match &kept {
                        Kept::Toon(h) => h.id().untyped(),
                        Kept::Standard(h) => h.id().untyped(),
                    };
                    let copy = copies.entry(own).or_insert_with(|| storms.add(m));
                    commands
                        .entity(e)
                        .remove::<(
                            MeshMaterial3d<ToonMaterial>,
                            MeshMaterial3d<StandardMaterial>,
                        )>()
                        .insert((MeshMaterial3d(copy.clone()), kept));
                }
                (None, Some(_), Some(kept)) if s.platform < 2 => {
                    let mut e = commands.entity(e);
                    e.remove::<(MeshMaterial3d<StormMaterial>, Kept)>();
                    match kept {
                        Kept::Toon(h) => e.insert(MeshMaterial3d(h.clone())),
                        Kept::Standard(h) => e.insert(MeshMaterial3d(h.clone())),
                    };
                }
                _ => {}
            }
        }
    }
}

fn reset(mut shown: ResMut<Shown>) {
    *shown = Shown::default();
}

pub struct BrViewPlugin;

impl Plugin for BrViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Shown>()
            .add_systems(Update, reset.run_if(resource_added::<Sim>))
            .add_systems(Update, platform.after(reset).run_if(resource_exists::<Sim>))
            .add_systems(
                Update,
                dissolve.in_set(crate::scene::SceneSet::Draw).run_if(
                    |sim: Option<Res<Sim>>, without: Option<Res<cli::Without>>| {
                        sim.is_some() && without.is_none_or(|w| w.on("storm"))
                    },
                ),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::{phase, wanted};

    #[test]
    fn the_dissolve_phase_is_the_time_since_the_start() {
        // `DissolveEffect.CalcPhase`: duration / length with `_dissolveDuration` 1 s.
        assert_eq!(phase(None), None);
        assert_eq!(phase(Some(0.0)), Some(0.0));
        assert_eq!(phase(Some(0.25)), Some(0.25));
        assert_eq!(phase(Some(3.0)), Some(1.0));
    }

    #[test]
    fn the_platform_stays_gone_for_the_rest_of_its_match() {
        let mut gone = None;
        assert!(wanted(0, 1, &mut gone));
        assert!(wanted(1, 1, &mut gone));
        assert!(!wanted(2, 1, &mut gone));
        // A correction restores a state from before the dissolve.
        assert!(!wanted(0, 1, &mut gone));
        assert!(!wanted(1, 1, &mut gone));
        // The next match (Play Again in place) has its own platform.
        assert!(wanted(0, 2, &mut gone));
    }
}
