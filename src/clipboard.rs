#[derive(Clone, Default)]
pub struct FakeClipboard {
    pub html: Option<String>,
    pub text: String,
    pub images: Vec<gpui::Image>,
}

pub static FAKE_CLIPBOARD: std::sync::Mutex<Option<FakeClipboard>> = std::sync::Mutex::new(None);

#[cfg(target_os = "macos")]
pub fn clipboard_html(_item: Option<&gpui::ClipboardItem>) -> Option<String> {
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};
    unsafe {
        let pb: *mut Object = msg_send![class!(NSPasteboard), generalPasteboard];
        ["public.html", "Apple HTML pasteboard type"].into_iter().find_map(|t| {
            let ty: *mut Object = msg_send![class!(NSString), alloc];
            let ty: *mut Object = msg_send![ty,
                initWithBytes: t.as_ptr()
                length: t.len()
                encoding: 4usize];
            let s: *mut Object = msg_send![pb, stringForType: ty];
            let _: () = msg_send![ty, release];
            if s.is_null() {
                return None;
            }
            let p: *const std::os::raw::c_char = msg_send![s, UTF8String];
            (!p.is_null()).then(|| std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()).filter(|h| !h.trim().is_empty())
        })
    }
}

#[cfg(not(target_os = "macos"))]
pub fn clipboard_html(item: Option<&gpui::ClipboardItem>) -> Option<String> {
    let html = item?.entries().iter().find_map(|e| match e {
        gpui::ClipboardEntry::String(s) => s.html.as_deref(),
        _ => None,
    })?;
    Some(fdl_core::clip_html::cf_html_page(html)).filter(|h| !h.trim().is_empty())
}

pub fn copied(text: String, xml: String, blocks: &[fdl_core::model::Block]) -> gpui::ClipboardItem {
    use fdl_core::clip_html::{blocks_to_html, cf_html, html_page};
    let dir = crate::store::Store::active_dir();
    let s = gpui::ClipboardString::new(text).with_json_metadata(xml);
    if let Some((bytes, mime)) = fdl_core::clip_html::picture_only(blocks, &dir) {
        let format = match mime { "image/png" => gpui::ImageFormat::Png, "image/jpeg" => gpui::ImageFormat::Jpeg, "image/gif" => gpui::ImageFormat::Gif, "image/webp" => gpui::ImageFormat::Webp, _ => gpui::ImageFormat::Bmp };
        let entries = vec![gpui::ClipboardEntry::String(s), gpui::ClipboardEntry::Image(gpui::Image::from_bytes(format, bytes))];
        return gpui::ClipboardItem { entries };
    }
    let html = blocks_to_html(blocks, &dir);
    let html = if cfg!(target_os = "windows") { cf_html(&html) } else { html_page(&html) };
    let entries = vec![gpui::ClipboardEntry::String(s.with_html(html))];
    gpui::ClipboardItem { entries }
}
