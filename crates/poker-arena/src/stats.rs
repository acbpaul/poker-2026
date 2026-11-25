//! Small statistics helpers.

/// The z value for a 95% confidence interval.
pub const Z_95: f64 = 1.96;

/// Wilson score interval for a win rate: `wins` out of `games`.
///
/// Why Wilson instead of the usual "mean +- 1.96 standard errors"? Win rates
/// near 0% or 100% (common between very different bots) make the usual formula
/// collapse to a zero-width interval. Wilson stays honest there.
/// We treat games as independent, which is slightly conservative for duplicate
/// pairs (the two games of a pair are negatively correlated).
pub fn wilson_interval(wins: f64, games: u64, z: f64) -> (f64, f64) {
    let n = games as f64;
    let p = wins / n;
    let z2 = z * z;
    let denominator = 1.0 + z2 / n;
    let center = (p + z2 / (2.0 * n)) / denominator;
    let half_width = z * (p * (1.0 - p) / n + z2 / (4.0 * n * n)).sqrt() / denominator;
    (
        (center - half_width).max(0.0),
        (center + half_width).min(1.0),
    )
}

/// Mean and variance of a stream of numbers in one pass (Welford's algorithm),
/// which stays accurate where "sum of squares" tricks lose precision.
#[derive(Clone, Copy, Debug, Default)]
pub struct RunningStats {
    count: u64,
    mean: f64,
    /// Sum of squared distances from the running mean.
    m2: f64,
}

impl RunningStats {
    pub fn new() -> RunningStats {
        RunningStats::default()
    }

    pub fn push(&mut self, x: f64) {
        self.count += 1;
        let delta = x - self.mean;
        self.mean += delta / self.count as f64;
        self.m2 += delta * (x - self.mean);
    }

    pub fn count(&self) -> u64 {
        self.count
    }

    pub fn mean(&self) -> f64 {
        self.mean
    }

    /// Sample variance (0 with fewer than two values).
    pub fn variance(&self) -> f64 {
        if self.count < 2 {
            0.0
        } else {
            self.m2 / (self.count - 1) as f64
        }
    }

    /// Standard error of the mean.
    pub fn std_error(&self) -> f64 {
        if self.count < 2 {
            0.0
        } else {
            (self.variance() / self.count as f64).sqrt()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-5
    }

    /// Reference values computed independently in Python.
    #[test]
    fn wilson_matches_reference() {
        let cases = [
            (50.0, 100, 0.403830, 0.596170),
            (0.0, 10, 0.0, 0.277540),
            (7.0, 10, 0.396773, 0.892211),
            (10.0, 10, 0.722460, 1.0),
            (130.0, 400, 0.280952, 0.372377),
        ];
        for (wins, games, low, high) in cases {
            let (lo, hi) = wilson_interval(wins, games, Z_95);
            assert!(close(lo, low), "low for {wins}/{games}: {lo} vs {low}");
            assert!(close(hi, high), "high for {wins}/{games}: {hi} vs {high}");
        }
    }

    #[test]
    fn running_stats_matches_reference() {
        let mut stats = RunningStats::new();
        for x in [1.0, 2.0, 3.0, 4.0] {
            stats.push(x);
        }
        assert_eq!(stats.count(), 4);
        assert!(close(stats.mean(), 2.5));
        assert!(close(stats.variance(), 1.666_666_7));
        assert!(close(stats.std_error(), 0.645_497_2));
    }

    #[test]
    fn running_stats_edge_cases() {
        let mut stats = RunningStats::new();
        assert_eq!((stats.mean(), stats.std_error()), (0.0, 0.0));
        stats.push(5.0);
        assert_eq!(stats.std_error(), 0.0); // one value: no spread estimate
        stats.push(5.0);
        stats.push(5.0);
        assert!(close(stats.mean(), 5.0));
        assert!(close(stats.std_error(), 0.0));
    }
}
