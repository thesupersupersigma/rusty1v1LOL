//! The Battle Royale bots' brain (`Justplay.Bots`: `BotStateMachine`, `BotWaitingPlatform`, `BotLanding`,
//! `BotWandering`, `BotAttacking`, `BotMovement`, `BotObstacleHandler`; `RE/modes/bots.md`).
//!
//! Task 12: a stub from the shared core (Part B); the Bots family fills it in. A brain acts only through
//! the `PlayerInput` it returns (`bot.rs`).

/// The brain of the BR bot with this `BotsManager` index.
pub fn brain(_index: u32, _seed: u64) -> Box<dyn crate::bot::Brain> {
    Box::new(crate::bot::Idle)
}
