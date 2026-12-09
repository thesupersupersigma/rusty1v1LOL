//! trophies, trophy road, rank road, level/XP (Task 14 Part C.1): tables, routes under `/api/v1`, and what a decided match changes (`docs/port/backend.md` §9).
use crate::{Account, Backend, Reply, Request};
use rusqlite::Transaction;
use rusty1v1_data::modes::ModeInfo;
use rusty1v1_protocol::api::PlayerResult;

/// This feature's tables, applied after the core ones (`db::migrate`); never edit a released one.
pub const MIGRATIONS: &[(&str, &str)] = &[];

/// Answers the requests that are this feature's (`None`: not ours).
pub fn route(_b: &Backend, _me: &Account, _req: &Request) -> Option<Reply> {
    None
}

/// A signed-in player's decided match of a mode that counts, in the game server's transaction (`Backend::record`).
pub fn on_result(_tx: &Transaction, _mode: &ModeInfo, _r: &PlayerResult) -> rusqlite::Result<()> {
    Ok(())
}
