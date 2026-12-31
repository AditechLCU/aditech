//! Readable text inside a binary (often software numbers, part numbers and dates).

/// A run of printable ASCII.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub offset: usize,
    pub text: String,
}

/// Printable ASCII runs of at least `min` characters, up to `limit` results.
pub fn ascii(data: &[u8], min: usize, limit: usize) -> Vec<Found> {
    let mut out = vec![];
    let mut start = None;
    for (i, &b) in data.iter().chain(std::iter::once(&0)).enumerate() {
        let printable = (0x20..0x7F).contains(&b);
        match (printable, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                if i - s >= min {
                    out.push(Found { offset: s, text: String::from_utf8_lossy(&data[s..i]).into_owned() });
                    if out.len() >= limit {
                        return out;
                    }
                }
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// Runs that look like identifiers: letters and digits mixed, few spaces, not filler like "UUUUUU".
pub fn identifiers(data: &[u8], limit: usize) -> Vec<Found> {
    ascii(data, 6, limit * 20)
        .into_iter()
        .filter(|f| {
            let t = f.text.trim();
            let digits = t.chars().filter(|c| c.is_ascii_digit()).count();
            let distinct = {
                let mut v: Vec<char> = t.chars().collect();
                v.sort();
                v.dedup();
                v.len()
            };
            t.len() >= 6 && t.len() <= 64 && digits >= 3 && distinct >= 4 && t.chars().filter(|c| *c == ' ').count() <= t.len() / 3
        })
        .take(limit)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_text() {
        let mut d = vec![0u8; 10];
        d.extend_from_slice(b"0261S06123");
        d.push(0);
        d.extend_from_slice(b"UUUUUUUUUU");
        d.push(0xFF);
        d.extend_from_slice(b"89663-0K010");
        let a = ascii(&d, 6, 100);
        assert_eq!(a.len(), 3);
        let ids = identifiers(&d, 10);
        assert_eq!(ids.iter().map(|f| f.text.as_str()).collect::<Vec<_>>(), ["0261S06123", "89663-0K010"]);
        assert_eq!(ids[0].offset, 10);
    }
}
