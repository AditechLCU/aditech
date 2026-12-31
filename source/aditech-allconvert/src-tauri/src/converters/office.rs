//! Office documents through LibreOffice (headless): Word/Excel/PowerPoint/ODF/RTF/TXT/HTML/CSV <-> PDF and each other.

use crate::converters::image::output_path;
use crate::engine::deps::hide_window;
use crate::engine::jobs::{JobCtx, TaskOutput};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// What each input can become (LibreOffice filter names chosen per target).
pub fn targets_for(ext: &str) -> &'static [&'static str] {
    match ext {
        "doc" | "docx" | "odt" | "rtf" => &["pdf", "docx", "odt", "rtf", "txt", "html", "epub"],
        "txt" | "html" | "htm" | "xml" => &["pdf", "docx", "odt"],
        "xls" | "xlsx" | "ods" => &["pdf", "xlsx", "ods", "csv", "html"],
        "csv" => &["xlsx", "ods", "pdf"],
        "ppt" | "pptx" | "odp" => &["pdf", "pptx", "odp"],
        _ => &[],
    }
}

fn filter(ext_in: &str, to: &str) -> String {
    let calc = matches!(ext_in, "xls" | "xlsx" | "ods" | "csv");
    let impress = matches!(ext_in, "ppt" | "pptx" | "odp");
    match to {
        "pdf" => format!("pdf:{}", if calc { "calc_pdf_Export" } else if impress { "impress_pdf_Export" } else { "writer_pdf_Export" }),
        "docx" => "docx:MS Word 2007 XML".into(),
        "xlsx" => "xlsx:Calc MS Excel 2007 XML".into(),
        "pptx" => "pptx:Impress MS PowerPoint 2007 XML".into(),
        // UTF-8, comma separated
        "csv" => "csv:Text - txt - csv (StarCalc):44,34,76,1".into(),
        "txt" => "txt:Text (encoded):UTF8".into(),
        "epub" => "epub:EPUB".into(),
        "html" => if calc { "html:HTML (StarCalc)".into() } else { "html:HTML (StarWriter)".into() },
        other => other.to_string(),
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct OfficeOptions {
    pub to: String,
    pub output_dir: String,
    pub suffix: String,
    #[serde(skip)]
    pub soffice: Option<PathBuf>,
}

/// Runs one conversion in a private LibreOffice profile (no clash with an open LibreOffice window).
pub fn convert(src: &Path, o: &OfficeOptions, default_dir: &str, scratch: &Path, ctx: Option<&JobCtx>) -> Result<PathBuf, String> {
    let soffice = o.soffice.clone().ok_or("need_engine:libreoffice:Office")?;
    let det = crate::security::detect(src).map_err(|e| e.to_string())?;
    // OOXML/ODF are zip; trust the name's extension within that family
    let ext = if det.real_ext == "zip" || det.real_ext == "txt" || det.real_ext.is_empty() { det.name_ext.clone() } else { det.real_ext.clone() };
    let to = o.to.to_ascii_lowercase();
    if !targets_for(&ext).contains(&to.as_str()) {
        return Err(format!("cannot convert {} to {}", ext.to_uppercase(), to.to_uppercase()));
    }
    let profile = scratch.join("lo-profile");
    let outdir = scratch.join("out");
    std::fs::create_dir_all(&outdir).map_err(|e| e.to_string())?;
    // LibreOffice wants file:/// URLs with forward slashes
    let prof_url = format!("file:///{}", profile.display().to_string().replace('\\', "/").trim_start_matches('/'));
    let mut cmd = Command::new(&soffice);
    cmd.arg(format!("-env:UserInstallation={prof_url}"))
        .args(["--headless", "--norestore", "--nolockcheck", "--nodefault", "--nologo", "--convert-to"])
        .arg(filter(&ext, &to))
        .arg("--outdir")
        .arg(&outdir)
        .arg(src)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_window(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| format!("LibreOffice did not start: {e}"))?;
    let t = Instant::now();
    let limit = Duration::from_secs(600);
    loop {
        if let Some(c) = ctx {
            if c.is_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(crate::engine::jobs::CANCELLED.into());
            }
            // LibreOffice gives no progress; show time passing
            c.progress((0.1 + t.elapsed().as_secs_f32() / 60.0).min(0.9), "converting");
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if t.elapsed() < limit => std::thread::sleep(Duration::from_millis(200)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("LibreOffice took too long (over 10 minutes)".into());
            }
        }
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let produced = std::fs::read_dir(&outdir).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).find(|p| p.is_file());
    let Some(produced) = produced else {
        let msg = String::from_utf8_lossy(&out.stderr).to_string() + &String::from_utf8_lossy(&out.stdout);
        return Err(format!("LibreOffice could not convert this file{}", msg.lines().find(|l| l.contains("Error")).map(|l| format!(": {l}")).unwrap_or_default()));
    };
    let dest = output_path(src, &o.output_dir, default_dir, &to, &o.suffix)?;
    // move (or copy across drives)
    if std::fs::rename(&produced, &dest).is_err() {
        std::fs::copy(&produced, &dest).map_err(|e| e.to_string())?;
    }
    Ok(dest)
}

pub fn task(src: PathBuf, o: OfficeOptions, default_dir: String) -> impl FnMut(&JobCtx) -> Result<TaskOutput, String> + Send + 'static {
    move |ctx: &JobCtx| {
        let scratch = ctx.temp_dir()?;
        let dest = convert(&src, &o, &default_dir, &scratch, Some(ctx))?;
        let size = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
        Ok(TaskOutput { output: dest.display().to_string(), bytes_out: size, result: serde_json::json!({ "files": [dest.display().to_string()] }) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docx_round_trip_through_libreoffice() {
        let Ok(soffice) = which::which("soffice") else {
            eprintln!("skip: no LibreOffice");
            return;
        };
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("note.txt");
        std::fs::write(&src, "สวัสดี AllConvert\nline 2\n").unwrap();
        let scratch = d.path().join("scratch");
        let o = OfficeOptions { to: "docx".into(), soffice: Some(soffice.clone()), ..Default::default() };
        let docx = convert(&src, &o, "", &scratch, None).unwrap();
        assert_eq!(crate::security::detect(&docx).unwrap().real_ext, "docx");
        let o = OfficeOptions { to: "pdf".into(), soffice: Some(soffice), ..Default::default() };
        let pdf = convert(&docx, &o, "", &d.path().join("s2"), None).unwrap();
        assert_eq!(crate::security::detect(&pdf).unwrap().real_ext, "pdf");
        if crate::converters::pdf::pdfium().is_ok() {
            let r = crate::converters::pdf::run_single(&pdf, &crate::converters::pdf::PdfOptions { op: "text".into(), ..Default::default() }, "", None).unwrap();
            let text = std::fs::read_to_string(&r.files[0]).unwrap();
            assert!(text.contains("AllConvert"), "{text}");
        }
    }

    #[test]
    fn unsupported_pairs_are_refused() {
        assert!(targets_for("pptx").contains(&"pdf"));
        assert!(!targets_for("png").contains(&"pdf"));
    }
}
