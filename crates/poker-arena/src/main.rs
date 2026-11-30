//! Runs the bots against each other and prints the results.
//!
//! Usage: cargo run --release -p poker-arena -- [pairs] [seed] [cash_deals]
//! Defaults: 500 duplicate pairs per matchup, seed 2026, 5000 cash deals.
//! If data/pushfold_ante_*.bin exist, the solved push/fold bot joins the
//! four baseline bots. Cash results are shown at 10, 25 and at 100 big blinds.

use std::path::Path;

use poker_arena::{
    CashConfig, CashResult, RoundRobinConfig, TournamentTemplate, baseline_roster, cash_csv,
    cash_round_robin, format_cash, format_report, pairs_csv, roster_with_push_fold, round_robin,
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

    let roster = match roster_with_push_fold(Path::new("data")) {
        Ok(roster) => roster,
        Err(e) => {
            println!("note: push-fold bot unavailable ({e}); using the baseline bots only\n");
            baseline_roster()
        }
    };
    println!(
        "{} bots, {pairs} duplicate pairs per matchup, {deals} cash deals, seed {seed}\n",
        roster.len()
    );

    // Tournaments at three starting stacks (the blinds start at 10/20, so 500
    // chips = 25 big blinds, 400 = 20, 200 = 10).
    for stack in [500, 400, 200] {
        let mut template = TournamentTemplate::classic(Speed::Regular);
        template.stack = stack;
        let report = round_robin(
            &roster,
            &RoundRobinConfig {
                pairs_per_matchup: pairs,
                template,
                master_seed: seed,
            },
        )?;
        println!(
            "Tournaments starting with {stack} chips ({} big blinds):\n{}",
            stack / 20,
            format_report(&report)
        );
        std::fs::write(format!("arena_pairs_{stack}.csv"), pairs_csv(&report))?;
    }

    let mut cash: Vec<CashResult> = Vec::new();
    for stack_bb in [10, 25, 100] {
        let mut config = CashConfig::new(deals, seed);
        config.stack_bb = stack_bb;
        cash.extend(cash_round_robin(&roster, &config)?);
    }
    println!("{}", format_cash(&cash));
    std::fs::write("arena_cash.csv", cash_csv(&cash))?;

    println!(
        "wrote arena_pairs_500.csv, arena_pairs_400.csv, arena_pairs_200.csv and arena_cash.csv"
    );
    Ok(())
}
