//! Placing and picking cabinets, furniture and electrical points on the plan.
//!
//! Placing previews the very command that a click would run (`item.add` or `electrical.add`) on a
//! copy of the design, and draws what that copy holds: what you see under the pointer is exactly
//! what you get, and a place the engine would refuse shows the reason before you click.

use egui::{Key, Pos2, Rect, Stroke, Ui};
use pw_doc::{CabinetKind, DesignDocument, ElectricalKind, FurnitureKind, ItemKind, Side};
use pw_drawings::electrical_symbol_at;
use pw_engine::Session;
use pw_geom::{Vec2 as V2, point_in_polygon, round_mm};
use pw_topology::outline::WallFrame;
use pw_topology::placement::{free_runs, item_frame};
use serde_json::{Value, json};

use super::{Editor, Selection, Tool, chip};
use crate::canvas::{CanvasFrame, PlanView};
use crate::theme::TOKENS;

/// What the placing tools add next. The properties panel edits it while a placing tool is on.
#[derive(Clone, Debug)]
pub struct Catalog {
    pub cabinet: CabinetKind,
    pub width: i64,
    pub front_material: String,
    pub furniture: FurnitureKind,
    pub rotation: i64,
    pub electrical: ElectricalKind,
    pub circuit: String,
}

impl Default for Catalog {
    fn default() -> Self {
        Self {
            cabinet: CabinetKind::Base,
            width: 600,
            front_material: "white-melamine".into(),
            furniture: FurnitureKind::Sofa,
            rotation: 0,
            electrical: ElectricalKind::DoubleSocket,
            circuit: String::new(),
        }
    }
}

impl Catalog {
    /// `[` and `]` turn the next piece of furniture by 90°.
    pub fn turn_keys(&mut self, ui: &Ui) {
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::OpenBracket)) {
            self.rotation = (self.rotation + 270) % 360;
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::CloseBracket)) {
            self.rotation = (self.rotation + 90) % 360;
        }
    }
}

/// What a click would add: its footprint (or symbol centre) on the plan, and the refusal if any.
pub(super) struct PlaceGhost {
    outline: Vec<V2>,
    symbol: Option<(V2, f64)>,
    refused: Option<String>,
    label: String,
}

/// The electrical point whose symbol is under `p`.
pub(super) fn point_at(doc: &DesignDocument, p: V2, tol: f64) -> Option<String> {
    doc.electrical
        .values()
        .filter_map(|e| {
            let c = electrical_symbol_at(doc, e)?;
            let r = if e.kind.on_ceiling() { 150.0 } else { 100.0 };
            let d = (c - p).length();
            (d <= r + tol).then_some((d, e.id.clone()))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id)| id)
}

/// The item under `p`. Where several overlap (a wall unit over a base unit, a chair under a table),
/// clicking again moves on to the next one.
pub(super) fn item_at(doc: &DesignDocument, p: V2, current: &Selection) -> Option<String> {
    let mut hits: Vec<(i64, String)> = doc
        .items
        .values()
        .filter(|i| item_frame(doc, i).is_some_and(|f| point_in_polygon(p, &f.footprint())))
        .map(|i| (i.elevation(), i.id.clone()))
        .collect();
    hits.sort();
    let ids: Vec<String> = hits.into_iter().map(|(_, id)| id).collect();
    let next = match current {
        Selection::Item(cur) => ids.iter().position(|i| i == cur).map(|k| (k + 1) % ids.len()),
        _ => None,
    };
    ids.get(next.unwrap_or(0)).cloned()
}

/// The command a drag of an item would run: along its wall, or across the floor.
pub(super) fn drag_item(
    doc: &DesignDocument,
    id: &str,
    grab: V2,
    c: V2,
    snap: bool,
) -> (&'static str, Value) {
    let Some(it) = doc.items.get(id) else {
        return ("", Value::Null);
    };
    let step = if snap { 10.0 } else { 1.0 };
    match &it.mount {
        pw_doc::Mount::Wall {
            wall_id,
            offset,
            side,
            ..
        } => {
            let Some(f) = doc.walls.get(wall_id).and_then(|w| WallFrame::of(doc, w)) else {
                return ("", Value::Null);
            };
            let mut off = *offset as f64 + (c - grab).dot(f.u);
            if snap {
                off = snap_to_neighbours(doc, wall_id, *side, it, off, 60.0)
                    .unwrap_or((off / step).round() * step);
            }
            ("item.move", json!({ "item": id, "offset": round_mm(off) }))
        }
        pw_doc::Mount::Floor { x, y, .. } => {
            let d = c - grab;
            let nx = ((*x as f64 + d.x) / step).round() * step;
            let ny = ((*y as f64 + d.y) / step).round() * step;
            (
                "item.move",
                json!({ "item": id, "at": [round_mm(nx), round_mm(ny)] }),
            )
        }
    }
}

/// The command a drag of an electrical point would run.
pub(super) fn drag_point(doc: &DesignDocument, id: &str, c: V2, snap: bool) -> (&'static str, Value) {
    if !doc.electrical.contains_key(id) {
        return ("", Value::Null);
    }
    let step = if snap { 10.0 } else { 1.0 };
    let at = [
        round_mm((c.x / step).round() * step),
        round_mm((c.y / step).round() * step),
    ];
    ("electrical.update", json!({ "point": id, "at": at }))
}

/// An offset that puts the item's start or end against a free stretch's end (a wall, an opening,
/// a neighbouring unit), when one is within `reach` mm.
fn snap_to_neighbours(
    doc: &DesignDocument,
    wall: &str,
    side: Side,
    it: &pw_doc::Item,
    off: f64,
    reach: f64,
) -> Option<f64> {
    let w = it.width() as f64;
    let (z0, z1) = (it.elevation() as f64, (it.elevation() + it.height()) as f64);
    let runs = free_runs(doc, wall, side, it.depth() as f64, z0, z1, &[it.id.as_str()]);
    let mut best: Option<(f64, f64)> = None;
    for (a, b) in runs {
        for cand in [a.ceil(), b.floor() - w] {
            let d = (cand - off).abs();
            if d <= reach && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, cand));
            }
        }
    }
    best.map(|(_, v)| v)
}

pub(super) fn outline_item(
    painter: &egui::Painter,
    rect: Rect,
    view: &PlanView,
    doc: &DesignDocument,
    id: &str,
    stroke: Stroke,
) {
    if let Some(f) = doc.items.get(id).and_then(|i| item_frame(doc, i)) {
        let pts: Vec<Pos2> = f.footprint().iter().map(|p| view.to_screen(rect, *p)).collect();
        painter.add(egui::Shape::closed_line(pts, stroke));
    }
}

pub(super) fn outline_point(
    painter: &egui::Painter,
    rect: Rect,
    view: &PlanView,
    doc: &DesignDocument,
    id: &str,
    stroke: Stroke,
) {
    if let Some(e) = doc.electrical.get(id)
        && let Some(c) = electrical_symbol_at(doc, e)
    {
        let r = if e.kind.on_ceiling() { 150.0 } else { 100.0 };
        painter.circle_stroke(
            view.to_screen(rect, c),
            (r as f32 * view.scale()).max(6.0) + 3.0,
            stroke,
        );
    }
}

fn cabinet_kind_id(k: CabinetKind) -> &'static str {
    pw_engine::cabinet_kind_id(k)
}

impl Editor {
    /// The `item.add` or `electrical.add` a click at `c` would run.
    fn place_command(
        &self,
        doc: &DesignDocument,
        view: &PlanView,
        c: V2,
        free: bool,
    ) -> Option<(&'static str, Value)> {
        let step = if self.snap_on && !free { 10.0 } else { 1.0 };
        let snapped = |v: f64| round_mm((v / step).round() * step);
        match self.tool {
            Tool::Cabinet => {
                let (wid, pr) = pw_topology::nearest_wall(doc, c, 1500.0)?;
                let f = WallFrame::of(doc, doc.walls.get(&wid)?)?;
                let side = if (c - f.a).dot(f.n) >= 0.0 {
                    Side::Positive
                } else {
                    Side::Negative
                };
                let kind = self.catalog.cabinet;
                let width = if kind == CabinetKind::Filler {
                    self.catalog.width.min(300)
                } else {
                    self.catalog.width
                };
                let mut off = pr.t * f.len - width as f64 / 2.0;
                if self.snap_on && !free {
                    let mut probe = pw_doc::Item {
                        id: String::new(),
                        kind: ItemKind::Cabinet(pw_doc::Cabinet::standard(kind, width)),
                        mount: pw_doc::Mount::Wall {
                            wall_id: wid.clone(),
                            side,
                            offset: 0,
                            elevation: if kind == CabinetKind::Wall {
                                pw_engine::WALL_UNIT_ELEVATION
                            } else {
                                0
                            },
                        },
                    };
                    probe.id = "__probe".into();
                    let reach = view.px_to_mm(16.0).max(30.0);
                    off = snap_to_neighbours(doc, &wid, side, &probe, off, reach)
                        .unwrap_or((off / step).round() * step);
                }
                let side_word = if side == Side::Positive {
                    "positive"
                } else {
                    "negative"
                };
                Some((
                    "item.add",
                    json!({
                        "kind": cabinet_kind_id(kind),
                        "wall": wid,
                        "side": side_word,
                        "offset": round_mm(off),
                        "width": width,
                        "frontMaterial": self.catalog.front_material,
                    }),
                ))
            }
            Tool::Furniture => Some((
                "item.add",
                json!({
                    "kind": pw_engine::furniture_kind_id(self.catalog.furniture),
                    "at": [snapped(c.x), snapped(c.y)],
                    "rotation": self.catalog.rotation,
                }),
            )),
            Tool::Electrical => {
                let mut p = json!({
                    "kind": pw_engine::electrical_kind_id(self.catalog.electrical),
                    "at": [snapped(c.x), snapped(c.y)],
                });
                if !self.catalog.circuit.trim().is_empty() {
                    p["circuit"] = json!(self.catalog.circuit.trim());
                }
                Some(("electrical.add", p))
            }
            _ => None,
        }
    }

    pub(super) fn place_tool(
        &mut self,
        session: &mut Session,
        view: &PlanView,
        frame: &CanvasFrame,
        cursor: Option<V2>,
        free: bool,
    ) {
        let Some(c) = cursor else {
            self.place_ghost = None;
            return;
        };
        let Some((id, params)) = self.place_command(session.document(), view, c, free) else {
            self.place_ghost = Some(PlaceGhost {
                outline: Vec::new(),
                symbol: None,
                refused: Some("move nearer a wall to place a cabinet".into()),
                label: String::new(),
            });
            return;
        };
        let before: std::collections::BTreeSet<String> = session
            .document()
            .items
            .keys()
            .chain(session.document().electrical.keys())
            .cloned()
            .collect();
        let ghost = match session.preview(id, &params) {
            Ok(d) => {
                let new_item = d.items.values().find(|i| !before.contains(&i.id));
                let new_point = d.electrical.values().find(|e| !before.contains(&e.id));
                let mut g = PlaceGhost {
                    outline: Vec::new(),
                    symbol: None,
                    refused: None,
                    label: String::new(),
                };
                if let Some(i) = new_item
                    && let Some(f) = item_frame(&d, i)
                {
                    g.outline = f.footprint().to_vec();
                    g.label = match (&i.kind, i.on_wall()) {
                        (ItemKind::Cabinet(cab), Some((_, _, off))) => {
                            format!("{} {} · {} from end a", cab.width, cab.kind.word(), off)
                        }
                        _ => i.word(),
                    };
                }
                if let Some(e) = new_point
                    && let Some(p) = electrical_symbol_at(&d, e)
                {
                    let r = if e.kind.on_ceiling() { 150.0 } else { 100.0 };
                    g.symbol = Some((p, r));
                    g.label = e.kind.word().to_owned();
                }
                g
            }
            Err(e) => {
                // Show where it would have gone, so the refusal has a place on the plan.
                let mut g = PlaceGhost {
                    outline: Vec::new(),
                    symbol: None,
                    refused: Some(e.to_string()),
                    label: String::new(),
                };
                if let Ok(d) = session.preview_unchecked(id, &params) {
                    if let Some(f) = d
                        .items
                        .values()
                        .find(|i| !before.contains(&i.id))
                        .and_then(|i| item_frame(&d, i))
                    {
                        g.outline = f.footprint().to_vec();
                    }
                    if let Some(p) = d
                        .electrical
                        .values()
                        .find(|e| !before.contains(&e.id))
                        .and_then(|e| electrical_symbol_at(&d, e).map(|p| (p, e.kind.on_ceiling())))
                    {
                        g.symbol = Some((p.0, if p.1 { 150.0 } else { 100.0 }));
                    }
                }
                g
            }
        };
        let ok = ghost.refused.is_none();
        self.place_ghost = Some(ghost);
        if frame.response.clicked() {
            if !ok {
                self.message = self
                    .place_ghost
                    .as_ref()
                    .and_then(|g| g.refused.clone())
                    .map(|m| (false, m));
                return;
            }
            if let Some(r) = self.run(session, id, params) {
                if let Some(i) = r["item"].as_str() {
                    self.selection = Selection::Item(i.to_owned());
                } else if let Some(e) = r["point"].as_str() {
                    self.selection = Selection::Point(e.to_owned());
                }
            }
        }
    }

    pub(super) fn paint_place_ghost(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        view: &PlanView,
        cursor: Option<V2>,
    ) {
        let Some(g) = &self.place_ghost else { return };
        let px = |p: V2| view.to_screen(rect, p);
        let refused = g.refused.is_some();
        let colour = if refused { TOKENS.danger } else { TOKENS.accent };
        let stroke = Stroke::new(1.5, colour);
        if !g.outline.is_empty() {
            let mut pts: Vec<Pos2> = g.outline.iter().map(|p| px(*p)).collect();
            if refused {
                // Dashed outline and a cross: refused reads without relying on colour.
                pts.push(pts[0]);
                painter.extend(egui::Shape::dashed_line(&pts, stroke, 6.0, 4.0));
                if pts.len() >= 4 {
                    painter.line_segment([pts[0], pts[2]], stroke);
                    painter.line_segment([pts[1], pts[3]], stroke);
                }
            } else {
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
        }
        if let Some((c, r)) = g.symbol {
            let rad = (r as f32 * view.scale()).max(6.0);
            painter.circle_stroke(px(c), rad, stroke);
            if refused {
                let d = rad * 0.7;
                painter.line_segment([px(c) + egui::vec2(-d, -d), px(c) + egui::vec2(d, d)], stroke);
                painter.line_segment([px(c) + egui::vec2(-d, d), px(c) + egui::vec2(d, -d)], stroke);
            }
        }
        if let Some(c) = cursor {
            let text = g.refused.clone().unwrap_or_else(|| g.label.clone());
            if !text.is_empty() {
                chip(painter, px(c) + egui::Vec2::new(16.0, 18.0), &text);
            }
        }
    }
}
