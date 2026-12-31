//! Datalogs (CSV files recorded by logging tools) and dyno runs.
//!
//! Every value here comes from an imported file. Nothing is simulated.

pub mod csv;
pub mod dyno;

/// One recorded quantity, e.g. "RPM" or "Coolant Temp (C)".
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub name: String,
    /// NaN where the row had no number
    pub values: Vec<f64>,
}

/// A whole log file.
#[derive(Clone, Debug, PartialEq)]
pub struct Log {
    pub name: String,
    /// seconds from the first row (row number when the file has no time column)
    pub time: Vec<f64>,
    /// the time column's name, or None when time is the row number
    pub time_column: Option<String>,
    pub channels: Vec<Channel>,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Stats {
    pub min: f64,
    pub max: f64,
    pub mean: f64,
    pub count: usize,
}

impl Channel {
    pub fn stats(&self) -> Stats {
        let v: Vec<f64> = self.values.iter().copied().filter(|x| x.is_finite()).collect();
        if v.is_empty() {
            return Stats::default();
        }
        let min = v.iter().copied().fold(f64::INFINITY, f64::min);
        let max = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        Stats { min, max, mean: v.iter().sum::<f64>() / v.len() as f64, count: v.len() }
    }
}

impl Log {
    pub fn channel(&self, name: &str) -> Option<&Channel> {
        self.channels.iter().find(|c| c.name == name)
    }

    pub fn duration(&self) -> f64 {
        match (self.time.first(), self.time.last()) {
            (Some(a), Some(b)) => b - a,
            _ => 0.0,
        }
    }

    /// Seconds a channel spent above `limit`.
    pub fn time_above(&self, ch: &Channel, limit: f64) -> f64 {
        let mut t = 0.0;
        for i in 1..ch.values.len().min(self.time.len()) {
            if ch.values[i - 1] > limit {
                t += (self.time[i] - self.time[i - 1]).max(0.0);
            }
        }
        t
    }
}

/// Pearson correlation of two equally long series (pairs with NaN are skipped).
pub fn correlation(a: &[f64], b: &[f64]) -> Option<f64> {
    let pairs: Vec<(f64, f64)> = a.iter().zip(b).map(|(x, y)| (*x, *y)).filter(|(x, y)| x.is_finite() && y.is_finite()).collect();
    if pairs.len() < 3 {
        return None;
    }
    let n = pairs.len() as f64;
    let (mx, my) = (pairs.iter().map(|p| p.0).sum::<f64>() / n, pairs.iter().map(|p| p.1).sum::<f64>() / n);
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (x, y) in &pairs {
        sxy += (x - mx) * (y - my);
        sxx += (x - mx).powi(2);
        syy += (y - my).powi(2);
    }
    (sxx > 0.0 && syy > 0.0).then(|| sxy / (sxx * syy).sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_and_correlation() {
        let c = Channel { name: "a".into(), values: vec![1.0, f64::NAN, 3.0, 5.0] };
        let s = c.stats();
        assert_eq!((s.min, s.max, s.mean, s.count), (1.0, 5.0, 3.0, 3));
        assert!((correlation(&[1.0, 2.0, 3.0, 4.0], &[2.0, 4.0, 6.0, 8.0]).unwrap() - 1.0).abs() < 1e-12);
        assert!((correlation(&[1.0, 2.0, 3.0], &[3.0, 2.0, 1.0]).unwrap() + 1.0).abs() < 1e-12);
        assert!(correlation(&[1.0, 1.0, 1.0], &[1.0, 2.0, 3.0]).is_none());
        let log = Log { name: "x".into(), time: vec![0.0, 1.0, 2.0, 3.0], time_column: None, channels: vec![] };
        assert_eq!(log.time_above(&c, 2.0), 1.0 + 0.0);
        assert_eq!(log.duration(), 3.0);
    }
}
