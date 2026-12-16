//! LOL Ball and DogTags (`docs/port/modes-ball.md`, `docs/map/modes.md` §7.1-§7.2). DEC =
//! `ignored/decompiled/1v1/`, scenes = `EXP/Scenes/Maps/LOL_Ball/*.unity`.
//!
//! **LOL Ball** (`LOLBall`, `LOLBall_Custom`): the field ball is a server entity. The original's ball is a
//! Photon-owned `Rigidbody` that the owning client simulates and scores with (`LOLBallFieldBall.cs`,
//! `LOLBallGoal.cs`, `LOLBallManager.cs`); here the sim integrates it (gravity, the `Rigidbody`'s drag, the
//! bonus gravity, bounces off the map and the builds) and decides pick-ups and goals for every client.
//! * Pick-up: a living player whose body enters the ball's `PlayerDetection` trigger (sphere 0.5 m) takes it
//!   while `CanScore`, unless they let go of it less than 0.7 s ago (`LOLBallFieldBall.cs:191-197`,
//!   `PickUpBallRPC` :237-254). The holder becomes the ball's owner (`_ballOwnerID`).
//! * Holding: the ball is hidden, the holder cannot build and their guns stay quiet; the trigger throws it
//!   (`LOLBallManager.AddBallToPlayer` :453-477, `LOLBallHandBall.ExecuteAttack` :186-200): from the fire
//!   origin + 0.5 up + 0.25 forward, an impulse of 40 towards the aim point (prefab
//!   `EXP/GameObject/LOLBallHandBall.prefab:160-163`). Death or leaving drops it at the body's centre
//!   (`OnPlayerDied` :277-283, `OnPlayerDisabled` :285-288).
//! * Goals: the two `LOLBallGoal`s (`_goalTeam` 0 and 1, `_delayUntilGoal` 0.325 s, scene
//!   `LOLBall_Arena.unity`) fire when the ball enters their `BallColliders` or the ball's owner enters their
//!   `PlayerColliders`, while `CanScore` (`LOLBallGoal.cs:75-102`); 0.325 s later (unless someone picks the
//!   ball up meanwhile) the other team gets +1 (`TryToScore`, `GoalMade` :104-127, `GoalMadeRPC`
//!   `LOLBallManager.cs:414-438`); held balls drop, the ball hides, and 4 s later the round resets: the ball
//!   back at the centre (`Update` :397-407, `ResetRound` :479-484). First to 3 or 240 s (`ModeInfo`).
//!
//! **DogTags** (`TeamDogTags`, `TeamDogTags_Custom`): every death drops a tag at the body's centre, tossed up
//! at 3 m/s (`DogTagsModeManager.cs:238-244`). Taking an enemy's tag scores +1 for the taker's team; an
//! allied tag is only taken away (`DogTagPickup.OnPickUpEffect` :279-294). First to 20 or 240 s.
//!
//! Scores go through `GameScoreManager.AddToTeamScore` (`GameScoreManager.cs:95-106`): the team score and the
//! scorer's `ObjectiveScore`; then `CheckForGameOver` (`TeamScoreChanged`). Kills give no team score in these
//! modes (`Match::on_death`).
use glam::Vec3;
use rusty1v1_data::modes::GameModeType;
use serde::{Deserialize, Serialize};

use crate::collide::{Obb, Solid, TriMesh};
use crate::event::SimEvent;
use crate::game::{Change, Phase, Roll};
use crate::items::{self, PickupId, PickupKind};
use crate::player::{body_spheres, AvatarKind};
use crate::world::{ticks, EntityId, Hasher, World};

/// `LOLBallFieldBall` at rest at the start (`LOLBall_Arena.unity` Transform &13268: (75, 7.31, 60) in Unity,
/// z mirrored here). The only scene of LOL Ball's pool.
pub const START: Vec3 = Vec3::new(75.0, 7.31, -60.0);
/// The ball's `SphereCollider` &18916 (`m_Radius` 0.25, scale 1).
pub const RADIUS: f32 = 0.25;
/// Its `PlayerDetection` child's trigger sphere &18915 (`m_Radius` 0.5).
pub const DETECTION_RADIUS: f32 = 0.5;
/// `Rigidbody` &17681: `m_Mass` 1, `m_Drag` 1.5.
pub const MASS: f32 = 1.0;
pub const DRAG: f32 = 1.5;
/// `PhysicMaterial/LOLBall.physicMaterial`: bounciness 0.8, combined by maximum (the map's are 0).
pub const BOUNCINESS: f32 = 0.8;
/// `ProjectSettings/DynamicsManager.asset`: `m_Gravity` -9.81, `m_BounceThreshold` 2 (slower contacts do not
/// bounce).
pub const GRAVITY: f32 = 9.81;
pub const BOUNCE_THRESHOLD: f32 = 2.0;
/// `LOLBallFieldBall` scene values (MonoBehaviour &38364): `_delayBeforeCanPickUp` 0.7, `_delayForBonusGravity`
/// 1, `_bonusGravity` (0, -10, 0), `_groundDistance` 0.3, `_boundsCheckGracePeriod` 1.5.
pub const DELAY_BEFORE_CAN_PICK_UP: f32 = 0.7;
pub const DELAY_FOR_BONUS_GRAVITY: f32 = 1.0;
pub const BONUS_GRAVITY: f32 = -10.0;
pub const GROUND_DISTANCE: f32 = 0.3;
pub const BOUNDS_CHECK_GRACE: f32 = 1.5;
/// `_shadowMaxRayDistance` (the ground ray of `HandleShadow`).
const SHADOW_RAY: f32 = 999.0;
/// `LOLBallHandBall.prefab`: `_throwForce` 40, `_upOffset` 0.5, `_forwardOffset` 0.25.
pub const THROW_FORCE: f32 = 40.0;
pub const UP_OFFSET: f32 = 0.5;
pub const FORWARD_OFFSET: f32 = 0.25;
/// The hand ball weapon (`weapons.ron` `lol.1v1.weapons.lolball`): `equip_delay` 0.3 before it can be thrown,
/// `range` 800 for its aim point.
pub const EQUIP_DELAY: f32 = 0.3;
pub const RANGE: f32 = 800.0;
/// `LOLBallGoal._delayUntilGoal` (both goals of `LOLBall_Arena.unity`).
pub const DELAY_UNTIL_GOAL: f32 = 0.325;
/// `LOLBallManager._timeUntilResetRound`.
pub const TIME_UNTIL_RESET_ROUND: f32 = 4.0;
/// `DogTagsModeManager.DOG_TAG_UP_FORCE`.
pub const DOG_TAG_UP_FORCE: f32 = 3.0;
/// Longest move of one collision sub-step: thinner than the goal planks plus the ball (the original's
/// `Rigidbody` uses continuous collision, `m_CollisionDetection` 2). **(inferred)**
const SUBSTEP: f32 = 0.2;
/// The `BouncePad`s of the scenes (MonoBehaviours `LOLBall_Arena.unity` &39188-&39193, `LOLBall_City.unity`
/// &42340-&42376; `LOLBall_Western` has none): (scene, GameObject, `_bounceForce`, `_additionalYForce`,
/// `_bounceDirection` in Unity space, or `None` for `_usingNormalDirection`). Arena's hexagon pads lift out
/// of the centre pit (800 up) and throw towards the field from the corners; City's parasols bounce along the
/// surface.
type Pad = (&'static str, &'static str, f32, f32, Option<[f32; 3]>);
const PADS: &[Pad] = &[
    (
        "LOLBall_Arena",
        "Bouncepad_hex (3)",
        3000.0,
        800.0,
        Some([0.0, 0.0, -1.0]),
    ),
    (
        "LOLBall_Arena",
        "Bouncepad_hex (4)",
        800.0,
        0.0,
        Some([0.0, 1.0, 0.0]),
    ),
    (
        "LOLBall_Arena",
        "Bouncepad_hex (5)",
        3000.0,
        800.0,
        Some([0.0, 0.0, 1.0]),
    ),
    (
        "LOLBall_Arena",
        "Bouncepad_hex (6)",
        3000.0,
        800.0,
        Some([0.0, 0.0, -1.0]),
    ),
    (
        "LOLBall_Arena",
        "Bouncepad_hex (7)",
        3000.0,
        800.0,
        Some([0.0, 0.0, 1.0]),
    ),
    (
        "LOLBall_Arena",
        "Bouncepad_hex (8)",
        800.0,
        0.0,
        Some([0.0, 1.0, 0.0]),
    ),
    ("LOLBall_City", "ENV_Parasol_Blue_rework", 600.0, 0.0, None),
    (
        "LOLBall_City",
        "ENV_Parasol_Blue_rework (1)",
        600.0,
        0.0,
        None,
    ),
    (
        "LOLBall_City",
        "ENV_Parasol_Blue_rework (2)",
        600.0,
        0.0,
        None,
    ),
    (
        "LOLBall_City",
        "ENV_Parasol_Blue_rework (3)",
        600.0,
        0.0,
        None,
    ),
    (
        "LOLBall_City",
        "ENV_Parasol_Blue_rework (4)",
        600.0,
        0.0,
        None,
    ),
    ("LOLBall_City", "ENV_Parasol_Red_rework", 1000.0, 0.0, None),
    (
        "LOLBall_City",
        "ENV_Parasol_Red_rework (1)",
        1000.0,
        0.0,
        None,
    ),
    (
        "LOLBall_City",
        "ENV_Parasol_Red_rework (2)",
        1000.0,
        0.0,
        None,
    ),
    (
        "LOLBall_City",
        "ENV_Parasol_Red_rework (3)",
        1000.0,
        0.0,
        None,
    ),
    (
        "LOLBall_City",
        "ENV_Parasol_Yellow_rework",
        1150.0,
        0.0,
        None,
    ),
    (
        "LOLBall_City",
        "ENV_Parasol_Yellow_rework (1)",
        1150.0,
        0.0,
        None,
    ),
    (
        "LOLBall_City",
        "ENV_Parasol_Yellow_rework (2)",
        1150.0,
        0.0,
        None,
    ),
];
/// How close a body must be to a pad to touch it, as `sim::arena`'s pad. **(inferred)**
const CONTACT_SLOP: f32 = 0.02;
/// `touching` id of the ball itself.
const BALL: EntityId = EntityId::MAX;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct State {
    /// LOL Ball's field ball; `None` in DogTags.
    pub ball: Option<Ball>,
    /// Dog tags lying around: (pickup, dropper, the dropper's team) (`DogTagPickup.DropperID`, `_team`).
    pub tags: Vec<(PickupId, EntityId, Option<u8>)>,
    /// `InGamePlayerInfo.ObjectiveScore`: goals or enemy tags (an own goal counts -1).
    pub objective: Vec<(EntityId, i32)>,
    /// The map's `PickupableSpawner`s, in order ([`spawners`]): the pickup out now, and the tick it was
    /// taken (or put out).
    pub spawners: Vec<(Option<PickupId>, u64)>,
}

/// `LOLBallFieldBall` and the state `LOLBallManager` and the two `LOLBallGoal`s keep.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ball {
    pub pos: Vec3,
    pub vel: Vec3,
    /// `_isBallStatic` (`isKinematic`): resting at the start until someone takes it.
    pub kinematic: bool,
    /// `activeInHierarchy`: hidden from a goal to the round reset (`HideBall`).
    pub active: bool,
    pub holder: Option<EntityId>,
    pub prev_holder: Option<EntityId>,
    /// `BallOwnerID`: the last player to take it (the original's scene owner, the master client, has no
    /// counterpart: nobody until the first pick-up).
    pub owner: Option<EntityId>,
    /// `_timeSinceDropped`, `_timeSinceGrounded` (ticks).
    pub since_dropped: u32,
    pub since_grounded: u32,
    /// Ticks the holder has held it, and whether their trigger was down last step.
    pub held: u32,
    pub fire: bool,
    /// `LOLBallManager.CanScore`, `_timeSinceScore` (ticks).
    pub can_score: bool,
    pub since_score: u32,
    /// Per goal (index = `_goalTeam`): `_tryingToScore` (ticks left and the owner who sent it), `_goalWasMade`.
    pub trying: [Option<(u32, EntityId)>; 2],
    pub made: [bool; 2],
    /// Trigger contacts last step, (0: the ball's detection sphere, 1 + g: goal g; who), so that
    /// `OnTriggerEnter` fires only on a new one.
    pub touching: Vec<(u8, EntityId)>,
}

impl Ball {
    fn new() -> Self {
        Self {
            pos: START,
            vel: Vec3::ZERO,
            kinematic: true,
            active: true,
            holder: None,
            prev_holder: None,
            owner: None,
            since_dropped: 0,
            since_grounded: 0,
            held: 0,
            fire: false,
            can_score: false,
            since_score: 0,
            trying: [None; 2],
            made: [false; 2],
            touching: Vec::new(),
        }
    }
}

impl State {
    pub fn hash_into(&self, h: &mut Hasher) {
        let id = |o: Option<EntityId>| o.map_or(u64::MAX, u64::from);
        if let Some(b) = &self.ball {
            h.vec3(b.pos);
            h.vec3(b.vel);
            for f in [
                b.kinematic,
                b.active,
                b.fire,
                b.can_score,
                b.made[0],
                b.made[1],
            ] {
                h.bool(f);
            }
            for o in [b.holder, b.prev_holder, b.owner] {
                h.u64(id(o));
            }
            for n in [b.since_dropped, b.since_grounded, b.held, b.since_score] {
                h.u64(n.into());
            }
            for t in b.trying {
                h.u64(t.map_or(u64::MAX, |(n, p)| (u64::from(n) << 32) | u64::from(p)));
            }
            for &(k, p) in &b.touching {
                h.u64((u64::from(k) << 32) | u64::from(p));
            }
        }
        for &(t, p, team) in &self.tags {
            h.u64(t.into());
            h.u64(p.into());
            h.u64(team.map_or(99, u64::from));
        }
        for &(p, s) in &self.objective {
            h.u64(p.into());
            h.u64(s as u64);
        }
        for &(p, t) in &self.spawners {
            h.u64(p.map_or(u64::MAX, u64::from));
            h.u64(t);
        }
    }
}

/// This family's state for a new world; `None` when the mode is not one of its own.
pub fn init(w: &World) -> Option<State> {
    match w.cfg.mode.game_mode_type {
        GameModeType::LOLBall => Some(State {
            ball: Some(Ball::new()),
            ..State::default()
        }),
        GameModeType::DogTags => Some(State::default()),
        _ => None,
    }
}

/// A match starts (a fresh arena: `GameManager.StartGame`): the ball back at rest in the centre, no tags,
/// every spawner's pickup out (after `items::on_start`).
pub fn on_start(w: &mut World, _events: &mut Vec<SimEvent>) {
    w.ball = init(w);
    let out = (0..w.cfg.map.pickup_spawners.len())
        .map(|i| (spawn_pickup(w, i), w.tick))
        .collect();
    if let Some(s) = &mut w.ball {
        s.spawners = out;
    }
}

/// `PickupableSpawner` (`DEC/PickupableSpawner.cs`, LOLBall_Arena's 18: 8 health, 2 armor, 4 materials, 4
/// power cores, `_respawnTime` 30): its pickup waits at `_pickupablePosition` without gravity
/// (`OnAnyItemDropped` :70-80), put out at the scene's start (`Start` :30-39; here the match start) and again
/// once `_respawnTime` has passed since it was taken (`OnAnyItemPickedUp` :82-90, `Update` :47-57). The pickup
/// is the core's (`items`): taken on touch within 2 m after 0.5 s, the four prefabs' `_pickupDetectionCollider`
/// and `_pickupDelay` (`EXP/GameObject/*Pickupable.prefab`, = `items::TOUCH_RADIUS`, `PICKUP_DELAY`).
fn spawners(w: &mut World, s: &mut State) {
    for i in 0..s.spawners.len() {
        let respawn = ticks(w.cfg.map.pickup_spawners[i].respawn_time, w.cfg.dt);
        let there = |id| {
            w.items
                .as_ref()
                .is_some_and(|x| x.pickups.contains_key(&id))
        };
        match s.spawners[i] {
            (Some(id), _) if !there(id) => s.spawners[i] = (None, w.tick),
            (None, at) if w.tick >= at + u64::from(respawn) => {
                s.spawners[i] = (spawn_pickup(w, i), w.tick)
            }
            _ => {}
        }
    }
}

/// Spawner `i`'s pickup (`SpawnPickupable`, instantiation data `[viewID, Vector3.zero]`). A materials pickup
/// gives 0: `BuildingMaterialPickup.LoadInstantiationData` reads its amount only from a third item
/// (`DEC/BuildingMaterialPickup.cs:44-51`) and `LoadDefaultData` (100, the prefab's) runs only without
/// instantiation data (`DEC/Pickupable.cs:104-118`), so `_buildingMaterialAmount` stays unset (from the code;
/// not seen running).
fn spawn_pickup(w: &mut World, i: usize) -> Option<PickupId> {
    let d = &w.cfg.map.pickup_spawners[i];
    let kind = match d.prefab.as_str() {
        "BuildingMaterialPickupable" => PickupKind::Materials(0),
        "WeaponLevelBoosterPickupable" => PickupKind::PowerCube,
        _ => PickupKind::Restorative {
            health: d.health_percent,
            armor: d.armor_percent,
        },
    };
    let pos = d.position;
    items::spawn(w, kind, pos, Vec3::ZERO)
}

pub fn after_step(w: &mut World, events: &mut Vec<SimEvent>) {
    let Some(mut s) = w.ball.take() else { return };
    spawners(w, &mut s);
    bounce_pads(w);
    if s.ball.is_some() {
        lol_ball(w, &mut s, events);
    } else {
        dog_tags(w, &mut s, events);
    }
    w.ball = Some(s);
}

/// `PlayerController.CenterPosition`: feet + `MainCollider.height * 0.5` (`PlayerController.cs:227, 362`).
pub fn center(w: &World, p: EntityId) -> Vec3 {
    w.avatars[p as usize].pos + Vec3::Y * w.cfg.player.body.capsule.height * 0.5
}

fn lol_ball(w: &mut World, s: &mut State, events: &mut Vec<SimEvent>) {
    let dt = w.cfg.dt;
    let mut b = s.ball.take().expect("checked by the caller");
    // `GameStarted` → `ResetRound`.
    if events
        .iter()
        .any(|e| matches!(e, SimEvent::RoundStarted { .. }))
    {
        reset_round(&mut b, true, events);
    }
    // `OnPlayerDied` / `OnPlayerDisabled`: the holder drops it at the body's centre.
    if let Some(h) = b.holder {
        if !w.avatar(h).is_some_and(|a| a.alive) {
            let at = center(w, h);
            drop_ball(w, &mut b, h, at, Vec3::ZERO, events);
        }
    }
    // The trigger throws it (`WeaponModel` fires on a press once `EquipDelay` is over).
    if let Some(h) = b.holder {
        let fire = w.avatars[h as usize].fire_held;
        if fire && !b.fire && b.held >= ticks(EQUIP_DELAY, dt) {
            throw(w, &mut b, h, events);
        } else {
            b.fire = fire;
            b.held += 1;
        }
    }
    // `LOLBallManager.Update`: the round resets `_timeUntilResetRound` after the goal's step.
    let running = matches!(
        w.game.as_ref().map(|g| g.phase),
        Some(Phase::InProgress { .. })
    );
    if !b.can_score && running {
        b.since_score += 1;
        if b.since_score >= ticks(TIME_UNTIL_RESET_ROUND, dt) {
            reset_round(&mut b, false, events);
        }
    }
    step_ball(w, &mut b);
    pick_up(w, &mut b, events);
    s.ball = Some(b);
    goals(w, s, events);
    let b = s.ball.as_mut().expect("put back above");
    if let Some(h) = b.holder {
        hold(w, h, events);
    }
}

/// `ResetRound`: scoring on again, the ball static at the start (`ResetBall`), goals reset (`ResetGoal`).
fn reset_round(b: &mut Ball, start: bool, events: &mut Vec<SimEvent>) {
    b.can_score = true;
    b.active = true;
    b.kinematic = true;
    (b.pos, b.vel) = (START, Vec3::ZERO);
    b.made = [false; 2];
    events.push(SimEvent::BallReset { start });
}

/// What `AddBallToPlayer` takes away while the ball is held: building (`CanChangeState = false`,
/// `PlayerBuildingManager.enabled = false`) and the guns (the hand ball is the held weapon). The sim keeps
/// the hotbar and blocks its triggers instead **(deliberate difference, `docs/port/modes-ball.md`)**.
fn hold(w: &mut World, h: EntityId, events: &mut Vec<SimEvent>) {
    let a = &mut w.avatars[h as usize];
    if a.building.take().is_some() {
        events.push(SimEvent::BuildModeChanged {
            player: h,
            piece: None,
        });
    }
    for s in &mut a.weapons {
        s.cooldown = s.cooldown.max(1.0);
    }
}

/// `LOLBallHandBall.RemoveBallFromHand`: the guns come back as after a weapon switch.
fn unhold(w: &mut World, h: EntityId) {
    let cfg = &w.cfg;
    let a = &mut w.avatars[h as usize];
    let slot = a.slot as usize;
    for (i, s) in a.weapons.iter_mut().enumerate() {
        s.cooldown = if i == slot {
            cfg.kit[s.def].equip_delay
        } else {
            0.0
        };
    }
}

/// `LOLBallManager.DropBall` → `LOLBallFieldBall.DropBall`: the ball at `pos` with the impulse `force`.
fn drop_ball(
    w: &mut World,
    b: &mut Ball,
    h: EntityId,
    pos: Vec3,
    force: Vec3,
    events: &mut Vec<SimEvent>,
) {
    release(b, pos, force);
    unhold(w, h);
    events.push(SimEvent::BallDropped { player: h });
}

/// `LOLBallFieldBall.DropBall` itself.
fn release(b: &mut Ball, pos: Vec3, force: Vec3) {
    if b.holder.is_none() {
        return;
    }
    b.kinematic = false;
    (b.since_dropped, b.since_grounded) = (0, 0);
    (b.pos, b.vel) = (pos, force / MASS);
    b.prev_holder = b.holder.take();
}

/// `LOLBallHandBall.ExecuteAttack`: towards the aim point from the fire origin.
fn throw(w: &mut World, b: &mut Ball, h: EntityId, events: &mut Vec<SimEvent>) {
    let origin = w.avatars[h as usize].muzzle(&w.cfg);
    let aim = w.aim_point(h, RANGE).unwrap_or(origin);
    let dir = (aim - origin).normalize_or_zero();
    let pos = origin + Vec3::Y * UP_OFFSET + dir * FORWARD_OFFSET;
    drop_ball(w, b, h, pos, dir * THROW_FORCE, events);
}

/// One step of the loose ball: `Update` (timers, map bounds, the ground ray of `HandleShadow`), then
/// `FixedUpdate` (`HandleBonusGravity`) and the physics step: gravity, the `Rigidbody`'s drag (PhysX:
/// `v *= 1 - dt * drag`), the move with bounces. **(inferred)**: no friction or spin (`_spinForce` turns
/// the mesh only; `m_DefaultMaxAngularSpeed` 7 caps it).
fn step_ball(w: &World, b: &mut Ball) {
    if !b.active || b.holder.is_some() {
        return;
    }
    let dt = w.cfg.dt;
    b.since_dropped += 1;
    b.since_grounded += 1;
    let (lo, hi) = (w.cfg.map.bounds.min, w.cfg.map.bounds.max);
    let out = b.pos.cmplt(lo).any() || b.pos.cmpgt(hi).any();
    if b.since_dropped >= ticks(BOUNDS_CHECK_GRACE, dt) && out {
        // `ResetBallPosition`: back at the start, still loose.
        (b.pos, b.vel) = (START, Vec3::ZERO);
    }
    // `HandleShadow`: no ground under it reads as grounded (`hitInfo.distance` stays 0, :258-263).
    let grounded = w
        .solid_ray(b.pos, Vec3::NEG_Y, SHADOW_RAY)
        .is_none_or(|d| d <= GROUND_DISTANCE);
    if grounded {
        b.since_grounded = 0;
    }
    if b.kinematic {
        return;
    }
    if b.since_grounded >= ticks(DELAY_FOR_BONUS_GRAVITY, dt) && b.vel.y < 0.0 {
        b.vel.y += BONUS_GRAVITY * dt;
    }
    b.vel.y -= GRAVITY * dt;
    b.vel *= (1.0 - dt * DRAG).max(0.0);
    let n = ((b.vel.length() * dt) / SUBSTEP).ceil().max(1.0);
    for _ in 0..n as u32 {
        b.pos += b.vel * (dt / n);
        collide(w, b);
    }
}

/// Pushes the ball out of the map's solids and the builds (the layers `LOLBall` collides with: `Default`,
/// `Ground` and the build layers; LOLBall_Arena has no other solid colliders) and bounces it off them.
fn collide(w: &World, b: &mut Ball) {
    let (lo, hi) = (b.pos - RADIUS, b.pos + RADIUS);
    let near = |(slo, shi): (Vec3, Vec3)| lo.cmple(shi).all() && hi.cmpge(slo).all();
    let statics = w.cfg.static_solids.near(lo, hi).filter(|s| near(s.aabb()));
    let pieces = w
        .pieces
        .keys()
        .filter_map(|&p| w.piece_shape(p))
        .filter(|s| near(s.aabb))
        .flat_map(|s| s.solids.iter().filter(|p| p.blocks_shots).map(|p| &p.solid));
    for solid in statics.chain(pieces) {
        let Some((n, depth)) = solid.sphere_contact(b.pos, RADIUS) else {
            continue;
        };
        b.pos += n * depth;
        let vn = b.vel.dot(n);
        if vn < 0.0 {
            let bounce = if -vn > BOUNCE_THRESHOLD {
                BOUNCINESS
            } else {
                0.0
            };
            b.vel -= (1.0 + bounce) * vn * n;
        }
    }
}

/// Living players whose body touches any of `boxes` / the sphere (`c`, `r`), in id order.
fn bodies_touching(w: &World, hit: impl Fn(Vec3, f32) -> bool) -> Vec<EntityId> {
    w.avatars
        .iter()
        .filter(|a| a.alive && a.kind == AvatarKind::Human)
        .filter(|a| {
            let (spheres, r) = body_spheres(&w.cfg, a.crouched);
            spheres.iter().any(|&o| hit(a.pos + o, r))
        })
        .map(|a| a.id)
        .collect()
}

/// Keeps the trigger contacts of `kind` and returns the new ones (`OnTriggerEnter`).
fn enter(b: &mut Ball, kind: u8, now: Vec<EntityId>) -> Vec<EntityId> {
    let new = now
        .iter()
        .copied()
        .filter(|&p| !b.touching.contains(&(kind, p)))
        .collect();
    b.touching.retain(|t| t.0 != kind);
    b.touching.extend(now.into_iter().map(|p| (kind, p)));
    new
}

/// `LOLBallFieldBall.OnTriggerEnter` → `PickUpBallRPC` (the first request wins: the lowest id).
fn pick_up(w: &World, b: &mut Ball, events: &mut Vec<SimEvent>) {
    let loose = b.active && b.holder.is_none();
    let now = if loose {
        // The body's spheres against the detection sphere.
        bodies_touching(w, |c, r| c.distance(b.pos) < r + DETECTION_RADIUS)
    } else {
        Vec::new()
    };
    let wait = ticks(DELAY_BEFORE_CAN_PICK_UP, w.cfg.dt);
    for p in enter(b, 0, now) {
        let fresh = b.since_dropped < wait && b.prev_holder == Some(p);
        if b.holder.is_some() || !b.can_score || fresh {
            continue;
        }
        b.kinematic = false;
        b.vel = Vec3::ZERO;
        (b.holder, b.owner) = (Some(p), Some(p));
        (b.held, b.fire) = (0, w.avatars[p as usize].fire_held);
        // `LOLBallGoal.OnBallPickedUp`: a goal on its way is called off.
        b.trying = [None; 2];
        events.push(SimEvent::BallPickedUp { player: p });
    }
}

/// The goal triggers: boxes under `LOLBallGoal[ (1)]/BallColliders` and `/PlayerColliders` (index = the
/// goal's `_goalTeam`: 0 for `LOLBallGoal`, 1 for `LOLBallGoal (1)`).
fn goal_boxes(w: &World, goal: usize, part: &str) -> Vec<Obb> {
    let prefix = if goal == 0 {
        format!("LOLBallGoal/{part}/")
    } else {
        format!("LOLBallGoal (1)/{part}/")
    };
    w.cfg
        .map
        .colliders
        .iter()
        .filter(|c| c.is_trigger && c.path.starts_with(&prefix))
        .map(|c| Obb::new(c.center, c.half_extents, c.rotation))
        .collect()
}

fn goals(w: &mut World, s: &mut State, events: &mut Vec<SimEvent>) {
    let dt = w.cfg.dt;
    for g in 0..2 {
        let b = s.ball.as_mut().expect("LOL Ball");
        // `TryToScore`'s wait, then `GoalMade`.
        if let Some((left, sender)) = b.trying[g] {
            if left > 1 {
                b.trying[g] = Some((left - 1, sender));
            } else {
                b.trying[g] = None;
                goal_made(w, s, g, sender, events);
            }
        }
        let b = s.ball.as_mut().expect("LOL Ball");
        let mut now = Vec::new();
        if b.active && b.holder.is_none() {
            let pos = b.pos;
            let hit = goal_boxes(w, g, "BallColliders")
                .iter()
                .any(|o| o.sphere_contact(pos, RADIUS).is_some());
            if hit {
                now.push(BALL);
            }
        }
        let boxes = goal_boxes(w, g, "PlayerColliders");
        now.extend(bodies_touching(w, |c, r| {
            boxes.iter().any(|o| o.sphere_contact(c, r).is_some())
        }));
        for who in enter(b, 1 + g as u8, now) {
            // `ShouldTriggerGoal`: the ball, or the player who owns it, on the owner's client, `CanScore`.
            let Some(owner) = b.owner else { continue };
            if (who == BALL || who == owner) && b.can_score && b.trying[g].is_none() {
                b.trying[g] = Some((ticks(DELAY_UNTIL_GOAL, dt).max(1), owner));
            }
        }
    }
}

/// `LOLBallGoal.GoalMade` → `GoalMadeRPC`.
fn goal_made(
    w: &mut World,
    s: &mut State,
    goal: usize,
    sender: EntityId,
    events: &mut Vec<SimEvent>,
) {
    let b = s.ball.as_mut().expect("LOL Ball");
    if b.made[goal] {
        return;
    }
    b.made[goal] = true;
    if b.owner != Some(sender) {
        return;
    }
    let team = 1 - goal as u8;
    b.can_score = false;
    // Every held ball drops at its holder, then the ball hides.
    if let Some(h) = b.holder {
        let at = center(w, h);
        release(b, at, Vec3::ZERO);
        unhold(w, h);
    }
    b.active = false;
    b.since_score = 0;
    events.push(SimEvent::GoalScored {
        team,
        scorer: sender,
    });
    add_score(w, s, Some(team), sender, events);
}

fn dog_tags(w: &mut World, s: &mut State, events: &mut Vec<SimEvent>) {
    let deaths: Vec<EntityId> = events
        .iter()
        .filter_map(|e| match e {
            SimEvent::Killed { victim, .. } => Some(*victim),
            _ => None,
        })
        .collect();
    for v in deaths {
        let team = w.game.as_ref().and_then(|g| g.team_of(v));
        let kind = PickupKind::DogTag { dropper: v, team };
        let at = center(w, v);
        if let Some(id) = items::spawn(w, kind, at, Vec3::Y * DOG_TAG_UP_FORCE) {
            s.tags.push((id, v, team));
        }
    }
    let taken: Vec<(EntityId, PickupId)> = events
        .iter()
        .filter_map(|e| match e {
            SimEvent::PickedUp { player, pickup } => Some((*player, *pickup)),
            _ => None,
        })
        .collect();
    for (player, pickup) in taken {
        let Some(i) = s.tags.iter().position(|t| t.0 == pickup) else {
            continue;
        };
        let (_, dropper, team) = s.tags.remove(i);
        let mine = w.game.as_ref().and_then(|g| g.team_of(player));
        let scored = if w.cfg.mode.is_teams {
            mine != team
        } else {
            player != dropper
        };
        events.push(SimEvent::TagCollected { player, scored });
        if scored {
            add_score(w, s, mine.filter(|_| w.cfg.mode.is_teams), player, events);
        }
    }
}

/// `GameScoreManager.AddToTeamScore(team, 1, scorer)` (or `AddToPlayerScore` without teams): nothing once the
/// match is decided; then `CheckForGameOver`.
fn add_score(
    w: &mut World,
    s: &mut State,
    team: Option<u8>,
    scorer: EntityId,
    events: &mut Vec<SimEvent>,
) {
    let (mode, dt, transition) = (
        w.cfg.mode.clone(),
        w.cfg.dt,
        w.cfg.result_transition_duration,
    );
    let Some(g) = w.game.as_mut() else { return };
    if g.decided() {
        return;
    }
    match team {
        Some(t) => {
            g.add_team_score(t, 1);
            let add = if g.team_of(scorer) == Some(t) { 1 } else { -1 };
            match s.objective.iter_mut().find(|o| o.0 == scorer) {
                Some(o) => o.1 += add,
                None => s.objective.push((scorer, add)),
            }
        }
        None => g.add_score(scorer, 1),
    }
    let g = w.game.as_ref().expect("checked above");
    let alive = |p: EntityId| w.avatars[p as usize].alive;
    let in_play: Vec<EntityId> = g
        .players
        .iter()
        .copied()
        .filter(|&p| g.in_play(p, alive(p), &mode))
        .collect();
    let living: Vec<EntityId> = g.players.iter().copied().filter(|&p| alive(p)).collect();
    let g = w.game.as_mut().expect("checked above");
    if let Some(Change::Ended(o)) = g.check(&mode, &in_play, &Roll { alive: &living }, false) {
        g.end(&mode, transition, dt);
        events.push(SimEvent::RoundEnded {
            round: g.round,
            winners: o.winners,
            tie: o.tie,
            timed_out: o.timed_out,
        });
    }
}

/// Where goal `g`'s hoop is (the centre of its `BallColliders`).
pub fn hoop(w: &World, g: usize) -> Option<Vec3> {
    goal_boxes(w, g, "BallColliders").first().map(|o| o.center)
}

/// A scripted LOL Ball player for tests and `--bots` (the original has no LOL Ball bots): runs to the loose
/// ball, carries it to 10 m in front of the rival hoop and throws it at the hoop. `None` outside LOL Ball or
/// when there is nothing to do.
pub fn striker(w: &World, me: EntityId) -> Option<crate::PlayerInput> {
    let b = w.ball.as_ref()?.ball.as_ref()?;
    let a = w.avatar(me).filter(|a| a.alive)?;
    let team = w.game.as_ref()?.team_of(me)?;
    let mut input = crate::PlayerInput {
        player: me,
        yaw: a.yaw,
        pitch: a.pitch,
        ..crate::PlayerInput::default()
    };
    // Goal g is team g's own: attack the other one.
    let target = hoop(w, 1 - team as usize)?;
    let field = Vec3::Z * (START.z - target.z).signum() * 10.0;
    let goal = if b.holder == Some(me) {
        let spot = Vec3::new(target.x, a.pos.y, target.z) + field;
        let flat = Vec3::new(spot.x - a.pos.x, 0.0, spot.z - a.pos.z);
        if flat.length() < 1.5 {
            (input.yaw, input.pitch) = w.look_to(me, target)?;
            input.fire = !a.fire_held && b.held >= ticks(EQUIP_DELAY, w.cfg.dt);
            return Some(input);
        }
        spot
    } else if b.active && b.holder.is_none() && b.can_score {
        b.pos
    } else {
        return None;
    };
    // shortcut: a fixed route for LOLBall_Arena, not a path finder: out of the centre pit (7 m deep) on
    // its lifting pads, sideways off the ledge beside the glass, along the side to the goal's end.
    let holding = b.holder == Some(me);
    let low = a.pos.y < target.y - 15.0 && (holding || goal.y > a.pos.y + 3.0);
    let (side, ahead) = ((a.pos.x - START.x).signum(), -field.z.signum());
    let (dx, dz) = ((a.pos.x - START.x).abs(), (a.pos.z - START.z) * ahead);
    let goal = if low {
        lift_pad(w, a.pos).unwrap_or(goal)
    } else if holding && dz < 5.0 && dx < 22.0 {
        Vec3::new(START.x + side * 25.0, a.pos.y, START.z + ahead * 3.0)
    } else if holding && dz < 31.0 && dx >= 22.0 {
        Vec3::new(START.x + side * 28.0, a.pos.y, START.z + ahead * 33.0)
    } else {
        goal
    };
    (input.yaw, _) = w.look_to(me, goal)?;
    input.move_y = 1.0;
    // Up steps and round walls: when barely moving, jump and sidestep (one way, then the other).
    if a.grounded && Vec3::new(a.vel.x, 0.0, a.vel.z).length() < 1.0 {
        input.jump = true;
        input.move_x = if (w.tick / 60).is_multiple_of(2) {
            1.0
        } else {
            -1.0
        };
    }
    Some(input)
}

/// `BouncePad.OnCollisionEnter` (`BouncePad.cs:35-64`) for every living player touching a pad while not
/// moving up (a landing, as `sim::arena`'s pad: the sim keeps no contact state): an impulse of
/// `dir.normalized * _bounceForce + up * _additionalYForce` on the body; with `_usingNormalDirection` the
/// direction is the contact's, away from the pad.
fn bounce_pads(w: &mut World) {
    let scene = w.cfg.map.scene.rsplit('/').next().unwrap_or("").to_owned();
    for &(_, name, force, up, dir) in PADS.iter().filter(|p| p.0 == scene) {
        let suffix = format!("/{name}");
        let mut solids: Vec<Solid> = w
            .cfg
            .map
            .colliders
            .iter()
            .filter(|c| !c.is_trigger && c.path.ends_with(&suffix))
            .map(|c| Solid::Box(Obb::new(c.center, c.half_extents, c.rotation)))
            .collect();
        let meshes = w
            .cfg
            .map
            .meshes
            .iter()
            .filter(|m| !m.is_trigger && m.path.ends_with(&suffix));
        for m in meshes {
            // Only built near someone.
            let lo = m.vertices.iter().fold(Vec3::MAX, |a, &v| a.min(v)) - 3.0;
            let hi = m.vertices.iter().fold(Vec3::MIN, |a, &v| a.max(v)) + 3.0;
            let near = w
                .avatars
                .iter()
                .any(|a| a.alive && a.pos.cmpge(lo).all() && a.pos.cmple(hi).all());
            if near {
                let v = |i: u32| m.vertices[i as usize];
                let tris = m.triangles.iter().map(|t| t.map(v)).collect();
                solids.push(Solid::Mesh(TriMesh::new(tris)));
            }
        }
        if solids.is_empty() {
            continue;
        }
        let mass = w.cfg.player.body.mass;
        for i in 0..w.avatars.len() {
            let a = &w.avatars[i];
            if !a.alive || a.kind != AvatarKind::Human || a.vel.y > 0.0 {
                continue;
            }
            let (spheres, r) = body_spheres(&w.cfg, a.crouched);
            let contact = solids.iter().find_map(|s| {
                spheres
                    .iter()
                    .find_map(|&o| s.sphere_contact(a.pos + o, r + CONTACT_SLOP))
            });
            let Some((normal, _)) = contact else { continue };
            // Unity's z is mirrored here.
            let d = dir.map_or(normal, |[x, y, z]| Vec3::new(x, y, -z));
            let impulse = d.normalize_or_zero() * force + Vec3::Y * up;
            let a = &mut w.avatars[i];
            a.vel += impulse / mass;
            a.grounded = false;
            a.jump_ticks = 0;
        }
    }
}

/// The nearest pad of the scene that throws straight up.
fn lift_pad(w: &World, from: Vec3) -> Option<Vec3> {
    let scene = w.cfg.map.scene.rsplit('/').next()?;
    PADS.iter()
        .filter(|p| p.0 == scene && p.4 == Some([0.0, 1.0, 0.0]))
        .filter_map(|p| {
            let suffix = format!("/{}", p.1);
            w.cfg
                .map
                .colliders
                .iter()
                .find(|c| c.path.ends_with(&suffix))
        })
        .map(|c| c.center)
        .min_by(|x, y| x.distance(from).total_cmp(&y.distance(from)))
}

/// A scripted DogTags player for tests and `--bots`: walks onto the nearest enemy tag within 20 m. `None`
/// outside DogTags or with no tag near.
pub fn tag_hunter(w: &World, me: EntityId) -> Option<crate::PlayerInput> {
    let s = w.ball.as_ref().filter(|s| s.ball.is_none())?;
    let a = w.avatar(me).filter(|a| a.alive)?;
    let team = w.game.as_ref()?.team_of(me);
    let pickups = &w.items.as_ref()?.pickups;
    let tag = s
        .tags
        .iter()
        .filter(|t| t.2 != team)
        .filter_map(|t| pickups.get(&t.0))
        .map(|p| p.pos)
        .filter(|p| p.distance(a.pos) < 20.0)
        .min_by(|x, y| x.distance(a.pos).total_cmp(&y.distance(a.pos)))?;
    let (yaw, _) = w.look_to(me, tag)?;
    Some(crate::PlayerInput {
        player: me,
        yaw,
        pitch: a.pitch,
        move_y: 1.0,
        jump: a.grounded && Vec3::new(a.vel.x, 0.0, a.vel.z).length() < 1.0,
        ..crate::PlayerInput::default()
    })
}
