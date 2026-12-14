//! Pickups and supply crates, and the inventory they feed (Task 12, Part B; `docs/map/modes.md` §6,
//! `docs/map/combat.md` §3.2). Shared by Battle Royale, DogTags, WeaponTest and the tutorials.
//!
//! * A pickup (`Pickupable`) is a weapon drop, weapon ammo, building materials, a power cube, a dog tag or a
//!   health or armor pack.
//!   It is tossed with an impulse, falls under gravity and comes to rest on whatever is under it
//!   (**inferred**: the original's `Rigidbody` and `LazyNetworkPhysicsBody` are not ported, only where the
//!   pickup ends up). After `_pickupDelay` a living player takes it: by touch within its radius (ammo,
//!   materials, power cubes, tags), or a weapon with the interact key within its radius
//!   (`WeaponPickup`, `_pickUpOnTouch` 0).
//! * A weapon goes into an empty slot (`MaxWeaponSlots`), stacks onto the same consumable, or replaces the
//!   held weapon, which is dropped (`WeaponsController.PickUpWeapon`). **Deliberate difference**: the hotbar
//!   has no empty slots in between: dropping a weapon closes its gap.
//! * Supply crates (`SupplyCrate`) open after a living player stays within their open range for
//!   `_timeToOpen`; their drops (`GenerateCrateDrops`) appear `_timeUntilCrateDropsSpawn` later on a ring.
//! * At the match start the scene's weapon pickups get their weapon (`WeaponPickupRandomizer`), on death
//!   a player drops what the mode says (`WeaponsController.OnDeath`).
//!
//! The rolls use the world's seeded generator, so the server and the clients agree; they cannot repeat the
//! original's `UnityEngine.Random` draws.
use glam::Vec3;
use rusty1v1_data::combat::AttackType;
use rusty1v1_data::map::{CrateDef, WeaponPool};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::combat::WeaponState;
use crate::event::SimEvent;
use crate::input::PlayerInput;
use crate::rng::Rng;
use crate::world::{ticks, EntityId, Hasher, World};

pub type PickupId = u32;

/// `Pickupable._pickupDelay` of the prefabs (`EXP/GameObject/*Pickupable.prefab`).
pub const PICKUP_DELAY: f32 = 0.5;
/// Detection sphere radius: 2 m, weapons 3 m (prefabs).
pub const TOUCH_RADIUS: f32 = 2.0;
pub const WEAPON_RADIUS: f32 = 3.0;
/// `DogTagPickupable.prefab`: a 1 m detection sphere (centred 0.5 m up: the distance is measured from there).
pub const TAG_RADIUS: f32 = 1.0;
pub const TAG_CENTRE: f32 = 0.5;
/// `AmmoPickupable`: +15 % of every weapon's `MaxAmmoCapacity` (`AddPercentageAmmoToAllWeapons`).
pub const AMMO_PERCENT: f32 = 15.0;
/// `BuildingAmmoPickupable`: 100 materials (crates set their own amount).
pub const MATERIALS: i32 = 100;
/// `WeaponsController.OnDeath`: drops thrown `dir * 4 + up * 3` on a ring.
pub const DEATH_DROP_OUT: f32 = 4.0;
pub const DEATH_DROP_UP: f32 = 3.0;
/// The player's body height for the tags' touch (inferred: the standing capsule, 1.8 m).
const BODY_HEIGHT: f32 = 1.8;
/// Gravity on tossed pickups (Unity's default, `ProjectSettings/DynamicsManager.asset`).
pub const GRAVITY: f32 = 9.81;
/// A pickup rests this far above what it landed on (inferred: the prefab's collider half height).
pub const REST_HEIGHT: f32 = 0.1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PickupKind {
    /// `WeaponDrop`: a weapon of `Config::kit`, with what was left in it.
    Weapon {
        def: usize,
        level: i32,
        magazine: i32,
        reserve: i32,
    },
    /// `WeaponAmmo`.
    Ammo,
    /// `BuildingAmmo`.
    Materials(i32),
    /// `WeaponLevelBooster` (power cube): +1 weapon level, +5 ultimate charge.
    PowerCube,
    /// `DogTag` dropped by `dropper` (of `team`, team modes).
    DogTag { dropper: EntityId, team: Option<u8> },
    /// `RestorativePickup` (LOL Ball's health and armor packs): percentages of the max health and armor.
    Restorative { health: f32, armor: f32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pickup {
    pub kind: PickupKind,
    pub pos: Vec3,
    pub vel: Vec3,
    pub resting: bool,
    /// The world tick from which it can be taken (`_pickupDelay`).
    pub ready_at: u64,
    pub on_touch: bool,
    pub radius: f32,
}

/// A supply crate's state; its settings are `MapLayout::loot.crates[i]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum CrateState {
    Closed,
    /// `Channelling.StartChannelling(OpenBox)`: `by` stands in range, `ticks` left.
    Opening {
        by: EntityId,
        ticks: u32,
    },
    /// Opened: drops appear when `drops` reaches 0, the crate goes after `gone` more.
    Opened {
        drops: u32,
        gone: u32,
    },
    Gone,
}

/// Every pickup and crate of the match.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Items {
    pub pickups: BTreeMap<PickupId, Pickup>,
    pub next: PickupId,
    pub crates: Vec<CrateState>,
}

impl Items {
    pub fn hash_into(&self, h: &mut Hasher) {
        h.u64(self.next as u64);
        for (id, p) in &self.pickups {
            h.u64(*id as u64);
            h.vec3(p.pos);
            h.vec3(p.vel);
            h.bool(p.resting);
            h.u64(p.ready_at);
            match &p.kind {
                PickupKind::Weapon {
                    def,
                    level,
                    magazine,
                    reserve,
                } => {
                    h.u64(*def as u64);
                    h.u64(*level as u64);
                    h.u64(*magazine as u64);
                    h.u64(*reserve as u64);
                }
                PickupKind::Ammo => h.u64(1),
                PickupKind::Materials(n) => h.u64(2 + *n as u64),
                PickupKind::PowerCube => h.u64(3),
                PickupKind::DogTag { dropper, team } => {
                    h.u64(*dropper as u64);
                    h.u64(team.map_or(99, u64::from));
                }
                PickupKind::Restorative { health, armor } => {
                    h.u64(4);
                    h.u64(health.to_bits().into());
                    h.u64(armor.to_bits().into());
                }
            }
        }
        for c in &self.crates {
            match *c {
                CrateState::Closed => h.u64(0),
                CrateState::Opening { by, ticks } => {
                    h.u64(by as u64);
                    h.u64(ticks as u64);
                }
                CrateState::Opened { drops, gone } => {
                    h.u64(drops as u64);
                    h.u64(gone as u64);
                }
                CrateState::Gone => h.u64(9),
            }
        }
    }
}

/// Whether a match keeps items: the map has loot or pickup spawners, or the mode drops things on death or
/// has tags.
pub fn applies(w: &World) -> bool {
    let m = &w.cfg.mode;
    w.cfg.map.loot.is_some()
        || !w.cfg.map.pickup_spawners.is_empty()
        || m.do_weapons_drop_on_death
        || m.do_ammo_and_materials_drop_on_death
        || m.game_mode_type == rusty1v1_data::modes::GameModeType::DogTags
}

/// Every weapon the map's loot can give (pools, placed weapons, crates), without the `lol.1v1.weapons.`
/// prefix, sorted: the world adds them to its kit after the starting weapons.
pub fn loot_weapons(map: &rusty1v1_data::map::MapLayout) -> Vec<String> {
    let Some(l) = &map.loot else {
        return Vec::new();
    };
    let pools = |p: &[WeaponPool]| -> Vec<String> {
        p.iter().flat_map(|x| x.weapons.iter().cloned()).collect()
    };
    let mut ids: Vec<String> = pools(&l.weapon_pools)
        .into_iter()
        .chain(l.weapon_pickups.iter().filter_map(|w| w.weapon.clone()))
        .chain(l.crates.iter().flat_map(|c| {
            pools(&c.weapon_pool)
                .into_iter()
                .chain(c.restoratives.iter().cloned())
        }))
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// WeaponTest's floor (`WeaponTestOffline`) with the weapons its own rows lack. The original's mode plays with the
/// player's loadout (`ModeInfo._usesLoadout`), where the railgun and the Tesla Cannon come from; loadouts are off here
/// (brainstorm 1.16), so they lie in the next two columns of the flamethrower's row **(inferred place)**.
pub fn stock(map: &mut rusty1v1_data::map::MapLayout) {
    if !map.scene.ends_with("/WeaponTestOffline") {
        return;
    }
    let Some(loot) = &mut map.loot else { return };
    let flame =
        |p: &&rusty1v1_data::map::WeaponPickupDef| p.weapon.as_deref() == Some("flamethrower");
    let Some(row) = loot.weapon_pickups.iter().find(flame).cloned() else {
        return;
    };
    for (k, id) in ["railgun", "teslacannon"].into_iter().enumerate() {
        loot.weapon_pickups
            .push(rusty1v1_data::map::WeaponPickupDef {
                path: format!("Weapons/{id}"),
                position: row.position + Vec3::X * (8.0 * (k + 1) as f32),
                weapon: Some(id.to_owned()),
                ..row.clone()
            });
    }
}

/// The kit index of weapon `id` (with or without the `lol.1v1.weapons.` prefix).
pub fn kit_index(w: &World, id: &str) -> Option<usize> {
    let short = |s: &str| s.trim_start_matches("lol.1v1.weapons.").to_owned();
    let want = short(id);
    w.cfg.kit.iter().position(|d| short(&d.id) == want)
}

/// `WeaponPickupRandomizer.GetRandomWeaponPool` / `SupplyCrate.GetRandomWeaponPool`: a 0-100 roll over the
/// cumulative drop rates (the first pool when it overshoots), then a weapon of it.
pub fn roll_pool<'a>(pools: &'a [WeaponPool], rng: &mut Rng) -> Option<&'a str> {
    let first = pools.first()?;
    let roll = rng.next_f32() * 100.0;
    let mut acc = 0.0;
    let pool = pools
        .iter()
        .find(|p| {
            acc += p.drop_rate;
            roll <= acc
        })
        .unwrap_or(first);
    (!pool.weapons.is_empty()).then(|| pool.weapons[rng.index(pool.weapons.len())].as_str())
}

/// A pickup thrown from `pos` with `vel`; it can be taken after [`PICKUP_DELAY`].
pub fn spawn(w: &mut World, kind: PickupKind, pos: Vec3, vel: Vec3) -> Option<PickupId> {
    let ready_at = w.tick + u64::from(ticks(PICKUP_DELAY, w.cfg.dt));
    let on_touch = !matches!(kind, PickupKind::Weapon { .. });
    let radius = match kind {
        PickupKind::Weapon { .. } => WEAPON_RADIUS,
        PickupKind::DogTag { .. } => TAG_RADIUS,
        _ => TOUCH_RADIUS,
    };
    let items = w.items.as_mut()?;
    let id = items.next;
    items.next += 1;
    items.pickups.insert(
        id,
        Pickup {
            kind,
            pos,
            vel,
            resting: vel == Vec3::ZERO,
            ready_at,
            on_touch,
            radius,
        },
    );
    Some(id)
}

/// A weapon pickup of kit weapon `def`, full (`WeaponModel.Initialize` with the mode's ammo).
pub fn weapon_drop(w: &World, def: usize) -> PickupKind {
    let d = &w.cfg.kit[def];
    let s = WeaponState::new(
        def,
        d,
        w.cfg.mode.is_weapon_ammo_unlimited,
        w.cfg.mode.starting_weapon_ammo_percentage,
    );
    PickupKind::Weapon {
        def,
        level: 1,
        magazine: s.magazine,
        reserve: s.reserve,
    }
}

/// `GameManager.StartGame` → `WeaponPickupRandomizer.AddWeaponPickupSettingsToRoomProperties`: the
/// scene's weapons (a rolled one each, or the placed one; none with `UsesLoadout`), every crate closed.
pub fn on_start(w: &mut World) {
    if !applies(w) {
        return;
    }
    w.items = Some(Items::default());
    let Some(loot) = w.cfg.map.loot.clone() else {
        return;
    };
    if let Some(items) = &mut w.items {
        items.crates = vec![CrateState::Closed; loot.crates.len()];
    }
    if w.cfg.uses_loadout {
        return;
    }
    for p in &loot.weapon_pickups {
        let id = match &p.weapon {
            Some(id) => Some(id.clone()),
            None => roll_pool(&loot.weapon_pools, &mut w.rng).map(str::to_owned),
        };
        let Some(def) = id.and_then(|id| kit_index(w, &id)) else {
            continue;
        };
        let kind = weapon_drop(w, def);
        if let Some(id) = spawn(w, kind, p.position, Vec3::ZERO) {
            if let Some(x) = w.items.as_mut().and_then(|i| i.pickups.get_mut(&id)) {
                (x.on_touch, x.radius, x.ready_at) = (p.pick_up_on_touch, p.radius, 0);
            }
        }
    }
}

/// Puts kit weapon `def` into `player`'s hotbar: a consumable onto its stack (up to `MaxAmmoCapacity`),
/// else an empty slot, else in place of the held weapon (not the pickaxe), which is returned to be dropped
/// (`WeaponsController.PickUpWeapon`). `false`: nothing taken.
pub fn give(
    w: &mut World,
    player: EntityId,
    def: usize,
    magazine: i32,
    reserve: i32,
) -> (bool, Option<WeaponState>) {
    let (cfg, a) = (&w.cfg, &mut w.avatars[player as usize]);
    let d = &cfg.kit[def];
    if d.is_consumable {
        if let Some(s) = a.weapons.iter_mut().find(|s| s.def == def) {
            let cap = crate::combat::level(d).ammo.max_ammo_capacity;
            if s.magazine >= cap {
                return (false, None);
            }
            s.magazine = (s.magazine + magazine).min(cap);
            return (true, None);
        }
    }
    let state = WeaponState {
        magazine,
        reserve,
        ..WeaponState::new(def, d, true, 100.0)
    };
    if a.weapons.len() < cfg.mode.max_weapon_slots.max(1) as usize {
        a.weapons.push(state);
        return (true, None);
    }
    let held = usize::from(a.slot);
    let melee = a
        .weapons
        .get(held)
        .is_none_or(|s| cfg.kit[s.def].attack_type == AttackType::Melee);
    if melee {
        return (false, None);
    }
    let old = std::mem::replace(&mut a.weapons[held], state);
    (true, Some(old))
}

/// One step of the items: thrown pickups fall and land, players take pickups, the drop key, crates.
/// `cmd`: this step's command of each avatar (after `CanPlayersAct`).
pub fn step(w: &mut World, cmd: &[Option<PlayerInput>], events: &mut Vec<SimEvent>) {
    if w.items.is_none() {
        return;
    }
    fall(w);
    let acting = w.game.as_ref().is_none_or(|g| g.can_act(&w.cfg.mode));
    for i in cmd.iter().flatten() {
        let alive = w.avatar(i.player).is_some_and(|a| a.alive);
        if !alive || !acting {
            continue;
        }
        if i.interact {
            take_weapon(w, i.player, events);
        }
        if i.drop_weapon {
            drop_held(w, i.player, events);
        }
    }
    touch(w, events);
    crates(w, events);
}

/// Tossed pickups: gravity, then they rest on the first solid under them.
fn fall(w: &mut World) {
    let dt = w.cfg.dt;
    let moving: Vec<(PickupId, Vec3, Vec3)> = w
        .items
        .as_ref()
        .map(|i| {
            i.pickups
                .iter()
                .filter(|(_, p)| !p.resting)
                .map(|(&id, p)| (id, p.pos, p.vel))
                .collect()
        })
        .unwrap_or_default();
    for (id, pos, vel) in moving {
        let vel = vel - Vec3::Y * GRAVITY * dt;
        let next = pos + vel * dt;
        let floor = w.cfg.map.bounds.min.y;
        // What is under the pickup along this step (and a little above, so a fast fall does not tunnel).
        let down = w
            .solid_ray(
                Vec3::new(next.x, pos.y.max(next.y) + 0.5, next.z),
                Vec3::NEG_Y,
                0.5 + (pos.y - next.y).max(0.0) + REST_HEIGHT,
            )
            .map(|t| pos.y.max(next.y) + 0.5 - t);
        let p = w
            .items
            .as_mut()
            .and_then(|i| i.pickups.get_mut(&id))
            .expect("listed above");
        match down {
            Some(ground) if vel.y <= 0.0 => {
                p.pos = Vec3::new(next.x, ground + REST_HEIGHT, next.z);
                (p.vel, p.resting) = (Vec3::ZERO, true);
            }
            _ if next.y < floor => {
                p.pos = Vec3::new(next.x, floor + REST_HEIGHT, next.z);
                (p.vel, p.resting) = (Vec3::ZERO, true);
            }
            _ => (p.pos, p.vel) = (next, vel),
        }
    }
}

/// The nearest ready pickup within reach of `player`'s feet, of the kinds `want` accepts.
fn nearest(w: &World, player: EntityId, want: impl Fn(&Pickup) -> bool) -> Option<PickupId> {
    let a = w.avatar(player)?;
    let items = w.items.as_ref()?;
    items
        .pickups
        .iter()
        .filter(|(_, p)| p.ready_at <= w.tick && want(p))
        .map(|(&id, p)| {
            // A tag's sphere sits 0.5 m up; the player's body reaches from the feet to the head.
            let centre = match p.kind {
                PickupKind::DogTag { .. } => p.pos + Vec3::Y * TAG_CENTRE,
                _ => p.pos,
            };
            let lo = a.pos;
            let hi = a.pos + Vec3::Y * BODY_HEIGHT;
            let nearest = Vec3::new(lo.x, centre.y.clamp(lo.y, hi.y), lo.z);
            let d = match p.kind {
                PickupKind::DogTag { .. } => nearest.distance(centre),
                _ => p.pos.distance(a.pos),
            };
            (id, d)
        })
        .filter(|&(id, d)| d <= items.pickups[&id].radius)
        .min_by(|x, y| x.1.total_cmp(&y.1))
        .map(|x| x.0)
}

/// The interact key on a weapon (`WeaponPickup.OnInteract` → `PickUpRemote`).
fn take_weapon(w: &mut World, player: EntityId, events: &mut Vec<SimEvent>) {
    let Some(id) = nearest(w, player, |p| !p.on_touch) else {
        return;
    };
    let kind = w.items.as_ref().expect("checked").pickups[&id].kind.clone();
    let PickupKind::Weapon {
        def,
        magazine,
        reserve,
        ..
    } = kind
    else {
        return;
    };
    let (taken, old) = give(w, player, def, magazine, reserve);
    if !taken {
        return;
    }
    w.items.as_mut().expect("checked").pickups.remove(&id);
    events.push(SimEvent::PickedUp { player, pickup: id });
    if let Some(old) = old {
        let pos = w.avatars[player as usize].pos + Vec3::Y;
        spawn(
            w,
            PickupKind::Weapon {
                def: old.def,
                level: old.level,
                magazine: old.magazine,
                reserve: old.reserve,
            },
            pos,
            Vec3::Y * DEATH_DROP_UP,
        );
    }
}

/// The drop key (`DropWeaponRemote`): only with `CanDropWeapons`, not the pickaxe.
fn drop_held(w: &mut World, player: EntityId, events: &mut Vec<SimEvent>) {
    if !w.cfg.mode.can_drop_weapons {
        return;
    }
    let (cfg, a) = (&w.cfg, &mut w.avatars[player as usize]);
    let held = usize::from(a.slot);
    let droppable = a
        .weapons
        .get(held)
        .is_some_and(|s| cfg.kit[s.def].attack_type != AttackType::Melee);
    if !droppable || a.building.is_some() {
        return;
    }
    let s = a.weapons.remove(held);
    a.slot = a.slot.min(a.weapons.len().saturating_sub(1) as u8);
    let (pos, fwd) = (a.pos + Vec3::Y, {
        let (sin, cos) = crate::math::sin_cos(a.yaw);
        Vec3::new(-sin, 0.0, -cos)
    });
    let kind = PickupKind::Weapon {
        def: s.def,
        level: s.level,
        magazine: s.magazine,
        reserve: s.reserve,
    };
    if let Some(pickup) = spawn(w, kind, pos, fwd * DEATH_DROP_OUT + Vec3::Y * DEATH_DROP_UP) {
        events.push(SimEvent::Dropped { player, pickup });
    }
}

/// Pick-up-on-touch pickups (`Pickupable.OnTriggerEnter`): what each does (`Pickupable.PickUp`).
fn touch(w: &mut World, events: &mut Vec<SimEvent>) {
    for player in 0..w.avatars.len() as EntityId {
        // `Pickupable.CanPickUp`: not while downed (`br.rs`).
        let a = &w.avatars[player as usize];
        if !a.alive || a.downed.is_some() {
            continue;
        }
        while let Some(id) = nearest(w, player, |p| p.on_touch) {
            let kind = w.items.as_ref().expect("checked").pickups[&id].kind.clone();
            if !use_touch(w, player, &kind) {
                break;
            }
            w.items.as_mut().expect("checked").pickups.remove(&id);
            events.push(SimEvent::PickedUp { player, pickup: id });
        }
    }
}

/// A touched pickup's effect; `false` when it does nothing for this player and stays.
fn use_touch(w: &mut World, player: EntityId, kind: &PickupKind) -> bool {
    let (cfg, a) = (&w.cfg, &mut w.avatars[player as usize]);
    match kind {
        PickupKind::Ammo => {
            // `AddPercentageAmmoToAllWeapons`, only if a weapon misses some.
            let mut any = false;
            for s in &mut a.weapons {
                let d = &cfg.kit[s.def];
                let cap = crate::combat::level(d).ammo.max_ammo_capacity;
                if !d.uses_ammo || d.is_consumable || s.magazine + s.reserve >= cap {
                    continue;
                }
                let add = (cap as f32 * AMMO_PERCENT / 100.0).ceil() as i32;
                s.reserve = (s.reserve + add).min(cap - s.magazine);
                any = true;
            }
            any
        }
        PickupKind::Materials(n) => {
            a.materials += n;
            true
        }
        PickupKind::PowerCube => {
            for s in &mut a.weapons {
                if cfg.kit[s.def].levels.len() > 1 {
                    s.level += 1;
                }
            }
            true
        }
        // Dog tags score in their mode's own code (`ball.rs`); the core only removes them.
        PickupKind::DogTag { .. } => true,
        // `RestorativePickup.OnPickUpEffect` (`DEC/RestorativePickup.cs:35-58`): each part only below its
        // max, `RoundToInt(max * percent / 100)`, `HealPlayer` clamps; taken only if a part applied.
        PickupKind::Restorative { health, armor } => {
            let add = |max: i32, pct: f32| {
                (max as f32 * (pct.clamp(0.0, 100.0) / 100.0)).round_ties_even() as i32
            };
            let mut used = false;
            if *health > 0.0 && a.health < a.max_health {
                a.health = (a.health + add(a.max_health, *health)).min(a.max_health);
                used = true;
            }
            if *armor > 0.0 && a.armor < a.max_armor {
                a.armor = (a.armor + add(a.max_armor, *armor)).min(a.max_armor);
                used = true;
            }
            used
        }
        PickupKind::Weapon { .. } => false,
    }
}

/// Supply crates: open while a living player stays in range, drops after the delay, gone after that.
fn crates(w: &mut World, events: &mut Vec<SimEvent>) {
    let n = w.cfg.map.loot.as_ref().map_or(0, |l| l.crates.len());
    let dt = w.cfg.dt;
    for i in 0..n {
        // By index, not a copy of the list: a crate's loot lists are cloned only when it drops them.
        let def = &w.cfg.map.loot.as_ref().expect("counted above").crates[i];
        let state = w.items.as_ref().and_then(|x| x.crates.get(i).copied());
        let Some(state) = state else { continue };
        let in_range = |w: &World, p: EntityId| {
            w.avatar(p)
                .is_some_and(|a| a.alive && a.pos.distance(def.position) <= def.open_radius)
        };
        let next = match state {
            CrateState::Closed => (0..w.avatars.len() as EntityId)
                .find(|&p| in_range(w, p))
                .map(|by| CrateState::Opening {
                    by,
                    ticks: ticks(def.time_to_open, dt),
                })
                .unwrap_or(state),
            CrateState::Opening { by, .. } if !in_range(w, by) => CrateState::Closed,
            CrateState::Opening { ticks: t, .. } if t <= 1 => {
                events.push(SimEvent::CrateOpened { index: i as u32 });
                CrateState::Opened {
                    drops: ticks(def.time_until_drops, dt),
                    gone: ticks(def.delay_despawn, dt),
                }
            }
            CrateState::Opening { by, ticks: t } => CrateState::Opening { by, ticks: t - 1 },
            CrateState::Opened { drops: 1, gone } => {
                crate_drops(w, &def.clone());
                CrateState::Opened { drops: 0, gone }
            }
            CrateState::Opened { drops: 0, gone } if gone <= 1 => CrateState::Gone,
            CrateState::Opened { drops: 0, gone } => CrateState::Opened {
                drops: 0,
                gone: gone - 1,
            },
            CrateState::Opened { drops, gone } => CrateState::Opened {
                drops: drops - 1,
                gone,
            },
            CrateState::Gone => state,
        };
        if let Some(c) = w.items.as_mut().and_then(|x| x.crates.get_mut(i)) {
            *c = next;
        }
    }
}

/// `SupplyCrate.GenerateCrateDrops` + `CreateItemDrops`: weapons, restoratives, ammo, materials and power
/// cubes, thrown on a ring from 0.75 m above the crate (`GetDropForce`).
fn crate_drops(w: &mut World, def: &CrateDef) {
    let mut drops: Vec<PickupKind> = Vec::new();
    let between =
        |rng: &mut Rng, [lo, hi]: [i32; 2]| lo + rng.index((hi - lo + 1).max(1) as usize) as i32;
    let chance = |rng: &mut Rng, pct: f32| rng.next_f32() * 100.0 < pct;
    let n = between(&mut w.rng, def.weapons);
    for _ in 0..n {
        if w.cfg.uses_loadout && !w.cfg.mode.do_weapons_drop_from_boxes {
            break;
        }
        if let Some(def) = roll_pool(&def.weapon_pool, &mut w.rng)
            .map(str::to_owned)
            .and_then(|id| kit_index(w, &id))
        {
            drops.push(weapon_drop(w, def));
        }
    }
    let n = between(&mut w.rng, def.restorative_count);
    for _ in 0..n {
        if def.restoratives.is_empty() {
            break;
        }
        let id = def.restoratives[w.rng.index(def.restoratives.len())].clone();
        if let Some(k) = kit_index(w, &id) {
            drops.push(weapon_drop(w, k));
        }
    }
    if chance(&mut w.rng, def.ammo_chance) {
        let n = between(&mut w.rng, def.ammo_count);
        drops.extend((0..n).map(|_| PickupKind::Ammo));
    }
    if chance(&mut w.rng, def.materials_chance) {
        let n = between(&mut w.rng, def.materials_count);
        drops.extend((0..n).map(|_| PickupKind::Materials(def.materials_amount)));
    }
    // `DoPowerCoresDrop` (the Showdown family).
    if w.cfg.mode.do_power_cores_drop && chance(&mut w.rng, def.power_cube_chance) {
        let n = between(&mut w.rng, def.power_cube_count);
        drops.extend((0..n).map(|_| PickupKind::PowerCube));
    }
    let at = def.position + Vec3::Y * 0.75;
    let total = drops.len().max(1) as f32;
    for (i, kind) in drops.into_iter().enumerate() {
        let a = i as f32 * std::f32::consts::TAU / total;
        // Unity's (cos, 0, sin) ring; z mirrored into this port's space.
        let (sin, cos) = crate::math::sin_cos(a);
        let dir = Vec3::new(cos, 0.0, -sin);
        spawn(
            w,
            kind,
            at,
            dir * def.drop_force.z + Vec3::Y * def.drop_force.y,
        );
    }
}

/// `WeaponsController.OnDeath` with `DoWeaponsDropOnDeath` / `DoAmmoAndMaterialsDropOnDeath`: every
/// droppable weapon on a ring, one ammo pickup and one holding the player's materials.
pub fn on_death(w: &mut World, victim: EntityId) {
    if w.items.is_none() {
        return;
    }
    let m = w.cfg.mode.clone();
    let a = w.avatars[victim as usize].clone();
    let mut drops = Vec::new();
    if m.do_weapons_drop_on_death {
        for s in &a.weapons {
            if w.cfg.kit[s.def].attack_type != AttackType::Melee {
                drops.push(PickupKind::Weapon {
                    def: s.def,
                    level: s.level,
                    magazine: s.magazine,
                    reserve: s.reserve,
                });
            }
        }
    }
    if m.do_ammo_and_materials_drop_on_death {
        drops.push(PickupKind::Ammo);
        if a.materials > 0 && !m.is_building_ammo_unlimited {
            drops.push(PickupKind::Materials(a.materials));
        }
    }
    let total = drops.len().max(1) as f32;
    for (i, kind) in drops.into_iter().enumerate() {
        let t = i as f32 * std::f32::consts::TAU / total;
        let (sin, cos) = crate::math::sin_cos(t);
        let dir = Vec3::new(cos, 0.0, -sin);
        spawn(
            w,
            kind,
            a.pos + Vec3::Y,
            dir * DEATH_DROP_OUT + Vec3::Y * DEATH_DROP_UP,
        );
    }
}
