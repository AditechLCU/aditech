//! "Download when needed": installs a missing engine with winget (Windows' own package manager,
//! which verifies publisher hashes), then the engine is found by `deps::locate` as usual.

use crate::engine::deps::hide_window;
use crate::engine::jobs::{JobCtx, TaskOutput};
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};

/// winget package id for each engine.
pub fn winget_id(engine: &str) -> Option<&'static str> {
    Some(match engine {
        "ffmpeg" | "ffprobe" => "Gyan.FFmpeg",
        "imagemagick" => "ImageMagick.ImageMagick",
        "tesseract" => "UB-Mannheim.TesseractOCR",
        "libreoffice" => "TheDocumentFoundation.LibreOffice",
        "blender" => "BlenderFoundation.Blender",
        _ => return None,
    })
}

/// Parses winget's progress output ("██████  45%" or "  12.5 MB / 80.1 MB").
pub fn parse_progress(line: &str) -> Option<f32> {
    if let Some(i) = line.rfind('%') {
        let head = &line[..i];
        let num: String = head.chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<Vec<_>>().into_iter().rev().collect();
        if let Ok(v) = num.parse::<f32>() {
            return Some((v / 100.0).clamp(0.0, 1.0));
        }
    }
    let parts: Vec<&str> = line.split('/').collect();
    if parts.len() == 2 {
        let a = parts[0].split_whitespace().rev().nth(1).and_then(|x| x.parse::<f64>().ok());
        let b = parts[1].split_whitespace().next().and_then(|x| x.parse::<f64>().ok());
        if let (Some(a), Some(b)) = (a, b) {
            if b > 0.0 {
                return Some((a / b).clamp(0.0, 1.0) as f32);
            }
        }
    }
    None
}

pub fn task(engine: String) -> impl FnMut(&JobCtx) -> Result<TaskOutput, String> + Send + 'static {
    move |ctx: &JobCtx| {
        let id = winget_id(&engine).ok_or("this engine cannot be installed automatically")?;
        let winget = which::which("winget").map_err(|_| "winget_missing".to_string())?;
        ctx.progress(0.02, "downloading");
        let mut cmd = Command::new(winget);
        cmd.args(["install", "--id", id, "--exact", "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        hide_window(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| format!("winget did not start: {e}"))?;
        let out = child.stdout.take().unwrap();
        let mut log = String::new();
        // winget redraws its bar with \r; split on both
        let mut rd = BufReader::new(out);
        let mut buf = Vec::new();
        let mut byte = [0u8; 1];
        loop {
            if ctx.is_cancelled() {
                let _ = child.kill();
                return Err(crate::engine::jobs::CANCELLED.into());
            }
            match rd.read(&mut byte) {
                Ok(0) => break,
                Ok(_) => {
                    if byte[0] == b'\r' || byte[0] == b'\n' {
                        let line = String::from_utf8_lossy(&buf).to_string();
                        if let Some(p) = parse_progress(&line) {
                            ctx.progress(0.05 + 0.8 * p, "downloading");
                        } else if line.to_ascii_lowercase().contains("install") {
                            ctx.progress(0.88, "installing");
                        }
                        if !line.trim().is_empty() {
                            log.push_str(line.trim());
                            log.push('\n');
                        }
                        buf.clear();
                    } else {
                        buf.push(byte[0]);
                    }
                }
                Err(_) => break,
            }
        }
        let mut err = String::new();
        if let Some(e) = child.stderr.take() {
            for l in BufReader::new(e).lines().map_while(Result::ok) {
                err.push_str(&l);
                err.push('\n');
            }
        }
        let st = child.wait().map_err(|e| e.to_string())?;
        // 0 = installed; -1978335189 (0x8A15002B) = already installed / no upgrade
        let code = st.code().unwrap_or(-1);
        if code != 0 && code != -1978335189 && !log.contains("already installed") {
            let last = log.lines().chain(err.lines()).filter(|l| !l.trim().is_empty()).last().unwrap_or("").to_string();
            return Err(format!("winget failed ({code}): {last}"));
        }
        ctx.progress(1.0, "done");
        Ok(TaskOutput { output: String::new(), bytes_out: 0, result: serde_json::json!({ "engine": engine, "package": id }) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_progress() {
        assert_eq!(winget_id("ffprobe"), Some("Gyan.FFmpeg"));
        assert_eq!(winget_id("nope"), None);
        assert_eq!(parse_progress("  ██████████▒▒▒▒  45%"), Some(0.45));
        assert_eq!(parse_progress("   12.0 MB / 48.0 MB"), Some(0.25));
        assert_eq!(parse_progress("Found FFmpeg [Gyan.FFmpeg]"), None);
    }
}
