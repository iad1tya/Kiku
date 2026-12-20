//! Interactive Knowledge Graph View (Global & Local 1-2 hop force-directed graph)
//! with continuous physics settling, neighbor hover focus, tooltip cards,
//! folder color-coding, directed link arrows, shared-tag edges, orphan filtering,
//! boards/tables inclusion, force parameter controls, and an Inspector Local Graph pane.

use crate::app::Workspace;
use crate::design::{Button, ButtonSize, color};
use crate::input::TextField;
use crate::l10n::tr;
use crate::shell::View;
use crate::theme::Theme;
use crate::ui::icon;
use fdl_core::doc_kind::DocKind;
use fdl_core::store::Entry;
use gpui::{prelude::FluentBuilder, *};
use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GraphScope {
    #[default]
    Global,
    Local(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeKind {
    Link,
    Tag,
}

#[derive(Clone, Debug)]
pub struct GraphNode {
    pub id: String,
    pub title: String,
    pub rel: String,
    pub top: String,
    pub kind: DocKind,
    pub tags: Vec<String>,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub degree: usize,
    pub in_deg: usize,
    pub out_deg: usize,
}

#[derive(Clone, Debug)]
pub struct GraphEdge {
    pub a: usize,
    pub b: usize,
    pub kind: EdgeKind,
}

#[derive(Clone, Copy, Debug)]
pub struct GraphOptions {
    pub show_non_docs: bool,
    pub show_tag_edges: bool,
    pub hide_orphans: bool,
    pub show_arrows: bool,
    pub color_by_folder: bool,
    pub repulsion: f32,
    pub spring_len: f32,
    pub gravity: f32,
}

impl Default for GraphOptions {
    fn default() -> Self {
        Self {
            show_non_docs: true,
            show_tag_edges: false,
            hide_orphans: false,
            show_arrows: true,
            color_by_folder: true,
            repulsion: 2800.0,
            spring_len: 115.0,
            gravity: 0.022,
        }
    }
}

pub struct GraphState {
    pub scope: GraphScope,
    pub tag_filter: Option<String>,
    pub filter_field: Entity<TextField>,
    pub options: GraphOptions,
    pub controls_open: bool,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub pan: Point<f32>,
    pub zoom: f32,
    pub hovered: Option<usize>,
    pub hover_pos: Point<Pixels>,
    pub dragging_node: Option<usize>,
    pub drag_start: Option<Point<Pixels>>,
    pub drag_moved: bool,
    pub dragging_pan: Option<Point<Pixels>>,
    pub canvas_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub settle_frames: u32,
    pub last_gen: u64,
    pub last_scope: GraphScope,
    pub last_center: Option<String>,
    pub last_tag: Option<String>,
    pub last_query: String,
    pub last_opts_key: u64,
}

fn opts_key(o: &GraphOptions) -> u64 {
    let mut k = 0u64;
    if o.show_non_docs { k |= 1; }
    if o.show_tag_edges { k |= 2; }
    if o.hide_orphans { k |= 4; }
    k
}

/// Deterministic, cohesive purple palette for Knowledge Graph nodes.
fn folder_color(folder: &str) -> Hsla {
    if folder.is_empty() {
        return rgb(0xa78bfa).into();
    }
    const PALETTE: [u32; 6] = [
        0xa78bfa, // soft purple
        0x8b5cf6, // violet
        0xc084fc, // lavender
        0x818cf8, // indigo-violet
        0x7c3aed, // deep purple
        0xd8b4fe, // light lilac
    ];
    let mut h: u32 = 2166136261;
    for b in folder.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    rgb(PALETTE[(h as usize) % PALETTE.len()]).into()
}

fn accent_blue() -> Hsla {
    rgb(0xa78bfa).into()
}

fn kind_label(kind: DocKind) -> &'static str {
    match kind {
        DocKind::Board => "Board",
        DocKind::Table => "Database",
        _ => "Note",
    }
}

pub fn build_graph(
    entries: &[Entry],
    scope: GraphScope,
    center_id: Option<&str>,
    tag_filter: Option<&str>,
    query: &str,
) -> (Vec<GraphNode>, Vec<GraphEdge>) {
    build_graph_with_opts(entries, scope, center_id, tag_filter, query, &GraphOptions::default())
}

pub fn build_graph_with_opts(
    entries: &[Entry],
    scope: GraphScope,
    center_id: Option<&str>,
    tag_filter: Option<&str>,
    query: &str,
    opts: &GraphOptions,
) -> (Vec<GraphNode>, Vec<GraphEdge>) {
    let q = query.trim().to_lowercase();
    let mut docs: Vec<&Entry> = entries
        .iter()
        .filter(|e| {
            e.meta.folder.is_none()
                && (e.meta.kind.is_doc()
                    || (opts.show_non_docs && matches!(e.meta.kind, DocKind::Board | DocKind::Table)))
        })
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
                e.title.to_lowercase().contains(&q)
                    || e.tags.iter().any(|t| t.to_lowercase().contains(&q))
                    || e.meta.rel.to_lowercase().contains(&q)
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
        let top = if !e.top.is_empty() {
            e.top.clone()
        } else {
            e.meta.rel.split('/').next().unwrap_or("").to_string()
        };
        nodes.push(GraphNode {
            id: e.id.clone(),
            title: e.title.clone(),
            rel: e.meta.rel.clone(),
            top,
            kind: e.meta.kind,
            tags: e.tags.clone(),
            x: r * angle.cos(),
            y: r * angle.sin(),
            vx: 0.,
            vy: 0.,
            degree: 0,
            in_deg: 0,
            out_deg: 0,
        });
    }

    let mut edges = Vec::new();
    let mut seen_link_edges = HashSet::new();
    for (a, e) in docs.iter().enumerate() {
        for l in &e.links {
            if let Some(&b) = id_to_idx.get(&l.target)
                && a != b
                && seen_link_edges.insert((a, b))
            {
                nodes[a].out_deg += 1;
                nodes[b].in_deg += 1;
                nodes[a].degree += 1;
                nodes[b].degree += 1;
                edges.push(GraphEdge { a, b, kind: EdgeKind::Link });
            }
        }
    }

    if opts.show_tag_edges {
        let mut by_tag: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, n) in nodes.iter().enumerate() {
            for t in &n.tags {
                let key = t.to_lowercase();
                by_tag.entry(key).or_default().push(idx);
            }
        }
        let mut seen_tag_edges = HashSet::new();
        for members in by_tag.values() {
            if members.len() < 2 || members.len() > 25 {
                continue;
            }
            for i in 0..members.len() {
                for j in (i + 1)..members.len() {
                    let (a, b) = (members[i].min(members[j]), members[i].max(members[j]));
                    if !seen_link_edges.contains(&(a, b))
                        && !seen_link_edges.contains(&(b, a))
                        && seen_tag_edges.insert((a, b))
                    {
                        nodes[a].degree += 1;
                        nodes[b].degree += 1;
                        edges.push(GraphEdge { a, b, kind: EdgeKind::Tag });
                    }
                }
            }
        }
    }

    if opts.hide_orphans {
        let keep_idx: Vec<usize> = nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.degree > 0 || center_id == Some(node.id.as_str()))
            .map(|(i, _)| i)
            .collect();
        if keep_idx.len() < nodes.len() {
            let mut remap: HashMap<usize, usize> = HashMap::with_capacity(keep_idx.len());
            let mut new_nodes = Vec::with_capacity(keep_idx.len());
            for (ni, &oi) in keep_idx.iter().enumerate() {
                remap.insert(oi, ni);
                new_nodes.push(nodes[oi].clone());
            }
            let new_edges = edges
                .into_iter()
                .filter_map(|e| Some(GraphEdge { a: *remap.get(&e.a)?, b: *remap.get(&e.b)?, kind: e.kind }))
                .collect();
            return (new_nodes, new_edges);
        }
    }

    (nodes, edges)
}

fn neighbor_set(edges: &[GraphEdge], center: usize) -> HashSet<usize> {
    let mut s = HashSet::new();
    s.insert(center);
    for e in edges {
        if e.a == center {
            s.insert(e.b);
        } else if e.b == center {
            s.insert(e.a);
        }
    }
    s
}

impl GraphState {
    pub fn new(_window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let filter_field = cx.new(|cx| TextField::new(tr("筛选节点或标签…", "Filter nodes or #tag…"), cx));
        let options = GraphOptions::default();
        let last_opts_key = opts_key(&options);
        Self {
            scope: GraphScope::Global,
            tag_filter: None,
            filter_field,
            options,
            controls_open: false,
            nodes: vec![],
            edges: vec![],
            pan: point(0., 0.),
            zoom: 1.0,
            hovered: None,
            hover_pos: point(px(0.), px(0.)),
            dragging_node: None,
            drag_start: None,
            drag_moved: false,
            dragging_pan: None,
            canvas_bounds: Rc::new(Cell::new(None)),
            settle_frames: 0,
            last_gen: u64::MAX,
            last_scope: GraphScope::Global,
            last_center: None,
            last_tag: None,
            last_query: String::new(),
            last_opts_key,
        }
    }

    pub fn rebuild(&mut self, entries: &[Entry], center_id: Option<&str>, query: &str) {
        let (nodes, edges) = build_graph_with_opts(
            entries,
            self.scope,
            center_id,
            self.tag_filter.as_deref(),
            query,
            &self.options,
        );
        self.nodes = nodes;
        self.edges = edges;
        for _ in 0..140 {
            if self.step_physics() < 0.05 {
                break;
            }
        }
        self.settle_frames = 0;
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

    /// Runs one force-directed tick and returns the total kinetic energy.
    pub fn step_physics(&mut self) -> f32 {
        let n = self.nodes.len();
        if n == 0 {
            return 0.;
        }
        let repulsion = self.options.repulsion;
        let spring_k = 0.036f32;
        let spring_len = self.options.spring_len;
        let gravity = self.options.gravity;
        let damping = 0.72f32;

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
                let dist2 = (dx * dx + dy * dy).max(400.0);
                let force = repulsion / dist2;
                let dist = dist2.sqrt();
                fx += (dx / dist) * force;
                fy += (dy / dist) * force;
            }
            self.nodes[i].vx = (self.nodes[i].vx + fx * 0.14) * damping;
            self.nodes[i].vy = (self.nodes[i].vy + fy * 0.14) * damping;
        }

        for e in &self.edges {
            let dx = self.nodes[e.b].x - self.nodes[e.a].x;
            let dy = self.nodes[e.b].y - self.nodes[e.a].y;
            let dist = (dx * dx + dy * dy).sqrt().max(1.0);
            let k = if e.kind == EdgeKind::Tag { spring_k * 0.35 } else { spring_k };
            let target = if e.kind == EdgeKind::Tag { spring_len * 1.4 } else { spring_len };
            let pull = (dist - target) * k;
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

        let mut energy = 0.0f32;
        for i in 0..n {
            if self.dragging_node == Some(i) {
                continue;
            }
            let dx = self.nodes[i].vx.clamp(-18., 18.);
            let dy = self.nodes[i].vy.clamp(-18., 18.);
            self.nodes[i].x += dx;
            self.nodes[i].y += dy;
            energy += dx * dx + dy * dy;
        }
        energy
    }
}

fn draw_arrow(window: &mut Window, pa: Point<Pixels>, pb: Point<Pixels>, radius: f32, col: Hsla) {
    let dx = f32::from(pb.x - pa.x);
    let dy = f32::from(pb.y - pa.y);
    let len = (dx * dx + dy * dy).sqrt();
    if len < radius + 14. {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let tip = point(pb.x - px(ux * (radius + 2.)), pb.y - px(uy * (radius + 2.)));
    let size = 6.5;
    let left = point(
        tip.x - px(ux * size - uy * (size * 0.55)),
        tip.y - px(uy * size + ux * (size * 0.55)),
    );
    let right = point(
        tip.x - px(ux * size + uy * (size * 0.55)),
        tip.y - px(uy * size - ux * (size * 0.55)),
    );
    let mut path = PathBuilder::stroke(px(1.2));
    path.move_to(left);
    path.line_to(tip);
    path.line_to(right);
    if let Ok(p) = path.build() {
        window.paint_path(p, col);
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
        self.graph.last_opts_key = opts_key(&self.graph.options);
        let _ = window;
        cx.notify();
    }

    /// Compact 1-hop Local Graph widget embedded inside the right-hand Inspector pane.
    pub(crate) fn render_local_graph_pane(&self, cx: &mut Context<Self>) -> AnyElement {
        let center_id = self.current.clone();
        let opts = GraphOptions {
            show_non_docs: true,
            show_tag_edges: false,
            hide_orphans: false,
            show_arrows: true,
            color_by_folder: true,
            repulsion: 1800.,
            spring_len: 75.,
            gravity: 0.04,
        };
        let (mut nodes, edges) = build_graph_with_opts(
            &self.entries,
            GraphScope::Local(1),
            center_id.as_deref(),
            None,
            "",
            &opts,
        );
        // Settle quickly for the compact pane.
        for _ in 0..55 {
            let n = nodes.len();
            for i in 0..n {
                let mut fx = -nodes[i].x * opts.gravity;
                let mut fy = -nodes[i].y * opts.gravity;
                for j in 0..n {
                    if i == j { continue; }
                    let dx = nodes[i].x - nodes[j].x;
                    let dy = nodes[i].y - nodes[j].y;
                    let d2 = (dx * dx + dy * dy).max(25.0);
                    let d = d2.sqrt();
                    let f = opts.repulsion / d2;
                    fx += (dx / d) * f;
                    fy += (dy / d) * f;
                }
                nodes[i].vx = (nodes[i].vx + fx * 0.16) * 0.8;
                nodes[i].vy = (nodes[i].vy + fy * 0.16) * 0.8;
            }
            for e in &edges {
                let dx = nodes[e.b].x - nodes[e.a].x;
                let dy = nodes[e.b].y - nodes[e.a].y;
                let d = (dx * dx + dy * dy).sqrt().max(1.0);
                let pull = (d - opts.spring_len) * 0.045;
                let (fx, fy) = ((dx / d) * pull, (dy / d) * pull);
                nodes[e.a].vx += fx;
                nodes[e.a].vy += fy;
                nodes[e.b].vx -= fx;
                nodes[e.b].vy -= fy;
            }
            for node in &mut nodes {
                node.x += node.vx.clamp(-14., 14.);
                node.y += node.vy.clamp(-14., 14.);
            }
        }
        let nodes_snap = nodes.clone();
        let edges_snap = edges.clone();
        let active_id = center_id.clone();

        let (mut min_x, mut max_x, mut min_y, mut max_y) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for n in &nodes_snap {
            min_x = min_x.min(n.x);
            max_x = max_x.max(n.x);
            min_y = min_y.min(n.y);
            max_y = max_y.max(n.y);
        }
        let (mid_x, mid_y) = if nodes_snap.is_empty() { (0., 0.) } else { ((min_x + max_x) * 0.5, (min_y + max_y) * 0.5) };
        let span = (max_x - min_x).max(max_y - min_y).max(120.);
        let zoom = (210. / span).clamp(0.4, 1.15);

        let local_nodes = nodes_snap.clone();
        let ws_open = cx.entity().downgrade();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(color::muted_foreground())
                            .child(format!("{} {} · {} {}", nodes_snap.len(), tr("节点", "nodes"), edges_snap.len(), tr("连接", "links"))),
                    )
                    .child(
                        Button::outline("local-graph-expand")
                            .sized(ButtonSize::Xs)
                            .label(tr("展开图谱", "Open Full"))
                            .on_click(cx.listener(|w, _, window, cx| w.open_graph(window, cx))),
                    ),
            )
            .child(
                div()
                    .id("local-graph-box")
                    .relative()
                    .h(px(260.))
                    .w_full()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(color::border())
                    .bg(Theme::bg_body())
                    .overflow_hidden()
                    .child(
                        canvas(
                            |b, _, _| b,
                            move |bounds, _, window, cx| {
                                let cx0 = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
                                let cy0 = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
                                let sp = |nx: f32, ny: f32| point(px(cx0 + (nx - mid_x) * zoom), px(cy0 + (ny - mid_y) * zoom));
                                for e in &edges_snap {
                                    let pa = sp(nodes_snap[e.a].x, nodes_snap[e.a].y);
                                    let pb = sp(nodes_snap[e.b].x, nodes_snap[e.b].y);
                                    let mut p = PathBuilder::stroke(px(1.2));
                                    p.move_to(pa);
                                    p.line_to(pb);
                                    if let Ok(built) = p.build() {
                                        window.paint_path(built, color::border());
                                    }
                                    draw_arrow(window, pa, pb, 6.0, color::muted_foreground().opacity(0.65));
                                }
                                for n in &nodes_snap {
                                    let p = sp(n.x, n.y);
                                    let active = active_id.as_deref() == Some(n.id.as_str());
                                    let r = if active { 7.5 } else { 5.5 };
                                    let fill = if active { accent_blue() } else { folder_color(&n.top) };
                                    let b = Bounds::new(point(p.x - px(r), p.y - px(r)), size(px(r * 2.), px(r * 2.)));
                                    window.paint_quad(gpui::fill(b, fill).corner_radii(px(r)));
                                    let label: SharedString = n.title.clone().into();
                                    let run = TextRun {
                                        len: label.len(),
                                        font: window.text_style().font(),
                                        color: if active { color::foreground() } else { color::muted_foreground() },
                                        background_color: None,
                                        underline: None,
                                        strikethrough: None,
                                    };
                                    let shaped = window.text_system().shape_line(label, px(10.5), &[run], None);
                                    let _ = shaped.paint(point(p.x + px(r + 4.), p.y - px(6.)), px(12.), TextAlign::Left, None, window, cx);
                                }
                            },
                        )
                        .size_full(),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(local_nodes.into_iter().map(|n| {
                        let id = n.id.clone();
                        let ws = ws_open.clone();
                        let is_cur = self.current.as_deref() == Some(n.id.as_str());
                        div()
                            .id(SharedString::from(format!("lg-item-{}", n.id)))
                            .px(px(8.))
                            .py(px(5.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .bg(if is_cur { color::muted() } else { gpui::transparent_black() })
                            .hover(|s| s.bg(color::muted()))
                            .child(div().size(px(8.)).rounded_full().bg(if is_cur { accent_blue() } else { folder_color(&n.top) }))
                            .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(color::foreground()).child(n.title))
                            .child(div().text_size(px(10.5)).text_color(color::muted_foreground()).child(format!("{} / {}", n.in_deg, n.out_deg)))
                            .on_click(move |_, window, cx| {
                                let _ = ws.update(cx, |w, cx| w.open(&id, window, cx));
                            })
                    })),
            )
            .into_any_element()
    }

    pub(crate) fn render_graph(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let generation = self.entries.generation();
        let center = self.current.clone();
        let query = self.graph.filter_field.read(cx).text.clone();
        let ok = opts_key(&self.graph.options);
        if self.graph.last_gen != generation
            || self.graph.last_scope != self.graph.scope
            || self.graph.last_center != center
            || self.graph.last_tag != self.graph.tag_filter
            || self.graph.last_query != query
            || self.graph.last_opts_key != ok
        {
            self.graph.rebuild(&self.entries, center.as_deref(), &query);
            self.graph.last_gen = generation;
            self.graph.last_scope = self.graph.scope;
            self.graph.last_center = center.clone();
            self.graph.last_tag = self.graph.tag_filter.clone();
            self.graph.last_query = query;
            self.graph.last_opts_key = ok;
        }

        // Smooth continuous physics settling via animation frames.
        if self.graph.settle_frames > 0 && self.graph.dragging_pan.is_none() {
            let energy = self.graph.step_physics();
            if energy < 0.08 {
                self.graph.settle_frames = 0;
            } else {
                self.graph.settle_frames -= 1;
                window.request_animation_frame();
            }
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
                    .child(icon("graph", 16., accent_blue()))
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
                    .child(div().w(px(170.)).child(self.graph.filter_field.clone()))
                    .child(scope_btn("graph-global", tr("全局", "Global"), self.graph.scope == GraphScope::Global, GraphScope::Global))
                    .child(scope_btn("graph-local-1", tr("局部 1跳", "1-hop"), self.graph.scope == GraphScope::Local(1), GraphScope::Local(1)))
                    .child(scope_btn("graph-local-2", tr("局部 2跳", "2-hop"), self.graph.scope == GraphScope::Local(2), GraphScope::Local(2)))
                    .child(Button::outline("graph-controls").sized(ButtonSize::Xs).label(tr("选项", "Controls")).selected(self.graph.controls_open).on_click(cx.listener(|w, _, _, cx| {
                        w.graph.controls_open = !w.graph.controls_open;
                        cx.notify();
                    })))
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
        let opts = self.graph.options;
        let neighbors = hovered.map(|h| neighbor_set(&edges_snap, h));
        let hover_node = hovered.and_then(|h| self.graph.nodes.get(h).cloned());

        let ws_entity = cx.entity().downgrade();
        let ws_click = ws_entity.clone();
        let ws_move = ws_entity.clone();
        let ws_up = ws_entity.clone();
        let ws_wheel = ws_entity.clone();

        let toggle_row = |id: &'static str, label: &'static str, on: bool, f: fn(&mut GraphOptions)| {
            div()
                .id(id)
                .px(px(8.))
                .py(px(4.))
                .rounded(px(5.))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .hover(|s| s.bg(color::muted()))
                .child(div().text_size(px(12.)).text_color(color::foreground()).child(label))
                .child(div().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(if on { accent_blue() } else { color::muted_foreground() }).child(if on { "ON" } else { "OFF" }))
                .on_click(cx.listener(move |w, _, _, cx| {
                    f(&mut w.graph.options);
                    w.graph.settle_frames = 70;
                    cx.notify();
                }))
        };

        let stepper = |id_m: &'static str, id_p: &'static str, label: &'static str, val: String, minus: fn(&mut GraphOptions), plus: fn(&mut GraphOptions)| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .px(px(8.))
                .py(px(3.))
                .child(div().text_size(px(12.)).text_color(color::foreground()).child(label))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(Button::outline(id_m).sized(ButtonSize::Xs).label("−").on_click(cx.listener(move |w, _, _, cx| {
                            minus(&mut w.graph.options);
                            w.graph.settle_frames = 80;
                            cx.notify();
                        })))
                        .child(div().min_w(px(44.)).text_center().text_size(px(11.)).text_color(color::muted_foreground()).child(val))
                        .child(Button::outline(id_p).sized(ButtonSize::Xs).label("+").on_click(cx.listener(move |w, _, _, cx| {
                            plus(&mut w.graph.options);
                            w.graph.settle_frames = 80;
                            cx.notify();
                        }))),
                )
        };

        let controls_panel = self.graph.controls_open.then(|| {
            div()
                .absolute()
                .top(px(12.))
                .right(px(12.))
                .w(px(230.))
                .p(px(10.))
                .rounded(px(10.))
                .bg(color::popover())
                .border_1()
                .border_color(color::border())
                .shadow(crate::design::shadow::popover())
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(div().px(px(8.)).pb(px(2.)).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(color::muted_foreground()).child(tr("显示", "DISPLAY")))
                .child(toggle_row("g-opt-nondoc", tr("画板和数据库", "Boards & Databases"), opts.show_non_docs, |o| o.show_non_docs = !o.show_non_docs))
                .child(toggle_row("g-opt-tags", tr("共享标签连线", "Shared #tag links"), opts.show_tag_edges, |o| o.show_tag_edges = !o.show_tag_edges))
                .child(toggle_row("g-opt-arrows", tr("方向箭头", "Link arrows"), opts.show_arrows, |o| o.show_arrows = !o.show_arrows))
                .child(toggle_row("g-opt-orphans", tr("隐藏孤立节点", "Hide orphans"), opts.hide_orphans, |o| o.hide_orphans = !o.hide_orphans))
                .child(toggle_row("g-opt-color", tr("按文件夹着色", "Color by folder"), opts.color_by_folder, |o| o.color_by_folder = !o.color_by_folder))
                .child(div().h(px(1.)).my(px(4.)).bg(color::border()))
                .child(div().px(px(8.)).pb(px(2.)).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(color::muted_foreground()).child(tr("布局力学", "FORCES")))
                .child(stepper("g-rep-m", "g-rep-p", tr("斥力", "Repulsion"), format!("{:.0}", opts.repulsion), |o| o.repulsion = (o.repulsion - 500.).max(800.), |o| o.repulsion = (o.repulsion + 500.).min(8000.)))
                .child(stepper("g-len-m", "g-len-p", tr("连线长度", "Link dist"), format!("{:.0}", opts.spring_len), |o| o.spring_len = (o.spring_len - 20.).max(50.), |o| o.spring_len = (o.spring_len + 20.).min(260.)))
                .child(stepper("g-grav-m", "g-grav-p", tr("中心引力", "Gravity"), format!("{:.3}", opts.gravity), |o| o.gravity = (o.gravity - 0.008).max(0.004), |o| o.gravity = (o.gravity + 0.008).min(0.12)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        });

        let tooltip_card = hover_node.map(|n| {
            let folder = n.rel.rsplit_once('/').map(|(d, _)| d).unwrap_or(n.top.as_str());
            div()
                .absolute()
                .bottom(px(44.))
                .left(px(12.))
                .max_w(px(300.))
                .p(px(10.))
                .rounded(px(8.))
                .bg(color::popover())
                .border_1()
                .border_color(color::border())
                .shadow(crate::design::shadow::popover())
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(div().size(px(8.)).rounded_full().bg(if opts.color_by_folder { folder_color(&n.top) } else { accent_blue() }))
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(12.5)).text_color(color::foreground()).truncate().child(n.title)),
                )
                .child(div().text_size(px(11.)).text_color(color::muted_foreground()).child(format!("{} · {} · {} in / {} out", kind_label(n.kind), folder, n.in_deg, n.out_deg)))
                .when(!n.tags.is_empty(), |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(4.))
                            .children(n.tags.iter().take(6).map(|t| {
                                div()
                                    .px(px(5.))
                                    .py(px(1.))
                                    .rounded(px(4.))
                                    .bg(color::muted())
                                    .text_size(px(10.5))
                                    .text_color(color::muted_foreground())
                                    .child(format!("#{t}"))
                            })),
                    )
                })
        });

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

                        let edge_color = color::border().opacity(0.65);
                        let tag_edge_color = color::muted_foreground().opacity(0.28);
                        let active_edge_color = accent_blue();
                        for e in &edges_snap {
                            let pa = screen_pos(nodes_snap[e.a].x, nodes_snap[e.a].y);
                            let pb = screen_pos(nodes_snap[e.b].x, nodes_snap[e.b].y);
                            let hi = hovered == Some(e.a) || hovered == Some(e.b);
                            let dim = hovered.is_some() && !hi;
                            let col = if hi {
                                active_edge_color
                            } else if e.kind == EdgeKind::Tag {
                                if dim { tag_edge_color.opacity(0.12) } else { tag_edge_color }
                            } else if dim {
                                edge_color.opacity(0.18)
                            } else {
                                edge_color
                            };
                            let mut pb_path = PathBuilder::stroke(px(if hi { 2.0 } else { 1.0 }));
                            pb_path.move_to(pa);
                            pb_path.line_to(pb);
                            if let Ok(path) = pb_path.build() {
                                window.paint_path(path, col);
                            }
                            if opts.show_arrows && e.kind == EdgeKind::Link && (!dim || hi) {
                                let rb = (5.0 + (nodes_snap[e.b].degree as f32).sqrt() * 2.5) * zoom.clamp(0.55, 1.5);
                                draw_arrow(window, pa, pb, rb, col);
                            }
                        }

                        for (idx, node) in nodes_snap.iter().enumerate() {
                            let p = screen_pos(node.x, node.y);
                            let r = (5.0 + (node.degree as f32).sqrt() * 2.5) * zoom.clamp(0.55, 1.5);
                            let is_active = active_id.as_deref() == Some(node.id.as_str());
                            let is_hover = hovered == Some(idx);
                            let is_neighbor = neighbors.as_ref().is_some_and(|s| s.contains(&idx));
                            let dim = hovered.is_some() && !is_neighbor;

                            let base_fill = if is_active || is_hover {
                                accent_blue()
                            } else if opts.color_by_folder {
                                folder_color(&node.top)
                            } else {
                                color::muted_foreground()
                            };
                            let fill = if dim { base_fill.opacity(0.18) } else { base_fill };
                            let b = Bounds::new(point(p.x - px(r), p.y - px(r)), size(px(r * 2.), px(r * 2.)));
                            let corner = if node.kind == DocKind::Table { px(2.5) } else { px(r) };
                            window.paint_quad(gpui::fill(b, fill).corner_radii(corner));
                            if is_hover || is_active {
                                let ring = Bounds::new(point(p.x - px(r + 2.5), p.y - px(r + 2.5)), size(px((r + 2.5) * 2.), px((r + 2.5) * 2.)));
                                window.paint_quad(gpui::outline(ring, accent_blue().opacity(0.65), BorderStyle::Solid).corner_radii(px(r + 2.5)));
                            }

                            if (!dim && (zoom >= 0.55 || is_neighbor)) || is_hover || is_active {
                                let label: SharedString = node.title.clone().into();
                                let font = window.text_style().font();
                                let col = if is_active || is_hover {
                                    color::foreground()
                                } else if dim {
                                    color::muted_foreground().opacity(0.2)
                                } else {
                                    color::muted_foreground()
                                };
                                let run = TextRun {
                                    len: label.len(),
                                    font,
                                    color: col,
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
            .children(tooltip_card)
            .children(controls_panel)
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
                    .child(tr("拖拽空白处平移 · 滚轮缩放 · 悬停高亮邻居 · 点击节点打开", "Drag to pan · Scroll to zoom · Hover to focus · Click to open")),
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
                        w.graph.drag_start = Some(pos);
                    } else {
                        w.graph.dragging_pan = Some(pos);
                        w.graph.drag_start = None;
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
                    w.graph.hover_pos = pos;
                    if let Some(idx) = w.graph.dragging_node {
                        let moved_far = w.graph.drag_start.is_some_and(|s| {
                            let dx = f32::from(pos.x - s.x);
                            let dy = f32::from(pos.y - s.y);
                            dx * dx + dy * dy > 16.0
                        });
                        if moved_far || w.graph.drag_moved {
                            w.graph.drag_moved = true;
                            if let Some(n) = w.graph.nodes.get_mut(idx) {
                                n.x = (f32::from(pos.x) - cx_center) / w.graph.zoom;
                                n.y = (f32::from(pos.y) - cy_center) / w.graph.zoom;
                                n.vx = 0.;
                                n.vy = 0.;
                            }
                            w.graph.settle_frames = 30;
                            cx.notify();
                        }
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
                    w.graph.drag_start = None;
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
