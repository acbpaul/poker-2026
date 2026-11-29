//! The arena: pits strategies against each other while removing as much luck as possible.
//!
//! Two measurements:
//! - duplicate heads-up TOURNAMENTS: win rate with a confidence interval;
//! - duplicate CASH hands at a fixed stack depth: big blinds won per 100 hands.
//!
//! "Duplicate" means every deal is played twice with the two bots' seats swapped,
//! so a bot never wins just because it got the better cards.

mod cash;
mod contestant;
mod duplicate;
mod error;
mod stats;

pub use cash::{CashConfig, CashResult, cash_csv, cash_duplicate, cash_round_robin, format_cash};
pub use contestant::{BotFactory, Contestant, baseline_roster, roster_with_push_fold};
pub use duplicate::{
    Matchup, PairRecord, PairResult, RoundRobinConfig, RoundRobinReport, Standing,
    TournamentTemplate, duplicate_pair, format_report, pairs_csv, round_robin, standings,
};
pub use error::ArenaError;
pub use stats::{RunningStats, Z_95, wilson_interval};
