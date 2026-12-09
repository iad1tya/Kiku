use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, AnyProtocol, ClassBuilder, NSObject, Sel};
use objc2::{ClassType, msg_send, sel};
use objc2_foundation::{NSError, NSString, NSURL};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

#[link(name = "AuthenticationServices", kind = "framework")]
unsafe extern "C" {}

pub const SCHEME: &str = "quietmd";
pub const DONE_URL: &str = "quietmd://signed-in";

thread_local! {

    static SHEET: RefCell<Option<(Retained<AnyObject>, Retained<AnyObject>)>> = const { RefCell::new(None) };
}

static CLOSED: AtomicBool = AtomicBool::new(false);

pub fn take_closed() -> bool { CLOSED.swap(false, Ordering::SeqCst) }

pub fn mark_closed() { CLOSED.store(true, Ordering::SeqCst) }

static CALLBACK: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn take_callback() -> Option<String> { CALLBACK.lock().ok()?.take() }

pub fn device_model() -> Option<String> {
    unsafe {
        let cls = AnyClass::get(c"UIDevice")?;
        let d: *mut AnyObject = msg_send![cls, currentDevice];
        if d.is_null() { return None }
        let m: *mut AnyObject = msg_send![d, model];
        let s = m.cast::<NSString>().as_ref()?.to_string();
        (!s.trim().is_empty()).then(|| s.trim().to_string())
    }
}

pub fn info(key: &str) -> Option<String> {
    unsafe {
        let cls = AnyClass::get(c"NSBundle")?;
        let bundle: *mut AnyObject = msg_send![cls, mainBundle];
        if bundle.is_null() { return None }
        let v: *mut AnyObject = msg_send![bundle, objectForInfoDictionaryKey: &*NSString::from_str(key)];
        let s = v.cast::<NSString>().as_ref()?;
        let s = s.to_string();

        (!s.trim().is_empty() && !s.starts_with("$(")).then(|| s.trim().to_string())
    }
}

pub fn google_client() -> Option<String> { info("QuietGoogleIOSClientID") }

pub(crate) fn key_window() -> *mut AnyObject {
    unsafe {
        let Some(app_cls) = AnyClass::get(c"UIApplication") else { return std::ptr::null_mut() };
        let app: *mut AnyObject = msg_send![app_cls, sharedApplication];
        if app.is_null() { return std::ptr::null_mut() }
        let scenes: *mut AnyObject = msg_send![app, connectedScenes];
        let all: *mut AnyObject = msg_send![scenes, allObjects];
        let n: usize = msg_send![all, count];
        let mut fallback: *mut AnyObject = std::ptr::null_mut();
        for i in 0..n {
            let scene: *mut AnyObject = msg_send![all, objectAtIndex: i];
            let Some(ws) = AnyClass::get(c"UIWindowScene") else { continue };
            let is: bool = msg_send![scene, isKindOfClass: ws];
            if !is { continue }
            let key: *mut AnyObject = msg_send![scene, keyWindow];
            if !key.is_null() { return key }
            let windows: *mut AnyObject = msg_send![scene, windows];
            let first: *mut AnyObject = msg_send![windows, firstObject];
            if fallback.is_null() { fallback = first }
        }
        fallback
    }
}

extern "C-unwind" fn anchor(_this: &AnyObject, _sel: Sel, _session: *mut AnyObject) -> *mut AnyObject { key_window() }

fn anchor_class() -> &'static AnyClass {
    if let Some(c) = AnyClass::get(c"QuietSignInAnchor") { return c }
    let mut b = ClassBuilder::new(c"QuietSignInAnchor", NSObject::class()).expect("QuietSignInAnchor");
    if let Some(p) = AnyProtocol::get(c"ASWebAuthenticationPresentationContextProviding") { b.add_protocol(p); }

    unsafe { b.add_method(sel!(presentationAnchorForWebAuthenticationSession:), anchor as extern "C-unwind" fn(_, _, _) -> _); }
    b.register()
}

pub fn present(url: &str, scheme: &str) -> bool {
    close();
    CLOSED.store(false, Ordering::SeqCst);
    if let Ok(mut c) = CALLBACK.lock() { *c = None }
    let Some(cls) = AnyClass::get(c"ASWebAuthenticationSession") else { return false };
    let Some(ns_url) = NSURL::URLWithString(&NSString::from_str(url)) else { return false };
    let scheme = NSString::from_str(scheme);
    let done = block2::RcBlock::new(|url: *mut NSURL, err: *mut NSError| {

        if let Some(e) = unsafe { err.as_ref() } && e.code() == 1 { CLOSED.store(true, Ordering::SeqCst) }
        if let Some(u) = unsafe { url.as_ref() } && let Some(s) = u.absoluteString() && let Ok(mut c) = CALLBACK.lock() { *c = Some(s.to_string()) }
        SHEET.with_borrow_mut(|s| *s = None);
    });
    unsafe {
        let session: *mut AnyObject = msg_send![cls, alloc];
        let session: *mut AnyObject = msg_send![session, initWithURL: &*ns_url, callbackURLScheme: &*scheme, completionHandler: &*done];
        let Some(session) = Retained::from_raw(session) else { return false };
        let a: *mut AnyObject = msg_send![anchor_class(), new];
        let Some(a) = Retained::from_raw(a) else { return false };
        let _: () = msg_send![&*session, setPresentationContextProvider: &*a];

        let _: () = msg_send![&*session, setPrefersEphemeralWebBrowserSession: false];
        let started: bool = msg_send![&*session, start];
        if !started { return false }
        SHEET.with_borrow_mut(|s| *s = Some((session, a)));
    }
    true
}

pub fn close() {
    if let Some((session, _)) = SHEET.with_borrow_mut(|s| s.take()) {
        unsafe { let _: () = msg_send![&*session, cancel]; }
    }
}
