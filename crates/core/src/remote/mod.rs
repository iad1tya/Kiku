pub mod cloud;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
mod curl;
pub mod engine;
mod fake;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
pub mod proxy;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
mod ureq_http;
mod github;
mod tar;

#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
pub use curl::CurlHttp;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
pub use ureq_http::UreqHttp;
pub use fake::FakeRemote;
pub use github::GitHub;

pub type Sha = String;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {

    Offline(String),

    Auth(String),

    NotFound(String),

    Rejected,

    RateLimited { reset: Option<u64> },

    Quota(String),

    Upgrade,

    Local(String),
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Error::Offline(m) => write!(f, "offline: {m}"),
            Error::Auth(m) => write!(f, "not signed in or not allowed: {m}"),
            Error::NotFound(m) => write!(f, "not found: {m}"),
            Error::Rejected => write!(f, "the branch moved: pull first"),
            Error::RateLimited { reset: Some(t) } => write!(f, "rate limited until {t}"),
            Error::RateLimited { reset: None } => write!(f, "rate limited"),
            Error::Quota(m) => write!(f, "out of space: {m}"),
            Error::Upgrade => write!(f, "update Kiku to keep syncing"),
            Error::Local(m) => write!(f, "this device: {m}"),
            Error::Other(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

pub trait Http {
    fn send(&self, req: Request) -> Result<Response>;

    fn send_counted(&self, req: Request, sent: &dyn Fn(u64)) -> Result<Response> {
        let n = req.body.as_ref().map_or(0, |b| b.len() as u64);
        let r = self.send(req)?;
        sent(n);
        Ok(r)
    }

    fn send_until(&self, req: Request, sent: &dyn Fn(u64), stop: &std::sync::Arc<std::sync::atomic::AtomicBool>) -> Result<Response> {
        if stop.load(std::sync::atomic::Ordering::SeqCst) { return Err(Error::Offline(PAUSED.into())) }
        self.send_counted(req, sent)
    }
}

pub const PAUSED: &str = "paused";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub status: Status,

    pub sha: Option<Sha>,

    pub previous: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status { Added, Modified, Removed, Renamed }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub sha: Sha,
    pub size: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sent { pub files: (u64, u64), pub bytes: (u64, u64) }

pub trait SyncRemote {

    fn head(&self, branch: &str) -> Result<Option<Sha>>;

    fn changed(&self, from: &str, to: &str) -> Result<Vec<Change>>;

    fn tree(&self, commit: &str) -> Result<Vec<Entry>>;
    fn blob(&self, sha: &str) -> Result<Vec<u8>>;

    fn snapshot(&self, commit: &str) -> Result<Vec<(String, Vec<u8>)>>;

    fn blobs(&self, shas: &[Sha]) -> Result<std::collections::HashMap<Sha, Vec<u8>>> {
        shas.iter().map(|s| Ok((s.clone(), self.blob(s)?))).collect()
    }

    fn prefetch(&self, _shas: &[Sha]) {}

    fn blob_parts(&self, sha: &str, part: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()> { part(&self.blob(sha)?) }

    fn commit(&self, branch: &str, parent: Option<&str>, changes: &[(String, Option<Vec<u8>>)], message: &str) -> Result<Sha>;

    fn commit_sent(&self, branch: &str, parent: Option<&str>, changes: &[(String, Option<Vec<u8>>)], message: &str, _sent: &dyn Fn(Sent)) -> Result<Sha> { self.commit(branch, parent, changes, message) }

    fn messages(&self, _from: &str, _to: &str) -> Result<Vec<String>> { Ok(vec![]) }

    fn tried(&self) -> Option<Sha> { None }

    fn descends(&self, head: &str, commit: &str, _since: Option<&str>) -> Result<bool> { Ok(head == commit) }
}

pub use crate::sync_base::blob_sha;

pub fn safe_path(path: &str) -> bool {
    !path.is_empty()
        && path.split('/').all(|p| {
            !p.is_empty() && p != "." && p != ".." && !p.ends_with(['.', ' '])
                && !p.chars().any(|c| matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control())
        })
}

#[cfg(test)]
mod tests;
