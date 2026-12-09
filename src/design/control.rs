use super::base::{element, icon, label, under};
use super::{Pointer, color, geo, shadow};
use gpui::prelude::FluentBuilder;
use gpui::*;

#[derive(IntoElement)]
pub struct Checkbox { base: Div, on: bool, partial: bool, disabled: bool }
impl Styled for Checkbox { fn style(&mut self) -> &mut StyleRefinement { self.base.style() } }
impl Checkbox {
    pub fn new(on: bool) -> Self { Checkbox { base: div(), on, partial: false, disabled: false } }

    pub fn partial(mut self, on: bool) -> Self { self.partial = on; self }
    pub fn disabled(mut self, on: bool) -> Self { self.disabled = on; self }
}
impl RenderOnce for Checkbox {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let g = geo();
        let mut d = self.base;
        let caller = std::mem::take(d.style());
        let d = d.size(px(g.checkbox)).flex_none().flex().items_center().justify_center().rounded(px(g.checkbox_r)).when(self.disabled, |d| d.opacity(0.5));
        let mut d = if self.on { d.bg(color::primary()).child(icon("todo-check", 14., color::primary_foreground())) }
            else if self.partial { d.bg(color::primary()).child(div().w(px(8.)).h(px(2.)).rounded(px(1.)).bg(color::primary_foreground())) }
            else { d.border_1().border_color(color::input()).bg(color::field()).shadow(shadow::xs()) };
        d.style().refine(&caller);
        d
    }
}

#[derive(IntoElement)]
pub struct Switch { base: Div, on: bool, disabled: bool, key: Option<ElementId> }
impl Styled for Switch { fn style(&mut self) -> &mut StyleRefinement { self.base.style() } }
impl Switch {
    pub fn new(on: bool) -> Self { Switch { base: div(), on, disabled: false, key: None } }
    pub fn disabled(mut self, on: bool) -> Self { self.disabled = on; self }

    pub fn keyed(mut self, key: impl Into<ElementId>) -> Self { self.key = Some(key.into()); self }
}

const SLIDE: std::time::Duration = std::time::Duration::from_millis(150);

fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b): (Rgba, Rgba) = (a.into(), b.into());
    Rgba { r: a.r + (b.r - a.r) * t, g: a.g + (b.g - a.g) * t, b: a.b + (b.b - a.b) * t, a: a.a + (b.a - a.a) * t }.into()
}
impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (g, dark, on) = (geo(), crate::theme::dark(), self.on);
        let thumb_of = |on: bool| if !dark { color::popover() } else if on { color::primary_foreground() } else { color::foreground() };
        let track_of = |on: bool| if on { color::primary() } else { color::switch_off() };

        let t = match self.key {
            Some(key) => {

                let st = window.use_keyed_state((key, "switch"), cx, |_, _| (on, None::<web_time::Instant>));
                let (was, at) = *st.read(cx);
                let at = if was != on { let now = web_time::Instant::now(); st.update(cx, |s, _| *s = (on, Some(now))); Some(now) } else { at };
                let k = at.map_or(1., |at| (at.elapsed().as_secs_f32() / SLIDE.as_secs_f32()).min(1.));
                if k < 1. { window.request_animation_frame(); }

                let e = 1. - (1. - k) * (1. - k);
                if on { e } else { 1. - e }
            }
            None => if on { 1. } else { 0. },
        };
        let travel = g.switch_w - 2. - g.thumb;
        let h = track_h(g.switch_h, g.thumb, window.scale_factor());
        let mut d = self.base;
        let caller = std::mem::take(d.style());

        let off = self.disabled;
        let mut d = d.on_mouse_down(MouseButton::Left, move |_, _, _| if !off { crate::phone::haptic(crate::phone::Haptic::Selection) }).flex_none().w(px(g.switch_w)).h(px(h)).px(px(1.)).rounded_full().flex().items_center()
            .bg(mix(track_of(false), track_of(true), t)).shadow(shadow::xs()).when(self.disabled, |d| d.opacity(0.5))
            .child(div().ml(px(travel * t)).size(px(g.thumb)).rounded_full().bg(mix(thumb_of(false), thumb_of(true), t)));
        d.style().refine(&caller);
        d
    }
}

fn track_h(nominal: f32, thumb: f32, s: f32) -> f32 {
    let clear = ((nominal - thumb) / 2. * s).round().max(1.);
    ((thumb * s).round() + 2. * clear) / s
}

#[derive(IntoElement)]
pub struct Segmented { base: Div, name: Option<ElementId> }
impl Styled for Segmented { fn style(&mut self) -> &mut StyleRefinement { self.base.style() } }
impl ParentElement for Segmented { fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) { self.base.extend(elements) } }
impl Default for Segmented { fn default() -> Self { Self::new() } }
impl Segmented {
    pub fn new() -> Self { Segmented { base: div(), name: None } }

    pub fn named(mut self, id: impl Into<ElementId>) -> Self { self.name = Some(id.into()); self }

    pub fn of(id: &'static str, opts: &[&str], picked: usize) -> Self {
        let mut t = Self::new().named(id);
        for (i, o) in opts.iter().enumerate() { t = t.child(Segment::new((id, i), o.to_string()).selected(i == picked)); }
        t
    }
}
impl RenderOnce for Segmented {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let g = geo();
        let mut d = self.base;
        let caller = std::mem::take(d.style());
        let mut d = d.flex_none().h(px(g.seg_h)).p(px(g.seg_pad)).rounded(px(g.seg_r)).bg(color::muted()).flex().items_center();
        d.style().refine(&caller);
        match self.name { Some(id) => super::focus::Roving::new(id, d).picks().into_any_element(), None => d.into_any_element() }
    }
}

#[derive(IntoElement)]
pub struct Segment { base: Stateful<Div>, label: SharedString, icon: Option<SharedString>, selected: bool, disabled: bool, pick: Option<super::focus::Pick> }
element!(Segment);
impl Segment {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self { Segment { base: div().id(id), label: label.into(), icon: None, selected: false, disabled: false, pick: None } }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        let f: super::focus::Pick = std::rc::Rc::new(f);
        let g = f.clone();
        self.base = self.base.on_click(move |ev, window, cx| g(ev, window, cx));
        self.pick = Some(f);
        self
    }
    pub fn disabled(mut self, on: bool) -> Self { self.disabled = on; self }

    pub fn icon(mut self, name: impl Into<SharedString>) -> Self { self.icon = Some(name.into()); self }
    pub fn selected(mut self, on: bool) -> Self { self.selected = on; self }
}
impl RenderOnce for Segment {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (g, on, t, ic, off, dark) = (geo(), self.selected, self.label, self.icon, self.disabled, crate::theme::dark());
        let fg = if on { color::foreground() } else if dark { color::muted_foreground() } else { super::alpha(color::foreground(), 0.6) };
        let pick = self.pick;
        under(self.base, |d| {
            let d = super::focus::member(d, g.button_r, on, off, pick, window, cx);
            let d = d.flex_1().h(px(g.seg_h - 2. * g.seg_pad - 1.)).px(px(8.)).flex().items_center().justify_center().gap(px(6.)).rounded(px(g.button_r)).border_1().border_color(gpui::transparent_black())
                .whitespace_nowrap().text_size(px(g.text)).text_color(fg).when(off, |d| d.opacity(0.5)).when(!off, |d| d.cursor_control())
                .when_some(ic, |d, n| d.child(icon(&n, 16., fg))).when(!t.is_empty(), |d| d.child(label(t)));
            if !on { return d.when(!off, |d| d.hover(|s| s.text_color(color::foreground()))) }
            if dark { d.bg(super::alpha(color::input(), 0.3)).border_color(color::input()) } else { d.bg(color::background()).shadow(shadow::sm()) }
        })
    }
}

#[derive(IntoElement)]
pub struct Radio { base: Div, on: bool, disabled: bool }
impl Styled for Radio { fn style(&mut self) -> &mut StyleRefinement { self.base.style() } }
impl Radio {
    pub fn new(on: bool) -> Self { Radio { base: div(), on, disabled: false } }
    pub fn disabled(mut self, on: bool) -> Self { self.disabled = on; self }
}
impl RenderOnce for Radio {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let g = geo();
        let mut d = self.base;
        let caller = std::mem::take(d.style());
        let mut d = d.size(px(g.checkbox)).flex_none().flex().items_center().justify_center().rounded_full().border_1()
            .bg(if self.on { color::primary() } else { color::field() }).border_color(if self.on { color::primary() } else { color::input() }).when(self.disabled, |d| d.opacity(0.5))
            .when(self.on, |d| d.child(div().size(px(8.)).rounded_full().bg(color::primary_foreground())));
        d.style().refine(&caller);
        d
    }
}

#[derive(IntoElement)]
pub struct Swatch { base: Stateful<Div>, fill: Hsla, size: f32, picked: bool }
element!(Swatch, parent);
impl Swatch {
    pub fn new(id: impl Into<ElementId>, fill: Hsla) -> Self { Swatch { base: div().id(id), fill, size: 22., picked: false } }
    pub fn sized(mut self, s: f32) -> Self { self.size = s; self }
    pub fn selected(mut self, on: bool) -> Self { self.picked = on; self }
}
impl RenderOnce for Swatch {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (fill, size, picked) = (self.fill, self.size, self.picked);
        under(self.base, |d| d.flex_none().relative().size(px(size)).rounded(px(geo().menu_row_r)).bg(fill).cursor_control()
            .when(picked, |d| d.border_2().border_color(color::ring())).when(!picked, |d| d.border_1().border_color(color::border())))
    }
}

#[derive(IntoElement)]
pub struct Slider { base: Stateful<Div>, value: f32, mixed: bool, disabled: bool, keys: Option<(f32, SliderChange)> }

pub type SliderChange = std::rc::Rc<dyn Fn(f32, &mut Window, &mut App)>;
element!(Slider);
impl Slider {
    pub fn new(id: impl Into<ElementId>, value: f32) -> Self { Slider { base: div().id(id), value: value.clamp(0., 1.), mixed: false, disabled: false, keys: None } }
    pub fn mixed(mut self, on: bool) -> Self { self.mixed = on; self }
    pub fn disabled(mut self, on: bool) -> Self { self.disabled = on; self }

    pub fn keys(mut self, step: f32, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self { self.keys = Some((step, std::rc::Rc::new(f))); self }
}

pub fn slider_step(v: f32, step: f32, key: &str) -> Option<f32> {
    let to = match key { "right" | "up" => v + step, "left" | "down" => v - step, "pageup" => v + 10. * step, "pagedown" => v - 10. * step, "home" => 0., "end" => 1., _ => return None };

    Some(((to / step).round() * step).clamp(0., 1.))
}

pub const SLIDER_THUMB: f32 = 16.;
impl RenderOnce for Slider {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (v, mixed, off) = (self.value, self.mixed, self.disabled);

        let mut ringed = false;
        if let (Some((step, f)), false) = (self.keys.take(), off) && let Some(id) = self.base.interactivity().element_id.clone() {
            let h = super::focus::handle(&id, window, cx);
            ringed = super::focus::showing(&id, window, cx);
            self.base = self.base.track_focus(&h).key_context("Slider")
                .on_key_down(move |ev: &KeyDownEvent, window, cx| {
                    if ev.keystroke.modifiers.modified() { return }
                    let Some(to) = slider_step(v, step, ev.keystroke.key.as_str()) else { return };
                    f(to, window, cx);
                    super::focus::show(window);
                    cx.stop_propagation();
                });
        }
        let t = SLIDER_THUMB;
        let halo = BoxShadow { color: color::focus_ring(), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(4.), inset: false };
        let mut thumb_sh = shadow::sm();
        let mut hover_sh = vec![halo];
        hover_sh.append(&mut thumb_sh.clone());
        let group = SharedString::from("design-slider");
        under(self.base, |d| d.relative().w_full().h(px(t)).flex().items_center().group(group.clone()).when(off, |d| d.opacity(0.5)).when(!off, |d| d.cursor_control())
            .child(div().w_full().h(px(6.)).rounded_full().bg(color::muted()).overflow_hidden()
                .when(!mixed, |d| d.child(div().h_full().w(relative(v)).rounded_full().bg(color::primary()))))

            .child(div().absolute().top_0().left(relative(v)).ml(px(-t * v)).size(px(t)).rounded_full().border_1().border_color(color::primary()).bg(color::background())
                .shadow(std::mem::take(&mut thumb_sh)).when(!off, |d| d.group_hover(group, move |s| s.shadow(hover_sh.clone())))
                .when(ringed, |d| d.child(super::focus::ring(t / 2.)))))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn slider_keys_step() {
        use super::slider_step;
        assert_eq!(slider_step(0.4, 0.1, "right"), Some(0.5));
        assert_eq!(slider_step(0.0, 0.1, "left"), Some(0.0));
        assert_eq!(slider_step(0.95, 0.1, "pageup"), Some(1.0));
        assert_eq!(slider_step(0.4, 0.1, "end"), Some(1.0));
        assert_eq!(slider_step(0.4, 0.1, "x"), None);
    }

    #[test]
    fn switch_thumb_sits_level() {
        for s in [1., 1.25, 1.5, 1.75, 2., 2.5, 3.] {
            let (track, thumb) = (super::track_h(18.4, 16., s) * s, (16f32 * s).round());
            assert!((track - track.round()).abs() < 1e-3, "{s}x: the track is whole device pixels ({track})");
            assert!((track.round() - thumb) as i32 % 2 == 0 && track > thumb, "{s}x: {track} round {thumb} shares out evenly");
        }
        assert_eq!(super::track_h(18.4, 16., 1.), 18.);
        assert_eq!(super::track_h(18.4, 16., 2.), 18.);
    }
}
