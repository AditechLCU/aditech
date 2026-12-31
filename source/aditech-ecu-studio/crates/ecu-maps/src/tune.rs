//! TunerStudio tune files (`.msq`): Speeduino, rusEFI, FOME, MegaSquirt.
//!
//! Unlike a memory image, a tune is a text file that names every setting and gives its size, unit
//! and values, so its maps can be shown without a definition file. The numbers are put in an
//! [`Image`] of 32-bit floats, which the map editor then treats like any other file. Writing back
//! replaces only the numbers that changed; every other byte of the file stays as it was.
//!
//! What the file does not say is which list is the axis of which table. That comes from the
//! names, which are fixed by each firmware (see [`TABLES`]), or from the firmware's own TunerStudio
//! `.ini`. A list without a known axis is shown with plain numbers 0, 1, 2 … and nothing is guessed.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use ecu_core::Image;

use crate::map::Limits;
use crate::{Axis, AxisSource, CellType, Conversion, Error, MapDef, Result};

/// Where a map belongs, in the order they are listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Fuel,
    Ignition,
    Boost,
    Other,
    Curves,
    Axes,
    Lists,
    Numbers,
}

/// One named setting made of numbers.
#[derive(Clone, Debug)]
pub struct Constant {
    pub name: String,
    pub units: String,
    pub digits: usize,
    pub rows: usize,
    pub cols: usize,
    pub values: Vec<f64>,
    /// where each number is in the file
    spans: Vec<Range<usize>>,
    /// address in the image
    address: u64,
}

/// One named setting made of text ("Speed Density").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug)]
pub struct Tune {
    /// The firmware the tune is for ("speeduino 202501").
    pub signature: String,
    pub firmware: String,
    /// The program that wrote it, and when.
    pub written_by: String,
    pub written: String,
    pub comment: String,
    pub constants: Vec<Constant>,
    pub texts: Vec<Text>,
    /// Lists that are two views of the same memory: (shown, hidden, shown / hidden).
    mirrors: Vec<(usize, usize, f64)>,
}

/// Whether a file is a tune.
pub fn is_tune(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(4096)];
    head.windows(4).any(|w| w == b"<msq") && !head.contains(&0)
}

/// Text of a file that says ISO-8859-1 and sometimes is UTF-8.
fn text(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|c| *c as char).collect(),
    }
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#176;", "°").replace("&amp;", "&")
}

fn find(b: &[u8], from: usize, what: &[u8]) -> Option<usize> {
    b.get(from..)?.windows(what.len()).position(|w| w == what).map(|p| p + from)
}

/// A start tag: its name, attributes, whether it closes itself, and where its content starts.
struct Tag {
    name: String,
    attrs: HashMap<String, String>,
    closed: bool,
    end: usize,
}

fn tag(b: &[u8], at: usize) -> Option<Tag> {
    // '>' may appear inside a quoted value
    let (mut end, mut quote) = (at + 1, None);
    loop {
        match (*b.get(end)?, quote) {
            (b'>', None) => break,
            (c @ (b'"' | b'\''), None) => quote = Some(c),
            (c, Some(q)) if c == q => quote = None,
            _ => {}
        }
        end += 1;
    }
    let body = text(&b[at + 1..end]);
    let closed = body.ends_with('/');
    let body = body.trim_end_matches('/');
    let split = body.find(char::is_whitespace).unwrap_or(body.len());
    let mut attrs = HashMap::new();
    let mut rest = &body[split..];
    while let Some(eq) = rest.find('=') {
        let key = rest[..eq].trim().to_string();
        let after = rest[eq + 1..].trim_start();
        let Some(q) = after.chars().next().filter(|c| *c == '"' || *c == '\'') else { break };
        let Some(close) = after[1..].find(q) else { break };
        attrs.insert(key, unescape(&after[1..1 + close]));
        rest = &after[close + 2..];
    }
    Some(Tag { name: body[..split].to_string(), attrs, closed, end: end + 1 })
}

impl Tune {
    pub fn parse(b: &[u8]) -> Result<Tune> {
        if !is_tune(b) {
            return Err(Error::Xml("not a TunerStudio tune".into()));
        }
        let mut t = Tune { signature: String::new(), firmware: String::new(), written_by: String::new(), written: String::new(), comment: String::new(), constants: vec![], texts: vec![], mirrors: vec![] };
        let mut at = 0;
        let mut address = 0u64;
        while let Some(p) = find(b, at, b"<") {
            if b[p..].starts_with(b"<!--") {
                at = find(b, p, b"-->").map_or(b.len(), |e| e + 3);
                continue;
            }
            let Some(g) = tag(b, p) else { break };
            at = g.end;
            let get = |k: &str| g.attrs.get(k).cloned().unwrap_or_default();
            match g.name.as_str() {
                "bibliography" => {
                    t.written_by = get("author");
                    t.written = get("writeDate");
                    t.comment = get("tuneComment");
                }
                "versionInfo" => {
                    t.signature = get("signature");
                    t.firmware = get("firmwareInfo");
                }
                "constant" | "pcVariable" if !g.closed => {
                    let close = format!("</{}>", g.name);
                    let Some(end) = find(b, g.end, close.as_bytes()) else {
                        return Err(Error::Xml(format!("'{}' is not closed: the file is cut short", get("name"))));
                    };
                    at = end + close.len();
                    let size = |k: &str| get(k).parse::<usize>().ok().filter(|n| (1..=4096).contains(n)).unwrap_or(1);
                    let (rows, cols) = (size("rows"), size("cols"));
                    match numbers(b, g.end..end) {
                        Some((values, spans)) if values.len() == rows * cols => {
                            let n = values.len() as u64;
                            t.constants.push(Constant { name: get("name"), units: get("units"), digits: get("digits").parse().unwrap_or(0).min(6), rows, cols, values, spans, address });
                            address += n * 4;
                        }
                        _ => {
                            let v = text(&b[g.end..end]);
                            t.texts.push(Text { name: get("name"), value: unescape(v.trim().trim_matches('"')) });
                        }
                    }
                }
                _ => {}
            }
        }
        if t.constants.is_empty() {
            return Err(Error::Xml("the tune has no values".into()));
        }
        t.mirrors = t.find_mirrors();
        Ok(t)
    }

    pub fn constant(&self, name: &str) -> Option<&Constant> {
        self.constants.iter().find(|c| c.name == name)
    }

    /// Speeduino keeps the mixture target once and names it twice: as AFR and as lambda.
    fn find_mirrors(&self) -> Vec<(usize, usize, f64)> {
        let at = |n: &str| self.constants.iter().position(|c| c.name == n);
        let (Some(afr), Some(lambda), Some(stoich)) = (at("afrTable"), at("lambdaTable"), self.constant("stoich")) else { return vec![] };
        let (a, l, s) = (&self.constants[afr], &self.constants[lambda], stoich.values[0]);
        if !self.signature.to_lowercase().starts_with("speeduino") || a.values.len() != l.values.len() || s <= 0.0 {
            return vec![];
        }
        // only when they really agree: an old file can hold a stale copy
        let same = a.values.iter().zip(&l.values).all(|(a, l)| (a - l * s).abs() < 0.11);
        if same { vec![(afr, lambda, s)] } else { vec![] }
    }

    /// The numbers as an image for the map editor.
    pub fn image(&self) -> Image {
        Image::from_bin(self.constants.iter().flat_map(|c| &c.values).flat_map(|v| (*v as f32).to_be_bytes()).collect())
    }

    /// The numbers of `self` laid out like those of `other`, to compare the two. What `self` does
    /// not have, or has in another size, is not a number.
    pub fn image_like(&self, other: &Tune) -> Image {
        let by_name: HashMap<&str, &Constant> = self.constants.iter().map(|c| (c.name.as_str(), c)).collect();
        let mut data = vec![];
        for o in &other.constants {
            match by_name.get(o.name.as_str()).filter(|c| (c.rows, c.cols) == (o.rows, o.cols)) {
                Some(c) => data.extend(c.values.iter().flat_map(|v| (*v as f32).to_be_bytes())),
                None => data.extend(std::iter::repeat_n(f32::NAN.to_be_bytes(), o.values.len()).flatten()),
            }
        }
        Image::from_bin(data)
    }

    /// The file with the values of `img`. `original` is the file the tune was read from.
    ///
    /// `maps` are those of [`Tune::maps`]: they know how fine the steps of each setting are.
    pub fn render(&self, original: &[u8], img: &Image, maps: &[MapDef]) -> Vec<u8> {
        let steps: HashMap<&str, f64> = maps.iter().filter_map(|m| Some((m.source.as_str(), m.limits.as_ref()?.step))).filter(|s| s.1 > 0.0).collect();
        let cell = |c: &Constant, i: usize| -> f32 {
            let o = c.address as usize + i * 4;
            img.data.get(o..o + 4).map_or(f32::NAN, |b| f32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        };
        let mut edits: BTreeMap<usize, (Range<usize>, String)> = BTreeMap::new();
        let mut put = |c: &Constant, i: usize, v: f64| {
            let span = c.spans[i].clone();
            // as many decimals as the file already uses there, at least those the setting has
            let step = steps.get(c.name.as_str()).copied().unwrap_or(1.0);
            let fine = (0..6).find(|d| (step * 10f64.powi(*d)).fract().abs() < 1e-9).unwrap_or(6) as usize;
            let used = original.get(span.clone()).and_then(|b| b.iter().position(|x| *x == b'.').map(|p| b.len() - p - 1)).unwrap_or(0);
            edits.insert(span.start, (span, format!("{v:.*}", used.max(c.digits).max(fine).max(1))));
        };
        for (k, c) in self.constants.iter().enumerate() {
            for i in 0..c.values.len() {
                let v = cell(c, i);
                if !v.is_finite() || v == c.values[i] as f32 {
                    continue;
                }
                put(c, i, f64::from(v));
                for &(shown, hidden, ratio) in &self.mirrors {
                    if shown == k {
                        put(&self.constants[hidden], i, f64::from(v) / ratio);
                    }
                }
            }
        }
        let mut out = Vec::with_capacity(original.len() + 64);
        let mut at = 0;
        for (span, s) in edits.into_values() {
            out.extend_from_slice(&original[at..span.start]);
            out.extend_from_slice(s.as_bytes());
            at = span.end;
        }
        out.extend_from_slice(&original[at..]);
        out
    }

    /// Every list and number as a map, the tables with their axes, most important first.
    pub fn maps(&self, ini: Option<&Ini>) -> Vec<(Group, MapDef)> {
        let by_name: HashMap<&str, &Constant> = self.constants.iter().map(|c| (c.name.as_str(), c)).collect();
        let known: Vec<Table> = match ini {
            Some(i) => i.tables.clone(),
            None => builtin(),
        };
        let hidden: HashSet<usize> = self.mirrors.iter().map(|m| m.1).collect();
        let hidden: HashSet<&str> = hidden.into_iter().map(|i| self.constants[i].name.as_str()).collect();
        let (mut out, mut used, mut axes): (Vec<(Group, MapDef)>, HashSet<&str>, HashSet<&str>) = Default::default();
        // first the tables whose axes are in the file, then those that only have a name
        for (t, bare) in known.iter().map(|t| (t, false)).chain(known.iter().map(|t| (t, true))) {
            let Some(z) = by_name.get(t.z.as_str()).filter(|_| !hidden.contains(t.z.as_str())) else { continue };
            // a curve is one row; its values can be stored as a column
            let (rows, cols) = if z.rows == 1 || z.cols == 1 { (1, z.values.len()) } else { (z.rows, z.cols) };
            let axis = |name: &str, n: usize| by_name.get(name).filter(|c| c.values.len() == n && n > 1).copied();
            let (x, y) = (axis(&t.x, cols), axis(&t.y, rows));
            // firmwares share table names, not always the names of the axes
            if !bare && x.is_none() && y.is_none() {
                continue;
            }
            if !used.insert(z.name.as_str()) {
                continue;
            }
            axes.extend([x, y].into_iter().flatten().map(|c| c.name.as_str()));
            let group = if rows == 1 { Group::Curves } else { t.group };
            out.push((group, self.def(z, &t.title, rows, cols, x, y, ini)));
        }
        for c in &self.constants {
            if used.contains(c.name.as_str()) || hidden.contains(c.name.as_str()) {
                continue;
            }
            let (rows, cols) = if c.rows == 1 || c.cols == 1 { (1, c.values.len()) } else { (c.rows, c.cols) };
            let group = match () {
                _ if axes.contains(c.name.as_str()) => Group::Axes,
                _ if rows > 1 => Group::Other,
                _ if cols > 1 => Group::Lists,
                _ => Group::Numbers,
            };
            // unused bytes the firmware keeps are of no interest
            if c.name.to_lowercase().starts_with("unused") || c.name.starts_with("UNALLOCATED") {
                continue;
            }
            out.push((group, self.def(c, &c.name, rows, cols, None, None, ini)));
        }
        out.sort_by_key(|(g, _)| *g);
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn def(&self, c: &Constant, title: &str, rows: usize, cols: usize, x: Option<&Constant>, y: Option<&Constant>, ini: Option<&Ini>) -> MapDef {
        let axis = |a: Option<&Constant>| match a {
            Some(a) => Axis { name: a.name.clone(), units: a.units.trim().to_string(), source: AxisSource::Memory { address: a.address, cell: CellType::F32, big_endian: true, conversion: Conversion::default() } },
            None => Axis::default(),
        };
        let mut limits = ini.and_then(|i| i.limits.get(&c.name).cloned()).or_else(|| builtin_limits(&self.signature, &c.name)).unwrap_or(Limits { min: None, max: None, step: 0.0 });
        if limits.step <= 0.0 {
            // the last decimal the setting is shown with
            limits.step = 10f64.powi(-(c.digits as i32));
        }
        MapDef {
            name: title.to_string(),
            category: String::new(),
            description: if title == c.name { String::new() } else { c.name.clone() },
            units: c.units.trim().to_string(),
            address: c.address,
            rows,
            cols,
            cell: CellType::F32,
            big_endian: true,
            row_major: true,
            conversion: Conversion::default(),
            decimals: c.digits,
            x: axis(x),
            y: axis(y),
            source: c.name.clone(),
            limits: Some(limits),
        }
    }
}

/// The numbers in a range of the file and where they are; `None` when anything else is there.
fn numbers(b: &[u8], r: Range<usize>) -> Option<(Vec<f64>, Vec<Range<usize>>)> {
    let (mut v, mut spans) = (vec![], vec![]);
    let mut i = r.start;
    while i < r.end {
        if b[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let s = i;
        while i < r.end && !b[i].is_ascii_whitespace() {
            i += 1;
        }
        let n: f64 = std::str::from_utf8(&b[s..i]).ok()?.parse().ok()?;
        v.push(n);
        spans.push(s..i);
    }
    (!v.is_empty()).then_some((v, spans))
}

/// A table or curve: its values and the lists its columns and rows go by.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub title: String,
    pub z: String,
    pub x: String,
    pub y: String,
    pub group: Group,
}

/// (title, values, columns, rows) by the names the firmwares use.
const TABLES: &[(&str, &str, &str, &str, Group)] = &[
    // Speeduino
    ("VE Table", "veTable", "rpmBins", "fuelLoadBins", Group::Fuel),
    ("Fuel Table 2", "veTable2", "fuelRPM2Bins", "fuelLoad2Bins", Group::Fuel),
    ("AFR Table", "afrTable", "rpmBinsAFR", "loadBinsAFR", Group::Fuel),
    ("Lambda Table", "lambdaTable", "rpmBinsAFR", "loadBinsAFR", Group::Fuel),
    ("Fuel Staging Table", "stagingTable", "rpmBinsStaging", "loadBinsStaging", Group::Fuel),
    ("Ignition Advance Table", "advTable1", "rpmBins2", "mapBins1", Group::Ignition),
    ("Second Ignition Advance Table", "advTable2", "rpmBins3", "mapBins2", Group::Ignition),
    ("Dwell map", "dwellTable", "rpmBinsDwell", "loadBinsDwell", Group::Ignition),
    ("Boost Duty / Target", "boostTable", "rpmBinsBoost", "tpsBinsBoost", Group::Boost),
    ("Base duty for closed loop", "boostTableDutyLookup", "rpmBinsDutyLookup", "loadBinsDutyLookup", Group::Boost),
    ("VVT control Table", "vvtTable", "rpmBinsVVT", "loadBinsVVT", Group::Other),
    ("VVT2 control Table", "vvt2Table", "rpmBinsVVT2", "loadBinsVVT2", Group::Other),
    ("WMI control Table", "wmiTable", "rpmBinsWMI", "mapBinsWMI", Group::Other),
    // Speeduino curves
    ("Warmup Enrichment (WUE) Curve", "wueRates", "wueBins", "", Group::Curves),
    ("Cranking Enrichment Curve", "crankingEnrichValues", "crankingEnrichBins", "", Group::Curves),
    ("Priming Pulsewidth", "primePulse", "primeBins", "", Group::Curves),
    ("ASE - Enrichment %", "asePct", "aseBins", "", Group::Curves),
    ("ASE - Duration", "aseCount", "aseBins", "", Group::Curves),
    ("TPS based AE", "taeRates", "taeBins", "", Group::Curves),
    ("MAP based AE", "maeRates", "maeBins", "", Group::Curves),
    ("Injector voltage correction", "injBatRates", "brvBins", "", Group::Curves),
    ("Dwell voltage correction", "dwellRates", "brvBins", "", Group::Curves),
    ("Injector timing", "injAng", "injAngRPM", "", Group::Curves),
    ("IAT density correction", "airDenRates", "airDenBins", "", Group::Curves),
    ("Baro fuel correction", "baroFuelValues", "baroFuelBins", "", Group::Curves),
    ("Fuel temp correction", "fuelTempValues", "fuelTempBins", "", Group::Curves),
    ("IAT timing retard", "iatRetRates", "iatRetBins", "", Group::Curves),
    ("Cold Advance", "cltAdvValues", "cltAdvBins", "", Group::Curves),
    ("Idle Advance", "idleAdvValues", "idleAdvBins", "", Group::Curves),
    ("Idle RPM Targets", "iacCLValues", "iacBins", "", Group::Curves),
    ("IAC PWM Duty", "iacOLPWMVal", "iacBins", "", Group::Curves),
    ("IAC PWM Cranking Duty", "iacCrankDuty", "iacCrankBins", "", Group::Curves),
    ("IAC Stepper Motor", "iacOLStepVal", "iacBins", "", Group::Curves),
    ("IAC Stepper Motor Cranking", "iacCrankSteps", "iacCrankBins", "", Group::Curves),
    ("Fan PWM Duty", "PWMFanDuty", "fanPWMBins", "", Group::Curves),
    ("Flex Fuel Adjustments", "flexFuelAdj", "flexFuelBins", "", Group::Curves),
    ("Flex Timing Advance", "flexAdvAdj", "flexAdvBins", "", Group::Curves),
    ("Flex Boost Adjustments", "flexBoostAdj", "flexBoostBins", "", Group::Curves),
    ("Rotary Trailing Split", "rotarySplitValues", "rotarySplitBins", "", Group::Curves),
    ("Knock Window", "knock_window_angle", "knock_window_rpms", "", Group::Curves),
    ("Knock Window Duration", "knock_window_dur", "knock_window_rpms", "", Group::Curves),
    ("Oil Pressure Protection", "oilPressureProtMins", "oilPressureProtRPM", "", Group::Curves),
    ("Coolant Temperature Protection", "coolantProtRPM", "coolantProtTemp", "", Group::Curves),
    ("Rolling Cut Percent", "rollingProtCutPercent", "rollingProtRPMDelta", "", Group::Curves),
    ("WMI Timing Advance", "wmiAdvAdj", "wmiAdvBins", "", Group::Curves),
    // rusEFI and FOME (their VE and lambda tables have the names above)
    ("VE Table", "veTable", "veRpmBins", "veLoadBins", Group::Fuel),
    ("Lambda Table", "lambdaTable", "lambdaRpmBins", "lambdaLoadBins", Group::Fuel),
    ("Ignition Table", "ignitionTable", "ignitionRpmBins", "ignitionLoadBins", Group::Ignition),
    // MegaSquirt-2/3
    ("VE Table 1", "veTable1", "frpm_table1", "fmap_table1", Group::Fuel),
    ("VE Table 2", "veTable2", "frpm_table2", "fmap_table2", Group::Fuel),
    ("VE Table 3", "veTable3", "frpm_table3", "fmap_table3", Group::Fuel),
    ("AFR Table 1", "afrTable1", "arpm_table1", "amap_table1", Group::Fuel),
    ("AFR Table 2", "afrTable2", "arpm_table2", "amap_table2", Group::Fuel),
    ("Ignition Table 1", "advanceTable1", "srpm_table1", "smap_table1", Group::Ignition),
    ("Ignition Table 2", "advanceTable2", "srpm_table2", "smap_table2", Group::Ignition),
    ("Ignition Table 3", "advanceTable3", "srpm_table3", "smap_table3", Group::Ignition),
];

fn builtin() -> Vec<Table> {
    let mut v: Vec<Table> = TABLES.iter().map(|(t, z, x, y, g)| Table { title: t.to_string(), z: z.to_string(), x: x.to_string(), y: y.to_string(), group: *g }).collect();
    let trims = (1..=8).map(|n| Table { title: format!("Fuel trim Table {n}"), z: format!("fuelTrim{n}Table"), x: format!("fuelTrim{n}rpmBins"), y: format!("fuelTrim{n}loadBins"), group: Group::Fuel });
    v.extend(trims);
    v
}

/// What a Speeduino can store in its main tables (one byte a cell, from its TunerStudio `.ini`).
fn builtin_limits(signature: &str, name: &str) -> Option<Limits> {
    if !signature.to_lowercase().starts_with("speeduino") {
        return None;
    }
    let l = |min: f64, max: f64, step: f64| Some(Limits { min: Some(min), max: Some(max), step });
    match name {
        "veTable" | "veTable2" => l(0.0, 255.0, 1.0),
        "advTable1" | "advTable2" => l(-40.0, 70.0, 1.0),
        "afrTable" => l(7.0, 25.5, 0.1),
        "dwellTable" => l(0.1, 8.0, 0.1),
        "stagingTable" => l(0.0, 100.0, 1.0),
        "vvtTable" | "vvt2Table" => l(0.0, 100.0, 0.5),
        "boostTableDutyLookup" => l(0.0, 100.0, 0.5),
        "tpsBinsBoost" => l(0.0, 127.0, 0.5),
        "rpmBins" | "rpmBins2" | "rpmBins3" | "rpmBinsAFR" | "rpmBinsBoost" | "rpmBinsVVT" | "rpmBinsVVT2" | "rpmBinsStaging" | "rpmBinsWMI" | "rpmBinsDwell" | "rpmBinsDutyLookup" | "fuelRPM2Bins" => l(100.0, 25500.0, 100.0),
        n if n.starts_with("fuelTrim") && n.ends_with("Table") => l(-50.0, 50.0, 1.0),
        n if n.starts_with("fuelTrim") && n.ends_with("rpmBins") => l(100.0, 25500.0, 100.0),
        _ => None,
    }
}

/// The parts of a TunerStudio firmware definition (`.ini`) that describe tables.
#[derive(Clone, Debug, Default)]
pub struct Ini {
    pub signature: String,
    pub tables: Vec<Table>,
    pub limits: HashMap<String, Limits>,
}

/// Splits at commas outside quotes and brackets.
fn fields(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut depth, mut quote) = (vec![], String::new(), 0i32, false);
    for c in s.chars() {
        match c {
            '"' => quote = !quote,
            '{' | '[' | '(' if !quote => depth += 1,
            '}' | ']' | ')' if !quote => depth -= 1,
            ';' if !quote => break,
            ',' if !quote && depth <= 0 => {
                out.push(std::mem::take(&mut cur).trim().to_string());
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    out.push(cur.trim().to_string());
    out
}

impl Ini {
    pub fn parse(b: &[u8]) -> Result<Ini> {
        let t = text(b);
        let mut ini = Ini::default();
        let mut section = String::new();
        let mut open: Option<Table> = None;
        for line in t.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                ini.tables.extend(open.take().filter(|t| !t.z.is_empty()));
                section = line.trim_start_matches('[').split(']').next().unwrap_or("").to_string();
                continue;
            }
            let Some((key, value)) = line.split_once('=').filter(|_| !line.starts_with([';', '#'])) else { continue };
            let (key, f) = (key.trim(), fields(value));
            let first = f.first().map(|s| s.trim_matches('"').to_string()).unwrap_or_default();
            match (section.as_str(), key) {
                (_, "signature") if ini.signature.is_empty() => ini.signature = first,
                ("TableEditor", "table") => {
                    ini.tables.extend(open.take().filter(|t| !t.z.is_empty()));
                    let title = f.get(2).map(|s| s.trim_matches('"').to_string()).unwrap_or_default();
                    open = Some(Table { group: group_of(&title), title, z: String::new(), x: String::new(), y: String::new() });
                }
                ("CurveEditor", "curve") => {
                    ini.tables.extend(open.take().filter(|t| !t.z.is_empty()));
                    let title = f.get(1).map(|s| s.trim_matches('"').to_string()).unwrap_or_default();
                    open = Some(Table { group: Group::Curves, title, z: String::new(), x: String::new(), y: String::new() });
                }
                ("TableEditor", "xBins" | "yBins" | "zBins") | ("CurveEditor", "xBins" | "yBins") => {
                    if let Some(t) = &mut open {
                        let slot = match (section.as_str(), key) {
                            (_, "xBins") => &mut t.x,
                            ("TableEditor", "yBins") => &mut t.y,
                            _ => &mut t.z,
                        };
                        if slot.is_empty() {
                            *slot = first;
                        }
                    }
                }
                ("Constants" | "PcVariables", name) if first == "array" || first == "scalar" => {
                    // array: type, offset, [size], unit, scale, shift, low, high, digits
                    // (no offset in PcVariables; no size for a scalar)
                    let unit = f.iter().position(|s| s.starts_with('"') || s.starts_with("{ bitString") || s.starts_with("{bitString"));
                    let n = |k: usize| unit.and_then(|u| f.get(u + k)).and_then(|s| s.parse::<f64>().ok());
                    let step = n(1).filter(|s| *s > 0.0);
                    if step.is_some() || n(3).is_some() || n(4).is_some() {
                        ini.limits.entry(name.to_string()).or_insert(Limits { min: n(3), max: n(4), step: step.unwrap_or(0.0) });
                    }
                }
                _ => {}
            }
        }
        ini.tables.extend(open.take().filter(|t| !t.z.is_empty()));
        if ini.tables.is_empty() {
            return Err(Error::Def("no tables: this is not a TunerStudio .ini".into()));
        }
        Ok(ini)
    }

    /// Whether the definition is for the firmware the tune was made with.
    pub fn fits(&self, t: &Tune) -> bool {
        self.signature.trim().eq_ignore_ascii_case(t.signature.trim())
    }
}

fn group_of(title: &str) -> Group {
    let t = title.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| t.contains(w));
    if has(&["ignition", "spark", "advance", "timing", "dwell", "knock"]) {
        Group::Ignition
    } else if has(&["boost", "wastegate"]) {
        Group::Boost
    } else if t.starts_with("ve") || has(&["fuel", "afr", "lambda", " ve", "inject"]) {
        Group::Fuel
    } else {
        Group::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map;

    const MSQ: &str = "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\r\n<msq xmlns=\"http://www.msefi.com/:msq\">\r\n<bibliography author=\"TunerStudio\" tuneComment=\"a &gt; b\" writeDate=\"Mon Mar 03\"/>\n<versionInfo fileFormat=\"5.0\" firmwareInfo=\"Speeduino+2025.01.1\" nPages=\"15\" signature=\"speeduino 202501\"/>\n<page>\n<pcVariable name=\"tsCanId\">\"CAN ID 0\"</pcVariable>\n<pcVariable digits=\"0\" name=\"rpmhigh\" units=\"rpm\">7500.0</pcVariable>\n</page><page number=\"1\" size=\"288\">\n<constant cols=\"3\" digits=\"0\" name=\"veTable\" rows=\"2\" units=\"%\">\n 43.0 44.0 45.0 \n 50.0 51.0 52.0 \n</constant>\n<constant cols=\"1\" digits=\"0\" name=\"rpmBins\" rows=\"3\" units=\"RPM\">\n 500.0 \n 700.0 \n 7000.0 \n</constant>\n<constant cols=\"1\" digits=\"0\" name=\"fuelLoadBins\" rows=\"2\" units=\"kPa\">\n 16.0 \n 100.0 \n</constant>\n<constant digits=\"1\" name=\"stoich\" units=\":1\">14.7</constant>\n<constant cols=\"2\" digits=\"1\" name=\"afrTable\" rows=\"2\" units=\"AFR\">14.7 14.0 13.0 12.5</constant>\n<constant cols=\"2\" digits=\"3\" name=\"lambdaTable\" rows=\"2\" units=\"Lambda\">1.0 0.952 0.884 0.85</constant>\n<constant cols=\"1\" digits=\"0\" name=\"wueBins\" rows=\"2\" units=\"C\">-40.0 70.0</constant>\n<constant cols=\"1\" digits=\"0\" name=\"wueRates\" rows=\"2\" units=\"%\">180.0 100.0</constant>\n<constant name=\"empty\"/>\n<constant cols=\"1\" digits=\"0\" name=\"unused13\" rows=\"2\" units=\"%\">1 2</constant>\n</page>\n</msq>\n";

    fn find<'a>(m: &'a [(Group, MapDef)], n: &str) -> &'a (Group, MapDef) {
        m.iter().find(|d| d.1.name == n).unwrap()
    }

    #[test]
    fn tables_have_their_axes() {
        let t = Tune::parse(MSQ.as_bytes()).unwrap();
        assert_eq!((t.signature.as_str(), t.comment.as_str()), ("speeduino 202501", "a > b"));
        assert_eq!(t.texts, vec![Text { name: "tsCanId".into(), value: "CAN ID 0".into() }]);
        let (img, maps) = (t.image(), t.maps(None));
        assert_eq!(maps[0].1.name, "VE Table");
        let ve = &maps[0].1;
        assert_eq!(ve.values(&img).unwrap(), vec![vec![43.0, 44.0, 45.0], vec![50.0, 51.0, 52.0]]);
        assert_eq!((ve.axis(&img, true), ve.axis(&img, false)), (vec![500.0, 700.0, 7000.0], vec![16.0, 100.0]));
        let (g, wue) = find(&maps, "Warmup Enrichment (WUE) Curve");
        assert_eq!((*g, wue.rows, wue.cols), (Group::Curves, 1, 2));
        assert_eq!(wue.axis(&img, true), vec![-40.0, 70.0]);
        assert_eq!(find(&maps, "rpmBins").0, Group::Axes);
        assert_eq!(find(&maps, "rpmhigh").0, Group::Numbers);
        // one memory, one table; and nothing for the bytes no one uses
        assert!(maps.iter().all(|m| m.1.name != "Lambda Table" && m.1.name != "lambdaTable" && m.1.name != "unused13"));
    }

    #[test]
    fn writing_changes_only_the_numbers() {
        let t = Tune::parse(MSQ.as_bytes()).unwrap();
        let mut img = t.image();
        let maps = t.maps(None);
        let defs: Vec<MapDef> = maps.iter().map(|m| m.1.clone()).collect();
        assert_eq!(t.render(MSQ.as_bytes(), &img, &defs), MSQ.as_bytes());
        let ve = &maps[0].1;
        ve.set(&mut img, 1, 2, 60.4).unwrap();
        ve.set(&mut img, 0, 0, 900.0).unwrap();
        find(&maps, "AFR Table").1.set(&mut img, 0, 1, 13.23).unwrap();
        find(&maps, "rpmBins").1.set(&mut img, 0, 1, 760.0).unwrap();
        let out = String::from_utf8(t.render(MSQ.as_bytes(), &img, &defs)).unwrap();
        // whole steps, inside what the ECU can store; lambda follows AFR
        let want = MSQ.replace("43.0 44.0", "255.0 44.0").replace("51.0 52.0", "51.0 60.0").replace("14.7 14.0", "14.7 13.2").replace("1.0 0.952", "1.0 0.898").replace(" 700.0", " 800.0");
        assert_eq!(out, want);
        let back = Tune::parse(out.as_bytes()).unwrap();
        assert_eq!(back.constant("veTable").unwrap().values[5], 60.0);
        // comparing two tunes
        let d = map::compare(ve, &t.image(), &back.image_like(&t)).unwrap();
        assert_eq!((d[0][0], d[0][1], d[1][2]), (212.0, 0.0, 8.0));
    }

    #[test]
    fn a_tune_with_other_settings_compares_what_it_has() {
        let a = Tune::parse(MSQ.as_bytes()).unwrap();
        let b = Tune::parse(MSQ.replace("name=\"veTable\"", "name=\"other\"").as_bytes()).unwrap();
        let maps = a.maps(None);
        let img = b.image_like(&a);
        assert!(maps[0].1.values(&img).unwrap()[0][0].is_nan());
        assert_eq!(find(&maps, "rpmhigh").1.values(&img).unwrap()[0][0], 7500.0);
    }

    #[test]
    fn ini_names_the_tables() {
        let ini = "[MegaTune]\n signature = \"speeduino 202501\" ; note\n[Constants]\n page = 1\n veTable = array, U08, 0, [2x3], \"%\", 1.0, 0.0, 0.0, 200.0, 0\n fuelLoadBins = array, U08, 272, [ 16], { bitStringValue(algorithmUnits , algorithm) }, {fuelLoadRes}, 0.0, 0.0, {fuelLoadMax}, {d}\n stoich = scalar, U08, 50, \":1\", 0.1, 0.0, 0.0, 25.5, 1\n[CurveEditor]\n curve = w, \"Warm, up\"\n xBins = wueBins, coolant\n yBins = wueRates\n[TableEditor]\n table = a, b, \"My VE\", 2\n xBins = rpmBins, rpm\n ;yBins = no\n yBins = fuelLoadBins, load\n zBins = veTable\n[Menu]\n";
        let ini = Ini::parse(ini.as_bytes()).unwrap();
        let t = Tune::parse(MSQ.as_bytes()).unwrap();
        assert!(ini.fits(&t));
        assert_eq!(ini.tables.len(), 2);
        assert_eq!(ini.limits["stoich"], Limits { min: Some(0.0), max: Some(25.5), step: 0.1 });
        let maps = t.maps(Some(&ini));
        let (g, ve) = find(&maps, "My VE");
        assert_eq!((*g, ve.limits.as_ref().unwrap().max), (Group::Fuel, Some(200.0)));
        assert_eq!(find(&maps, "Warm, up").0, Group::Curves);
        assert!(Ini::parse(b"[General]\na=1").is_err());
    }

    #[test]
    fn damaged_files() {
        assert!(!is_tune(b"\x00\x01<msq"));
        assert!(Tune::parse(b"<html></html>").is_err());
        assert!(Tune::parse(&MSQ.as_bytes()[..MSQ.find("50.0 51.0").unwrap()]).is_err());
        for n in (0..MSQ.len()).step_by(7) {
            let _ = Tune::parse(&MSQ.as_bytes()[..n]);
        }
        let odd = MSQ.replace(" 50.0 51.0", " 50.0 5x.0");
        assert!(Tune::parse(odd.as_bytes()).unwrap().constant("veTable").is_none());
    }
}
