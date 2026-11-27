//! The heads-up push/fold game, solved with CFR+.
//!
//! The game (all amounts in big blinds):
//!   - The small blind either pushes all-in or folds.
//!   - If he pushes, the big blind either calls or folds.
//!   - `stack` is the effective stack BEFORE blinds and antes; every player also pays `ante`.
//!
//! Results for the small blind:
//!   fold:                  -(0.5 + ante)
//!   push, big blind folds: +(1 + ante)
//!   push, big blind calls: stack * (2 * equity - 1)      (equity from the equity table)
//! The big blind's results are the negatives of these (the game is zero-sum).
//!
//! Hands are grouped into the 169 classes. The chance of a (small blind class,
//! big blind class) deal is proportional to the number of non-overlapping
//! specific hands, which accounts for card removal.

use rayon::prelude::*;

use poker_core::card::Card;

use crate::classes::{CLASS_COUNT, HandClass};
use crate::equity::{EquityError, EquityTable};

const N: usize = CLASS_COUNT;

/// Probability of each (small blind class, big blind class) deal, as a flat
/// 169 x 169 array (`index = small_blind_class * 169 + big_blind_class`).
/// Sums to 1 and is symmetric.
pub fn class_pair_probabilities() -> Vec<f64> {
    let combos: Vec<Vec<[Card; 2]>> = HandClass::all().map(|c| c.combos()).collect();
    let mut counts = vec![0u64; N * N];
    for (i, hands_i) in combos.iter().enumerate() {
        for (j, hands_j) in combos.iter().enumerate() {
            let mut count = 0u64;
            for a in hands_i {
                for b in hands_j {
                    // The two players cannot hold the same card.
                    if a[0] != b[0] && a[0] != b[1] && a[1] != b[0] && a[1] != b[1] {
                        count += 1;
                    }
                }
            }
            counts[i * N + j] = count;
        }
    }
    let total: u64 = counts.iter().sum();
    counts.iter().map(|&c| c as f64 / total as f64).collect()
}

/// The payoffs of one game instance (one stack depth and ante).
struct Payoffs {
    /// `u[i * N + j]`: small blind's net result when class i pushes and class j calls.
    u: Vec<f64>,
    /// Small blind's net result when the big blind folds to a push.
    f_push: f64,
    /// Small blind's net result when he folds.
    f_fold: f64,
}

/// Probability of action A from the (non-negative) regrets of A and B:
/// "regret matching". With no positive regret, play 50/50.
fn regret_matching(regret_a: &[f64], regret_b: &[f64], out: &mut [f64]) {
    for i in 0..out.len() {
        let total = regret_a[i] + regret_b[i];
        out[i] = if total > 0.0 {
            regret_a[i] / total
        } else {
            0.5
        };
    }
}

/// The solution for one stack depth.
#[derive(Clone, Debug)]
pub struct PushFoldSolution {
    pub stack: f64,
    pub ante: f64,
    /// Probability that the small blind pushes each class.
    pub push: Vec<f64>,
    /// Probability that the big blind calls each class.
    pub call: Vec<f64>,
    /// Small blind's expected result in big blinds per hand.
    pub value: f64,
    /// How much the two players could gain, in total, by switching to best
    /// responses (0 = exact Nash equilibrium). In big blinds per hand.
    pub exploitability: f64,
}

/// Holds the data that does not change with the stack depth: deal
/// probabilities and the equity table, as flat arrays.
pub struct PushFoldSolver {
    probs: Vec<f64>,
    row_probs: Vec<f64>,
    col_probs: Vec<f64>,
    equity: Vec<f64>,
}

impl PushFoldSolver {
    /// From the real equity table.
    pub fn new(equity: &EquityTable) -> Result<PushFoldSolver, EquityError> {
        let mut flat = Vec::with_capacity(N * N);
        for a in HandClass::all() {
            for b in HandClass::all() {
                let e = equity.get(a, b);
                if !e.is_finite() {
                    return Err(EquityError::BadFormat(
                        "the equity table has entries that were never computed",
                    ));
                }
                flat.push(e);
            }
        }
        Ok(PushFoldSolver::from_parts(class_pair_probabilities(), flat))
    }

    /// From raw arrays (169 x 169, flat). Mostly for tests with made-up equities.
    pub fn from_parts(probs: Vec<f64>, equity: Vec<f64>) -> PushFoldSolver {
        assert_eq!(probs.len(), N * N);
        assert_eq!(equity.len(), N * N);
        let mut row_probs = vec![0.0; N];
        let mut col_probs = vec![0.0; N];
        for i in 0..N {
            for j in 0..N {
                row_probs[i] += probs[i * N + j];
                col_probs[j] += probs[i * N + j];
            }
        }
        PushFoldSolver {
            probs,
            row_probs,
            col_probs,
            equity,
        }
    }

    fn payoffs(&self, stack: f64, ante: f64) -> Payoffs {
        Payoffs {
            u: self
                .equity
                .iter()
                .map(|e| stack * (2.0 * e - 1.0))
                .collect(),
            f_push: 1.0 + ante,
            f_fold: -(0.5 + ante),
        }
    }

    /// Counterfactual value of pushing each class, if the big blind calls with `y`.
    /// "Counterfactual" means weighted by the chance of the deal, so values
    /// of different classes add up to the total expected result.
    fn push_values(&self, p: &Payoffs, y: &[f64], out: &mut [f64]) {
        for i in 0..N {
            let row = i * N;
            let mut total = 0.0;
            for j in 0..N {
                total += self.probs[row + j] * ((1.0 - y[j]) * p.f_push + y[j] * p.u[row + j]);
            }
            out[i] = total;
        }
    }

    /// For each big blind class: the value of calling (from the big blind's
    /// point of view) and the chance that a push arrives, if the small blind pushes with `x`.
    fn call_values(&self, p: &Payoffs, x: &[f64], cfv_call: &mut [f64], pushed: &mut [f64]) {
        cfv_call.fill(0.0);
        pushed.fill(0.0);
        for i in 0..N {
            let row = i * N;
            for j in 0..N {
                let weight = self.probs[row + j] * x[i];
                cfv_call[j] -= weight * p.u[row + j];
                pushed[j] += weight;
            }
        }
    }

    /// Solves the game for one stack depth with CFR+ (regret matching+,
    /// alternating updates, linear averaging of the strategies).
    pub fn solve(&self, stack: f64, ante: f64, iterations: usize) -> PushFoldSolution {
        let p = self.payoffs(stack, ante);

        // Regrets: how much better each action would have been than the strategy played.
        let mut reg_push = vec![0.0; N];
        let mut reg_fold = vec![0.0; N];
        let mut reg_call = vec![0.0; N];
        let mut reg_fold_bb = vec![0.0; N];
        let mut sum_x = vec![0.0; N];
        let mut sum_y = vec![0.0; N];
        let mut weight_sum = 0.0;

        let mut x = vec![0.5; N];
        let mut y = vec![0.5; N];
        let mut cfv_push = vec![0.0; N];
        let mut cfv_call = vec![0.0; N];
        let mut pushed = vec![0.0; N];

        for t in 1..=iterations {
            regret_matching(&reg_push, &reg_fold, &mut x);
            regret_matching(&reg_call, &reg_fold_bb, &mut y);

            // Later iterations count more (linear averaging): the early,
            // inaccurate strategies fade out of the average.
            let weight = t as f64;
            for i in 0..N {
                sum_x[i] += weight * x[i];
                sum_y[i] += weight * y[i];
            }
            weight_sum += weight;

            // Small blind: regret of each action against the big blind's current strategy.
            self.push_values(&p, &y, &mut cfv_push);
            for i in 0..N {
                let cfv_fold = self.row_probs[i] * p.f_fold;
                let value = x[i] * cfv_push[i] + (1.0 - x[i]) * cfv_fold;
                // The "+" in CFR+: regrets never go below zero.
                reg_push[i] = (reg_push[i] + cfv_push[i] - value).max(0.0);
                reg_fold[i] = (reg_fold[i] + cfv_fold - value).max(0.0);
            }

            // Big blind responds to the small blind's UPDATED strategy (alternating updates).
            regret_matching(&reg_push, &reg_fold, &mut x);
            self.call_values(&p, &x, &mut cfv_call, &mut pushed);
            for j in 0..N {
                // Folding to a push costs the big blind what the small blind wins.
                let cfv_fold_bb = -p.f_push * pushed[j];
                let value = y[j] * cfv_call[j] + (1.0 - y[j]) * cfv_fold_bb;
                reg_call[j] = (reg_call[j] + cfv_call[j] - value).max(0.0);
                reg_fold_bb[j] = (reg_fold_bb[j] + cfv_fold_bb - value).max(0.0);
            }
        }

        let push: Vec<f64> = sum_x.iter().map(|s| s / weight_sum).collect();
        let call: Vec<f64> = sum_y.iter().map(|s| s / weight_sum).collect();
        PushFoldSolution {
            stack,
            ante,
            value: self.value(stack, ante, &push, &call),
            exploitability: self.exploitability(stack, ante, &push, &call),
            push,
            call,
        }
    }

    /// The small blind's expected result (big blinds per hand) when he pushes
    /// with probabilities `push` and the big blind calls with `call`.
    pub fn value(&self, stack: f64, ante: f64, push: &[f64], call: &[f64]) -> f64 {
        let p = self.payoffs(stack, ante);
        let mut total = 0.0;
        for i in 0..N {
            for j in 0..N {
                let k = i * N + j;
                total += self.probs[k]
                    * ((1.0 - push[i]) * p.f_fold
                        + push[i] * ((1.0 - call[j]) * p.f_push + call[j] * p.u[k]));
            }
        }
        total
    }

    /// (small blind's best-response value against `call`, big blind's
    /// best-response value against `push`). At an exact equilibrium these are
    /// the game value and minus the game value.
    pub fn best_response_values(
        &self,
        stack: f64,
        ante: f64,
        push: &[f64],
        call: &[f64],
    ) -> (f64, f64) {
        let p = self.payoffs(stack, ante);

        // Small blind: for each class, take the better of pushing and folding.
        let mut cfv_push = vec![0.0; N];
        self.push_values(&p, call, &mut cfv_push);
        let br_sb: f64 = (0..N)
            .map(|i| cfv_push[i].max(self.row_probs[i] * p.f_fold))
            .sum();

        // Big blind: for each class, the better of calling and folding to a push ...
        let mut cfv_call = vec![0.0; N];
        let mut pushed = vec![0.0; N];
        self.call_values(&p, push, &mut cfv_call, &mut pushed);
        let mut br_bb: f64 = (0..N).map(|j| cfv_call[j].max(-p.f_push * pushed[j])).sum();
        // ... plus what he wins when the small blind folds.
        br_bb += (0..N)
            .map(|i| self.row_probs[i] * (1.0 - push[i]) * (-p.f_fold))
            .sum::<f64>();
        (br_sb, br_bb)
    }

    /// Total gain available to the two players from best-responding (0 at equilibrium).
    pub fn exploitability(&self, stack: f64, ante: f64, push: &[f64], call: &[f64]) -> f64 {
        let (br_sb, br_bb) = self.best_response_values(stack, ante, push, call);
        br_sb + br_bb
    }

    /// (share of all hands the small blind pushes, share of all hands the big blind calls with).
    pub fn frequencies(&self, push: &[f64], call: &[f64]) -> (f64, f64) {
        let pushes = (0..N).map(|i| self.row_probs[i] * push[i]).sum();
        let calls = (0..N).map(|j| self.col_probs[j] * call[j]).sum();
        (pushes, calls)
    }
}

// ---------------------------------------------------------------------------
// The table over many stack depths
// ---------------------------------------------------------------------------

const MAGIC: &[u8; 8] = b"POKEPUSH";
const VERSION: u32 = 1;
const HEADER_LEN: usize = 40;

/// Solved push/fold strategies for stack depths `first_stack + k * step`
/// (k = 0..count), for one ante. Looks up any depth in between by linear interpolation.
#[derive(Clone, Debug, PartialEq)]
pub struct PushFoldTable {
    ante: f64,
    first_stack: f64,
    step: f64,
    count: usize,
    /// `push[k * 169 + class]`
    push: Vec<f32>,
    /// `call[k * 169 + class]`
    call: Vec<f32>,
}

impl PushFoldTable {
    /// Builds a table from raw probabilities (`count * 169` values each).
    pub fn from_raw(
        ante: f64,
        first_stack: f64,
        step: f64,
        count: usize,
        push: Vec<f32>,
        call: Vec<f32>,
    ) -> PushFoldTable {
        assert!(
            count >= 1 && step > 0.0,
            "need at least one depth and a positive step"
        );
        assert_eq!(push.len(), count * N);
        assert_eq!(call.len(), count * N);
        PushFoldTable {
            ante,
            first_stack,
            step,
            count,
            push,
            call,
        }
    }

    pub fn ante(&self) -> f64 {
        self.ante
    }

    pub fn stack_count(&self) -> usize {
        self.count
    }

    /// The k-th stack depth in the grid.
    pub fn stack_at(&self, k: usize) -> f64 {
        self.first_stack + self.step * k as f64
    }

    fn interpolate(&self, values: &[f32], stack: f64, class: HandClass) -> f64 {
        let last = self.count - 1;
        // Depths outside the grid use the nearest end.
        let position = ((stack - self.first_stack) / self.step).clamp(0.0, last as f64);
        let lo = position.floor() as usize;
        let hi = (lo + 1).min(last);
        let fraction = position - lo as f64;
        let at = |k: usize| values[k * N + class.index()] as f64;
        at(lo) * (1.0 - fraction) + at(hi) * fraction
    }

    /// Probability that the small blind pushes `class` at this effective stack.
    pub fn push_probability(&self, stack: f64, class: HandClass) -> f64 {
        self.interpolate(&self.push, stack, class)
    }

    /// Probability that the big blind calls a push with `class` at this effective stack.
    pub fn call_probability(&self, stack: f64, class: HandClass) -> f64 {
        self.interpolate(&self.call, stack, class)
    }

    /// Both full strategies (169 probabilities each) at one stack depth.
    pub fn strategies_at(&self, stack: f64) -> (Vec<f64>, Vec<f64>) {
        let push = HandClass::all()
            .map(|c| self.push_probability(stack, c))
            .collect();
        let call = HandClass::all()
            .map(|c| self.call_probability(stack, c))
            .collect();
        (push, call)
    }

    /// The largest stack depth in the grid at which the small blind pushes
    /// `class` at least half the time (None if never).
    pub fn push_threshold(&self, class: HandClass) -> Option<f64> {
        (0..self.count)
            .rev()
            .find(|&k| self.push[k * N + class.index()] >= 0.5)
            .map(|k| self.stack_at(k))
    }

    /// The same for the big blind's calling decision.
    pub fn call_threshold(&self, class: HandClass) -> Option<f64> {
        (0..self.count)
            .rev()
            .find(|&k| self.call[k * N + class.index()] >= 0.5)
            .map(|k| self.stack_at(k))
    }

    /// File contents: magic, version, ante, first stack, step, count, then all
    /// push probabilities and all call probabilities (little-endian f32).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_LEN + 8 * self.count * N);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&self.ante.to_le_bytes());
        out.extend_from_slice(&self.first_stack.to_le_bytes());
        out.extend_from_slice(&self.step.to_le_bytes());
        out.extend_from_slice(&(self.count as u32).to_le_bytes());
        for value in self.push.iter().chain(self.call.iter()) {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<PushFoldTable, EquityError> {
        if bytes.len() < HEADER_LEN || &bytes[..8] != MAGIC {
            return Err(EquityError::BadFormat("not a push/fold table file"));
        }
        let version = u32::from_le_bytes(bytes[8..12].try_into().expect("4 bytes"));
        if version != VERSION {
            return Err(EquityError::BadFormat("unsupported version"));
        }
        let read_f64 =
            |at: usize| f64::from_le_bytes(bytes[at..at + 8].try_into().expect("8 bytes"));
        let ante = read_f64(12);
        let first_stack = read_f64(20);
        let step = read_f64(28);
        let count = u32::from_le_bytes(bytes[36..40].try_into().expect("4 bytes")) as usize;
        if count == 0 || !(step > 0.0) || bytes.len() != HEADER_LEN + 8 * count * N {
            return Err(EquityError::BadFormat(
                "inconsistent header or wrong file size",
            ));
        }
        let values: Vec<f32> = bytes[HEADER_LEN..]
            .chunks_exact(4)
            .map(|chunk| f32::from_le_bytes(chunk.try_into().expect("4 bytes")))
            .collect();
        let (push, call) = values.split_at(count * N);
        Ok(PushFoldTable::from_raw(
            ante,
            first_stack,
            step,
            count,
            push.to_vec(),
            call.to_vec(),
        ))
    }

    pub fn save(&self, path: &std::path::Path) -> Result<(), EquityError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, self.to_bytes())?;
        Ok(())
    }

    pub fn load(path: &std::path::Path) -> Result<PushFoldTable, EquityError> {
        PushFoldTable::from_bytes(&std::fs::read(path)?)
    }

    /// One row per (stack, hand class), for pandas or SQL.
    pub fn to_csv(&self) -> String {
        let mut out = String::from("stack_bb,hand,push_prob,call_prob\n");
        for k in 0..self.count {
            for class in HandClass::all() {
                out.push_str(&format!(
                    "{:.2},{},{:.6},{:.6}\n",
                    self.stack_at(k),
                    class,
                    self.push[k * N + class.index()],
                    self.call[k * N + class.index()]
                ));
            }
        }
        out
    }
}

/// Solves every stack depth `first + step * k` (k = 0..count) in parallel
/// and returns the table together with the worst exploitability found.
pub fn build_table(
    solver: &PushFoldSolver,
    ante: f64,
    first: f64,
    step: f64,
    count: usize,
    iterations: usize,
) -> (PushFoldTable, f64) {
    let solutions: Vec<PushFoldSolution> = (0..count)
        .into_par_iter()
        .map(|k| solver.solve(first + step * k as f64, ante, iterations))
        .collect();
    let worst = solutions
        .iter()
        .map(|s| s.exploitability)
        .fold(0.0, f64::max);
    let push: Vec<f32> = solutions
        .iter()
        .flat_map(|s| s.push.iter().map(|&v| v as f32))
        .collect();
    let call: Vec<f32> = solutions
        .iter()
        .flat_map(|s| s.call.iter().map(|&v| v as f32))
        .collect();
    (
        PushFoldTable::from_raw(ante, first, step, count, push, call),
        worst,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::LazyLock;

    fn class(name: &str) -> HandClass {
        HandClass::from_name(name).unwrap()
    }

    /// Made-up but well-formed equities: complementary (a vs b + b vs a = 1),
    /// 0.5 against itself, and stronger-looking hands win more often.
    fn synthetic_solver() -> PushFoldSolver {
        let mut strength = [0.0f64; N];
        for (i, s) in strength.iter_mut().enumerate() {
            let (row, col) = (i / 13, i % 13);
            *s = if row == col {
                6.0 + row as f64 * 1.2
            } else if row > col {
                row as f64 + 0.4 * col as f64 + 1.5
            } else {
                col as f64 + 0.4 * row as f64
            };
        }
        let mut equity = vec![0.5; N * N];
        for i in 0..N {
            for j in 0..N {
                if i != j {
                    equity[i * N + j] = 0.5 + 0.38 * ((strength[i] - strength[j]) / 7.0).tanh();
                }
            }
        }
        PushFoldSolver::from_parts(class_pair_probabilities(), equity)
    }

    static SOLVER: LazyLock<PushFoldSolver> = LazyLock::new(synthetic_solver);
    /// 10 big blinds, no ante: shared by several tests so we solve it only once.
    static BASE: LazyLock<PushFoldSolution> = LazyLock::new(|| SOLVER.solve(10.0, 0.0, 500));

    #[test]
    fn deal_probabilities_are_a_symmetric_distribution() {
        let probs = class_pair_probabilities();
        assert!((probs.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        let total = 1_624_350.0; // 1326 * 1225 ordered non-overlapping hand pairs
        for i in 0..N {
            for j in 0..N {
                assert!((probs[i * N + j] - probs[j * N + i]).abs() < 1e-15);
            }
        }
        let at = |a: &str, b: &str| probs[class(a).index() * N + class(b).index()];
        // Aces against aces: 6 ordered pairs of disjoint ace pairs (3 each way).
        assert!((at("AA", "AA") - 6.0 / total).abs() < 1e-15);
        // Aces against kings never share a card: 6 * 6.
        assert!((at("AA", "KK") - 36.0 / total).abs() < 1e-15);
        // Suited AK against suited AK needs different suits: 4 * 3.
        assert!((at("AKs", "AKs") - 12.0 / total).abs() < 1e-15);
    }

    #[test]
    fn solution_is_an_equilibrium() {
        let s = &*BASE;
        assert!(
            s.exploitability < 1e-3,
            "exploitability {}",
            s.exploitability
        );

        // Pure strategies are very exploitable.
        let fold_all = vec![0.0; N];
        let call_all = vec![1.0; N];
        assert!(SOLVER.exploitability(10.0, 0.0, &fold_all, &call_all) > 0.5);

        // At an equilibrium each player's best response earns exactly the game value.
        let (br_sb, br_bb) = SOLVER.best_response_values(10.0, 0.0, &s.push, &s.call);
        assert!((br_sb - s.value).abs() < 1e-3, "{br_sb} vs {}", s.value);
        assert!((br_bb + s.value).abs() < 1e-3, "{br_bb} vs {}", -s.value);
    }

    #[test]
    fn breaking_the_solution_raises_exploitability() {
        let s = &*BASE;
        let mut push = s.push.clone();
        push[class("AA").index()] = 0.0; // folding aces is a mistake
        assert!(SOLVER.exploitability(10.0, 0.0, &push, &s.call) > s.exploitability + 1e-3);

        let mut call = s.call.clone();
        call[class("32o").index()] = 1.0; // calling with the worst hand is a mistake
        assert!(SOLVER.exploitability(10.0, 0.0, &s.push, &call) > s.exploitability + 1e-3);
    }

    #[test]
    fn ranges_narrow_as_stacks_grow() {
        let short = SOLVER.solve(4.0, 0.0, 500);
        let deep = SOLVER.solve(20.0, 0.0, 500);
        let (short_push, short_call) = SOLVER.frequencies(&short.push, &short.call);
        let (deep_push, deep_call) = SOLVER.frequencies(&deep.push, &deep.call);
        assert!(short_push > deep_push, "{short_push} vs {deep_push}");
        assert!(short_call > deep_call, "{short_call} vs {deep_call}");
    }

    #[test]
    fn antes_widen_both_ranges() {
        let with_ante = SOLVER.solve(10.0, 0.1, 500);
        let (push_a, call_a) = SOLVER.frequencies(&with_ante.push, &with_ante.call);
        let (push_0, call_0) = SOLVER.frequencies(&BASE.push, &BASE.call);
        assert!(push_a > push_0, "{push_a} vs {push_0}");
        assert!(call_a > call_0, "{call_a} vs {call_0}");
    }

    #[test]
    fn table_interpolates_thresholds_and_round_trips() {
        // Three depths (2, 3, 4) for one class: pushed 100%, 60%, 20% of the time.
        let mut push = vec![0.0f32; 3 * N];
        let mut call = vec![0.0f32; 3 * N];
        let aa = class("AA").index();
        for (k, (p, c)) in [(1.0, 1.0), (0.6, 0.5), (0.2, 0.0)].into_iter().enumerate() {
            push[k * N + aa] = p;
            call[k * N + aa] = c;
        }
        let table = PushFoldTable::from_raw(0.0, 2.0, 1.0, 3, push, call);

        assert_eq!(table.stack_count(), 3);
        assert_eq!(table.stack_at(2), 4.0);
        // Exactly on the grid and halfway between two grid points.
        assert!((table.push_probability(3.0, class("AA")) - 0.6).abs() < 1e-6);
        assert!((table.push_probability(2.5, class("AA")) - 0.8).abs() < 1e-6);
        // Outside the grid the nearest end is used.
        assert!((table.push_probability(1.0, class("AA")) - 1.0).abs() < 1e-6);
        assert!((table.push_probability(9.0, class("AA")) - 0.2).abs() < 1e-6);
        // Thresholds: the largest grid depth where the probability is at least 0.5.
        assert_eq!(table.push_threshold(class("AA")), Some(3.0));
        assert_eq!(table.call_threshold(class("AA")), Some(3.0));
        assert_eq!(table.push_threshold(class("72o")), None);

        // File format round trip and validation.
        let bytes = table.to_bytes();
        assert_eq!(PushFoldTable::from_bytes(&bytes).unwrap(), table);
        assert!(PushFoldTable::from_bytes(&bytes[..50]).is_err());
        let mut bad = bytes.clone();
        bad[0] = b'X';
        assert!(PushFoldTable::from_bytes(&bad).is_err());

        // CSV: a header plus one row per (depth, class).
        assert_eq!(table.to_csv().lines().count(), 1 + 3 * N);
    }

    #[test]
    fn build_table_solves_every_depth() {
        let (table, worst) = build_table(&SOLVER, 0.0, 3.0, 2.0, 3, 300);
        assert_eq!(table.stack_count(), 3);
        assert!(worst < 5e-3, "worst exploitability {worst}");
        // The table agrees with solving a single depth directly.
        let direct = SOLVER.solve(5.0, 0.0, 300);
        for c in HandClass::all() {
            assert!((table.push_probability(5.0, c) - direct.push[c.index()]).abs() < 1e-5);
            assert!((table.call_probability(5.0, c) - direct.call[c.index()]).abs() < 1e-5);
        }
    }

    /// Validation against the real equity table and published charts
    /// (HoldemResources heads-up thresholds, as quoted by pokerology.com).
    /// Run after building data/equity169.bin:
    ///   cargo test --release -p poker-solver published -- --ignored --nocapture
    #[test]
    #[ignore = "needs data/equity169.bin; run in release mode"]
    fn published_anchors() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/equity169.bin");
        let equity = EquityTable::load(&path).expect("build the equity table first");
        let solver = PushFoldSolver::new(&equity).unwrap();

        for (ante, published_threshold) in [(0.0, 15.8), (0.1, 18.1)] {
            let (table, worst) = build_table(&solver, ante, 1.0, 0.1, 191, 4000);
            assert!(worst < 1e-4, "ante {ante}: worst exploitability {worst}");
            let threshold = table
                .call_threshold(class("A2o"))
                .expect("A2o calls at some depth");
            println!(
                "ante {ante}: A2o call threshold {threshold:.1} bb (published {published_threshold})"
            );
            assert!(
                (threshold - published_threshold).abs() <= 0.3,
                "ante {ante}: A2o call threshold {threshold} vs published {published_threshold}"
            );
            if ante == 0.0 {
                // At 6 bb the small blind shoves T3s and the big blind still folds Q2o.
                assert!(table.push_probability(6.0, class("T3s")) >= 0.5);
                assert!(table.call_probability(6.0, class("Q2o")) <= 0.5);
            }
        }
    }
}
