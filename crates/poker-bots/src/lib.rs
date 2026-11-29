//! Baseline bots: simple, fixed strategies used as opponents and yardsticks,
//! plus the bot that plays the solved push/fold strategy.

mod baseline;
mod heuristics;
mod pushfold_bot;

pub use baseline::{CallingStation, RandomBot, Shover, TightAggressive};
pub use heuristics::chen_score;
pub use pushfold_bot::{PushFoldBot, PushFoldTables};
