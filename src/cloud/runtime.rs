use fdl_core::remote::cloud::api::{self, DeletedLibrary, Export, Library, Usage, User};
use fdl_core::remote::cloud::live;
use fdl_core::remote::cloud::local::{self, Device, Done, Home, Link, Run};
use fdl_core::remote::cloud::status::{Phase, SyncState};
use fdl_core::remote::engine;
use fdl_core::remote::{Error, Http};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const QUIET: Duration = Duration::from_millis(1500);
const MOST: Duration = Duration::from_secs(30);
const FULL_SCAN: Duration = Duration::from_secs(3600);
const POLL: Duration = Duration::from_secs(60);
const LIVE_MAX_BACKOFF: Duration = Duration::from_secs(300);
const PING: Duration = Duration::from_secs(45);
const FOCUS_PULL: Duration = Duration::from_secs(30);

const OWN_WRITE: Duration = Duration::from_secs(5);

pub const QUIT_WAIT: Duration = Duration::from_secs(5);

pub enum Event {

    Boot(Option<String>, Device),
    Folder(String, SyncState),

    Expired,

    Account { token: Option<String>, usage: Option<Usage>, sign_ins: Option<Vec<api::SignInMethod>>, libraries: Option<Vec<Library>>, sessions: Option<Vec<api::Session>>, deleted: Option<Vec<DeletedLibrary>>, export: Option<Option<Export>> },

    SignIns(Result<Vec<api::SignInMethod>, String>),

    Revoked(Result<(), String>),

    Space(api::Space),

    ExportLink(Result<String, String>),

    AccountDeleted,

    RemovedFromCloud(String),

    Restored(String),

    Failed(String),
    SignedIn(Result<(User, String), String>),

    Linked(String, Result<Link, Error>),

    Flush(Sender<()>),
}

enum Cmd { Dirty(Vec<String>), Pull, Now, Pause(bool), Stop }

struct Worker {
    tx: Sender<Cmd>,
    stop: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    _watcher: Option<notify::RecommendedWatcher>,
}

impl Drop for Worker {
    fn drop(&mut self) { self.stop.store(true, Ordering::SeqCst); let _ = self.tx.send(Cmd::Stop); }
}

#[derive(Clone)]
pub struct Ctx {
    pub home: Home,
    pub http: Arc<dyn Http + Send + Sync>,
    pub token: String,
    pub user: String,
    pub device: Device,
    pub events: Sender<Event>,
}

impl Ctx {
    fn run(&self) -> Run<'_> {
        Run { home: &self.home, http: self.http.clone(), token: self.token.clone(), user: self.user.clone(), device: self.device.clone(), stop: None, app: local::app_header(local::platform()) }
    }
}

pub struct Runtime {
    pub home: Home,
    pub http: Arc<dyn Http + Send + Sync>,
    pub events: Sender<Event>,
    pub token: Option<String>,
    pub device: Option<Device>,
    workers: HashMap<String, Worker>,
    pub states: HashMap<String, SyncState>,
    pub usage: Option<Usage>,
    pub libraries: Vec<Library>,

    pub sessions: Vec<api::Session>,
    pub deleted: Vec<DeletedLibrary>,
    pub export: Option<Export>,

    pub space: Option<fdl_core::remote::cloud::status::SpaceView>,
    pub signing_in: Option<Arc<AtomicBool>>,

    pub sign_ins: Vec<api::SignInMethod>,
    pub adding: Option<(String, Arc<AtomicBool>)>,
    pub sign_in_error: Option<String>,

    pub joining: Vec<(PathBuf, String)>,

    pub linking: std::collections::HashSet<String>,
    last_account: Option<Instant>,

    account_retry: Option<(Instant, u32)>,

    last_focus_pull: Option<Instant>,
}

impl Runtime {

    pub fn start() -> (Runtime, Receiver<Event>) {
        let home = Home::new();
        let (rt, rx) = Runtime::with(home.clone(), http_for(&home.base, None));
        boot(home, rt.events.clone());
        (rt, rx)
    }

    fn with(home: Home, http: Arc<dyn Http + Send + Sync>) -> (Runtime, Receiver<Event>) {
        let (tx, rx) = channel();
        let rt = Runtime {
            http, home, events: tx, token: None, device: None, workers: HashMap::new(), states: HashMap::new(),
            usage: None, libraries: vec![], sessions: vec![], deleted: vec![], export: None, space: None, signing_in: None, sign_ins: vec![], adding: None, sign_in_error: None, joining: vec![], linking: Default::default(), last_account: None, account_retry: None, last_focus_pull: None,
        };
        (rt, rx)
    }

    pub fn ctx(&self) -> Option<Ctx> {
        let c = self.home.load();
        if c.expired { return None }
        Some(Ctx { home: self.home.clone(), http: self.http.clone(), token: self.token.clone()?, user: c.user?.id, device: self.device.clone()?, events: self.events.clone() })
    }

    pub fn reconcile(&mut self) {
        let links = self.home.load().folders;
        self.workers.retain(|k, _| links.iter().any(|l| &l.key == k));
        let Some(ctx) = self.ctx() else { self.workers.clear(); return };
        for l in links {
            if self.workers.contains_key(&l.key) { continue }
            self.states.entry(l.key.clone()).or_insert_with(|| SyncState::Syncing { phase: Phase::Checking, done: 0, total: 0, bytes: None });
            self.workers.insert(l.key.clone(), Worker::start(ctx.clone(), l));
        }
    }

    pub fn stop_all(&mut self) { self.workers.clear() }
    pub fn stop(&mut self, key: &str) { self.workers.remove(key); self.states.remove(key); }

    fn send(&self, key: Option<&str>, cmd: impl Fn() -> Cmd) {
        for (k, w) in &self.workers { if key.is_none_or(|x| x == k) { let _ = w.tx.send(cmd()); } }
    }
    pub fn sync_now(&self, key: Option<&str>) { self.send(key, || Cmd::Now) }
    pub fn pull_all(&self) { self.send(None, || Cmd::Pull) }

    pub fn pull_on_focus(&mut self) {
        if self.last_focus_pull.is_some_and(|t| t.elapsed() < FOCUS_PULL) { return }
        self.last_focus_pull = Some(Instant::now());
        self.pull_all();
    }

    pub fn pause(&self, key: &str, paused: bool) {
        if let Some(w) = self.workers.get(key) { w.paused.store(paused, Ordering::SeqCst) }
        self.send(Some(key), || Cmd::Pause(paused))
    }

    pub fn refresh_account(&mut self, force: bool) {
        if !force && self.last_account.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) { return }
        let Some(token) = self.token.clone() else { return };
        self.last_account = Some(Instant::now());
        let (home, http, tx) = (self.home.clone(), self.http.clone(), self.events.clone());
        background("cloud-account", move || {
            let mut api = home.api(http, local::platform());
            api.token = Some(token);
            let me = api.me();
            if matches!(me, Err(Error::Auth(_))) { let _ = tx.send(Event::Expired); return }
            if let Some(url) = home.load().user.and_then(|u| u.picture) { fetch_avatar(&home, &*api.http, &url) }
            let (usage, sign_ins) = me.ok().map(|m| (m.usage, m.sign_ins)).unzip();
            let libraries = api.libraries().map_err(|e| log(&format!("cloud: the account's folders: {e}"))).ok();
            let _ = tx.send(Event::Account { token: api.token.clone(), usage, sign_ins, libraries, sessions: api.sessions().ok(), deleted: api.deleted().ok(), export: api.exports().ok().map(|e| e.into_iter().next()) });
        });
    }

    pub fn took_account(&mut self, token: Option<&str>, usage: Option<Usage>, sign_ins: Option<Vec<api::SignInMethod>>, libraries: Option<Vec<Library>>, sessions: Option<Vec<api::Session>>, deleted: Option<Vec<DeletedLibrary>>, export: Option<Option<Export>>) {
        if token.is_some_and(|t| self.token.as_deref() != Some(t)) { return }
        if token.is_some() {
            self.account_retry = match (&libraries, self.account_retry) {
                (Some(_), _) => None,
                (None, n) => { let n = n.map_or(0, |(_, n)| n + 1); Some((Instant::now() + ACCOUNT_RETRY[(n as usize).min(ACCOUNT_RETRY.len() - 1)], n)) }
            };
        }
        if usage.is_some() { self.usage = usage }
        if let Some(s) = sign_ins { self.sign_ins = s }
        if let Some(s) = sessions { self.sessions = s }
        if let Some(l) = libraries { self.libraries = l }
        if let Some(d) = deleted { self.deleted = d }
        if let Some(x) = export { self.export = x }
    }

    pub fn retry_account(&mut self) {
        if self.token.is_some() && self.account_retry.is_some_and(|(at, _)| Instant::now() >= at) { self.refresh_account(true) }
    }

    pub fn quit(&mut self) {
        let busy: Vec<Arc<AtomicBool>> = self.workers.values().map(|w| w.busy.clone()).collect();
        for w in self.workers.values() { w.stop.store(true, Ordering::SeqCst); let _ = w.tx.send(Cmd::Stop); }
        let until = Instant::now() + QUIT_WAIT;
        while busy.iter().any(|b| b.load(Ordering::SeqCst)) && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)) }
        self.workers.clear();
    }

    pub fn is_paused(&self, key: &str) -> bool { self.workers.get(key).is_some_and(|w| w.paused.load(Ordering::SeqCst)) }
}

fn boot(home: Home, tx: Sender<Event>) {
    std::thread::Builder::new().name("cloud-boot".into()).spawn(move || {
        let t = Instant::now();
        let token = home.token();
        if t.elapsed() > Duration::from_secs(1) { log(&format!("cloud: reading the session took {:.1} s", t.elapsed().as_secs_f32())) }
        match home.device() { Ok(d) => { let _ = tx.send(Event::Boot(token, d)); } Err(e) => log(&format!("cloud: no device id: {e}")) }
    }).ok();
}

const ACCOUNT_RETRY: [Duration; 5] = [Duration::from_secs(2), Duration::from_secs(5), Duration::from_secs(15), Duration::from_secs(30), Duration::from_secs(60)];

pub fn background(name: &str, f: impl FnOnce() + Send + 'static) { let _ = std::thread::Builder::new().name(name.into()).spawn(f); }

pub fn log(s: &str) { crate::logging::write(s) }

impl Worker {
    fn start(ctx: Ctx, link: Link) -> Worker {
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let busy = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(link.paused));
        let watcher = watch(&link.path, tx.clone());
        if watcher.is_none() { log(&format!("cloud: can't watch {}; syncing on the clock", link.path.display())) }
        {
            let (ctx, lib, tx, stop) = (ctx.clone(), link.library.clone(), tx.clone(), stop.clone());
            background("cloud-live", move || live_loop(&ctx, &lib, &tx, &stop));
        }
        {
            let (busy, paused, stop) = (busy.clone(), paused.clone(), stop.clone());
            background("cloud-sync", move || sync_loop(ctx, link, rx, busy, paused, stop));
        }
        Worker { tx, stop, busy, paused, _watcher: watcher }
    }
}

fn watch(root: &Path, tx: Sender<Cmd>) -> Option<notify::RecommendedWatcher> {
    use notify::Watcher;
    let base = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let plain = root.to_path_buf();
    let mut w = notify::recommended_watcher(move |r: notify::Result<notify::Event>| {
        let paths = match r {
            Ok(e) if e.need_rescan() => vec![],

            Ok(e) if matches!(e.kind, notify::EventKind::Access(k) if k != notify::event::AccessKind::Close(notify::event::AccessMode::Write)) => return,
            Ok(e) => {
                let rel: Vec<String> = e.paths.iter().filter_map(|p| p.strip_prefix(&base).or_else(|_| p.strip_prefix(&plain)).ok()).map(|p| p.to_string_lossy().replace('\\', "/")).filter(|p| !p.is_empty() && engine::synced(p)).collect();
                if rel.is_empty() { return }
                rel
            }
            Err(_) => vec![],
        };
        let _ = tx.send(Cmd::Dirty(paths));
    }).ok()?;
    w.watch(root, notify::RecursiveMode::Recursive).ok()?;
    Some(w)
}

fn live_loop(ctx: &Ctx, library: &str, tx: &Sender<Cmd>, stop: &AtomicBool) {
    let mut backoff = Duration::from_secs(1);
    let app = local::app_header(local::platform());

    let mut polled = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        match live::connect(&ctx.home.base, &ctx.token, &app, library) {
            Ok(mut feed) => {
                backoff = Duration::from_secs(1);
                let mut pinged = Instant::now();
                loop {
                    if stop.load(Ordering::SeqCst) { feed.close(); return }
                    match feed.read() {
                        Ok(Some(fdl_core::remote::cloud::api::Live::Head { .. })) => { let _ = tx.send(Cmd::Pull); }
                        Ok(_) => {}
                        Err(_) => break,
                    }
                    if pinged.elapsed() > PING { if feed.ping().is_err() { break } pinged = Instant::now() }
                }
            }

            Err(Error::Auth(_) | Error::NotFound(_) | Error::Upgrade) => return,
            Err(_) => {}
        }

        let until = Instant::now() + backoff;
        while Instant::now() < until && !stop.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(250));
            if polled.elapsed() >= POLL { let _ = tx.send(Cmd::Pull); polled = Instant::now() }
        }
        backoff = (backoff * 2).min(LIVE_MAX_BACKOFF);
    }
}

fn flush(events: &Sender<Event>) {
    let (tx, rx) = channel();
    if events.send(Event::Flush(tx)).is_ok() { let _ = rx.recv_timeout(Duration::from_secs(2)); }
}

fn sync_loop(ctx: Ctx, link: Link, rx: Receiver<Cmd>, busy: Arc<AtomicBool>, paused: Arc<AtomicBool>, stop: Arc<AtomicBool>) {
    let key = link.key.clone();
    let report = |s: SyncState| { let _ = ctx.events.send(Event::Folder(key.clone(), s)); };

    let mut due = !paused.load(Ordering::SeqCst);
    let (mut first_change, mut last_change): (Option<Instant>, Option<Instant>) = (None, None);
    let mut retry: Option<Instant> = None;
    let mut failures = 0u32;
    let mut blocked = false;
    let mut scanned = Instant::now();
    let mut state = ctx.home.last_state(&key).unwrap_or_default();

    let mut own: HashMap<String, (Instant, Option<(std::time::SystemTime, u64)>)> = HashMap::new();
    let stamp = |p: &str| std::fs::metadata(link.path.join(p)).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
    if paused.load(Ordering::SeqCst) { report(match state { SyncState::Paused { .. } => state.clone(), _ => SyncState::Paused { done: 0, total: 0 } }) }
    loop {
        if stop.load(Ordering::SeqCst) { return }
        let now = Instant::now();
        let mut wake = [Some(scanned + FULL_SCAN), retry, last_change.map(|t| t + QUIET), first_change.map(|t| t + MOST)].into_iter().flatten().min().unwrap_or(now + FULL_SCAN);
        if due { wake = now }
        match rx.recv_timeout(wake.saturating_duration_since(now)) {
            Ok(Cmd::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Ok(Cmd::Dirty(paths)) => {
                own.retain(|_, (t, _)| t.elapsed() < OWN_WRITE);
                if !paths.is_empty() && paths.iter().all(|p| own.get(p).is_some_and(|(_, s)| *s == stamp(p))) { continue }
                let t = Instant::now();
                first_change.get_or_insert(t);
                last_change = Some(t);
            }
            Ok(Cmd::Pull) => due = true,
            Ok(Cmd::Now) => { due = true; blocked = false; failures = 0 }
            Ok(Cmd::Pause(p)) => {
                paused.store(p, Ordering::SeqCst);
                let _ = ctx.home.update(|c| if let Some(l) = c.link_mut(&key) { l.paused = p });
                if p { if let SyncState::Syncing { done, total, .. } = state { state = SyncState::Paused { done, total }; report(state.clone()) } } else { due = true }
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        if stop.load(Ordering::SeqCst) { return }
        let now = Instant::now();
        let settled = last_change.is_some_and(|t| now >= t + QUIET) || first_change.is_some_and(|t| now >= t + MOST);
        let go = due || settled || retry.is_some_and(|t| now >= t) || now >= scanned + FULL_SCAN;
        if !go || paused.load(Ordering::SeqCst) || (blocked && !due) { continue }
        let changed = first_change.is_some();

        let edit = changed && !due;
        (due, first_change, last_change, retry) = (false, None, None, None);
        scanned = now;
        flush(&ctx.events);
        busy.store(true, Ordering::SeqCst);
        if changed { report(SyncState::Syncing { phase: Phase::Uploading, done: 0, total: 0, bytes: None }) }

        let link = ctx.home.load().link(&key).cloned().unwrap_or_else(|| link.clone());
        let last = Mutex::new(Instant::now() - Duration::from_secs(1));
        let progress = |p: Phase, done: u64, total: u64, bytes: Option<(u64, u64)>| {

            if total == 0 || !matches!(p, Phase::FirstUpload | Phase::FirstDownload) || paused.load(Ordering::SeqCst) { return }
            let mut l = last.lock().unwrap();
            if l.elapsed() < Duration::from_millis(100) && done < total { return }
            *l = Instant::now();
            report(SyncState::Syncing { phase: p, done, total, bytes });
        };
        let sync = if edit { local::sync_edit } else { local::sync_folder };
        let r = sync(&Run { stop: Some(paused.clone()), ..ctx.run() }, &link, &|| paused.load(Ordering::SeqCst) || stop.load(Ordering::SeqCst), &progress);
        busy.store(false, Ordering::SeqCst);
        if let Ok((_, o)) = &r {
            let t = Instant::now();
            for p in o.downloaded.iter().chain(&o.merged).chain(o.conflicts.iter().map(|c| &c.0)) { own.insert(p.clone(), (t, stamp(p))); }
        }

        if let Ok((Done::Paused { .. }, _)) = &r { if stop.load(Ordering::SeqCst) { return } paused.store(true, Ordering::SeqCst); let _ = ctx.home.update(|c| if let Some(l) = c.link_mut(&key) { l.paused = true }); }
        match &r {
            Ok(_) => { failures = 0; blocked = false }
            Err(e) => {
                failures += 1;
                if matches!(e, Error::Auth(_)) { let _ = ctx.events.send(Event::Expired); }
                match local::retry_at(e, failures) {
                    Some(at) => retry = Some(Instant::now() + Duration::from_millis(at.saturating_sub(fdl_core::remote::cloud::now()))),
                    None => blocked = true,
                }
                log(&format!("cloud: {} didn't sync: {e}", link.path.display()));
            }
        }
        let next = local::folder_state(&state, &r);

        let next = match (&r, &next) { (Err(Error::Other(_)), _) if failures < 3 => state.clone(), _ => next };
        state = next;
        ctx.home.set_last_state(&key, &state);
        report(state.clone());
    }
}

pub(crate) fn http_for(base: &str, proxy: Option<&str>) -> Arc<dyn Http + Send + Sync> {
    #[cfg(target_os = "ios")]
    { let _ = (base, proxy); Arc::new(crate::url_session::NsHttp::new()) }
    #[cfg(not(target_os = "ios"))]
    local::http_for(base, proxy)
}

pub fn account_action(home: Home, http: Arc<dyn Http + Send + Sync>, token: String, tx: Sender<Event>, name: &'static str, f: impl FnOnce(&local::Api) -> Result<Option<Event>, Error> + Send + 'static) {
    background(name, move || {
        let mut api = home.api(http, local::platform());
        api.token = Some(token);
        match f(&api) {
            Ok(Some(e)) => { let _ = tx.send(e); }
            Ok(None) => {}
            Err(e) => { log(&format!("cloud: {name}: {e}")); let _ = tx.send(Event::Failed(e.to_string())); }
        }
    });
}

pub fn space_action(home: Home, http: Arc<dyn Http + Send + Sync>, token: String, tx: Sender<Event>, name: &'static str, f: impl FnOnce(&local::Api) -> Result<api::Space, Error> + Send + 'static) {
    background(name, move || {
        let mut api = home.api(http, local::platform());
        api.token = Some(token);
        match f(&api) {
            Ok(s) => { let _ = tx.send(Event::Space(s)); }
            Err(e) => { log(&format!("cloud: {name}: {e}")); let _ = tx.send(Event::Failed(e.to_string())); if let Ok(s) = api.space() { let _ = tx.send(Event::Space(s)); } return }
        }
        for wait in [4, 15, 45] {
            std::thread::sleep(Duration::from_secs(wait));
            if let Ok(s) = api.space() { let _ = tx.send(Event::Space(s)); }
        }
    });
}

pub fn avatar_path(home: &Home, url: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    home.data.join("cloud-avatar").join(format!("{:016x}", h.finish()))
}

fn fetch_avatar(home: &Home, http: &(dyn Http + Send + Sync), url: &str) {
    let path = avatar_path(home, url);
    if path.exists() || !url.starts_with("https://") { return }
    let req = fdl_core::remote::Request { method: "GET".into(), url: url.into(), headers: vec![], body: None };
    match http.send(req) {
        Ok(r) if r.status == 200 && !r.body.is_empty() => {
            if let Some(dir) = path.parent() { let _ = std::fs::remove_dir_all(dir); let _ = std::fs::create_dir_all(dir); }
            let tmp = path.with_extension("part");
            if std::fs::write(&tmp, &r.body).is_ok() { let _ = std::fs::rename(&tmp, &path); }
        }
        Ok(r) => log(&format!("cloud: avatar: HTTP {}", r.status)),
        Err(e) => log(&format!("cloud: avatar: {e}")),
    }
}

pub fn link(home: Home, http: Arc<dyn Http + Send + Sync>, token: String, key: String, path: PathBuf, join: Option<String>, tx: Sender<Event>) {
    background("cloud-link", move || {
        let mut api = home.api(http, local::platform());
        api.token = Some(token);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Kiku".into());
        let r = local::turn_on(&home, &api, &key, &path, &name, join.as_deref());
        let _ = tx.send(Event::Linked(key, r));
    });
}

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;
