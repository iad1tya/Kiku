use super::api::{self, FileVersion, Libraries, Library, Log, Me, NewLibrary, SignedIn, User};
use super::conflict;
use super::status::{Phase, Reason, SyncState};
use super::{QuietCloud, Session, now};
use super::super::engine::{self, Dir, First, Folder, Local, Options, Outcome, State};
use super::super::{Entry, Error, Http, Request, Result, SyncRemote, safe_path};
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
use super::super::UreqHttp;
use crate::vfs::PathExt;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const DEFAULT_API: &str = "https://api.kiki.iad1tya.cyou";

pub const BATCH_FILES: usize = if cfg!(test) { 50 } else { 500 };

pub const BATCH_BYTES: u64 = 200 * 1024 * 1024;
#[cfg(not(target_family = "wasm"))]
const KEYCHAIN_SERVICE: &str = "com.kiku.iad1tya.cloud";

static API_OVERRIDE: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);
static KEYCHAIN_DENIED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn normalize_api_url(s: &str) -> String {
    let s = s.trim().trim_end_matches('/');
    if s.is_empty() {
        return String::new();
    }
    if s.starts_with("https://") || s.starts_with("http://") {
        s.to_string()
    } else {
        format!("https://{s}")
    }
}

pub fn set_api_override(url: Option<String>) {
    let clean = url.map(|s| normalize_api_url(&s)).filter(|s| !s.is_empty());
    *API_OVERRIDE.write().unwrap_or_else(|e| e.into_inner()) = clean;
}

pub fn valid_api_url(s: &str) -> bool {
    let s = normalize_api_url(s);
    if s.is_empty() || s.chars().any(char::is_whitespace) {
        return false;
    }
    let rest = s.strip_prefix("https://").or_else(|| s.strip_prefix("http://")).unwrap_or("");
    let host = rest.split('/').next().unwrap_or("");
    !host.is_empty() && (host.contains('.') || host.starts_with("localhost"))
}

pub fn api_base() -> String {
    let clean = |s: &str| Some(s.trim().trim_end_matches('/').to_string()).filter(|s| !s.is_empty());
    std::env::var("QUIET_CLOUD_API").ok().and_then(|s| clean(&s))
        .or_else(|| option_env!("QUIET_CLOUD_API").and_then(clean))
        .or_else(|| API_OVERRIDE.read().unwrap_or_else(|e| e.into_inner()).clone())
        .unwrap_or_else(|| DEFAULT_API.into())
}

pub fn host(base: &str) -> String {
    let h = base.split_once("://").map_or(base, |(_, r)| r);
    h.split('/').next().unwrap_or(h).replace(':', "_")
}

pub fn web_base(base: &str) -> String {
    if base.contains("://api.") || base.contains(".api.") { base.replacen("api.", "app.", 1) } else { base.to_string() }
}

pub fn platform() -> &'static str {
    if cfg!(target_family = "wasm") { return "web" }
    match std::env::consts::OS { "macos" => "macos", "windows" => "windows", "ios" => "ios", "android" => "android", _ => "linux" }
}

pub fn app_header(platform: &str) -> String { format!("{}/{platform}", env!("CARGO_PKG_VERSION")) }

#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
pub fn http_for(base: &str, proxy: Option<&str>) -> Arc<dyn Http + Send + Sync> {
    if base.starts_with("http://") { Arc::new(UreqHttp::local()) } else { Arc::new(UreqHttp::new(proxy)) }
}

fn local(p: &Path, e: impl std::fmt::Display) -> Error { Error::Local(format!("{}: {e}", p.display())) }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {

    pub key: String,
    pub path: PathBuf,
    pub library: String,

    #[serde(default)]
    pub merge: bool,

    #[serde(default)]
    pub paused: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {

    #[serde(default)]
    pub device_id: String,

    #[serde(default)]
    pub user: Option<User>,

    #[serde(default)]
    pub expired: bool,
    #[serde(default)]
    pub folders: Vec<Link>,

    #[serde(default)]
    pub former: std::collections::BTreeMap<String, String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker: Option<String>,
}

impl Config {
    pub fn link(&self, key: &str) -> Option<&Link> { self.folders.iter().find(|l| l.key == key) }

    pub fn unlink(&mut self, key: &str) -> Option<Link> {
        let l = self.link(key).cloned();
        self.folders.retain(|x| x.key != key);
        if let Some(l) = &l { self.former.insert(key.into(), l.library.clone()); }
        l
    }
    pub fn link_mut(&mut self, key: &str) -> Option<&mut Link> { self.folders.iter_mut().find(|l| l.key == key) }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device { pub id: String, pub name: String }

#[derive(Clone, Debug)]
pub struct Home {

    pub data: PathBuf,
    pub base: String,

    keychain: bool,

    pub ahead: super::Ahead,
}

impl Home {

    pub fn new() -> Home {
        let base = api_base();
        match std::env::var_os("QUIET_CLOUD_HOME").filter(|v| !v.is_empty()) {
            Some(d) => Home { data: PathBuf::from(d), base, keychain: false, ahead: Default::default() },
            None => Home { data: crate::store::local_data_dir(), base, keychain: !cfg!(test) && std::env::var_os("QUIET_MD_HOME").is_none(), ahead: Default::default() },
        }
    }

    pub fn at(data: &Path, base: &str) -> Home { Home { data: data.into(), base: base.into(), keychain: false, ahead: Default::default() } }

    pub fn dir(&self) -> PathBuf { self.data.join("cloud").join(host(&self.base)) }
    fn config_file(&self) -> PathBuf { self.dir().join("config.json") }

    pub fn state_dir(&self, key: &str) -> PathBuf { self.dir().join("folders").join(key) }
    pub fn objects(&self, user: &str) -> PathBuf { self.dir().join("objects").join(user) }

    pub fn load(&self) -> Config {
        let mut c: Config = crate::vfs::read(self.config_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        for l in &mut c.folders { l.path = crate::paths::rehome(std::mem::take(&mut l.path)) }
        c
    }

    pub fn save(&self, c: &Config) -> Result<()> {
        let p = self.config_file();
        if let Some(d) = p.parent() { crate::vfs::create_dir_all(d).map_err(|e| local(d, e))? }
        crate::store::write_atomic(&p, &serde_json::to_vec_pretty(c).expect("config encodes")).map_err(|e| local(&p, e))
    }

    pub fn update<T>(&self, f: impl FnOnce(&mut Config) -> T) -> Result<T> {
        let _l = self.lock_file("config.lock", true)?;
        let mut c = self.load();
        let r = f(&mut c);
        self.save(&c)?;
        Ok(r)
    }

    fn lock_file(&self, name: &str, wait: bool) -> Result<Option<crate::vfs::File>> {
        let p = self.dir().join(name);
        if let Some(d) = p.parent() { crate::vfs::create_dir_all(d).map_err(|e| local(d, e))? }
        let f = crate::vfs::OpenOptions::new().create(true).truncate(false).write(true).open(&p).map_err(|e| local(&p, e))?;
        if wait { f.lock().map_err(|e| local(&p, e))?; return Ok(Some(f)) }
        match f.try_lock() { Ok(()) => Ok(Some(f)), Err(std::fs::TryLockError::WouldBlock) => Ok(None), Err(std::fs::TryLockError::Error(e)) => Err(local(&p, e)) }
    }

    pub fn folder_lock(&self, key: &str, wait: bool) -> Result<Option<crate::vfs::File>> { self.lock_file(&format!("folders/{key}.lock"), wait) }

    pub fn device(&self) -> Result<Device> {
        let d = crate::store::device();
        let own = self.keychain || (!cfg!(test) && self.data == crate::store::local_data_dir());
        let id = self.update(|c| {
            if c.device_id.is_empty() { c.device_id = if own { d.id.clone() } else { uuid::Uuid::new_v4().to_string() } }
            c.device_id.clone()
        })?;
        Ok(Device { id, name: d.label() })
    }

    fn token_file(&self) -> PathBuf { self.dir().join("session") }

    #[cfg(target_os = "ios")]
    fn entry(&self) -> Option<keyring_core::Entry> {
        static STORE: std::sync::OnceLock<Option<Arc<keyring_core::CredentialStore>>> = std::sync::OnceLock::new();
        if !self.keychain { return None }
        let store = STORE.get_or_init(|| apple_native_keyring_store::protected::Store::new().ok().map(|s| s as Arc<keyring_core::CredentialStore>));
        keyring_core::Entry::new_in_store(store.as_ref()?, KEYCHAIN_SERVICE, &host(&self.base)).ok()
    }

    #[cfg(target_os = "android")]
    fn entry(&self) -> Option<keyring_core::Entry> { if self.keychain { keyring_core::Entry::new(KEYCHAIN_SERVICE, &host(&self.base)).ok() } else { None } }
    #[cfg(not(any(target_family = "wasm", target_os = "ios", target_os = "android")))]
    fn entry(&self) -> Option<keyring::Entry> { if self.keychain { keyring::Entry::new(KEYCHAIN_SERVICE, &host(&self.base)).ok() } else { None } }

    #[cfg(target_family = "wasm")]
    fn entry(&self) -> Option<NoKeychain> { None }

    pub fn token(&self) -> Option<String> {
        if let Ok(t) = crate::vfs::read_to_string(self.token_file()) {
            let t = t.trim().to_string();
            if !t.is_empty() { return Some(t); }
        }
        if !KEYCHAIN_DENIED.load(std::sync::atomic::Ordering::Relaxed) && let Some(e) = self.entry() {
            match e.get_password() {
                Ok(t) if !t.is_empty() => return Some(t),
                Ok(_) => {}
                #[cfg(not(any(target_family = "wasm", target_os = "ios", target_os = "android")))]
                Err(keyring::Error::NoEntry) => {}
                #[cfg(any(target_os = "ios", target_os = "android"))]
                Err(keyring_core::Error::NoEntry) => {}
                Err(_) => { KEYCHAIN_DENIED.store(true, std::sync::atomic::Ordering::Relaxed); }
            }
        }
        None
    }

    pub fn set_token(&self, token: &str) -> Result<()> {
        if !self.token_file().exists() && !KEYCHAIN_DENIED.load(std::sync::atomic::Ordering::Relaxed) && let Some(e) = self.entry() {
            if e.set_password(token).is_ok() {
                let _ = crate::vfs::remove_file(self.token_file());
                return Ok(());
            }
            KEYCHAIN_DENIED.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let p = self.token_file();
        if let Some(d) = p.parent() { crate::vfs::create_dir_all(d).map_err(|e| local(d, e))? }
        crate::store::write_atomic(&p, token.as_bytes()).map_err(|e| local(&p, e))?;
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)); }
        Ok(())
    }

    pub fn forget_token(&self) {
        if !self.token_file().exists() && !KEYCHAIN_DENIED.load(std::sync::atomic::Ordering::Relaxed) && let Some(e) = self.entry() { let _ = e.delete_credential(); }
        let _ = crate::vfs::remove_file(self.token_file());
    }

    pub fn api(&self, http: Arc<dyn Http + Send + Sync>, platform: &str) -> Api { Api { http, base: self.base.clone(), token: self.token(), app: app_header(platform) } }

    pub fn last_state(&self, key: &str) -> Option<SyncState> {
        crate::vfs::read(self.state_dir(key).join("status.json")).ok().and_then(|b| serde_json::from_slice(&b).ok())
    }

    pub fn set_last_state(&self, key: &str, s: &SyncState) {
        let d = self.state_dir(key);

        if crate::vfs::create_dir_all(&d).is_ok() { let _ = crate::store::write_atomic_with(&d.join("status.json"), &serde_json::to_vec(s).expect("status encodes"), false, crate::store::Flush::Ordered); }
    }

    pub fn other_sync(&self, key: &str) -> bool { crate::vfs::metadata(self.data.join("sync").join(key).join("github.json")).is_ok() }

    pub fn conflicts(&self, key: &str) -> usize { conflict::count(&self.data, key) }
}

impl Default for Home { fn default() -> Self { Home::new() } }

#[cfg(target_family = "wasm")]
struct NoKeychain;
#[cfg(target_family = "wasm")]
impl NoKeychain {
    fn get_password(&self) -> std::result::Result<String, ()> { Err(()) }
    fn set_password(&self, _: &str) -> std::result::Result<(), ()> { Err(()) }
    fn delete_credential(&self) -> std::result::Result<(), ()> { Err(()) }
}

pub struct Api { pub http: Arc<dyn Http + Send + Sync>, pub base: String, pub token: Option<String>, pub app: String }

pub fn query(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

impl Api {
    fn call<T: serde::de::DeserializeOwned>(&self, method: &str, path: &str, body: Option<serde_json::Value>) -> Result<T> {
        let mut headers = vec![(api::H_PROTOCOL.into(), api::PROTOCOL.to_string()), (api::H_APP.into(), self.app.clone())];
        if let Some(t) = &self.token && !t.is_empty() { headers.push(("Authorization".into(), format!("Bearer {t}"))) }
        if body.is_some() { headers.push(("Content-Type".into(), "application/json".into())) }
        let r = self.http.send(Request { method: method.into(), url: format!("{}{path}", self.base), headers, body: body.map(|b| b.to_string().into_bytes()) })?;
        if !(200..300).contains(&r.status) { return Err(api::error_from(r.status, &r.body, now() / 1000)) }
        let body = if r.body.is_empty() { b"null".to_vec() } else { r.body };
        serde_json::from_slice(&body).map_err(|e| Error::Other(format!("{path}: {e}")))
    }

    pub fn sign_in(&self, id_token: &str, device: &Device, platform: &str) -> Result<SignedIn> {
        let b = api::GoogleSignIn { id_token: id_token.into(), code: None, device_id: device.id.clone(), device_name: device.name.clone(), platform: platform.into() };
        self.call("POST", "/v1/auth/google", Some(serde_json::to_value(b).expect("encodes")))
    }

    pub fn sign_in_code(&self, code: &api::GoogleCode, device: &Device, platform: &str) -> Result<SignedIn> {
        let b = api::GoogleSignIn { id_token: String::new(), code: Some(code.clone()), device_id: device.id.clone(), device_name: device.name.clone(), platform: platform.into() };
        self.call("POST", "/v1/auth/google", Some(serde_json::to_value(b).expect("encodes")))
    }

    pub fn sign_in_apple(&self, a: &Apple, device: &Device, platform: &str) -> Result<SignedIn> {
        let b = api::AppleSignIn { identity_token: a.identity_token.clone(), authorization_code: a.authorization_code.clone(), nonce: a.nonce.clone(), name: a.name.clone(), device_id: device.id.clone(), device_name: device.name.clone(), platform: platform.into() };
        self.call("POST", "/v1/auth/apple", Some(serde_json::to_value(b).expect("encodes")))
    }
    pub fn status(&self) -> Result<api::Status> { self.call("GET", "/v1/status", None) }

    pub fn email_start(&self, email: &str) -> Result<api::EmailSent> {
        self.call("POST", "/v1/auth/email/start", Some(serde_json::to_value(api::EmailStart { email: email.into() }).expect("encodes")))
    }

    pub fn sign_in_email(&self, email: &str, code: &str, device: &Device, platform: &str) -> Result<SignedIn> {
        let b = api::EmailSignIn { email: email.into(), code: code.into(), device_id: device.id.clone(), device_name: device.name.clone(), platform: platform.into() };
        self.call("POST", "/v1/auth/email/verify", Some(serde_json::to_value(b).expect("encodes")))
    }
    pub fn logout(&self) -> Result<()> { self.call::<serde_json::Value>("POST", "/v1/auth/logout", None).map(|_| ()) }
    pub fn me(&self) -> Result<Me> { self.call("GET", "/v1/me", None) }

    pub fn link(&self, b: &api::LinkSignIn) -> Result<Vec<api::SignInMethod>> {
        self.call::<api::SignIns>("POST", "/v1/me/sign-ins", Some(serde_json::to_value(b).expect("encodes"))).map(|s| s.sign_ins)
    }

    pub fn unlink(&self, provider: &str) -> Result<Vec<api::SignInMethod>> { self.call::<api::SignIns>("DELETE", &format!("/v1/me/sign-ins/{provider}"), None).map(|s| s.sign_ins) }

    pub fn sessions(&self) -> Result<Vec<api::Session>> { self.call::<api::Sessions>("GET", "/v1/sessions", None).map(|s| s.sessions) }

    pub fn revoke(&self, id: Option<&str>) -> Result<api::Revoked> {
        self.call("DELETE", &id.map_or_else(|| "/v1/sessions".into(), |i| format!("/v1/sessions/{i}")), None)
    }
    pub fn libraries(&self) -> Result<Vec<Library>> { self.call::<Libraries>("GET", "/v1/libraries", None).map(|l| l.libraries) }
    pub fn create(&self, name: &str) -> Result<Library> { self.call("POST", "/v1/libraries", Some(serde_json::to_value(NewLibrary { name: name.into(), format: api::FORMAT }).expect("encodes"))) }
    pub fn remove(&self, id: &str) -> Result<()> { self.call::<serde_json::Value>("DELETE", &format!("/v1/libraries/{id}"), None).map(|_| ()) }

    pub fn rename(&self, id: &str, name: &str) -> Result<Library> { self.call("PATCH", &format!("/v1/libraries/{id}"), Some(serde_json::to_value(api::RenameLibrary { name: name.into() }).expect("encodes"))) }

    pub fn deleted(&self) -> Result<Vec<api::DeletedLibrary>> { self.call::<api::DeletedLibraries>("GET", "/v1/libraries?deleted=1", None).map(|l| l.libraries) }
    pub fn undelete(&self, id: &str) -> Result<Library> { self.call("POST", &format!("/v1/libraries/{id}/undelete"), None) }

    pub fn space(&self) -> Result<api::Space> { self.call("GET", "/v1/me/space", None) }

    pub fn clear_history(&self, id: &str) -> Result<api::Space> { self.call("POST", &format!("/v1/libraries/{id}/history/clear"), None) }

    pub fn purge(&self, id: &str) -> Result<api::Space> { self.call("POST", &format!("/v1/libraries/{id}/purge"), None) }

    pub fn start_export(&self, history: bool) -> Result<api::Export> { self.call("POST", "/v1/me/export", Some(serde_json::to_value(api::NewExport { history }).expect("encodes"))) }

    pub fn exports(&self) -> Result<Vec<api::Export>> { self.call::<api::Exports>("GET", "/v1/me/export", None).map(|e| e.exports) }
    pub fn export(&self, id: &str) -> Result<api::Export> { self.call("GET", &format!("/v1/me/export/{id}"), None) }

    pub fn delete_account(&self, confirm: &str) -> Result<()> { self.call::<serde_json::Value>("DELETE", "/v1/me", Some(serde_json::to_value(api::DeleteAccount { confirm: confirm.into() }).expect("encodes"))).map(|_| ()) }

    pub fn history(&self, library: &str, path: &str) -> Result<Vec<FileVersion>> {

        self.call::<api::History>("POST", &format!("/v1/libraries/{library}/history"), Some(serde_json::json!({ "path": path }))).map(|h| h.versions)
    }
    pub fn log(&self, library: &str, limit: usize) -> Result<Log> { self.call("GET", &format!("/v1/libraries/{library}/log?limit={limit}"), None) }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Apple { pub identity_token: String, pub authorization_code: String, pub nonce: String, pub name: Option<String> }

pub fn sign_in(home: &Home, http: Arc<dyn Http + Send + Sync>, id_token: &str, platform: &str) -> Result<User> {
    let device = home.device()?;
    let s = home.api(http, platform).sign_in(id_token, &device, platform)?;
    keep(home, s)
}

pub fn sign_in_code(home: &Home, http: Arc<dyn Http + Send + Sync>, code: &api::GoogleCode, exchange: &dyn Fn() -> Result<String>, platform: &str) -> Result<User> {
    let device = home.device()?;
    let api = home.api(http, platform);
    let s = match api.sign_in_code(code, &device, platform) {
        Err(e) if traded_here(&e) => api.sign_in(&exchange()?, &device, platform)?,
        r => r?,
    };
    keep(home, s)
}

pub fn traded_here(e: &Error) -> bool { matches!(e, Error::Other(m) if m == "id_token" || m == "code") }

pub fn sign_in_apple(home: &Home, http: Arc<dyn Http + Send + Sync>, a: &Apple, platform: &str) -> Result<User> {
    let device = home.device()?;
    let s = home.api(http, platform).sign_in_apple(a, &device, platform)?;
    keep(home, s)
}

pub fn sign_in_email(home: &Home, http: Arc<dyn Http + Send + Sync>, email: &str, code: &str, platform: &str) -> Result<User> {
    let device = home.device()?;
    let s = home.api(http, platform).sign_in_email(email, code, &device, platform)?;
    keep(home, s)
}

pub fn clean_code(s: &str) -> String {
    s.chars().filter_map(|c| match c { '0'..='9' => Some(c), '０'..='９' => char::from_u32(c as u32 - '０' as u32 + '0' as u32), _ => None }).collect()
}

fn keep(home: &Home, s: SignedIn) -> Result<User> {
    home.set_token(&s.token)?;
    let user = s.user.clone();
    home.update(|c| { c.user = Some(user); c.expired = false })?;
    Ok(s.user)
}

pub fn sign_out(home: &Home, http: Arc<dyn Http + Send + Sync>, platform: &str) -> Result<()> {
    let api = home.api(http, platform);
    if api.token.is_some() { let _ = api.logout(); }
    home.forget_token();
    home.update(|c| { c.user = None; c.expired = false; c.folders.clear(); c.former.clear() })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    Synced,

    Paused { done: u64, total: u64 },

    NeedsChoice,
}

pub struct Run<'a> {
    pub home: &'a Home,
    pub http: Arc<dyn Http + Send + Sync>,
    pub token: String,
    pub user: String,
    pub device: Device,
    pub app: String,

    pub stop: Option<Arc<std::sync::atomic::AtomicBool>>,
}

impl Run<'_> {
    pub fn remote(&self, library: &str) -> QuietCloud {
        let s = Session { base: self.home.base.clone(), token: self.token.clone(), device_id: self.device.id.clone(), device_name: self.device.name.clone(), app: self.app.clone() };
        let c = QuietCloud::new(self.http.clone(), s, library).with_cache(self.home.objects(&self.user)).with_stop(self.stop.clone());

        if self.home.ahead.bytes() > 0 { c.with_ahead(self.home.ahead.clone()) } else { c }
    }
    fn api(&self) -> Api { Api { http: self.http.clone(), base: self.home.base.clone(), token: Some(self.token.clone()), app: self.app.clone() } }
}

struct Gate<'a> { inner: &'a dyn Folder, hidden: HashSet<String> }

const GATED: &str = "a held-back file changed remotely";

impl Folder for Gate<'_> {
    fn list(&self) -> Result<Vec<Local>> { Ok(self.inner.list()?.into_iter().filter(|f| !self.hidden.contains(&f.path)).collect()) }
    fn read(&self, path: &str) -> Result<Vec<u8>> { self.inner.read(path) }
    fn write(&self, path: &str, bytes: &[u8]) -> Result<()> { if self.hidden.contains(path) { return Err(Error::Other(GATED.into())) } self.inner.write(path, bytes) }
    fn remove(&self, path: &str) -> Result<()> { if self.hidden.contains(path) { return Err(Error::Other(GATED.into())) } self.inner.remove(path) }
    fn exists(&self, path: &str) -> bool { self.inner.exists(path) }
}

fn absorb(all: &mut Outcome, o: Outcome) {
    all.uploaded.extend(o.uploaded); all.downloaded.extend(o.downloaded); all.merged.extend(o.merged); all.conflicts.extend(o.conflicts);
    all.too_large.extend(o.too_large); all.large.extend(o.large); all.skipped = o.skipped;
    if o.commit.is_some() { all.commit = o.commit }
}

pub fn sync_folder(run: &Run, link: &Link, paused: &dyn Fn() -> bool, progress: &dyn Fn(Phase, u64, u64, Option<(u64, u64)>)) -> Result<(Done, Outcome)> {
    sync_in(run, link, &Dir(link.path.clone()), false, paused, progress)
}

pub fn sync_edit(run: &Run, link: &Link, paused: &dyn Fn() -> bool, progress: &dyn Fn(Phase, u64, u64, Option<(u64, u64)>)) -> Result<(Done, Outcome)> {
    sync_in(run, link, &Dir(link.path.clone()), true, paused, progress)
}

pub fn sync_in(run: &Run, link: &Link, folder: &dyn Folder, assume: bool, paused: &dyn Fn() -> bool, progress: &dyn Fn(Phase, u64, u64, Option<(u64, u64)>)) -> Result<(Done, Outcome)> {

    let at = std::cell::Cell::new((0u64, 0u64));

    let shown = std::cell::Cell::new((Phase::Checking, 0f64));
    let told = |p: Phase, done: u64, total: u64, bytes: Option<(u64, u64)>| {
        let first = matches!(p, Phase::FirstUpload | Phase::FirstDownload);
        if first { at.set((done, total)) }
        let bytes = bytes.map(|(b, all)| {
            if !first || all == 0 { return (b, all) }
            let (q, f) = shown.get();
            let f = if q == p { f.max(b as f64 / all as f64) } else { b as f64 / all as f64 };
            shown.set((p, f.min(1.)));
            (((f.min(1.)) * all as f64) as u64, all)
        });
        progress(p, done, total, bytes)
    };
    match sync_inner(run, link, folder, assume, paused, &told) {
        Err(_) if paused() => { let (done, total) = at.get(); Ok((Done::Paused { done, total }, Outcome::default())) }
        r => { if r.is_ok() { settle_reversed(run, link, folder) } r }
    }
}

fn settle_reversed(run: &Run, link: &Link, folder: &dyn Folder) {
    for (f, c) in conflict::all(&run.home.data, &link.key) {
        if c.reverse && folder.read(&c.path).is_ok_and(|b| conflict::settled(&c, &b)) { let _ = conflict::resolve(&f); }
    }
}

fn sync_inner(run: &Run, link: &Link, folder: &dyn Folder, assume: bool, paused: &dyn Fn() -> bool, progress: &dyn Fn(Phase, u64, u64, Option<(u64, u64)>)) -> Result<(Done, Outcome)> {
    let _lock = run.home.folder_lock(&link.key, true)?;
    if !link.path.fs_is_dir() { return Err(Error::Local(format!("{} is not there", link.path.display()))) }

    let lent = Borrowing { inner: folder, extra: borrowed(&link.path, folder)? };
    let folder: &dyn Folder = if lent.extra.is_empty() { folder } else { &lent };
    let dir = run.home.state_dir(&link.key);
    let mut state = State::load(&dir)?;

    if state.repo != link.library { state = State::new(&link.library, "main"); state.save(&dir)? }
    let remote = run.remote(&link.library);
    let api = run.api();
    let theirs_device = std::cell::OnceCell::new();

    let record = |f: &engine::Found| {
        let (id, name): &(String, String) = theirs_device.get_or_init(|| f.commit.and_then(|c| remote.author(c).ok())
            .unwrap_or_else(|| (String::new(), api.log(&link.library, 1).ok().and_then(|l| l.commits.into_iter().next()).map(|c| c.device_name).unwrap_or_default())));
        if *id == run.device.id { return Ok(()) }
        conflict::save(&run.home.data, &link.key, &conflict::Conflict { reverse: f.reverse, theirs_device_id: id.clone(), ..conflict::from_found(f.path, f.merged, f.theirs, f.places, name, now()) }).map(|_| ())
    };
    let copy = |p: &str| format!("{p}.conflict");
    let message = |paths: &[String]| engine::titles(paths).join("、");

    let window = std::cell::Cell::new((0u64, 0u64, 0u64, 0u64, 0u64));
    let on_sent = |s: crate::remote::Sent| {
        let (files, bytes, these, all_files, all_bytes) = window.get();
        let part = if s.bytes.1 == 0 { these } else { (these as u128 * s.bytes.0.min(s.bytes.1) as u128 / s.bytes.1 as u128) as u64 };
        progress(Phase::FirstUpload, (files + s.files.0).min(all_files), all_files, Some(((bytes + part).min(all_bytes), all_bytes)));
    };
    let mut o = Options::new(&copy, &message);
    o.record_conflict = Some(&record);

    let own = crate::store::device().id;
    o.own = Some(&own);
    o.first = if link.merge { First::Merge } else { First::Ask };
    o.retries = 5;
    o.too_large = api::MAX_FILE_BYTES;
    o.large = api::MAX_FILE_BYTES;

    progress(Phase::Checking, 0, 0, None);
    let mut pending: Vec<Local> = folder.list()?.into_iter().filter(|f| engine::synced(&f.path) && !state.files.contains_key(&f.path)).collect();
    pending.sort_by(|a, b| a.path.cmp(&b.path));
    let bytes: u64 = pending.iter().map(|f| f.size).sum();
    let small = pending.len() <= BATCH_FILES && bytes <= BATCH_BYTES;
    let assumed = assume && small && state.commit.is_some();
    let head = if assumed { state.commit.clone() } else { remote.head_since(state.commit.as_deref())? };
    remote.prime_head(head.clone());

    let first_total = match &head {
        Some(h) if state.commit.is_none() && (pending.is_empty() || link.merge) => {
            let tree: Vec<_> = remote.tree(h)?.into_iter().filter(|e| engine::synced(&e.path)).collect();
            let (total, all) = (tree.len() as u64, tree.iter().map(|e| e.size).sum::<u64>());
            progress(Phase::FirstDownload, (pending.len() as u64).min(total), total, Some((bytes.min(all), all)));
            Some((total, all))
        }
        _ => None,
    };
    let here = pending.len() as u64;
    let on_file = |n: u64, b: u64| if let Some((total, all)) = first_total { progress(Phase::FirstDownload, (here + n).min(total), total, Some(((bytes + b).min(all), all))) };
    if first_total.is_some() { o.on_file = Some(&on_file) }
    o.stop = Some(paused);

    let batched = !small && (head.is_none() || state.commit.is_some());
    let mut all = Outcome::default();
    if batched {

        let mut given: HashSet<String> = HashSet::new();
        let (mut done, mut sent) = (0u64, 0u64);
        o.on_sent = Some(&on_sent);
        progress(Phase::FirstUpload, 0, pending.len() as u64, Some((0, bytes)));
        loop {
            let st = State::load(&dir)?;
            let mut rest: Vec<Local> = folder.list()?.into_iter().filter(|f| engine::synced(&f.path) && !st.files.contains_key(&f.path) && !given.contains(&f.path)).collect();
            rest.sort_by(|a, b| a.path.cmp(&b.path));
            let (total, all_bytes) = (done + rest.len() as u64, sent + rest.iter().map(|f| f.size).sum::<u64>());
            if paused() { return Ok((Done::Paused { done, total }, all)) }
            if rest.is_empty() { break }
            let (mut n, mut size) = (0, 0u64);
            while n < rest.len() && n < BATCH_FILES && (n == 0 || size + rest[n].size <= BATCH_BYTES) { size += rest[n].size; n += 1 }
            let gate = Gate { inner: folder, hidden: rest[n..].iter().map(|f| f.path.clone()).collect() };
            window.set((done, sent, size, total, all_bytes));
            match engine::sync(&gate, &remote, &dir, &o) {
                Ok(out) if out.needs_choice => return Ok((Done::NeedsChoice, out)),
                Ok(out) => absorb(&mut all, out),
                Err(Error::Other(m)) if m == GATED => break,
                Err(e) => return Err(e),
            }
            given.extend(rest[..n].iter().map(|f| f.path.clone()));
            (done, sent) = (done + n as u64, sent + size);
            progress(Phase::FirstUpload, done, total, Some((sent, all_bytes)));
        }

        if !paused() {
            o.on_sent = None;
            let out = engine::sync(folder, &remote, &dir, &o)?;
            if out.needs_choice { return Ok((Done::NeedsChoice, out)) }
            absorb(&mut all, out);
            return Ok((Done::Synced, all))
        }
    }
    if state.commit.is_none() && first_total.is_none() && !pending.is_empty() {
        window.set((0, 0, bytes, here, bytes));
        o.on_sent = Some(&on_sent);
        progress(Phase::FirstUpload, 0, here, Some((0, bytes)));
    }
    let mut out = engine::sync(folder, &remote, &dir, &o)?;
    if out.stopped { return Ok((Done::Paused { done: here + out.downloaded.len() as u64, total: first_total.map_or(0, |t| t.0) }, out)) }

    if assumed && out.commit.is_none() && !out.needs_choice {
        let h = remote.head_since(State::load(&dir)?.commit.as_deref())?;
        remote.prime_head(h);
        out = engine::sync(folder, &remote, &dir, &o)?;
    }
    if out.needs_choice { return Ok((Done::NeedsChoice, out)) }
    absorb(&mut all, out);
    Ok((Done::Synced, all))
}

struct Borrowing<'a> { inner: &'a dyn Folder, extra: BTreeMap<String, PathBuf> }

impl Folder for Borrowing<'_> {
    fn list(&self) -> Result<Vec<Local>> {
        let mut out = self.inner.list()?;
        let own: HashSet<String> = out.iter().map(|f| f.path.clone()).collect();
        for (path, from) in &self.extra {
            if own.contains(path) { continue }
            let Ok(m) = crate::vfs::metadata(from) else { continue };
            let modified = m.modified().ok().and_then(|t| t.duration_since(web_time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
            out.push(Local { path: path.clone(), size: m.len(), modified });
        }
        Ok(out)
    }
    fn read(&self, path: &str) -> Result<Vec<u8>> {
        match self.borrowed(path) {
            Some(from) => crate::vfs::read(from).map_err(|e| Error::Local(format!("{}: {e}", from.display()))),
            None => self.inner.read(path),
        }
    }
    fn write(&self, path: &str, bytes: &[u8]) -> Result<()> {
        if let Some(from) = self.borrowed(path) && crate::vfs::read(from).is_ok_and(|b| b == bytes) { return Ok(()) }
        self.inner.write(path, bytes)
    }
    fn remove(&self, path: &str) -> Result<()> {
        if self.borrowed(path).is_some() { return Ok(()) }
        self.inner.remove(path)
    }
    fn exists(&self, path: &str) -> bool { self.borrowed(path).is_some() || self.inner.exists(path) }
}

impl Borrowing<'_> {

    fn borrowed(&self, path: &str) -> Option<&PathBuf> {
        self.extra.get(path).filter(|from| !self.inner.exists(path) && from.fs_is_file())
    }
}

fn borrowed(root: &Path, folder: &dyn Folder) -> Result<BTreeMap<String, PathBuf>> {
    static LAST: std::sync::Mutex<Vec<(PathBuf, u64, BTreeMap<String, PathBuf>)>> = std::sync::Mutex::new(Vec::new());
    let library = |d: &Path| d.join(".quiet").join("format.json").fs_is_file();
    let outer: Vec<&Path> = root.ancestors().skip(1).filter(|d| library(d)).collect();
    if outer.is_empty() { return Ok(BTreeMap::new()) }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for f in folder.list()? { std::hash::Hash::hash(&(&f.path, f.size, f.modified), &mut h) }
    for d in &outer {
        let dir = crate::store::Store::assets_in(d);
        for f in Dir(dir).list().unwrap_or_default() { std::hash::Hash::hash(&(&f.path, f.size, f.modified), &mut h) }
    }
    let print = std::hash::Hasher::finish(&h);
    if let Some((_, _, b)) = LAST.lock().unwrap().iter().find(|(p, v, _)| p == root && *v == print) { return Ok(b.clone()) }
    let assets = crate::store::Store::assets_in(root);
    let base = crate::paths::portable_in(&assets, root).unwrap_or_else(|| ".assets".into());
    let found: BTreeMap<String, PathBuf> = crate::store::Store::borrowed_assets_at(root).map_err(|e| Error::Local(format!("{e:#}")))?
        .into_iter().map(|(n, from)| (format!("{base}/{n}"), from)).collect();
    let mut last = LAST.lock().unwrap();
    last.retain(|(p, _, _)| p != root);
    last.push((root.to_path_buf(), print, found.clone()));
    Ok(found)
}

pub fn folder_state(prev: &SyncState, r: &Result<(Done, Outcome)>) -> SyncState {
    match r {
        Ok((Done::Paused { done, total }, _)) => SyncState::Paused { done: *done, total: *total },
        Ok((Done::NeedsChoice, _)) => SyncState::Attention(Reason::FirstChoice),
        Ok((Done::Synced, o)) if !o.too_large.is_empty() => SyncState::Attention(Reason::TooLarge { files: o.too_large.clone() }),
        Ok((Done::Synced, o)) if !o.skipped.is_empty() => SyncState::Attention(Reason::BadNames { files: o.skipped.clone() }),
        Ok((Done::Synced, _)) => SyncState::Synced { at: now() },
        Err(e) => match e {
            Error::Offline(_) => SyncState::Offline,
            Error::RateLimited { .. } | Error::Rejected => match prev { SyncState::Syncing { .. } | SyncState::Off => SyncState::Offline, p => p.clone() },
            Error::Quota(_) => SyncState::Attention(Reason::QuotaFull),
            Error::Upgrade => SyncState::Attention(Reason::Upgrade),
            Error::Auth(_) => SyncState::Attention(Reason::SignIn),
            Error::NotFound(_) => SyncState::Attention(Reason::LibraryGone),
            Error::Local(m) => SyncState::Attention(Reason::Local { message: m.clone() }),
            Error::Other(m) => SyncState::Attention(Reason::Other { message: m.clone() }),
        },
    }
}

pub fn retry_at(e: &Error, failures: u32) -> Option<u64> {
    let backoff = |base: u64| now() + (base << failures.min(6)).min(300_000);
    match e {
        Error::RateLimited { reset: Some(t) } => Some((t * 1000).max(now() + 1000)),
        Error::RateLimited { reset: None } | Error::Rejected => Some(backoff(5_000)),
        Error::Offline(_) => Some(backoff(5_000)),

        Error::Other(_) => Some(backoff(10_000)),
        Error::Quota(_) => Some(now() + 600_000),
        Error::Auth(_) | Error::Upgrade | Error::NotFound(_) | Error::Local(_) => None,
    }
}

pub fn turn_on(home: &Home, api: &Api, key: &str, path: &Path, name: &str, join: Option<&str>) -> Result<Link> {
    if home.other_sync(key) { return Err(Error::Local("this folder already syncs with GitHub".into())) }
    let c = home.load();
    if let Some(l) = c.link(key) { return Ok(l.clone()) }
    let libraries = api.libraries()?;
    let free = |l: &&Library| !c.folders.iter().any(|x| x.library == l.id);

    let empty = || crate::remote::engine::Dir(path.to_path_buf()).list().is_ok_and(|l| l.iter().all(|f| f.path.starts_with(".quiet/")));

    let last = State::load(&home.state_dir(key)).ok().map(|s| s.repo).filter(|r| !r.is_empty());
    let last = last.and_then(|r| libraries.iter().find(|l| l.id == r)).filter(free);
    let (library, merge) = match (join, c.former.get(key)) {
        (Some(id), _) => (libraries.iter().find(|l| l.id == id || l.name == id).ok_or_else(|| Error::NotFound(format!("no library {id}")))?.id.clone(), false),
        (None, Some(id)) if libraries.iter().any(|l| &l.id == id) => (id.clone(), true),
        (None, _) if let Some(l) = last => (l.id.clone(), true),
        (None, _) => match libraries.iter().find(|l| l.name == name && free(l)) {

            Some(l) if empty() || same_library(api, path, l) => (l.id.clone(), true),
            _ => (api.create(name)?.id, false),
        },
    };
    let link = Link { key: key.into(), path: path.into(), library, merge, paused: false };
    let l = link.clone();
    home.update(|c| { c.folders.retain(|x| x.key != key); c.former.remove(key); c.folders.push(l) })?;
    Ok(link)
}

fn same_library(api: &Api, path: &Path, library: &Library) -> bool {
    let id = |b: &[u8]| serde_json::from_slice::<serde_json::Value>(b).ok().and_then(|v| v.get("id")?.as_str().map(str::to_string)).filter(|s| !s.is_empty());
    let Some(here) = crate::vfs::read(path.join(engine::FORMAT_FILE)).ok().and_then(|b| id(&b)) else { return false };
    let Some(head) = &library.head else { return false };
    let s = Session { base: api.base.clone(), token: api.token.clone().unwrap_or_default(), device_id: String::new(), device_name: String::new(), app: api.app.clone() };
    let remote = QuietCloud::new(api.http.clone(), s, &library.id);
    let Ok(tree) = remote.tree(head) else { return false };
    tree.iter().find(|e| e.path == engine::FORMAT_FILE).and_then(|e| remote.blob(&e.sha).ok()).and_then(|b| id(&b)) == Some(here)
}

pub fn turn_off(home: &Home, key: &str) -> Result<Option<Link>> {
    let _lock = home.folder_lock(key, true)?;
    let link = home.update(|c| c.unlink(key))?;
    let _ = crate::vfs::remove_dir_all(home.state_dir(key));
    Ok(link)
}

pub fn download_to(run: &Run, library: &str, commit: Option<&str>, dest: &Path) -> Result<usize> {
    let remote = run.remote(library);
    let head = match commit { Some(c) => Some(c.to_string()), None => remote.head("main")? };
    let Some(head) = head else { return Ok(0) };
    let folder = Dir(dest.to_path_buf());
    let files: Vec<Entry> = remote.tree(&head)?.into_iter().filter(|e| safe_path(&e.path)).collect();

    let mut i = 0;
    while i < files.len() {
        let (mut j, mut size) = (i, 0u64);
        while j < files.len() && files[j].size <= 4 << 20 && j - i < 200 && (j == i || size + files[j].size <= 16 << 20) { size += files[j].size; j += 1 }
        if j == i {
            folder.write_parts(&files[i].path, &mut |put| remote.blob_parts(&files[i].sha, put))?;
            i += 1;
            continue;
        }
        let shas: Vec<String> = files[i..j].iter().map(|e| e.sha.clone()).collect();
        let got = remote.blobs(&shas)?;
        for e in &files[i..j] {
            match got.get(&e.sha) { Some(b) => folder.write(&e.path, b)?, None => folder.write(&e.path, &remote.blob(&e.sha)?)? }
        }
        i = j;
    }
    Ok(files.len())
}

pub fn version(run: &Run, library: &str, commit: &str, path: &str) -> Result<Vec<u8>> {
    let remote = run.remote(library);
    let (_, item) = remote.files(commit)?.into_iter().find(|(p, _)| p == path).ok_or_else(|| Error::NotFound(format!("{path} at {commit}")))?;
    remote.blob(&item.sha)
}

pub fn empty_dest(dest: &Path) -> Result<()> {
    match crate::vfs::read_dir(dest) {
        Ok(mut rd) => if rd.next().is_some() { return Err(Error::Local(format!("{} is not empty", dest.display()))) },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => crate::vfs::create_dir_all(dest).map_err(|e| local(dest, e))?,
        Err(e) => return Err(local(dest, e)),
    }
    Ok(())
}

#[cfg(test)]
#[path = "local_tests.rs"]
mod tests;
