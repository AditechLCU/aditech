//! OCR with Tesseract: images or scanned PDFs -> searchable PDF or plain text.
//! Missing language data (e.g. Thai) is downloaded once into the app's data folder.

use crate::converters::image::{output_path, write_atomic};
use crate::converters::pdf::{self, PdfOptions, PdfResult};
use crate::engine::deps::hide_window;
use crate::engine::jobs::JobCtx;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Folder with downloaded `*.traineddata` files.
pub fn tessdata_dir() -> PathBuf {
    crate::data_dir().join("engines").join("tessdata")
}

/// Tesseract's own tessdata folder (next to tesseract.exe on Windows).
fn system_tessdata(tess: &Path) -> Option<PathBuf> {
    if let Ok(p) = std::env::var("TESSDATA_PREFIX") {
        let p = PathBuf::from(p);
        return Some(if p.join("tessdata").is_dir() { p.join("tessdata") } else { p });
    }
    let d = tess.parent()?.join("tessdata");
    if d.is_dir() {
        return Some(d);
    }
    ["/usr/share/tesseract-ocr/5/tessdata", "/usr/share/tesseract-ocr/4.00/tessdata", "/usr/share/tessdata"].iter().map(PathBuf::from).find(|p| p.is_dir())
}

fn clean_langs(spec: &str) -> Result<Vec<String>, String> {
    let v: Vec<String> = spec.split(['+', ',', ' ']).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    if v.is_empty() {
        return Ok(vec!["eng".into()]);
    }
    for l in &v {
        if !l.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || l.len() > 16 {
            return Err(format!("bad OCR language: {l}"));
        }
    }
    Ok(v)
}

/// Makes sure every language is available; returns the tessdata folder to use.
pub fn prepare_langs(tess: &Path, langs: &[String], ctx: Option<&JobCtx>) -> Result<PathBuf, String> {
    let sys = system_tessdata(tess);
    let mine = tessdata_dir();
    let has = |d: &Path, l: &str| d.join(format!("{l}.traineddata")).is_file();
    // everything in the system folder: use it directly
    if let Some(s) = &sys {
        if langs.iter().all(|l| has(s, l)) {
            return Ok(s.clone());
        }
    }
    std::fs::create_dir_all(&mine).map_err(|e| e.to_string())?;
    for l in langs.iter().chain(std::iter::once(&"osd".to_string())) {
        if has(&mine, l) {
            continue;
        }
        if let Some(s) = sys.as_ref().filter(|s| has(s, l)) {
            std::fs::copy(s.join(format!("{l}.traineddata")), mine.join(format!("{l}.traineddata"))).map_err(|e| e.to_string())?;
            continue;
        }
        if l == "osd" {
            continue;
        }
        if let Some(c) = ctx {
            c.progress(0.03, "downloading");
        }
        download_lang(l, &mine)?;
    }
    Ok(mine)
}

fn download_lang(lang: &str, dir: &Path) -> Result<(), String> {
    let url = format!("https://github.com/tesseract-ocr/tessdata_fast/raw/main/{lang}.traineddata");
    let resp = ureq::get(&url).call().map_err(|e| format!("could not download OCR language '{lang}': {e}"))?;
    let mut body = resp.into_body();
    let data = body.with_config().limit(200 * 1024 * 1024).read_to_vec().map_err(|e| e.to_string())?;
    if data.len() < 1000 {
        return Err(format!("OCR language '{lang}' was not found"));
    }
    write_atomic(&dir.join(format!("{lang}.traineddata")), &data)
}

fn run_tesseract(tess: &Path, tessdata: &Path, input: &Path, out_base: &Path, langs: &str, kind: &str) -> Result<(), String> {
    let mut cmd = Command::new(tess);
    cmd.arg(input).arg(out_base).args(["-l", langs, "--psm", "3", "--tessdata-dir"]).arg(tessdata).arg(kind);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    hide_window(&mut cmd);
    let out = cmd.output().map_err(|e| format!("Tesseract did not start: {e}"))?;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Tesseract: {}", msg.lines().filter(|l| !l.trim().is_empty()).last().unwrap_or("failed")));
    }
    Ok(())
}

/// Scanned PDF or image -> searchable PDF (`o.format == "pdf"`, default) or text (`"txt"`).
pub fn ocr_pdf(src: &Path, o: &PdfOptions, default_dir: &str, ctx: Option<&JobCtx>) -> Result<PdfResult, String> {
    let tess = o_tesseract(o)?;
    let langs = clean_langs(&o.ocr_lang)?;
    let tessdata = prepare_langs(&tess, &langs, ctx)?;
    let lang_arg = langs.join("+");
    let scratch = match ctx {
        Some(c) => c.temp_dir()?,
        None => std::env::temp_dir().join(format!("ocr-{}", uuid::Uuid::new_v4())),
    };
    std::fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
    let det = crate::security::detect(src).map_err(|e| e.to_string())?;
    let want_txt = o.format == "txt";
    let dpi = if o.dpi == 0 { 300.0 } else { o.dpi as f32 };
    // page images
    let mut pages: Vec<PathBuf> = Vec::new();
    if det.real_ext == "pdf" {
        let count = pdf::page_count(src, &o.password)?;
        let sel = pdf::parse_pages(&o.pages, count)?;
        for (n, &i) in sel.iter().enumerate() {
            if let Some(c) = ctx {
                c.check()?;
                c.progress(0.05 + 0.25 * n as f32 / sel.len() as f32, "rendering");
            }
            let img = pdf::render_page(src, i, dpi, &o.password)?;
            let p = scratch.join(format!("page-{i:05}.png"));
            img.to_luma8().save(&p).map_err(|e| e.to_string())?;
            pages.push(p);
        }
    } else {
        let img = crate::converters::image::load(src, None, Some(&scratch))?.img;
        let p = scratch.join("page-00000.png");
        img.save(&p).map_err(|e| e.to_string())?;
        pages.push(p);
    }
    let mut r = PdfResult { pages: pages.len() as i32, size_before: std::fs::metadata(src).map(|m| m.len()).unwrap_or(0), ..Default::default() };
    let mut outs = Vec::new();
    for (n, p) in pages.iter().enumerate() {
        if let Some(c) = ctx {
            c.check()?;
            c.progress(0.3 + 0.6 * n as f32 / pages.len() as f32, "recognizing");
        }
        let base = p.with_extension("");
        run_tesseract(&tess, &tessdata, p, &base, &lang_arg, if want_txt { "txt" } else { "pdf" })?;
        outs.push(base.with_extension(if want_txt { "txt" } else { "pdf" }));
    }
    let dest = output_path(src, &o.output_dir, default_dir, if want_txt { "txt" } else { "pdf" }, if o.suffix.is_empty() { "-ocr" } else { &o.suffix })?;
    if want_txt {
        let mut all = String::new();
        for f in &outs {
            all.push_str(&std::fs::read_to_string(f).unwrap_or_default());
            all.push('\n');
        }
        write_atomic(&dest, all.as_bytes())?;
        r.size_after = all.len() as u64;
    } else {
        let mo = PdfOptions { output_dir: dest.parent().unwrap().display().to_string(), suffix: "-tmp-merge".into(), ..Default::default() };
        let merged = pdf::merge(&outs, &mo, "", None)?;
        let tmp = PathBuf::from(&merged.files[0]);
        std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
        r.size_after = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
    }
    if ctx.is_none() {
        let _ = std::fs::remove_dir_all(&scratch);
    }
    r.files.push(dest.display().to_string());
    Ok(r)
}

fn o_tesseract(o: &PdfOptions) -> Result<PathBuf, String> {
    o.tesseract.clone().ok_or_else(|| "need_engine:tesseract:OCR".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scanned_page_becomes_searchable_pdf() {
        let Ok(tess) = which::which("tesseract") else { return };
        if crate::converters::pdf::pdfium().is_err() {
            return;
        }
        let d = tempfile::tempdir().unwrap();
        // a "scan": black text on white, made with our own watermark renderer
        let blank = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(1400, 400, image::Rgb([255, 255, 255])));
        let wm = crate::converters::image::Watermark { text: "Hello AllConvert 2026".into(), size: 14.0, opacity: 1.0, position: "center".into(), color: "#000000".into(), image: String::new() };
        let scan = crate::converters::image::watermark(blank, &wm).unwrap();
        let src = d.path().join("scan.png");
        scan.save(&src).unwrap();
        let o = PdfOptions { op: "ocr".into(), ocr_lang: "eng".into(), tesseract: Some(tess.clone()), ..Default::default() };
        let r = ocr_pdf(&src, &o, "", None).unwrap();
        assert_eq!(crate::security::detect(std::path::Path::new(&r.files[0])).unwrap().real_ext, "pdf");
        let t = crate::converters::pdf::run_single(std::path::Path::new(&r.files[0]), &PdfOptions { op: "text".into(), ..Default::default() }, "", None).unwrap();
        let text = std::fs::read_to_string(&t.files[0]).unwrap();
        assert!(text.contains("AllConvert"), "{text}");
        let o = PdfOptions { format: "txt".into(), ..o };
        let r = ocr_pdf(&src, &o, "", None).unwrap();
        assert!(std::fs::read_to_string(&r.files[0]).unwrap().contains("Hello"));
    }

    #[test]
    fn languages_are_validated() {
        assert_eq!(clean_langs("eng+tha").unwrap(), vec!["eng", "tha"]);
        assert_eq!(clean_langs("").unwrap(), vec!["eng"]);
        assert!(clean_langs("../../x").is_err());
    }
}
