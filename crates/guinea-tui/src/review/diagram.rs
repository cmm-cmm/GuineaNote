//! Pure-Rust terminal diagram and chart renderer for Markdown review.
//!
//! Renders Mermaid (`flowchart`/`graph`, `sequenceDiagram`, `stateDiagram`,
//! `pie`, `xychart-beta`, `gantt`, `mindmap`, `timeline`, `classDiagram`,
//! `erDiagram`), Graphviz DOT (`dot`/`graphviz`), lightweight `chart`/`bar`/
//! `sparkline` blocks, and ASCII/box-drawing diagram blocks into bordered
//! Unicode graphics that fit within the current review pane width.
use crate::{i18n::Locale, render::safe, theme::Theme, workspace_render::clipped};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use std::collections::{BTreeMap, HashMap, VecDeque};

const MAX_NODES: usize = 128;
const MAX_EDGES: usize = 256;
const MAX_LINES: usize = 256;

pub(super) struct RenderedDiagram {
    pub title: String,
    pub rows: Vec<Line<'static>>,
}

fn fg(color: Color) -> Style {
    Style::default().fg(color)
}

fn bold(color: Color) -> Style {
    fg(color).add_modifier(Modifier::BOLD)
}

fn label<'a>(locale: Locale, en: &'a str, vi: &'a str) -> &'a str {
    if locale == Locale::Vi { vi } else { en }
}

pub(super) fn is_diagram_fence(alias: &str, raw: &str) -> bool {
    let lower = alias.trim().to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "mermaid"
            | "mmd"
            | "dot"
            | "graphviz"
            | "diagram"
            | "ascii"
            | "box"
            | "flowchart"
            | "sequence"
            | "plantuml"
            | "puml"
            | "chart"
            | "bar"
            | "barchart"
            | "sparkline"
            | "xychart"
            | "gantt"
            | "mindmap"
            | "timeline"
    ) {
        return true;
    }
    if matches!(lower.as_str(), "" | "text" | "txt") {
        let box_chars = raw
            .chars()
            .filter(|c| {
                matches!(
                    c,
                    '┌' | '┐'
                        | '└'
                        | '┘'
                        | '╭'
                        | '╮'
                        | '╰'
                        | '╯'
                        | '├'
                        | '┤'
                        | '┬'
                        | '┴'
                        | '┼'
                )
            })
            .count();
        return box_chars >= 4;
    }
    false
}

fn clip_line(line: Line<'static>, width: usize) -> Line<'static> {
    if line.width() <= width {
        return line;
    }
    let style = line.style;
    let mut out = Vec::new();
    let mut used = 0usize;
    for span in line.spans {
        if used >= width {
            break;
        }
        let sw = Line::from(span.content.as_ref()).width();
        if used + sw <= width {
            used += sw;
            out.push(span);
        } else {
            let rem = width - used;
            out.push(Span::styled(clipped(&span.content, rem), span.style));
            break;
        }
    }
    Line::from(out).style(style)
}

pub(super) fn render_diagram(
    alias: &str,
    raw: &str,
    inner_width: usize,
    theme: Theme,
    locale: Locale,
) -> RenderedDiagram {
    let width = inner_width.max(1);
    let lower = alias.trim().to_ascii_lowercase();
    let kind_label = label(locale, "DIAGRAM", "SƠ ĐỒ");

    let mut result = if matches!(
        lower.as_str(),
        "mermaid" | "mmd" | "flowchart" | "sequence" | "xychart" | "gantt" | "mindmap" | "timeline"
    ) {
        render_mermaid(raw, width, theme, locale)
    } else if matches!(lower.as_str(), "chart" | "bar" | "barchart") {
        parse_simple_chart(raw).map(|chart| {
            let chart_label = label(locale, "CHART", "BIỂU ĐỒ");
            let title = if chart.title.is_empty() {
                format!(
                    "{chart_label} · {} ({} {})",
                    label(locale, "Bar", "Cột"),
                    chart.items.len(),
                    label(locale, "items", "mục")
                )
            } else {
                format!("{chart_label} · {}", safe(&chart.title))
            };
            RenderedDiagram {
                title,
                rows: render_simple_chart(&chart, width, theme, locale),
            }
        })
    } else if lower == "sparkline" {
        parse_sparkline(raw).map(|spark| {
            let chart_label = label(locale, "CHART", "BIỂU ĐỒ");
            let title = if spark.title.is_empty() {
                format!(
                    "{chart_label} · Sparkline ({} {})",
                    spark.values.len(),
                    label(locale, "pts", "điểm")
                )
            } else {
                format!("{chart_label} · {}", safe(&spark.title))
            };
            RenderedDiagram {
                title,
                rows: render_sparkline(&spark, width, theme, locale),
            }
        })
    } else if matches!(lower.as_str(), "dot" | "graphviz") {
        parse_dot(raw).map(|graph| {
            let rows = render_graph(&graph, width, theme);
            RenderedDiagram {
                title: format!(
                    "{kind_label} · DOT ({} {}, {} {})",
                    graph.nodes.len(),
                    label(locale, "nodes", "nút"),
                    graph.edges.len(),
                    label(locale, "edges", "cạnh")
                ),
                rows,
            }
        })
    } else {
        None
    }
    .unwrap_or_else(|| {
        let tag = if alias.trim().is_empty() {
            "ASCII".to_string()
        } else {
            alias.trim().to_ascii_uppercase()
        };
        RenderedDiagram {
            title: format!("{kind_label} · {tag}"),
            rows: render_ascii_diagram(raw, width, theme),
        }
    });
    for row in &mut result.rows {
        *row = clip_line(std::mem::take(row), width);
    }
    result
}

fn render_mermaid(
    raw: &str,
    width: usize,
    theme: Theme,
    locale: Locale,
) -> Option<RenderedDiagram> {
    let first = raw
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("%%"))?;
    let lower = first.to_ascii_lowercase();
    let kind = label(locale, "DIAGRAM", "SƠ ĐỒ");

    if lower.starts_with("flowchart") || lower.starts_with("graph") {
        let graph = parse_mermaid_flowchart(raw)?;
        let dir = graph.direction.as_str();
        let rows = render_graph(&graph, width, theme);
        return Some(RenderedDiagram {
            title: format!(
                "{kind} · Mermaid {dir} ({} {}, {} {})",
                graph.nodes.len(),
                label(locale, "nodes", "nút"),
                graph.edges.len(),
                label(locale, "edges", "cạnh")
            ),
            rows,
        });
    }

    if lower.starts_with("sequencediagram") {
        let seq = parse_mermaid_sequence(raw)?;
        let rows = render_sequence(&seq, width, theme);
        return Some(RenderedDiagram {
            title: format!(
                "{kind} · Mermaid Sequence ({} {})",
                seq.participants.len(),
                label(locale, "actors", "thành phần")
            ),
            rows,
        });
    }

    if lower.starts_with("statediagram") {
        let graph = parse_mermaid_state(raw)?;
        let rows = render_graph(&graph, width, theme);
        return Some(RenderedDiagram {
            title: format!(
                "{kind} · Mermaid State ({} {})",
                graph.nodes.len(),
                label(locale, "states", "trạng thái")
            ),
            rows,
        });
    }

    if lower.starts_with("pie") {
        let pie = parse_mermaid_pie(raw)?;
        let chart = label(locale, "CHART", "BIỂU ĐỒ");
        let rows = render_pie(&pie, width, theme, locale);
        return Some(RenderedDiagram {
            title: if pie.title.is_empty() {
                format!("{chart} · Mermaid Pie")
            } else {
                format!("{chart} · {}", safe(&pie.title))
            },
            rows,
        });
    }

    if lower.starts_with("xychart") {
        let chart = parse_mermaid_xychart(raw)?;
        let kind_chart = label(locale, "CHART", "BIỂU ĐỒ");
        let rows = render_xychart(&chart, width, theme, locale);
        return Some(RenderedDiagram {
            title: if chart.title.is_empty() {
                format!("{kind_chart} · Mermaid XY")
            } else {
                format!("{kind_chart} · {}", safe(&chart.title))
            },
            rows,
        });
    }

    if lower.starts_with("gantt") {
        let gantt = parse_mermaid_gantt(raw)?;
        let kind_chart = label(locale, "CHART", "BIỂU ĐỒ");
        let rows = render_gantt(&gantt, width, theme, locale);
        return Some(RenderedDiagram {
            title: if gantt.title.is_empty() {
                format!(
                    "{kind_chart} · Gantt ({} {})",
                    gantt.tasks.len(),
                    label(locale, "tasks", "việc")
                )
            } else {
                format!("{kind_chart} · Gantt · {}", safe(&gantt.title))
            },
            rows,
        });
    }

    if lower.starts_with("mindmap") {
        let map = parse_mermaid_mindmap(raw)?;
        let rows = render_mindmap(&map, width, theme);
        return Some(RenderedDiagram {
            title: format!(
                "{kind} · Mermaid Mindmap ({} {})",
                map.nodes.len(),
                label(locale, "nodes", "nút")
            ),
            rows,
        });
    }

    if lower.starts_with("timeline") {
        let tl = parse_mermaid_timeline(raw)?;
        let kind_chart = label(locale, "CHART", "BIỂU ĐỒ");
        let rows = render_timeline(&tl, width, theme);
        return Some(RenderedDiagram {
            title: if tl.title.is_empty() {
                format!(
                    "{kind_chart} · {} ({})",
                    label(locale, "Timeline", "Dòng thời gian"),
                    tl.entries.len()
                )
            } else {
                format!(
                    "{kind_chart} · {} · {}",
                    label(locale, "Timeline", "Dòng thời gian"),
                    safe(&tl.title)
                )
            },
            rows,
        });
    }

    if lower.starts_with("classdiagram") {
        let diag = parse_mermaid_class(raw)?;
        let rows = render_class_diagram(&diag, width, theme);
        return Some(RenderedDiagram {
            title: format!(
                "{kind} · Mermaid Class ({} {})",
                diag.classes.len(),
                label(locale, "classes", "lớp")
            ),
            rows,
        });
    }

    if lower.starts_with("erdiagram") {
        let diag = parse_mermaid_er(raw)?;
        let rows = render_er_diagram(&diag, width, theme);
        return Some(RenderedDiagram {
            title: format!(
                "{kind} · Mermaid ER ({} {})",
                diag.entities.len(),
                label(locale, "entities", "thực thể")
            ),
            rows,
        });
    }

    None
}

// ---------------------------------------------------------------------------
// Graph model (shared by Mermaid flowchart, stateDiagram, and Graphviz DOT)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum NodeShape {
    Box,
    Rounded,
    Decision,
    Database,
    Circle,
}

#[derive(Clone)]
struct GraphNode {
    id: String,
    label: String,
    shape: NodeShape,
    group: Option<String>,
}

#[derive(Clone)]
struct GraphEdge {
    from: String,
    to: String,
    label: String,
    dashed: bool,
    thick: bool,
}

struct Graph {
    direction: String,
    nodes: Vec<GraphNode>,
    index: HashMap<String, usize>,
    edges: Vec<GraphEdge>,
}

impl Graph {
    fn new(direction: &str) -> Self {
        Self {
            direction: direction.to_string(),
            nodes: Vec::new(),
            index: HashMap::new(),
            edges: Vec::new(),
        }
    }

    fn upsert(
        &mut self,
        id: &str,
        label: Option<&str>,
        shape: Option<NodeShape>,
        group: Option<&str>,
    ) {
        let id = id.trim();
        if id.is_empty() {
            return;
        }
        if let Some(&idx) = self.index.get(id) {
            if let Some(lbl) = label
                && !lbl.is_empty()
            {
                self.nodes[idx].label = lbl.to_string();
            }
            if let Some(sh) = shape {
                self.nodes[idx].shape = sh;
            }
            if self.nodes[idx].group.is_none()
                && let Some(g) = group
            {
                self.nodes[idx].group = Some(g.to_string());
            }
            return;
        }
        if self.nodes.len() >= MAX_NODES {
            return;
        }
        let idx = self.nodes.len();
        self.index.insert(id.to_string(), idx);
        self.nodes.push(GraphNode {
            id: id.to_string(),
            label: label.filter(|s| !s.is_empty()).unwrap_or(id).to_string(),
            shape: shape.unwrap_or(NodeShape::Box),
            group: group.map(String::from),
        });
    }

    fn add_edge(&mut self, from: &str, to: &str, label: &str, dashed: bool, thick: bool) {
        if self.edges.len() >= MAX_EDGES || from.is_empty() || to.is_empty() {
            return;
        }
        self.edges.push(GraphEdge {
            from: from.to_string(),
            to: to.to_string(),
            label: label.trim().to_string(),
            dashed,
            thick,
        });
    }
}

fn parse_node_token(raw: &str) -> (String, Option<String>, Option<NodeShape>) {
    let s = raw.trim().trim_end_matches(';').trim();
    let pairs: &[(&str, &str, NodeShape)] = &[
        ("([", "])", NodeShape::Rounded),
        ("[(", ")]", NodeShape::Database),
        ("((", "))", NodeShape::Circle),
        ("{{", "}}", NodeShape::Decision),
        ("[[", "]]", NodeShape::Box),
        ("[", "]", NodeShape::Box),
        ("(", ")", NodeShape::Rounded),
        ("{", "}", NodeShape::Decision),
    ];
    for &(open, close, shape) in pairs {
        if let Some(start) = s.find(open)
            && s.ends_with(close)
            && start + open.len() <= s.len() - close.len()
        {
            let id = s[..start].trim();
            let inner = s[start + open.len()..s.len() - close.len()]
                .trim()
                .trim_matches('"')
                .trim_matches('\'');
            if !id.is_empty() {
                // `fa:fa-name` icon tokens are dropped from the label.
                let inner = strip_mermaid_icons(inner);
                return (id.to_string(), Some(inner), Some(shape));
            }
        }
    }
    let id = s.split_whitespace().next().unwrap_or(s);
    (id.to_string(), None, None)
}

fn split_mermaid_edge(segment: &str) -> Option<(&str, &str, String, bool, bool)> {
    // Check arrow operators in longest-first order.
    let ops: &[(&str, bool, bool)] = &[
        ("-.->", true, false),
        ("-.-", true, false),
        ("==>", false, true),
        ("<-->", false, false),
        ("--->", false, false),
        ("-->", false, false),
        ("---", false, false),
    ];
    // Handle `-- label -->` / `-. label .->` / `== label ==>`
    if let Some(pos) = segment.find("-- ")
        && let Some(end_rel) = segment[pos + 3..].find(" -->")
    {
        let left = segment[..pos].trim();
        let lbl = segment[pos + 3..pos + 3 + end_rel].trim().trim_matches('"');
        let right = segment[pos + 3 + end_rel + 4..].trim();
        if !left.is_empty() && !right.is_empty() {
            return Some((left, right, lbl.to_string(), false, false));
        }
    }
    if let Some(pos) = segment.find("-. ")
        && let Some(end_rel) = segment[pos + 3..].find(" .->")
    {
        let left = segment[..pos].trim();
        let lbl = segment[pos + 3..pos + 3 + end_rel].trim().trim_matches('"');
        let right = segment[pos + 3 + end_rel + 4..].trim();
        if !left.is_empty() && !right.is_empty() {
            return Some((left, right, lbl.to_string(), true, false));
        }
    }
    for &(op, dashed, thick) in ops {
        if let Some(pos) = segment.find(op) {
            let left = segment[..pos].trim();
            let mut right = segment[pos + op.len()..].trim();
            let mut lbl = String::new();
            if let Some(rest) = right.strip_prefix('|')
                && let Some(pipe_end) = rest.find('|')
            {
                lbl = rest[..pipe_end].trim().trim_matches('"').to_string();
                right = rest[pipe_end + 1..].trim();
            }
            if !left.is_empty() && !right.is_empty() {
                return Some((left, right, lbl, dashed, thick));
            }
        }
    }
    None
}

fn parse_mermaid_flowchart(raw: &str) -> Option<Graph> {
    let mut lines = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("%%"));
    let header = lines.next()?;
    let mut parts = header.split_whitespace();
    let _kw = parts.next()?;
    let dir = parts.next().unwrap_or("TD").to_ascii_uppercase();
    let dir = match dir.as_str() {
        "TB" | "TD" | "LR" | "RL" | "BT" => dir,
        _ => "TD".to_string(),
    };
    let mut graph = Graph::new(&dir);
    let mut group_stack: Vec<String> = Vec::new();

    for line in lines {
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("classdef ")
            || lower.starts_with("class ")
            || lower.starts_with("style ")
            || lower.starts_with("linkstyle ")
            || lower.starts_with("click ")
            || lower.starts_with("direction ")
        {
            continue;
        }
        if let Some(rest) = line.strip_prefix("subgraph ") {
            let name = rest.trim().trim_matches('"').to_string();
            group_stack.push(name);
            continue;
        }
        if lower == "end" {
            group_stack.pop();
            continue;
        }
        let current_group = group_stack.last().map(String::as_str);

        // Support chained edges on one line: `A --> B --> C`
        let mut cursor = line;
        let mut found_edge = false;
        while let Some((left, rest, lbl, dashed, thick)) = split_mermaid_edge(cursor) {
            found_edge = true;
            // If `rest` itself contains another edge, split only the immediate target.
            let (target_part, next_cursor) =
                if let Some((mid_left, _, _, _, _)) = split_mermaid_edge(rest) {
                    (mid_left, Some(rest))
                } else {
                    (rest, None)
                };
            for src in left.split('&') {
                let (sid, slbl, sshape) = parse_node_token(src);
                graph.upsert(&sid, slbl.as_deref(), sshape, current_group);
                for dst in target_part.split('&') {
                    let (did, dlbl, dshape) = parse_node_token(dst);
                    graph.upsert(&did, dlbl.as_deref(), dshape, current_group);
                    graph.add_edge(&sid, &did, &lbl, dashed, thick);
                }
            }
            if let Some(next) = next_cursor {
                cursor = next;
            } else {
                break;
            }
        }
        if !found_edge {
            let (id, lbl, shape) = parse_node_token(line);
            if lbl.is_some() || shape.is_some() {
                graph.upsert(&id, lbl.as_deref(), shape, current_group);
            }
        }
    }

    if graph.nodes.is_empty() {
        return None;
    }
    Some(graph)
}

fn parse_mermaid_state(raw: &str) -> Option<Graph> {
    let mut graph = Graph::new("TD");
    let mut lines = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("%%"));
    let _header = lines.next()?;

    for line in lines {
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("note ") || lower == "}" || lower.starts_with("direction ") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("state ")
            && let Some((quoted, alias)) = rest.split_once(" as ")
        {
            let lbl = quoted.trim().trim_matches('"');
            let id = alias.trim().trim_end_matches('{').trim();
            graph.upsert(id, Some(lbl), Some(NodeShape::Rounded), None);
            continue;
        }
        if let Some((left, right_all)) = line.split_once("-->") {
            let from_raw = left.trim();
            let (to_raw, edge_lbl) = right_all
                .split_once(':')
                .map_or((right_all.trim(), ""), |(t, l)| (t.trim(), l.trim()));
            let (from_id, from_lbl, from_shape) = if from_raw == "[*]" {
                ("__start__", Some("● start"), Some(NodeShape::Circle))
            } else {
                (from_raw, None, Some(NodeShape::Rounded))
            };
            let (to_id, to_lbl, to_shape) = if to_raw == "[*]" {
                ("__end__", Some("◎ end"), Some(NodeShape::Circle))
            } else {
                (to_raw, None, Some(NodeShape::Rounded))
            };
            graph.upsert(from_id, from_lbl, from_shape, None);
            graph.upsert(to_id, to_lbl, to_shape, None);
            graph.add_edge(from_id, to_id, edge_lbl, false, false);
        }
    }
    if graph.nodes.is_empty() {
        return None;
    }
    Some(graph)
}

fn parse_dot(raw: &str) -> Option<Graph> {
    let mut dir = "TD".to_string();
    let mut graph = Graph::new("TD");
    for raw_line in raw.lines() {
        let line = raw_line
            .split("//")
            .next()
            .unwrap_or("")
            .trim()
            .trim_end_matches(';')
            .trim();
        if line.is_empty()
            || line.starts_with("digraph")
            || line.starts_with("graph ")
            || line == "{"
            || line == "}"
            || line.starts_with("subgraph")
        {
            continue;
        }
        if let Some(rest) = line.strip_prefix("rankdir") {
            if let Some((_, val)) = rest.split_once('=') {
                let d = val.trim().trim_matches('"').to_ascii_uppercase();
                if matches!(d.as_str(), "LR" | "RL" | "TB" | "BT" | "TD") {
                    dir = d;
                }
            }
            continue;
        }
        let (body, attr_label) = extract_dot_label(line);
        let arrow = if body.contains("->") {
            Some("->")
        } else if body.contains("--") {
            Some("--")
        } else {
            None
        };
        if let Some(op) = arrow {
            let parts: Vec<&str> = body
                .split(op)
                .map(|p| p.trim().trim_matches('"'))
                .filter(|p| !p.is_empty())
                .collect();
            for pair in parts.windows(2) {
                graph.upsert(pair[0], None, Some(NodeShape::Box), None);
                graph.upsert(pair[1], None, Some(NodeShape::Box), None);
                graph.add_edge(pair[0], pair[1], &attr_label, false, false);
            }
        } else if !attr_label.is_empty() {
            let id = body.trim().trim_matches('"');
            if !id.is_empty() && !matches!(id, "node" | "edge" | "graph") {
                graph.upsert(id, Some(&attr_label), Some(NodeShape::Box), None);
            }
        }
    }
    if graph.nodes.is_empty() {
        return None;
    }
    graph.direction = dir;
    Some(graph)
}

fn extract_dot_label(line: &str) -> (&str, String) {
    let Some(start) = line.find('[') else {
        return (line, String::new());
    };
    let body = line[..start].trim();
    let attrs = &line[start + 1..].trim_end_matches(']');
    if let Some(pos) = attrs.find("label")
        && let Some((_, val)) = attrs[pos..].split_once('=')
    {
        let val = val.trim();
        let extracted = if let Some(quoted) = val.strip_prefix('"') {
            quoted.split('"').next().unwrap_or("")
        } else {
            val.split([',', ']']).next().unwrap_or("").trim()
        };
        return (body, extracted.to_string());
    }
    (body, String::new())
}

fn format_node_pill(node: &GraphNode, max_label: usize) -> String {
    let text = clipped(&safe(&node.label), max_label.max(3));
    match node.shape {
        NodeShape::Box => format!("[ {text} ]"),
        NodeShape::Rounded => format!("( {text} )"),
        NodeShape::Decision => format!("◇ {text} ◇"),
        NodeShape::Database => format!("⌠ {text} ⌡"),
        NodeShape::Circle => format!("(( {text} ))"),
    }
}

fn layered_nodes(graph: &Graph) -> Vec<Vec<usize>> {
    let n = graph.nodes.len();
    let mut indeg = vec![0usize; n];
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for edge in &graph.edges {
        if let (Some(&u), Some(&v)) = (graph.index.get(&edge.from), graph.index.get(&edge.to))
            && u != v
        {
            adj[u].push(v);
            indeg[v] += 1;
        }
    }
    let mut layer = vec![0usize; n];
    let mut visited = vec![false; n];
    let mut queue = VecDeque::new();
    for i in 0..n {
        if indeg[i] == 0 {
            queue.push_back(i);
            visited[i] = true;
        }
    }
    if queue.is_empty() && n > 0 {
        queue.push_back(0);
        visited[0] = true;
    }
    while let Some(u) = queue.pop_front() {
        for &v in &adj[u] {
            let next_layer = layer[u] + 1;
            if !visited[v] {
                layer[v] = next_layer.min(32);
                visited[v] = true;
                queue.push_back(v);
            }
        }
    }
    for i in 0..n {
        if !visited[i] {
            layer[i] = 0;
        }
    }
    let max_layer = layer.iter().copied().max().unwrap_or(0);
    let mut buckets = vec![Vec::new(); max_layer + 1];
    for (idx, &l) in layer.iter().enumerate() {
        buckets[l].push(idx);
    }
    if graph.direction == "BT" || graph.direction == "RL" {
        buckets.reverse();
    }
    buckets.into_iter().filter(|b| !b.is_empty()).collect()
}

fn render_graph(graph: &Graph, width: usize, theme: Theme) -> Vec<Line<'static>> {
    let layers = layered_nodes(graph);
    let mut out = Vec::new();
    let horizontal = matches!(graph.direction.as_str(), "LR" | "RL");

    // If LR and linear chain fits nicely on one flow line, draw compact horizontal flow!
    if horizontal && layers.len() >= 2 && layers.iter().all(|l| l.len() == 1) {
        let mut chain_spans: Vec<Span<'static>> = Vec::new();
        let mut used = 0usize;
        for (i, bucket) in layers.iter().enumerate() {
            let node = &graph.nodes[bucket[0]];
            let pill = format_node_pill(node, width.saturating_sub(6).min(24));
            let pill_w = Line::from(pill.as_str()).width();
            let arrow_text = if i + 1 < layers.len() {
                let next = &graph.nodes[layers[i + 1][0]];
                let edge = graph
                    .edges
                    .iter()
                    .find(|e| e.from == node.id && e.to == next.id);
                match edge {
                    Some(e) if !e.label.is_empty() => {
                        format!(" ─{}─► ", clipped(&safe(&e.label), 16))
                    }
                    Some(e) if e.dashed => " ╌╌► ".to_string(),
                    Some(e) if e.thick => " ══► ".to_string(),
                    _ => " ──► ".to_string(),
                }
            } else {
                String::new()
            };
            let arrow_w = Line::from(arrow_text.as_str()).width();
            if used > 0 && used + pill_w > width {
                out.push(Line::from(std::mem::take(&mut chain_spans)));
                used = 0;
            }
            let color = match node.shape {
                NodeShape::Decision => theme.warm,
                NodeShape::Database | NodeShape::Circle => theme.keyword,
                _ => theme.accent,
            };
            chain_spans.push(Span::styled(pill, bold(color)));
            used += pill_w;
            if !arrow_text.is_empty() {
                if used + arrow_w > width {
                    out.push(Line::from(std::mem::take(&mut chain_spans)));
                    chain_spans.push(Span::styled("  ↳ ", fg(theme.secondary)));
                    used = 4;
                } else {
                    chain_spans.push(Span::styled(arrow_text, fg(theme.secondary)));
                    used += arrow_w;
                }
            }
        }
        if !chain_spans.is_empty() {
            out.push(Line::from(chain_spans));
        }
        return out;
    }

    // Layered vertical box layout (works crisply at every width, including narrow splits!)
    let mut last_group: Option<String> = None;
    for (layer_idx, bucket) in layers.iter().enumerate() {
        if out.len() >= MAX_LINES {
            break;
        }
        // Group header if all nodes in this layer share a new subgraph
        let shared_group = graph.nodes[bucket[0]].group.clone();
        if let Some(ref g) = shared_group
            && bucket
                .iter()
                .all(|&i| graph.nodes[i].group.as_deref() == Some(g.as_str()))
            && last_group.as_deref() != Some(g.as_str())
        {
            out.push(Line::styled(
                clipped(&format!("┌─ {} ─", safe(g)), width),
                fg(theme.warm),
            ));
            last_group = Some(g.clone());
        }

        // Draw boxes side-by-side when they fit, wrapping rows cleanly if needed.
        let max_box_w = (width / bucket.len().max(1)).clamp(10, 30);
        let mut row_top = String::new();
        let mut row_mid: Vec<Span<'static>> = Vec::new();
        let mut row_bot = String::new();
        let mut used = 0usize;

        let flush_boxes = |out: &mut Vec<Line<'static>>,
                           top: &mut String,
                           mid: &mut Vec<Span<'static>>,
                           bot: &mut String,
                           theme: Theme| {
            if !top.is_empty() {
                out.push(Line::styled(std::mem::take(top), fg(theme.secondary)));
                out.push(Line::from(std::mem::take(mid)));
                out.push(Line::styled(std::mem::take(bot), fg(theme.secondary)));
            }
        };

        for &node_idx in bucket {
            let node = &graph.nodes[node_idx];
            let lbl = clipped(&safe(&node.label), max_box_w.saturating_sub(4).max(3));
            let lbl_w = Line::from(lbl.as_str()).width();
            let box_w = (lbl_w + 4).min(width);
            if used > 0 && used + 2 + box_w > width {
                flush_boxes(&mut out, &mut row_top, &mut row_mid, &mut row_bot, theme);
                used = 0;
            }
            let gap = if used > 0 { "  " } else { "" };
            let (tl, tr, bl, br, vl, vr, color) = match node.shape {
                NodeShape::Decision => ("╭", "╮", "╰", "╯", "◇ ", " ◇", theme.warm),
                NodeShape::Database => ("╭", "╮", "╰", "╯", "⌠ ", " ⌡", theme.keyword),
                NodeShape::Circle => ("╭", "╮", "╰", "╯", "( ", " )", theme.keyword),
                NodeShape::Rounded => ("╭", "╮", "╰", "╯", "│ ", " │", theme.accent),
                NodeShape::Box => ("┌", "┐", "└", "┘", "│ ", " │", theme.accent),
            };
            let inner_dash = "─".repeat(box_w.saturating_sub(2));
            row_top.push_str(gap);
            row_top.push_str(&format!("{tl}{inner_dash}{tr}"));
            row_bot.push_str(gap);
            row_bot.push_str(&format!("{bl}{inner_dash}{br}"));
            if !gap.is_empty() {
                row_mid.push(Span::raw(gap));
            }
            row_mid.push(Span::styled(vl, fg(theme.secondary)));
            row_mid.push(Span::styled(lbl, bold(color)));
            row_mid.push(Span::styled(vr, fg(theme.secondary)));
            used += gap.len() + box_w;
        }
        flush_boxes(&mut out, &mut row_top, &mut row_mid, &mut row_bot, theme);

        // Render outgoing edges from this layer
        let mut outgoing: Vec<&GraphEdge> = Vec::new();
        for &node_idx in bucket {
            let id = &graph.nodes[node_idx].id;
            for edge in &graph.edges {
                if &edge.from == id {
                    outgoing.push(edge);
                }
            }
        }
        if !outgoing.is_empty() {
            let single_straight = outgoing.len() == 1
                && layer_idx + 1 < layers.len()
                && layers[layer_idx + 1].len() == 1
                && graph.nodes[layers[layer_idx + 1][0]].id == outgoing[0].to;
            if single_straight {
                let edge = outgoing[0];
                let stem = if edge.dashed {
                    "┆"
                } else if edge.thick {
                    "║"
                } else {
                    "│"
                };
                let text = if edge.label.is_empty() {
                    format!("   {stem}")
                } else {
                    clipped(&format!("   {stem} {}", safe(&edge.label)), width)
                };
                out.push(Line::styled(text, fg(theme.warm)));
                out.push(Line::styled("   ▼", fg(theme.secondary)));
            } else {
                for (ei, edge) in outgoing.iter().enumerate() {
                    if out.len() >= MAX_LINES {
                        break;
                    }
                    let branch = if ei + 1 == outgoing.len() {
                        "└"
                    } else {
                        "├"
                    };
                    let from_name = graph
                        .index
                        .get(&edge.from)
                        .map_or(edge.from.as_str(), |&i| graph.nodes[i].label.as_str());
                    let to_name = graph
                        .index
                        .get(&edge.to)
                        .map_or(edge.to.as_str(), |&i| graph.nodes[i].label.as_str());
                    let arrow = if edge.dashed {
                        "╌╌►"
                    } else if edge.thick {
                        "══►"
                    } else {
                        "──►"
                    };
                    let detail = if edge.label.is_empty() {
                        format!(
                            "  {branch}─ {} {arrow} {}",
                            clipped(&safe(from_name), 18),
                            clipped(&safe(to_name), 22)
                        )
                    } else {
                        format!(
                            "  {branch}─ {} ─[{}]─► {}",
                            clipped(&safe(from_name), 14),
                            clipped(&safe(&edge.label), 16),
                            clipped(&safe(to_name), 18)
                        )
                    };
                    out.push(Line::styled(clipped(&detail, width), fg(theme.muted)));
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Mermaid sequenceDiagram
// ---------------------------------------------------------------------------

struct SequenceDiagram {
    participants: Vec<(String, String)>, // (id, label)
    steps: Vec<SeqStep>,
}

enum SeqStep {
    Message {
        from: usize,
        to: usize,
        label: String,
        dashed: bool,
    },
    Note(String),
    Group(String),
}

fn parse_mermaid_sequence(raw: &str) -> Option<SequenceDiagram> {
    let mut participants: Vec<(String, String)> = Vec::new();
    let mut map: HashMap<String, usize> = HashMap::new();
    let mut steps = Vec::new();

    let ensure = |id: &str,
                  lbl: Option<&str>,
                  participants: &mut Vec<(String, String)>,
                  map: &mut HashMap<String, usize>|
     -> usize {
        let id = id.trim();
        if let Some(&idx) = map.get(id) {
            if let Some(l) = lbl {
                participants[idx].1 = l.to_string();
            }
            return idx;
        }
        let idx = participants.len();
        map.insert(id.to_string(), idx);
        participants.push((id.to_string(), lbl.unwrap_or(id).to_string()));
        idx
    };

    for raw_line in raw.lines().skip(1) {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(rest) = line
            .strip_prefix("participant ")
            .or_else(|| line.strip_prefix("actor "))
        {
            if let Some((id, alias)) = rest.split_once(" as ") {
                ensure(id, Some(alias.trim()), &mut participants, &mut map);
            } else {
                ensure(rest, None, &mut participants, &mut map);
            }
            continue;
        }
        if lower.starts_with("note ") {
            steps.push(SeqStep::Note(line.to_string()));
            continue;
        }
        if lower.starts_with("loop ")
            || lower.starts_with("alt ")
            || lower.starts_with("opt ")
            || lower.starts_with("else")
            || lower == "end"
        {
            steps.push(SeqStep::Group(line.to_string()));
            continue;
        }
        let arrows = ["-->>", "->>", "-->", "->", "--x", "-x"];
        for arrow in arrows {
            if let Some((left, rest)) = line.split_once(arrow) {
                let (right, msg) = rest
                    .split_once(':')
                    .map_or((rest.trim(), ""), |(r, m)| (r.trim(), m.trim()));
                let from_id = left.trim().trim_end_matches(['+', '-']);
                let to_id = right.trim().trim_start_matches(['+', '-']);
                if !from_id.is_empty() && !to_id.is_empty() && participants.len() < 16 {
                    let from = ensure(from_id, None, &mut participants, &mut map);
                    let to = ensure(to_id, None, &mut participants, &mut map);
                    steps.push(SeqStep::Message {
                        from,
                        to,
                        label: msg.to_string(),
                        dashed: arrow.starts_with("--"),
                    });
                }
                break;
            }
        }
    }

    if participants.is_empty() {
        return None;
    }
    Some(SequenceDiagram {
        participants,
        steps,
    })
}

fn render_sequence(seq: &SequenceDiagram, width: usize, theme: Theme) -> Vec<Line<'static>> {
    let count = seq.participants.len();
    let mut out = Vec::new();
    let col_w = width / count.max(1);

    // Compact list mode if terminal width can't give >=10 cells per participant
    if count > 6 || col_w < 10 {
        let header = seq
            .participants
            .iter()
            .map(|(_, lbl)| format!("[{}]", clipped(&safe(lbl), 14)))
            .collect::<Vec<_>>()
            .join("  ");
        out.push(Line::styled(clipped(&header, width), bold(theme.accent)));
        for step in &seq.steps {
            match step {
                SeqStep::Message {
                    from,
                    to,
                    label,
                    dashed,
                } => {
                    let a = clipped(&safe(&seq.participants[*from].1), 12);
                    let b = clipped(&safe(&seq.participants[*to].1), 12);
                    let arrow = if *dashed { "╌╌►" } else { "──►" };
                    let text = if label.is_empty() {
                        format!("  {a} {arrow} {b}")
                    } else {
                        format!("  {a} {arrow} {b}: {}", safe(label))
                    };
                    out.push(Line::styled(clipped(&text, width), fg(theme.text)));
                }
                SeqStep::Note(n) => {
                    out.push(Line::styled(
                        clipped(&format!("  ✎ {}", safe(n)), width),
                        fg(theme.warm),
                    ));
                }
                SeqStep::Group(g) => {
                    out.push(Line::styled(
                        clipped(&format!("  ─ {} ─", safe(g)), width),
                        fg(theme.keyword),
                    ));
                }
            }
        }
        return out;
    }

    let centers: Vec<usize> = (0..count).map(|i| i * col_w + col_w / 2).collect();
    // Header row of participant boxes
    let mut hdr = vec![' '; width];
    for (i, (_, lbl)) in seq.participants.iter().enumerate() {
        let name = format!("[{}]", clipped(&safe(lbl), col_w.saturating_sub(3).max(2)));
        let chars: Vec<char> = name.chars().collect();
        let start = centers[i].saturating_sub(chars.len() / 2);
        for (off, ch) in chars.into_iter().enumerate() {
            if start + off < width {
                hdr[start + off] = ch;
            }
        }
    }
    out.push(Line::styled(
        hdr.into_iter().collect::<String>().trim_end().to_string(),
        bold(theme.accent),
    ));

    let lifeline = |width: usize, centers: &[usize]| -> Vec<char> {
        let mut row = vec![' '; width];
        for &c in centers {
            if c < width {
                row[c] = '│';
            }
        }
        row
    };

    for step in &seq.steps {
        if out.len() >= MAX_LINES {
            break;
        }
        match step {
            SeqStep::Message {
                from,
                to,
                label,
                dashed,
            } => {
                let c1 = centers[*from];
                let c2 = centers[*to];
                let left = c1.min(c2);
                let right = c1.max(c2);
                if !label.is_empty() {
                    let mut lrow = lifeline(width, &centers);
                    let lbl_text = clipped(&safe(label), (right.saturating_sub(left)).max(12));
                    let chars: Vec<char> = lbl_text.chars().collect();
                    let mid = (left + right) / 2;
                    let start = mid
                        .saturating_sub(chars.len() / 2)
                        .min(width.saturating_sub(chars.len()));
                    for (off, ch) in chars.into_iter().enumerate() {
                        if start + off < width {
                            lrow[start + off] = ch;
                        }
                    }
                    out.push(Line::styled(
                        lrow.into_iter().collect::<String>().trim_end().to_string(),
                        fg(theme.warm),
                    ));
                }
                let mut arow = lifeline(width, &centers);
                let fill = if *dashed { '╌' } else { '─' };
                if from == to {
                    if c1 + 2 < width {
                        arow[c1] = '├';
                        arow[c1 + 1] = fill;
                        arow[c1 + 2] = '↺';
                    }
                } else if c1 < c2 {
                    for ch in arow.iter_mut().take(c2).skip(c1 + 1) {
                        *ch = fill;
                    }
                    if c2 > 0 {
                        arow[c2 - 1] = '►';
                    }
                } else {
                    for ch in arow.iter_mut().take(c1).skip(c2 + 1) {
                        *ch = fill;
                    }
                    if c2 + 1 < width {
                        arow[c2 + 1] = '◄';
                    }
                }
                out.push(Line::styled(
                    arow.into_iter().collect::<String>().trim_end().to_string(),
                    fg(theme.secondary),
                ));
            }
            SeqStep::Note(n) => {
                out.push(Line::styled(
                    clipped(&format!("  ✎ {}", safe(n)), width),
                    fg(theme.warm),
                ));
            }
            SeqStep::Group(g) => {
                out.push(Line::styled(
                    clipped(&format!("─ {} ─", safe(g)), width),
                    fg(theme.keyword),
                ));
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Mermaid pie chart
// ---------------------------------------------------------------------------

struct PieChart {
    title: String,
    slices: Vec<(String, f64)>,
}

fn parse_mermaid_pie(raw: &str) -> Option<PieChart> {
    let mut title = String::new();
    let mut slices = Vec::new();
    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("pie") {
            let rest = rest.trim();
            if let Some(t) = rest.strip_prefix("title ") {
                title = t.trim().trim_matches('"').to_string();
            }
            continue;
        }
        if let Some(t) = line.strip_prefix("title ") {
            title = t.trim().trim_matches('"').to_string();
            continue;
        }
        if let Some((lhs, rhs)) = line.split_once(':') {
            let name = lhs.trim().trim_matches('"').to_string();
            if let Ok(val) = rhs.trim().parse::<f64>()
                && val.is_finite()
                && val >= 0.0
                && !name.is_empty()
            {
                slices.push((name, val));
            }
        }
    }
    if slices.is_empty() {
        return None;
    }
    Some(PieChart { title, slices })
}

fn format_metric(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    if (v - v.round()).abs() < 1e-6 && v.abs() < 1e12 {
        format!("{:.0}", v)
    } else if v.abs() >= 100.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    }
}

fn render_pie(pie: &PieChart, width: usize, theme: Theme, locale: Locale) -> Vec<Line<'static>> {
    let total: f64 = pie.slices.iter().map(|(_, v)| *v).sum();
    let palette = [
        theme.accent,
        theme.warm,
        theme.secondary,
        theme.keyword,
        theme.danger,
    ];
    let bar_max = width.saturating_sub(32).clamp(6, 30);
    let mut out = Vec::new();
    for (idx, (name, val)) in pie.slices.iter().enumerate().take(MAX_NODES) {
        let pct = if total > 0.0 {
            val / total * 100.0
        } else {
            0.0
        };
        let filled = ((pct / 100.0) * bar_max as f64).round() as usize;
        let filled = filled.min(bar_max);
        let empty = bar_max - filled;
        let color = palette[idx % palette.len()];
        let val_str = format_metric(*val);
        let val_badge = format!(" ({val_str})  ");
        let label_budget = width.saturating_sub(bar_max + 8 + val_badge.len()).max(4);
        out.push(Line::from(vec![
            Span::styled("█".repeat(filled), fg(color)),
            Span::styled("░".repeat(empty), fg(theme.faint)),
            Span::styled(format!(" {:>5.1}%", pct), bold(theme.text)),
            Span::styled(val_badge, fg(theme.muted)),
            Span::styled(clipped(&safe(name), label_budget), fg(theme.text)),
        ]));
    }
    if pie.slices.len() > 1 && width >= 18 {
        out.push(Line::styled(
            clipped(
                &format!(
                    "{}: {} · {} {}",
                    label(locale, "Total", "Tổng"),
                    format_metric(total),
                    pie.slices.len(),
                    label(locale, "slices", "phần")
                ),
                width,
            ),
            fg(theme.muted),
        ));
    }
    out
}

// ---------------------------------------------------------------------------
// Mermaid xychart-beta / xychart (bar & line charts)
// ---------------------------------------------------------------------------

struct XyChart {
    title: String,
    x_label: String,
    y_label: String,
    x_categories: Vec<String>,
    y_range: Option<(f64, f64)>,
    bars: Vec<Vec<f64>>,
    lines: Vec<Vec<f64>>,
}

fn parse_bracket_strings(raw: &str) -> Option<Vec<String>> {
    let start = raw.find('[')?;
    let end = raw.rfind(']')?;
    if end <= start {
        return None;
    }
    let items: Vec<String> = raw[start + 1..end]
        .split(',')
        .map(|s| s.trim().trim_matches('"').trim_matches('\'').to_string())
        .filter(|s| !s.is_empty())
        .take(MAX_NODES)
        .collect();
    if items.is_empty() { None } else { Some(items) }
}

fn parse_bracket_numbers(raw: &str) -> Option<Vec<f64>> {
    let start = raw.find('[')?;
    let end = raw.rfind(']')?;
    if end <= start {
        return None;
    }
    let nums: Vec<f64> = raw[start + 1..end]
        .split(',')
        .filter_map(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .take(MAX_NODES)
        .collect();
    if nums.is_empty() { None } else { Some(nums) }
}

fn extract_quoted_prefix(raw: &str) -> (String, &str) {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('"')
        && let Some(end) = rest.find('"')
    {
        return (rest[..end].to_string(), rest[end + 1..].trim());
    }
    if let Some(rest) = trimmed.strip_prefix('\'')
        && let Some(end) = rest.find('\'')
    {
        return (rest[..end].to_string(), rest[end + 1..].trim());
    }
    (String::new(), trimmed)
}

fn parse_range_pair(raw: &str) -> Option<(f64, f64)> {
    let (lhs, rhs) = raw.split_once("-->")?;
    let lo = lhs.trim().parse::<f64>().ok()?;
    let hi = rhs.trim().parse::<f64>().ok()?;
    if lo.is_finite() && hi.is_finite() && hi > lo {
        Some((lo, hi))
    } else {
        None
    }
}

fn parse_mermaid_xychart(raw: &str) -> Option<XyChart> {
    let mut title = String::new();
    let mut x_label = String::new();
    let mut y_label = String::new();
    let mut x_categories = Vec::new();
    let mut y_range = None;
    let mut bars = Vec::new();
    let mut lines = Vec::new();

    for raw_line in raw.lines().skip(1) {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(rest) = line.strip_prefix("title ").or_else(|| {
            if lower.starts_with("title ") {
                Some(&line[6..])
            } else {
                None
            }
        }) {
            title = rest.trim().trim_matches('"').trim_matches('\'').to_string();
            continue;
        }
        if lower.starts_with("x-axis") {
            let rest = line[6..].trim();
            let (lbl, tail) = extract_quoted_prefix(rest);
            if !lbl.is_empty() {
                x_label = lbl;
            }
            if let Some(cats) = parse_bracket_strings(tail) {
                x_categories = cats;
            } else if let Some((lo, hi)) = parse_range_pair(tail) {
                let steps = ((hi - lo).round() as usize).clamp(1, 24);
                x_categories = (0..=steps)
                    .map(|i| format_metric(lo + (hi - lo) * i as f64 / steps as f64))
                    .collect();
            }
            continue;
        }
        if lower.starts_with("y-axis") {
            let rest = line[6..].trim();
            let (lbl, tail) = extract_quoted_prefix(rest);
            if !lbl.is_empty() {
                y_label = lbl;
            }
            if let Some(range) = parse_range_pair(tail) {
                y_range = Some(range);
            }
            continue;
        }
        if lower.starts_with("bar")
            && let Some(vals) = parse_bracket_numbers(&line[3..])
        {
            bars.push(vals);
            continue;
        }
        if lower.starts_with("line")
            && let Some(vals) = parse_bracket_numbers(&line[4..])
        {
            lines.push(vals);
        }
    }

    if bars.is_empty() && lines.is_empty() {
        return None;
    }
    let max_len = bars
        .iter()
        .chain(lines.iter())
        .map(Vec::len)
        .max()
        .unwrap_or(0);
    if max_len == 0 {
        return None;
    }
    if x_categories.len() < max_len {
        for i in x_categories.len()..max_len {
            x_categories.push(format!("#{}", i + 1));
        }
    }
    Some(XyChart {
        title,
        x_label,
        y_label,
        x_categories,
        y_range,
        bars,
        lines,
    })
}

fn render_xychart(
    chart: &XyChart,
    width: usize,
    theme: Theme,
    locale: Locale,
) -> Vec<Line<'static>> {
    let n = chart
        .bars
        .iter()
        .chain(chart.lines.iter())
        .map(Vec::len)
        .max()
        .unwrap_or(0);
    if n == 0 {
        return Vec::new();
    }
    let mut data_min = f64::INFINITY;
    let mut data_max = f64::NEG_INFINITY;
    for series in chart.bars.iter().chain(chart.lines.iter()) {
        for &v in series {
            data_min = data_min.min(v);
            data_max = data_max.max(v);
        }
    }
    let (y_min, y_max) = chart.y_range.unwrap_or_else(|| {
        let lo = if data_min >= 0.0 { 0.0 } else { data_min };
        let hi = if data_max <= lo { lo + 1.0 } else { data_max };
        (lo, hi)
    });
    let span = (y_max - y_min).max(1e-9);

    let mut out = Vec::new();
    let y_axis_w = format_metric(y_max)
        .len()
        .max(format_metric(y_min).len())
        .clamp(3, 8);
    let plot_w = width.saturating_sub(y_axis_w + 3);
    let col_step = plot_w.checked_div(n).unwrap_or(0);

    // Use crisp vertical Unicode column/line plot when columns have enough room.
    if n <= 16 && col_step >= 3 && width >= 28 {
        let rows = 8usize;
        let blocks = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
        let bar_series = chart.bars.first();
        let line_series = chart.lines.first();

        if !chart.y_label.is_empty() {
            out.push(Line::styled(
                clipped(&format!("{} ↑", safe(&chart.y_label)), width),
                fg(theme.secondary),
            ));
        }

        let col_w = col_step.clamp(3, 8);
        for row_idx in 0..rows {
            let row_from_bottom = rows - 1 - row_idx;
            let tick = if row_idx == 0 {
                format!("{:>y_axis_w$} ┤", format_metric(y_max))
            } else if row_idx == rows / 2 {
                format!("{:>y_axis_w$} ┤", format_metric((y_min + y_max) * 0.5))
            } else if row_idx + 1 == rows {
                format!("{:>y_axis_w$} ┤", format_metric(y_min))
            } else {
                format!("{} │", " ".repeat(y_axis_w))
            };
            let mut spans = vec![Span::styled(tick, fg(theme.muted))];
            for i in 0..n {
                let bar_val = bar_series.and_then(|s| s.get(i).copied());
                let line_val = line_series.and_then(|s| s.get(i).copied());

                let line_row = line_val.map(|v| {
                    let norm = ((v - y_min) / span).clamp(0.0, 1.0);
                    ((norm * (rows - 1) as f64).round() as usize).min(rows - 1)
                });
                let bar_units = bar_val.map(|v| {
                    let norm = ((v - y_min) / span).clamp(0.0, 1.0);
                    norm * rows as f64
                });

                let (glyph, color) = if line_row == Some(row_from_bottom) {
                    ('●', theme.warm)
                } else if let Some(units) = bar_units {
                    let cell_fill = (units - row_from_bottom as f64).clamp(0.0, 1.0);
                    let idx = (cell_fill * 8.0).round() as usize;
                    let ch = blocks[idx.min(8)];
                    (ch, theme.accent)
                } else {
                    (' ', theme.text)
                };

                let bar_chars = if col_w >= 5 && glyph != '●' && glyph != ' ' {
                    format!("{glyph}{glyph}")
                } else {
                    glyph.to_string()
                };
                let pad_left = col_w.saturating_sub(bar_chars.chars().count()) / 2;
                let pad_right = col_w.saturating_sub(pad_left + bar_chars.chars().count());
                if pad_left > 0 {
                    spans.push(Span::raw(" ".repeat(pad_left)));
                }
                spans.push(Span::styled(bar_chars, fg(color)));
                if pad_right > 0 {
                    spans.push(Span::raw(" ".repeat(pad_right)));
                }
            }
            out.push(Line::from(spans));
        }

        // X-axis baseline
        let axis_len = (n * col_w).min(plot_w);
        out.push(Line::styled(
            format!("{} └{}", " ".repeat(y_axis_w), "─".repeat(axis_len)),
            fg(theme.line),
        ));

        // X-axis category labels
        let mut x_spans = vec![Span::raw(" ".repeat(y_axis_w + 2))];
        for i in 0..n {
            let cat = chart.x_categories.get(i).map(String::as_str).unwrap_or("");
            let short = clipped(&safe(cat), col_w.saturating_sub(1).max(1));
            let sw = Line::from(short.as_str()).width();
            let left = col_w.saturating_sub(sw) / 2;
            let right = col_w.saturating_sub(left + sw);
            x_spans.push(Span::raw(" ".repeat(left)));
            x_spans.push(Span::styled(short, fg(theme.text)));
            x_spans.push(Span::raw(" ".repeat(right)));
        }
        out.push(Line::from(x_spans));
    } else {
        // Horizontal fallback for narrow widths or many categories
        let primary = chart
            .bars
            .first()
            .or_else(|| chart.lines.first())
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let bar_max = width.saturating_sub(24).clamp(6, 28);
        for (i, &val) in primary.iter().enumerate().take(MAX_NODES) {
            let cat = chart.x_categories.get(i).map(String::as_str).unwrap_or("");
            let norm = ((val - y_min) / span).clamp(0.0, 1.0);
            let filled = (norm * bar_max as f64).round() as usize;
            let filled = filled.min(bar_max);
            let empty = bar_max - filled;
            let label_w = 10usize.min(width / 3);
            let lbl = clipped(&safe(cat), label_w);
            let lbl_pad = label_w.saturating_sub(Line::from(lbl.as_str()).width());
            out.push(Line::from(vec![
                Span::styled(format!("{lbl}{} ", " ".repeat(lbl_pad)), fg(theme.text)),
                Span::styled("█".repeat(filled), fg(theme.accent)),
                Span::styled("░".repeat(empty), fg(theme.faint)),
                Span::styled(format!(" {}", format_metric(val)), bold(theme.warm)),
            ]));
        }
    }

    // Legend & range summary
    let mut legend = Vec::new();
    if !chart.bars.is_empty() {
        legend.push(Span::styled("█ ", fg(theme.accent)));
        legend.push(Span::styled(
            format!("{}  ", label(locale, "Bar", "Cột")),
            fg(theme.muted),
        ));
    }
    if !chart.lines.is_empty() {
        legend.push(Span::styled("● ", fg(theme.warm)));
        legend.push(Span::styled(
            format!("{}  ", label(locale, "Line", "Đường")),
            fg(theme.muted),
        ));
    }
    if !chart.x_label.is_empty() {
        legend.push(Span::styled(
            format!("{} · ", safe(&chart.x_label)),
            fg(theme.secondary),
        ));
    }
    legend.push(Span::styled(
        format!("{}..{}", format_metric(data_min), format_metric(data_max)),
        fg(theme.muted),
    ));
    out.push(Line::from(legend));
    out
}

// ---------------------------------------------------------------------------
// Mermaid gantt chart
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum GanttStatus {
    Normal,
    Done,
    Active,
    Crit,
    Milestone,
}

struct GanttTask {
    section: String,
    name: String,
    status: GanttStatus,
    start: f64,
    duration: f64,
    meta: String,
}

struct GanttChart {
    title: String,
    tasks: Vec<GanttTask>,
}

fn parse_iso_day(token: &str) -> Option<i64> {
    let parts: Vec<&str> = token.trim().split('-').collect();
    if parts.len() != 3 {
        return None;
    }
    let y: i64 = parts[0].parse().ok()?;
    let m: i64 = parts[1].parse().ok()?;
    let d: i64 = parts[2].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Simple monotonic day approximation (365/30) is plenty for visual relative slots.
    Some(y * 365 + (m - 1) * 30 + (d - 1))
}

fn parse_gantt_duration(token: &str) -> Option<f64> {
    let t = token.trim().to_ascii_lowercase();
    if let Some(num) = t.strip_suffix('w') {
        return num
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|v| v * 7.0);
    }
    if let Some(num) = t.strip_suffix('d') {
        return num
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0);
    }
    if let Some(num) = t.strip_suffix('h') {
        return num
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|v| (v / 24.0).max(0.25));
    }
    None
}

fn parse_mermaid_gantt(raw: &str) -> Option<GanttChart> {
    let mut title = String::new();
    let mut section = String::new();
    let mut tasks = Vec::new();
    let mut id_ends: HashMap<String, f64> = HashMap::new();
    let mut base_day: Option<i64> = None;
    let mut cursor = 0.0f64;

    for raw_line in raw.lines().skip(1) {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("dateformat")
            || lower.starts_with("axisformat")
            || lower.starts_with("excludes")
            || lower.starts_with("todaymarker")
            || lower.starts_with("tickinterval")
        {
            continue;
        }
        if let Some(rest) = line.strip_prefix("title ") {
            title = rest.trim().to_string();
            continue;
        }
        if let Some(rest) = line.strip_prefix("section ") {
            section = rest.trim().to_string();
            continue;
        }
        if let Some((name_raw, spec_raw)) = line.split_once(':') {
            let name = name_raw.trim();
            if name.is_empty() || tasks.len() >= MAX_NODES {
                continue;
            }
            let tokens: Vec<&str> = spec_raw
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            let mut status = GanttStatus::Normal;
            let mut task_id: Option<String> = None;
            let mut start_opt: Option<f64> = None;
            let mut dur_opt: Option<f64> = None;
            let mut meta_parts: Vec<String> = Vec::new();

            for &tok in &tokens {
                let tl = tok.to_ascii_lowercase();
                if tl == "done" {
                    status = GanttStatus::Done;
                } else if tl == "active" {
                    status = GanttStatus::Active;
                } else if tl == "crit" {
                    status = GanttStatus::Crit;
                } else if tl == "milestone" {
                    status = GanttStatus::Milestone;
                } else if let Some(after_id) = tl.strip_prefix("after ") {
                    if let Some(&end_pos) = id_ends.get(after_id.trim()) {
                        start_opt = Some(end_pos);
                    }
                } else if let Some(day) = parse_iso_day(tok) {
                    let origin = *base_day.get_or_insert(day);
                    let rel = (day - origin) as f64;
                    if start_opt.is_none() {
                        start_opt = Some(rel);
                    } else if let Some(s) = start_opt {
                        dur_opt = Some((rel - s).max(1.0));
                    }
                    meta_parts.push(tok.to_string());
                } else if let Some(d) = parse_gantt_duration(tok) {
                    dur_opt = Some(d);
                    meta_parts.push(tok.to_string());
                } else if task_id.is_none() && !tok.contains(' ') {
                    task_id = Some(tl);
                }
            }

            let start = start_opt.unwrap_or(cursor);
            let duration = if status == GanttStatus::Milestone {
                0.5
            } else {
                dur_opt.unwrap_or(3.0).max(0.5)
            };
            let end = start + duration;
            cursor = end;
            if let Some(id) = task_id {
                id_ends.insert(id, end);
            }
            tasks.push(GanttTask {
                section: section.clone(),
                name: name.to_string(),
                status,
                start,
                duration,
                meta: meta_parts.join(" "),
            });
        }
    }

    if tasks.is_empty() {
        return None;
    }
    Some(GanttChart { title, tasks })
}

fn render_gantt(
    gantt: &GanttChart,
    width: usize,
    theme: Theme,
    locale: Locale,
) -> Vec<Line<'static>> {
    let min_t = gantt
        .tasks
        .iter()
        .map(|t| t.start)
        .fold(f64::INFINITY, f64::min);
    let max_t = gantt
        .tasks
        .iter()
        .map(|t| t.start + t.duration)
        .fold(f64::NEG_INFINITY, f64::max);
    let total_span = (max_t - min_t).max(1.0);

    let name_w = gantt
        .tasks
        .iter()
        .map(|t| Line::from(safe(&t.name).as_str()).width())
        .max()
        .unwrap_or(8)
        .clamp(6, (width / 3).clamp(6, 24));
    let track_w = width.saturating_sub(name_w + 6).clamp(8, 52);

    let mut out = Vec::new();
    let mut current_section = String::new();
    for task in &gantt.tasks {
        if out.len() >= MAX_LINES {
            break;
        }
        if !task.section.is_empty() && task.section != current_section {
            current_section = task.section.clone();
            out.push(Line::styled(
                clipped(&format!("▸ {}", safe(&current_section)), width),
                bold(theme.secondary),
            ));
        }
        let (icon, bar_char, color) = match task.status {
            GanttStatus::Done => ("✓", '▓', theme.accent),
            GanttStatus::Active => ("▶", '█', theme.warm),
            GanttStatus::Crit => ("!", '█', theme.danger),
            GanttStatus::Milestone => ("◆", '◆', theme.keyword),
            GanttStatus::Normal => ("·", '█', theme.secondary),
        };
        let s_col = (((task.start - min_t) / total_span) * track_w as f64)
            .floor()
            .clamp(0.0, track_w.saturating_sub(1) as f64) as usize;
        let len_cols = if task.status == GanttStatus::Milestone {
            1
        } else {
            ((task.duration / total_span) * track_w as f64)
                .round()
                .max(1.0) as usize
        }
        .min(track_w.saturating_sub(s_col).max(1));
        let trailing = track_w.saturating_sub(s_col + len_cols);

        let name_short = clipped(&safe(&task.name), name_w);
        let pad = name_w.saturating_sub(Line::from(name_short.as_str()).width());
        let mut spans = vec![
            Span::styled(format!("{icon} "), bold(color)),
            Span::styled(format!("{name_short}{} ", " ".repeat(pad)), fg(theme.text)),
            Span::styled("│", fg(theme.line)),
            Span::styled("·".repeat(s_col), fg(theme.faint)),
            Span::styled(bar_char.to_string().repeat(len_cols), fg(color)),
            Span::styled("·".repeat(trailing), fg(theme.faint)),
            Span::styled("│", fg(theme.line)),
        ];
        if !task.meta.is_empty() && width > name_w + track_w + 10 {
            spans.push(Span::styled(
                format!(" {}", clipped(&safe(&task.meta), 16)),
                fg(theme.muted),
            ));
        }
        out.push(Line::from(spans));
    }

    out.push(Line::from(vec![
        Span::styled("✓ ", fg(theme.accent)),
        Span::styled(
            format!("{}  ", label(locale, "done", "xong")),
            fg(theme.muted),
        ),
        Span::styled("▶ ", fg(theme.warm)),
        Span::styled(
            format!("{}  ", label(locale, "active", "đang chạy")),
            fg(theme.muted),
        ),
        Span::styled("! ", fg(theme.danger)),
        Span::styled(
            format!("{}  ", label(locale, "crit", "quan trọng")),
            fg(theme.muted),
        ),
        Span::styled("◆ ", fg(theme.keyword)),
        Span::styled(label(locale, "milestone", "cột mốc"), fg(theme.muted)),
    ]));
    out
}

// ---------------------------------------------------------------------------
// Mermaid mindmap
// ---------------------------------------------------------------------------

struct MindNode {
    depth: usize,
    label: String,
}

struct MindMap {
    nodes: Vec<MindNode>,
}

/// Drops Mermaid's `fa:fa-name` icon tokens: they need an icon font, and
/// the terminal draws with its own default font.
fn strip_mermaid_icons(label: &str) -> String {
    if !label.contains("fa:fa-") {
        return label.to_string();
    }
    label
        .split(' ')
        .filter(|word| !word.starts_with("fa:fa-"))
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

fn clean_mindmap_label(raw: &str) -> String {
    let s = raw.trim();
    let s = s.strip_prefix("root").map(str::trim).unwrap_or(s);
    for (open, close) in [
        ("((", "))"),
        ("{{", "}}"),
        ("([", "])"),
        ("(", ")"),
        ("[", "]"),
        ("{", "}"),
    ] {
        if let Some(inner) = s.strip_prefix(open).and_then(|t| t.strip_suffix(close)) {
            return inner.trim().trim_matches('"').to_string();
        }
    }
    s.trim_matches('"').to_string()
}

fn parse_mermaid_mindmap(raw: &str) -> Option<MindMap> {
    let mut raw_entries: Vec<(usize, String)> = Vec::new();
    for line in raw.lines().skip(1) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("%%") || trimmed.starts_with(":::") {
            continue;
        }
        // `::icon(...)` needs an icon font the terminal does not have.
        if trimmed.starts_with("::icon(") {
            continue;
        }
        let indent = line
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .map(|c| if c == '\t' { 4 } else { 1 })
            .sum::<usize>();
        let label = strip_mermaid_icons(&clean_mindmap_label(trimmed));
        if !label.is_empty() && raw_entries.len() < MAX_NODES {
            raw_entries.push((indent, label));
        }
    }
    if raw_entries.is_empty() {
        return None;
    }
    // Convert arbitrary indentation levels into clean tree depths using a stack.
    let mut stack: Vec<usize> = Vec::new();
    let mut nodes = Vec::with_capacity(raw_entries.len());
    for (indent, label) in raw_entries {
        while let Some(&top) = stack.last() {
            if indent <= top {
                stack.pop();
            } else {
                break;
            }
        }
        let depth = stack.len();
        stack.push(indent);
        nodes.push(MindNode { depth, label });
    }
    Some(MindMap { nodes })
}

fn render_mindmap(map: &MindMap, width: usize, theme: Theme) -> Vec<Line<'static>> {
    let mut is_last = vec![true; map.nodes.len()];
    for (i, (node, last)) in map.nodes.iter().zip(&mut is_last).enumerate() {
        let d = node.depth;
        for node in map.nodes.iter().skip(i + 1) {
            if node.depth < d {
                break;
            }
            if node.depth == d {
                *last = false;
                break;
            }
        }
    }

    let mut out = Vec::new();
    let mut active_guides: Vec<bool> = Vec::new();
    for (node, last) in map.nodes.iter().zip(is_last) {
        if out.len() >= MAX_LINES {
            break;
        }
        let depth = node.depth;
        active_guides.truncate(depth);
        if depth == 0 {
            out.push(Line::from(vec![
                Span::styled("◈ ", bold(theme.accent)),
                Span::styled(
                    clipped(&safe(&node.label), width.saturating_sub(2)),
                    bold(theme.accent),
                ),
            ]));
            continue;
        }
        let mut prefix = String::new();
        for &has_more in active_guides.iter().take(depth.saturating_sub(1)) {
            prefix.push_str(if has_more { "│  " } else { "   " });
        }
        let branch = if last { "└─ " } else { "├─ " };
        while active_guides.len() < depth {
            active_guides.push(false);
        }
        if let Some(slot) = active_guides.get_mut(depth - 1) {
            *slot = !last;
        }
        let color = match depth {
            1 => theme.secondary,
            2 => theme.warm,
            _ => theme.text,
        };
        let style = if depth == 1 { bold(color) } else { fg(color) };
        out.push(Line::from(vec![
            Span::styled(prefix, fg(theme.line)),
            Span::styled(branch, fg(theme.line)),
            Span::styled(safe(&node.label), style),
        ]));
    }
    out
}

// ---------------------------------------------------------------------------
// Mermaid timeline
// ---------------------------------------------------------------------------

struct TimelineEntry {
    section: String,
    period: String,
    events: Vec<String>,
}

struct TimelineChart {
    title: String,
    entries: Vec<TimelineEntry>,
}

fn parse_mermaid_timeline(raw: &str) -> Option<TimelineChart> {
    let mut title = String::new();
    let mut section = String::new();
    let mut entries: Vec<TimelineEntry> = Vec::new();

    for raw_line in raw.lines().skip(1) {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("title ") {
            title = rest.trim().to_string();
            continue;
        }
        if let Some(rest) = line.strip_prefix("section ") {
            section = rest.trim().to_string();
            continue;
        }
        if let Some(cont) = line.strip_prefix(':') {
            if let Some(last) = entries.last_mut() {
                for ev in cont.split(':').map(str::trim).filter(|s| !s.is_empty()) {
                    last.events.push(ev.to_string());
                }
            }
            continue;
        }
        if entries.len() >= MAX_NODES {
            continue;
        }
        let mut parts = line.split(':').map(str::trim).filter(|s| !s.is_empty());
        if let Some(period) = parts.next() {
            let events: Vec<String> = parts.map(String::from).collect();
            entries.push(TimelineEntry {
                section: section.clone(),
                period: period.to_string(),
                events,
            });
        }
    }
    if entries.is_empty() {
        return None;
    }
    Some(TimelineChart { title, entries })
}

fn render_timeline(tl: &TimelineChart, width: usize, theme: Theme) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    let period_w = tl
        .entries
        .iter()
        .map(|e| Line::from(safe(&e.period).as_str()).width())
        .max()
        .unwrap_or(6)
        .clamp(4, (width / 3).clamp(4, 20));

    let mut current_section = String::new();
    for (idx, entry) in tl.entries.iter().enumerate() {
        if out.len() >= MAX_LINES {
            break;
        }
        if !entry.section.is_empty() && entry.section != current_section {
            current_section = entry.section.clone();
            out.push(Line::styled(
                clipped(&format!("▸ {}", safe(&current_section)), width),
                bold(theme.warm),
            ));
        }
        let has_next = idx + 1 < tl.entries.len();
        let period = clipped(&safe(&entry.period), period_w);
        let pad = period_w.saturating_sub(Line::from(period.as_str()).width());
        let first_event = entry.events.first().map(String::as_str).unwrap_or("");
        let mut spans = vec![
            Span::styled("● ", bold(theme.accent)),
            Span::styled(
                format!("{period}{}", " ".repeat(pad)),
                bold(theme.secondary),
            ),
        ];
        if !first_event.is_empty() {
            spans.push(Span::styled(" ──► ", fg(theme.line)));
            spans.push(Span::styled(safe(first_event), fg(theme.text)));
        }
        out.push(Line::from(spans));

        let stem = if has_next { "│" } else { " " };
        let blank_period = " ".repeat(period_w + 1);
        for (ei, ev) in entry.events.iter().enumerate().skip(1) {
            if out.len() >= MAX_LINES {
                break;
            }
            let branch = if ei + 1 == entry.events.len() {
                "└─ "
            } else {
                "├─ "
            };
            out.push(Line::from(vec![
                Span::styled(stem, fg(theme.line)),
                Span::raw(blank_period.clone()),
                Span::styled(format!("  {branch}"), fg(theme.line)),
                Span::styled(safe(ev), fg(theme.text)),
            ]));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Lightweight Markdown ```chart / ```bar / ```sparkline code fences
// ---------------------------------------------------------------------------

struct SimpleChart {
    title: String,
    items: Vec<(String, f64)>,
}

fn parse_simple_chart(raw: &str) -> Option<SimpleChart> {
    let mut title = String::new();
    let mut items = Vec::new();
    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let sep = line.find(':').or_else(|| line.find('='));
        if let Some(pos) = sep {
            let lhs = line[..pos].trim().trim_matches('"');
            let rhs = line[pos + 1..].trim().trim_matches('"');
            if lhs.eq_ignore_ascii_case("title") {
                title = rhs.to_string();
                continue;
            }
            let num_token = rhs
                .trim_end_matches('%')
                .split_whitespace()
                .next()
                .unwrap_or(rhs);
            if let Ok(v) = num_token.parse::<f64>()
                && v.is_finite()
                && !lhs.is_empty()
                && items.len() < MAX_NODES
            {
                items.push((lhs.to_string(), v));
            }
        }
    }
    if items.is_empty() {
        return None;
    }
    Some(SimpleChart { title, items })
}

fn render_simple_chart(
    chart: &SimpleChart,
    width: usize,
    theme: Theme,
    locale: Locale,
) -> Vec<Line<'static>> {
    let palette = [
        theme.accent,
        theme.warm,
        theme.secondary,
        theme.keyword,
        theme.danger,
    ];
    let max_abs = chart
        .items
        .iter()
        .map(|(_, v)| v.abs())
        .fold(0.0f64, f64::max)
        .max(1e-9);
    let all_non_neg = chart.items.iter().all(|(_, v)| *v >= 0.0);
    let total: f64 = chart.items.iter().map(|(_, v)| *v).sum();
    let label_w = chart
        .items
        .iter()
        .map(|(k, _)| Line::from(safe(k).as_str()).width())
        .max()
        .unwrap_or(6)
        .clamp(4, (width / 3).clamp(4, 22));
    let bar_max = width.saturating_sub(label_w + 18).clamp(6, 36);

    let mut out = Vec::new();
    for (idx, (name, val)) in chart.items.iter().enumerate() {
        let ratio = (val.abs() / max_abs).clamp(0.0, 1.0);
        let filled = (ratio * bar_max as f64).round() as usize;
        let filled = filled.min(bar_max);
        let empty = bar_max - filled;
        let color = if *val < 0.0 {
            theme.danger
        } else {
            palette[idx % palette.len()]
        };
        let short = clipped(&safe(name), label_w);
        let pad = label_w.saturating_sub(Line::from(short.as_str()).width());
        let pct_str = if all_non_neg && total > 0.0 {
            format!(" ({:>4.1}%)", val / total * 100.0)
        } else {
            String::new()
        };
        out.push(Line::from(vec![
            Span::styled(format!("{short}{} ", " ".repeat(pad)), fg(theme.text)),
            Span::styled("█".repeat(filled), fg(color)),
            Span::styled("░".repeat(empty), fg(theme.faint)),
            Span::styled(format!(" {}", format_metric(*val)), bold(theme.text)),
            Span::styled(pct_str, fg(theme.muted)),
        ]));
    }
    if chart.items.len() > 1 {
        let min_v = chart
            .items
            .iter()
            .map(|(_, v)| *v)
            .fold(f64::INFINITY, f64::min);
        let max_v = chart
            .items
            .iter()
            .map(|(_, v)| *v)
            .fold(f64::NEG_INFINITY, f64::max);
        let avg_v = total / chart.items.len() as f64;
        out.push(Line::styled(
            clipped(
                &format!(
                    "{}: {} · Min {} · Max {} · Avg {}",
                    label(locale, "Total", "Tổng"),
                    format_metric(total),
                    format_metric(min_v),
                    format_metric(max_v),
                    format_metric(avg_v)
                ),
                width,
            ),
            fg(theme.muted),
        ));
    }
    out
}

struct SparklineChart {
    title: String,
    values: Vec<f64>,
}

fn parse_sparkline(raw: &str) -> Option<SparklineChart> {
    let mut title = String::new();
    let mut values = Vec::new();
    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("title:") {
            title = rest.trim().to_string();
            continue;
        }
        for tok in line.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
            if let Ok(v) = tok.trim().parse::<f64>()
                && v.is_finite()
                && values.len() < MAX_NODES
            {
                values.push(v);
            }
        }
    }
    if values.is_empty() {
        return None;
    }
    Some(SparklineChart { title, values })
}

fn render_sparkline(
    spark: &SparklineChart,
    width: usize,
    theme: Theme,
    locale: Locale,
) -> Vec<Line<'static>> {
    let ticks = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let min_v = spark.values.iter().copied().fold(f64::INFINITY, f64::min);
    let max_v = spark
        .values
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let span = max_v - min_v;
    let avg_v = spark.values.iter().sum::<f64>() / spark.values.len() as f64;

    let mut glyphs = String::new();
    for &v in spark.values.iter().take(width.max(1)) {
        let idx = if span <= 1e-12 {
            3
        } else {
            (((v - min_v) / span) * 7.0).round() as usize
        };
        glyphs.push(ticks[idx.min(7)]);
    }
    vec![
        Line::styled(glyphs, bold(theme.accent)),
        Line::styled(
            clipped(
                &format!(
                    "Min {} · Avg {} · Max {} · {} {}",
                    format_metric(min_v),
                    format_metric(avg_v),
                    format_metric(max_v),
                    spark.values.len(),
                    label(locale, "pts", "điểm")
                ),
                width,
            ),
            fg(theme.muted),
        ),
    ]
}

// ---------------------------------------------------------------------------
// Mermaid classDiagram & erDiagram
// ---------------------------------------------------------------------------

struct ClassDiagram {
    classes: BTreeMap<String, Vec<String>>,
    relations: Vec<String>,
}

fn parse_mermaid_class(raw: &str) -> Option<ClassDiagram> {
    let mut classes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut relations = Vec::new();
    let mut current: Option<String> = None;
    for raw_line in raw.lines().skip(1) {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        if let Some(ref cls) = current {
            if line == "}" {
                current = None;
            } else {
                classes
                    .entry(cls.clone())
                    .or_default()
                    .push(line.to_string());
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("class ") {
            let name = rest.trim().trim_end_matches('{').trim().to_string();
            classes.entry(name.clone()).or_default();
            if rest.contains('{') {
                current = Some(name);
            }
            continue;
        }
        if line.contains("<|--")
            || line.contains("--|>")
            || line.contains("*--")
            || line.contains("o--")
            || line.contains("-->")
            || line.contains("..>")
            || line.contains("--")
        {
            relations.push(line.to_string());
            continue;
        }
        if let Some((cls, member)) = line.split_once(':') {
            classes
                .entry(cls.trim().to_string())
                .or_default()
                .push(member.trim().to_string());
        }
    }
    if classes.is_empty() && relations.is_empty() {
        return None;
    }
    Some(ClassDiagram { classes, relations })
}

fn render_class_diagram(diag: &ClassDiagram, width: usize, theme: Theme) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    for (name, members) in &diag.classes {
        let box_w = width.clamp(12, 44);
        let title = clipped(&safe(name), box_w.saturating_sub(4));
        let top = format!(
            "┌─ {title} {}┐",
            "─".repeat(box_w.saturating_sub(Line::from(title.as_str()).width() + 4))
        );
        out.push(Line::styled(clipped(&top, width), bold(theme.accent)));
        for m in members.iter().take(12) {
            out.push(Line::styled(
                clipped(&format!("│ {}", safe(m)), width),
                fg(theme.text),
            ));
        }
        out.push(Line::styled(
            format!("└{}┘", "─".repeat(box_w.saturating_sub(2))),
            fg(theme.secondary),
        ));
    }
    for rel in &diag.relations {
        out.push(Line::styled(
            clipped(&format!("  ↳ {}", safe(rel)), width),
            fg(theme.warm),
        ));
    }
    out
}

struct ErDiagram {
    entities: BTreeMap<String, Vec<String>>,
    relations: Vec<String>,
}

fn parse_mermaid_er(raw: &str) -> Option<ErDiagram> {
    let mut entities: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut relations = Vec::new();
    let mut current: Option<String> = None;
    for raw_line in raw.lines().skip(1) {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        if let Some(ref ent) = current {
            if line == "}" {
                current = None;
            } else {
                entities
                    .entry(ent.clone())
                    .or_default()
                    .push(line.to_string());
            }
            continue;
        }
        if line.ends_with('{') {
            let name = line.trim_end_matches('{').trim().to_string();
            entities.entry(name.clone()).or_default();
            current = Some(name);
            continue;
        }
        if line.contains("--") || line.contains("..") {
            let tokens: Vec<&str> = line.split_whitespace().collect();
            if tokens.len() >= 3 {
                entities.entry(tokens[0].to_string()).or_default();
                entities.entry(tokens[2].to_string()).or_default();
            }
            relations.push(line.to_string());
        }
    }
    if entities.is_empty() && relations.is_empty() {
        return None;
    }
    Some(ErDiagram {
        entities,
        relations,
    })
}

fn render_er_diagram(diag: &ErDiagram, width: usize, theme: Theme) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    for (name, fields) in &diag.entities {
        let box_w = width.clamp(12, 44);
        let title = clipped(&safe(name), box_w.saturating_sub(4));
        let top = format!(
            "╭─ {title} {}╮",
            "─".repeat(box_w.saturating_sub(Line::from(title.as_str()).width() + 4))
        );
        out.push(Line::styled(clipped(&top, width), bold(theme.keyword)));
        for f in fields.iter().take(12) {
            out.push(Line::styled(
                clipped(&format!("│ {}", safe(f)), width),
                fg(theme.text),
            ));
        }
        out.push(Line::styled(
            format!("╰{}╯", "─".repeat(box_w.saturating_sub(2))),
            fg(theme.secondary),
        ));
    }
    for rel in &diag.relations {
        out.push(Line::styled(
            clipped(&format!("  ↔ {}", safe(rel)), width),
            fg(theme.warm),
        ));
    }
    out
}

// ---------------------------------------------------------------------------
// ASCII / Unicode box-drawing diagram passthrough with subtle glyph coloring
// ---------------------------------------------------------------------------

fn render_ascii_diagram(raw: &str, width: usize, theme: Theme) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    for raw_line in raw.lines().take(MAX_LINES) {
        let line_text = clipped(&safe(raw_line), width);
        let mut spans: Vec<Span<'static>> = Vec::new();
        for ch in line_text.chars() {
            let is_graphic = matches!(
                ch,
                '┌' | '┐'
                    | '└'
                    | '┘'
                    | '╭'
                    | '╮'
                    | '╰'
                    | '╯'
                    | '├'
                    | '┤'
                    | '┬'
                    | '┴'
                    | '┼'
                    | '─'
                    | '│'
                    | '═'
                    | '║'
                    | '►'
                    | '◄'
                    | '▲'
                    | '▼'
                    | '→'
                    | '←'
                    | '↑'
                    | '↓'
                    | '+'
                    | '|'
                    | '-'
                    | '>'
                    | '<'
            );
            let style = if is_graphic {
                fg(theme.secondary)
            } else {
                fg(theme.text)
            };
            if let Some(last) = spans.last_mut().filter(|s| s.style == style) {
                last.content.to_mut().push(ch);
            } else {
                spans.push(Span::styled(ch.to_string(), style));
            }
        }
        out.push(Line::from(spans));
    }
    out
}

#[cfg(test)]
mod tests {

    #[test]
    fn mermaid_icon_tokens_are_dropped_from_labels() {
        assert_eq!(strip_mermaid_icons("fa:fa-car Car"), "Car");
        assert_eq!(strip_mermaid_icons("Plain label"), "Plain label");
        let map = parse_mermaid_mindmap(
            "mindmap\n  root((Notes))\n    A\n      ::icon(fa fa-book)\n    fa:fa-bolt B\n",
        )
        .unwrap();
        let labels: Vec<&str> = map.nodes.iter().map(|n| n.label.as_str()).collect();
        assert_eq!(labels, ["Notes", "A", "B"]);
    }

    use super::*;

    #[test]
    fn pie_ignores_non_finite_and_negative_slices() {
        let pie = parse_mermaid_pie("pie\n  \"A\": inf\n  \"B\": NaN\n  \"C\": -1\n  \"D\": 3\n")
            .unwrap();
        assert_eq!(pie.slices, vec![("D".to_string(), 3.0)]);
        assert!(parse_mermaid_pie("pie\n  \"A\": infinity\n").is_none());
        let text: String = render_pie(&pie, 60, Theme::new(false), Locale::En)
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        assert!(text.contains("100.0%") && !text.contains("NaN"));
    }

    #[test]
    fn xychart_gantt_mindmap_timeline_and_generic_charts_render_within_width() {
        let cases: &[(&str, &str, &[&str])] = &[
            (
                "mermaid",
                "xychart-beta\n  title \"Monthly Revenue\"\n  x-axis [Jan, Feb, Mar, Apr]\n  y-axis \"USD\" 0 --> 120\n  bar [45, 72, 68, 110]\n  line [40, 65, 70, 105]\n",
                &["Monthly Revenue", "Jan", "Bar", "Line"],
            ),
            (
                "mermaid",
                "gantt\n  title Release Roadmap\n  section Core\n  Parser :done, p1, 2026-01-01, 4d\n  Viewer :active, p2, after p1, 3d\n  section QA\n  Gate :crit, 2026-01-08, 2d\n  Ship :milestone, 2026-01-10, 0d\n",
                &["Gantt", "Core", "Parser", "Viewer", "done"],
            ),
            (
                "mermaid",
                "mindmap\n  root((GuineaNote))\n    Editor\n      Rope\n      Undo\n    Review\n      Markdown\n      YAML\n",
                &["Mindmap", "GuineaNote", "Editor", "Review"],
            ),
            (
                "mermaid",
                "timeline\n  title History\n  section 2026\n  Q1 : Core : TUI\n  Q2 : Review\n     : Charts\n",
                &["Timeline", "History", "Q1", "Charts"],
            ),
            (
                "chart",
                "title: Latency\nFast: 12\nMid: 24\nSlow: 48\n",
                &["Latency", "Fast", "Total"],
            ),
            (
                "sparkline",
                "title: Trend\n10 20 15 35 50 42\n",
                &["Trend", "Min 10", "Max 50"],
            ),
        ];

        for &(alias, raw, expected) in cases {
            assert!(
                is_diagram_fence(alias, raw),
                "fence {alias} must be detected"
            );
            for width in [20, 48, 96] {
                for locale in [Locale::En, Locale::Vi] {
                    let rendered = render_diagram(alias, raw, width, Theme::new(false), locale);
                    assert!(
                        !rendered.rows.is_empty(),
                        "{alias} at width {width} produced no rows"
                    );
                    assert!(
                        rendered.rows.iter().all(|row| row.width() <= width),
                        "{alias} overflowed width {width}"
                    );
                    if width == 96 && locale == Locale::En {
                        let full = format!(
                            "{}\n{}",
                            rendered.title,
                            rendered
                                .rows
                                .iter()
                                .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
                                .collect::<String>()
                        );
                        for token in expected {
                            assert!(full.contains(token), "{alias} missing {token} in:\n{full}");
                        }
                    }
                }
            }
        }
    }
}
