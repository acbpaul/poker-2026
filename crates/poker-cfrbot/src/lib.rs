//! The CFR blueprint as a playing bot.
//!
//! - `translate`: maps a real bet size onto the abstract menu (pseudo-harmonic
//!   mapping). Pure functions with no poker state, so they are easy to test.
//! - `blueprint`: a checkpoint reduced to what play needs (the average
//!   strategy per infoset).
//! - `sync`: rebuilds the abstract betting state from what the bot observed in
//!   the real hand.
//! - `bot`: `CfrBot` itself: policy (raw or thresholded), fallbacks and
//!   counters that the arena reports.
//!
//! Program: `arena_cfr` (CfrBot variants against the existing bots).

pub mod blueprint;
pub mod bot;
pub mod sync;
pub mod translate;

pub use blueprint::Blueprint;
pub use bot::{CfrBot, CfrStats, Policy, Uncovered};
