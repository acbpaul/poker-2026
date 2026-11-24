//! One hand of no-limit hold'em as a state machine.
//!
//! Usage: create a `Hand`, then repeat: ask `legal_actions()` what the current
//! player may do, pick one, and `apply()` it, until `is_over()`.
//! The engine knows nothing about bots or strategy, and it logs every step
//! as an `Event` so any hand can be replayed or analysed later.

use std::fmt;

use crate::Chips;
use crate::card::Card;
use crate::deck::Deck;
use crate::eval::HandRank;
use crate::fast;
use crate::pot::{Pot, build_pots, distribute};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandConfig {
    pub small_blind: Chips,
    pub big_blind: Chips,
    /// Paid by every player before blinds. Ante chips are dead money: they go
    /// into the pot but do not count toward the bet other players must call.
    pub ante: Chips,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Street {
    Preflop,
    Flop,
    Turn,
    River,
}

/// What a player can do. Raises are expressed as the TOTAL bet for the street
/// ("raise to 300"), which is how poker is normally spoken, and it makes the
/// opening bet, a raise and an all-in the same kind of action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Fold,
    Check,
    /// Match the current bet. If the player has fewer chips, this is an all-in call.
    Call,
    RaiseTo(Chips),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RaiseRange {
    pub min_to: Chips,
    pub max_to: Chips,
}

/// Everything the current player may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LegalActions {
    /// Folding is only legal when facing a bet (folding when you could check is never right).
    pub fold: bool,
    pub check: bool,
    /// Chips needed to call (less than the full bet if the player is short).
    pub call: Option<Chips>,
    pub raise: Option<RaiseRange>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandError {
    WrongSeatCount(usize),
    InvalidBlinds,
    ButtonNotInHand,
    NotEnoughPlayers,
}

impl fmt::Display for HandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HandError::WrongSeatCount(n) => write!(f, "a hand needs 2 to 6 seats, got {n}"),
            HandError::InvalidBlinds => {
                write!(f, "blinds must satisfy 0 < small blind <= big blind")
            }
            HandError::ButtonNotInHand => write!(f, "the button must be a seat that has chips"),
            HandError::NotEnoughPlayers => write!(f, "at least two seats need chips"),
        }
    }
}

impl std::error::Error for HandError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionError {
    HandIsOver,
    FoldNotAllowed,
    CheckNotAllowed,
    NothingToCall,
    RaiseNotAllowed,
    RaiseOutOfRange { min_to: Chips, max_to: Chips },
}

impl fmt::Display for ActionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ActionError::HandIsOver => write!(f, "the hand is over"),
            ActionError::FoldNotAllowed => write!(f, "cannot fold when you can check"),
            ActionError::CheckNotAllowed => write!(f, "cannot check when facing a bet"),
            ActionError::NothingToCall => write!(f, "there is no bet to call"),
            ActionError::RaiseNotAllowed => write!(f, "raising is not allowed right now"),
            ActionError::RaiseOutOfRange { min_to, max_to } => {
                write!(f, "a raise must be to between {min_to} and {max_to}")
            }
        }
    }
}

impl std::error::Error for ActionError {}

/// The hand history: one entry per thing that happened, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    HandStart {
        button: usize,
        small_blind_seat: usize,
        big_blind_seat: usize,
        stacks: Vec<Chips>,
        config: HandConfig,
    },
    PostAnte {
        seat: usize,
        amount: Chips,
    },
    PostBlind {
        seat: usize,
        amount: Chips,
        big: bool,
    },
    DealHole {
        seat: usize,
        cards: [Card; 2],
    },
    DealBoard {
        street: Street,
        cards: Vec<Card>,
    },
    /// `amount` is the number of chips this action added to the pot.
    Acted {
        seat: usize,
        street: Street,
        action: Action,
        amount: Chips,
    },
    Showdown {
        seat: usize,
        cards: [Card; 2],
        rank: HandRank,
    },
    HandEnd {
        winnings: Vec<Chips>,
        final_stacks: Vec<Chips>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandResult {
    /// Chips each seat won back from the pots.
    pub winnings: Vec<Chips>,
    /// Each seat's stack after the hand.
    pub final_stacks: Vec<Chips>,
    pub pots: Vec<Pot>,
    pub went_to_showdown: bool,
}

#[derive(Clone, Debug)]
struct Seat {
    /// Had chips when the hand started (seats without chips are skipped entirely).
    in_hand: bool,
    folded: bool,
    stack: Chips,
    /// Chips put in during the current street (reset every street).
    street_bet: Chips,
    /// Chips put in during the whole hand, antes included. Feeds the pot calculation.
    contributed: Chips,
    /// Still owes an action on this street.
    needs_to_act: bool,
    /// Allowed to raise on the next turn. False after a short all-in raise
    /// that did not reopen the betting for players who had already acted.
    can_raise: bool,
    hole: Option<[Card; 2]>,
}

impl Seat {
    fn is_live(&self) -> bool {
        self.in_hand && !self.folded
    }

    /// Live and still holding chips, so able to make decisions.
    fn can_act(&self) -> bool {
        self.is_live() && self.stack > 0
    }
}

#[derive(Clone, Debug)]
pub struct Hand {
    config: HandConfig,
    button: usize,
    sb_seat: usize,
    bb_seat: usize,
    seats: Vec<Seat>,
    deck: Deck,
    board: Vec<Card>,
    street: Street,
    /// The highest total bet on this street: what everybody must match.
    current_bet: Chips,
    /// Size of the last full raise. The next raise must add at least this much.
    last_raise: Chips,
    to_act: Option<usize>,
    events: Vec<Event>,
    result: Option<HandResult>,
}

impl Hand {
    /// Starts a hand: posts antes and blinds, deals hole cards, and waits for the first action.
    ///
    /// `stacks[seat]` is each seat's chips; a seat with 0 chips sits out.
    /// Seats are numbered clockwise. The button must be a seat with chips.
    pub fn new(
        config: HandConfig,
        button: usize,
        stacks: &[Chips],
        deck: Deck,
    ) -> Result<Hand, HandError> {
        let n = stacks.len();
        if !(2..=6).contains(&n) {
            return Err(HandError::WrongSeatCount(n));
        }
        if config.small_blind == 0 || config.small_blind > config.big_blind {
            return Err(HandError::InvalidBlinds);
        }
        if button >= n || stacks[button] == 0 {
            return Err(HandError::ButtonNotInHand);
        }
        if stacks.iter().filter(|&&s| s > 0).count() < 2 {
            return Err(HandError::NotEnoughPlayers);
        }

        let seats: Vec<Seat> = stacks
            .iter()
            .map(|&stack| Seat {
                in_hand: stack > 0,
                folded: stack == 0,
                stack,
                street_bet: 0,
                contributed: 0,
                needs_to_act: false,
                can_raise: false,
                hole: None,
            })
            .collect();

        let mut hand = Hand {
            config,
            button,
            sb_seat: button, // real positions are set in start()
            bb_seat: button,
            seats,
            deck,
            board: Vec::new(),
            street: Street::Preflop,
            current_bet: 0,
            last_raise: config.big_blind,
            to_act: None,
            events: Vec::new(),
            result: None,
        };
        hand.start();
        Ok(hand)
    }

    // ----- read-only view of the hand -----

    pub fn current_player(&self) -> Option<usize> {
        self.to_act
    }

    pub fn is_over(&self) -> bool {
        self.result.is_some()
    }

    pub fn result(&self) -> Option<&HandResult> {
        self.result.as_ref()
    }

    pub fn street(&self) -> Street {
        self.street
    }

    pub fn board(&self) -> &[Card] {
        &self.board
    }

    pub fn events(&self) -> &[Event] {
        &self.events
    }

    pub fn button(&self) -> usize {
        self.button
    }

    pub fn small_blind_seat(&self) -> usize {
        self.sb_seat
    }

    pub fn big_blind_seat(&self) -> usize {
        self.bb_seat
    }

    pub fn seat_count(&self) -> usize {
        self.seats.len()
    }

    pub fn current_bet(&self) -> Chips {
        self.current_bet
    }

    /// Total chips in the pot so far (antes and all streets).
    pub fn pot_total(&self) -> Chips {
        self.seats.iter().map(|s| s.contributed).sum()
    }

    // The accessors below panic if `seat >= seat_count()`, like indexing a slice.

    pub fn stack(&self, seat: usize) -> Chips {
        self.seats[seat].stack
    }

    pub fn street_bet(&self, seat: usize) -> Chips {
        self.seats[seat].street_bet
    }

    pub fn is_folded(&self, seat: usize) -> bool {
        self.seats[seat].folded
    }

    pub fn hole(&self, seat: usize) -> Option<[Card; 2]> {
        self.seats[seat].hole
    }

    // ----- what the current player may do -----

    pub fn legal_actions(&self) -> Option<LegalActions> {
        let seat = self.to_act?;
        let me = &self.seats[seat];
        // Never negative: nobody's street bet can exceed the current bet.
        let to_call = self.current_bet - me.street_bet;
        let call = if to_call > 0 {
            Some(to_call.min(me.stack))
        } else {
            None
        };

        let raise = if me.can_raise {
            // The most I can raise to is limited by my chips AND by what the
            // deepest live opponent could possibly call. Anything above that
            // would just be refunded, so we do not offer it. When every
            // opponent is all-in this leaves no raise at all.
            let my_total = me.street_bet + me.stack;
            let best_opponent_total = self
                .seats
                .iter()
                .enumerate()
                .filter(|(i, s)| *i != seat && s.is_live())
                .map(|(_, s)| s.street_bet + s.stack)
                .max()
                .unwrap_or(0);
            let max_to = my_total.min(best_opponent_total);
            if max_to > self.current_bet {
                // Minimum raise: add at least the last full raise. If I cannot
                // afford that, the only raise left is going all-in.
                let min_to = (self.current_bet + self.last_raise).min(max_to);
                Some(RaiseRange { min_to, max_to })
            } else {
                None
            }
        } else {
            None
        };

        Some(LegalActions {
            fold: to_call > 0,
            check: to_call == 0,
            call,
            raise,
        })
    }

    /// Applies the current player's action. An illegal action returns an
    /// error and leaves the hand untouched.
    pub fn apply(&mut self, action: Action) -> Result<(), ActionError> {
        let seat = self.to_act.ok_or(ActionError::HandIsOver)?;
        let legal = self.legal_actions().ok_or(ActionError::HandIsOver)?;
        let street = self.street;

        let chips_added: Chips = match action {
            Action::Fold => {
                if !legal.fold {
                    return Err(ActionError::FoldNotAllowed);
                }
                self.seats[seat].folded = true;
                self.seats[seat].needs_to_act = false;
                0
            }
            Action::Check => {
                if !legal.check {
                    return Err(ActionError::CheckNotAllowed);
                }
                self.seats[seat].needs_to_act = false;
                0
            }
            Action::Call => {
                let amount = legal.call.ok_or(ActionError::NothingToCall)?;
                let paid = self.put_in(seat, amount, true);
                self.seats[seat].needs_to_act = false;
                paid
            }
            Action::RaiseTo(to) => {
                let range = legal.raise.ok_or(ActionError::RaiseNotAllowed)?;
                if to < range.min_to || to > range.max_to {
                    return Err(ActionError::RaiseOutOfRange {
                        min_to: range.min_to,
                        max_to: range.max_to,
                    });
                }
                let add = to - self.seats[seat].street_bet;
                let paid = self.put_in(seat, add, true);

                // A "full" raise adds at least as much as the last one. A
                // smaller raise is only possible all-in, and it must not give
                // players who already acted a new chance to raise.
                let size = to - self.current_bet;
                let full = size >= self.last_raise;
                self.current_bet = to;
                if full {
                    self.last_raise = size;
                }
                for (other, s) in self.seats.iter_mut().enumerate() {
                    if other != seat && s.can_act() {
                        if full {
                            // Everyone must respond, and may raise again.
                            s.needs_to_act = true;
                            s.can_raise = true;
                        } else if !s.needs_to_act {
                            // Already acted this round: they owe the difference
                            // (call or fold) but cannot re-raise.
                            s.can_raise = false;
                            s.needs_to_act = true;
                        }
                    }
                }
                self.seats[seat].needs_to_act = false;
                paid
            }
        };

        self.events.push(Event::Acted {
            seat,
            street,
            action,
            amount: chips_added,
        });

        // What happens next: hand over, street over, or the next player's turn.
        let live_players = self.seats.iter().filter(|s| s.is_live()).count();
        if live_players == 1 {
            self.finish_uncontested();
        } else if !self.seats.iter().any(|s| s.can_act() && s.needs_to_act) {
            self.advance();
        } else {
            self.to_act = self.find_next(seat);
        }
        Ok(())
    }

    // ----- internals -----

    fn draw(&mut self) -> Card {
        self.deck
            .deal()
            .expect("a 52-card deck always holds enough cards for one hand (at most 6*2 + 5)")
    }

    /// The next seat clockwise after `after` that holds chips in this hand.
    fn next_in_hand(&self, after: usize) -> usize {
        let n = self.seats.len();
        for step in 1..n {
            let seat = (after + step) % n;
            if self.seats[seat].in_hand {
                return seat;
            }
        }
        after // unreachable: new() guarantees at least two seats in the hand
    }

    /// Moves chips from a stack into the pot (never more than the stack holds).
    /// `counts_for_street` is false for antes (dead money).
    fn put_in(&mut self, seat: usize, amount: Chips, counts_for_street: bool) -> Chips {
        let s = &mut self.seats[seat];
        let paid = amount.min(s.stack);
        s.stack -= paid;
        s.contributed += paid;
        if counts_for_street {
            s.street_bet += paid;
        }
        paid
    }

    fn start(&mut self) {
        let n = self.seats.len();
        let in_hand: Vec<usize> = (0..n).filter(|&s| self.seats[s].in_hand).collect();

        // Heads-up the button is the small blind; otherwise blinds follow the button.
        if in_hand.len() == 2 {
            self.sb_seat = self.button;
            self.bb_seat = self.next_in_hand(self.button);
        } else {
            self.sb_seat = self.next_in_hand(self.button);
            self.bb_seat = self.next_in_hand(self.sb_seat);
        }

        self.events.push(Event::HandStart {
            button: self.button,
            small_blind_seat: self.sb_seat,
            big_blind_seat: self.bb_seat,
            stacks: self.seats.iter().map(|s| s.stack).collect(),
            config: self.config,
        });

        if self.config.ante > 0 {
            for &seat in &in_hand {
                let amount = self.put_in(seat, self.config.ante, false);
                self.events.push(Event::PostAnte { seat, amount });
            }
        }

        let (sb_seat, bb_seat) = (self.sb_seat, self.bb_seat);
        let amount = self.put_in(sb_seat, self.config.small_blind, true);
        self.events.push(Event::PostBlind {
            seat: sb_seat,
            amount,
            big: false,
        });
        let amount = self.put_in(bb_seat, self.config.big_blind, true);
        self.events.push(Event::PostBlind {
            seat: bb_seat,
            amount,
            big: true,
        });
        // Everyone owes the full big blind, even if the big blind player was short.
        self.current_bet = self.config.big_blind;
        self.last_raise = self.config.big_blind;

        // Deal two rounds of one card each, starting with the small blind.
        let mut order = vec![self.sb_seat];
        while order.len() < in_hand.len() {
            let last = order[order.len() - 1];
            order.push(self.next_in_hand(last));
        }
        let mut first_cards = Vec::with_capacity(order.len());
        for _ in &order {
            first_cards.push(self.draw());
        }
        for (i, &seat) in order.iter().enumerate() {
            let second = self.draw();
            let cards = [first_cards[i], second];
            self.seats[seat].hole = Some(cards);
            self.events.push(Event::DealHole { seat, cards });
        }

        for seat in &mut self.seats {
            let can = seat.can_act();
            seat.needs_to_act = can;
            seat.can_raise = can;
        }

        // Preflop action starts left of the big blind (heads-up: the small blind).
        if self.betting_needed() {
            self.to_act = self.find_next(self.bb_seat);
        } else {
            self.advance();
        }
    }

    /// Is there anyone to bet against? With two or more players holding chips,
    /// yes. A lone player with chips only acts if he faces a bet he could
    /// still call. With nobody (or only himself) left, the cards just run out.
    fn betting_needed(&self) -> bool {
        let can_act: Vec<usize> = (0..self.seats.len())
            .filter(|&s| self.seats[s].can_act())
            .collect();
        match can_act.len() {
            0 => false,
            1 => {
                let me = can_act[0];
                let highest_other = (0..self.seats.len())
                    .filter(|&o| o != me && self.seats[o].is_live())
                    .map(|o| self.seats[o].street_bet)
                    .max()
                    .unwrap_or(0);
                self.seats[me].street_bet < highest_other
            }
            _ => true,
        }
    }

    /// The next player clockwise after `start` who still has to act.
    fn find_next(&self, start: usize) -> Option<usize> {
        let n = self.seats.len();
        (1..=n)
            .map(|step| (start + step) % n)
            .find(|&seat| self.seats[seat].can_act() && self.seats[seat].needs_to_act)
    }

    /// Moves to the next street(s). Loops because when everyone is all-in
    /// several streets are dealt in a row with no betting.
    fn advance(&mut self) {
        self.to_act = None;
        loop {
            let next = match self.street {
                Street::River => {
                    self.showdown();
                    return;
                }
                Street::Preflop => Street::Flop,
                Street::Flop => Street::Turn,
                Street::Turn => Street::River,
            };
            self.street = next;

            let count = if next == Street::Flop { 3 } else { 1 };
            let mut dealt = Vec::with_capacity(count);
            for _ in 0..count {
                let card = self.draw();
                dealt.push(card);
                self.board.push(card);
            }
            self.events.push(Event::DealBoard {
                street: next,
                cards: dealt,
            });

            for seat in &mut self.seats {
                seat.street_bet = 0;
                let can = seat.can_act();
                seat.needs_to_act = can;
                seat.can_raise = can;
            }
            self.current_bet = 0;
            self.last_raise = self.config.big_blind;

            // After the flop, action starts with the first live player left of the button.
            if self.betting_needed() {
                self.to_act = self.find_next(self.button);
                return;
            }
        }
    }

    fn finish_uncontested(&mut self) {
        // The only player left takes everything. His "rank" is irrelevant, because
        // he is the only seat eligible for any pot.
        let ranks: Vec<Option<HandRank>> = self
            .seats
            .iter()
            .map(|s| s.is_live().then(|| HandRank::from_raw(0)))
            .collect();
        self.finish(ranks, false);
    }

    fn showdown(&mut self) {
        let ranks: Vec<Option<HandRank>> = self
            .seats
            .iter()
            .map(|seat| {
                if !seat.is_live() {
                    return None;
                }
                let hole = seat.hole?;
                let mut cards = hole.to_vec();
                cards.extend_from_slice(&self.board);
                Some(fast::evaluate(&cards))
            })
            .collect();

        for (seat, &rank) in ranks.iter().enumerate() {
            if let (Some(rank), Some(cards)) = (rank, self.seats[seat].hole) {
                self.events.push(Event::Showdown { seat, cards, rank });
            }
        }
        self.finish(ranks, true);
    }

    /// Builds the pots, pays them out, and closes the hand.
    fn finish(&mut self, ranks: Vec<Option<HandRank>>, went_to_showdown: bool) {
        let contributions: Vec<Chips> = self.seats.iter().map(|s| s.contributed).collect();
        let folded: Vec<bool> = self.seats.iter().map(|s| s.folded).collect();
        let pots = build_pots(&contributions, &folded);
        let winnings = distribute(&pots, &ranks, self.button);

        for (seat, &won) in winnings.iter().enumerate() {
            self.seats[seat].stack += won;
        }
        let final_stacks: Vec<Chips> = self.seats.iter().map(|s| s.stack).collect();

        self.events.push(Event::HandEnd {
            winnings: winnings.clone(),
            final_stacks: final_stacks.clone(),
        });
        self.to_act = None;
        self.result = Some(HandResult {
            winnings,
            final_stacks,
            pots,
            went_to_showdown,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::parse_cards;
    use crate::test_util::XorShift64;

    /// A dry board where no one makes a straight or flush.
    const BOARD: &str = "2c 7d 9h Js 3c";

    /// Builds a deck that deals the given hole cards (`holes[seat]`), in the
    /// engine's dealing order (`order` = seats starting from the small blind,
    /// one card each, twice around), followed by the board.
    fn deck_for(order: &[usize], holes: &[&str], board: &str) -> Deck {
        let parsed: Vec<Vec<Card>> = holes.iter().map(|h| parse_cards(h).unwrap()).collect();
        let mut top = Vec::new();
        for round in 0..2 {
            for &seat in order {
                top.push(parsed[seat][round]);
            }
        }
        top.extend(parse_cards(board).unwrap());
        Deck::stacked(&top).unwrap()
    }

    fn start(
        small_blind: Chips,
        big_blind: Chips,
        ante: Chips,
        button: usize,
        stacks: &[Chips],
        deck: Deck,
    ) -> Hand {
        let config = HandConfig {
            small_blind,
            big_blind,
            ante,
        };
        Hand::new(config, button, stacks, deck).unwrap()
    }

    fn legal(
        fold: bool,
        check: bool,
        call: Option<Chips>,
        raise: Option<(Chips, Chips)>,
    ) -> Option<LegalActions> {
        Some(LegalActions {
            fold,
            check,
            call,
            raise: raise.map(|(min_to, max_to)| RaiseRange { min_to, max_to }),
        })
    }

    fn final_stacks(hand: &Hand) -> Vec<Chips> {
        hand.result()
            .expect("hand should be over")
            .final_stacks
            .clone()
    }

    #[test]
    fn heads_up_limp_and_check_down_goes_to_showdown() {
        let deck = deck_for(&[0, 1], &["As Ad", "Ks Kd"], BOARD);
        let mut hand = start(50, 100, 0, 0, &[1000, 1000], deck);

        // Heads-up the button is the small blind and acts first preflop.
        assert_eq!(hand.small_blind_seat(), 0);
        assert_eq!(hand.big_blind_seat(), 1);
        assert_eq!(hand.current_player(), Some(0));
        assert_eq!(
            hand.legal_actions(),
            legal(true, false, Some(50), Some((200, 1000)))
        );
        hand.apply(Action::Call).unwrap();

        // The big blind gets the option: check or raise.
        assert_eq!(hand.current_player(), Some(1));
        assert_eq!(
            hand.legal_actions(),
            legal(false, true, None, Some((200, 1000)))
        );
        hand.apply(Action::Check).unwrap();

        // Heads-up the big blind (not the button) acts first after the flop.
        assert_eq!(hand.street(), Street::Flop);
        assert_eq!(hand.current_player(), Some(1));
        for _ in 0..6 {
            hand.apply(Action::Check).unwrap();
        }
        assert!(hand.is_over());
        assert_eq!(final_stacks(&hand), vec![1100, 900]);
        assert!(hand.result().unwrap().went_to_showdown);
    }

    #[test]
    fn heads_up_fold_preflop() {
        let deck = deck_for(&[0, 1], &["As Ad", "Ks Kd"], BOARD);
        let mut hand = start(50, 100, 0, 0, &[1000, 1000], deck);
        hand.apply(Action::Fold).unwrap();
        assert_eq!(final_stacks(&hand), vec![950, 1050]);
        assert!(!hand.result().unwrap().went_to_showdown);
    }

    #[test]
    fn three_handed_raise_call_checked_down() {
        // Button 0, small blind 1, big blind 2. Dealing starts with seat 1.
        let deck = deck_for(&[1, 2, 0], &["As Ad", "2d 4s", "Ks Kd"], BOARD);
        let mut hand = start(50, 100, 0, 0, &[1000, 1000, 1000], deck);
        assert_eq!(
            (
                hand.small_blind_seat(),
                hand.big_blind_seat(),
                hand.current_player()
            ),
            (1, 2, Some(0))
        );
        hand.apply(Action::RaiseTo(300)).unwrap();
        hand.apply(Action::Fold).unwrap(); // small blind
        hand.apply(Action::Call).unwrap(); // big blind

        // After the flop, the first live player left of the button acts (seat 1 folded).
        assert_eq!(hand.street(), Street::Flop);
        assert_eq!(hand.current_player(), Some(2));
        for _ in 0..6 {
            hand.apply(Action::Check).unwrap();
        }
        // Seat 0 wins 650: 1000 - 300 + 650 = 1350.
        assert_eq!(final_stacks(&hand), vec![1350, 950, 700]);
    }

    #[test]
    fn min_raise_sizing_and_illegal_actions() {
        let deck = deck_for(&[0, 1], &["As Ad", "Ks Kd"], BOARD);
        let mut hand = start(50, 100, 0, 0, &[1000, 1000], deck);

        // Seat 0 may not check (facing the big blind) ...
        assert_eq!(hand.apply(Action::Check), Err(ActionError::CheckNotAllowed));
        hand.apply(Action::RaiseTo(300)).unwrap(); // raise of 200 over the big blind

        // ... and the re-raise must be at least another 200: to 500.
        assert_eq!(
            hand.legal_actions(),
            legal(true, false, Some(200), Some((500, 1000)))
        );
        assert_eq!(
            hand.apply(Action::RaiseTo(400)),
            Err(ActionError::RaiseOutOfRange {
                min_to: 500,
                max_to: 1000
            })
        );
        // A rejected action changes nothing.
        assert_eq!(hand.current_player(), Some(1));

        hand.apply(Action::Call).unwrap();
        // Flop: seat 1 can check, so folding is not allowed, and calling is pointless.
        assert_eq!(hand.apply(Action::Fold), Err(ActionError::FoldNotAllowed));
        assert_eq!(hand.apply(Action::Call), Err(ActionError::NothingToCall));
        for _ in 0..6 {
            hand.apply(Action::Check).unwrap();
        }
        assert_eq!(hand.apply(Action::Check), Err(ActionError::HandIsOver));
    }

    #[test]
    fn short_all_in_does_not_reopen_betting() {
        let deck = deck_for(&[1, 2, 0], &["As Ad", "Ks Kd", "Qs Qd"], BOARD);
        // Seat 2 (big blind) has only 380 chips.
        let mut hand = start(50, 100, 0, 0, &[1000, 1000, 380], deck);
        hand.apply(Action::RaiseTo(300)).unwrap(); // seat 0, a raise of 200
        hand.apply(Action::Call).unwrap(); // seat 1

        // Seat 2 can only go all-in: raise to 380, a raise of just 80.
        assert_eq!(hand.current_player(), Some(2));
        assert_eq!(
            hand.legal_actions()
                .unwrap()
                .raise
                .map(|r| (r.min_to, r.max_to)),
            Some((380, 380))
        );
        hand.apply(Action::RaiseTo(380)).unwrap();

        // Seats 0 and 1 already acted: they may call 80 or fold, but not re-raise.
        assert_eq!(hand.current_player(), Some(0));
        assert_eq!(hand.legal_actions(), legal(true, false, Some(80), None));
        hand.apply(Action::Call).unwrap();
        assert_eq!(hand.current_player(), Some(1));
        assert_eq!(hand.legal_actions(), legal(true, false, Some(80), None));
        hand.apply(Action::Call).unwrap();

        // Seat 2 is all-in, so betting continues between seats 0 and 1, small blind first.
        assert_eq!(hand.street(), Street::Flop);
        assert_eq!(hand.current_player(), Some(1));
    }

    #[test]
    fn full_reraise_all_in_and_run_out() {
        let deck = deck_for(&[0, 1], &["As Ad", "Ks Kd"], BOARD);
        let mut hand = start(50, 100, 0, 0, &[1000, 1000], deck);
        hand.apply(Action::RaiseTo(300)).unwrap();
        hand.apply(Action::RaiseTo(1000)).unwrap(); // a full raise, all-in

        // Nobody is left to raise against, so only fold or call remain.
        assert_eq!(hand.legal_actions(), legal(true, false, Some(700), None));
        hand.apply(Action::Call).unwrap();

        // Both all-in: the board runs out with no further betting.
        assert!(hand.is_over());
        assert_eq!(hand.board().len(), 5);
        assert_eq!(final_stacks(&hand), vec![2000, 0]);
    }

    #[test]
    fn three_way_all_in_builds_side_pots() {
        let deck = deck_for(&[1, 2, 0], &["As Ad", "Ks Kd", "Qs Qd"], BOARD);
        let mut hand = start(50, 100, 0, 0, &[300, 500, 1000], deck);
        hand.apply(Action::RaiseTo(300)).unwrap(); // seat 0 all-in
        hand.apply(Action::RaiseTo(500)).unwrap(); // seat 1 (small blind) all-in

        // The big blind cannot raise: no opponent has chips left to call a raise.
        assert_eq!(hand.legal_actions(), legal(true, false, Some(400), None));
        hand.apply(Action::Call).unwrap();

        // Main pot 900 (seats 0, 1, 2) goes to seat 0 (aces);
        // side pot 400 (seats 1, 2) goes to seat 1 (kings); seat 2 keeps 500.
        let result = hand.result().unwrap();
        assert_eq!(result.pots.len(), 2);
        assert_eq!(result.final_stacks, vec![900, 400, 500]);
    }

    #[test]
    fn big_blind_gets_the_option_after_limps() {
        let deck = deck_for(&[1, 2, 0], &["As Ad", "Ks Kd", "Qs Qd"], BOARD);
        let mut hand = start(50, 100, 0, 0, &[1000, 1000, 1000], deck);
        hand.apply(Action::Call).unwrap(); // seat 0
        hand.apply(Action::Call).unwrap(); // seat 1 completes the small blind

        assert_eq!(hand.current_player(), Some(2));
        assert_eq!(
            hand.legal_actions(),
            legal(false, true, None, Some((200, 1000)))
        );
        hand.apply(Action::Check).unwrap();
        assert_eq!(hand.street(), Street::Flop);
        assert_eq!(hand.current_player(), Some(1));
    }

    #[test]
    fn antes_are_dead_money() {
        let deck = deck_for(&[1, 2, 0], &["As Ad", "Ks Kd", "Qs Qd"], BOARD);
        let mut hand = start(50, 100, 10, 0, &[1000, 1000, 1000], deck);

        // Antes (30) plus blinds (150) are in the pot, but the call is still just 100.
        assert_eq!(hand.pot_total(), 180);
        assert_eq!(hand.legal_actions().unwrap().call, Some(100));

        hand.apply(Action::Fold).unwrap();
        hand.apply(Action::Fold).unwrap();
        assert_eq!(final_stacks(&hand), vec![990, 940, 1070]);
    }

    #[test]
    fn new_rejects_invalid_setups() {
        let config = HandConfig {
            small_blind: 50,
            big_blind: 100,
            ante: 0,
        };
        let deck = || Deck::from_seed(1);

        assert_eq!(
            Hand::new(config, 0, &[1000], deck()).unwrap_err(),
            HandError::WrongSeatCount(1)
        );
        assert_eq!(
            Hand::new(config, 0, &[100; 7], deck()).unwrap_err(),
            HandError::WrongSeatCount(7)
        );

        let small_blind_too_big = HandConfig {
            small_blind: 100,
            big_blind: 50,
            ante: 0,
        };
        assert_eq!(
            Hand::new(small_blind_too_big, 0, &[1000, 1000], deck()).unwrap_err(),
            HandError::InvalidBlinds
        );
        let no_blinds = HandConfig {
            small_blind: 0,
            big_blind: 0,
            ante: 0,
        };
        assert_eq!(
            Hand::new(no_blinds, 0, &[1000, 1000], deck()).unwrap_err(),
            HandError::InvalidBlinds
        );

        assert_eq!(
            Hand::new(config, 0, &[0, 1000, 1000], deck()).unwrap_err(),
            HandError::ButtonNotInHand
        );
        assert_eq!(
            Hand::new(config, 5, &[1000, 1000], deck()).unwrap_err(),
            HandError::ButtonNotInHand
        );
        assert_eq!(
            Hand::new(config, 0, &[1000, 0, 0], deck()).unwrap_err(),
            HandError::NotEnoughPlayers
        );
    }

    fn kind(event: &Event) -> &'static str {
        match event {
            Event::HandStart { .. } => "HandStart",
            Event::PostAnte { .. } => "PostAnte",
            Event::PostBlind { .. } => "PostBlind",
            Event::DealHole { .. } => "DealHole",
            Event::DealBoard { .. } => "DealBoard",
            Event::Acted { .. } => "Acted",
            Event::Showdown { .. } => "Showdown",
            Event::HandEnd { .. } => "HandEnd",
        }
    }

    #[test]
    fn event_log_records_a_quick_hand() {
        let deck = deck_for(&[0, 1], &["As Ad", "Ks Kd"], BOARD);
        let mut hand = start(50, 100, 0, 0, &[1000, 1000], deck);
        hand.apply(Action::Fold).unwrap();

        let kinds: Vec<&str> = hand.events().iter().map(kind).collect();
        assert_eq!(
            kinds,
            vec![
                "HandStart",
                "PostBlind",
                "PostBlind",
                "DealHole",
                "DealHole",
                "Acted",
                "HandEnd"
            ]
        );
        assert_eq!(
            hand.events()[5],
            Event::Acted {
                seat: 0,
                street: Street::Preflop,
                action: Action::Fold,
                amount: 0
            }
        );
    }

    /// Always check, or call when facing a bet.
    fn play_passively(seed: u64) -> Hand {
        let config = HandConfig {
            small_blind: 50,
            big_blind: 100,
            ante: 0,
        };
        let mut hand = Hand::new(config, 0, &[1000, 800, 1200], Deck::from_seed(seed)).unwrap();
        while let Some(legal) = hand.legal_actions() {
            let action = if legal.check {
                Action::Check
            } else {
                Action::Call
            };
            hand.apply(action).unwrap();
        }
        hand
    }

    #[test]
    fn same_seed_and_actions_replay_identically() {
        let a = play_passively(7);
        let b = play_passively(7);
        assert_eq!(a.events(), b.events());
        assert_eq!(a.result(), b.result());
        // A different seed deals different cards, so the history differs.
        assert_ne!(a.events(), play_passively(8).events());
    }

    /// Thousands of hands with random legal actions: chips are never created
    /// or destroyed, every hand ends, and every legal action is accepted.
    #[test]
    fn random_play_conserves_chips_and_terminates() {
        let mut rng = XorShift64::new(11);
        let mut full_boards = 0;
        for _ in 0..20_000 {
            let n = 2 + rng.below(5);
            let stacks: Vec<Chips> = (0..n)
                .map(|_| match rng.below(4) {
                    0 => 0,
                    1 => 1 + rng.below(60) as Chips,
                    2 => 60 + rng.below(340) as Chips,
                    _ => 400 + rng.below(2600) as Chips,
                })
                .collect();
            let funded: Vec<usize> = (0..n).filter(|&s| stacks[s] > 0).collect();
            if funded.len() < 2 {
                continue;
            }
            let button = funded[rng.below(funded.len())];
            let big_blind: Chips = [10, 20, 100][rng.below(3)];
            let small_blind: Chips = [big_blind / 2, big_blind][rng.below(2)];
            let ante: Chips = [0, 0, 2, 10][rng.below(4)];
            let config = HandConfig {
                small_blind,
                big_blind,
                ante,
            };

            let deck = Deck::from_seed(rng.next_u64());
            let mut hand = Hand::new(config, button, &stacks, deck).unwrap();
            let mut steps = 0;
            while let Some(legal) = hand.legal_actions() {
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
                    let span = (range.max_to - range.min_to) as usize;
                    options.push(Action::RaiseTo(range.min_to + rng.below(span + 1) as Chips));
                    options.push(Action::RaiseTo(range.max_to));
                    options.push(Action::RaiseTo(range.min_to));
                }
                let pick = options[rng.below(options.len())];
                hand.apply(pick).expect("a legal action must be accepted");
                steps += 1;
                assert!(steps < 200, "hand did not terminate");
            }

            let result = hand.result().expect("hand should be over");
            assert_eq!(
                result.final_stacks.iter().sum::<Chips>(),
                stacks.iter().sum::<Chips>()
            );
            assert_eq!(result.winnings.iter().sum::<Chips>(), hand.pot_total());
            if hand.board().len() == 5 {
                full_boards += 1;
            }
        }
        // Sanity: a healthy share of hands should reach showdown-sized boards.
        assert!(
            full_boards > 1000,
            "only {full_boards} hands saw a full board"
        );
    }
}
