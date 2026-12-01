//! Rebuilding the abstract betting state from a real hand.
//!
//! The blueprint's strategy is indexed by ABSTRACT histories ("SB opened to
//! 3 bb, BB called"), but the real hand can contain any sizes. Before every
//! decision the bot replays the real actions it observed, translating each one
//! into the abstract game:
//!
//! - fold, check and call map one to one;
//! - a real all-in is the abstract all-in, whatever its size (this is also how
//!   a 12 bb shove in a tournament is read by the 25 bb blueprint);
//! - any other raise goes through the pseudo-harmonic mapping (`translate`),
//!   comparing POT FRACTIONS of the real raise and of the abstract raises;
//! - the bot's OWN actions are not re-translated: the bot remembers which
//!   abstract action it chose and replays exactly that.
//!
//! Why replay from scratch instead of updating a stored state: the
//! observation already contains the whole public history, so a replay cannot
//! drift out of step with the real hand. The only thing that must be stored
//! between decisions is randomness (the coin flips of the mapping), otherwise
//! a replay could read the same real raise differently the second time. The
//! caller passes those numbers in (`draws`), which also keeps this module pure
//! and testable.
//!
//! "Detached": the abstract hand can END while the real one goes on. Example:
//! the opponent raises to 12 bb, the mapping reads it as all-in, we call; the
//! abstract hand is now at showdown, but real chips are still behind. From
//! then on there is no infoset to look up; the bot handles it (check or call,
//! never fold; agreed design). Because the tree's third raise on a street is
//! always all-in and checks/calls map exactly, an abstract all-in that was not
//! a real all-in is the only way this can happen.

use poker_abstraction::betting::{Action as AbsAction, BettingConfig, BettingState, Size};
use poker_core::Chips;
use poker_core::hand::{Action, Street};
use poker_core::observation::Observation;

use crate::translate::{map_raise, raise_fraction};

/// Abstract player index of a real seat: 0 = small blind (button), 1 = big blind.
pub fn player_of(obs: &Observation, seat: usize) -> usize {
    if seat == obs.small_blind_seat { 0 } else { 1 }
}

/// Each player's stack at the start of the hand (indexed by abstract player),
/// reconstructed as chips behind now + chips put in. Assumes no antes and fully
/// posted blinds; the bot only replays hands where both hold. Real stacks may
/// differ; the effective stack is the smaller one.
pub fn start_stacks(obs: &Observation) -> [Chips; 2] {
    let mut put_in = [obs.config.small_blind, obs.config.big_blind];
    for r in &obs.actions {
        put_in[player_of(obs, r.seat)] += r.amount;
    }
    let behind = [
        obs.stacks[obs.small_blind_seat],
        obs.stacks[obs.big_blind_seat],
    ];
    [behind[0] + put_in[0], behind[1] + put_in[1]]
}

/// The result of a replay.
#[derive(Clone, Debug)]
pub enum Replay {
    /// The abstract state where the player to act now must decide.
    InTree(BettingState),
    /// The abstract hand ended (or stopped matching) but the real one goes on.
    Detached,
}

/// Pot fractions of the abstract raises available at `s`, with the actions.
/// Sizes come out strictly increasing because the betting tree merges equal
/// amounts and sorts by amount.
pub fn abstract_raises(s: &BettingState) -> Vec<(AbsAction, f64)> {
    let committed = s.committed();
    let pot = committed[0] + committed[1];
    // Both players had put in the same amount when the street began.
    let half = s.street_start_pot() / 2;
    let street_bet = [committed[0] - half, committed[1] - half];
    let current = street_bet[0].max(street_bet[1]);
    let p = s.to_act();
    s.legal_actions()
        .into_iter()
        .filter_map(|a| match a {
            AbsAction::Raise { to, .. } => {
                Some((a, raise_fraction(pot, current, street_bet[p], to)))
            }
            _ => None,
        })
        .collect()
}

/// Running real betting state, enough to measure a raise as a pot fraction.
struct RealBetting {
    street: Street,
    street_bet: [i64; 2],
    current_bet: i64,
    pot: i64,
    behind: [i64; 2],
}

/// Replays `obs.actions` in the abstract game.
///
/// - `draws[i]`: the uniform random number for record `i` (only used if that
///   record is an opponent's non-all-in raise). Must cover every record.
/// - `own[i]`: the abstract action the bot itself chose for record `i`.
pub fn replay(
    obs: &Observation,
    cfg: BettingConfig,
    draws: &[f64],
    own: &[Option<AbsAction>],
) -> Replay {
    assert!(
        draws.len() >= obs.actions.len(),
        "one draw per action record"
    );
    let start = start_stacks(obs);
    let (sb, bb) = (obs.config.small_blind as i64, obs.config.big_blind as i64);
    let mut real = RealBetting {
        street: Street::Preflop,
        street_bet: [sb, bb],
        current_bet: bb,
        pot: sb + bb,
        behind: [start[0] as i64 - sb, start[1] as i64 - bb],
    };
    let mut state = BettingState::new(cfg);

    for (i, r) in obs.actions.iter().enumerate() {
        if state.terminal().is_some() {
            return Replay::Detached;
        }
        if r.street != real.street {
            real.street = r.street;
            real.street_bet = [0, 0];
            real.current_bet = 0;
        }
        let p = player_of(obs, r.seat);
        if state.to_act() != p {
            return Replay::Detached; // cannot happen with heads-up rules; be safe
        }
        let amount = r.amount as i64;

        let abstract_action = match own.get(i).copied().flatten() {
            Some(mine) => Some(mine),
            None => match r.action {
                Action::Fold => Some(AbsAction::Fold),
                Action::Check => Some(AbsAction::Check),
                Action::Call => Some(AbsAction::Call),
                Action::RaiseTo(to) => {
                    let raises = abstract_raises(&state);
                    if raises.is_empty() {
                        None
                    } else if amount == real.behind[p] {
                        // A real all-in is the abstract all-in (always the
                        // largest raise in the menu).
                        raises.last().map(|(a, _)| *a)
                    } else {
                        let x = raise_fraction(
                            real.pot,
                            real.current_bet,
                            real.street_bet[p],
                            to as i64,
                        );
                        let sizes: Vec<f64> = raises.iter().map(|(_, f)| *f).collect();
                        Some(raises[map_raise(&sizes, x, draws[i])].0)
                    }
                }
            },
        };
        let Some(a) = abstract_action else {
            return Replay::Detached;
        };
        if !state.legal_actions().contains(&a) {
            return Replay::Detached;
        }
        state = state.apply(a);

        real.street_bet[p] += amount;
        real.pot += amount;
        real.behind[p] -= amount;
        if let Action::RaiseTo(to) = r.action {
            real.current_bet = to as i64;
        }
    }

    // The player asked to act must be the abstract player to act, on the same
    // street, in a hand that is still going.
    let street = match obs.street {
        Street::Preflop => 0,
        Street::Flop => 1,
        Street::Turn => 2,
        Street::River => 3,
    };
    if state.terminal().is_some()
        || state.to_act() != player_of(obs, obs.seat)
        || state.street() != street
    {
        return Replay::Detached;
    }
    Replay::InTree(state)
}

/// Is this abstract action the all-in of its node?
pub fn is_all_in(a: AbsAction) -> bool {
    matches!(
        a,
        AbsAction::Raise {
            size: Size::AllIn,
            ..
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use poker_core::card::{Card, parse_cards};
    use poker_core::deck::Deck;
    use poker_core::hand::{Hand, HandConfig};

    const CFG: HandConfig = HandConfig {
        small_blind: 50,
        big_blind: 100,
        ante: 0,
    };

    fn abs_cfg() -> BettingConfig {
        BettingConfig::heads_up(25.0)
    }

    /// Heads-up hand, seat 0 = button = small blind, known cards.
    fn hand(stacks: [Chips; 2]) -> Hand {
        let top: Vec<Card> = parse_cards("As Kc Ad Kd 2c 7d 9h Js 3c").unwrap();
        Hand::new(CFG, 0, &stacks, Deck::stacked(&top).unwrap()).unwrap()
    }

    fn play(h: &mut Hand, actions: &[Action]) {
        for a in actions {
            h.apply(*a).unwrap();
        }
    }

    fn obs(h: &Hand) -> Observation {
        Observation::new(h, h.current_player().unwrap()).unwrap()
    }

    fn history(r: Replay) -> String {
        match r {
            Replay::InTree(s) => s.history().to_string(),
            Replay::Detached => "DETACHED".to_string(),
        }
    }

    #[test]
    fn start_stacks_are_reconstructed() {
        let mut h = hand([2500, 2300]);
        play(&mut h, &[Action::RaiseTo(300), Action::Call]);
        let o = Observation::new(&h, 1).unwrap();
        assert_eq!(start_stacks(&o), [2500, 2300]);
    }

    #[test]
    fn on_menu_actions_replay_exactly() {
        let mut h = hand([2500, 2500]);
        play(&mut h, &[Action::RaiseTo(300), Action::Call]);
        // Flop, big blind to act.
        assert_eq!(history(replay(&obs(&h), abs_cfg(), &[0.5; 8], &[])), "oc/");
        play(&mut h, &[Action::Check]);
        assert_eq!(history(replay(&obs(&h), abs_cfg(), &[0.5; 8], &[])), "oc/x");
    }

    #[test]
    fn off_menu_open_is_read_as_the_abstract_open() {
        // 2.5 bb open: fraction 0.75, below the abstract open (1.0).
        let mut h = hand([2500, 2500]);
        play(&mut h, &[Action::RaiseTo(250)]);
        for u in [0.0, 0.99] {
            assert_eq!(history(replay(&obs(&h), abs_cfg(), &[u; 4], &[])), "o");
        }
    }

    #[test]
    fn a_big_raise_follows_the_coin() {
        // Limp, then the big blind raises to 12 bb: fraction 5.5 between the
        // abstract open (1.0) and all-in (12.0); P(open) = 13 / 71.5 = 0.18.
        let mut h = hand([2500, 2500]);
        play(&mut h, &[Action::Call, Action::RaiseTo(1200)]);
        assert_eq!(history(replay(&obs(&h), abs_cfg(), &[0.1; 4], &[])), "co");
        assert_eq!(history(replay(&obs(&h), abs_cfg(), &[0.5; 4], &[])), "ca");
    }

    #[test]
    fn real_all_in_is_abstract_all_in_at_any_depth() {
        // 12 bb effective: the shove is far below the blueprint's 25 bb all-in.
        let mut h = hand([1200, 1200]);
        play(&mut h, &[Action::RaiseTo(1200)]);
        assert_eq!(history(replay(&obs(&h), abs_cfg(), &[0.0; 4], &[])), "a");
    }

    #[test]
    fn own_actions_are_replayed_as_remembered() {
        // The bot (small blind) chose the abstract open but the real raise was
        // 2.5 bb. The replay must use the remembered action, not re-map it.
        let mut h = hand([2500, 2500]);
        play(&mut h, &[Action::RaiseTo(250), Action::RaiseTo(750)]);
        let open = abstract_raises(&BettingState::new(abs_cfg()))[0].0;
        let o = obs(&h);
        let r = replay(&o, abs_cfg(), &[0.0; 4], &[Some(open), None]);
        // BB's re-raise to 7.5 bb over 2.5 bb adds 5 bb into a 5 bb pot after
        // the call: fraction 1.0, exactly the abstract 3x re-raise (9 bb over
        // 3 bb, also 1.0). Re-mapping the bot's own 2.5 bb would also give the
        // open here; the point is that `own` wins without consulting the coin.
        assert_eq!(history(r), "ot");
    }

    #[test]
    fn calling_a_mapped_all_in_detaches_when_the_real_hand_goes_on() {
        let mut h = hand([2500, 2500]);
        // Limp, raise to 12 bb (mapped to all-in with u = 0.5), call: the real
        // hand moves to the flop, the abstract one is over.
        play(&mut h, &[Action::Call, Action::RaiseTo(1200), Action::Call]);
        let o = obs(&h);
        assert_eq!(o.street, Street::Flop);
        assert!(matches!(
            replay(&o, abs_cfg(), &[0.5; 4], &[]),
            Replay::Detached
        ));
        // With u = 0.1 the raise was read as the open, and the hand stays in the tree.
        assert_eq!(history(replay(&o, abs_cfg(), &[0.1; 4], &[])), "coc/");
    }

    #[test]
    fn abstract_raise_fractions_at_the_root() {
        let r = abstract_raises(&BettingState::new(abs_cfg()));
        let f: Vec<f64> = r.iter().map(|(_, f)| *f).collect();
        assert_eq!(f, vec![1.0, 12.0]);
        assert!(is_all_in(r[1].0) && !is_all_in(r[0].0));
    }
}
