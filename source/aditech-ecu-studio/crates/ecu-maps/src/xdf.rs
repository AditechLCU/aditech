//! TunerPro XDF definition files (XML).
//!
//! Supported: tables (XDFTABLE), scalars (XDFCONSTANT), categories, base offset, axes read
//! from memory or given as labels, and conversion formulas made of + - * / ^.
//! Not supported, and reported to the user: checksum plugins (XDFCHECKSUM), bit flags
//! (XDFFLAG), patches (XDFPATCH) and formulas with functions or other variables.

use roxmltree::{Document, Node};

use crate::map::{Axis, AxisSource, CellType, Conversion, MapDef};
use crate::{Error, Result};

#[derive(Clone, Debug, Default)]
pub struct XdfFile {
    pub title: String,
    pub description: String,
    pub maps: Vec<MapDef>,
    /// things in the file this program does not use, in plain words
    pub skipped: Vec<String>,
}

#[derive(Clone, Copy)]
struct Defaults {
    bits: u32,
    signed: bool,
    lsb_first: bool,
    float: bool,
}

fn num(s: &str) -> Option<i64> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        i64::from_str_radix(h, 16).ok()
    } else {
        s.parse().ok()
    }
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case(name))
}

fn text(n: Node, name: &str) -> String {
    child(n, name).and_then(|c| c.text()).unwrap_or("").trim().to_string()
}

fn attr(n: Node, name: &str) -> Option<i64> {
    n.attributes().find(|a| a.name().eq_ignore_ascii_case(name)).and_then(|a| num(a.value()))
}

struct Embedded {
    address: Option<u64>,
    cell: CellType,
    big_endian: bool,
    rows: usize,
    cols: usize,
    col_major: bool,
    odd_stride: bool,
}

fn embedded(n: Node, d: Defaults, base: i64) -> Option<Embedded> {
    let e = child(n, "EMBEDDEDDATA")?;
    let flags = attr(e, "mmedtypeflags").unwrap_or(0);
    let bits = attr(e, "mmedelementsizebits").map(|b| b as u32).unwrap_or(d.bits);
    let signed = flags & 0x01 != 0 || (attr(e, "mmedtypeflags").is_none() && d.signed);
    let lsb = flags & 0x02 != 0 || (attr(e, "mmedtypeflags").is_none() && d.lsb_first);
    let float = flags & 0x10000 != 0 || (attr(e, "mmedtypeflags").is_none() && d.float);
    let cell = CellType::from_bits(bits, signed, float)?;
    let major = attr(e, "mmedmajorstridebits").unwrap_or(0);
    let minor = attr(e, "mmedminorstridebits").unwrap_or(0);
    Some(Embedded {
        address: attr(e, "mmedaddress").map(|a| (a + base).max(0) as u64),
        cell,
        big_endian: !lsb,
        rows: attr(e, "mmedrowcount").unwrap_or(1).max(1) as usize,
        cols: attr(e, "mmedcolcount").unwrap_or(1).max(1) as usize,
        col_major: flags & 0x04 != 0,
        odd_stride: (major != 0 && major < 0) || (minor != 0 && minor != bits as i64),
    })
}

fn conversion(n: Node) -> (Conversion, bool) {
    let eq = child(n, "MATH").and_then(|m| m.attribute("equation")).unwrap_or("X");
    let c = Conversion::new(eq);
    let ok = c.valid();
    (c, ok)
}

fn axis(n: Node, d: Defaults, base: i64, count: usize, skipped: &mut Vec<String>, map: &str) -> Axis {
    let units = text(n, "units");
    let labels: Vec<f64> = n.children().filter(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case("LABEL")).filter_map(|l| l.attribute("value").and_then(|v| v.trim().parse().ok())).collect();
    let source = match embedded(n, d, base) {
        Some(e) if e.address.is_some_and(|a| a > 0) => {
            let (conversion, ok) = conversion(n);
            if !ok {
                skipped.push(format!("{map}: axis formula \"{}\" is not supported", conversion.equation));
            }
            AxisSource::Memory { address: e.address.unwrap(), cell: e.cell, big_endian: e.big_endian, conversion }
        }
        _ if !labels.is_empty() => AxisSource::Fixed(labels),
        _ => AxisSource::Index,
    };
    let _ = count;
    Axis { name: String::new(), units, source }
}

/// Reads a TunerPro XDF file.
pub fn parse(xml: &str, source_name: &str) -> Result<XdfFile> {
    let doc = Document::parse(xml).map_err(|e| Error::Xml(e.to_string()))?;
    let root = doc.root_element();
    if !root.tag_name().name().eq_ignore_ascii_case("XDFFORMAT") {
        return Err(Error::Xml("this is not a TunerPro XDF file".into()));
    }
    let mut out = XdfFile::default();
    let mut d = Defaults { bits: 8, signed: false, lsb_first: false, float: false };
    let mut base: i64 = 0;
    let mut categories: Vec<(i64, String)> = vec![];
    if let Some(h) = child(root, "XDFHEADER") {
        out.title = text(h, "deftitle");
        out.description = text(h, "description");
        if let Some(b) = child(h, "BASEOFFSET") {
            let off = attr(b, "offset").unwrap_or(0);
            base = if attr(b, "subtract").unwrap_or(0) != 0 { -off } else { off };
        }
        if let Some(df) = child(h, "DEFAULTS") {
            d.bits = attr(df, "datasizeinbits").unwrap_or(8) as u32;
            d.signed = attr(df, "signed").unwrap_or(0) != 0;
            d.lsb_first = attr(df, "lsbfirst").unwrap_or(0) != 0;
            d.float = attr(df, "float").unwrap_or(0) != 0;
        }
        for c in h.children().filter(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case("CATEGORY")) {
            if let (Some(i), Some(name)) = (attr(c, "index"), c.attribute("name")) {
                categories.push((i, name.to_string()));
            }
        }
    }
    let category_of = |n: Node| -> String {
        n.children()
            .find(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case("CATEGORYMEM"))
            .and_then(|c| attr(c, "category"))
            // CATEGORYMEM counts from 1, CATEGORY index from 0
            .and_then(|i| categories.iter().find(|(k, _)| *k == i - 1).map(|(_, n)| n.clone()))
            .unwrap_or_default()
    };
    for n in root.children().filter(|c| c.is_element()) {
        let tag = n.tag_name().name().to_ascii_uppercase();
        let title = text(n, "title");
        let name = if title.is_empty() { format!("(no name {:#x})", attr(n, "uniqueid").unwrap_or(0)) } else { title.clone() };
        match tag.as_str() {
            "XDFTABLE" => {
                let axes: Vec<Node> = n.children().filter(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case("XDFAXIS")).collect();
                let find = |id: &str| axes.iter().copied().find(|a| a.attribute("id").is_some_and(|v| v.eq_ignore_ascii_case(id)));
                let Some(z) = find("z") else {
                    out.skipped.push(format!("{name}: no data axis"));
                    continue;
                };
                let Some(e) = embedded(z, d, base) else {
                    out.skipped.push(format!("{name}: data size or type is not supported"));
                    continue;
                };
                let Some(address) = e.address else {
                    out.skipped.push(format!("{name}: no address"));
                    continue;
                };
                if e.odd_stride {
                    out.skipped.push(format!("{name}: cells are not stored next to each other (stride) - not supported"));
                    continue;
                }
                let (conv, ok) = conversion(z);
                if !ok {
                    out.skipped.push(format!("{name}: formula \"{}\" is not supported, values are shown raw and read-only", conv.equation));
                }
                let (rows, cols) = (e.rows, e.cols);
                let mut x = find("x").map(|a| axis(a, d, base, cols, &mut out.skipped, &name)).unwrap_or_default();
                let mut y = find("y").map(|a| axis(a, d, base, rows, &mut out.skipped, &name)).unwrap_or_default();
                x.name = "X".into();
                y.name = "Y".into();
                out.maps.push(MapDef {
                    name,
                    category: category_of(n),
                    description: text(n, "description"),
                    units: text(z, "units"),
                    address,
                    rows,
                    cols,
                    cell: e.cell,
                    big_endian: e.big_endian,
                    row_major: !e.col_major,
                    conversion: conv,
                    decimals: text(z, "decimalpl").parse().unwrap_or(2),
                    x,
                    y,
                    source: source_name.to_string(),
                    limits: None,
                });
            }
            "XDFCONSTANT" => {
                let Some(e) = embedded(n, d, base) else {
                    out.skipped.push(format!("{name}: data size or type is not supported"));
                    continue;
                };
                let Some(address) = e.address else { continue };
                let (conv, ok) = conversion(n);
                if !ok {
                    out.skipped.push(format!("{name}: formula \"{}\" is not supported, value is shown raw and read-only", conv.equation));
                }
                out.maps.push(MapDef {
                    name,
                    category: category_of(n),
                    description: text(n, "description"),
                    units: text(n, "units"),
                    address,
                    rows: 1,
                    cols: 1,
                    cell: e.cell,
                    big_endian: e.big_endian,
                    row_major: true,
                    conversion: conv,
                    decimals: text(n, "decimalpl").parse().unwrap_or(2),
                    x: Axis::default(),
                    y: Axis::default(),
                    source: source_name.to_string(),
                    limits: None,
                });
            }
            "XDFCHECKSUM" => out.skipped.push(format!("{name}: checksum plugin (TunerPro DLL) - not supported, the checksum is NOT checked")),
            "XDFFLAG" => out.skipped.push(format!("{name}: on/off flag - not supported yet")),
            "XDFPATCH" => out.skipped.push(format!("{name}: patch - not supported")),
            _ => {}
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecu_core::Image;

    const XDF: &str = r#"<!-- Written by TunerPro -->
<XDFFORMAT version="1.60">
  <XDFHEADER>
    <deftitle>Test definition</deftitle>
    <BASEOFFSET offset="0" subtract="0" />
    <DEFAULTS datasizeinbits="8" sigdigits="2" outputtype="1" signed="0" lsbfirst="0" float="0" />
    <CATEGORY index="0x0" name="Fuel" />
    <CATEGORY index="0x1" name="Ignition" />
  </XDFHEADER>
  <XDFTABLE uniqueid="0x100" flags="0x0">
    <title>Spark advance</title>
    <description>Main spark table</description>
    <CATEGORYMEM index="0" category="2" />
    <XDFAXIS id="x" uniqueid="0x0">
      <EMBEDDEDDATA mmedaddress="0x10" mmedelementsizebits="8" mmedmajorstridebits="0" mmedminorstridebits="0" />
      <units>RPM</units>
      <indexcount>3</indexcount>
      <MATH equation="X*100"><VAR id="X" /></MATH>
    </XDFAXIS>
    <XDFAXIS id="y" uniqueid="0x0">
      <units>kPa</units>
      <indexcount>2</indexcount>
      <LABEL index="0" value="30.00" />
      <LABEL index="1" value="100.00" />
    </XDFAXIS>
    <XDFAXIS id="z">
      <EMBEDDEDDATA mmedtypeflags="0x03" mmedaddress="0x20" mmedelementsizebits="16" mmedrowcount="2" mmedcolcount="3" mmedmajorstridebits="0" mmedminorstridebits="0" />
      <units>deg</units>
      <decimalpl>1</decimalpl>
      <MATH equation="X/10"><VAR id="X" /></MATH>
    </XDFAXIS>
  </XDFTABLE>
  <XDFCONSTANT uniqueid="0x200">
    <title>Rev limit</title>
    <CATEGORYMEM index="0" category="1" />
    <EMBEDDEDDATA mmedaddress="0x30" mmedelementsizebits="16" />
    <MATH equation="X"><VAR id="X" /></MATH>
  </XDFCONSTANT>
  <XDFCONSTANT uniqueid="0x201">
    <title>Weird</title>
    <EMBEDDEDDATA mmedaddress="0x32" mmedelementsizebits="8" />
    <MATH equation="LOG(X)"><VAR id="X" /></MATH>
  </XDFCONSTANT>
  <XDFCHECKSUM uniqueid="0x300"><title>Main checksum</title></XDFCHECKSUM>
</XDFFORMAT>"#;

    #[test]
    fn reads_tables_and_constants() {
        let f = parse(XDF, "test.xdf").unwrap();
        assert_eq!(f.title, "Test definition");
        assert_eq!(f.maps.len(), 3);
        let t = &f.maps[0];
        assert_eq!((t.name.as_str(), t.category.as_str(), t.rows, t.cols, t.cell, t.big_endian), ("Spark advance", "Ignition", 2, 3, CellType::I16, false));
        let c = &f.maps[1];
        assert_eq!((c.category.as_str(), c.cell, c.big_endian), ("Fuel", CellType::U16, true));
        assert!(!f.maps[2].conversion.valid());
        assert!(f.skipped.iter().any(|s| s.contains("checksum")));
        assert!(f.skipped.iter().any(|s| s.contains("LOG(X)")));

        let mut data = vec![0u8; 64];
        data[0x10..0x13].copy_from_slice(&[8, 20, 40]);
        for (i, v) in [100i16, 150, 200, -50, 0, 50].iter().enumerate() {
            data[0x20 + i * 2..0x22 + i * 2].copy_from_slice(&v.to_le_bytes());
        }
        data[0x30..0x32].copy_from_slice(&6500u16.to_be_bytes());
        let img = Image::from_bin(data);
        assert_eq!(t.values(&img).unwrap(), vec![vec![10.0, 15.0, 20.0], vec![-5.0, 0.0, 5.0]]);
        assert_eq!(t.axis(&img, true), vec![800.0, 2000.0, 4000.0]);
        assert_eq!(t.axis(&img, false), vec![30.0, 100.0]);
        assert_eq!(c.values(&img).unwrap(), vec![vec![6500.0]]);
    }

    #[test]
    fn rejects_other_xml() {
        assert!(parse("<html/>", "x").is_err());
        assert!(parse("not xml", "x").is_err());
    }
}
