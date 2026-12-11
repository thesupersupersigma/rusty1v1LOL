//! The battle pass (Task 17, Part B2, `docs/port/backend.md` §11): `BattlePassManager`, its seasons and tiers,
//! battle-pass XP (`RewardType.BPExp`) and the free track's rewards, earned only (nothing premium is sold).
//!
//! Core stub (Task 17, Part A2): the hooks the core calls, doing nothing until the area fills them in. Keep the
//! signatures: `lib.rs`, `db.rs` and `wallet.rs` call them.
use crate::{Account, Backend, Reply, Request};
use rusqlite::Transaction;
use rusty1v1_data::modes::ModeInfo;
use rusty1v1_protocol::api::PlayerResult;

/// This feature's tables (names `0601_...` upwards), applied after the core ones; never edit a released one.
pub const MIGRATIONS: &[(&str, &str)] = &[];

/// Answers the requests that are this feature's (`None`: not ours).
pub fn route(_b: &Backend, _me: &Account, _req: &Request) -> Option<Reply> {
    None
}

/// `amount` battle-pass XP for `account`, from a reward (`wallet::grant`), in the caller's transaction.
pub fn add_xp(_tx: &Transaction, _account: u64, _amount: u32) -> rusqlite::Result<()> {
    Ok(())
}

/// A signed-in player's decided match of a mode that counts, in the game server's transaction (`Backend::record`).
pub fn on_result(_tx: &Transaction, _mode: &ModeInfo, _r: &PlayerResult) -> rusqlite::Result<()> {
    Ok(())
}
