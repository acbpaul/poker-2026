//! Measures how fast external-sampling MCCFR runs on the poker game, and how
//! thinly the infosets are visited. Use it before committing to a long run.
//!
//! cargo run --release -p poker-holdem --bin bench_mccfr -- [stack_bb] [iterations] [mode]
//! mode: full | pot-aggressor | pot-only (default pot-aggressor)

use poker_abstraction::buckets::BucketScheme;
use poker_abstraction::history::HistoryMode;
use poker_cfr::mccfr::Mccfr;
use poker_holdem::game::HoldemGame;
use poker_holdem::utility::ChipUtility;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let stack: f64 = args.first().and_then(|a| a.parse().ok()).unwrap_or(25.0);
    let iterations: u64 = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(200_000);
    let mode = match args.get(2).map(String::as_str) {
        Some("full") => HistoryMode::Full,
        Some("pot-only") => HistoryMode::PotOnly,
        _ => HistoryMode::PotAndAggressor,
    };
    let game = HoldemGame::new(stack, BucketScheme::default(), mode, ChipUtility);
    let mut mccfr = Mccfr::new(&game, 1);
    let start = Instant::now();
    mccfr.run(iterations);
    let secs = start.elapsed().as_secs_f64();
    println!(
        "{stack} bb, {} history, {iterations} iterations in {secs:.1} s = {:.0} iterations/s",
        mode.name(),
        iterations as f64 / secs
    );
    println!("infosets seen: {}", mccfr.infoset_count());
    for threshold in [10, 100, 1000] {
        println!(
            "  visited fewer than {threshold:>4} times: {}",
            mccfr.rarely_visited(threshold)
        );
    }
}
