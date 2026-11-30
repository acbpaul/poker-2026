//! External-sampling MCCFR.
//!
//! One iteration = one traversal per player. The traversing player tries every
//! action at its own nodes; chance outcomes and the opponent's actions are
//! sampled. Each iteration is cheap and unbiased, so cost per iteration does
//! not grow with the size of the game tree the way full traversal does. That
//! is what makes poker-sized games trainable.

use crate::cfr::{Entry, normalise, regret_matching};
use crate::game::{Game, NodeKind};
use crate::rng::SplitMix64;
use std::collections::HashMap;

pub struct Mccfr<'g, G: Game> {
    game: &'g G,
    iteration: u64,
    table: HashMap<G::Key, Entry>,
    rng: SplitMix64,
}

impl<'g, G: Game> Mccfr<'g, G> {
    pub fn new(game: &'g G, seed: u64) -> Self {
        Self {
            game,
            iteration: 0,
            table: HashMap::new(),
            rng: SplitMix64::new(seed),
        }
    }

    pub fn iterations(&self) -> u64 {
        self.iteration
    }

    pub fn infoset_count(&self) -> usize {
        self.table.len()
    }

    pub fn run(&mut self, iterations: u64) {
        for _ in 0..iterations {
            self.iteration += 1;
            let root = self.game.root();
            for traverser in 0..2 {
                self.sample(&root, traverser);
            }
        }
    }

    /// Value for `traverser` of the sampled line.
    fn sample(&mut self, s: &G::State, traverser: usize) -> f64 {
        let game = self.game;
        let sign = if traverser == 0 { 1.0 } else { -1.0 };
        match game.kind(s) {
            NodeKind::Terminal => sign * game.utility(s),
            NodeKind::Chance => {
                let probs = game.chance_probs(s);
                let i = self.rng.sample(&probs);
                self.sample(&game.apply(s, i), traverser)
            }
            NodeKind::Player(p) => {
                let n = game.action_count(s);
                let key = game.infoset(s, p);
                let strat = {
                    let e = self
                        .table
                        .entry(key.clone())
                        .or_insert_with(|| Entry::new(n));
                    regret_matching(&e.regret)
                };
                if p == traverser {
                    let util: Vec<f64> = (0..n)
                        .map(|a| self.sample(&game.apply(s, a), traverser))
                        .collect();
                    let node_util: f64 = (0..n).map(|a| strat[a] * util[a]).sum();
                    let e = self.table.get_mut(&key).expect("inserted above");
                    for (r, u) in e.regret.iter_mut().zip(&util) {
                        *r += u - node_util;
                    }
                    e.visits += 1;
                    node_util
                } else {
                    // The average strategy is accumulated at the opponent's
                    // nodes: that is where reach probability is sampled for us.
                    let e = self.table.get_mut(&key).expect("inserted above");
                    for (sum, p) in e.strategy_sum.iter_mut().zip(&strat) {
                        *sum += p;
                    }
                    e.visits += 1;
                    let a = self.rng.sample(&strat);
                    self.sample(&game.apply(s, a), traverser)
                }
            }
        }
    }

    pub fn average_strategy(&self) -> HashMap<G::Key, Vec<f64>> {
        self.table
            .iter()
            .map(|(k, e)| (k.clone(), normalise(&e.strategy_sum)))
            .collect()
    }

    /// Infosets updated fewer than `threshold` times: their strategies are
    /// still mostly noise, so training reports how many there are.
    pub fn rarely_visited(&self, threshold: u64) -> usize {
        self.table.values().filter(|e| e.visits < threshold).count()
    }
}
