//! Leduc poker: 6 cards (3 ranks x 2 suits), ante 1, two betting rounds
//! (raise size 2 preflop, 4 after the board card), at most two raises per
//! round, one public board card. Pair beats high card. Known: 288 infosets.
//! It is the smallest game with the structures poker needs (private card,
//! public card, several rounds), so it is the real test of the solvers.

use crate::game::{Game, NodeKind};

pub struct Leduc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    DealP0,
    DealP1,
    Betting,
    DealBoard,
    Over,
}

#[derive(Clone, Debug)]
pub struct LeducState {
    phase: Phase,
    cards: Vec<u8>,
    board: Option<u8>,
    committed: [i32; 2],
    round: u8,
    turn: usize,
    raises: u8,
    acted: u8,
    history: String,
    folder: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Act {
    Fold,
    Call,
    Raise,
}

impl Leduc {
    fn used(s: &LeducState) -> Vec<u8> {
        let mut u = s.cards.clone();
        u.extend(s.board);
        u
    }

    fn legal(s: &LeducState) -> Vec<Act> {
        let diff = s.committed[1 - s.turn] - s.committed[s.turn];
        let mut acts = Vec::new();
        if diff > 0 {
            acts.push(Act::Fold);
        }
        acts.push(Act::Call); // check when diff == 0
        if s.raises < 2 {
            acts.push(Act::Raise);
        }
        acts
    }
}

impl Game for Leduc {
    type State = LeducState;
    type Key = String;

    fn root(&self) -> LeducState {
        LeducState {
            phase: Phase::DealP0,
            cards: Vec::new(),
            board: None,
            committed: [1, 1],
            round: 0,
            turn: 0,
            raises: 0,
            acted: 0,
            history: String::new(),
            folder: None,
        }
    }

    fn kind(&self, s: &LeducState) -> NodeKind {
        match s.phase {
            Phase::DealP0 | Phase::DealP1 | Phase::DealBoard => NodeKind::Chance,
            Phase::Over => NodeKind::Terminal,
            Phase::Betting => NodeKind::Player(s.turn),
        }
    }

    fn action_count(&self, s: &LeducState) -> usize {
        match s.phase {
            Phase::Betting => Self::legal(s).len(),
            _ => 6 - Self::used(s).len(),
        }
    }

    fn chance_probs(&self, s: &LeducState) -> Vec<f64> {
        let n = self.action_count(s);
        vec![1.0 / n as f64; n]
    }

    fn apply(&self, s: &LeducState, i: usize) -> LeducState {
        let mut next = s.clone();
        if s.phase != Phase::Betting {
            let card = (0..6u8)
                .filter(|c| !Self::used(s).contains(c))
                .nth(i)
                .unwrap();
            match s.phase {
                Phase::DealP0 => {
                    next.cards.push(card);
                    next.phase = Phase::DealP1;
                }
                Phase::DealP1 => {
                    next.cards.push(card);
                    next.phase = Phase::Betting;
                }
                _ => {
                    next.board = Some(card);
                    next.phase = Phase::Betting;
                    next.round = 1;
                    next.turn = 0;
                    next.raises = 0;
                    next.acted = 0;
                }
            }
            return next;
        }
        let turn = s.turn;
        let diff = s.committed[1 - turn] - s.committed[turn];
        match Self::legal(s)[i] {
            Act::Fold => {
                next.phase = Phase::Over;
                next.history.push('f');
                next.folder = Some(turn);
            }
            Act::Call => {
                next.committed[turn] += diff;
                // A call that answers a raise, or the second check, ends the round.
                if diff > 0 || s.acted >= 1 {
                    if s.round == 0 {
                        next.phase = Phase::DealBoard;
                        next.history.push_str("c/");
                    } else {
                        next.phase = Phase::Over;
                        next.history.push('c');
                    }
                } else {
                    next.turn = 1 - turn;
                    next.acted += 1;
                    next.history.push('c');
                }
            }
            Act::Raise => {
                let size = if s.round == 0 { 2 } else { 4 };
                next.committed[turn] += diff + size;
                next.turn = 1 - turn;
                next.raises += 1;
                next.acted += 1;
                next.history.push('r');
            }
        }
        next
    }

    fn utility(&self, s: &LeducState) -> f64 {
        if let Some(f) = s.folder {
            return if f == 0 {
                -s.committed[0]
            } else {
                s.committed[1]
            } as f64;
        }
        let board_rank = s.board.expect("showdown needs the board") / 2;
        // (pairs the board?, rank): tuple comparison does exactly "pair first".
        let strength = |p: usize| (s.cards[p] / 2 == board_rank, s.cards[p] / 2);
        let (a, b) = (strength(0), strength(1));
        if a > b {
            s.committed[1] as f64
        } else if a < b {
            -s.committed[0] as f64
        } else {
            0.0
        }
    }

    fn infoset(&self, s: &LeducState, player: usize) -> String {
        let board = s.board.map_or("-".to_string(), |b| (b / 2).to_string());
        format!("{}:{}|{}|{}", player, s.cards[player] / 2, board, s.history)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::best_response::{count_infosets, exploitability, game_value};
    use crate::cfr::{Cfr, Variant};
    use crate::mccfr::Mccfr;

    #[test]
    fn has_288_infosets() {
        assert_eq!(count_infosets(&Leduc), 288);
    }

    #[test]
    fn cfr_plus_converges_and_beats_vanilla() {
        let mut plus = Cfr::new(&Leduc, Variant::Plus);
        plus.run(800);
        let st = plus.average_strategy();
        let e_plus = exploitability(&Leduc, &st);
        assert!(e_plus < 2e-3, "CFR+ {e_plus}");
        // Known value of Leduc for player 0 is about -0.0856.
        assert!((game_value(&Leduc, &st) + 0.0856).abs() < 2e-3);

        let mut vanilla = Cfr::new(&Leduc, Variant::Vanilla);
        vanilla.run(400);
        let e_vanilla = exploitability(&Leduc, &vanilla.average_strategy());
        assert!(e_vanilla < 0.2, "vanilla {e_vanilla}");
        assert!(e_plus < e_vanilla);
    }

    #[test]
    fn mccfr_improves_with_iterations() {
        let mut m = Mccfr::new(&Leduc, 2);
        m.run(20_000);
        let early = exploitability(&Leduc, &m.average_strategy());
        m.run(280_000);
        let late = exploitability(&Leduc, &m.average_strategy());
        assert_eq!(m.infoset_count(), 288);
        assert!(late < early, "early {early} late {late}");
        assert!(late < 0.1, "late {late}");
    }
}
