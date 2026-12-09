use super::api::{self, ChangedFile, Changes, ChangesFrom, ErrorBody, Head, Missing, MoveHead, Push, Shas};
use super::object::{self, Chunks, Commit, Item, Kind, Node};
use super::super::{Change, Entry, Error, Http, Request, Response, Result, Sent, Sha, Status, SyncRemote, blob_sha};
use crate::vfs::PathExt;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub struct Session {

    pub base: String,

    pub token: String,

    pub device_id: String,
    pub device_name: String,

    pub app: String,
}

pub struct QuietCloud {
    http: Arc<dyn Http + Send + Sync>,
    session: Session,
    library: String,

    cache: Mutex<HashMap<Sha, Arc<Vec<u8>>>>,

    disk: Option<PathBuf>,

    chunked: Mutex<HashMap<Sha, Sha>>,

    primed: Mutex<Option<Option<Sha>>>,

    pulled: Mutex<Option<(Option<Sha>, Option<Sha>, Vec<ChangedFile>)>>,

    inline: Mutex<HashMap<Sha, Vec<u8>>>,

    tried: Mutex<Option<Sha>>,

    stop: Option<Arc<std::sync::atomic::AtomicBool>>,

    ahead: Option<Ahead>,

    next: Mutex<Option<(Vec<Sha>, std::sync::mpsc::Receiver<Result<HashMap<Sha, Vec<u8>>>>)>>,
}

static LEGACY: Mutex<Option<HashSet<String>>> = Mutex::new(None);

#[cfg(not(any(target_family = "wasm", target_os = "ios", target_os = "android")))]
pub const PARALLEL: usize = 8;
#[cfg(any(target_os = "ios", target_os = "android"))]
pub const PARALLEL: usize = 4;

const UPLOAD_PART_BYTES: u64 = 4 * 1024 * 1024;

#[cfg(not(any(target_family = "wasm", target_os = "ios", target_os = "android")))]
pub const UPLOAD_PARALLEL: usize = 8;
#[cfg(any(target_os = "ios", target_os = "android"))]
pub const UPLOAD_PARALLEL: usize = 3;
#[cfg(target_family = "wasm")]
pub const UPLOAD_PARALLEL: usize = 1;

#[derive(Clone, Default)]
pub struct Ahead(Arc<Mutex<HashMap<Sha, Vec<u8>>>>);

impl std::fmt::Debug for Ahead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "Ahead({} blobs)", self.0.lock().unwrap().len()) }
}

impl Ahead {

    pub fn keep(&self, body: &[u8]) -> Result<usize> {
        let objs = api::decode_batch(body)?;
        let mut map = self.0.lock().unwrap();
        let mut n = 0;
        for (sha, kind, bytes) in objs {
            if kind != Kind::Blob || blob_sha(&bytes) != sha { return Err(Error::Other(format!("object {sha} came back different"))) }
            map.insert(sha, bytes);
            n += 1;
        }
        Ok(n)
    }

    pub fn has(&self, sha: &str) -> bool { self.0.lock().unwrap().contains_key(sha) }

    pub fn bytes(&self) -> u64 { self.0.lock().unwrap().values().map(|b| b.len() as u64).sum() }

    pub fn clear(&self) { self.0.lock().unwrap().clear() }
    fn take(&self, sha: &str) -> Option<Vec<u8>> { self.0.lock().unwrap().remove(sha) }
}

enum Pushed { Moved, Unsupported, Missing }

enum Up { Sent(usize, u64), Done(usize) }

impl QuietCloud {
    pub fn new(http: Arc<dyn Http + Send + Sync>, session: Session, library: &str) -> Self {
        QuietCloud { http, session, library: library.into(), cache: Mutex::default(), disk: None, chunked: Mutex::default(), primed: Mutex::default(), pulled: Mutex::default(), inline: Mutex::default(), tried: Mutex::default(), stop: None, ahead: None, next: Mutex::default() }
    }

    pub fn with_cache(mut self, dir: PathBuf) -> Self { self.disk = Some(dir); self }

    pub fn with_stop(mut self, stop: Option<Arc<std::sync::atomic::AtomicBool>>) -> Self { self.stop = stop; self }

    pub fn with_ahead(mut self, ahead: Ahead) -> Self { self.ahead = Some(ahead); self }
    fn stopped(&self) -> bool { self.stop.as_ref().is_some_and(|s| s.load(std::sync::atomic::Ordering::SeqCst)) }

    pub fn library(&self) -> &str { &self.library }

    fn send(&self, method: &str, path: &str, body: Option<Vec<u8>>, kind: Option<Kind>) -> Result<Response> {
        let r = self.raw(method, path, body, kind)?;
        if (200..300).contains(&r.status) { Ok(r) } else { Err(self.failed(&r)) }
    }

    fn failed(&self, r: &Response) -> Error {
        if r.status == 409 && let Ok(b) = serde_json::from_slice::<ErrorBody>(&r.body) && b.error.code == "head_moved" && let Some(h) = b.error.head {
            self.prime_head(h.commit);
        }
        api::error_from(r.status, &r.body, now() / 1000)
    }

    fn no_route(&self, r: &Response) -> bool {
        let gone = r.status == 404 && serde_json::from_slice::<ErrorBody>(&r.body).is_ok_and(|b| b.error.code == "not_found" && b.error.message.starts_with("no route"));
        if gone { LEGACY.lock().unwrap().get_or_insert_default().insert(self.session.base.clone()); }
        gone
    }

    fn legacy(&self) -> bool { LEGACY.lock().unwrap().as_ref().is_some_and(|l| l.contains(&self.session.base)) }

    fn raw(&self, method: &str, path: &str, body: Option<Vec<u8>>, kind: Option<Kind>) -> Result<Response> { self.raw_counted(method, path, body, kind, None) }

    fn raw_counted(&self, method: &str, path: &str, body: Option<Vec<u8>>, kind: Option<Kind>, sent: Option<&dyn Fn(u64)>) -> Result<Response> {
        let s = &self.session;
        let mut headers = vec![(api::H_PROTOCOL.into(), api::PROTOCOL.to_string()), (api::H_APP.into(), s.app.clone())];

        if !s.token.is_empty() { headers.push(("Authorization".into(), format!("Bearer {}", s.token))) }
        match kind {
            Some(k) => {
                headers.push((api::H_OBJECT.into(), k.name().into()));
                if body.is_some() { headers.push(("Content-Type".into(), "application/octet-stream".into())) }
            }
            None if body.is_some() => headers.push(("Content-Type".into(), "application/json".into())),
            None => {}
        }
        let req = Request { method: method.into(), url: format!("{}{path}", s.base), headers, body };
        match (&self.stop, sent) {
            (Some(stop), sent) => self.http.send_until(req, sent.unwrap_or(&|_| {}), stop),
            (None, Some(f)) => self.http.send_counted(req, f),
            (None, None) => self.http.send(req),
        }
    }

    fn json<T: serde::de::DeserializeOwned>(&self, method: &str, path: &str, body: Option<&impl serde::Serialize>) -> Result<T> {
        let body = body.map(|b| serde_json::to_vec(b).expect("a request encodes"));
        let r = self.send(method, path, body, None)?;
        serde_json::from_slice(&r.body).map_err(|e| Error::Other(format!("{path}: {e}")))
    }

    fn lib(&self, rest: &str) -> String { format!("/v1/libraries/{}{rest}", self.library) }

    pub fn prime_head(&self, head: Option<Sha>) { *self.primed.lock().unwrap() = Some(head) }
    pub fn head_seq(&self) -> Result<Head> { self.json("GET", &self.lib("/head"), None::<&()>) }

    pub fn head_since(&self, from: Option<&str>) -> Result<Option<Sha>> {
        if let Some(f) = from && let Some(c) = self.changes_from(Some(f), None)? { return Ok(c.head.commit) }
        Ok(self.head_seq()?.commit)
    }

    fn changes_from(&self, from: Option<&str>, to: Option<&str>) -> Result<Option<Changes>> {
        if self.legacy() { return Ok(None) }
        let q = ChangesFrom { from: from.map(Into::into), to: to.map(Into::into), budget: None };
        let r = self.raw("POST", &self.lib("/changes"), Some(serde_json::to_vec(&q).expect("a request encodes")), None)?;
        if self.no_route(&r) { return Ok(None) }
        if !(200..300).contains(&r.status) { return Err(self.failed(&r)) }
        let (c, objs): (Changes, _) = api::decode_framed(&r.body)?;

        for (sha, kind, bytes) in objs {
            if object::object_sha(kind, &bytes) != sha { return Err(Error::Other(format!("object {sha} came back different"))) }
            match kind {
                Kind::Blob => { self.inline.lock().unwrap().insert(sha, bytes); }
                _ => { self.keep_on_disk(&sha, &bytes); self.cache.lock().unwrap().insert(sha, Arc::new(bytes)); }
            }
        }
        if let Some(list) = &c.changes {
            let mut ch = self.chunked.lock().unwrap();
            for f in list { if let (Some(s), Some(l)) = (&f.sha, &f.chunks) { ch.insert(s.clone(), l.clone()); } }
            *self.pulled.lock().unwrap() = Some((from.map(Into::into), c.to.clone(), list.clone()));
        }
        Ok(Some(c))
    }

    fn get(&self, sha: &str, kind: Kind) -> Result<Vec<u8>> {

        let r = self.send("GET", &format!("/v1/objects/{sha}"), None, Some(kind))?;
        if object::object_sha(kind, &r.body) != sha { return Err(Error::Other(format!("object {sha} came back different"))) }
        Ok(r.body)
    }

    fn meta(&self, sha: &str, kind: Kind) -> Result<Arc<Vec<u8>>> {
        if let Some(b) = self.cache.lock().unwrap().get(sha) { return Ok(b.clone()) }
        let file = self.disk.as_ref().map(|d| d.join(&sha[..2]).join(sha));
        let bytes = match file.as_ref().and_then(|f| crate::vfs::read(f).ok()).filter(|b| object::object_sha(kind, b) == sha) {
            Some(b) => b,
            None => { let b = self.get(sha, kind)?; self.keep_on_disk(sha, &b); b }
        };
        let b = Arc::new(bytes);
        self.cache.lock().unwrap().insert(sha.into(), b.clone());
        Ok(b)
    }

    fn keep_on_disk(&self, sha: &str, bytes: &[u8]) {
        let Some(d) = &self.disk else { return };
        let f = d.join(&sha[..2]).join(sha);
        if !f.fs_is_file() && let Some(p) = f.parent() && crate::vfs::create_dir_all(p).is_ok() { let _ = crate::store::write_atomic(&f, bytes); }
    }

    fn commit_obj(&self, sha: &str) -> Result<Commit> { Commit::decode(&self.meta(sha, Kind::Commit)?) }

    pub fn author(&self, commit: &str) -> Result<(String, String)> { let c = self.commit_obj(commit)?; Ok((c.device, c.device_name)) }

    fn tree_items(&self, sha: &str) -> Result<Vec<Item>> {
        let items = object::decode_tree(&self.meta(sha, Kind::Tree)?)?;
        let mut ch = self.chunked.lock().unwrap();
        for it in &items { if let Some(c) = &it.chunks { ch.insert(it.sha.clone(), c.clone()); } }
        Ok(items)
    }

    fn prefetch(&self, shas: &[Sha], kind: Kind) {
        let want: Vec<Sha> = shas.iter().filter(|s| !self.cache.lock().unwrap().contains_key(*s)
            && !self.disk.as_ref().is_some_and(|d| d.join(&s[..2]).join(s).fs_is_file())).cloned().collect();
        for part in want.chunks(api::MAX_SHAS_PER_REQUEST) {
            if part.len() < 2 { continue }
            let Ok(r) = self.send("POST", "/v1/objects/batch", Some(serde_json::to_vec(&Shas { shas: part.to_vec() }).unwrap()), None) else { return };
            let Ok(objs) = api::decode_batch(&r.body) else { return };
            for (sha, k, bytes) in objs {
                if k != kind || object::object_sha(kind, &bytes) != sha { continue }
                self.keep_on_disk(&sha, &bytes);
                self.cache.lock().unwrap().insert(sha, Arc::new(bytes));
            }
        }
    }

    pub fn files(&self, commit: &str) -> Result<Vec<(String, Item)>> {
        let c = self.commit_obj(commit)?;

        let mut level = vec![c.tree.clone()];
        while !level.is_empty() {
            self.prefetch(&level, Kind::Tree);
            level = level.iter().filter_map(|t| self.tree_items(t).ok()).flatten().filter(|i| i.kind == object::ItemKind::Dir).map(|i| i.sha).collect();
        }
        let mut out = vec![];
        object::walk(&c.tree, "", &|s| self.tree_items(s), &mut out)?;
        Ok(out)
    }

    fn missing(&self, shas: &[Sha]) -> Result<Vec<Sha>> {
        let mut out = vec![];
        for part in shas.chunks(api::MAX_SHAS_PER_REQUEST) {
            let m: Missing = self.json("POST", "/v1/objects/missing", Some(&Shas { shas: part.to_vec() }))?;
            out.extend(m.missing);
        }
        Ok(out)
    }

    fn upload(&self, objs: &[(&str, Kind, &[u8])], sent: Option<&dyn Fn(u64)>) -> Result<()> {
        let r = self.raw_counted("POST", "/v1/objects/upload", Some(api::encode_batch(objs)), Some(Kind::Blob), sent)?;
        if (200..300).contains(&r.status) { Ok(()) } else { Err(self.failed(&r)) }
    }

    fn push(&self, expect: Option<&str>, commit: &str, objs: &[(&str, Kind, &[u8])], sent: Option<&dyn Fn(u64)>) -> Result<Pushed> {
        if self.legacy() { return Ok(Pushed::Unsupported) }
        let body = api::encode_framed(&Push { expect: expect.map(Into::into), commit: commit.into() }, objs);
        let r = match self.raw_counted("POST", &self.lib("/commit"), Some(body), Some(Kind::Blob), sent) {
            Ok(r) => r,
            Err(e) => return if self.landed(commit) { Ok(Pushed::Moved) } else { Err(e) },
        };
        if (200..300).contains(&r.status) { return Ok(Pushed::Moved) }
        if self.no_route(&r) { return Ok(Pushed::Unsupported) }
        let body = serde_json::from_slice::<ErrorBody>(&r.body).ok();
        if r.status == 409 && body.as_ref().is_some_and(|b| b.error.code == "missing_objects") { return Ok(Pushed::Missing) }
        if r.status == 409 && body.as_ref().and_then(|b| b.error.head.as_ref()).is_some_and(|h| h.commit.as_deref() == Some(commit)) { return Ok(Pushed::Moved) }
        if r.status >= 500 && self.landed(commit) { return Ok(Pushed::Moved) }
        Err(self.failed(&r))
    }

    fn landed(&self, commit: &str) -> bool { self.head_seq().ok().and_then(|h| h.commit).as_deref() == Some(commit) }

    fn upload_all(&self, parts: &[Vec<(&str, Kind, &[u8])>], counted: bool, on: &mut dyn FnMut(Up)) -> Result<()> {
        let n = UPLOAD_PARALLEL.min(parts.len());
        #[cfg(not(target_family = "wasm"))]
        if n > 1 {
            use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
            enum Ev { Sent(usize, u64), Done(usize, Result<()>) }
            let (next, failed) = (&AtomicUsize::new(0), &AtomicBool::new(false));
            let (tx, rx) = std::sync::mpsc::channel::<Ev>();
            return std::thread::scope(|s| {
                for _ in 0..n {
                    let tx = tx.clone();
                    s.spawn(move || loop {
                        if failed.load(SeqCst) || self.stopped() { break }
                        let i = next.fetch_add(1, SeqCst);
                        let Some(p) = parts.get(i) else { break };
                        let t = tx.clone();
                        let tell = move |w: u64| { let _ = t.send(Ev::Sent(i, w)); };
                        let r = self.upload(p, counted.then_some(&tell as &dyn Fn(u64)));
                        if r.is_err() { failed.store(true, SeqCst) }
                        if tx.send(Ev::Done(i, r)).is_err() { break }
                    });
                }
                drop(tx);
                let (mut done, mut err) = (0, None);
                for e in rx {
                    match e {
                        Ev::Sent(i, w) => if err.is_none() { on(Up::Sent(i, w)) },
                        Ev::Done(i, Ok(())) => { done += 1; if err.is_none() { on(Up::Done(i)) } }
                        Ev::Done(_, Err(e)) => { err.get_or_insert(e); }
                    }
                }
                match err {
                    Some(e) => Err(e),
                    None if done < parts.len() => Err(Error::Offline(super::super::PAUSED.into())),
                    None => Ok(()),
                }
            });
        }
        let _ = n;
        let on = std::cell::RefCell::new(on);
        for (i, p) in parts.iter().enumerate() {
            let tell = |w: u64| (on.borrow_mut())(Up::Sent(i, w));
            self.upload(p, counted.then_some(&tell as &dyn Fn(u64)))?;
            (on.borrow_mut())(Up::Done(i));
        }
        Ok(())
    }

    fn parts<'a>(objs: &[(&'a str, Kind, &'a [u8])]) -> Vec<Vec<(&'a str, Kind, &'a [u8])>> {
        let mut out = vec![];
        let mut part: Vec<(&str, Kind, &[u8])> = vec![];
        let mut size = 0u64;
        for &(sha, kind, bytes) in objs {
            if !part.is_empty() && (part.len() == api::MAX_UPLOAD_OBJECTS || size + bytes.len() as u64 + 128 > UPLOAD_PART_BYTES) {
                out.push(std::mem::take(&mut part));
                size = 0;
            }
            part.push((sha, kind, bytes));
            size += bytes.len() as u64 + 64;
        }
        if !part.is_empty() { out.push(part) }
        out
    }

    fn small_blobs(&self, shas: &[Sha]) -> Result<HashMap<Sha, Vec<u8>>> {
        let mut got = HashMap::new();
        {
            let inline = self.inline.lock().unwrap();
            for s in shas { if let Some(b) = inline.get(s) { got.insert(s.clone(), b.clone()); } }
            if let Some(a) = &self.ahead { for s in shas { if !got.contains_key(s) && let Some(b) = a.take(s) { got.insert(s.clone(), b); } } }
        }
        let rest: Vec<Sha> = shas.iter().filter(|s| !got.contains_key(*s)).cloned().collect();

        #[cfg(not(target_family = "wasm"))]
        if rest.len() > 1 {
            let n = rest.len().div_ceil(PARALLEL.min(rest.len()));
            let parts: Vec<Result<HashMap<Sha, Vec<u8>>>> = std::thread::scope(|s| {
                let running: Vec<_> = rest.chunks(n).map(|part| s.spawn(move || self.batch_blobs(part))).collect();
                running.into_iter().map(|h| h.join().unwrap_or_else(|_| Err(Error::Other("a download thread stopped".into())))).collect()
            });
            for p in parts { got.extend(p?) }
            return Ok(got)
        }
        got.extend(self.batch_blobs(&rest)?);
        Ok(got)
    }

    fn batch_blobs(&self, shas: &[Sha]) -> Result<HashMap<Sha, Vec<u8>>> {
        let mut got = HashMap::new();
        for part in shas.chunks(api::MAX_SHAS_PER_REQUEST) { self.batch_into(part, &mut got)? }
        Ok(got)
    }

    fn batch_into(&self, part: &[Sha], got: &mut HashMap<Sha, Vec<u8>>) -> Result<()> {
        let mut want: Vec<Sha> = part.iter().filter(|s| !got.contains_key(*s)).cloned().collect();
        while !want.is_empty() {
            let r = match self.send("POST", "/v1/objects/batch", Some(serde_json::to_vec(&Shas { shas: want.clone() }).unwrap()), None) {
                Ok(r) => r,
                Err(Error::Offline(_)) if want.len() > 1 && !self.stopped() => {
                    let (a, b) = want.split_at(want.len() / 2);
                    self.batch_into(a, got)?;
                    return self.batch_into(b, got)
                }
                Err(e) => return Err(e),
            };
            let objs = api::decode_batch(&r.body)?;
            if objs.is_empty() { break }
            for (sha, kind, bytes) in objs {
                if kind != Kind::Blob || blob_sha(&bytes) != sha { return Err(Error::Other(format!("object {sha} came back different"))) }
                got.insert(sha, bytes);
            }
            want.retain(|s| !got.contains_key(s));
        }
        for s in want { let b = self.blob(&s)?; got.insert(s, b); }
        Ok(())
    }
}

impl SyncRemote for QuietCloud {
    fn head(&self, _branch: &str) -> Result<Option<Sha>> {
        if let Some(h) = self.primed.lock().unwrap().take() { return Ok(h) }
        Ok(self.head_seq()?.commit)
    }

    fn changed(&self, from: &str, to: &str) -> Result<Vec<Change>> {
        let cached = self.pulled.lock().unwrap().take().filter(|(f, t, _)| f.as_deref() == Some(from) && t.as_deref() == Some(to)).map(|(_, _, l)| l);
        let list = match cached { Some(l) => Some(l), None => self.changes_from(Some(from), Some(to))?.and_then(|c| c.changes) };
        if let Some(list) = list {
            return Ok(list.into_iter().map(|f| {
                let status = match (&f.before, &f.sha) { (None, _) => Status::Added, (_, None) => Status::Removed, _ => Status::Modified };
                Change { path: f.path, status, sha: f.sha, previous: None }
            }).collect());
        }

        let (a, b) = (self.commit_obj(from)?, self.commit_obj(to)?);
        let mut d = vec![];
        object::diff(Some(&a.tree), Some(&b.tree), "", &|s| self.tree_items(s), &mut d)?;
        Ok(d.into_iter().map(|(path, x, y)| {
            let status = match (&x, &y) { (None, _) => Status::Added, (_, None) => Status::Removed, _ => Status::Modified };
            Change { path, status, sha: y.map(|i| i.sha), previous: None }
        }).collect())
    }

    fn tree(&self, commit: &str) -> Result<Vec<Entry>> {
        Ok(self.files(commit)?.into_iter().map(|(path, it)| Entry { path, sha: it.sha, size: it.size.unwrap_or(0) }).collect())
    }

    fn blob(&self, sha: &str) -> Result<Vec<u8>> {
        if let Some(b) = self.inline.lock().unwrap().get(sha) { return Ok(b.clone()) }
        let list = self.chunked.lock().unwrap().get(sha).cloned();
        let Some(list) = list else { return self.get(sha, Kind::Blob) };
        let c = Chunks::decode(&self.meta(&list, Kind::Chunks)?)?;
        let mut out = Vec::with_capacity(c.size as usize);
        for s in &c.chunks { out.extend(self.get(s, Kind::Blob)?) }
        if blob_sha(&out) != sha { return Err(Error::Other(format!("file {sha} came back different"))) }
        Ok(out)
    }

    fn snapshot(&self, commit: &str) -> Result<Vec<(String, Vec<u8>)>> {
        let files = self.files(commit)?;
        let small: Vec<Sha> = files.iter().filter(|(_, i)| i.chunks.is_none()).map(|(_, i)| i.sha.clone()).collect();
        let got = self.small_blobs(&small)?;
        let mut out = vec![];
        for (path, it) in files {
            let bytes = match got.get(&it.sha) { Some(b) if it.chunks.is_none() => b.clone(), _ => self.blob(&it.sha)? };
            out.push((path, bytes));
        }
        Ok(out)
    }

    fn blobs(&self, shas: &[Sha]) -> Result<HashMap<Sha, Vec<u8>>> {
        let (chunked, small): (Vec<Sha>, Vec<Sha>) = {
            let ch = self.chunked.lock().unwrap();
            shas.iter().cloned().partition(|s| ch.contains_key(s))
        };

        let next = self.next.lock().unwrap().take();
        let early = next.filter(|(s, _)| *s == small).and_then(|(_, rx)| rx.recv().ok()).and_then(|r| r.ok());
        let mut got = early.unwrap_or_default();
        let rest: Vec<Sha> = small.iter().filter(|s| !got.contains_key(*s)).cloned().collect();
        got.extend(self.small_blobs(&rest)?);
        for s in chunked { let b = self.blob(&s)?; got.insert(s, b); }
        Ok(got)
    }

    fn prefetch(&self, shas: &[Sha]) {
        #[cfg(not(target_family = "wasm"))]
        if self.ahead.is_none() {
            let small: Vec<Sha> = { let ch = self.chunked.lock().unwrap(); shas.iter().filter(|s| !ch.contains_key(*s)).cloned().collect() };
            let c = QuietCloud::new(self.http.clone(), self.session.clone(), &self.library).with_stop(self.stop.clone());
            let (tx, rx) = std::sync::mpsc::channel();

            let want: Vec<Sha> = { let inline = self.inline.lock().unwrap(); small.iter().filter(|s| !inline.contains_key(*s)).cloned().collect() };
            if std::thread::Builder::new().name("quiet-prefetch".into()).spawn(move || { let _ = tx.send(c.small_blobs(&want)); }).is_ok() {
                *self.next.lock().unwrap() = Some((small, rx));
            }
        }
        #[cfg(target_family = "wasm")]
        let _ = shas;
    }

    fn blob_parts(&self, sha: &str, part: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()> {
        let list = self.chunked.lock().unwrap().get(sha).cloned();
        let Some(list) = list else { return part(&self.blob(sha)?) };
        let c = Chunks::decode(&self.meta(&list, Kind::Chunks)?)?;

        let mut h = sha1_smol::Sha1::new();
        h.update(format!("blob {}\0", c.size).as_bytes());
        for s in &c.chunks { let b = self.get(s, Kind::Blob)?; h.update(&b); part(&b)?; }
        if h.digest().to_string() != sha { return Err(Error::Other(format!("file {sha} came back different"))) }
        Ok(())
    }

    fn messages(&self, from: &str, to: &str) -> Result<Vec<String>> {
        let mut out = vec![];
        let mut at = Some(to.to_string());

        while let Some(c) = at.filter(|c| c != from) {
            if out.len() == 50 { break }
            let commit = self.commit_obj(&c)?;
            out.push(commit.message);
            at = commit.parent;
        }
        Ok(out)
    }

    fn commit(&self, _branch: &str, parent: Option<&str>, changes: &[(String, Option<Vec<u8>>)], message: &str) -> Result<Sha> {
        self.put(parent, changes, message, None)
    }

    fn tried(&self) -> Option<Sha> { self.tried.lock().unwrap().clone() }

    fn descends(&self, head: &str, commit: &str, since: Option<&str>) -> Result<bool> {
        let mut at = Some(head.to_string());
        for _ in 0..50 {
            let Some(c) = at else { break };
            if c == commit { return Ok(true) }
            if Some(c.as_str()) == since { break }
            at = self.commit_obj(&c)?.parent;
        }
        Ok(false)
    }

    fn commit_sent(&self, _branch: &str, parent: Option<&str>, changes: &[(String, Option<Vec<u8>>)], message: &str, sent: &dyn Fn(Sent)) -> Result<Sha> {
        self.put(parent, changes, message, Some(sent))
    }
}

impl QuietCloud {

    fn put(&self, parent: Option<&str>, changes: &[(String, Option<Vec<u8>>)], message: &str, sent: Option<&dyn Fn(Sent)>) -> Result<Sha> {

        *self.tried.lock().unwrap() = None;
        let base_tree = match parent { Some(p) => Some(self.commit_obj(p)?.tree), None => None };
        let fetch = |s: &str| self.tree_items(s);
        let mut root = Node::open(base_tree.as_deref(), &fetch)?;

        let mut objs: Vec<(Sha, Kind, std::borrow::Cow<[u8]>)> = vec![];

        let mut files: HashMap<Sha, u64> = HashMap::new();
        for (path, bytes) in changes {
            if !super::super::safe_path(path) { return Err(Error::Local(format!("can't sync a file named {path:?}"))) }
            match bytes {
                Some(b) => {
                    if b.len() as u64 > api::MAX_FILE_BYTES { return Err(Error::Quota(format!("{path} is larger than 1 GB"))) }
                    let (item, o) = object::file_objects("", b);
                    if let Some((s, _, _)) = o.last() { *files.entry(s.clone()).or_default() += 1 }
                    objs.extend(o);
                    root.set(path, Some(item), &fetch)?;
                }
                None => root.set(path, None, &fetch)?,
            }
        }
        let mut trees = vec![];
        let tree = root.write(&mut trees);
        objs.extend(trees.into_iter().map(|(s, b)| (s, Kind::Tree, b.into())));
        let c = Commit {
            v: object::OBJECT_VERSION, tree, parent: parent.map(Into::into),
            device: self.session.device_id.clone(), device_name: self.session.device_name.clone(),
            time: now(), message: message.into(), enc: "none".into(), format: api::FORMAT, app: self.session.app.clone(),
        };
        let cb = c.encode();
        let commit = object::object_sha(Kind::Commit, &cb);
        *self.tried.lock().unwrap() = Some(commit.clone());
        objs.push((commit.clone(), Kind::Commit, cb.into()));

        let mut seen = std::collections::HashSet::new();
        objs.retain(|(s, _, _)| seen.insert(s.clone()));
        let all: Vec<(&str, Kind, &[u8])> = objs.iter().map(|(s, k, b)| (s.as_str(), *k, &**b)).collect();
        let expect = parent;
        let size: u64 = all.iter().map(|(_, _, b)| b.len() as u64 + 64).sum();

        let mut done = sent.is_none() && all.len() <= api::MAX_UPLOAD_OBJECTS && size + 1024 <= api::MAX_REQUEST_BYTES && matches!(self.push(expect, &commit, &all, None)?, Pushed::Moved);
        if !done {

            let ids: Vec<Sha> = all.iter().map(|(s, _, _)| s.to_string()).collect();
            let missing: HashSet<Sha> = self.missing(&ids)?.into_iter().collect();
            let need: Vec<(&str, Kind, &[u8])> = all.iter().copied().filter(|(s, _, _)| missing.contains(*s)).collect();
            let mut parts = Self::parts(&need);
            let last = parts.pop().unwrap_or_default();

            let len = |p: &[(&str, Kind, &[u8])]| p.iter().map(|(_, _, b)| b.len() as u64).sum::<u64>();
            let all_files = files.values().sum::<u64>();
            let up_files = |p: &[(&str, Kind, &[u8])]| p.iter().filter_map(|(s, _, _)| files.get(*s)).sum::<u64>();
            let total = len(&all);
            let at = std::cell::Cell::new(Sent { files: (all_files - up_files(&need), all_files), bytes: (total - len(&need), total) });

            let shown = std::cell::Cell::new(Sent::default());
            let tell = |s: Sent| if let Some(f) = sent && s.bytes.0 >= shown.get().bytes.0 && s.files.0 >= shown.get().files.0 { shown.set(s); f(s) };
            tell(at.get());

            let request = |p: &[(&str, Kind, &[u8])], head: u64| {
                let mut end = head;
                p.iter().map(|(s, k, b)| {
                    end += format!("{s} {} {}\n", k.name(), b.len()).len() as u64 + b.len() as u64;
                    (end, b.len() as u64, files.get(*s).copied().unwrap_or(0))
                }).collect::<Vec<_>>()
            };

            let partial = |marks: &[(u64, u64, u64)], w: u64| {
                let (mut f, mut b, mut prev) = (0, 0, 0);
                for &(end, size, n) in marks {
                    if w >= end { f += n; b += size } else { b += size * w.saturating_sub(prev).min(end - prev) / (end - prev).max(1); break }
                    prev = end;
                }
                (f, b)
            };
            let going = |marks: &[(u64, u64, u64)], w: u64| {
                let (base, (f, b)) = (at.get(), partial(marks, w));
                tell(Sent { files: (base.files.0 + f, all_files), bytes: (base.bytes.0 + b, total) });
            };
            let finished = |p: &[(&str, Kind, &[u8])]| { let a = at.get(); at.set(Sent { files: (a.files.0 + up_files(p), all_files), bytes: (a.bytes.0 + len(p), total) }); tell(at.get()) };

            let marks: Vec<_> = parts.iter().map(|p| request(p, 0)).collect();
            let mut flying: HashMap<usize, u64> = HashMap::new();
            self.upload_all(&parts, sent.is_some(), &mut |e| {
                match e { Up::Sent(i, w) => { flying.insert(i, w); } Up::Done(i) => { flying.remove(&i); finished(&parts[i]); } }
                let base = at.get();
                let (f, b) = flying.iter().map(|(&i, &w)| partial(&marks[i], w)).fold((0, 0), |(f, b), (g, c)| (f + g, b + c));
                tell(Sent { files: (base.files.0 + f, all_files), bytes: (base.bytes.0 + b, total) });
            })?;
            let head = serde_json::to_vec(&Push { expect: expect.map(Into::into), commit: commit.clone() }).map_or(0, |v| v.len() as u64 + 1);
            let marks = request(&last, head);
            let counted = |w: u64| going(&marks, w);
            done = matches!(self.push(expect, &commit, &last, sent.map(|_| &counted as &dyn Fn(u64)))?, Pushed::Moved);
            if !done {
                if !last.is_empty() { self.upload(&last, None)? }
                let _: Head = self.json("POST", &self.lib("/head"), Some(&MoveHead { expect: expect.map(Into::into), commit: commit.clone() }))?;
            }
            finished(&last);
        }

        for (sha, kind, bytes) in objs {
            if kind != Kind::Blob { self.keep_on_disk(&sha, &bytes); self.cache.lock().unwrap().insert(sha, Arc::new(bytes.into_owned())); }
        }
        Ok(commit)
    }
}

pub fn now() -> u64 { web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64) }
