//! Solves the heads-up push/fold game for every effective stack from 1 to 20
//! big blinds in steps of 0.1, with no ante and with a 0.1 big blind ante, and
//! writes data/pushfold_ante_*.bin (for the bots) and .csv (for analysis).
//! Needs data/equity169.bin. Takes a minute or two.
//!
//! Run from the repository root:
//!   cargo run --release -p poker-solver --bin solve_pushfold

use std::path::Path;
use std::time::Instant;

use poker_solver::{EquityTable, HandClass, PushFoldSolver, build_table};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let equity = EquityTable::load(Path::new("data/equity169.bin"))?;
    let solver = PushFoldSolver::new(&equity)?;
    let (first, step, count, iterations) = (1.0, 0.1, 191, 4000);
    let class = |name: &str| HandClass::from_name(name).expect("valid hand class name");

    for ante in [0.0, 0.1] {
        let start = Instant::now();
        let (table, worst) = build_table(&solver, ante, first, step, count, iterations);
        let bin = format!("data/pushfold_ante_{ante:.2}.bin");
        let csv = format!("data/pushfold_ante_{ante:.2}.csv");
        table.save(Path::new(&bin))?;
        std::fs::write(&csv, table.to_csv())?;
        println!(
            "\nante {ante}: {count} stack depths in {:.1} s, worst exploitability {worst:.2e} bb/hand",
            start.elapsed().as_secs_f64()
        );
        println!("  wrote {bin} and {csv}");

        // A summary at 10 big blinds.
        let (push, call) = table.strategies_at(10.0);
        let (push_freq, call_freq) = solver.frequencies(&push, &call);
        let value = solver.value(10.0, ante, &push, &call);
        println!(
            "  at 10 bb: small blind pushes {:.1}% of hands, big blind calls {:.1}%, small blind EV {value:+.3} bb/hand",
            100.0 * push_freq,
            100.0 * call_freq
        );

        // The checks against published charts.
        let published = if ante == 0.0 { 15.8 } else { 18.1 };
        match table.call_threshold(class("A2o")) {
            Some(t) => println!("  A2o call threshold: {t:.1} bb   (published: {published})"),
            None => println!("  A2o never calls (published: {published})"),
        }
        println!(
            "  at 6 bb: T3s push probability {:.2} (published: pushes), Q2o call probability {:.2} (published: folds)",
            table.push_probability(6.0, class("T3s")),
            table.call_probability(6.0, class("Q2o"))
        );
    }
    Ok(())
}
