//! Generic counterfactual-regret-minimization (CFR) toolkit for two-player
//! zero-sum games with imperfect information.
//!
//! Layout:
//! - `game`: the `Game` trait every game implements (Kuhn, Leduc, later poker).
//! - `cfr`: full-traversal solvers (vanilla CFR and CFR+).
//! - `mccfr`: external-sampling Monte Carlo CFR (the one that scales).
//! - `train`: parallel, deterministic, resumable training on top of `mccfr`.
//! - `best_response`: exact exploitability, the yardstick for every solver.
//! - `kuhn`, `leduc`: tiny validation games with known answers.

pub mod best_response;
pub mod cfr;
pub mod game;
pub mod kuhn;
pub mod leduc;
pub mod mccfr;
pub mod rng;
pub mod train;
