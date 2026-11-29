//! A contestant is a named recipe for building a fresh bot.

use poker_bots::{CallingStation, RandomBot, Shover, TightAggressive};
use poker_core::bot::Bot;
use poker_core::rng::splitmix64;

use std::path::Path;
use std::sync::Arc;

use poker_bots::{PushFoldBot, PushFoldTables};

use crate::error::ArenaError;

/// Builds a brand-new bot from a seed. A factory (instead of one bot object)
/// means every match starts with a clean slate, so no memory leaks between
/// matches, and it can be shared safely across threads.
pub type BotFactory = Box<dyn Fn(u64) -> Box<dyn Bot> + Send + Sync>;

pub struct Contestant {
    name: String,
    factory: BotFactory,
}

impl Contestant {
    /// `name` appears in reports and CSV files, so avoid commas in it.
    pub fn new(
        name: &str,
        factory: impl Fn(u64) -> Box<dyn Bot> + Send + Sync + 'static,
    ) -> Contestant {
        Contestant {
            name: name.to_string(),
            factory: Box::new(factory),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn make(&self, seed: u64) -> Box<dyn Bot> {
        (self.factory)(seed)
    }
}

/// A sub-seed derived from a base seed and an index. Hashing both (instead
/// of adding them) keeps neighbouring indices from producing related seeds.
pub(crate) fn derive_seed(base: u64, index: u64) -> u64 {
    splitmix64(base ^ splitmix64(index))
}

/// The four baseline bots.
pub fn baseline_roster() -> Vec<Contestant> {
    vec![
        Contestant::new("random", |seed| -> Box<dyn Bot> {
            Box::new(RandomBot::new(seed))
        }),
        Contestant::new("calling-station", |_| -> Box<dyn Bot> {
            Box::new(CallingStation)
        }),
        Contestant::new("shover", |_| -> Box<dyn Bot> { Box::new(Shover) }),
        Contestant::new("tight-aggressive", |_| -> Box<dyn Bot> {
            Box::new(TightAggressive)
        }),
    ]
}

/// The four baseline bots plus the solved push/fold bot, whose strategy
/// tables are read from `data_dir` (the two pushfold_ante_*.bin files).
pub fn roster_with_push_fold(data_dir: &Path) -> Result<Vec<Contestant>, ArenaError> {
    let tables =
        Arc::new(PushFoldTables::load(data_dir).map_err(|e| ArenaError::Data(e.to_string()))?);
    let mut roster = baseline_roster();
    roster.push(Contestant::new("push-fold", move |seed| -> Box<dyn Bot> {
        Box::new(PushFoldBot::new(Arc::clone(&tables), seed))
    }));
    Ok(roster)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_tables_are_reported_as_an_error() {
        let result = roster_with_push_fold(Path::new("definitely/not/a/real/directory"));
        assert!(matches!(result, Err(ArenaError::Data(_))));
        assert_eq!(baseline_roster().len(), 4);
    }
}
