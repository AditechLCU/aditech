//! A git checkout on this computer as a source. Used to build the bundled index and in tests.

use std::path::PathBuf;
use std::process::Command;

use crate::db::Version;
use crate::discover::{Backend, Head, Tree, TreeFile};
use crate::{Error, Result};

pub struct Checkout {
    pub dir: PathBuf,
}

impl Checkout {
    fn git(&self, args: &[&str]) -> Result<Vec<u8>> {
        let o = Command::new("git").arg("-C").arg(&self.dir).args(["-c", "core.quotepath=false"]).args(args).output()?;
        if !o.status.success() {
            return Err(Error::Other(String::from_utf8_lossy(&o.stderr).trim().to_string()));
        }
        Ok(o.stdout)
    }

    fn text(&self, args: &[&str]) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.git(args)?).trim().to_string())
    }
}

impl Backend for Checkout {
    async fn head(&self, _etag: &str, known: &str) -> Result<Option<Head>> {
        let commit = self.text(&["rev-parse", "HEAD"])?;
        if commit == known {
            return Ok(None);
        }
        Ok(Some(Head { branch: self.text(&["rev-parse", "--abbrev-ref", "HEAD"])?, commit, date: self.text(&["log", "-1", "--format=%cI"])?, ..Default::default() }))
    }

    async fn tree(&self, commit: &str) -> Result<Tree> {
        // without sizes: asking for them makes a partial clone fetch every file
        let raw = self.git(&["ls-tree", "-r", "-z", commit])?;
        let files = String::from_utf8_lossy(&raw)
            .split('\0')
            .filter_map(|l| {
                let (meta, path) = l.split_once('\t')?;
                let m: Vec<&str> = meta.split_whitespace().collect();
                (m.get(1) == Some(&"blob") && m[0] != "120000").then(|| TreeFile { path: path.into(), git_sha: m[2].into(), size: 0 })
            })
            .collect();
        Ok(Tree { files, truncated: false })
    }

    async fn read(&self, commit: &str, path: &str) -> Result<Vec<u8>> {
        self.git(&["cat-file", "blob", &format!("{commit}:{path}")])
    }

    async fn history(&self, commit: &str, path: &str) -> Result<Vec<Version>> {
        let t = self.text(&["log", "--format=%H%x1f%cI%x1f%an%x1f%s", commit, "--", path])?;
        Ok(t.lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split('\u{1f}').collect();
                (f.len() == 4).then(|| Version { commit: f[0].into(), date: f[1].into(), author: f[2].into(), message: f[3].into(), git_sha: String::new(), sha256: String::new(), size: 0, seen: String::new() })
            })
            .collect())
    }
}
