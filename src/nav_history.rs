use crate::app::Workspace;
use gpui::*;

actions!(nav_history, [GoBack, GoForward]);

const MAX: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dir { Back, Forward }

const LAYERS: [&str; 7] = ["Dialog", "Menu", "Confirm", "CountdownDialog", "ReminderPopover", "ButtonPanel", "Lightbox"];

pub fn dir_for(button: MouseButton) -> Option<Dir> {
    match button {
        MouseButton::Navigate(NavigationDirection::Back) => Some(Dir::Back),
        MouseButton::Navigate(NavigationDirection::Forward) => Some(Dir::Forward),
        _ => None,
    }
}

#[derive(Default)]
pub struct NavHistory {
    back: Vec<String>,
    forward: Vec<String>,
    at: Option<String>,

    going: Option<(Dir, String)>,
}

impl NavHistory {

    pub fn visit(&mut self, id: &str) {
        match self.going.take().filter(|(_, to)| to == id) {
            Some((dir, _)) => {
                let (from, to) = match dir { Dir::Back => (&mut self.back, &mut self.forward), Dir::Forward => (&mut self.forward, &mut self.back) };
                while from.pop().is_some_and(|x| x != id) {}
                to.extend(self.at.take());
            }
            None if self.at.as_deref() == Some(id) => {}
            None => {
                #[cfg(target_family = "wasm")]
                if self.at.is_some() { web::push() }
                self.back.extend(self.at.take());
                if self.back.len() > MAX { self.back.remove(0); }
                self.forward.clear();
            }
        }
        self.at = Some(id.to_string());
    }

    pub fn target(&mut self, dir: Dir, exists: impl Fn(&str) -> bool) -> Option<String> {
        let at = self.at.clone();
        let list = match dir { Dir::Back => &mut self.back, Dir::Forward => &mut self.forward };
        while list.last().is_some_and(|x| !exists(x) || Some(x) == at.as_ref()) { list.pop(); }
        let to = list.last().cloned()?;
        self.going = Some((dir, to.clone()));
        Some(to)
    }

    #[cfg(test)]
    pub fn can_go(&self, dir: Dir) -> bool {
        !match dir { Dir::Back => &self.back, Dir::Forward => &self.forward }.is_empty()
    }
}

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("cmd-[", GoBack, None), KeyBinding::new("cmd-]", GoForward, None)]);
    #[cfg(target_family = "wasm")]
    web::listen(cx);
    if !crate::shortcuts::mac() { cx.bind_keys([KeyBinding::new("alt-left", GoBack, None), KeyBinding::new("alt-right", GoForward, None)]); }
}

pub fn menu() -> Menu {
    use crate::settings::tr;
    Menu {
        name: tr("前往", "Go").into(),
        items: vec![MenuItem::action(tr("后退", "Back"), GoBack), MenuItem::action(tr("前进", "Forward"), GoForward)],
        disabled: false,
    }
}

impl Workspace {

    pub(crate) fn layer_open(&self, window: &Window) -> bool {
        self.search_open || self.move_dlg.is_some() || self.confirm.is_some() || self.dialog_focus.is_open()
            || window.context_stack().iter().any(|c| LAYERS.iter().any(|l| c.contains(l)))
    }

    pub(crate) fn go(&mut self, dir: Dir, window: &mut Window, cx: &mut Context<Self>) {
        if self.layer_open(window) { return }
        #[cfg(target_family = "wasm")]
        if web::step(dir) { return }
        self.go_now(dir, window, cx);
    }

    pub(crate) fn go_now(&mut self, dir: Dir, window: &mut Window, cx: &mut Context<Self>) {
        if self.layer_open(window) { return }
        let entries = &self.entries;
        let Some(id) = self.nav.target(dir, |id| entries.iter().any(|e| e.id == id && e.meta.folder.is_none())) else { return };
        self.open(&id, window, cx);
    }
}

#[cfg(target_family = "wasm")]
mod web {
    use super::Dir;
    use std::cell::Cell;
    use wasm_bindgen::{JsCast, JsValue, closure::Closure};
    thread_local! { static AT: Cell<f64> = const { Cell::new(0.) }; static LISTENING: Cell<bool> = const { Cell::new(false) }; }

    fn history() -> Option<web_sys::History> { web_sys::window()?.history().ok() }
    fn state(n: f64) -> JsValue { let o = js_sys::Object::new(); let _ = js_sys::Reflect::set(&o, &"quiet".into(), &n.into()); o.into() }

    pub fn push() {
        let n = AT.get() + 1.;
        if history().is_some_and(|h| h.push_state(&state(n), "").is_ok()) { AT.set(n) }
    }

    pub fn step(dir: Dir) -> bool {
        let Some(h) = history() else { return false };
        match dir { Dir::Back if AT.get() > 0. => h.back().is_ok(), Dir::Back => true, Dir::Forward => h.forward().is_ok() }
    }

    pub fn listen(cx: &mut gpui::App) {
        if LISTENING.replace(true) { return }
        let (Some(w), Some(h)) = (web_sys::window(), history()) else { return };
        let _ = h.replace_state(&state(0.), "");
        let app = cx.to_async();
        let on = Closure::<dyn FnMut(web_sys::PopStateEvent)>::new(move |e: web_sys::PopStateEvent| {
            let n = js_sys::Reflect::get(&e.state(), &"quiet".into()).ok().and_then(|v| v.as_f64()).unwrap_or(0.);
            let dir = if n < AT.get() { Dir::Back } else if n > AT.get() { Dir::Forward } else { return };
            AT.set(n);
            app.update(|cx| for h in cx.windows().into_iter().filter_map(|w| w.downcast::<crate::app::Workspace>()) {
                let _ = h.update(cx, |ws, window, cx| ws.go_now(dir, window, cx));
            });
        });
        let _ = w.add_event_listener_with_callback("popstate", on.as_ref().unchecked_ref());
        on.forget();
    }
}

#[cfg(test)]
mod tests {
    use super::{dir_for, Dir, NavHistory};

    fn all(_: &str) -> bool { true }

    #[test]
    fn back_and_forward_walk_the_visits() {
        let mut h = NavHistory::default();
        for id in ["a", "b", "c"] { h.visit(id); }
        assert!(!h.can_go(Dir::Forward));
        assert_eq!(h.target(Dir::Back, all).as_deref(), Some("b"));
        h.visit("b");
        assert_eq!(h.target(Dir::Back, all).as_deref(), Some("a"));
        h.visit("a");
        assert!(!h.can_go(Dir::Back));
        assert_eq!(h.target(Dir::Back, all), None);
        assert_eq!(h.target(Dir::Forward, all).as_deref(), Some("b"));
        h.visit("b");
        assert_eq!(h.target(Dir::Forward, all).as_deref(), Some("c"));
        h.visit("c");
        assert!(!h.can_go(Dir::Forward));

        h.visit("c");
        assert_eq!(h.target(Dir::Back, all).as_deref(), Some("b"));
    }

    #[test]
    fn a_new_page_drops_what_was_ahead() {
        let mut h = NavHistory::default();
        for id in ["a", "b", "c"] { h.visit(id); }
        h.target(Dir::Back, all);
        h.visit("b");
        h.visit("d");
        assert!(!h.can_go(Dir::Forward));
        assert_eq!(h.target(Dir::Back, all).as_deref(), Some("b"));
    }

    #[test]
    fn a_step_counts_only_once_open() {
        let mut h = NavHistory::default();
        for id in ["a", "b"] { h.visit(id); }
        assert_eq!(h.target(Dir::Back, all).as_deref(), Some("a"));
        h.visit("x");
        assert!(!h.can_go(Dir::Forward));
        assert_eq!(h.target(Dir::Back, all).as_deref(), Some("b"));
        h.visit("b");
        assert_eq!(h.target(Dir::Back, all).as_deref(), Some("a"));
    }

    #[test]
    fn documents_gone_are_skipped() {
        let mut h = NavHistory::default();
        for id in ["a", "b", "a", "c"] { h.visit(id); }

        let live = |id: &str| id != "b";
        assert_eq!(h.target(Dir::Back, live).as_deref(), Some("a"));
        h.visit("a");
        assert_eq!(h.target(Dir::Back, live), None);
        assert!(!h.can_go(Dir::Back));
        assert_eq!(h.target(Dir::Forward, live).as_deref(), Some("c"));
    }

    #[test]
    fn history_is_bounded() {
        let mut h = NavHistory::default();
        for i in 0..250 { h.visit(&i.to_string()); }
        let mut n = 0;
        while let Some(id) = h.target(Dir::Back, all) { h.visit(&id); n += 1; }
        assert_eq!(n, super::MAX);
    }

    #[test]
    fn side_buttons_mean_back_and_forward() {
        use gpui::{MouseButton, NavigationDirection};
        assert_eq!(dir_for(MouseButton::Navigate(NavigationDirection::Back)), Some(Dir::Back));
        assert_eq!(dir_for(MouseButton::Navigate(NavigationDirection::Forward)), Some(Dir::Forward));
        for b in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] { assert_eq!(dir_for(b), None); }
    }
}
