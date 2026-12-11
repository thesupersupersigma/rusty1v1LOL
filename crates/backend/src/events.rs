//! Progression events (Task 17, Part B3, `docs/port/backend.md` §12): `ProgressionEventsManager`, event XP
//! (`RewardType.EventXP`) and tiers, as far as the original's data allows.
//!
//! Core stub (Task 17, Part A2): the hooks the core calls, doing nothing until the area fills them in. Keep the
//! signatures: `lib.rs`, `db.rs` and `wallet.rs` call them.
use crate::{Account, Backend, Reply, Request};
use rusqlite::Transaction;
use rusty1v1_data::modes::ModeInfo;
use rusty1v1_protocol::api::PlayerResult;

/// This feature's tables (names `0801_...` upwards), applied after the core ones; never edit a released one.
pub const MIGRATIONS: &[(&str, &str)] = &[];

/// Answers the requests that are this feature's (`None`: not ours).
pub fn route(_b: &Backend, _me: &Account, _req: &Request) -> Option<Reply> {
    None
}

/// `amount` event XP for `account`, from a reward (`wallet::grant`), in the caller's transaction.
pub fn add_xp(_tx: &Transaction, _account: u64, _amount: u32) -> rusqlite::Result<()> {
    Ok(())
}

/// A signed-in player's decided match of a mode that counts, in the game server's transaction (`Backend::record`).
pub fn on_result(_tx: &Transaction, _mode: &ModeInfo, _r: &PlayerResult) -> rusqlite::Result<()> {
    Ok(())
}
