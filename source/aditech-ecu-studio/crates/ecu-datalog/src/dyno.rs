//! Dyno curves: power and torque against RPM, and before/after comparison.
//!
//! Power from torque: P[kW] = T[N·m] × rpm / 9549.297. 1 kW = 1.35962 PS = 1.34102 hp.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerUnit {
    Kw,
    Ps,
    Hp,
}

impl PowerUnit {
    pub fn from_kw(self, kw: f64) -> f64 {
        match self {
            PowerUnit::Kw => kw,
            PowerUnit::Ps => kw * 1.359_621_6,
            PowerUnit::Hp => kw * 1.341_022,
        }
    }

    pub fn to_kw(self, v: f64) -> f64 {
        v / self.from_kw(1.0)
    }

    pub fn name(self) -> &'static str {
        match self {
            PowerUnit::Kw => "kW",
            PowerUnit::Ps => "PS",
            PowerUnit::Hp => "hp",
        }
    }
}

pub fn kw_from_torque(nm: f64, rpm: f64) -> f64 {
    nm * rpm / 9549.296_6
}

pub fn torque_from_kw(kw: f64, rpm: f64) -> f64 {
    if rpm <= 0.0 {
        f64::NAN
    } else {
        kw * 9549.296_6 / rpm
    }
}

/// One run, sorted by RPM. Values the file did not have are computed from the other.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub name: String,
    pub rpm: Vec<f64>,
    pub kw: Vec<f64>,
    pub nm: Vec<f64>,
    /// which curve was computed instead of measured: "power" / "torque" / ""
    pub computed: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
    pub value: f64,
    pub rpm: f64,
}

impl Run {
    /// From RPM plus torque and/or power (power in `unit`).
    pub fn new(name: &str, rpm: &[f64], torque_nm: Option<&[f64]>, power: Option<(&[f64], PowerUnit)>) -> Option<Run> {
        let mut rows: Vec<(f64, f64, f64)> = vec![];
        for i in 0..rpm.len() {
            let r = rpm[i];
            let t = torque_nm.and_then(|t| t.get(i)).copied();
            let p = power.and_then(|(p, u)| p.get(i).map(|v| u.to_kw(*v)));
            let (kw, nm) = match (p, t) {
                (Some(p), Some(t)) => (p, t),
                (Some(p), None) => (p, torque_from_kw(p, r)),
                (None, Some(t)) => (kw_from_torque(t, r), t),
                (None, None) => return None,
            };
            if r.is_finite() && r > 0.0 && kw.is_finite() && nm.is_finite() {
                rows.push((r, kw, nm));
            }
        }
        if rows.len() < 2 {
            return None;
        }
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        Some(Run {
            name: name.to_string(),
            rpm: rows.iter().map(|r| r.0).collect(),
            kw: rows.iter().map(|r| r.1).collect(),
            nm: rows.iter().map(|r| r.2).collect(),
            computed: match (torque_nm.is_some(), power.is_some()) {
                (true, false) => "power",
                (false, true) => "torque",
                _ => "",
            },
        })
    }

    fn peak(v: &[f64], rpm: &[f64]) -> Peak {
        let i = (0..v.len()).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap_or(0);
        Peak { value: v[i], rpm: rpm[i] }
    }

    pub fn peak_kw(&self) -> Peak {
        Self::peak(&self.kw, &self.rpm)
    }

    pub fn peak_nm(&self) -> Peak {
        Self::peak(&self.nm, &self.rpm)
    }

    /// Value at `rpm` by straight-line interpolation (None outside the run).
    pub fn at(&self, rpm: f64, v: &[f64]) -> Option<f64> {
        let i = self.rpm.iter().position(|r| *r >= rpm)?;
        if self.rpm[i] == rpm {
            return Some(v[i]);
        }
        if i == 0 {
            return None;
        }
        let (r0, r1) = (self.rpm[i - 1], self.rpm[i]);
        Some(v[i - 1] + (v[i] - v[i - 1]) * (rpm - r0) / (r1 - r0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_torque() {
        assert!((kw_from_torque(300.0, 3000.0) - 94.247_78).abs() < 1e-3);
        assert!((PowerUnit::Ps.from_kw(100.0) - 135.962).abs() < 1e-3);
        assert!((PowerUnit::Hp.to_kw(134.1022) - 100.0).abs() < 1e-3);
        let r = Run::new("before", &[3000.0, 1000.0, 2000.0], Some(&[300.0, 200.0, 250.0]), None).unwrap();
        assert_eq!(r.rpm, vec![1000.0, 2000.0, 3000.0]);
        assert_eq!(r.computed, "power");
        assert_eq!(r.peak_nm(), Peak { value: 300.0, rpm: 3000.0 });
        assert!((r.peak_kw().value - 94.2478).abs() < 1e-3);
        assert_eq!(r.at(1500.0, &r.nm), Some(225.0));
        assert_eq!(r.at(500.0, &r.nm), None);
        let p = Run::new("p", &[1000.0, 2000.0], None, Some((&[10.0, 30.0], PowerUnit::Kw))).unwrap();
        assert!((p.nm[1] - 143.239).abs() < 1e-3);
        assert!(Run::new("x", &[1000.0], Some(&[1.0]), None).is_none());
    }
}
