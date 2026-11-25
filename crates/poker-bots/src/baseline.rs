//! The baseline bots. None of them is strong; they are opponents and yardsticks.

use poker_core::Chips;
use poker_core::bot::Bot;
use poker_core::eval::HandCategory;
use poker_core::fast;
use poker_core::hand::{Action, LegalActions, Street};
use poker_core::observation::Observation;
use poker_core::rng::SplitMix64;

use crate::heuristics::chen_score;

// ---------------------------------------------------------------------------
// Small helpers shared by the bots
// ---------------------------------------------------------------------------

/// Check if free, otherwise call.
fn call_or_check(legal: &LegalActions) -> Action {
    if legal.check {
        Action::Check
    } else {
        Action::Call
    }
}

/// Check if free, otherwise fold.
fn fold_or_check(legal: &LegalActions) -> Action {
    if legal.check {
        Action::Check
    } else {
        Action::Fold
    }
}

/// Raise to `target` (clamped into the legal range), or `fallback` if raising is not allowed.
/// Passing `Chips::MAX` as the target means "all-in".
fn raise_or(legal: &LegalActions, target: Chips, fallback: Action) -> Action {
    match legal.raise {
        Some(range) => Action::RaiseTo(target.clamp(range.min_to, range.max_to)),
        None => fallback,
    }
}

// ---------------------------------------------------------------------------
// RandomBot
// ---------------------------------------------------------------------------

/// Picks uniformly among the legal action types; raises go to the minimum,
/// the maximum, or a random amount in between. Reproducible from its seed.
pub struct RandomBot {
    rng: SplitMix64,
}

impl RandomBot {
    pub fn new(seed: u64) -> RandomBot {
        RandomBot {
            rng: SplitMix64::new(seed),
        }
    }
}

impl Bot for RandomBot {
    fn name(&self) -> String {
        "random".to_string()
    }

    fn act(&mut self, _obs: &Observation, legal: &LegalActions) -> Action {
        let mut options = Vec::new();
        if legal.fold {
            options.push(Action::Fold);
        }
        if legal.check {
            options.push(Action::Check);
        }
        if legal.call.is_some() {
            options.push(Action::Call);
        }
        if let Some(range) = legal.raise {
            options.push(Action::RaiseTo(
                self.rng.range_inclusive(range.min_to, range.max_to),
            ));
            options.push(Action::RaiseTo(range.min_to));
            options.push(Action::RaiseTo(range.max_to));
        }
        // Either fold or check is always legal, so `options` is never empty.
        options[self.rng.below(options.len() as u64) as usize]
    }
}

// ---------------------------------------------------------------------------
// CallingStation
// ---------------------------------------------------------------------------

/// Never folds and never raises: checks when free, calls anything.
pub struct CallingStation;

impl Bot for CallingStation {
    fn name(&self) -> String {
        "calling-station".to_string()
    }

    fn act(&mut self, _obs: &Observation, legal: &LegalActions) -> Action {
        call_or_check(legal)
    }
}

// ---------------------------------------------------------------------------
// Shover
// ---------------------------------------------------------------------------

/// Goes all-in whenever it can, otherwise calls. A yardstick for how well a
/// strategy handles extreme aggression.
pub struct Shover;

impl Bot for Shover {
    fn name(&self) -> String {
        "shover".to_string()
    }

    fn act(&mut self, _obs: &Observation, legal: &LegalActions) -> Action {
        raise_or(legal, Chips::MAX, call_or_check(legal))
    }
}

// ---------------------------------------------------------------------------
// TightAggressive
// ---------------------------------------------------------------------------

/// A simple tight-aggressive heuristic:
/// - Preflop: plays hands by Chen score. With 10 big blinds or fewer it
///   shoves or folds. It raises 3x the big blind to open, and continues
///   against raises only with strong hands.
/// - Postflop: looks only at its made-hand category. Two pair or better
///   bets two thirds of the pot, a pair plays cheaply, high card gives up.
pub struct TightAggressive;

impl Bot for TightAggressive {
    fn name(&self) -> String {
        "tight-aggressive".to_string()
    }

    fn act(&mut self, obs: &Observation, legal: &LegalActions) -> Action {
        if obs.street == Street::Preflop {
            preflop(obs, legal)
        } else {
            postflop(obs, legal)
        }
    }
}

fn preflop(obs: &Observation, legal: &LegalActions) -> Action {
    let score = chen_score(obs.hole);
    let big_blind = obs.config.big_blind;
    let heads_up = obs.live_opponents() == 1;
    let facing_raise = obs.current_bet > big_blind;
    let short_stacked = obs.effective_stack_bb() <= 10.0;
    // Heads-up the blinds come around constantly, so we play more hands.
    let play_threshold = if heads_up { 5 } else { 8 };

    if facing_raise {
        // Continue only with strong hands: re-raise the best, call the good.
        return if score >= 12 {
            raise_or(legal, obs.current_bet * 3, call_or_check(legal))
        } else if score >= 9 {
            call_or_check(legal)
        } else {
            fold_or_check(legal)
        };
    }

    if score < play_threshold {
        return fold_or_check(legal);
    }
    if short_stacked {
        // Push/fold zone: all-in with anything playable.
        raise_or(legal, Chips::MAX, call_or_check(legal))
    } else {
        raise_or(legal, big_blind * 3, call_or_check(legal))
    }
}

fn postflop(obs: &Observation, legal: &LegalActions) -> Action {
    let mut cards = obs.hole.to_vec();
    cards.extend_from_slice(&obs.board);
    let category = fast::evaluate(&cards).category();

    match category {
        // Nothing: give up unless checking is free.
        HandCategory::HighCard => fold_or_check(legal),
        // A pair: pot control. Check, and call only modest bets.
        HandCategory::Pair => {
            if legal.check {
                Action::Check
            } else {
                match legal.call {
                    Some(call) if call * 2 <= obs.pot => Action::Call,
                    _ => Action::Fold,
                }
            }
        }
        // Two pair or better: bet (or raise to) two thirds of the pot over the current bet.
        _ => raise_or(
            legal,
            obs.current_bet + obs.pot * 2 / 3,
            call_or_check(legal),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use poker_core::bot::{play_hand, play_tournament};
    use poker_core::card::{Card, parse_cards};
    use poker_core::deck::Deck;
    use poker_core::hand::{Hand, HandConfig};
    use poker_core::tournament::{
        BlindSchedule, LevelAdvance, Speed, Tournament, TournamentConfig,
    };

    /// A heads-up hand (button and small blind = seat 0) with chosen hole cards
    /// and board, blinds 50/100.
    fn heads_up(stacks: [Chips; 2], holes: [&str; 2], board: &str) -> Hand {
        let parsed: Vec<Vec<Card>> = holes.iter().map(|h| parse_cards(h).unwrap()).collect();
        let mut top = Vec::new();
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
        Hand::new(config, 0, &stacks, Deck::stacked(&top).unwrap()).unwrap()
    }

    /// What `bot` would do right now for the player to act.
    fn decision(bot: &mut impl Bot, hand: &Hand) -> Action {
        let seat = hand.current_player().unwrap();
        let obs = Observation::new(hand, seat).unwrap();
        bot.act(&obs, &hand.legal_actions().unwrap())
    }

    const BOARD: &str = "Kh 7d 2c Js 3c";

    #[test]
    fn tight_aggressive_preflop_opening() {
        // 20 big blinds deep.
        let strong = heads_up([2000, 2000], ["As Ad", "7h 2s"], BOARD);
        assert_eq!(
            decision(&mut TightAggressive, &strong),
            Action::RaiseTo(300)
        );

        let trash = heads_up([2000, 2000], ["7c 2d", "As Ad"], BOARD);
        assert_eq!(decision(&mut TightAggressive, &trash), Action::Fold);

        // 8 big blinds deep: push/fold, so a playable hand shoves all-in.
        let short = heads_up([800, 800], ["As Ad", "7h 2s"], BOARD);
        assert_eq!(decision(&mut TightAggressive, &short), Action::RaiseTo(800));
    }

    #[test]
    fn tight_aggressive_facing_a_raise() {
        // Seat 0 raises to 300; seat 1 (big blind) decides, 20 big blinds deep.
        let play = |hole: &str| {
            let mut hand = heads_up([2000, 2000], ["As Ad", hole], BOARD);
            hand.apply(Action::RaiseTo(300)).unwrap();
            decision(&mut TightAggressive, &hand)
        };
        assert_eq!(play("Ks Kd"), Action::RaiseTo(900)); // re-raise to 3x
        assert_eq!(play("Ts Td"), Action::Call);
        assert_eq!(play("Qs Jd"), Action::Fold);
    }

    #[test]
    fn tight_aggressive_postflop() {
        let play = |hole: &str, board: &str| {
            let mut hand = heads_up([2000, 2000], ["As Ad", hole], board);
            hand.apply(Action::Call).unwrap(); // seat 0 limps
            hand.apply(Action::Check).unwrap(); // seat 1 checks; the flop comes
            assert_eq!(hand.current_player(), Some(1));
            decision(&mut TightAggressive, &hand)
        };
        // Trip kings: bet two thirds of the 200-chip pot.
        assert_eq!(play("Ks Kd", BOARD), Action::RaiseTo(133));
        // Nothing: check.
        assert_eq!(play("Jd 9d", BOARD), Action::Check);
    }

    #[test]
    fn shover_and_calling_station_basics() {
        let hand = heads_up([2000, 2000], ["As Ad", "7h 2s"], BOARD);
        assert_eq!(decision(&mut Shover, &hand), Action::RaiseTo(2000));
        assert_eq!(decision(&mut CallingStation, &hand), Action::Call);
    }

    fn all_baselines(seed: u64) -> Vec<Box<dyn Bot>> {
        vec![
            Box::new(RandomBot::new(seed)),
            Box::new(CallingStation),
            Box::new(Shover),
            Box::new(TightAggressive),
        ]
    }

    /// Every pairing and several table sizes, many seeds: no bot may ever
    /// return an illegal action (play_tournament would report an error).
    #[test]
    fn baselines_play_complete_tournaments() {
        for seed in 0..20u64 {
            for seats in 2..=4usize {
                for advance in [
                    LevelAdvance::EveryHands(5),
                    LevelAdvance::from_speed(Speed::Turbo),
                ] {
                    // Rotate which bot sits where, so every position gets exercised.
                    let mut bots = all_baselines(seed);
                    bots.rotate_left((seed as usize) % 4);
                    bots.truncate(seats);

                    let config = TournamentConfig::equal_stacks(
                        seats,
                        500,
                        BlindSchedule::classic(),
                        advance,
                        seed,
                    );
                    let mut tournament = Tournament::new(config).unwrap();
                    play_tournament(&mut tournament, &mut bots).unwrap();

                    assert!(tournament.is_over());
                    let winner = tournament.winner().unwrap();
                    assert_eq!(tournament.stacks()[winner], 500 * seats as Chips);
                }
            }
        }
    }

    #[test]
    fn calling_stations_never_fold_or_raise() {
        let config = HandConfig {
            small_blind: 50,
            big_blind: 100,
            ante: 0,
        };
        for seed in 0..50 {
            let mut hand = Hand::new(config, 0, &[1000, 1000], Deck::from_seed(seed)).unwrap();
            let mut bots: Vec<Box<dyn Bot>> =
                vec![Box::new(CallingStation), Box::new(CallingStation)];
            play_hand(&mut hand, &mut bots).unwrap();
            for event in hand.events() {
                if let poker_core::hand::Event::Acted { action, .. } = event {
                    assert!(matches!(action, Action::Check | Action::Call));
                }
            }
        }
    }

    #[test]
    fn random_bot_is_reproducible_from_its_seed() {
        let run = |bot_seed: u64| {
            let config = TournamentConfig::equal_stacks(
                3,
                500,
                BlindSchedule::classic(),
                LevelAdvance::EveryHands(5),
                1,
            );
            let mut tournament = Tournament::new(config).unwrap();
            let mut bots: Vec<Box<dyn Bot>> = vec![
                Box::new(RandomBot::new(bot_seed)),
                Box::new(RandomBot::new(bot_seed + 1)),
                Box::new(RandomBot::new(bot_seed + 2)),
            ];
            play_tournament(&mut tournament, &mut bots).unwrap();
            (tournament.hands_played(), tournament.stacks().to_vec())
        };
        assert_eq!(run(5), run(5));
        assert_ne!(run(5), run(6));
    }
}
