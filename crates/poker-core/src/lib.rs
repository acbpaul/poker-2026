//! Core poker types and hand evaluation.

pub mod bot;
pub mod card;
pub mod deck;
pub mod eval;
pub mod fast;
pub mod hand;
pub mod observation;
pub mod pot;
pub mod rng;
pub mod tournament;

/// A number of chips. Unsigned: no fractions, no negative stacks.
/// A type alias gives one place to change if we ever need a bigger type.
pub type Chips = u64;

#[cfg(test)]
mod test_util;
