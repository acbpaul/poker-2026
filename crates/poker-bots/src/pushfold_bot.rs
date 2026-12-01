//! The solved heads-up push/fold strategy, as a bot.
//!
//! The solver only covers two decisions, so the bot uses it only there:
//!   1. the small blind's first decision (everyone before him folded and only
//!      the big blind is left behind): push all-in or fold;
//!   2. the big blind facing an all-in: call or fold.
//! Every other situation (postflop, limps, smaller raises, three or more
//! players, stacks deeper than the table) goes to the tight-aggressive bot.

use std::path::Path;
use std::sync::Arc;

use poker_core::bot::Bot;
use poker_core::hand::{Action, LegalActions, Street};
use poker_core::observation::Observation;
use poker_core::rng::SplitMix64;
use poker_solver::{EquityError, HandClass, PushFoldTable};

use crate::baseline::TightAggressive;

const NO_ANTE_FILE: &str = "pushfold_ante_0.00.bin";
const ANTE_FILE: &str = "pushfold_ante_0.10.bin";

/// The two solved tables (no ante and a 0.1 big blind ante). Shared between
/// bots through an `Arc` (a reference-counted pointer), so building a fresh
/// bot per match does not copy the tables.
pub struct PushFoldTables {
    no_ante: PushFoldTable,
    with_ante: PushFoldTable,
}

impl PushFoldTables {
    pub fn new(no_ante: PushFoldTable, with_ante: PushFoldTable) -> PushFoldTables {
        PushFoldTables { no_ante, with_ante }
    }

    /// Reads `pushfold_ante_0.00.bin` and `pushfold_ante_0.10.bin` from `dir`.
    pub fn load(dir: &Path) -> Result<PushFoldTables, EquityError> {
        Ok(PushFoldTables::new(
            PushFoldTable::load(&dir.join(NO_ANTE_FILE))?,
            PushFoldTable::load(&dir.join(ANTE_FILE))?,
        ))
    }

    /// The deepest effective stack (in big blinds) both tables cover.
    pub fn max_stack(&self) -> f64 {
        let last = |t: &PushFoldTable| t.stack_at(t.stack_count() - 1);
        last(&self.no_ante).min(last(&self.with_ante))
    }

    /// Blends the two tables linearly by the ante (as a fraction of the big
    /// blind): at the no-ante table's ante we use it, at the other table's ante we
    /// use that one, in between we mix, and outside we use the nearest.
    /// An approximation, but a smooth and sensible one.
    fn blend(&self, ante_bb: f64, value: impl Fn(&PushFoldTable) -> f64) -> f64 {
        let (low, high) = (self.no_ante.ante(), self.with_ante.ante());
        let weight = if high > low {
            ((ante_bb - low) / (high - low)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (1.0 - weight) * value(&self.no_ante) + weight * value(&self.with_ante)
    }

    pub fn push_probability(&self, stack_bb: f64, ante_bb: f64, class: HandClass) -> f64 {
        self.blend(ante_bb, |t| t.push_probability(stack_bb, class))
    }

    pub fn call_probability(&self, stack_bb: f64, ante_bb: f64, class: HandClass) -> f64 {
        self.blend(ante_bb, |t| t.call_probability(stack_bb, class))
    }
}

/// The two decisions the solver covers.
enum Spot {
    SmallBlindFirstToAct,
    BigBlindFacingShove,
}

/// Which covered spot (if any) this decision is.
fn covered_spot(obs: &Observation, legal: &LegalActions) -> Option<Spot> {
    if obs.street != Street::Preflop || obs.live_opponents() != 1 {
        return None;
    }
    let opponent = (0..obs.stacks.len()).find(|&s| s != obs.seat && !obs.folded[s])?;

    if obs.seat == obs.small_blind_seat && opponent == obs.big_blind_seat {
        // Nobody has done anything but fold (and I have not acted yet).
        let first_to_act = obs.actions.iter().all(|a| a.action == Action::Fold);
        if first_to_act && legal.fold && legal.raise.is_some() {
            return Some(Spot::SmallBlindFirstToAct);
        }
    }
    if obs.seat == obs.big_blind_seat && opponent == obs.small_blind_seat {
        // The small blind shoved: either he is all-in, or he is the deeper
        // stack and his raise covers everything I have (calling puts ME
        // all-in). Both are the push/fold game's "call or fold an all-in";
        // checking only "he has no chips left" missed the second case, which
        // happens in about half of all tournament hands (unequal stacks).
        let covers_me = obs.to_call() >= obs.stacks[obs.seat];
        if (obs.stacks[opponent] == 0 || covers_me)
            && obs.to_call() > 0
            && legal.fold
            && legal.call.is_some()
        {
            return Some(Spot::BigBlindFacingShove);
        }
    }
    None
}

/// The solver's stack: the effective stack before blinds AND antes, in big blinds.
/// The engine already took the antes out of the stacks, so we add them back.
fn stack_in_big_blinds(obs: &Observation) -> f64 {
    (obs.effective_stack() + obs.config.ante) as f64 / obs.config.big_blind as f64
}

pub struct PushFoldBot {
    tables: Arc<PushFoldTables>,
    fallback: TightAggressive,
    rng: SplitMix64,
    /// Deeper than this (in big blinds) the fallback plays. Never deeper than the table.
    max_stack_bb: f64,
}

impl PushFoldBot {
    /// `seed` drives the coin flips of the mixed strategy (reproducible).
    pub fn new(tables: Arc<PushFoldTables>, seed: u64) -> PushFoldBot {
        PushFoldBot {
            tables,
            fallback: TightAggressive,
            rng: SplitMix64::new(seed),
            max_stack_bb: 20.0,
        }
    }

    /// Plays the table only up to this many big blinds (default 20).
    pub fn with_max_stack(mut self, max_stack_bb: f64) -> PushFoldBot {
        self.max_stack_bb = max_stack_bb;
        self
    }

    /// True with the given probability.
    fn coin(&mut self, probability: f64) -> bool {
        (self.rng.below(1_000_000) as f64) < probability * 1_000_000.0
    }
}

impl Bot for PushFoldBot {
    fn name(&self) -> String {
        "push-fold".to_string()
    }

    fn act(&mut self, obs: &Observation, legal: &LegalActions) -> Action {
        let stack_bb = stack_in_big_blinds(obs);
        if stack_bb > self.max_stack_bb.min(self.tables.max_stack()) {
            return self.fallback.act(obs, legal);
        }
        let class = HandClass::from_cards(obs.hole);
        let ante_bb = obs.config.ante as f64 / obs.config.big_blind as f64;

        match covered_spot(obs, legal) {
            Some(Spot::SmallBlindFirstToAct) => {
                let probability = self.tables.push_probability(stack_bb, ante_bb, class);
                if self.coin(probability) {
                    match legal.raise {
                        Some(range) => Action::RaiseTo(range.max_to), // all-in
                        None => self.fallback.act(obs, legal),
                    }
                } else {
                    Action::Fold
                }
            }
            Some(Spot::BigBlindFacingShove) => {
                let probability = self.tables.call_probability(stack_bb, ante_bb, class);
                if self.coin(probability) {
                    Action::Call
                } else {
                    Action::Fold
                }
            }
            None => self.fallback.act(obs, legal),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use poker_core::Chips;
    use poker_core::bot::play_hand;
    use poker_core::card::{Card, parse_cards};
    use poker_core::deck::Deck;
    use poker_core::hand::{Hand, HandConfig};
    use poker_solver::CLASS_COUNT;

    fn class(name: &str) -> HandClass {
        HandClass::from_name(name).unwrap()
    }

    /// A table for stacks 1..=`count` big blinds (step 1) where each listed class
    /// has a fixed probability at every depth.
    fn table_depths(
        ante: f64,
        count: usize,
        push: &[(&str, f32)],
        call: &[(&str, f32)],
    ) -> PushFoldTable {
        let mut p = vec![0.0f32; count * CLASS_COUNT];
        let mut c = vec![0.0f32; count * CLASS_COUNT];
        for k in 0..count {
            for (name, value) in push {
                p[k * CLASS_COUNT + class(name).index()] = *value;
            }
            for (name, value) in call {
                c[k * CLASS_COUNT + class(name).index()] = *value;
            }
        }
        PushFoldTable::from_raw(ante, 1.0, 1.0, count, p, c)
    }

    /// The usual 20-depth table.
    fn table(ante: f64, push: &[(&str, f32)], call: &[(&str, f32)]) -> PushFoldTable {
        table_depths(ante, 20, push, call)
    }

    /// Without ante: aces and kings push, aces call. With ante: queens push too, kings call.
    fn tables() -> Arc<PushFoldTables> {
        Arc::new(PushFoldTables::new(
            table(0.0, &[("AA", 1.0), ("KK", 1.0)], &[("AA", 1.0)]),
            table(
                0.1,
                &[("AA", 1.0), ("KK", 1.0), ("QQ", 1.0)],
                &[("AA", 1.0), ("KK", 1.0)],
            ),
        ))
    }

    /// A hand with chosen cards. `order` lists seats starting from the small
    /// blind (the engine's dealing order); `holes[seat]` are that seat's cards.
    fn hand_with(
        stacks: &[Chips],
        button: usize,
        ante: Chips,
        order: &[usize],
        holes: &[&str],
    ) -> Hand {
        let parsed: Vec<Vec<Card>> = holes.iter().map(|h| parse_cards(h).unwrap()).collect();
        let mut top = Vec::new();
        for round in 0..2 {
            for &seat in order {
                top.push(parsed[seat][round]);
            }
        }
        top.extend(parse_cards("2h 9s Jc 3d 4h").unwrap());
        let config = HandConfig {
            small_blind: 50,
            big_blind: 100,
            ante,
        };
        Hand::new(config, button, stacks, Deck::stacked(&top).unwrap()).unwrap()
    }

    fn heads_up(stacks: [Chips; 2], seat0: &str, seat1: &str) -> Hand {
        hand_with(&stacks, 0, 0, &[0, 1], &[seat0, seat1])
    }

    /// What `bot` would do right now for the player to act.
    fn decision(bot: &mut impl Bot, hand: &Hand) -> Action {
        let seat = hand.current_player().unwrap();
        let obs = Observation::new(hand, seat).unwrap();
        bot.act(&obs, &hand.legal_actions().unwrap())
    }

    fn bot() -> PushFoldBot {
        PushFoldBot::new(tables(), 1)
    }

    #[test]
    fn small_blind_pushes_or_folds_by_the_table() {
        // 10 big blinds each (1000 chips, big blind 100).
        let strong = heads_up([1000, 1000], "As Ad", "7h 3s");
        assert_eq!(decision(&mut bot(), &strong), Action::RaiseTo(1000));
        let weak = heads_up([1000, 1000], "7c 2d", "As Ad");
        assert_eq!(decision(&mut bot(), &weak), Action::Fold);
    }

    #[test]
    fn big_blind_calls_or_folds_a_shove_by_the_table() {
        let play = |hole: &str| {
            let mut hand = heads_up([1000, 1000], "Ks Kd", hole);
            hand.apply(Action::RaiseTo(1000)).unwrap(); // the small blind shoves
            decision(&mut bot(), &hand)
        };
        assert_eq!(play("As Ad"), Action::Call);
        assert_eq!(play("7c 2d"), Action::Fold);
    }

    #[test]
    fn a_deeper_small_blinds_shove_that_covers_me_uses_the_table() {
        // The small blind has 1500, the big blind 1000. Shoving puts the big
        // blind all-in but leaves the small blind 500 chips, so "the opponent
        // has no chips left" is false; it is still the push/fold game's
        // call-or-fold spot. The table calls only aces: kings must FOLD here.
        // (The tight-aggressive fallback would call kings, which is how the
        // old check gave itself away.)
        let play = |hole: &str| {
            let mut hand = heads_up([1500, 1000], "Qs Qd", hole);
            hand.apply(Action::RaiseTo(1000)).unwrap();
            decision(&mut bot(), &hand)
        };
        assert_eq!(play("As Ad"), Action::Call);
        assert_eq!(play("Ks Kd"), Action::Fold);
        assert_eq!(
            play("Ks Kd"),
            Action::Fold,
            "deterministic for a pure strategy"
        );
    }

    #[test]
    fn max_stack_extends_the_table_range() {
        // Tables that reach 30 big blinds, where queens always push.
        let deep_tables = Arc::new(PushFoldTables::new(
            table_depths(0.0, 30, &[("QQ", 1.0)], &[]),
            table_depths(0.1, 30, &[("QQ", 1.0)], &[]),
        ));
        assert_eq!(deep_tables.max_stack(), 30.0);

        // 25 big blinds. By default the bot stops at 20, so the tight-aggressive
        // fallback decides: it opens to 3 big blinds instead of shoving queens.
        let hand = heads_up([2500, 2500], "Qs Qd", "7h 3s");
        let mut default_bot = PushFoldBot::new(Arc::clone(&deep_tables), 1);
        assert_eq!(decision(&mut default_bot, &hand), Action::RaiseTo(300));

        // With the range extended to 30, the table takes over and queens push.
        let mut extended = PushFoldBot::new(deep_tables, 1).with_max_stack(30.0);
        assert_eq!(decision(&mut extended, &hand), Action::RaiseTo(2500));
    }

    #[test]
    fn deep_stacks_and_uncovered_spots_use_the_fallback() {
        let mut tag = TightAggressive;

        // 25 big blinds: deeper than the table, so the tight-aggressive bot decides.
        let deep = heads_up([2500, 2500], "As Ad", "7h 3s");
        assert_eq!(decision(&mut bot(), &deep), decision(&mut tag, &deep));
        assert_eq!(decision(&mut bot(), &deep), Action::RaiseTo(300));

        // Big blind facing a smaller raise (not all-in).
        let mut raised = heads_up([1000, 1000], "As Ad", "Ts Td");
        raised.apply(Action::RaiseTo(300)).unwrap();
        assert_eq!(decision(&mut bot(), &raised), decision(&mut tag, &raised));

        // Postflop: the small blind limps, the big blind checks, then the flop.
        let mut flop = heads_up([1000, 1000], "As Ad", "Ks Kd");
        flop.apply(Action::Call).unwrap();
        flop.apply(Action::Check).unwrap();
        assert_eq!(decision(&mut bot(), &flop), decision(&mut tag, &flop));

        // Three-handed with a limp from the button: more than one opponent left.
        let mut limped = hand_with(&[1000; 3], 0, 0, &[1, 2, 0], &["7h 3s", "As Ad", "Ks Kd"]);
        limped.apply(Action::Call).unwrap(); // the button limps
        assert_eq!(decision(&mut bot(), &limped), decision(&mut tag, &limped));
    }

    #[test]
    fn three_handed_after_the_button_folds_is_covered() {
        // Seat 0 (button) folds; seat 1 is the small blind, seat 2 the big blind.
        let mut hand = hand_with(&[1000; 3], 0, 0, &[1, 2, 0], &["7h 3s", "Ks Kd", "As Ad"]);
        hand.apply(Action::Fold).unwrap();
        assert_eq!(hand.current_player(), Some(1));
        assert_eq!(decision(&mut bot(), &hand), Action::RaiseTo(1000)); // kings push
        hand.apply(Action::RaiseTo(1000)).unwrap();
        assert_eq!(decision(&mut bot(), &hand), Action::Call); // aces call
    }

    #[test]
    fn antes_are_blended_and_depth_is_limited() {
        let t = tables();
        let queens = class("QQ");
        assert_eq!(t.push_probability(10.0, 0.0, queens), 0.0);
        assert!((t.push_probability(10.0, 0.05, queens) - 0.5).abs() < 1e-9);
        assert_eq!(t.push_probability(10.0, 0.1, queens), 1.0);
        assert_eq!(t.push_probability(10.0, 0.5, queens), 1.0); // beyond the table: nearest end
        assert!((t.call_probability(10.0, 0.05, class("KK")) - 0.5).abs() < 1e-9);
        assert_eq!(t.max_stack(), 20.0);

        // An ante in a real hand: stacks of 1000 before the 10-chip ante are still 10 big blinds.
        let hand = hand_with(&[1000, 1000], 0, 10, &[0, 1], &["Qs Qd", "7h 3s"]);
        let obs = Observation::new(&hand, 0).unwrap();
        assert!((stack_in_big_blinds(&obs) - 10.0).abs() < 1e-9);
        // Ante is 0.1 big blind, so queens push with the "ante" table's full probability.
        assert_eq!(decision(&mut bot(), &hand), Action::RaiseTo(990));

        // Limiting the depth sends a 10-big-blind stack to the fallback. Queens tell
        // the two paths apart: the table (no ante) folds them, while the
        // tight-aggressive bot shoves with any playable hand at 10 big blinds or fewer.
        let queens = heads_up([1000, 1000], "Qs Qd", "7h 3s");
        assert_eq!(decision(&mut bot(), &queens), Action::Fold);
        let mut shallow_only = PushFoldBot::new(tables(), 1).with_max_stack(5.0);
        assert_eq!(decision(&mut shallow_only, &queens), Action::RaiseTo(1000));
    }

    #[test]
    fn mixed_strategies_follow_their_probabilities() {
        let mixed = Arc::new(PushFoldTables::new(
            table(0.0, &[("72o", 0.3)], &[]),
            table(0.1, &[("72o", 0.3)], &[]),
        ));
        let hand = heads_up([1000, 1000], "7c 2d", "As Ad");
        let mut bot = PushFoldBot::new(mixed, 42);
        let trials = 20_000;
        let pushes = (0..trials)
            .filter(|_| decision(&mut bot, &hand) == Action::RaiseTo(1000))
            .count();
        let frequency = pushes as f64 / trials as f64;
        assert!((frequency - 0.3).abs() < 0.015, "pushed {frequency}");
    }

    /// Deeper than the table the bot IS the tight-aggressive bot, hand for hand.
    #[test]
    fn deep_stacks_play_identically_to_tight_aggressive() {
        let config = HandConfig {
            small_blind: 50,
            big_blind: 100,
            ante: 0,
        };
        for seed in 0..100 {
            let new_hand =
                || Hand::new(config, 0, &[10_000, 10_000], Deck::from_seed(seed)).unwrap();
            let mut with_pf = new_hand();
            let mut with_tag = new_hand();
            let mut bots: Vec<Box<dyn Bot>> = vec![Box::new(bot()), Box::new(TightAggressive)];
            let mut reference: Vec<Box<dyn Bot>> =
                vec![Box::new(TightAggressive), Box::new(TightAggressive)];
            play_hand(&mut with_pf, &mut bots).unwrap();
            play_hand(&mut with_tag, &mut reference).unwrap();
            assert_eq!(with_pf.events(), with_tag.events(), "seed {seed}");
        }
    }

    #[test]
    fn tables_load_from_files() {
        let dir = std::env::temp_dir().join(format!("poker_pf_bot_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        table(0.0, &[("AA", 1.0)], &[("KK", 0.5)])
            .save(&dir.join(NO_ANTE_FILE))
            .unwrap();
        table(0.1, &[("AA", 1.0)], &[("KK", 0.75)])
            .save(&dir.join(ANTE_FILE))
            .unwrap();

        let loaded = PushFoldTables::load(&dir).unwrap();
        assert_eq!(loaded.push_probability(8.0, 0.0, class("AA")), 1.0);
        assert!((loaded.call_probability(8.0, 0.0, class("KK")) - 0.5).abs() < 1e-6);
        assert!((loaded.call_probability(8.0, 0.1, class("KK")) - 0.75).abs() < 1e-6);
        let _ = std::fs::remove_dir_all(&dir);

        assert!(
            PushFoldTables::load(&dir).is_err(),
            "missing files must be an error"
        );
        assert_eq!(bot().name(), "push-fold");
    }
}
