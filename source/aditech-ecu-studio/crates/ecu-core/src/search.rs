//! Searching for byte patterns and text.

/// One byte of a pattern; `None` matches any byte (`??`).
pub type Pattern = Vec<Option<u8>>;

/// Parses "DE AD ?? EF" or "dead??ef". Returns None when it is not valid hex.
pub fn parse_hex(s: &str) -> Option<Pattern> {
    let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if clean.is_empty() || clean.len() % 2 != 0 {
        return None;
    }
    (0..clean.len())
        .step_by(2)
        .map(|i| {
            let p = &clean[i..i + 2];
            if p == "??" {
                Some(None)
            } else {
                u8::from_str_radix(p, 16).ok().map(Some)
            }
        })
        .collect()
}

/// Text as a pattern (exact bytes).
pub fn text(s: &str) -> Pattern {
    s.bytes().map(Some).collect()
}

/// All offsets where `p` matches, up to `limit` results.
pub fn find_all(data: &[u8], p: &Pattern, limit: usize) -> Vec<usize> {
    let mut out = vec![];
    if p.is_empty() || p.len() > data.len() {
        return out;
    }
    // fast path on the first fixed byte
    let anchor = p.iter().position(|b| b.is_some());
    'outer: for i in 0..=data.len() - p.len() {
        if let Some(a) = anchor {
            if Some(data[i + a]) != p[a] {
                continue;
            }
        }
        for (j, b) in p.iter().enumerate() {
            if let Some(b) = b {
                if data[i + j] != *b {
                    continue 'outer;
                }
            }
        }
        out.push(i);
        if out.len() >= limit {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        let d = b"xxDEADxxDExD";
        assert_eq!(parse_hex("44 45 ?? 44"), Some(vec![Some(0x44), Some(0x45), None, Some(0x44)]));
        assert_eq!(find_all(d, &parse_hex("4445??44").unwrap(), 10), vec![2, 8]);
        assert_eq!(find_all(d, &text("DE"), 1), vec![2]);
        assert!(parse_hex("4G").is_none());
        assert!(parse_hex("444").is_none());
    }
}
