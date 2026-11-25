//! A contestant is a named recipe for building a fresh bot.

use poker_bots::{CallingStation, RandomBot, Shover, TightAggressive};
use poker_core::bot::Bot;
use poker_core::rng::splitmix64;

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
