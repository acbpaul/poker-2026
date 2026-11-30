//! The terminal payoff, kept separate from the game rules on purpose.
//!
//! The game decides WHAT happened (who won, how much each side put in). The
//! utility decides how much that is worth. Chips today; later a tournament
//! win-probability value can replace it without touching the game or solver.

/// What happened at the end of a hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// `None` means the hand was split (tied showdown).
    pub winner: Option<usize>,
    /// Chips each player put into the pot, in betting units (100 per big blind).
    pub committed: [i64; 2],
}

/// Payoff to player 0 (the small blind). Player 1 gets its negative.
pub trait Utility {
    fn utility(&self, outcome: &Outcome) -> f64;
}

/// Plain chip result, measured in big blinds.
#[derive(Clone, Copy, Debug, Default)]
pub struct ChipUtility;

impl Utility for ChipUtility {
    fn utility(&self, o: &Outcome) -> f64 {
        let bb = poker_abstraction::betting::BB as f64;
        match o.winner {
            Some(0) => o.committed[1] as f64 / bb,
            Some(_) => -(o.committed[0] as f64) / bb,
            None => 0.0,
        }
    }
}
