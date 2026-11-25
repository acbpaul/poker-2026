//! Tournament layer: blind schedule, level changes, button movement and eliminations.
//!
//! A `Tournament` owns the chip stacks BETWEEN hands. Each hand is a `Hand`
//! from `hand.rs`. The loop is: `next_hand()`, play it to the end, then
//! `record_hand(&hand)`. The tournament never chooses actions itself.

use std::fmt;

use crate::Chips;
use crate::deck::Deck;
use crate::hand::{Event, Hand, HandConfig, HandError};

// ---------------------------------------------------------------------------
// Blind levels
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlindLevel {
    pub small_blind: Chips,
    pub big_blind: Chips,
    /// Paid by every player each hand (0 = no ante).
    pub ante: Chips,
}

/// An ordered list of blind levels. The last level lasts forever.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlindSchedule {
    levels: Vec<BlindLevel>,
}

impl BlindSchedule {
    pub fn new(levels: Vec<BlindLevel>) -> BlindSchedule {
        BlindSchedule { levels }
    }

    /// The 15-level structure from the original project (no antes), 10/20 up to 500/1000.
    pub fn classic() -> BlindSchedule {
        // (small blind, big blind)
        const LEVELS: [(Chips, Chips); 15] = [
            (10, 20),
            (15, 30),
            (20, 40),
            (25, 50),
            (30, 60),
            (40, 80),
            (50, 100),
            (60, 120),
            (75, 150),
            (90, 180),
            (105, 210),
            (150, 300),
            (200, 400),
            (250, 500),
            (500, 1000),
        ];
        BlindSchedule::new(
            LEVELS
                .iter()
                .map(|&(small_blind, big_blind)| BlindLevel {
                    small_blind,
                    big_blind,
                    ante: 0,
                })
                .collect(),
        )
    }

    /// The 20-level structure with antes that was commented out in the original project.
    pub fn classic_with_antes() -> BlindSchedule {
        // (small blind, big blind, ante)
        const LEVELS: [(Chips, Chips, Chips); 20] = [
            (10, 20, 0),
            (15, 30, 0),
            (25, 50, 0),
            (50, 100, 0),
            (75, 150, 0),
            (100, 200, 0),
            (125, 250, 25),
            (150, 300, 25),
            (200, 400, 50),
            (300, 600, 50),
            (400, 800, 75),
            (500, 1000, 100),
            (600, 1200, 125),
            (800, 1600, 150),
            (1000, 2000, 200),
            (1500, 3000, 300),
            (2000, 4000, 400),
            (2500, 5000, 500),
            (3000, 6000, 600),
            (3500, 7000, 700),
        ];
        BlindSchedule::new(
            LEVELS
                .iter()
                .map(|&(small_blind, big_blind, ante)| BlindLevel {
                    small_blind,
                    big_blind,
                    ante,
                })
                .collect(),
        )
    }

    pub fn len(&self) -> usize {
        self.levels.len()
    }

    pub fn is_empty(&self) -> bool {
        self.levels.is_empty()
    }

    pub fn get(&self, level: usize) -> Option<&BlindLevel> {
        self.levels.get(level)
    }

    pub fn levels(&self) -> &[BlindLevel] {
        &self.levels
    }
}

// ---------------------------------------------------------------------------
// How levels advance
// ---------------------------------------------------------------------------

/// Tournament speeds from the original project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    /// Blinds never rise.
    Zero,
    Regular,
    Turbo,
    Hyper,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LevelAdvance {
    /// Blinds never rise.
    Never,
    /// Blinds rise after a fixed number of hands. Simple and predictable.
    EveryHands(u32),
    /// A simulated clock: each hand costs `deal_seconds + seconds_per_action * actions`,
    /// and the level rises every `seconds_per_level` of simulated time.
    /// Closer to real tournaments, where long hands use up more of the level.
    Clock {
        seconds_per_level: u32,
        deal_seconds: u32,
        seconds_per_action: u32,
    },
}

impl LevelAdvance {
    /// Level lengths from the original project: 360 / 180 / 120 seconds.
    /// The per-hand time model (5 s to deal + 8 s per action) is a new,
    /// more realistic default than the old flat ~15 s per hand.
    pub fn from_speed(speed: Speed) -> LevelAdvance {
        let clock = |seconds_per_level| LevelAdvance::Clock {
            seconds_per_level,
            deal_seconds: 5,
            seconds_per_action: 8,
        };
        match speed {
            Speed::Zero => LevelAdvance::Never,
            Speed::Regular => clock(360),
            Speed::Turbo => clock(180),
            Speed::Hyper => clock(120),
        }
    }
}

// ---------------------------------------------------------------------------
// Configuration and errors
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TournamentConfig {
    /// One entry per seat (2 to 6 seats). A seat with 0 chips sits out.
    pub starting_stacks: Vec<Chips>,
    pub schedule: BlindSchedule,
    /// Index of the first blind level.
    pub start_level: usize,
    pub advance: LevelAdvance,
    /// Determines the starting button and every hand's deck.
    pub seed: u64,
}

impl TournamentConfig {
    /// Everyone starts with the same stack.
    pub fn equal_stacks(
        seats: usize,
        stack: Chips,
        schedule: BlindSchedule,
        advance: LevelAdvance,
        seed: u64,
    ) -> TournamentConfig {
        TournamentConfig {
            starting_stacks: vec![stack; seats],
            schedule,
            start_level: 0,
            advance,
            seed,
        }
    }

    /// The original project's setup: 500-chip stacks, the classic 15 levels, the given speed.
    pub fn classic(seats: usize, speed: Speed, seed: u64) -> TournamentConfig {
        TournamentConfig::equal_stacks(
            seats,
            500,
            BlindSchedule::classic(),
            LevelAdvance::from_speed(speed),
            seed,
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TournamentError {
    InvalidConfig(&'static str),
    /// The tournament already has a winner.
    Over,
    /// `record_hand` was given a hand that has not finished.
    HandNotFinished,
    /// `record_hand` was given a hand that did not start from the current stacks.
    HandMismatch,
    Engine(HandError),
}

impl fmt::Display for TournamentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TournamentError::InvalidConfig(why) => write!(f, "invalid tournament config: {why}"),
            TournamentError::Over => write!(f, "the tournament is over"),
            TournamentError::HandNotFinished => write!(f, "the hand is not finished"),
            TournamentError::HandMismatch => {
                write!(
                    f,
                    "the hand did not start from the tournament's current stacks"
                )
            }
            TournamentError::Engine(e) => write!(f, "engine error: {e}"),
        }
    }
}

impl std::error::Error for TournamentError {}

fn validate(config: &TournamentConfig) -> Result<(), TournamentError> {
    let n = config.starting_stacks.len();
    if !(2..=6).contains(&n) {
        return Err(TournamentError::InvalidConfig(
            "a tournament needs 2 to 6 seats",
        ));
    }
    if config.starting_stacks.iter().filter(|&&s| s > 0).count() < 2 {
        return Err(TournamentError::InvalidConfig(
            "at least two seats need chips",
        ));
    }
    if config.schedule.is_empty() {
        return Err(TournamentError::InvalidConfig(
            "the blind schedule is empty",
        ));
    }
    if config.start_level >= config.schedule.len() {
        return Err(TournamentError::InvalidConfig(
            "start level is outside the schedule",
        ));
    }
    for level in config.schedule.levels() {
        if level.small_blind == 0 || level.small_blind > level.big_blind {
            return Err(TournamentError::InvalidConfig(
                "every blind level needs 0 < small blind <= big blind",
            ));
        }
    }
    match config.advance {
        LevelAdvance::EveryHands(0) => Err(TournamentError::InvalidConfig(
            "EveryHands needs at least 1 hand per level",
        )),
        LevelAdvance::Clock {
            seconds_per_level: 0,
            ..
        } => Err(TournamentError::InvalidConfig(
            "Clock needs a level length above 0 seconds",
        )),
        _ => Ok(()),
    }
}

// ---------------------------------------------------------------------------
// Seeds
// ---------------------------------------------------------------------------

/// splitmix64: a small, well-known integer mixer. We use it to turn
/// (match seed, hand number) into well-spread, unrelated hand seeds.
/// We own this code, so the mapping can never change under us.
fn splitmix64(x: u64) -> u64 {
    let x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The deck seed for hand number `hand_number` (0-based) of a match.
/// Because it depends only on these two numbers, any hand can be regenerated
/// without replaying the ones before it.
pub fn hand_seed(match_seed: u64, hand_number: u64) -> u64 {
    splitmix64(match_seed ^ splitmix64(hand_number))
}

/// Mixed into the seed so the starting button is not correlated with hand 0's deck.
const BUTTON_SALT: u64 = 0xB077_5EED_0000_0001;

// ---------------------------------------------------------------------------
// The tournament
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Tournament {
    config: TournamentConfig,
    stacks: Vec<Chips>,
    button: usize,
    hands_played: u64,
    level: usize,
    /// Hands played at the current level (used by `EveryHands`).
    hands_in_level: u32,
    /// Simulated seconds into the current level (used by `Clock`).
    elapsed_seconds: u64,
    /// Finishing place per seat (1 = winner). `None` while still in the tournament.
    places: Vec<Option<usize>>,
}

impl Tournament {
    pub fn new(config: TournamentConfig) -> Result<Tournament, TournamentError> {
        validate(&config)?;

        let n = config.starting_stacks.len();
        let funded: Vec<usize> = (0..n).filter(|&s| config.starting_stacks[s] > 0).collect();
        // A seed-dependent starting button, so seat 0 gets no systematic advantage.
        let pick = splitmix64(config.seed ^ BUTTON_SALT) % funded.len() as u64;
        let button = funded[pick as usize];

        let stacks = config.starting_stacks.clone();
        let level = config.start_level;
        Ok(Tournament {
            places: vec![None; n],
            config,
            stacks,
            button,
            hands_played: 0,
            level,
            hands_in_level: 0,
            elapsed_seconds: 0,
        })
    }

    // ----- read-only view -----

    pub fn stacks(&self) -> &[Chips] {
        &self.stacks
    }

    pub fn button(&self) -> usize {
        self.button
    }

    pub fn hands_played(&self) -> u64 {
        self.hands_played
    }

    /// Index of the current blind level.
    pub fn level(&self) -> usize {
        self.level
    }

    pub fn current_blinds(&self) -> BlindLevel {
        // `level` is always inside the schedule: new() validated it and
        // advance_level() never goes past the last level.
        self.config.schedule.levels()[self.level]
    }

    pub fn elapsed_seconds(&self) -> u64 {
        self.elapsed_seconds
    }

    pub fn alive_count(&self) -> usize {
        self.stacks.iter().filter(|&&s| s > 0).count()
    }

    pub fn is_over(&self) -> bool {
        self.alive_count() <= 1
    }

    /// Finishing place of a seat (1 = winner), or `None` if it is still alive.
    /// Panics if `seat` is out of range, like indexing a slice.
    pub fn place(&self, seat: usize) -> Option<usize> {
        self.places[seat]
    }

    pub fn winner(&self) -> Option<usize> {
        self.places.iter().position(|&p| p == Some(1))
    }

    // ----- playing -----

    /// Builds the next hand from the current stacks, button and blind level.
    pub fn next_hand(&self) -> Result<Hand, TournamentError> {
        if self.is_over() {
            return Err(TournamentError::Over);
        }
        let blinds = self.current_blinds();
        let config = HandConfig {
            small_blind: blinds.small_blind,
            big_blind: blinds.big_blind,
            ante: blinds.ante,
        };
        let deck = Deck::from_seed(hand_seed(self.config.seed, self.hands_played));
        Hand::new(config, self.button, &self.stacks, deck).map_err(TournamentError::Engine)
    }

    /// Records a finished hand: updates stacks, places, the button and the blind level.
    pub fn record_hand(&mut self, hand: &Hand) -> Result<(), TournamentError> {
        let result = hand.result().ok_or(TournamentError::HandNotFinished)?;

        // The hand must have started from exactly our current stacks.
        let started_from = match hand.events().first() {
            Some(Event::HandStart { stacks, .. }) => stacks,
            _ => return Err(TournamentError::HandMismatch),
        };
        if started_from != &self.stacks {
            return Err(TournamentError::HandMismatch);
        }

        let actions = hand
            .events()
            .iter()
            .filter(|e| matches!(e, Event::Acted { .. }))
            .count();
        self.apply_outcome(&result.final_stacks, actions);
        Ok(())
    }

    /// The bookkeeping after a hand. Kept separate from `record_hand` so
    /// tests can feed it exact stack changes without playing a hand.
    fn apply_outcome(&mut self, final_stacks: &[Chips], actions: usize) {
        let alive_before = self.alive_count();

        // Players who had chips and now have none. If several bust in the same
        // hand, the one who started with fewer chips finishes lower; on equal
        // stacks the lower seat number finishes lower.
        let mut busted: Vec<usize> = (0..self.stacks.len())
            .filter(|&s| self.stacks[s] > 0 && final_stacks[s] == 0)
            .collect();
        busted.sort_by_key(|&s| (self.stacks[s], s));
        for (i, &seat) in busted.iter().enumerate() {
            // The first (smallest) gets the worst place still open, the next one place better...
            self.places[seat] = Some(alive_before - i);
        }

        self.stacks = final_stacks.to_vec();
        self.hands_played += 1;
        self.advance_level(actions);

        if self.alive_count() == 1 {
            if let Some(winner) = (0..self.stacks.len()).find(|&s| self.stacks[s] > 0) {
                self.places[winner] = Some(1);
            }
        } else {
            self.button = self.next_funded(self.button);
        }
    }

    /// The next seat clockwise after `from` that has chips.
    fn next_funded(&self, from: usize) -> usize {
        let n = self.stacks.len();
        for step in 1..=n {
            let seat = (from + step) % n;
            if self.stacks[seat] > 0 {
                return seat;
            }
        }
        from // unreachable while at least one seat has chips
    }

    /// Updates the blind level after a hand with `actions` player actions.
    fn advance_level(&mut self, actions: usize) {
        let last = self.config.schedule.len() - 1;
        match self.config.advance {
            LevelAdvance::Never => {}
            LevelAdvance::EveryHands(per_level) => {
                self.hands_in_level += 1;
                if self.hands_in_level >= per_level && self.level < last {
                    self.level += 1;
                    self.hands_in_level = 0;
                }
            }
            LevelAdvance::Clock {
                seconds_per_level,
                deal_seconds,
                seconds_per_action,
            } => {
                self.elapsed_seconds +=
                    deal_seconds as u64 + seconds_per_action as u64 * actions as u64;
                // A very long hand could span more than one level, hence `while`.
                while self.elapsed_seconds >= seconds_per_level as u64 && self.level < last {
                    self.level += 1;
                    self.elapsed_seconds -= seconds_per_level as u64;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hand::Action;
    use crate::test_util::{XorShift64, random_action};

    fn base() -> TournamentConfig {
        TournamentConfig::equal_stacks(2, 500, BlindSchedule::classic(), LevelAdvance::Never, 1)
    }

    fn with_advance(advance: LevelAdvance) -> Tournament {
        let mut config = base();
        config.advance = advance;
        Tournament::new(config).unwrap()
    }

    #[test]
    fn classic_schedule_matches_the_old_project() {
        let schedule = BlindSchedule::classic();
        assert_eq!(schedule.len(), 15);
        let first = schedule.get(0).unwrap();
        assert_eq!(
            (first.small_blind, first.big_blind, first.ante),
            (10, 20, 0)
        );
        let last = schedule.get(14).unwrap();
        assert_eq!(
            (last.small_blind, last.big_blind, last.ante),
            (500, 1000, 0)
        );
        assert!(schedule.get(15).is_none());
    }

    #[test]
    fn classic_with_antes_schedule_matches_the_old_comment() {
        let schedule = BlindSchedule::classic_with_antes();
        assert_eq!(schedule.len(), 20);
        let seventh = schedule.get(6).unwrap();
        assert_eq!(
            (seventh.small_blind, seventh.big_blind, seventh.ante),
            (125, 250, 25)
        );
        let last = schedule.get(19).unwrap();
        assert_eq!(
            (last.small_blind, last.big_blind, last.ante),
            (3500, 7000, 700)
        );
    }

    #[test]
    fn speed_presets() {
        assert_eq!(LevelAdvance::from_speed(Speed::Zero), LevelAdvance::Never);
        for (speed, seconds) in [
            (Speed::Regular, 360),
            (Speed::Turbo, 180),
            (Speed::Hyper, 120),
        ] {
            assert_eq!(
                LevelAdvance::from_speed(speed),
                LevelAdvance::Clock {
                    seconds_per_level: seconds,
                    deal_seconds: 5,
                    seconds_per_action: 8
                }
            );
        }
    }

    fn invalid(config: TournamentConfig) -> bool {
        matches!(
            Tournament::new(config),
            Err(TournamentError::InvalidConfig(_))
        )
    }

    #[test]
    fn config_validation() {
        assert!(Tournament::new(base()).is_ok());

        let mut c = base();
        c.starting_stacks = vec![500];
        assert!(invalid(c));

        let mut c = base();
        c.starting_stacks = vec![100; 7];
        assert!(invalid(c));

        let mut c = base();
        c.starting_stacks = vec![500, 0]; // only one funded seat
        assert!(invalid(c));

        let mut c = base();
        c.schedule = BlindSchedule::new(Vec::new());
        assert!(invalid(c));

        let mut c = base();
        c.start_level = 15;
        assert!(invalid(c));

        let mut c = base();
        c.schedule = BlindSchedule::new(vec![BlindLevel {
            small_blind: 100,
            big_blind: 50,
            ante: 0,
        }]);
        assert!(invalid(c));

        let mut c = base();
        c.advance = LevelAdvance::EveryHands(0);
        assert!(invalid(c));

        let mut c = base();
        c.advance = LevelAdvance::Clock {
            seconds_per_level: 0,
            deal_seconds: 5,
            seconds_per_action: 8,
        };
        assert!(invalid(c));

        // A seat without chips is allowed to sit out.
        let mut c = base();
        c.starting_stacks = vec![500, 0, 500];
        assert!(Tournament::new(c).is_ok());
    }

    #[test]
    fn level_advance_by_clock() {
        let mut t = with_advance(LevelAdvance::Clock {
            seconds_per_level: 100,
            deal_seconds: 10,
            seconds_per_action: 5,
        });
        t.advance_level(10); // 10 + 5*10 = 60 seconds
        assert_eq!((t.level(), t.elapsed_seconds()), (0, 60));
        t.advance_level(10); // 120 total: one level up, 20 seconds carried over
        assert_eq!((t.level(), t.elapsed_seconds()), (1, 20));
        t.advance_level(96); // 490 more seconds: five more levels
        assert_eq!((t.level(), t.elapsed_seconds()), (6, 10));
        t.advance_level(100_000); // the schedule ends at the last level
        assert_eq!(t.level(), 14);
    }

    #[test]
    fn level_advance_by_hands() {
        let mut t = with_advance(LevelAdvance::EveryHands(3));
        t.advance_level(5);
        t.advance_level(5);
        assert_eq!(t.level(), 0);
        t.advance_level(5);
        assert_eq!(t.level(), 1);
        for _ in 0..100 {
            t.advance_level(5);
        }
        assert_eq!(t.level(), 14);
    }

    #[test]
    fn level_never_rises_at_zero_speed() {
        let mut t = with_advance(LevelAdvance::Never);
        for _ in 0..100 {
            t.advance_level(50);
        }
        assert_eq!(t.level(), 0);
    }

    /// Pinned values (computed independently in Python): if the seed
    /// derivation ever changes, old replays would silently break.
    #[test]
    fn seed_derivation_is_pinned() {
        // Published reference outputs of splitmix64 for state 0 and 1.
        assert_eq!(splitmix64(0), 0xe220a8397b1dcdaf);
        assert_eq!(splitmix64(1), 0x910a2dec89025cc1);

        assert_eq!(hand_seed(0, 0), 0xa706dd2f4d197e6f);
        assert_eq!(hand_seed(1, 0), 0x08b4fda8c892b50e);
        assert_eq!(hand_seed(1, 1), 0xe9fd6049d65af21e);
        assert_eq!(hand_seed(2026, 17), 0x2f9f710f1be9848f);
        assert_eq!(hand_seed(0xDEADBEEF, 1000), 0x31518967e6610eed);
    }

    fn custom(stacks: Vec<Chips>) -> Tournament {
        let mut config = base();
        config.starting_stacks = stacks;
        Tournament::new(config).unwrap()
    }

    #[test]
    fn eliminations_assign_places_by_starting_stack() {
        // Three players bust in one hand: the smallest starting stack finishes last.
        let mut t = custom(vec![50, 30, 400, 20]);
        t.apply_outcome(&[0, 0, 500, 0], 5);
        assert_eq!(t.place(3), Some(4)); // 20 chips
        assert_eq!(t.place(1), Some(3)); // 30 chips
        assert_eq!(t.place(0), Some(2)); // 50 chips
        assert_eq!(t.place(2), Some(1)); // the winner
        assert!(t.is_over());
        assert_eq!(t.winner(), Some(2));

        // Equal starting stacks: the lower seat number finishes lower.
        let mut t = custom(vec![100, 100, 300]);
        t.apply_outcome(&[0, 0, 500], 5);
        assert_eq!(t.place(0), Some(3));
        assert_eq!(t.place(1), Some(2));
        assert_eq!(t.place(2), Some(1));

        // One elimination at a time.
        let mut t = custom(vec![100; 4]);
        t.apply_outcome(&[200, 0, 100, 100], 4);
        assert_eq!(t.place(1), Some(4));
        assert!(!t.is_over());
        t.apply_outcome(&[300, 0, 0, 100], 4);
        assert_eq!(t.place(2), Some(3));
        t.apply_outcome(&[400, 0, 0, 0], 4);
        assert_eq!(t.place(3), Some(2));
        assert_eq!(t.place(0), Some(1));
    }

    #[test]
    fn button_skips_eliminated_seats() {
        let mut t = custom(vec![100; 4]);
        t.button = 0;
        t.apply_outcome(&[200, 0, 100, 100], 4); // seat 1 is out
        assert_eq!(t.button(), 2);
        t.apply_outcome(&[300, 0, 0, 100], 4); // seat 2 is out
        assert_eq!(t.button(), 3);
        t.apply_outcome(&[150, 0, 0, 250], 4); // nobody out: moves on, wrapping around
        assert_eq!(t.button(), 0);
    }

    #[test]
    fn next_hand_uses_current_blinds_and_stacks() {
        let mut config = base();
        config.starting_stacks = vec![500, 700, 900];
        config.start_level = 3; // 25/50
        let t = Tournament::new(config).unwrap();
        let hand = t.next_hand().unwrap();

        assert_eq!(hand.seat_count(), 3);
        match &hand.events()[0] {
            Event::HandStart {
                button,
                stacks,
                config,
                ..
            } => {
                assert_eq!(*button, t.button());
                assert_eq!(stacks, &vec![500, 700, 900]);
                assert_eq!(
                    (config.small_blind, config.big_blind, config.ante),
                    (25, 50, 0)
                );
            }
            other => panic!("unexpected first event {other:?}"),
        }
    }

    #[test]
    fn record_hand_rejects_bad_input() {
        let mut t = Tournament::new(base()).unwrap();

        // A hand that has not finished.
        let hand = t.next_hand().unwrap();
        assert_eq!(t.record_hand(&hand), Err(TournamentError::HandNotFinished));

        // A finished hand that started from different stacks.
        let config = HandConfig {
            small_blind: 10,
            big_blind: 20,
            ante: 0,
        };
        let mut other = Hand::new(config, 0, &[999, 1001], Deck::from_seed(1)).unwrap();
        other.apply(Action::Fold).unwrap();
        assert_eq!(t.record_hand(&other), Err(TournamentError::HandMismatch));

        // Nothing changed.
        assert_eq!(t.stacks(), &[500, 500]);
        assert_eq!(t.hands_played(), 0);
    }

    /// Plays a whole tournament with random legal actions, checking invariants after every hand.
    fn play_out(config: TournamentConfig, rng: &mut XorShift64) -> Tournament {
        let mut t = Tournament::new(config).unwrap();
        let total: Chips = t.stacks().iter().sum();
        let mut hands = 0;
        let mut last_level = t.level();
        while !t.is_over() {
            let mut hand = t.next_hand().unwrap();
            assert!(t.stacks()[hand.button()] > 0, "the button must have chips");
            while let Some(legal) = hand.legal_actions() {
                hand.apply(random_action(rng, &legal)).unwrap();
            }
            t.record_hand(&hand).unwrap();

            assert_eq!(
                t.stacks().iter().sum::<Chips>(),
                total,
                "chips must be conserved"
            );
            assert!(t.level() >= last_level, "blinds never go down");
            last_level = t.level();
            hands += 1;
            assert!(hands < 5000, "tournament did not finish");
        }
        t
    }

    #[test]
    fn random_tournaments_conserve_chips_and_finish() {
        let mut rng = XorShift64::new(2026);
        let advances = [
            LevelAdvance::EveryHands(5),
            LevelAdvance::from_speed(Speed::Regular),
        ];
        for seats in 2..=6 {
            for seed in 0..15 {
                for (i, advance) in advances.iter().enumerate() {
                    // Alternate the plain schedule and the one with antes.
                    let schedule = if (seed + i as u64) % 2 == 0 {
                        BlindSchedule::classic()
                    } else {
                        BlindSchedule::classic_with_antes()
                    };
                    let config =
                        TournamentConfig::equal_stacks(seats, 500, schedule, *advance, seed);
                    let t = play_out(config, &mut rng);

                    // Everyone has a distinct place 1..=seats; the winner holds all the chips.
                    let mut places: Vec<usize> = (0..seats)
                        .map(|s| t.place(s).expect("every seat must have a place"))
                        .collect();
                    places.sort_unstable();
                    assert_eq!(places, (1..=seats).collect::<Vec<_>>());

                    let winner = t.winner().expect("a finished tournament has a winner");
                    assert_eq!(t.stacks()[winner], 500 * seats as Chips);
                    assert_eq!(t.alive_count(), 1);
                    assert_eq!(t.next_hand().unwrap_err(), TournamentError::Over);
                }
            }
        }
    }

    /// Always check, or call when facing a bet; returns the stacks after every hand.
    fn passive_history(config: TournamentConfig) -> Vec<Vec<Chips>> {
        let mut t = Tournament::new(config).unwrap();
        let mut history = vec![t.stacks().to_vec()];
        while !t.is_over() {
            let mut hand = t.next_hand().unwrap();
            while let Some(legal) = hand.legal_actions() {
                let action = if legal.check {
                    Action::Check
                } else {
                    Action::Call
                };
                hand.apply(action).unwrap();
            }
            t.record_hand(&hand).unwrap();
            history.push(t.stacks().to_vec());
            assert!(history.len() < 5000, "tournament did not finish");
        }
        history
    }

    #[test]
    fn replay_is_deterministic() {
        let config = |seed| {
            TournamentConfig::equal_stacks(
                3,
                500,
                BlindSchedule::classic(),
                LevelAdvance::EveryHands(5),
                seed,
            )
        };
        assert_eq!(passive_history(config(7)), passive_history(config(7)));
        assert_ne!(passive_history(config(7)), passive_history(config(8)));
    }

    #[test]
    fn initial_button_depends_on_seed_and_is_funded() {
        let mut seen = std::collections::HashSet::new();
        for seed in 0..64 {
            let mut config = base();
            config.starting_stacks = vec![100, 0, 100, 100];
            config.seed = seed;
            let t = Tournament::new(config).unwrap();
            assert_ne!(t.button(), 1, "seat 1 has no chips");
            seen.insert(t.button());
        }
        assert!(seen.len() >= 2, "the button should vary with the seed");
    }
}
