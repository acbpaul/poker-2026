//! The interface every strategy implements, plus loops that play hands and tournaments with bots.

use std::fmt;

use crate::hand::{Action, ActionError, Hand, LegalActions};
use crate::observation::Observation;
use crate::tournament::{Tournament, TournamentError};

/// A poker player. Solver strategies, heuristics and neural agents all
/// implement this one trait, so they are interchangeable in the arena.
pub trait Bot {
    fn name(&self) -> String;

    /// Chooses an action. `legal` says what is allowed; anything else is an error.
    fn act(&mut self, obs: &Observation, legal: &LegalActions) -> Action;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayError {
    /// One bot is needed per seat.
    WrongBotCount {
        expected: usize,
        got: usize,
    },
    /// A bot returned an action the engine rejected. This is a bug in the bot.
    IllegalAction {
        seat: usize,
        action: Action,
        error: ActionError,
    },
    Tournament(TournamentError),
}

impl fmt::Display for PlayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlayError::WrongBotCount { expected, got } => {
                write!(f, "expected {expected} bots (one per seat), got {got}")
            }
            PlayError::IllegalAction {
                seat,
                action,
                error,
            } => {
                write!(f, "seat {seat} played {action:?}: {error}")
            }
            PlayError::Tournament(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for PlayError {}

/// Plays a hand to the end. `bots[seat]` plays that seat.
pub fn play_hand(hand: &mut Hand, bots: &mut [Box<dyn Bot>]) -> Result<(), PlayError> {
    if bots.len() != hand.seat_count() {
        return Err(PlayError::WrongBotCount {
            expected: hand.seat_count(),
            got: bots.len(),
        });
    }
    while let Some(seat) = hand.current_player() {
        let legal = hand
            .legal_actions()
            .expect("a player to act always has legal actions");
        let obs = Observation::new(hand, seat).expect("the player to act always holds cards");
        let action = bots[seat].act(&obs, &legal);
        hand.apply(action)
            .map_err(|error| PlayError::IllegalAction {
                seat,
                action,
                error,
            })?;
    }
    Ok(())
}

/// Plays a tournament to the end, one hand after another.
pub fn play_tournament(
    tournament: &mut Tournament,
    bots: &mut [Box<dyn Bot>],
) -> Result<(), PlayError> {
    while !tournament.is_over() {
        let mut hand = tournament.next_hand().map_err(PlayError::Tournament)?;
        play_hand(&mut hand, bots)?;
        tournament
            .record_hand(&hand)
            .map_err(PlayError::Tournament)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deck::Deck;
    use crate::hand::HandConfig;
    use crate::tournament::{BlindSchedule, LevelAdvance, TournamentConfig};

    /// Checks when free, calls otherwise.
    struct Passive;

    impl Bot for Passive {
        fn name(&self) -> String {
            "passive".to_string()
        }
        fn act(&mut self, _obs: &Observation, legal: &LegalActions) -> Action {
            if legal.check {
                Action::Check
            } else {
                Action::Call
            }
        }
    }

    /// Always folds, even when that is illegal.
    struct AlwaysFold;

    impl Bot for AlwaysFold {
        fn name(&self) -> String {
            "always-fold".to_string()
        }
        fn act(&mut self, _obs: &Observation, _legal: &LegalActions) -> Action {
            Action::Fold
        }
    }

    fn two_bots<A: Bot + 'static, B: Bot + 'static>(a: A, b: B) -> Vec<Box<dyn Bot>> {
        vec![Box::new(a), Box::new(b)]
    }

    fn heads_up_hand() -> Hand {
        let config = HandConfig {
            small_blind: 50,
            big_blind: 100,
            ante: 0,
        };
        Hand::new(config, 0, &[1000, 1000], Deck::from_seed(3)).unwrap()
    }

    #[test]
    fn plays_a_hand_to_the_end() {
        let mut hand = heads_up_hand();
        play_hand(&mut hand, &mut two_bots(Passive, Passive)).unwrap();
        assert!(hand.is_over());
    }

    #[test]
    fn rejects_the_wrong_number_of_bots() {
        let mut hand = heads_up_hand();
        let mut bots: Vec<Box<dyn Bot>> = vec![Box::new(Passive)];
        assert_eq!(
            play_hand(&mut hand, &mut bots),
            Err(PlayError::WrongBotCount {
                expected: 2,
                got: 1
            })
        );
    }

    #[test]
    fn illegal_actions_are_reported_not_fixed() {
        // Seat 0 (small blind) folds legally. Make seat 1 (big blind) the one
        // that errs by having both players call first.
        let mut hand = heads_up_hand();
        let mut bots = two_bots(Passive, AlwaysFold);
        // Preflop: seat 0 calls, then seat 1 can check but AlwaysFold tries to fold.
        let result = play_hand(&mut hand, &mut bots);
        assert_eq!(
            result,
            Err(PlayError::IllegalAction {
                seat: 1,
                action: Action::Fold,
                error: ActionError::FoldNotAllowed
            })
        );
    }

    #[test]
    fn plays_a_whole_tournament() {
        let config = TournamentConfig::equal_stacks(
            2,
            500,
            BlindSchedule::classic(),
            LevelAdvance::EveryHands(5),
            9,
        );
        let mut tournament = Tournament::new(config).unwrap();
        play_tournament(&mut tournament, &mut two_bots(Passive, Passive)).unwrap();
        assert!(tournament.is_over());
        assert!(tournament.winner().is_some());
    }
}
