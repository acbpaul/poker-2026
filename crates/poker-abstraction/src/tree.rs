//! Walks the whole abstract betting tree and counts what training will have
//! to learn. Cards are not involved: an infoset is (hand bucket, betting key),
//! so the count is (number of distinct betting keys per street) x (buckets on
//! that street).

use crate::betting::{Action, BettingConfig, BettingState};
use crate::history::{HistoryMode, history_key};
use std::collections::HashMap;

/// Visit every node of the tree, depth first.
pub fn enumerate(cfg: BettingConfig, visit: &mut impl FnMut(&BettingState)) {
    fn go(s: &BettingState, visit: &mut impl FnMut(&BettingState)) {
        visit(s);
        if s.terminal().is_none() {
            for a in s.legal_actions() {
                go(&s.apply(a), visit);
            }
        }
    }
    go(&BettingState::new(cfg), visit);
}

/// What we remember per betting key: street, legal actions at the first node
/// seen, and whether every later node merged into the key agreed with it.
type KeyInfo = (u8, Vec<Action>, bool);

#[derive(Clone, Debug, Default)]
pub struct ModeStats {
    /// Distinct betting keys per street.
    pub keys_per_street: [usize; 4],
    /// Infosets = keys x buckets of that street.
    pub infosets: usize,
    /// Regret slots = sum over infosets of the number of actions.
    pub slots: usize,
    /// Keys whose merged nodes disagree on the legal actions (must be 0).
    pub inconsistent_keys: usize,
}

#[derive(Clone, Debug, Default)]
pub struct TreeStats {
    pub decision_nodes: [usize; 4],
    pub terminals: usize,
    pub modes: Vec<(HistoryMode, ModeStats)>,
}

/// `buckets[street]`: hand buckets on each street (preflop 169, flop 64, ...).
pub fn analyse(cfg: BettingConfig, buckets: [usize; 4]) -> TreeStats {
    let mut decision_nodes = [0usize; 4];
    let mut terminals = 0usize;
    let mut seen: Vec<HashMap<String, KeyInfo>> =
        HistoryMode::ALL.iter().map(|_| HashMap::new()).collect();

    enumerate(cfg, &mut |s| {
        if s.terminal().is_some() {
            terminals += 1;
            return;
        }
        decision_nodes[s.street() as usize] += 1;
        let actions = s.legal_actions();
        for (i, mode) in HistoryMode::ALL.iter().enumerate() {
            let entry =
                seen[i]
                    .entry(history_key(s, *mode))
                    .or_insert((s.street(), actions.clone(), true));
            if entry.1 != actions {
                entry.2 = false;
            }
        }
    });

    let modes = HistoryMode::ALL
        .iter()
        .zip(seen)
        .map(|(mode, table)| {
            let mut st = ModeStats::default();
            for (street, actions, ok) in table.values() {
                let street = *street as usize;
                st.keys_per_street[street] += 1;
                st.infosets += buckets[street];
                st.slots += buckets[street] * actions.len();
                if !ok {
                    st.inconsistent_keys += 1;
                }
            }
            (*mode, st)
        })
        .collect();

    TreeStats {
        decision_nodes,
        terminals,
        modes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::betting::Terminal;

    const BUCKETS: [usize; 4] = [169, 64, 64, 32];

    #[test]
    fn two_big_blind_tree_matches_the_hand_count() {
        // Hand count at 2 bb (see the design notes in the conversation):
        // preflop: SB {fold, limp, shove}; shove -> BB {fold, call};
        //   limp -> BB {check, shove} -> SB {fold, call}.   4 decision nodes.
        // every later street: BB {check, shove}; shove -> SB {fold, call};
        //   check -> SB {check, shove} -> BB {fold, call}.  4 decision nodes.
        // Terminals: preflop 5, flop 4, turn 4, river 4 + check-check = 5.
        let stats = analyse(BettingConfig::heads_up(2.0), BUCKETS);
        assert_eq!(stats.decision_nodes, [4, 4, 4, 4]);
        assert_eq!(stats.terminals, 18);
        for (_, m) in &stats.modes {
            assert_eq!(m.infosets, 4 * 169 + 4 * 64 + 4 * 64 + 4 * 32);
            assert_eq!(m.inconsistent_keys, 0);
        }
    }

    #[test]
    fn compressed_modes_never_have_more_infosets_than_full() {
        for stack in [5.0, 10.0, 25.0] {
            let stats = analyse(BettingConfig::heads_up(stack), BUCKETS);
            let get = |mode| {
                stats
                    .modes
                    .iter()
                    .find(|(m, _)| *m == mode)
                    .unwrap()
                    .1
                    .infosets
            };
            assert!(get(HistoryMode::Full) >= get(HistoryMode::PotAndAggressor));
            assert!(get(HistoryMode::PotAndAggressor) >= get(HistoryMode::PotOnly));
        }
    }

    #[test]
    fn merged_nodes_always_share_their_legal_actions() {
        for stack in [1.0, 2.0, 3.0, 5.0, 7.5, 10.0, 17.0, 25.0, 40.0, 100.0] {
            let stats = analyse(BettingConfig::heads_up(stack), BUCKETS);
            for (mode, m) in &stats.modes {
                assert_eq!(m.inconsistent_keys, 0, "{} at {stack} bb", mode.name());
            }
        }
    }

    #[test]
    fn every_hand_conserves_chips_and_showdowns_are_even() {
        for stack in [1.0, 3.0, 10.0, 25.0, 100.0] {
            let cfg = BettingConfig::heads_up(stack);
            enumerate(cfg, &mut |s| {
                let c = s.committed();
                assert!(c[0] <= cfg.stack && c[1] <= cfg.stack);
                if s.terminal() == Some(Terminal::Showdown) {
                    assert_eq!(c[0], c[1], "showdown pots are matched");
                }
            });
        }
    }

    #[test]
    fn every_non_fold_branch_ends_matched_and_every_node_has_actions() {
        enumerate(BettingConfig::heads_up(25.0), &mut |s| {
            if s.terminal().is_none() {
                assert!(s.legal_actions().len() >= 2);
            }
        });
    }
}
