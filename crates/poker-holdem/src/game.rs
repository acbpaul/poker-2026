//! Heads-up hold'em for the CFR solvers.
//!
//! Design notes (the "why"):
//! - All nine cards are dealt at the ROOT, in one chance node. Later streets
//!   have no chance nodes: the cards already exist and are simply revealed as
//!   the betting moves on. Players still only see what the infoset shows, so
//!   this is equivalent to dealing street by street, and far cheaper to sample.
//! - The root has about 10^15 possible deals, so it can never be enumerated.
//!   This game is for the sampling solver only: `chance_probs` and `apply` at
//!   the root panic on purpose. `sample_chance` draws a deal directly.
//! - An infoset = (hand bucket on the current street, betting key). The hand
//!   bucket only depends on the player's own cards and the revealed board.
//! - Strength lists are cached per deal and street (`OnceLock`), so the ~1,100
//!   evaluations of a board are paid once per deal no matter how many nodes
//!   of that street the traversal visits.

use poker_abstraction::betting::{BettingConfig, BettingState, Terminal};
use poker_abstraction::buckets::{BoardStrengths, BucketScheme};
use poker_abstraction::history::{HistoryMode, history_key};
use poker_cfr::game::{Game, NodeKind};
use poker_cfr::rng::SplitMix64;
use poker_core::card::Card;
use poker_core::fast::evaluate;
use poker_solver::classes::HandClass;
use std::sync::{Arc, OnceLock};

use crate::utility::{Outcome, Utility};

/// Infoset key: the player's hand bucket on this street + the betting key.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct HoldemKey {
    pub bucket: u16,
    pub betting: String,
}

struct DealData {
    hole: [[Card; 2]; 2],
    board: [Card; 5],
    /// Strength lists for the flop, turn and river boards, built on demand.
    strengths: [OnceLock<BoardStrengths>; 3],
}

impl DealData {
    fn new(hole: [[Card; 2]; 2], board: [Card; 5]) -> Self {
        Self {
            hole,
            board,
            strengths: [OnceLock::new(), OnceLock::new(), OnceLock::new()],
        }
    }

    /// Strengths for the board visible on `street` (1 flop, 2 turn, 3 river).
    fn strengths(&self, street: u8) -> &BoardStrengths {
        let len = 2 + street as usize;
        self.strengths[street as usize - 1].get_or_init(|| BoardStrengths::new(&self.board[..len]))
    }
}

#[derive(Clone)]
pub struct HoldemState {
    deal: Option<Arc<DealData>>,
    betting: BettingState,
}

impl HoldemState {
    pub fn betting(&self) -> &BettingState {
        &self.betting
    }
}

pub struct HoldemGame<U: Utility> {
    config: BettingConfig,
    scheme: BucketScheme,
    mode: HistoryMode,
    utility: U,
}

impl<U: Utility> HoldemGame<U> {
    pub fn new(stack_bb: f64, scheme: BucketScheme, mode: HistoryMode, utility: U) -> Self {
        Self {
            config: BettingConfig::heads_up(stack_bb),
            scheme,
            mode,
            utility,
        }
    }

    /// The state right after a given deal (tests and tools use this; the
    /// solver draws random deals through `sample_chance`).
    pub fn deal_state(&self, hole0: [Card; 2], hole1: [Card; 2], board: [Card; 5]) -> HoldemState {
        HoldemState {
            deal: Some(Arc::new(DealData::new([hole0, hole1], board))),
            betting: BettingState::new(self.config),
        }
    }

    fn outcome(&self, s: &HoldemState) -> Outcome {
        let deal = s.deal.as_ref().expect("terminal states have a deal");
        let committed = s.betting.committed();
        let winner = match s.betting.terminal().expect("called at a terminal node") {
            Terminal::Fold { folder } => Some(1 - folder),
            Terminal::Showdown => {
                let rank = |p: usize| {
                    let mut cards = deal.board.to_vec();
                    cards.extend(deal.hole[p]);
                    evaluate(&cards)
                };
                let (a, b) = (rank(0), rank(1));
                if a > b {
                    Some(0)
                } else if a < b {
                    Some(1)
                } else {
                    None
                }
            }
        };
        Outcome { winner, committed }
    }
}

/// Nine distinct cards, uniformly: two holes and five board cards. A partial
/// Fisher-Yates shuffle: only the first nine positions are ever needed.
fn random_deal(rng: &mut SplitMix64) -> ([[Card; 2]; 2], [Card; 5]) {
    let mut deck: Vec<Card> = Card::all().collect();
    for i in 0..9 {
        let j = i + rng.next_below(52 - i);
        deck.swap(i, j);
    }
    (
        [[deck[0], deck[1]], [deck[2], deck[3]]],
        [deck[4], deck[5], deck[6], deck[7], deck[8]],
    )
}

impl<U: Utility> Game for HoldemGame<U> {
    type State = HoldemState;
    type Key = HoldemKey;

    fn root(&self) -> HoldemState {
        HoldemState {
            deal: None,
            betting: BettingState::new(self.config),
        }
    }

    fn kind(&self, s: &HoldemState) -> NodeKind {
        if s.deal.is_none() {
            NodeKind::Chance
        } else if s.betting.terminal().is_some() {
            NodeKind::Terminal
        } else {
            NodeKind::Player(s.betting.to_act())
        }
    }

    fn utility(&self, s: &HoldemState) -> f64 {
        self.utility.utility(&self.outcome(s))
    }

    fn action_count(&self, s: &HoldemState) -> usize {
        assert!(s.deal.is_some(), "the deal has too many outcomes to count");
        s.betting.legal_actions().len()
    }

    fn chance_probs(&self, _s: &HoldemState) -> Vec<f64> {
        panic!("the poker deal cannot be enumerated; use a sampling solver")
    }

    fn apply(&self, s: &HoldemState, i: usize) -> HoldemState {
        assert!(s.deal.is_some(), "the poker deal cannot be enumerated");
        let action = s.betting.legal_actions()[i];
        HoldemState {
            deal: s.deal.clone(),
            betting: s.betting.apply(action),
        }
    }

    fn sample_chance(&self, s: &HoldemState, rng: &mut SplitMix64) -> HoldemState {
        assert!(s.deal.is_none(), "only the root is a chance node");
        let (hole, board) = random_deal(rng);
        HoldemState {
            deal: Some(Arc::new(DealData::new(hole, board))),
            betting: s.betting.clone(),
        }
    }

    fn infoset(&self, s: &HoldemState, player: usize) -> HoldemKey {
        let deal = s.deal.as_ref().expect("infosets need a deal");
        let street = s.betting.street();
        let hole = deal.hole[player];
        let bucket = if street == 0 {
            HandClass::from_cards(hole).index()
        } else {
            let board = &deal.board[..2 + street as usize];
            self.scheme.bucket(hole, board, deal.strengths(street))
        };
        HoldemKey {
            bucket: bucket as u16,
            betting: history_key(&s.betting, self.mode),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utility::ChipUtility;
    use poker_abstraction::betting::{Action, Size};
    use poker_core::card::parse_cards;
    use std::collections::HashMap;

    fn game(stack_bb: f64) -> HoldemGame<ChipUtility> {
        HoldemGame::new(
            stack_bb,
            BucketScheme::default(),
            HistoryMode::PotAndAggressor,
            ChipUtility,
        )
    }

    fn two(s: &str) -> [Card; 2] {
        let c = parse_cards(s).unwrap();
        [c[0], c[1]]
    }

    fn five(s: &str) -> [Card; 5] {
        let c = parse_cards(s).unwrap();
        [c[0], c[1], c[2], c[3], c[4]]
    }

    /// Plays `actions` in order from a deal, by abstract action.
    fn play(g: &HoldemGame<ChipUtility>, mut s: HoldemState, actions: &[Action]) -> HoldemState {
        for a in actions {
            let i = s
                .betting
                .legal_actions()
                .iter()
                .position(|x| x == a)
                .unwrap_or_else(|| panic!("{a:?} not legal"));
            s = g.apply(&s, i);
        }
        s
    }

    #[test]
    fn root_is_a_chance_node_and_sampling_gives_a_playable_deal() {
        let g = game(25.0);
        assert_eq!(g.kind(&g.root()), NodeKind::Chance);
        let s = g.sample_chance(&g.root(), &mut SplitMix64::new(1));
        assert_eq!(g.kind(&s), NodeKind::Player(0), "small blind acts first");
    }

    #[test]
    fn random_deals_are_nine_distinct_cards() {
        let mut rng = SplitMix64::new(5);
        for _ in 0..1000 {
            let (hole, board) = random_deal(&mut rng);
            let mut all: Vec<Card> = hole.iter().flatten().copied().collect();
            all.extend(board);
            all.sort();
            all.dedup();
            assert_eq!(all.len(), 9);
        }
    }

    #[test]
    fn same_seed_same_deal() {
        let a = random_deal(&mut SplitMix64::new(42));
        let b = random_deal(&mut SplitMix64::new(42));
        assert_eq!(a, b);
    }

    #[test]
    fn folds_cost_the_blinds() {
        let g = game(25.0);
        let deal = || g.deal_state(two("As Ad"), two("Kc Kd"), five("2c 3d 7h 9s Jc"));
        // The small blind folds: -0.5 bb for player 0.
        let s = play(&g, deal(), &[Action::Fold]);
        assert_eq!(g.kind(&s), NodeKind::Terminal);
        assert_eq!(g.utility(&s), -0.5);
        // The big blind folds to a 3 bb open: player 0 wins the 1 bb blind.
        let open = Action::Raise {
            size: Size::Open,
            to: 300,
        };
        let s = play(&g, deal(), &[open, Action::Fold]);
        assert_eq!(g.utility(&s), 1.0);
    }

    #[test]
    fn all_in_showdown_pays_the_whole_stack() {
        let g = game(10.0);
        let shove = Action::Raise {
            size: Size::AllIn,
            to: 1000,
        };
        // Aces beat kings on a harmless board: +10 bb for player 0.
        let s = g.deal_state(two("As Ad"), two("Kc Kd"), five("2c 3d 7h 9s Jc"));
        let s = play(&g, s, &[shove, Action::Call]);
        assert_eq!(g.kind(&s), NodeKind::Terminal);
        assert_eq!(g.utility(&s), 10.0);
        // Swap the hands: -10 bb.
        let s = g.deal_state(two("Kc Kd"), two("As Ad"), five("2c 3d 7h 9s Jc"));
        let s = play(&g, s, &[shove, Action::Call]);
        assert_eq!(g.utility(&s), -10.0);
        // A royal flush on the board splits the pot: 0.
        let s = g.deal_state(two("2c 3d"), two("4c 5d"), five("As Ks Qs Js Ts"));
        let s = play(&g, s, &[shove, Action::Call]);
        assert_eq!(g.utility(&s), 0.0);
    }

    #[test]
    fn a_player_never_sees_the_opponents_cards() {
        let g = game(25.0);
        let board = five("2c 3d 7h 9s Jc");
        let a = g.deal_state(two("As Ad"), two("Kc Kd"), board);
        let b = g.deal_state(two("As Ad"), two("7c 8d"), board);
        // Walk the same betting path in both deals, up to the river.
        let path = [Action::Call, Action::Check, Action::Check, Action::Check];
        let (mut sa, mut sb) = (a, b);
        for step in 0..=path.len() {
            if step > 0 {
                sa = play(&g, sa, &path[step - 1..step]);
                sb = play(&g, sb, &path[step - 1..step]);
            }
            if g.kind(&sa) == NodeKind::Terminal {
                break;
            }
            // Player 0 has identical cards in both deals: identical infosets.
            assert_eq!(g.infoset(&sa, 0), g.infoset(&sb, 0), "step {step}");
        }
    }

    #[test]
    fn every_infoset_has_one_action_count_over_many_random_hands() {
        for stack in [5.0, 25.0, 60.0] {
            let g = game(stack);
            let mut rng = SplitMix64::new(9);
            let mut seen: HashMap<HoldemKey, usize> = HashMap::new();
            for _ in 0..300 {
                let mut s = g.sample_chance(&g.root(), &mut rng);
                while let NodeKind::Player(p) = g.kind(&s) {
                    let n = g.action_count(&s);
                    let key = g.infoset(&s, p);
                    let known = seen.entry(key).or_insert(n);
                    assert_eq!(*known, n, "stack {stack}");
                    s = g.apply(&s, rng.next_below(n));
                }
                let u = g.utility(&s);
                assert!(u.abs() <= stack, "payoff {u} exceeds the stack {stack}");
            }
        }
    }

    #[test]
    fn every_infoset_bucket_is_in_range_for_its_street() {
        let g = game(25.0);
        let scheme = BucketScheme::default();
        let mut rng = SplitMix64::new(11);
        for _ in 0..200 {
            let mut s = g.sample_chance(&g.root(), &mut rng);
            while let NodeKind::Player(p) = g.kind(&s) {
                let key = g.infoset(&s, p);
                let street = s.betting().street();
                assert!((key.bucket as usize) < scheme.bucket_count(street));
                s = g.apply(&s, rng.next_below(g.action_count(&s)));
            }
        }
    }

    #[test]
    fn mccfr_runs_on_the_poker_game_and_is_reproducible() {
        use poker_cfr::mccfr::Mccfr;
        let g = game(10.0);
        let run = |seed| {
            let mut m = Mccfr::new(&g, seed);
            m.run(300);
            let mut avg: Vec<_> = m.average_strategy().into_iter().collect();
            avg.sort_by(|a, b| a.0.cmp(&b.0));
            (m.infoset_count(), avg)
        };
        let (n1, a1) = run(7);
        let (n2, a2) = run(7);
        assert!(
            n1 > 100,
            "300 iterations should visit many infosets, got {n1}"
        );
        assert_eq!(n1, n2);
        assert_eq!(a1, a2, "same seed must give the same strategy");
    }
}
