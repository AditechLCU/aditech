//! Thumbnails for the UI: images (native), PDF first page (PDFium), video frame (FFmpeg).

use crate::security::{self, Category};
use std::path::Path;

pub fn thumbnail(path: &Path, size: u32, magick: Option<&Path>, ffmpeg: Option<&Path>) -> Result<String, String> {
    security::validate_input(path, 0).map_err(|e| e.to_string())?;
    let det = security::detect(path).map_err(|e| e.to_string())?;
    match (det.category, det.real_ext.as_str()) {
        (_, "pdf") => crate::converters::pdf::thumbnail(path, size),
        (Category::Video, _) => crate::converters::media::frame_thumbnail(path, size, ffmpeg.ok_or("need_engine:ffmpeg:video")?),
        (Category::Image, _) | (_, "svg") | (_, "dds") | (_, "exr") | (_, "hdr") => super::image::thumbnail(path, size, magick),
        _ => Err("no preview for this type".into()),
    }
}
