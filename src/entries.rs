use crate::store::Entry;
use std::sync::{Arc, atomic::{AtomicU64, Ordering}};

static GEN: AtomicU64 = AtomicU64::new(1);
fn next() -> u64 { GEN.fetch_add(1, Ordering::Relaxed) }

pub struct Entries { list: Arc<Vec<Entry>>, generation: u64 }

impl Default for Entries { fn default() -> Self { Entries { list: Arc::default(), generation: next() } } }

impl From<Vec<Entry>> for Entries { fn from(list: Vec<Entry>) -> Self { Entries { list: Arc::new(list), generation: next() } } }
impl From<Arc<Vec<Entry>>> for Entries { fn from(list: Arc<Vec<Entry>>) -> Self { Entries { list, generation: next() } } }

impl Entries {

    pub fn generation(&self) -> u64 { self.generation }

    pub fn set(&mut self, list: impl Into<Arc<Vec<Entry>>>) { fdl_core::drop_later::drop_later(std::mem::replace(&mut self.list, list.into())); self.generation = next(); }

    pub fn edit(&mut self) -> &mut Vec<Entry> {
        self.generation = next();
        if Arc::get_mut(&mut self.list).is_none() { let mine = Arc::new((*self.list).clone()); fdl_core::drop_later::drop_later(std::mem::replace(&mut self.list, mine)); }
        Arc::get_mut(&mut self.list).expect("just made our own")
    }
    pub fn take(&mut self) -> Vec<Entry> { self.generation = next(); Arc::try_unwrap(std::mem::take(&mut self.list)).unwrap_or_else(|l| (*l).clone()) }

    pub fn shared(&self) -> Arc<Vec<Entry>> { self.list.clone() }
}

impl crate::app::Workspace {

    pub(crate) fn edit_rows_everywhere(&mut self, cx: &mut gpui::Context<Self>, f: impl FnOnce(&mut Vec<Entry>)) {
        let old = self.entries.shared();

        if Arc::strong_count(&old) <= 2 { drop(old); return f(self.entries.edit()) }
        f(self.entries.edit());
        share_rows(cx, old, self.entries.shared());
    }
}

pub(crate) fn share_with_all(cx: &mut gpui::App, rows: Arc<Vec<Entry>>) {
    cx.defer(move |cx| for handle in cx.windows().into_iter().filter_map(|w| w.downcast::<crate::app::Workspace>()) {
        let _ = handle.update(cx, |ws, _, cx| if !Arc::ptr_eq(&ws.entries.shared(), &rows) { ws.entries.set(rows.clone()); ws.sort(); cx.notify(); });
    });
}

pub(crate) fn share_rows(cx: &mut gpui::App, old: Arc<Vec<Entry>>, rows: Arc<Vec<Entry>>) {
    cx.defer(move |cx| {
        for handle in cx.windows().into_iter().filter_map(|w| w.downcast::<crate::app::Workspace>()) {
            let _ = handle.update(cx, |ws, _, cx| if Arc::ptr_eq(&ws.entries.shared(), &old) { ws.entries.set(rows.clone()); ws.sort(); cx.notify(); });
        }
    });
}

pub fn newest_first(a: &Entry, b: &Entry) -> std::cmp::Ordering { b.meta.modified.cmp(&a.meta.modified).then_with(|| a.id.cmp(&b.id)) }

impl std::ops::Deref for Entries {
    type Target = [Entry];
    fn deref(&self) -> &[Entry] { &self.list }
}

impl<'a> IntoIterator for &'a Entries {
    type Item = &'a Entry;
    type IntoIter = std::slice::Iter<'a, Entry>;
    fn into_iter(self) -> Self::IntoIter { self.list.iter() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str) -> Entry { Entry { id: id.into(), meta: Default::default(), title: String::new(), icon: None, body: "".into(), reminders: vec![], links: vec![], note: None, top: String::new() } }

    #[test]
    fn every_change_moves_the_generation() {
        let mut e = Entries::default();
        let mut seen = vec![e.generation()];
        let mut moved = |e: &Entries| { assert!(!seen.contains(&e.generation()), "a generation came back"); seen.push(e.generation()); };
        e.set(vec![entry("a"), entry("b")]); moved(&e);
        e.edit().push(entry("c")); moved(&e);
        e.edit()[0].title = "A".into(); moved(&e);
        e.edit().retain(|x| x.id != "b"); moved(&e);
        let all = e.take(); moved(&e);
        assert_eq!(all.len(), 2);

        let f = Entries::default(); moved(&f);

        let mut e: Entries = vec![entry("a")].into();
        let other = e.shared();
        e.edit()[0].title = "A".into(); moved(&e);
        assert_eq!((other[0].title.as_str(), e[0].title.as_str()), ("", "A"));

        let g = e.generation();
        let _ = (e.len(), e.iter().count(), e.first());
        assert_eq!(e.generation(), g);
    }

    #[test]
    fn windows_sharing_rows_change_their_own() {
        let rows = std::sync::Arc::new(vec![entry("a"), entry("b"), entry("c")]);
        let ids = |e: &Entries| e.iter().map(|x| x.id.clone()).collect::<Vec<_>>();
        let (mut one, two): (Entries, Entries) = (rows.clone().into(), rows.clone().into());
        one.edit().retain(|x| x.id != "b");
        one.edit().sort_by(|a, b| b.id.cmp(&a.id));
        one.edit().push(entry("d"));
        assert_eq!(ids(&one), ["c", "a", "d"]);
        assert_eq!(ids(&two), ["a", "b", "c"]);
        assert_eq!(rows.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);

        let mut three: Entries = rows.clone().into();
        assert_eq!(three.take().len(), 3);
        assert_eq!(ids(&two), ["a", "b", "c"]);
    }
}
