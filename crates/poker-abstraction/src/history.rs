//! How the betting past is turned into an infoset key.
//!
//! Which part of the past an information set remembers is a design choice
//! with a large effect on size, so it is a switch, not a hard-coded rule.
//! To try a new idea, add a variant here; the solver does not change.
//!
//! All modes keep the player and the current street's betting. They differ in
//! how much of the EARLIER streets they remember. Every mode must keep the pot
//! at the start of the street: it fixes the stacks and the meaning of the
//! pot-fraction bet sizes, so merged nodes always have the same legal actions
//! (a test in tree.rs checks this on every depth).

use crate::betting::BettingState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryMode {
    /// Every action of every street.
    Full,
    /// Current street's actions + pot at street start + last earlier aggressor.
    PotAndAggressor,
    /// Current street's actions + pot at street start.
    PotOnly,
}

impl HistoryMode {
    pub const ALL: [HistoryMode; 3] = [
        HistoryMode::Full,
        HistoryMode::PotAndAggressor,
        HistoryMode::PotOnly,
    ];

    pub fn name(self) -> &'static str {
        match self {
            HistoryMode::Full => "Full",
            HistoryMode::PotAndAggressor => "PotAndAggressor",
            HistoryMode::PotOnly => "PotOnly",
        }
    }
}

/// The betting part of an infoset key (the hand bucket is added by the game).
pub fn history_key(s: &BettingState, mode: HistoryMode) -> String {
    let p = s.to_act();
    match mode {
        HistoryMode::Full => format!("{p}|{}", s.history()),
        HistoryMode::PotAndAggressor => {
            let agg = match s.aggressor_before_street() {
                None => 'n',
                Some(0) => 's',
                Some(_) => 'b',
            };
            format!(
                "{p}|{}|{}|{agg}|{}",
                s.street(),
                s.street_start_pot(),
                s.street_history()
            )
        }
        HistoryMode::PotOnly => format!(
            "{p}|{}|{}|{}",
            s.street(),
            s.street_start_pot(),
            s.street_history()
        ),
    }
}
