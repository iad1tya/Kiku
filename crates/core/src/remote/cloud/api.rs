use super::super::{Error, Sha};
use serde::{Deserialize, Serialize};

pub const PROTOCOL: u32 = 1;

pub const FORMAT: u32 = 6;

pub const MAX_REQUEST_BYTES: u64 = 32 * 1024 * 1024;

pub const MAX_FILE_BYTES: u64 = 1024 * 1024 * 1024;

pub const QUOTA_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub const MAX_FILES_PER_LIBRARY: u64 = 500_000;

pub const MAX_SHAS_PER_REQUEST: usize = 1000;

pub const MAX_BATCH_BYTES: u64 = 16 * 1024 * 1024;

pub const MAX_UPLOAD_OBJECTS: usize = 40;

pub const MAX_INLINE_BYTES: u64 = 8 * 1024 * 1024;
pub const REQUESTS_PER_MINUTE: u32 = 600;
pub const UPLOAD_BYTES_PER_HOUR: u64 = 2 * 1024 * 1024 * 1024;

pub const COMMITS_PER_WINDOW: u32 = 20;
pub const COMMIT_WINDOW_SECONDS: u32 = 10;
pub const AUTH_PER_IP_PER_MINUTE: u32 = 20;

pub const H_PROTOCOL: &str = "Kiku-Protocol";

pub const H_APP: &str = "Kiku-App";

pub const H_OBJECT: &str = "Kiku-Object";

pub const ERRORS: &[(&str, u16)] = &[
    ("bad_request", 400),
    ("bad_object", 400),
    ("unauthorized", 401),
    ("forbidden", 403),
    ("closed_beta", 403),
    ("not_found", 404),
    ("head_moved", 409),
    ("missing_objects", 409),
    ("gone", 410),
    ("too_large", 413),
    ("quota_exceeded", 413),
    ("upgrade_required", 426),
    ("rate_limited", 429),
    ("internal", 500),
    ("unavailable", 503),
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody { pub error: ErrorInfo }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorInfo {
    pub code: String,
    pub message: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<u64>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<Vec<Sha>>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<Head>,
}

impl ErrorBody {
    pub fn new(code: &str, message: impl Into<String>) -> Self { ErrorBody { error: ErrorInfo { code: code.into(), message: message.into(), retry_after: None, missing: None, head: None } } }
    pub fn status(&self) -> u16 { ERRORS.iter().find(|(c, _)| *c == self.error.code).map_or(500, |(_, s)| *s) }
}

pub const CLOSED_BETA: &str = "Kiku sync is in a closed beta, and this Google account isn't on the list yet.";

pub fn error_from(status: u16, body: &[u8], now: u64) -> Error {
    let b: Option<ErrorBody> = serde_json::from_slice(body).ok();
    let msg = b.as_ref().map_or_else(|| format!("HTTP {status}"), |b| b.error.message.clone());
    let code = b.as_ref().map(|b| b.error.code.as_str()).unwrap_or("");
    let retry = b.as_ref().and_then(|b| b.error.retry_after);
    match (code, status) {
        ("closed_beta", _) => Error::Auth(CLOSED_BETA.into()),
        ("unauthorized" | "forbidden", _) | (_, 401 | 403) => Error::Auth(msg),
        ("not_found" | "gone", _) | (_, 404 | 410) => Error::NotFound(msg),
        ("head_moved", _) => Error::Rejected,
        ("too_large" | "quota_exceeded", _) | (_, 413) => Error::Quota(msg),
        ("upgrade_required", _) | (_, 426) => Error::Upgrade,
        ("rate_limited", _) | (_, 429) => Error::RateLimited { reset: retry.map(|r| now + r) },

        (_, 500..=599) => Error::Offline(msg),
        _ => Error::Other(msg),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoogleSignIn {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id_token: String,
    #[serde(flatten, default, skip_serializing_if = "Option::is_none")]
    pub code: Option<GoogleCode>,

    pub device_id: String,
    pub device_name: String,

    pub platform: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoogleCode { pub code: String, pub code_verifier: String, pub redirect_uri: String, pub nonce: String }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppleSignIn {
    pub identity_token: String,
    pub authorization_code: String,
    pub nonce: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmailStart { pub email: String }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmailSent { pub resend_after: u64, pub expires_in: u64 }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmailSignIn { pub email: String, pub code: String, pub device_id: String, pub device_name: String, pub platform: String }

pub const EMAIL_CODE_WRONG: &str = "that code isn't right";
pub const EMAIL_CODE_EXPIRED: &str = "that code has expired or was used; ask for a new one";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedIn { pub token: String, pub user: User }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub email: String,
    pub name: String,
    #[serde(default)]
    pub picture: Option<String>,
    pub plan: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Me { pub user: User, pub usage: Usage, pub limits: Limits, #[serde(default)] pub sign_ins: Vec<SignInMethod> }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignInMethod { pub provider: String, pub email: String }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "provider", rename_all = "lowercase")]
pub enum LinkSignIn {
    Google {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        id_token: String,
        #[serde(flatten, default, skip_serializing_if = "Option::is_none")]
        code: Option<GoogleCode>,
    },
    Apple { identity_token: String, #[serde(skip_serializing_if = "String::is_empty")] authorization_code: String, nonce: String, #[serde(skip_serializing_if = "Option::is_none")] name: Option<String> },
    Email { email: String, code: String },
}

pub const LINK_IN_USE: &str = "it signs in to another Kiku account that has folders";
pub const LINK_HAS_ONE: &str = "this account already signs in with another account of that kind";

#[derive(Deserialize)]
pub struct SignIns { pub sign_ins: Vec<SignInMethod> }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub id: String,

    pub kind: String,
    pub device_name: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub app_version: String,
    pub created: u64,
    pub last_seen: u64,
    #[serde(default)]
    pub current: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sessions { pub sessions: Vec<Session> }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revoked { pub revoked: u32, pub current: bool }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {

    pub current: u64,

    pub history: u64,
    pub quota: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    pub max_file_bytes: u64,
    pub max_files_per_library: u64,
    pub upload_bytes_per_hour: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Library {
    pub id: String,
    pub name: String,
    pub format: u32,
    pub head: Option<Sha>,

    pub created: u64,
    pub updated: u64,
    pub bytes: u64,
    pub files: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewLibrary { pub name: String, pub format: u32 }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameLibrary { pub name: String }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Libraries { pub libraries: Vec<Library> }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeletedLibrary {
    #[serde(flatten)]
    pub library: Library,
    pub deleted: u64,
    pub purge_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeletedLibraries { pub libraries: Vec<DeletedLibrary> }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Amount { pub bytes: u64, pub files: u64 }

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Space { pub usage: Usage, pub libraries: Vec<LibrarySpace>, #[serde(default)] pub deleted: Vec<LibrarySpace> }

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibrarySpace {
    pub id: String,
    pub name: String,

    #[serde(default)]
    pub deleted: Option<u64>,
    pub current: Amount,
    pub kinds: Kinds,
    pub history: Amount,
    #[serde(default)]
    pub largest: Vec<Sized>,
    #[serde(default)]
    pub largest_history: Vec<Kept>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kinds { pub documents: Amount, pub attachments: Amount, pub trash: Amount, pub other: Amount }

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sized { pub path: String, pub size: u64 }

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept { pub path: String, pub bytes: u64, pub versions: u64, pub deleted: bool }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewExport { pub history: bool }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Export {
    pub id: String,

    pub status: String,
    pub history: bool,
    pub created: u64,
    pub ready: Option<u64>,
    pub expires: Option<u64>,
    pub bytes: u64,
    pub files: u64,
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exports { pub exports: Vec<Export> }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteAccount { pub confirm: String }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Head { pub commit: Option<Sha>, pub seq: u64 }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveHead { pub expect: Option<Sha>, pub commit: Sha }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Push { pub expect: Option<Sha>, pub commit: Sha }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangesFrom {
    pub from: Option<Sha>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Sha>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes { pub head: Head, pub to: Option<Sha>, pub changes: Option<Vec<ChangedFile>> }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedFile {
    pub path: String,
    pub before: Option<Sha>,
    pub sha: Option<Sha>,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chunks: Option<Sha>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Log { pub commits: Vec<LogEntry> }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    pub seq: u64,
    pub commit: Sha,
    pub parent: Option<Sha>,
    pub time: u64,
    pub device_name: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct History { pub versions: Vec<FileVersion> }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileVersion {
    pub commit: Sha,

    pub sha: Option<Sha>,
    pub size: u64,
    pub time: u64,
    pub device_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restore { pub commit: Sha }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shas { pub shas: Vec<Sha> }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Missing { pub missing: Vec<Sha> }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub ok: bool,
    pub protocol: u32,

    pub min_protocol: u32,

    #[serde(default)]
    pub min_app: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Live {

    Head { commit: Option<Sha>, seq: u64 },
    Ping,
    Pong,
}

pub fn encode_batch(objects: &[(&str, super::Kind, &[u8])]) -> Vec<u8> {
    let mut out = vec![];
    for (sha, kind, bytes) in objects {
        out.extend_from_slice(format!("{sha} {} {}\n", kind.name(), bytes.len()).as_bytes());
        out.extend_from_slice(bytes);
    }
    out
}

pub fn encode_framed(head: &impl Serialize, objects: &[(&str, super::Kind, &[u8])]) -> Vec<u8> {
    let mut out = serde_json::to_vec(head).expect("a request encodes");
    out.push(b'\n');
    out.extend(encode_batch(objects));
    out
}

pub fn decode_framed<T: serde::de::DeserializeOwned>(b: &[u8]) -> Result<(T, Vec<(Sha, super::Kind, Vec<u8>)>), Error> {
    let nl = b.iter().position(|&c| c == b'\n').ok_or_else(|| Error::Other("bad framing".into()))?;
    let head = serde_json::from_slice(&b[..nl]).map_err(|e| Error::Other(format!("bad framing: {e}")))?;
    Ok((head, decode_batch(&b[nl + 1..])?))
}

pub fn decode_batch(mut b: &[u8]) -> Result<Vec<(Sha, super::Kind, Vec<u8>)>, Error> {
    let bad = || Error::Other("bad batch response".into());
    let mut out = vec![];
    while !b.is_empty() {
        let nl = b.iter().position(|&c| c == b'\n').ok_or_else(bad)?;
        let line = std::str::from_utf8(&b[..nl]).map_err(|_| bad())?;
        let mut parts = line.split(' ');
        let (Some(sha), Some(kind), Some(len), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return Err(bad()) };
        let kind = super::Kind::parse(kind).ok_or_else(bad)?;
        let len: usize = len.parse().map_err(|_| bad())?;
        let body = b.get(nl + 1..nl + 1 + len).ok_or_else(bad)?;
        out.push((sha.to_string(), kind, body.to_vec()));
        b = &b[nl + 1 + len..];
    }
    Ok(out)
}
