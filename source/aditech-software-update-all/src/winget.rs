//! Reading `winget upgrade` output.
//!
//! winget only prints a text table (no JSON for upgrades), so we parse it carefully:
//! column positions come from the header line above the "-----" line, measured in
//! display width (wide/combining characters handled), and the right-hand columns
//! (version, available, source) are checked so a long name can't shift them.

use unicode_width::UnicodeWidthChar;

#[derive(Clone, Debug, PartialEq)]
pub struct Upgrade {
    pub name: String,
    pub id: String,
    pub version: String,
    pub available: String,
    pub source: String,
    /// listed in winget's second table: only upgrades when asked by id explicitly
    pub explicit: bool,
}

/// Keep only what's after the last carriage return (winget draws spinners with \r).
fn clean_line(l: &str) -> String {
    let l = l.rsplit('\r').next().unwrap_or(l);
    // strip ANSI escapes, just in case
    let mut out = String::new();
    let mut chars = l.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for d in chars.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// Byte index at a display column.
fn byte_at_col(s: &str, col: usize) -> usize {
    let mut w = 0;
    for (i, c) in s.char_indices() {
        if w >= col {
            return i;
        }
        w += c.width().unwrap_or(0);
    }
    s.len()
}

fn col_slice(s: &str, from: usize, to: Option<usize>) -> String {
    let a = byte_at_col(s, from);
    let b = to.map(|t| byte_at_col(s, t)).unwrap_or(s.len());
    if a >= b {
        return String::new();
    }
    s[a..b].trim().to_string()
}

/// Display columns where each header word starts.
fn header_starts(h: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut col = 0;
    let mut prev_space = true;
    for c in h.chars() {
        let space = c == ' ';
        if !space && prev_space {
            starts.push(col);
        }
        prev_space = space;
        col += c.width().unwrap_or(0);
    }
    starts
}

pub fn parse_upgrades(text: &str) -> Vec<Upgrade> {
    let lines: Vec<String> = text.lines().map(clean_line).collect();
    let mut out = Vec::new();
    let mut table = 0;
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i].trim_end();
        let is_rule = l.len() >= 10 && l.chars().all(|c| c == '-');
        if is_rule && i > 0 {
            let header = lines[i - 1].trim_end().to_string();
            let starts = header_starts(&header);
            table += 1;
            i += 1;
            if starts.len() < 4 {
                continue;
            }
            // Name, Id, Version, Available, Source (Source may be missing)
            while i < lines.len() {
                let row = lines[i].trim_end();
                if row.trim().is_empty() {
                    break;
                }
                let c = |k: usize| col_slice(row, starts[k], starts.get(k + 1).cloned());
                let name = c(0);
                let mut id = c(1);
                let mut version = c(2);
                let mut available = c(3);
                let mut source = if starts.len() > 4 { c(4) } else { String::new() };
                // A row whose name is wider than its column shifts everything right;
                // fall back to splitting the right side on whitespace.
                if id.contains(' ') || available.is_empty() || (starts.len() > 4 && source.is_empty()) {
                    let toks: Vec<&str> = row.split_whitespace().collect();
                    if toks.len() >= 4 {
                        let n = toks.len();
                        let has_src = starts.len() > 4;
                        let (src_i, avail_i) = if has_src { (n - 1, n - 2) } else { (n, n - 1) };
                        source = if has_src { toks[src_i].to_string() } else { String::new() };
                        available = toks[avail_i].to_string();
                        // version may be "< 1.2" (two tokens) or "Unknown"
                        let mut vi = avail_i - 1;
                        version = toks[vi].to_string();
                        if vi >= 1 && (toks[vi - 1] == "<" || toks[vi - 1] == ">") {
                            vi -= 1;
                            version = format!("{} {}", toks[vi], toks[vi + 1]);
                        }
                        if vi >= 1 {
                            id = toks[vi - 1].to_string();
                        }
                    }
                }
                if !id.is_empty() && !id.contains(' ') && !available.is_empty() {
                    out.push(Upgrade { name, id, version, available, source, explicit: table > 1 });
                }
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    out
}

/// Ids from `winget export` JSON, used to complete ids winget cut short with "…".
pub fn export_ids(json: &str) -> Vec<String> {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let mut out = Vec::new();
    if let Some(sources) = v.get("Sources").and_then(|s| s.as_array()) {
        for s in sources {
            if let Some(pk) = s.get("Packages").and_then(|p| p.as_array()) {
                for p in pk {
                    if let Some(id) = p.get("PackageIdentifier").and_then(|x| x.as_str()) {
                        out.push(id.to_string());
                    }
                }
            }
        }
    }
    out
}

/// Replace truncated ids ("Microsoft.VisualStudioCode.Insi…") with the full one when unambiguous.
pub fn complete_ids(ups: &mut [Upgrade], known: &[String]) {
    for u in ups.iter_mut() {
        if let Some(prefix) = u.id.strip_suffix('…') {
            let m: Vec<&String> = known.iter().filter(|k| k.starts_with(prefix)).collect();
            if m.len() == 1 {
                u.id = m[0].clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "   - \r   \\ \r\
Name                                   Id                                  Version          Available        Source
------------------------------------------------------------------------------------------------------------------------
Google Chrome                          Google.Chrome                       131.0.6778.86    131.0.6778.140   winget
Microsoft Visual C++ 2015-2022 Redist… Microsoft.VCRedist.2015+.x64        14.40.33810.0    14.42.34433.0    winget
7-Zip 23.01 (x64)                      7zip.7zip                           23.01            24.09            winget
โปรแกรมภาษาไทย ทดสอบ                   Thai.TestApp                        < 2.0            2.1.0            winget
Discord                                Discord.Discord                     Unknown          1.0.9175         winget
5 upgrades available.

The following packages have an upgrade available, but require explicit targeting for upgrade:
Name    Id             Version Available Source
-----------------------------------------------
Spotify Spotify.Spotify 1.2.3  1.2.50    winget
";

    #[test]
    fn parses_tables() {
        let u = parse_upgrades(SAMPLE);
        assert_eq!(u.len(), 6, "{u:#?}");
        assert_eq!(u[0].id, "Google.Chrome");
        assert_eq!(u[0].version, "131.0.6778.86");
        assert_eq!(u[0].available, "131.0.6778.140");
        assert_eq!(u[1].id, "Microsoft.VCRedist.2015+.x64");
        assert_eq!(u[1].name, "Microsoft Visual C++ 2015-2022 Redist…");
        assert_eq!(u[2].available, "24.09");
        assert_eq!(u[3].id, "Thai.TestApp");
        assert_eq!(u[3].version, "< 2.0");
        assert_eq!(u[4].version, "Unknown");
        assert!(!u[4].explicit);
        assert_eq!(u[5].id, "Spotify.Spotify");
        assert!(u[5].explicit);
    }

    #[test]
    fn handles_overflowing_name() {
        // name longer than its column pushes the rest right
        let t = "Name   Id        Version Available Source\n------------------------------------------\nA very long app name Some.App 1.0 2.0 winget\n";
        let u = parse_upgrades(t);
        assert_eq!(u.len(), 1);
        assert_eq!((u[0].id.as_str(), u[0].version.as_str(), u[0].available.as_str()), ("Some.App", "1.0", "2.0"));
    }

    #[test]
    fn no_updates() {
        assert!(parse_upgrades("No installed package found matching input criteria.\n").is_empty());
    }

    #[test]
    fn completes_truncated_ids() {
        let mut u = vec![Upgrade { name: "x".into(), id: "Microsoft.VisualStudio…".into(), version: "1".into(), available: "2".into(), source: "winget".into(), explicit: false }];
        let known = vec!["Microsoft.VisualStudioCode".to_string(), "Google.Chrome".to_string()];
        complete_ids(&mut u, &known);
        assert_eq!(u[0].id, "Microsoft.VisualStudioCode");
        let json = r#"{"Sources":[{"Packages":[{"PackageIdentifier":"Google.Chrome"},{"PackageIdentifier":"7zip.7zip"}]}]}"#;
        assert_eq!(export_ids(json), vec!["Google.Chrome", "7zip.7zip"]);
    }
}
