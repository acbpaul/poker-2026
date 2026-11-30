//! Full-traversal CFR: vanilla and CFR+.
//!
//! Both visit every node every iteration, so they only suit small games. They
//! exist here as the reference the sampled solver is validated against.
//!
//! Lesson from the Python prototype: regrets must change only AFTER a whole
//! traversal pass, never in the middle of it. Updating in place made a node's
//! strategy differ between visits within the same pass; with CFR+ clipping and
//! alternating players that stalled convergence. So every pass accumulates
//! `delta` and `apply_deltas` merges it afterwards.

use crate::game::{Game, NodeKind};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// Plain CFR: uniform average strategy, regrets may go negative.
    Vanilla,
    /// CFR+: negative regrets clipped to 0, average weighted by iteration,
    /// players updated alternately. Much faster in practice.
    Plus,
}

/// What we remember per information set.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub regret: Vec<f64>,
    pub strategy_sum: Vec<f64>,
    /// Times this infoset was updated; later used to report rarely-seen ones.
    pub visits: u64,
}

impl Entry {
    pub fn new(n: usize) -> Self {
        Self {
            regret: vec![0.0; n],
            strategy_sum: vec![0.0; n],
            visits: 0,
        }
    }
}

/// Regret matching: play each action in proportion to its positive regret;
/// uniform when no action has positive regret.
pub fn regret_matching(regret: &[f64]) -> Vec<f64> {
    let total: f64 = regret.iter().map(|r| r.max(0.0)).sum();
    if total > 0.0 {
        regret.iter().map(|r| r.max(0.0) / total).collect()
    } else {
        vec![1.0 / regret.len() as f64; regret.len()]
    }
}

/// Normalise a strategy sum into the average strategy (uniform if never seen).
pub fn normalise(sum: &[f64]) -> Vec<f64> {
    let total: f64 = sum.iter().sum();
    if total > 0.0 {
        sum.iter().map(|x| x / total).collect()
    } else {
        vec![1.0 / sum.len() as f64; sum.len()]
    }
}

pub struct Cfr<'g, G: Game> {
    game: &'g G,
    variant: Variant,
    iteration: u64,
    pub(crate) table: HashMap<G::Key, Entry>,
    delta: HashMap<G::Key, Vec<f64>>,
}

impl<'g, G: Game> Cfr<'g, G> {
    pub fn new(game: &'g G, variant: Variant) -> Self {
        Self {
            game,
            variant,
            iteration: 0,
            table: HashMap::new(),
            delta: HashMap::new(),
        }
    }

    pub fn iterations(&self) -> u64 {
        self.iteration
    }

    pub fn run(&mut self, iterations: u64) {
        for _ in 0..iterations {
            self.iteration += 1;
            let root = self.game.root();
            match self.variant {
                Variant::Vanilla => {
                    self.walk(&root, [1.0, 1.0], None);
                    self.apply_deltas();
                }
                Variant::Plus => {
                    for p in 0..2 {
                        self.walk(&root, [1.0, 1.0], Some(p));
                        self.apply_deltas();
                    }
                }
            }
        }
    }

    /// Returns the expected utility for player 0 under the current strategies.
    /// `updating`: which player's regrets to accumulate (None = both).
    fn walk(&mut self, s: &G::State, reach: [f64; 2], updating: Option<usize>) -> f64 {
        let game = self.game;
        match game.kind(s) {
            NodeKind::Terminal => game.utility(s),
            NodeKind::Chance => {
                let probs = game.chance_probs(s);
                let mut v = 0.0;
                for (i, p) in probs.iter().enumerate() {
                    let r = [reach[0] * p, reach[1] * p];
                    v += p * self.walk(&game.apply(s, i), r, updating);
                }
                v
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
                let mut util = vec![0.0; n];
                let mut node_util = 0.0;
                for a in 0..n {
                    let mut r = reach;
                    r[p] *= strat[a];
                    util[a] = self.walk(&game.apply(s, a), r, updating);
                    node_util += strat[a] * util[a];
                }
                if updating.is_none() || updating == Some(p) {
                    // Player 1's utility is the negative of player 0's.
                    let sign = if p == 0 { 1.0 } else { -1.0 };
                    let weight = match self.variant {
                        Variant::Vanilla => 1.0,
                        Variant::Plus => self.iteration as f64,
                    };
                    let d = self
                        .delta
                        .entry(key.clone())
                        .or_insert_with(|| vec![0.0; n]);
                    for (x, u) in d.iter_mut().zip(&util) {
                        *x += reach[1 - p] * sign * (u - node_util);
                    }
                    let e = self.table.get_mut(&key).expect("inserted above");
                    for (sum, q) in e.strategy_sum.iter_mut().zip(&strat) {
                        *sum += weight * reach[p] * q;
                    }
                    e.visits += 1;
                }
                node_util
            }
        }
    }

    fn apply_deltas(&mut self) {
        let plus = self.variant == Variant::Plus;
        for (key, d) in self.delta.drain() {
            let e = self.table.get_mut(&key).expect("delta implies entry");
            for (r, x) in e.regret.iter_mut().zip(d) {
                *r += x;
                if plus {
                    *r = r.max(0.0);
                }
            }
        }
    }

    /// The average strategy per information set: this, not the current
    /// strategy, is what converges to equilibrium.
    pub fn average_strategy(&self) -> HashMap<G::Key, Vec<f64>> {
        self.table
            .iter()
            .map(|(k, e)| (k.clone(), normalise(&e.strategy_sum)))
            .collect()
    }
}
