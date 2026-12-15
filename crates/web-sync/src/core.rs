use fdl_core::merge_file::{self, FileMerge, Kind};
use fdl_core::remote::cloud::api::{self, FileVersion, Library, Usage, User};
use fdl_core::remote::cloud::conflict;
use fdl_core::remote::cloud::local::{self, Api, Device, Done, Home, Link, Run};
use fdl_core::remote::cloud::status::{Phase, SyncState};
use fdl_core::remote::cloud::{QuietCloud, now};
use fdl_core::remote::engine::{Dir, Folder, Local, Outcome};
use fdl_core::remote::{Error, Http, Result, SyncRemote};
use fdl_core::vfs::{self, PathExt};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const LOCAL: &str = "/Local";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opened { pub id: String, pub name: String, pub path: PathBuf }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit { pub path: PathBuf, pub ver: u64, pub bytes: Option<Vec<u8>>, pub dir: bool }

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Synced {
    pub state: SyncState,

    pub retry_in: Option<u64>,

    pub signed_out: bool,

    pub changed: usize,

    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Ahead { pub url: String, pub headers: Vec<(String, String)>, pub groups: Vec<Vec<String>> }

pub struct Worker {
    pub home: Home,

    root: PathBuf,
    http: Arc<dyn Http + Send + Sync>,
    pub device: Device,
    pub user: Option<User>,
    pub opened: Vec<Opened>,

    gens: HashMap<PathBuf, u64>,
    next_ver: u64,

    replaced: HashMap<PathBuf, Vec<(u64, Option<Vec<u8>>)>>,
    pub states: HashMap<String, SyncState>,
    failures: HashMap<String, u32>,

    from_page: HashSet<PathBuf>,
    resend: HashSet<PathBuf>,

    done: HashSet<String>,

    moves: Vec<(PathBuf, PathBuf)>,

    naming: HashMap<String, String>,
}

fn other(e: impl std::fmt::Display) -> Error { Error::Local(e.to_string()) }

impl Worker {

    pub fn new(data: &Path, root: &Path, base: &str, http: Arc<dyn Http + Send + Sync>, device_name: &str) -> Result<Worker> {
        let home = Home::at(data, base);
        let id = home.device()?.id;
        let opened = vfs::read(home.dir().join("web").join("opened.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let user = home.load().user;
        Ok(Worker { home, root: root.into(), http, device: Device { id, name: device_name.into() }, user, opened, gens: HashMap::new(), next_ver: 1, replaced: HashMap::new(),
            states: HashMap::new(), failures: HashMap::new(), from_page: HashSet::new(), resend: HashSet::new(), done: HashSet::new(), moves: vec![], naming: HashMap::new() })
    }

    pub fn api(&self) -> Api { Api { http: self.http.clone(), base: self.home.base.clone(), token: None, app: local::app_header("web") } }

    fn run(&self) -> Result<Run<'_>> {
        let user = self.user.as_ref().ok_or_else(|| Error::Auth("sign in".into()))?.id.clone();
        Ok(Run { home: &self.home, http: self.http.clone(), token: String::new(), user, device: self.device.clone(), stop: None, app: local::app_header("web") })
    }

    pub fn boot(&mut self) -> Result<(User, Usage, Vec<Library>)> {
        let api = self.api();
        let me = api.me()?;

        if self.user.as_ref().map_or(!self.opened.is_empty(), |u| u.id != me.user.id) { self.forget_all()? }
        let u = me.user.clone();
        self.home.update(|c| { c.user = Some(u); c.expired = false })?;
        self.user = Some(me.user.clone());
        Ok((me.user, me.usage, api.libraries()?))
    }

    pub fn account(&self) -> Result<(Usage, Vec<Library>)> { let api = self.api(); Ok((api.me()?.usage, api.libraries()?)) }

    fn save_opened(&self) -> Result<()> {
        let p = self.home.dir().join("web").join("opened.json");
        if let Some(d) = p.parent() { vfs::create_dir_all(d).map_err(other)? }
        vfs::write(&p, serde_json::to_vec_pretty(&self.opened).expect("encodes")).map_err(other)
    }

    pub fn open(&mut self, lib: &Library) -> Result<Opened> {
        if let Some(o) = self.opened.iter().find(|o| o.id == lib.id) { return Ok(o.clone()) }
        let base = sanitize(&lib.name);
        let path = (1..).map(|n| self.root.join(if n == 1 { base.clone() } else { format!("{base} ({n})") }))
            .find(|p| !p.fs_exists() && !self.opened.iter().any(|o| &o.path == p)).expect("a free name");
        vfs::create_dir_all(&path).map_err(other)?;
        let link = Link { key: lib.id.clone(), path: path.clone(), library: lib.id.clone(), merge: true, paused: false, apart: false };
        self.home.update(|c| { c.folders.retain(|l| l.key != lib.id); c.folders.push(link) })?;
        let o = Opened { id: lib.id.clone(), name: lib.name.clone(), path };
        self.opened.push(o.clone());
        self.save_opened()?;
        Ok(o)
    }

    pub fn rename(&mut self, id: &str, to: Option<PathBuf>, name: &str) -> Result<(PathBuf, PathBuf)> {
        let o = self.opened.iter().find(|o| o.id == id).cloned().ok_or_else(|| other(format!("{id} isn't open here")))?;
        let to = match to {
            Some(t) => t,
            None => {
                let base = sanitize(name);
                (1..).map(|n| self.root.join(if n == 1 { base.clone() } else { format!("{base} ({n})") }))
                    .find(|p| *p == o.path || (!p.fs_exists() && !self.opened.iter().any(|x| &x.path == p))).expect("a free name")
            }
        };
        if to != o.path {
            if to.fs_exists() || self.opened.iter().any(|x| x.path == to) { return Err(other(format!("{} is taken", to.display()))) }
            vfs::unjournaled(|| vfs::rename(&o.path, &to)).map_err(other)?;
            let (from, at) = (o.path.clone(), to.clone());
            let re = |p: &Path| p.strip_prefix(&from).ok().map(|r| if r.as_os_str().is_empty() { at.clone() } else { at.join(r) });
            let ks: Vec<PathBuf> = self.gens.keys().filter(|k| k.starts_with(&from)).cloned().collect();
            for k in ks { if let (Some(v), Some(n)) = (self.gens.remove(&k), re(&k)) { self.gens.insert(n, v); } }
            let ks: Vec<PathBuf> = self.replaced.keys().filter(|k| k.starts_with(&from)).cloned().collect();
            for k in ks { if let (Some(v), Some(n)) = (self.replaced.remove(&k), re(&k)) { self.replaced.insert(n, v); } }
            for set in [&mut self.from_page, &mut self.resend] { *set = set.drain().map(|p| re(&p).unwrap_or(p)).collect(); }
            self.home.update(|c| if let Some(l) = c.link_mut(id) { l.path = at.clone() })?;
            self.moves.push((from, at));
        }
        if let Some(x) = self.opened.iter_mut().find(|x| x.id == id) { x.path = to.clone(); x.name = name.into(); }
        self.save_opened()?;
        Ok((o.path, to))
    }

    pub fn tell_name(&mut self, id: &str, name: &str) -> Result<()> {
        self.naming.insert(id.into(), name.into());
        self.api().rename(id, name)?;
        self.naming.remove(id);
        Ok(())
    }

    pub fn follow_names(&mut self, libraries: &[Library]) -> Vec<(String, PathBuf, PathBuf)> {

        let told: Vec<String> = self.naming.keys().cloned().collect();
        for (id, name) in self.naming.clone() { let _ = self.tell_name(&id, &name); }
        let mut out = vec![];
        for lib in libraries {
            if told.contains(&lib.id) || self.naming.contains_key(&lib.id) { continue }
            let Some(o) = self.opened.iter().find(|o| o.id == lib.id) else { continue };
            if o.name == lib.name { continue }

            if let Ok((a, b)) = self.rename(&lib.id, None, &lib.name) && a != b { out.push((lib.id.clone(), a, b)) }
        }
        out
    }

    fn moved(&self, p: &Path) -> PathBuf {
        let mut p = p.to_path_buf();
        for (from, to) in &self.moves { if let Ok(r) = p.strip_prefix(from) { p = if r.as_os_str().is_empty() { to.clone() } else { to.join(r) } } }
        p
    }

    pub fn close(&mut self, id: &str) -> Result<()> {
        let Some(o) = self.opened.iter().find(|o| o.id == id).cloned() else { return Ok(()) };
        local::turn_off(&self.home, id)?;
        let _ = self.home.update(|c| { c.former.remove(id); });
        let _ = vfs::remove_dir_all(&o.path);
        let _ = vfs::remove_dir_all(self.home.data.join("roots").join(id));
        self.opened.retain(|x| x.id != id);
        self.states.remove(id);
        self.done.remove(id);
        self.gens.retain(|p, _| !p.starts_with(&o.path));
        self.replaced.retain(|p, _| !p.starts_with(&o.path));
        self.save_opened()
    }

    pub fn forget_all(&mut self) -> Result<()> {
        for id in self.opened.iter().map(|o| o.id.clone()).collect::<Vec<_>>() { self.close(&id)? }
        self.home.forget_token();
        let _ = self.home.update(|c| { c.user = None; c.folders.clear(); c.former.clear() });
        let _ = vfs::remove_dir_all(self.home.dir().join("objects"));
        self.user = None;
        Ok(())
    }

    pub fn unsynced(&self) -> Vec<PathBuf> { self.unsynced_in(Path::new(LOCAL)) }

    pub fn unsynced_in(&self, local: &Path) -> Vec<PathBuf> {
        let mut out = vec![];
        for o in &self.opened {
            match fdl_core::remote::engine::unsynced(&Dir(o.path.clone()), &self.home.state_dir(&o.id)) {
                Ok(rel) => out.extend(rel.into_iter().map(|r| o.path.join(r))),

                Err(_) => out.extend(files_under(&o.path)),
            }
        }
        let guides = [false, true].map(fdl_core::guides::folder_name);
        for top in vfs::read_dir(local).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.fs_is_dir()) {
            if top.file_name().is_some_and(|n| guides.iter().any(|g| n == *g)) { continue }
            out.extend(files_under(&top));
        }

        out.retain(|p| !p.components().any(|c| c.as_os_str() == fdl_core::store::INTERNAL));
        out.sort();
        out
    }

    pub fn zip_of(&self, paths: &[PathBuf]) -> Vec<u8> {
        let files: Vec<ZipFile> = paths.iter().filter_map(|p| {
            let rel = p.strip_prefix(&self.root).or_else(|_| p.strip_prefix(LOCAL)).unwrap_or(p);
            let name = rel.to_string_lossy().replace('\\', "/").trim_start_matches('/').to_string();
            let time = vfs::metadata(p).ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(web_time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            Some(ZipFile { name, bytes: vfs::read(p).ok()?, time })
        }).collect();
        zip_stored(&files)
    }

    pub fn page_dirs(&self) -> Vec<PathBuf> {
        fn empty_under(d: &Path, out: &mut Vec<PathBuf>) {
            let mut any = false;
            for e in vfs::read_dir(d).into_iter().flatten().flatten() {
                any = true;
                let p = e.path();
                if p.fs_is_dir() { empty_under(&p, out) }
            }
            if !any { out.push(d.to_path_buf()) }
        }
        let mut out: Vec<PathBuf> = self.opened.iter().map(|o| o.path.clone()).collect();
        let mut empty = vec![];
        for top in [self.root.as_path(), Path::new(LOCAL)] { if top.fs_is_dir() { empty_under(top, &mut empty) } }
        let shown = |d: &Path| self.opened.iter().any(|o| d.starts_with(&o.path)) || (d.starts_with(LOCAL) && d != Path::new(LOCAL));
        for d in empty { if shown(&d) && !out.contains(&d) { out.push(d) } }
        out
    }

    pub fn private(&self, p: &Path) -> bool { !(p.starts_with(&self.root) || p.starts_with(LOCAL) || p.starts_with(self.home.data.join("roots"))) }

    pub fn listed(&self) -> Vec<String> {
        self.opened.iter().filter(|o| self.done.contains(&o.id) || o.path.join(fdl_core::remote::engine::FORMAT_FILE).fs_is_file()).map(|o| o.id.clone()).collect()
    }

    fn orphan(&self, p: &Path) -> bool { p.starts_with(&self.root) && p != self.root && !self.opened.iter().any(|o| p.starts_with(&o.path)) }

    pub fn tidy(&mut self) {
        for d in vfs::read_dir(&self.root).into_iter().flatten().flatten().map(|e| e.path()) {
            if self.orphan(&d) { let _ = if d.fs_is_dir() { vfs::remove_dir_all(&d) } else { vfs::remove_file(&d) }; }
        }
    }

    fn folder_of(&self, p: &Path) -> Option<&Opened> { self.opened.iter().find(|o| p.starts_with(&o.path) && p != o.path) }

    pub fn ver(&self, p: &Path) -> u64 { self.gens.get(p).copied().unwrap_or(0) }

    pub fn ack(&mut self, ver: u64) {
        for v in self.replaced.values_mut() { v.retain(|(g, _)| *g > ver) }
        self.replaced.retain(|_, v| !v.is_empty());
    }

    fn pending(&self, p: &Path) -> bool { self.replaced.contains_key(p) }

    pub fn apply(&mut self, edits: Vec<Edit>) -> Result<()> {
        for mut e in edits {
            e.path = self.moved(&e.path);
            if self.private(&e.path) || e.path.parent().is_none() || self.orphan(&e.path) { continue }
            self.from_page.insert(e.path.clone());
            let in_folder = self.folder_of(&e.path).is_some();
            if e.dir || (e.bytes.is_none() && e.path.fs_is_dir()) {

                if e.bytes.is_some() { vfs::create_dir_all(&e.path).map_err(other)?; continue }
                if !e.path.fs_is_dir() { let _ = vfs::remove_file(&e.path); continue }
                let kept: Vec<PathBuf> = self.replaced.keys().filter(|p| p.starts_with(&e.path) && p.fs_is_file()).cloned().collect();
                if kept.is_empty() { let _ = vfs::remove_dir_all(&e.path); continue }
                for f in files_under(&e.path) { if !kept.contains(&f) { let _ = vfs::remove_file(&f); } }
                self.resend.extend(kept);
                continue
            }
            let current = self.ver(&e.path);
            if !in_folder || e.ver >= current || !self.pending(&e.path) {
                match &e.bytes {
                    Some(b) => { if let Some(d) = e.path.parent() { vfs::create_dir_all(d).map_err(other)? } vfs::write(&e.path, b).map_err(other)? }
                    None => { let _ = vfs::remove_file(&e.path); }
                }
                continue
            }
            self.merge_crossed(&e)?;
        }
        Ok(())
    }

    fn merge_crossed(&mut self, e: &Edit) -> Result<()> {
        let base = self.replaced.get(&e.path).and_then(|v| v.iter().find(|(g, _)| *g > e.ver)).and_then(|(_, b)| b.clone());
        let theirs = vfs::read(&e.path).ok();
        self.resend.insert(e.path.clone());
        let (ours, theirs) = match (&e.bytes, theirs) {

            (None, _) => return Ok(()),
            (Some(o), None) => return vfs::write(&e.path, o).map_err(other),
            (Some(o), Some(t)) => (o, t),
        };
        let o = self.folder_of(&e.path).cloned().expect("in a folder");
        let rel = e.path.strip_prefix(&o.path).expect("under it").to_string_lossy().replace('\\', "/");
        match merge_file::merge_file(base.as_deref(), ours, &theirs, Kind::of_name(&rel)) {
            FileMerge::Clean(m) => vfs::write(&e.path, m).map_err(other),
            FileMerge::Conflicts { merged, regions, theirs } => {
                vfs::write(&e.path, &merged).map_err(other)?;
                let device = self.api().log(&o.id, 1).ok().and_then(|l| l.commits.into_iter().next()).map(|c| c.device_name).unwrap_or_default();
                conflict::save(&self.home.data, &o.id, &conflict::from_found(&rel, &merged, &theirs, &regions, &device, now())).map(|_| ())
            }
        }
    }

    pub fn ahead(&self, id: &str, room: u64) -> Result<Ahead> {
        let link = self.home.load().link(id).cloned().ok_or_else(|| Error::NotFound(format!("{id} isn't open here")))?;
        let none = Ahead { url: String::new(), headers: vec![], groups: vec![] };
        let state = fdl_core::remote::engine::State::load(&self.home.state_dir(&link.key))?;

        if state.commit.is_some() || !state.repo.is_empty() && state.repo != link.library { return Ok(none) }
        let room = room.saturating_sub(self.home.ahead.bytes());
        let run = self.run()?;
        let remote = run.remote(&link.library)?;
        let Some(head) = remote.head("main")? else { return Ok(none) };
        use fdl_core::remote::engine::{BATCH_BYTES, BATCH_COUNT, BATCH_SMALL};
        let mut tree: Vec<_> = remote.tree(&head)?.into_iter().filter(|e| fdl_core::remote::engine::synced(&e.path)).collect();
        tree.sort_by(|a, b| a.path.cmp(&b.path));
        tree.sort_by_key(|e| fdl_core::remote::engine::take_order(&e.path));

        let picture = fdl_core::remote::engine::attachment;
        let mut batches: Vec<(Vec<(String, u64)>, u64)> = vec![];
        let (mut cur, mut size, mut last, mut seen): (Vec<(String, u64)>, u64, Option<bool>, HashSet<String>) = (vec![], 0, None, HashSet::new());
        for e in tree {
            if e.size > BATCH_SMALL || link.path.join(&e.path).fs_exists() || self.home.ahead.has(&e.sha) || !seen.insert(e.sha.clone()) { continue }
            let turn = last.is_some_and(|l| l != picture(&e.path));
            if !cur.is_empty() && (turn || cur.len() == BATCH_COUNT || size + e.size > BATCH_BYTES) { batches.push((std::mem::take(&mut cur), size)); size = 0 }
            last = Some(picture(&e.path));
            cur.push((e.sha, e.size));
            size += e.size;
        }
        if !cur.is_empty() { batches.push((cur, size)) }
        let mut groups: Vec<Vec<String>> = vec![];
        let mut all = 0;
        for (batch, bytes) in batches {
            if all > 0 && all + bytes > room { break }
            all += bytes;

            let (mut g, mut n): (Vec<String>, u64) = (vec![], 0);
            for (sha, size) in batch {
                if !g.is_empty() && (g.len() == 32 || n + size > 4 << 20) { groups.push(std::mem::take(&mut g)); n = 0 }
                g.push(sha);
                n += size;
            }
            if !g.is_empty() { groups.push(g) }
        }
        let headers = vec![(api::H_PROTOCOL.to_string(), api::PROTOCOL.to_string()), (api::H_APP.to_string(), run.app.clone()), ("Content-Type".into(), "application/json".into())];
        Ok(Ahead { url: format!("{}/v1/objects/batch", self.home.base), headers, groups })
    }

    pub fn sync(&mut self, id: &str, edit: bool, budget: Option<u64>, progress: &dyn Fn(&SyncState)) -> Synced {
        let prev = self.states.get(id).cloned().unwrap_or_default();
        let last = RefCell::new(None);
        let started = now();

        let ahead = self.home.ahead.clone();
        let primed = ahead.bytes() > 0;
        let stop = || budget.is_some_and(|b| now() >= started + b) || primed && ahead.bytes() == 0;
        let on = |phase: Phase, done: u64, total: u64, bytes: Option<(u64, u64)>| {
            if total == 0 || phase != Phase::FirstDownload { return }
            let s = SyncState::Syncing { phase, done, total, bytes };
            progress(&s);
            *last.borrow_mut() = Some(s);
        };
        let r = self.sync_inner(id, edit, &stop, &on);

        if let Ok(((Done::Paused { .. }, _), n)) = &r {
            let state = last.into_inner().unwrap_or(SyncState::Syncing { phase: Phase::FirstDownload, done: 0, total: 0, bytes: None });
            self.failures.insert(id.into(), 0);
            self.states.insert(id.into(), state.clone());

            if primed && *n == 0 { return Synced { state, retry_in: Some(5_000), signed_out: false, changed: 0, more: false } }
            return Synced { state, retry_in: None, signed_out: false, changed: *n, more: true }
        }
        if r.is_ok() { self.done.insert(id.into()); }

        if primed { self.home.ahead.clear() }
        let failures = self.failures.entry(id.into()).or_default();
        let retry_in = match &r { Ok(_) => { *failures = 0; None } Err(e) => { *failures += 1; local::retry_at(e, *failures).map(|t| t.saturating_sub(now())) } };
        let signed_out = matches!(r, Err(Error::Auth(_)));
        let changed = r.as_ref().map_or(0, |(_, n)| *n);
        let state = local::folder_state(&prev, &r.map(|(d, _)| d));
        let state = match (&state, prev) { (SyncState::Attention(fdl_core::remote::cloud::status::Reason::Other { .. }), p) if *failures < 3 && !matches!(p, SyncState::Off) => p, (s, _) => s.clone() };
        self.home.set_last_state(id, &state);
        self.states.insert(id.into(), state.clone());
        Synced { state, retry_in, signed_out, changed, more: false }
    }

    fn sync_inner(&mut self, id: &str, edit: bool, stop: &dyn Fn() -> bool, progress: &dyn Fn(Phase, u64, u64, Option<(u64, u64)>)) -> Result<((Done, Outcome), usize)> {
        let mut link = self.home.load().link(id).cloned().ok_or_else(|| Error::NotFound(format!("{id} isn't open here")))?;

        link.merge = true;
        let dir = Dir(link.path.clone());
        let folder = Noting { dir: &dir, before: RefCell::default() };
        let r = { let run = self.run()?; local::sync_in(&run, &link, &folder, edit, stop, progress) };

        let before = folder.before.into_inner();
        let n = before.len();
        for (rel, was) in before {
            let ver = self.next_ver;
            self.next_ver += 1;
            let p = link.path.join(&rel);
            self.gens.insert(p.clone(), ver);
            self.replaced.entry(p).or_default().push((ver, was));
        }
        r.map(|o| (o, n))
    }

    pub fn for_page(&mut self, journal: Vec<PathBuf>) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = journal.into_iter().filter(|p| !self.private(p) && (!self.from_page.contains(p) || self.resend.contains(p))).collect();
        for p in self.resend.drain() { if !out.contains(&p) { out.push(p) } }
        self.from_page.clear();
        out
    }

    fn remote(&self, lib: &str) -> Result<QuietCloud> { Ok(self.run()?.remote(lib)?) }

    pub fn history(&self, lib: &str, path: &str) -> Result<Vec<FileVersion>> { self.api().history(lib, path) }
    pub fn version(&self, lib: &str, sha: &str) -> Result<Vec<u8>> { self.remote(lib)?.blob(sha) }
    pub fn version_at(&self, lib: &str, commit: &str, path: &str) -> Result<Vec<u8>> { local::version(&self.run()?, lib, commit, path) }

    pub fn remove(&mut self, id: &str) -> Result<()> { self.api().remove(id)?; self.close(id) }
}

struct Noting<'a> { dir: &'a Dir, before: RefCell<BTreeMap<String, Option<Vec<u8>>>> }

impl Noting<'_> {
    fn note(&self, path: &str) { if !self.before.borrow().contains_key(path) { let was = self.dir.read(path).ok(); self.before.borrow_mut().insert(path.into(), was); } }
}

impl Folder for Noting<'_> {
    fn list(&self) -> Result<Vec<Local>> { self.dir.list() }
    fn read(&self, path: &str) -> Result<Vec<u8>> { self.dir.read(path) }
    fn write(&self, path: &str, bytes: &[u8]) -> Result<()> { self.note(path); self.dir.write(path, bytes) }
    fn remove(&self, path: &str) -> Result<()> { self.note(path); self.dir.remove(path) }
    fn exists(&self, path: &str) -> bool { self.dir.exists(path) }
}

pub fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let Ok(rd) = vfs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        if p.fs_is_dir() { out.extend(files_under(&p)) } else { out.push(p) }
    }
    out
}

pub struct ZipFile { pub name: String, pub bytes: Vec<u8>, pub time: u64 }

fn dos_time(secs: u64) -> (u16, u16) {
    if secs == 0 { return (0, 0) }
    let (y, mo, d, h, mi) = fdl_core::time::civil(secs);
    if y < 1980 { return (0, (1 << 5) | 1) }
    (((h << 11) | (mi << 5) | ((secs % 60) as u32 / 2)) as u16, ((((y - 1980).min(127) as u32) << 9) | (mo << 5) | d) as u16)
}

pub fn zip_stored(files: &[ZipFile]) -> Vec<u8> {
    fn crc32(b: &[u8]) -> u32 {
        let mut c = !0u32;
        for &x in b { c ^= x as u32; for _ in 0..8 { c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 } } }
        !c
    }
    let (mut out, mut central) = (Vec::new(), Vec::new());
    let le16 = |v: &mut Vec<u8>, n: u16| v.extend_from_slice(&n.to_le_bytes());
    let le32 = |v: &mut Vec<u8>, n: u32| v.extend_from_slice(&n.to_le_bytes());
    for ZipFile { name, bytes, time } in files {
        let (crc, size, at) = (crc32(bytes), bytes.len() as u32, out.len() as u32);
        let (t, d) = dos_time(*time);

        for (v, central_) in [(&mut out, false), (&mut central, true)] {
            le32(v, if central_ { 0x0201_4b50 } else { 0x0403_4b50 });
            if central_ { le16(v, 20) }
            for n in [20, 0x0800, 0, t, d] { le16(v, n) }
            for n in [crc, size, size] { le32(v, n) }
            le16(v, name.len() as u16); le16(v, 0);
            if central_ { for n in [0, 0, 0] { le16(v, n) } le32(v, 0); le32(v, at) }
            v.extend_from_slice(name.as_bytes());
        }
        out.extend_from_slice(bytes);
    }
    let (start, len) = (out.len() as u32, central.len() as u32);
    out.extend(central);
    le32(&mut out, 0x0605_4b50);
    for n in [0, 0, files.len() as u16, files.len() as u16] { le16(&mut out, n) }
    le32(&mut out, len); le32(&mut out, start); le16(&mut out, 0);
    out
}

fn sanitize(name: &str) -> String {
    let s: String = name.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { '-' } else { c }).collect();
    let s = s.trim().trim_end_matches(['.', ' ']).to_string();
    if s.is_empty() || s == "." || s == ".." { "Kiku".into() } else { s }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
