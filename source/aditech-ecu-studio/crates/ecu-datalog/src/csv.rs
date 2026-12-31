//! CSV/TSV import that copes with the files real logging tools write: ; or , or tab,
//! decimal commas, units in the header, a few lines of notes before the header, quotes.

use crate::{Channel, Log};

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum Error {
    #[error("no table with numbers was found in the file")]
    NoData,
}

fn split(line: &str, sep: char) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => out.push(std::mem::take(&mut cur).trim().to_string()),
            c => cur.push(c),
        }
    }
    out.push(cur.trim().to_string());
    out
}

fn number(s: &str, decimal_comma: bool) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let owned;
    let s = if decimal_comma {
        owned = s.replace(',', ".");
        owned.as_str()
    } else {
        s
    };
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Time column → seconds, from its name ("Time (ms)", "timestamp", "sec" …).
fn time_scale(name: &str) -> Option<f64> {
    let n = name.to_lowercase();
    let is_time = ["time", "zeit", "timestamp", "sec", "seconds", "เวลา", "t(s)", "t [s]"].iter().any(|k| n == *k || n.starts_with(k) || n.contains("time"));
    if !is_time {
        return None;
    }
    Some(if n.contains("ms") || n.contains("millis") {
        0.001
    } else if n.contains("us") && !n.contains("bus") {
        0.000_001
    } else {
        1.0
    })
}

/// Parses a log. `name` is shown to the user (usually the file name).
pub fn parse(text: &str, name: &str) -> Result<Log, Error> {
    let text = text.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.len() < 2 {
        return Err(Error::NoData);
    }
    // separator: the one that splits the most of the first lines consistently
    let sample = &lines[..lines.len().min(30)];
    let sep = ['\t', ';', ',', '|']
        .into_iter()
        .max_by_key(|s| {
            // the most common number of fields (quote-aware) and how many lines have it
            let counts: Vec<usize> = sample.iter().map(|l| split(l, *s).len() - 1).filter(|c| *c > 0).collect();
            let mut best = (0usize, 0usize);
            for c in &counts {
                let freq = counts.iter().filter(|x| *x == c).count();
                if (freq, *c) > best {
                    best = (freq, *c);
                }
            }
            best.0 * 1000 + best.1
        })
        .unwrap();
    let decimal_comma = sep != ',';
    // header = last line before the first line that is mostly numbers
    let rows: Vec<Vec<String>> = lines.iter().map(|l| split(l, sep)).collect();
    let numeric = |r: &Vec<String>| r.len() >= 2 && r.iter().filter(|c| number(c, decimal_comma).is_some()).count() * 2 > r.len();
    let first_data = rows.iter().position(numeric).ok_or(Error::NoData)?;
    let width = rows[first_data].len();
    let header: Vec<String> = if first_data > 0 && rows[first_data - 1].len() == width {
        rows[first_data - 1].clone()
    } else {
        (1..=width).map(|i| format!("Column {i}")).collect()
    };
    let data: Vec<&Vec<String>> = rows[first_data..].iter().filter(|r| r.len() == width).collect();
    let mut cols: Vec<Vec<f64>> = vec![Vec::with_capacity(data.len()); width];
    for r in &data {
        for (i, c) in r.iter().enumerate() {
            cols[i].push(number(c, decimal_comma).unwrap_or(f64::NAN));
        }
    }
    let time_idx = header.iter().position(|h| time_scale(h).is_some() && cols[header.iter().position(|x| x == h).unwrap()].iter().any(|v| v.is_finite()));
    let (time, time_column) = match time_idx {
        Some(i) => {
            let scale = time_scale(&header[i]).unwrap();
            let t0 = cols[i].iter().copied().find(|v| v.is_finite()).unwrap_or(0.0);
            (cols[i].iter().map(|v| (v - t0) * scale).collect(), Some(header[i].clone()))
        }
        None => ((0..data.len()).map(|i| i as f64).collect(), None),
    };
    let channels = header
        .iter()
        .enumerate()
        .filter(|(i, _)| Some(*i) != time_idx)
        .filter(|(i, _)| cols[*i].iter().any(|v| v.is_finite()))
        .map(|(i, h)| Channel { name: if h.is_empty() { format!("Column {}", i + 1) } else { h.clone() }, values: cols[i].clone() })
        .collect::<Vec<_>>();
    if channels.is_empty() {
        return Err(Error::NoData);
    }
    Ok(Log { name: name.to_string(), time, time_column, channels })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comma_file() {
        let f = "Time (s),RPM,Coolant Temp (C),Note\n0.0,800,85.5,idle\n0.5,1200,86,\n1.0,2500,86.5,go\n";
        let l = parse(f, "a.csv").unwrap();
        assert_eq!(l.time, vec![0.0, 0.5, 1.0]);
        assert_eq!(l.time_column.as_deref(), Some("Time (s)"));
        assert_eq!(l.channels.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["RPM", "Coolant Temp (C)"]);
        assert_eq!(l.channel("RPM").unwrap().values, vec![800.0, 1200.0, 2500.0]);
    }

    #[test]
    fn semicolon_decimal_comma_notes_ms() {
        let f = "Logger v2\nVehicle: test\n\"Time (ms)\";\"Boost; bar\";Lambda\n1000;0,5;1,02\n1100;0,75;0,98\n1200;;0,95\n";
        let l = parse(f, "b.csv").unwrap();
        assert_eq!(l.time, vec![0.0, 0.1, 0.2]);
        let b = l.channel("Boost; bar").unwrap();
        assert_eq!(b.values[1], 0.75);
        assert!(b.values[2].is_nan());
    }

    #[test]
    fn no_header_no_time() {
        let l = parse("1\t2\n3\t4\n", "c.tsv").unwrap();
        assert_eq!(l.time, vec![0.0, 1.0]);
        assert_eq!(l.channels[1].name, "Column 2");
        assert_eq!(parse("hello\nworld\n", "x"), Err(Error::NoData));
    }
}
