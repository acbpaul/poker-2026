//! Baseline bots: simple, fixed strategies used as opponents and yardsticks.

mod baseline;
mod heuristics;

pub use baseline::{CallingStation, RandomBot, Shover, TightAggressive};
pub use heuristics::chen_score;
