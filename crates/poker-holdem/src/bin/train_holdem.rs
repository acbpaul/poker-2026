//! Trains the heads-up hold'em blueprint with parallel external-sampling MCCFR.
//!
//! cargo run --release -p poker-holdem --bin train_holdem -- [options]
//!
//!   --stack <bb>             stack depth in big blinds (default 25)
//!   --mode <m>               full | pot-aggressor | pot-only (default pot-aggressor)
//!   --iterations <n>         target total iterations (default 10,000,000)
//!   --workers <n>            LOGICAL workers: fixes the result (default 24)
//!   --threads <n>            OS threads: only speed (default: all available)
//!   --epoch-iters <n>        iterations per worker per epoch (default 50)
//!   --seed <n>               base seed (default 2026)
//!   --out <dir>              run folder (default runs/default)
//!   --checkpoint-secs <n>    save latest.bin at least this often (default 600)
//!   --snapshot-iters <n>     also keep ckpt_<iterations>.bin every n iterations
//!                            (default 10,000,000; 0 = never)
//!
//! Resuming: run the same command again; if <out>/latest.bin exists it is
//! loaded (the settings that define the run must match, or it refuses).
//! Stopping: create a file called STOP inside the run folder; the program
//! saves and exits after the current epoch.

use poker_abstraction::buckets::BucketScheme;
use poker_abstraction::history::HistoryMode;
use poker_cfr::train::{TrainConfig, Trainer};
use poker_holdem::checkpoint::{self, Checkpoint, RunConfig};
use poker_holdem::game::HoldemGame;
use poker_holdem::utility::ChipUtility;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn arg<T: std::str::FromStr>(args: &[String], name: &str, default: T) -> T {
    match args.iter().position(|a| a == name) {
        Some(i) => args
            .get(i + 1)
            // Try the text exactly as typed first (paths and words must stay
            // untouched); only if that fails, drop digit separators so that
            // 100_000_000 and 100,000,000 still work as numbers.
            .and_then(|v| {
                v.parse()
                    .ok()
                    .or_else(|| v.replace(['_', ','], "").parse().ok())
            })
            .unwrap_or_else(|| {
                eprintln!("bad or missing value for {name}");
                std::process::exit(2)
            }),
        None => default,
    }
}

fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn hms(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{}h{:02}m{:02}s", s / 3600, (s / 60) % 60, s % 60)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let stack: f64 = arg(&args, "--stack", 25.0);
    let mode = match arg::<String>(&args, "--mode", "pot-aggressor".into()).as_str() {
        "full" => HistoryMode::Full,
        "pot-only" => HistoryMode::PotOnly,
        "pot-aggressor" => HistoryMode::PotAndAggressor,
        other => {
            eprintln!("unknown mode {other}");
            std::process::exit(2)
        }
    };
    let target: u64 = arg(&args, "--iterations", 10_000_000);
    let workers: usize = arg(&args, "--workers", 24);
    let threads: usize = arg(
        &args,
        "--threads",
        std::thread::available_parallelism().map_or(1, |n| n.get()),
    );
    let epoch_iters: u64 = arg(&args, "--epoch-iters", 50);
    let seed: u64 = arg(&args, "--seed", 2026);
    let out: PathBuf = arg::<String>(&args, "--out", "runs/default".into()).into();
    let checkpoint_secs: u64 = arg(&args, "--checkpoint-secs", 600);
    let snapshot_iters: u64 = arg(&args, "--snapshot-iters", 10_000_000);

    let scheme = BucketScheme::default();
    let run = RunConfig {
        stack_bb: stack,
        mode,
        flop_tiers: scheme.flop_tiers as u32,
        turn_tiers: scheme.turn_tiers as u32,
        river_tiers: scheme.river_tiers as u32,
        seed,
        logical_workers: workers as u32,
        iterations_per_worker: epoch_iters,
    };
    let game = HoldemGame::new(stack, scheme, mode, ChipUtility);
    let cfg = TrainConfig {
        logical_workers: workers,
        threads,
        iterations_per_worker: epoch_iters,
        seed,
    };

    std::fs::create_dir_all(&out).expect("cannot create the run folder");
    let latest = out.join("latest.bin");
    let stop_file = out.join("STOP");
    let mut trainer = if latest.exists() {
        let cp = checkpoint::read(&latest).expect("cannot read latest.bin");
        if cp.config != run {
            eprintln!(
                "latest.bin was made with different settings.\n  saved:   {:?}\n  current: {:?}",
                cp.config, run
            );
            std::process::exit(1);
        }
        println!(
            "resuming from {} iterations (epoch {})",
            thousands(cp.iterations),
            cp.epoch
        );
        Trainer::resume(&game, cfg, cp.table, cp.epoch, cp.iterations)
    } else {
        println!("starting a new run in {}", out.display());
        Trainer::new(&game, cfg)
    };
    println!(
        "{stack} bb, {} history, {workers} logical workers on {threads} threads, \
         {} iterations per epoch, target {}",
        mode.name(),
        thousands(cfg.iterations_per_epoch()),
        thousands(target)
    );

    let save = |t: &Trainer<HoldemGame<ChipUtility>>, path: &PathBuf| {
        let cp = Checkpoint {
            config: run.clone(),
            epoch: t.epoch(),
            iterations: t.iterations(),
            table: t.table().clone(),
        };
        checkpoint::write(path, &cp).expect("cannot write checkpoint");
    };

    let session_start = Instant::now();
    let start_iters = trainer.iterations();
    let mut last_print = Instant::now();
    let mut last_print_iters = start_iters;
    let mut last_save = Instant::now();
    // 0 means "never": checked_div turns the division by zero into None.
    let mut next_snapshot = start_iters
        .checked_div(snapshot_iters)
        .map_or(u64::MAX, |q| (q + 1) * snapshot_iters);

    while trainer.iterations() < target {
        trainer.run_epoch();
        let it = trainer.iterations();

        if last_print.elapsed() >= Duration::from_secs(10) {
            let recent = (it - last_print_iters) as f64 / last_print.elapsed().as_secs_f64();
            let overall = (it - start_iters) as f64 / session_start.elapsed().as_secs_f64();
            let eta = (target - it) as f64 / overall;
            println!(
                "{:>13} / {} ({:4.1}%)  {:>7.0} it/s now, {:>7.0} avg  elapsed {}  eta {}  \
                 infosets {}  <100 visits {}  <1000 visits {}",
                thousands(it),
                thousands(target),
                100.0 * it as f64 / target as f64,
                recent,
                overall,
                hms(session_start.elapsed().as_secs_f64()),
                hms(eta),
                thousands(trainer.table().len() as u64),
                thousands(trainer.rarely_visited(100) as u64),
                thousands(trainer.rarely_visited(1000) as u64),
            );
            last_print = Instant::now();
            last_print_iters = it;
        }
        if last_save.elapsed() >= Duration::from_secs(checkpoint_secs) {
            save(&trainer, &latest);
            last_save = Instant::now();
        }
        if it >= next_snapshot {
            let snap = out.join(format!("ckpt_{it}.bin"));
            save(&trainer, &snap);
            println!("snapshot written: {}", snap.display());
            next_snapshot = (it / snapshot_iters + 1) * snapshot_iters;
        }
        if stop_file.exists() {
            println!("STOP file found: saving and exiting");
            let _ = std::fs::remove_file(&stop_file);
            break;
        }
    }
    save(&trainer, &latest);
    println!(
        "saved {} at {} iterations ({})",
        latest.display(),
        thousands(trainer.iterations()),
        hms(session_start.elapsed().as_secs_f64())
    );
}
