//! `CfrBot`: plays the blueprint in the real game.
//!
//! One decision, step by step:
//! 1. Out-of-scope hands go elsewhere: antes or more than two players go to
//!    the push/fold bot (which falls back to tight-aggressive). A SHALLOW hand
//!    (effective stack at or below the shallow limit, default 10 bb, at the
//!    start of the hand) uses the solved push/fold table in the two spots it
//!    covers (small blind's first action, big blind facing a shove); the
//!    other shallow spots go to the blueprint by default, or to
//!    tight-aggressive (the push/fold bot's own fallback, the original
//!    behaviour; see `Uncovered`). Measured in the arena (10,000 pairs): the
//!    default is never worse and better against random and tight-aggressive. Deeper than the
//!    blueprint's stack is a loud error (agreed: it must never happen in the
//!    formats we test, so silently guessing would hide a setup mistake).
//! 2. Replay the real actions in the abstract game (`sync`).
//! 3. Detached (the abstract hand is over, the real one is not): check if
//!    possible, otherwise call; never fold (agreed: we already treated the hand
//!    as all-in, so our range is strong and the chips are committed).
//! 4. Look up the infoset (hand bucket + betting key, exactly as in
//!    training). Never seen in training: uniform over the abstract actions.
//! 5. Apply the policy (raw average strategy, or thresholded), sample an
//!    abstract action, and turn it into a real action sized from the REAL pot
//!    and bets (agreed design: the abstract state stays at 25 bb for lookups).
//!
//! Optional second blueprint (`with_small_blueprint`): a blueprint trained at a
//! shallower stack (for example 15 bb) plays the hands whose effective stack at
//! the start is at or below a switch point (for example 20 bb); the main
//! blueprint plays the deeper ones. The choice is made once per hand. The
//! small blueprint may play hands slightly DEEPER than it was trained for
//! (16-20 bb with a 15 bb blueprint): that is fine mechanically, because a
//! real all-in is always read as the abstract all-in and our own all-in is
//! always the real one; whether it is fine strategically is what the arena
//! measures.
//!
//! Every fallback is counted in `CfrStats`, which the arena prints, so we can
//! see how often each one happens instead of guessing.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use poker_abstraction::betting::{Action as AbsAction, Size};
use poker_abstraction::buckets::BoardStrengths;
use poker_abstraction::history::history_key;
use poker_bots::{PushFoldBot, PushFoldTables};
use poker_core::Chips;
use poker_core::bot::Bot;
use poker_core::card::Card;
use poker_core::hand::{Action, LegalActions};
use poker_core::observation::{ActionRecord, Observation};
use poker_core::rng::SplitMix64;
use poker_holdem::game::HoldemKey;
use poker_solver::classes::HandClass;

use crate::blueprint::Blueprint;
use crate::sync::{Replay, is_all_in, player_of, replay, start_stacks};

/// Default shallow limit: at or below this effective stack (big blinds) the
/// push/fold table plays its spots.
pub const PUSH_FOLD_LIMIT_BB: f64 = 10.0;

/// Who plays the shallow spots the push/fold table does not cover (for
/// example the big blind facing a 3 bb open, or anything after a limp).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Uncovered {
    /// The push/fold bot's own fallback (tight-aggressive). Original behaviour.
    TightAggressive,
    /// The blueprint, through the usual replay. The default. Why it may be better:
    /// tight-aggressive folds far too much, and the blueprint already beats it
    /// at every depth we measured. Measured, not assumed: the arena compares.
    Blueprint,
}

/// The two spots the push/fold solution covers (heads-up, preflop):
/// the small blind's first action, and the big blind facing an all-in.
fn push_fold_spot(obs: &Observation, legal: &LegalActions) -> bool {
    if obs.street != poker_core::hand::Street::Preflop {
        return false;
    }
    let opponent = 1 - obs.seat; // heads-up: seats 0 and 1
    let sb_first = obs.seat == obs.small_blind_seat
        && obs.actions.is_empty()
        && legal.fold
        && legal.raise.is_some();
    // Facing a shove: the opponent is all-in, OR his raise covers my whole
    // stack (he is deeper). Same definition as the push/fold bot.
    let covers_me = obs.to_call() >= obs.stacks[obs.seat];
    let bb_facing_shove = obs.seat == obs.big_blind_seat
        && (obs.stacks[opponent] == 0 || covers_me)
        && obs.to_call() > 0
        && legal.fold
        && legal.call.is_some();
    sb_first || bb_facing_shove
}

/// How the average strategy is turned into play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Policy {
    /// Sample the average strategy as it is.
    Raw,
    /// Drop actions below this probability and renormalise. Why: near-indifferent
    /// actions keep small, noisy probabilities in an MCCFR average (see the
    /// regret check in the README); removing them may play better. Measured,
    /// not assumed: the arena compares both.
    Threshold(f64),
}

impl Policy {
    /// Turns the average strategy into the probabilities actually played.
    pub fn apply(self, strategy: &[f64]) -> Vec<f64> {
        match self {
            Policy::Raw => strategy.to_vec(),
            Policy::Threshold(t) => {
                let kept: Vec<f64> = strategy
                    .iter()
                    .map(|&p| if p >= t { p } else { 0.0 })
                    .collect();
                let total: f64 = kept.iter().sum();
                if total > 0.0 {
                    kept.iter().map(|p| p / total).collect()
                } else {
                    // Every action below the threshold (possible only with
                    // many actions): play the most likely one.
                    let best = argmax(strategy);
                    (0..strategy.len())
                        .map(|i| if i == best { 1.0 } else { 0.0 })
                        .collect()
                }
            }
        }
    }
}

fn argmax(v: &[f64]) -> usize {
    let mut best = 0;
    for (i, &x) in v.iter().enumerate() {
        if x > v[best] {
            best = i;
        }
    }
    best
}

/// Counters shared by all bots built from one arena contestant (an `Arc`, so
/// the many bots a match creates all add into the same numbers). Atomics
/// because pairs are played on several threads at once.
#[derive(Debug, Default)]
pub struct CfrStats {
    /// Hands in which the bot made at least one decision.
    pub hands: AtomicU64,
    pub decisions: AtomicU64,
    /// Hands played by the push/fold bot (effective stack <= 10 bb).
    pub shallow_hands: AtomicU64,
    /// Hands that became detached at some point.
    pub detached_hands: AtomicU64,
    /// Decisions made while detached (check/call).
    pub detached_decisions: AtomicU64,
    /// Decisions at infosets that training never visited.
    pub unseen_infosets: AtomicU64,
    /// Hands played with the small (shallow) blueprint.
    pub small_blueprint_hands: AtomicU64,
    /// Own raises the real sizing turned into all-in (2/3 rule or a cap) when
    /// the abstract action was a smaller raise.
    pub forced_all_in: AtomicU64,
}

/// A plain copy of the counters, for reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatsSnapshot {
    pub hands: u64,
    pub decisions: u64,
    pub shallow_hands: u64,
    pub small_blueprint_hands: u64,
    pub detached_hands: u64,
    pub detached_decisions: u64,
    pub unseen_infosets: u64,
    pub forced_all_in: u64,
}

impl CfrStats {
    pub fn snapshot(&self) -> StatsSnapshot {
        let g = |a: &AtomicU64| a.load(Ordering::Relaxed);
        StatsSnapshot {
            hands: g(&self.hands),
            decisions: g(&self.decisions),
            shallow_hands: g(&self.shallow_hands),
            small_blueprint_hands: g(&self.small_blueprint_hands),
            detached_hands: g(&self.detached_hands),
            detached_decisions: g(&self.detached_decisions),
            unseen_infosets: g(&self.unseen_infosets),
            forced_all_in: g(&self.forced_all_in),
        }
    }
}

fn bump(a: &AtomicU64) {
    a.fetch_add(1, Ordering::Relaxed);
}

/// What the bot must remember between its decisions in one hand: the random
/// numbers used to translate the opponent's raises (so a replay reads them the
/// same way every time) and its own abstract choices.
struct HandMemory {
    fingerprint: (u8, [Card; 2], [Chips; 2], usize),
    seen: Vec<ActionRecord>,
    draws: Vec<f64>,
    own: Vec<Option<AbsAction>>,
    detached: bool,
    shallow: bool,
    small_counted: bool,
}

pub struct CfrBot {
    name: String,
    blueprint: Arc<Blueprint>,
    policy: Policy,
    stats: Arc<CfrStats>,
    fallback: PushFoldBot,
    rng: SplitMix64,
    memory: Option<HandMemory>,
    shallow_limit_bb: f64,
    uncovered: Uncovered,
    /// Shallow blueprint and the switch point (bb): used when the effective
    /// stack at the start of the hand is at or below the switch.
    small: Option<(Arc<Blueprint>, f64)>,
}

/// Uniform number in [0, 1) from 53 random bits.
fn uniform(rng: &mut SplitMix64) -> f64 {
    (rng.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
}

/// Samples an index from probabilities that sum to 1.
fn sample(probs: &[f64], u: f64) -> usize {
    let mut acc = 0.0;
    for (i, p) in probs.iter().enumerate() {
        acc += p;
        if u < acc {
            return i;
        }
    }
    // Rounding can leave the sum a hair below 1: take the last positive one.
    probs.iter().rposition(|&p| p > 0.0).unwrap_or(0)
}

impl CfrBot {
    pub fn new(
        name: &str,
        blueprint: Arc<Blueprint>,
        push_fold: Arc<PushFoldTables>,
        policy: Policy,
        stats: Arc<CfrStats>,
        seed: u64,
    ) -> CfrBot {
        // Separate random streams for the fallback and for this bot, so adding
        // a fallback decision never shifts the bot's own coin flips.
        CfrBot {
            name: name.to_string(),
            blueprint,
            policy,
            stats,
            fallback: PushFoldBot::new(push_fold, seed ^ 0x5EED_F01D),
            rng: SplitMix64::new(seed),
            memory: None,
            shallow_limit_bb: PUSH_FOLD_LIMIT_BB,
            uncovered: Uncovered::Blueprint,
            small: None,
        }
    }

    /// Adds a shallow blueprint, used for hands whose effective stack at the
    /// start is at or below `switch_bb`; the main blueprint plays the rest.
    pub fn with_small_blueprint(mut self, small: Arc<Blueprint>, switch_bb: f64) -> CfrBot {
        assert!(
            small.stack_bb() < self.blueprint.stack_bb(),
            "the small blueprint must be shallower than the main one"
        );
        assert!(
            switch_bb >= small.stack_bb() && switch_bb < self.blueprint.stack_bb(),
            "switch {switch_bb} bb must lie between the two blueprints' stacks"
        );
        self.small = Some((small, switch_bb));
        self
    }

    /// Changes the shallow limit (big blinds) and who plays the shallow spots
    /// the push/fold table does not cover. The push/fold bot inside plays its
    /// table up to 20 bb, so limits above 20 are refused.
    pub fn with_shallow(mut self, limit_bb: f64, uncovered: Uncovered) -> CfrBot {
        assert!(
            (0.0..=20.0).contains(&limit_bb),
            "shallow limit {limit_bb} bb is outside the push/fold table's 0-20 bb"
        );
        self.shallow_limit_bb = limit_bb;
        self.uncovered = uncovered;
        self
    }

    /// Finds or starts the memory for the hand `obs` belongs to.
    fn memory_for(&mut self, obs: &Observation) -> &mut HandMemory {
        let fingerprint = (
            obs.button as u8,
            obs.hole,
            start_stacks(obs),
            obs.big_blind_seat,
        );
        let same_hand = self.memory.as_ref().is_some_and(|m| {
            m.fingerprint == fingerprint
                && m.seen.len() <= obs.actions.len()
                && m.seen[..] == obs.actions[..m.seen.len()]
        });
        if !same_hand {
            bump(&self.stats.hands);
            self.memory = Some(HandMemory {
                fingerprint,
                seen: Vec::new(),
                draws: Vec::new(),
                own: Vec::new(),
                detached: false,
                shallow: false,
                small_counted: false,
            });
        }
        let m = self.memory.as_mut().expect("set above");
        // One draw per record, made the first time the record is seen.
        while m.draws.len() < obs.actions.len() {
            m.draws.push(uniform(&mut self.rng));
        }
        m.seen = obs.actions.clone();
        if m.own.len() < obs.actions.len() + 1 {
            m.own.resize(obs.actions.len() + 1, None);
        }
        m
    }

    fn infoset_key(
        bp: &Blueprint,
        obs: &Observation,
        state: &poker_abstraction::betting::BettingState,
    ) -> HoldemKey {
        let bucket = if state.street() == 0 {
            HandClass::from_cards(obs.hole).index()
        } else {
            let strengths = BoardStrengths::new(&obs.board);
            bp.scheme().bucket(obs.hole, &obs.board, &strengths)
        };
        HoldemKey {
            bucket: bucket as u16,
            betting: history_key(state, bp.mode()),
        }
    }
}

fn check_or_call(legal: &LegalActions) -> Action {
    if legal.check {
        Action::Check
    } else {
        Action::Call
    }
}

/// Turns the chosen abstract action into a legal real action, sized from the
/// REAL pot and bets. Returns the real action and the abstract action to
/// remember (all-in if the real sizing turned it into one), plus whether a
/// smaller abstract raise was forced to all-in.
fn to_real(
    chosen: AbsAction,
    abstract_menu: &[AbsAction],
    obs: &Observation,
    legal: &LegalActions,
) -> (Action, AbsAction, bool) {
    match chosen {
        AbsAction::Fold if legal.fold => (Action::Fold, chosen, false),
        AbsAction::Fold | AbsAction::Check | AbsAction::Call => {
            let real = check_or_call(legal);
            let remembered = if real == Action::Check {
                AbsAction::Check
            } else {
                AbsAction::Call
            };
            (real, remembered, false)
        }
        AbsAction::Raise { size, .. } => {
            let Some(range) = legal.raise else {
                // The real hand allows no raise (the opponent is all-in for
                // real): call instead and remember the call.
                let real = check_or_call(legal);
                let remembered = if real == Action::Check {
                    AbsAction::Check
                } else {
                    AbsAction::Call
                };
                return (real, remembered, false);
            };
            let bb = obs.config.big_blind as f64;
            let cur = obs.current_bet as f64;
            let pot = obs.pot as f64;
            // Same formulas as the abstract tree (betting.rs), on real chips.
            let target = match size {
                Size::Open => 3.0 * bb,
                Size::ThreeX => 3.0 * cur,
                Size::Small => cur + (pot * 0.33).round(),
                Size::Large => cur + (pot * 0.75).round(),
                Size::TwoHalf => (cur * 2.5).round(),
                Size::AllIn => range.max_to as f64,
            };
            let mut to = (target as Chips).max(range.min_to);
            let behind = obs.stacks[obs.seat];
            let commit = to.saturating_sub(obs.street_bets[obs.seat]);
            // The tree's rule: committing more than two thirds of what is
            // behind is an all-in.
            if to >= range.max_to || commit * 3 > behind * 2 {
                to = range.max_to;
            }
            let all_in_menu = abstract_menu
                .iter()
                .copied()
                .find(|a| is_all_in(*a))
                .expect("every abstract node that allows a raise offers all-in");
            if to == range.max_to {
                let forced = !is_all_in(chosen);
                (Action::RaiseTo(to), all_in_menu, forced)
            } else {
                (Action::RaiseTo(to), chosen, false)
            }
        }
    }
}

impl Bot for CfrBot {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn act(&mut self, obs: &Observation, legal: &LegalActions) -> Action {
        // Out of scope: antes, or more than two seats.
        if obs.config.ante > 0 || obs.stacks.len() != 2 {
            return self.fallback.act(obs, legal);
        }
        bump(&self.stats.decisions);
        let stack_bb = self.blueprint.stack_bb();
        let big_blind = obs.config.big_blind as f64;

        let effective_bb = {
            let m = self.memory_for(obs);
            let s = m.fingerprint.2;
            s[0].min(s[1]) as f64 / big_blind
        };
        if effective_bb <= self.shallow_limit_bb {
            let stats = Arc::clone(&self.stats);
            let m = self.memory.as_mut().expect("memory_for set it");
            if !m.shallow {
                m.shallow = true;
                bump(&stats.shallow_hands);
            }
            if self.uncovered == Uncovered::TightAggressive || push_fold_spot(obs, legal) {
                return self.fallback.act(obs, legal);
            }
            // Otherwise: an uncovered shallow spot, played by the blueprint below.
        }
        assert!(
            effective_bb <= stack_bb + 1e-9,
            "{}: effective stack {effective_bb:.2} bb is deeper than the blueprint ({stack_bb} bb)",
            self.name
        );

        // Which blueprint plays this hand (fixed for the whole hand, because the
        // effective stack is taken at its start).
        let bp: Arc<Blueprint> = match &self.small {
            Some((small, switch)) if effective_bb <= *switch => {
                let small = Arc::clone(small);
                let stats = Arc::clone(&self.stats);
                let m = self.memory.as_mut().expect("memory_for set it");
                if !m.small_counted {
                    m.small_counted = true;
                    bump(&stats.small_blueprint_hands);
                }
                small
            }
            _ => Arc::clone(&self.blueprint),
        };
        let cfg = bp.betting_config();

        let m = self.memory.as_ref().expect("memory_for set it");
        let replayed = replay(obs, cfg, &m.draws, &m.own);
        let state = match replayed {
            Replay::InTree(state) => state,
            Replay::Detached => {
                let m = self.memory.as_mut().expect("memory_for set it");
                if !m.detached {
                    m.detached = true;
                    bump(&self.stats.detached_hands);
                }
                bump(&self.stats.detached_decisions);
                return check_or_call(legal);
            }
        };
        debug_assert_eq!(state.to_act(), player_of(obs, obs.seat));

        let menu = state.legal_actions();
        let key = Self::infoset_key(&bp, obs, &state);
        let probs = match bp.strategy(&key) {
            Some(avg) => {
                assert_eq!(
                    avg.len(),
                    menu.len(),
                    "infoset {key:?}: the checkpoint and the betting tree disagree on the actions"
                );
                self.policy.apply(avg)
            }
            None => {
                bump(&self.stats.unseen_infosets);
                vec![1.0 / menu.len() as f64; menu.len()]
            }
        };
        let u = uniform(&mut self.rng);
        let chosen = menu[sample(&probs, u)];
        let (real, remembered, forced) = to_real(chosen, &menu, obs, legal);
        if forced {
            bump(&self.stats.forced_all_in);
        }
        // Remember the abstract action for this record index, so later
        // replays use it instead of re-translating our own real size.
        let index = obs.actions.len();
        let m = self.memory.as_mut().expect("memory_for set it");
        m.own[index] = Some(remembered);
        real
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use poker_abstraction::history::HistoryMode;
    use poker_bots::{CallingStation, RandomBot, Shover, TightAggressive};
    use poker_cfr::train::Table;
    use poker_core::bot::{play_hand, play_tournament};
    use poker_core::deck::Deck;
    use poker_core::hand::{Hand, HandConfig};
    use poker_core::tournament::{BlindSchedule, LevelAdvance, Tournament, TournamentConfig};
    use poker_holdem::checkpoint::{Checkpoint, RunConfig};
    use poker_solver::PushFoldTable;

    /// An empty blueprint: every infoset unseen, so the bot plays uniformly
    /// over the abstract menu. Perfect for exercising every code path.
    fn empty_blueprint() -> Arc<Blueprint> {
        empty_blueprint_at(25.0)
    }

    fn empty_blueprint_at(stack_bb: f64) -> Arc<Blueprint> {
        Arc::new(Blueprint::from_checkpoint(Checkpoint {
            config: RunConfig {
                stack_bb,
                mode: HistoryMode::PotAndAggressor,
                flop_tiers: 16,
                turn_tiers: 16,
                river_tiers: 32,
                seed: 0,
                logical_workers: 1,
                iterations_per_worker: 1,
            },
            epoch: 0,
            iterations: 0,
            table: Table::new(),
        }))
    }

    /// Push/fold tables that never push and never call (shape only; the
    /// tests here check legality and routing, not push/fold quality).
    fn dummy_tables() -> Arc<PushFoldTables> {
        let t = |ante| {
            PushFoldTable::from_raw(
                ante,
                1.0,
                1.0,
                30,
                vec![0.0f32; 30 * 169],
                vec![0.0f32; 30 * 169],
            )
        };
        Arc::new(PushFoldTables::new(t(0.0), t(0.1)))
    }

    fn bot(stats: &Arc<CfrStats>, seed: u64) -> Box<dyn Bot> {
        Box::new(CfrBot::new(
            "cfr",
            empty_blueprint(),
            dummy_tables(),
            Policy::Raw,
            Arc::clone(stats),
            seed,
        ))
    }

    fn opponents(seed: u64) -> Vec<Box<dyn Bot>> {
        vec![
            Box::new(RandomBot::new(seed)),
            Box::new(CallingStation),
            Box::new(Shover),
            Box::new(TightAggressive),
        ]
    }

    #[test]
    fn threshold_drops_small_probabilities_and_renormalises() {
        assert_eq!(Policy::Raw.apply(&[0.05, 0.95]), vec![0.05, 0.95]);
        assert_eq!(Policy::Threshold(0.1).apply(&[0.05, 0.95]), vec![0.0, 1.0]);
        let p = Policy::Threshold(0.1).apply(&[0.2, 0.05, 0.6, 0.15]);
        let expected = [0.2 / 0.95, 0.0, 0.6 / 0.95, 0.15 / 0.95];
        for (a, b) in p.iter().zip(expected) {
            assert!((a - b).abs() < 1e-12);
        }
        // All below the threshold: the most likely action only.
        assert_eq!(
            Policy::Threshold(0.5).apply(&[0.3, 0.4, 0.3]),
            vec![0.0, 1.0, 0.0]
        );
    }

    #[test]
    fn sampling_follows_the_probabilities() {
        assert_eq!(sample(&[0.0, 1.0], 0.0), 1);
        assert_eq!(sample(&[0.25, 0.75], 0.2), 0);
        assert_eq!(sample(&[0.25, 0.75], 0.3), 1);
        assert_eq!(sample(&[0.5, 0.5], 0.999_999_999_999), 1);
    }

    #[test]
    fn plays_only_legal_actions_against_every_baseline_at_25_bb() {
        // Thousands of hands from both seats: any illegal action makes
        // play_hand return an error, any desync assertion panics.
        let config = HandConfig {
            small_blind: 50,
            big_blind: 100,
            ante: 0,
        };
        let stats = Arc::new(CfrStats::default());
        for deal in 0..600u64 {
            for (k, _) in opponents(0).iter().enumerate() {
                for cfr_seat in 0..2 {
                    let mut opp = opponents(deal).remove(k);
                    let mut bots: Vec<Box<dyn Bot>> = Vec::new();
                    let me = bot(&stats, deal * 7 + k as u64);
                    if cfr_seat == 0 {
                        bots.push(me);
                        bots.push(std::mem::replace(&mut opp, Box::new(CallingStation)));
                    } else {
                        bots.push(std::mem::replace(&mut opp, Box::new(CallingStation)));
                        bots.push(me);
                    }
                    let mut hand =
                        Hand::new(config, 0, &[2500, 2500], Deck::from_seed(deal)).unwrap();
                    play_hand(&mut hand, &mut bots).unwrap();
                }
            }
        }
        let s = stats.snapshot();
        assert!(s.hands > 3000, "{s:?}");
        assert_eq!(s.shallow_hands, 0, "25 bb never goes to push/fold");
        // An empty blueprint has no infosets at all.
        assert_eq!(s.unseen_infosets + s.detached_decisions, s.decisions);
    }

    #[test]
    fn self_play_and_tournaments_finish_without_errors() {
        let stats = Arc::new(CfrStats::default());
        for seed in 0..20u64 {
            let config = TournamentConfig::equal_stacks(
                2,
                500,
                BlindSchedule::classic(),
                LevelAdvance::EveryHands(10),
                seed,
            );
            let mut t = Tournament::new(config).unwrap();
            let mut bots = vec![bot(&stats, seed), bot(&stats, seed + 1000)];
            play_tournament(&mut t, &mut bots).unwrap();
            assert!(t.is_over());
        }
        let s = stats.snapshot();
        assert!(
            s.shallow_hands > 0,
            "blinds rise, so stacks get short: {s:?}"
        );
    }

    #[test]
    fn shallow_routing_plays_legal_hands_with_both_options() {
        let stats = Arc::new(CfrStats::default());
        for uncovered in [Uncovered::TightAggressive, Uncovered::Blueprint] {
            for seed in 0..15u64 {
                let config = TournamentConfig::equal_stacks(
                    2,
                    500,
                    BlindSchedule::classic(),
                    LevelAdvance::EveryHands(10),
                    seed,
                );
                let mut t = Tournament::new(config).unwrap();
                let make = |s| -> Box<dyn Bot> {
                    Box::new(
                        CfrBot::new(
                            "cfr",
                            empty_blueprint(),
                            dummy_tables(),
                            Policy::Raw,
                            Arc::clone(&stats),
                            s,
                        )
                        .with_shallow(15.0, uncovered),
                    )
                };
                let mut bots = vec![make(seed), Box::new(TightAggressive) as Box<dyn Bot>];
                play_tournament(&mut t, &mut bots).unwrap();
            }
        }
        assert!(stats.snapshot().shallow_hands > 0);
    }

    #[test]
    fn a_small_blueprint_plays_the_shallow_hands() {
        let stats = Arc::new(CfrStats::default());
        for seed in 0..15u64 {
            let config = TournamentConfig::equal_stacks(
                2,
                500,
                BlindSchedule::classic(),
                LevelAdvance::EveryHands(10),
                seed,
            );
            let mut t = Tournament::new(config).unwrap();
            let make = |s| -> Box<dyn Bot> {
                Box::new(
                    CfrBot::new(
                        "cfr",
                        empty_blueprint(),
                        dummy_tables(),
                        Policy::Raw,
                        Arc::clone(&stats),
                        s,
                    )
                    .with_shallow(10.0, Uncovered::Blueprint)
                    .with_small_blueprint(empty_blueprint_at(15.0), 20.0),
                )
            };
            let mut bots = vec![make(seed), Box::new(Shover) as Box<dyn Bot>];
            play_tournament(&mut t, &mut bots).unwrap();
        }
        let s = stats.snapshot();
        assert!(s.small_blueprint_hands > 0, "{s:?}");
        assert!(s.small_blueprint_hands < s.hands, "{s:?}");
    }

    #[test]
    #[should_panic(expected = "between the two blueprints")]
    fn the_switch_must_lie_between_the_two_stacks() {
        let _ = CfrBot::new(
            "cfr",
            empty_blueprint(),
            dummy_tables(),
            Policy::Raw,
            Arc::new(CfrStats::default()),
            1,
        )
        .with_small_blueprint(empty_blueprint_at(15.0), 12.0);
    }

    #[test]
    fn push_fold_spots_are_recognised() {
        let config = HandConfig {
            small_blind: 50,
            big_blind: 100,
            ante: 0,
        };
        let mut hand = Hand::new(config, 0, &[1200, 1200], Deck::from_seed(4)).unwrap();
        let sb = Observation::new(&hand, 0).unwrap();
        assert!(push_fold_spot(&sb, &hand.legal_actions().unwrap()));
        hand.apply(Action::Call).unwrap(); // limp: the big blind's option is not covered
        let bb = Observation::new(&hand, 1).unwrap();
        assert!(!push_fold_spot(&bb, &hand.legal_actions().unwrap()));
        let mut hand = Hand::new(config, 0, &[1200, 1200], Deck::from_seed(4)).unwrap();
        hand.apply(Action::RaiseTo(1200)).unwrap(); // shove: covered
        let bb = Observation::new(&hand, 1).unwrap();
        assert!(push_fold_spot(&bb, &hand.legal_actions().unwrap()));
        // A deeper small blind's raise that covers the big blind is a shove too,
        // even though the small blind keeps chips behind.
        let mut hand = Hand::new(config, 0, &[2000, 1200], Deck::from_seed(4)).unwrap();
        hand.apply(Action::RaiseTo(1200)).unwrap();
        let bb = Observation::new(&hand, 1).unwrap();
        assert!(bb.stacks[0] > 0);
        assert!(push_fold_spot(&bb, &hand.legal_actions().unwrap()));
    }

    #[test]
    #[should_panic(expected = "deeper than the blueprint")]
    fn deeper_than_the_blueprint_is_a_loud_error() {
        let config = HandConfig {
            small_blind: 50,
            big_blind: 100,
            ante: 0,
        };
        let stats = Arc::new(CfrStats::default());
        let mut bots = vec![bot(&stats, 1), bot(&stats, 2)];
        let mut hand = Hand::new(config, 0, &[10_000, 10_000], Deck::from_seed(1)).unwrap();
        let _ = play_hand(&mut hand, &mut bots);
    }

    #[test]
    fn detached_hands_never_fold() {
        // Big blind = CfrBot. The small blind limps, then after the big
        // blind acts... we force the detached path directly instead: replay a
        // limp / raise-to-12 / call line where the raise maps to all-in.
        let config = HandConfig {
            small_blind: 50,
            big_blind: 100,
            ante: 0,
        };
        let stats = Arc::new(CfrStats::default());
        let mut me = CfrBot::new(
            "cfr",
            empty_blueprint(),
            dummy_tables(),
            Policy::Raw,
            Arc::clone(&stats),
            3,
        );
        // Seat 0 = small blind = CfrBot. Find a seed where the bot limps
        // and the 12 bb raise is read as all-in, then the bot calls.
        let mut found = false;
        for seed in 0..500u64 {
            let mut hand = Hand::new(config, 0, &[2500, 2500], Deck::from_seed(seed)).unwrap();
            let obs = Observation::new(&hand, 0).unwrap();
            if me.act(&obs, &hand.legal_actions().unwrap()) != Action::Call {
                continue;
            }
            hand.apply(Action::Call).unwrap();
            hand.apply(Action::RaiseTo(1200)).unwrap();
            let obs = Observation::new(&hand, 0).unwrap();
            if me.act(&obs, &hand.legal_actions().unwrap()) != Action::Call {
                continue;
            }
            hand.apply(Action::Call).unwrap();
            // Flop: the big blind bets 1 bb; the bot must never fold if detached.
            hand.apply(Action::RaiseTo(100)).unwrap();
            let before = stats.snapshot().detached_decisions;
            let obs = Observation::new(&hand, 0).unwrap();
            let action = me.act(&obs, &hand.legal_actions().unwrap());
            if stats.snapshot().detached_decisions > before {
                assert_eq!(action, Action::Call);
                found = true;
                break;
            }
        }
        assert!(found, "no seed produced a detached hand");
    }
}
