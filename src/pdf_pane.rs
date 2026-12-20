//! Built-in PDF Side-by-Side Pane with `#page=N` deep-link citations.

use crate::app::Workspace;
use crate::shell::View;
use crate::design::{Button, ButtonSize, color};
use crate::l10n::tr;
use crate::theme::Theme;
use crate::ui::icon;
use gpui::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone)]
pub struct PdfPaneState {
    pub path: PathBuf,
    pub title: String,
    pub page: usize,
    pub page_count: usize,
    pub zoom: f32,
    pub cached: Option<(usize, Arc<RenderImage>)>,
}

/// Parse `#page=4` or `page=4` or `4` into a 1-indexed page number (minimum 1).
pub fn parse_pdf_page(anchor: &str) -> usize {
    let a = anchor.trim().trim_start_matches('#');
    let raw = a
        .strip_prefix("page=")
        .or_else(|| a.strip_prefix("PAGE="))
        .unwrap_or(a);
    raw.split('&')
        .next()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .unwrap_or(1)
        .max(1)
}

#[cfg(target_os = "macos")]
mod mac_pdf {
    use super::*;
    use std::ffi::c_void;
    use std::os::unix::ffi::OsStrExt;

    type CFURLRef = *const c_void;
    type CGPDFDocumentRef = *const c_void;
    type CGPDFPageRef = *mut c_void;
    type CGColorSpaceRef = *const c_void;
    type CGContextRef = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    const K_CG_PDF_MEDIA_BOX: i32 = 0;
    const K_CG_IMAGE_ALPHA_PREMULTIPLIED_FIRST: u32 = 2;
    const K_CG_BITMAP_BYTE_ORDER_32_LITTLE: u32 = 2 << 12;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(
            allocator: *const c_void,
            buffer: *const u8,
            buf_len: isize,
            is_directory: u8,
        ) -> CFURLRef;
        fn CFRelease(cf: *const c_void);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGPDFDocumentCreateWithURL(url: CFURLRef) -> CGPDFDocumentRef;
        fn CGPDFDocumentRelease(document: CGPDFDocumentRef);
        fn CGPDFDocumentGetNumberOfPages(document: CGPDFDocumentRef) -> usize;
        fn CGPDFDocumentGetPage(document: CGPDFDocumentRef, page_number: usize) -> CGPDFPageRef;
        fn CGPDFPageGetBoxRect(page: CGPDFPageRef, box_type: i32) -> CGRect;
        fn CGColorSpaceCreateDeviceRGB() -> CGColorSpaceRef;
        fn CGColorSpaceRelease(space: CGColorSpaceRef);
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: CGColorSpaceRef,
            bitmap_info: u32,
        ) -> CGContextRef;
        fn CGContextRelease(c: CGContextRef);
        fn CGContextSetRGBFillColor(c: CGContextRef, r: f64, g: f64, b: f64, a: f64);
        fn CGContextFillRect(c: CGContextRef, rect: CGRect);
        fn CGContextScaleCTM(c: CGContextRef, sx: f64, sy: f64);
        fn CGContextTranslateCTM(c: CGContextRef, tx: f64, ty: f64);
        fn CGContextDrawPDFPage(c: CGContextRef, page: CGPDFPageRef);
    }

    pub fn page_count(path: &Path) -> usize {
        unsafe {
            let bytes = path.as_os_str().as_bytes();
            let url = CFURLCreateFromFileSystemRepresentation(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize, 0);
            if url.is_null() {
                return 1;
            }
            let doc = CGPDFDocumentCreateWithURL(url);
            CFRelease(url);
            if doc.is_null() {
                return 1;
            }
            let n = CGPDFDocumentGetNumberOfPages(doc).max(1);
            CGPDFDocumentRelease(doc);
            n
        }
    }

    pub fn render_page(path: &Path, page_num: usize) -> Option<(usize, Arc<RenderImage>)> {
        unsafe {
            let bytes = path.as_os_str().as_bytes();
            let url = CFURLCreateFromFileSystemRepresentation(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize, 0);
            if url.is_null() {
                return None;
            }
            let doc = CGPDFDocumentCreateWithURL(url);
            CFRelease(url);
            if doc.is_null() {
                return None;
            }
            let total = CGPDFDocumentGetNumberOfPages(doc).max(1);
            let clamped = page_num.clamp(1, total);
            let page = CGPDFDocumentGetPage(doc, clamped);
            if page.is_null() {
                CGPDFDocumentRelease(doc);
                return None;
            }
            let rect = CGPDFPageGetBoxRect(page, K_CG_PDF_MEDIA_BOX);
            let scale = 2.0f64;
            let w = ((rect.size.width.abs() * scale).round() as usize).clamp(1, 3200);
            let h = ((rect.size.height.abs() * scale).round() as usize).clamp(1, 4400);
            let mut buf = vec![0u8; w * h * 4];
            let cs = CGColorSpaceCreateDeviceRGB();
            let ctx = CGBitmapContextCreate(
                buf.as_mut_ptr() as *mut c_void,
                w,
                h,
                8,
                w * 4,
                cs,
                K_CG_IMAGE_ALPHA_PREMULTIPLIED_FIRST | K_CG_BITMAP_BYTE_ORDER_32_LITTLE,
            );
            CGColorSpaceRelease(cs);
            if ctx.is_null() {
                CGPDFDocumentRelease(doc);
                return None;
            }
            CGContextSetRGBFillColor(ctx, 1.0, 1.0, 1.0, 1.0);
            CGContextFillRect(
                ctx,
                CGRect {
                    origin: CGPoint { x: 0.0, y: 0.0 },
                    size: CGSize {
                        width: w as f64,
                        height: h as f64,
                    },
                },
            );
            CGContextScaleCTM(ctx, scale, scale);
            CGContextTranslateCTM(ctx, -rect.origin.x, -rect.origin.y);
            CGContextDrawPDFPage(ctx, page);
            CGContextRelease(ctx);
            CGPDFDocumentRelease(doc);

            let img_buf = image::RgbaImage::from_raw(w as u32, h as u32, buf)?;
            Some((total, Arc::new(RenderImage::new(vec![image::Frame::new(img_buf)]))))
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod mac_pdf {
    use super::*;
    pub fn page_count(_path: &Path) -> usize { 1 }
    pub fn render_page(_path: &Path, _page_num: usize) -> Option<(usize, Arc<RenderImage>)> { None }
}

impl PdfPaneState {
    pub fn open(path: PathBuf, page: usize) -> Self {
        let title = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "PDF".into());
        let page_count = mac_pdf::page_count(&path);
        let page = page.clamp(1, page_count);
        let cached = mac_pdf::render_page(&path, page).map(|(_, img)| (page, img));
        Self {
            path,
            title,
            page,
            page_count,
            zoom: 1.0,
            cached,
        }
    }

    pub fn goto(&mut self, page: usize) {
        let target = page.clamp(1, self.page_count.max(1));
        self.page = target;
        if self.cached.as_ref().is_some_and(|(p, _)| *p == target) {
            return;
        }
        self.cached = mac_pdf::render_page(&self.path, target).map(|(total, img)| {
            self.page_count = total;
            (target, img)
        });
    }
}

impl Workspace {
    /// Opens a `.pdf` file at `page` in a side-by-side right split pane (or reuses an existing split pane).
    pub(crate) fn open_pdf_side_by_side(&mut self, path: PathBuf, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.view != View::Pdf {
            if self.tabs.panes.len() == 1 {
                self.split_pane(self.tabs.focus, crate::tabs::Zone::Right, None, window, cx);
            } else if let Some(tab_id) = self
                .tabs
                .panes
                .iter()
                .find(|p| p.id != self.tabs.focus)
                .and_then(|p| p.tabs.get(p.active).map(|t| t.id))
            {
                self.activate_tab(tab_id, window, cx);
            }
        }
        self.pdf_view = Some(PdfPaneState::open(path, page));
        self.view = View::Pdf;
        cx.notify();
    }

    pub(crate) fn render_pdf(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(pdf) = &self.pdf_view else {
            return div().flex_1().bg(Theme::bg_body()).into_any_element();
        };
        let title = pdf.title.clone();
        let page = pdf.page;
        let total = pdf.page_count;
        let zoom = pdf.zoom;
        let path_open = pdf.path.clone();
        let img = pdf.cached.as_ref().map(|(_, i)| i.clone());

        let toolbar = div()
            .h(px(crate::design::HEADER_H))
            .px(px(14.))
            .border_b_1()
            .border_color(color::border())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_w_0()
                    .child(icon("file-text", 15., color::primary()))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).truncate().child(title)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        Button::outline("pdf-prev")
                            .sized(ButtonSize::Xs)
                            .label("‹")
                            .disabled(page <= 1)
                            .on_click(cx.listener(|w, _, _, cx| {
                                if let Some(p) = &mut w.pdf_view {
                                    let target = p.page.saturating_sub(1);
                                    p.goto(target);
                                }
                                cx.notify();
                            })),
                    )
                    .child(div().text_size(px(12.)).text_color(color::muted_foreground()).child(format!("{page} / {total}")))
                    .child(
                        Button::outline("pdf-next")
                            .sized(ButtonSize::Xs)
                            .label("›")
                            .disabled(page >= total)
                            .on_click(cx.listener(|w, _, _, cx| {
                                if let Some(p) = &mut w.pdf_view {
                                    let target = p.page + 1;
                                    p.goto(target);
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::outline("pdf-zoom-out")
                            .sized(ButtonSize::Xs)
                            .label("-")
                            .on_click(cx.listener(|w, _, _, cx| {
                                if let Some(p) = &mut w.pdf_view {
                                    p.zoom = (p.zoom - 0.15).max(0.5);
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::outline("pdf-zoom-in")
                            .sized(ButtonSize::Xs)
                            .label("+")
                            .on_click(cx.listener(|w, _, _, cx| {
                                if let Some(p) = &mut w.pdf_view {
                                    p.zoom = (p.zoom + 0.15).min(2.2);
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::outline("pdf-external")
                            .sized(ButtonSize::Xs)
                            .label(tr("外部打开", "Open Externally"))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.open_with_system(&path_open);
                            })),
                    ),
            );

        let body = div()
            .id("pdf-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .bg(color::muted())
            .p(px(20.))
            .flex()
            .justify_center()
            .items_start()
            .child(match img {
                Some(image) => div()
                    .w(px(620. * zoom))
                    .rounded(px(6.))
                    .overflow_hidden()
                    .shadow_md()
                    .bg(gpui::white())
                    .child(gpui::img(ImageSource::Render(image)).w_full().object_fit(ObjectFit::Contain))
                    .into_any_element(),
                None => div()
                    .p(px(24.))
                    .text_size(px(13.))
                    .text_color(color::muted_foreground())
                    .child(tr("无法内嵌预览此 PDF，请点击右上角「外部打开」。", "Inline preview unavailable on this platform. Use Open Externally."))
                    .into_any_element(),
            });

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(Theme::bg_body())
            .child(toolbar)
            .child(body)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pdf_page_anchors() {
        assert_eq!(parse_pdf_page("page=4"), 4);
        assert_eq!(parse_pdf_page("#page=12"), 12);
        assert_eq!(parse_pdf_page("7"), 7);
        assert_eq!(parse_pdf_page(""), 1);
    }
}
