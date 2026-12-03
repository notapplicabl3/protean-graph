//! The Graph (`GraphView.swift`, `Ring.swift`, flat since 2026-11-08): in the whole pane under a
//! row with Session as the way back. The shown nodes (`graph::shown_nodes`: the registry's when
//! the snapshot lists them, else `GraphNode::ALL`) as flat circles with centred labels and a
//! status outline (`NodeStatus`), lines from the hub to each node that the thinker fires (the
//! built-in list: its worker and its reader), and the lit node with a stronger outline: the
//! connectors node while an order is open and its beat runs, else the node of the newest event.
//! Absolute positions inside a sized box, scaled to the pane. No motion.

use super::session_page::Page;
use super::{BACK, events, tint_color};
use crate::state::State;
use crate::theme;
use console::Event;
use console::EventItem;
use console::models::HistorySource;
use console::record::graph::{
    GraphNode, NodeStatus, NodeTint, ShownNode, connectors_lit, order_caption, shown_nodes,
};
use rune::{Color, Cx, El, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

/// The ring's box before it is scaled (`RingGeometry.size`): 640 stretched 1.7 wide, 640 tall.
const STRETCH: f32 = 1.7;
const BOX: (f32, f32) = (640.0 * STRETCH, 640.0);
const ORBIT: f32 = 236.0;
const MOON_RHO: f32 = 74.0;

/// Bearing in degrees (0 is +x, 90 is down) and distance from the centre (`RingGeometry.polar`).
fn polar(node: GraphNode) -> (f32, f32) {
    match node {
        GraphNode::Cortex => (-90.0, 0.0),
        GraphNode::Worker => (-135.0, MOON_RHO),
        GraphNode::Reader => (45.0, MOON_RHO),
        GraphNode::Budget => (-90.0, ORBIT),
        GraphNode::Gate => (0.0, ORBIT),
        GraphNode::Grader => (90.0, ORBIT),
        GraphNode::Runtime => (180.0, ORBIT),
        GraphNode::Questions => {
            let (dx, dy) = ((64.0 * STRETCH - BOX.0 / 2.0) / STRETCH, 64.0 - BOX.1 / 2.0);
            (dy.atan2(dx).to_degrees(), dx.hypot(dy))
        }
        // The registry's nodes take the places of the built-in nodes it does not list.
        GraphNode::Connectors => (45.0, MOON_RHO),
        GraphNode::Describer => (-90.0, ORBIT),
    }
}

/// A moon beside the hub: drawn small, kept clear of the hub.
fn moon(node: GraphNode) -> bool {
    matches!(
        node,
        GraphNode::Worker | GraphNode::Reader | GraphNode::Connectors
    )
}

/// The node's centre in the unscaled box.
fn point(node: GraphNode) -> (f32, f32) {
    let (degrees, rho) = polar(node);
    let a = degrees.to_radians();
    (
        BOX.0 / 2.0 + rho * STRETCH * a.cos(),
        BOX.1 / 2.0 + rho * a.sin(),
    )
}

/// The node's radius, scaled, with a floor so its label fits inside it.
fn radius(node: GraphNode, scale: f32) -> f32 {
    let (r, floor) = match node {
        // Its name is longer than a seat's: the floor keeps it inside the circle.
        GraphNode::Connectors => (24.0, 40.0),
        _ if moon(node) => (22.0, 25.0),
        GraphNode::Questions => (24.0, 33.0),
        _ => (54.0, 30.0),
    };
    (r * scale).max(floor)
}

/// The node's centre in the scaled box. A seat beside the cortex keeps clear of it when the
/// floors make the nodes larger than the scale does.
fn centre(node: GraphNode, scale: f32) -> (f32, f32) {
    let (x, y) = point(node);
    if !moon(node) {
        return (x * scale, y * scale);
    }
    let (hx, hy) = point(GraphNode::Cortex);
    let (dx, dy) = ((x - hx) * scale, (y - hy) * scale);
    let length = dx.hypot(dy).max(1.0);
    let least = radius(GraphNode::Cortex, scale) + radius(node, scale) + 10.0;
    let reach = length.max(least) / length;
    (hx * scale + dx * reach, hy * scale + dy * reach)
}

/// The newest event on the page that lights a shown node: the stream's since attach on the live
/// page, the log page's for a record.
pub fn newest_lit(s: &State, p: &Page, shown: &[ShownNode]) -> Option<(GraphNode, Event)> {
    if p.live {
        return s.session.events().iter().rev().find_map(|item| match item {
            EventItem::Event(e) => GraphNode::lit_among(e, shown).map(|n| (n, e.clone())),
            _ => None,
        });
    }
    let Some(Ok(page)) = s.lobby.history_page(&p.task, HistorySource::Log) else {
        return None;
    };
    page.lines.iter().rev().find_map(|entry| {
        let line = entry.line.clone()?;
        let event: Event = serde_json::from_value(serde_json::Value::Object(line)).ok()?;
        GraphNode::lit_among(&event, shown).map(|n| (n, event))
    })
}

fn outline(k: &Kit, tint: NodeTint) -> Color {
    let t = theme::tokens(k.dark);
    match tint {
        NodeTint::Idle => k.c.text_faint,
        NodeTint::Good => t.good,
        NodeTint::Warning => t.warning,
        NodeTint::Critical => t.critical,
        NodeTint::Status(tint) => tint_color(k, tint),
    }
}

pub fn pane(s: &State, p: &Page, cx: &mut Cx<State>, k: &Kit) -> El {
    let (aw, ah) = cx
        .layout_with("graph-area", |r| (r[2], r[3]))
        .unwrap_or((crate::SIZE.0 - theme::SIDEBAR_WIDTH, crate::SIZE.1 - 140.0));
    let pad = theme::S3 * 2.0;
    let scale = ((aw - pad) / BOX.0).min((ah - pad) / BOX.1).max(0.1);
    let (w, h) = (BOX.0 * scale, BOX.1 * scale);
    let shown = shown_nodes(Some(p.snapshot));
    let order = connectors_lit(p.snapshot) && shown.iter().any(|n| n.node == GraphNode::Connectors);
    let newest = newest_lit(s, p, &shown);
    let lit = if order {
        Some(GraphNode::Connectors)
    } else {
        newest.as_ref().map(|(n, _)| *n)
    };
    let t = theme::tokens(k.dark);
    let mut ring = el().key("graph-ring").w(w).h(h);
    // The lines first, so the nodes draw over their ends.
    let (ax, ay) = centre(GraphNode::Cortex, scale);
    for node in shown.iter().filter(|n| n.from_hub) {
        let (bx, by) = centre(node.node, scale);
        let length = (bx - ax).hypot(by - ay);
        let angle = (by - ay).atan2(bx - ax);
        ring = ring.child(
            el().key(format!("edge-{}", node.name))
                .w(length)
                .h(1.5)
                .fill(k.c.text_faint)
                .absolute((ax + bx) / 2.0 - length / 2.0, (ay + by) / 2.0 - 0.75)
                .rotate(angle)
                .a11y_hidden(),
        );
    }
    for shown_node in &shown {
        let node = shown_node.node;
        let name = shown_node.name.clone();
        let status = NodeStatus::of(node, Some(p.snapshot), &p.status);
        let r = radius(node, scale);
        let (x, y) = centre(node, scale);
        let is_lit = lit == Some(node);
        let ink = outline(k, status.tint);
        let (width, ink) = if is_lit {
            let strong = if status.idle { t.ink } else { ink };
            (3.0, strong)
        } else {
            (1.5, ink)
        };
        let small = moon(node) || node == GraphNode::Questions;
        let mut label = col().center().gap(1.0).child(
            text(name.clone())
                .key("node-name")
                .font(theme::mono_small())
                .color(k.c.text_base),
        );
        let glyph = text(status.glyph)
            .key("node-glyph")
            .font(k.ty.small)
            .color(k.c.text_muted)
            .a11y_hidden();
        label = if small {
            label.child(glyph)
        } else {
            label.child(
                row().max_w(r * 1.6).gap(3.0).center_y().child(glyph).child(
                    text(status.label.clone())
                        .key("node-status")
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .truncate()
                        .shrink()
                        .min_w(0.0),
                ),
            )
        };
        ring = ring.child(
            col()
                .key(format!("node-{name}"))
                .role("group")
                .label(format!("{name}: {}", status.label))
                .size(r * 2.0, r * 2.0)
                .radius(r)
                .fill(t.raised)
                .border(width, ink)
                .center()
                .absolute(x - r, y - r)
                .help(format!("{} {}", status.glyph, status.label))
                .child(label),
        );
    }
    let name_of = |node: GraphNode| {
        shown
            .iter()
            .find(|n| n.node == node)
            .map_or(node.name().to_string(), |n| n.name.clone())
    };
    let caption = match (&newest, order_caption(p.snapshot)) {
        (_, Some(words)) if order => words,
        (Some((node, event)), _) => format!(
            "{} · {} · {}",
            name_of(*node),
            event.event,
            events::line(&event.event, &event.fields)
        ),
        (None, _) if p.live => "No activity received since attach".to_string(),
        (None, _) => "No activity available".to_string(),
    };
    col()
        .key("graph")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(
            row()
                .key("graph-row")
                .w_full()
                .h(36.0)
                .px(theme::S2)
                .gap(theme::S2)
                .center_y()
                .child(
                    Button::new("Session")
                        .icon(&BACK)
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Regular)
                        .help("Back to the session")
                        .on_press(|s: &mut State| s.show_graph(false))
                        .build(k)
                        .key("graph-back"),
                )
                .child(
                    text("Graph")
                        .key("graph-title")
                        .role("heading")
                        .font(theme::section())
                        .color(k.c.text_base),
                ),
        )
        .child(super::seam(k))
        .child(
            col()
                .key("graph-area")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .center()
                .child(ring),
        )
        .child(
            row()
                .key("graph-now")
                .w_full()
                .px(theme::S3)
                .py(theme::INSET)
                .gap(theme::S2)
                .child(text("NOW").font(theme::micro()).color(k.c.text_faint))
                .child(
                    text(caption)
                        .key("graph-caption")
                        .font(theme::mono_small())
                        .color(k.c.text_base)
                        .truncate()
                        .shrink(),
                ),
        )
}
