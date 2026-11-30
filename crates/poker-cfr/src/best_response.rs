//! Exact best response and exploitability.
//!
//! Exploitability = how much a perfect opponent would win per hand against a
//! strategy, summed over both seats (0 means perfect equilibrium). It needs no
//! sampling, so it is the honest yardstick for every solver in this crate.
//!
//! The best responder must choose one action per INFORMATION SET, not per
//! state. So we first gather, for each of its infosets, every state it cannot
//! tell apart together with the opponent's (and chance's) reach probability of
//! getting there. Then, deepest infosets first, we pick the action with the
//! best total value; deeper decisions are already fixed when we reach
//! shallower ones.

use crate::game::{Game, NodeKind};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

pub type Strategy<K> = HashMap<K, Vec<f64>>;

fn probs_at<K: std::hash::Hash + Eq>(strategy: &Strategy<K>, key: &K, n: usize) -> Vec<f64> {
    strategy
        .get(key)
        .cloned()
        .unwrap_or_else(|| vec![1.0 / n as f64; n])
}

/// Expected payoff to player 0 when both follow `strategy`.
pub fn game_value<G: Game>(game: &G, strategy: &Strategy<G::Key>) -> f64 {
    fn go<G: Game>(g: &G, st: &Strategy<G::Key>, s: &G::State) -> f64 {
        match g.kind(s) {
            NodeKind::Terminal => g.utility(s),
            NodeKind::Chance => g
                .chance_probs(s)
                .iter()
                .enumerate()
                .map(|(i, p)| p * go(g, st, &g.apply(s, i)))
                .sum(),
            NodeKind::Player(p) => {
                let n = g.action_count(s);
                let probs = probs_at(st, &g.infoset(s, p), n);
                (0..n).map(|a| probs[a] * go(g, st, &g.apply(s, a))).sum()
            }
        }
    }
    go(game, strategy, &game.root())
}

/// Value (to `br`) of the best response of player `br` against `strategy`.
pub fn best_response_value<G: Game>(game: &G, strategy: &Strategy<G::Key>, br: usize) -> f64 {
    type Group<G> = (usize, Vec<(<G as Game>::State, f64)>);

    fn collect<G: Game>(
        g: &G,
        st: &Strategy<G::Key>,
        br: usize,
        s: &G::State,
        reach: f64,
        depth: usize,
        out: &mut HashMap<G::Key, Group<G>>,
    ) {
        match g.kind(s) {
            NodeKind::Terminal => {}
            NodeKind::Chance => {
                for (i, p) in g.chance_probs(s).iter().enumerate() {
                    collect(g, st, br, &g.apply(s, i), reach * p, depth, out);
                }
            }
            NodeKind::Player(p) => {
                let n = g.action_count(s);
                if p == br {
                    let key = g.infoset(s, p);
                    out.entry(key)
                        .or_insert_with(|| (depth, Vec::new()))
                        .1
                        .push((s.clone(), reach));
                    for a in 0..n {
                        collect(g, st, br, &g.apply(s, a), reach, depth + 1, out);
                    }
                } else {
                    let probs = probs_at(st, &g.infoset(s, p), n);
                    for (a, q) in probs.iter().enumerate() {
                        collect(g, st, br, &g.apply(s, a), reach * q, depth, out);
                    }
                }
            }
        }
    }

    fn value<G: Game>(
        g: &G,
        st: &Strategy<G::Key>,
        br: usize,
        best: &HashMap<G::Key, usize>,
        s: &G::State,
    ) -> f64 {
        let sign = if br == 0 { 1.0 } else { -1.0 };
        match g.kind(s) {
            NodeKind::Terminal => sign * g.utility(s),
            NodeKind::Chance => g
                .chance_probs(s)
                .iter()
                .enumerate()
                .map(|(i, p)| p * value(g, st, br, best, &g.apply(s, i)))
                .sum(),
            NodeKind::Player(p) => {
                let n = g.action_count(s);
                let key = g.infoset(s, p);
                if p == br {
                    let a = best[&key];
                    value(g, st, br, best, &g.apply(s, a))
                } else {
                    let probs = probs_at(st, &key, n);
                    (0..n)
                        .map(|a| probs[a] * value(g, st, br, best, &g.apply(s, a)))
                        .sum()
                }
            }
        }
    }

    let mut groups: HashMap<G::Key, Group<G>> = HashMap::new();
    collect(game, strategy, br, &game.root(), 1.0, 0, &mut groups);

    // Deepest first; key as tie-break keeps the result deterministic.
    let mut order: Vec<(&G::Key, &Group<G>)> = groups.iter().collect();
    order.sort_by(|a, b| (Reverse(a.1.0), a.0).cmp(&(Reverse(b.1.0), b.0)));

    let mut best: HashMap<G::Key, usize> = HashMap::new();
    for (key, (_, entries)) in order {
        let n = game.action_count(&entries[0].0);
        let mut top = (0usize, f64::NEG_INFINITY);
        for a in 0..n {
            let q: f64 = entries
                .iter()
                .map(|(s, w)| w * value(game, strategy, br, &best, &game.apply(s, a)))
                .sum();
            if q > top.1 {
                top = (a, q);
            }
        }
        best.insert(key.clone(), top.0);
    }
    value(game, strategy, br, &best, &game.root())
}

/// Sum of both seats' best-response values. Zero at equilibrium (the game
/// value cancels because it is zero-sum).
pub fn exploitability<G: Game>(game: &G, strategy: &Strategy<G::Key>) -> f64 {
    best_response_value(game, strategy, 0) + best_response_value(game, strategy, 1)
}

/// Distinct (player, infoset) pairs reachable in the game tree.
pub fn count_infosets<G: Game>(game: &G) -> usize {
    fn go<G: Game>(g: &G, s: &G::State, seen: &mut HashSet<(usize, G::Key)>) {
        match g.kind(s) {
            NodeKind::Terminal => {}
            kind => {
                if let NodeKind::Player(p) = kind {
                    seen.insert((p, g.infoset(s, p)));
                }
                for a in 0..g.action_count(s) {
                    go(g, &g.apply(s, a), seen);
                }
            }
        }
    }
    let mut seen = HashSet::new();
    go(game, &game.root(), &mut seen);
    seen.len()
}
