//! A trained checkpoint reduced to what playing needs.
//!
//! Training stores regrets and strategy SUMS. Play only needs the average
//! strategy (the part of CFR that converges to an equilibrium), so it is
//! computed once at load time and the regrets are dropped. The run's
//! settings (stack, history mode, bucket sizes) come along, because the bot
//! must build infoset keys exactly the way training did.

use poker_abstraction::betting::BettingConfig;
use poker_abstraction::buckets::BucketScheme;
use poker_abstraction::history::HistoryMode;
use poker_cfr::cfr::normalise;
use poker_holdem::checkpoint::{self, Checkpoint};
use poker_holdem::game::HoldemKey;
use std::collections::HashMap;
use std::io;
use std::path::Path;

pub struct Blueprint {
    stack_bb: f64,
    mode: HistoryMode,
    scheme: BucketScheme,
    iterations: u64,
    /// Average strategy per infoset, in the order of the abstract legal actions.
    strategies: HashMap<HoldemKey, Vec<f64>>,
}

impl Blueprint {
    /// Reads a checkpoint file written by `train_holdem`.
    pub fn load(path: &Path) -> io::Result<Blueprint> {
        Ok(Blueprint::from_checkpoint(checkpoint::read(path)?))
    }

    pub fn from_checkpoint(cp: Checkpoint) -> Blueprint {
        let strategies = cp
            .table
            .into_iter()
            .map(|(key, entry)| (key, normalise(&entry.strategy_sum)))
            .collect();
        Blueprint {
            stack_bb: cp.config.stack_bb,
            mode: cp.config.mode,
            scheme: cp.config.scheme(),
            iterations: cp.iterations,
            strategies,
        }
    }

    /// The average strategy at `key`, or `None` if training never saw it.
    pub fn strategy(&self, key: &HoldemKey) -> Option<&[f64]> {
        self.strategies.get(key).map(Vec::as_slice)
    }

    /// The abstract game the blueprint was trained on.
    pub fn betting_config(&self) -> BettingConfig {
        BettingConfig::heads_up(self.stack_bb)
    }

    pub fn stack_bb(&self) -> f64 {
        self.stack_bb
    }
    pub fn mode(&self) -> HistoryMode {
        self.mode
    }
    pub fn scheme(&self) -> BucketScheme {
        self.scheme
    }
    pub fn iterations(&self) -> u64 {
        self.iterations
    }
    pub fn len(&self) -> usize {
        self.strategies.len()
    }
    pub fn is_empty(&self) -> bool {
        self.strategies.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use poker_cfr::cfr::Entry;
    use poker_cfr::train::Table;
    use poker_holdem::checkpoint::RunConfig;

    #[test]
    fn strategy_sums_become_average_strategies() {
        let mut table = Table::new();
        let key = HoldemKey {
            bucket: 7,
            betting: "0|0|0|n|".to_string(),
        };
        table.insert(
            key.clone(),
            Entry {
                regret: vec![5.0, -1.0, 0.0],
                strategy_sum: vec![1.0, 3.0, 0.0],
                visits: 4,
            },
        );
        let cp = Checkpoint {
            config: RunConfig {
                stack_bb: 25.0,
                mode: HistoryMode::PotAndAggressor,
                flop_tiers: 16,
                turn_tiers: 16,
                river_tiers: 32,
                seed: 1,
                logical_workers: 1,
                iterations_per_worker: 1,
            },
            epoch: 1,
            iterations: 4,
            table,
        };
        let bp = Blueprint::from_checkpoint(cp);
        assert_eq!(bp.strategy(&key), Some(&[0.25, 0.75, 0.0][..]));
        assert_eq!(bp.len(), 1);
        assert_eq!(bp.stack_bb(), 25.0);
        let other = HoldemKey {
            bucket: 8,
            betting: key.betting.clone(),
        };
        assert_eq!(bp.strategy(&other), None);
    }
}
