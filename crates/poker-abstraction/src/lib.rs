//! Abstraction for the heads-up CFR bot.
//!
//! - `betting`: the abstract action menu and the betting state machine
//!   (what each player may do, when a street or the hand ends).
//! - `history`: how the betting past is compressed into an infoset key.
//! - `tree`: walks the whole betting tree and counts infosets, so we know the
//!   size of the problem BEFORE spending hours training it.
//! - `draws`: flush and straight draw flags that use at least one hole card.
//! - `buckets`: strength percentile among all possible hands, tiers, and the
//!   final hand bucket (tier x draw flag) used in infoset keys.

pub mod betting;
pub mod buckets;
pub mod draws;
pub mod history;
pub mod tree;
