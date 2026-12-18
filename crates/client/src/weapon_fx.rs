//! The weapons' own effects (Task 20, `docs/port/client.md` "Weapon effects (Task 20)"): muzzle flashes (each weapon
//! skin's `_shotParticles`), bullets with their trails (`BulletController`), line trails (`RailgunShotFX`), impacts
//! (`WeaponEffectsUtils.PlayHitVisualEffects`), explosions (`ExplosionSpawner`) and the projectiles' particles, trails
//! and models, all from `fx_weapons/` (`tools/scripts/weapon_fx_assets.py`: `weapons.ron` says what each weapon
//! plays, `fx.ron` holds the particle systems, which `ability_art.rs` runs). **Optional**: without the folder, or
//! with `--without weapon-fx`, `fx.rs` draws its placeholders (a flash sphere, a line tracer, a fireball).
use bevy::camera::visibility::NoFrustumCulling;
use bevy::gltf::Gltf;
use bevy::prelude::*;
use rusty1v1_sim::data::combat::{AttackType, WeaponDef};
use rusty1v1_sim::event::Target;
use rusty1v1_sim::{projectile, SimEvent};
use serde::Deserialize;
use std::collections::HashMap;

use crate::ability_art::{AbilityArt, LineFx, Stop, LINE_LIFE};
use crate::boot::TextFile;
use crate::input::Look;
use crate::particles::{self, Gradient, Mat, ParticleMaterial};
use crate::scene::{muzzle, Alpha, Avatars, MainCamera, SceneSet};
use crate::sim::Sim;
use rusty1v1_sim::rng::Rng;

const FILE: &str = "fx_weapons/weapons.ron";
const VERSION: u32 = 1;
/// Points sampled along a trail ribbon.
const TRAIL_POINTS: usize = 8;

/// `weapons.ron` (field meanings: `weapon_fx_assets.py`).
#[derive(Deserialize, Default, Resource)]
#[serde(default)]
pub struct Table {
    pub version: u32,
    /// By `WeaponDef::id`.
    pub weapons: HashMap<String, WeaponFx>,
    pub prefabs: HashMap<String, PrefabFx>,
    pub bullets: HashMap<String, BulletDef>,
    pub projectiles: HashMap<String, ProjectileFx>,
    pub player_hit: String,
    pub shield_hit: String,
    pub shield_break: String,
    /// `ExplosionVFXType` (as a string) -> effect.
    pub explosions: HashMap<String, String>,
    pub damage: DamageStyle,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct WeaponFx {
    pub prefab: String,
    pub bullet: String,
    /// `TrailPrefab` (its line and particle effect), "" none.
    pub trail_fx: String,
    pub projectile: String,
    pub building_hit: String,
    pub other_hit: String,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct PrefabFx {
    /// The `WeaponEffects` subclass: `Hitscan`, `Railgun`, `Stream`, `Tesla`, `Melee` or `Other`.
    pub kind: String,
    /// `_weaponFireOrigin` in the prefab (Bevy space).
    pub fire_pos: [f32; 3],
    pub fire_rot: [f32; 4],
    /// Each `WeaponSkinPack`'s `_shotParticles` as an effect, by `_weaponSkinID`.
    pub muzzle: HashMap<String, String>,
    pub use_trail: bool,
    pub spawn_distance: f32,
    pub min_distance: f32,
    pub min_hits_distance: f32,
    /// `RailgunWeaponEffects._shotFX`.
    pub shot_fx: String,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct BulletDef {
    pub speed: f32,
    /// `PoolObject.timeToDestroy`: the pool takes it back then, hit or not.
    pub life: f32,
    pub ribbon: TrailDef,
}

/// A `TrailRenderer`: points live `time` seconds; width x the curve and the colour along the trail (0 the newest
/// point); `pos` its place in a projectile.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct TrailDef {
    pub time: f32,
    pub width: f32,
    pub width_curve: Vec<[f32; 4]>,
    pub color: Gradient,
    pub material: Mat,
    pub pos: [f32; 3],
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct ProjectileFx {
    pub effect: String,
    pub trails: Vec<TrailDef>,
    pub model: String,
}

/// `FloatingDamage` (`DamageNumber.prefab`), `FloatingIconManager._extraHeight`, `GameProperties`' colours.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct DamageStyle {
    pub time: f32,
    pub fixed_size: f32,
    pub min_travel: f32,
    pub max_travel: f32,
    pub height: f32,
    pub scale_curve: Vec<[f32; 4]>,
    pub extra_height: f32,
    pub font_size: f32,
    pub outline: f32,
    pub outline_color: [f32; 4],
    pub font: String,
    pub default_color: [f32; 4],
    pub headshot_color: [f32; 4],
    pub armor_color: [f32; 4],
}

/// The table once loaded and the damage numbers' font.
#[derive(Resource, Default)]
pub struct WeaponFxArt {
    pub table: Option<Table>,
    pub font: Option<Handle<Font>>,
    loading: Option<Handle<TextFile>>,
}

impl WeaponFxArt {
    /// Is the table there and the effects switched on?
    pub fn active(&self, without: Option<&crate::cli::Without>) -> bool {
        self.table.is_some() && without.is_none_or(|w| w.on("weapon-fx"))
    }
}

fn start(server: Res<AssetServer>, mut art: ResMut<WeaponFxArt>) {
    art.loading = Some(server.load(FILE));
}

fn finish(server: Res<AssetServer>, files: Res<Assets<TextFile>>, mut art: ResMut<WeaponFxArt>) {
    let Some(h) = art.loading.clone() else { return };
    if server.load_state(h.id()).is_loading() {
        return;
    }
    art.loading = None;
    let table = files.get(&h).and_then(|f| {
        ron::from_str::<Table>(&f.0)
            .map_err(|e| warn!("{FILE}: {e}"))
            .ok()
            .filter(|t| t.version == VERSION)
    });
    match table {
        Some(t) => {
            info!("{FILE}: {} weapons", t.weapons.len());
            art.font = (!t.damage.font.is_empty())
                .then(|| server.load(format!("fx_weapons/{}", t.damage.font)));
            art.table = Some(t);
        }
        None => info!("no {FILE} (tools/scripts/weapon_fx_assets.py): placeholder weapon effects"),
    }
}

// ------------------------------------------------------------------------------------------------ the rules

/// A hit's effect (`WeaponEffectsUtils.GetHitEffect`): a barrier (the decoy) has none, builds and props the weapon's
/// `BuildingHitPrefab`, a player the player's hit, shield hit or shield break (`PlayerEffects`, by the damage layer:
/// armor before the hit, and all of it taken), anything else (`HitType.Other`) the weapon's `OtherHitPrefab`.
/// Constructs **(inferred)** as builds (`hit_sound` does the same).
pub fn hit_effect<'a>(
    table: &'a Table,
    w: &'a WeaponFx,
    target: &Target,
    armor_before: i32,
    damage: i32,
) -> &'a str {
    match target {
        Target::Decoy(_) => "",
        Target::Piece(_) | Target::Prop(_) | Target::Construct(_) => &w.building_hit,
        Target::Avatar(_) if armor_before > 0 && armor_before - damage <= 0 => &table.shield_break,
        Target::Avatar(_) if armor_before > 0 => &table.shield_hit,
        Target::Avatar(_) => &table.player_hit,
        Target::World => &w.other_hit,
    }
}

/// `HitscanWeaponEffects.PlayBulletEffects` for one hit: a bullet flies when the hit is farther than
/// `_minDistanceToSpawnBullet` from the fire origin, else the hit plays at once.
pub fn flies(p: &PrefabFx, from: Vec3, to: Vec3) -> bool {
    from.distance_squared(to) > p.min_distance * p.min_distance
}

/// `IsBelowMinimalDistance`: an enemy hit within `_minimumHitsDistanceForEffect` of one already shown shows nothing.
pub fn too_close(shown: &[Vec3], at: Vec3, min: f32) -> bool {
    shown.iter().any(|s| s.distance_squared(at) <= min * min)
}

/// `RailgunWeaponEffects.PlayBeamLaserFX`: the beam ends at the last hit when the shot hit `MaxTargetsHit` targets,
/// else at the weapon's range along the aim.
pub fn beam_end(from: Vec3, dir: Vec3, range: f32, hits: &[Vec3], max_targets: i32) -> Vec3 {
    match hits.last() {
        Some(last) if hits.len() as i32 >= max_targets => *last,
        _ => from + dir * range,
    }
}

/// `TeslaCannonWeaponEffects` on `Tesla Cannon.prefab` (`tools/scripts/special_weapon_assets.py --test` checks them):
/// how many `_lockOnRenderers` there are, `_segments` of a bolt, `_displacementOnBolt`, `_displacementOnContactPoint`,
/// `_effectDuration` and `_boltMaxRange`. `_probabilityForContactPointTether` is 0: no bolt to a wall.
const BOLTS: usize = 4;
const SEGMENTS: usize = 10;
const WOBBLE: f32 = 0.15;
const CONTACT: f32 = 0.5;
const BOLT_LIFE: f32 = 0.1;
const BOLT_RANGE: f32 = 10.0;

/// `TeslaCannonWeaponEffects.HandleLockOnBolts` and `GenerateLightningBolt`: from `origin` (its forward -Z), a jagged
/// line to each of the first [`BOLTS`] hits (`None`: one that takes no damage) that is in reach and not behind.
fn lightning(origin: &Transform, hits: &[Option<Vec3>], rng: &mut Rng) -> Vec<Vec<Vec3>> {
    // `Random.insideUnitSphere`, `Random.onUnitSphere`.
    fn inside(rng: &mut Rng) -> Vec3 {
        loop {
            let v = Vec3::from(std::array::from_fn(|_| rng.range(1.0)));
            if v.length_squared() <= 1.0 {
                return v;
            }
        }
    }
    let from = origin.translation;
    let mut out = Vec::new();
    for &hit in hits.iter().take(BOLTS).flatten() {
        let way = hit - from;
        if way.length() > BOLT_RANGE || way.dot(*origin.forward()) <= 0.0 {
            continue;
        }
        let to = hit + inside(rng) * CONTACT;
        let mut bolt = |i: usize| match i {
            0 => from,
            SEGMENTS => to,
            _ => {
                let t = i as f32 / SEGMENTS as f32;
                from.lerp(to, t) + inside(rng).normalize_or(Vec3::Y) * WOBBLE
            }
        };
        out.push((0..=SEGMENTS).map(&mut bolt).collect());
    }
    out
}

/// Where a bullet's trail runs `s` metres into its flight: from the head back `speed x time`, not behind its start.
pub fn trail_span(s: f32, speed: f32, time: f32) -> (f32, f32) {
    (s, (s - speed * time).max(0.0))
}

/// `FloatingDamage.PlayFloatingDamageAnimation` at normalized time `t` for a camera `d` metres away with a vertical
/// field of view of `fov` degrees, travelling `travel` (signed) sideways: the popup's scale (`d x _fixedSize x fov`
/// x the scale curve), its text's offset (right, up: `anchoredPosition` in the popup, which the scale scales) and
/// alpha.
pub fn popup(s: &DamageStyle, t: f32, d: f32, fov: f32, travel: f32) -> (f32, Vec2, f32) {
    let num = d * s.fixed_size * fov;
    let scale = num * particles::hermite(&s.scale_curve, t);
    let anchored = Vec2::new(
        travel * t * num,
        (std::f32::consts::PI * t).sin() * s.height * num,
    );
    (scale, anchored * scale, 1.0 - t)
}

// ------------------------------------------------------------------------------------------------ components

/// The effect follows `.target`: placed at `.local` in its frame each frame, or (`.rotation`) at the offset
/// `.local.translation` from it, held at that world rotation (`FollowPos.FollowTransform`). It stops when the target
/// goes.
#[derive(Component)]
pub struct Follow {
    pub target: Entity,
    pub local: Transform,
    pub rotation: Option<Quat>,
}

/// An effect to start later (a bullet's hit, on arrival).
#[derive(Clone)]
struct Pending {
    effect: String,
    place: Transform,
    follow: Option<Entity>,
}

/// A flying `BulletController`: from where, which way, how far to its hit, its prefab, how long it has flown.
#[derive(Component)]
struct Bullet {
    from: Vec3,
    dir: Vec3,
    dist: f32,
    def: String,
    age: f32,
    hit: Option<Pending>,
}

/// A projectile's look (`shots` id): its effect, model and trail ribbons.
struct ProjView {
    effect: Option<Entity>,
    model: Option<Entity>,
    trails: Vec<Entity>,
}

/// Per match: each player's muzzle effect (the system `Play()` does nothing to while it plays), the continuous
/// weapons' last shot, the projectiles' looks.
#[derive(Resource, Default)]
struct Seen {
    tick: Option<u64>,
    muzzle: HashMap<u32, (Entity, f32)>,
    streams: HashMap<u32, (Entity, f32, f32)>,
    projectiles: HashMap<u32, ProjView>,
    materials: HashMap<String, Handle<ParticleMaterial>>,
    /// Each railgun charging: its particles and its beam.
    charges: HashMap<u32, (Option<Entity>, Entity)>,
}

// ------------------------------------------------------------------------------------------------ systems

/// The fire origin of the held model of `player` in the world (its prefab's `_weaponFireOrigin` under the hand's
/// holder, in the frame of the model's parts), else the old `scene::muzzle` point facing the aim.
#[allow(clippy::too_many_arguments)]
fn fire_origin(
    table: &Table,
    sim: &Sim,
    avatars: &Avatars,
    globals: &Query<&GlobalTransform>,
    def: &WeaponDef,
    player: u32,
    look: (f32, f32),
    alpha: f32,
    dir: Vec3,
) -> (Option<(Entity, Transform)>, Transform) {
    let held = crate::boot::weapon_prefab(def).and_then(|p| table.prefabs.get(p));
    if let (Some((holder, in_hand)), Some(p)) = (avatars.holder(player), held) {
        if let Ok(g) = globals.get(holder) {
            // The model's parts are in the prefab GLB's frame (`p_glb = (-x, y, z)` of Unity's): in the hand the
            // holder is in it too, so Bevy space turns half round into it; out of the hand `scene.rs` turns the
            // parts half round back into Bevy space.
            let turn = if in_hand {
                Quat::from_rotation_y(std::f32::consts::PI)
            } else {
                Quat::IDENTITY
            };
            let melee = p.kind == "Melee";
            let fo = if melee {
                Transform::IDENTITY
            } else {
                Transform::from_translation(Vec3::from(p.fire_pos))
                    .with_rotation(Quat::from_array(p.fire_rot))
            };
            let local = Transform::from_rotation(turn) * fo;
            let world = g.mul_transform(local).compute_transform();
            // A holder at the origin has not been placed yet (its first frame).
            if g.translation() != Vec3::ZERO {
                return (Some((holder, local)), world);
            }
        }
    }
    let at = muzzle(sim, player, alpha, look.0, look.1);
    (
        None,
        Transform::from_translation(at).looking_to(dir, Vec3::Y),
    )
}

/// The hit point's surface normal: three rays along the shot around it (map and builds), else back along the shot.
fn normal(sim: &Sim, point: Vec3, dir: Vec3) -> Vec3 {
    let w = sim.world();
    let back = point - dir * 0.3;
    let hit = |o: Vec3| w.solid_ray(o, dir, 0.6).map(|t| o + dir * t);
    let (u, v) = dir.any_orthonormal_pair();
    match (hit(back), hit(back + u * 0.02), hit(back + v * 0.02)) {
        (Some(a), Some(b), Some(c)) => {
            let n = (b - a).cross(c - a).normalize_or(-dir);
            if n.dot(dir) > 0.0 {
                -n
            } else {
                n
            }
        }
        _ => -dir,
    }
}

/// Starts an effect (`MF_AutoPool.Spawn` of a prefab at a place) that may follow an entity.
fn play(
    commands: &mut Commands,
    art: &mut AbilityArt,
    p: &Pending,
    globals: &Query<&GlobalTransform>,
) -> Option<Entity> {
    if p.effect.is_empty() {
        return None;
    }
    let e = art.effect(commands, &p.effect, p.place, 1.0)?;
    if let Some(target) = p.follow {
        if let Ok(g) = globals.get(target) {
            commands.entity(e).insert(Follow {
                target,
                local: Transform::from_translation(p.place.translation - g.translation()),
                rotation: Some(p.place.rotation),
            });
        }
    }
    Some(e)
}

/// The sim's shots, hits and explosions as the weapons' effects.
#[allow(clippy::too_many_arguments)]
fn events(
    mut commands: Commands,
    sim: Res<Sim>,
    fx: Res<WeaponFxArt>,
    without: Option<Res<crate::cli::Without>>,
    mut art: ResMut<AbilityArt>,
    mut seen: ResMut<Seen>,
    avatars: Option<Res<Avatars>>,
    globals: Query<&GlobalTransform>,
    look: Res<Look>,
    alpha: Res<Alpha>,
    time: Res<Time>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ParticleMaterial>>,
) {
    let (Some(table), Some(avatars)) = (&fx.table, avatars) else {
        return;
    };
    if !fx.active(without.as_deref()) {
        return;
    }
    let w = sim.world();
    if seen.tick.is_some_and(|t| w.tick < t) {
        seen.muzzle.clear();
        seen.streams.clear();
        seen.charges.clear();
    }
    seen.tick = Some(w.tick);
    let now = time.elapsed_secs();
    let me = sim.me;
    let weapon = |player: u32, slot: u8| {
        let s = w.avatar(player)?.weapons.get(usize::from(slot))?;
        w.cfg.kit.get(s.def)
    };
    let events = &sim.events;
    for (i, e) in events.iter().enumerate() {
        match *e {
            SimEvent::ShotFired {
                player,
                slot,
                origin,
                dir,
            } => {
                let Some(def) = weapon(player, slot) else {
                    continue;
                };
                let Some(wfx) = table.weapons.get(&def.id) else {
                    continue;
                };
                let Some(own) = table.prefabs.get(&wfx.prefab) else {
                    continue;
                };
                let look = if player == me {
                    (look.yaw, look.pitch)
                } else {
                    ((-dir.x).atan2(-dir.z), dir.y.asin())
                };
                let (anchor, place) = fire_origin(
                    table, &sim, &avatars, &globals, def, player, look, alpha.0, dir,
                );
                // `WeaponEffects.ToggleShotParticles(true)`: the skin's shot particles (a pickaxe in the player's skin).
                let skin = sim
                    .roster()
                    .iter()
                    .find(|r| r.player == player)
                    .map(|r| r.pickaxe.as_str())
                    .filter(|p| own.muzzle.contains_key(*p));
                let effect = skin
                    .and_then(|s| own.muzzle.get(s))
                    .or_else(|| {
                        own.muzzle
                            .iter()
                            .find(|(k, _)| k.ends_with(".default"))
                            .map(|(_, v)| v)
                    })
                    .or_else(|| own.muzzle.values().min());
                let melee = rusty1v1_sim::combat::is_melee(def);
                let continuous = own.kind == "Stream" || own.kind == "Tesla";
                let playing = seen
                    .muzzle
                    .get(&player)
                    .is_some_and(|(e, _)| commands.get_entity(*e).is_ok());
                let interval = rusty1v1_sim::combat::fire_interval(def);
                if let Some(effect) = effect {
                    if continuous {
                        // `ContinuousWeaponEffects`: the particles run while it fires, stop 2 shot intervals
                        // after the last shot.
                        match seen.streams.get_mut(&player) {
                            Some(s) => s.1 = now,
                            None => {
                                if let Some(e) = art.effect(&mut commands, effect, place, 1.0) {
                                    if let Some((target, local)) = anchor {
                                        commands.entity(e).insert(Follow {
                                            target,
                                            local,
                                            rotation: None,
                                        });
                                    }
                                    seen.streams.insert(player, (e, now, interval * 2.0));
                                }
                            }
                        }
                    } else if !playing {
                        if let Some(e) = art.effect(&mut commands, effect, place, 1.0) {
                            if let Some((target, local)) = anchor {
                                commands.entity(e).insert(Follow {
                                    target,
                                    local,
                                    rotation: None,
                                });
                            }
                            // A melee skin's swing (a looping system) stops with the swing **(inferred: the
                            // `StopSwingEffect` animation event's time is not in the build; the swing's interval)**.
                            if melee {
                                seen.streams.insert(player, (e, now, interval));
                            }
                            seen.muzzle.insert(player, (e, now));
                        }
                    }
                }
                if melee || def.attack_type == AttackType::Projectile {
                    continue;
                }
                // This shot's hits follow it in the event list (`HitType.None` at the range when it hit nothing).
                let hits: Vec<(Target, Vec3, i32)> = events[i + 1..]
                    .iter()
                    .take_while(|e| !matches!(e, SimEvent::ShotFired { .. }))
                    .filter_map(|e| match *e {
                        SimEvent::Hit {
                            shooter,
                            target,
                            point,
                            damage,
                            ..
                        } if shooter == player => Some((target, point, damage)),
                        _ => None,
                    })
                    .collect();
                let from = place.translation;
                let mine = player == me;
                // `PlayHitVisualEffects`: only the shooter's own hits (`isMine`) show an impact.
                let impact = |t: &Target, at: Vec3, damage: i32| -> Option<Pending> {
                    mine.then(|| impact(table, wfx, &sim, &avatars, t, at, damage, dir))
                };
                match own.kind.as_str() {
                    "Railgun" => {
                        for (t, at, d) in &hits {
                            if let Some(p) = impact(t, *at, *d) {
                                play(&mut commands, &mut art, &p, &globals);
                            }
                        }
                        let points: Vec<Vec3> = hits.iter().map(|h| h.1).collect();
                        let end = beam_end(from, dir, def.range, &points, def.max_targets_hit);
                        line(&mut commands, &mut art, &own.shot_fx, from, end);
                    }
                    "Stream" | "Tesla" => {
                        for (t, at, d) in &hits {
                            if let Some(p) = impact(t, *at, *d) {
                                play(&mut commands, &mut art, &p, &globals);
                            }
                        }
                        if own.kind == "Tesla" {
                            // `PlayForkedLightningEffects`: the standing bolt at a random turn, and the forks.
                            let mut rng = Rng::new(w.tick ^ (u64::from(player) << 32));
                            let turn = Quat::from_rotation_z(rng.range(std::f32::consts::PI));
                            let still = art.file.lines.get("tesla/static").map(|l| {
                                let at =
                                    |p: &[f32; 3]| place * (turn * Vec3::new(p[0], p[1], -p[2]));
                                ("tesla/static", l.points.iter().map(at).collect())
                            });
                            let struck: Vec<Option<Vec3>> = hits
                                .iter()
                                .map(|(t, at, _)| (*t != Target::World).then_some(*at))
                                .collect();
                            let forks = lightning(&place, &struck, &mut rng);
                            let forks = forks.into_iter().map(|b| ("tesla/bolt", b));
                            for (name, path) in still.into_iter().chain(forks) {
                                commands.spawn((
                                    crate::render20::Casts,
                                    Transform::IDENTITY,
                                    Visibility::default(),
                                    LineFx {
                                        name: name.into(),
                                        // It goes after `_effectDuration`.
                                        age: LINE_LIFE - BOLT_LIFE,
                                        from,
                                        to: from,
                                        path,
                                        keep: false,
                                    },
                                ));
                            }
                        }
                    }
                    _ => {
                        let mut ends = hits.clone();
                        if ends.is_empty() {
                            ends.push((Target::World, origin + dir * def.range, 0));
                        }
                        let mut shown: Vec<Vec3> = Vec::new();
                        let none = hits.is_empty();
                        for (t, at, d) in ends {
                            let mut hit = if none { None } else { impact(&t, at, d) };
                            if matches!(t, Target::Avatar(_)) {
                                if too_close(&shown, at, own.min_hits_distance) {
                                    hit = None;
                                } else {
                                    shown.push(at);
                                }
                            }
                            if !flies(own, from, at) {
                                if let Some(p) = hit {
                                    play(&mut commands, &mut art, &p, &globals);
                                }
                            } else if own.use_trail {
                                line(&mut commands, &mut art, &wfx.trail_fx, from, at);
                                if let Some(p) = hit {
                                    play(&mut commands, &mut art, &p, &globals);
                                }
                            } else if let Some(b) = table.bullets.get(&wfx.bullet) {
                                let dir = (at - from).normalize_or(dir);
                                let start = from + dir * own.spawn_distance;
                                let material = seen
                                    .materials
                                    .entry(wfx.bullet.clone())
                                    .or_insert_with(|| {
                                        let tex = b.ribbon.material.texture.as_ref();
                                        let tex = tex.and_then(|t| art.texture(t));
                                        materials.add(ParticleMaterial::of(
                                            &b.ribbon.material,
                                            tex,
                                            None,
                                        ))
                                    })
                                    .clone();
                                commands.spawn((
                                    Bullet {
                                        from: start,
                                        dir,
                                        dist: start.distance(at),
                                        def: wfx.bullet.clone(),
                                        age: 0.0,
                                        hit,
                                    },
                                    Mesh3d(meshes.add(particles::finish(
                                        Vec::new(),
                                        Vec::new(),
                                        Vec::new(),
                                        Vec::new(),
                                    ))),
                                    MeshMaterial3d(material),
                                    Transform::IDENTITY,
                                    Visibility::default(),
                                    NoFrustumCulling,
                                ));
                            } else if let Some(p) = hit {
                                play(&mut commands, &mut art, &p, &globals);
                            }
                        }
                    }
                }
            }
            // Melee and projectile hits (`OnHitRemote`, a projectile's hit): their impact at once, mine only.
            SimEvent::Hit {
                shooter,
                slot,
                target,
                point,
                damage,
                ..
            } if shooter == me => {
                let Some(def) = weapon(shooter, slot) else {
                    continue;
                };
                let Some(wfx) = table.weapons.get(&def.id) else {
                    continue;
                };
                if rusty1v1_sim::combat::is_melee(def) || def.attack_type == AttackType::Projectile
                {
                    let eye = w.avatar(shooter).map_or(point, |a| a.eye(&w.cfg));
                    let dir = (point - eye).normalize_or(Vec3::NEG_Z);
                    let p = impact(table, wfx, &sim, &avatars, &target, point, damage, dir);
                    play(&mut commands, &mut art, &p, &globals);
                }
            }
            // `ExplosionSpawner.CreateExplosionVFX`: the type's prefab scaled by the radius. Only Snowball has its
            // own type, which the snowball's owner draws (`ability_fx_defence.rs`); the others are Standard.
            SimEvent::Exploded {
                pos,
                radius,
                visible: true,
                ..
            } if !snowball_at(events, pos) => {
                if let Some(name) = table.explosions.get("1") {
                    art.effect(
                        &mut commands,
                        name,
                        Transform::from_translation(pos),
                        radius,
                    );
                }
            }
            // `RailgunWeaponEffects.ToggleBeamState`: the charge's particles and the beam to the aim point.
            SimEvent::ChannelStarted { player, slot } => {
                let Some(def) = weapon(player, slot)
                    .filter(|d| d.channel_type == rusty1v1_sim::data::combat::ChannelType::Railgun)
                else {
                    continue;
                };
                let facing = w.avatar(player).map_or(Vec3::NEG_Z, |a| a.look_dir());
                let (anchor, place) = fire_origin(
                    table,
                    &sim,
                    &avatars,
                    &globals,
                    def,
                    player,
                    (look.yaw, look.pitch),
                    alpha.0,
                    facing,
                );
                let effect = art.effect(&mut commands, "railgun/charge", place, 1.0);
                if let (Some(e), Some((target, local))) = (effect, anchor) {
                    commands.entity(e).insert(Follow {
                        target,
                        local,
                        rotation: None,
                    });
                }
                let at = place.translation;
                if let Some(beam) = art.line(&mut commands, "railgun/beam", at, at) {
                    seen.charges.insert(player, (effect, beam));
                }
            }
            SimEvent::ChannelEnded { player, .. } => {
                if let Some((effect, beam)) = seen.charges.remove(&player) {
                    commands.entity(beam).try_despawn();
                    if let Some(e) = effect {
                        commands.entity(e).try_insert(Stop);
                    }
                }
            }
            // `PlayUnequipEffects`: a continuous weapon's effects stop.
            SimEvent::WeaponSwitched { player, .. } | SimEvent::Killed { victim: player, .. } => {
                if let Some((e, ..)) = seen.streams.remove(&player) {
                    commands.entity(e).try_insert(Stop);
                }
            }
            _ => {}
        }
    }
    // `StopEffectsAfterDelay`.
    let done: Vec<u32> = seen
        .streams
        .iter()
        .filter(|(_, (_, last, delay))| now - last >= *delay)
        .map(|(p, _)| *p)
        .collect();
    for p in done {
        if let Some((e, ..)) = seen.streams.remove(&p) {
            commands.entity(e).try_insert(Stop);
        }
    }
}

/// `RailgunWeaponEffects.Update`: the beams of the railguns that charge run from the muzzle to the aim point.
#[allow(clippy::too_many_arguments)]
fn beams(
    sim: Res<Sim>,
    fx: Res<WeaponFxArt>,
    seen: Res<Seen>,
    avatars: Option<Res<Avatars>>,
    globals: Query<&GlobalTransform>,
    look: Res<Look>,
    alpha: Res<Alpha>,
    mut lines: Query<&mut LineFx>,
) {
    let (Some(table), Some(avatars)) = (&fx.table, avatars) else {
        return;
    };
    let w = sim.world();
    for (&player, (_, beam)) in &seen.charges {
        let Ok(mut line) = lines.get_mut(*beam) else {
            continue;
        };
        let held = w.avatar(player).and_then(rusty1v1_sim::rig::held);
        let Some(def) = held.map(|d| &w.cfg.kit[d]) else {
            continue;
        };
        let Some(aim) = w.aim_point(player, def.range) else {
            continue;
        };
        let (_, place) = fire_origin(
            table,
            &sim,
            &avatars,
            &globals,
            def,
            player,
            (look.yaw, look.pitch),
            alpha.0,
            w.avatar(player).map_or(Vec3::NEG_Z, |a| a.look_dir()),
        );
        line.keep = true;
        line.path = vec![place.translation, aim];
    }
}

/// A hit's impact effect, placed at the hit facing out of the surface (`Quaternion.FromToRotation(forward,
/// hitNormal)`: Unity's forward is Bevy's -Z), following a player hit.
#[allow(clippy::too_many_arguments)]
fn impact(
    table: &Table,
    wfx: &WeaponFx,
    sim: &Sim,
    avatars: &Avatars,
    t: &Target,
    at: Vec3,
    damage: i32,
    dir: Vec3,
) -> Pending {
    let armor = match t {
        Target::Avatar(v) => armor_before(sim, *v),
        _ => 0,
    };
    let n = match t {
        Target::Avatar(_) => -dir,
        _ => normal(sim, at, dir),
    };
    Pending {
        effect: hit_effect(table, wfx, t, armor, damage).to_owned(),
        place: Transform::from_translation(at)
            .with_rotation(Quat::from_rotation_arc(Vec3::NEG_Z, n)),
        follow: match t {
            Target::Avatar(v) => avatars.views.get(*v as usize).map(|v| v.root),
            _ => None,
        },
    }
}

/// The armor `v` had before a hit: what its `Damaged` left plus what it lost, else its armor now.
fn armor_before(sim: &Sim, v: u32) -> i32 {
    sim.events
        .iter()
        .find_map(|e| match e {
            SimEvent::Damaged {
                victim,
                armor,
                armor_lost,
                ..
            } if *victim == v => Some(armor + armor_lost),
            _ => None,
        })
        .or_else(|| sim.world().avatar(v).map(|a| a.armor))
        .unwrap_or(0)
}

fn snowball_at(events: &[SimEvent], pos: Vec3) -> bool {
    use rusty1v1_sim::abilities::{defence::Event, AbilityEvent};
    events.iter().any(|e| {
        matches!(e, SimEvent::Ability { what: AbilityEvent::Defence(Event::Crashed { pos: p, .. }), .. } if *p == pos)
    })
}

/// `RailgunShotFX.SetShotData`: the line from the fire origin to the end, its particles at the start facing the end.
fn line(commands: &mut Commands, art: &mut AbilityArt, name: &str, from: Vec3, to: Vec3) {
    if name.is_empty() {
        return;
    }
    art.line(commands, name, from, to);
    if from.distance_squared(to) > 1e-6 {
        let t = Transform::from_translation(from).looking_at(to, Vec3::Y);
        art.effect(commands, name, t, 1.0);
    }
}

/// This frame's time step (as `ability_art`'s: a capture runs one sim tick per frame).
fn frame_time(time: &Time, lockstep: Option<&crate::scene::Lockstep>, sim: Option<&Sim>) -> f32 {
    match (lockstep.is_some_and(|l| l.0), sim) {
        (true, Some(sim)) => sim.world().cfg.dt,
        _ => time.delta_secs().min(0.1),
    }
}

/// A camera-facing ribbon along `points` (newest first) with the trail's width and colour over its length.
fn trail_ribbon(def: &TrailDef, points: &[Vec3], eye: Vec3) -> Mesh {
    let (mut pos, mut uv, mut col, mut idx) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let total: f32 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
    if total > 1e-4 {
        let mut run = 0.0;
        let line: Vec<(Vec3, f32, Vec4, f32)> = points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                if i > 0 {
                    run += points[i - 1].distance(*p);
                }
                let k = run / total;
                let w = if def.width_curve.is_empty() {
                    1.0
                } else {
                    particles::hermite(&def.width_curve, k)
                };
                (*p, w * def.width, def.color.eval(k), k)
            })
            .collect();
        particles::ribbon(&line, eye, &mut pos, &mut uv, &mut col, &mut idx);
    }
    particles::finish(pos, uv, col, idx)
}

/// Bullets fly (`BulletController.Update`): straight at `_speed`; at the hit they play its effect and go, after
/// `timeToDestroy` they go anyway; the trail is the last `m_Time` seconds of the way.
#[allow(clippy::too_many_arguments)]
fn bullets(
    mut commands: Commands,
    time: Res<Time>,
    fx: Res<WeaponFxArt>,
    mut art: ResMut<AbilityArt>,
    camera: Option<Single<&GlobalTransform, With<MainCamera>>>,
    mut q: Query<(Entity, &mut Bullet, &Mesh3d)>,
    mut meshes: ResMut<Assets<Mesh>>,
    globals: Query<&GlobalTransform>,
    lockstep: Option<Res<crate::scene::Lockstep>>,
    sim: Option<Res<Sim>>,
) {
    let Some(table) = &fx.table else { return };
    let dt = frame_time(&time, lockstep.as_deref(), sim.as_deref());
    let eye = camera.map_or(Vec3::ZERO, |c| c.translation());
    for (id, mut b, mesh) in &mut q {
        let Some(def) = table.bullets.get(&b.def) else {
            commands.entity(id).try_despawn();
            continue;
        };
        b.age += dt;
        let s = def.speed * b.age;
        if s >= b.dist {
            if let Some(p) = b.hit.take() {
                play(&mut commands, &mut art, &p, &globals);
            }
            commands.entity(id).try_despawn();
            continue;
        }
        if b.age >= def.life {
            commands.entity(id).try_despawn();
            continue;
        }
        let (head, tail) = trail_span(s, def.speed, def.ribbon.time);
        let points: Vec<Vec3> = (0..TRAIL_POINTS)
            .map(|i| {
                let k = i as f32 / (TRAIL_POINTS - 1) as f32;
                b.from + b.dir * (head + (tail - head) * k)
            })
            .collect();
        if let Some(mut slot) = meshes.get_mut(&mesh.0) {
            *slot = trail_ribbon(&def.ribbon, &points, eye);
        }
    }
}

/// Effects that follow an entity are placed where it is this frame (after the animation, before the effects
/// run); they stop when it goes.
fn follow(
    mut commands: Commands,
    effects: Query<(Entity, &Follow)>,
    // `TransformHelper` reads every `Transform`: the writes wait until all places are known.
    mut set: ParamSet<(TransformHelper, Query<&mut Transform>)>,
) {
    let placed: Vec<_> = effects
        .iter()
        .map(|(id, f)| {
            let at = set
                .p0()
                .compute_global_transform(f.target)
                .ok()
                .map(|g| match f.rotation {
                    Some(r) => Transform::from_translation(g.translation() + f.local.translation)
                        .with_rotation(r),
                    None => g.mul_transform(f.local).compute_transform(),
                });
            (id, at)
        })
        .collect();
    let mut transforms = set.p1();
    for (id, at) in placed {
        match (at, transforms.get_mut(id)) {
            (Some(at), Ok(mut t)) => *t = at,
            (None, _) => {
                commands.entity(id).try_remove::<Follow>().try_insert(Stop);
            }
            _ => {}
        }
    }
}

/// The projectiles' looks: the prefab's particles, model and trails at the projectile, turned along its way; when it
/// is gone its model and trails go and its particles stop emitting (those alive live on).
#[allow(clippy::too_many_arguments)]
fn projectiles(
    mut commands: Commands,
    sim: Option<Res<Sim>>,
    alpha: Res<Alpha>,
    fx: Res<WeaponFxArt>,
    without: Option<Res<crate::cli::Without>>,
    mut art: ResMut<AbilityArt>,
    mut seen: ResMut<Seen>,
    gltfs: Res<Assets<Gltf>>,
    camera: Option<Single<&GlobalTransform, With<MainCamera>>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ParticleMaterial>>,
    mut transforms: Query<&mut Transform>,
    handles: Query<&Mesh3d>,
) {
    let Some(sim) = sim else { return };
    let Some(table) = &fx.table else { return };
    if !fx.active(without.as_deref()) {
        return;
    }
    let w = sim.world();
    let eye = camera.map_or(Vec3::ZERO, |c| c.translation());
    let shots = w
        .projectiles
        .as_ref()
        .map_or(&[][..], |p| p.shots.as_slice());
    let seen = &mut *seen;
    let gone: Vec<u32> = seen
        .projectiles
        .keys()
        .filter(|id| !shots.iter().any(|s| s.id == **id))
        .copied()
        .collect();
    for id in gone {
        if let Some(v) = seen.projectiles.remove(&id) {
            if let Some(e) = v.effect {
                commands.entity(e).try_insert(Stop);
            }
            for e in v.model.into_iter().chain(v.trails) {
                commands.entity(e).try_despawn();
            }
        }
    }
    for s in shots {
        let Some(pfx) = w
            .cfg
            .kit
            .get(s.def)
            .and_then(|d| table.weapons.get(&d.id))
            .and_then(|f| table.projectiles.get(&f.projectile))
        else {
            continue;
        };
        let t = ((s.age as f32 - 1.0 + alpha.0) * w.cfg.dt).max(0.0);
        let at = projectile::position(w, s, t);
        let back = projectile::position(w, s, (t - 0.02).max(0.0));
        let way = (at - back).try_normalize().unwrap_or(s.dir);
        let place = Transform::from_translation(at).looking_to(way, Vec3::Y);
        let view = seen.projectiles.entry(s.id).or_insert_with(|| ProjView {
            effect: art.effect(&mut commands, &pfx.effect, place, 1.0),
            model: None,
            trails: Vec::new(),
        });
        if view.model.is_none() && !pfx.model.is_empty() {
            view.model = art.model(&mut commands, &gltfs, &pfx.model, place);
        }
        for e in view.effect.iter().chain(view.model.iter()) {
            if let Ok(mut tr) = transforms.get_mut(*e) {
                *tr = place;
            }
        }
        // `TrailRenderer`s: the way of the last `m_Time` seconds.
        while view.trails.len() < pfx.trails.len() {
            let def = &pfx.trails[view.trails.len()];
            let tex = def.material.texture.as_ref().and_then(|t| art.texture(t));
            view.trails.push(
                commands
                    .spawn((
                        Mesh3d(meshes.add(particles::finish(
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                        ))),
                        MeshMaterial3d(materials.add(ParticleMaterial::of(
                            &def.material,
                            tex,
                            None,
                        ))),
                        Transform::IDENTITY,
                        Visibility::default(),
                        NoFrustumCulling,
                    ))
                    .id(),
            );
        }
        for (def, e) in pfx.trails.iter().zip(&view.trails) {
            let offset = place.rotation * Vec3::from(def.pos);
            let points: Vec<Vec3> = (0..TRAIL_POINTS)
                .map(|i| {
                    let k = i as f32 / (TRAIL_POINTS - 1) as f32;
                    projectile::position(w, s, (t - def.time * k).max(0.0)) + offset
                })
                .collect();
            if let Ok(h) = handles.get(*e) {
                if let Some(mut slot) = meshes.get_mut(&h.0) {
                    *slot = trail_ribbon(def, &points, eye);
                }
            }
        }
    }
}

pub struct WeaponFxPlugin;

impl Plugin for WeaponFxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WeaponFxArt>()
            .init_resource::<Seen>()
            .add_systems(crate::boot::Boot, start)
            .add_systems(Update, finish)
            .add_systems(
                Update,
                events
                    .before(crate::fx::events)
                    .in_set(SceneSet::Frame)
                    .run_if(resource_exists::<Sim>)
                    .run_if(resource_exists::<AbilityArt>),
            )
            .add_systems(
                Update,
                (bullets, projectiles, beams.run_if(resource_exists::<Sim>))
                    .in_set(SceneSet::Draw)
                    .run_if(resource_exists::<AbilityArt>),
            )
            .add_systems(
                PostUpdate,
                follow
                    .after(bevy::app::AnimationSystems)
                    .before(crate::ability_art::simulate),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> (Table, WeaponFx) {
        let t = Table {
            player_hit: "hit/player".into(),
            shield_hit: "hit/shield".into(),
            shield_break: "hit/break".into(),
            ..default()
        };
        let w = WeaponFx {
            building_hit: "hit/building".into(),
            other_hit: "hit/other".into(),
            ..default()
        };
        (t, w)
    }

    #[test]
    fn hit_effects_follow_get_hit_effect() {
        let (t, w) = table();
        let p = Target::Avatar(2);
        assert_eq!(hit_effect(&t, &w, &p, 0, 30), "hit/player");
        // 50 armor - 30 > 0: a shield hit; 50 - 50 = 0: the break (`ShieldBreak` when all of it goes).
        assert_eq!(hit_effect(&t, &w, &p, 50, 30), "hit/shield");
        assert_eq!(hit_effect(&t, &w, &p, 50, 50), "hit/break");
        assert_eq!(hit_effect(&t, &w, &Target::Piece(1), 0, 9), "hit/building");
        assert_eq!(hit_effect(&t, &w, &Target::Prop(1), 0, 9), "hit/building");
        assert_eq!(hit_effect(&t, &w, &Target::World, 0, 9), "hit/other");
        // A barrier (the decoy) shows nothing.
        assert_eq!(hit_effect(&t, &w, &Target::Decoy(1), 0, 9), "");
    }

    #[test]
    fn bullets_fly_beyond_two_metres_and_close_hits_show_once() {
        let p = PrefabFx {
            min_distance: 2.0,
            min_hits_distance: 0.5,
            ..default()
        };
        // 2 m exactly is not farther than 2 m (`sqrMagnitude > 4`).
        assert!(!flies(&p, Vec3::ZERO, Vec3::new(0.0, 0.0, -2.0)));
        assert!(flies(&p, Vec3::ZERO, Vec3::new(0.0, 0.0, -2.01)));
        // 0.5 m from a shown hit: within (`<= 0.25` squared); 0.51 m: shown.
        let shown = [Vec3::ZERO];
        assert!(too_close(&shown, Vec3::new(0.5, 0.0, 0.0), 0.5));
        assert!(!too_close(&shown, Vec3::new(0.51, 0.0, 0.0), 0.5));
        assert!(!too_close(&[], Vec3::ZERO, 0.5));
    }

    #[test]
    fn lightning_forks_to_what_it_hit_in_front_and_in_reach() {
        let hits = [
            Some(Vec3::new(0.0, 0.0, -5.0)),
            None,                             // a wall: no tether
            Some(Vec3::new(0.0, 0.0, 5.0)),   // behind
            Some(Vec3::new(2.0, 0.0, -20.0)), // out of reach
            Some(Vec3::new(1.0, 0.0, -4.0)),  // past the four renderers
        ];
        let bolts = lightning(&Transform::IDENTITY, &hits, &mut Rng::new(3));
        assert_eq!(bolts.len(), 1);
        let b = &bolts[0];
        assert_eq!((b.len(), b[0]), (SEGMENTS + 1, Vec3::ZERO));
        let end = b[SEGMENTS];
        assert!(end.distance(Vec3::new(0.0, 0.0, -5.0)) <= CONTACT);
        for (i, p) in b.iter().enumerate().take(SEGMENTS).skip(1) {
            let on = end * (i as f32 / SEGMENTS as f32);
            assert!((p.distance(on) - WOBBLE).abs() < 1e-4, "{i}: {p}");
        }
    }

    #[test]
    fn the_railgun_beam_ends_at_its_range_unless_it_hit_its_limit() {
        let (from, dir) = (Vec3::ZERO, Vec3::NEG_Z);
        let hits = [Vec3::new(0.0, 0.0, -10.0)];
        // One hit of `MaxTargetsHit` 2: the beam goes the 300 m range.
        assert_eq!(
            beam_end(from, dir, 300.0, &hits, 2),
            Vec3::new(0.0, 0.0, -300.0)
        );
        let two = [hits[0], Vec3::new(0.0, 0.0, -20.0)];
        assert_eq!(beam_end(from, dir, 300.0, &two, 2), two[1]);
        assert_eq!(
            beam_end(from, dir, 300.0, &[], 2),
            Vec3::new(0.0, 0.0, -300.0)
        );
    }

    #[test]
    fn a_bullet_trail_is_its_last_time_of_flight() {
        // `Bullet.prefab`: 200 m/s, trail 0.05 s = 10 m. 4 m in: 4..0 (not behind the start); 30 m in: 30..20.
        assert_eq!(trail_span(4.0, 200.0, 0.05), (4.0, 0.0));
        assert_eq!(trail_span(30.0, 200.0, 0.05), (30.0, 20.0));
    }

    #[test]
    fn damage_popups_animate_as_floating_damage() {
        let s = DamageStyle {
            fixed_size: 0.002,
            height: 0.5,
            // `DamageNumber.prefab`'s scale curve keys (flat tangents here for round numbers).
            scale_curve: vec![
                [0.0, 1.6, 0.0, 0.0],
                [0.1, 2.2, 0.0, 0.0],
                [1.0, 1.0, 0.0, 0.0],
            ],
            ..default()
        };
        // 10 m at fov 60: num = 10 x 0.002 x 60 = 1.2; at t 0 the scale is 1.2 x 1.6 = 1.92, no offset, alpha 1.
        let (scale, off, a) = popup(&s, 0.0, 10.0, 60.0, 0.5);
        assert!((scale - 1.92).abs() < 1e-5);
        assert_eq!(off, Vec2::ZERO);
        assert_eq!(a, 1.0);
        // t 0.1 (a key): scale 1.2 x 2.2 = 2.64; x = 0.5 x 0.1 x 1.2 = 0.06, y = sin(0.1 pi) x 0.5 x 1.2 =
        // 0.185410, both x the scale: (0.1584, 0.489482); alpha 0.9.
        let (scale, off, a) = popup(&s, 0.1, 10.0, 60.0, 0.5);
        assert!((scale - 2.64).abs() < 1e-5, "{scale}");
        assert!(
            (off - Vec2::new(0.1584, 0.489_482)).length() < 1e-4,
            "{off}"
        );
        assert!((a - 0.9).abs() < 1e-6);
    }

    #[test]
    fn the_extracted_table_parses() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../ignored/assets/fx_weapons/weapons.ron"
        );
        let Ok(text) = std::fs::read_to_string(path) else {
            return; // the folder is optional (weapon_fx_assets.py writes it)
        };
        let t: Table = ron::from_str(&text).expect("weapons.ron parses");
        assert_eq!(t.version, VERSION);
        // Every weapon of the build is there, and its prefab.
        assert_eq!(t.weapons.len(), 97);
        assert!(t
            .weapons
            .values()
            .all(|w| t.prefabs.contains_key(&w.prefab)));
        assert_eq!(t.bullets["Bullet"].speed, 200.0);
        // Every effect the table names is in `fx.ron` (`ability_art`'s layout), every line too.
        let fx = std::fs::read_to_string(path.replace("weapons.ron", "fx.ron")).unwrap();
        let art: crate::ability_art::ArtFile = ron::from_str(&fx).expect("fx.ron parses");
        assert_eq!(art.version, 2);
        let named = (t.weapons.values())
            .flat_map(|w| [&w.building_hit, &w.other_hit])
            .chain(t.prefabs.values().flat_map(|p| p.muzzle.values()))
            .chain(t.projectiles.values().map(|p| &p.effect))
            .chain(t.explosions.values())
            .chain([&t.player_hit, &t.shield_hit, &t.shield_break]);
        for name in named.filter(|n| !n.is_empty()) {
            assert!(art.effects.contains_key(name), "{name}");
        }
        for w in t.weapons.values().filter(|w| !w.trail_fx.is_empty()) {
            assert!(art.lines.contains_key(&w.trail_fx), "{}", w.trail_fx);
        }
    }
}
