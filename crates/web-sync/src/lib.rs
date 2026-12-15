pub mod core;

#[cfg(target_family = "wasm")]
mod xhr;

#[cfg(target_family = "wasm")]
mod bind {
    use super::core::{Edit, Worker, files_under};
    use super::xhr::Xhr;
    use fdl_core::remote::Error;
    use fdl_core::vfs::{self, PathExt};
    use js_sys::{Array, Object, Reflect, Uint8Array};
    use serde_json::{Value, json};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use wasm_bindgen::prelude::*;

    fn err(e: &Error) -> Value {
        let kind = match e { Error::Offline(_) => "offline", Error::Auth(_) => "auth", Error::NotFound(_) => "not_found", Error::Quota(_) => "quota", Error::Upgrade => "upgrade", Error::RateLimited { .. } => "rate_limited", _ => "other" };
        json!({ "error": { "kind": kind, "message": e.to_string() } })
    }

    fn set(o: &Object, k: &str, v: &JsValue) { let _ = Reflect::set(o, &k.into(), v); }

    fn entry(w: &Worker, p: &Path, lazy: bool) -> JsValue {
        let o = Object::new();
        set(&o, "path", &p.to_string_lossy().as_ref().into());
        set(&o, "gen", &(w.ver(p) as f64).into());
        if p.fs_is_dir() { set(&o, "dir", &true.into()); set(&o, "bytes", &JsValue::NULL); }
        else if lazy && picture(p) && p.fs_is_file() { set(&o, "lazy", &true.into()); set(&o, "bytes", &JsValue::NULL); }
        else { set(&o, "bytes", &vfs::read(p).map(|b| Uint8Array::from(&b[..]).into()).unwrap_or(JsValue::NULL)); }
        o.into()
    }

    fn picture(p: &Path) -> bool {
        const EXT: [&str; 11] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif", "heic", "tif", "tiff"];
        p.to_string_lossy().contains("/.assets/") && p.extension().is_some_and(|e| EXT.iter().any(|x| e.eq_ignore_ascii_case(x)))
    }

    fn load(key: &Path) -> Option<Vec<u8>> {
        let f = Reflect::get(&js_sys::global(), &"quietRead".into()).ok()?.dyn_into::<js_sys::Function>().ok()?;
        let v = f.call1(&JsValue::NULL, &key.to_string_lossy().as_ref().into()).ok()?;
        if v.is_null() || v.is_undefined() { return None }
        Some(Uint8Array::new(&v).to_vec())
    }

    #[wasm_bindgen]
    pub fn seed(path: &str, bytes: &[u8], modified: Option<f64>) {
        vfs::unjournaled(|| { vfs::seed(Path::new(path), bytes.to_vec()); if let Some(t) = modified { let _ = vfs::set_modified(Path::new(path), (t / 1000.) as u64); } })
    }

    #[wasm_bindgen]
    pub fn seed_backed(path: &str, len: f64, modified: f64) {
        vfs::seed_backed(Path::new(path), Path::new(path), len as u64, modified as u64);
    }

    #[wasm_bindgen]
    pub fn evict(path: &str, len: f64) -> bool { vfs::evict(Path::new(path), len as u64) }

    #[wasm_bindgen]
    pub fn seed_dir(path: &str) { vfs::unjournaled(|| { let _ = vfs::create_dir_all(path); }) }

    const ROOT: &str = "/Cloud";

    #[wasm_bindgen]

    pub struct QuietSync { w: Worker, requester: String }

    #[wasm_bindgen]
    impl QuietSync {

        #[wasm_bindgen(constructor)]
        pub fn new(base: &str, device: &str, tab: &str) -> Result<QuietSync, JsValue> {
            console_panics();
            vfs::set_loader(load);
            let data = fdl_core::store::local_data_dir();

            vfs::journal(true);
            let id = Worker::new(&data, Path::new(ROOT), base, Arc::new(Xhr { device: String::new() }), device).map_err(|e| JsValue::from_str(&e.to_string()))?.device.id;
            let requester = format!("{id}-{tab}");
            let w = Worker::new(&data, Path::new(ROOT), base, Arc::new(Xhr { device: requester.clone() }), device).map_err(|e| JsValue::from_str(&e.to_string()))?;
            Ok(QuietSync { w, requester })
        }

        #[wasm_bindgen(getter)]
        pub fn device_id(&self) -> String { self.w.device.id.clone() }
        #[wasm_bindgen(getter)]
        pub fn device_name(&self) -> String { self.w.device.name.clone() }

        #[wasm_bindgen(getter)]
        pub fn device_file(&self) -> String { fdl_core::store::local_data_dir().join("device.json").to_string_lossy().into_owned() }

        pub fn boot(&mut self) -> String {
            match self.w.boot() {
                Ok((user, usage, libraries)) => json!({ "user": user, "usage": usage, "libraries": libraries, "opened": self.w.opened }).to_string(),
                Err(e) => err(&e).to_string(),
            }
        }

        pub fn account(&self) -> String {
            match self.w.account() { Ok((usage, libraries)) => json!({ "usage": usage, "libraries": libraries }).to_string(), Err(e) => err(&e).to_string() }
        }

        pub fn opened(&self) -> String { serde_json::to_string(&self.w.opened).expect("encodes") }

        pub fn listed(&self) -> String { serde_json::to_string(&self.w.listed()).expect("encodes") }

        pub fn open(&mut self, library: &str) -> String {
            let Ok(lib) = serde_json::from_str(library) else { return json!({ "error": { "kind": "other", "message": "bad library" } }).to_string() };
            match self.w.open(&lib) { Ok(o) => json!({ "opened": o }).to_string(), Err(e) => err(&e).to_string() }
        }

        pub fn rename(&mut self, id: &str, to: &str, name: &str) -> String {
            match self.w.rename(id, Some(PathBuf::from(to)), name) {
                Ok((from, to)) => { let _ = self.w.tell_name(id, name); json!({ "from": from, "to": to }).to_string() }
                Err(e) => err(&e).to_string(),
            }
        }

        pub fn follow_names(&mut self, libraries: &str) -> String {
            let libs: Vec<fdl_core::remote::cloud::api::Library> = serde_json::from_str(libraries).unwrap_or_default();
            let moves: Vec<Value> = self.w.follow_names(&libs).into_iter().map(|(id, from, to)| json!({ "id": id, "from": from, "to": to })).collect();
            Value::Array(moves).to_string()
        }

        pub fn files_under(&self, dir: &str) -> Array { files_under(Path::new(dir)).into_iter().map(|p| JsValue::from(p.to_string_lossy().as_ref())).collect() }

        pub fn dirs_under(&self, dir: &str) -> Array {
            fn walk(d: &Path, out: &Array) {
                let mut any = false;
                for e in vfs::read_dir(d).into_iter().flatten().flatten() { any = true; let p = e.path(); if p.fs_is_dir() { walk(&p, out) } }
                if !any { out.push(&JsValue::from(d.to_string_lossy().as_ref())); }
            }
            let out = Array::new();
            walk(Path::new(dir), &out);
            out
        }

        pub fn close(&mut self, id: &str) -> String { match self.w.close(id) { Ok(()) => "{}".into(), Err(e) => err(&e).to_string() } }
        pub fn forget_all(&mut self) { let _ = self.w.forget_all(); }

        #[wasm_bindgen(getter)]
        pub fn had_account(&self) -> bool { self.w.user.is_some() || !self.w.opened.is_empty() }

        pub fn unsynced(&self) -> String { serde_json::to_string(&self.w.unsynced()).expect("encodes") }

        pub fn unsynced_zip(&self) -> Uint8Array { Uint8Array::from(&self.w.zip_of(&self.w.unsynced())[..]) }

        pub fn tidy(&mut self) { self.w.tidy() }
        pub fn remove(&mut self, id: &str) -> String { match self.w.remove(id) { Ok(()) => "{}".into(), Err(e) => err(&e).to_string() } }

        pub fn apply(&mut self, edits: Array) -> String {
            let edits: Vec<Edit> = edits.iter().filter_map(|e| {
                let get = |k: &str| Reflect::get(&e, &k.into()).ok();
                let path = PathBuf::from(get("path")?.as_string()?);
                let ver = get("gen").and_then(|g| g.as_f64()).unwrap_or(0.0) as u64;

                if let Some(from) = get("from").and_then(|f| f.as_string()) { return vfs::read(&from).ok().map(|b| Edit { path, ver, bytes: Some(b), dir: false }) }
                let bytes = get("bytes").filter(|b| !b.is_null() && !b.is_undefined()).map(|b| Uint8Array::new(&b).to_vec());
                let dir = get("dir").and_then(|d| d.as_bool()).unwrap_or(false);
                Some(Edit { path, ver, bytes, dir })
            }).collect();
            match self.w.apply(edits) { Ok(()) => "{}".into(), Err(e) => err(&e).to_string() }
        }

        pub fn ack(&mut self, ver: f64) { self.w.ack(ver as u64) }

        pub fn ahead(&self, id: &str, room: f64) -> String {
            match self.w.ahead(id, room as u64) {
                Ok(mut a) => { if !a.groups.is_empty() { a.headers.push(("Kiku-Device".into(), self.requester.clone())) } serde_json::to_string(&a).expect("encodes") }
                Err(e) => err(&e).to_string(),
            }
        }

        pub fn take_ahead(&self, body: &[u8]) -> i32 { self.w.home.ahead.keep(body).map_or(-1, |n| n as i32) }

        pub fn sync(&mut self, id: &str, edit: bool, budget: Option<f64>, progress: &js_sys::Function) -> String {
            let last = std::cell::Cell::new(0.0);
            let on = |s: &fdl_core::remote::cloud::status::SyncState| {
                let t = js_sys::Date::now();
                let end = matches!(s, fdl_core::remote::cloud::status::SyncState::Syncing { done, total, .. } if done >= total);
                if t - last.get() < 100.0 && !end { return }
                last.set(t);
                let _ = progress.call1(&JsValue::NULL, &serde_json::to_string(s).expect("encodes").into());
            };
            serde_json::to_string(&self.w.sync(id, edit, budget.map(|b| b as u64), &on)).expect("encodes")
        }

        pub fn states(&self) -> String { serde_json::to_string(&self.w.states).expect("encodes") }

        pub fn take(&mut self, lazy: bool) -> Object {
            let journal = vfs::take_journal();
            let page = self.w.for_page(journal.clone());
            let persist = Array::new();
            for p in &journal { persist.push(&entry(&self.w, p, false)); }
            let to_page = Array::new();
            for p in &page {

                if p.fs_is_dir() { for f in files_under(p) { to_page.push(&entry(&self.w, &f, lazy)); } }
                to_page.push(&entry(&self.w, p, lazy));
            }
            let o = Object::new();
            set(&o, "persist", &persist);
            set(&o, "page", &to_page);
            o
        }

        pub fn all(&self, lazy: bool) -> Array {
            let out = Array::new();

            for d in self.w.page_dirs() { out.push(&entry(&self.w, &d, lazy)); }
            for p in files_under(Path::new("/")) { if !self.w.private(&p) { out.push(&entry(&self.w, &p, lazy)); } }
            out
        }

        pub fn file(&self, path: &str) -> JsValue { vfs::read(path).map(|b| Uint8Array::from(&b[..]).into()).unwrap_or(JsValue::NULL) }

        pub fn history(&self, lib: &str, path: &str) -> String {
            match self.w.history(lib, path) { Ok(v) => json!({ "versions": v }).to_string(), Err(e) => err(&e).to_string() }
        }
        pub fn version(&self, lib: &str, sha: &str) -> Result<Uint8Array, JsValue> {
            self.w.version(lib, sha).map(|b| Uint8Array::from(&b[..])).map_err(|e| JsValue::from_str(&e.to_string()))
        }
        pub fn version_at(&self, lib: &str, commit: &str, path: &str) -> Result<Uint8Array, JsValue> {
            self.w.version_at(lib, commit, path).map(|b| Uint8Array::from(&b[..])).map_err(|e| JsValue::from_str(&e.to_string()))
        }
    }

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = console, js_name = error)]
        fn console_error(s: &str);
    }

    fn console_panics() {
        std::panic::set_hook(Box::new(|info| console_error(&format!("sync worker: {info}"))));
    }
}
