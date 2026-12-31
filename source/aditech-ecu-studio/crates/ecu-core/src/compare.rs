//! Byte-by-byte comparison of two images.

/// A run of bytes that differ (offsets into the flat data).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Diff {
    pub start: usize,
    pub len: usize,
}

/// Summary of a comparison.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub ranges: Vec<Diff>,
    pub bytes_changed: usize,
    /// lengths differ: bytes present in only one file
    pub size_a: usize,
    pub size_b: usize,
}

/// Compares `a` and `b`. Runs closer than `join` bytes apart are reported as one range.
pub fn diff(a: &[u8], b: &[u8], join: usize) -> Report {
    let n = a.len().min(b.len());
    let mut ranges: Vec<Diff> = vec![];
    let mut changed = 0;
    let mut i = 0;
    while i < n {
        if a[i] == b[i] {
            i += 1;
            continue;
        }
        let start = i;
        while i < n && a[i] != b[i] {
            i += 1;
        }
        changed += i - start;
        match ranges.last_mut() {
            Some(r) if start - (r.start + r.len) <= join => r.len = i - r.start,
            _ => ranges.push(Diff { start, len: i - start }),
        }
    }
    let longer = a.len().max(b.len());
    if longer > n {
        changed += longer - n;
        ranges.push(Diff { start: n, len: longer - n });
    }
    Report { ranges, bytes_changed: changed, size_a: a.len(), size_b: b.len() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        let a = [0u8; 20];
        let mut b = a;
        b[2] = 1;
        b[3] = 1;
        b[6] = 1;
        b[15] = 1;
        let r = diff(&a, &b, 0);
        assert_eq!(r.ranges, vec![Diff { start: 2, len: 2 }, Diff { start: 6, len: 1 }, Diff { start: 15, len: 1 }]);
        assert_eq!(r.bytes_changed, 4);
        let r = diff(&a, &b, 4);
        assert_eq!(r.ranges, vec![Diff { start: 2, len: 5 }, Diff { start: 15, len: 1 }]);
        let r = diff(&a, &a[..18], 0);
        assert_eq!(r.ranges, vec![Diff { start: 18, len: 2 }]);
        assert!(diff(&a, &a, 0).ranges.is_empty());
    }
}
