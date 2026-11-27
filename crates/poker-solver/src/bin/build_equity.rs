//! Builds data/equity169.bin: exact all-in equities for all 169 x 169 hand
//! classes. Takes roughly 45-60 minutes on a laptop CPU, once. Safe to
//! interrupt (Ctrl+C): run it again and it continues from the checkpoint.
//!
//! Run from the repository root:
//!   cargo run --release -p poker-solver --bin build_equity

use std::path::Path;
use std::time::Instant;

use poker_solver::{HandClass, all_hands, build_table_with, exact_orbit_equity, orbits_of};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = Path::new("data/equity169.bin");
    let partial = Path::new("data/equity169.partial");
    if output.exists() {
        println!("data/equity169.bin already exists. Delete it to rebuild.");
        return Ok(());
    }

    println!("Grouping the 1,624,350 hand-vs-hand matchups by suit symmetry...");
    let orbits = orbits_of(&all_hands());
    println!("{} groups of equivalent matchups.", orbits.len());
    println!("Each needed matchup runs through all 1,712,304 boards. Progress:");

    let start = Instant::now();
    let table = build_table_with(&orbits, exact_orbit_equity, Some(partial), 500, |p| {
        let elapsed = start.elapsed().as_secs_f64();
        // Estimate the remaining time from this session's speed only.
        let session_done = (p.done - p.resumed).max(1) as f64;
        let remaining = elapsed / session_done * (p.total - p.done) as f64;
        println!(
            "  {:>6} / {} matchups ({:>5.1}%)   elapsed {:>5.1} min   about {:>5.1} min left",
            p.done,
            p.total,
            100.0 * p.done as f64 / p.total as f64,
            elapsed / 60.0,
            remaining / 60.0
        );
    })?;

    table.save(output)?;
    std::fs::write("data/equity169.csv", table.to_csv())?;
    let _ = std::fs::remove_file(partial);
    println!(
        "Done in {:.1} minutes. Wrote data/equity169.bin and data/equity169.csv.",
        start.elapsed().as_secs_f64() / 60.0
    );

    // A few well-known values as a quick eyeball check.
    for (a, b) in [
        ("AA", "KK"),
        ("AKs", "QQ"),
        ("AKo", "QQ"),
        ("AA", "72o"),
        ("72o", "AA"),
    ] {
        let (ca, cb) = (
            HandClass::from_name(a).unwrap(),
            HandClass::from_name(b).unwrap(),
        );
        println!("  {a} vs {b}: {:.4}", table.get(ca, cb));
    }
    Ok(())
}
