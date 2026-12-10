//! What the mobility abilities look and sound like (Task 16 B1, `docs/port/abilities.md` "Mobility (B1)"): the sim's
//! `AbilityEvent::Mobility` moments and the state (`rusty1v1_sim::abilities`). Drawing only; nothing feeds back.
//!
//! * **Sounds**: the original's clips (`Assets/AudioClip/`, `boot::SOUNDS` `audio/ability_*`): Dash, Leap, Death From
//!   Above and On The Run (the owner only, `IsMine`), Bat Swarm (start and end), Shadow Clone's disappear (owner) and
//!   reappear, Ambush (the shooter). Sprint and Slice have no UX asset on disk: silent.
//! * **Effects**: the original's are particle systems (`DashEffect`, `SpawnVFX`, `AppearVFX`, `BatSwarmVFX`,
//!   `InvisibilityEffect`, `ReappearEffect`, `_dissipationEffect`, `SuccessfulHitVFX`, the slice trail), not converted:
//!   **stand-ins** drawn with gizmos (rings, puffs, a swarm of dots, streaks) in the effects' colours.
//! * **Invisibility**: Shadow Clone dissolves the skin and weapon renderers for everyone (`SetRenderersState(false)`);
//!   the owner and teammates see `InvisibilityEffect` where the player is (a stand-in ring). Bat Swarm fades the player
//!   (`SetPlayerFaded`) inside the swarm: here the body is hidden behind the swarm stand-in **(inferred)**.
//! * **The decoy** (`ShadowCloneController`) is drawn as the owner's character in the owner's skin, idling
//!   **(inferred: the original copies the animator's values and runs a dummy motor; the weapon clone is left out)**.
use bevy::prelude::*;
use rusty1v1_sim::abilities::{self, mobility, AbilityEvent, StatusKind};
use rusty1v1_sim::event::Target;
use rusty1v1_sim::{EntityId, SimEvent};
use std::collections::HashMap;

use crate::boot::Library;
use crate::character::{self, CharacterArt, Rigs};
use crate::fx::play;
use crate::scene::{Avatars, SceneSet};
use crate::sim::Sim;
use crate::skins::Skins;

/// Rig ids of decoy models: in the stage range `character::forget` keeps (`> MAX - 16`), below the stages' own
/// (`MAX` .. `MAX - 3`). shortcut: 8 slots by decoy id, enough while a decoy (3 s) outlives at most 3 cooldowns;
/// widen the range if more decoys can live at once.
fn rig(decoy: u32) -> EntityId {
    EntityId::MAX - 15 + decoy % 8
}
/// How long the one-shot stand-ins last, seconds (`DashBehaviour.AnimationDespawnDelay` 0.2 for the dash's).
const PUFF_TIME: f32 = 0.6;

const DASH: Color = Color::srgb(0.79, 0.9, 1.0);
const VIOLET: Color = Color::srgb(0.7, 0.4, 1.0);
const BATS: Color = Color::srgb(0.25, 0.05, 0.15);
const SHADOW: Color = Color::srgb(0.35, 0.2, 0.55);
const BLOOD: Color = Color::srgb(0.85, 0.1, 0.15);

#[derive(Clone, Copy)]
enum Kind {
    /// A dash's or slice's streak from where it started to the player.
    Streak(EntityId),
    Ring(Color),
    Puff(Color),
}

#[derive(Resource, Default)]
struct MobFx {
    /// One-shot stand-ins: what, where, age.
    puffs: Vec<(Kind, Vec3, f32)>,
    /// Drawn decoys: their root, by id.
    decoys: HashMap<u32, Entity>,
}

/// The sim's moments: sounds and one-shot stand-ins.
fn events(mut commands: Commands, sim: Res<Sim>, lib: Res<Library>, mut fx: ResMut<MobFx>) {
    let w = sim.world();
    let at = |p: EntityId| w.avatar(p).map_or(Vec3::ZERO, |a| a.pos);
    for e in &sim.events {
        match *e {
            SimEvent::Ability {
                player,
                what: AbilityEvent::Mobility(m),
            } => {
                let mine = player == sim.me;
                match m {
                    mobility::Event::Dash { on: true } => {
                        play(&mut commands, &lib, "audio/ability_dash");
                        fx.puffs.push((Kind::Streak(player), at(player), 0.0));
                    }
                    mobility::Event::Leap => {
                        play(&mut commands, &lib, "audio/ability_leap");
                        fx.puffs.push((Kind::Ring(VIOLET), at(player), 0.0));
                    }
                    mobility::Event::SlowFall { on: true } if mine => {
                        play(&mut commands, &lib, "audio/ability_death_from_above");
                    }
                    mobility::Event::Swarm { .. } => {
                        play(&mut commands, &lib, "audio/ability_bat_swarm");
                        fx.puffs.push((Kind::Puff(BATS), at(player), 0.0));
                    }
                    mobility::Event::Teleport { from, .. } => {
                        if mine {
                            play(&mut commands, &lib, "audio/ability_shadow_disappear");
                        }
                        fx.puffs.push((Kind::Puff(SHADOW), from, 0.0));
                    }
                    mobility::Event::Reappear => {
                        play(&mut commands, &lib, "audio/ability_shadow_reappear");
                        fx.puffs.push((Kind::Ring(SHADOW), at(player), 0.0));
                    }
                    mobility::Event::Dissipate { at, .. } => {
                        fx.puffs.push((Kind::Puff(SHADOW), at - Vec3::Y * 0.9, 0.0));
                    }
                    mobility::Event::Boost { on: true } if mine => {
                        play(&mut commands, &lib, "audio/ability_on_the_run");
                    }
                    mobility::Event::Slice { on: true } => {
                        fx.puffs.push((Kind::Streak(player), at(player), 0.0));
                    }
                    mobility::Event::SliceHit { target } => {
                        fx.puffs.push((Kind::Puff(BLOOD), at(target), 0.0));
                    }
                    mobility::Event::Sprint { on: true } => {
                        fx.puffs.push((Kind::Ring(DASH), at(player), 0.0));
                    }
                    _ => {}
                }
            }
            // `AmbushBehaviour.OnBackAttackSuccess`: the effect at the hit for everyone, the sound for the shooter.
            // The sim adds the bonus; whether it did is worked out again here from the same rule.
            SimEvent::Hit {
                shooter,
                target: Target::Avatar(v),
                point,
                damage,
                ..
            } if damage > 0 && ambushed(&sim, shooter, v, point) => {
                if shooter == sim.me {
                    play(&mut commands, &lib, "audio/ability_ambush");
                }
                fx.puffs
                    .push((Kind::Puff(SHADOW), point - Vec3::Y * 0.9, 0.0));
            }
            _ => {}
        }
    }
}

/// Would the shooter's Ambush add to this hit (`AmbushDamageModifier.GetBonusDamage` gives more than 0)?
fn ambushed(sim: &Sim, shooter: EntityId, victim: EntityId, point: Vec3) -> bool {
    abilities::damage_bonus(sim.world(), shooter, victim, point, 100) > 100
}

/// The stand-ins, the swarm around a flying player and the invisibility effect.
fn draw(time: Res<Time>, sim: Res<Sim>, mut fx: ResMut<MobFx>, mut gizmos: Gizmos) {
    let dt = time.delta_secs();
    let feet = |p: EntityId| sim.feet(p, 1.0);
    fx.puffs.retain_mut(|(kind, pos, age)| {
        *age += dt;
        let k = (*age / PUFF_TIME).min(1.0);
        match *kind {
            Kind::Streak(p) => {
                let to = feet(p);
                for h in [0.3, 0.6, 0.9, 1.2, 1.5] {
                    let up = Vec3::Y * h;
                    gizmos.line(*pos + up, to + up, DASH.with_alpha(1.0 - k));
                }
            }
            Kind::Ring(c) => {
                let iso = Isometry3d::new(
                    *pos + Vec3::Y * 0.05,
                    Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
                );
                gizmos.circle(iso, 0.3 + 1.5 * k, c.with_alpha(1.0 - k));
            }
            Kind::Puff(c) => {
                for i in 0..8 {
                    let a = i as f32 * std::f32::consts::TAU / 8.0;
                    let off =
                        Vec3::new(a.cos(), 0.6 + 0.4 * (i % 2) as f32, a.sin()) * (0.3 + 0.9 * k);
                    gizmos.sphere(
                        Isometry3d::from_translation(*pos + Vec3::Y + off),
                        0.12,
                        c.with_alpha(1.0 - k),
                    );
                }
            }
        }
        *age < PUFF_TIME
    });
    let w = sim.world();
    let t = time.elapsed_secs();
    for a in w.avatars.iter().filter(|a| a.alive) {
        let pos = sim.feet(a.id, 1.0) + Vec3::Y;
        if mobility::intangible(w, a.id) {
            // `BatSwarmVFX` stand-in: bats circling the body.
            for i in 0..14 {
                let f = i as f32;
                let ang = t * (3.0 + f * 0.17) + f * 0.9;
                let off = Vec3::new(ang.cos() * 0.7, (t * 2.0 + f).sin() * 0.6, ang.sin() * 0.7);
                gizmos.sphere(Isometry3d::from_translation(pos + off), 0.07, BATS);
            }
        } else if abilities::has_status(w, a.id, StatusKind::Invisible) && sees_through(&sim, a.id)
        {
            // `InvisibilityEffect` stand-in for the owner and teammates.
            let iso = Isometry3d::new(
                pos - Vec3::Y * 0.95,
                Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
            );
            gizmos.circle(iso, 0.55 + 0.05 * (t * 6.0).sin(), SHADOW);
        }
    }
}

/// The owner and teammates see where an invisible player is (`isTeammate = IsTeammate || IsMine`).
fn sees_through(sim: &Sim, id: EntityId) -> bool {
    id == sim.me || abilities::teammates(sim.world(), sim.me, id)
}

/// Hidden bodies: invisible (Shadow Clone) or inside the swarm (Bat Swarm). After the scene shows the living.
fn hide(sim: Res<Sim>, avatars: Res<Avatars>, mut vis: Query<&mut Visibility>) {
    let w = sim.world();
    for (a, view) in w.avatars.iter().zip(&avatars.views) {
        let hidden =
            mobility::intangible(w, a.id) || abilities::has_status(w, a.id, StatusKind::Invisible);
        if hidden {
            if let Ok(mut v) = vis.get_mut(view.root) {
                v.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

/// The decoys: the owner's character where the sim has them, idling.
#[allow(clippy::too_many_arguments)]
fn decoys(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<Sim>,
    mut fx: ResMut<MobFx>,
    art: Option<Res<CharacterArt>>,
    skins: Option<Res<Skins>>,
    mut rigs: ResMut<Rigs>,
    mut players: Query<&mut AnimationPlayer>,
    mut transforms: Query<&mut Transform>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let w = sim.world();
    let list = w
        .abilities
        .as_ref()
        .map_or(&[][..], |s| &s.mobility.decoys[..]);
    fx.decoys.retain(|id, root| {
        let keep = list.iter().any(|d| d.id == *id);
        if !keep {
            commands.entity(*root).try_despawn();
            rigs.0.remove(&(rig(*id)));
        }
        keep
    });
    for d in list {
        let root = *fx.decoys.entry(d.id).or_insert_with(|| {
            let root = commands
                .spawn((Transform::from_translation(d.pos), Visibility::default()))
                .id();
            let wanted = sim
                .roster()
                .iter()
                .find(|r| r.player == d.owner)
                .map(|r| r.skin.clone());
            let scene = match (&art, &skins) {
                (Some(art), Some(skins)) => {
                    match skins.choose(wanted.as_deref().unwrap_or(&skins.data.default), true) {
                        (_, Some(found)) => Some(found),
                        _ => Some((art.scene.clone(), 0.0)),
                    }
                }
                (Some(art), None) => Some((art.scene.clone(), 0.0)),
                _ => None,
            };
            match scene {
                Some((scene, offset)) => {
                    character::spawn_model(&mut commands, scene, offset, root, rig(d.id));
                }
                None => {
                    // No character art (CI builds, `--capsules`): a capsule like the scene's.
                    let r = w.cfg.player.body.capsule.radius;
                    let h = w.cfg.player.body.capsule.height;
                    commands.spawn((
                        Mesh3d(meshes.add(Capsule3d::new(r, h - 2.0 * r))),
                        MeshMaterial3d(materials.add(Color::srgb(0.95, 0.78, 0.12))),
                        Transform::from_xyz(0.0, h * 0.5, 0.0),
                        ChildOf(root),
                    ));
                }
            }
            root
        });
        if let Ok(mut t) = transforms.get_mut(root) {
            t.translation = d.pos;
            t.rotation = Quat::from_rotation_y(d.yaw);
        }
        if let (Some(art), Some(rig)) = (&art, rigs.0.get_mut(&(rig(d.id)))) {
            character::idle(art, rig, time.delta_secs(), &mut players);
        }
    }
}

pub struct AbilityFxMobilityPlugin;

impl Plugin for AbilityFxMobilityPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MobFx>()
            .add_systems(Update, events.in_set(SceneSet::Frame))
            .add_systems(
                Update,
                (draw, decoys, hide.after(crate::scene::avatars)).in_set(SceneSet::Draw),
            );
    }
}
