//! Battle Royale drawing (`docs/port/modes-br.md`): the waiting platform's props go when it dissolves
//! (`WaitingPlatform.OnGameStarted`: dissolve over `_dissolveDuration` 1 s, then `SetActive(false)`; the port
//! hides them at the end, **(inferred: the `DissolveEffect` shader is not ported)**) and come back for a new
//! match. Drawing only; the sim's `br::State::platform` says when.
use bevy::prelude::*;

use crate::sim::Sim;

/// The waiting platform's scene object (`BR_Waiting_Platform`).
const PLATFORM: &str = "BR_Waiting_Platform/";

/// Whether the platform's props are shown now (`None`: not looked at yet).
#[derive(Resource, Default)]
struct Shown(Option<bool>);

/// The map's props are drawn by `scene.rs` as root entities at their `Prop` transform; the platform's are
/// found by theirs.
fn platform(
    sim: Res<Sim>,
    mut shown: ResMut<Shown>,
    mut roots: Query<(&Transform, &mut Visibility), Without<ChildOf>>,
) {
    let w = sim.world();
    let Some(s) = &w.br else { return };
    let want = s.platform < 2;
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

fn reset(mut shown: ResMut<Shown>) {
    shown.0 = None;
}

pub struct BrViewPlugin;

impl Plugin for BrViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Shown>()
            .add_systems(Update, reset.run_if(resource_added::<Sim>))
            .add_systems(Update, platform.after(reset).run_if(resource_exists::<Sim>));
    }
}
