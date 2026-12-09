#![allow(dead_code)]

mod base;
pub mod badge;
pub mod button;
pub mod card;
pub mod control;
pub mod dialog;
pub mod field;
pub mod focus;
pub mod menu;
pub mod scroll;
pub mod status;
pub mod toast;
pub mod toolbar;

#[allow(unused_imports)]
pub use base::icon;
#[allow(unused_imports)]
pub use badge::{Badge, Kbd, KbdGroup};
#[allow(unused_imports)]
pub use button::{Button, ButtonSize, ButtonVariant};
#[allow(unused_imports)]
pub use card::{Card, Item, Separator};
#[allow(unused_imports)]
pub use toast::{Toast, ToastTone};
#[allow(unused_imports)]
pub use control::{Checkbox, Radio, Segment, Segmented, Slider, Swatch, Switch};
#[allow(unused_imports)]
pub use dialog::{Dialog, DialogFocus, scrim};
#[allow(unused_imports)]
pub use field::{Field, FieldSize, Label, Textarea};
#[allow(unused_imports)]
pub use scroll::ScrollBar;
#[allow(unused_imports)]
pub use status::{Avatar, Notice, Progress, Spinner, StatusDot};
pub use menu::{Align, MenuItem, MenuLabel, MenuSeparator, Popover, beside, menu_has_focus, beside_in, hang, room, sub_hover, sub_move, submenu_area};
pub use toolbar::{ButtonGroup, ButtonGroupSeparator, Toggle, ToggleSize, Toolbar};

pub const CONTROL_CURSOR: gpui::CursorStyle = gpui::CursorStyle::PointingHand;

pub trait Pointer: gpui::Styled + Sized {
    fn cursor_control(self) -> Self { self.cursor(CONTROL_CURSOR) }
}
impl<T: gpui::Styled> Pointer for T {}

use crate::theme::{dark, rgbaf};
use gpui::{BoxShadow, Hsla, point, px, rgb};

pub mod neutral {
    pub const N0: u32 = 0xffffff;

    pub const N50: u32 = 0xfafafa;

    pub const N100: u32 = 0xf5f5f5;

    pub const N200: u32 = 0xe5e5e5;
    pub const N300: u32 = 0xd4d4d4;

    pub const N400: u32 = 0xa1a1a1;

    pub const N500: u32 = 0x737373;

    pub const N600: u32 = 0x525252;

    pub const N700: u32 = 0x404040;

    pub const N800: u32 = 0x262626;

    pub const N900: u32 = 0x171717;

    pub const N950: u32 = 0x0a0a0a;
}

fn hex(v: u32) -> Hsla { rgb(v).into() }

fn pick(light: u32, dark_v: u32) -> Hsla { hex(if dark() { dark_v } else { light }) }

pub fn alpha(mut h: Hsla, a: f32) -> Hsla { h.a *= a; h }

pub mod color {
    use super::{alpha, hex, neutral::*, pick};
    use crate::theme::dark;
    use gpui::Hsla;

    pub fn foreground() -> Hsla { pick(N950, N50) }

    pub fn background() -> Hsla { crate::theme::Theme::bg_body() }
    pub fn popover() -> Hsla { pick(N0, N800) }
    pub fn card() -> Hsla { popover() }
    pub fn primary() -> Hsla { pick(N900, N200) }
    pub fn primary_foreground() -> Hsla { pick(N50, N900) }
    pub fn secondary() -> Hsla { pick(N100, N800) }
    pub fn secondary_foreground() -> Hsla { pick(N900, N50) }

    pub fn muted() -> Hsla { pick(N100, N800) }

    pub fn muted_foreground() -> Hsla { pick(N500, N400) }

    pub fn placeholder() -> Hsla { muted_foreground() }

    pub fn accent() -> Hsla { pick(N100, N700) }

    pub fn accent_hover() -> Hsla { if dark() { alpha(hex(N0), 0.06) } else { accent() } }
    pub fn accent_foreground() -> Hsla { pick(N900, N50) }

    pub fn destructive() -> Hsla { pick(0xe7000b, 0xff6467) }

    pub fn destructive_soft() -> Hsla { alpha(destructive(), if dark() { 0.2 } else { 0.1 }) }

    pub fn destructive_hover() -> Hsla { alpha(destructive(), if dark() { 0.3 } else { 0.2 }) }

    pub fn warning() -> Hsla { pick(0xfe9a00, 0xffb900) }

    pub fn warning_foreground() -> Hsla { pick(0xbb4d00, 0xffd230) }

    pub fn warning_soft() -> Hsla { alpha(warning(), if dark() { 0.15 } else { 0.1 }) }

    pub fn success() -> Hsla { pick(0x00a63e, 0x00c950) }

    pub fn success_foreground() -> Hsla { hex(N0) }
    pub fn border() -> Hsla { if dark() { alpha(hex(N0), 0.10) } else { hex(N200) } }
    pub fn input() -> Hsla { if dark() { alpha(hex(N0), 0.15) } else { hex(N200) } }

    pub fn ring() -> Hsla { pick(N400, N500) }

    pub fn field() -> Hsla { if dark() { alpha(input(), 0.30) } else { hex(N0) } }

    pub fn field_hover() -> Hsla { if dark() { alpha(input(), 0.50) } else { field() } }

    pub fn muted_half() -> Hsla { alpha(muted(), 0.5) }

    pub fn primary_hover() -> Hsla { alpha(primary(), 0.8) }

    pub fn secondary_hover() -> Hsla { let mut h = secondary(); h.l = h.l * 0.95 + foreground().l * 0.05; h }

    pub fn focus_ring() -> Hsla { alpha(ring(), 0.5) }

    pub fn switch_off() -> Hsla { if dark() { alpha(input(), 0.8) } else { input() } }

    pub fn disabled() -> Hsla { alpha(muted_foreground(), 0.5) }

    pub fn overlay() -> Hsla { crate::theme::rgbaf(0, 0, 0, 0.1) }
}

pub mod chip {
    use super::{alpha, dark, hex};
    use gpui::Hsla;

    pub struct Chip(pub u32, pub u32, pub u32, pub f32, pub u32);
    pub const BLUE: Chip = Chip(0xbedbff, 0x193cb8, 0x162456, 0.6, 0x8ec5ff);
    pub const LIME: Chip = Chip(0xd8f999, 0x3c6300, 0x192e03, 0.6, 0x7ccf00);
    pub const YELLOW: Chip = Chip(0xfff085, 0x894b00, 0x432004, 0.6, 0xf0b100);
    pub const ORANGE: Chip = Chip(0xffd6a7, 0x9f2d00, 0x441306, 0.6, 0xff6900);

    pub const ROSE: Chip = Chip(0xffccd3, 0xa50036, 0x4d0218, 0.6, 0xff637e);
    pub const PINK: Chip = Chip(0xfccee8, 0xa3004c, 0x510424, 0.6, 0xfb64b6);
    pub const PURPLE: Chip = Chip(0xe9d4ff, 0x6e11b0, 0x3c0366, 0.6, 0xc27aff);
    pub const CYAN: Chip = Chip(0xa2f4fd, 0x005f78, 0x053345, 0.6, 0x00d3f2);
    pub const SKY: Chip = Chip(0xb8e6fe, 0x00598a, 0x052f4a, 0.6, 0x00bcff);
    pub const ALL: [&Chip; 9] = [&BLUE, &LIME, &YELLOW, &ORANGE, &ROSE, &PINK, &PURPLE, &CYAN, &SKY];

    pub fn colors(i: usize) -> (Hsla, Hsla) {
        let c = ALL[i];
        if dark() { (alpha(hex(c.2), c.3), hex(c.4)) } else { (hex(c.0), hex(c.1)) }
    }

    pub fn neutral() -> (Hsla, Hsla) { (super::color::secondary(), if dark() { super::color::muted_foreground() } else { hex(0x6b6b6b) }) }
}

pub mod menu_w {

    pub const SM: f32 = 224.;

    pub const MD: f32 = 256.;

    pub const LG: f32 = 288.;
}

pub mod radius {

    pub const PILL: f32 = 999.;
}

pub mod text {
    pub const SM: f32 = 14.;
    pub const SM_LINE: f32 = 20.;
    pub const XS: f32 = 12.;
    pub const XS_LINE: f32 = 16.;
}

pub struct Geo {

    pub text: f32,
    pub text_xs: f32,

    pub button_h: f32,
    pub button_r: f32,
    pub button_px: f32,
    pub button_sm_h: f32,

    pub field_h: f32,
    pub field_r: f32,
    pub field_sm_h: f32,
    pub field_sm_r: f32,
    pub field_px: f32,

    pub area_r: f32,
    pub area_pad: f32,

    pub menu_r: f32,
    pub menu_pad: f32,
    pub menu_row_h: f32,
    pub menu_row_r: f32,
    pub menu_row_px: f32,
    pub menu_gap: f32,
    pub rule_inset: f32,

    pub sidebar_gap: f32,

    pub popover_pad: f32,
    pub popover_gap: f32,

    pub panel_gap: f32,
    pub label_gap: f32,

    pub section_gap: f32,

    pub dialog_r: f32,
    pub dialog_pad: f32,
    pub dialog_gap: f32,

    pub badge_h: f32,
    pub badge_r: f32,
    pub badge_px: f32,
    pub checkbox: f32,
    pub checkbox_r: f32,
    pub switch_w: f32,
    pub switch_h: f32,
    pub thumb: f32,

    pub tool_h: f32,
    pub tool_r: f32,

    pub seg_h: f32,
    pub seg_pad: f32,
    pub seg_r: f32,

    pub table_head: f32,
    pub row_short: f32,
    pub row_medium: f32,
    pub cell_px: f32,
    pub frame_r: f32,

    pub card_r: f32,
    pub item_h: f32,
    pub item_px: f32,
    pub item_py: f32,

    pub toast_r: f32,
    pub toast_px: f32,
    pub toast_py: f32,
    pub tip_r: f32,
    pub tip_px: f32,
    pub tip_py: f32,

    pub add_row_h: f32,
    pub footer_h: f32,
    pub group_h: f32,
}

pub const R: f32 = 12.;

pub const G: Geo = Geo {
    text: text::SM, text_xs: text::XS,
    button_h: 36., button_r: R - 2., button_px: 10., button_sm_h: 32.,
    field_h: 36., field_r: R - 2., field_sm_h: 32., field_sm_r: R - 2., field_px: 10.,
    area_r: R - 2., area_pad: 10.,
    menu_r: R - 2., menu_pad: 4., menu_row_h: 32., menu_row_r: R - 4., menu_row_px: 8., menu_gap: 8., rule_inset: 12., sidebar_gap: 1.,
    popover_pad: 16., popover_gap: 16., panel_gap: 8., label_gap: 8., section_gap: 32.,
    dialog_r: R + 4., dialog_pad: 24., dialog_gap: 24.,
    badge_h: 20., badge_r: radius::PILL, badge_px: 8.,
    checkbox: 16., checkbox_r: 4., switch_w: 32., switch_h: 18.4, thumb: 16.,
    tool_h: 28., tool_r: R - 2.,
    seg_h: 36., seg_pad: 3., seg_r: R,
    table_head: 40., row_short: 36., row_medium: 44., cell_px: 8., frame_r: R + 4., card_r: R + 4., item_h: 48., item_px: 16., item_py: 14.,
    toast_r: R + 8., toast_px: 16., toast_py: 16., tip_r: R - 2., tip_px: 12., tip_py: 6.,
    add_row_h: 36., footer_h: 40., group_h: 36.,
};

pub const fn touch() -> bool { cfg!(mobile) }

pub const T: Geo = Geo {
    text: 17., text_xs: 13.,
    button_h: 44., button_sm_h: 44., field_h: 44., field_sm_h: 40., menu_row_h: 44., tool_h: 44., seg_h: 40.,
    ..G
};

pub const PAGE_INSET: f32 = (crate::app::HEADER_H - crate::app::HEADER_ACTIONS_H) / 2.;

pub fn geo() -> &'static Geo { if touch() { &T } else { &G } }

pub mod shadow {
    use super::*;

    fn drop(a: f32, y: f32, blur: f32, spread: f32) -> BoxShadow {
        let a = if dark() { (a * 3.).min(0.6) } else { a };
        BoxShadow { color: rgbaf(0, 0, 0, a), offset: point(px(0.), px(y)), blur_radius: px(blur), spread_radius: px(spread), inset: false }
    }
    fn s(c: Hsla, y: f32, blur: f32, spread: f32) -> BoxShadow { BoxShadow { color: c, offset: point(px(0.), px(y)), blur_radius: px(blur), spread_radius: px(spread), inset: false } }

    pub fn ring(c: Hsla, w: f32) -> BoxShadow { s(c, 0., 0., w) }

    pub fn xs() -> Vec<BoxShadow> { if dark() { vec![] } else { rest() } }

    pub fn rest() -> Vec<BoxShadow> { vec![drop(0.05, 1., 2., 0.)] }

    pub fn sheet() -> Vec<BoxShadow> { vec![drop(0.035, 8., 22., -2.)] }

    pub fn plane() -> Vec<BoxShadow> {
        let mut v = vec![drop(0.012, 0., 1., 0.), drop(0.014, 0., 6., 0.)];
        v[1].offset.x = px(-1.);
        v
    }

    pub fn sm() -> Vec<BoxShadow> { if dark() { vec![] } else { vec![drop(0.1, 1., 3., 0.), drop(0.1, 1., 2., -1.)] } }

    pub fn frame() -> Vec<BoxShadow> {
        if dark() { return vec![ring(rgbaf(255, 255, 255, 0.12), 0.5), s(rgbaf(0, 0, 0, 0.4), 1., 2., 0.)]; }
        vec![ring(rgbaf(0, 0, 0, 0.10), 0.5), s(rgbaf(0, 0, 0, 0.1), 1., 1., -1.), s(rgbaf(0, 0, 0, 0.05), 1., 2., 0.)]
    }

    pub fn toast() -> Vec<BoxShadow> {
        if dark() { return vec![ring(rgbaf(255, 255, 255, 0.14), 0.5), s(rgbaf(0, 0, 0, 0.42), 4., 12., -2.), s(rgbaf(0, 0, 0, 0.25), 1., 3., 0.)]; }
        vec![ring(rgbaf(0, 0, 0, 0.08), 0.5), s(rgbaf(0, 0, 0, 0.10), 4., 12., -2.), s(rgbaf(0, 0, 0, 0.06), 1., 3., 0.)]
    }

    pub fn popover() -> Vec<BoxShadow> {
        if dark() { return vec![ring(rgbaf(255, 255, 255, 0.14), 0.5), s(rgbaf(0, 0, 0, 0.6), 12., 32., -8.)]; }
        vec![ring(rgbaf(0, 0, 0, 0.08), 0.5), s(rgbaf(0, 0, 0, 0.14), 8., 24., -6.), s(rgbaf(0, 0, 0, 0.06), 2., 6., -2.)]
    }

    pub fn sticky() -> Vec<BoxShadow> {
        let side = |a: f32, x: f32, blur: f32, spread: f32| { let mut d = drop(a, 0., blur, spread); d.offset.x = px(x); d };
        vec![side(0.1, 1., 3., 0.), side(0.1, 1., 2., -1.)]
    }

    pub fn dialog() -> Vec<BoxShadow> {
        if dark() { return vec![ring(rgbaf(255, 255, 255, 0.14), 0.5), s(rgbaf(0, 0, 0, 0.6), 24., 48., -12.)]; }
        vec![ring(rgbaf(0, 0, 0, 0.08), 0.5), s(rgbaf(0, 0, 0, 0.18), 24., 48., -12.), s(rgbaf(0, 0, 0, 0.06), 4., 12., -4.)]
    }
}
