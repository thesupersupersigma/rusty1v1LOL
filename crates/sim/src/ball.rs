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

use crate::collide::Obb;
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

/// A match starts (a fresh arena: `GameManager.StartGame`): the ball back at rest in the centre, no tags.
pub fn on_start(w: &mut World, _events: &mut Vec<SimEvent>) {
    w.ball = init(w);
}

pub fn after_step(w: &mut World, events: &mut Vec<SimEvent>) {
    let Some(mut s) = w.ball.take() else { return };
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
    let statics = w.cfg.static_solids.iter().filter(|s| near(s.aabb()));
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
