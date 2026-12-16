//! Projectile weapons, explosions, explosive props and moving platforms (Task 13; `docs/map/combat.md` §3.1,
//! §3.7, `docs/port/modes-training.md` §3). Data: `data/original/props.ron` (`rusty1v1_data::props`) and the
//! weapons' `ProjectileData` / `ExplosionData`. Short paths: DEC = `ignored/decompiled/1v1/`.
//!
//! * A projectile weapon (`ProjectileWeaponModel.ExecuteAttack`) fires from the gun (the camera for
//!   `ShootFromCamera`) plus `HeightOffset` up, straight at the aim point, no spread (`canUseCrosshair: false`).
//!   Its position is a closed form of its age (`Projectile.GetPositionByTime`: speed, acceleration that stops
//!   at 0 speed, gravity); each fixed step a sphere of `_projectileSize` is swept from where the last check
//!   ended (`Projectile.FixedUpdate`, `HandleCollisions`; one check per 0.05 s step, as the original's 0.02 s
//!   timer does at that step). The shooter is passed through. Lifetime ends it.
//! * `DamagingProjectile` (Kunai, Plasma Rifle, Seeker): the weapon's hit on what it touched, the distance
//!   from where it was fired (`CombatHelper.GetHitInfo`), headshots on the head sphere (`PlayerHead` is in
//!   their `_collisionLayers`). `ExplodingProjectile` (RPG, Grenade Launcher): an explosion where it touched.
//! * Explosions (`ExplosionProcessor`): every player, piece and prop within the radius once; weapon blasts
//!   skip the shooter's teammates and deal the weapon's damage with the distance from the blast to the
//!   target's root (self: `DamageToSelfMult`, rounded up, `PlayerHealth.cs:442-445`); prop blasts deal
//!   `base - base * dist * DamageFallOff / Radius` (`GetExplosionDamage`) to everyone. Players behind map
//!   geometry or builds take no damage (`IsTargetObscured`) but are still pushed (`ApplyForce`, knockback
//!   curve, x0.75 grounded, `vThirdPersonMotor.ApplyKnockback`).
//! * Explosive props (`ExplosiveProp`): `_maxHealth`, damaged by shots (`DamageToBuildings`), melee and
//!   explosions; at 0 they prime and explode `_explosionDelay` later, their colliders gone; never respawn.
//! * Moving platforms (`MovingPlatform`): the colliders follow the waypoints at `_speed` on the world clock;
//!   players touching the trigger ride along and get `_leavePlatformForceMult` when they leave.
//! * Seeker (`HomingProjectileWeaponModel`): the closest enemy near the screen centre locks on after 0.6 s;
//!   a locked shot curves to it (`BezierCurveHomingProjectile`).
use glam::{Vec2, Vec3};
use rusty1v1_data::combat::{AttackType, ExplosionData, ExplosionVfxType, WeaponDef};
use rusty1v1_data::props::{MovingPlatform, ProjectileClass, PropsFile};
use serde::{Deserialize, Serialize};

use crate::collide::{Obb, Solid};
use crate::combat;
use crate::event::{DamageCause, SimEvent, Target};
use crate::player::{Avatar, AvatarKind};
use crate::world::{ticks, EntityId, Hasher, ShotHit, World};

/// `props.ron`, the shared copy (like `zombies.ron`).
pub fn table() -> &'static PropsFile {
    &rusty1v1_data::shared().props
}

/// What changes: flying projectiles, the props' health, who rides a platform, the Seekers' lock-ons.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct State {
    pub shots: Vec<Shot>,
    pub next_shot: u32,
    /// One per explosive prop of the scene (`props.ron` order).
    pub props: Vec<PropState>,
    /// (platform, player) pairs in contact with a platform's trigger (`_collidersInContact`).
    pub riders: Vec<(u8, EntityId)>,
    pub locks: Vec<Lock>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    pub id: u32,
    pub owner: EntityId,
    pub slot: u8,
    /// Index into `Config::kit`, and the weapon's level when it fired (`AttackLevel`).
    pub def: usize,
    pub level: i32,
    /// `InitialPosition` and the unit direction.
    pub start: Vec3,
    pub dir: Vec3,
    /// Fixed steps since it was fired.
    pub age: u32,
    /// `LastFramePosition`: where the last collision check ended.
    pub pos: Vec3,
    /// A Seeker's lock: the target and the curve's control point.
    pub homing: Option<(EntityId, Vec3)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PropState {
    pub health: i32,
    /// `_maxHealth`.
    pub max: i32,
    /// Ticks until a primed prop explodes.
    pub fuse: Option<u32>,
    /// `DestroyedBy`: the player whose damage took the last health.
    pub by: Option<EntityId>,
    /// Exploded: inactive, its colliders gone.
    pub gone: bool,
}

/// `HomingProjectileWeaponModel` while a Seeker is held: `Target` and when the lock began.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lock {
    pub player: EntityId,
    pub slot: u8,
    pub target: Option<EntityId>,
    pub since: u64,
    /// Tick of the next `GetLockOnTarget` (`_detectionInterval`).
    pub next: u64,
}

impl State {
    pub fn hash_into(&self, h: &mut Hasher) {
        // Only what happened: a scene with untouched props hashes as before.
        for s in &self.shots {
            h.u64(s.id as u64);
            h.u64(s.owner as u64);
            h.u64(s.def as u64);
            h.vec3(s.start);
            h.vec3(s.dir);
            h.u64(s.age as u64);
            h.vec3(s.pos);
            if let Some((t, c)) = s.homing {
                h.u64(t as u64);
                h.vec3(c);
            }
        }
        if self.next_shot > 0 {
            h.u64(self.next_shot as u64);
        }
        for (i, p) in self.props.iter().enumerate() {
            if p.fuse.is_some() || p.gone || p.health != p.max {
                h.u64(i as u64);
                h.u64(p.health as u64);
                h.u64(p.fuse.map_or(u64::MAX, u64::from));
                h.bool(p.gone);
            }
        }
        for &(p, a) in &self.riders {
            h.u64(p as u64);
            h.u64(a as u64);
        }
        for l in &self.locks {
            h.u64(l.player as u64);
            h.u64(l.target.map_or(u64::MAX, u64::from));
            h.u64(l.since);
            h.u64(l.next);
        }
    }
}

/// Derived from the map (not state): the props' and platforms' colliders and what of them is in
/// `Config::static_solids` now.
#[derive(Debug, Clone, Default)]
pub struct Cache {
    /// Per explosive prop: its solids (map colliders at or under its path).
    pub props: Vec<Vec<Solid>>,
    /// Per platform: its solid boxes and trigger boxes as the scene places them.
    pub platforms: Vec<(Vec<Obb>, Vec<Obb>)>,
    /// Per platform: its solids as they are in `static_solids` now.
    placed: Vec<Vec<Solid>>,
    /// Per platform: the offset from its scene position now.
    pub offsets: Vec<Vec3>,
}

/// The scene's props (`props.ron`), if any.
pub fn scene(w: &World) -> Option<&'static rusty1v1_data::props::SceneProps> {
    table().scene(&w.cfg.map.scene)
}

/// A map path belongs to the prop or platform at `owner` (itself, its children, its extra colliders `#n`).
pub fn owns(owner: &str, path: &str) -> bool {
    path == owner
        || path
            .strip_prefix(owner)
            .is_some_and(|r| r.starts_with('/') || r.starts_with(" #"))
}

/// Sets up the props of the scene and the state when the scene or the kit needs it (`World::new`).
pub fn init(w: &mut World) {
    let kit_fires = w
        .cfg
        .kit
        .iter()
        .any(|d| d.attack_type == AttackType::Projectile);
    let Some(sp) = scene(w) else {
        if kit_fires {
            w.projectiles = Some(State::default());
        }
        return;
    };
    let solid_of =
        |b: &rusty1v1_data::map::BoxCollider| Obb::new(b.center, b.half_extents, b.rotation);
    let map = &w.cfg.map;
    let mut cache = Cache::default();
    for p in &sp.explosive {
        // The same solids `world::static_solids` made of these colliders. The prop's own colliders and meshes are
        // picked once, not per map solid (that was ~250 ms of a Battle Royale room's start).
        let boxes: Vec<Solid> = (map.colliders.iter())
            .filter(|b| owns(&p.path, &b.path))
            .map(|b| Solid::Box(solid_of(b)))
            .collect();
        let meshes: Vec<_> = (map.meshes.iter())
            .filter(|m| owns(&p.path, &m.path))
            .collect();
        let mine: Vec<Solid> = w
            .cfg
            .static_solids
            .iter()
            .filter(|s| {
                boxes.contains(s)
                    || meshes.iter().any(|m| {
                        let (lo, hi) = s.aabb();
                        matches!(s, Solid::Mesh(_))
                            && m.vertices
                                .iter()
                                .all(|v| v.cmpge(lo - 1e-3).all() && v.cmple(hi + 1e-3).all())
                    })
            })
            .cloned()
            .collect();
        cache.props.push(mine);
    }
    for p in &sp.platforms {
        let mut solid = Vec::new();
        let mut trigger = Vec::new();
        for b in map.colliders.iter().filter(|b| owns(&p.path, &b.path)) {
            if b.is_trigger {
                trigger.push(solid_of(b));
            } else {
                solid.push(solid_of(b));
            }
        }
        let placed = solid
            .iter()
            .map(|o| Solid::Box(*o))
            .filter(|s| w.cfg.static_solids.contains(s))
            .collect();
        cache.platforms.push((solid, trigger));
        cache.placed.push(placed);
        cache.offsets.push(Vec3::ZERO);
    }
    w.prop_cache = cache;
    w.projectiles = Some(State {
        props: sp
            .explosive
            .iter()
            .map(|p| PropState {
                health: p.max_health,
                max: p.max_health,
                fuse: None,
                by: None,
                gone: false,
            })
            .collect(),
        ..Default::default()
    });
    sync(w);
}

/// Makes the world's colliders match the state (after a step or a restored snapshot): exploded props'
/// colliders out, the platforms where the clock puts them.
pub fn sync(w: &mut World) {
    let Some(sp) = scene(w) else { return };
    let Some(st) = &w.projectiles else { return };
    let solids = &mut w.cfg.static_solids;
    for (i, p) in st.props.iter().enumerate() {
        let Some(mine) = w.prop_cache.props.get(i) else {
            continue;
        };
        let present = mine.first().is_some_and(|s| solids.contains(s));
        if p.gone && present {
            solids.retain(|s| !mine.contains(s));
        } else if !p.gone && !present {
            solids.extend(mine.iter().cloned());
        }
    }
    // The platform's place after the last step (`tick - 1`), the scene's before the first.
    let time = w.tick.checked_sub(1).map(|t| t as f64 * w.cfg.dt as f64);
    for (i, p) in sp.platforms.iter().enumerate() {
        let off = time.map_or(Vec3::ZERO, |t| platform_at(p, timestamp(p, t)) - p.position);
        place_platform(w, i, off);
    }
}

/// Where platform `i` of the scene is at world `time` (seconds), as an offset from its scene position
/// (renderers draw it between ticks).
pub fn platform_offset(w: &World, i: usize, time: f64) -> Vec3 {
    scene(w)
        .and_then(|sp| sp.platforms.get(i))
        .map_or(Vec3::ZERO, |p| {
            platform_at(p, timestamp(p, time.max(0.0))) - p.position
        })
}

fn place_platform(w: &mut World, i: usize, off: Vec3) {
    let c = &mut w.prop_cache;
    let want: Vec<Solid> = c.platforms[i]
        .0
        .iter()
        .map(|o| Solid::Box(Obb::new(o.center + off, o.half, o.rot)))
        .collect();
    if c.placed[i] != want {
        let old = std::mem::replace(&mut c.placed[i], want.clone());
        w.cfg.static_solids.retain(|s| !old.contains(s));
        w.cfg.static_solids.extend(want);
    }
    c.offsets[i] = off;
}

// ---------------------------------------------------------------- moving platforms

/// `MovingPlatform.Start` + `CalculateDistances`: the waypoints, closed back to the first when the last is
/// 0.1 m or more away, and the leg lengths.
fn legs(p: &MovingPlatform) -> (Vec<Vec3>, Vec<f32>, f32) {
    let mut pts = p.waypoints.clone();
    if pts[0].distance(pts[pts.len() - 1]) >= 0.1 {
        pts.push(pts[0]);
    }
    let d: Vec<f32> = pts.windows(2).map(|w| w[0].distance(w[1])).collect();
    let total = d.iter().sum();
    (pts, d, total)
}

/// `GetTimestamp`: `time * _speed / _totalDistance % 1` (the clock: `Time.timeSinceLevelLoad` offline,
/// `PhotonNetwork.Time` online; here the world's, `tick * dt`).
fn timestamp(p: &MovingPlatform, time: f64) -> f32 {
    let (_, _, total) = legs(p);
    (time * p.speed as f64 / total as f64 % 1.0) as f32
}

/// `CalculatePosition(timestamp)`.
pub fn platform_at(p: &MovingPlatform, ts: f32) -> Vec3 {
    let (pts, d, total) = legs(p);
    if ts <= 0.0 {
        return pts[0];
    }
    if ts >= 1.0 {
        return pts[pts.len() - 1];
    }
    let goal = ts * total;
    let (mut run, mut i) = (0.0, 0);
    while i + 1 < d.len() && run + d[i] < goal {
        run += d[i];
        i += 1;
    }
    pts[i].lerp(pts[i + 1], (goal - run) / d[i])
}

/// The body touches a platform's trigger (`OnTriggerEnter`/`Exit` of the player's colliders).
fn touches(w: &World, a: &Avatar, trigger: &[Obb], off: Vec3) -> bool {
    let (spheres, r) = crate::player::body_spheres(&w.cfg, a.crouched);
    trigger.iter().any(|t| {
        let t = Obb::new(t.center + off, t.half, t.rot);
        spheres
            .iter()
            .any(|&s| t.sphere_contact(a.pos + s, r).is_some())
    })
}

/// `MovingPlatform.LateUpdate` and the trigger callbacks, once per step before the players move: who left
/// gets the leave force (`ApplyLeavePlatformForce`), the platform moves to the clock's place and carries its
/// riders by the same offset (`Rigidbody.MovePosition`), then who touches the trigger rides.
fn platforms(w: &mut World, st: &mut State, sp: &rusty1v1_data::props::SceneProps) {
    let (dt, mass) = (w.cfg.dt, w.cfg.player.body.mass);
    let time = w.tick as f64 * dt as f64;
    for (i, p) in sp.platforms.iter().enumerate() {
        let trig = w.prop_cache.platforms[i].1.clone();
        let off = w.prop_cache.offsets[i];
        // Left since the last step: `AddForce(dir * _speed * mult)` (ForceMode.Force: one step's dv). The
        // direction is towards `CalculatePosition(GetTimestamp() + Time.deltaTime)`: the original adds the
        // frame time to the normalised timestamp, kept here.
        let ts = timestamp(p, time);
        let ahead = (platform_at(p, ts + dt) - (p.position + off)).normalize_or_zero();
        let left: Vec<EntityId> = st
            .riders
            .iter()
            .filter(|&&(k, id)| {
                let a = &w.avatars[id as usize];
                k as usize == i && (!a.alive || !touches(w, a, &trig, off))
            })
            .map(|&(_, id)| id)
            .collect();
        for id in left {
            st.riders.retain(|&(k, r)| !(k as usize == i && r == id));
            let a = &mut w.avatars[id as usize];
            if a.alive {
                a.vel += ahead * (p.speed * p.leave_force_mult / mass * dt);
            }
        }
        for a in &w.avatars {
            if a.kind == AvatarKind::Human
                && a.alive
                && !st.riders.contains(&(i as u8, a.id))
                && touches(w, a, &trig, off)
            {
                st.riders.push((i as u8, a.id));
            }
        }
        let to = platform_at(p, ts) - p.position;
        let delta = to - off;
        place_platform(w, i, to);
        for &(k, id) in &st.riders {
            if k as usize == i {
                w.avatars[id as usize].pos += delta;
            }
        }
    }
}

// ---------------------------------------------------------------- the step

/// Once per step, before the players act: platforms, primed props, flying projectiles, lock-ons.
pub fn step(w: &mut World, events: &mut Vec<SimEvent>) {
    let mut st = match w.projectiles.take() {
        Some(st) => st,
        // A Seeker in hand needs its lock-on state before the first shot.
        None if holds_lock_on(w) => State::default(),
        None => return,
    };
    if let Some(sp) = scene(w) {
        platforms(w, &mut st, sp);
        for i in 0..st.props.len() {
            let p = &mut st.props[i];
            match p.fuse {
                Some(t) if t > 1 => p.fuse = Some(t - 1),
                Some(_) => {
                    // `Explode`: the prop goes (`DestroyProp`), then the blast (`SpawnLocally`).
                    p.fuse = None;
                    p.gone = true;
                    let by = p.by;
                    let def = &sp.explosive[i];
                    w.projectiles = Some(st);
                    sync(w);
                    explode(w, by, Blast::Prop, def.origin, &def.explosion, events);
                    st = w.projectiles.take().expect("put back above");
                }
                None => {}
            }
        }
    }
    let dt = w.cfg.dt;
    let mut i = 0;
    while i < st.shots.len() {
        let s = st.shots[i].clone();
        let def = &w.cfg.kit[s.def];
        let pd = def.projectile;
        let age = s.age + 1;
        let t = age as f32 * dt;
        if t > pd.lifetime {
            st.shots.remove(i);
            events.push(SimEvent::ProjectileGone {
                projectile: s.id,
                pos: None,
            });
            continue;
        }
        let to = position(w, &s, t);
        let prefab = table().projectile(&def.id);
        let size = prefab.map_or(0.2, |p| p.size);
        let heads = prefab.is_some_and(|p| p.layers.iter().any(|l| l == "PlayerHead"));
        match sweep(w, s.owner, s.pos, to, size, heads) {
            Some(hit) if pd.despawns_on_collision => {
                st.shots.remove(i);
                events.push(SimEvent::ProjectileGone {
                    projectile: s.id,
                    pos: Some(hit.point),
                });
                w.projectiles = Some(st);
                impact(w, &s, hit, events);
                st = w.projectiles.take().expect("put back above");
            }
            _ => {
                st.shots[i].age = age;
                st.shots[i].pos = to;
                i += 1;
            }
        }
    }
    locks(w, &mut st);
    w.projectiles = Some(st);
}

/// `Projectile.GetPositionByTime` (`HomingProjectile` / `BezierCurveHomingProjectile` when locked on).
pub fn position(w: &World, s: &Shot, t: f32) -> Vec3 {
    let pd = w.cfg.kit[s.def].projectile;
    // `GetVelocityDisplacement`: the acceleration stops once it has cancelled the speed.
    let mut tv = t;
    if pd.acceleration != 0.0 {
        let stop = -pd.speed / pd.acceleration;
        if stop > 0.0 {
            tv = t.min(stop);
        }
    }
    let disp = s.dir * pd.speed * tv + s.dir * pd.acceleration * (tv * tv * 0.5);
    if let Some((target, control)) = s.homing {
        let end = center(w, target);
        let d2 = (end - s.start).length_squared();
        if d2 > 0.0 {
            let u = (disp.length_squared() / d2).sqrt();
            let v = 1.0 - u;
            return s.start * (v * v) + control * (2.0 * v * u) + end * (u * u);
        }
    }
    let fall = if pd.gravity_scale != 0.0 {
        Vec3::NEG_Y * (0.5 * pd.gravity_scale * t * t)
    } else {
        Vec3::ZERO
    };
    s.start + disp + fall
}

/// `PlayerController.CenterPosition`.
fn center(w: &World, p: EntityId) -> Vec3 {
    crate::ball::center(w, p)
}

/// What a swept sphere touched first.
#[derive(Debug, Clone, Copy)]
pub struct Contact {
    pub target: Target,
    pub head: bool,
    /// The touched surface point (`RaycastHit.point`).
    pub point: Vec3,
}

/// `Physics.SphereCast` from `a` to `b` with radius `r`: sampled every `r / 2`, the first touch refined by
/// bisection (a sphere starting in contact does not count, as in Unity). The owner is passed through
/// (`Projectile.HandleCollisions`); dead players have no colliders. Map triggers are left out **(inferred)**.
pub fn sweep(w: &World, owner: EntityId, a: Vec3, b: Vec3, r: f32, heads: bool) -> Option<Contact> {
    let (lo, hi) = (a.min(b) - Vec3::splat(r), a.max(b) + Vec3::splat(r));
    let near = |(slo, shi): (Vec3, Vec3)| lo.cmple(shi).all() && hi.cmpge(slo).all();
    let statics: Vec<&Solid> = w
        .cfg
        .static_solids
        .near(lo, hi)
        .filter(|s| near(s.aabb()))
        .collect();
    let pieces: Vec<(u32, &Solid)> = w
        .piece_shapes()
        .filter(|(_, s)| near(s.aabb))
        .flat_map(|(&pid, s)| {
            s.solids
                .iter()
                .filter(|s| s.blocks_shots)
                .map(move |s| (pid, &s.solid))
        })
        .collect();
    let bodies: Vec<_> = w
        .avatars
        .iter()
        .filter(|v| v.alive && v.id != owner && !crate::abilities::mobility::intangible(w, v.id))
        // Bodies out of this tick's way need no pose.
        .filter(|v| {
            let middle = v.pos + Vec3::Y * crate::rig::MIDDLE;
            near((middle - crate::rig::REACH, middle + crate::rig::REACH))
        })
        // `_collisionLayers`: Player (the root capsule, the legs and crawl capsules, the feet) and, for the
        // projectiles that can headshot, PlayerHead; never PlayerHitCollider (the bone capsules).
        .map(|v| {
            let mut hit = w.hit_colliders(v);
            hit.retain(|c| c.layer == 8 || (heads && c.head));
            (v.id, hit)
        })
        .collect();
    // Ability constructs (Task 16): none without champions.
    let constructs: Vec<(u32, Solid)> = crate::abilities::construct_solids(w, Some(owner))
        .into_iter()
        .filter(|(_, s)| near(s.aabb()))
        .collect();
    let decoys = crate::abilities::mobility::decoy_capsules(w, owner);
    let contact = |c: Vec3| -> Option<Contact> {
        for (id, hit) in &bodies {
            // The head first (a touch of both is a headshot, as before).
            for h in hit
                .iter()
                .filter(|h| h.head)
                .chain(hit.iter().filter(|h| !h.head))
            {
                let q = closest_on_segment(c, h.a, h.b);
                if c.distance(q) < h.r + r {
                    return Some(Contact {
                        target: Target::Avatar(*id),
                        head: h.head,
                        point: q + (c - q).normalize_or_zero() * h.r,
                    });
                }
            }
        }
        for &(id, (ba, bb, br)) in &decoys {
            let q = closest_on_segment(c, ba, bb);
            if c.distance(q) < br + r {
                return Some(Contact {
                    target: Target::Decoy(id),
                    head: false,
                    point: q + (c - q).normalize_or_zero() * br,
                });
            }
        }
        let surface = |(n, depth): (Vec3, f32)| c - n * (r - depth);
        for (id, s) in &constructs {
            if let Some(h) = s.sphere_contact(c, r) {
                return Some(Contact {
                    target: Target::Construct(*id),
                    head: false,
                    point: surface(h),
                });
            }
        }
        for &(pid, s) in &pieces {
            if let Some(h) = s.sphere_contact(c, r) {
                return Some(Contact {
                    target: Target::Piece(pid),
                    head: false,
                    point: surface(h),
                });
            }
        }
        for s in &statics {
            if let Some(h) = s.sphere_contact(c, r) {
                return Some(Contact {
                    target: w.solid_target(s),
                    head: false,
                    point: surface(h),
                });
            }
        }
        None
    };
    let len = a.distance(b);
    let n = ((len / (r * 0.5)).ceil() as usize).clamp(1, 4096);
    let mut prev = 0.0f32;
    for k in 1..=n {
        let f = k as f32 / n as f32;
        if contact(a.lerp(b, f)).is_some() {
            let (mut l, mut h) = (prev, f);
            for _ in 0..12 {
                let m = (l + h) / 2.0;
                if contact(a.lerp(b, m)).is_some() {
                    h = m;
                } else {
                    l = m;
                }
            }
            return contact(a.lerp(b, h));
        }
        prev = f;
    }
    None
}

fn closest_on_segment(p: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 < 1e-12 {
        return a;
    }
    a + ab * ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
}

/// A projectile touched something (`DamagingProjectile` / `ExplodingProjectile.HandleCollisionEnter`).
fn impact(w: &mut World, s: &Shot, hit: Contact, events: &mut Vec<SimEvent>) {
    let def = combat::at_level(&w.cfg.kit[s.def], s.level).into_owned();
    let class = table()
        .projectile(&def.id)
        .map_or(ProjectileClass::Damaging, |p| p.class);
    if class == ProjectileClass::Exploding && def.does_explode_on_hit {
        explode(
            w,
            Some(s.owner),
            Blast::Weapon(s.slot, &def),
            hit.point,
            &def.explosion,
            events,
        );
        return;
    }
    // `GetHitInfo(originPos: InitialPosition, targetPos: point)`: map geometry takes no damage.
    let h = ShotHit {
        target: hit.target,
        point: hit.point,
        distance: s.start.distance(hit.point),
        shots: 1,
        headshots: hit.head as u32,
    };
    if w.avatars[s.owner as usize].kind == AvatarKind::Human {
        w.apply_hit(s.owner, s.slot, &def, h, events);
    }
}

// ---------------------------------------------------------------- explosions

/// What set off a blast, which decides its damage (`ExplosionProcessor.ApplyDamage`).
#[derive(Debug, Clone, Copy)]
pub enum Blast<'a> {
    /// A prop's (`GetExplosionDamage`).
    Prop,
    /// A weapon's: the slot and the weapon, whose stats deal the damage (`ProcessHitDamage(weapon)`).
    Weapon(u8, &'a WeaponDef),
    /// An ability's (an index of `abilities.ron`): `DamageToPlayers` is the ability damage multiplier for
    /// players, `DamageToBuildings` flat for builds (`ProcessHitDamage(ability)`, Task 16).
    Ability(u16),
}

/// `ExplosionProcessor.ProcessExplosion` at `pos`. `blast`: what set it off (its damage rules).
/// `source`: who caused it.
pub fn explode(
    w: &mut World,
    source: Option<EntityId>,
    blast: Blast,
    pos: Vec3,
    data: &ExplosionData,
    events: &mut Vec<SimEvent>,
) {
    // `CanSpawnExplosion`: a radius of 0 is no explosion.
    if data.radius == 0.0 {
        return;
    }
    let r = data.radius;
    events.push(SimEvent::Exploded {
        pos,
        radius: r,
        source,
        visible: data.vfx_type != ExplosionVfxType::Invisible,
    });
    let team = |w: &World, p: EntityId| w.game.as_ref().and_then(|g| g.team_of(p));
    let mates = |w: &World, a: EntityId, b: EntityId| {
        a != b && w.cfg.mode.is_teams && team(w, a).is_some() && team(w, a) == team(w, b)
    };
    // Players (their root capsule is on a hit layer).
    let victims: Vec<EntityId> = w
        .avatars
        .iter()
        .filter(|v| {
            let (_, (ba, bb, br)) = w.hitboxes(v);
            v.alive
                && pos.distance(closest_on_segment(pos, ba, bb)) <= r + br
                && !crate::abilities::mobility::intangible(w, v.id)
        })
        .map(|v| v.id)
        .collect();
    crate::abilities::mobility::blast(w, source, matches!(blast, Blast::Prop), pos, data, events);
    for v in victims {
        // `ShouldProcessDamage`: a weapon's or ability's blast spares the source's teammates.
        let spared = !matches!(blast, Blast::Prop) && source.is_some_and(|s| mates(w, s, v));
        let c = center(w, v);
        let to = c - pos;
        // `Physics.Linecast(blast, centre)`, cast back from the centre: a blast on a surface does not
        // count that surface, one on the far side of a wall does **(inferred)**.
        let len = to.length();
        let obscured = len > 0.02
            && (w.solid_ray(c, -to / len, len)
                .is_some_and(|t| t < len - 0.01)
                // The obstruction layers hold `Barrier` too (Sentinel's barrier, Task 16).
                || crate::abilities::blast_blocked(w, source, c, pos));
        if !spared && !obscured {
            let feet = w.avatars[v as usize].pos;
            match blast {
                Blast::Ability(ability) => {
                    if let Some(s) = source {
                        crate::abilities::hit_player(
                            w,
                            s,
                            v,
                            ability,
                            data.damage_to_players,
                            0.0,
                            events,
                        );
                    }
                }
                Blast::Weapon(slot, def) => {
                    let s = source.expect("a weapon's blast has a shooter");
                    let lv = combat::level(def);
                    if v == s && !def.can_damage_self {
                        // `ShouldProcessHit`: `Self` only with `CanDamageSelf`.
                    } else {
                        let a = &w.avatars[s as usize];
                        let base = combat::player_base_damage(def, a.max_health, a.max_armor)
                            * crate::abilities::damage_mult(w, Some(s), v);
                        let dist = feet.distance(pos);
                        let mult = combat::distance_multiplier(def, dist);
                        let mut d =
                            combat::hit_damage(base, 1, 0, lv.damage.headshot_multiplier, mult);
                        d = crate::abilities::damage_bonus(w, s, v, feet, d);
                        if v == s {
                            d = (d as f32 * lv.damage.damage_to_self_mult).ceil() as i32;
                        }
                        events.push(SimEvent::Hit {
                            shooter: s,
                            slot,
                            target: Target::Avatar(v),
                            point: feet,
                            distance: dist,
                            shots: 1,
                            headshots: 0,
                            damage: d,
                        });
                        w.damage(
                            v,
                            Some(s),
                            DamageCause::Weapon { slot },
                            d,
                            false,
                            false,
                            events,
                        );
                    }
                }
                Blast::Prop => {
                    let a = &w.avatars[v as usize];
                    let mut base = data.damage_to_players;
                    if data.is_percentage_damage {
                        base = (a.max_health as f32 * (base / 100.0)).ceil();
                    }
                    let d = base - base * (c.distance(pos) * data.damage_fall_off / r);
                    // `GetExplosionDamage`: times the target's `DefenceMultiplier` (`ExplosionProcessor.cs:173`).
                    let d = (d * crate::abilities::damage_mult(w, None, v)) as i32;
                    if d > 0 {
                        w.damage(v, source, DamageCause::Explosion, d, false, false, events);
                    }
                }
            }
        }
        // `ApplyForce`: not on the source's teammates (weapon blasts), not on the source when immune.
        if spared || (data.is_source_immune_to_force && source == Some(v)) {
            continue;
        }
        if w.avatars[v as usize].alive && w.avatars[v as usize].kind == AvatarKind::Human {
            let force = knockback_force(w, v, pos, data);
            knockback(w, v, force);
        }
    }
    // Ability constructs (`Barrier` and `Player` are hit layers; Task 16): `ApplyDamage` on an `IDamageable` that is
    // no player: a weapon's `DamageToPlayers` (`CalculateDamageResult`), an ability's damage, a prop's
    // `GetExplosionDamage` (`DamageToBuildings` less its distance share).
    for (c, at) in crate::abilities::construct_targets(w, source, pos, r) {
        let d = match blast {
            Blast::Ability(_) => source.map_or(0, |s| {
                let d = crate::abilities::ability_damage(w, s, data.damage_to_players);
                (d * crate::abilities::offence_mult(w, s)) as i32
            }),
            Blast::Weapon(_, def) => source.map_or(0, |s| {
                let a = &w.avatars[s as usize];
                let base = combat::player_base_damage(def, a.max_health, a.max_armor)
                    * crate::abilities::offence_mult(w, s);
                let mult = combat::distance_multiplier(def, at.distance(pos));
                combat::hit_damage(base, 1, 0, 1.0, mult)
            }),
            Blast::Prop => prop_blast_damage(data, at, pos),
        };
        crate::abilities::hit_construct(w, source, c, d, at, events);
    }
    // Pieces (Wall, Floor, Ramp, Roof, Building layers).
    let pieces: Vec<(u32, Vec3)> = w
        .piece_shapes()
        .filter(|(_, s)| {
            s.solids
                .iter()
                .any(|s| s.solid.sphere_contact(pos, r).is_some())
        })
        .filter_map(|(&pid, _)| w.pieces.get(&pid).map(|p| (pid, p.pos)))
        .collect();
    for (pid, at) in pieces {
        let dist = at.distance(pos);
        let d = match blast {
            Blast::Ability(_) => data.damage_to_buildings as i32,
            Blast::Weapon(slot, def) => {
                let d = combat::building_damage(def, 1, combat::distance_multiplier(def, dist));
                if let Some(s) = source {
                    events.push(SimEvent::Hit {
                        shooter: s,
                        slot,
                        target: Target::Piece(pid),
                        point: at,
                        distance: dist,
                        shots: 1,
                        headshots: 0,
                        damage: d,
                    });
                }
                d
            }
            Blast::Prop => prop_blast_damage(data, at, pos),
        };
        let by = source.unwrap_or(EntityId::MAX);
        w.damage_piece(pid, by, d, false, events);
    }
    // Props (their colliders are on `Floor`, a hit layer).
    let Some(sp) = scene(w) else { return };
    let hit: Vec<usize> = (0..sp.explosive.len())
        .filter(|&i| {
            let alive = w
                .projectiles
                .as_ref()
                .is_some_and(|s| s.props.get(i).is_some_and(|p| !p.gone));
            let mine = &w.prop_cache.props[i];
            alive
                && if mine.is_empty() {
                    sp.explosive[i].center.distance(pos) <= r // (inferred): no collider in the map data
                } else {
                    mine.iter().any(|s| s.sphere_contact(pos, r).is_some())
                }
        })
        .collect();
    for i in hit {
        let at = sp.explosive[i].center;
        let dist = at.distance(pos);
        let d = match blast {
            // (inferred) a prop takes an ability's blast like a build.
            Blast::Ability(_) => data.damage_to_buildings as i32,
            Blast::Weapon(slot, def) => {
                let d = combat::building_damage(def, 1, combat::distance_multiplier(def, dist));
                if let Some(s) = source {
                    events.push(SimEvent::Hit {
                        shooter: s,
                        slot,
                        target: Target::Prop(i as u32),
                        point: at,
                        distance: dist,
                        shots: 1,
                        headshots: 0,
                        damage: d,
                    });
                }
                d
            }
            Blast::Prop => prop_blast_damage(data, at, pos),
        };
        damage_prop(w, i, source, d, events);
    }
}

/// `GetExplosionDamage` on a non-player: `DamageToBuildings` less its share of the distance.
fn prop_blast_damage(data: &ExplosionData, at: Vec3, pos: Vec3) -> i32 {
    let base = data.damage_to_buildings;
    (base - base * (at.distance(pos) * data.damage_fall_off / data.radius)) as i32
}

/// `GetExplosionKnockbackVector`: from the blast to the root, `Force * curve(dist / Radius)`, not downwards on
/// the ground, plus `UpForce`; x0.75 on the ground.
fn knockback_force(w: &World, v: EntityId, pos: Vec3, data: &ExplosionData) -> Vec3 {
    let a = &w.avatars[v as usize];
    knockback_vector(a.pos, a.grounded, pos, data)
}

/// `GetExplosionKnockbackVector` for a body whose root is at `root` (an `IKnockbackable`: a player, a decoy).
pub(crate) fn knockback_vector(
    root: Vec3,
    grounded: bool,
    pos: Vec3,
    data: &ExplosionData,
) -> Vec3 {
    let cfg = &table().explosions;
    let to = root - pos;
    let f = data.force * cfg.knockback_falloff.evaluate(to.length() / data.radius);
    let mut n = to.normalize_or_zero();
    if grounded && n.y < 0.0 {
        n.y = 0.0;
    }
    let mut force = n * f + Vec3::Y * (data.up_force * cfg.up_force_mult);
    if grounded {
        force *= cfg.grounded_mult;
    }
    force
}

/// `vThirdPersonMotor.ApplyKnockback`: velocity x0.2 on the ground (x0.8 in the air), then the impulse on
/// the body's mass, and `|force| * 0.0005` s of lost control.
pub fn knockback(w: &mut World, v: EntityId, force: Vec3) {
    let k = w.cfg.player.knockback.clone();
    let mass = w.cfg.player.body.mass;
    // `KnockbackMultiplier` times Death From Above's (Task 16; 1 without).
    let force = force * k.multiplier * crate::abilities::mobility::knockback_multiplier(w, v);
    let a = &mut w.avatars[v as usize];
    a.vel *= if a.grounded {
        k.ground_velocity_keep
    } else {
        k.air_velocity_keep
    };
    a.vel += force / mass;
    a.knockback = force.length() * k.loss_of_control_mult;
    // The rigidbody leaves the ground with an upward push (the port's ground snap would hold it).
    if a.vel.y > 0.0 {
        a.grounded = false;
        a.jump_ticks = 0;
    }
}

// ---------------------------------------------------------------- props

/// `HitDestructiblePropRPC`: health down to 0 at least; at 0 it remembers who did it and primes.
pub fn damage_prop(
    w: &mut World,
    i: usize,
    by: Option<EntityId>,
    dmg: i32,
    events: &mut Vec<SimEvent>,
) {
    let Some(sp) = scene(w) else { return };
    let delay = ticks(sp.explosive[i].explosion_delay, w.cfg.dt).max(1);
    let Some(p) = w.projectiles.as_mut().and_then(|s| s.props.get_mut(i)) else {
        return;
    };
    if p.gone || p.health <= 0 {
        return;
    }
    p.health = (p.health - dmg).max(0);
    if p.health == 0 {
        p.by = by;
        p.fuse = Some(delay);
        events.push(SimEvent::PropPrimed {
            prop: i as u32,
            by,
            ticks: delay,
        });
    }
}

// ---------------------------------------------------------------- firing

/// `ProjectileWeaponModel.ExecuteAttack`: a projectile from the gun (or the camera) plus `HeightOffset` up
/// towards `aim`; a Seeker locked on curves to its target.
pub fn fire(
    w: &mut World,
    id: EntityId,
    slot: u8,
    def_i: usize,
    level: i32,
    aim: glam::Vec3,
    events: &mut Vec<SimEvent>,
) {
    let def = &w.cfg.kit[def_i];
    let a = &w.avatars[id as usize];
    let from = if def.shoot_from_camera {
        w.shot_ray(id).map_or(a.muzzle(&w.cfg), |r| r.0)
    } else {
        a.muzzle(&w.cfg)
    } + Vec3::Y * def.projectile.height_offset;
    let dir = (aim - from).normalize_or(a.look_dir());
    let bezier = table().projectile(&def.id).and_then(|p| p.bezier);
    let lock_time = table()
        .projectile(&def.id)
        .and_then(|p| p.lock_on)
        .map(|l| l[3]);
    let tick = w.tick;
    let dt = w.cfg.dt;
    let st = w.projectiles.get_or_insert_with(State::default);
    let locked = st.locks.iter().find(|l| l.player == id).and_then(|l| {
        let t = l.target?;
        ((tick - l.since) as f32 * dt >= lock_time? - 1e-4).then_some(t)
    });
    let id_shot = st.next_shot;
    st.next_shot += 1;
    let homing = match (locked, bezier) {
        (Some(t), Some(b)) => {
            let end = center(w, t);
            Some((t, control_point(w, from, end, b)))
        }
        _ => None,
    };
    let st = w.projectiles.get_or_insert_with(State::default);
    st.shots.push(Shot {
        id: id_shot,
        owner: id,
        slot,
        def: def_i,
        level,
        start: from,
        dir,
        age: 0,
        pos: from,
        homing,
    });
    events.push(SimEvent::ProjectileFired {
        player: id,
        slot,
        projectile: id_shot,
    });
}

/// `BezierCurveHomingProjectile.GetCurveControlPoint`: the flat way to the target turned by `Euler(x, ±y, 0)`
/// (Unity space), `_controlPointDistanceFromStart` of it, lifted above the start. The angles use the world's
/// generator, not `Random.InitState(remoteStartTime * 10)` **(inferred)**.
fn control_point(w: &mut World, start: Vec3, end: Vec3, b: [f32; 5]) -> Vec3 {
    let d = end - start;
    let flat = rusty1v1_data::coords::pos(Vec3::new(d.x, 0.0, d.z));
    let x = b[0] + w.rng.next_f32() * (b[1] - b[0]);
    // `Mathf.Sign(Random.Range(-1, 1))`: -1 or 0, and `Sign(0)` is 1.
    let sign = if w.rng.next_f32() < 0.5 { -1.0 } else { 1.0 };
    let y = (b[2] + w.rng.next_f32() * (b[3] - b[2])) * sign;
    let q = rusty1v1_data::coords::unity_euler_deg(Vec3::new(x, y, 0.0));
    let mut c = start + rusty1v1_data::coords::pos(q * (flat * b[4]));
    if c.y < start.y {
        c.y += (c.y - start.y).abs() * 2.0;
    }
    c
}

fn holds_lock_on(w: &World) -> bool {
    w.avatars.iter().any(|a| {
        a.alive
            && a.weapons.get(a.slot as usize).is_some_and(|ws| {
                table()
                    .projectile(&w.cfg.kit[ws.def].id)
                    .is_some_and(|p| p.lock_on.is_some())
            })
    })
}

/// `HomingProjectileWeaponModel.DetectTargets` / `TryLockingOn` for every player holding a Seeker (not bots:
/// `WeaponUser.IsMine()` without bots); unequipping drops the lock.
fn locks(w: &World, st: &mut State) {
    let dt = w.cfg.dt;
    let mut keep = Vec::new();
    for a in &w.avatars {
        let bot = w.bots.iter().any(|b| b.id == a.id);
        if !a.alive || a.kind != AvatarKind::Human || bot || a.building.is_some() {
            continue;
        }
        let Some(ws) = a.weapons.get(a.slot as usize) else {
            continue;
        };
        let def = &w.cfg.kit[ws.def];
        let Some(l) = table().projectile(&def.id).and_then(|p| p.lock_on) else {
            continue;
        };
        let mut lock = st
            .locks
            .iter()
            .find(|k| k.player == a.id && k.slot == a.slot)
            .cloned()
            .unwrap_or(Lock {
                player: a.id,
                slot: a.slot,
                target: None,
                since: w.tick,
                next: w.tick,
            });
        if w.tick >= lock.next {
            let t = lock_on_target(w, a.id, def.range, l[0], l[1]);
            if t != lock.target {
                lock.target = t;
                lock.since = w.tick;
            }
            lock.next = w.tick + ticks(l[2], dt).max(1) as u64;
        }
        keep.push(lock);
    }
    st.locks = keep;
}

/// `CombatHelper.GetLockOnTarget`: the living enemy whose centre is in view within the margins of the screen
/// centre, within `range` of the camera and not behind the map or builds, nearest the centre.
fn lock_on_target(w: &World, id: EntityId, range: f32, mx: f32, my: f32) -> Option<EntityId> {
    let cam = w.camera(id)?;
    let (origin, _) = w.shot_ray(id)?;
    let team = |p: EntityId| w.game.as_ref().and_then(|g| g.team_of(p));
    let tan = crate::math::tan(cam.fov_deg.to_radians() / 2.0);
    let aspect = w.cfg.player.camera.aspect;
    let mut best: Option<(f32, EntityId)> = None;
    for v in &w.avatars {
        if v.id == id
            || !v.alive
            || (w.cfg.mode.is_teams && team(v.id).is_some() && team(v.id) == team(id))
        {
            continue;
        }
        let c = center(w, v.id);
        let d = c - cam.position;
        let z = d.dot(cam.forward);
        if z <= 0.0 {
            continue;
        }
        let vp = Vec2::new(
            0.5 + 0.5 * d.dot(cam.right) / (z * tan * aspect),
            0.5 + 0.5 * d.dot(cam.up) / (z * tan),
        );
        if (vp.x - 0.5).abs() > mx || (vp.y - 0.5).abs() > my {
            continue;
        }
        let dist = origin.distance(c);
        if dist > range {
            continue;
        }
        let dir = (c - origin).normalize_or_zero();
        if w.solid_ray(origin, dir, dist).is_some() {
            continue;
        }
        let s = (vp - Vec2::splat(0.5)).length_squared();
        if best.is_none_or(|b| s < b.0) {
            best = Some((s, v.id));
        }
    }
    best.map(|b| b.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_path_wraps_and_lerps() {
        let p = MovingPlatform {
            path: "p".into(),
            position: Vec3::ZERO,
            waypoints: vec![Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0)],
            speed: 2.0,
            leave_force_mult: 1200.0,
        };
        // Closed back to the start: 20 m in all, 10 s a lap.
        assert_eq!(timestamp(&p, 2.5), 0.25);
        assert_eq!(platform_at(&p, 0.25), Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(platform_at(&p, 0.75), Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(timestamp(&p, 12.5), 0.25);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn the_table_parses() {
        let t = table();
        assert_eq!(t.projectiles.len(), 5);
        assert!(t.scene("Maps/Offline/WeaponTestOffline").is_some());
    }
}
