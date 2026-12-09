use crate::*;
use std::borrow::Cow;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

const FONTS: &[&str] = &["Inter-Regular.ttf", "Inter-Medium.ttf", "Inter-SemiBold.ttf", "Inter-Bold.ttf", "JetBrainsMono-Regular.ttf"];

const LATER_FONTS: &[&str] = &["Inter-Italic.ttf", "Inter-MediumItalic.ttf", "Inter-SemiBoldItalic.ttf", "Inter-BoldItalic.ttf", "JetBrainsMono-Italic.ttf", "JetBrainsMono-Bold.ttf", "NotoSansArabic-Regular.ttf"];

fn asset_url(name: &str) -> String {
    web_sys::window().and_then(|w| js_sys::Reflect::get(&w, &"QUIET_ASSETS".into()).ok()).filter(|m| m.is_object())
        .and_then(|m| js_sys::Reflect::get(&m, &name.into()).ok()).and_then(|v| v.as_string()).unwrap_or_else(|| name.to_string())
}

async fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let window = web_sys::window().ok_or("no window")?;
    let resp: web_sys::Response = JsFuture::from(window.fetch_with_str(url)).await
        .map_err(|e| format!("{url}: {e:?}"))?.dyn_into().map_err(|_| format!("{url}: not a response"))?;
    if !resp.ok() { return Err(format!("{url}: HTTP {}", resp.status())) }
    let buf = JsFuture::from(resp.array_buffer().map_err(|e| format!("{e:?}"))?).await.map_err(|e| format!("{url}: {e:?}"))?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

fn library_url() -> String {
    let window = web_sys::window();
    let from_global = window.as_ref().and_then(|w| js_sys::Reflect::get(w, &"QUIET_MD_LIBRARY".into()).ok()).and_then(|v| v.as_string());
    let from_query = window.and_then(|w| w.location().search().ok())
        .and_then(|q| web_sys::UrlSearchParams::new_with_str(&q).ok()).and_then(|p| p.get("lib"))
        .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    let name = from_query.or(from_global).unwrap_or_else(|| "han-meimei".into());
    format!("libraries/{name}.qmdb")
}

fn unpack(bytes: &[u8], root: &std::path::Path) -> Result<usize, String> {
    let inflated;
    let bytes = match bytes.strip_prefix(b"QMZ1") {
        Some(z) => { inflated = miniz_oxide::inflate::decompress_to_vec_zlib(z).map_err(|e| format!("bundle: {e:?}"))?; &inflated[..] }
        None => bytes,
    };
    let (mut at, mut n) = (0usize, 0usize);
    let take = |len: usize, at: &mut usize| -> Result<std::ops::Range<usize>, String> {
        let r = *at..*at + len;
        if r.end > bytes.len() { return Err("truncated bundle".into()) }
        *at = r.end;
        Ok(r)
    };
    while at < bytes.len() {
        let len = |r: std::ops::Range<usize>| u32::from_le_bytes(bytes[r].try_into().unwrap()) as usize;
        let l = len(take(4, &mut at)?);
        let path = std::str::from_utf8(&bytes[take(l, &mut at)?]).map_err(|_| "bad path")?.to_string();
        let l = len(take(4, &mut at)?);
        let data = bytes[take(l, &mut at)?].to_vec();
        if path.split('/').any(|c| c == "..") { continue }
        fdl_core::vfs::seed(&root.join(&path), data);
        n += 1;
    }
    Ok(n)
}

fn register_lazy(root: &std::path::Path, base: &str) {
    let Ok(list) = fdl_core::vfs::read_to_string(root.join(".web/lazy")) else { return };
    for rel in list.lines().filter(|l| !l.is_empty()) {
        let url = format!("{base}/{}", rel.split('/').map(|c| String::from(js_sys::encode_uri_component(c))).collect::<Vec<_>>().join("/"));
        fdl_core::vfs::add_lazy(&root.join(rel), url);
    }
    fdl_core::vfs::set_fetcher(|path, url| wasm_bindgen_futures::spawn_local(async move {
        let mut result = fetch(&url).await;
        if result.is_err() {

            let (send, wait) = futures::channel::oneshot::channel();
            let wake = wasm_bindgen::closure::Closure::once_into_js(move || { let _ = send.send(()); });
            if let Some(window) = web_sys::window()
                && window.set_timeout_with_callback_and_timeout_and_arguments_0(wake.unchecked_ref(), 350).is_ok() {
                let _ = wait.await;
                result = fetch(&url).await;
            }
        }
        if let Err(e) = &result { log::warn!("{e}"); }
        if fdl_core::vfs::finish_lazy(&path, &url, result.ok()) { ARRIVED.store(true, std::sync::atomic::Ordering::Relaxed); }
    }));
}

type Late = futures::future::Shared<futures::future::LocalBoxFuture<'static, Result<(), String>>>;
thread_local! { static LATE: std::cell::RefCell<Option<Late>> = const { std::cell::RefCell::new(None) }; }

fn late_assets() -> Late {
    use futures::FutureExt as _;
    LATE.with(|l| l.borrow_mut().get_or_insert_with(|| async {
        let url = asset_url("assets-late.bin");
        if crate::assets::set_late(fetch(&url).await?) { Ok(()) } else { Err(format!("{url}: malformed")) }
    }.boxed_local().shared()).clone())
}

pub static DRAWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn drawn() {
    if DRAWN.swap(true, std::sync::atomic::Ordering::Relaxed) { return }
    let Some(w) = web_sys::window() else { return };
    let f = wasm_bindgen::closure::Closure::once_into_js(skeleton_off);
    let _ = w.set_timeout_with_callback(f.unchecked_ref());
}

struct Snap { taken: u64, taken_at: f64, full_at: f64, sig: u64, since: f64, rest: bool, side: f32, foot: f32 }
thread_local! { static SNAP: std::cell::RefCell<Snap> = const { std::cell::RefCell::new(Snap { taken: 0, taken_at: f64::MIN, full_at: f64::MIN, sig: 0, since: 0., rest: false, side: 0., foot: 0. }) }; }
fn now_ms() -> f64 { web_sys::window().and_then(|w| w.performance()).map_or(0., |p| p.now()) }
pub fn note_snap(sig: u64, rest: bool, side: f32, foot: f32) {
    SNAP.with(|s| { let mut s = s.borrow_mut(); if s.sig != sig || !rest { s.since = now_ms() } s.sig = sig; s.rest = rest; s.side = side; s.foot = foot; });
}

fn snap_tick(cx: &mut App) {
    let t = now_ms();
    let want = SNAP.with(|s| { let mut s = s.borrow_mut();

        let ok = t > 3000. && s.rest && t - s.since > 1000.;
        let side = ok && (s.sig != s.taken || t - s.taken_at > 60_000.);
        let full = ok && t - s.full_at > 3000.;
        if side { s.taken = s.sig; s.taken_at = t; }
        if full { s.full_at = t; }
        (side || full).then(|| (s.side, s.foot, side, full)) });
    let Some((side, foot, side_too, full)) = want else { return };
    let Some(w) = web_sys::window() else { return };
    let o = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&o, &"side".into(), &side.into());
    let _ = js_sys::Reflect::set(&o, &"foot".into(), &foot.into());
    let _ = js_sys::Reflect::set(&o, &"dark".into(), &theme::dark().into());
    let _ = js_sys::Reflect::set(&o, &"side_too".into(), &side_too.into());
    let _ = js_sys::Reflect::set(&o, &"full".into(), &full.into());
    let _ = js_sys::Reflect::set(&w, &"quietSnapWanted".into(), &o);
    cx.refresh_windows();
}

static ARRIVED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn status(text: &str) {
    if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("status")) { el.set_text_content(Some(text)); }
}

fn skeleton_off() {
    let Some(w) = web_sys::window() else { return };
    if let Some(el) = w.document().and_then(|d| d.get_element_by_id("skeleton")) {

        let fade = js_sys::Reflect::get(&w, &"quietDrawn".into()).ok().and_then(|f| f.dyn_into::<js_sys::Function>().ok());
        match fade { Some(f) => { let _ = f.call0(&w); } None => el.remove() }

        if let Some(p) = w.performance() { let _ = p.mark("quiet-drawn"); }
    }
}

pub fn main() {
    gpui_platform::web_init();

    if crate::cloud::web_client() { return cloud_main() }
    status("Loading…");
    wasm_bindgen_futures::spawn_local(async {
        let root = store::Store::active_dir();
        let url = library_url();
        let (library, fonts) = futures::join!(fetch(&url), futures::future::join_all(FONTS.iter().map(|f| fetch_font(f))));
        match library.and_then(|b| unpack(&b, &root)) {
            Ok(n) => log::info!("{n} files from {url}"),
            Err(e) => { status(&e); log::error!("{e}"); return }
        }
        register_lazy(&root, url.trim_end_matches(".qmdb"));
        let fonts: Vec<Cow<'static, [u8]>> = fonts.into_iter().flatten().map(Cow::Owned).collect();
        status("");
        run(fonts);
    });
}

fn cloud_main() {

    crate::web_state::restore();
    wasm_bindgen_futures::spawn_local(async {

        let late = late_assets();
        wasm_bindgen_futures::spawn_local({ let late = late.clone(); async move { let _ = late.await; } });
        let (booted, fonts) = futures::join!(crate::cloud::web::boot(), futures::future::join_all(FONTS.iter().map(|f| fetch_font(f))));
        let (empty, signed_in) = match booted {
            Ok(b) => (b.folders == 0, b.signed_in),
            Err(e) => { skeleton_off(); status(&e); log::error!("{e}"); return }
        };
        fdl_core::vfs::journal(true);
        crate::cloud::web::editing();

        if !signed_in && (empty || crate::cloud::web::guides_partial()) {
            if let Err(e) = late.await { log::warn!("{e}") }
            if let Err(e) = crate::cloud::web::seed_guides(settings::prefs().lang() == settings::Lang::Zh) { log::warn!("guides: {e}") }
        }
        let fonts: Vec<Cow<'static, [u8]>> = fonts.into_iter().flatten().map(Cow::Owned).collect();
        status("");
        run(fonts);
    });
}

async fn fetch_font(name: &str) -> Option<Vec<u8>> {
    fetch(&asset_url(&format!("fonts/{name}"))).await.map_err(|e| log::warn!("{e}")).ok()
}

fn take_files(files: Vec<(String, Vec<u8>)>) -> Vec<std::path::PathBuf> {
    use fdl_core::vfs;
    static BATCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let base = std::path::Path::new("/tmp/quiet-web-files");
    let n = BATCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if n >= 2 { let _ = vfs::remove_dir_all(base.join((n - 2).to_string())); }
    let dir = base.join(n.to_string());

    files.into_iter().enumerate().filter_map(|(i, (name, bytes))| {
        let name: String = name.chars().map(|c| if c == '/' || c == '\\' { '_' } else { c }).collect();
        let d = dir.join(i.to_string());
        let p = d.join(if name.is_empty() { "file".into() } else { name });
        vfs::create_dir_all(&d).ok()?;
        vfs::write(&p, bytes).ok()?;
        Some(p)
    }).collect()
}

fn save_to(name: Option<&str>) -> Option<std::path::PathBuf> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let name: String = name.filter(|n| !n.is_empty()).unwrap_or("Untitled").chars().map(|c| if c == '/' || c == '\\' { '_' } else { c }).collect();
    let dir = std::path::Path::new("/tmp/quiet-web-save").join(N.fetch_add(1, std::sync::atomic::Ordering::Relaxed).to_string());
    fdl_core::vfs::create_dir_all(&dir).ok()?;
    let p = dir.join(&name);
    SAVES.with(|s| s.borrow_mut().push(Save { path: p.clone(), seen: None, still: 0, waited: 0 }));
    Some(p)
}

struct Save { path: std::path::PathBuf, seen: Option<(u64, Option<web_time::SystemTime>)>, still: u32, waited: u32 }
thread_local! { static SAVES: std::cell::RefCell<Vec<Save>> = const { std::cell::RefCell::new(Vec::new()) }; }

fn save_tick() {
    let done: Vec<std::path::PathBuf> = SAVES.with(|s| {
        let mut s = s.borrow_mut();
        let mut done = vec![];
        s.retain_mut(|f| {
            f.waited += 1;
            let now = fdl_core::vfs::metadata(&f.path).ok().filter(|m| m.is_file()).map(|m| (m.len(), m.modified().ok()));
            if now.is_some() && now == f.seen { f.still += 1 } else { f.still = 0; f.seen = now }
            if f.still >= 3 { done.push(f.path.clone()); return false }
            f.waited < 4000 || f.seen.is_some()
        });
        done
    });
    for p in done {
        show_file(&p, p.file_name().and_then(|n| n.to_str()));

        let dir = p.parent().map(|d| d.to_path_buf());
        let later = wasm_bindgen::closure::Closure::once_into_js(move || { if let Some(d) = dir { let _ = fdl_core::vfs::remove_dir_all(d); } });
        if let Some(w) = web_sys::window() { let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(later.unchecked_ref(), 5_000); }
    }
}

fn shown_as(path: &std::path::Path) -> Option<&'static str> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    Some(match ext.as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png", "jpg" | "jpeg" => "image/jpeg", "gif" => "image/gif", "webp" => "image/webp", "bmp" => "image/bmp", "avif" => "image/avif",
        "mp4" | "m4v" => "video/mp4", "mov" => "video/quicktime", "webm" => "video/webm",
        "mp3" => "audio/mpeg", "m4a" | "aac" => "audio/mp4", "wav" => "audio/wav", "ogg" | "opus" => "audio/ogg", "flac" => "audio/flac",
        "txt" | "md" | "markdown" | "log" | "csv" | "json" | "yaml" | "yml" | "toml" | "rs" | "py" | "js" | "ts" | "c" | "h" | "cpp" | "java" | "go" | "swift" | "kt" | "rb" | "php" | "sql" | "sh" => "text/plain;charset=utf-8",
        _ => return None,
    })
}

pub fn show_file(path: &std::path::Path, save: Option<&str>) {
    let Some(w) = web_sys::window() else { return };
    let name = save.map(str::to_string).unwrap_or_else(|| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let mime = shown_as(path);
    let save = save.is_some() || mime.is_none();
    let now = fdl_core::vfs::read(path).ok();

    let target = format!("quiet-file-{:016x}", path.to_string_lossy().bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)));
    let tab = if now.is_none() && !save { w.open_with_url_and_target("", &target).ok().flatten() } else { None };
    let path = path.to_path_buf();
    wasm_bindgen_futures::spawn_local(async move {
        let bytes = match now {
            Some(b) => Ok(b),
            None => match fdl_core::vfs::lazy_url(&path) {
                Some(url) if crate::cloud::web_client() => crate::cloud::web::read_kept(&url).await,
                Some(url) => fetch(&url).await,
                None => Err(format!("{}: not here", path.display())),
            },
        };
        let bytes = match bytes { Ok(b) => b, Err(e) => { log::warn!("{e}"); if let Some(t) = tab { let _ = t.close(); } return } };
        let opts = web_sys::BlobPropertyBag::new();
        opts.set_type(if save { "application/octet-stream" } else { mime.unwrap_or_default() });
        let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(&bytes[..]));
        let Ok(blob) = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts) else { return };
        let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) else { return };
        if save {
            let Some(d) = w.document() else { return };
            let Ok(a) = d.create_element("a") else { return };
            let _ = a.set_attribute("href", &url);
            let _ = a.set_attribute("download", &name);
            if let Ok(click) = js_sys::Reflect::get(&a, &"click".into()) && let Ok(f) = click.dyn_into::<js_sys::Function>() { let _ = f.call0(&a); }
        } else if let Some(t) = tab.or_else(|| w.open_with_url_and_target("", &target).ok().flatten()) {

            if let Some(at) = kept_for_view(&w, &blob, &name, mime.unwrap_or_default()).await { let _ = t.location().set_href(&at); let _ = web_sys::Url::revoke_object_url(&url); return }
            let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
            if let Some(root) = t.document().and_then(|d| d.document_element()) {
                root.set_inner_html(&format!("<head><meta charset=\"utf-8\"><title>{}</title><style>html,body{{margin:0;height:100%;overflow:hidden}}iframe{{border:0;width:100%;height:100%;display:block}}</style></head><body><iframe src=\"{}\" title=\"{}\"></iframe></body>", esc(&name), esc(&url), esc(&name)));
            } else { let _ = t.location().set_href(&url); }
        }

        let revoke = wasm_bindgen::closure::Closure::once_into_js(move || { let _ = web_sys::Url::revoke_object_url(&url); });
        let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(revoke.unchecked_ref(), if save { 60_000 } else { 1_800_000 });
    });
}

async fn kept_for_view(w: &web_sys::Window, blob: &web_sys::Blob, name: &str, mime: &str) -> Option<String> {
    use wasm_bindgen_futures::JsFuture;
    w.navigator().service_worker().controller()?;
    let caches = w.caches().ok()?;
    let cache: web_sys::Cache = JsFuture::from(caches.open("quiet-view")).await.ok()?.dyn_into().ok()?;
    let enc = String::from(js_sys::encode_uri_component(name));
    let at = format!("/view/{}-{}/{enc}", js_sys::Date::now() as u64, (js_sys::Math::random() * 1e9) as u64);
    let headers = web_sys::Headers::new().ok()?;
    headers.set("Content-Type", mime).ok()?;
    headers.set("Content-Disposition", &format!("inline; filename*=UTF-8''{enc}")).ok()?;
    let init = web_sys::ResponseInit::new();
    init.set_headers(&headers);
    let r = web_sys::Response::new_with_opt_blob_and_init(Some(blob), &init).ok()?;
    JsFuture::from(cache.put_with_str(&at, &r)).await.ok()?;
    Some(at)
}

fn add_fonts(fonts: Vec<Cow<'static, [u8]>>, cx: &mut App) {
    let kept: Vec<&'static [u8]> = fonts.into_iter().map(|f| &*Box::leak(f.into_owned().into_boxed_slice())).collect();
    if let Err(e) = cx.text_system().add_fonts(kept.iter().map(|f| Cow::Borrowed(*f)).collect()) { log::warn!("fonts: {e}") }
    cx.svg_renderer().add_fonts(kept.into_iter().map(Cow::Borrowed));
}

fn run(fonts: Vec<Cow<'static, [u8]>>) {

    let platform = gpui_web::WebPlatform::new_with_system_font(false, gpui_web::WebBackendPreference::Auto, gpui_web::CanvasFontFallback::EmojiAndCjk, theme::SYSTEM_FONT);

    let http = std::sync::Arc::new(platform.fetch_http_client());
    gpui_web::set_file_sink(take_files);
    gpui_web::set_save_sink(save_to);
    let app = Application::with_platform(std::rc::Rc::new(platform)).with_assets(assets::Assets);
    app.run(move |cx: &mut App| {
        add_fonts(fonts, cx);
        cx.set_http_client(http);
        init_app(cx);
        start(true, false, fdl_core::top_folders::TopFolders::load, local_files::Incoming::default(), cx);
        cx.spawn(async |cx| loop {
            cx.background_executor().timer(std::time::Duration::from_millis(150)).await;
            if DRAWN.load(std::sync::atomic::Ordering::Relaxed) { skeleton_off() }
            if ARRIVED.swap(false, std::sync::atomic::Ordering::Relaxed) { cx.update(|cx| cx.refresh_windows()) }
            save_tick();
            if crate::cloud::web_client() { cx.update(crate::cloud::web::pump); cx.update(snap_tick); cx.update(crate::web_state::tick); }
        }).detach();

        cx.spawn(async |cx| {
            let fonts: Vec<Cow<'static, [u8]>> = futures::future::join_all(LATER_FONTS.iter().map(|f| fetch_font(f))).await.into_iter().flatten().map(Cow::Owned).collect();
            cx.update(|cx| { add_fonts(fonts, cx); cx.refresh_windows(); });
        }).detach();

        cx.spawn(async |cx| match late_assets().await {
            Ok(()) => cx.update(|cx| { editor::math::load_fonts(cx); board::fonts::load(cx); cx.refresh_windows(); }),
            Err(e) => log::warn!("{e}"),
        }).detach();
    });
}
