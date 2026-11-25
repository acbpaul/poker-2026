//! Runs the baseline bots against each other and prints the results.
//!
//! Usage: cargo run --release -p poker-arena -- [pairs] [seed] [cash_deals]
//! Defaults: 500 duplicate pairs per matchup, seed 2026, 5000 cash deals.

use poker_arena::{
    CashConfig, RoundRobinConfig, TournamentTemplate, baseline_roster, cash_csv, cash_round_robin,
    format_cash, format_report, pairs_csv, round_robin,
};
use poker_core::tournament::Speed;

/// The `index`-th command-line argument as a number, or `default` if absent.
fn arg_or(args: &[String], index: usize, default: u64) -> Result<u64, std::num::ParseIntError> {
    match args.get(index) {
        Some(text) => text.parse(),
        None => Ok(default),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let pairs = arg_or(&args, 0, 500)?;
    let seed = arg_or(&args, 1, 2026)?;
    let deals = arg_or(&args, 2, 5000)?;

    let roster = baseline_roster();
    println!("{pairs} duplicate pairs per matchup, {deals} cash deals, seed {seed}\n");

    let report = round_robin(
        &roster,
        &RoundRobinConfig {
            pairs_per_matchup: pairs,
            template: TournamentTemplate::classic(Speed::Regular),
            master_seed: seed,
        },
    )?;
    println!("{}", format_report(&report));
    std::fs::write("arena_pairs.csv", pairs_csv(&report))?;

    let cash = cash_round_robin(&roster, &CashConfig::new(deals, seed))?;
    println!("{}", format_cash(&cash));
    std::fs::write("arena_cash.csv", cash_csv(&cash))?;

    println!("wrote arena_pairs.csv and arena_cash.csv");
    Ok(())
}
