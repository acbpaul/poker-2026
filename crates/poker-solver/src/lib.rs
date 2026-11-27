//! Solvers. Stage 1: the all-in equity table. Stage 2: the heads-up push/fold game.

pub mod classes;
pub mod equity;
pub mod pushfold;
pub mod symmetry;

pub use classes::{CLASS_COUNT, HandClass};
pub use equity::{
    EquityError, EquityTable, Progress, build_table_with, equity_with_board, exact_orbit_equity,
};
pub use pushfold::{
    PushFoldSolution, PushFoldSolver, PushFoldTable, build_table, class_pair_probabilities,
};
pub use symmetry::{
    Orbit, all_hands, canonical_key, key_to_hands, orbits_of, suit_permutations, swapped_key,
};
