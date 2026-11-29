//! Duplicate cash hands at a fixed stack depth.
//!
//! Much lower variance than whole tournaments: every deal is one hand, played
//! from both seats, and we measure big blinds won. This isolates raw playing
//! strength from tournament-specific effects.

use rayon::prelude::*;

use poker_core::Chips;
use poker_core::bot::play_hand;
use poker_core::deck::Deck;
use poker_core::hand::{Hand, HandConfig};

use crate::contestant::{Contestant, derive_seed};
use crate::error::ArenaError;
use crate::stats::RunningStats;

const SALT_A: u64 = 0xCA5E_A000_0000_0001;
const SALT_B: u64 = 0xCA5E_B000_0000_0002;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CashConfig {
    pub small_blind: Chips,
    pub big_blind: Chips,
    /// Both players start every hand with this many big blinds.
    pub stack_bb: u64,
    /// Number of deals (each is played twice, so 2 hands per deal).
    pub deals: u64,
    pub master_seed: u64,
}

impl CashConfig {
    /// 50/100 blinds, 100 big blind stacks.
    pub fn new(deals: u64, master_seed: u64) -> CashConfig {
        CashConfig {
            small_blind: 50,
            big_blind: 100,
            stack_bb: 100,
            deals,
            master_seed,
        }
    }
}

/// A's result against B, in big blinds per 100 hands (negative = A loses).
#[derive(Clone, Debug, PartialEq)]
pub struct CashResult {
    pub bot_a: String,
    pub bot_b: String,
    /// Starting stack of both players, in big blinds.
    pub stack_bb: u64,
    pub deals: u64,
    pub bb_per_100: f64,
    /// Standard error of `bb_per_100`: the real value is within about
    /// 2 standard errors of the estimate 95% of the time.
    pub std_error: f64,
}

/// A's total profit, in big blinds, over one deal played from both seats.
fn deal_profit_bb(
    a: &Contestant,
    b: &Contestant,
    config: &CashConfig,
    seed: u64,
) -> Result<f64, ArenaError> {
    let stack = config.big_blind * config.stack_bb;
    let hand_config = HandConfig {
        small_blind: config.small_blind,
        big_blind: config.big_blind,
        ante: 0,
    };
    let seed_a = derive_seed(seed, SALT_A);
    let seed_b = derive_seed(seed, SALT_B);

    let mut total: i64 = 0;
    for a_seat in 0..2usize {
        // Same deck both times; only the seats of the two bots change.
        let mut bots = if a_seat == 0 {
            vec![a.make(seed_a), b.make(seed_b)]
        } else {
            vec![b.make(seed_b), a.make(seed_a)]
        };
        // Seat 0 is always the button, so A plays both positions across the pair.
        let mut hand = Hand::new(hand_config, 0, &[stack, stack], Deck::from_seed(seed))
            .map_err(ArenaError::Engine)?;
        play_hand(&mut hand, &mut bots)?;
        let result = hand
            .result()
            .expect("play_hand only returns Ok when the hand is over");
        total += result.final_stacks[a_seat] as i64 - stack as i64;
    }
    Ok(total as f64 / config.big_blind as f64)
}

fn validate(config: &CashConfig) -> Result<(), ArenaError> {
    if config.deals == 0 {
        return Err(ArenaError::InvalidConfig("deals must be at least 1"));
    }
    if config.stack_bb == 0 {
        return Err(ArenaError::InvalidConfig("stack_bb must be at least 1"));
    }
    if config.small_blind == 0 || config.small_blind > config.big_blind {
        return Err(ArenaError::InvalidConfig(
            "blinds need 0 < small blind <= big blind",
        ));
    }
    Ok(())
}

/// Plays `config.deals` duplicate deals between A and B.
pub fn cash_duplicate(
    a: &Contestant,
    b: &Contestant,
    config: &CashConfig,
) -> Result<CashResult, ArenaError> {
    validate(config)?;

    let profits: Vec<f64> = (0..config.deals)
        .into_par_iter()
        .map(|k| deal_profit_bb(a, b, config, derive_seed(config.master_seed, k)))
        .collect::<Result<Vec<_>, ArenaError>>()?;

    // Fed in deal order, so the floating-point sums are identical every run.
    let mut stats = RunningStats::new();
    for &profit in &profits {
        stats.push(profit);
    }
    // Each deal contains two hands, so per-100-hands = per-deal / 2 * 100.
    Ok(CashResult {
        bot_a: a.name().to_string(),
        bot_b: b.name().to_string(),
        stack_bb: config.stack_bb,
        deals: config.deals,
        bb_per_100: stats.mean() / 2.0 * 100.0,
        std_error: stats.std_error() / 2.0 * 100.0,
    })
}

/// Every contestant against every other one.
pub fn cash_round_robin(
    contestants: &[Contestant],
    config: &CashConfig,
) -> Result<Vec<CashResult>, ArenaError> {
    if contestants.len() < 2 {
        return Err(ArenaError::InvalidConfig(
            "a round robin needs at least two contestants",
        ));
    }
    let mut results = Vec::new();
    for i in 0..contestants.len() {
        for j in (i + 1)..contestants.len() {
            let mut matchup_config = config.clone();
            matchup_config.master_seed =
                derive_seed(config.master_seed, ((i as u64) << 32) | j as u64);
            results.push(cash_duplicate(
                &contestants[i],
                &contestants[j],
                &matchup_config,
            )?);
        }
    }
    Ok(results)
}

pub fn format_cash(results: &[CashResult]) -> String {
    let mut out = String::from(
        "Duplicate cash hands: first bot's result (both start every hand with the stack shown)\n",
    );
    for r in results {
        out.push_str(&format!(
            "  {:>3} bb  {:<18} vs {:<18} {:>+8.1} +- {:>5.1} bb/100  ({} deals)\n",
            r.stack_bb,
            r.bot_a,
            r.bot_b,
            r.bb_per_100,
            2.0 * r.std_error,
            r.deals
        ));
    }
    out.push_str("  (+- is two standard errors, roughly a 95% interval)\n");
    out
}

pub fn cash_csv(results: &[CashResult]) -> String {
    let mut out = String::from("stack_bb,bot_a,bot_b,deals,bb_per_100,std_error_bb_per_100\n");
    for r in results {
        out.push_str(&format!(
            "{},{},{},{},{:.4},{:.4}\n",
            r.stack_bb, r.bot_a, r.bot_b, r.deals, r.bb_per_100, r.std_error
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contestant::baseline_roster;

    fn named<'a>(roster: &'a [Contestant], name: &str) -> &'a Contestant {
        roster
            .iter()
            .find(|c| c.name() == name)
            .expect("bot is in the roster")
    }

    /// Identical deterministic bots: the second hand mirrors the first with
    /// the seats swapped, so profit and loss cancel exactly in every deal.
    #[test]
    fn identical_bots_break_even_exactly() {
        let roster = baseline_roster();
        for name in ["tight-aggressive", "calling-station", "shover"] {
            let bot = named(&roster, name);
            let result = cash_duplicate(bot, bot, &CashConfig::new(50, 1)).unwrap();
            assert_eq!(result.bb_per_100, 0.0, "{name}");
            assert_eq!(result.std_error, 0.0, "{name}");
        }
    }

    /// Poker is zero-sum: B's result against A is exactly A's result negated.
    #[test]
    fn results_are_antisymmetric() {
        let roster = baseline_roster();
        let (a, b) = (
            named(&roster, "tight-aggressive"),
            named(&roster, "calling-station"),
        );
        let config = CashConfig::new(200, 5);
        let ab = cash_duplicate(a, b, &config).unwrap();
        let ba = cash_duplicate(b, a, &config).unwrap();
        assert!((ab.bb_per_100 + ba.bb_per_100).abs() < 1e-9);
        assert!((ab.std_error - ba.std_error).abs() < 1e-9);
    }

    #[test]
    fn results_are_reproducible() {
        let roster = baseline_roster();
        let (a, b) = (named(&roster, "random"), named(&roster, "shover"));
        let config = CashConfig::new(100, 7);
        assert_eq!(
            cash_duplicate(a, b, &config).unwrap(),
            cash_duplicate(a, b, &config).unwrap()
        );
        let all = cash_round_robin(&roster, &config).unwrap();
        assert_eq!(all.len(), 6);
        assert_eq!(all, cash_round_robin(&roster, &config).unwrap());
    }

    #[test]
    fn config_validation() {
        let roster = baseline_roster();
        let (a, b) = (&roster[0], &roster[1]);
        let mut config = CashConfig::new(10, 1);
        config.deals = 0;
        assert!(matches!(
            cash_duplicate(a, b, &config),
            Err(ArenaError::InvalidConfig(_))
        ));
        let mut config = CashConfig::new(10, 1);
        config.stack_bb = 0;
        assert!(matches!(
            cash_duplicate(a, b, &config),
            Err(ArenaError::InvalidConfig(_))
        ));
        let mut config = CashConfig::new(10, 1);
        config.small_blind = 200;
        assert!(matches!(
            cash_duplicate(a, b, &config),
            Err(ArenaError::InvalidConfig(_))
        ));
        assert!(matches!(
            cash_round_robin(&roster[..1], &CashConfig::new(10, 1)),
            Err(ArenaError::InvalidConfig(_))
        ));
    }

    #[test]
    fn text_and_csv_output() {
        let roster = baseline_roster();
        let results = cash_round_robin(&roster, &CashConfig::new(20, 2)).unwrap();
        let csv = cash_csv(&results);
        assert_eq!(csv.lines().count(), 1 + results.len());
        assert!(format_cash(&results).contains("tight-aggressive"));
    }
}
