//! Image converter: load (any supported format) -> transform -> encode.
//! Pure Rust for everything except HEIC/HEIF and AVIF *decoding*, which use ImageMagick when installed.

use crate::engine::jobs::{JobCtx, TaskOutput};
use crate::security;
use image::{codecs, DynamicImage, GenericImageView, ImageDecoder, ImageEncoder, ImageReader, Limits, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::io::{BufWriter, Cursor, Write};
use std::path::{Path, PathBuf};

/// Output formats this module can really write.
pub const WRITE_FORMATS: &[&str] = &["jpg", "png", "webp", "avif", "gif", "bmp", "tiff", "ico", "tga", "dds", "exr", "hdr", "qoi"];
/// Input formats read natively (HEIC/HEIF + AVIF need ImageMagick).
pub const READ_NATIVE: &[&str] = &["jpg", "png", "webp", "gif", "bmp", "tiff", "ico", "tga", "dds", "exr", "hdr", "qoi", "pnm", "svg"];

const MAX_DIM: u32 = 40_000;
const MAX_ALLOC: u64 = 2 * 1024 * 1024 * 1024; // 2 GB decode budget (decompression-bomb guard)

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct Resize {
    /// "none" | "percent" | "fit" (inside box, keep ratio) | "exact" | "width" | "height"
    pub mode: String,
    pub width: u32,
    pub height: u32,
    pub percent: f32,
    /// never enlarge small images
    pub no_upscale: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct Watermark {
    pub text: String,
    /// optional image (logo) instead of / in addition to text
    pub image: String,
    /// text height or logo width as % of the image's shorter side / width
    pub size: f32,
    pub opacity: f32,
    /// "br" | "bl" | "tr" | "tl" | "center" | "tile"
    pub position: String,
    /// "#rrggbb"
    pub color: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct ImageOptions {
    /// output format, or "same"
    pub format: String,
    pub quality: u8,
    pub resize: Resize,
    /// crop to an aspect ratio, centred: "", "1:1", "4:3", "16:9", "3:2", "9:16"... or "x,y,w,h" in pixels
    pub crop: String,
    /// 0 / 90 / 180 / 270 clockwise
    pub rotate: u32,
    pub flip_h: bool,
    pub flip_v: bool,
    /// 0 = leave as is
    pub dpi: u32,
    /// keep the original EXIF (camera, date, GPS...) in JPG/PNG/WEBP output
    pub keep_exif: bool,
    /// background for formats without transparency ("#ffffff")
    pub background: String,
    pub watermark: Option<Watermark>,
    /// DDS compression: "bc1" | "bc3" | "bc5" | "rgba"
    pub dds_format: String,
    /// lossless PNG optimisation level 0-6 (higher = smaller, slower)
    pub png_level: u8,
    pub output_dir: String,
    /// appended to the file name, e.g. "-small"
    pub suffix: String,
    /// path to ImageMagick (`magick`), resolved by the caller
    #[serde(skip_deserializing)]
    pub magick: Option<PathBuf>,
}

fn ext_for(format: &str) -> &str {
    match format {
        "jpeg" => "jpg",
        "tif" => "tiff",
        f => f,
    }
}

fn parse_color(s: &str, default: [u8; 3]) -> [u8; 3] {
    let h = s.trim().trim_start_matches('#');
    if h.len() == 6 {
        if let Ok(v) = u32::from_str_radix(h, 16) {
            return [(v >> 16) as u8, (v >> 8) as u8, v as u8];
        }
    }
    default
}

// ---------------------------------------------------------------- loading

pub struct Loaded {
    pub img: DynamicImage,
    pub exif: Option<Vec<u8>>,
    pub real_ext: String,
}

pub fn load(path: &Path, magick: Option<&Path>, scratch: Option<&Path>) -> Result<Loaded, String> {
    let det = security::detect(path).map_err(|e| e.to_string())?;
    let ext = if det.real_ext.is_empty() { det.name_ext.clone() } else { det.real_ext.clone() };
    let bytes_exif = || std::fs::read(path).ok().and_then(|b| read_exif(&b, &ext));
    match ext.as_str() {
        "svg" => Ok(Loaded { img: load_svg(path, 0)?, exif: None, real_ext: ext }),
        "dds" => Ok(Loaded { img: load_dds(path)?, exif: None, real_ext: ext }),
        "heic" | "heif" | "avif" => {
            let m = magick.ok_or_else(|| format!("need_engine:imagemagick:{}", ext.to_uppercase()))?;
            let tmp = scratch.map(Path::to_path_buf).unwrap_or_else(std::env::temp_dir).join(format!("decoded-{}.png", uuid::Uuid::new_v4()));
            run_magick(m, &[path.as_os_str(), tmp.as_os_str()])?;
            let img = open_raster(&tmp, false)?.0;
            let _ = std::fs::remove_file(&tmp);
            Ok(Loaded { img, exif: None, real_ext: ext })
        }
        _ => {
            let (img, _) = open_raster(path, true)?;
            Ok(Loaded { img, exif: bytes_exif(), real_ext: ext })
        }
    }
}

/// Decodes with limits; applies EXIF orientation when `orient` is true.
fn open_raster(path: &Path, orient: bool) -> Result<(DynamicImage, bool), String> {
    let mut r = ImageReader::open(path).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?;
    let mut lim = Limits::default();
    lim.max_image_width = Some(MAX_DIM);
    lim.max_image_height = Some(MAX_DIM);
    lim.max_alloc = Some(MAX_ALLOC);
    r.limits(lim);
    let mut dec = r.into_decoder().map_err(|e| format!("cannot read image: {e}"))?;
    let o = dec.orientation().ok();
    let mut img = DynamicImage::from_decoder(dec).map_err(|e| format!("cannot read image: {e}"))?;
    let mut rotated = false;
    if orient {
        if let Some(o) = o {
            if o != image::metadata::Orientation::NoTransforms {
                img.apply_orientation(o);
                rotated = true;
            }
        }
    }
    Ok((img, rotated))
}

pub fn load_svg(path: &Path, max_side: u32) -> Result<DynamicImage, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    static FONTS: std::sync::LazyLock<resvg::usvg::FontdbResolver> = std::sync::LazyLock::new(resvg::usvg::FontdbResolver::system);
    let opt = resvg::usvg::Options::default();
    let res = resvg::usvg::Resolvers { font: &*FONTS, ..Default::default() };
    let tree = resvg::usvg::Tree::from_data(&data, &opt, &res).map_err(|e| format!("invalid SVG: {e}"))?;
    let size = tree.size();
    let (mut w, mut h) = (size.width().max(1.0), size.height().max(1.0));
    // vector art: render at a useful size (at least 1024 on the long side unless asked otherwise)
    let target = if max_side > 0 { max_side as f32 } else { w.max(h).max(1024.0) };
    let scale = (target / w.max(h)).min(MAX_DIM as f32 / w.max(h));
    w *= scale;
    h *= scale;
    let mut pix = resvg::tiny_skia::Pixmap::new(w.round() as u32, h.round() as u32).ok_or("SVG too large")?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pix.as_mut());
    // tiny-skia is premultiplied
    let mut out = RgbaImage::new(pix.width(), pix.height());
    for (o, p) in out.pixels_mut().zip(pix.pixels()) {
        let c = p.demultiply();
        *o = Rgba([c.red(), c.green(), c.blue(), c.alpha()]);
    }
    Ok(DynamicImage::ImageRgba8(out))
}

pub fn load_dds(path: &Path) -> Result<DynamicImage, String> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let dds = ddsfile::Dds::read(&mut f).map_err(|e| format!("invalid DDS: {e}"))?;
    let (w, h) = (dds.get_width(), dds.get_height());
    if w > MAX_DIM || h > MAX_DIM {
        return Err("image too large".into());
    }
    let data = dds.get_data(0).map_err(|e| e.to_string())?;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let fmt = dds.get_dxgi_format().map(|d| format!("{d:?}")).or_else(|| dds.get_d3d_format().map(|d| format!("{d:?}"))).unwrap_or_default();
    let block = |rgba: &mut [u8], bytes: usize, decode: &dyn Fn(&[u8], &mut [u8], usize)| -> Result<(), String> {
        let bw = w.div_ceil(4) as usize;
        let bh = h.div_ceil(4) as usize;
        if data.len() < bw * bh * bytes {
            return Err("DDS data is truncated".into());
        }
        let mut tile = [0u8; 64];
        for by in 0..bh {
            for bx in 0..bw {
                let src = &data[(by * bw + bx) * bytes..][..bytes];
                decode(src, &mut tile, 16);
                for y in 0..4 {
                    for x in 0..4 {
                        let (px, py) = (bx * 4 + x, by * 4 + y);
                        if px < w as usize && py < h as usize {
                            let d = (py * w as usize + px) * 4;
                            rgba[d..d + 4].copy_from_slice(&tile[(y * 4 + x) * 4..][..4]);
                        }
                    }
                }
            }
        }
        Ok(())
    };
    let f = fmt.to_ascii_uppercase();
    if f.contains("BC1") || f.contains("DXT1") {
        block(&mut rgba, 8, &|s, d, p| bcdec_rs::bc1(s, d, p))?
    } else if f.contains("BC2") || f.contains("DXT3") || f.contains("DXT2") {
        block(&mut rgba, 16, &|s, d, p| bcdec_rs::bc2(s, d, p))?
    } else if f.contains("BC3") || f.contains("DXT5") || f.contains("DXT4") {
        block(&mut rgba, 16, &|s, d, p| bcdec_rs::bc3(s, d, p))?
    } else if f.contains("BC7") {
        block(&mut rgba, 16, &|s, d, p| bcdec_rs::bc7(s, d, p))?
    } else if f.contains("BC4") {
        block(&mut rgba, 8, &|s, d, p| {
            let mut r = [0u8; 16];
            bcdec_rs::bc4(s, &mut r, 4, false);
            for i in 0..16 {
                d[i * 4..i * 4 + 4].copy_from_slice(&[r[i], r[i], r[i], 255]);
            }
            let _ = p;
        })?
    } else if f.contains("BC5") {
        block(&mut rgba, 16, &|s, d, p| {
            let mut rg = [0u8; 32];
            bcdec_rs::bc5(s, &mut rg, 8, false);
            for i in 0..16 {
                d[i * 4..i * 4 + 4].copy_from_slice(&[rg[i * 2], rg[i * 2 + 1], 0, 255]);
            }
            let _ = p;
        })?
    } else if f.contains("R8G8B8A8") || f.contains("A8B8G8R8") {
        if data.len() < rgba.len() {
            return Err("DDS data is truncated".into());
        }
        let n = rgba.len();
        rgba.copy_from_slice(&data[..n]);
    } else if f.contains("B8G8R8A8") || f.contains("A8R8G8B8") {
        if data.len() < rgba.len() {
            return Err("DDS data is truncated".into());
        }
        for (o, i) in rgba.chunks_mut(4).zip(data.chunks(4)) {
            o.copy_from_slice(&[i[2], i[1], i[0], i[3]]);
        }
    } else {
        return Err(format!("unsupported DDS pixel format {fmt}"));
    }
    RgbaImage::from_raw(w, h, rgba).map(DynamicImage::ImageRgba8).ok_or_else(|| "bad DDS".into())
}

fn read_exif(bytes: &[u8], ext: &str) -> Option<Vec<u8>> {
    use img_parts::ImageEXIF;
    let b = img_parts::Bytes::copy_from_slice(bytes);
    let e = match ext {
        "jpg" => img_parts::jpeg::Jpeg::from_bytes(b).ok()?.exif(),
        "png" => img_parts::png::Png::from_bytes(b).ok()?.exif(),
        "webp" => img_parts::webp::WebP::from_bytes(b).ok()?.exif(),
        _ => None,
    };
    e.map(|x| x.to_vec())
}

pub fn run_magick(magick: &Path, args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let mut cmd = std::process::Command::new(magick);
    cmd.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
    crate::engine::deps::hide_window(&mut cmd);
    let out = cmd.output().map_err(|e| format!("ImageMagick did not start: {e}"))?;
    if !out.status.success() {
        return Err(format!("ImageMagick: {}", String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("failed")));
    }
    Ok(())
}

// ---------------------------------------------------------------- transforms

pub fn resize(img: DynamicImage, r: &Resize) -> DynamicImage {
    let (w, h) = img.dimensions();
    let (tw, th) = match r.mode.as_str() {
        "percent" if r.percent > 0.0 => (((w as f32) * r.percent / 100.0).round() as u32, ((h as f32) * r.percent / 100.0).round() as u32),
        "fit" if r.width > 0 && r.height > 0 => {
            let s = (r.width as f32 / w as f32).min(r.height as f32 / h as f32);
            ((w as f32 * s).round() as u32, (h as f32 * s).round() as u32)
        }
        "exact" if r.width > 0 && r.height > 0 => (r.width, r.height),
        "width" if r.width > 0 => (r.width, ((h as f64) * r.width as f64 / w as f64).round() as u32),
        "height" if r.height > 0 => (((w as f64) * r.height as f64 / h as f64).round() as u32, r.height),
        _ => return img,
    };
    let (tw, th) = (tw.clamp(1, MAX_DIM), th.clamp(1, MAX_DIM));
    if (tw, th) == (w, h) || (r.no_upscale && (tw > w || th > h)) {
        return img;
    }
    fast_resize(&img, tw, th)
}

/// High-quality Lanczos3 resize (SIMD) that handles alpha correctly.
pub fn fast_resize(img: &DynamicImage, tw: u32, th: u32) -> DynamicImage {
    use fast_image_resize::{images::Image, FilterType, ResizeAlg, ResizeOptions, Resizer};
    let src = DynamicImage::ImageRgba8(img.to_rgba8());
    let mut dst = Image::new(tw, th, fast_image_resize::PixelType::U8x4);
    let mut rs = Resizer::new();
    let opts = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3)).use_alpha(true);
    if rs.resize(&src, &mut dst, &opts).is_err() {
        return img.resize_exact(tw, th, image::imageops::FilterType::Lanczos3);
    }
    let out = DynamicImage::ImageRgba8(RgbaImage::from_raw(tw, th, dst.into_vec()).expect("size"));
    if img.color().has_alpha() { out } else { DynamicImage::ImageRgb8(out.to_rgb8()) }
}

pub fn crop(img: DynamicImage, spec: &str) -> Result<DynamicImage, String> {
    let s = spec.trim();
    if s.is_empty() {
        return Ok(img);
    }
    let (w, h) = img.dimensions();
    if let Some((a, b)) = s.split_once(':') {
        let (a, b): (f64, f64) = (a.trim().parse().map_err(|_| "bad crop ratio")?, b.trim().parse().map_err(|_| "bad crop ratio")?);
        if a <= 0.0 || b <= 0.0 {
            return Err("bad crop ratio".into());
        }
        let target = a / b;
        let cur = w as f64 / h as f64;
        let (cw, ch) = if cur > target { ((h as f64 * target).round() as u32, h) } else { (w, (w as f64 / target).round() as u32) };
        return Ok(img.crop_imm((w - cw) / 2, (h - ch) / 2, cw.max(1), ch.max(1)));
    }
    let n: Vec<u32> = s.split(',').map(|x| x.trim().parse::<u32>()).collect::<Result<_, _>>().map_err(|_| "crop must be x,y,width,height")?;
    if n.len() != 4 || n[2] == 0 || n[3] == 0 || n[0] >= w || n[1] >= h {
        return Err("crop area is outside the image".into());
    }
    Ok(img.crop_imm(n[0], n[1], n[2].min(w - n[0]), n[3].min(h - n[1])))
}

pub fn rotate_flip(mut img: DynamicImage, rotate: u32, fh: bool, fv: bool) -> DynamicImage {
    img = match rotate % 360 {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => img,
    };
    if fh {
        img = img.fliph();
    }
    if fv {
        img = img.flipv();
    }
    img
}

/// System font able to draw `text` (Thai / CJK aware).
fn font_for(text: &str) -> Option<(Vec<u8>, u32)> {
    let thai = text.chars().any(|c| ('\u{0E00}'..='\u{0E7F}').contains(&c));
    let cjk = text.chars().any(|c| ('\u{3040}'..='\u{30FF}').contains(&c) || ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{AC00}'..='\u{D7AF}').contains(&c));
    let win = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts\\")).unwrap_or_else(|_| "C:\\Windows\\Fonts\\".into());
    let mut c: Vec<(String, u32)> = Vec::new();
    if thai {
        c.extend([(format!("{win}LeelUIsl.ttf"), 0), (format!("{win}LeelawUI.ttf"), 0), ("/usr/share/fonts/truetype/noto/NotoSansThai-Bold.ttf".into(), 0), ("/usr/share/fonts/truetype/tlwg/Garuda-Bold.ttf".into(), 0)]);
    }
    if cjk {
        c.extend([(format!("{win}msyhbd.ttc"), 0), (format!("{win}msyh.ttc"), 0), (format!("{win}malgunbd.ttf"), 0), ("/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc".into(), 0)]);
    }
    c.extend([(format!("{win}segoeuib.ttf"), 0), (format!("{win}arialbd.ttf"), 0), ("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf".into(), 0)]);
    c.into_iter().find_map(|(p, i)| std::fs::read(&p).ok().map(|b| (b, i)))
}

pub fn watermark(img: DynamicImage, wm: &Watermark) -> Result<DynamicImage, String> {
    use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
    let mut canvas = img.to_rgba8();
    let (w, h) = canvas.dimensions();
    let opacity = if wm.opacity <= 0.0 { 0.5 } else { wm.opacity.min(1.0) };
    let size_pct = if wm.size <= 0.0 { 5.0 } else { wm.size.min(50.0) };
    let margin = (w.min(h) as f32 * 0.03) as i64;
    let place = |mw: u32, mh: u32| -> Vec<(i64, i64)> {
        let (mw, mh) = (mw as i64, mh as i64);
        let (w, h) = (w as i64, h as i64);
        match wm.position.as_str() {
            "tl" => vec![(margin, margin)],
            "tr" => vec![(w - mw - margin, margin)],
            "bl" => vec![(margin, h - mh - margin)],
            "center" => vec![((w - mw) / 2, (h - mh) / 2)],
            "tile" => {
                let mut v = Vec::new();
                let (sx, sy) = ((mw * 2).max(1), (mh * 3).max(1));
                let mut y = mh;
                let mut row = 0;
                while y < h {
                    let mut x = if row % 2 == 0 { 0 } else { -mw };
                    while x < w {
                        v.push((x, y));
                        x += sx;
                    }
                    y += sy;
                    row += 1;
                }
                v
            }
            _ => vec![(w - mw - margin, h - mh - margin)],
        }
    };
    let blend = |c: &mut RgbaImage, x: i64, y: i64, src: Rgba<u8>, a: f32| {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 || a <= 0.0 {
            return;
        }
        let d = c.get_pixel_mut(x as u32, y as u32);
        let a = a.min(1.0);
        for i in 0..3 {
            d[i] = (src[i] as f32 * a + d[i] as f32 * (1.0 - a)).round() as u8;
        }
        d[3] = d[3].max((a * 255.0) as u8);
    };
    if !wm.image.trim().is_empty() {
        let logo = open_raster(Path::new(wm.image.trim()), true)?.0;
        let lw = ((w as f32) * size_pct * 2.0 / 100.0).max(8.0) as u32;
        let lh = ((logo.height() as f32) * lw as f32 / logo.width().max(1) as f32).max(1.0) as u32;
        let logo = fast_resize(&logo, lw, lh).to_rgba8();
        for (ox, oy) in place(lw, lh) {
            for (x, y, p) in logo.enumerate_pixels() {
                blend(&mut canvas, ox + x as i64, oy + y as i64, *p, p[3] as f32 / 255.0 * opacity);
            }
        }
    }
    if !wm.text.trim().is_empty() {
        let (data, idx) = font_for(&wm.text).ok_or("no font found for the watermark text")?;
        let font = FontRef::try_from_slice_and_index(&data, idx).map_err(|_| "font could not be read")?;
        let px = (w.min(h) as f32 * size_pct / 100.0).max(8.0);
        let sf = font.as_scaled(PxScale::from(px));
        let color = parse_color(&wm.color, [255, 255, 255]);
        // lay out one line
        let mut glyphs = Vec::new();
        let mut x = 0.0f32;
        let mut prev = None;
        for ch in wm.text.chars() {
            let id = sf.glyph_id(ch);
            if let Some(p) = prev {
                x += sf.kern(p, id);
            }
            glyphs.push(id.with_scale_and_position(px, ab_glyph::point(x, sf.ascent())));
            x += sf.h_advance(id);
            prev = Some(id);
        }
        let tw = x.ceil().max(1.0) as u32;
        let th = (sf.ascent() - sf.descent()).ceil().max(1.0) as u32;
        let mut mask = vec![0f32; (tw * th) as usize];
        for g in glyphs {
            if let Some(o) = font.outline_glyph(g) {
                let b = o.px_bounds();
                o.draw(|gx, gy, cov| {
                    let (x, y) = (b.min.x as i64 + gx as i64, b.min.y as i64 + gy as i64);
                    if x >= 0 && y >= 0 && (x as u32) < tw && (y as u32) < th {
                        let i = (y as u32 * tw + x as u32) as usize;
                        mask[i] = mask[i].max(cov);
                    }
                });
            }
        }
        let shadow = Rgba([0, 0, 0, 255]);
        let fill = Rgba([color[0], color[1], color[2], 255]);
        let off = (px / 24.0).max(1.0) as i64;
        for (ox, oy) in place(tw, th) {
            for yy in 0..th {
                for xx in 0..tw {
                    let a = mask[(yy * tw + xx) as usize];
                    if a > 0.0 {
                        blend(&mut canvas, ox + xx as i64 + off, oy + yy as i64 + off, shadow, a * opacity * 0.45);
                    }
                }
            }
            for yy in 0..th {
                for xx in 0..tw {
                    let a = mask[(yy * tw + xx) as usize];
                    if a > 0.0 {
                        blend(&mut canvas, ox + xx as i64, oy + yy as i64, fill, a * opacity);
                    }
                }
            }
        }
    }
    let had_alpha = img.color().has_alpha();
    let out = DynamicImage::ImageRgba8(canvas);
    Ok(if had_alpha { out } else { DynamicImage::ImageRgb8(out.to_rgb8()) })
}

/// Puts transparent pixels on a solid background (for JPG, BMP...).
pub fn flatten(img: &DynamicImage, bg: [u8; 3]) -> DynamicImage {
    if !img.color().has_alpha() {
        return DynamicImage::ImageRgb8(img.to_rgb8());
    }
    let rgba = img.to_rgba8();
    let mut out = image::RgbImage::new(rgba.width(), rgba.height());
    for (o, p) in out.pixels_mut().zip(rgba.pixels()) {
        let a = p[3] as f32 / 255.0;
        for i in 0..3 {
            o[i] = (p[i] as f32 * a + bg[i] as f32 * (1.0 - a)).round() as u8;
        }
    }
    DynamicImage::ImageRgb8(out)
}

// ---------------------------------------------------------------- encoding

pub fn encode(img: &DynamicImage, format: &str, o: &ImageOptions, exif: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let q = if o.quality == 0 { 90 } else { o.quality.min(100) };
    let bg = parse_color(&o.background, [255, 255, 255]);
    let mut buf: Vec<u8> = Vec::new();
    let e = |x: image::ImageError| format!("cannot write image: {x}");
    match format {
        "jpg" => {
            let flat = flatten(img, bg).to_rgb8();
            let mut enc = codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, q);
            if o.dpi > 0 {
                enc.set_pixel_density(codecs::jpeg::PixelDensity::dpi(o.dpi.min(65535) as u16));
            }
            enc.encode_image(&flat).map_err(e)?;
        }
        "png" => {
            let level = match o.png_level {
                0..=1 => codecs::png::CompressionType::Fast,
                2..=4 => codecs::png::CompressionType::Default,
                _ => codecs::png::CompressionType::Best,
            };
            let enc = codecs::png::PngEncoder::new_with_quality(&mut buf, level, codecs::png::FilterType::Adaptive);
            write_dyn(enc, img)?;
            if o.dpi > 0 {
                buf = set_png_dpi(buf, o.dpi)?;
            }
        }
        "webp" => {
            let rgba = img.to_rgba8();
            let enc = webp::Encoder::from_rgba(&rgba, rgba.width(), rgba.height());
            let mem = if q >= 100 { enc.encode_lossless() } else { enc.encode(q as f32) };
            buf = mem.to_vec();
        }
        "avif" => {
            let enc = codecs::avif::AvifEncoder::new_with_speed_quality(&mut buf, 6, q);
            let rgba = DynamicImage::ImageRgba8(img.to_rgba8());
            rgba.write_with_encoder(enc).map_err(e)?;
        }
        "gif" => {
            let mut enc = codecs::gif::GifEncoder::new_with_speed(&mut buf, 10);
            enc.encode_frame(image::Frame::new(img.to_rgba8())).map_err(e)?;
        }
        "bmp" => {
            let flat = if img.color().has_alpha() { DynamicImage::ImageRgba8(img.to_rgba8()) } else { DynamicImage::ImageRgb8(img.to_rgb8()) };
            flat.write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Bmp).map_err(e)?;
        }
        "tiff" => {
            let x = if img.color().has_alpha() { DynamicImage::ImageRgba8(img.to_rgba8()) } else { DynamicImage::ImageRgb8(img.to_rgb8()) };
            x.write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Tiff).map_err(e)?;
        }
        "tga" => {
            DynamicImage::ImageRgba8(img.to_rgba8()).write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Tga).map_err(e)?;
        }
        "qoi" => {
            DynamicImage::ImageRgba8(img.to_rgba8()).write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Qoi).map_err(e)?;
        }
        "ico" => {
            // icons hold several sizes; 256 is the largest Windows uses
            let sizes = [256u32, 128, 64, 48, 32, 16];
            let side = img.width().max(img.height());
            let frames: Vec<codecs::ico::IcoFrame> = sizes
                .iter()
                .filter(|s| **s <= side.max(16))
                .map(|&s| {
                    let sq = square(img, s);
                    codecs::ico::IcoFrame::as_png(sq.as_raw(), s, s, image::ExtendedColorType::Rgba8).map_err(e)
                })
                .collect::<Result<_, _>>()?;
            codecs::ico::IcoEncoder::new(&mut buf).encode_images(&frames).map_err(e)?;
        }
        "exr" => {
            DynamicImage::ImageRgba32F(img.to_rgba32f()).write_to(&mut Cursor::new(&mut buf), image::ImageFormat::OpenExr).map_err(e)?;
        }
        "hdr" => {
            let rgb = img.to_rgb32f();
            let enc = codecs::hdr::HdrEncoder::new(&mut buf);
            enc.encode(rgb.pixels().map(|p| *p).collect::<Vec<_>>().as_slice(), rgb.width() as usize, rgb.height() as usize).map_err(e)?;
        }
        "dds" => buf = encode_dds(img, &o.dds_format)?,
        other => return Err(format!("cannot write format: {other}")),
    }
    if let Some(ex) = exif.filter(|_| o.keep_exif) {
        buf = put_exif(buf, format, ex);
    }
    Ok(buf)
}

fn write_dyn<E: ImageEncoder>(enc: E, img: &DynamicImage) -> Result<(), String> {
    let (w, h) = img.dimensions();
    let r = if img.color().has_alpha() {
        let x = img.to_rgba8();
        enc.write_image(x.as_raw(), w, h, image::ExtendedColorType::Rgba8)
    } else {
        let x = img.to_rgb8();
        enc.write_image(x.as_raw(), w, h, image::ExtendedColorType::Rgb8)
    };
    r.map_err(|e| format!("cannot write image: {e}"))
}

fn square(img: &DynamicImage, s: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let k = s as f32 / w.max(h) as f32;
    let (nw, nh) = (((w as f32) * k).round().max(1.0) as u32, ((h as f32) * k).round().max(1.0) as u32);
    let r = fast_resize(&DynamicImage::ImageRgba8(img.to_rgba8()), nw, nh).to_rgba8();
    let mut c = RgbaImage::new(s, s);
    image::imageops::overlay(&mut c, &r, ((s - nw) / 2) as i64, ((s - nh) / 2) as i64);
    c
}

fn set_png_dpi(buf: Vec<u8>, dpi: u32) -> Result<Vec<u8>, String> {
    let mut png = img_parts::png::Png::from_bytes(buf.into()).map_err(|e| e.to_string())?;
    let ppm = ((dpi as f64) / 0.0254).round() as u32;
    let mut d = Vec::with_capacity(9);
    d.extend_from_slice(&ppm.to_be_bytes());
    d.extend_from_slice(&ppm.to_be_bytes());
    d.push(1);
    png.remove_chunks_by_type(*b"pHYs");
    // pHYs must come before IDAT; index 1 = right after IHDR
    png.chunks_mut().insert(1, img_parts::png::PngChunk::new(*b"pHYs", d.into()));
    let mut out = Vec::new();
    png.encoder().write_to(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

fn put_exif(buf: Vec<u8>, format: &str, exif: &[u8]) -> Vec<u8> {
    use img_parts::ImageEXIF;
    let b: img_parts::Bytes = buf.clone().into();
    let ex = img_parts::Bytes::copy_from_slice(exif);
    let mut out = Vec::new();
    let ok = match format {
        "jpg" => img_parts::jpeg::Jpeg::from_bytes(b).map(|mut j| {
            j.set_exif(Some(ex));
            j.encoder().write_to(&mut out).is_ok()
        }),
        "png" => img_parts::png::Png::from_bytes(b).map(|mut j| {
            j.set_exif(Some(ex));
            j.encoder().write_to(&mut out).is_ok()
        }),
        "webp" => img_parts::webp::WebP::from_bytes(b).map(|mut j| {
            j.set_exif(Some(ex));
            j.encoder().write_to(&mut out).is_ok()
        }),
        _ => return buf,
    };
    if matches!(ok, Ok(true)) { out } else { buf }
}

/// Removes EXIF/XMP/ICC/comments without re-encoding (JPG, PNG, WEBP). Pixels stay bit-identical.
pub fn strip_metadata_lossless(bytes: &[u8], ext: &str) -> Result<Vec<u8>, String> {
    use img_parts::{ImageEXIF, ImageICC};
    let b = img_parts::Bytes::copy_from_slice(bytes);
    let mut out = Vec::new();
    match ext {
        "jpg" => {
            let mut j = img_parts::jpeg::Jpeg::from_bytes(b).map_err(|e| e.to_string())?;
            j.set_exif(None);
            j.set_icc_profile(None);
            // APP1 (XMP), APP12/13 (Photoshop/IPTC), COM
            j.segments_mut().retain(|s| !matches!(s.marker(), 0xE1 | 0xEC | 0xED | 0xFE));
            j.encoder().write_to(&mut out).map_err(|e| e.to_string())?;
        }
        "png" => {
            let mut p = img_parts::png::Png::from_bytes(b).map_err(|e| e.to_string())?;
            p.set_exif(None);
            p.set_icc_profile(None);
            p.chunks_mut().retain(|c| !matches!(&c.kind(), b"tEXt" | b"zTXt" | b"iTXt" | b"tIME" | b"eXIf"));
            p.encoder().write_to(&mut out).map_err(|e| e.to_string())?;
        }
        "webp" => {
            let mut p = img_parts::webp::WebP::from_bytes(b).map_err(|e| e.to_string())?;
            p.set_exif(None);
            p.set_icc_profile(None);
            p.remove_chunks_by_id(*b"XMP ");
            p.encoder().write_to(&mut out).map_err(|e| e.to_string())?;
        }
        _ => return Err("lossless clean works for JPG, PNG and WEBP".into()),
    }
    Ok(out)
}

fn encode_dds(img: &DynamicImage, fmt: &str) -> Result<Vec<u8>, String> {
    use ddsfile::{AlphaMode, D3D10ResourceDimension, Dds, DxgiFormat, NewDxgiParams};
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let (dxgi, tex) = match fmt {
        "bc3" | "" => (DxgiFormat::BC3_UNorm, Some(texpresso::Format::Bc3)),
        "bc1" => (DxgiFormat::BC1_UNorm, Some(texpresso::Format::Bc1)),
        "bc5" => (DxgiFormat::BC5_UNorm, Some(texpresso::Format::Bc5)),
        "rgba" => (DxgiFormat::R8G8B8A8_UNorm, None),
        o => return Err(format!("unknown DDS format {o}")),
    };
    let mut dds = Dds::new_dxgi(NewDxgiParams {
        height: h,
        width: w,
        depth: None,
        format: dxgi,
        mipmap_levels: Some(1),
        array_layers: None,
        caps2: None,
        is_cubemap: false,
        resource_dimension: D3D10ResourceDimension::Texture2D,
        alpha_mode: AlphaMode::Straight,
    })
    .map_err(|e| e.to_string())?;
    let data = match tex {
        Some(f) => {
            let mut out = vec![0u8; f.compressed_size(w as usize, h as usize)];
            f.compress(rgba.as_raw(), w as usize, h as usize, texpresso::Params { algorithm: texpresso::Algorithm::IterativeClusterFit, ..Default::default() }, &mut out);
            out
        }
        None => rgba.into_raw(),
    };
    dds.data = data;
    let mut out = Vec::new();
    dds.write(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

// ---------------------------------------------------------------- compare & thumbnails

#[derive(Debug, Serialize)]
pub struct Comparison {
    pub a: (u32, u32),
    pub b: (u32, u32),
    pub identical: bool,
    /// share of pixels that differ visibly (0..1)
    pub changed: f64,
    /// peak signal-to-noise ratio in dB (inf = identical)
    pub psnr: f64,
    /// structural similarity 0..1 (1 = same)
    pub ssim: f64,
    /// PNG data URL highlighting differences in red
    pub diff: String,
}

pub fn compare(a: &Path, b: &Path, magick: Option<&Path>) -> Result<Comparison, String> {
    let ia = load(a, magick, None)?.img;
    let ib = load(b, magick, None)?.img;
    let (da, db) = (ia.dimensions(), ib.dimensions());
    // compare at a bounded size so huge photos stay fast
    let (cw, ch) = {
        let k = (1600.0 / da.0.max(da.1) as f64).min(1.0);
        (((da.0 as f64) * k).round().max(1.0) as u32, ((da.1 as f64) * k).round().max(1.0) as u32)
    };
    let pa = if (cw, ch) == da { ia.to_rgba8() } else { fast_resize(&ia, cw, ch).to_rgba8() };
    let pb = if (cw, ch) == db { ib.to_rgba8() } else { fast_resize(&ib, cw, ch).to_rgba8() };
    let mut mse = 0f64;
    let mut changed = 0u64;
    let mut diff = RgbaImage::new(cw, ch);
    let lum = |p: &Rgba<u8>| 0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64;
    let (mut la, mut lb) = (Vec::with_capacity((cw * ch) as usize), Vec::with_capacity((cw * ch) as usize));
    for ((x, y, p), q) in pa.enumerate_pixels().zip(pb.pixels()) {
        let mut d = 0i32;
        for i in 0..4 {
            let e = p[i] as f64 - q[i] as f64;
            mse += e * e;
            d = d.max((p[i] as i32 - q[i] as i32).abs());
        }
        let g = (lum(p) * 0.35) as u8;
        if d > 8 {
            changed += 1;
            diff.put_pixel(x, y, Rgba([255, g / 2, g / 2, 255]));
        } else {
            diff.put_pixel(x, y, Rgba([g, g, g, 255]));
        }
        la.push(lum(p));
        lb.push(lum(q));
    }
    let n = (cw as f64) * (ch as f64);
    mse /= n * 4.0;
    let psnr = if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0f64 * 255.0 / mse).log10() };
    let ssim = ssim_global(&la, &lb, cw as usize, ch as usize);
    let identical = da == db && mse == 0.0;
    Ok(Comparison { a: da, b: db, identical, changed: changed as f64 / n, psnr, ssim, diff: data_url(&DynamicImage::ImageRgba8(diff), 900)? })
}

/// Mean SSIM over 8x8 windows on luminance.
fn ssim_global(a: &[f64], b: &[f64], w: usize, h: usize) -> f64 {
    let (c1, c2) = ((0.01f64 * 255.0).powi(2), (0.03f64 * 255.0).powi(2));
    let mut total = 0.0;
    let mut cnt = 0.0;
    let step = 8;
    let mut y = 0;
    while y + step <= h.max(step) && y < h {
        let mut x = 0;
        while x < w {
            let (x1, y1) = ((x + step).min(w), (y + step).min(h));
            let mut s = [0f64; 5];
            let mut k = 0f64;
            for yy in y..y1 {
                for xx in x..x1 {
                    let (p, q) = (a[yy * w + xx], b[yy * w + xx]);
                    s[0] += p;
                    s[1] += q;
                    s[2] += p * p;
                    s[3] += q * q;
                    s[4] += p * q;
                    k += 1.0;
                }
            }
            let (ma, mb) = (s[0] / k, s[1] / k);
            let va = s[2] / k - ma * ma;
            let vb = s[3] / k - mb * mb;
            let cov = s[4] / k - ma * mb;
            total += ((2.0 * ma * mb + c1) * (2.0 * cov + c2)) / ((ma * ma + mb * mb + c1) * (va + vb + c2));
            cnt += 1.0;
            x += step;
        }
        y += step;
    }
    if cnt == 0.0 { 1.0 } else { (total / cnt).clamp(-1.0, 1.0) }
}

pub fn data_url(img: &DynamicImage, max_side: u32) -> Result<String, String> {
    use base64::Engine;
    let (w, h) = img.dimensions();
    let small = if w.max(h) > max_side { img.thumbnail(max_side, max_side) } else { img.clone() };
    let mut buf = Vec::new();
    small.write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(buf)))
}

pub fn thumbnail(path: &Path, size: u32, magick: Option<&Path>) -> Result<String, String> {
    let det = security::detect(path).map_err(|e| e.to_string())?;
    let img = if det.real_ext == "svg" { load_svg(path, size.max(64))? } else { load(path, magick, None)?.img };
    data_url(&img, size.clamp(32, 2048))
}

// ---------------------------------------------------------------- the job

#[derive(Debug, Serialize)]
pub struct ImageResult {
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub size_before: u64,
    pub size_after: u64,
}

pub fn output_path(src: &Path, out_dir: &str, default_dir: &str, ext: &str, suffix: &str) -> Result<PathBuf, String> {
    let dir = if !out_dir.trim().is_empty() {
        PathBuf::from(out_dir.trim())
    } else if !default_dir.trim().is_empty() {
        PathBuf::from(default_dir.trim())
    } else {
        src.parent().map(Path::to_path_buf).ok_or("no folder")?
    };
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create output folder: {e}"))?;
    let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "output".into());
    Ok(security::unique_output(&dir, &format!("{stem}{suffix}"), ext, Some(src)))
}

/// Writes through a temp file in the same folder, then renames: a crash never leaves a half file.
pub fn write_atomic(dest: &Path, data: &[u8]) -> Result<(), String> {
    let tmp = dest.with_extension(format!("{}.part", dest.extension().and_then(|e| e.to_str()).unwrap_or("tmp")));
    {
        let f = std::fs::File::create(&tmp).map_err(|e| format!("cannot write {}: {e}", dest.display()))?;
        let mut w = BufWriter::new(f);
        w.write_all(data).map_err(|e| e.to_string())?;
        w.flush().map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, dest).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

pub fn convert_one(src: &Path, o: &ImageOptions, default_dir: &str, scratch: Option<&Path>, ctx: Option<&JobCtx>) -> Result<(PathBuf, ImageResult), String> {
    let step = |p: f32, s: &str| {
        if let Some(c) = ctx {
            c.progress(p, s);
        }
    };
    let check = || ctx.map(|c| c.check()).unwrap_or(Ok(()));
    let size_before = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    step(0.05, "reading");
    let det = security::detect(src).map_err(|e| e.to_string())?;
    let src_ext = if det.real_ext.is_empty() { det.name_ext.clone() } else { det.real_ext.clone() };
    let format = if o.format.is_empty() || o.format == "same" { ext_for(&src_ext).to_string() } else { ext_for(&o.format).to_string() };
    if !WRITE_FORMATS.contains(&format.as_str()) {
        return Err(format!("cannot write format: {format}"));
    }
    // metadata-only clean: no re-encode, nothing else touched
    let untouched = o.resize.mode.is_empty() || o.resize.mode == "none";
    if format == src_ext && untouched && o.crop.is_empty() && o.rotate % 360 == 0 && !o.flip_h && !o.flip_v && o.dpi == 0 && o.watermark.is_none() && !o.keep_exif && o.quality == 0 && matches!(format.as_str(), "jpg" | "png" | "webp") {
        let bytes = std::fs::read(src).map_err(|e| e.to_string())?;
        let out = strip_metadata_lossless(&bytes, &format)?;
        let dest = output_path(src, &o.output_dir, default_dir, &format, if o.suffix.is_empty() { "-clean" } else { &o.suffix })?;
        write_atomic(&dest, &out)?;
        let (w, h) = image::image_dimensions(&dest).unwrap_or((0, 0));
        return Ok((dest, ImageResult { width: w, height: h, format, size_before, size_after: out.len() as u64 }));
    }
    let keep_raw_orientation = o.keep_exif;
    let loaded = if keep_raw_orientation && !matches!(src_ext.as_str(), "svg" | "dds" | "heic" | "heif" | "avif") {
        let (img, _) = open_raster(src, false)?;
        Loaded { img, exif: std::fs::read(src).ok().and_then(|b| read_exif(&b, &src_ext)), real_ext: src_ext.clone() }
    } else {
        load(src, o.magick.as_deref(), scratch)?
    };
    check()?;
    step(0.35, "processing");
    let mut img = loaded.img;
    img = crop(img, &o.crop)?;
    img = rotate_flip(img, o.rotate, o.flip_h, o.flip_v);
    img = resize(img, &o.resize);
    if let Some(wm) = &o.watermark {
        if !wm.text.trim().is_empty() || !wm.image.trim().is_empty() {
            img = watermark(img, wm)?;
        }
    }
    check()?;
    step(0.6, "encoding");
    let data = encode(&img, &format, o, loaded.exif.as_deref())?;
    check()?;
    let dest = output_path(src, &o.output_dir, default_dir, &format, &o.suffix)?;
    write_atomic(&dest, &data)?;
    step(0.98, "saving");
    Ok((dest, ImageResult { width: img.width(), height: img.height(), format, size_before, size_after: data.len() as u64 }))
}

pub fn task(src: PathBuf, o: ImageOptions, default_dir: String) -> impl FnMut(&JobCtx) -> Result<TaskOutput, String> + Send + 'static {
    move |ctx: &JobCtx| {
        let scratch = ctx.temp_dir()?;
        let (dest, r) = convert_one(&src, &o, &default_dir, Some(&scratch), Some(ctx))?;
        Ok(TaskOutput { output: dest.display().to_string(), bytes_out: r.size_after, result: serde_json::to_value(&r).map_err(|e| e.to_string())? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(w: u32, h: u32, alpha: bool) -> DynamicImage {
        let mut im = RgbaImage::new(w, h);
        for (x, y, p) in im.enumerate_pixels_mut() {
            *p = Rgba([(x * 255 / w.max(1)) as u8, (y * 255 / h.max(1)) as u8, 128, if alpha && x < w / 2 { 0 } else { 255 }]);
        }
        DynamicImage::ImageRgba8(im)
    }

    fn opts(fmt: &str) -> ImageOptions {
        ImageOptions { format: fmt.into(), quality: 85, ..Default::default() }
    }

    #[test]
    fn every_write_format_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src.png");
        sample(64, 48, true).save(&src).unwrap();
        for f in WRITE_FORMATS {
            let (dest, r) = convert_one(&src, &opts(f), "", None, None).unwrap_or_else(|e| panic!("{f}: {e}"));
            assert!(dest.exists(), "{f}");
            assert_eq!(dest.extension().unwrap(), *f);
            let det = security::detect(&dest).unwrap();
            assert!(!det.mismatch, "{f}: written content is {:?}", det);
            if *f == "avif" {
                // decoding AVIF needs ImageMagick; the file type check above is enough here
                continue;
            }
            // read it back with our own loader
            let back = load(&dest, None, None).unwrap_or_else(|e| panic!("{f} reload: {e}")).img;
            if *f == "ico" {
                assert_eq!(back.width(), 64.max(16).min(256).max(back.width()));
            } else {
                assert_eq!((back.width(), back.height()), (64, 48), "{f}");
            }
            assert_eq!((r.width, r.height), (64, 48));
        }
    }

    #[test]
    fn never_overwrites_source() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.png");
        sample(10, 10, false).save(&src).unwrap();
        let before = std::fs::read(&src).unwrap();
        let (dest, _) = convert_one(&src, &opts("png"), "", None, None).unwrap();
        assert_ne!(dest, src);
        assert_eq!(std::fs::read(&src).unwrap(), before);
    }

    #[test]
    fn resize_modes() {
        let im = sample(400, 200, false);
        let r = |mode: &str, w, h, p| resize(im.clone(), &Resize { mode: mode.into(), width: w, height: h, percent: p, no_upscale: false }).dimensions();
        assert_eq!(r("percent", 0, 0, 50.0), (200, 100));
        assert_eq!(r("fit", 100, 100, 0.0), (100, 50));
        assert_eq!(r("exact", 30, 40, 0.0), (30, 40));
        assert_eq!(r("width", 100, 0, 0.0), (100, 50));
        assert_eq!(r("height", 0, 50, 0.0), (100, 50));
        let nu = resize(im.clone(), &Resize { mode: "percent".into(), percent: 300.0, no_upscale: true, ..Default::default() });
        assert_eq!(nu.dimensions(), (400, 200));
    }

    #[test]
    fn crop_rotate_flip() {
        let im = sample(400, 200, false);
        assert_eq!(crop(im.clone(), "1:1").unwrap().dimensions(), (200, 200));
        assert_eq!(crop(im.clone(), "10,10,50,20").unwrap().dimensions(), (50, 20));
        assert!(crop(im.clone(), "500,0,10,10").is_err());
        assert_eq!(rotate_flip(im.clone(), 90, false, false).dimensions(), (200, 400));
        let f = rotate_flip(im.clone(), 0, true, false).to_rgba8();
        assert_eq!(f.get_pixel(0, 0), im.to_rgba8().get_pixel(399, 0));
    }

    #[test]
    fn jpeg_flattens_alpha_onto_background() {
        let im = sample(20, 20, true);
        let o = ImageOptions { background: "#ff0000".into(), quality: 100, ..Default::default() };
        let data = encode(&im, "jpg", &o, None).unwrap();
        let back = image::load_from_memory(&data).unwrap().to_rgb8();
        let p = back.get_pixel(2, 10);
        assert!(p[0] > 200 && p[1] < 60, "{p:?}");
    }

    #[test]
    fn dpi_is_written() {
        let im = sample(10, 10, false);
        let o = ImageOptions { dpi: 300, ..Default::default() };
        let jpg = encode(&im, "jpg", &o, None).unwrap();
        // JFIF density: units=1 (dpi), 300 = 0x012C
        let i = jpg.windows(5).position(|w| w == b"JFIF\0").unwrap();
        assert_eq!(&jpg[i + 7..i + 12], &[1, 1, 0x2C, 1, 0x2C]);
        let png = encode(&im, "png", &o, None).unwrap();
        let i = png.windows(4).position(|w| w == b"pHYs").unwrap();
        assert_eq!(u32::from_be_bytes(png[i + 4..i + 8].try_into().unwrap()), 11811);
        assert!(image::load_from_memory(&png).is_ok());
    }

    #[test]
    fn exif_kept_or_stripped() {
        let dir = tempfile::tempdir().unwrap();
        // tiny EXIF block: "Exif\0\0" + TIFF header with 0 IFD entries
        let exif: Vec<u8> = b"II*\0\x08\0\0\0\0\0\0\0\0\0".to_vec();
        let im = sample(16, 16, false);
        let jpg = encode(&im, "jpg", &ImageOptions { keep_exif: true, ..Default::default() }, Some(&exif)).unwrap();
        let p = dir.path().join("x.jpg");
        std::fs::write(&p, &jpg).unwrap();
        assert!(read_exif(&jpg, "jpg").is_some());
        let clean = strip_metadata_lossless(&jpg, "jpg").unwrap();
        assert!(read_exif(&clean, "jpg").is_none());
        assert!(image::load_from_memory(&clean).is_ok());
        // metadata-only job keeps pixels identical
        let o = ImageOptions { format: "same".into(), ..Default::default() };
        let (dest, _) = convert_one(&p, &o, "", None, None).unwrap();
        assert!(dest.file_name().unwrap().to_string_lossy().contains("-clean"));
        assert_eq!(image::open(&dest).unwrap().to_rgb8(), image::open(&p).unwrap().to_rgb8());
    }

    #[test]
    fn svg_and_dds_decode() {
        let dir = tempfile::tempdir().unwrap();
        let svg = dir.path().join("c.svg");
        std::fs::write(&svg, r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50"><rect width="100" height="50" fill="#00ff00"/></svg>"##).unwrap();
        let im = load(&svg, None, None).unwrap().img;
        assert_eq!(im.width() / im.height(), 2);
        assert_eq!(im.to_rgba8().get_pixel(5, 5)[1], 255);
        for f in ["bc1", "bc3", "bc5", "rgba"] {
            let data = encode(&sample(32, 32, true), "dds", &ImageOptions { dds_format: f.into(), ..Default::default() }, None).unwrap();
            let p = dir.path().join(format!("t-{f}.dds"));
            std::fs::write(&p, data).unwrap();
            let back = load_dds(&p).unwrap_or_else(|e| panic!("{f}: {e}"));
            assert_eq!(back.dimensions(), (32, 32));
        }
    }

    #[test]
    fn heic_without_imagemagick_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.heic");
        // ftyp heic box
        let mut b = vec![0, 0, 0, 24];
        b.extend_from_slice(b"ftypheic\0\0\0\0mif1heic");
        b.resize(64, 0);
        std::fs::write(&p, b).unwrap();
        let e = load(&p, None, None).err().unwrap();
        assert!(e.starts_with("need_engine:imagemagick"), "{e}");
    }

    #[test]
    fn watermark_changes_pixels() {
        let im = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(300, 200, image::Rgb([20, 20, 20])));
        let w = Watermark { text: "Aditech ทดสอบ".into(), size: 10.0, opacity: 1.0, position: "center".into(), color: "#ffffff".into(), image: String::new() };
        let out = watermark(im.clone(), &w).unwrap().to_rgb8();
        let bright = out.pixels().filter(|p| p[0] > 200).count();
        assert!(bright > 100, "text pixels: {bright}");
    }

    #[test]
    fn comparison_metrics() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.png");
        let b = dir.path().join("b.png");
        let im = sample(100, 100, false);
        im.save(&a).unwrap();
        im.save(&b).unwrap();
        let c = compare(&a, &b, None).unwrap();
        assert!(c.identical && c.psnr.is_infinite() && (c.ssim - 1.0).abs() < 1e-9);
        let mut m = im.to_rgba8();
        for y in 0..50 {
            for x in 0..50 {
                m.put_pixel(x, y, Rgba([255, 0, 0, 255]));
            }
        }
        m.save(&b).unwrap();
        let c = compare(&a, &b, None).unwrap();
        assert!(!c.identical);
        assert!((c.changed - 0.25).abs() < 0.02, "{}", c.changed);
        assert!(c.ssim < 0.95 && c.psnr < 30.0);
        assert!(c.diff.starts_with("data:image/png;base64,"));
    }

    #[test]
    fn decompression_bomb_is_refused() {
        // PNG header claiming 100000 x 100000 pixels
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("bomb.png");
        let mut b = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
        b.extend_from_slice(b"IHDR");
        b.extend_from_slice(&100_000u32.to_be_bytes());
        b.extend_from_slice(&100_000u32.to_be_bytes());
        b.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        std::fs::write(&p, b).unwrap();
        assert!(load(&p, None, None).is_err());
    }
}
