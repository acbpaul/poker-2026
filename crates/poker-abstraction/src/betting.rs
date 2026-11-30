//! Abstract heads-up betting game: the action menu and the state machine.
//!
//! Design notes (the "why"):
//! - Money is in integer units, 100 per big blind, so every size is exact and
//!   there is no floating-point drift in keys or pots. Real chips are mapped
//!   to units when the bot plays.
//! - Both stacks start equal. That is true for the blueprint's design and it
//!   keeps the rules simple: at the start of every street the two players
//!   have put in the same amount, so the pot alone tells the remaining stack.
//!   (Unequal real stacks are handled later by playing the blueprint of the
//!   effective stack.)
//! - Player 0 is the small blind and the button: first to act preflop, last
//!   to act postflop. Player 1 is the big blind.
//! - The menu is deliberately small. Every extra size multiplies the number of
//!   information sets, and the strategy has to be learned for each of them.

/// Units per big blind.
pub const BB: i64 = 100;

/// The abstract bet sizes. The letter is the code used in history strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Size {
    /// Bet 33% of the pot (postflop first bet).
    Small,
    /// Bet 75% of the pot (postflop first bet).
    Large,
    /// Preflop first raise: to 3 big blinds.
    Open,
    /// Preflop re-raise: to 3 times the raise it answers.
    ThreeX,
    /// Postflop raise: to 2.5 times the bet it answers.
    TwoHalf,
    /// Everything that is left.
    AllIn,
}

impl Size {
    pub fn code(self) -> char {
        match self {
            Size::Small => 's',
            Size::Large => 'l',
            Size::Open => 'o',
            Size::ThreeX => 't',
            Size::TwoHalf => 'm',
            Size::AllIn => 'a',
        }
    }
}

/// An abstract action. `to` is the player's TOTAL commitment on this street
/// after raising (not the increment).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Action {
    Fold,
    Check,
    Call,
    Raise { size: Size, to: i64 },
}

impl Action {
    pub fn code(self) -> char {
        match self {
            Action::Fold => 'f',
            Action::Check => 'x',
            Action::Call => 'c',
            Action::Raise { size, .. } => size.code(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Terminal {
    /// `folder` gave up the hand; the other player wins what was committed.
    Fold { folder: usize },
    /// Remaining board cards (if any) are dealt with no more betting.
    Showdown,
}

#[derive(Clone, Copy, Debug)]
pub struct BettingConfig {
    pub stack: i64,
    pub small_blind: i64,
    pub big_blind: i64,
}

impl BettingConfig {
    /// Heads-up, small blind 0.5 bb, no ante, both stacks `stack_bb` big blinds.
    pub fn heads_up(stack_bb: f64) -> Self {
        let stack = (stack_bb * BB as f64).round() as i64;
        assert!(stack >= BB, "stack must be at least one big blind");
        Self {
            stack,
            small_blind: BB / 2,
            big_blind: BB,
        }
    }
}

/// Most raises (bets included) allowed on one street; the last is all-in.
const MAX_RAISES: u8 = 3;

#[derive(Clone, Debug)]
pub struct BettingState {
    cfg: BettingConfig,
    street: u8, // 0 preflop, 1 flop, 2 turn, 3 river
    to_act: usize,
    committed: [i64; 2],    // total put in during the hand
    street_start: [i64; 2], // `committed` when this street began
    raises: u8,             // bets and raises so far on this street
    last_raise: i64,        // size of the last full raise (for the minimum)
    actions: u8,            // actions taken on this street
    aggressor: Option<usize>,
    aggressor_before_street: Option<usize>,
    history: String,
    street_history: String,
    terminal: Option<Terminal>,
}

impl BettingState {
    pub fn new(cfg: BettingConfig) -> Self {
        Self {
            cfg,
            street: 0,
            to_act: 0,
            committed: [cfg.small_blind, cfg.big_blind],
            street_start: [0, 0],
            raises: 0,
            last_raise: cfg.big_blind,
            actions: 0,
            aggressor: None,
            aggressor_before_street: None,
            history: String::new(),
            street_history: String::new(),
            terminal: None,
        }
    }

    pub fn street(&self) -> u8 {
        self.street
    }
    pub fn to_act(&self) -> usize {
        self.to_act
    }
    pub fn committed(&self) -> [i64; 2] {
        self.committed
    }
    pub fn terminal(&self) -> Option<Terminal> {
        self.terminal
    }
    /// Whole betting history, streets separated by '/'.
    pub fn history(&self) -> &str {
        &self.history
    }
    /// Betting history of the current street only.
    pub fn street_history(&self) -> &str {
        &self.street_history
    }
    /// Pot when the current street began. Both players had put in the same
    /// amount then, so this also determines both remaining stacks.
    pub fn street_start_pot(&self) -> i64 {
        self.street_start[0] + self.street_start[1]
    }
    /// Who made the last bet or raise on any EARLIER street.
    pub fn aggressor_before_street(&self) -> Option<usize> {
        self.aggressor_before_street
    }

    fn street_commit(&self, p: usize) -> i64 {
        self.committed[p] - self.street_start[p]
    }
    fn current_to(&self) -> i64 {
        self.street_commit(0).max(self.street_commit(1))
    }
    fn behind(&self, p: usize) -> i64 {
        self.cfg.stack - self.committed[p]
    }
    fn pot(&self) -> i64 {
        self.committed[0] + self.committed[1]
    }

    /// Legal abstract actions, ordered: fold, check/call, raises by size.
    pub fn legal_actions(&self) -> Vec<Action> {
        assert!(self.terminal.is_none(), "no actions at a terminal node");
        let p = self.to_act;
        let sc = self.street_commit(p);
        let cur = self.current_to();
        let behind = self.behind(p);
        let mut out = Vec::new();
        if cur > sc {
            out.push(Action::Fold);
            out.push(Action::Call);
        } else {
            out.push(Action::Check);
        }
        // Raising needs chips beyond the call, a live opponent (an all-in
        // opponent cannot be raised), and room under the raise cap.
        let can_raise = behind > cur - sc && self.behind(1 - p) > 0 && self.raises < MAX_RAISES;
        if !can_raise {
            return out;
        }
        let max_to = sc + behind;
        let min_to = cur + self.last_raise.max(self.cfg.big_blind);
        let targets: Vec<(Size, i64)> = if self.street == 0 {
            match self.raises {
                0 => vec![(Size::Open, 3 * self.cfg.big_blind)],
                1 => vec![(Size::ThreeX, 3 * cur)],
                _ => vec![],
            }
        } else {
            match self.raises {
                0 => vec![
                    (Size::Small, cur + (self.pot() as f64 * 0.33).round() as i64),
                    (Size::Large, cur + (self.pot() as f64 * 0.75).round() as i64),
                ],
                1 => vec![(Size::TwoHalf, (cur as f64 * 2.5).round() as i64)],
                _ => vec![],
            }
        };
        let mut raises: Vec<(Size, i64)> = Vec::new();
        for (size, target) in targets {
            // Clamp up to the legal minimum, then turn "too big" into all-in:
            // either it reaches the stack, or it commits more than two thirds
            // of what is behind (a player that deep is committed anyway).
            let to = target.max(min_to);
            let commit = to - sc;
            if to >= max_to || commit * 3 > behind * 2 {
                raises.push((Size::AllIn, max_to));
            } else {
                raises.push((size, to));
            }
        }
        raises.push((Size::AllIn, max_to));
        raises.sort_by_key(|&(_, to)| to);
        // Merge duplicates (same amount): keep one, preferring the all-in label.
        let mut merged: Vec<(Size, i64)> = Vec::new();
        for (size, to) in raises {
            match merged.last_mut() {
                Some(last) if last.1 == to => {
                    if size == Size::AllIn {
                        last.0 = Size::AllIn;
                    }
                }
                _ => merged.push((size, to)),
            }
        }
        out.extend(
            merged
                .into_iter()
                .map(|(size, to)| Action::Raise { size, to }),
        );
        out
    }

    /// The state after `action`. Panics if the action is not legal here.
    pub fn apply(&self, action: Action) -> BettingState {
        assert!(
            self.legal_actions().contains(&action),
            "illegal action {action:?} at history {}",
            self.history
        );
        let mut s = self.clone();
        let p = self.to_act;
        s.history.push(action.code());
        s.street_history.push(action.code());
        let first_action = self.actions == 0;
        s.actions += 1;
        match action {
            Action::Fold => {
                s.terminal = Some(Terminal::Fold { folder: p });
            }
            Action::Check => {
                if first_action {
                    s.to_act = 1 - p;
                } else {
                    s.end_street();
                }
            }
            Action::Call => {
                s.committed[p] += self.current_to() - self.street_commit(p);
                // A preflop limp does not close the action: the big blind
                // still has the option to check or raise.
                if self.street == 0 && first_action && self.raises == 0 {
                    s.to_act = 1 - p;
                } else {
                    s.end_street();
                }
            }
            Action::Raise { to, .. } => {
                let increment = to - self.current_to();
                if increment >= self.last_raise {
                    s.last_raise = increment;
                }
                s.committed[p] += to - self.street_commit(p);
                s.raises += 1;
                s.aggressor = Some(p);
                s.to_act = 1 - p;
            }
        }
        s
    }

    fn end_street(&mut self) {
        let someone_all_in = self.behind(0) == 0 || self.behind(1) == 0;
        if self.street == 3 || someone_all_in {
            self.terminal = Some(Terminal::Showdown);
            return;
        }
        self.street += 1;
        self.street_start = self.committed;
        self.raises = 0;
        self.last_raise = 0;
        self.actions = 0;
        self.to_act = 1; // the big blind acts first after the flop
        self.aggressor_before_street = self.aggressor;
        self.history.push('/');
        self.street_history.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(size: Size, to: i64) -> Action {
        Action::Raise { size, to }
    }

    #[test]
    fn opening_menu_at_25_bb() {
        let s = BettingState::new(BettingConfig::heads_up(25.0));
        assert_eq!(
            s.legal_actions(),
            vec![
                Action::Fold,
                Action::Call,
                r(Size::Open, 300),
                r(Size::AllIn, 2500)
            ]
        );
    }

    #[test]
    fn open_merges_with_all_in_when_stack_is_short() {
        // 2.5 bb: opening to 3 bb is more than the stack, so it IS the shove.
        let s = BettingState::new(BettingConfig::heads_up(2.5));
        assert_eq!(
            s.legal_actions(),
            vec![Action::Fold, Action::Call, r(Size::AllIn, 250)]
        );
    }

    #[test]
    fn two_thirds_commitment_becomes_all_in() {
        // 4 bb: opening to 3 bb puts 2.5 bb of the 3.5 bb behind (71% > 2/3).
        let s = BettingState::new(BettingConfig::heads_up(4.0));
        assert_eq!(
            s.legal_actions(),
            vec![Action::Fold, Action::Call, r(Size::AllIn, 400)]
        );
        // 5 bb: 2.5 of 4.5 behind (56%), the open stays a normal raise.
        let s = BettingState::new(BettingConfig::heads_up(5.0));
        assert!(s.legal_actions().contains(&r(Size::Open, 300)));
    }

    #[test]
    fn limp_then_check_goes_to_the_flop() {
        let s = BettingState::new(BettingConfig::heads_up(25.0));
        let s = s.apply(Action::Call); // limp
        assert_eq!(s.street(), 0);
        assert_eq!(s.to_act(), 1);
        assert_eq!(
            s.legal_actions(),
            vec![Action::Check, r(Size::Open, 300), r(Size::AllIn, 2500)]
        );
        let s = s.apply(Action::Check);
        assert_eq!(s.street(), 1);
        assert_eq!(s.to_act(), 1, "big blind acts first postflop");
        assert_eq!(s.street_start_pot(), 200);
        assert_eq!(s.history(), "cx/");
    }

    #[test]
    fn small_blind_fold_loses_the_blind() {
        let s = BettingState::new(BettingConfig::heads_up(25.0)).apply(Action::Fold);
        assert_eq!(s.terminal(), Some(Terminal::Fold { folder: 0 }));
        assert_eq!(s.committed(), [50, 100]);
    }

    #[test]
    fn preflop_raise_cap_is_three_and_last_is_all_in() {
        let s = BettingState::new(BettingConfig::heads_up(25.0));
        let s = s.apply(r(Size::Open, 300));
        // Big blind answers: fold, call, re-raise to 3x the raise = 9 bb, all-in.
        assert_eq!(
            s.legal_actions(),
            vec![
                Action::Fold,
                Action::Call,
                r(Size::ThreeX, 900),
                r(Size::AllIn, 2500)
            ]
        );
        let s = s.apply(r(Size::ThreeX, 900));
        // Third raise can only be the shove.
        assert_eq!(
            s.legal_actions(),
            vec![Action::Fold, Action::Call, r(Size::AllIn, 2500)]
        );
        let s = s.apply(r(Size::AllIn, 2500));
        // Facing an all-in: fold or call only.
        assert_eq!(s.legal_actions(), vec![Action::Fold, Action::Call]);
        let s = s.apply(Action::Call);
        assert_eq!(s.terminal(), Some(Terminal::Showdown));
        assert_eq!(s.committed(), [2500, 2500]);
    }

    #[test]
    fn postflop_menu_clamps_the_small_bet_to_one_big_blind() {
        let s = BettingState::new(BettingConfig::heads_up(25.0))
            .apply(Action::Call)
            .apply(Action::Check);
        // Pot 200: 33% = 66 is below the minimum bet (100), 75% = 150.
        assert_eq!(
            s.legal_actions(),
            vec![
                Action::Check,
                r(Size::Small, 100),
                r(Size::Large, 150),
                r(Size::AllIn, 2400)
            ]
        );
    }

    #[test]
    fn postflop_raise_is_two_and_a_half_times_the_bet() {
        let s = BettingState::new(BettingConfig::heads_up(25.0))
            .apply(Action::Call)
            .apply(Action::Check)
            .apply(r(Size::Large, 150));
        assert_eq!(
            s.legal_actions(),
            vec![
                Action::Fold,
                Action::Call,
                r(Size::TwoHalf, 375),
                r(Size::AllIn, 2400)
            ]
        );
    }

    #[test]
    fn aggressor_is_remembered_across_streets() {
        let s = BettingState::new(BettingConfig::heads_up(25.0))
            .apply(r(Size::Open, 300))
            .apply(Action::Call);
        assert_eq!(s.street(), 1);
        assert_eq!(s.aggressor_before_street(), Some(0));
        assert_eq!(s.street_start_pot(), 600);
    }

    #[test]
    fn tiny_stack_tree_has_the_hand_counted_shape() {
        // See tree.rs for the full count; here just the flop menu at 2 bb:
        // every bet size reaches the stack, so only check and shove remain.
        let s = BettingState::new(BettingConfig::heads_up(2.0))
            .apply(Action::Call)
            .apply(Action::Check);
        assert_eq!(s.legal_actions(), vec![Action::Check, r(Size::AllIn, 100)]);
    }
}
