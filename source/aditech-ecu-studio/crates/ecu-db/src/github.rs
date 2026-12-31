//! GitHub over HTTPS: the REST API for listings, raw.githubusercontent.com for contents.
//!
//! One check of a source costs three API requests (none when nothing changed), so the ten
//! built-in sources fit in GitHub's limit for requests without an account. A token can be
//! given in the `GITHUB_TOKEN` environment variable; it is never stored.

use std::time::Duration;

use reqwest::{header, StatusCode};
use serde_json::Value;

use crate::db::Version;
use crate::discover::{Backend, Head, Tree, TreeFile};
use crate::{Error, Result};

pub struct GitHub {
    http: reqwest::Client,
    api: String,
    raw: String,
    repo: String,
    token: Option<String>,
}

/// "owner/repo" from a URL or a short name.
pub fn repo_name(text: &str) -> Option<String> {
    let t = text.trim().trim_end_matches('/');
    let t = ["https://github.com/", "http://github.com/", "https://www.github.com/", "github.com/"].iter().find_map(|p| t.strip_prefix(p)).unwrap_or(t);
    let mut it = t.split('/');
    let (o, r) = (it.next()?, it.next()?.trim_end_matches(".git"));
    let ok = |s: &str| !s.is_empty() && s.len() <= 100 && s != "." && s != ".." && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    (ok(o) && ok(r)).then(|| format!("{o}/{r}"))
}

fn encode(path: &str) -> String {
    path.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

impl GitHub {
    pub fn new(repo: &str) -> Result<GitHub> {
        Self::with_urls(repo, "https://api.github.com", "https://raw.githubusercontent.com")
    }

    /// Other addresses are used by the tests.
    pub fn with_urls(repo: &str, api: &str, raw: &str) -> Result<GitHub> {
        // reqwest is built without a crypto provider of its own; an error only means one is already set
        // (rustls marks ring as deprecated only because it has no post-quantum key exchange yet)
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = reqwest::Client::builder()
            .user_agent("Aditech-ECU-Studio")
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| Error::Other(e.to_string()))?;
        Ok(GitHub { http, api: api.into(), raw: raw.into(), repo: repo.into(), token: std::env::var("GITHUB_TOKEN").ok().filter(|t| !t.is_empty()) })
    }

    async fn get(&self, url: &str, etag: &str) -> Result<Option<reqwest::Response>> {
        let mut last = Error::Offline("no answer".into());
        for attempt in 0..3u64 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(500 * attempt * attempt)).await;
            }
            let api = url.starts_with(&self.api);
            let mut r = self.http.get(url);
            if api {
                r = r.header(header::ACCEPT, "application/vnd.github+json").header("X-GitHub-Api-Version", "2022-11-28");
                if let Some(t) = &self.token {
                    r = r.bearer_auth(t);
                }
            }
            if !etag.is_empty() {
                r = r.header(header::IF_NONE_MATCH, etag);
            }
            let resp = match r.send().await {
                Ok(r) => r,
                Err(e) => {
                    last = Error::Offline(e.without_url().to_string());
                    continue;
                }
            };
            let s = resp.status();
            if s.is_success() {
                return Ok(Some(resp));
            }
            if s == StatusCode::NOT_MODIFIED {
                return Ok(None);
            }
            let num = |k: &str| resp.headers().get(k).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
            if s == StatusCode::TOO_MANY_REQUESTS || (s == StatusCode::FORBIDDEN && (num("x-ratelimit-remaining") == Some(0) || num("retry-after").is_some())) {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                return Err(Error::RateLimited(num("retry-after").or_else(|| num("x-ratelimit-reset").map(|t| t.saturating_sub(now)))));
            }
            if matches!(s.as_u16(), 404 | 410 | 451) {
                return Err(Error::NotFound);
            }
            if !s.is_server_error() {
                return Err(Error::Http(s.as_u16()));
            }
            last = Error::Http(s.as_u16());
        }
        Err(last)
    }

    async fn json(&self, path: &str) -> Result<Value> {
        let r = self.get(&format!("{}{path}", self.api), "").await?.ok_or(Error::Http(304))?;
        let b = r.bytes().await.map_err(|e| Error::Offline(e.without_url().to_string()))?;
        Ok(serde_json::from_slice(&b)?)
    }
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

impl Backend for GitHub {
    async fn head(&self, etag: &str, known: &str) -> Result<Option<Head>> {
        // the newest commit of the default branch; "304 Not Modified" does not count as a request
        let Some(r) = self.get(&format!("{}/repos/{}/commits/HEAD", self.api, self.repo), etag).await? else { return Ok(None) };
        let new_tag = r.headers().get(header::ETAG).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let b = r.bytes().await.map_err(|e| Error::Offline(e.without_url().to_string()))?;
        let c: Value = serde_json::from_slice(&b)?;
        let commit = s(&c["sha"]);
        if commit.is_empty() {
            return Err(Error::Other("unexpected answer from GitHub".into()));
        }
        if commit == known {
            return Ok(None);
        }
        let repo = self.json(&format!("/repos/{}", self.repo)).await?;
        Ok(Some(Head { branch: s(&repo["default_branch"]), commit, date: s(&c["commit"]["committer"]["date"]), description: s(&repo["description"]), owner: s(&repo["owner"]["login"]), etag: new_tag }))
    }

    async fn tree(&self, commit: &str) -> Result<Tree> {
        let v = self.json(&format!("/repos/{}/git/trees/{commit}?recursive=1", self.repo)).await?;
        let files = v["tree"]
            .as_array()
            .ok_or_else(|| Error::Other("unexpected answer from GitHub".into()))?
            .iter()
            .filter(|f| f["type"] == "blob" && f["mode"] != "120000")
            .map(|f| TreeFile { path: s(&f["path"]), git_sha: s(&f["sha"]), size: f["size"].as_u64().unwrap_or(0) })
            .collect();
        Ok(Tree { files, truncated: v["truncated"].as_bool().unwrap_or(false) })
    }

    async fn read(&self, commit: &str, path: &str) -> Result<Vec<u8>> {
        const LIMIT: usize = 128 << 20;
        let r = self.get(&format!("{}/{}/{commit}/{}", self.raw, self.repo, encode(path)), "").await?.ok_or(Error::Http(304))?;
        if r.content_length().unwrap_or(0) as usize > LIMIT {
            return Err(Error::Other("the file is too large".into()));
        }
        Ok(r.bytes().await.map_err(|e| Error::Offline(e.without_url().to_string()))?.to_vec())
    }

    async fn history(&self, commit: &str, path: &str) -> Result<Vec<Version>> {
        let v = self.json(&format!("/repos/{}/commits?sha={commit}&per_page=100&path={}", self.repo, encode(path))).await?;
        Ok(v.as_array()
            .into_iter()
            .flatten()
            .map(|c| Version {
                commit: s(&c["sha"]),
                date: s(&c["commit"]["committer"]["date"]),
                author: s(&c["commit"]["author"]["name"]),
                message: crate::clip(&s(&c["commit"]["message"]), 160),
                git_sha: String::new(),
                sha256: String::new(),
                size: 0,
                seen: String::new(),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for t in ["https://github.com/speeduino/Tunes", "github.com/speeduino/Tunes/", "speeduino/Tunes.git", "https://github.com/speeduino/Tunes/tree/master/BMW"] {
            assert_eq!(repo_name(t).as_deref(), Some("speeduino/Tunes"), "{t}");
        }
        for t in ["", "speeduino", "https://example.com/a/b/c", "a/..", "a b/c"] {
            assert_eq!(repo_name(t).filter(|n| !n.starts_with("https:")), None, "{t}");
        }
        assert_eq!(encode("Mazda/NA6 PNP #1+é.msq"), "Mazda/NA6%20PNP%20%231%2B%C3%A9.msq");
    }
}
