use super::{
    layout::{DashPattern, Draw, Layout, Rgb, Sheet, MM},
    plan::{invalid, AssociationDisplay, ChartLayout},
    selection::{
        builtin_relation_label, relation_edge_label, relation_label, relation_sort_key, string,
        Entry, Selection,
    },
    Job,
};
use crate::core::error::CoreResult;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const ARROW_LENGTH: f32 = 5.0;
const ARROW_WIDTH: f32 = 3.2;

struct Node {
    id: String,
    number: usize,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    lines: Vec<(String, Option<String>)>,
    band: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PortSide {
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EdgeGeomKind {
    SelfLoop,
    SameColumn,
    CrossColumn,
}

struct PlottedEdge {
    rel_id: String,
    a_idx: usize,
    b_idx: usize,
    band: usize,
    category_rank: u8,
    kind: EdgeGeomKind,
    bulge_side: PortSide,
    dash: DashPattern,
    double_line: bool,
    directed_arrow: bool,
    line_width: f32,
    color: Rgb,
    edge_label: Option<String>,
    ax: f32,
    ay: f32,
    bx: f32,
    by: f32,
    mid_x: f32,
    bulge: f32,
    loop_idx: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct LegendEntry {
    category_rank: u8,
    sort_order: i32,
    label: String,
    dash: DashPattern,
    double_line: bool,
    directed_arrow: bool,
    is_association: bool,
    color: Rgb,
}

#[derive(Clone, Copy)]
struct Box2d {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Box2d {
    fn intersects(&self, other: &Self, pad: f32) -> bool {
        self.x - pad < other.x + other.w
            && self.x + self.w + pad > other.x
            && self.y - pad < other.y + other.h
            && self.y + self.h + pad > other.y
    }
}

fn fit_y(y: f32, height: f32, step: f32, overlap: f32) -> f32 {
    let row = (y / step).floor();
    let top = y.max(row * step + if row > 0.0 { overlap + 1.0 } else { 0.0 });
    if top + height <= (row + 1.0) * step - 1.0 {
        top
    } else {
        (row + 1.0) * step + overlap + 1.0
    }
}

type CardLine = (String, Option<String>);
type SidePortEntry = (usize, bool, f32, f32, u8, String);
type EdgeSpan = (f32, f32, usize);
type LegendRow = Vec<(usize, f32, f32)>;
type LegendBlockLayout = (f32, Vec<LegendRow>, Vec<String>);

#[allow(clippy::too_many_arguments)]
fn build_card_lines(
    book: &Layout<'_>,
    entry: &Entry,
    entries: &BTreeMap<&str, &Entry>,
    incoming: &BTreeMap<&str, Vec<&serde_json::Value>>,
    selection: &Selection,
    assoc_display: AssociationDisplay,
    size: f32,
    width: f32,
) -> Vec<CardLine> {
    let mut lines: Vec<(String, Option<String>)> = book
        .font
        .lines(
            &format!("【{}】{}", entry.number, entry.name),
            size,
            width - 16.0,
            false,
        )
        .into_iter()
        .map(|v| (v, Some(entry.id.clone())))
        .collect();
    lines.push((
        entry
            .generation
            .map(|g| format!("第 {g} 世"))
            .unwrap_or_else(|| "世代未定".into()),
        None,
    ));
    lines.push((
        format!("本册位置：{}", book.reference(&entry.id)),
        Some(entry.id.clone()),
    ));
    let mut rels: Vec<&serde_json::Value> = incoming
        .get(entry.id.as_str())
        .into_iter()
        .flatten()
        .copied()
        .filter(|r| {
            !(assoc_display == AssociationDisplay::BiographiesOnly
                && string(r, "category") == "association")
        })
        .collect();
    rels.sort_by(|a, b| {
        relation_sort_key(a, &entry.id, entries, &selection.relation_types).cmp(&relation_sort_key(
            b,
            &entry.id,
            entries,
            &selection.relation_types,
        ))
    });
    for r in rels {
        let a = string(r, "fromPersonId");
        let b = string(r, "toPersonId");
        let outgoing = a == entry.id;
        let other = if outgoing { b } else { a };
        let target = format!("chart:{other}");
        let label = relation_label(r, outgoing, &selection.relation_types);
        let category = string(r, "category");
        let prefix = match category {
            "parent" if outgoing => "子女／受监护",
            "parent" => "父母／监护",
            "partner" => "伴侣",
            _ => "关联",
        };
        let line = format!(
            "{prefix}：{label}【{}】{}",
            entries[other].number,
            book.reference(&target)
        );
        lines.extend(
            book.font
                .lines(&line, size, width - 16.0, false)
                .into_iter()
                .map(|line| (line, Some(target.clone()))),
        );
    }
    lines
}

#[allow(clippy::too_many_arguments)]
fn emit_entry_cards(
    book: &Layout<'_>,
    entry: &Entry,
    lines: Vec<(String, Option<String>)>,
    col_x: f32,
    mut y: f32,
    width: f32,
    size: f32,
    max_lines: usize,
    tiled: bool,
    step_y: f32,
    overlap: f32,
    band: usize,
    nodes: &mut Vec<Node>,
) -> f32 {
    let mut remaining = lines.into_iter().peekable();
    let mut continuation = false;
    while remaining.peek().is_some() {
        let mut chunk = Vec::new();
        if continuation {
            chunk.extend(
                book.font
                    .lines(
                        &format!("续【{}】", entry.number),
                        size,
                        width - 16.0,
                        false,
                    )
                    .into_iter()
                    .map(|line| (line, Some(entry.id.clone()))),
            );
        }
        let budget = max_lines.saturating_sub(chunk.len()).max(1);
        chunk.extend(remaining.by_ref().take(budget));
        let height = chunk.len() as f32 * size * 1.5 + 18.0;
        if tiled {
            y = fit_y(y, height, step_y, overlap);
        }
        nodes.push(Node {
            id: entry.id.clone(),
            number: entry.number,
            x: col_x,
            y,
            width,
            height,
            lines: chunk,
            band,
        });
        y += height + size * 3.0;
        continuation = true;
    }
    y
}

#[allow(clippy::too_many_arguments)]
fn layout_generations(
    book: &Layout<'_>,
    selection: &Selection,
    entries: &BTreeMap<&str, &Entry>,
    incoming: &BTreeMap<&str, Vec<&serde_json::Value>>,
    assoc_display: AssociationDisplay,
    size: f32,
    width: f32,
    gap: f32,
    max_lines: usize,
    tiled: bool,
    content_width: f32,
    step_y: f32,
    overlap: f32,
) -> (Vec<Node>, Vec<(String, f32)>) {
    let mut grouped: BTreeMap<usize, BTreeMap<Option<i32>, Vec<&Entry>>> = BTreeMap::new();
    for entry in &selection.entries {
        grouped
            .entry(entry.branch)
            .or_default()
            .entry(entry.generation)
            .or_default()
            .push(entry);
    }
    let columns_per_band = if tiled {
        ((content_width + gap) / (width + gap)).floor().max(1.0) as usize
    } else {
        4
    };
    let label_reserve = (size * 18.0).min((step_y - overlap - 2.0).max(size * 6.0));
    let mut nodes = Vec::new();
    let mut labels = Vec::new();
    let mut base_y = 0.0;

    for (branch, mut layers_map) in grouped {
        let unknown_members = layers_map.remove(&None).unwrap_or_default();
        let is_assoc_section = selection.association_branch == Some(branch);
        let split_unknown_grid = is_assoc_section || unknown_members.len() > 6;

        let mut layers: Vec<(Option<i32>, Vec<&Entry>)> = layers_map.into_iter().collect();
        layers.sort_by_key(|(generation, _)| (generation.is_none(), *generation));
        if !split_unknown_grid && !unknown_members.is_empty() {
            layers.push((None, unknown_members.clone()));
        }

        for band in layers.chunks(columns_per_band) {
            if tiled {
                base_y = fit_y(base_y, label_reserve, step_y, overlap);
            }
            labels.push((
                format!(
                    "分支 {branch} · {}",
                    band.first()
                        .and_then(|(g, _)| *g)
                        .map(|g| format!("第 {g} 世起"))
                        .unwrap_or_else(|| "世代未定".into())
                ),
                base_y,
            ));
            let band_id = labels.len();
            let mut bottom = base_y + size * 3.0;
            for (column, (_, members)) in band.iter().enumerate() {
                let mut y = base_y + size * 3.0;
                for entry in members {
                    let lines = build_card_lines(
                        book,
                        entry,
                        entries,
                        incoming,
                        selection,
                        assoc_display,
                        size,
                        width,
                    );
                    y = emit_entry_cards(
                        book,
                        entry,
                        lines,
                        column as f32 * (width + gap),
                        y,
                        width,
                        size,
                        max_lines,
                        tiled,
                        step_y,
                        overlap,
                        band_id,
                        &mut nodes,
                    );
                }
                bottom = bottom.max(y);
            }
            base_y = bottom + size * 4.0;
        }

        if split_unknown_grid && !unknown_members.is_empty() {
            if tiled {
                base_y = fit_y(base_y, label_reserve, step_y, overlap);
            }
            let title = if is_assoc_section {
                "关联人物分节".to_string()
            } else {
                format!("分支 {branch} · 世代未定／关联人物")
            };
            labels.push((title, base_y));
            let band_id = labels.len();
            let grid_cols = if tiled {
                columns_per_band.min(unknown_members.len()).max(1)
            } else {
                ((unknown_members.len() as f32).sqrt().ceil() as usize)
                    .clamp(2, 6)
                    .min(unknown_members.len())
            };
            let per_col = unknown_members.len().div_ceil(grid_cols);
            let mut bottom = base_y + size * 3.0;
            for (column, chunk) in unknown_members.chunks(per_col).enumerate() {
                let mut y = base_y + size * 3.0;
                for entry in chunk {
                    let lines = build_card_lines(
                        book,
                        entry,
                        entries,
                        incoming,
                        selection,
                        assoc_display,
                        size,
                        width,
                    );
                    y = emit_entry_cards(
                        book,
                        entry,
                        lines,
                        column as f32 * (width + gap),
                        y,
                        width,
                        size,
                        max_lines,
                        tiled,
                        step_y,
                        overlap,
                        band_id,
                        &mut nodes,
                    );
                }
                bottom = bottom.max(y);
            }
            base_y = bottom + size * 4.0;
        }
    }

    (nodes, labels)
}

fn order_network_component(component: &[usize], adj: &[Vec<usize>]) -> Vec<usize> {
    if component.len() <= 2 {
        return component.to_vec();
    }
    let core = *component
        .iter()
        .min_by_key(|&&u| (Reverse(adj[u].len()), u))
        .expect("non-empty component");
    let mut dist: BTreeMap<usize, usize> = BTreeMap::new();
    let mut layers: Vec<Vec<usize>> = Vec::new();
    let mut queue = VecDeque::new();
    dist.insert(core, 0);
    queue.push_back(core);
    layers.push(vec![core]);

    while let Some(u) = queue.pop_front() {
        let d = dist[&u];
        let mut neighbors = adj[u].clone();
        neighbors.sort_by_key(|&v| (Reverse(adj[v].len()), v));
        for v in neighbors {
            if let std::collections::btree_map::Entry::Vacant(slot) = dist.entry(v) {
                let nd = d + 1;
                slot.insert(nd);
                if layers.len() <= nd {
                    layers.resize(nd + 1, Vec::new());
                }
                layers[nd].push(v);
                queue.push_back(v);
            }
        }
    }

    // 4 fixed iterations of deterministic barycenter ordering across BFS layers.
    let mut pos: BTreeMap<usize, usize> = BTreeMap::new();
    for layer in &layers {
        for (i, &u) in layer.iter().enumerate() {
            pos.insert(u, i);
        }
    }
    let layer_count = layers.len();
    for _ in 0..4 {
        for (d, layer) in layers.iter_mut().enumerate().skip(1) {
            let mut scored: Vec<(f64, Reverse<usize>, usize)> = layer
                .iter()
                .map(|&u| {
                    let mut sum = 0.0;
                    let mut cnt = 0usize;
                    for &v in &adj[u] {
                        if dist.get(&v).copied() == Some(d - 1) {
                            sum += pos[&v] as f64;
                            cnt += 1;
                        }
                    }
                    let bc = if cnt > 0 {
                        sum / cnt as f64
                    } else {
                        pos[&u] as f64
                    };
                    (bc, Reverse(adj[u].len()), u)
                })
                .collect();
            scored.sort_by(|a, b| {
                a.0.total_cmp(&b.0)
                    .then_with(|| (a.1, a.2).cmp(&(b.1, b.2)))
            });
            *layer = scored.into_iter().map(|(_, _, u)| u).collect();
            for (i, &u) in layer.iter().enumerate() {
                pos.insert(u, i);
            }
        }
        for d in (0..layer_count.saturating_sub(1)).rev() {
            let mut scored: Vec<(f64, Reverse<usize>, usize)> = layers[d]
                .iter()
                .map(|&u| {
                    let mut sum = 0.0;
                    let mut cnt = 0usize;
                    for &v in &adj[u] {
                        if dist.get(&v).copied() == Some(d + 1) {
                            sum += pos[&v] as f64;
                            cnt += 1;
                        }
                    }
                    let bc = if cnt > 0 {
                        sum / cnt as f64
                    } else {
                        pos[&u] as f64
                    };
                    (bc, Reverse(adj[u].len()), u)
                })
                .collect();
            scored.sort_by(|a, b| {
                a.0.total_cmp(&b.0)
                    .then_with(|| (a.1, a.2).cmp(&(b.1, b.2)))
            });
            layers[d] = scored.into_iter().map(|(_, _, u)| u).collect();
            for (i, &u) in layers[d].iter().enumerate() {
                pos.insert(u, i);
            }
        }
    }

    layers.into_iter().flatten().collect()
}

#[allow(clippy::too_many_arguments)]
fn layout_network(
    book: &Layout<'_>,
    selection: &Selection,
    entries: &BTreeMap<&str, &Entry>,
    incoming: &BTreeMap<&str, Vec<&serde_json::Value>>,
    assoc_display: AssociationDisplay,
    size: f32,
    width: f32,
    gap: f32,
    max_lines: usize,
    tiled: bool,
    content_width: f32,
    step_y: f32,
    overlap: f32,
) -> (Vec<Node>, Vec<(String, f32)>) {
    let n = selection.entries.len();
    let idx_by_id: BTreeMap<&str, usize> = selection
        .entries
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id.as_str(), i))
        .collect();
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for r in &selection.relationships {
        if let (Some(&a), Some(&b)) = (
            idx_by_id.get(string(r, "fromPersonId")),
            idx_by_id.get(string(r, "toPersonId")),
        ) {
            if a != b {
                adj[a].push(b);
                adj[b].push(a);
            }
        }
    }
    for list in &mut adj {
        list.sort_unstable();
        list.dedup();
    }

    let mut visited = vec![false; n];
    let mut clusters: Vec<Vec<usize>> = Vec::new();
    let mut singletons: Vec<usize> = Vec::new();
    for start in 0..n {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        let mut comp = vec![start];
        let mut queue = VecDeque::from([start]);
        while let Some(u) = queue.pop_front() {
            for &v in &adj[u] {
                if !visited[v] {
                    visited[v] = true;
                    comp.push(v);
                    queue.push_back(v);
                }
            }
        }
        comp.sort_unstable();
        if comp.len() == 1 {
            singletons.push(comp[0]);
        } else {
            clusters.push(comp);
        }
    }
    clusters.sort_by_key(|c| (Reverse(c.len()), c[0]));

    let grid_cols = if tiled {
        ((content_width + gap) / (width + gap)).floor().max(1.0) as usize
    } else {
        let max_safe_cols = ((14_000.0 + gap) / (width + gap)).floor().max(1.0) as usize;
        ((n as f32).sqrt().ceil() as usize)
            .clamp(2, 10)
            .min(n.max(1))
            .min(max_safe_cols)
    };
    let label_reserve = (size * 18.0).min((step_y - overlap - 2.0).max(size * 6.0));
    let mut nodes = Vec::new();
    let mut labels = Vec::new();
    let mut base_y = 0.0;

    let mut blocks: Vec<(String, Vec<usize>)> = clusters
        .into_iter()
        .enumerate()
        .map(|(i, comp)| {
            let ordered = order_network_component(&comp, &adj);
            (
                format!("关系集群 {} · {} 人", i + 1, ordered.len()),
                ordered,
            )
        })
        .collect();
    if !singletons.is_empty() {
        let count = singletons.len();
        blocks.push((format!("独立人物 · {count} 人"), singletons));
    }

    for (title, ordered) in blocks {
        if tiled {
            base_y = fit_y(base_y, label_reserve, step_y, overlap);
        }
        labels.push((title, base_y));
        let band_id = labels.len();
        let mut row_y = base_y + size * 3.0;
        let cols = grid_cols.min(ordered.len()).max(1);
        for row_slice in ordered.chunks(cols) {
            let prepared: Vec<(&Entry, Vec<CardLine>)> = row_slice
                .iter()
                .map(|&idx| {
                    let entry = &selection.entries[idx];
                    let lines = build_card_lines(
                        book,
                        entry,
                        entries,
                        incoming,
                        selection,
                        assoc_display,
                        size,
                        width,
                    );
                    (entry, lines)
                })
                .collect();
            if tiled {
                let row_first_h = prepared
                    .iter()
                    .map(|(_, lines)| lines.len().min(max_lines) as f32 * size * 1.5 + 18.0)
                    .fold(0.0_f32, f32::max);
                if row_first_h <= step_y - overlap - 2.0 {
                    row_y = fit_y(row_y, row_first_h, step_y, overlap);
                }
            }
            let mut next_row_y = row_y;
            for (col, (entry, lines)) in prepared.into_iter().enumerate() {
                let end_y = emit_entry_cards(
                    book,
                    entry,
                    lines,
                    col as f32 * (width + gap),
                    row_y,
                    width,
                    size,
                    max_lines,
                    tiled,
                    step_y,
                    overlap,
                    band_id,
                    &mut nodes,
                );
                next_row_y = next_row_y.max(end_y);
            }
            row_y = next_row_y;
        }
        base_y = row_y + size * 4.0;
    }

    (nodes, labels)
}

fn interval_color(spans: &[(f32, f32, usize)]) -> (BTreeMap<usize, usize>, usize) {
    let mut sorted = spans.to_vec();
    sorted.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then_with(|| a.1.total_cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    let mut lane_ends: Vec<f32> = Vec::new();
    let mut assigned = BTreeMap::new();
    for (start, end, id) in sorted {
        let mut chosen = None;
        for (lane, lane_end) in lane_ends.iter_mut().enumerate() {
            if *lane_end <= start {
                *lane_end = end;
                chosen = Some(lane);
                break;
            }
        }
        let lane = match chosen {
            Some(l) => l,
            None => {
                lane_ends.push(end);
                lane_ends.len() - 1
            }
        };
        assigned.insert(id, lane);
    }
    (assigned, lane_ends.len())
}

#[allow(clippy::too_many_arguments)]
fn plan_edges(
    book: &Layout<'_>,
    selection: &Selection,
    nodes: &[Node],
    assoc_display: AssociationDisplay,
    size: f32,
    width: f32,
    gap: f32,
    tiled: bool,
    step_x: f32,
    step_y: f32,
    columns: usize,
    view_width: f32,
    view_height: f32,
) -> (Vec<PlottedEdge>, Vec<LegendEntry>, Vec<String>) {
    let mut first_node: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, node) in nodes.iter().enumerate() {
        first_node.entry(node.id.as_str()).or_insert(i);
    }
    let tile_of = |node: &Node| -> usize {
        (node.y / step_y).floor() as usize * columns + (node.x / step_x).floor() as usize
    };
    let choose_bulge_side = |node: &Node| -> (PortSide, f32) {
        if !tiled {
            return (PortSide::Right, gap * 0.88);
        }
        let tile_col = (node.x / step_x).floor();
        let tile_left = tile_col * step_x;
        let tile_right = tile_left + view_width;
        let right_clear = (tile_right - (node.x + node.width) - 2.0).max(0.0);
        let left_clear = (node.x - tile_left - 2.0).max(0.0);
        let max_bulge = gap * 0.85;
        if right_clear >= 24.0 {
            (PortSide::Right, right_clear.min(max_bulge))
        } else if left_clear >= 24.0 {
            (PortSide::Left, left_clear.min(max_bulge))
        } else if right_clear >= left_clear {
            (PortSide::Right, right_clear.min(max_bulge))
        } else {
            (PortSide::Left, left_clear.min(max_bulge))
        }
    };

    let mut edges = Vec::new();
    let mut plotted_legend: BTreeSet<LegendEntry> = BTreeSet::new();
    let mut plotted_labels: BTreeSet<String> = BTreeSet::new();
    let mut unplotted_candidates: BTreeSet<String> = BTreeSet::new();

    for r in &selection.relationships {
        let a_id = string(r, "fromPersonId");
        let b_id = string(r, "toPersonId");
        let (Some(&a_idx), Some(&b_idx)) = (first_node.get(a_id), first_node.get(b_id)) else {
            continue;
        };
        let category = string(r, "category");
        let r_type = string(r, "type");
        let rt = if r_type == "custom" {
            selection.relation_types.get(string(r, "relationTypeId"))
        } else {
            None
        };
        let dash = if let Some(rt) = rt {
            DashPattern::from_line_style(&rt.line_style)
        } else if category == "parent" {
            DashPattern::from_builtin_parent(r_type)
        } else {
            DashPattern::Solid
        };
        let double_line = category == "partner";
        let is_self = a_idx == b_idx;
        let directed_arrow =
            is_self || (category == "association" && rt.is_some_and(|t| t.direction == "directed"));
        let line_width = if category == "association" {
            0.65
        } else {
            0.75
        };
        let color = Rgb::for_relationship(
            category,
            rt.map(|t| t.color_token.as_str()),
            book.plan.chart.color_mode,
        );
        let legend_label = if let Some(rt) = rt {
            rt.name.clone()
        } else if category == "partner" {
            "伴侣".to_string()
        } else {
            builtin_relation_label(r_type).to_string()
        };
        let category_rank = match category {
            "parent" => 0,
            "partner" => 1,
            "association" => 2,
            _ => 3,
        };
        let sort_order = rt.map(|t| t.sort_order).unwrap_or(0);

        let eligible_by_plan = if category == "association" {
            assoc_display == AssociationDisplay::LinesAndCards
                && (book.plan.chart.association_line_type_ids.is_empty()
                    || book
                        .plan
                        .chart
                        .association_line_type_ids
                        .iter()
                        .any(|id| id == string(r, "relationTypeId")))
        } else {
            true
        };

        let a = &nodes[a_idx];
        let b = &nodes[b_idx];
        let dx = (a.x - b.x).abs();
        let dy = (a.y - b.y).abs();
        // Keep direct cross-column orthogonal edges strictly between adjacent columns so no
        // horizontal leg ever slices across an intermediate column's person cards.
        let max_dx = width + gap + 1.0;
        let same_col_max_dy = if tiled {
            view_height
        } else {
            view_height.min(size * 60.0).max(size * 24.0)
        };
        let (bulge_side, bulge_cap) = choose_bulge_side(a);
        let local = a.band == b.band
            && (!tiled || tile_of(a) == tile_of(b))
            && if is_self {
                bulge_cap >= 8.0
            } else if dx < 1.0 {
                dy <= same_col_max_dy && bulge_cap >= 8.0
            } else {
                dy <= view_height * 1.5 && dx <= max_dx
            };

        if eligible_by_plan && local {
            let kind = if is_self {
                EdgeGeomKind::SelfLoop
            } else if dx < 1.0 {
                EdgeGeomKind::SameColumn
            } else {
                EdgeGeomKind::CrossColumn
            };
            let edge_label = if category == "association" || r_type == "custom" {
                Some(relation_edge_label(r, &selection.relation_types))
            } else {
                None
            };
            edges.push(PlottedEdge {
                rel_id: string(r, "id").to_owned(),
                a_idx,
                b_idx,
                band: a.band,
                category_rank,
                kind,
                bulge_side,
                dash,
                double_line,
                directed_arrow,
                line_width,
                color,
                edge_label,
                ax: 0.0,
                ay: 0.0,
                bx: 0.0,
                by: 0.0,
                mid_x: 0.0,
                bulge: 12.0_f32.min(bulge_cap),
                loop_idx: 0,
            });
            plotted_labels.insert(legend_label.clone());
            plotted_legend.insert(LegendEntry {
                category_rank,
                sort_order,
                label: legend_label,
                dash,
                double_line,
                directed_arrow,
                is_association: category == "association",
                color,
            });
        } else if category == "association" || r_type == "custom" {
            unplotted_candidates.insert(legend_label);
        }
    }

    // 1. Distribute ports evenly along each node's Left and Right sides.
    let mut side_ports: BTreeMap<(usize, u8), Vec<SidePortEntry>> = BTreeMap::new();
    let mut self_loop_counts: BTreeMap<usize, usize> = BTreeMap::new();

    for (e_idx, edge) in edges.iter_mut().enumerate() {
        let a = &nodes[edge.a_idx];
        let b = &nodes[edge.b_idx];
        match edge.kind {
            EdgeGeomKind::SelfLoop => {
                let cnt = self_loop_counts.entry(edge.a_idx).or_insert(0);
                edge.loop_idx = *cnt;
                *cnt += 1;
                let (px, side_key) = if edge.bulge_side == PortSide::Right {
                    (a.x + a.width, 1)
                } else {
                    (a.x, 0)
                };
                edge.ax = px;
                edge.bx = px;
                side_ports.entry((edge.a_idx, side_key)).or_default().push((
                    e_idx,
                    true,
                    a.y,
                    a.x,
                    edge.category_rank,
                    edge.rel_id.clone(),
                ));
            }
            EdgeGeomKind::SameColumn => {
                let (ax, bx, side_key) = if edge.bulge_side == PortSide::Right {
                    (a.x + a.width, b.x + b.width, 1)
                } else {
                    (a.x, b.x, 0)
                };
                edge.ax = ax;
                edge.bx = bx;
                side_ports.entry((edge.a_idx, side_key)).or_default().push((
                    e_idx,
                    true,
                    b.y,
                    b.x,
                    edge.category_rank,
                    edge.rel_id.clone(),
                ));
                side_ports.entry((edge.b_idx, side_key)).or_default().push((
                    e_idx,
                    false,
                    a.y,
                    a.x,
                    edge.category_rank,
                    edge.rel_id.clone(),
                ));
            }
            EdgeGeomKind::CrossColumn => {
                let (a_side, b_side) = if a.x < b.x {
                    edge.ax = a.x + a.width;
                    edge.bx = b.x;
                    (PortSide::Right, PortSide::Left)
                } else {
                    edge.ax = a.x;
                    edge.bx = b.x + b.width;
                    (PortSide::Left, PortSide::Right)
                };
                let a_key = if a_side == PortSide::Right { 1 } else { 0 };
                let b_key = if b_side == PortSide::Right { 1 } else { 0 };
                side_ports.entry((edge.a_idx, a_key)).or_default().push((
                    e_idx,
                    true,
                    b.y,
                    b.x,
                    edge.category_rank,
                    edge.rel_id.clone(),
                ));
                side_ports.entry((edge.b_idx, b_key)).or_default().push((
                    e_idx,
                    false,
                    a.y,
                    a.x,
                    edge.category_rank,
                    edge.rel_id.clone(),
                ));
            }
        }
    }

    for ((node_idx, _side), mut list) in side_ports {
        list.sort_by(|l, r| {
            l.2.total_cmp(&r.2)
                .then_with(|| l.3.total_cmp(&r.3))
                .then_with(|| l.4.cmp(&r.4))
                .then_with(|| l.5.cmp(&r.5))
        });
        let node = &nodes[node_idx];
        let count = list.len();
        let pad = (size * 1.1).min(node.height * 0.22);
        let span = (node.height - 2.0 * pad).max(4.0);
        for (slot, (e_idx, is_start, _, _, _, _)) in list.into_iter().enumerate() {
            let py = if count == 1 {
                node.y + (size * 1.4).min(node.height * 0.5)
            } else {
                node.y + pad + (slot as f32 + 0.5) / (count as f32) * span
            };
            let edge = &mut edges[e_idx];
            if edge.kind == EdgeGeomKind::SelfLoop {
                edge.ay = py;
                edge.by = py;
            } else if is_start {
                edge.ay = py;
            } else {
                edge.by = py;
            }
        }
    }

    // 2. Assign discrete horizontal channels (spacing >= 3 pt) for cross-column edges.
    let mut cross_buckets: BTreeMap<(usize, i32), Vec<EdgeSpan>> = BTreeMap::new();
    let mut same_col_buckets: BTreeMap<(usize, i32, u8), Vec<EdgeSpan>> = BTreeMap::new();

    for (e_idx, edge) in edges.iter_mut().enumerate() {
        let a = &nodes[edge.a_idx];
        let b = &nodes[edge.b_idx];
        let y_min = edge.ay.min(edge.by) - 2.0;
        let y_max = edge.ay.max(edge.by) + 2.0;
        match edge.kind {
            EdgeGeomKind::CrossColumn => {
                let left_edge = a.x.min(b.x) + width;
                cross_buckets
                    .entry((edge.band, left_edge.round() as i32))
                    .or_default()
                    .push((y_min, y_max, e_idx));
            }
            EdgeGeomKind::SameColumn => {
                let side_key = if edge.bulge_side == PortSide::Right {
                    1
                } else {
                    0
                };
                same_col_buckets
                    .entry((edge.band, a.x.round() as i32, side_key))
                    .or_default()
                    .push((y_min, y_max, e_idx));
            }
            EdgeGeomKind::SelfLoop => {
                let (_, bulge_cap) = choose_bulge_side(a);
                let loop_w = (14.0 + edge.loop_idx as f32 * 6.0).min(bulge_cap);
                edge.bulge = loop_w;
            }
        }
    }

    for ((_band, left_key), spans) in cross_buckets {
        let left_edge = left_key as f32;
        let (lanes, num_lanes) = interval_color(&spans);
        let center = left_edge + gap * 0.5;
        let usable = (gap - 10.0).max(6.0);
        let step = if num_lanes <= 1 {
            0.0
        } else {
            (usable / (num_lanes - 1) as f32).clamp(3.0, 6.0)
        };
        for (_, _, e_idx) in spans {
            let lane = lanes[&e_idx];
            let offset = (lane as f32 - (num_lanes.saturating_sub(1) as f32) * 0.5) * step;
            edges[e_idx].mid_x = (center + offset).clamp(left_edge + 4.0, left_edge + gap - 4.0);
        }
    }

    for ((_band, _col_key, _side_key), spans) in same_col_buckets {
        let (lanes, _) = interval_color(&spans);
        for (_, _, e_idx) in spans {
            let lane = lanes[&e_idx];
            let (_, bulge_cap) = choose_bulge_side(&nodes[edges[e_idx].a_idx]);
            edges[e_idx].bulge = (12.0 + lane as f32 * 5.5).min(bulge_cap);
        }
    }

    let card_only: Vec<String> = unplotted_candidates
        .into_iter()
        .filter(|lbl| !plotted_labels.contains(lbl))
        .collect();
    let legend_vec: Vec<LegendEntry> = plotted_legend.into_iter().collect();
    (edges, legend_vec, card_only)
}

fn measure_legend_rows(
    book: &Layout<'_>,
    entries: &[LegendEntry],
    max_width: f32,
) -> Vec<LegendRow> {
    let sample_len = 26.0;
    let text_gap = 4.0;
    let item_gap = 14.0;
    let mut rows: Vec<LegendRow> = Vec::new();
    let mut current_row: LegendRow = Vec::new();
    let mut cx = 0.0_f32;
    for (idx, item) in entries.iter().enumerate() {
        let item_w = sample_len + text_gap + book.font.width(&item.label, 10.0);
        if !current_row.is_empty() && cx + item_w > max_width {
            rows.push(std::mem::take(&mut current_row));
            cx = 0.0;
        }
        current_row.push((idx, cx, item_w));
        cx += item_w + item_gap;
    }
    if !current_row.is_empty() {
        rows.push(current_row);
    }
    rows
}

fn legend_block_height(
    book: &Layout<'_>,
    entries: &[LegendEntry],
    card_only: &[String],
    max_width: f32,
) -> LegendBlockLayout {
    let rows = measure_legend_rows(book, entries, max_width);
    let note_lines = if !card_only.is_empty() {
        book.font.lines(
            &format!("仅列于人物卡片：{}", card_only.join("、")),
            10.0,
            max_width,
            false,
        )
    } else if entries.is_empty() {
        book.font
            .lines("本图无连线，关系详情见人物框。", 10.0, max_width, false)
    } else {
        Vec::new()
    };
    let h = (rows.len() as f32 * 17.0) + (note_lines.len() as f32 * 15.0) + 18.0;
    (h, rows, note_lines)
}

fn render_legend_block(
    book: &mut Layout<'_>,
    entries: &[LegendEntry],
    rows: &[Vec<(usize, f32, f32)>],
    note_lines: &[String],
    origin_x: f32,
    origin_y: f32,
) {
    let sample_len = 26.0;
    let text_gap = 4.0;
    let mut cur_y = origin_y + 12.0;
    for row in rows {
        for &(idx, offset_x, _) in row {
            let item = &entries[idx];
            let ix = origin_x + offset_x;
            let ly = cur_y - 3.5;
            let stroke_w = if item.is_association { 0.65 } else { 0.75 };
            let end_x = ix + sample_len - if item.directed_arrow { 4.5 } else { 0.0 };
            if item.double_line {
                for dy in [-1.2_f32, 1.2] {
                    book.op(Draw::Line {
                        x: ix,
                        y: ly + dy,
                        to_x: end_x,
                        to_y: ly + dy,
                        dash: item.dash,
                        width: stroke_w,
                        color: item.color,
                    });
                }
            } else {
                book.op(Draw::Line {
                    x: ix,
                    y: ly,
                    to_x: end_x,
                    to_y: ly,
                    dash: item.dash,
                    width: stroke_w,
                    color: item.color,
                });
            }
            if item.directed_arrow {
                book.op(Draw::ArrowHead {
                    tip_x: ix + sample_len,
                    tip_y: ly,
                    dir_x: 1.0,
                    dir_y: 0.0,
                    length: ARROW_LENGTH,
                    width: ARROW_WIDTH,
                    color: item.color,
                });
            }
            book.text_at(&item.label, ix + sample_len + text_gap, cur_y, 10.0, None);
        }
        cur_y += 17.0;
    }
    for line in note_lines {
        book.text_at(line, origin_x, cur_y, 10.0, None);
        cur_y += 15.0;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_edge_ops(
    book: &mut Layout<'_>,
    edge: &PlottedEdge,
    ox: f32,
    oy: f32,
    left: f32,
    upper: f32,
    node_height: f32,
) -> Option<(f32, f32, f32)> {
    let tx = |vx: f32| ox + vx - left;
    let ty = |vy: f32| oy + vy - upper;

    match edge.kind {
        EdgeGeomKind::SelfLoop => {
            let sign = if edge.bulge_side == PortSide::Right {
                1.0_f32
            } else {
                -1.0_f32
            };
            let loop_w = edge.bulge;
            let half_h = 5.0_f32.min(node_height * 0.25);
            let y1 = edge.ay - half_h;
            let y2 = edge.ay + half_h;
            let end_x = edge.ax + if edge.directed_arrow { 4.5 * sign } else { 0.0 };
            book.op(Draw::Curve {
                x: tx(edge.ax),
                y: ty(y1),
                c1_x: tx(edge.ax + loop_w * sign),
                c1_y: ty(y1 - 6.0),
                c2_x: tx(edge.ax + loop_w * sign),
                c2_y: ty(y2 + 6.0),
                to_x: tx(end_x),
                to_y: ty(y2),
                dash: edge.dash,
                width: edge.line_width,
                color: edge.color,
            });
            if edge.directed_arrow {
                book.op(Draw::ArrowHead {
                    tip_x: tx(edge.ax),
                    tip_y: ty(y2),
                    dir_x: -sign,
                    dir_y: 0.0,
                    length: ARROW_LENGTH,
                    width: ARROW_WIDTH,
                    color: edge.color,
                });
            }
            None
        }
        EdgeGeomKind::SameColumn => {
            let sign = if edge.bulge_side == PortSide::Right {
                1.0_f32
            } else {
                -1.0_f32
            };
            let end_x = edge.bx + if edge.directed_arrow { 4.5 * sign } else { 0.0 };
            let offsets: &[f32] = if edge.double_line {
                &[-1.2, 1.2]
            } else {
                &[0.0]
            };
            for &delta in offsets {
                book.op(Draw::Curve {
                    x: tx(edge.ax),
                    y: ty(edge.ay + delta),
                    c1_x: tx(edge.ax + (edge.bulge + delta) * sign),
                    c1_y: ty(edge.ay + delta),
                    c2_x: tx(end_x + (edge.bulge + delta) * sign),
                    c2_y: ty(edge.by + delta),
                    to_x: tx(end_x),
                    to_y: ty(edge.by + delta),
                    dash: edge.dash,
                    width: edge.line_width,
                    color: edge.color,
                });
            }
            if edge.directed_arrow {
                book.op(Draw::ArrowHead {
                    tip_x: tx(edge.bx),
                    tip_y: ty(edge.by),
                    dir_x: -sign,
                    dir_y: 0.0,
                    length: ARROW_LENGTH,
                    width: ARROW_WIDTH,
                    color: edge.color,
                });
            }
            let dy = (edge.by - edge.ay).abs();
            // Label candidate at curve apex (t=0.5 of cubic Bezier with horizontal tangents):
            // x(0.5) = ax + 0.75 * bulge * sign, y(0.5) = (ay + by) * 0.5
            Some((
                edge.ax + 0.75 * edge.bulge * sign,
                (edge.ay + edge.by) * 0.5,
                dy,
            ))
        }
        EdgeGeomKind::CrossColumn => {
            let dir_x = if edge.bx >= edge.ax {
                1.0_f32
            } else {
                -1.0_f32
            };
            let end_x = edge.bx
                - if edge.directed_arrow {
                    4.5 * dir_x
                } else {
                    0.0
                };
            let offsets: &[f32] = if edge.double_line {
                &[-1.2, 1.2]
            } else {
                &[0.0]
            };
            for &delta in offsets {
                let mx = edge.mid_x + delta * 0.8;
                for (sx, sy, ex, ey) in [
                    (edge.ax, edge.ay + delta, mx, edge.ay + delta),
                    (mx, edge.ay + delta, mx, edge.by + delta),
                    (mx, edge.by + delta, end_x, edge.by + delta),
                ] {
                    book.op(Draw::Line {
                        x: tx(sx),
                        y: ty(sy),
                        to_x: tx(ex),
                        to_y: ty(ey),
                        dash: edge.dash,
                        width: edge.line_width,
                        color: edge.color,
                    });
                }
            }
            if edge.directed_arrow {
                book.op(Draw::ArrowHead {
                    tip_x: tx(edge.bx),
                    tip_y: ty(edge.by),
                    dir_x,
                    dir_y: 0.0,
                    length: ARROW_LENGTH,
                    width: ARROW_WIDTH,
                    color: edge.color,
                });
            }
            // Choose best straight segment anchor for edge label:
            let full_dx = (edge.bx - edge.ax).abs();
            let dy = (edge.by - edge.ay).abs();
            let leg1 = (edge.mid_x - edge.ax).abs();
            let leg2 = (edge.bx - edge.mid_x).abs();
            if dy < 1.5 {
                Some(((edge.ax + edge.bx) * 0.5, edge.ay, full_dx))
            } else if leg1 >= leg2 && leg1 >= dy {
                Some(((edge.ax + edge.mid_x) * 0.5, edge.ay, leg1))
            } else if leg2 >= dy {
                Some(((edge.mid_x + edge.bx) * 0.5, edge.by, leg2))
            } else {
                Some((edge.mid_x, (edge.ay + edge.by) * 0.5, full_dx.max(dy)))
            }
        }
    }
}

pub fn draw(
    book: &mut Layout<'_>,
    selection: &Selection,
    job: &Job,
    standalone: bool,
) -> CoreResult<()> {
    let size = book.plan.chart.font_size;
    let tiled = !standalone || book.plan.chart.tiled;
    let assoc_display = book.plan.effective_association_display();
    let (_, _, content_width, content_height) = book.bounds();
    let overlap = if tiled {
        book.plan.chart.overlap_mm * MM
    } else {
        0.0
    };
    let view_height_tiled = content_height - 30.0;
    let step_y_tiled = view_height_tiled - overlap;
    let width = if tiled {
        (size * 13.0).min(content_width)
    } else {
        size * 13.0
    };
    let max_lines = if tiled {
        ((step_y_tiled - overlap - 18.0) / (size * 1.5)).floor() as usize
    } else {
        usize::MAX
    };
    if max_lines < 4 {
        return Err(invalid(
            "纸张版心无法容纳当前挂图字号，请增大纸张或减小字号",
        ));
    }
    let gap = size * 4.0;
    let entries: BTreeMap<_, _> = selection
        .entries
        .iter()
        .map(|e| (e.id.as_str(), e))
        .collect();
    let mut incoming: BTreeMap<&str, Vec<&serde_json::Value>> = BTreeMap::new();
    for relationship in &selection.relationships {
        let a = string(relationship, "fromPersonId");
        let b = string(relationship, "toPersonId");
        incoming.entry(a).or_default().push(relationship);
        if a != b {
            incoming.entry(b).or_default().push(relationship);
        }
    }

    job.checkpoint("排版关系图", 0, selection.entries.len())?;
    let (nodes, labels) = match book.plan.chart.layout {
        ChartLayout::Generations => layout_generations(
            book,
            selection,
            &entries,
            &incoming,
            assoc_display,
            size,
            width,
            gap,
            max_lines,
            tiled,
            content_width,
            step_y_tiled,
            overlap,
        ),
        ChartLayout::Network => layout_network(
            book,
            selection,
            &entries,
            &incoming,
            assoc_display,
            size,
            width,
            gap,
            max_lines,
            tiled,
            content_width,
            step_y_tiled,
            overlap,
        ),
    };

    let node_max_x = nodes.iter().map(|n| n.x + n.width).fold(1.0, f32::max);
    let total_height = nodes.iter().map(|n| n.y + n.height).fold(1.0, f32::max);
    let init_view_width = if tiled { content_width } else { node_max_x };
    let view_height = if tiled {
        view_height_tiled
    } else {
        total_height
    };
    let init_step_x = init_view_width - overlap;
    let step_y = view_height - overlap;
    let columns = if tiled {
        ((node_max_x - overlap) / init_step_x).ceil().max(1.0) as usize
    } else {
        1
    };
    let rows = if tiled {
        ((total_height - overlap) / step_y).ceil().max(1.0) as usize
    } else {
        1
    };
    let count = columns
        .checked_mul(rows)
        .ok_or_else(|| invalid("挂图页数过多"))?;
    if count > 20_000 {
        return Err(invalid("挂图超过 20000 幅，请减少范围或增大纸张"));
    }

    let (plotted_edges, legend_entries, card_only_labels) = plan_edges(
        book,
        selection,
        &nodes,
        assoc_display,
        size,
        width,
        gap,
        tiled,
        init_step_x,
        step_y,
        columns,
        init_view_width,
        view_height,
    );

    // For untiled single-sheet charts, expand total_width to include rightmost-column curve / loop overhang.
    let edge_max_x = plotted_edges
        .iter()
        .map(|e| match e.kind {
            EdgeGeomKind::SelfLoop | EdgeGeomKind::SameColumn
                if e.bulge_side == PortSide::Right =>
            {
                e.ax + e.bulge + if e.double_line { 1.5 } else { 0.0 }
            }
            _ => e.ax.max(e.bx).max(e.mid_x),
        })
        .fold(0.0_f32, f32::max);
    let total_width = if tiled {
        node_max_x
    } else {
        node_max_x.max(edge_max_x + 6.0)
    };
    let view_width = if tiled { content_width } else { total_width };
    let step_x = view_width - overlap;

    let legend_max_w = if tiled { content_width } else { total_width };
    let (legend_h, legend_rows, legend_notes) =
        legend_block_height(book, &legend_entries, &card_only_labels, legend_max_w);
    let single_height = total_height + 150.0 + legend_h;
    if !tiled && (total_width + 100.0 > 14_400.0 || single_height > 14_400.0) {
        return Err(invalid(
            "单页挂图超过 5.08 米的安全纸张尺寸，请选择普通纸张分幅；字号不会自动缩小",
        ));
    }

    if tiled {
        let is_network = book.plan.chart.layout == ChartLayout::Network;
        let assoc_count = selection
            .relationships
            .iter()
            .filter(|r| string(r, "category") == "association")
            .count();
        let kin_count = selection.relationships.len() - assoc_count;

        book.paragraph(&book.plan.title.clone(), 18.0, None);
        book.paragraph(
            if is_network {
                "关系网络挂图 · 分幅总览"
            } else {
                "世系图 · 分幅总览"
            },
            14.0,
            None,
        );
        if is_network || assoc_count > 0 {
            book.paragraph(
                &format!(
                    "{} 人 · 世系关系 {} 条 · 关联关系 {} 条 · {rows} 行 × {columns} 列",
                    selection.entries.len(),
                    kin_count,
                    assoc_count
                ),
                11.0,
                None,
            );
        } else {
            book.paragraph(
                &format!(
                    "{} 人 · {} 条关系 · {rows} 行 × {columns} 列",
                    selection.entries.len(),
                    selection.relationships.len()
                ),
                11.0,
                None,
            );
        }
        book.paragraph(
            &format!("按行从左到右拼接；重叠区 {:.0} mm。", overlap / MM),
            10.0,
            None,
        );
        book.paragraph(
            "人物框完整保留；跨幅关系按人物编号与页码续接。世代未定不按伴侣或关联推定。打印选择实际大小（100%），双面打印请关闭自动缩放。",
            10.0,
            None,
        );
        let group = (rows as f32 / 20.0).ceil().max(1.0) as usize;
        for row in (0..rows).step_by(group) {
            let end = (row + group).min(rows);
            let first = format!("tile:{}", row * columns);
            let last = format!("tile:{}", end * columns - 1);
            book.paragraph(
                &format!(
                    "行 {}-{}，列 1-{columns}，{} 至 {}",
                    row + 1,
                    end,
                    book.reference(&first),
                    book.reference(&last)
                ),
                10.0,
                Some(first),
            );
        }
        let (lx, ly, lw) = book.reserve_horizontal_block(legend_h);
        let (_, tiled_rows, tiled_notes) =
            legend_block_height(book, &legend_entries, &card_only_labels, lw);
        render_legend_block(book, &legend_entries, &tiled_rows, &tiled_notes, lx, ly);
    } else {
        book.pages.pop();
    }

    let start_page = book.pages.len() + 1;
    let tile_for = |node: &Node| -> usize {
        (node.y / step_y).floor() as usize * columns + (node.x / step_x).floor() as usize
    };
    for node in &nodes {
        let page = start_page + tile_for(node);
        book.anchors
            .entry(format!("chart:{}", node.id))
            .or_insert(page);
        book.anchors.entry(node.id.clone()).or_insert(page);
    }

    // Spatial bucketing by tile makes 10k-node tiled rendering O(N + E + tiles) instead of O(tiles * (N + E)).
    let mut nodes_by_tile: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut labels_by_tile: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut edges_by_tile: Vec<Vec<usize>> = vec![Vec::new(); count];

    for (ni, node) in nodes.iter().enumerate() {
        let r0 = ((node.y - overlap).max(0.0) / step_y).floor() as usize;
        let r1 = ((node.y + node.height).max(0.0) / step_y)
            .floor()
            .min((rows - 1) as f32) as usize;
        let c0 = ((node.x - overlap).max(0.0) / step_x).floor() as usize;
        let c1 = ((node.x + node.width).max(0.0) / step_x)
            .floor()
            .min((columns - 1) as f32) as usize;
        for r in r0.min(rows - 1)..=r1 {
            for c in c0.min(columns - 1)..=c1 {
                nodes_by_tile[r * columns + c].push(ni);
            }
        }
    }
    for (li, (_, ly)) in labels.iter().enumerate() {
        let r0 = ((*ly - overlap).max(0.0) / step_y).floor() as usize;
        let r1 = ((*ly + size * 2.0).max(0.0) / step_y)
            .floor()
            .min((rows - 1) as f32) as usize;
        for r in r0.min(rows - 1)..=r1 {
            for c in 0..columns {
                labels_by_tile[r * columns + c].push(li);
            }
        }
    }
    for (ei, edge) in plotted_edges.iter().enumerate() {
        let (min_x, max_x) = match edge.kind {
            EdgeGeomKind::SelfLoop | EdgeGeomKind::SameColumn => {
                if edge.bulge_side == PortSide::Right {
                    (edge.ax, edge.ax + edge.bulge + 2.0)
                } else {
                    (edge.ax - edge.bulge - 2.0, edge.ax)
                }
            }
            EdgeGeomKind::CrossColumn => (
                edge.ax.min(edge.bx).min(edge.mid_x),
                edge.ax.max(edge.bx).max(edge.mid_x),
            ),
        };
        let min_y = edge.ay.min(edge.by) - 10.0;
        let max_y = edge.ay.max(edge.by) + 10.0;
        let r0 = ((min_y - overlap).max(0.0) / step_y).floor() as usize;
        let r1 = (max_y.max(0.0) / step_y).floor().min((rows - 1) as f32) as usize;
        let c0 = ((min_x - overlap).max(0.0) / step_x).floor() as usize;
        let c1 = (max_x.max(0.0) / step_x).floor().min((columns - 1) as f32) as usize;
        for r in r0.min(rows - 1)..=r1 {
            for c in c0.min(columns - 1)..=c1 {
                edges_by_tile[r * columns + c].push(ei);
            }
        }
    }

    let edge_label_size = (size * 0.78).max(7.5);
    let show_edge_labels = book.plan.chart.show_edge_labels;

    for row in 0..rows {
        for column in 0..columns {
            let index = row * columns + column;
            book.anchors
                .insert(format!("tile:{index}"), start_page + index);
            job.checkpoint("绘制世系图", index, count)?;
            if tiled {
                book.new_page();
            } else {
                book.pages.push(Sheet {
                    width: total_width + 100.0,
                    height: single_height,
                    heading: book.plan.title.clone(),
                    ops: Vec::new(),
                    traditional: false,
                });
            }
            let (x, y, _, _) = if tiled {
                book.bounds()
            } else {
                (50.0, 60.0, total_width, total_height)
            };
            let left = column as f32 * step_x;
            let upper = row as f32 * step_y;
            let tile_nodes = &nodes_by_tile[index];
            let continued = tile_nodes
                .iter()
                .map(|&ni| &nodes[ni])
                .filter(|node| {
                    node.y < upper
                        && node.y + node.height > upper
                        && node.x < left + view_width
                        && node.x + node.width > left
                })
                .map(|node| format!("【{}】", node.number))
                .collect::<Vec<_>>()
                .join("");
            book.text_at(
                format!(
                    "拼接 {}/{} · 行 {} 列 {}{}",
                    index + 1,
                    count,
                    row + 1,
                    column + 1,
                    if continued.is_empty() {
                        String::new()
                    } else {
                        format!(" · 续{continued}")
                    }
                ),
                x,
                y + 12.0,
                10.0,
                None,
            );
            let top = y + 30.0;
            book.op(Draw::ClipStart {
                x,
                y: top,
                width: view_width,
                height: view_height,
            });

            let mut visible_node_boxes: Vec<Box2d> = Vec::new();
            for &ni in tile_nodes {
                let node = &nodes[ni];
                if node.x > left + view_width
                    || node.x + node.width < left
                    || node.y > upper + view_height
                    || node.y + node.height < upper
                {
                    continue;
                }
                visible_node_boxes.push(Box2d {
                    x: node.x,
                    y: node.y,
                    w: node.width,
                    h: node.height,
                });
            }

            let mut pending_labels: Vec<(String, f32, f32, f32)> = Vec::new();
            for &ei in &edges_by_tile[index] {
                let edge = &plotted_edges[ei];
                let a = &nodes[edge.a_idx];
                if let Some((lx, ly, span)) =
                    draw_edge_ops(book, edge, x, top, left, upper, a.height)
                {
                    if show_edge_labels {
                        if let Some(ref text) = edge.edge_label {
                            pending_labels.push((text.clone(), lx, ly, span));
                        }
                    }
                }
            }

            for &li in &labels_by_tile[index] {
                let (label, ly) = &labels[li];
                if *ly >= upper && *ly < upper + view_height {
                    book.text_at(label, x - left, top + ly - upper + size, size, None);
                }
            }

            for &ni in tile_nodes {
                let node = &nodes[ni];
                if node.x > left + view_width
                    || node.x + node.width < left
                    || node.y > upper + view_height
                    || node.y + node.height < upper
                {
                    continue;
                }
                let nx = x + node.x - left;
                let ny = top + node.y - upper;
                book.op(Draw::Rect {
                    x: nx,
                    y: ny,
                    width: node.width,
                    height: node.height,
                });
                for (i, (line, target)) in node.lines.iter().enumerate() {
                    book.text_at(
                        line,
                        nx + 8.0,
                        ny + size * 1.35 + i as f32 * size * 1.5,
                        size,
                        target.clone(),
                    );
                }
            }

            // Draw collision-free white-backed edge labels above edges without colliding with cards or other labels.
            let mut placed_labels: Vec<Box2d> = Vec::new();
            for (text, cx, cy, seg_len) in pending_labels {
                let tw = book.font.width(&text, edge_label_size);
                let th = edge_label_size * 1.2;
                if seg_len < tw + 8.0 {
                    continue;
                }
                let bx = cx - tw * 0.5 - 2.0;
                let by = cy - th * 0.5 - 1.0;
                let bw = tw + 4.0;
                let bh = th + 2.0;
                if bx < left + 1.0
                    || by < upper + 1.0
                    || bx + bw > left + view_width - 1.0
                    || by + bh > upper + view_height - 1.0
                {
                    continue;
                }
                let cand = Box2d {
                    x: bx,
                    y: by,
                    w: bw,
                    h: bh,
                };
                if visible_node_boxes
                    .iter()
                    .any(|nb| nb.intersects(&cand, 1.5))
                    || placed_labels.iter().any(|pb| pb.intersects(&cand, 1.5))
                {
                    continue;
                }
                placed_labels.push(cand);
                book.op(Draw::FillRect {
                    x: x + bx - left,
                    y: top + by - upper,
                    width: bw,
                    height: bh,
                    color: Rgb::WHITE,
                });
                book.text_at(
                    text,
                    x + bx + 2.0 - left,
                    top + by + edge_label_size + 0.5 - upper,
                    edge_label_size,
                    None,
                );
            }

            book.op(Draw::ClipEnd);
            if !tiled {
                render_legend_block(
                    book,
                    &legend_entries,
                    &legend_rows,
                    &legend_notes,
                    x,
                    top + total_height + 12.0,
                );
            }
        }
    }
    Ok(())
}
