//! Heads-up no-limit hold'em as a `poker_cfr::game::Game`.
//!
//! - `utility`: the pluggable terminal payoff (chips now, tournament value later).
//! - `checkpoint`: saving and loading a training run (binary, versioned).
//! - `game`: the game itself: deal, abstract betting, bucketed infosets.

pub mod checkpoint;
pub mod game;
pub mod utility;
