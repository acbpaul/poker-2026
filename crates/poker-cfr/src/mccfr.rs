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
    /// Own entries. With a `base`, these hold only what this run ADDED
    /// (regret and strategy-sum increments) and the true value of an entry
    /// is base + own.
    table: HashMap<G::Key, Entry>,
    /// Read-only shared table of a parallel epoch (see train.rs). Workers read
    /// it instead of copying it: copying a 50k-entry table costs as much as
    /// 50 iterations, so a copy per worker per epoch would waste half the time.
    base: Option<&'g HashMap<G::Key, Entry>>,
    rng: SplitMix64,
    /// Draw the opening deal once per iteration and use it for BOTH
    /// traversals (see `run`). On by default.
    share_opening_chance: bool,
}

impl<'g, G: Game> Mccfr<'g, G> {
    pub fn new(game: &'g G, seed: u64) -> Self {
        Self::with_table(game, HashMap::new(), seed)
    }

    /// Start from an existing table (resuming, or one worker of a parallel
    /// epoch that begins from the shared table).
    pub fn with_table(game: &'g G, table: HashMap<G::Key, Entry>, seed: u64) -> Self {
        Self {
            game,
            iteration: 0,
            table,
            base: None,
            rng: SplitMix64::new(seed),
            share_opening_chance: true,
        }
    }

    /// A run that reads `base` but records only its own increments. After
    /// `run`, `into_table` returns exactly the delta to add to `base`. Its
    /// `average_strategy` is NOT meaningful (it sees only the increments).
    pub fn with_base(game: &'g G, base: &'g HashMap<G::Key, Entry>, seed: u64) -> Self {
        let mut m = Self::with_table(game, HashMap::new(), seed);
        m.base = Some(base);
        m
    }

    /// Strategy from the current regrets (base + own increments), creating
    /// our own entry for the infoset if needed.
    fn current_strategy(&mut self, key: &G::Key, n: usize) -> Vec<f64> {
        let base = self.base;
        let own = self
            .table
            .entry(key.clone())
            .or_insert_with(|| Entry::new(n));
        match base.and_then(|b| b.get(key)) {
            Some(b) => {
                let total: Vec<f64> = b
                    .regret
                    .iter()
                    .zip(&own.regret)
                    .map(|(x, y)| x + y)
                    .collect();
                regret_matching(&total)
            }
            None => regret_matching(&own.regret),
        }
    }

    pub fn set_share_opening_chance(&mut self, on: bool) {
        self.share_opening_chance = on;
    }

    pub fn into_table(self) -> HashMap<G::Key, Entry> {
        self.table
    }

    pub fn table(&self) -> &HashMap<G::Key, Entry> {
        &self.table
    }

    pub fn iterations(&self) -> u64 {
        self.iteration
    }

    pub fn infoset_count(&self) -> usize {
        self.table.len()
    }

    /// One iteration = one traversal per player.
    ///
    /// With `share_opening_chance` the chance nodes at the very start of the
    /// game (the deal) are sampled once and both traversals use that deal.
    /// Why: for poker, building the strength lists of a deal is the most
    /// expensive part of an iteration, and sharing halves it. Each traversal
    /// is still an unbiased sample for its own player; the two updates of an
    /// iteration are merely correlated, which averages out.
    pub fn run(&mut self, iterations: u64) {
        let game = self.game;
        for _ in 0..iterations {
            self.iteration += 1;
            let mut root = game.root();
            if self.share_opening_chance {
                while game.kind(&root) == NodeKind::Chance {
                    root = game.sample_chance(&root, &mut self.rng);
                }
            }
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
                let next = game.sample_chance(s, &mut self.rng);
                self.sample(&next, traverser)
            }
            NodeKind::Player(p) => {
                let n = game.action_count(s);
                let key = game.infoset(s, p);
                let strat = self.current_strategy(&key, n);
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
