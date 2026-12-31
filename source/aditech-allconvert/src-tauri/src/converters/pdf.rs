//! PDF tools. Rendering, page operations and image->PDF use PDFium (shipped next to the exe);
//! compression rewrites embedded images with lopdf.

use crate::converters::image::{fast_resize, output_path, write_atomic};
use crate::engine::jobs::{JobCtx, TaskOutput};
use pdfium_render::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static PDFIUM: OnceLock<Result<Pdfium, String>> = OnceLock::new();

fn lib_name() -> &'static str {
    if cfg!(windows) {
        "pdfium.dll"
    } else if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else {
        "libpdfium.so"
    }
}

/// PDFium is loaded once: from ALLCONVERT_PDFIUM, next to the exe, or the data folder's engines.
pub fn pdfium() -> Result<&'static Pdfium, String> {
    PDFIUM
        .get_or_init(|| {
            let mut c: Vec<PathBuf> = Vec::new();
            if let Ok(p) = std::env::var("ALLCONVERT_PDFIUM") {
                c.push(PathBuf::from(p));
            }
            if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
                c.push(d.join(lib_name()));
            }
            c.push(crate::data_dir().join("engines").join(lib_name()));
            for p in c {
                if p.is_file() {
                    return Pdfium::bind_to_library(&p).map(Pdfium::new).map_err(|e| format!("PDF engine failed to load: {e}"));
                }
            }
            Err("PDF engine (pdfium.dll) is missing next to AllConvert.exe — please re-download AllConvert".into())
        })
        .as_ref()
        .map_err(|e| e.clone())
}

fn open<'a>(p: &'a Pdfium, path: &Path, password: &str) -> Result<PdfDocument<'a>, String> {
    p.load_pdf_from_file(path, if password.is_empty() { None } else { Some(password) }).map_err(|e| match e {
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => "pdf_password".to_string(),
        other => format!("cannot open PDF: {other}"),
    })
}

/// "1-3, 5, 8-" (1-based, inclusive; empty = all) -> sorted 0-based indexes.
pub fn parse_pages(spec: &str, count: i32) -> Result<Vec<i32>, String> {
    let s = spec.trim();
    if s.is_empty() || s == "*" {
        return Ok((0..count).collect());
    }
    let mut v = Vec::new();
    for part in s.split([',', ';']) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => (a.trim(), b.trim()),
            None => (part, part),
        };
        let a: i32 = if a.is_empty() { 1 } else { a.parse().map_err(|_| format!("bad page range: {part}"))? };
        let b: i32 = if b.is_empty() { count } else { b.parse().map_err(|_| format!("bad page range: {part}"))? };
        if a == 0 || b == 0 || a > b || b > count {
            return Err(format!("pages {part} are outside 1-{count}"));
        }
        v.extend((a - 1)..b);
    }
    v.sort_unstable();
    v.dedup();
    if v.is_empty() {
        return Err("no pages selected".into());
    }
    Ok(v)
}

pub fn page_count(path: &Path, password: &str) -> Result<i32, String> {
    let p = pdfium()?;
    Ok(open(p, path, password)?.pages().len())
}

pub fn render_page(path: &Path, index: i32, dpi: f32, password: &str) -> Result<image::DynamicImage, String> {
    let p = pdfium()?;
    let doc = open(p, path, password)?;
    let page = doc.pages().get(index).map_err(|e| e.to_string())?;
    render(&page, dpi)
}

fn render(page: &PdfPage, dpi: f32) -> Result<image::DynamicImage, String> {
    let scale = dpi / 72.0;
    // keep renders under ~120 megapixels
    let px = page.width().value * scale * page.height().value * scale;
    let scale = if px > 120e6 { scale * (120e6 / px).sqrt() } else { scale };
    let cfg = PdfRenderConfig::new().scale_page_by_factor(scale).render_form_data(true).set_clear_color(PdfColor::WHITE);
    page.render_with_config(&cfg).map_err(|e| e.to_string())?.as_image().map_err(|e| e.to_string())
}

pub fn thumbnail(path: &Path, size: u32) -> Result<String, String> {
    let img = render_page(path, 0, 72.0 * (size as f32 / 600.0).max(0.2), "")?;
    crate::converters::image::data_url(&img, size)
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct PdfOptions {
    /// "to_images" | "merge" | "split" | "extract" | "rotate" | "compress" | "images_to_pdf" | "text" | "ocr" | "info"
    pub op: String,
    pub pages: String,
    pub password: String,
    /// to_images
    pub format: String,
    pub dpi: u32,
    /// rotate: 90 / 180 / 270
    pub degrees: u32,
    /// split: "each" | "ranges" (uses `pages`, one file per comma part) | "every" (n pages per file)
    pub split_mode: String,
    pub every: i32,
    /// compress / images_to_pdf: JPEG quality and longest image side
    pub quality: u8,
    pub max_side: u32,
    /// images_to_pdf: "fit" | "a4" | "letter"; margin in mm
    pub page_size: String,
    pub margin_mm: f32,
    /// ocr: tesseract languages, e.g. "eng+tha"
    pub ocr_lang: String,
    pub output_dir: String,
    pub suffix: String,
    /// resolved by the command layer
    #[serde(skip)]
    pub tesseract: Option<PathBuf>,
}

#[derive(Debug, Serialize, Default)]
pub struct PdfResult {
    pub files: Vec<String>,
    pub pages: i32,
    pub size_before: u64,
    pub size_after: u64,
}

fn rotation(deg: u32) -> PdfPageRenderRotation {
    match deg % 360 {
        90 => PdfPageRenderRotation::Degrees90,
        180 => PdfPageRenderRotation::Degrees180,
        270 => PdfPageRenderRotation::Degrees270,
        _ => PdfPageRenderRotation::None,
    }
}

fn add_deg(cur: PdfPageRenderRotation, deg: u32) -> PdfPageRenderRotation {
    let c = match cur {
        PdfPageRenderRotation::None => 0,
        PdfPageRenderRotation::Degrees90 => 90,
        PdfPageRenderRotation::Degrees180 => 180,
        PdfPageRenderRotation::Degrees270 => 270,
    };
    rotation(c + deg)
}

fn save(doc: &PdfDocument, dest: &Path) -> Result<u64, String> {
    let bytes = doc.save_to_bytes().map_err(|e| format!("cannot save PDF: {e}"))?;
    write_atomic(dest, &bytes)?;
    Ok(bytes.len() as u64)
}

fn stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "document".into())
}

/// Copies the selected pages of `src` into a new document.
fn subset<'a>(p: &'a Pdfium, src: &PdfDocument, pages: &[i32]) -> Result<PdfDocument<'a>, String> {
    let mut out = p.create_new_pdf().map_err(|e| e.to_string())?;
    // copy contiguous runs at once
    let mut i = 0;
    while i < pages.len() {
        let start = pages[i];
        let mut end = start;
        while i + 1 < pages.len() && pages[i + 1] == end + 1 {
            i += 1;
            end += 1;
        }
        let at = out.pages().len();
        out.pages_mut().copy_page_range_from_document(src, start..=end, at).map_err(|e| e.to_string())?;
        i += 1;
    }
    Ok(out)
}

pub fn run_single(src: &Path, o: &PdfOptions, default_dir: &str, ctx: Option<&JobCtx>) -> Result<PdfResult, String> {
    let step = |x: f32, s: &str| {
        if let Some(c) = ctx {
            c.progress(x, s);
        }
    };
    let check = || ctx.map(|c| c.check()).unwrap_or(Ok(()));
    let p = pdfium()?;
    let size_before = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    let doc = open(p, src, &o.password)?;
    let count = doc.pages().len();
    let mut r = PdfResult { pages: count, size_before, ..Default::default() };
    let suffix = |def: &str| if o.suffix.is_empty() { def.to_string() } else { o.suffix.clone() };
    match o.op.as_str() {
        "to_images" => {
            let pages = parse_pages(&o.pages, count)?;
            let fmt = if o.format.is_empty() { "png".to_string() } else { o.format.clone() };
            let dpi = if o.dpi == 0 { 150 } else { o.dpi.clamp(36, 1200) } as f32;
            // one folder per PDF keeps pages together
            let folder = output_path(src, &o.output_dir, default_dir, "", "-pages")?;
            let folder = folder.with_extension("");
            std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            let io = crate::converters::image::ImageOptions { format: fmt.clone(), quality: if o.quality == 0 { 90 } else { o.quality }, dpi: dpi as u32, ..Default::default() };
            let digits = count.to_string().len();
            for (n, &i) in pages.iter().enumerate() {
                check()?;
                step(0.05 + 0.9 * n as f32 / pages.len() as f32, "rendering");
                let page = doc.pages().get(i).map_err(|e| e.to_string())?;
                let img = render(&page, dpi)?;
                let data = crate::converters::image::encode(&img, &fmt, &io, None)?;
                let dest = folder.join(format!("{}-{:0digits$}.{fmt}", stem(src), i + 1, digits = digits));
                write_atomic(&dest, &data)?;
                r.size_after += data.len() as u64;
                r.files.push(dest.display().to_string());
            }
        }
        "split" => {
            let groups: Vec<Vec<i32>> = match o.split_mode.as_str() {
                "ranges" => o.pages.split([',', ';']).filter(|s| !s.trim().is_empty()).map(|part| parse_pages(part, count)).collect::<Result<_, _>>()?,
                "every" => {
                    let n = o.every.max(1);
                    (0..count).collect::<Vec<_>>().chunks(n as usize).map(|c| c.to_vec()).collect()
                }
                _ => (0..count).map(|i| vec![i]).collect(),
            };
            for (k, g) in groups.iter().enumerate() {
                check()?;
                step(0.05 + 0.9 * k as f32 / groups.len() as f32, "writing");
                let part = subset(p, &doc, g)?;
                let label = if g.len() == 1 { format!("-p{}", g[0] + 1) } else { format!("-p{}-{}", g[0] + 1, g[g.len() - 1] + 1) };
                let dest = output_path(src, &o.output_dir, default_dir, "pdf", &label)?;
                r.size_after += save(&part, &dest)?;
                r.files.push(dest.display().to_string());
            }
        }
        "extract" => {
            let pages = parse_pages(&o.pages, count)?;
            let part = subset(p, &doc, &pages)?;
            let dest = output_path(src, &o.output_dir, default_dir, "pdf", &suffix("-extract"))?;
            r.size_after = save(&part, &dest)?;
            r.files.push(dest.display().to_string());
        }
        "rotate" => {
            let pages = parse_pages(&o.pages, count)?;
            let mut copy = subset(p, &doc, &(0..count).collect::<Vec<_>>())?;
            for i in pages {
                let mut pg = copy.pages_mut().get(i).map_err(|e| e.to_string())?;
                let cur = pg.rotation().unwrap_or(PdfPageRenderRotation::None);
                pg.set_rotation(add_deg(cur, o.degrees));
            }
            let dest = output_path(src, &o.output_dir, default_dir, "pdf", &suffix("-rotated"))?;
            r.size_after = save(&copy, &dest)?;
            r.files.push(dest.display().to_string());
        }
        "text" => {
            let pages = parse_pages(&o.pages, count)?;
            let mut out = String::new();
            for (n, &i) in pages.iter().enumerate() {
                check()?;
                step(0.05 + 0.9 * n as f32 / pages.len() as f32, "reading");
                let page = doc.pages().get(i).map_err(|e| e.to_string())?;
                out.push_str(&page.text().map_err(|e| e.to_string())?.all());
                out.push_str("\n\n");
            }
            let dest = output_path(src, &o.output_dir, default_dir, "txt", &o.suffix)?;
            write_atomic(&dest, out.as_bytes())?;
            r.size_after = out.len() as u64;
            r.files.push(dest.display().to_string());
        }
        "compress" => {
            drop(doc);
            step(0.1, "compressing");
            let dest = output_path(src, &o.output_dir, default_dir, "pdf", &suffix("-compressed"))?;
            let (after, _) = compress(src, &dest, if o.quality == 0 { 70 } else { o.quality }, if o.max_side == 0 { 1800 } else { o.max_side }, ctx)?;
            r.size_after = after;
            r.files.push(dest.display().to_string());
        }
        other => return Err(format!("unknown PDF operation: {other}")),
    }
    Ok(r)
}

/// Merges several PDFs (and images, placed one per page) into one file.
pub fn merge(srcs: &[PathBuf], o: &PdfOptions, default_dir: &str, ctx: Option<&JobCtx>) -> Result<PdfResult, String> {
    let p = pdfium()?;
    let mut out = p.create_new_pdf().map_err(|e| e.to_string())?;
    let mut r = PdfResult::default();
    for (k, s) in srcs.iter().enumerate() {
        if let Some(c) = ctx {
            c.check()?;
            c.progress(0.05 + 0.85 * k as f32 / srcs.len() as f32, "merging");
        }
        r.size_before += std::fs::metadata(s).map(|m| m.len()).unwrap_or(0);
        let det = crate::security::detect(s).map_err(|e| e.to_string())?;
        if det.real_ext == "pdf" {
            let d = open(p, s, &o.password).map_err(|e| format!("{}: {e}", s.display()))?;
            out.pages_mut().append(&d).map_err(|e| e.to_string())?;
        } else if det.category == crate::security::Category::Image {
            add_image_page(&mut out, s, o)?;
        } else {
            return Err(format!("{}: not a PDF or image", s.display()));
        }
    }
    r.pages = out.pages().len();
    let first = srcs.first().ok_or("no files")?;
    let dest = output_path(first, &o.output_dir, default_dir, "pdf", if o.suffix.is_empty() { "-merged" } else { &o.suffix })?;
    r.size_after = save(&out, &dest)?;
    r.files.push(dest.display().to_string());
    Ok(r)
}

/// Image(s) -> PDF, one page each.
pub fn images_to_pdf(srcs: &[PathBuf], o: &PdfOptions, default_dir: &str, ctx: Option<&JobCtx>) -> Result<PdfResult, String> {
    let p = pdfium()?;
    let mut out = p.create_new_pdf().map_err(|e| e.to_string())?;
    let mut r = PdfResult::default();
    for (k, s) in srcs.iter().enumerate() {
        if let Some(c) = ctx {
            c.check()?;
            c.progress(0.05 + 0.85 * k as f32 / srcs.len() as f32, "writing");
        }
        r.size_before += std::fs::metadata(s).map(|m| m.len()).unwrap_or(0);
        add_image_page(&mut out, s, o)?;
    }
    r.pages = out.pages().len();
    let first = srcs.first().ok_or("no files")?;
    let suffix = if srcs.len() > 1 && o.suffix.is_empty() { "-album" } else { &o.suffix };
    let dest = output_path(first, &o.output_dir, default_dir, "pdf", suffix)?;
    r.size_after = save(&out, &dest)?;
    r.files.push(dest.display().to_string());
    Ok(r)
}

fn add_image_page(doc: &mut PdfDocument, src: &Path, o: &PdfOptions) -> Result<(), String> {
    let loaded = crate::converters::image::load(src, None, None)?;
    let mut img = loaded.img;
    let max_side = if o.max_side == 0 { 3000 } else { o.max_side };
    if img.width().max(img.height()) > max_side {
        let k = max_side as f32 / img.width().max(img.height()) as f32;
        img = fast_resize(&img, (img.width() as f32 * k) as u32, (img.height() as f32 * k) as u32);
    }
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    let margin = PdfPoints::from_mm(o.margin_mm.max(0.0)).value;
    // page size: the image at 150 dpi, or a paper size (portrait/landscape follows the image)
    let (pw, ph) = match o.page_size.as_str() {
        "a4" => (595.28, 841.89),
        "letter" => (612.0, 792.0),
        _ => (iw * 72.0 / 150.0 + 2.0 * margin, ih * 72.0 / 150.0 + 2.0 * margin),
    };
    let (pw, ph) = if o.page_size != "fit" && !o.page_size.is_empty() && iw > ih { (ph, pw) } else { (pw, ph) };
    let (aw, ah) = (pw - 2.0 * margin, ph - 2.0 * margin);
    let k = (aw / iw).min(ah / ih);
    let (dw, dh) = (iw * k, ih * k);
    let (x, y) = ((pw - dw) / 2.0, (ph - dh) / 2.0);
    let mut page = doc.pages_mut().create_page_at_end(PdfPagePaperSize::Custom(PdfPoints::new(pw), PdfPoints::new(ph))).map_err(|e| e.to_string())?;
    // photos go in as JPEG (small); images with transparency keep it
    let quality = if o.quality == 0 { 88 } else { o.quality };
    let obj = if img.color().has_alpha() {
        let mut ob = PdfPageImageObject::new(doc, &img).map_err(|e| e.to_string())?;
        ob.scale(dw, dh).map_err(|e| e.to_string())?;
        ob
    } else {
        let mut jpg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, quality).encode_image(&img.to_rgb8()).map_err(|e| e.to_string())?;
        let mut ob = PdfPageImageObject::new_from_jpeg_reader(doc, std::io::Cursor::new(jpg)).map_err(|e| e.to_string())?;
        ob.scale(dw, dh).map_err(|e| e.to_string())?;
        ob
    };
    let mut obj = obj;
    obj.translate(PdfPoints::new(x), PdfPoints::new(y)).map_err(|e| e.to_string())?;
    page.objects_mut().add_image_object(obj).map_err(|e| e.to_string())?;
    Ok(())
}

/// Re-encodes large embedded images as JPEG and compresses every stream. Never returns a bigger file:
/// if nothing could be saved the original bytes are written.
pub fn compress(src: &Path, dest: &Path, quality: u8, max_side: u32, ctx: Option<&JobCtx>) -> Result<(u64, u32), String> {
    use lopdf::{Document, Object};
    let original = std::fs::read(src).map_err(|e| e.to_string())?;
    let mut doc = Document::load_mem(&original).map_err(|e| format!("cannot read PDF: {e}"))?;
    if doc.is_encrypted() {
        return Err("pdf_password".into());
    }
    let ids: Vec<_> = doc.objects.keys().cloned().collect();
    let mut changed = 0u32;
    for (n, id) in ids.iter().enumerate() {
        if let Some(c) = ctx {
            c.check()?;
            if n % 20 == 0 {
                c.progress(0.1 + 0.8 * n as f32 / ids.len().max(1) as f32, "compressing");
            }
        }
        let Some(Object::Stream(st)) = doc.objects.get_mut(id) else { continue };
        let is_image = st.dict.get(b"Subtype").ok().and_then(|s| s.as_name().ok()) == Some(b"Image".as_slice());
        if !is_image || st.dict.get(b"SMask").is_ok() || st.dict.get(b"Mask").is_ok() {
            continue;
        }
        let filter = st.dict.get(b"Filter").ok().and_then(|f| f.as_name().ok().map(|n| n.to_vec()).or_else(|| f.as_array().ok().and_then(|a| a.first()).and_then(|x| x.as_name().ok()).map(|n| n.to_vec())));
        let bpc = st.dict.get(b"BitsPerComponent").ok().and_then(|x| x.as_i64().ok()).unwrap_or(8);
        let w = st.dict.get(b"Width").ok().and_then(|x| x.as_i64().ok()).unwrap_or(0) as u32;
        let h = st.dict.get(b"Height").ok().and_then(|x| x.as_i64().ok()).unwrap_or(0) as u32;
        if w < 64 || h < 64 || bpc != 8 {
            continue;
        }
        let cs = st.dict.get(b"ColorSpace").ok().and_then(|c| c.as_name().ok()).map(|n| n.to_vec());
        let img = match filter.as_deref() {
            Some(b"DCTDecode") => image::load_from_memory_with_format(&st.content, image::ImageFormat::Jpeg).ok(),
            Some(b"FlateDecode") if matches!(cs.as_deref(), Some(b"DeviceRGB") | Some(b"DeviceGray")) && st.dict.get(b"DecodeParms").is_err() => {
                let raw = st.decompressed_content().ok();
                raw.and_then(|r| match cs.as_deref() {
                    Some(b"DeviceRGB") if r.len() == (w * h * 3) as usize => image::RgbImage::from_raw(w, h, r).map(image::DynamicImage::ImageRgb8),
                    Some(b"DeviceGray") if r.len() == (w * h) as usize => image::GrayImage::from_raw(w, h, r).map(image::DynamicImage::ImageLuma8),
                    _ => None,
                })
            }
            _ => None,
        };
        let Some(mut img) = img else { continue };
        if img.width().max(img.height()) > max_side {
            let k = max_side as f32 / img.width().max(img.height()) as f32;
            img = fast_resize(&img, ((img.width() as f32) * k).max(1.0) as u32, ((img.height() as f32) * k).max(1.0) as u32);
        }
        let gray = matches!(img, image::DynamicImage::ImageLuma8(_));
        let mut jpg = Vec::new();
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, quality.clamp(20, 95));
        let ok = if gray { enc.encode_image(&img.to_luma8()).is_ok() } else { enc.encode_image(&img.to_rgb8()).is_ok() };
        if !ok || jpg.len() >= st.content.len() {
            continue;
        }
        st.dict.set("Filter", Object::Name(b"DCTDecode".to_vec()));
        st.dict.remove(b"DecodeParms");
        st.dict.set("Width", img.width() as i64);
        st.dict.set("Height", img.height() as i64);
        st.dict.set("ColorSpace", Object::Name(if gray { b"DeviceGray".to_vec() } else { b"DeviceRGB".to_vec() }));
        st.dict.set("BitsPerComponent", 8);
        st.set_content(jpg);
        changed += 1;
    }
    doc.prune_objects();
    doc.delete_zero_length_streams();
    doc.compress();
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| format!("cannot save PDF: {e}"))?;
    let data = if out.len() < original.len() { out } else { original };
    write_atomic(dest, &data)?;
    Ok((data.len() as u64, changed))
}

pub fn task(src: PathBuf, o: PdfOptions, default_dir: String) -> impl FnMut(&JobCtx) -> Result<TaskOutput, String> + Send + 'static {
    move |ctx: &JobCtx| {
        let r = if o.op == "ocr" {
            crate::converters::ocr::ocr_pdf(&src, &o, &default_dir, Some(ctx))?
        } else {
            run_single(&src, &o, &default_dir, Some(ctx))?
        };
        Ok(TaskOutput { output: r.files.first().cloned().unwrap_or_default(), bytes_out: r.size_after, result: serde_json::to_value(&r).map_err(|e| e.to_string())? })
    }
}

pub fn multi_task(srcs: Vec<PathBuf>, o: PdfOptions, default_dir: String) -> impl FnMut(&JobCtx) -> Result<TaskOutput, String> + Send + 'static {
    move |ctx: &JobCtx| {
        let r = if o.op == "merge" { merge(&srcs, &o, &default_dir, Some(ctx))? } else { images_to_pdf(&srcs, &o, &default_dir, Some(ctx))? };
        Ok(TaskOutput { output: r.files.first().cloned().unwrap_or_default(), bytes_out: r.size_after, result: serde_json::to_value(&r).map_err(|e| e.to_string())? })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn have_pdfium() -> bool {
        pdfium().is_ok()
    }

    /// Builds an n-page PDF with one photo per page (via our own images_to_pdf).
    pub fn make_pdf(dir: &Path, name: &str, n: usize) -> PathBuf {
        let mut imgs = Vec::new();
        for i in 0..n {
            let p = dir.join(format!("{name}-src{i}.png"));
            let mut im = image::RgbImage::new(800, 600);
            for (x, y, px) in im.enumerate_pixels_mut() {
                *px = image::Rgb([(x % 256) as u8, (y % 256) as u8, (i * 60 % 256) as u8]);
            }
            im.save(&p).unwrap();
            imgs.push(p);
        }
        let o = PdfOptions { suffix: String::new(), ..Default::default() };
        let r = images_to_pdf(&imgs, &o, "", None).unwrap();
        let out = PathBuf::from(&r.files[0]);
        let dest = dir.join(format!("{name}.pdf"));
        std::fs::rename(out, &dest).unwrap();
        dest
    }

    #[test]
    fn page_ranges() {
        assert_eq!(parse_pages("", 3).unwrap(), vec![0, 1, 2]);
        assert_eq!(parse_pages("1-2, 2, 5-", 6).unwrap(), vec![0, 1, 4, 5]);
        assert!(parse_pages("4", 3).is_err());
        assert!(parse_pages("0", 3).is_err());
        assert!(parse_pages("x", 3).is_err());
    }

    #[test]
    fn pdf_operations_end_to_end() {
        if !have_pdfium() {
            eprintln!("skip: no pdfium");
            return;
        }
        let d = tempfile::tempdir().unwrap();
        let a = make_pdf(d.path(), "a", 3);
        let b = make_pdf(d.path(), "b", 2);
        assert_eq!(page_count(&a, "").unwrap(), 3);
        // merge
        let r = merge(&[a.clone(), b.clone()], &PdfOptions::default(), "", None).unwrap();
        assert_eq!(page_count(Path::new(&r.files[0]), "").unwrap(), 5);
        // split each
        let r = run_single(&a, &PdfOptions { op: "split".into(), ..Default::default() }, "", None).unwrap();
        assert_eq!(r.files.len(), 3);
        assert_eq!(page_count(Path::new(&r.files[1]), "").unwrap(), 1);
        // split ranges
        let r = run_single(&a, &PdfOptions { op: "split".into(), split_mode: "ranges".into(), pages: "1-2,3".into(), ..Default::default() }, "", None).unwrap();
        assert_eq!(r.files.len(), 2);
        assert_eq!(page_count(Path::new(&r.files[0]), "").unwrap(), 2);
        // extract
        let r = run_single(&a, &PdfOptions { op: "extract".into(), pages: "3".into(), ..Default::default() }, "", None).unwrap();
        assert_eq!(page_count(Path::new(&r.files[0]), "").unwrap(), 1);
        // rotate: rendered page becomes portrait (600x800 at 72dpi-ish)
        let r = run_single(&a, &PdfOptions { op: "rotate".into(), degrees: 90, pages: "1".into(), ..Default::default() }, "", None).unwrap();
        let im = render_page(Path::new(&r.files[0]), 0, 72.0, "").unwrap();
        assert!(im.height() > im.width(), "{}x{}", im.width(), im.height());
        let im2 = render_page(Path::new(&r.files[0]), 1, 72.0, "").unwrap();
        assert!(im2.width() > im2.height());
        // to images
        let r = run_single(&a, &PdfOptions { op: "to_images".into(), format: "jpg".into(), dpi: 100, ..Default::default() }, "", None).unwrap();
        assert_eq!(r.files.len(), 3);
        assert!(image::open(&r.files[2]).is_ok());
        // compress never grows the file
        let r = run_single(&a, &PdfOptions { op: "compress".into(), quality: 50, max_side: 400, ..Default::default() }, "", None).unwrap();
        assert!(r.size_after <= r.size_before, "{} > {}", r.size_after, r.size_before);
        assert_eq!(page_count(Path::new(&r.files[0]), "").unwrap(), 3);
        // thumbnail
        assert!(thumbnail(&a, 200).unwrap().starts_with("data:image/png"));
    }
}
