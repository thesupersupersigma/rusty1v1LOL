//! Daily spins (Task 17, Part B2, `docs/port/backend.md` §11): `DailySpins`, the original's schedule and wheel,
//! paying earned rewards through `wallet::grant`; spins are counted in the wallet (`Wallet::spins`).
//!
//! Core stub (Task 17, Part A2): the hooks the core calls, doing nothing until the area fills them in. Keep the
//! signatures: `lib.rs`, `db.rs` and `wallet.rs` call them.
use crate::{Account, Backend, Reply, Request};

/// This feature's tables (names `0701_...` upwards), applied after the core ones; never edit a released one.
pub const MIGRATIONS: &[(&str, &str)] = &[];

/// Answers the requests that are this feature's (`None`: not ours).
pub fn route(_b: &Backend, _me: &Account, _req: &Request) -> Option<Reply> {
    None
}
