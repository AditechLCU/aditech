//! CD / DVD / Blu-ray: write an ISO to a disc (Windows' own burner) and copy a disc into an ISO file.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::disk::{self, human, Job};
use crate::i18n::{t, tf};

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Drive {
    #[serde(rename = "Drive", default)]
    pub letter: String,
    #[serde(rename = "Name", default)]
    pub name: String,
    #[serde(rename = "Loaded", default)]
    pub loaded: bool,
    #[serde(rename = "Size", default)]
    pub size: u64,
    #[serde(rename = "Label", default)]
    pub label: String,
}

impl Drive {
    pub fn title(&self) -> String {
        let disc = if self.loaded {
            if self.size > 0 {
                tf("มีแผ่น {0} ({1})", &[if self.label.is_empty() { "-".into() } else { self.label.clone() }, human(self.size)])
            } else {
                t("มีแผ่นเปล่า").to_string()
            }
        } else {
            t("ไม่มีแผ่น").to_string()
        };
        format!("{} {} · {disc}", self.letter, self.name.trim())
    }
}

const LIST: &str = r#"
$out = @(Get-CimInstance Win32_CDROMDrive | ForEach-Object {
  $l = [string]$_.Drive
  $v = Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='$l'" -ErrorAction SilentlyContinue
  [pscustomobject]@{ Drive=$l; Name=[string]$_.Caption; Loaded=[bool]$_.MediaLoaded; Size=[int64]($v.Size); Label=[string]$v.VolumeName }
})
if ($out.Count -eq 0) { '[]' } else { ConvertTo-Json -InputObject $out -Compress }
"#;

pub fn list() -> Result<Vec<Drive>, String> {
    if !cfg!(windows) {
        return Ok(vec![]);
    }
    let out = disk::ps(LIST)?;
    let v: serde_json::Value = serde_json::from_str(out.trim()).map_err(|e| format!("{e}: {out}"))?;
    let items = match v {
        serde_json::Value::Array(a) => a,
        serde_json::Value::Null => vec![],
        one => vec![one],
    };
    Ok(items.into_iter().filter_map(|x| serde_json::from_value(x).ok()).collect())
}

/// Opens Windows Disc Image Burner (isoburn.exe) for this ISO and drive. It shows its own progress and can verify the disc.
pub fn burn(iso: &Path, drive: &str) -> Result<(), String> {
    let exe = disk::system32("isoburn.exe");
    if !exe.exists() {
        return Err(t("ไม่พบโปรแกรมเขียนแผ่นของ Windows (isoburn.exe) ในเครื่องนี้").to_string());
    }
    std::process::Command::new(exe).arg("/Q").arg(drive).arg(iso).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Copies a data disc into an .iso file, 2048-byte sectors.
pub fn rip(d: &Drive, dest: &Path, job: &Job) -> Result<(), String> {
    if !d.loaded || d.size == 0 {
        return Err(t("ใส่แผ่นที่มีข้อมูลก่อน").to_string());
    }
    let mut src = File::open(format!("\\\\.\\{}", d.letter)).map_err(|e| tf("เปิดไดรฟ์ไม่ได้: {0}", &[e.to_string()]))?;
    let part: PathBuf = dest.with_extension("iso.part");
    let mut out = File::create(&part).map_err(|e| e.to_string())?;
    let total = d.size.div_ceil(2048) * 2048;
    let mut buf = vec![0u8; 2048 * 512];
    let mut done = 0u64;
    job.set_stage(t("กำลังอ่านแผ่นเก็บเป็นไฟล์ ISO"));
    let r = (|| -> Result<(), String> {
        while done < total {
            job.cancelled_pub()?;
            let want = ((total - done) as usize).min(buf.len());
            let n = disk::read_full(&mut src, &mut buf[..want]).map_err(|e| tf("อ่านแผ่นไม่ได้ที่ตำแหน่ง {0}: {1} (แผ่นอาจมีรอย)", &[human(done), e.to_string()]))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            done += n as u64;
            job.set_progress(done, total);
        }
        out.flush().map_err(|e| e.to_string())
    })();
    drop(out);
    match r {
        Ok(()) => {
            let _ = std::fs::remove_file(dest);
            std::fs::rename(&part, dest).map_err(|e| e.to_string())?;
            job.set_stage(t("เสร็จแล้ว"));
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}
