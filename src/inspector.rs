//! Collapsible right-hand Context Inspector:
//! - Linked Mentions (backlinks with surrounding paragraph snippet)
//! - Unlinked Mentions (plain-text occurrences with 1-click Link button)
//! - Tag & Property Explorer across the folder/vault

use crate::app::Workspace;
use crate::design::{Button, ButtonSize, color, geo};
use crate::l10n::tr;
use crate::theme::Theme;
use crate::ui::icon;
use fdl_core::store::Entry;
use gpui::{prelude::FluentBuilder, *};
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InspectorTab {
    #[default]
    Links,
    Tags,
    Graph,
}

#[derive(Default)]
pub struct InspectorState {
    pub open: bool,
    pub tab: InspectorTab,
    pub expanded_tag: Option<String>,
}

#[derive(Clone, Debug)]
pub struct MentionItem {
    pub id: String,
    pub title: String,
    pub rel: String,
    pub snippet: String,
}

/// Extract a short readable snippet around `needle` (case-insensitive) in `body`.
pub fn snippet_around(body: &str, needle: &str) -> Option<String> {
    if needle.trim().is_empty() {
        return None;
    }
    let lower_body = body.to_lowercase();
    let lower_needle = needle.to_lowercase();
    let idx = lower_body.find(&lower_needle)?;
    let start = body[..idx]
        .char_indices()
        .rev()
        .nth(48)
        .map(|(i, _)| i)
        .unwrap_or(0);
    let end = body[idx..]
        .char_indices()
        .nth(lower_needle.len() + 64)
        .map(|(i, _)| idx + i)
        .unwrap_or(body.len());
    let mut s = body[start..end].replace('\n', " ").trim().to_string();
    if start > 0 {
        s = format!("…{s}");
    }
    if end < body.len() {
        s.push('…');
    }
    Some(s)
}

/// Replace the first unlinked occurrence of `needle` (not already inside `[[...]]`) with `[[target_title]]`.
pub fn link_first_unlinked_in_text(text: &str, needle: &str, target_title: &str) -> Option<String> {
    if needle.trim().is_empty() {
        return None;
    }
    let lower = text.to_lowercase();
    let lower_needle = needle.to_lowercase();
    let mut pos = 0usize;
    while let Some(rel_idx) = lower[pos..].find(&lower_needle) {
        let idx = pos + rel_idx;
        let before = &text[..idx];
        let open_brackets = before.rfind("[[").unwrap_or(0);
        let close_brackets = before.rfind("]]").unwrap_or(0);
        let inside_wikilink = before.contains("[[") && open_brackets >= close_brackets;
        if !inside_wikilink {
            let matched_end = idx + needle.len();
            if matched_end <= text.len() && text.is_char_boundary(idx) && text.is_char_boundary(matched_end) {
                let mut out = String::with_capacity(text.len() + target_title.len() + 4);
                out.push_str(&text[..idx]);
                out.push_str("[[");
                out.push_str(target_title);
                out.push_str("]]");
                out.push_str(&text[matched_end..]);
                return Some(out);
            }
        }
        pos = idx + lower_needle.len().max(1);
    }
    None
}

/// Replace the first unlinked occurrence of `needle` in a DocxXML `RichText` with a real `InlineDocLink`.
pub fn link_first_unlinked_in_richtext(
    rt: &fdl_core::model::RichText,
    needle: &str,
    target_id: &str,
    target_title: &str,
) -> Option<fdl_core::model::RichText> {
    if needle.trim().is_empty() {
        return None;
    }
    let lower = rt.text.to_lowercase();
    let lower_needle = needle.to_lowercase();
    let idx = lower.find(&lower_needle)?;
    let end = idx + needle.len();
    if end > rt.text.len() || !rt.text.is_char_boundary(idx) || !rt.text.is_char_boundary(end) {
        return None;
    }
    let mut out = fdl_core::model::RichText::default();
    if idx > 0 {
        out.push(&rt.text[..idx], Default::default());
    }
    let inline = fdl_core::docxml::to_inline(fdl_core::model::InlineKind::DocLink(
        fdl_core::model::InlineDocLink {
            id: target_id.to_string(),
            title: target_title.to_string(),
        },
    ));
    out.push(
        "\u{fffc}",
        fdl_core::model::Marks {
            inline: Some(inline),
            ..Default::default()
        },
    );
    if end < rt.text.len() {
        out.push(&rt.text[end..], Default::default());
    }
    Some(out)
}

pub fn collect_mentions(entries: &[Entry], current_id: &str) -> (Vec<MentionItem>, Vec<MentionItem>) {
    let Some(cur) = entries.iter().find(|e| e.id == current_id) else {
        return (vec![], vec![]);
    };
    let cur_title = cur.title.trim();
    let mut linked = Vec::new();
    let mut linked_ids = HashSet::new();
    for e in entries {
        if e.id == current_id || e.meta.folder.is_some() {
            continue;
        }
        if let Some(_dl) = e.links.iter().find(|l| l.target == current_id) {
            linked_ids.insert(e.id.clone());
            let snippet = snippet_around(&e.body, cur_title)
                .unwrap_or_else(|| e.body.chars().take(110).collect::<String>().replace('\n', " "));
            linked.push(MentionItem {
                id: e.id.clone(),
                title: e.title.clone(),
                rel: e.meta.rel.clone(),
                snippet,
            });
        }
    }

    let mut unlinked = Vec::new();
    if !cur_title.is_empty() && cur_title.len() >= 2 {
        for e in entries {
            if e.id == current_id || e.meta.folder.is_some() || linked_ids.contains(&e.id) || !e.meta.kind.is_doc() {
                continue;
            }
            if let Some(snippet) = snippet_around(&e.body, cur_title) {
                unlinked.push(MentionItem {
                    id: e.id.clone(),
                    title: e.title.clone(),
                    rel: e.meta.rel.clone(),
                    snippet,
                });
            }
        }
    }
    (linked, unlinked)
}

pub fn collect_tags_and_props(entries: &[Entry]) -> (Vec<(String, Vec<(String, String)>)>, Vec<(String, usize)>) {
    let mut tags: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut props: BTreeMap<String, usize> = BTreeMap::new();
    for e in entries {
        if e.meta.folder.is_some() || !e.meta.kind.is_doc() {
            continue;
        }
        for t in &e.tags {
            let t = t.trim();
            if !t.is_empty() {
                tags.entry(t.to_string()).or_default().push((e.id.clone(), e.title.clone()));
            }
        }
        if let Some(raw_props) = &e.props {
            for line in raw_props.lines() {
                let line = line.trim();
                if line.is_empty() || line == "---" {
                    continue;
                }
                if let Some((k, _)) = line.split_once(':') {
                    let k = k.trim();
                    if !k.is_empty() && !k.starts_with('-') {
                        *props.entry(k.to_string()).or_insert(0) += 1;
                    }
                }
            }
        }
    }
    let mut tag_list: Vec<(String, Vec<(String, String)>)> = tags.into_iter().collect();
    tag_list.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
    let mut prop_list: Vec<(String, usize)> = props.into_iter().collect();
    prop_list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    (tag_list, prop_list)
}

impl Workspace {
    pub(crate) fn toggle_inspector(&mut self, cx: &mut Context<Self>) {
        self.inspector.open = !self.inspector.open;
        if self.inspector.open {
            self.flush_in_use(cx);
            self.entries.set(self.store.list());
        }
        cx.notify();
    }

    pub(crate) fn link_unlinked_mention(&mut self, source_id: String, target_id: String, target_title: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.entries.iter().find(|e| e.id == source_id).cloned() else {
            return;
        };
        if entry.meta.markdown {
            let Some(path) = self.store.file_path(&source_id) else { return };
            let Ok(content) = fdl_core::vfs::read_to_string(&path) else { return };
            let Some(updated) = link_first_unlinked_in_text(&content, &target_title, &target_title) else {
                self.show_toast_kind(crate::ui::ToastKind::Info, tr("未找到可链接的纯文本匹配", "No plain-text match left to link"), cx);
                return;
            };
            if let Err(e) = fdl_core::vfs::write(&path, updated.as_bytes()) {
                self.show_toast_kind(crate::ui::ToastKind::Error, &e.to_string(), cx);
                return;
            }
        } else {
            let Ok(mut doc) = self.store.load(&source_id) else { return };
            let mut changed = false;
            for b in &mut doc.blocks {
                if let Some(updated) = link_first_unlinked_in_richtext(&b.text, &target_title, &target_id, &target_title) {
                    b.text = updated;
                    changed = true;
                    break;
                }
            }
            if !changed {
                self.show_toast_kind(crate::ui::ToastKind::Info, tr("未找到可链接的纯文本匹配", "No plain-text match left to link"), cx);
                return;
            }
            if let Err(e) = self.store.save(&source_id, &doc) {
                self.show_toast_kind(crate::ui::ToastKind::Error, &e.to_string(), cx);
                return;
            }
        }
        self.refresh_external(Some(window.window_handle().window_id()), cx);
        self.entries.set(self.store.list());
        self.show_toast_kind(crate::ui::ToastKind::Success, tr("已添加双向链接", "Linked mention"), cx);
        cx.notify();
    }

    pub(crate) fn render_inspector(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.inspector.open {
            return None;
        }
        let g = geo();
        let current_id = self.current.clone();
        let cur_title = current_id
            .as_deref()
            .and_then(|id| self.entries.iter().find(|e| e.id == id))
            .map(|e| e.title.clone())
            .unwrap_or_default();

        let (linked, unlinked) = current_id
            .as_deref()
            .map(|id| collect_mentions(&self.entries, id))
            .unwrap_or_default();
        let (tags, props) = collect_tags_and_props(&self.entries);

        let tab_btn = |id: &'static str, label: &'static str, active: bool, tab: InspectorTab| {
            div()
                .id(id)
                .px(px(10.))
                .py(px(5.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                .bg(if active { color::muted() } else { gpui::transparent_black() })
                .text_color(if active { color::foreground() } else { color::muted_foreground() })
                .child(label)
                .on_click(cx.listener(move |w, _, _, cx| {
                    w.inspector.tab = tab;
                    cx.notify();
                }))
        };

        let header = div()
            .px(px(12.))
            .py(px(10.))
            .border_b_1()
            .border_color(color::border())
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(tab_btn("insp-tab-links", tr("反向链接", "Links"), self.inspector.tab == InspectorTab::Links, InspectorTab::Links))
                    .child(tab_btn("insp-tab-tags", tr("标签与属性", "Tags & Props"), self.inspector.tab == InspectorTab::Tags, InspectorTab::Tags))
                    .child(tab_btn("insp-tab-graph", tr("图谱", "Graph"), self.inspector.tab == InspectorTab::Graph, InspectorTab::Graph)),
            )
            .child(
                div()
                    .id("insp-close")
                    .p(px(4.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(color::muted()))
                    .child(icon("x", 14., color::muted_foreground()))
                    .on_click(cx.listener(|w, _, _, cx| {
                        w.inspector.open = false;
                        cx.notify();
                    })),
            );

        let body: AnyElement = match self.inspector.tab {
            InspectorTab::Graph => self.render_local_graph_pane(cx),
            InspectorTab::Links => {
                let mut col = div().flex().flex_col().gap(px(16.)).p(px(12.));
                col = col.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(color::muted_foreground())
                                .child(format!("{} ({})", tr("已链接提及", "LINKED MENTIONS"), linked.len())),
                        )
                        .when(linked.is_empty(), |d| {
                            d.child(div().text_size(px(12.)).text_color(color::muted_foreground()).child(tr("暂无反向链接。", "No linked mentions yet.")))
                        })
                        .children(linked.into_iter().enumerate().map(|(idx, m)| {
                            let open_id = m.id.clone();
                            div()
                                .id(("insp-linked", idx))
                                .p(px(10.))
                                .rounded(px(g.field_r))
                                .bg(color::muted())
                                .border_1()
                                .border_color(color::border())
                                .cursor_pointer()
                                .hover(|s| s.border_color(color::primary()))
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(color::foreground()).child(m.title))
                                .child(div().text_size(px(12.)).text_color(color::muted_foreground()).child(m.snippet))
                                .on_click(cx.listener(move |w, _, window, cx| {
                                    w.open(&open_id, window, cx);
                                }))
                        })),
                );

                col = col.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(color::muted_foreground())
                                .child(format!("{} ({})", tr("未链接提及", "UNLINKED MENTIONS"), unlinked.len())),
                        )
                        .when(unlinked.is_empty(), |d| {
                            d.child(div().text_size(px(12.)).text_color(color::muted_foreground()).child(tr("暂无未链接提及。", "No unlinked mentions found.")))
                        })
                        .children(unlinked.into_iter().enumerate().map(|(idx, m)| {
                            let open_id = m.id.clone();
                            let link_id = m.id.clone();
                            let tid = current_id.clone().unwrap_or_default();
                            let target = cur_title.clone();
                            div()
                                .id(("insp-unlinked", idx))
                                .p(px(10.))
                                .rounded(px(g.field_r))
                                .bg(color::muted())
                                .border_1()
                                .border_color(color::border())
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .id(("insp-unlinked-open", idx))
                                                .flex_1()
                                                .min_w_0()
                                                .cursor_pointer()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(color::foreground())
                                                .child(m.title)
                                                .on_click(cx.listener(move |w, _, window, cx| {
                                                    w.open(&open_id, window, cx);
                                                })),
                                        )
                                        .child(
                                            Button::outline(("insp-link-btn", idx))
                                                .sized(ButtonSize::Xs)
                                                .label(tr("链接", "Link"))
                                                .on_click(cx.listener(move |w, _, window, cx| {
                                                    w.link_unlinked_mention(link_id.clone(), tid.clone(), target.clone(), window, cx);
                                                })),
                                        ),
                                )
                                .child(div().text_size(px(12.)).text_color(color::muted_foreground()).child(m.snippet))
                        })),
                );
                col.into_any_element()
            }
            InspectorTab::Tags => {
                let mut col = div().flex().flex_col().gap(px(16.)).p(px(12.));
                col = col.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(color::muted_foreground())
                                .child(format!("{} ({})", tr("标签", "TAGS"), tags.len())),
                        )
                        .when(tags.is_empty(), |d| {
                            d.child(div().text_size(px(12.)).text_color(color::muted_foreground()).child(tr("暂无标签。", "No tags in this folder yet.")))
                        })
                        .children(tags.into_iter().enumerate().map(|(idx, (tag, docs))| {
                            let expanded = self.inspector.expanded_tag.as_deref() == Some(tag.as_str());
                            let t_toggle = tag.clone();
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .id(("insp-tag", idx))
                                        .px(px(8.))
                                        .py(px(6.))
                                        .rounded(px(6.))
                                        .cursor_pointer()
                                        .bg(if expanded { color::muted() } else { gpui::transparent_black() })
                                        .hover(|s| s.bg(color::muted()))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(div().text_size(px(13.)).text_color(color::foreground()).child(format!("#{tag}")))
                                        .child(div().text_size(px(11.)).text_color(color::muted_foreground()).child(docs.len().to_string()))
                                        .on_click(cx.listener(move |w, _, _, cx| {
                                            w.inspector.expanded_tag = if expanded { None } else { Some(t_toggle.clone()) };
                                            cx.notify();
                                        })),
                                )
                                .when(expanded, |d| {
                                    d.child(
                                        div().pl(px(12.)).flex().flex_col().gap(px(2.)).children(
                                            docs.into_iter().enumerate().map(|(didx, (doc_id, title))| {
                                                div()
                                                    .id(("insp-tag-doc", idx * 1000 + didx))
                                                    .px(px(8.))
                                                    .py(px(4.))
                                                    .rounded(px(4.))
                                                    .cursor_pointer()
                                                    .hover(|s| s.bg(color::muted()))
                                                    .text_size(px(12.))
                                                    .text_color(color::primary())
                                                    .child(title)
                                                    .on_click(cx.listener(move |w, _, window, cx| {
                                                        w.open(&doc_id, window, cx);
                                                    }))
                                            }),
                                        ),
                                    )
                                })
                        })),
                );

                col = col.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(color::muted_foreground())
                                .child(format!("{} ({})", tr("属性", "PROPERTIES"), props.len())),
                        )
                        .when(props.is_empty(), |d| {
                            d.child(div().text_size(px(12.)).text_color(color::muted_foreground()).child(tr("暂无 Front-matter 属性。", "No front-matter properties yet.")))
                        })
                        .children(props.into_iter().map(|(k, count)| {
                            div()
                                .px(px(8.))
                                .py(px(5.))
                                .rounded(px(6.))
                                .bg(color::muted())
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_size(px(12.)).text_color(color::foreground()).child(k))
                                .child(div().text_size(px(11.)).text_color(color::muted_foreground()).child(count.to_string()))
                        })),
                );
                col.into_any_element()
            }
        };

        Some(
            div()
                .id("inspector-panel")
                .w(px(300.))
                .flex_none()
                .h_full()
                .bg(Theme::bg_body())
                .border_l_1()
                .border_color(color::border())
                .flex()
                .flex_col()
                .child(header)
                .child(div().id("inspector-scroll").flex_1().min_h_0().overflow_y_scroll().child(body))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_first_unlinked_mention_and_skips_existing_wikilink() {
        let out = link_first_unlinked_in_text("See [[Rust]] and also Rust notes.", "Rust", "Rust").unwrap();
        assert_eq!(out, "See [[Rust]] and also [[Rust]] notes.");
    }

    #[test]
    fn extracts_snippet_case_insensitively() {
        let s = snippet_around("Hello world, this is a Kiku architecture note.", "kiku").unwrap();
        assert!(s.contains("Kiku architecture"));
    }
}
