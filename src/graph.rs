//! Interactive Knowledge Graph View (Global & Local 1-2 hop force-directed graph).

use crate::app::Workspace;
use crate::shell::View;
use crate::design::{Button, ButtonSize, color};
use crate::input::TextField;
use crate::l10n::tr;
use crate::theme::Theme;
use crate::ui::icon;
use fdl_core::store::Entry;
use gpui::*;
use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GraphScope {
    #[default]
    Global,
    Local(u8),
}

#[derive(Clone, Debug)]
pub struct GraphNode {
    pub id: String,
    pub title: String,
    pub rel: String,
    pub tags: Vec<String>,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub degree: usize,
}

#[derive(Clone, Debug)]
pub struct GraphEdge {
    pub a: usize,
    pub b: usize,
}

pub struct GraphState {
    pub scope: GraphScope,
    pub tag_filter: Option<String>,
    pub filter_field: Entity<TextField>,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub pan: Point<f32>,
    pub zoom: f32,
    pub hovered: Option<usize>,
    pub dragging_node: Option<usize>,
    pub drag_moved: bool,
    pub dragging_pan: Option<Point<Pixels>>,
    pub canvas_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub last_gen: u64,
    pub last_scope: GraphScope,
    pub last_center: Option<String>,
    pub last_tag: Option<String>,
    pub last_query: String,
}

pub fn build_graph(
    entries: &[Entry],
    scope: GraphScope,
    center_id: Option<&str>,
    tag_filter: Option<&str>,
    query: &str,
) -> (Vec<GraphNode>, Vec<GraphEdge>) {
    let q = query.trim().to_lowercase();
    let mut docs: Vec<&Entry> = entries
        .iter()
        .filter(|e| e.meta.folder.is_none() && e.meta.kind.is_doc())
        .filter(|e| match tag_filter {
            Some(t) => e.tags.iter().any(|et| et.eq_ignore_ascii_case(t)),
            None => true,
        })
        .filter(|e| {
            if q.is_empty() {
                true
            } else if let Some(tag_q) = q.strip_prefix('#') {
                e.tags.iter().any(|t| t.to_lowercase().contains(tag_q))
            } else {
                e.title.to_lowercase().contains(&q) || e.tags.iter().any(|t| t.to_lowercase().contains(&q))
            }
        })
        .collect();

    let doc_ids: HashSet<&str> = docs.iter().map(|e| e.id.as_str()).collect();
    if let GraphScope::Local(hops) = scope
        && let Some(cid) = center_id
        && doc_ids.contains(cid)
    {
        let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
        for e in &docs {
            for l in &e.links {
                if doc_ids.contains(l.target.as_str()) && l.target != e.id {
                    adj.entry(e.id.as_str()).or_default().push(l.target.as_str());
                    adj.entry(l.target.as_str()).or_default().push(e.id.as_str());
                }
            }
        }
        let mut keep: HashSet<&str> = HashSet::new();
        let mut queue = VecDeque::new();
        keep.insert(cid);
        queue.push_back((cid, 0u8));
        while let Some((u, d)) = queue.pop_front() {
            if d >= hops {
                continue;
            }
            if let Some(nbrs) = adj.get(u) {
                for &v in nbrs {
                    if keep.insert(v) {
                        queue.push_back((v, d + 1));
                    }
                }
            }
        }
        docs.retain(|e| keep.contains(e.id.as_str()));
    }

    let n = docs.len();
    let mut id_to_idx: HashMap<String, usize> = HashMap::with_capacity(n);
    let mut nodes = Vec::with_capacity(n);
    for (i, e) in docs.iter().enumerate() {
        let angle = (i as f32) * 2.399_963;
        let r = 28.0 * ((i + 1) as f32).sqrt();
        id_to_idx.insert(e.id.clone(), i);
        nodes.push(GraphNode {
            id: e.id.clone(),
            title: e.title.clone(),
            rel: e.meta.rel.clone(),
            tags: e.tags.clone(),
            x: r * angle.cos(),
            y: r * angle.sin(),
            vx: 0.,
            vy: 0.,
            degree: 0,
        });
    }

    let mut edges = Vec::new();
    let mut seen_edges = HashSet::new();
    for (a, e) in docs.iter().enumerate() {
        for l in &e.links {
            if let Some(&b) = id_to_idx.get(&l.target)
                && a != b
            {
                let key = if a < b { (a, b) } else { (b, a) };
                if seen_edges.insert(key) {
                    nodes[a].degree += 1;
                    nodes[b].degree += 1;
                    edges.push(GraphEdge { a, b });
                }
            }
        }
    }
    (nodes, edges)
}

impl GraphState {
    pub fn new(_window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let filter_field = cx.new(|cx| TextField::new(tr("筛选节点或标签…", "Filter nodes or #tag…"), cx));
        Self {
            scope: GraphScope::Global,
            tag_filter: None,
            filter_field,
            nodes: vec![],
            edges: vec![],
            pan: point(0., 0.),
            zoom: 1.0,
            hovered: None,
            dragging_node: None,
            drag_moved: false,
            dragging_pan: None,
            canvas_bounds: Rc::new(Cell::new(None)),
            last_gen: u64::MAX,
            last_scope: GraphScope::Global,
            last_center: None,
            last_tag: None,
            last_query: String::new(),
        }
    }

    pub fn rebuild(&mut self, entries: &[Entry], center_id: Option<&str>, query: &str) {
        let (nodes, edges) = build_graph(entries, self.scope, center_id, self.tag_filter.as_deref(), query);
        self.nodes = nodes;
        self.edges = edges;
        for _ in 0..90 {
            self.step_physics();
        }
        self.fit_to_view();
    }

    pub fn fit_to_view(&mut self) {
        if self.nodes.is_empty() {
            self.pan = point(0., 0.);
            self.zoom = 1.0;
            return;
        }
        let (mut min_x, mut max_x) = (f32::MAX, f32::MIN);
        let (mut min_y, mut max_y) = (f32::MAX, f32::MIN);
        for n in &self.nodes {
            min_x = min_x.min(n.x);
            max_x = max_x.max(n.x);
            min_y = min_y.min(n.y);
            max_y = max_y.max(n.y);
        }
        let span_x = (max_x - min_x).max(120.);
        let span_y = (max_y - min_y).max(120.);
        let (bw, bh) = self
            .canvas_bounds
            .get()
            .map(|b| (f32::from(b.size.width), f32::from(b.size.height)))
            .unwrap_or((860., 560.));
        let pad = 110.0;
        let zx = (bw - pad).max(200.) / span_x;
        let zy = (bh - pad).max(200.) / span_y;
        let z = zx.min(zy).clamp(0.25, 1.35);
        let mid_x = (min_x + max_x) * 0.5;
        let mid_y = (min_y + max_y) * 0.5;
        self.zoom = z;
        self.pan = point(-mid_x * z, -mid_y * z);
    }

    fn canvas_origin_center(&self, window: &Window, w_sidebar: f32) -> (f32, f32) {
        if let Some(b) = self.canvas_bounds.get() {
            (
                f32::from(b.origin.x) + f32::from(b.size.width) * 0.5,
                f32::from(b.origin.y) + f32::from(b.size.height) * 0.5,
            )
        } else {
            let vs = window.viewport_size();
            (
                w_sidebar + (f32::from(vs.width) - w_sidebar) * 0.5,
                crate::design::HEADER_H + (f32::from(vs.height) - crate::design::HEADER_H) * 0.5,
            )
        }
    }

    pub fn step_physics(&mut self) {
        let n = self.nodes.len();
        if n == 0 {
            return;
        }
        let repulsion = 2600.0f32;
        let spring_k = 0.035f32;
        let spring_len = 110.0f32;
        let gravity = 0.02f32;
        let damping = 0.82f32;

        for i in 0..n {
            if self.dragging_node == Some(i) {
                continue;
            }
            let mut fx = -self.nodes[i].x * gravity;
            let mut fy = -self.nodes[i].y * gravity;
            for j in 0..n {
                if i == j {
                    continue;
                }
                let dx = self.nodes[i].x - self.nodes[j].x;
                let dy = self.nodes[i].y - self.nodes[j].y;
                let dist2 = (dx * dx + dy * dy).max(25.0);
                let force = repulsion / dist2;
                let dist = dist2.sqrt();
                fx += (dx / dist) * force;
                fy += (dy / dist) * force;
            }
            self.nodes[i].vx = (self.nodes[i].vx + fx * 0.16) * damping;
            self.nodes[i].vy = (self.nodes[i].vy + fy * 0.16) * damping;
        }

        for e in &self.edges {
            let dx = self.nodes[e.b].x - self.nodes[e.a].x;
            let dy = self.nodes[e.b].y - self.nodes[e.a].y;
            let dist = (dx * dx + dy * dy).sqrt().max(1.0);
            let pull = (dist - spring_len) * spring_k;
            let fx = (dx / dist) * pull;
            let fy = (dy / dist) * pull;
            if self.dragging_node != Some(e.a) {
                self.nodes[e.a].vx += fx;
                self.nodes[e.a].vy += fy;
            }
            if self.dragging_node != Some(e.b) {
                self.nodes[e.b].vx -= fx;
                self.nodes[e.b].vy -= fy;
            }
        }

        for i in 0..n {
            if self.dragging_node == Some(i) {
                continue;
            }
            self.nodes[i].x += self.nodes[i].vx.clamp(-18., 18.);
            self.nodes[i].y += self.nodes[i].vy.clamp(-18., 18.);
        }
    }
}

impl Workspace {
    pub(crate) fn open_graph(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view = View::Graph;
        let generation = self.entries.generation();
        let center = self.current.clone();
        let query = self.graph.filter_field.read(cx).text.clone();
        self.graph.rebuild(&self.entries, center.as_deref(), &query);
        self.graph.last_gen = generation;
        self.graph.last_scope = self.graph.scope;
        self.graph.last_center = center;
        self.graph.last_tag = self.graph.tag_filter.clone();
        self.graph.last_query = query;
        let _ = window;
        cx.notify();
    }

    pub(crate) fn render_graph(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let generation = self.entries.generation();
        let center = self.current.clone();
        let query = self.graph.filter_field.read(cx).text.clone();
        if self.graph.last_gen != generation
            || self.graph.last_scope != self.graph.scope
            || self.graph.last_center != center
            || self.graph.last_tag != self.graph.tag_filter
            || self.graph.last_query != query
        {
            self.graph.rebuild(&self.entries, center.as_deref(), &query);
            self.graph.last_gen = generation;
            self.graph.last_scope = self.graph.scope;
            self.graph.last_center = center.clone();
            self.graph.last_tag = self.graph.tag_filter.clone();
            self.graph.last_query = query;
        }

        let scope_btn = |id: &'static str, label: &'static str, active: bool, scope: GraphScope| {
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
                    w.graph.scope = scope;
                    cx.notify();
                }))
        };

        let toolbar = div()
            .h(px(crate::design::HEADER_H))
            .px(px(16.))
            .border_b_1()
            .border_color(color::border())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(icon("graph", 16., color::primary()))
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(tr("知识图谱", "Knowledge Graph")))
                    .child(div().text_size(px(12.)).text_color(color::muted_foreground()).child(format!(
                        "{} {} · {} {}",
                        self.graph.nodes.len(),
                        tr("个节点", "nodes"),
                        self.graph.edges.len(),
                        tr("条连接", "links")
                    ))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().w(px(180.)).child(self.graph.filter_field.clone()))
                    .child(scope_btn("graph-global", tr("全局", "Global"), self.graph.scope == GraphScope::Global, GraphScope::Global))
                    .child(scope_btn("graph-local-1", tr("局部 1跳", "Local 1-hop"), self.graph.scope == GraphScope::Local(1), GraphScope::Local(1)))
                    .child(scope_btn("graph-local-2", tr("局部 2跳", "Local 2-hop"), self.graph.scope == GraphScope::Local(2), GraphScope::Local(2)))
                    .child(Button::outline("graph-zoom-out").sized(ButtonSize::Xs).label("−").on_click(cx.listener(|w, _, _, cx| {
                        w.graph.zoom = (w.graph.zoom * 0.8).clamp(0.15, 4.0);
                        cx.notify();
                    })))
                    .child(
                        div()
                            .min_w(px(38.))
                            .text_center()
                            .text_size(px(11.5))
                            .text_color(color::muted_foreground())
                            .child(format!("{}%", (self.graph.zoom * 100.0).round() as i32)),
                    )
                    .child(Button::outline("graph-zoom-in").sized(ButtonSize::Xs).label("+").on_click(cx.listener(|w, _, _, cx| {
                        w.graph.zoom = (w.graph.zoom * 1.25).clamp(0.15, 4.0);
                        cx.notify();
                    })))
                    .child(Button::outline("graph-fit").sized(ButtonSize::Xs).label(tr("重置", "Fit")).on_click(cx.listener(|w, _, _, cx| {
                        w.graph.fit_to_view();
                        cx.notify();
                    }))),
            );

        let nodes_snap = self.graph.nodes.clone();
        let edges_snap = self.graph.edges.clone();
        let pan = self.graph.pan;
        let zoom = self.graph.zoom;
        let hovered = self.graph.hovered;
        let active_id = self.current.clone();

        let ws_entity = cx.entity().downgrade();
        let ws_click = ws_entity.clone();
        let ws_move = ws_entity.clone();
        let ws_up = ws_entity.clone();
        let ws_wheel = ws_entity.clone();

        let canvas_bounds_cell = self.graph.canvas_bounds.clone();
        let graph_canvas = div()
            .id("graph-canvas")
            .relative()
            .flex_1()
            .min_h_0()
            .bg(Theme::bg_body())
            .overflow_hidden()
            .child(
                canvas(
                    move |bounds, _, _| {
                        canvas_bounds_cell.set(Some(bounds));
                        bounds
                    },
                    move |bounds, _, window, cx| {
                        let cx_center = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5 + pan.x;
                        let cy_center = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5 + pan.y;
                        let screen_pos = |nx: f32, ny: f32| -> Point<Pixels> {
                            point(px(cx_center + nx * zoom), px(cy_center + ny * zoom))
                        };

                        let edge_color = color::border();
                        let active_edge_color = color::primary();
                        for e in &edges_snap {
                            let pa = screen_pos(nodes_snap[e.a].x, nodes_snap[e.a].y);
                            let pb = screen_pos(nodes_snap[e.b].x, nodes_snap[e.b].y);
                            let hi = hovered == Some(e.a) || hovered == Some(e.b);
                            let mut pb_path = PathBuilder::stroke(px(if hi { 2.0 } else { 1.0 }));
                            pb_path.move_to(pa);
                            pb_path.line_to(pb);
                            if let Ok(path) = pb_path.build() {
                                window.paint_path(path, if hi { active_edge_color } else { edge_color });
                            }
                        }

                        for (idx, node) in nodes_snap.iter().enumerate() {
                            let p = screen_pos(node.x, node.y);
                            let r = (5.0 + (node.degree as f32).sqrt() * 2.5) * zoom.clamp(0.55, 1.5);
                            let is_active = active_id.as_deref() == Some(node.id.as_str());
                            let is_hover = hovered == Some(idx);
                            let fill = if is_active || is_hover { color::primary() } else { color::muted_foreground() };
                            let b = Bounds::new(point(p.x - px(r), p.y - px(r)), size(px(r * 2.), px(r * 2.)));
                            window.paint_quad(gpui::fill(b, fill).corner_radii(px(r)));

                            if zoom >= 0.55 || is_hover || is_active {
                                let label: SharedString = node.title.clone().into();
                                let font = window.text_style().font();
                                let run = TextRun {
                                    len: label.len(),
                                    font,
                                    color: if is_active || is_hover { color::foreground() } else { color::muted_foreground() },
                                    background_color: None,
                                    underline: None,
                                    strikethrough: None,
                                };
                                let shaped = window.text_system().shape_line(label, px(11.), &[run], None);
                                let _ = shaped.paint(point(p.x + px(r + 5.), p.y - px(6.)), px(14.), TextAlign::Left, None, window, cx);
                            }
                        }
                    },
                )
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(12.))
                    .left(px(12.))
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .bg(color::muted())
                    .border_1()
                    .border_color(color::border())
                    .text_size(px(11.))
                    .text_color(color::muted_foreground())
                    .child(tr("拖拽空白处平移 · 滚轮缩放 · 点击节点打开", "Drag to pan · Scroll to zoom · Click node to open")),
            )
            .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
                let pos = ev.position;
                let _ = ws_click.update(cx, |w, cx| {
                    let sw = if w.sidebar_open { w.sidebar_w(window) } else { 0. };
                    let (ox, oy) = w.graph.canvas_origin_center(window, sw);
                    let cx_center = ox + w.graph.pan.x;
                    let cy_center = oy + w.graph.pan.y;
                    let hit = w.graph.nodes.iter().enumerate().find(|(_, n)| {
                        let sx = cx_center + n.x * w.graph.zoom;
                        let sy = cy_center + n.y * w.graph.zoom;
                        let dx = f32::from(pos.x) - sx;
                        let dy = f32::from(pos.y) - sy;
                        let r = (7.0 + (n.degree as f32).sqrt() * 2.5) * w.graph.zoom.clamp(0.55, 1.5);
                        dx * dx + dy * dy <= (r + 5.) * (r + 5.)
                    }).map(|(i, _)| i);
                    w.graph.drag_moved = false;
                    if let Some(idx) = hit {
                        w.graph.dragging_node = Some(idx);
                    } else {
                        w.graph.dragging_pan = Some(pos);
                    }
                    cx.notify();
                });
            })
            .on_mouse_move(move |ev: &MouseMoveEvent, window, cx| {
                let pos = ev.position;
                let _ = ws_move.update(cx, |w, cx| {
                    let sw = if w.sidebar_open { w.sidebar_w(window) } else { 0. };
                    let (ox, oy) = w.graph.canvas_origin_center(window, sw);
                    let cx_center = ox + w.graph.pan.x;
                    let cy_center = oy + w.graph.pan.y;
                    if let Some(idx) = w.graph.dragging_node {
                        w.graph.drag_moved = true;
                        if let Some(n) = w.graph.nodes.get_mut(idx) {
                            n.x = (f32::from(pos.x) - cx_center) / w.graph.zoom;
                            n.y = (f32::from(pos.y) - cy_center) / w.graph.zoom;
                        }
                        cx.notify();
                    } else if let Some(prev) = w.graph.dragging_pan {
                        w.graph.pan.x += f32::from(pos.x - prev.x);
                        w.graph.pan.y += f32::from(pos.y - prev.y);
                        w.graph.dragging_pan = Some(pos);
                        cx.notify();
                    } else {
                        let hit = w.graph.nodes.iter().enumerate().find(|(_, n)| {
                            let sx = cx_center + n.x * w.graph.zoom;
                            let sy = cy_center + n.y * w.graph.zoom;
                            let dx = f32::from(pos.x) - sx;
                            let dy = f32::from(pos.y) - sy;
                            let r = (7.0 + (n.degree as f32).sqrt() * 2.5) * w.graph.zoom.clamp(0.55, 1.5);
                            dx * dx + dy * dy <= (r + 5.) * (r + 5.)
                        }).map(|(i, _)| i);
                        if hit != w.graph.hovered {
                            w.graph.hovered = hit;
                            cx.notify();
                        }
                    }
                });
            })
            .on_mouse_up(MouseButton::Left, move |ev: &MouseUpEvent, window, cx| {
                let _ = ws_up.update(cx, |w, cx| {
                    if let Some(idx) = w.graph.dragging_node.take()
                        && !w.graph.drag_moved
                        && ev.click_count >= 1
                        && let Some(node) = w.graph.nodes.get(idx).cloned()
                    {
                        w.open(&node.id, window, cx);
                    }
                    w.graph.drag_moved = false;
                    w.graph.dragging_pan = None;
                    cx.notify();
                });
            })
            .on_scroll(move |ev: &ScrollEvent, window, cx| {
                let dy = f32::from(ev.delta.pixel_delta(px(20.)).y);
                if dy.abs() < 0.01 {
                    return;
                }
                let pos = ev.position;
                let _ = ws_wheel.update(cx, |w, cx| {
                    let sw = if w.sidebar_open { w.sidebar_w(window) } else { 0. };
                    let (ox, oy) = w.graph.canvas_origin_center(window, sw);
                    let old_zoom = w.graph.zoom;
                    let factor = (1.0 + dy.clamp(-40., 40.) * 0.005).clamp(0.85, 1.18);
                    let new_zoom = (old_zoom * factor).clamp(0.15, 4.0);
                    let wx = (f32::from(pos.x) - (ox + w.graph.pan.x)) / old_zoom;
                    let wy = (f32::from(pos.y) - (oy + w.graph.pan.y)) / old_zoom;
                    w.graph.zoom = new_zoom;
                    w.graph.pan.x = f32::from(pos.x) - ox - wx * new_zoom;
                    w.graph.pan.y = f32::from(pos.y) - oy - wy * new_zoom;
                    cx.notify();
                });
            });

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(Theme::bg_body())
            .child(toolbar)
            .child(graph_canvas)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdl_core::model::DocLink;
    use fdl_core::store::{DocKind, Meta};

    fn fake_entry(id: &str, title: &str, links: Vec<&str>) -> Entry {
        Entry {
            id: id.into(),
            meta: Meta {
                id: id.into(),
                rel: format!("{title}.md"),
                kind: DocKind::Doc,
                markdown: true,
                folder: None,
                parent: None,
                order: 0,
                pin: None,
                folder_sort: None,
                folder_view: None,
            },
            title: title.into(),
            icon: None,
            body: Default::default(),
            props: None,
            reminders: vec![],
            links: links.into_iter().map(|t| DocLink { target: t.into(), label: t.into() }).collect(),
            note: None,
            top: String::new(),
            tags: vec![],
            aliases: vec![],
        }
    }

    #[test]
    fn local_graph_filters_by_hop_distance() {
        let entries = vec![
            fake_entry("a", "A", vec!["b"]),
            fake_entry("b", "B", vec!["c"]),
            fake_entry("c", "C", vec!["d"]),
            fake_entry("d", "D", vec![]),
        ];
        let (nodes1, _) = build_graph(&entries, GraphScope::Local(1), Some("a"), None, "");
        assert_eq!(nodes1.len(), 2); // A and B
        let (nodes2, _) = build_graph(&entries, GraphScope::Local(2), Some("a"), None, "");
        assert_eq!(nodes2.len(), 3); // A, B, and C
    }
}
