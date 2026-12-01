//! The CFR blueprint as a playing bot.
//!
//! - `translate`: maps a real bet size onto the abstract menu (pseudo-harmonic
//!   mapping). Pure functions with no poker state, so they are easy to test.
//!
//! Still to come: rebuilding the abstract betting state from an observation,
//! the bot itself, and its fallbacks.

pub mod translate;
