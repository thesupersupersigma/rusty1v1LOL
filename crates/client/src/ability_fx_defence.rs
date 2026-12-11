//! The defence abilities as the sim has them (Task 16 B3, `abilities/defence.rs`): Sentinel's barrier and its
//! shockwave, Protective Armor's shield, Caesar's soldiers and their javelins, Frosty's snowball and its burst,
//! Frosty Recovery's ice chunk and goo. Drawing only, read from `World::abilities` and the `AbilityEvent::Defence`
//! events. Task 17: the original's sounds, particle effects and prefab meshes through `ability_art.rs` (cited
//! where they play), the soldiers in gold and City Of Gold's golden pieces. Without `ignored/assets/abilities/`
//! (optional) they are silent and drawn as the Task 16 stand-ins: plain translucent shapes in the abilities' colours.
//! The soldier is **(inferred)** Caesar's own Leader skin (`lol.1v1.playerskins.pack.65`, an Ancient Empire body
//! like the original's `SM_Chr_Captain_Male_01`, which is no baked skin here) in `Mythic_Gold_2_0.mat`, idling.
use bevy::gltf::Gltf;
use bevy::prelude::*;
use rusty1v1_sim::abilities::defence::{Event, ShotKind, SOLDIER_HEIGHT, SOLDIER_RADIUS};
use rusty1v1_sim::abilities::{self, class_of, AbilityEvent, Class, StatusKind};
use rusty1v1_sim::{EntityId, SimEvent};
use std::collections::{HashMap, HashSet};

use crate::ability_art::{AbilityArt, Kept};
use crate::character::{self, CharacterArt, Rigs};
use crate::pieces::PieceViews;
use crate::scene::SceneSet;
use crate::sim::Sim;
use crate::skins::Skins;
use crate::toon::ToonMaterial;

/// The skin the soldiers wear here (see the module's notes).
const SOLDIER_SKIN: &str = "lol.1v1.playerskins.pack.65";
/// `BarrierShockwaveBehaviour._pitchIncreasePerHit` (`BarrierShockwave_0.prefab`: 0.05).
const PITCH_PER_HIT: f32 = 0.05;
/// `SnowballBehaviour._velocityForMaxRollVolume` (`Snowball_0.prefab`: 8 m/s).
const ROLL_FULL_SPEED: f32 = 8.0;

/// Rig ids of soldier models: in the stage range `character::forget` keeps, below the decoys'. shortcut: 4 slots
/// by soldier id (two Caesars' `MaxCapacity` 2); widen the range for more.
fn soldier_rig(id: u32) -> EntityId {
    EntityId::MAX - 7 + id % 4
}

/// What a kept effect or sound stands for.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum FxKey {
    Barrier(u32),
    Spawn(u32),
    Build(u32),
    Ball(u32),
    Ice(u32),
    Goo(u32),
    Shield(EntityId),
}

/// The original's look, once `abilities.ron` is in.
#[derive(Resource, Default)]
struct Art {
    effects: Kept<FxKey>,
    loops: Kept<FxKey>,
    /// Models by what they show.
    models: HashMap<Key, Entity>,
    /// Soldiers drawn as a character: their root.
    soldiers: HashMap<u32, Entity>,
    /// Shielded players last frame, and those whose shield is going (`ShieldDisappearSound` played).
    shielded: HashSet<EntityId>,
    fading: HashSet<EntityId>,
    /// `Mythic_Gold_2_0.mat` (the soldiers) and `Builds_Golden_0.mat` (City Of Gold).
    gold: Option<Handle<ToonMaterial>>,
    golden_pieces: Option<Handle<ToonMaterial>>,
    /// Pieces already painted gold.
    painted: HashSet<Entity>,
}

/// `Mythic_Gold_2_0.mat` (`PlayerToonShaderMythic_Specular`): the soldier's gold (its emission sheen left out).
fn gold() -> ToonMaterial {
    let props = serde_json::json!({"props": {
        "_HColor": [1.0, 1.0, 1.0, 1.0], "_SColor": [0.36862746, 0.2, 0.007843138, 1.0],
        "_RampThreshold": 0.01, "_RampSmoothing": 0.001, "_LightWrapFactor": 1.0,
        "_SpecularColor": [0.6415094, 0.41952848, 0.23905303, 1.0], "_SpecularShadowAttenuation": 2.72,
        "_SpecularRoughnessPBR": 0.651, "_UseRim": 1.0, "_RimMin": 0.21, "_RimMax": 1.19,
        "_RimColor": [0.5019608, 0.4627451, 0.015686275, 1.0],
    }});
    let c = Color::srgb(0.411, 0.209_836_86, 0.0).to_linear();
    ToonMaterial::from_extras(&props, c, None, None, false).expect("props are set")
}

/// `Builds_Golden_0.mat` (`FadeToonShader`, `CityOfGoldUXData.BuildingMaterial` -> `Golden_0.asset`): the
/// building pieces' toon numbers with the gold colours and `Stone_builds_color_map_0.png`.
fn golden_pieces(base: Option<Handle<Image>>) -> ToonMaterial {
    let props = serde_json::json!({"props": {
        "_HColor": [0.7264151, 0.52415836, 0.0, 1.0], "_SColor": [0.5529412, 0.4609266, 0.32941177, 1.0],
        "_RampThreshold": 0.5, "_RampSmoothing": 0.2, "_LightWrapFactor": 1.0,
        "_SpecularColor": [1.0, 0.7198543, 0.0, 1.0], "_SpecularShadowAttenuation": 1.0, "_SpecularRoughnessPBR": 0.5,
    }});
    let c = Color::srgb(1.0, 0.721_568_64, 0.0).to_linear();
    let mut m = ToonMaterial::from_extras(&props, c, base, None, false).expect("props are set");
    m.double_sided = true;
    m
}

/// The barrier's front `BoxCollider` (`BarrierShockwave.prefab`): 6.5 x 3 x 0.1 m.
const BARRIER_SIZE: Vec3 = Vec3::new(6.5, 3.0, 0.1);
/// How long a shockwave or burst flash stays, seconds.
const FLASH: f32 = 0.45;

/// What a drawn entity stands for.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Barrier(u32),
    Soldier(u32),
    Snowball(u32),
    Shot(u32),
    Goo(u32),
    Shield(u32),
}

#[derive(Resource, Default)]
struct Drawn {
    things: HashMap<Key, Entity>,
    looks: Option<Looks>,
}

struct Looks {
    cube: Handle<Mesh>,
    ball: Handle<Mesh>,
    soldier: Handle<Mesh>,
    javelin: Handle<Mesh>,
    barrier: Handle<StandardMaterial>,
    shield: Handle<StandardMaterial>,
    gold: Handle<StandardMaterial>,
    building: Handle<StandardMaterial>,
    snow: Handle<StandardMaterial>,
    ice: Handle<StandardMaterial>,
    wood: Handle<StandardMaterial>,
}

/// A flash that fades out and goes.
#[derive(Component)]
struct Flash {
    left: f32,
    grow: f32,
}

fn looks(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> Looks {
    let mut glow = |c: Color| {
        materials.add(StandardMaterial {
            base_color: c,
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        })
    };
    let (barrier, shield, building, ice) = (
        glow(Color::srgba(0.35, 0.75, 1.0, 0.45)),
        glow(Color::srgba(0.45, 0.8, 1.0, 0.22)),
        glow(Color::srgba(1.0, 0.8, 0.3, 0.35)),
        glow(Color::srgba(0.7, 0.92, 1.0, 0.85)),
    );
    let mut solid = |c: Color| {
        materials.add(StandardMaterial {
            base_color: c,
            perceptual_roughness: 0.6,
            ..default()
        })
    };
    Looks {
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        ball: meshes.add(Sphere::new(1.0)),
        soldier: meshes.add(Capsule3d::new(
            SOLDIER_RADIUS,
            SOLDIER_HEIGHT - 2.0 * SOLDIER_RADIUS,
        )),
        javelin: meshes.add(Cylinder::new(0.04, 1.6)),
        barrier,
        shield,
        gold: solid(Color::srgb(0.95, 0.72, 0.2)),
        building,
        snow: solid(Color::srgb(0.95, 0.97, 1.0)),
        ice,
        wood: solid(Color::srgb(0.6, 0.45, 0.25)),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    sim: Res<Sim>,
    art: Res<AbilityArt>,
    kept: Res<Art>,
    mut drawn: ResMut<Drawn>,
    mut transforms: Query<&mut Transform>,
    mut mats: Query<&mut MeshMaterial3d<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let w = sim.world();
    let l = drawn
        .looks
        .get_or_insert_with(|| looks(&mut meshes, &mut materials));
    let (cube, ball, soldier, javelin) = (
        l.cube.clone(),
        l.ball.clone(),
        l.soldier.clone(),
        l.javelin.clone(),
    );
    let (barrier, shield, gold, building, snow, ice, wood) = (
        l.barrier.clone(),
        l.shield.clone(),
        l.gold.clone(),
        l.building.clone(),
        l.snow.clone(),
        l.ice.clone(),
        l.wood.clone(),
    );
    // Everything to draw this frame: (what, where, mesh, material).
    let mut want: Vec<(Key, Transform, Handle<Mesh>, Handle<StandardMaterial>)> = Vec::new();
    // With the original's art these are its models and effects (`art`); the soldiers too once their skin is in.
    let real = art.loaded();
    if let Some(st) = w.abilities.as_ref().filter(|_| !real) {
        let d = &st.defence;
        for b in &d.barriers {
            let t = Transform::from_translation(b.pos)
                .looking_to(b.dir, Vec3::Y)
                .with_scale(BARRIER_SIZE);
            want.push((Key::Barrier(b.id), t, cube.clone(), barrier.clone()));
        }
    }
    if let Some(st) = &w.abilities {
        let d = &st.defence;
        // The soldiers as characters (`soldiers`) once their skin is in; until then (and without the art) capsules.
        for s in d
            .soldiers
            .iter()
            .filter(|s| !kept.soldiers.contains_key(&s.id))
        {
            // Building or dissolving: see-through gold (the dissolve material); standing: gold.
            let mat = if s.progress < 1.0 || s.dead_until.is_some() {
                building.clone()
            } else {
                gold.clone()
            };
            let t = Transform::from_translation(s.pos + Vec3::Y * SOLDIER_HEIGHT * 0.5)
                .with_rotation(Quat::from_rotation_y(s.yaw));
            want.push((Key::Soldier(s.id), t, soldier.clone(), mat));
        }
    }
    if let Some(st) = w.abilities.as_ref().filter(|_| !real) {
        let d = &st.defence;
        for b in &d.snowballs {
            let r = rusty1v1_sim::abilities::defence::BALL_RADIUS * b.scale;
            let t = Transform::from_translation(b.pos).with_scale(Vec3::splat(r));
            want.push((Key::Snowball(b.id), t, ball.clone(), snow.clone()));
        }
        for s in &d.shots {
            let t = match s.kind {
                ShotKind::Javelin => Transform::from_translation(s.pos).with_rotation(
                    Quat::from_rotation_arc(Vec3::Y, s.vel.normalize_or(Vec3::Y)),
                ),
                ShotKind::Ice => Transform::from_translation(s.pos).with_scale(Vec3::splat(0.2)),
            };
            let (mesh, mat) = match s.kind {
                ShotKind::Javelin => (javelin.clone(), wood.clone()),
                ShotKind::Ice => (ball.clone(), ice.clone()),
            };
            want.push((Key::Shot(s.id), t, mesh, mat));
        }
        for g in &d.goo {
            let t = Transform::from_translation(g.pos + Vec3::Y * 0.15)
                .with_scale(Vec3::new(0.5, 0.25, 0.5));
            want.push((Key::Goo(g.id), t, ball.clone(), ice.clone()));
        }
        // Protective Armor's `ShieldVFX` while its status is on.
        for (&id, k) in &st.kits {
            let on = k.statuses.iter().any(|s| {
                s.kind == StatusKind::Defence
                    && class_of(w, s.ability) == Some(Class::ProtectiveArmor)
            });
            if on && w.avatars.get(id as usize).is_some_and(|a| a.alive) {
                let at = sim.feet(id, sim.alpha()) + Vec3::Y * 0.9;
                let t = Transform::from_translation(at).with_scale(Vec3::new(0.75, 1.1, 0.75));
                want.push((Key::Shield(id), t, ball.clone(), shield.clone()));
            }
        }
    }
    let keep: Vec<Key> = want.iter().map(|x| x.0).collect();
    drawn.things.retain(|k, e| {
        let stay = keep.contains(k);
        if !stay {
            commands.entity(*e).try_despawn();
        }
        stay
    });
    for (key, t, mesh, mat) in want {
        match drawn.things.get(&key) {
            Some(&e) => {
                if let Ok(mut tr) = transforms.get_mut(e) {
                    *tr = t;
                }
                if let Ok(mut m) = mats.get_mut(e) {
                    if m.0 != mat {
                        m.0 = mat;
                    }
                }
            }
            None => {
                let e = commands
                    .spawn((Mesh3d(mesh), MeshMaterial3d(mat), t, Visibility::default()))
                    .id();
                drawn.things.insert(key, e);
            }
        }
    }
}

/// The moments: their sounds and one-shot effects; without the art, the shockwave's box and the snowball's burst
/// flash.
fn moments(
    mut commands: Commands,
    sim: Res<Sim>,
    mut art: ResMut<AbilityArt>,
    mut drawn: ResMut<Drawn>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    sounds(&mut commands, &sim, &mut art);
    if art.loaded() {
        return;
    }
    let mut flashes = Vec::new();
    for e in &sim.events {
        let SimEvent::Ability {
            what: AbilityEvent::Defence(d),
            ..
        } = e
        else {
            continue;
        };
        match *d {
            // `CalculateHits`' box: 6.5 x 3 x 6 m ahead of the barrier.
            Event::Shockwave { pos, dir, .. } => {
                let t = Transform::from_translation(pos + dir * 3.0)
                    .looking_to(dir, Vec3::Y)
                    .with_scale(Vec3::new(6.5, 3.0, 6.0));
                flashes.push((t, false));
            }
            Event::Crashed { pos, radius, .. } => {
                flashes.push((
                    Transform::from_translation(pos).with_scale(Vec3::splat(radius)),
                    true,
                ));
            }
            _ => {}
        }
    }
    if flashes.is_empty() {
        return;
    }
    let l = drawn
        .looks
        .get_or_insert_with(|| looks(&mut meshes, &mut materials));
    let (cube, ball) = (l.cube.clone(), l.ball.clone());
    for (t, round) in flashes {
        let mat = materials.add(StandardMaterial {
            base_color: if round {
                Color::srgba(1.0, 1.0, 1.0, 0.6)
            } else {
                Color::srgba(0.4, 0.8, 1.0, 0.5)
            },
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        });
        commands.spawn((
            Mesh3d(if round { ball.clone() } else { cube.clone() }),
            MeshMaterial3d(mat),
            t,
            Flash {
                left: FLASH,
                grow: if round { 1.0 } else { 0.0 },
            },
        ));
    }
}

fn fade(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(
        Entity,
        &mut Flash,
        &mut Transform,
        &MeshMaterial3d<StandardMaterial>,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let dt = time.delta_secs();
    for (e, mut f, mut t, m) in &mut q {
        f.left -= dt;
        if f.left <= 0.0 {
            materials.remove(&m.0);
            commands.entity(e).try_despawn();
            continue;
        }
        t.scale *= 1.0 + f.grow * dt;
        if let Some(mut mat) = materials.get_mut(&m.0) {
            mat.base_color.set_alpha(0.6 * f.left / FLASH);
        }
    }
}

/// The family's sounds and one-shot effects, cited per moment.
fn sounds(commands: &mut Commands, sim: &Sim, art: &mut AbilityArt) {
    let w = sim.world();
    let Some(d) = w.abilities.as_ref().map(|a| &a.defence) else {
        return;
    };
    let feet = |p: EntityId| w.avatars.get(p as usize).map_or(Vec3::ZERO, |a| a.pos);
    let barrier = |id: u32| d.barriers.iter().find(|b| b.id == id);
    let soldier = |id: u32| d.soldiers.iter().find(|s| s.id == id);
    for e in &sim.events {
        let SimEvent::Ability {
            player,
            what: AbilityEvent::Defence(ev),
        } = e
        else {
            continue;
        };
        match *ev {
            // `BarrierShockwaveBehaviour.cs:110`: `AppearSound` at the player.
            Event::BarrierUp { .. } => {
                art.sound(commands, "BarrierShockwaveAppear", Some(feet(*player)));
            }
            // `:205-206`: `AbsorbSound` at the hit, pitched up per hit; `_hitVFXPrefab` there, turned as the barrier.
            Event::Absorbed {
                id, point, hits, ..
            } => {
                let pitch = 1.0 + hits as f32 * PITCH_PER_HIT;
                art.sound_pitched(commands, "BarrierShockwaveAbsorb", Some(point), pitch);
                let dir = barrier(id).map_or(Vec3::NEG_Z, |b| b.dir);
                let t = Transform::from_translation(point).looking_to(dir, Vec3::Y);
                art.effect(commands, "Hit_VFX_Shield_1", t, 1.0);
            }
            // `:113, 125-130`: `BlastSound`; the barrier's `_blastVFX` switched on.
            Event::Shockwave { pos, dir, .. } => {
                art.sound(commands, "BarrierShockwaveBlast", Some(feet(*player)));
                let t = Transform::from_translation(pos).looking_to(dir, Vec3::Y);
                art.effect(
                    commands,
                    "BarrierShockwave_0#BarrierShockwaveExplosion",
                    t,
                    1.0,
                );
            }
            // `RoyalDecreeBehaviour.cs:47`: `SummonSound` at Caesar.
            Event::Summoned { .. } => {
                art.sound(commands, "RoyalDecreeSummonSFX", Some(feet(*player)));
            }
            // `RoyalDecreeSoldier.cs:594`: `_attackSFX` where the javelin starts.
            Event::Javelin { shot, .. } => {
                let at = d
                    .shots
                    .iter()
                    .find(|s| s.id == shot)
                    .map_or(feet(*player), |s| s.start);
                art.sound(commands, "RoyalDecreeThrowSFX", Some(at));
            }
            // `:292-295`: `_destroyVFX` on, `_destructionSFX` at the soldier.
            Event::SoldierDied { id } => {
                if let Some(s) = soldier(id) {
                    art.sound(commands, "RoyalDecreeDestroySFX", Some(s.pos));
                    let t = Transform::from_translation(s.pos)
                        .with_rotation(Quat::from_rotation_y(s.yaw));
                    art.effect(commands, "RoyalDecree_0#FlashExplosionGold", t, 1.0);
                }
            }
            // `SnowballBehaviour.cs:315`: `_appearSound` at the ball.
            Event::Rolling { id } => {
                let at = d
                    .snowballs
                    .iter()
                    .find(|b| b.id == id)
                    .map_or(feet(*player), |b| b.pos);
                art.sound(commands, "SnowballAppear", Some(at));
            }
            // `:283`: `_explodeSound`; the blast's VFX (`SnowballExplosionVFX`) at the ball, its size.
            Event::Crashed { pos, radius, .. } => {
                art.sound(commands, "SnowballExplode", Some(pos));
                let size = radius / 1.2;
                art.effect(
                    commands,
                    "SnowballExplosionVFX",
                    Transform::from_translation(pos),
                    size,
                );
            }
            // `FrostyRecoveryProjectile.cs:29`: `ActivationSFX` at the chunk; `ActivationVFX` at Frosty (inferred
            // place: the behaviour spawns it with the projectile).
            Event::Ice { shot } => {
                let at = d
                    .shots
                    .iter()
                    .find(|s| s.id == shot)
                    .map_or(feet(*player), |s| s.pos);
                art.sound(commands, "FrostyRecoverySFX", Some(at));
                art.effect(
                    commands,
                    "FrostyRecoveryVFX",
                    Transform::from_translation(feet(*player)),
                    1.0,
                );
            }
            _ => {}
        }
    }
}

/// The original's models and kept effects and sounds; Protective Armor's shield sounds.
#[allow(clippy::too_many_arguments)]
fn real(
    mut commands: Commands,
    sim: Res<Sim>,
    gltfs: Res<Assets<Gltf>>,
    mut art: ResMut<AbilityArt>,
    mut kept: ResMut<Art>,
) {
    if !art.loaded() {
        return;
    }
    let w = sim.world();
    let Some(st) = w.abilities.as_ref() else {
        return;
    };
    let d = &st.defence;
    let kept = &mut *kept;
    let feet = |p: EntityId| sim.feet(p, sim.alpha());
    let mut fx: Vec<(FxKey, &'static str, Transform, f32, f32)> = Vec::new();
    let mut loops: Vec<(FxKey, &'static str, Vec3, f32)> = Vec::new();
    let mut models: Vec<(Key, &'static str, Transform)> = Vec::new();
    for b in &d.barriers {
        // `BarrierShockwave.prefab`: the shield's meshes and `_barrierVFX`, placed by `HandleBarrierMovement`.
        let t = Transform::from_translation(b.pos).looking_to(b.dir, Vec3::Y);
        models.push((Key::Barrier(b.id), "barrier", t));
        fx.push((
            FxKey::Barrier(b.id),
            "BarrierShockwave_0#BarrierShockwaveVFX",
            t,
            1.0,
            0.0,
        ));
    }
    for s in &d.soldiers {
        // `RoyalDecreeSoldier.Summon`: `_spawnVFX` plays while it builds (`:368, 520`), `_constructionSFX` with it.
        if s.progress < 1.0 && s.dead_until.is_none() {
            let t = Transform::from_translation(s.pos).with_rotation(Quat::from_rotation_y(s.yaw));
            fx.push((
                FxKey::Spawn(s.id),
                "RoyalDecree_0#AuraChargeYellow",
                t,
                1.0,
                0.0,
            ));
            loops.push((FxKey::Build(s.id), "RoyalDecreeConstructionSFX", s.pos, 1.0));
        }
    }
    for b in &d.snowballs {
        // `Snowball.prefab` at its size (`transform.localScale`) with its snow VFX; `_rollingSound` louder with speed
        // (`CalculateRollingSoundVolume`: `Lerp(0, 1, v^2 / 8^2)`; on the ground assumed).
        let t = Transform::from_translation(b.pos).with_scale(Vec3::splat(b.scale));
        models.push((Key::Snowball(b.id), "snowball", t));
        fx.push((
            FxKey::Ball(b.id),
            "Snowball_0",
            Transform::from_translation(b.pos),
            b.scale,
            0.0,
        ));
        let gain = (b.vel.length_squared() / (ROLL_FULL_SPEED * ROLL_FULL_SPEED)).min(1.0);
        loops.push((FxKey::Ball(b.id), "SnowballRoll", b.pos, gain));
    }
    for s in &d.shots {
        match s.kind {
            ShotKind::Javelin => {
                let t = Transform::from_translation(s.pos)
                    .looking_to(s.vel.normalize_or(Vec3::NEG_Z), Vec3::Y);
                models.push((Key::Shot(s.id), "javelin", t));
            }
            ShotKind::Ice => {
                fx.push((
                    FxKey::Ice(s.id),
                    "FrostyRecoveryProjectile",
                    Transform::from_translation(s.pos),
                    1.0,
                    0.0,
                ));
            }
        }
    }
    for g in &d.goo {
        // `FrostyRecoveryPickup`: the snow mound; `_selfPickupVFX` for its dropper, `_opponentPickupVFX` for enemies
        // (`:77-78`).
        models.push((Key::Goo(g.id), "goo", Transform::from_translation(g.pos)));
        let name = if g.owner == sim.me {
            Some("FrostyRecoveryPickup#LootRayGreen")
        } else if !abilities::teammates(w, sim.me, g.owner) {
            Some("FrostyRecoveryPickup#LootRayRed")
        } else {
            None
        };
        if let Some(n) = name {
            fx.push((
                FxKey::Goo(g.id),
                n,
                Transform::from_translation(g.pos),
                1.0,
                0.0,
            ));
        }
    }
    // Protective Armor (`ProtectiveArmorStatus`): `ShieldVFX` on the player while on; `ShieldAppliedSound` when it
    // comes (`:32-33`), `ShieldDisappearSound` when a player's damage starts its linger (`:49-54`).
    let mut shielded = HashSet::new();
    for (&id, k) in &st.kits {
        let on = k.statuses.iter().any(|s| {
            s.kind == StatusKind::Defence && class_of(w, s.ability) == Some(Class::ProtectiveArmor)
        });
        if on && w.avatars.get(id as usize).is_some_and(|a| a.alive) {
            shielded.insert(id);
            // `ShieldVFX` (`ProtectiveArmorVFX.prefab`): the `Hex Shield Bubble` mesh and its particles.
            models.push((
                Key::Shield(id),
                "shield",
                Transform::from_translation(feet(id)),
            ));
            fx.push((
                FxKey::Shield(id),
                "ProtectiveArmorVFX",
                Transform::from_translation(feet(id)),
                1.0,
                0.0,
            ));
            if !kept.shielded.contains(&id) {
                art.sound(&mut commands, "BarrierShockwaveAppear", Some(feet(id)));
            }
        }
    }
    for e in &sim.events {
        if let SimEvent::Damaged { victim, .. } = *e {
            if shielded.contains(&victim) && kept.fading.insert(victim) {
                art.sound(&mut commands, "ShadowCloneDisappear", Some(feet(victim)));
            }
        }
    }
    kept.fading.retain(|p| shielded.contains(p));
    kept.shielded = shielded;
    kept.effects.effects(&mut commands, &mut art, fx);
    kept.loops.sounds(&mut commands, &mut art, loops);
    let keys: Vec<Key> = models.iter().map(|m| m.0).collect();
    kept.models.retain(|k, e| {
        let stay = keys.contains(k);
        if !stay {
            commands.entity(*e).try_despawn();
        }
        stay
    });
    for (k, name, t) in models {
        match kept.models.get(&k) {
            Some(&e) => {
                commands.entity(e).try_insert(t);
            }
            None => {
                if let Some(e) = art.model(&mut commands, &gltfs, name, t) {
                    kept.models.insert(k, e);
                }
            }
        }
    }
}

/// The soldiers as Caesar's skin in gold, idling, with the enemy rim (`RoyalDecreeSoldier.cs:517-518`); see-through
/// while building or dissolving is left out (the dissolve shader).
#[allow(clippy::too_many_arguments)]
fn soldiers(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<Sim>,
    server: Res<AssetServer>,
    art: Res<AbilityArt>,
    character: Option<Res<CharacterArt>>,
    skins: Option<ResMut<Skins>>,
    mut rigs: ResMut<Rigs>,
    mut kept: ResMut<Art>,
    mut players: Query<&mut AnimationPlayer>,
    mut toons: ResMut<Assets<ToonMaterial>>,
) {
    let w = sim.world();
    let list = w
        .abilities
        .as_ref()
        .map_or(&[][..], |a| &a.defence.soldiers[..]);
    let kept = &mut *kept;
    kept.soldiers.retain(|id, root| {
        let keep = list.iter().any(|s| s.id == *id);
        if !keep {
            commands.entity(*root).try_despawn();
            rigs.0.remove(&soldier_rig(*id));
        }
        keep
    });
    let (Some(character), Some(mut skins), true) = (character, skins, art.loaded()) else {
        return;
    };
    skins.request(&server, SOLDIER_SKIN);
    let gold = kept.gold.get_or_insert_with(|| toons.add(gold())).clone();
    let gold_toon = toons.get(&gold).cloned();
    for s in list {
        if let std::collections::hash_map::Entry::Vacant(slot) = kept.soldiers.entry(s.id) {
            let Some((scene, offset)) = skins.choose(SOLDIER_SKIN, true).1 else {
                continue;
            };
            let root = commands
                .spawn((Transform::from_translation(s.pos), Visibility::default()))
                .id();
            character::spawn_model(&mut commands, scene, offset, root, soldier_rig(s.id));
            slot.insert(root);
        }
        let root = kept.soldiers[&s.id];
        commands.entity(root).try_insert(
            Transform::from_translation(s.pos).with_rotation(Quat::from_rotation_y(s.yaw)),
        );
        if let Some(rig) = rigs.0.get_mut(&soldier_rig(s.id)) {
            character::idle(&character, rig, time.delta_secs(), &mut players);
            // Its own material copies take the gold numbers once, and the enemy rim for enemies.
            let enemy = s.owner != sim.me && !abilities::teammates(w, sim.me, s.owner);
            for h in &rig.toons {
                let Some(base) = &gold_toon else { break };
                let mut want = base.clone();
                if enemy {
                    crate::ability_fx_mobility::enemy_rim(&mut want);
                }
                if toons.get(h).is_some_and(|m| m.toon != want.toon) {
                    if let Some(mut m) = toons.get_mut(h) {
                        *m = want;
                    }
                }
            }
        }
    }
}

/// City Of Gold (`CityOfGoldPassive.Initialize`: `PlayerBuildingManager.BuildingMaterial` = `Golden_0.asset`): the
/// pieces a player with the passive builds are drawn in `Builds_Golden_0.mat`.
fn city_of_gold(
    sim: Res<Sim>,
    art: Res<AbilityArt>,
    views: Res<PieceViews>,
    mut kept: ResMut<Art>,
    mut toons: ResMut<Assets<ToonMaterial>>,
    children: Query<&Children>,
    mut parts: Query<&mut MeshMaterial3d<ToonMaterial>>,
) {
    let w = sim.world();
    let kept = &mut *kept;
    let gold = kept
        .golden_pieces
        .get_or_insert_with(|| toons.add(golden_pieces(art.texture("gold_builds"))))
        .clone();
    let golden = |creator: EntityId| {
        abilities::kit(w, creator)
            .and_then(|k| k.passive)
            .is_some_and(|p| class_of(w, p) == Some(Class::CityOfGold))
    };
    let mut seen = HashSet::new();
    for p in w.pieces.values().filter(|p| golden(p.creator)) {
        let Some(root) = views.root(p.id) else {
            continue;
        };
        seen.insert(root);
        if kept.painted.contains(&root) {
            continue;
        }
        let mut any = false;
        for e in children.iter_descendants(root) {
            if let Ok(mut m) = parts.get_mut(e) {
                m.0 = gold.clone();
                any = true;
            }
        }
        if any {
            kept.painted.insert(root);
        }
    }
    kept.painted.retain(|e| seen.contains(e));
}

/// A new match starts with nothing drawn.
fn reset(mut drawn: ResMut<Drawn>, mut art: ResMut<Art>) {
    drawn.things.clear();
    let gold = (art.gold.take(), art.golden_pieces.take());
    *art = Art::default();
    (art.gold, art.golden_pieces) = gold;
}

pub struct AbilityFxDefencePlugin;

impl Plugin for AbilityFxDefencePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Drawn>()
            .init_resource::<Art>()
            .add_systems(Update, reset.run_if(resource_added::<Sim>))
            .add_systems(
                Update,
                (real, soldiers, city_of_gold.after(crate::pieces::placed))
                    .in_set(SceneSet::Draw)
                    .after(reset)
                    .run_if(resource_exists::<Sim>),
            )
            .add_systems(
                Update,
                moments
                    .in_set(SceneSet::Sync)
                    .run_if(resource_exists::<Sim>),
            )
            .add_systems(
                Update,
                (draw, fade)
                    .in_set(SceneSet::Draw)
                    .after(reset)
                    .run_if(resource_exists::<Sim>),
            );
    }
}
