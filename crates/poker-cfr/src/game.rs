//! The interface between a game and the solvers.
//!
//! Design notes (the "why"):
//! - Two players, zero-sum. `utility` is always the payoff of player 0; player
//!   1 receives its negative. Poker later: chips won by player 0.
//! - The solver never looks inside a state. It only asks: what kind of node is
//!   this, how many actions, what does action i lead to, and which information
//!   set does the acting player see. That is all CFR needs.
//! - `Key` is whatever identifies an information set. Strings are fine for
//!   Kuhn/Leduc; the poker game will use a compact integer key.
//! - The terminal utility is a method of the game, so changing the payoff
//!   model later (chips -> tournament win probability) means changing one
//!   game, never the solver.

use crate::rng::SplitMix64;
use std::fmt::Debug;
use std::hash::Hash;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Chance,
    Terminal,
    /// The player (0 or 1) who must act.
    Player(usize),
}

pub trait Game {
    type State: Clone;
    type Key: Clone + Eq + Hash + Ord + Debug;

    fn root(&self) -> Self::State;
    fn kind(&self, s: &Self::State) -> NodeKind;
    /// Payoff to player 0 at a terminal node.
    fn utility(&self, s: &Self::State) -> f64;
    /// Number of children (chance outcomes or legal actions).
    fn action_count(&self, s: &Self::State) -> usize;
    /// Probabilities of the chance outcomes; only called at chance nodes.
    fn chance_probs(&self, s: &Self::State) -> Vec<f64>;
    /// The state reached by choice `i` (an action index or a chance outcome).
    fn apply(&self, s: &Self::State, i: usize) -> Self::State;
    /// What `player` knows at `s` (own private info plus public history).
    fn infoset(&self, s: &Self::State, player: usize) -> Self::Key;

    /// Draw ONE chance outcome and return the state it leads to.
    ///
    /// The sampling solver calls this instead of listing every outcome. The
    /// default goes through `chance_probs` and `apply`, which is fine for Kuhn
    /// and Leduc. A game with a huge number of outcomes (a poker deal) overrides
    /// it to sample directly and never has to enumerate them.
    fn sample_chance(&self, s: &Self::State, rng: &mut SplitMix64) -> Self::State {
        let probs = self.chance_probs(s);
        let i = rng.sample(&probs);
        self.apply(s, i)
    }
}
