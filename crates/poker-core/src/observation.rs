//! What one player is allowed to see: his own cards plus public information.
//! Nothing about opponents' hole cards or the undealt deck is included.

use crate::Chips;
use crate::card::Card;
use crate::hand::{Action, Event, Hand, HandConfig, Street};

/// One action everyone saw (public information).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionRecord {
    pub seat: usize,
    pub street: Street,
    pub action: Action,
    /// Chips this action added to the pot.
    pub amount: Chips,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observation {
    pub seat: usize,
    pub hole: [Card; 2],
    pub board: Vec<Card>,
    pub street: Street,
    pub button: usize,
    pub small_blind_seat: usize,
    pub big_blind_seat: usize,
    pub config: HandConfig,
    pub pot: Chips,
    pub current_bet: Chips,
    /// Chips behind, per seat (public: everyone can see stack sizes).
    pub stacks: Vec<Chips>,
    /// Chips each seat has put in on the current street.
    pub street_bets: Vec<Chips>,
    /// True for seats that folded or are not in the hand.
    pub folded: Vec<bool>,
    /// Every action so far this hand, in order.
    pub actions: Vec<ActionRecord>,
}

impl Observation {
    /// The view from `seat`. `None` if that seat holds no cards in this hand.
    pub fn new(hand: &Hand, seat: usize) -> Option<Observation> {
        if seat >= hand.seat_count() {
            return None;
        }
        let hole = hand.hole(seat)?;
        let n = hand.seat_count();

        let actions: Vec<ActionRecord> = hand
            .events()
            .iter()
            .filter_map(|event| match event {
                Event::Acted {
                    seat: who,
                    street,
                    action,
                    amount,
                } => Some(ActionRecord {
                    seat: *who,
                    street: *street,
                    action: *action,
                    amount: *amount,
                }),
                _ => None,
            })
            .collect();

        Some(Observation {
            seat,
            hole,
            board: hand.board().to_vec(),
            street: hand.street(),
            button: hand.button(),
            small_blind_seat: hand.small_blind_seat(),
            big_blind_seat: hand.big_blind_seat(),
            config: hand.config(),
            pot: hand.pot_total(),
            current_bet: hand.current_bet(),
            stacks: (0..n).map(|s| hand.stack(s)).collect(),
            street_bets: (0..n).map(|s| hand.street_bet(s)).collect(),
            folded: (0..n).map(|s| hand.is_folded(s)).collect(),
            actions,
        })
    }

    /// Chips needed to match the current bet (before capping at my stack).
    pub fn to_call(&self) -> Chips {
        self.current_bet - self.street_bets[self.seat]
    }

    /// Opponents still in the hand (all-in players count).
    pub fn live_opponents(&self) -> usize {
        (0..self.stacks.len())
            .filter(|&s| s != self.seat && !self.folded[s])
            .count()
    }

    /// The most chips that can still change hands between me and the deepest
    /// live opponent: min(my chips, best opponent's chips), counting chips
    /// already bet this street.
    pub fn effective_stack(&self) -> Chips {
        let mine = self.stacks[self.seat] + self.street_bets[self.seat];
        let best_opponent = (0..self.stacks.len())
            .filter(|&s| s != self.seat && !self.folded[s])
            .map(|s| self.stacks[s] + self.street_bets[s])
            .max()
            .unwrap_or(0);
        mine.min(best_opponent)
    }

    /// `effective_stack` measured in big blinds.
    pub fn effective_stack_bb(&self) -> f64 {
        self.effective_stack() as f64 / self.config.big_blind as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::parse_cards;
    use crate::deck::Deck;

    fn hand_with(holes: [&str; 2], board: &str) -> Hand {
        let mut top = Vec::new();
        let parsed: Vec<Vec<Card>> = holes.iter().map(|h| parse_cards(h).unwrap()).collect();
        for round in 0..2 {
            for seat in 0..2 {
                top.push(parsed[seat][round]);
            }
        }
        top.extend(parse_cards(board).unwrap());
        let config = HandConfig {
            small_blind: 50,
            big_blind: 100,
            ante: 0,
        };
        Hand::new(config, 0, &[2000, 1000], Deck::stacked(&top).unwrap()).unwrap()
    }

    #[test]
    fn observation_hides_opponent_cards() {
        let board = "2c 7d 9h Js 3c";
        let mut a = hand_with(["As Ad", "Ks Kd"], board);
        let mut b = hand_with(["As Ad", "Qs Qd"], board); // only seat 1's cards differ
        for hand in [&mut a, &mut b] {
            hand.apply(crate::hand::Action::Call).unwrap();
        }
        // Seat 0's view is identical, so nothing about seat 1's cards leaks.
        assert_eq!(Observation::new(&a, 0), Observation::new(&b, 0));
        // Each seat does see its own cards.
        assert_ne!(Observation::new(&a, 1), Observation::new(&b, 1));
    }

    #[test]
    fn observation_reports_public_state() {
        let mut hand = hand_with(["As Ad", "Ks Kd"], "2c 7d 9h Js 3c");
        let obs = Observation::new(&hand, 0).unwrap();
        assert_eq!(obs.seat, 0);
        assert_eq!(
            obs.hole,
            [parse_cards("As").unwrap()[0], parse_cards("Ad").unwrap()[0]]
        );
        assert_eq!((obs.pot, obs.current_bet, obs.to_call()), (150, 100, 50));
        assert_eq!(obs.live_opponents(), 1);
        // Seat 0 has 2000 total, seat 1 has 1000 total: effective stack 1000 = 10 big blinds.
        assert_eq!(obs.effective_stack(), 1000);
        assert_eq!(obs.effective_stack_bb(), 10.0);
        assert!(obs.actions.is_empty());

        hand.apply(crate::hand::Action::RaiseTo(300)).unwrap();
        let obs = Observation::new(&hand, 1).unwrap();
        assert_eq!(obs.actions.len(), 1);
        assert_eq!(obs.actions[0].seat, 0);
        assert_eq!(obs.actions[0].amount, 250);
        assert_eq!(obs.to_call(), 200);
    }

    #[test]
    fn no_observation_for_seats_without_cards() {
        let config = HandConfig {
            small_blind: 50,
            big_blind: 100,
            ante: 0,
        };
        let hand = Hand::new(config, 0, &[1000, 0, 1000], Deck::from_seed(1)).unwrap();
        assert!(Observation::new(&hand, 1).is_none());
        assert!(Observation::new(&hand, 9).is_none());
        assert!(Observation::new(&hand, 0).is_some());
    }
}
