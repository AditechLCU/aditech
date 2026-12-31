//! Audio & video through FFmpeg: probe, convert, compress, resize, trim, merge, extract audio, GIF,
//! subtitles, volume / loudness / noise reduction, metadata. Progress comes from `-progress pipe:1`.

use crate::converters::image::output_path;
use crate::engine::deps::hide_window;
use crate::engine::jobs::{JobCtx, TaskOutput, CANCELLED};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const VIDEO_OUT: &[&str] = &["mp4", "mkv", "avi", "mov", "wmv", "webm", "flv", "mpeg", "3gp", "ts", "gif"];
pub const AUDIO_OUT: &[&str] = &["mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "wma", "aiff", "amr"];

// ------------------------------------------------------------------ probe

#[derive(Debug, Clone, Serialize, Default)]
pub struct Stream {
    pub index: u32,
    pub kind: String,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub sample_rate: u32,
    pub channels: u32,
    pub bitrate: u64,
    pub language: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct MediaInfo {
    pub duration: f64,
    pub format: String,
    pub bitrate: u64,
    pub size: u64,
    pub streams: Vec<Stream>,
    pub tags: serde_json::Map<String, serde_json::Value>,
}

impl MediaInfo {
    pub fn video(&self) -> Option<&Stream> {
        self.streams.iter().find(|s| s.kind == "video" && s.codec != "mjpeg" && s.codec != "png")
    }
    pub fn audio(&self) -> Option<&Stream> {
        self.streams.iter().find(|s| s.kind == "audio")
    }
}

fn run_capture(exe: &Path, args: &[String]) -> Result<std::process::Output, String> {
    let mut c = Command::new(exe);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    hide_window(&mut c);
    c.output().map_err(|e| format!("{} did not start: {e}", exe.display()))
}

pub fn probe(ffprobe: &Path, src: &Path) -> Result<MediaInfo, String> {
    let out = run_capture(ffprobe, &["-v".into(), "error".into(), "-print_format".into(), "json".into(), "-show_format".into(), "-show_streams".into(), src.display().to_string()])?;
    if !out.status.success() {
        return Err(format!("not a readable audio/video file: {}", String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("")));
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let num = |x: &serde_json::Value| x.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| x.as_f64()).unwrap_or(0.0);
    let rate = |s: &str| -> f64 {
        match s.split_once('/') {
            Some((a, b)) => {
                let (a, b) = (a.parse::<f64>().unwrap_or(0.0), b.parse::<f64>().unwrap_or(1.0));
                if b > 0.0 { a / b } else { 0.0 }
            }
            None => s.parse().unwrap_or(0.0),
        }
    };
    let f = &v["format"];
    let mut info = MediaInfo {
        duration: num(&f["duration"]),
        format: f["format_name"].as_str().unwrap_or("").into(),
        bitrate: num(&f["bit_rate"]) as u64,
        size: num(&f["size"]) as u64,
        tags: f["tags"].as_object().cloned().unwrap_or_default(),
        ..Default::default()
    };
    for s in v["streams"].as_array().cloned().unwrap_or_default() {
        info.streams.push(Stream {
            index: s["index"].as_u64().unwrap_or(0) as u32,
            kind: s["codec_type"].as_str().unwrap_or("").into(),
            codec: s["codec_name"].as_str().unwrap_or("").into(),
            width: s["width"].as_u64().unwrap_or(0) as u32,
            height: s["height"].as_u64().unwrap_or(0) as u32,
            fps: rate(s["avg_frame_rate"].as_str().unwrap_or("0")),
            sample_rate: num(&s["sample_rate"]) as u32,
            channels: s["channels"].as_u64().unwrap_or(0) as u32,
            bitrate: num(&s["bit_rate"]) as u64,
            language: s["tags"]["language"].as_str().unwrap_or("").into(),
        });
        if info.duration == 0.0 {
            info.duration = num(&s["duration"]);
        }
    }
    Ok(info)
}

/// "90", "1:30", "00:01:30.5" -> seconds
pub fn parse_time(s: &str) -> Result<f64, String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(0.0);
    }
    let mut total = 0.0;
    for part in s.split(':') {
        let v: f64 = part.trim().parse().map_err(|_| format!("bad time: {s}"))?;
        if v < 0.0 {
            return Err(format!("bad time: {s}"));
        }
        total = total * 60.0 + v;
    }
    Ok(total)
}

// ------------------------------------------------------------------ options

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct MediaOptions {
    /// "convert" | "extract_audio" | "merge" | "gif" | "subtitles_burn" | "subtitles_add" | "subtitles_extract"
    pub op: String,
    /// output extension; "" = same as input
    pub format: String,
    /// "auto" | "copy" | "h264" | "h265" | "vp9" | "av1" | "mpeg4"
    pub video_codec: String,
    /// "auto" | "copy" | "aac" | "mp3" | "opus" | "vorbis" | "flac" | "pcm"
    pub audio_codec: String,
    /// "source" | "2160" | "1440" | "1080" | "720" | "480" | "360"
    pub resolution: String,
    pub fps: f64,
    /// 1..100 (100 = best); 0 = format default
    pub quality: u8,
    /// target video bitrate kbps (0 = use quality)
    pub video_bitrate: u32,
    pub audio_bitrate: u32,
    pub sample_rate: u32,
    pub channels: u32,
    pub start: String,
    pub end: String,
    /// volume change in dB (0 = none)
    pub volume_db: f32,
    pub normalize: bool,
    pub denoise: bool,
    /// "source" | "16:9" | "4:3" | "1:1" | "9:16" ; with `aspect_mode` "pad" | "crop"
    pub aspect: String,
    pub aspect_mode: String,
    pub subtitle_file: String,
    pub remove_audio: bool,
    pub strip_metadata: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub year: String,
    pub comment: String,
    /// GIF
    pub gif_fps: u32,
    pub gif_width: u32,
    /// "auto" | "nvidia" | "intel" | "amd" | "off" (from Settings)
    pub hw: String,
    pub output_dir: String,
    pub suffix: String,
    #[serde(skip)]
    pub ffmpeg: Option<PathBuf>,
    #[serde(skip)]
    pub ffprobe: Option<PathBuf>,
}

fn is_audio_ext(e: &str) -> bool {
    AUDIO_OUT.contains(&e) || matches!(e, "mid" | "midi")
}

fn default_vcodec(fmt: &str) -> &'static str {
    match fmt {
        "webm" => "vp9",
        "avi" => "mpeg4",
        "wmv" => "wmv2",
        "mpeg" => "mpeg2",
        "flv" => "h264",
        _ => "h264",
    }
}

fn default_acodec(fmt: &str) -> &'static str {
    match fmt {
        "webm" | "opus" => "opus",
        "ogg" => "vorbis",
        "avi" | "mp3" => "mp3",
        "wmv" | "wma" => "wma",
        "mpeg" => "mp2",
        "wav" => "pcm",
        "aiff" => "pcm_be",
        "flac" => "flac",
        "amr" => "amr",
        _ => "aac",
    }
}

fn venc(codec: &str, hw: &str) -> &'static str {
    match (codec, hw) {
        ("h264", "nvidia") => "h264_nvenc",
        ("h264", "intel") => "h264_qsv",
        ("h264", "amd") => "h264_amf",
        ("h265", "nvidia") => "hevc_nvenc",
        ("h265", "intel") => "hevc_qsv",
        ("h265", "amd") => "hevc_amf",
        ("h264", _) => "libx264",
        ("h265", _) => "libx265",
        ("vp9", _) => "libvpx-vp9",
        ("av1", _) => "libsvtav1",
        ("mpeg4", _) => "mpeg4",
        ("wmv2", _) => "wmv2",
        ("mpeg2", _) => "mpeg2video",
        _ => "libx264",
    }
}

fn aenc(codec: &str) -> &'static str {
    match codec {
        "mp3" => "libmp3lame",
        "opus" => "libopus",
        "vorbis" => "libvorbis",
        "flac" => "flac",
        "pcm" => "pcm_s16le",
        "pcm_be" => "pcm_s16be",
        "wma" => "wmav2",
        "mp2" => "mp2",
        "amr" => "libopencore_amrnb",
        _ => "aac",
    }
}

/// quality 1..100 -> encoder CRF (lower = better)
fn crf_for(enc: &str, q: u8) -> Option<String> {
    let q = if q == 0 { 70 } else { q.min(100) } as f32;
    let (best, worst) = match enc {
        "libx264" => (16.0, 38.0),
        "libx265" => (18.0, 40.0),
        "libvpx-vp9" | "libsvtav1" => (20.0, 55.0),
        _ => return None,
    };
    Some(format!("{}", (worst - (worst - best) * q / 100.0).round()))
}

/// The ffmpeg arguments for one conversion (pure function: unit-tested without ffmpeg).
pub fn build_args(src: &Path, dest: &Path, info: &MediaInfo, o: &MediaOptions, hw: &str) -> Result<Vec<String>, String> {
    let fmt = dest.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let mut a: Vec<String> = vec!["-hide_banner".into(), "-nostdin".into(), "-y".into(), "-progress".into(), "pipe:1".into(), "-nostats".into()];
    let start = parse_time(&o.start)?;
    let end = parse_time(&o.end)?;
    if end > 0.0 && end <= start {
        return Err("the end time must be after the start time".into());
    }
    if start > 0.0 {
        a.extend(["-ss".into(), format!("{start:.3}")]);
    }
    a.extend(["-i".into(), src.display().to_string()]);
    if end > 0.0 {
        a.extend(["-t".into(), format!("{:.3}", end - start)]);
    }
    let audio_only = is_audio_ext(&fmt) || o.op == "extract_audio";
    let has_video = info.video().is_some();
    let has_audio = info.audio().is_some();
    if audio_only && !has_audio {
        return Err("this file has no sound".into());
    }
    // ---------------- video
    if audio_only || !has_video {
        a.push("-vn".into());
    } else if fmt == "gif" || o.op == "gif" {
        let fps = if o.gif_fps == 0 { 12 } else { o.gif_fps.min(50) };
        let w = if o.gif_width == 0 { 480 } else { o.gif_width.min(1920) };
        a.extend(["-vf".into(), format!("fps={fps},scale={w}:-2:flags=lanczos,split[s0][s1];[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=sierra2_4a"), "-loop".into(), "0".into()]);
        a.push("-an".into());
        a.push(dest.display().to_string());
        return Ok(a);
    } else {
        let vc = if o.video_codec.is_empty() || o.video_codec == "auto" { default_vcodec(&fmt) } else { o.video_codec.as_str() };
        let mut filters: Vec<String> = Vec::new();
        let v = info.video().unwrap();
        let (mut w, mut h) = (v.width, v.height);
        if let Ok(target) = o.resolution.parse::<u32>() {
            // target = the short side (1080p = 1920x1080 or 1080x1920)
            let short = w.min(h).max(1);
            if target < short || o.resolution == "2160" || target != short {
                let k = target as f64 / short as f64;
                w = ((w as f64 * k / 2.0).round() * 2.0) as u32;
                h = ((h as f64 * k / 2.0).round() * 2.0) as u32;
                filters.push(format!("scale={w}:{h}:flags=lanczos"));
            }
        }
        if let Some((aw, ah)) = o.aspect.split_once(':').and_then(|(x, y)| Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?))) {
            let target = aw / ah;
            let cur = w as f64 / h.max(1) as f64;
            if (target - cur).abs() > 0.01 {
                if o.aspect_mode == "crop" {
                    let (cw, ch) = if cur > target { ((h as f64 * target) as u32 / 2 * 2, h) } else { (w, (w as f64 / target) as u32 / 2 * 2) };
                    filters.push(format!("crop={cw}:{ch}"));
                } else {
                    let (pw, ph) = if cur > target { (w, (w as f64 / target) as u32 / 2 * 2) } else { ((h as f64 * target) as u32 / 2 * 2, h) };
                    filters.push(format!("pad={pw}:{ph}:(ow-iw)/2:(oh-ih)/2:color=black"));
                }
            }
        }
        if o.fps > 0.0 {
            filters.push(format!("fps={}", o.fps));
        }
        if o.op == "subtitles_burn" {
            let sub = o.subtitle_file.trim();
            if sub.is_empty() {
                return Err("choose a subtitle file".into());
            }
            // the subtitles filter needs ':' and '\' escaped
            let esc = sub.replace('\\', "/").replace(':', "\\:").replace('\'', "\\'");
            filters.push(format!("subtitles='{esc}'"));
        }
        let copy = vc == "copy";
        if copy && !filters.is_empty() {
            return Err("cannot copy the video stream while resizing, cropping or burning subtitles — choose a codec".into());
        }
        if !filters.is_empty() {
            a.extend(["-vf".into(), filters.join(",")]);
        }
        if copy {
            a.extend(["-c:v".into(), "copy".into()]);
        } else {
            let enc = venc(vc, hw);
            a.extend(["-c:v".into(), enc.into()]);
            if o.video_bitrate > 0 {
                a.extend(["-b:v".into(), format!("{}k", o.video_bitrate)]);
            } else if let Some(crf) = crf_for(enc, o.quality) {
                a.extend(["-crf".into(), crf]);
                if enc == "libvpx-vp9" {
                    a.extend(["-b:v".into(), "0".into()]);
                }
            } else if enc.ends_with("_nvenc") || enc.ends_with("_qsv") || enc.ends_with("_amf") {
                let q = 40 - (if o.quality == 0 { 70 } else { o.quality } as u32 * 22 / 100);
                a.extend(["-cq".into(), q.to_string(), "-global_quality".into(), q.to_string()]);
            } else {
                // mpeg4 / wmv2 / mpeg2: qscale 2 (best) .. 20
                let q = 20 - (if o.quality == 0 { 70 } else { o.quality } as u32 * 18 / 100);
                a.extend(["-q:v".into(), q.max(2).to_string()]);
            }
            if enc == "libx264" || enc == "libx265" {
                a.extend(["-preset".into(), "medium".into()]);
            }
            if enc == "libvpx-vp9" {
                a.extend(["-row-mt".into(), "1".into(), "-deadline".into(), "good".into(), "-cpu-used".into(), "2".into()]);
            }
            // widest player support
            if matches!(enc, "libx264" | "libx265" | "h264_nvenc" | "hevc_nvenc" | "h264_qsv" | "hevc_qsv" | "h264_amf" | "hevc_amf") {
                a.extend(["-pix_fmt".into(), "yuv420p".into()]);
            }
            if fmt == "mp4" || fmt == "mov" {
                a.extend(["-movflags".into(), "+faststart".into()]);
                if enc.contains("265") || enc.starts_with("hevc") {
                    a.extend(["-tag:v".into(), "hvc1".into()]);
                }
            }
        }
    }
    // ---------------- audio
    if o.remove_audio && !audio_only {
        a.push("-an".into());
    } else if has_audio {
        let ac = if o.audio_codec.is_empty() || o.audio_codec == "auto" { default_acodec(&fmt) } else { o.audio_codec.as_str() };
        let mut af: Vec<String> = Vec::new();
        if o.denoise {
            af.push("afftdn=nf=-25".into());
        }
        if o.volume_db.abs() > 0.01 {
            af.push(format!("volume={:.1}dB", o.volume_db));
        }
        if o.normalize {
            af.push("loudnorm=I=-16:TP=-1.5:LRA=11".into());
        }
        if ac == "copy" {
            if !af.is_empty() {
                return Err("cannot copy the sound while changing volume or noise — choose an audio codec".into());
            }
            a.extend(["-c:a".into(), "copy".into()]);
        } else {
            if !af.is_empty() {
                a.extend(["-af".into(), af.join(",")]);
            }
            let enc = aenc(ac);
            a.extend(["-c:a".into(), enc.into()]);
            if enc == "libopencore_amrnb" {
                a.extend(["-ar".into(), "8000".into(), "-ac".into(), "1".into(), "-b:a".into(), "12.2k".into()]);
            } else {
                let lossless = matches!(enc, "flac" | "pcm_s16le" | "pcm_s16be");
                if !lossless {
                    let br = if o.audio_bitrate > 0 { o.audio_bitrate } else { 192 };
                    a.extend(["-b:a".into(), format!("{br}k")]);
                }
                if o.sample_rate > 0 {
                    a.extend(["-ar".into(), o.sample_rate.to_string()]);
                } else if enc == "libopus" {
                    a.extend(["-ar".into(), "48000".into()]);
                }
                if o.channels > 0 {
                    a.extend(["-ac".into(), o.channels.min(8).to_string()]);
                }
            }
        }
    }
    // ---------------- subtitles carried along / added
    if o.op == "subtitles_add" {
        let sub = o.subtitle_file.trim();
        if sub.is_empty() {
            return Err("choose a subtitle file".into());
        }
        // second input: insert before output options would be cleaner; ffmpeg accepts -i after codecs as a new input
        let pos = a.iter().position(|x| x == "-i").unwrap() + 2;
        a.splice(pos..pos, ["-i".to_string(), sub.to_string()]);
        a.extend(["-map".into(), "0:v?".into(), "-map".into(), "0:a?".into(), "-map".into(), "1:0".into()]);
        a.extend(["-c:s".into(), if fmt == "mp4" || fmt == "mov" { "mov_text".into() } else { "srt".into() }]);
    }
    // ---------------- metadata
    if o.strip_metadata {
        a.extend(["-map_metadata".into(), "-1".into()]);
    }
    for (k, v) in [("title", &o.title), ("artist", &o.artist), ("album", &o.album), ("date", &o.year), ("comment", &o.comment)] {
        if !v.trim().is_empty() {
            a.extend(["-metadata".into(), format!("{k}={}", v.trim())]);
        }
    }
    a.push(dest.display().to_string());
    Ok(a)
}

// ------------------------------------------------------------------ running

/// Runs ffmpeg, feeding progress (0..1) from `-progress pipe:1`. Kills ffmpeg on cancel.
pub fn run_ffmpeg(ffmpeg: &Path, args: &[String], duration: f64, ctx: Option<&JobCtx>) -> Result<(), String> {
    let mut c = Command::new(ffmpeg);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    hide_window(&mut c);
    let mut child = c.spawn().map_err(|e| format!("FFmpeg did not start: {e}"))?;
    let stderr = child.stderr.take().unwrap();
    // collect stderr on a thread (avoids a full pipe blocking ffmpeg)
    let err_h = std::thread::spawn(move || {
        let mut tail: Vec<String> = Vec::new();
        for l in BufReader::new(stderr).lines().map_while(Result::ok) {
            tail.push(l);
            if tail.len() > 40 {
                tail.remove(0);
            }
        }
        tail
    });
    let out = BufReader::new(child.stdout.take().unwrap());
    for line in out.lines().map_while(Result::ok) {
        if let Some(c) = ctx {
            if c.is_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(CANCELLED.into());
            }
            if let Some(us) = line.strip_prefix("out_time_us=").or_else(|| line.strip_prefix("out_time_ms=")) {
                if let Ok(t) = us.trim().parse::<f64>() {
                    if duration > 0.0 {
                        c.progress((t / 1e6 / duration).clamp(0.0, 0.99) as f32, "encoding");
                    }
                }
            }
        }
    }
    let st = child.wait().map_err(|e| e.to_string())?;
    let tail = err_h.join().unwrap_or_default();
    if !st.success() {
        let msg = tail.iter().rev().find(|l| !l.trim().is_empty() && !l.starts_with("  ")).cloned().unwrap_or_else(|| "FFmpeg failed".into());
        return Err(format!("FFmpeg: {msg}"));
    }
    Ok(())
}

fn encoders(ffmpeg: &Path) -> String {
    run_capture(ffmpeg, &["-hide_banner".into(), "-encoders".into()]).map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default()
}

/// "auto" picks a GPU encoder FFmpeg offers; the job falls back to CPU if the GPU one fails.
fn pick_hw(ffmpeg: &Path, wanted: &str) -> String {
    match wanted {
        "off" | "" => "cpu".into(),
        "nvidia" | "intel" | "amd" => wanted.into(),
        _ => {
            let e = encoders(ffmpeg);
            if e.contains("h264_nvenc") && cfg!(windows) {
                "nvidia".into()
            } else if e.contains("h264_qsv") && cfg!(windows) {
                "intel".into()
            } else if e.contains("h264_amf") && cfg!(windows) {
                "amd".into()
            } else {
                "cpu".into()
            }
        }
    }
}

#[derive(Debug, Serialize, Default)]
pub struct MediaResult {
    pub files: Vec<String>,
    pub duration: f64,
    pub size_before: u64,
    pub size_after: u64,
    pub encoder: String,
}

pub fn convert(src: &Path, o: &MediaOptions, default_dir: &str, ctx: Option<&JobCtx>) -> Result<MediaResult, String> {
    let ffmpeg = o.ffmpeg.clone().ok_or("need_engine:ffmpeg:FFmpeg")?;
    let ffprobe = o.ffprobe.clone().ok_or("need_engine:ffmpeg:FFmpeg")?;
    let det = crate::security::detect(src).map_err(|e| e.to_string())?;
    if matches!(det.real_ext.as_str(), "mid") || matches!(det.name_ext.as_str(), "mid" | "midi") {
        return Err("midi_unsupported".into());
    }
    let info = probe(&ffprobe, src)?;
    let src_ext = det.name_ext.clone();
    let mut fmt = if o.format.is_empty() || o.format == "same" { src_ext.clone() } else { o.format.to_ascii_lowercase() };
    if o.op == "gif" {
        fmt = "gif".into();
    }
    if o.op == "extract_audio" && !is_audio_ext(&fmt) {
        fmt = "m4a".into();
    }
    if o.op == "subtitles_extract" {
        fmt = "srt".into();
    }
    if !(VIDEO_OUT.contains(&fmt.as_str()) || AUDIO_OUT.contains(&fmt.as_str()) || fmt == "srt") {
        return Err(format!("cannot write format: {fmt}"));
    }
    let suffix = if !o.suffix.is_empty() {
        o.suffix.clone()
    } else if fmt == src_ext {
        "-converted".into()
    } else {
        String::new()
    };
    let dest = output_path(src, &o.output_dir, default_dir, &fmt, &suffix)?;
    let part = dest.with_extension(format!("part.{fmt}"));
    let start = parse_time(&o.start)?;
    let end = parse_time(&o.end)?;
    let dur = if end > 0.0 { end - start } else { (info.duration - start).max(0.0) };
    let args = if o.op == "subtitles_extract" {
        if !info.streams.iter().any(|s| s.kind == "subtitle") {
            return Err("this video has no subtitle track".into());
        }
        vec!["-hide_banner".into(), "-nostdin".into(), "-y".into(), "-progress".into(), "pipe:1".into(), "-i".into(), src.display().to_string(), "-map".into(), "0:s:0".into(), part.display().to_string()]
    } else {
        let hw = pick_hw(&ffmpeg, &o.hw);
        build_args(src, &part, &info, o, &hw)?
    };
    let mut used = args.iter().position(|x| x == "-c:v").and_then(|i| args.get(i + 1)).cloned().unwrap_or_default();
    let mut r = run_ffmpeg(&ffmpeg, &args, dur, ctx);
    // GPU encoder refused (old driver, no GPU...): retry once on the CPU
    if let Err(e) = &r {
        if e != CANCELLED && (used.ends_with("_nvenc") || used.ends_with("_qsv") || used.ends_with("_amf")) {
            let _ = std::fs::remove_file(&part);
            let args = build_args(src, &part, &info, o, "cpu")?;
            used = args.iter().position(|x| x == "-c:v").and_then(|i| args.get(i + 1)).cloned().unwrap_or_default();
            r = run_ffmpeg(&ffmpeg, &args, dur, ctx);
        }
    }
    if let Err(e) = r {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
    Ok(MediaResult {
        size_before: std::fs::metadata(src).map(|m| m.len()).unwrap_or(0),
        size_after: std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0),
        files: vec![dest.display().to_string()],
        duration: dur,
        encoder: used,
    })
}

/// Joins several files end to end (re-encoded so different sizes / codecs can mix).
pub fn merge(srcs: &[PathBuf], o: &MediaOptions, default_dir: &str, ctx: Option<&JobCtx>) -> Result<MediaResult, String> {
    let ffmpeg = o.ffmpeg.clone().ok_or("need_engine:ffmpeg:FFmpeg")?;
    let ffprobe = o.ffprobe.clone().ok_or("need_engine:ffmpeg:FFmpeg")?;
    if srcs.len() < 2 {
        return Err("choose at least two files to merge".into());
    }
    let infos: Vec<MediaInfo> = srcs.iter().map(|s| probe(&ffprobe, s)).collect::<Result<_, _>>()?;
    let first = &srcs[0];
    let ext0 = first.extension().and_then(|e| e.to_str()).unwrap_or("mp4").to_ascii_lowercase();
    let fmt = if o.format.is_empty() || o.format == "same" { ext0 } else { o.format.to_ascii_lowercase() };
    let audio_only = is_audio_ext(&fmt) || infos.iter().all(|i| i.video().is_none());
    let dest = output_path(first, &o.output_dir, default_dir, &fmt, if o.suffix.is_empty() { "-merged" } else { &o.suffix })?;
    let part = dest.with_extension(format!("part.{fmt}"));
    let mut a: Vec<String> = vec!["-hide_banner".into(), "-nostdin".into(), "-y".into(), "-progress".into(), "pipe:1".into(), "-nostats".into()];
    for s in srcs {
        a.extend(["-i".into(), s.display().to_string()]);
    }
    let n = srcs.len();
    let mut fc = String::new();
    if audio_only {
        for i in 0..n {
            fc.push_str(&format!("[{i}:a:0]aresample=48000,aformat=channel_layouts=stereo[a{i}];"));
        }
        for i in 0..n {
            fc.push_str(&format!("[a{i}]"));
        }
        fc.push_str(&format!("concat=n={n}:v=0:a=1[aout]"));
        a.extend(["-filter_complex".into(), fc, "-map".into(), "[aout]".into()]);
        let ac = if o.audio_codec.is_empty() || o.audio_codec == "auto" { default_acodec(&fmt) } else { &o.audio_codec };
        a.extend(["-c:a".into(), aenc(ac).into()]);
        if !matches!(aenc(ac), "flac" | "pcm_s16le" | "pcm_s16be") {
            a.extend(["-b:a".into(), format!("{}k", if o.audio_bitrate > 0 { o.audio_bitrate } else { 192 })]);
        }
    } else {
        let v0 = infos[0].video().ok_or("the first file has no video")?;
        let (w, h) = (v0.width / 2 * 2, v0.height / 2 * 2);
        let fps = if v0.fps > 0.0 && v0.fps < 121.0 { v0.fps } else { 30.0 };
        for (i, inf) in infos.iter().enumerate() {
            if inf.video().is_none() {
                return Err(format!("{} has no video", srcs[i].display()));
            }
            fc.push_str(&format!("[{i}:v:0]scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps={fps:.3},format=yuv420p[v{i}];"));
            if inf.audio().is_some() {
                fc.push_str(&format!("[{i}:a:0]aresample=48000,aformat=channel_layouts=stereo[a{i}];"));
            } else {
                fc.push_str(&format!("anullsrc=r=48000:cl=stereo,atrim=0:{:.3}[a{i}];", inf.duration.max(0.1)));
            }
        }
        for i in 0..n {
            fc.push_str(&format!("[v{i}][a{i}]"));
        }
        fc.push_str(&format!("concat=n={n}:v=1:a=1[vout][aout]"));
        let vc = if o.video_codec.is_empty() || o.video_codec == "auto" || o.video_codec == "copy" { default_vcodec(&fmt) } else { &o.video_codec };
        let enc = venc(vc, "cpu");
        a.extend(["-filter_complex".into(), fc, "-map".into(), "[vout]".into(), "-map".into(), "[aout]".into(), "-c:v".into(), enc.into()]);
        if let Some(crf) = crf_for(enc, o.quality) {
            a.extend(["-crf".into(), crf]);
        }
        let ac = if o.audio_codec.is_empty() || o.audio_codec == "auto" || o.audio_codec == "copy" { default_acodec(&fmt) } else { &o.audio_codec };
        a.extend(["-c:a".into(), aenc(ac).into(), "-b:a".into(), "192k".into()]);
        if fmt == "mp4" || fmt == "mov" {
            a.extend(["-movflags".into(), "+faststart".into()]);
        }
    }
    a.push(part.display().to_string());
    let total: f64 = infos.iter().map(|i| i.duration).sum();
    if let Err(e) = run_ffmpeg(&ffmpeg, &a, total, ctx) {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
    Ok(MediaResult {
        size_before: srcs.iter().map(|s| std::fs::metadata(s).map(|m| m.len()).unwrap_or(0)).sum(),
        size_after: std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0),
        files: vec![dest.display().to_string()],
        duration: total,
        encoder: String::new(),
    })
}

/// A frame at ~10% of the video (or at `at` seconds) as a PNG data URL.
pub fn frame_at(src: &Path, at: f64, size: u32, ffmpeg: &Path) -> Result<String, String> {
    let tmp = std::env::temp_dir().join(format!("allconvert-frame-{}.png", uuid::Uuid::new_v4()));
    let args: Vec<String> = vec![
        "-hide_banner".into(), "-nostdin".into(), "-y".into(), "-ss".into(), format!("{at:.2}"), "-i".into(), src.display().to_string(),
        "-frames:v".into(), "1".into(), "-vf".into(), format!("scale='min({size},iw)':-2"), tmp.display().to_string(),
    ];
    let out = run_capture(ffmpeg, &args)?;
    if !out.status.success() || !tmp.exists() {
        return Err("no preview frame".into());
    }
    let img = image::open(&tmp).map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&tmp);
    crate::converters::image::data_url(&img?, size)
}

pub fn frame_thumbnail(src: &Path, size: u32, ffmpeg: &Path) -> Result<String, String> {
    // ffprobe next to ffmpeg gives the duration; fall back to 1 s
    let probe_exe = ffmpeg.with_file_name(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" });
    let at = probe(&probe_exe, src).map(|i| (i.duration * 0.1).min(30.0)).unwrap_or(1.0);
    frame_at(src, at, size, ffmpeg).or_else(|_| frame_at(src, 0.0, size, ffmpeg))
}

pub fn task(src: PathBuf, o: MediaOptions, default_dir: String) -> impl FnMut(&JobCtx) -> Result<TaskOutput, String> + Send + 'static {
    move |ctx: &JobCtx| {
        ctx.progress(0.01, "reading");
        let r = convert(&src, &o, &default_dir, Some(ctx))?;
        Ok(TaskOutput { output: r.files[0].clone(), bytes_out: r.size_after, result: serde_json::to_value(&r).map_err(|e| e.to_string())? })
    }
}

pub fn merge_task(srcs: Vec<PathBuf>, o: MediaOptions, default_dir: String) -> impl FnMut(&JobCtx) -> Result<TaskOutput, String> + Send + 'static {
    move |ctx: &JobCtx| {
        let r = merge(&srcs, &o, &default_dir, Some(ctx))?;
        Ok(TaskOutput { output: r.files[0].clone(), bytes_out: r.size_after, result: serde_json::to_value(&r).map_err(|e| e.to_string())? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tools() -> Option<(PathBuf, PathBuf)> {
        Some((which::which("ffmpeg").ok()?, which::which("ffprobe").ok()?))
    }

    fn opts(f: &str) -> MediaOptions {
        let (ff, fp) = tools().unwrap();
        MediaOptions { format: f.into(), ffmpeg: Some(ff), ffprobe: Some(fp), hw: "off".into(), ..Default::default() }
    }

    fn test_video(dir: &Path, name: &str, secs: u32, w: u32, h: u32) -> PathBuf {
        let (ff, _) = tools().unwrap();
        let p = dir.join(name);
        let st = Command::new(ff)
            .args(["-hide_banner", "-y", "-f", "lavfi", "-i", &format!("testsrc=duration={secs}:size={w}x{h}:rate=25"), "-f", "lavfi", "-i", &format!("sine=frequency=440:duration={secs}"), "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"])
            .arg(&p)
            .output()
            .unwrap();
        assert!(st.status.success(), "{}", String::from_utf8_lossy(&st.stderr));
        p
    }

    #[test]
    fn times() {
        assert_eq!(parse_time("90").unwrap(), 90.0);
        assert_eq!(parse_time("1:30").unwrap(), 90.0);
        assert_eq!(parse_time("01:00:01.5").unwrap(), 3601.5);
        assert!(parse_time("a:b").is_err());
    }

    #[test]
    fn args_are_sane_without_ffmpeg() {
        let info = MediaInfo { duration: 10.0, streams: vec![Stream { kind: "video".into(), codec: "h264".into(), width: 1920, height: 1080, fps: 30.0, ..Default::default() }, Stream { kind: "audio".into(), codec: "aac".into(), ..Default::default() }], ..Default::default() };
        let o = MediaOptions { resolution: "720".into(), quality: 70, ..Default::default() };
        let a = build_args(Path::new("in.mov"), Path::new("out.mp4"), &info, &o, "cpu").unwrap().join(" ");
        assert!(a.contains("scale=1280:720"), "{a}");
        assert!(a.contains("-c:v libx264") && a.contains("-crf") && a.contains("+faststart") && a.contains("-c:a aac"));
        let a = build_args(Path::new("in.mov"), Path::new("out.mp4"), &info, &o, "nvidia").unwrap().join(" ");
        assert!(a.contains("h264_nvenc"));
        let a = build_args(Path::new("in.mov"), Path::new("out.webm"), &info, &MediaOptions::default(), "cpu").unwrap().join(" ");
        assert!(a.contains("libvpx-vp9") && a.contains("libopus"));
        let a = build_args(Path::new("in.mov"), Path::new("out.mp3"), &info, &MediaOptions { volume_db: 3.0, normalize: true, ..Default::default() }, "cpu").unwrap().join(" ");
        assert!(a.contains("-vn") && a.contains("libmp3lame") && a.contains("volume=3.0dB,loudnorm"));
        // vertical phone video: 1080p keeps the short side at 1080
        let tall = MediaInfo { streams: vec![Stream { kind: "video".into(), codec: "h264".into(), width: 2160, height: 3840, ..Default::default() }], ..Default::default() };
        let a = build_args(Path::new("a.mp4"), Path::new("b.mp4"), &tall, &MediaOptions { resolution: "1080".into(), ..Default::default() }, "cpu").unwrap().join(" ");
        assert!(a.contains("scale=1080:1920"), "{a}");
        assert!(build_args(Path::new("a.mp4"), Path::new("b.mp4"), &info, &MediaOptions { start: "10".into(), end: "5".into(), ..Default::default() }, "cpu").is_err());
        assert!(build_args(Path::new("a.mp4"), Path::new("b.mp4"), &info, &MediaOptions { video_codec: "copy".into(), resolution: "720".into(), ..Default::default() }, "cpu").is_err());
    }

    #[test]
    fn real_ffmpeg_operations() {
        if tools().is_none() {
            eprintln!("skip: no ffmpeg");
            return;
        }
        let d = tempfile::tempdir().unwrap();
        let v = test_video(d.path(), "clip.mp4", 3, 640, 360);
        let (_, fp) = tools().unwrap();
        let info = probe(&fp, &v).unwrap();
        assert!((info.duration - 3.0).abs() < 0.3);
        assert_eq!(info.video().unwrap().width, 640);
        // convert to webm at 240p
        let r = convert(&v, &MediaOptions { resolution: "240".into(), ..opts("webm") }, "", None).unwrap();
        let i2 = probe(&fp, Path::new(&r.files[0])).unwrap();
        assert_eq!((i2.video().unwrap().width, i2.video().unwrap().height), (426, 240));
        assert_eq!(i2.video().unwrap().codec, "vp9");
        // trim 1s..2s
        let r = convert(&v, &MediaOptions { start: "1".into(), end: "2".into(), ..opts("mp4") }, "", None).unwrap();
        assert!((probe(&fp, Path::new(&r.files[0])).unwrap().duration - 1.0).abs() < 0.2);
        // audio formats
        for f in ["mp3", "wav", "flac", "m4a", "ogg", "opus", "aiff", "wma"] {
            let r = convert(&v, &MediaOptions { op: "extract_audio".into(), ..opts(f) }, "", None).unwrap_or_else(|e| panic!("{f}: {e}"));
            let i = probe(&fp, Path::new(&r.files[0])).unwrap();
            assert!(i.video().is_none() && i.audio().is_some(), "{f}");
        }
        // gif
        let r = convert(&v, &MediaOptions { op: "gif".into(), gif_width: 200, ..opts("gif") }, "", None).unwrap();
        assert_eq!(crate::security::detect(Path::new(&r.files[0])).unwrap().real_ext, "gif");
        // aspect pad to 1:1
        let r = convert(&v, &MediaOptions { aspect: "1:1".into(), aspect_mode: "pad".into(), ..opts("mkv") }, "", None).unwrap();
        let vi = probe(&fp, Path::new(&r.files[0])).unwrap();
        assert_eq!(vi.video().unwrap().width, vi.video().unwrap().height);
        // merge two clips
        let v2 = test_video(d.path(), "clip2.mp4", 2, 320, 240);
        let r = merge(&[v.clone(), v2], &opts("mp4"), "", None).unwrap();
        let m = probe(&fp, Path::new(&r.files[0])).unwrap();
        assert!((m.duration - 5.0).abs() < 0.4, "{}", m.duration);
        // metadata + subtitles add/extract
        let srt = d.path().join("s.srt");
        std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nสวัสดี\n").unwrap();
        let r = convert(&v, &MediaOptions { op: "subtitles_add".into(), subtitle_file: srt.display().to_string(), title: "Test".into(), video_codec: "copy".into(), audio_codec: "copy".into(), ..opts("mkv") }, "", None).unwrap();
        let si = probe(&fp, Path::new(&r.files[0])).unwrap();
        assert!(si.streams.iter().any(|s| s.kind == "subtitle"));
        assert_eq!(si.tags.get("title").and_then(|t| t.as_str()), Some("Test"));
        let r = convert(Path::new(&r.files[0]), &MediaOptions { op: "subtitles_extract".into(), ..opts("srt") }, "", None).unwrap();
        assert!(std::fs::read_to_string(&r.files[0]).unwrap().contains("สวัสดี"));
        // preview frame
        assert!(frame_at(&v, 1.0, 160, &tools().unwrap().0).unwrap().starts_with("data:image/png"));
    }

    #[test]
    fn cancel_stops_ffmpeg() {
        if tools().is_none() {
            return;
        }
        let d = tempfile::tempdir().unwrap();
        let v = test_video(d.path(), "long.mp4", 20, 1280, 720);
        let m = crate::engine::jobs::JobManager::new(1, d.path().join("t"));
        let id = m.submit("video", "x", "x", 0, task(v, MediaOptions { quality: 100, ..opts("webm") }, String::new()));
        std::thread::sleep(std::time::Duration::from_millis(800));
        m.cancel(&id);
        assert!(m.wait_idle(std::time::Duration::from_secs(10)));
        assert_eq!(m.get(&id).unwrap().status, crate::engine::jobs::Status::Cancelled);
        let leftovers: Vec<_> = std::fs::read_dir(d.path()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(".part")).collect();
        assert!(leftovers.is_empty());
    }
}
