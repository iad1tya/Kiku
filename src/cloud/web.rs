use super::{Cloud, Keep};
use fdl_core::remote::cloud::api::{self, DeletedLibrary, Export, FileVersion, Library, Session, Usage, User};
use fdl_core::remote::cloud::conflict::{self, Conflict, Pick};
use fdl_core::remote::cloud::status::*;
use fdl_core::remote::engine::{Dir, Folder};
use fdl_core::vfs::{self, PathExt};
use futures::channel::{mpsc, oneshot};
use gpui::{App, BorrowAppContext as _, Task};
use js_sys::{Array, Object, Reflect, Uint8Array};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Opened { pub id: String, pub name: String, pub path: PathBuf }

#[derive(Default)]
struct Page {
    user: Option<User>,
    usage: Option<Usage>,
    libraries: Vec<Library>,
    opened: Vec<Opened>,

    listed: Vec<String>,
    states: HashMap<String, SyncState>,

    vers: HashMap<PathBuf, u64>,

    shown: HashSet<String>,
    next_req: u64,
    waiting: HashMap<u64, oneshot::Sender<Result<JsValue, String>>>,

    arrived: bool,
    status_changed: bool,

    fetching: HashSet<String>,
    loading: bool,

    waiting_fetch: bool,

    stale: Option<Vec<String>>,

    devices: Vec<Session>,
    deleted: Vec<DeletedLibrary>,

    sign_ins: Vec<api::SignInMethod>,
    export: Option<Export>,

    account_at: f64,

    tidied: HashSet<String>,

    moves: Vec<(PathBuf, PathBuf)>,

    renamed: Vec<(String, PathBuf)>,
}

fn moved_under(p: &Path, from: &Path, to: &Path) -> Option<PathBuf> { p.strip_prefix(from).ok().map(|r| if r.as_os_str().is_empty() { to.to_path_buf() } else { to.join(r) }) }

impl Page {

    fn shown_opened(&self) -> Vec<Opened> { self.opened.iter().filter(|o| self.listed.contains(&o.id)).cloned().collect() }
}

fn use_device(d: &serde_json::Value) {
    let (Some(id), Some(name)) = (d.get("id").and_then(|v| v.as_str()), d.get("name").and_then(|v| v.as_str())) else { return };
    if id.is_empty() { return }
    let f = fdl_core::store::local_data_dir().join("device.json");
    if vfs::read(&f).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).is_none_or(|v| v.get("id").and_then(|i| i.as_str()) != Some(id)) {
        if let Some(dir) = f.parent() { let _ = vfs::create_dir_all(dir); }
        let _ = vfs::write(&f, serde_json::to_vec_pretty(&serde_json::json!({ "id": id, "name": name, "platform": "web" })).expect("encodes"));
    }
    fdl_core::store::set_device_name(name);
}

async fn opfs_read(path: &str) -> Result<Vec<u8>, JsValue> {
    use wasm_bindgen_futures::JsFuture;
    let call = |o: &JsValue, m: &str, args: &[JsValue]| -> Result<js_sys::Promise, JsValue> {
        let f: js_sys::Function = Reflect::get(o, &m.into())?.dyn_into()?;
        Ok(f.apply(o, &args.iter().collect::<Array>())?.unchecked_into())
    };
    let storage = Reflect::get(&Reflect::get(&js_sys::global(), &"navigator".into())?, &"storage".into())?;
    let mut dir = JsFuture::from(call(&storage, "getDirectory", &[])?).await?;
    let parts: Vec<&str> = std::iter::once("quiet").chain(path.split('/').filter(|s| !s.is_empty())).collect();
    let (name, dirs) = parts.split_last().ok_or(JsValue::NULL)?;
    for d in dirs { dir = JsFuture::from(call(&dir, "getDirectoryHandle", &[(*d).into()])?).await?; }
    let file = JsFuture::from(call(&JsFuture::from(call(&dir, "getFileHandle", &[(*name).into()])?).await?, "getFile", &[])?).await?;
    Ok(Uint8Array::new(&JsFuture::from(call(&file, "arrayBuffer", &[])?).await?).to_vec())
}

pub(crate) async fn read_kept(url: &str) -> Result<Vec<u8>, String> { opfs_read(url).await.map_err(|e| format!("{url}: {e:?}")) }

fn fetch_lazy(path: PathBuf, url: String) {
    wasm_bindgen_futures::spawn_local(async move {
        let mut r = opfs_read(&url).await;
        for wait in [150, 400, 1000, 2500] {
            if r.is_ok() || !vfs::lazy(&path) { break }
            sleep(wait).await;

            let url = vfs::lazy_url(&path).unwrap_or_else(|| url.clone());
            r = opfs_read(&url).await;
        }
        match r {
            Ok(b) if vfs::lazy(&path) => { vfs::unjournaled(|| vfs::seed(&path, b)); PAGE.with(|p| p.borrow_mut().arrived = true); }
            Ok(_) => {}
            Err(_) if !vfs::lazy(&path) => {}
            Err(e) => { log::warn!("cloud: {} isn't in this browser's copy: {e:?}", path.display()); vfs::unjournaled(|| { let _ = vfs::remove_file(&path); }); PAGE.with(|p| p.borrow_mut().arrived = true); }
        }
    });
}

async fn sleep(ms: i32) {
    let p = js_sys::Promise::new(&mut |done, _| { if let Some(w) = web_sys::window() { let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&done, ms); } });
    let _ = wasm_bindgen_futures::JsFuture::from(p).await;
}

struct Bridge { worker: web_sys::Worker, _on: Closure<dyn FnMut(web_sys::MessageEvent)>, inbox: RefCell<mpsc::UnboundedReceiver<JsValue>> }

thread_local! {
    static SETTINGS_ASKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static BRIDGE: RefCell<Option<Bridge>> = const { RefCell::new(None) };
    static SIGNING_OUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static PAGE: RefCell<Page> = RefCell::new(Page::default());
}

const CLOUD_DIR: &str = "quiet";

const CLOUD_ROOT: &str = "/Cloud";

const LOCAL_ROOT: &str = "/Local";

pub fn active() -> bool {
    web_sys::window().and_then(|w| Reflect::get(&w, &"QUIET_CLOUD".into()).ok()).is_some_and(|v| v.is_truthy())
}

fn get(o: &JsValue, k: &str) -> JsValue { Reflect::get(o, &k.into()).unwrap_or(JsValue::UNDEFINED) }
fn set(o: &Object, k: &str, v: &JsValue) { let _ = Reflect::set(o, &k.into(), v); }
fn json<T: serde::de::DeserializeOwned>(v: &JsValue) -> Option<T> { v.as_string().and_then(|s| serde_json::from_str(&s).ok()) }

fn post(t: &str, f: impl FnOnce(&Object)) {
    let o = Object::new();
    set(&o, "t", &t.into());
    f(&o);
    BRIDGE.with(|b| if let Some(b) = b.borrow().as_ref() { let _ = b.worker.post_message(&o); });
}

fn post_transfer(t: &str, f: impl FnOnce(&Object), transfer: &Array) {
    let o = Object::new();
    set(&o, "t", &t.into());
    f(&o);
    BRIDGE.with(|b| if let Some(b) = b.borrow().as_ref() { let _ = b.worker.post_message_with_transfer(&o, transfer); });
}

fn status_text(text: &str) {
    if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("status")) { el.set_text_content(Some(text)); }
}

fn go(url: &str) { if let Some(w) = web_sys::window() { let _ = w.location().set_href(url); } }

pub struct Booted { pub folders: usize, pub signed_in: bool }

pub async fn boot() -> Result<Booted, String> {
    use futures::StreamExt as _;

    fdl_core::top_folders::set_web_listed();
    vfs::set_fetcher(fetch_lazy);

    let early = web_sys::window().and_then(|w| Reflect::get(&w, &"quietSync".into()).ok()).filter(|v| v.is_object());
    let (worker, said) = match &early {
        Some(e) => (get(e, "worker").unchecked_into::<web_sys::Worker>(), get(e, "early").unchecked_into::<Array>()),
        None => {
            let opts = web_sys::WorkerOptions::new();
            opts.set_type(web_sys::WorkerType::Module);
            (web_sys::Worker::new_with_options("sync-worker.js", &opts).map_err(|e| format!("{e:?}"))?, Array::new())
        }
    };
    let (tx, rx) = mpsc::unbounded();

    for m in said.iter() { let _ = tx.unbounded_send(m); }
    let on = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |e: web_sys::MessageEvent| {

        if get(&e.data(), "t").as_string().as_deref() == Some("files") && let Some(w) = web_sys::window() { let _ = Reflect::set(&w, &"quietFilesAt".into(), &js_sys::Date::now().into()); }
        let _ = tx.unbounded_send(e.data());
    });
    worker.set_onmessage(Some(on.as_ref().unchecked_ref()));
    BRIDGE.with(|b| *b.borrow_mut() = Some(Bridge { worker, _on: on, inbox: RefCell::new(rx) }));
    if early.is_none() {
        let library = web_sys::window().and_then(|w| w.location().search().ok()).and_then(|q| web_sys::UrlSearchParams::new_with_str(&q).ok()).and_then(|p| p.get("library"));
        post("hello", |o| set(o, "library", &library.map(JsValue::from).unwrap_or(JsValue::NULL)));
    }
    loop {
        let next = futures::future::poll_fn(|cx| BRIDGE.with(|b| match b.borrow().as_ref() {
            Some(b) => b.inbox.borrow_mut().poll_next_unpin(cx),
            None => std::task::Poll::Ready(None),
        })).await;
        let Some(msg) = next else { return Err("the sync worker stopped".into()) };
        let t = get(&msg, "t").as_string().unwrap_or_default();
        match t.as_str() {
            "ready" => {
                handle(&msg);
                let n = PAGE.with(|p| p.borrow().opened.len()) + local_folders().len();
                return Ok(Booted { folders: n, signed_in: PAGE.with(|p| p.borrow().user.is_some()) });
            }
            "progress" => status_text(&get(&msg, "text").as_string().unwrap_or_default()),
            "fatal" => return Err(get(&msg, "message").as_string().unwrap_or_default()),
            _ => handle(&msg),
        }
    }
}

fn handle(msg: &JsValue) {
    let t = get(msg, "t").as_string().unwrap_or_default();
    match t.as_str() {
        "files" => {
            let files: Array = get(msg, "files").unchecked_into();
            let mut top = 0u64;
            vfs::unjournaled(|| for f in files.iter() {
                let Some(path) = get(&f, "path").as_string().map(PathBuf::from) else { continue };
                let ver = get(&f, "gen").as_f64().unwrap_or(0.0) as u64;
                top = top.max(ver);
                let bytes = get(&f, "bytes");
                if get(&f, "dir").is_truthy() { let _ = vfs::create_dir_all(&path); }

                else if get(&f, "lazy").is_truthy() {
                    let _ = vfs::remove_file(&path);
                    if let Some(d) = path.parent() { let _ = vfs::create_dir_all(d); }
                    vfs::add_lazy(&path, path.to_string_lossy().into_owned());
                }
                else if bytes.is_null() || bytes.is_undefined() {
                    if path.fs_is_dir() { let _ = vfs::remove_dir_all(&path); } else { let _ = vfs::remove_file(&path); }
                } else { vfs::seed(&path, Uint8Array::new(&bytes).to_vec()) }
                PAGE.with(|p| { p.borrow_mut().vers.insert(path, ver); });
            });
            PAGE.with(|p| { let mut p = p.borrow_mut(); p.arrived = true; p.status_changed = true; });
            if top > 0 { post("ack", |o| set(o, "gen", &(top as f64).into())) }
        }

        "renamed" => {
            let (Some(id), Some(from), Some(to)) = (get(msg, "id").as_string(), get(msg, "from").as_string().map(PathBuf::from), get(msg, "to").as_string().map(PathBuf::from)) else { return };
            follow_rename(&id, &from, &to);

            for p in vfs::lazy_under(&to) {
                if let Some(at) = vfs::lazy_url(&p).and_then(|u| moved_under(Path::new(&u), &from, &to)) { vfs::add_lazy(&p, at.to_string_lossy().into_owned()) }
            }
            PAGE.with(|p| { let mut p = p.borrow_mut(); p.renamed.push((id, to)); p.status_changed = true; });
        }
        "ready" | "status" => {
            if let Some(d) = json::<serde_json::Value>(&get(msg, "device")) { use_device(&d) }
            PAGE.with(|p| {
                let mut p = p.borrow_mut();
                if let Some(u) = json(&get(msg, "user")) { p.user = Some(u) }

                else if get(msg, "early").is_truthy() && p.user.is_none() { p.user = cached_user() }
                if let Some(u) = json(&get(msg, "usage")) { p.usage = Some(u) }
                if let Some(l) = json(&get(msg, "libraries")) { p.libraries = l }
                if let Some(s) = json(&get(msg, "states")) { p.states = s }
                if get(msg, "signed_out").is_truthy() { p.user = None }
                let listed = json::<Vec<String>>(&get(msg, "listed")).filter(|l| *l != p.listed);
                let opened = json::<Vec<Opened>>(&get(msg, "opened")).filter(|o| *o != p.opened || t == "ready");
                if listed.is_some() || opened.is_some() {
                    if let Some(l) = listed { p.listed = l }
                    if let Some(o) = opened { p.opened = o }
                    list_folders(&p.shown_opened());
                }
                p.status_changed = true;
            });

            if json::<User>(&get(msg, "user")).is_some() && !get(msg, "signed_out").is_truthy() { drop_guides() }
        }
        "fetching" => {
            let ids: Array = get(msg, "ids").unchecked_into();
            PAGE.with(|p| p.borrow_mut().fetching.extend(ids.iter().filter_map(|i| i.as_string())));
        }

        "state" => PAGE.with(|p| {
            let mut p = p.borrow_mut();
            if let (Some(id), Some(s)) = (get(msg, "id").as_string(), json::<SyncState>(&get(msg, "state"))) { p.states.insert(id, s); p.status_changed = true; }
        }),
        "fetched" => PAGE.with(|p| { let mut p = p.borrow_mut(); if let Some(id) = get(msg, "id").as_string() { p.fetching.remove(&id); } p.status_changed = true; }),
        "res" => {
            let id = get(msg, "id").as_f64().unwrap_or(-1.0) as u64;
            let r = if get(msg, "ok").is_truthy() { Ok(get(msg, "value")) } else { Err(get(msg, "error").as_string().unwrap_or_default()) };
            if let Some(tx) = PAGE.with(|p| p.borrow_mut().waiting.remove(&id)) { let _ = tx.send(r); }
        }

        "signed_out" => PAGE.with(|p| { let mut p = p.borrow_mut(); p.user = None; p.status_changed = true; }),

        "forgotten" => sign_out_now(),
        "stale" => {
            let files: Vec<String> = Array::from(&get(msg, "files")).iter().filter_map(|f| f.as_string()).collect();
            PAGE.with(|p| p.borrow_mut().stale = Some(files));
        }
        "download" => if let (Some(url), Some(name)) = (get(msg, "url").as_string(), get(msg, "name").as_string()) { save_as(&url, &name) },
        "progress" => {}
        _ => log::warn!("cloud: unknown message {t}"),
    }
}

fn local_folders() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vfs::read_dir(LOCAL_ROOT).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.fs_is_dir()).collect()).unwrap_or_default();
    v.sort();
    v
}

pub fn seed_guides(chinese: bool) -> anyhow::Result<()> {
    let name = fdl_core::guides::folder_name(chinese);
    let root = Path::new(LOCAL_ROOT).join(name);
    for n in [false, true].map(fdl_core::guides::folder_name) { let r = Path::new(LOCAL_ROOT).join(n); if r.fs_exists() && !guides_mark(n).fs_exists() { let _ = vfs::remove_dir_all(&r); } }
    if guides_mark(name).fs_exists() { return Ok(()) }
    crate::guides::initialize(&root, chinese)?;

    send_edits();
    vfs::write(guides_mark(name), b"")?;
    send_edits();
    let opened = PAGE.with(|p| p.borrow().shown_opened());
    list_folders(&opened);
    Ok(())
}

thread_local! { static EDITING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

pub fn editing() {
    EDITING.with(|e| e.set(true));
    if PAGE.with(|p| p.borrow().user.is_some()) { drop_guides() }
}

fn drop_guides() {
    if !EDITING.with(|e| e.get()) { return }
    let mut gone = false;
    for n in [false, true].map(fdl_core::guides::folder_name) {
        let r = Path::new(LOCAL_ROOT).join(n);
        if r.fs_exists() { let _ = vfs::remove_dir_all(&r); gone = true }
        if guides_mark(n).fs_exists() { let _ = vfs::remove_file(guides_mark(n)); gone = true }
    }
    if gone { let opened = PAGE.with(|p| p.borrow().shown_opened()); list_folders(&opened); }
}

fn guides_mark(name: &str) -> PathBuf { Path::new(LOCAL_ROOT).join(format!(".whole-{name}")) }

pub fn guides_partial() -> bool {
    [false, true].iter().map(|&zh| fdl_core::guides::folder_name(zh)).any(|n| Path::new(LOCAL_ROOT).join(n).fs_exists() && !guides_mark(n).fs_exists())
}

fn list_folders(opened: &[Opened]) {

    for o in opened { if !o.path.fs_exists() { let _ = vfs::create_dir_all(&o.path); } }
    let local = local_folders();
    let list = serde_json::json!({ "v": 1, "folders": opened.iter().map(|o| serde_json::json!({ "key": o.id, "path": o.path, "added": 0 }))
        .chain(local.iter().map(|p| serde_json::json!({ "key": format!("local-{}", p.file_name().unwrap_or_default().to_string_lossy()), "path": p, "added": 0 }))).collect::<Vec<_>>() });
    let f = fdl_core::top_folders::TopFolders::list_file();
    if let Some(d) = f.parent() { let _ = vfs::create_dir_all(d); }
    let _ = vfs::write(&f, serde_json::to_vec_pretty(&list).expect("encodes"));
}

fn save_shell(folders: Vec<String>, user: Option<&User>) {

    if leaving() { return }
    let shell = serde_json::json!({ "folders": folders, "signin": crate::settings::tr("登录", "Sign in"), "user": user.map(|u| serde_json::json!({ "name": u.name, "email": u.email, "picture": u.picture })) });
    if let Some(s) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) { let _ = s.set_item("quiet.shell", &shell.to_string()); }
}

fn cached_user() -> Option<User> {
    let s = web_sys::window()?.local_storage().ok()??.get_item("quiet.shell").ok()??;
    let v: serde_json::Value = serde_json::from_str(&s).ok()?;
    let u = v.get("user")?;
    Some(User { id: String::new(), email: u.get("email")?.as_str()?.into(), name: u.get("name")?.as_str().unwrap_or_default().into(), picture: u.get("picture").and_then(|p| p.as_str()).map(Into::into), plan: String::new() })
}

pub fn init(cx: &mut App) {
    rebuild(cx);

    let app = cx.to_async();
    let away = Closure::<dyn FnMut()>::new(move || {
        app.update(|cx| { flush_windows(cx); send_edits(); crate::web_state::save_now(cx); });
    });
    if let Some(w) = web_sys::window() {
        if let Some(d) = w.document() { let _ = d.add_event_listener_with_callback("visibilitychange", away.as_ref().unchecked_ref()); }
        let _ = w.add_event_listener_with_callback("pagehide", away.as_ref().unchecked_ref());
    }
    away.forget();
}

pub fn pump(cx: &mut App) {
    loop {
        let m = BRIDGE.with(|b| b.borrow().as_ref().and_then(|b| b.inbox.borrow_mut().try_recv().ok()));
        let Some(m) = m else { break };
        handle(&m);
    }
    follow_renames(cx);
    send_edits();
    account_tick();
    notice_closed(cx);
    tidy_devices(cx);
    open_made(cx);

    if !SETTINGS_ASKED.get() && let Some(h) = cx.windows().into_iter().find_map(|w| w.downcast::<crate::app::Workspace>()) {
        SETTINGS_ASKED.set(true);

        let linked = query("linked").map(|p| (crate::design::ToastTone::Success, super::ui::page::added_text(&p)))
            .or_else(|| query("link_error").filter(|e| e != "cancelled").map(|e| (crate::design::ToastTone::Error, super::ui::page::link_error_text(&e))));
        if take_settings_wanted() { let _ = h.update(cx, |ws, _, cx| ws.open_settings(crate::settings::Page::Sync, cx)); }
        if let Some((kind, text)) = linked { let _ = h.update(cx, |ws, _, cx| ws.show_toast_with(crate::design::Toast::new(kind, text), cx)); }
        if take_query(SIGNED_OUT_ELSEWHERE) {
            let _ = h.update(cx, |ws, _, cx| ws.show_toast_with(crate::design::Toast::new(crate::ui::ToastKind::Info, crate::settings::tr("这个浏览器已在别处退出登录", "This browser was signed out elsewhere"))
                .description(crate::settings::tr("这里的副本已清除，云端的文件夹都还在。重新登录就能接着用。", "Its copies here are cleared; your folders are still in the cloud. Sign in again to pick up where you left off.")), cx));
        }
    }

    if let Some(files) = PAGE.with(|p| p.borrow_mut().stale.take()) {
        let shown: Vec<String> = files.iter().map(|f| f.trim_start_matches(CLOUD_ROOT).trim_start_matches(LOCAL_ROOT).trim_start_matches('/').to_string()).collect();
        if let Some(h) = cx.windows().into_iter().find_map(|w| w.downcast::<crate::app::Workspace>()) {
            let _ = h.update(cx, |ws, _, cx| { ws.confirm = Some(crate::app::Confirm::ClearBrowser(shown)); cx.notify() });
        }
    }
    let (arrived, changed) = PAGE.with(|p| { let mut p = p.borrow_mut(); (std::mem::take(&mut p.arrived), std::mem::take(&mut p.status_changed)) });
    if changed { rebuild(cx) }

    let (fetching, waiting, layer, others) = PAGE.with(|p| { let p = p.borrow(); (!p.fetching.is_empty(), p.waiting_fetch, p.loading, p.opened.iter().any(|o| !p.fetching.contains(&o.id))) });
    if fetching && !waiting {
        let layer = !others && local_folders().is_empty();
        PAGE.with(|p| { let mut p = p.borrow_mut(); p.waiting_fetch = true; p.loading = layer; });
        if layer { crate::loading::begin_remote(cx) }
    }

    let taken = || { let shown: HashSet<String> = cx.global::<crate::shared_store::SharedStore>().top_keys_dirs().into_iter().map(|(k, _)| k).collect(); PAGE.with(|p| p.borrow().listed.iter().all(|k| shown.contains(k))) };
    if !fetching && waiting && taken() {
        PAGE.with(|p| { let mut p = p.borrow_mut(); p.waiting_fetch = false; p.loading = false; });
        let entries = cx.global::<crate::shared_store::SharedStore>().clone().list();
        if layer { crate::loading::end_remote(cx) }
        for h in cx.windows().into_iter().filter_map(|w| w.downcast::<crate::app::Workspace>()) {
            let entries = entries.clone();
            let _ = h.update(cx, |ws, window, cx| ws.loaded(entries, window, cx));
        }
    }
    if arrived { cx.refresh_windows() }
}

fn tidy_devices(cx: &mut App) {
    let due: Vec<String> = PAGE.with(|p| { let p = p.borrow(); p.shown_opened().into_iter()
        .filter(|o| !p.tidied.contains(&o.id) && !p.fetching.contains(&o.id) && matches!(p.states.get(&o.id), Some(SyncState::Synced { .. }))).map(|o| o.id).collect() });
    if due.is_empty() { return }
    let shared = cx.global::<crate::shared_store::SharedStore>().clone();
    if shared.loading() { return }
    shared.each(|s| {
        if !due.iter().any(|k| k == s.key()) { return }
        PAGE.with(|p| p.borrow_mut().tidied.insert(s.key().to_string()));
        let me = fdl_core::store::device().id;
        for d in s.devices().into_iter().filter(|d| d.device.id != me && d.device.name.trim().is_empty() && matches!(d.device.platform.as_str(), "" | "unknown")) {
            if let Err(e) = s.retire_device(&d.device.id) { log::warn!("cloud: device {}: {e}", d.device.id) }
        }
    });
}

fn send_edits() {

    let roots = fdl_core::store::local_data_dir().join("roots");
    let moves = PAGE.with(|p| p.borrow().moves.clone());
    let mut journal: Vec<PathBuf> = vfs::take_journal().into_iter().map(|p| moves.iter().fold(p, |p, (a, b)| moved_under(&p, a, b).unwrap_or(p)))
        .filter(|p| p.starts_with(CLOUD_ROOT) || p.starts_with(LOCAL_ROOT) || p.starts_with(&roots)).collect();

    let opened: Vec<PathBuf> = PAGE.with(|p| p.borrow().opened.iter().map(|o| o.path.clone()).collect());
    journal.retain(|p| {
        let orphan = p.starts_with(CLOUD_ROOT) && p.as_path() != Path::new(CLOUD_ROOT) && !opened.iter().any(|o| p.starts_with(o));
        if orphan { vfs::unjournaled(|| { let _ = if p.fs_is_dir() { vfs::remove_dir_all(p) } else { vfs::remove_file(p) }; }) }
        !orphan
    });

    fn under(d: &Path, out: &mut Vec<PathBuf>) { for e in vfs::read_dir(d).into_iter().flatten().flatten() { let p = e.path(); if p.fs_is_dir() { under(&p, out) } out.push(p) } }
    let mut inner = Vec::new();
    for d in journal.iter().filter(|p| p.fs_is_dir()) { under(d, &mut inner); inner.extend(vfs::lazy_under(d)) }
    journal.extend(inner);
    journal.sort(); journal.dedup();
    if journal.is_empty() { return }
    let edits = Array::new();
    let transfer = Array::new();
    PAGE.with(|p| {
        let p = p.borrow();
        for path in journal {
            let o = Object::new();
            set(&o, "path", &path.to_string_lossy().as_ref().into());
            set(&o, "gen", &(p.vers.get(&path).copied().unwrap_or(0) as f64).into());
            if path.fs_is_dir() { set(&o, "dir", &true.into()); set(&o, "bytes", &Uint8Array::new_with_length(0)); }
            else if let Ok(b) = vfs::read(&path) { let a = Uint8Array::from(&b[..]); transfer.push(&a.buffer()); set(&o, "bytes", &a); }

            else if let Some(url) = vfs::lazy_url(&path) {
                let here = path.to_string_lossy().into_owned();
                if url == here { continue }
                set(&o, "from", &url.as_str().into());
                vfs::add_lazy(&path, here);
            }
            else { set(&o, "bytes", &JsValue::NULL); }
            edits.push(&o);
        }
    });
    post_transfer("edits", |o| set(o, "files", &edits), &transfer);
}

fn notice_closed(cx: &mut App) {
    let shown: HashSet<String> = cx.global::<crate::shared_store::SharedStore>().top_keys_dirs().into_iter().map(|(k, _)| k).collect();
    let closed: Vec<String> = PAGE.with(|p| {
        let mut p = p.borrow_mut();
        let gone = p.shown.iter().filter(|k| !shown.contains(*k) && p.opened.iter().any(|o| &o.id == *k)).cloned().collect();
        if p.shown != shown { p.status_changed = true }
        p.shown = shown;
        gone
    });
    for id in closed { post("close", |o| set(o, "id", &id.as_str().into())) }
}

fn rebuild(cx: &mut App) {
    let tops = cx.global::<crate::shared_store::SharedStore>().shown_tops();
    let data = fdl_core::store::local_data_dir();
    let status = PAGE.with(|p| {
        let p = p.borrow();
        let account = match &p.user { Some(u) => AccountState::SignedIn { email: u.email.clone(), name: u.name.clone(), picture: u.picture.clone() }, None => AccountState::SignedOut };
        let folders = tops.iter().map(|(key, name, _, _)| {
            let open = p.opened.iter().any(|o| &o.id == key);
            let state = if open { p.states.get(key).cloned().unwrap_or(SyncState::Syncing { phase: Phase::Checking, done: 0, total: 0, bytes: None }) } else { SyncState::Off };
            FolderSync { key: key.clone(), name: name.clone(), library: open.then(|| key.clone()), state, conflicts: if open { conflict::count(&data, key) } else { 0 } }
        }).collect();
        let elsewhere = p.libraries.iter().filter(|l| !p.opened.iter().any(|o| o.id == l.id)).cloned().collect();
        save_shell(tops.iter().map(|(_, name, _, _)| name.clone()).collect(), p.user.as_ref());
        let signed_in = p.user.is_some();
        CloudStatus { account, usage: p.usage, folders, elsewhere, devices: if signed_in { p.devices.clone() } else { vec![] }, sign_ins: if signed_in { p.sign_ins.clone() } else { vec![] },
            deleted: if signed_in { p.deleted.clone() } else { vec![] }, export: if signed_in { p.export.clone() } else { None }, ..Default::default() }
    });
    if cx.global::<Cloud>().status != status { cx.update_global::<Cloud, _>(|c, _| c.status = status); }
}

pub fn sign_in(provider: super::Provider, _: &mut App) { go(&format!("/auth/{}?next=%2F", provider.id())) }

pub fn add_sign_in(provider: super::Provider, _: &mut App) { go(&format!("/auth/{}?link=1", provider.id())) }
pub fn cancel_add(_: &mut App) {}

pub fn remove_sign_in(provider: &str, _: &mut App) {
    let path = format!("/v1/me/sign-ins/{provider}");
    wasm_bindgen_futures::spawn_local(async move {
        match call("DELETE", &path, None).await.and_then(|v| serde_json::from_value::<api::SignIns>(v).map_err(|e| e.to_string())) {
            Ok(s) => PAGE.with(|p| { let mut p = p.borrow_mut(); p.sign_ins = s.sign_ins; p.status_changed = true; }),
            Err(e) => crate::logging::write(&format!("cloud: removing a way to sign in: {e}")),
        }
    });
}
pub fn sign_in_error(_: &App) -> Option<String> { None }
pub fn cancel_sign_in(_: &mut App) {}

pub fn sign_out(everywhere: bool, _: &mut App) {
    wasm_bindgen_futures::spawn_local(async move { if everywhere { let _ = call("DELETE", "/v1/sessions", None).await; } forget_here().await });
}

async fn forget_here() {
    if SIGNING_OUT.with(|s| s.replace(true)) { return }
    BRIDGE.with(|b| if let Some(b) = b.borrow_mut().take() { b.worker.terminate() });
    futures::join!(clear_copies(), end_session());
    go("/");
}

async fn clear_copies() {
    use wasm_bindgen_futures::JsFuture;
    let storage = web_sys::window().and_then(|w| Reflect::get(&w.navigator(), &"storage".into()).ok());
    let root = match storage.and_then(|s| js_call(&s, "getDirectory", &[]).ok()) {
        Some(p) => JsFuture::from(js_sys::Promise::from(p)).await.ok(),
        None => None,
    };
    let Some(root) = root else { return };
    let Ok(p) = js_call(&root, "getDirectoryHandle", &[CLOUD_DIR.into()]) else { return };

    let Ok(dir) = JsFuture::from(js_sys::Promise::from(p)).await else { return };
    let keep = fdl_core::store::local_data_dir().join("device.json").to_string_lossy().trim_start_matches('/').to_string();
    for wait in [0, 50, 150, 300, 600, 1000, 1500, 2000, 3000, 4000] {
        sleep(wait).await;
        match clear_except(dir.clone(), String::new(), &keep).await {
            Ok(()) => break,
            Err(e) => log::warn!("cloud: clearing this browser's copies: {e:?}"),
        }
    }
}

fn js_call(o: &JsValue, m: &str, args: &[JsValue]) -> Result<JsValue, JsValue> {
    let f: js_sys::Function = Reflect::get(o, &m.into())?.dyn_into()?;
    f.apply(o, &args.iter().collect::<Array>())
}

fn clear_except<'a>(dir: JsValue, prefix: String, keep: &'a str) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), JsValue>> + 'a>> {
    Box::pin(async move {
        use wasm_bindgen_futures::JsFuture;
        let names = js_call(&dir, "keys", &[])?;
        let mut all = vec![];
        loop {
            let r = JsFuture::from(js_sys::Promise::from(js_call(&names, "next", &[])?)).await?;
            if Reflect::get(&r, &"done".into())?.is_truthy() { break }
            if let Some(n) = Reflect::get(&r, &"value".into())?.as_string() { all.push(n) }
        }
        for name in all {
            let path = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            if path == keep { continue }
            if keep.starts_with(&format!("{path}/")) && let Ok(sub) = JsFuture::from(js_sys::Promise::from(js_call(&dir, "getDirectoryHandle", &[name.as_str().into()])?)).await {
                clear_except(sub, path, keep).await?;
                continue
            }
            let opts = Object::new();
            set(&opts, "recursive", &true.into());
            match JsFuture::from(js_sys::Promise::from(js_call(&dir, "removeEntry", &[name.as_str().into(), opts.into()])?)).await {
                Err(e) if Reflect::get(&e, &"name".into()).ok().and_then(|n| n.as_string()).as_deref() != Some("NotFoundError") => return Err(e),
                _ => {}
            }
        }
        Ok(())
    })
}

async fn end_session() {
    let Some(w) = web_sys::window() else { return };
    let _ = Reflect::set(&w, &"quietNoPictures".into(), &true.into());
    if let Ok(Some(s)) = w.local_storage() { let _ = s.clear(); }
    let init = web_sys::RequestInit::new();
    init.set_method("POST");
    if let Ok(h) = web_sys::Headers::new() { let _ = h.set("Kiku-Cleared", "1"); init.set_headers(&h); }
    let _ = wasm_bindgen_futures::JsFuture::from(w.fetch_with_str_and_init("/auth/sign-out", &init)).await;
}

pub fn leaving() -> bool { SIGNING_OUT.with(|s| s.get()) }

pub fn revoke_session(id: &str, _: &mut App) {
    PAGE.with(|p| { let mut p = p.borrow_mut(); p.devices.retain(|d| d.id != id); p.status_changed = true; });
    let path = format!("/v1/sessions/{id}");
    wasm_bindgen_futures::spawn_local(async move {
        let r = call("DELETE", &path, None).await.ok().and_then(|v| serde_json::from_value::<api::Revoked>(v).ok());
        if r.is_some_and(|r| r.current) { return forget_here().await }
        refresh_account();
    });
}

async fn call(method: &str, path: &str, body: Option<serde_json::Value>) -> Result<serde_json::Value, String> {
    use wasm_bindgen_futures::JsFuture;
    let w = web_sys::window().ok_or("no window")?;
    let init = web_sys::RequestInit::new();
    init.set_method(method);
    let h = web_sys::Headers::new().map_err(|e| format!("{e:?}"))?;
    let _ = h.set(api::H_PROTOCOL, &api::PROTOCOL.to_string());
    let _ = h.set(api::H_APP, &fdl_core::remote::cloud::local::app_header("web"));
    if let Some(b) = &body { let _ = h.set("Content-Type", "application/json"); init.set_body(&b.to_string().into()); }
    init.set_headers(&h);
    let r: web_sys::Response = JsFuture::from(w.fetch_with_str_and_init(path, &init)).await.map_err(|e| format!("{e:?}"))?.unchecked_into();
    let text = JsFuture::from(r.text().map_err(|e| format!("{e:?}"))?).await.ok().and_then(|t| t.as_string()).unwrap_or_default();
    let v: serde_json::Value = if text.is_empty() { serde_json::Value::Null } else { serde_json::from_str(&text).unwrap_or(serde_json::Value::Null) };
    if r.ok() { Ok(v) } else { Err(v.pointer("/error/message").and_then(|m| m.as_str()).map_or_else(|| format!("HTTP {}", r.status()), str::to_string)) }
}

pub fn refresh_account() {
    if PAGE.with(|p| { let mut p = p.borrow_mut(); if p.user.is_none() { return true } p.account_at = js_sys::Date::now(); false }) { return }
    post("account", |_| {});
    wasm_bindgen_futures::spawn_local(async {
        let (s, d, x, me) = futures::join!(call("GET", "/v1/sessions", None), call("GET", "/v1/libraries?deleted=1", None), call("GET", "/v1/me/export", None), call("GET", "/v1/me", None));
        PAGE.with(|p| {
            let mut p = p.borrow_mut();
            if let Some(me) = me.ok().and_then(|v| serde_json::from_value::<api::Me>(v).ok()) { p.sign_ins = me.sign_ins }
            if let Some(s) = s.ok().and_then(|v| serde_json::from_value::<api::Sessions>(v).ok()) { p.devices = s.sessions }
            if let Some(d) = d.ok().and_then(|v| serde_json::from_value::<api::DeletedLibraries>(v).ok()) { p.deleted = d.libraries }
            if let Some(x) = x.ok().and_then(|v| serde_json::from_value::<api::Exports>(v).ok()) { p.export = x.exports.into_iter().next() }
            p.status_changed = true;
        });
    });
}

fn account_tick() {
    let due = PAGE.with(|p| { let p = p.borrow(); p.user.is_some() && js_sys::Date::now() - p.account_at > if p.export.as_ref().is_some_and(|x| x.status == "running") { 4_000. } else { 60_000. } });
    if due { refresh_account() }
}

pub fn load_space(_: &mut App) {}
pub fn clear_history(_: &str, _: &mut App) {}
pub fn purge_library(_: &str, _: &mut App) {}

pub fn restore(library: &str, _: &mut App) {
    PAGE.with(|p| { let mut p = p.borrow_mut(); p.deleted.retain(|d| d.library.id != library); p.status_changed = true; });
    let path = format!("/v1/libraries/{library}/undelete");
    wasm_bindgen_futures::spawn_local(async move { let _ = call("POST", &path, None).await; post("focus", |_| {}); refresh_account(); });
}

pub fn start_export(history: bool, _: &mut App) {
    let tz_offset = -js_sys::Date::new_0().get_timezone_offset() as i32;
    wasm_bindgen_futures::spawn_local(async move {
        if let Some(x) = call("POST", "/v1/me/export", Some(serde_json::json!({ "history": history, "tz_offset": tz_offset }))).await.ok().and_then(|v| serde_json::from_value::<Export>(v).ok()) {
            PAGE.with(|p| { let mut p = p.borrow_mut(); p.export = Some(x); p.account_at = js_sys::Date::now(); p.status_changed = true; });
        }
    });
}

pub fn download_export(id: &str, _: &mut App) {
    let path = format!("/v1/me/export/{id}");
    wasm_bindgen_futures::spawn_local(async move {

        if let Some(x) = call("GET", &path, None).await.ok().and_then(|v| serde_json::from_value::<Export>(v).ok()) && let Some(url) = &x.url {
            let d = js_sys::Date::new(&(x.created as f64).into());
            go(&format!("{url}?day={:04}-{:02}-{:02}", d.get_full_year(), d.get_month() + 1, d.get_date()));
        }
        refresh_account();
    });
}

pub fn delete_account(cx: &mut App) {
    let AccountState::SignedIn { email, .. } = &cx.global::<Cloud>().status.account else { return };
    let Some(d) = web_sys::window().and_then(|w| w.document()) else { return };
    let (Ok(f), Ok(i)) = (d.create_element("form"), d.create_element("input")) else { return };
    let _ = f.set_attribute("method", "post");
    let _ = f.set_attribute("action", "/settings/account/delete");
    let _ = i.set_attribute("type", "hidden");
    let _ = i.set_attribute("name", "confirm");
    let _ = i.set_attribute("value", email);
    let _ = f.append_child(&i);
    if let Some(b) = d.body() { let _ = b.append_child(&f); }
    if let Ok(submit) = Reflect::get(&f, &"submit".into()) && let Ok(s) = submit.dyn_into::<js_sys::Function>() { let _ = s.call0(&f); }
}

pub fn take_settings_wanted() -> bool { take_query(("settings", "sync")) }

const SIGNED_OUT_ELSEWHERE: (&str, &str) = ("signed-out", "elsewhere");

fn query(key: &str) -> Option<String> {
    web_sys::window()?.location().search().ok().and_then(|q| web_sys::UrlSearchParams::new_with_str(&q).ok()).and_then(|p| p.get(key))
}

fn take_query((key, value): (&str, &str)) -> bool {
    let Some(w) = web_sys::window() else { return false };
    let wanted = w.location().search().ok().and_then(|q| web_sys::UrlSearchParams::new_with_str(&q).ok()).and_then(|p| p.get(key)).is_some_and(|v| v == value);
    if wanted && let Ok(h) = Reflect::get(&w, &"history".into()) && let Ok(f) = Reflect::get(&h, &"replaceState".into()) && let Ok(f) = f.dyn_into::<js_sys::Function>() { let _ = f.call3(&h, &JsValue::NULL, &"".into(), &"/".into()); }
    wanted
}

pub fn export_unsynced() { post("export_unsynced", |_| {}) }

fn save_as(url: &str, name: &str) {
    let Some(d) = web_sys::window().and_then(|w| w.document()) else { return };
    let Ok(a) = d.create_element("a") else { return };
    let _ = a.set_attribute("href", url);
    let _ = a.set_attribute("download", name);
    if let Ok(click) = Reflect::get(&a, &"click".into()) && let Ok(f) = click.dyn_into::<js_sys::Function>() { let _ = f.call0(&a); }
}

fn sign_out_now() {
    SIGNING_OUT.with(|s| s.set(true));
    wasm_bindgen_futures::spawn_local(async { end_session().await; go(&format!("/?{}={}", SIGNED_OUT_ELSEWHERE.0, SIGNED_OUT_ELSEWHERE.1)) });
}

pub fn set_folder(key: &str, on: bool, _join: Option<String>, _: &mut App) { if !on { post("close", |o| set(o, "id", &key.into())) } }
pub fn sync_now(key: Option<&str>, _: &mut App) { post("now", |o| set(o, "id", &key.map(JsValue::from).unwrap_or(JsValue::NULL))) }
pub fn pause(_: &str, _: bool, _: &mut App) {}
thread_local! {

    static WANT_OPEN: RefCell<Option<String>> = const { RefCell::new(None) };
    static MAKE_FAILED: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub fn new_folder(name: &str) {
    let name: String = name.trim().chars().map(|c| if matches!(c, '/' | '\\' | ':') { '-' } else { c }).collect();
    let name = if name.is_empty() || name.starts_with('.') { crate::settings::tr("未命名文件夹", "Untitled folder").to_string() } else { name };
    if PAGE.with(|p| p.borrow().user.is_none()) {
        let taken = |n: &str| Path::new(LOCAL_ROOT).join(n).fs_exists();
        let name = if taken(&name) { (2..).map(|i| format!("{name} {i}")).find(|n| !taken(n)).unwrap_or_default() } else { name };
        if let Err(e) = vfs::create_dir_all(Path::new(LOCAL_ROOT).join(&name)) { MAKE_FAILED.with(|f| *f.borrow_mut() = Some(e.to_string())); return }
        send_edits();
        list_folders(&PAGE.with(|p| p.borrow().opened.clone()));
        WANT_OPEN.with(|w| *w.borrow_mut() = Some(format!("local-{name}")));
        return;
    }
    wasm_bindgen_futures::spawn_local(async move {
        let made = call("POST", "/v1/libraries", Some(serde_json::json!({ "name": name, "format": api::FORMAT }))).await
            .and_then(|v| serde_json::from_value::<Library>(v).map_err(|e| e.to_string()));
        match made {
            Ok(lib) => {
                WANT_OPEN.with(|w| *w.borrow_mut() = Some(lib.id.clone()));
                post("open", |o| { set(o, "library", &lib.id.as_str().into()); set(o, "made", &serde_json::to_string(&lib).expect("encodes").into()); });
            }
            Err(e) => MAKE_FAILED.with(|f| *f.borrow_mut() = Some(e)),
        }
    });
}

fn open_made(cx: &mut App) {
    let Some(h) = cx.windows().into_iter().find_map(|w| w.downcast::<crate::app::Workspace>()) else { return };
    if let Some(e) = MAKE_FAILED.with(|f| f.borrow_mut().take()) {
        let _ = h.update(cx, |ws, _, cx| ws.show_toast_with(crate::design::Toast::new(crate::ui::ToastKind::Error, crate::settings::tr("新建文件夹失败", "Couldn’t create the folder")).description(e), cx));
    }
    let Some(key) = WANT_OPEN.with(|w| w.borrow().clone()) else { return };
    if !cx.global::<crate::shared_store::SharedStore>().shown_tops().iter().any(|t| t.0 == key) { return }
    WANT_OPEN.with(|w| w.borrow_mut().take());
    let _ = h.update(cx, |ws, window, cx| { ws.open_folder(&crate::shared_store::top_row(&key), window, cx); });
}

pub fn download(library: &str, _into: PathBuf, _: &mut App) { post("open", |o| set(o, "library", &library.into())) }

pub fn remove_from_cloud(key: &str, cx: &mut App) { let t = request("remove", &[key]); cx.spawn(async move |_| { let _ = t.await; refresh_account(); }).detach(); }
pub fn merge_first(_: &str, _: &mut App) {}

pub fn moved(key: &str, path: &std::path::Path, _: &mut App) {
    let Some(from) = PAGE.with(|p| p.borrow().opened.iter().find(|o| o.id == key).map(|o| o.path.clone())) else { return };
    if from == path { return }
    follow_rename(key, &from, path);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    post("rename", |o| { set(o, "id", &key.into()); set(o, "to", &path.to_string_lossy().as_ref().into()); set(o, "name", &name.as_str().into()); });
}

fn follow_rename(id: &str, from: &Path, to: &Path) {
    if from == to { return }
    if from.fs_exists() && !to.fs_exists() { let _ = vfs::unjournaled(|| vfs::rename(from, to)); }
    PAGE.with(|p| {
        let mut p = p.borrow_mut();
        if !p.moves.iter().any(|(a, b)| a == from && b == to) { p.moves.push((from.to_path_buf(), to.to_path_buf())) }
        let ks: Vec<PathBuf> = p.vers.keys().filter(|k| k.starts_with(from)).cloned().collect();
        for k in ks { if let (Some(v), Some(n)) = (p.vers.remove(&k), moved_under(&k, from, to)) { p.vers.insert(n, v); } }
        let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(o) = p.opened.iter_mut().find(|o| o.id == id) { o.path = to.to_path_buf(); o.name = name }
        list_folders(&p.shown_opened());
    });
}

fn follow_renames(cx: &mut App) {
    let moved = PAGE.with(|p| std::mem::take(&mut p.borrow_mut().renamed));
    for (key, to) in moved {
        let store = cx.global::<crate::shared_store::SharedStore>().clone();
        if store.top_path(&key).is_none_or(|p| p == to) { continue }
        store.moved_elsewhere(&key, &to);
        for h in cx.windows().into_iter().filter_map(|w| w.downcast::<crate::app::Workspace>()) { let _ = h.update(cx, |w, _, cx| w.top_renamed(&key, cx)); }
    }
}
pub fn focused(_: &mut App) { post("focus", |_| {}); refresh_account() }

pub fn conflicts(key: &str, path: &str) -> Vec<(PathBuf, Conflict)> { conflict::load(&fdl_core::store::local_data_dir(), key, path) }

pub fn resolve(record: &Path, keep: Keep, cx: &mut App) -> anyhow::Result<()> {
    let key = record.parent().and_then(|p| p.parent()).and_then(|p| p.parent()).and_then(|p| p.file_name()).and_then(|n| n.to_str()).map(str::to_string)
        .ok_or_else(|| anyhow::anyhow!("not a conflict record: {}", record.display()))?;
    let root = cx.global::<crate::shared_store::SharedStore>().top_path(&key).ok_or_else(|| anyhow::anyhow!("folder {key} isn't open"))?;
    let c: Conflict = serde_json::from_slice(&vfs::read(record)?)?;
    let pick = match keep { Keep::Mine => Pick::Mine, Keep::Theirs => Pick::Theirs, Keep::Both => Pick::Both };
    flush_windows(cx);
    let folder = Dir(root);
    let current = folder.read(&c.path).unwrap_or_default();
    if let Some(bytes) = conflict::apply(&current, &c, pick) { folder.write(&c.path, &bytes)?; }
    conflict::resolve(record)?;
    send_edits();
    sync_now(Some(&key), cx);
    PAGE.with(|p| p.borrow_mut().status_changed = true);
    rebuild(cx);
    Ok(())
}

fn flush_windows(cx: &mut App) {
    for h in cx.windows().into_iter().filter_map(|w| w.downcast::<crate::app::Workspace>()) {
        let _ = h.update(cx, |w, _, cx| if !w.store.file_task_busy() && !w.tree_writes_pending() { w.flush(cx); });
    }
}

fn request(op: &str, args: &[&str]) -> oneshot::Receiver<Result<JsValue, String>> {
    let (tx, rx) = oneshot::channel();
    let id = PAGE.with(|p| { let mut p = p.borrow_mut(); p.next_req += 1; let id = p.next_req; p.waiting.insert(id, tx); id });
    let a = Array::new();
    for s in args { a.push(&(*s).into()); }
    post("req", |o| { set(o, "id", &(id as f64).into()); set(o, "op", &op.into()); set(o, "args", &a); });
    rx
}

fn answer(r: Result<Result<JsValue, String>, oneshot::Canceled>) -> anyhow::Result<JsValue> {
    r.map_err(|_| anyhow::anyhow!("the sync worker stopped"))?.map_err(|e| anyhow::anyhow!("{e}"))
}

fn library_of(key: &str) -> anyhow::Result<String> {
    PAGE.with(|p| p.borrow().opened.iter().find(|o| o.id == key).map(|o| o.id.clone())).ok_or_else(|| anyhow::anyhow!("this folder doesn't sync"))
}

pub fn history(key: &str, path: &str, cx: &mut App) -> Task<anyhow::Result<Vec<FileVersion>>> {
    let rx = library_of(key).map(|lib| request("history", &[&lib, path]));
    cx.spawn(async move |_| {
        let v = answer(rx?.await)?;
        #[derive(Deserialize)] struct H { versions: Vec<FileVersion> }
        Ok(json::<H>(&v).ok_or_else(|| anyhow::anyhow!("bad answer"))?.versions)
    })
}

pub fn version(key: &str, sha: &str, cx: &mut App) -> Task<anyhow::Result<Vec<u8>>> {
    let rx = library_of(key).map(|lib| request("version", &[&lib, sha]));
    cx.spawn(async move |_| Ok(Uint8Array::new(&answer(rx?.await)?).to_vec()))
}

pub fn version_at(key: &str, commit: &str, path: &str, cx: &mut App) -> Task<anyhow::Result<Vec<u8>>> {
    let rx = library_of(key).map(|lib| request("version_at", &[&lib, commit, path]));
    cx.spawn(async move |_| Ok(Uint8Array::new(&answer(rx?.await)?).to_vec()))
}
