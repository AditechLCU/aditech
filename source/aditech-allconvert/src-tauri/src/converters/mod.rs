//! One module per tool family. Each exposes plain functions (unit-testable without the UI)
//! plus a `task(...)` wrapper that runs inside the job queue.

pub mod analyzer;
pub mod image;
pub mod preview;
pub mod media;
pub mod ocr;
pub mod office;
pub mod pdf;
pub mod textdoc;
pub mod archive;
pub mod model3d;
pub mod filetools;
