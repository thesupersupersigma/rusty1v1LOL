//! What a step reports: everything a client (HUD, effects, audio) or a server (replication) needs.
//! Events are emitted in a fixed order inside a step, so equal inputs give equal event streams.
use glam::Vec3;
use rusty1v1_data::building::BuildingType;
use serde::{Deserialize, Serialize};

use crate::world::{EntityId, PieceId};

/// What a shot or swing hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    Avatar(EntityId),
    Piece(PieceId),
    /// Map geometry (layer `Ground`).
    World,
    /// An explosive prop of the scene (`DestructibleProp`, `HitType.Prop`): its index in `props.ron` (Task 13).
    Prop(u32),
    /// An ability's construct (`IDamageable` that is not a player, build or prop: Sentinel's barrier, Caesar's
    /// soldier, Frosty's snowball; Task 16, `abilities::construct_solids`): its id.
    Construct(u32),
    /// A Shadow Clone decoy (`ShadowCloneController`, `HitType.Barrier`): its id (`abilities::mobility`, Task 16).
    Decoy(u32),
}

/// Why health or armor went down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DamageCause {
    /// A weapon (hotbar slot of the attacker).
    Weapon { slot: u8 },
    /// Landing after a long drop (pierces armor, `docs/map/player.md` §3.4).
    Fall,
    /// Outside the zone (`DamagerType.Storm`: pierces armor, no killer; `ZoneCircle.UpdateDamageTick`).
    Storm,
    /// An explosive prop's blast (`DamagerType.Explosion`; the killer is who set it off, if anyone).
    Explosion,
    /// A downed player's bleed (`"DownedBleed"`, `DamagerType.Bleed`: pierces armor; the downer is the
    /// attacker, `PlayerHealth.SetActualKiller`).
    Bleed,
    /// An ability (an index of `abilities.ron`; `TakeHit` with an ability's id, Task 16).
    Ability { ability: u16 },
}

/// Why a placement was refused (`docs/map/building.md` §4 validity rules).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuildReject {
    /// `ModeInfo.BuildsDisabled`.
    Disabled,
    /// Fewer materials than the piece cost.
    NoMaterials,
    /// Slot farther than the piece's place range, or a wall behind the player.
    OutOfRange,
    /// Same type already in that slot (or the roof/ramp pair rule).
    Occupied,
    /// Within `sizeXY/3` of a `NonBuildable` volume.
    NonBuildable,
    /// Touches neither ground nor another piece.
    Unsupported,
}

/// Why an edit was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EditReject {
    /// Nothing editable under the crosshair within the edit range.
    NoTarget,
    /// Piece built by someone else.
    NotOwner,
    /// Mask not in the piece's edit table.
    InvalidMask,
}

/// Why a piece went away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PieceEnd {
    /// Health reached 0.
    Destroyed,
    /// Lost its connection to the ground (`building.md` §5.1 chain collapse).
    Collapsed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SimEvent {
    /// A player joined and appeared at `pos` (feet).
    Spawned {
        player: EntityId,
        pos: Vec3,
    },
    /// A dead player or dummy came back at `pos` with fresh health/armor.
    Respawned {
        player: EntityId,
        pos: Vec3,
    },
    /// Left the map's boundaries and was put back at `to` (`PlayerBoundaries`).
    LeftBoundaries {
        player: EntityId,
        to: Vec3,
    },
    Jumped {
        player: EntityId,
    },
    /// Touched ground again after falling `drop` metres from where it left the ground.
    Landed {
        player: EntityId,
        drop: f32,
    },
    CrouchChanged {
        player: EntityId,
        crouched: bool,
    },
    /// Spawn/respawn immunity is over.
    ImmunityEnded {
        player: EntityId,
    },
    WeaponSwitched {
        player: EntityId,
        slot: u8,
    },
    /// Trigger pulled: one event per shot (pellets are inside `Hit`s).
    ShotFired {
        player: EntityId,
        slot: u8,
        origin: Vec3,
        dir: Vec3,
    },
    /// One target hit by one shot (pellets on the same target combined, `CombatHelper.CombineHits`).
    Hit {
        shooter: EntityId,
        slot: u8,
        target: Target,
        point: Vec3,
        distance: f32,
        shots: u32,
        headshots: u32,
        damage: i32,
    },
    Damaged {
        victim: EntityId,
        attacker: Option<EntityId>,
        cause: DamageCause,
        health_lost: i32,
        armor_lost: i32,
        health: i32,
        armor: i32,
    },
    Killed {
        victim: EntityId,
        killer: Option<EntityId>,
        cause: DamageCause,
        headshot: bool,
    },
    ReloadStarted {
        player: EntityId,
        slot: u8,
    },
    /// Magazine refilled (gradual reloads: one event per shell).
    Reloaded {
        player: EntityId,
        slot: u8,
        magazine: i32,
    },
    /// Entered (`Some`) or left (`None`) the building state.
    BuildModeChanged {
        player: EntityId,
        piece: Option<BuildingType>,
    },
    PieceBuilt {
        piece: PieceId,
        kind: BuildingType,
        pos: Vec3,
        yaw_deg: f32,
        creator: EntityId,
    },
    BuildRejected {
        player: EntityId,
        kind: BuildingType,
        reason: BuildReject,
    },
    PieceDamaged {
        piece: PieceId,
        attacker: EntityId,
        damage: i32,
        health: i32,
    },
    /// A door swung (`DoorOption.Interact`), by `player`; `angle_deg` 0 is closed.
    DoorToggled {
        piece: PieceId,
        player: EntityId,
        angle_deg: f32,
    },
    PieceEdited {
        piece: PieceId,
        mask: u32,
        option: u8,
    },
    EditRejected {
        player: EntityId,
        reason: EditReject,
    },
    PieceRemoved {
        piece: PieceId,
        why: PieceEnd,
    },
    /// Match flow ([`crate::game`]): fewer players than the mode needs; nobody can act.
    WaitingForPlayers,
    /// A match was set up (builds cleared, players back at their spawns with fresh health, armor,
    /// weapons and materials) and starts in `ticks` (`Starting`).
    RoundCountdown {
        round: u32,
        ticks: u32,
    },
    /// `StartGame`: players can act.
    RoundStarted {
        round: u32,
    },
    /// `EndGame`: the players still in play won; a tie names everyone in the room.
    RoundEnded {
        round: u32,
        winners: Vec<EntityId>,
        tie: bool,
        timed_out: bool,
    },
    /// The result screen: nobody can act; "Play again" leaves the room for matchmaking (the
    /// client's, `docs/port/ui.md` §2).
    ResultScreen {
        round: u32,
    },
    /// Task 12 (`items.rs`): a player took a pickup (`Pickupable.PickUpRemote`).
    PickedUp {
        player: EntityId,
        pickup: crate::items::PickupId,
    },
    /// A player dropped the held weapon (`DropWeaponRemote`).
    Dropped {
        player: EntityId,
        pickup: crate::items::PickupId,
    },
    /// Supply crate `index` (of `MapLayout::loot.crates`) opened (`OpenCrateRemote`).
    CrateOpened {
        index: u32,
    },
    /// Zombies (`zombies.rs`): `ZombiesModeManager.CallNextWaveRemote`: wave `wave` (from 0) starts after
    /// the break; `wave` = the wave count means the last one was cleared (the win).
    ZombieWave {
        wave: u32,
    },
    /// Battle Royale (`br.rs`): a player's drop changed (`DiveStateChanged` / `GlideStateChanged`).
    DiveChanged {
        player: EntityId,
        dive: crate::player::Dive,
    },
    /// `WaitingPlatform` dissolved (its colliders went off, `GameStarted` + 0.5 s).
    PlatformDissolved,
    /// A consumable's channel or the railgun's charge started (`StartChannelling`) on `slot`.
    ChannelStarted {
        player: EntityId,
        slot: u8,
    },
    /// It ended: `used` (it healed, the railgun fired) or cancelled (`StopChannelling`).
    ChannelEnded {
        player: EntityId,
        slot: u8,
        used: bool,
    },
    /// A restorative healed `player` (`TakeRestorativeHit`): what it gained.
    Healed {
        player: EntityId,
        health: i32,
        armor: i32,
    },
    /// LOL Ball (`ball.rs`): `player` took the field ball (`LOLBallManager.BallPickedUp`).
    BallPickedUp {
        player: EntityId,
    },
    /// The ball left `player`'s hands: thrown, or dropped where they died or left (`BallDropped`).
    BallDropped {
        player: EntityId,
    },
    /// A goal: `team` scored, through the ball's owner `scorer` (`TeamScored`).
    GoalScored {
        team: u8,
        scorer: EntityId,
    },
    /// The ball is back at the centre (`RoundReset`); `start`: the match just started.
    BallReset {
        start: bool,
    },
    /// DogTags: `player` took a dog tag; `scored` when it was an enemy's (+1), else an allied one saved.
    TagCollected {
        player: EntityId,
        scored: bool,
    },
    /// Task 13 (`projectile.rs`). A projectile left `player`'s weapon in `slot`.
    ProjectileFired {
        player: EntityId,
        slot: u8,
        projectile: u32,
    },
    /// A projectile ended: it hit something at `pos`, or its lifetime ran out (`None`).
    ProjectileGone {
        projectile: u32,
        pos: Option<Vec3>,
    },
    /// An explosion (`ExplosionSpawner.SpawnExplosion`) at `pos`; `visible` unless its VFX is `Invisible`.
    Exploded {
        pos: Vec3,
        radius: f32,
        source: Option<EntityId>,
        visible: bool,
    },
    /// An explosive prop lost its last health and explodes `ticks` later (`ExplosiveProp.PrimeExplosion`).
    PropPrimed {
        prop: u32,
        by: Option<EntityId>,
        ticks: u32,
    },
    /// Battle Royale teams (`br.rs`): `victim` was knocked down instead of dying (`PlayerHealth.PlayerDown`),
    /// by `attacker` (`DownerId`).
    Downed {
        victim: EntityId,
        attacker: Option<EntityId>,
    },
    /// A teammate started (`Some`) or stopped (`None`) reviving `player` (`PlayerRevive.ChannelRevive`).
    Reviving {
        player: EntityId,
        reviver: Option<EntityId>,
    },
    /// `player` is up again (`PlayerHealth.Revive`), revived by `reviver`.
    Revived {
        player: EntityId,
        reviver: EntityId,
    },
    /// Abilities (Task 16, `abilities`): what `player`'s champion did.
    Ability {
        player: EntityId,
        what: crate::abilities::AbilityEvent,
    },
    /// The trigger was pulled on an empty magazine with no ammo left to reload
    /// (`WeaponsController.TryFireWeapon` → `PlayEmptyClipEffects`; Task 20).
    DryFire {
        player: EntityId,
        slot: u8,
    },
}
