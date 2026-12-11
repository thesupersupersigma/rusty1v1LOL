//! End-of-match loot boxes (Task 18, `docs/port/backend.md` §10.1): the original's box slots (`UserInventory.LootBoxes`,
//! `InventoryLootBoxData`, `MenuLootBoxes`, `LootBoxMenuItem`, `InventoryLootboxPopup`). The game server puts a box in
//! the first empty slot when a match ends (`lootBox/earnEndOfMatchRewards`); the player starts its unlock timer, one box
//! at a time (`lootBox/unlockLootBox`), and opens it when the timer is done (`lootBox/openGachaLootBox`). The JSON of
//! `/api/v1/me/boxes` and the rules. Earned only: the gems to open early, the ads that cut the time and the queue (a
//! LOL+ subscription's) are left out.
use super::wallet::Reward;
use serde::{Deserialize, Serialize};

/// `FirebaseGachaLootBoxesData.NumberOfLootBoxSlots` (remote, 0 in the stub) **(inferred)** from the lobby: the scene's
/// `MenuLootBoxes` #58132 holds 3 `LootBoxMenuItem`s, and `MenuLootBoxes.HandleRvBadges` sizes its array 3.
pub const SLOTS: usize = 3;

/// A box's unlock time: `GachaLootboxData.GetFullUnlockTimeHours` falls back to `DEFAULT_UNLOCK_TIME` = 5 h when the
/// remote config names none (the real per-rank values were remote, `ConfigurationsByRank`, not on disk). Tunable here.
pub const UNLOCK_SECS: u64 = 5 * 3600;

/// One box as the server keeps it (`InventoryLootBoxData`): what it pays is fixed when it is earned and never sent
/// before it is opened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredBox {
    /// `LootBoxGuid`: new per box, so a client can tell the box a match just gave (`GetLastMatchReceivedLootBoxes`).
    pub id: u64,
    /// `LootboxLevel`: the rank (`RankDataFactory.GetLevelsRankData()` index) the player had when it was earned.
    pub level: u32,
    /// `StartUnlockTimestamp` (Unix seconds; `None` = 0, not started).
    pub start: Option<u64>,
    pub rewards: Vec<Reward>,
}

/// `UserInventory`: the slots (`null` = empty) and the next box id. Stored per account by the server.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Inventory {
    pub slots: Vec<Option<StoredBox>>,
    pub next_id: u64,
}

/// `InventoryLootboxState` without `Empty`: before the countdown, counting down, ready to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoxState {
    Locked,
    Unlocking,
    Ready,
}

/// A box as `GET /me/boxes` shows it: no amounts, as the original's inventory held only the box's id and level.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoxView {
    pub id: u64,
    pub level: u32,
    pub state: BoxState,
    /// Unix seconds when it is ready (`None`: not started).
    pub ready_at: Option<u64>,
    /// The champion whose shards it holds, if any (`LootboxPopupRewardsDisplay` shows what a box can give).
    pub champion: Option<String>,
}

/// `GET /api/v1/me/boxes`, and the answer of `POST .../unlock`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Boxes {
    /// The server's clock (Unix seconds), for the timers.
    pub now: u64,
    pub unlock_secs: u64,
    /// [`SLOTS`] entries, `None` = an empty slot.
    pub slots: Vec<Option<BoxView>>,
}

impl Boxes {
    /// `UserInventory.HasLootboxMidUnlock`.
    pub fn unlocking(&self) -> bool {
        self.slots
            .iter()
            .flatten()
            .any(|b| b.state == BoxState::Unlocking)
    }
}

/// The body of `POST .../unlock` and `.../open`: the slot's index (`lootboxIndex`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotRequest {
    pub slot: usize,
}

/// `POST /api/v1/me/boxes/open`: what the box paid (`OpenLootBoxScreen` shows it) and the slots after.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Opened {
    pub rewards: Vec<Reward>,
    pub level: u32,
    pub boxes: Boxes,
}

/// `InventoryLootBoxData.IsMidUnlock` and the ready check of `LootBoxMenuItem.InitLootboxState`.
pub fn state(start: Option<u64>, now: u64) -> BoxState {
    match start {
        None => BoxState::Locked,
        Some(s) if now.saturating_sub(s) < UNLOCK_SECS => BoxState::Unlocking,
        Some(_) => BoxState::Ready,
    }
}

impl Inventory {
    /// Always [`SLOTS`] slots (an old or short row reads as empty slots).
    pub fn normalize(&mut self) {
        self.slots.resize(SLOTS, None);
    }

    /// `UserInventory.AddLootBoxToInventory`: the first empty slot gets the box; all full, nothing ("All Box Slots
    /// Full!", `ResultScreenLootBoxDisplay._boxSlotsFullString`). No rewards, no box. Returns the slot.
    pub fn earn(&mut self, rewards: Vec<Reward>, level: u32) -> Option<usize> {
        self.normalize();
        if rewards.is_empty() {
            return None;
        }
        let i = self.slots.iter().position(Option::is_none)?;
        self.next_id += 1;
        self.slots[i] = Some(StoredBox {
            id: self.next_id,
            level,
            start: None,
            rewards,
        });
        Some(i)
    }

    fn mid_unlock(&self, now: u64) -> bool {
        self.slots
            .iter()
            .flatten()
            .any(|b| state(b.start, now) == BoxState::Unlocking)
    }

    /// `lootBox/unlockLootBox`: starts a box's timer, only while no box is mid-unlock (`InventoryLootboxPopup.
    /// HandleStartUnlockButton`: the Start button shows when `StartUnlockTimestamp <= 0 && !existLootboxMidUnlock`).
    pub fn unlock(&mut self, slot: usize, now: u64) -> Result<(), &'static str> {
        self.normalize();
        let busy = self.mid_unlock(now);
        let b = self
            .slots
            .get_mut(slot)
            .and_then(Option::as_mut)
            .ok_or("no box in that slot")?;
        if b.start.is_some() {
            return Err("that box is already unlocking");
        }
        if busy {
            return Err("another box is unlocking");
        }
        b.start = Some(now);
        Ok(())
    }

    /// `lootBox/openGachaLootBox` (no gems, no ad): a ready box leaves its slot and pays what it holds.
    pub fn open(&mut self, slot: usize, now: u64) -> Result<StoredBox, &'static str> {
        self.normalize();
        let s = self.slots.get_mut(slot).ok_or("no box in that slot")?;
        match s {
            None => Err("no box in that slot"),
            Some(b) if state(b.start, now) != BoxState::Ready => Err("that box is not ready"),
            Some(_) => Ok(s.take().expect("checked")),
        }
    }

    /// What `GET /me/boxes` shows.
    pub fn view(&self, now: u64) -> Boxes {
        let mut slots: Vec<Option<BoxView>> = self
            .slots
            .iter()
            .map(|s| {
                s.as_ref().map(|b| BoxView {
                    id: b.id,
                    level: b.level,
                    state: state(b.start, now),
                    ready_at: b.start.map(|s| s + UNLOCK_SECS),
                    champion: b.rewards.iter().find_map(|r| r.product.clone()),
                })
            })
            .collect();
        slots.resize(SLOTS, None);
        Boxes {
            now,
            unlock_secs: UNLOCK_SECS,
            slots,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::wallet::RewardType;

    fn coins(n: u32) -> Vec<Reward> {
        vec![Reward::new(RewardType::LOLCoins, n)]
    }

    #[test]
    fn boxes_fill_the_first_empty_slot_and_stop_when_full() {
        let mut inv = Inventory::default();
        assert_eq!(inv.earn(Vec::new(), 0), None, "nothing earned, no box");
        assert_eq!(inv.earn(coins(50), 2), Some(0));
        assert_eq!(inv.earn(coins(20), 2), Some(1));
        assert_eq!(inv.earn(coins(30), 3), Some(2));
        // 3 slots full: the fourth match's box is lost ("All Box Slots Full!").
        assert_eq!(inv.earn(coins(50), 3), None);
        assert_eq!(inv.next_id, 3);
        // Opening the middle one frees slot 1 for the next box.
        inv.unlock(1, 100).unwrap();
        assert_eq!(inv.open(1, 100 + UNLOCK_SECS).unwrap().rewards, coins(20));
        assert_eq!(inv.earn(coins(50), 3), Some(1));
        assert_eq!(inv.slots[1].as_ref().unwrap().id, 4);
    }

    #[test]
    fn one_box_unlocks_at_a_time_for_five_hours() {
        let mut inv = Inventory::default();
        inv.earn(coins(50), 0);
        inv.earn(coins(20), 0);
        assert_eq!(inv.open(0, 0), Err("that box is not ready"), "not started");
        inv.unlock(0, 1000).unwrap();
        assert_eq!(inv.unlock(0, 1000), Err("that box is already unlocking"));
        assert_eq!(inv.unlock(1, 1000), Err("another box is unlocking"));
        assert_eq!(inv.unlock(2, 1000), Err("no box in that slot"));
        assert_eq!(inv.unlock(7, 1000), Err("no box in that slot"));
        // 5 h = 18 000 s: ready at 19 000, not a second before.
        assert_eq!(UNLOCK_SECS, 18_000);
        assert_eq!(state(Some(1000), 18_999), BoxState::Unlocking);
        assert_eq!(state(Some(1000), 19_000), BoxState::Ready);
        assert_eq!(inv.open(0, 18_999), Err("that box is not ready"));
        // A ready box no longer blocks the next one (`IsMidUnlock` is false once the time is up).
        inv.unlock(1, 19_000).unwrap();
        let v = inv.view(19_000);
        assert_eq!(v.slots[0].as_ref().unwrap().state, BoxState::Ready);
        assert_eq!(v.slots[1].as_ref().unwrap().ready_at, Some(37_000));
        assert!(v.unlocking());
        assert_eq!(inv.open(0, 19_000).unwrap().rewards, coins(50));
        assert_eq!(inv.open(0, 19_000), Err("no box in that slot"));
    }

    #[test]
    fn the_view_hides_the_amounts() {
        let mut inv = Inventory::default();
        inv.earn(
            vec![
                Reward::new(RewardType::LOLCoins, 50),
                Reward::shards("lol.1v1.champions.quick", 15),
            ],
            4,
        );
        let v = inv.view(0);
        assert_eq!(v.slots.len(), SLOTS);
        let b = v.slots[0].as_ref().unwrap();
        assert_eq!((b.level, b.state, b.ready_at), (4, BoxState::Locked, None));
        assert_eq!(b.champion.as_deref(), Some("lol.1v1.champions.quick"));
        let json = serde_json::to_string(&v).unwrap();
        assert!(!json.contains("50") && !json.contains("15"), "{json}");
    }
}
