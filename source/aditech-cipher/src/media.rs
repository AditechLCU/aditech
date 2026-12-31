//! QR codes and messages hidden inside pictures.

use image::{Rgba, RgbaImage};

// ------------------------------------------------------------------ QR

/// Black-and-white QR picture, `scale` pixels per module, with the standard 4-module quiet zone.
pub fn qr_image(text: &str, scale: u32) -> Result<RgbaImage, String> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M)
        .or_else(|_| qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::L))
        .map_err(|_| crate::i18n::t("ข้อความยาวเกินกว่าจะทำเป็น QR ได้ (ไม่เกินประมาณ 2,900 ตัวอักษร)").to_string())?;
    let w = code.width() as u32;
    let colors = code.to_colors();
    let quiet = 4;
    let size = (w + quiet * 2) * scale;
    let mut img = RgbaImage::from_pixel(size, size, Rgba([255, 255, 255, 255]));
    for y in 0..w {
        for x in 0..w {
            if colors[(y * w + x) as usize] == qrcode::Color::Dark {
                for dy in 0..scale {
                    for dx in 0..scale {
                        img.put_pixel((x + quiet) * scale + dx, (y + quiet) * scale + dy, Rgba([0, 0, 0, 255]));
                    }
                }
            }
        }
    }
    Ok(img)
}

/// Reads every QR code in a picture (screenshots and photos).
pub fn read_qr(img: &RgbaImage) -> Vec<String> {
    let try_img = |img: &RgbaImage| -> Vec<String> {
        let (w, h) = img.dimensions();
        let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(w as usize, h as usize, |x, y| {
            let p = img.get_pixel(x as u32, y as u32).0;
            // transparent pixels count as white (PNG QR codes with no background)
            let a = p[3] as u32;
            let lum = (p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000;
            ((lum * a + 255 * (255 - a)) / 255) as u8
        });
        prepared.detect_grids().into_iter().filter_map(|g| g.decode().ok().map(|(_, s)| s)).collect()
    };
    let found = try_img(img);
    if !found.is_empty() {
        return found;
    }
    // very large photos: try smaller, rqrr is happier with ~1000px
    let (w, h) = img.dimensions();
    if w.max(h) > 1400 {
        let k = 1200.0 / w.max(h) as f32;
        let small = image::imageops::resize(img, (w as f32 * k) as u32, (h as f32 * k) as u32, image::imageops::FilterType::Triangle);
        return try_img(&small);
    }
    // inverted (white on black)
    let mut inv = img.clone();
    for p in inv.pixels_mut() {
        p.0 = [255 - p.0[0], 255 - p.0[1], 255 - p.0[2], p.0[3]];
    }
    try_img(&inv)
}

// ------------------------------------------------------------------ hidden message (LSB)

const STEGO_MAGIC: &[u8; 4] = b"ADST";

/// How many bytes of message fit (lowest bit of R, G and B of every pixel).
pub fn capacity(img: &RgbaImage) -> usize {
    let bits = img.width() as usize * img.height() as usize * 3;
    (bits / 8).saturating_sub(8)
}

/// Writes `data` into the picture. Returns false if it does not fit.
pub fn hide(img: &mut RgbaImage, data: &[u8]) -> bool {
    if data.len() > capacity(img) {
        return false;
    }
    let mut payload = Vec::with_capacity(8 + data.len());
    payload.extend_from_slice(STEGO_MAGIC);
    payload.extend_from_slice(&(data.len() as u32).to_le_bytes());
    payload.extend_from_slice(data);
    let mut bits = payload.iter().flat_map(|b| (0..8).rev().map(move |i| (b >> i) & 1));
    'outer: for p in img.pixels_mut() {
        for ch in 0..3 {
            match bits.next() {
                Some(bit) => p.0[ch] = (p.0[ch] & !1) | bit,
                None => break 'outer,
            }
        }
    }
    true
}

/// Reads a message written by `hide`, or None if this picture has none.
pub fn reveal(img: &RgbaImage) -> Option<Vec<u8>> {
    let mut bits = img.pixels().flat_map(|p| [p.0[0] & 1, p.0[1] & 1, p.0[2] & 1]);
    let mut next_byte = || -> Option<u8> {
        let mut b = 0u8;
        for _ in 0..8 {
            b = (b << 1) | bits.next()?;
        }
        Some(b)
    };
    let mut head = [0u8; 8];
    for h in head.iter_mut() {
        *h = next_byte()?;
    }
    if &head[..4] != STEGO_MAGIC {
        return None;
    }
    let len = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
    if len > capacity(img) {
        return None;
    }
    let mut out = Vec::with_capacity(len);
    for _ in 0..len {
        out.push(next_byte()?);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_round_trip() {
        let text = crate::crypto::encrypt_text("ทดสอบ QR ภาษาไทย", "pw").unwrap();
        let img = qr_image(&text, 6).unwrap();
        assert_eq!(read_qr(&img), vec![text]);
        assert!(qr_image(&"x".repeat(5000), 4).is_err());
    }

    #[test]
    fn stego_round_trip() {
        let mut img = RgbaImage::from_fn(120, 80, |x, y| Rgba([(x * 2) as u8, (y * 3) as u8, 200, 255]));
        let before = img.clone();
        let secret = b"ADC1.hello-hidden";
        assert!(capacity(&img) > secret.len());
        assert!(hide(&mut img, secret));
        // every channel changes by at most 1
        assert!(img.pixels().zip(before.pixels()).all(|(a, b)| (0..4).all(|i| (a.0[i] as i32 - b.0[i] as i32).abs() <= 1)));
        assert_eq!(reveal(&img).unwrap(), secret);
        // through a PNG file
        let mut buf = std::io::Cursor::new(vec![]);
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        let back = image::load_from_memory(buf.get_ref()).unwrap().to_rgba8();
        assert_eq!(reveal(&back).unwrap(), secret);
        assert_eq!(reveal(&before), None);
        let mut tiny = RgbaImage::new(4, 4);
        assert!(!hide(&mut tiny, secret));
    }
}
