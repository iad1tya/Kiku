use jni::{JNIEnv, JavaVM};
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

static HOST: OnceLock<(JavaVM, GlobalRef)> = OnceLock::new();

#[unsafe(no_mangle)]
#[allow(clippy::main_recursion)]
pub extern "system" fn Java_org_holool_gpui_GpuiNative_start(mut env: JNIEnv, _: JClass, activity: JObject, surface: JObject, width: i32, height: i32, scale: f32) -> u8 {
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> anyhow::Result<()> {
        if let (Ok(vm), Ok(a)) = (env.get_java_vm(), env.new_global_ref(&activity)) { let _ = HOST.set((vm, a)); }

        if let Some(home) = dir(&mut env, &activity, "getFilesDir") { unsafe { std::env::set_var("HOME", &home) } }
        if let Some(tmp) = dir(&mut env, &activity, "getCacheDir") { unsafe { std::env::set_var("TMPDIR", &tmp) } }
        for (k, v) in env_extras(&mut env, &activity) { unsafe { std::env::set_var(k, v) } }
        keystore(&mut env, &activity);
        if let Some(m) = string(&mut env, &activity, "deviceName") { fdl_core::store::set_device_name(&m) }
        gpui_android::initialize(&mut env, activity, surface, width, height, scale)?;
        crate::main();
        Ok(())
    }));
    match r {
        Ok(Ok(())) => 1,
        Ok(Err(e)) => { crate::logging::write(&format!("android start failed: {e:#}")); 0 }
        Err(_) => 0,
    }
}

fn dir(env: &mut JNIEnv, activity: &JObject, method: &str) -> Option<PathBuf> {
    let f = env.call_method(activity, method, "()Ljava/io/File;", &[]).and_then(|v| v.l()).ok()?;
    let p = env.call_method(&f, "getAbsolutePath", "()Ljava/lang/String;", &[]).and_then(|v| v.l()).ok()?;
    let p: String = env.get_string(&JString::from(p)).ok()?.into();
    Some(PathBuf::from(p))
}

pub(crate) fn string(env: &mut JNIEnv, activity: &JObject, method: &str) -> Option<String> {
    let v = match env.call_method(activity, method, "()Ljava/lang/String;", &[]).and_then(|v| v.l()) {
        Ok(v) => v,
        Err(_) => { let _ = env.exception_clear(); return None }
    };
    if v.is_null() { return None }
    env.get_string(&JString::from(v)).ok().map(Into::into)
}

fn env_extras(env: &mut JNIEnv, activity: &JObject) -> Vec<(String, String)> {
    string(env, activity, "launchEnv").unwrap_or_default().lines()
        .filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.to_string()))
        .filter(|(k, _)| k.starts_with("QUIET_")).collect()
}

fn keystore(env: &mut JNIEnv, activity: &JObject) {
    let Ok(ctx) = env.call_method(activity, "getApplicationContext", "()Landroid/content/Context;", &[]).and_then(|v| v.l()) else { let _ = env.exception_clear(); return };
    let store = android_native_keyring_store::AndroidContext::new(env, &ctx).map_err(|e| e.to_string())
        .and_then(|c| android_native_keyring_store::Store::new_with_context(c, Default::default()).map_err(|e| e.to_string()));
    match store {
        Ok(s) => keyring_core::set_default_store(s),
        Err(e) => crate::logging::write(&format!("android keystore unavailable: {e}")),
    }
}

pub(crate) fn install_back() {
    gpui_android::on_back(|cx| {
        let Some(h) = cx.windows().into_iter().find_map(|w| w.downcast::<crate::app::Workspace>()) else { return false };
        let Ok(ws) = h.entity(cx) else { return false };

        let closed = gpui::AppContext::update_window(cx, h.into(), |_, window, cx| {
            let editor = ws.read(cx).editor.clone();
            if let Some(e) = editor {
                if e.update(cx, |e, cx| e.back(window, cx)) { return true }
                if e.read(cx).focus.is_focused(window) { window.blur(cx); }
            }
            gpui::Keystroke::parse("escape").is_ok_and(|k| window.dispatch_keystroke(k, cx))
        }).unwrap_or(false);
        closed || h.update(cx, |w, window, cx| {

            if w.sidebar_open && w.drawer(window) { w.sidebar_open = false; cx.notify(); return true }
            if w.back_target().is_none() { return false }
            w.go_back(window, cx);
            true
        }).unwrap_or(false)
    });
}

pub(crate) fn with_activity<T>(f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>) -> Option<T> {
    let (vm, activity) = HOST.get()?;
    let mut env = vm.attach_current_thread().ok()?;
    match f(&mut env, activity.as_obj()) {
        Ok(v) => Some(v),
        Err(_) => { let _ = env.exception_clear(); None }
    }
}

fn call(method: &str, sig: &str, args: &[JValue]) -> bool {
    let Some((vm, activity)) = HOST.get() else { return false };
    let Ok(mut env) = vm.attach_current_thread() else { return false };
    if env.call_method(activity.as_obj(), method, sig, args).is_err() { let _ = env.exception_clear(); return false }
    true
}

static GOOGLE: Mutex<Option<Result<String, String>>> = Mutex::new(None);

pub fn google_sign_in(nonce: &str) -> bool {
    *GOOGLE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let Some((vm, _)) = HOST.get() else { return false };
    let Ok(env) = vm.attach_current_thread() else { return false };
    let Ok(n) = env.new_string(nonce) else { return false };
    call("googleSignIn", "(Ljava/lang/String;)V", &[JValue::Object(&n)])
}

pub fn open_url(url: &str) {
    let Some((vm, _)) = HOST.get() else { return };
    let Ok(env) = vm.attach_current_thread() else { return };
    let Ok(u) = env.new_string(url) else { return };
    call("openUrl", "(Ljava/lang/String;)V", &[JValue::Object(&u)]);
}

pub fn cancel_google_sign_in() { call("cancelGoogleSignIn", "()V", &[]); }

pub fn take_google() -> Option<Result<String, String>> { GOOGLE.lock().unwrap_or_else(|e| e.into_inner()).take() }

pub fn has_play_services() -> bool {
    let Some((vm, activity)) = HOST.get() else { return false };
    let Ok(mut env) = vm.attach_current_thread() else { return false };
    match env.call_method(activity.as_obj(), "hasPlayServices", "()Z", &[]).and_then(|v| v.z()) {
        Ok(v) => v,
        Err(_) => { let _ = env.exception_clear(); false }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_kiku_iad1tya_KikuNative_google(mut env: JNIEnv, _: JClass, token: JString, error: JString) {
    let text = |env: &mut JNIEnv, s: &JString| if s.is_null() { None } else { env.get_string(s).ok().map(String::from) };
    let r = match (text(&mut env, &token), text(&mut env, &error)) {
        (Some(t), _) if !t.is_empty() => Ok(t),
        (_, e) => Err(e.unwrap_or_else(|| "cancelled".into())),
    };
    *GOOGLE.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
}

static ONLINE: AtomicBool = AtomicBool::new(false);

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_kiku_iad1tya_KikuNative_online(_: JNIEnv, _: JClass) { ONLINE.store(true, Ordering::Relaxed) }

pub fn take_online() -> bool { ONLINE.swap(false, Ordering::Relaxed) }
