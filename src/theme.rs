use gpui::{Hsla, Rgba, WindowBackgroundAppearance, rgb};
use std::sync::atomic::{AtomicBool, Ordering};

pub fn glass() -> bool {
    #[cfg(target_os = "windows")] {
        static GLASS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *GLASS.get_or_init(|| windows_build().is_some_and(|b| b >= 22621))
    }
    #[cfg(any(target_os = "linux", target_family = "wasm"))] { false }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_family = "wasm")))] { true }
}

#[cfg(target_os = "windows")]
fn windows_build() -> Option<u32> {
    let key = windows_registry::LOCAL_MACHINE.open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion").ok()?;
    key.get_string("CurrentBuildNumber").ok()?.trim().parse().ok()
}

pub fn window_background() -> WindowBackgroundAppearance {
    if glass() { WindowBackgroundAppearance::Blurred } else { WindowBackgroundAppearance::Opaque }
}

static DARK: AtomicBool = AtomicBool::new(false);
thread_local! {

    static FORCE_LIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };

    static SCHEME: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    static ADAPTED: std::cell::RefCell<std::collections::HashMap<[u32; 4], Hsla>> = std::cell::RefCell::new(std::collections::HashMap::new());
    static MARKED: std::cell::RefCell<std::collections::HashMap<[u32; 4], Hsla>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

pub fn dark() -> bool { !FORCE_LIGHT.with(|f| f.get()) && SCHEME.with(|s| s.get()).unwrap_or_else(|| DARK.load(Ordering::Relaxed)) }

static FULLSCREEN: AtomicBool = AtomicBool::new(false);
pub fn fullscreen() -> bool { FULLSCREEN.load(Ordering::Relaxed) }

pub fn set_fullscreen(on: bool) -> bool { FULLSCREEN.swap(on, Ordering::Relaxed) != on }

pub fn set_dark(on: bool) -> bool { DARK.swap(on, Ordering::Relaxed) != on }

pub fn with_dark<R>(on: bool, f: impl FnOnce() -> R) -> R {
    let was = SCHEME.with(|s| s.replace(Some(on)));
    let r = f();
    SCHEME.with(|s| s.set(was));
    r
}

pub fn light<R>(f: impl FnOnce() -> R) -> R {
    let was = FORCE_LIGHT.with(|l| l.replace(true));
    let r = f();
    FORCE_LIGHT.with(|l| l.set(was));
    r
}

pub fn adapt(c: Hsla) -> Hsla {
    if !dark() { return c }
    let key = [c.h.to_bits(), c.s.to_bits(), c.l.to_bits(), c.a.to_bits()];
    if let Some(d) = ADAPTED.with(|m| m.borrow().get(&key).copied()) { return d }
    let d = to_dark(c);
    ADAPTED.with(|m| m.borrow_mut().insert(key, d));
    d
}

fn to_dark(c: Hsla) -> Hsla {
    let Rgba { r, g, b, a } = Rgba::from(c);
    let [ll, oa, ob] = oklab(r, g, b);
    let chroma = (oa * oa + ob * ob).sqrt();
    let mirror = (1.137 - 0.907 * ll).clamp(0., 1.);
    let t = ((chroma - 0.04) / 0.10).clamp(0., 1.);
    let t = t * t * (3. - 2. * t);
    let l2 = mirror + (ll.clamp(0.62, 0.86) - mirror) * t;
    srgb(l2, oa, ob, a)
}

fn luminance(c: Hsla) -> f32 {
    let Rgba { r, g, b, .. } = Rgba::from(c);
    let ch = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b)
}

pub fn lift(c: Hsla, min: f32) -> Hsla {
    if !dark() { return c }
    let pc = Rgba::from(adapt(gpui::white()));
    let page = luminance(pc.into());

    let Rgba { r, g, b, a } = Rgba::from(c);
    let over = |v: f32, p: f32| p + (v - p) * a;
    let c: Hsla = Rgba { r: over(r, pc.r), g: over(g, pc.g), b: over(b, pc.b), a: 1. }.into();
    let reads = |x: Hsla, m: f32| (luminance(x) + 0.05) / (page + 0.05) >= m;
    if reads(c, min) { return c }

    let min = min * 1.15;
    let reads = |x: Hsla| reads(x, min);
    let Rgba { r, g, b, a } = Rgba::from(c);
    let [l, oa, ob] = oklab(r, g, b);
    let mut up = l;
    while up < 0.98 {
        up = (up + 0.01).min(0.98);
        let x = srgb(up, oa, ob, a);
        if reads(x) { return x }
    }
    srgb(0.98, oa, ob, a)
}

fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

pub fn lift_on(fg: Hsla, bg: Hsla, min: f32) -> Hsla {
    if contrast(fg, bg) >= min { return fg }
    let Rgba { r, g, b, a } = Rgba::from(fg);
    let [l, oa, ob] = oklab(r, g, b);
    let mut up = l;
    while up < 0.98 {
        up = (up + 0.01).min(0.98);
        let x = srgb(up, oa, ob, a);
        if contrast(x, bg) >= min * 1.15 { return x }
    }
    srgb(0.98, oa, ob, a)
}

pub fn under_white(fill: Hsla, min: f32) -> Hsla {
    let w: Hsla = gpui::white();
    if contrast(fill, w) >= min { return fill }
    let Rgba { r, g, b, a } = Rgba::from(fill);
    let [l, oa, ob] = oklab(r, g, b);
    let mut down = l;
    while down > 0.2 {
        down -= 0.01;
        let x = srgb(down, oa, ob, a);
        if contrast(x, w) >= min * 1.1 { return x }
    }
    srgb(0.2, oa, ob, a)
}

pub fn mark(c: Hsla) -> Hsla {
    if !dark() { return c }
    let key = [c.h.to_bits(), c.s.to_bits(), c.l.to_bits(), c.a.to_bits()];
    if let Some(d) = MARKED.with(|m| m.borrow().get(&key).copied()) { return d }
    let Rgba { r, g, b, a } = Rgba::from(c);
    let Rgba { r: pr, g: pg, b: pb, .. } = Rgba::from(adapt(gpui::white()));
    let ink = Theme::text();
    let at = |k: f32| -> Hsla { let m = |v: f32, p: f32| p + (v - p) * k; Rgba { r: m(r, pr), g: m(g, pg), b: m(b, pb), a: 1. }.into() };

    let mut most = 0.8;
    while most > 0.1 && contrast(ink, at(most)) < 4.5 * 1.1 { most -= 0.02; }
    let strong = a > 0.5;
    let k = if strong { most } else { (most * 0.5).max(0.12) };
    let d = at(k);
    MARKED.with(|m| m.borrow_mut().insert(key, d));
    d
}

pub fn on_mark(c: Hsla) -> Hsla {
    if !dark() { return c }
    lift(c, 4.5)
}

#[allow(clippy::excessive_precision)]
fn oklab(r: f32, g: f32, b: f32) -> [f32; 3] {
    let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let (r, g, b) = (lin(r), lin(g), lin(b));
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s, 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s]
}

#[allow(clippy::excessive_precision)]
fn lrgb(l: f32, oa: f32, ob: f32) -> [f32; 3] {
    let l_ = l + 0.3963377774 * oa + 0.2158037573 * ob;
    let m_ = l - 0.1055613458 * oa - 0.0638541728 * ob;
    let s_ = l - 0.0894841775 * oa - 1.2914855480 * ob;
    let (l_, m_, s_) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    [4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_, -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_, -0.0041960863 * l_ - 0.7034186147 * m_ + 1.7076147010 * s_]
}
fn srgb(l: f32, oa: f32, ob: f32, a: f32) -> Hsla {
    let [r, g, b] = lrgb(l, oa, ob);
    let enc = |v: f32| { let v = v.clamp(0., 1.); if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1. / 2.4) - 0.055 } };
    Rgba { r: enc(r), g: enc(g), b: enc(b), a }.into()
}

pub fn c(hex: u32) -> Hsla {
    adapt(rgb(hex).into())
}

pub fn raised(light: Hsla) -> Hsla { if dark() { rgbaf(0x2c, 0x2c, 0x2e, 1.) } else { light } }

pub fn rgbaf(r: u8, g: u8, b: u8, a: f32) -> Hsla {
    Rgba { r: r as f32 / 255., g: g as f32 / 255., b: b as f32 / 255., a }.into()
}

pub fn ta(r: u8, g: u8, b: u8, a: f32) -> Hsla {
    adapt(rgbaf(r, g, b, a))
}

pub fn ca(hex: u32, a: f32) -> Hsla {
    ta((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, a)
}

pub fn mix(a: u32, b: u32, t: f32) -> Hsla {
    let ch = |s: u32| -> (f32, f32) { (((a >> s) & 0xff) as f32, ((b >> s) & 0xff) as f32) };
    let m = |(x, y): (f32, f32)| (x + (y - x) * t).round() as u8;
    ta(m(ch(16)), m(ch(8)), m(ch(0)), 1.)
}

#[allow(dead_code)]
pub mod craft {
    pub const N00: u32 = 0xffffff;

    pub const N50: u32 = 0xfbfbfb;

    pub const N100: u32 = 0xf7f7f7;

    pub const N200: u32 = 0xf1f2f3;

    pub const N300: u32 = 0xeaebeb;

    pub const N350: u32 = 0xdedfe0;
    pub const N400: u32 = 0xc9cacb;

    pub const N500: u32 = 0x9c9fa0;

    pub const N600: u32 = 0x737477;
    pub const N650: u32 = 0x5d6064;

    pub const N700: u32 = 0x3f4143;

    pub const N800: u32 = 0x303335;

    pub const N900: u32 = 0x1f2225;
    pub const N950: u32 = 0x141517;
    pub const N1000: u32 = 0x000000;
    pub const B50: u32 = 0xf0f5fe;
    pub const B100: u32 = 0xe3edfd;
    pub const B200: u32 = 0xc6dafc;
    pub const B300: u32 = 0x9cc0fa;
    pub const B350: u32 = 0x80aef9;
    pub const B400: u32 = 0x5d99f8;

    pub const B500: u32 = 0x3a85f7;
    pub const B600: u32 = 0x2f74e0;
    pub const B700: u32 = 0x2660c0;
    pub const B800: u32 = 0x1d4b96;
    pub const B900: u32 = 0x14356a;
    pub const R50: u32 = 0xfef2f2;
    pub const R100: u32 = 0xffe2e2;
    pub const R200: u32 = 0xffc9c9;
    pub const R300: u32 = 0xffa2a2;
    pub const R350: u32 = 0xff6467;
    pub const R400: u32 = 0xfb2c36;
    pub const R500: u32 = 0xe7000b;
    pub const R600: u32 = 0xc10007;
    pub const R700: u32 = 0x9f0712;
    pub const R800: u32 = 0x82181a;
    pub const R900: u32 = 0x460809;
    pub const O50: u32 = 0xfff7ed;
    pub const O100: u32 = 0xffedd4;
    pub const O200: u32 = 0xffd6a8;
    pub const O300: u32 = 0xffb86a;
    pub const O350: u32 = 0xff8904;
    pub const O400: u32 = 0xff6900;
    pub const O500: u32 = 0xf54900;
    pub const O600: u32 = 0xca3500;
    pub const O700: u32 = 0x9f2d00;
    pub const O800: u32 = 0x7e2a0c;
    pub const O900: u32 = 0x441306;

    pub mod old {
        pub const B50: u32 = 0xf0f5fe;
        pub const B100: u32 = 0xe3edfd;
        pub const B200: u32 = 0xc6dafc;
        pub const B300: u32 = 0x9cc0fa;
        pub const B400: u32 = 0x5d99f8;
        pub const B500: u32 = 0x3a85f7;
        pub const B600: u32 = 0x2f74e0;
        pub const B700: u32 = 0x2660c0;
        pub const G500: u32 = 0x00c950;
        pub const O500: u32 = 0xfe9a00;
    }

    pub const WINDOW: u32 = 0xeff0f1;

    pub const CHROME: u32 = 0xe6e7e8;
}

#[cfg(not(target_family = "wasm"))]
pub const SYSTEM_FONT: &str = ".SystemUIFont";

#[cfg(target_family = "wasm")]
pub const SYSTEM_FONT: &str = "Inter";
pub const NUMERAL_FONT: &str = if cfg!(any(target_vendor = "apple", target_os = "windows")) { "Helvetica Neue" } else { SYSTEM_FONT };

#[cfg(target_vendor = "apple")]
pub const MONO_FONT: &str = ".AppleSystemUIFontMonospaced";
#[cfg(target_os = "windows")]
pub const MONO_FONT: &str = "Consolas";
#[cfg(not(any(target_vendor = "apple", target_os = "windows", target_family = "wasm")))]
pub const MONO_FONT: &str = "Noto Sans Mono";
#[cfg(target_family = "wasm")]
pub const MONO_FONT: &str = "JetBrains Mono";

pub struct Theme;

impl Theme {
    pub fn text() -> Hsla { c(craft::N900) }

    pub fn text_caption() -> Hsla { if dark() { crate::design::color::muted_foreground() } else { c(craft::N600) } }
    pub fn text_placeholder() -> Hsla { c(craft::N500) }

    pub fn block_placeholder() -> Hsla { ca(craft::N900, 0.25) }

    pub fn text_disabled() -> Hsla { ca(craft::N900, if dark() { 0.4 } else { 0.3 }) }

    pub fn text_code() -> Hsla { c(craft::N800) }

    pub fn link() -> Hsla { lift(mix(0x0087ff, craft::N900, 0.5), 4.5) }

    pub fn link_hover() -> Hsla { lift(mix(0x0087ff, craft::N900, 0.65), 4.5) }
    pub fn primary() -> Hsla { c(craft::B500) }
    pub fn primary_500() -> Hsla { c(craft::B500) }
    pub fn primary_fill_1() -> Hsla { c(craft::B50) }

    pub fn bg_body() -> Hsla { c(craft::N00) }

    pub fn bg_overlay() -> Hsla { c(craft::N100) }
    pub fn line_divider() -> Hsla { ca(craft::N1000, 0.06) }
    pub fn line_border() -> Hsla { ca(craft::N1000, 0.08) }

    pub fn line_sheet() -> Hsla { ca(craft::N1000, 0.14) }
    pub fn ring_sheet() -> Hsla { ca(craft::N1000, 0.07) }
    pub fn fill_hover() -> Hsla { ca(craft::N1000, 0.045) }
    pub fn fill_hover_strong() -> Hsla { ca(craft::N1000, 0.06) }
    pub fn fill_pressed() -> Hsla { ca(craft::N1000, 0.09) }
    pub fn fill_turninto_active() -> Hsla { c(craft::B100) }

    pub fn selection() -> Hsla { ca(craft::B500, 0.24) }

    pub fn block_hover() -> Hsla { ca(craft::B500, 0.08) }

    pub fn block_selected() -> Hsla { ca(craft::B500, 0.14) }
    pub fn handle_active() -> Hsla { ca(craft::N1000, 0.06) }
    pub fn size_cell() -> Hsla { c(craft::N100) }
    pub fn size_cell_border() -> Hsla { c(craft::N300) }
    pub fn size_cell_active() -> Hsla { c(craft::B300) }
    pub fn size_cell_disabled() -> Hsla { c(craft::B100) }

    pub fn swatch_border() -> Hsla { ca(craft::N1000, 0.08) }

    pub fn block_bg_area() -> Hsla { ca(craft::N1000, 0.03) }

    pub fn todo_done() -> Hsla { ca(craft::N900, 0.5) }
    pub fn shadow() -> Hsla { ca(craft::N1000, 0.08) }

    pub fn code_hover_ring() -> Hsla { ca(craft::B500, 0.35) }

    pub fn quote_bar() -> Hsla { ca(craft::N900, 0.82) }

    pub fn caret() -> Hsla { c(craft::B500) }
    pub fn pinned() -> Hsla { c(craft::B500) }

    pub fn table_header() -> Hsla { c(0xf8f8f8) }

    pub fn table_line() -> Hsla { ca(craft::N1000, 0.09) }
    pub fn table_bar_hover() -> Hsla { c(craft::N350) }
    pub fn table_bar_selected() -> Hsla { c(craft::B200) }
    pub fn danger_bar() -> Hsla { c(craft::R350) }
    pub fn danger_cell() -> Hsla { c(craft::R50) }
    pub fn danger() -> Hsla { c(craft::R500) }

    pub fn spelling() -> Hsla { c(craft::R400) }

    pub fn grammar() -> Hsla { c(craft::old::G500) }

    pub fn window() -> Hsla {

        if crate::settings::prefs().opaque_window || fullscreen() { return ca(craft::WINDOW, 1.) }

        if crate::native_header::supported() { ca(craft::WINDOW, if dark() { 0.82 } else { 0. }) } else if crate::theme::glass() { ca(craft::WINDOW, 0.84) } else { ca(craft::WINDOW, 1.) }
    }

    pub fn sidebar_text() -> Hsla { if dark() { crate::design::color::foreground() } else { ca(craft::N900, 0.85) } }

    pub fn sidebar_text_on() -> Hsla { if dark() { crate::design::color::foreground() } else { Theme::text() } }
    pub fn sidebar_hover() -> Hsla { ca(craft::N1000, 0.045) }

    pub fn sidebar_selected() -> Hsla { ca(craft::N1000, 0.072) }

    pub fn sidebar_drop() -> Hsla { ca(craft::N1000, 0.05) }
    pub fn sidebar_drop_slot() -> Hsla { ca(craft::N1000, 0.08) }

    pub fn sidebar_field_edge() -> Hsla { ca(craft::B500, 0.6) }
    pub fn sidebar_field_ring() -> Hsla { ca(craft::B500, 0.16) }
    pub fn sidebar_landed() -> Hsla { ca(craft::N1000, 0.07) }

    pub fn sidebar_chevron() -> Hsla { if dark() { crate::design::color::foreground() } else { Theme::text_caption() } }

    pub fn sidebar_section() -> Hsla { if dark() { crate::design::color::foreground() } else { c(0x333739) } }

    pub fn icon() -> Hsla { if dark() { crate::design::color::foreground() } else { rgb(0x191919).into() } }

    pub fn icon_muted() -> Hsla { if dark() { crate::design::color::muted_foreground() } else { rgb(0x191919).into() } }

    pub fn button_border() -> Hsla { ca(craft::N1000, 0.075) }

    pub fn code_chip() -> Hsla { c(0xf8f8f8) }

    pub fn comment_bg() -> Hsla { ca(craft::B500, if dark() { 0.16 } else { 0.12 }) }
    pub fn comment_bg_active() -> Hsla { ca(craft::B500, if dark() { 0.26 } else { 0.2 }) }
    pub fn comment_line() -> Hsla { ca(craft::B500, if dark() { 0.8 } else { 0.9 }) }
    pub fn code_chip_border() -> Hsla { c(0xe2e3e3) }

    pub fn code_bg() -> Hsla { c(0xfbfbfb) }
    pub fn code_gutter() -> Hsla { c(0xf8f8f8) }
    pub fn code_gutter_line() -> Hsla { c(0xe8e8e8) }
    pub fn code_border() -> Hsla { c(0xeaebeb) }
    pub fn code_line_number() -> Hsla { c(0xc2c2c3) }

    #[allow(dead_code)]
    pub fn caption() -> Hsla { c(0x7e8287) }

    pub fn menu_highlight() -> Hsla { c(craft::B500) }

    pub fn popover_bg() -> Hsla { c(0xfafafa) }

    pub fn separator_dots() -> Hsla { ca(craft::N900, 0.5) }

    pub fn todo_box() -> Hsla { ca(craft::N1000, 0.22) }

    pub fn code_text() -> Hsla { c(0x4c4d50) }
}

pub fn ui_font() -> f32 {

    if crate::design::touch() { return crate::phone::text(17.) }
    match crate::settings::prefs().ui_font.as_str() { "small" => 12., "large" => 15., _ => 13. }
}

pub fn ui_font_small() -> f32 { ui_font() - 1. }

static UI_FAMILY: std::sync::RwLock<Option<&'static str>> = std::sync::RwLock::new(None);

pub fn set_ui_family(family: &str) { crate::fonts::store(&UI_FAMILY, family) }

pub fn ui_family() -> &'static str { UI_FAMILY.read().unwrap().unwrap_or(SYSTEM_FONT) }

pub const DOC_UI_FONT: &str = SYSTEM_FONT;

#[allow(unused_imports)]
pub use crate::palette::{HUES, FONT_COLORS, BG_COLORS, CALLOUT_BG_COLORS, CELL_BG_COLORS, bg_canon};

mod hue {

    pub const fn of(h: &str) -> Option<(u32, u32, u32, u32, u32, u32)> {
        Some(match h.as_bytes() {

            b"gray" => (0x868b90, 0xb8c0c5, 0xf5f5f5, 0xebebeb, 0xe0e0e0, 0x9ea4aa),
            b"red" => (0xcb0424, 0xff9898, 0xfef2f2, 0xffe2e2, 0xffc9c9, 0xef052a),
            b"orange" => (0xd97c00, 0xffb86a, 0xfff7ed, 0xffedd4, 0xffd6a8, 0xff9200),
            b"yellow" => (0xd4a100, 0xfff100, 0xfefce8, 0xfef9c2, 0xfff085, 0xf9bd00),
            b"green" => (0x008658, 0x39ff91, 0xecfdf5, 0xd0fae5, 0xa4f4cf, 0x009e68),
            b"blue" => (0x003fa1, 0x72c2ff, 0xeff6ff, 0xdbeafe, 0xbedbff, 0x004abd),
            b"purple" => (0x4a00d9, 0xc49bff, 0xf5f3ff, 0xede9fe, 0xddd6ff, 0x5700ff),
            _ => return None,
        })
    }
}

fn split(name: &str) -> Option<(&str, bool)> {
    if let Some(h) = name.strip_prefix("light-") {
        return Some((h, false));
    }
    if let Some(h) = name.strip_prefix("medium-") {
        return Some((h, true));
    }
    hue::of(name).map(|_| (name, true))
}

pub fn text_color(name: &str) -> Option<Hsla> {
    hue::of(name).map(|h| lift(c(h.0), 4.5))
}

pub fn bg_color(name: &str) -> Option<Hsla> {
    let (h, strong) = split(name)?;
    let m = hue::of(h)?;
    let (r, g, b) = ((m.1 >> 16) as u8, (m.1 >> 8) as u8, m.1 as u8);
    Some(mark(rgbaf(r, g, b, if strong { 0.65 } else { 0.35 })))
}

pub fn block_bg(name: &str) -> Option<Hsla> {
    let (h, strong) = split(name)?;
    let m = hue::of(h)?;
    Some(if strong { mix(m.5, craft::N00, 0.85) } else { mix(m.5, craft::N00, 0.925) })
}

pub fn bg_swatch(name: &str) -> Option<Hsla> {
    let (h, strong) = split(name)?;
    let m = hue::of(h)?;
    Some(if strong { c(m.4) } else { c(m.3) })
}

pub fn callout_bg(name: &str) -> Option<Hsla> {
    block_bg(name)
}

pub fn callout_border(name: &str) -> Option<Hsla> {
    let h = name.strip_prefix("light-").or_else(|| name.strip_prefix("medium-")).unwrap_or(name);
    let h = if h == "neutral" { "gray" } else { h };
    hue::of(h).map(|m| c(m.4))
}

pub fn callout_border_swatch(name: &str) -> Option<Hsla> {
    hue::of(name).map(|m| c(m.5))
}

pub fn compact(width: f32) -> bool { cfg!(mobile) && width < 600. }
pub const SIDEBAR_WIDTH: f32 = 280.0;
pub const SIDEBAR_MIN: f32 = 240.0;
pub const SIDEBAR_MAX: f32 = 800.0;

pub const SIDEBAR_MIN_CONTENT: f32 = 540.0;

pub fn traffic_lights() -> bool { cfg!(target_os = "macos") || (cfg!(target_family = "wasm") && !crate::cloud::web_client()) }
pub fn traffic_lights_w() -> f32 { if traffic_lights() { 92.0 } else { 12.0 } }

pub struct BlockMetrics {
    pub size: f32,
    pub line_height: f32,
    pub mt: f32,
    pub mb: f32,
}

pub fn heading_metrics(level: u8) -> BlockMetrics {

    let (size, lh, mt, mb) = match level {
        1 => (21.0, 27.0, 48.0, 16.0),
        2 => (19.0, 25.0, 36.0, 16.0),
        3 => (18.0, 24.0, 28.0, 12.0),
        4 => (16.0, 25.0, 16.0, 16.0),
        _ => (15.0, 22.0, 13.0, 13.0),
    };
    BlockMetrics { size, line_height: lh, mt, mb }
}

pub const BODY_SIZE: f32 = 15.0;
pub const BLOCK_GAP: f32 = 13.0;

pub fn heading_weight(level: u8) -> gpui::FontWeight {
    if level <= 2 { gpui::FontWeight::BOLD } else { gpui::FontWeight::SEMIBOLD }
}

pub const TITLE: BlockMetrics = BlockMetrics { size: 34.0, line_height: 55.25, mt: 0.0, mb: 0.0 };

#[cfg(all(test, target_os = "linux"))]
mod linux_tests {

    #[test]
    fn system_font_is_fontconfigs_sans() {
        use gpui::PlatformTextSystem;
        let family = gpui_linux::system_ui_font_family();
        let ts = gpui_wgpu::CosmicTextSystem::new(&family);

        let face = |name: &str| {
            let id = ts.font_id(&gpui::font(name.to_string())).unwrap_or_else(|e| panic!("{name} ({family}): {e}"));
            (format!("{:?}", ts.font_metrics(id)), "Kiku 中".chars().map(|c| ts.glyph_for_char(id, c)).collect::<Vec<_>>())
        };
        assert_eq!(face(super::SYSTEM_FONT), face(&family), "{family}");
    }
}

#[cfg(test)]
mod mark_tests {
    use super::*;

    #[test]
    fn dark_highlights_read_and_stay_apart() {
        with_dark(true, || {
            let (ink, page) = (Theme::text(), adapt(gpui::white()));
            for h in ["gray", "red", "orange", "yellow", "green", "blue", "purple"] {
                let (l, s) = (bg_color(&format!("light-{h}")).unwrap(), bg_color(h).unwrap());
                assert!(contrast(ink, l) >= 4.5 && contrast(ink, s) >= 4.5, "{h}: ink {:.2} / {:.2}", contrast(ink, l), contrast(ink, s));
                assert!(contrast(s, page) >= 1.25, "{h}: strong {:.2} off the page", contrast(s, page));
                assert!(luminance(s) > luminance(l) + 0.005, "{h}: rows apart");
            }
        });
    }
}
