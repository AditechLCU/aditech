//! Map definitions and reading/writing map values in an image.

use ecu_core::Image;

use crate::expr::Expr;
use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CellType {
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    F32,
}

pub const CELL_TYPES: [CellType; 7] = [CellType::U8, CellType::I8, CellType::U16, CellType::I16, CellType::U32, CellType::I32, CellType::F32];

impl CellType {
    pub fn size(self) -> usize {
        match self {
            CellType::U8 | CellType::I8 => 1,
            CellType::U16 | CellType::I16 => 2,
            CellType::U32 | CellType::I32 | CellType::F32 => 4,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            CellType::U8 => "8-bit unsigned",
            CellType::I8 => "8-bit signed",
            CellType::U16 => "16-bit unsigned",
            CellType::I16 => "16-bit signed",
            CellType::U32 => "32-bit unsigned",
            CellType::I32 => "32-bit signed",
            CellType::F32 => "32-bit float",
        }
    }

    /// (min, max) raw value
    pub fn bounds(self) -> (f64, f64) {
        match self {
            CellType::U8 => (0.0, 255.0),
            CellType::I8 => (-128.0, 127.0),
            CellType::U16 => (0.0, 65535.0),
            CellType::I16 => (-32768.0, 32767.0),
            CellType::U32 => (0.0, 4294967295.0),
            CellType::I32 => (-2147483648.0, 2147483647.0),
            CellType::F32 => (f32::MIN as f64, f32::MAX as f64),
        }
    }

    pub fn from_bits(bits: u32, signed: bool, float: bool) -> Option<CellType> {
        Some(match (bits, signed, float) {
            (32, _, true) => CellType::F32,
            (8, false, _) => CellType::U8,
            (8, true, _) => CellType::I8,
            (16, false, _) => CellType::U16,
            (16, true, _) => CellType::I16,
            (32, false, _) => CellType::U32,
            (32, true, _) => CellType::I32,
            _ => return None,
        })
    }
}

/// Raw number → real value, written as a formula of X (e.g. `X*0.75-40`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(from = "String", into = "String")]
pub struct Conversion {
    pub equation: String,
    #[serde(skip)]
    expr: Option<Expr>,
}

impl From<String> for Conversion {
    fn from(s: String) -> Self {
        Conversion::new(&s)
    }
}

impl From<Conversion> for String {
    fn from(c: Conversion) -> Self {
        c.equation
    }
}

impl Default for Conversion {
    fn default() -> Self {
        Conversion::new("X")
    }
}

impl Conversion {
    pub fn new(eq: &str) -> Conversion {
        let eq = if eq.trim().is_empty() { "X" } else { eq.trim() };
        Conversion { equation: eq.to_string(), expr: Expr::parse(eq) }
    }

    pub fn linear(factor: f64, offset: f64) -> Conversion {
        let eq = match (factor == 1.0, offset == 0.0) {
            (true, true) => "X".to_string(),
            (false, true) => format!("X*{factor}"),
            (true, false) => format!("X{offset:+}"),
            (false, false) => format!("X*{factor}{offset:+}"),
        };
        Conversion::new(&eq)
    }

    /// The formula could be read.
    pub fn valid(&self) -> bool {
        self.expr.is_some()
    }

    /// (factor, offset) when the formula is a straight line, so values can be written back.
    pub fn factor_offset(&self) -> Option<(f64, f64)> {
        self.expr.as_ref()?.linear()
    }

    pub fn to_value(&self, raw: f64) -> f64 {
        self.expr.as_ref().map(|e| e.eval(raw)).unwrap_or(raw)
    }

    /// Value → raw, rounded and kept inside the cell type's range.
    pub fn to_raw(&self, value: f64, cell: CellType) -> Option<f64> {
        let (f, o) = self.factor_offset()?;
        let raw = (value - o) / f;
        let raw = if cell == CellType::F32 { raw } else { raw.round() };
        let (lo, hi) = cell.bounds();
        Some(raw.clamp(lo, hi))
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum AxisSource {
    /// 0, 1, 2 …
    Index,
    /// labels written in the definition
    Fixed(Vec<f64>),
    /// values read from the file
    Memory { address: u64, cell: CellType, big_endian: bool, conversion: Conversion },
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Axis {
    pub name: String,
    pub units: String,
    pub source: AxisSource,
}

impl Default for Axis {
    fn default() -> Self {
        Axis { name: String::new(), units: String::new(), source: AxisSource::Index }
    }
}

/// What may be written to a cell, in real values.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Limits {
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// values are whole steps of this (0: any)
    pub step: f64,
}

impl Limits {
    pub fn apply(&self, v: f64) -> f64 {
        let v = v.clamp(self.min.unwrap_or(f64::MIN), self.max.unwrap_or(f64::MAX).max(self.min.unwrap_or(f64::MIN)));
        if self.step > 0.0 {
            // the last division takes away the noise of the multiplication (0.1 * 132)
            ((v / self.step).round() * self.step * 1e6).round() / 1e6
        } else {
            v
        }
    }
}

/// Where a map is and how to read it. Written by the user or imported; never guessed.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MapDef {
    pub name: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub units: String,
    /// absolute address of the first cell
    pub address: u64,
    pub rows: usize,
    pub cols: usize,
    pub cell: CellType,
    pub big_endian: bool,
    /// cells stored row by row (false: column by column)
    #[serde(default = "yes")]
    pub row_major: bool,
    pub conversion: Conversion,
    #[serde(default)]
    pub decimals: usize,
    /// columns
    #[serde(default)]
    pub x: Axis,
    /// rows
    #[serde(default)]
    pub y: Axis,
    /// where the definition came from (file name or "manual")
    #[serde(default)]
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<Limits>,
}

fn yes() -> bool {
    true
}

fn read_cell(img: &Image, off: usize, cell: CellType, big: bool) -> Option<f64> {
    let n = cell.size();
    let b = img.data.get(off..off + n)?;
    let mut a = [0u8; 4];
    a[..n].copy_from_slice(b);
    if !big {
        a[..n].reverse();
    }
    // `a[..n]` is now big-endian
    Some(match cell {
        CellType::U8 => a[0] as f64,
        CellType::I8 => a[0] as i8 as f64,
        CellType::U16 => u16::from_be_bytes([a[0], a[1]]) as f64,
        CellType::I16 => i16::from_be_bytes([a[0], a[1]]) as f64,
        CellType::U32 => u32::from_be_bytes(a) as f64,
        CellType::I32 => i32::from_be_bytes(a) as f64,
        CellType::F32 => f32::from_be_bytes(a) as f64,
    })
}

fn encode(raw: f64, cell: CellType, big: bool) -> Vec<u8> {
    let mut v = match cell {
        CellType::U8 => vec![raw as u8],
        CellType::I8 => vec![raw as i8 as u8],
        CellType::U16 => (raw as u16).to_be_bytes().to_vec(),
        CellType::I16 => (raw as i16).to_be_bytes().to_vec(),
        CellType::U32 => (raw as u32).to_be_bytes().to_vec(),
        CellType::I32 => (raw as i32).to_be_bytes().to_vec(),
        CellType::F32 => (raw as f32).to_be_bytes().to_vec(),
    };
    if !big {
        v.reverse();
    }
    v
}

/// One byte change, for undo/redo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub offset: usize,
    pub old: Vec<u8>,
    pub new: Vec<u8>,
}

impl MapDef {
    pub fn cells(&self) -> usize {
        self.rows * self.cols
    }

    /// Byte size in the file.
    pub fn bytes(&self) -> usize {
        self.cells() * self.cell.size()
    }

    /// Data offset of cell (row, col).
    pub fn cell_offset(&self, img: &Image, row: usize, col: usize) -> Result<usize> {
        let i = if self.row_major { row * self.cols + col } else { col * self.rows + row };
        let start = img.offset_of(self.address).ok_or(Error::OutOfRange(self.address))?;
        let off = start + i * self.cell.size();
        if off + self.cell.size() > img.data.len() {
            return Err(Error::OutOfRange(self.address));
        }
        Ok(off)
    }

    pub fn check(&self, img: &Image) -> Result<()> {
        if self.rows == 0 || self.cols == 0 || self.rows > 4096 || self.cols > 4096 {
            return Err(Error::Def(format!("'{}': size {}x{} is not valid", self.name, self.rows, self.cols)));
        }
        self.cell_offset(img, self.rows - 1, self.cols - 1).map(|_| ())
    }

    pub fn raw(&self, img: &Image, row: usize, col: usize) -> Result<f64> {
        let off = self.cell_offset(img, row, col)?;
        read_cell(img, off, self.cell, self.big_endian).ok_or(Error::OutOfRange(self.address))
    }

    /// All values, `[row][col]`.
    pub fn values(&self, img: &Image) -> Result<Vec<Vec<f64>>> {
        self.check(img)?;
        (0..self.rows).map(|r| (0..self.cols).map(|c| self.raw(img, r, c).map(|v| self.conversion.to_value(v))).collect()).collect()
    }

    /// Sets one cell. Returns the change made (None when the value was already there).
    pub fn set(&self, img: &mut Image, row: usize, col: usize, value: f64) -> Result<Option<Edit>> {
        let value = self.limits.as_ref().map_or(value, |l| l.apply(value));
        let raw = self.conversion.to_raw(value, self.cell).ok_or(Error::ReadOnly)?;
        let off = self.cell_offset(img, row, col)?;
        let new = encode(raw, self.cell, self.big_endian);
        let old = img.data[off..off + new.len()].to_vec();
        if old == new {
            return Ok(None);
        }
        img.data[off..off + new.len()].copy_from_slice(&new);
        Ok(Some(Edit { offset: off, old, new }))
    }

    /// Axis values (`cols` long for x, `rows` long for y).
    pub fn axis(&self, img: &Image, x: bool) -> Vec<f64> {
        let (axis, n) = if x { (&self.x, self.cols) } else { (&self.y, self.rows) };
        match &axis.source {
            AxisSource::Index => (0..n).map(|i| i as f64).collect(),
            AxisSource::Fixed(v) => (0..n).map(|i| v.get(i).copied().unwrap_or(i as f64)).collect(),
            AxisSource::Memory { address, cell, big_endian, conversion } => (0..n)
                .map(|i| {
                    img.offset_of(*address)
                        .and_then(|o| read_cell(img, o + i * cell.size(), *cell, *big_endian))
                        .map(|r| conversion.to_value(r))
                        .unwrap_or(f64::NAN)
                })
                .collect(),
        }
    }
}

/// Undo an edit (or redo it with `redo = true`).
pub fn apply(img: &mut Image, e: &Edit, redo: bool) {
    let b = if redo { &e.new } else { &e.old };
    if let Some(dst) = img.data.get_mut(e.offset..e.offset + b.len()) {
        dst.copy_from_slice(b);
    }
}

/// Cell-by-cell difference between the same map in two files: `[row][col]` = b - a.
pub fn compare(def: &MapDef, a: &Image, b: &Image) -> Result<Vec<Vec<f64>>> {
    let (va, vb) = (def.values(a)?, def.values(b)?);
    Ok(va.iter().zip(vb.iter()).map(|(ra, rb)| ra.iter().zip(rb.iter()).map(|(x, y)| y - x).collect()).collect())
}

/// The map as CSV: header row with X axis, then one row per Y value.
pub fn to_csv(def: &MapDef, img: &Image) -> Result<String> {
    let v = def.values(img)?;
    let (xs, ys) = (def.axis(img, true), def.axis(img, false));
    let mut out = String::new();
    out.push_str(&format!("\"{}\"", def.name.replace('"', "'")));
    for x in &xs {
        out.push_str(&format!(",{x}"));
    }
    out.push('\n');
    for (r, row) in v.iter().enumerate() {
        out.push_str(&format!("{}", ys[r]));
        for c in row {
            out.push_str(&format!(",{}", (c * 10f64.powi(def.decimals as i32 + 2)).round() / 10f64.powi(def.decimals as i32 + 2)));
        }
        out.push('\n');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def() -> MapDef {
        MapDef {
            name: "Test".into(),
            category: String::new(),
            description: String::new(),
            units: "deg".into(),
            address: 0x10,
            rows: 2,
            cols: 3,
            cell: CellType::U16,
            big_endian: true,
            row_major: true,
            conversion: Conversion::linear(0.5, -10.0),
            decimals: 1,
            x: Axis { name: "rpm".into(), units: "rpm".into(), source: AxisSource::Memory { address: 0x00, cell: CellType::U8, big_endian: true, conversion: Conversion::new("X*100") } },
            y: Axis { name: "load".into(), units: "%".into(), source: AxisSource::Fixed(vec![10.0, 20.0]) },
            source: "manual".into(),
            limits: None,
        }
    }

    #[test]
    fn read_write_undo() {
        let mut data = vec![0u8; 64];
        data[0..3].copy_from_slice(&[8, 16, 24]);
        for i in 0..6 {
            data[0x10 + i * 2..0x12 + i * 2].copy_from_slice(&((100 + i as u16) * 2).to_be_bytes());
        }
        let mut img = Image::from_bin(data);
        let d = def();
        assert_eq!(d.values(&img).unwrap(), vec![vec![90.0, 91.0, 92.0], vec![93.0, 94.0, 95.0]]);
        assert_eq!(d.axis(&img, true), vec![800.0, 1600.0, 2400.0]);
        assert_eq!(d.axis(&img, false), vec![10.0, 20.0]);
        let before = img.clone();
        let e = d.set(&mut img, 1, 2, 120.0).unwrap().unwrap();
        assert_eq!(d.values(&img).unwrap()[1][2], 120.0);
        assert!(d.set(&mut img, 1, 2, 120.0).unwrap().is_none());
        let diff = compare(&d, &before, &img).unwrap();
        assert_eq!(diff[1][2], 25.0);
        apply(&mut img, &e, false);
        assert_eq!(img, before);
        apply(&mut img, &e, true);
        assert_eq!(d.values(&img).unwrap()[1][2], 120.0);
        // clamped to the cell range
        d.set(&mut img, 0, 0, 1e9).unwrap();
        assert_eq!(d.raw(&img, 0, 0).unwrap(), 65535.0);
        assert!(to_csv(&d, &img).unwrap().starts_with("\"Test\",800,1600,2400\n10,"));
        let bad = MapDef { address: 60, ..d.clone() };
        assert!(bad.values(&img).is_err());
        let ro = MapDef { conversion: Conversion::new("X^2"), ..d };
        assert!(matches!(ro.set(&mut img, 0, 0, 4.0), Err(Error::ReadOnly)));
    }

    #[test]
    fn column_major_little_endian_signed() {
        let mut d = def();
        d.row_major = false;
        d.big_endian = false;
        d.cell = CellType::I16;
        d.conversion = Conversion::default();
        let mut data = vec![0u8; 64];
        // column-major: (0,0),(1,0),(0,1),(1,1)...
        let vals: [i16; 6] = [1, 4, 2, 5, 3, -6];
        for (i, v) in vals.iter().enumerate() {
            data[0x10 + i * 2..0x12 + i * 2].copy_from_slice(&v.to_le_bytes());
        }
        let img = Image::from_bin(data);
        assert_eq!(d.values(&img).unwrap(), vec![vec![1.0, 2.0, 3.0], vec![4.0, 5.0, -6.0]]);
        let j = serde_json::to_string(&d).unwrap();
        let back: MapDef = serde_json::from_str(&j).unwrap();
        assert_eq!(back, d);
    }
}
