//! Parallel MCCFR training that is deterministic and resumable.
//!
//! The scheme ("epochs with a deterministic merge"):
//! 1. All workers start the epoch from the same shared table (read-only).
//! 2. Each LOGICAL worker `w` runs `iterations_per_worker` iterations, with a
//!    seed derived from (base seed, epoch, w), keeping only its own increments
//!    (a delta); the shared table is never copied.
//! 3. The deltas are added to the shared table in worker order 0, 1, 2, ...
//!
//! Regrets and strategy sums are plain sums, so adding the deltas is exactly
//! what running those updates one after another would have produced; the only
//! approximation is that a worker plays against a table that is up to one
//! epoch old. That is negligible next to millions of iterations.
//!
//! Why logical workers: the result depends on the NUMBER OF LOGICAL WORKERS
//! (and the epoch length), never on how many OS threads run them. Keeping the
//! logical count fixed (say 32) makes a run bit-identical on any machine, and
//! the physical thread count is only a speed setting. A float sum depends on
//! its order, so deltas are always merged in logical-worker order, never in
//! the order threads happen to finish.

use crate::cfr::{Entry, normalise};
use crate::game::Game;
use crate::mccfr::Mccfr;
use crate::rng::SplitMix64;
use std::collections::HashMap;
use std::thread;

pub type Table<K> = HashMap<K, Entry>;

#[derive(Clone, Copy, Debug)]
pub struct TrainConfig {
    /// Logical workers per epoch: fixes the result. Typical 32.
    pub logical_workers: usize,
    /// OS threads used to run them: only affects speed.
    pub threads: usize,
    /// Iterations each logical worker runs per epoch.
    pub iterations_per_worker: u64,
    pub seed: u64,
}

impl TrainConfig {
    pub fn iterations_per_epoch(&self) -> u64 {
        self.logical_workers as u64 * self.iterations_per_worker
    }
}

pub struct Trainer<'g, G: Game> {
    game: &'g G,
    cfg: TrainConfig,
    table: Table<G::Key>,
    epoch: u64,
    iterations: u64,
}

fn worker_seed(base: u64, epoch: u64, worker: usize) -> u64 {
    let mixed = base
        .wrapping_add(epoch.wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_add((worker as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9));
    SplitMix64::new(mixed).next_u64()
}

impl<'g, G> Trainer<'g, G>
where
    G: Game + Sync,
    G::Key: Send + Sync,
{
    pub fn new(game: &'g G, cfg: TrainConfig) -> Self {
        Self::resume(game, cfg, HashMap::new(), 0, 0)
    }

    /// Continue from a saved table. `epoch` matters: it feeds the seeds, so a
    /// resumed run is identical to one that was never interrupted.
    pub fn resume(
        game: &'g G,
        cfg: TrainConfig,
        table: Table<G::Key>,
        epoch: u64,
        iterations: u64,
    ) -> Self {
        assert!(cfg.logical_workers > 0 && cfg.iterations_per_worker > 0);
        Self {
            game,
            cfg,
            table,
            epoch,
            iterations,
        }
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn iterations(&self) -> u64 {
        self.iterations
    }

    pub fn table(&self) -> &Table<G::Key> {
        &self.table
    }

    pub fn average_strategy(&self) -> HashMap<G::Key, Vec<f64>> {
        self.table
            .iter()
            .map(|(k, e)| (k.clone(), normalise(&e.strategy_sum)))
            .collect()
    }

    /// Infosets updated fewer than `threshold` times.
    pub fn rarely_visited(&self, threshold: u64) -> usize {
        self.table.values().filter(|e| e.visits < threshold).count()
    }

    pub fn run_epoch(&mut self) {
        let cfg = self.cfg;
        let game = self.game;
        let epoch = self.epoch;
        let base = &self.table;
        let threads = cfg.threads.clamp(1, cfg.logical_workers);

        let mut deltas: Vec<(usize, Table<G::Key>)> = thread::scope(|scope| {
            let handles: Vec<_> = (0..threads)
                .map(|t| {
                    scope.spawn(move || {
                        let mut out = Vec::new();
                        // Thread t runs logical workers t, t + threads, ...
                        for w in (t..cfg.logical_workers).step_by(threads) {
                            let seed = worker_seed(cfg.seed, epoch, w);
                            // The worker reads the shared table and keeps only its own
                            // increments, which are exactly its delta.
                            let mut m = Mccfr::with_base(game, base, seed);
                            m.run(cfg.iterations_per_worker);
                            out.push((w, m.into_table()));
                        }
                        out
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().expect("a training worker panicked"))
                .collect()
        });

        // Fixed merge order: this is what makes the result independent of
        // thread timing and thread count.
        deltas.sort_by_key(|(w, _)| *w);
        for (_, d) in deltas {
            for (key, add) in d {
                match self.table.get_mut(&key) {
                    Some(e) => {
                        for (r, x) in e.regret.iter_mut().zip(&add.regret) {
                            *r += x;
                        }
                        for (s, x) in e.strategy_sum.iter_mut().zip(&add.strategy_sum) {
                            *s += x;
                        }
                        e.visits += add.visits;
                    }
                    None => {
                        self.table.insert(key, add);
                    }
                }
            }
        }
        self.epoch += 1;
        self.iterations += cfg.iterations_per_epoch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::best_response::exploitability;
    use crate::kuhn::Kuhn;
    use crate::leduc::Leduc;

    fn cfg(threads: usize) -> TrainConfig {
        TrainConfig {
            logical_workers: 8,
            threads,
            iterations_per_worker: 200,
            seed: 5,
        }
    }

    #[test]
    fn result_does_not_depend_on_the_number_of_threads() {
        let one = {
            let mut t = Trainer::new(&Leduc, cfg(1));
            for _ in 0..4 {
                t.run_epoch();
            }
            t.table().clone()
        };
        for threads in [2, 3, 8] {
            let mut t = Trainer::new(&Leduc, cfg(threads));
            for _ in 0..4 {
                t.run_epoch();
            }
            assert_eq!(&one, t.table(), "threads = {threads}");
        }
    }

    #[test]
    fn resuming_gives_the_same_result_as_never_stopping() {
        let mut straight = Trainer::new(&Kuhn, cfg(2));
        for _ in 0..5 {
            straight.run_epoch();
        }
        let mut first = Trainer::new(&Kuhn, cfg(2));
        for _ in 0..3 {
            first.run_epoch();
        }
        let mut second = Trainer::resume(
            &Kuhn,
            cfg(4),
            first.table().clone(),
            first.epoch(),
            first.iterations(),
        );
        for _ in 0..2 {
            second.run_epoch();
        }
        assert_eq!(straight.table(), second.table());
        assert_eq!(straight.iterations(), second.iterations());
    }

    #[test]
    fn parallel_training_converges_on_leduc() {
        // Small epochs (16 workers x 20 iterations = 320 iterations between
        // syncs). Leduc is a worst case for stale tables: only 288 infosets,
        // all visited constantly. Measured at 320,000 iterations: sequential
        // 0.049, this setting 0.098, with 16 x 500 per epoch 0.63.
        let mut t = Trainer::new(
            &Leduc,
            TrainConfig {
                logical_workers: 16,
                threads: 4,
                iterations_per_worker: 20,
                seed: 1,
            },
        );
        for _ in 0..1000 {
            t.run_epoch();
        }
        let e = exploitability(&Leduc, &t.average_strategy());
        assert!(e < 0.15, "exploitability {e}");
        assert_eq!(t.iterations(), 320_000);
    }

    #[test]
    fn different_seeds_give_different_runs() {
        let run = |seed| {
            let mut t = Trainer::new(&Kuhn, TrainConfig { seed, ..cfg(2) });
            t.run_epoch();
            t.table().clone()
        };
        assert_ne!(run(1), run(2));
    }
}
