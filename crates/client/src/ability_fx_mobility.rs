//! What the mobility abilities look and sound like (Task 16 B1, `docs/port/abilities.md` "Mobility (B1)"): the sim's
//! `AbilityEvent::Mobility` moments and the state (`rusty1v1_sim::abilities`). Drawing only; nothing feeds back.
//!
//! * **Sounds** (Task 17, `ability_art.rs`, their MasterAudio groups): Dash, Leap (3D at the player), Death From
//!   Above and On The Run (2D, the owner only, `IsMine`), Bat Swarm (start and end, 3D), Shadow Clone's disappear
//!   (2D, owner) and reappear (3D), Ambush (2D, the shooter); Sprint and Slice have no UX asset on disk: their scene
//!   groups `SprintStart` and `Slice` are taken by name **(inferred)**.
//! * **Effects** (Task 17): the original's particle systems (`DashFX`, `LeapVFX`, `BatSwarmAppearVFX`, `BatSwarmVFX`,
//!   `ShadowInvisibilityFX`, `ShadowCloneReappearFX`, `ShadowCloneDissipateFX`, `AmbushHitFX`) through
//!   `ability_art.rs`. Without `ignored/assets/abilities/` (optional), Task 16's **stand-ins** drawn with gizmos
//!   (rings, puffs, a swarm of dots, streaks); Sprint's and Slice's effects stay stand-ins (no UX asset).
//! * **Invisibility**: Shadow Clone dissolves the skin and weapon renderers for everyone (`SetRenderersState(false)`);
//!   the owner and teammates see `InvisibilityEffect` where the player is (a stand-in ring). Bat Swarm fades the player
//!   (`SetPlayerFaded`) inside the swarm: here the body is hidden behind the swarm stand-in **(inferred)**.
//! * **The decoy** (`ShadowCloneController`) is drawn as the owner's character in the owner's skin, idling
//!   **(inferred: the original copies the animator's values and runs a dummy motor; the weapon clone is left out)**,
//!   with the owner's name tag for the others (`InitPlayerIndicator`, as `net.rs` draws a player's) and the enemy
//!   rim outline (`GetRimOutlineForPlayer`), which enemy players get too (`PlayerSkinManager.UpdateSilhouettesAndOutlines`).
use bevy::prelude::*;
use rusty1v1_sim::abilities::{self, mobility, AbilityEvent, StatusKind};
use rusty1v1_sim::event::Target;
use rusty1v1_sim::{EntityId, SimEvent};
use std::collections::HashMap;

use crate::ability_art::{AbilityArt, Kept};
use crate::character::{self, CharacterArt, Rigs};
use crate::scene::{Avatars, MainCamera, SceneSet};
use crate::sim::Sim;
use crate::skins::Skins;
use crate::toon::{Toon, ToonMaterial};

/// `PlayerColors.asset` `EnemyRimOutline`: `RimColor` (1, 0.212, 0.322, 1), `RimMin` 0.1, `RimMax` 0.5.
pub fn enemy_rim(m: &mut ToonMaterial) {
    let c = Color::srgb(1.0, 0.211_764_72, 0.321_568_64).to_linear();
    m.toon.rim_color = Vec4::new(c.red, c.green, c.blue, 1.0);
    m.toon.spec.z = 0.1;
    m.toon.spec.w = 0.5;
    m.toon.flags.x = 1.0;
}

/// What a kept effect stands for.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum FxKey {
    Swarm(EntityId),
    Invisible(EntityId),
}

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
    /// Drawn decoys: their root and name tag, by id.
    decoys: HashMap<u32, Entity>,
    tags: HashMap<u32, Entity>,
    kept: Kept<FxKey>,
    /// Each material's own rim (`_cachedRimOutlineData`), to put back when it is no enemy's.
    rims: HashMap<AssetId<ToonMaterial>, (Vec4, f32, f32, f32)>,
}

/// The sim's moments: sounds and one-shot effects (stand-ins without the art).
fn events(
    mut commands: Commands,
    sim: Res<Sim>,
    mut art: ResMut<AbilityArt>,
    mut fx: ResMut<MobFx>,
) {
    let w = sim.world();
    let at = |p: EntityId| w.avatar(p).map_or(Vec3::ZERO, |a| a.pos);
    let facing = |p: EntityId| {
        let yaw = w.avatar(p).map_or(0.0, |a| a.yaw);
        Transform::from_translation(at(p)).with_rotation(Quat::from_rotation_y(yaw))
    };
    let real = art.loaded();
    let puff = |fx: &mut MobFx, k: Kind, p: Vec3| {
        if !real {
            fx.puffs.push((k, p, 0.0));
        }
    };
    for e in &sim.events {
        match *e {
            SimEvent::Ability {
                player,
                what: AbilityEvent::Mobility(m),
            } => {
                let mine = player == sim.me;
                match m {
                    // `DashBehaviour.cs:53`: `DashSound` at the player; `DashEffect` there.
                    mobility::Event::Dash { on: true } => {
                        art.sound(&mut commands, "Dash", Some(at(player)));
                        art.effect(&mut commands, "DashFX", facing(player), 1.0);
                        puff(&mut fx, Kind::Streak(player), at(player));
                    }
                    // `LeapAbility.cs:34`: `LeapSound` at the player; `SpawnVFX` there.
                    mobility::Event::Leap => {
                        art.sound(&mut commands, "LeapSFX", Some(at(player)));
                        art.effect(&mut commands, "LeapVFX", facing(player), 1.0);
                        puff(&mut fx, Kind::Ring(VIOLET), at(player));
                    }
                    // `DeathFromAboveBehaviour.cs:110-112`: 2D, the owner's.
                    mobility::Event::SlowFall { on: true } if mine => {
                        art.sound(&mut commands, "DeathFromAboveSFX", None);
                    }
                    // `BatSwarmBehaviour.cs:65, 77`: `AppearSFX` at the player and `AppearVFX`, both times.
                    mobility::Event::Swarm { .. } => {
                        art.sound(&mut commands, "BatSwarmActivationSFX", Some(at(player)));
                        art.effect(&mut commands, "BatSwarmAppearVFX", facing(player), 1.0);
                        puff(&mut fx, Kind::Puff(BATS), at(player));
                    }
                    // `ShadowCloneBehaviour.cs:61`: `DisappearSound`, 2D, the owner's.
                    mobility::Event::Teleport { from, .. } => {
                        if mine {
                            art.sound(&mut commands, "ShadowCloneDisappear", None);
                        }
                        puff(&mut fx, Kind::Puff(SHADOW), from);
                    }
                    // `:66`: `ReappearSound` at the player; `ReappearEffect` there.
                    mobility::Event::Reappear => {
                        art.sound(&mut commands, "ShadowCloneReappear", Some(at(player)));
                        art.effect(&mut commands, "ShadowCloneReappearFX", facing(player), 1.0);
                        puff(&mut fx, Kind::Ring(SHADOW), at(player));
                    }
                    // `ShadowCloneController.Dissipate`: `_dissipationEffect` at its centre.
                    mobility::Event::Dissipate { at, .. } => {
                        art.effect(
                            &mut commands,
                            "ShadowCloneDissipateFX_0",
                            Transform::from_translation(at),
                            1.0,
                        );
                        puff(&mut fx, Kind::Puff(SHADOW), at - Vec3::Y * 0.9);
                    }
                    // `OnTheRunBehaviour.cs:74-76`: `TriggerSound`, 2D, the owner's.
                    mobility::Event::Boost { on: true } if mine => {
                        art.sound(&mut commands, "OnTheRunSFX", None);
                    }
                    // `SliceBehaviour.cs:81`: `SliceSound` at the player (group `Slice`, inferred).
                    mobility::Event::Slice { on: true } => {
                        art.sound(&mut commands, "Slice", Some(at(player)));
                        fx.puffs.push((Kind::Streak(player), at(player), 0.0));
                    }
                    mobility::Event::SliceHit { target } => {
                        fx.puffs.push((Kind::Puff(BLOOD), at(target), 0.0));
                    }
                    // `SprintAbility.cs:20`: `SprintStartSound` at the player (group `SprintStart`, inferred).
                    mobility::Event::Sprint { on: true } => {
                        art.sound(&mut commands, "SprintStart", Some(at(player)));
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
                    art.sound(&mut commands, "AmbushSFX", None);
                }
                art.effect(
                    &mut commands,
                    "AmbushHitFX",
                    Transform::from_translation(point),
                    1.0,
                );
                puff(&mut fx, Kind::Puff(SHADOW), point - Vec3::Y * 0.9);
            }
            _ => {}
        }
    }
}

/// The kept effects: `BatSwarmVFX` around a flyer, `InvisibilityEffect` on an invisible player for his side.
fn kept(mut commands: Commands, sim: Res<Sim>, mut art: ResMut<AbilityArt>, mut fx: ResMut<MobFx>) {
    let w = sim.world();
    let mut want = Vec::new();
    for a in w.avatars.iter().filter(|a| a.alive) {
        let t = Transform::from_translation(sim.feet(a.id, sim.alpha()));
        if mobility::intangible(w, a.id) {
            want.push((FxKey::Swarm(a.id), "BatSwarmVFX", t, 1.0, 0.0));
        } else if abilities::has_status(w, a.id, StatusKind::Invisible) && sees_through(&sim, a.id)
        {
            want.push((FxKey::Invisible(a.id), "ShadowInvisibilityFX", t, 1.0, 0.0));
        }
    }
    fx.kept.effects(&mut commands, &mut art, want);
}

/// Would the shooter's Ambush add to this hit (`AmbushDamageModifier.GetBonusDamage` gives more than 0)?
fn ambushed(sim: &Sim, shooter: EntityId, victim: EntityId, point: Vec3) -> bool {
    abilities::damage_bonus(sim.world(), shooter, victim, point, 100) > 100
}

/// The stand-ins, the swarm around a flying player and the invisibility effect.
fn draw(
    time: Res<Time>,
    sim: Res<Sim>,
    art: Res<AbilityArt>,
    mut fx: ResMut<MobFx>,
    mut gizmos: Gizmos,
) {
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
    if art.loaded() {
        return;
    }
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

/// The decoy's name tag (`ShadowCloneController.InitPlayerIndicator`: the owner's nickname, as a player's): the
/// others see it over its head, the owner does not (his own indicator is hidden, `photonView.IsMine`). Drawn as
/// `net.rs` draws a player's tag.
#[derive(Component)]
struct DecoyTag;

fn decoy_tags(
    mut commands: Commands,
    sim: Res<Sim>,
    mut fx: ResMut<MobFx>,
    camera: Single<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut nodes: Query<(&mut Node, &mut Visibility), With<DecoyTag>>,
    ui_scale: Res<bevy::ui::UiScale>,
) {
    let (camera, view) = *camera;
    // Viewport points are window pixels; UI nodes are scaled by `UiScale` (the canvas scaler, B-21).
    let k = 1.0 / ui_scale.0.max(1e-3);
    let w = sim.world();
    let list = w
        .abilities
        .as_ref()
        .map_or(&[][..], |s| &s.mobility.decoys[..]);
    fx.tags.retain(|id, tag| {
        let keep = list.iter().any(|d| d.id == *id && d.owner != sim.me);
        if !keep {
            commands.entity(*tag).try_despawn();
        }
        keep
    });
    for d in list.iter().filter(|d| d.owner != sim.me) {
        let Some(name) = sim
            .roster()
            .iter()
            .find(|r| r.player == d.owner)
            .map(|r| r.name.clone())
        else {
            continue;
        };
        let tag = *fx.tags.entry(d.id).or_insert_with(|| {
            commands
                .spawn((
                    DecoyTag,
                    Text::new(name.clone()),
                    TextFont::from_font_size(15.0),
                    TextShadow::default(),
                    Node {
                        position_type: PositionType::Absolute,
                        ..default()
                    },
                    Visibility::Hidden,
                ))
                .id()
        });
        let Ok((mut node, mut visible)) = nodes.get_mut(tag) else {
            continue;
        };
        match camera
            .world_to_viewport(view, d.pos + Vec3::Y * 2.1)
            .ok()
            .map(|p| p * k)
        {
            Some(p) => {
                node.left = px(p.x - 4.0 * name.chars().count() as f32);
                node.top = px(p.y);
                visible.set_if_neq(Visibility::Inherited);
            }
            None => {
                visible.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

/// The enemy rim outline (`PlayerColors.GetRimOutlineForPlayer`, `PlayerSkinManager.UpdateSilhouettesAndOutlines`):
/// every other player's body and every decoy of another side get `EnemyRimOutline`; one's own and teammates' keep
/// their material's own rim (`_cachedRimOutlineData`).
fn rims(
    sim: Res<Sim>,
    rigs: Res<Rigs>,
    mut fx: ResMut<MobFx>,
    mut toons: ResMut<Assets<ToonMaterial>>,
) {
    let w = sim.world();
    let decoys = w
        .abilities
        .as_ref()
        .map_or(&[][..], |s| &s.mobility.decoys[..]);
    let enemy = |p: EntityId| p != sim.me && !abilities::teammates(w, sim.me, p);
    let mut wants: Vec<(&Vec<Handle<ToonMaterial>>, bool)> = Vec::new();
    for a in &w.avatars {
        if let Some(r) = rigs.0.get(&a.id) {
            wants.push((&r.toons, enemy(a.id)));
        }
    }
    for d in decoys {
        if let Some(r) = rigs.0.get(&rig(d.id)) {
            wants.push((&r.toons, enemy(d.owner)));
        }
    }
    for (handles, enemy) in wants {
        for h in handles {
            let Some(m) = toons.get(h) else { continue };
            let own = *fx.rims.entry(h.id()).or_insert((
                m.toon.rim_color,
                m.toon.spec.z,
                m.toon.spec.w,
                m.toon.flags.x,
            ));
            let mut want = m.clone();
            if enemy {
                enemy_rim(&mut want);
            } else {
                (
                    want.toon.rim_color,
                    want.toon.spec.z,
                    want.toon.spec.w,
                    want.toon.flags.x,
                ) = own;
            }
            if rim_of(&want.toon) != rim_of(&m.toon) {
                if let Some(mut m) = toons.get_mut(h) {
                    m.toon = want.toon;
                }
            }
        }
    }
}

fn rim_of(t: &Toon) -> (Vec4, f32, f32, f32) {
    (t.rim_color, t.spec.z, t.spec.w, t.flags.x)
}

/// A new match starts with nothing kept.
fn reset(mut fx: ResMut<MobFx>) {
    fx.kept.clear();
}

pub struct AbilityFxMobilityPlugin;

impl Plugin for AbilityFxMobilityPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MobFx>()
            .add_systems(Update, reset.run_if(resource_added::<Sim>))
            .add_systems(Update, events.in_set(SceneSet::Frame))
            .add_systems(
                Update,
                (
                    draw,
                    decoys,
                    kept,
                    rims,
                    decoy_tags,
                    hide.after(crate::scene::avatars),
                )
                    .in_set(SceneSet::Draw)
                    .after(reset),
            );
    }
}
