//! ECU memory images: BIN / ORI, Intel HEX, Motorola S-record.
//!
//! The numbers themselves are found by [`crate::rules`], which look at the printable text.

use super::{FormatParser, Input};
use crate::model::*;
use crate::Result;
use ecu_core::{Format, Image};

pub struct Bin;
pub struct Ori;
pub struct Hex;
pub struct Srec;

fn meta(i: &Input) -> Result<Meta> {
    let img = Image::parse(i.data).map_err(|e| crate::Error::Parse(e.to_string()))?;
    let mut m = Meta::default();
    m.fact("memory_bytes", img.data.len());
    if img.base != 0 {
        m.fact("start_address", format!("{:#X}", img.base));
    }
    if img.segments.len() > 1 {
        m.fact("segments", img.segments.len());
    }
    let blank = img.data.iter().filter(|b| **b == 0xFF || **b == 0).count();
    m.fact("filled_percent", 100 - blank * 100 / img.data.len().max(1));
    m.fact("crc32", ecu_core::hash::all(&img.data).crc32);
    Ok(m)
}

macro_rules! image_parser {
    ($t:ident, $id:literal, $name:literal, $ext:expr, $detect:expr) => {
        impl FormatParser for $t {
            fn id(&self) -> &str {
                $id
            }
            fn name(&self) -> &str {
                $name
            }
            fn category(&self) -> Category {
                Category::Firmware
            }
            fn extensions(&self) -> Vec<&str> {
                $ext
            }
            fn detect(&self, i: &Input) -> bool {
                let f: fn(&Input) -> bool = $detect;
                f(i)
            }
            fn parse(&self, i: &Input) -> Result<Meta> {
                meta(i)
            }
        }
    };
}

/// ECU flash and EEPROM parts have sizes that are a multiple of 256 bytes.
fn plain(i: &Input) -> bool {
    ecu_core::formats::detect(i.data) == Format::Bin && i.data.len() >= 512 && i.data.len() % 256 == 0
}

image_parser!(Bin, "bin", "BIN", vec!["bin", "rom", "mod"], plain);
image_parser!(Ori, "ori", "ORI", vec!["ori"], plain);
image_parser!(Hex, "hex", "Intel HEX", vec!["hex", "ihex"], |i| ecu_core::formats::detect(i.data) == Format::IntelHex);
image_parser!(Srec, "srec", "Motorola S-record", vec!["srec", "s19", "s28", "s37", "mot"], |i| ecu_core::formats::detect(i.data) == Format::SRecord);
