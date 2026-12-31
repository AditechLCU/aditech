//! The engine without a window, for tests against other programs.
//! arc l|x|t|fix FILE [password]    arc c zip|7z|tar|tar.gz|tar.xz|tar.zst OUT_WITHOUT_ENDING level password parts|separate|no bytes INPUT…
#[allow(dead_code)]
#[path = "../src/engine/mod.rs"]
mod engine;
use engine::{extract::*, write::*, *};
use std::path::{Path, PathBuf};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let ctx = Ctx::default();
    let t = std::time::Instant::now();
    let r: Res<()> = (|| {
        match a[0].as_str() {
            "c" => {
                let f = *Format::ALL.iter().find(|f| f.ext() == a[1]).unwrap();
                let level = match a[3].as_str() { "0" => Level::Store, "1" => Level::Fast, "9" => Level::Best, _ => Level::Normal };
                let n = a[6].parse().unwrap_or(0);
                let split = match a[5].as_str() { "parts" => Split::Parts(n), "separate" => Split::Separate(n), _ => Split::No };
                let m = create(&Plan { inputs: a[7..].iter().map(PathBuf::from).collect(), to: PathBuf::from(&a[2]), format: f, level, password: a[4].clone(), hide_names: true, split }, &ctx)?;
                println!("{m:?}");
            }
            "fix" => println!("{:?}", repair::salvage(Path::new(&a[1]), "th", &ctx)?),
            op => {
                let pw: Vec<String> = a.get(2).cloned().into_iter().collect();
                let (ar, pw) = find_password(Path::new(&a[1]), &pw, "th", &ctx)?;
                match op {
                    "l" => { println!("{:?} {:?} {} files {:?} bytes", ar.kind, ar.charset, ar.files(), ar.unpacked()); for e in &ar.entries { println!("{} {:?} {:?}{}", e.name, e.size, e.modified, if e.dir { " dir" } else { "" }); } }
                    "t" => println!("{:?}", test(&ar, &pw, &ctx)?),
                    _ => {
                        let d = folder_for(&ar, &std::env::current_dir().unwrap(), Into_::Smart);
                        println!("{:?}", extract(&ar, &Job { folder: &d, password: &pw, pick: None, existing: Existing::KeepBoth }, &ctx)?);
                    }
                }
            }
        }
        Ok(())
    })();
    eprintln!("{:.2}s", t.elapsed().as_secs_f32());
    if let Err(e) = r { println!("FAIL {e:?}"); std::process::exit(1); }
}
