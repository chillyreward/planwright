//! The plan editor: tools, selection, dragging, snapping and the overlays drawn on the canvas.
//!
//! Every change goes through an engine command. While dragging, the editor shows
//! `Session::preview` (the command run on a copy) and runs the real command once on release, so a
//! drag is one undo step and a drag the engine would refuse shows as refused before it is dropped.

use egui::{Align2, CursorIcon, FontId, Key, Pos2, Rect, Stroke, Ui, Vec2};
use pw_doc::{DesignDocument, OpeningKind};
use pw_drawings::{PlanOptions, Shape, WallFrame};
use pw_engine::Session;
use pw_engine::snap::{Snap, SnapKind, SnapQuery, snap};
use pw_geom::{PointMm, Vec2 as V2, format_mm, project_on_segment, round_mm};
use pw_topology::{Room, detect_rooms, nearest_vertex, nearest_wall, room_at};
use serde_json::{Value, json};

use crate::canvas::{CanvasFrame, PlanView};
use crate::paint::{PaintStyle, fill_polygon, paint_shapes, text_centered};
use crate::theme::{TOKENS, numbers, strong};
use crate::widgets::parse_mm;

mod place;
mod suggest;
pub use place::Catalog;
pub use suggest::Suggestion;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    Wall,
    Door,
    Window,
    Room,
    Cabinet,
    Furniture,
    Electrical,
    Measure,
}

impl Tool {
    pub const ALL: [Tool; 9] = [
        Tool::Select,
        Tool::Wall,
        Tool::Door,
        Tool::Window,
        Tool::Room,
        Tool::Cabinet,
        Tool::Furniture,
        Tool::Electrical,
        Tool::Measure,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Wall => "Wall",
            Tool::Door => "Door",
            Tool::Window => "Window",
            Tool::Room => "Room",
            Tool::Cabinet => "Cabinet",
            Tool::Furniture => "Furniture",
            Tool::Electrical => "Electrical",
            Tool::Measure => "Measure",
        }
    }

    pub fn key(self) -> Key {
        match self {
            Tool::Select => Key::V,
            Tool::Wall => Key::W,
            Tool::Door => Key::D,
            Tool::Window => Key::N,
            Tool::Room => Key::R,
            Tool::Cabinet => Key::K,
            Tool::Furniture => Key::U,
            Tool::Electrical => Key::E,
            Tool::Measure => Key::M,
        }
    }

    pub fn key_label(self) -> &'static str {
        match self {
            Tool::Select => "V",
            Tool::Wall => "W",
            Tool::Door => "D",
            Tool::Window => "N",
            Tool::Room => "R",
            Tool::Cabinet => "K",
            Tool::Furniture => "U",
            Tool::Electrical => "E",
            Tool::Measure => "M",
        }
    }

    /// What to do next, for the status bar.
    pub fn hint(self, drawing: bool) -> &'static str {
        match (self, drawing) {
            (Tool::Select, _) => {
                "Click to select · drag corners, walls, openings, cabinets, furniture and points · Delete removes"
            }
            (Tool::Wall, false) => "Click to start a wall, or type x,y and press Enter",
            (Tool::Wall, true) => {
                "Click the next corner · type a length (or length<angle) and press Enter · double-click or Esc to finish"
            }
            (Tool::Door, _) => "Click on a wall to place a door · the side you click is the side it opens to",
            (Tool::Window, _) => "Click on a wall to place a window",
            (Tool::Room, _) => "Click inside a room to name it",
            (Tool::Cabinet, _) => {
                "Click along a wall to place the cabinet on that side · it snaps to wall ends and its neighbours · Alt places freely"
            }
            (Tool::Furniture, _) => "Click to place · [ and ] turn it by 90° before placing",
            (Tool::Electrical, _) => {
                "Click near a wall for sockets and switches, anywhere in a room for lights"
            }
            (Tool::Measure, _) => "Click two points to measure",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Selection {
    None,
    Wall(String),
    Opening(String),
    Vertex(String),
    /// A room, remembered by a point inside it (rooms are derived and have no stored id).
    Room(PointMm),
    /// A cabinet, worktop or piece of furniture.
    Item(String),
    /// A socket, switch or light.
    Point(String),
}

#[derive(Clone, Debug, PartialEq)]
enum Hit {
    None,
    Vertex(String),
    Wall(String),
    Opening(String),
    Room(PointMm),
    Item(String),
    Point(String),
}

#[derive(Clone, Debug)]
enum Drag {
    Vertex(String),
    Wall { id: String, grab: V2 },
    Opening(String),
    Item { id: String, grab: V2 },
    Point(String),
}

#[derive(Clone, Debug)]
enum Inline {
    Length {
        wall: String,
        screen: Pos2,
        text: String,
    },
    RoomName {
        at: PointMm,
        screen: Pos2,
        text: String,
    },
}

struct Cache {
    revision: u64,
    rooms: Vec<Room>,
    shapes: Vec<Shape>,
    bounds: Option<(V2, V2)>,
}

/// A file a panel wants exported (see `Editor::export_request`).
#[derive(Clone, Debug)]
pub struct ExportRequest {
    pub command: &'static str,
    pub params: serde_json::Value,
    pub name: String,
    pub ext: &'static str,
    pub mime: &'static str,
    /// The key in the command's result that holds the file's text.
    pub key: &'static str,
}

pub struct Editor {
    pub tool: Tool,
    pub selection: Selection,
    pub snap_on: bool,
    chain: Option<V2>,
    chain_start: Option<V2>,
    typed: String,
    drag: Option<(Drag, Value)>,
    preview: Option<(DesignDocument, Vec<Room>, Vec<Shape>)>,
    measure: Option<(V2, Option<V2>)>,
    last_snap: Option<Snap>,
    hovered: Hit,
    inline: Option<Inline>,
    inline_focus: bool,
    cache: Option<Cache>,
    /// The latest refusal or result, for the status bar.
    pub message: Option<(bool, String)>,
    /// What the Cabinet, Furniture and Electrical tools place next.
    pub catalog: Catalog,
    /// Show sockets, switches and lights on the plan.
    pub show_electrical: bool,
    /// An export a panel asked for: command, its parameters, file name, extension and MIME type.
    /// The app runs it and hands the file to the platform.
    pub export_request: Option<ExportRequest>,
    /// A panel asked for a picture for this material's texture; the app opens the picker.
    pub texture_request: Option<String>,
    /// A panel asked to replace the price list with one from a file.
    pub price_import_request: bool,
    /// The item or point the placing tools would add at the pointer, and whether it fits.
    place_ghost: Option<place::PlaceGhost>,
    /// Steps proposed by the AI service, the electrical rules or an agent, not applied yet.
    pub suggestion: Option<Suggestion>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            tool: Tool::Select,
            selection: Selection::None,
            snap_on: true,
            chain: None,
            chain_start: None,
            typed: String::new(),
            drag: None,
            preview: None,
            measure: None,
            last_snap: None,
            hovered: Hit::None,
            inline: None,
            inline_focus: false,
            cache: None,
            message: None,
            catalog: Catalog::default(),
            show_electrical: true,
            export_request: None,
            texture_request: None,
            price_import_request: false,
            place_ghost: None,
            suggestion: None,
        }
    }
}

const PICK_PX: f32 = 8.0;
const ANGLE_STEP: f64 = 15.0;

fn pv(p: PointMm) -> V2 {
    p.to_vec2()
}

fn pt_json(p: V2) -> Value {
    json!([round_mm(p.x), round_mm(p.y)])
}

impl Editor {
    pub fn set_tool(&mut self, tool: Tool) {
        if self.tool != tool {
            self.end_chain();
            self.measure = None;
            self.typed.clear();
            self.inline = None;
        }
        self.tool = tool;
    }

    /// True while a wall chain is being drawn.
    pub fn drawing(&self) -> bool {
        self.chain.is_some()
    }

    fn end_chain(&mut self) {
        self.chain = None;
        self.chain_start = None;
        self.typed.clear();
    }

    /// Runs a command, keeping the refusal (if any) for the status bar.
    pub fn run(&mut self, session: &mut Session, id: &str, params: Value) -> Option<Value> {
        match session.execute(id, &params) {
            Ok(v) => {
                self.message = None;
                Some(v)
            }
            Err(e) => {
                self.message = Some((false, e.to_string()));
                None
            }
        }
    }

    /// What the plan on screen shows (captions are drawn by the editor itself, sized to fit).
    pub fn plan_options(&self) -> PlanOptions {
        PlanOptions {
            captions: false,
            electrical: self.show_electrical,
            ..Default::default()
        }
    }

    /// Forces the plan to be rebuilt (after a view option such as the electrical layer changes).
    pub fn invalidate(&mut self) {
        self.cache = None;
    }

    pub fn refresh(&mut self, session: &Session) {
        let rev = session.revision();
        if self.cache.as_ref().is_some_and(|c| c.revision == rev) {
            return;
        }
        let doc = session.document();
        let rooms = detect_rooms(doc);
        let shapes = pw_drawings::plan(doc, &rooms, self.plan_options());
        let bounds = pw_drawings::bounds(&shapes);
        self.cache = Some(Cache {
            revision: rev,
            rooms,
            shapes,
            bounds,
        });
        // Drop a selection that no longer exists (after undo, delete or a merge).
        let keep = match &self.selection {
            Selection::None => true,
            Selection::Wall(id) => doc.walls.contains_key(id),
            Selection::Opening(id) => doc.openings.contains_key(id),
            Selection::Vertex(id) => doc.vertices.contains_key(id),
            Selection::Room(p) => self
                .cache
                .as_ref()
                .is_some_and(|c| room_at(&c.rooms, pv(*p)).is_some()),
            Selection::Item(id) => doc.items.contains_key(id),
            Selection::Point(id) => doc.electrical.contains_key(id),
        };
        if !keep {
            self.selection = Selection::None;
        }
    }

    pub fn rooms(&self) -> &[Room] {
        self.cache.as_ref().map_or(&[], |c| &c.rooms)
    }

    pub fn bounds(&self) -> Option<(V2, V2)> {
        self.cache.as_ref().and_then(|c| c.bounds)
    }

    pub fn selected_room(&self) -> Option<&Room> {
        match &self.selection {
            Selection::Room(p) => room_at(self.rooms(), pv(*p)),
            _ => None,
        }
    }

    fn hit(&self, doc: &DesignDocument, p: V2, tol: f64) -> Hit {
        if let Some(v) = nearest_vertex(doc, p, tol * 1.2) {
            // Corners are only grabbed where walls meet or end, never mid-wall.
            return Hit::Vertex(v);
        }
        if self.show_electrical
            && let Some(id) = place::point_at(doc, p, tol)
        {
            return Hit::Point(id);
        }
        for o in doc.openings.values() {
            let Some(w) = doc.walls.get(&o.wall_id) else {
                continue;
            };
            let Some(f) = WallFrame::of(doc, w) else { continue };
            let pr = project_on_segment(p, f.a, f.b);
            let along = pr.t * f.len;
            let half = o.width as f64 / 2.0;
            if pr.distance <= f.half + tol && (along - o.offset as f64).abs() <= half {
                return Hit::Opening(o.id.clone());
            }
        }
        if let Some(id) = place::item_at(doc, p, &self.selection) {
            return Hit::Item(id);
        }
        if let Some((w, _)) = nearest_wall(doc, p, tol) {
            return Hit::Wall(w);
        }
        if let Some(r) = room_at(self.rooms(), p) {
            return Hit::Room(r.label_at.round_mm());
        }
        Hit::None
    }

    fn snap_at(
        &self,
        doc: &DesignDocument,
        view: &PlanView,
        cursor: V2,
        from: Option<V2>,
        ignore: &[&str],
        free: bool,
    ) -> Snap {
        let on = self.snap_on && !free;
        snap(
            doc,
            &SnapQuery {
                cursor,
                tolerance: view.px_to_mm(PICK_PX + 2.0),
                from,
                grid: on.then_some(doc.meta.grid_size as f64),
                angle_step: on.then_some(ANGLE_STEP),
                ignore,
                objects: on,
            },
        )
    }

    /// Keyboard handling while the canvas is in use. Returns true if Escape was used up.
    pub fn keys(&mut self, ui: &Ui, session: &mut Session) {
        if self.inline.is_some() || ui.memory(|m| m.focused().is_some()) {
            return;
        }
        // Typed numbers for the wall and measure tools.
        if matches!(self.tool, Tool::Wall) {
            let text: String = ui.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Text(t) => Some(t.clone()),
                        _ => None,
                    })
                    .collect()
            });
            for c in text.chars() {
                let started = !self.typed.is_empty();
                let accept = c.is_ascii_digit()
                    || (c == '-' && !started)
                    || (started && matches!(c, '.' | ',' | '<' | '-' | ' ' | 'm' | 'c' | 'M' | 'C'));
                if accept {
                    self.typed.push(c.to_ascii_lowercase());
                }
            }
        }
        let typing = !self.typed.is_empty();
        if !typing {
            for t in Tool::ALL {
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, t.key())) {
                    self.set_tool(t);
                }
            }
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::S)) {
                self.snap_on = !self.snap_on;
            }
        } else {
            // Letters typed as units must not also switch tools.
            for t in Tool::ALL {
                ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, t.key()));
            }
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Backspace)) {
            if typing {
                self.typed.pop();
            } else {
                self.delete_selection(session);
            }
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Delete)) {
            self.delete_selection(session);
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter)) {
            self.enter(session);
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            if typing {
                self.typed.clear();
            } else if self.chain.is_some() {
                self.end_chain();
            } else if self.measure.is_some() {
                self.measure = None;
            } else if self.tool != Tool::Select {
                self.set_tool(Tool::Select);
            } else {
                self.selection = Selection::None;
            }
        }
        if self.tool == Tool::Select {
            self.nudge(ui, session);
        }
        if self.tool == Tool::Furniture {
            self.catalog.turn_keys(ui);
        }
    }

    fn nudge(&mut self, ui: &Ui, session: &mut Session) {
        let big = ui.input(|i| i.modifiers.shift);
        let step = if big {
            session.document().meta.grid_size
        } else {
            10
        };
        let mut d = (0i64, 0i64);
        for (k, dx, dy) in [
            (Key::ArrowLeft, -1, 0),
            (Key::ArrowRight, 1, 0),
            (Key::ArrowUp, 0, -1),
            (Key::ArrowDown, 0, 1),
        ] {
            let m = if big {
                egui::Modifiers::SHIFT
            } else {
                egui::Modifiers::NONE
            };
            if ui.input_mut(|i| i.consume_key(m, k)) {
                d = (dx * step, dy * step);
            }
        }
        if d == (0, 0) {
            return;
        }
        match self.selection.clone() {
            Selection::Wall(id) => {
                self.run(session, "wall.move", json!({ "wall": id, "dx": d.0, "dy": d.1 }));
            }
            Selection::Vertex(id) => {
                if let Some(v) = session.document().vertices.get(&id) {
                    let to = [v.x + d.0, v.y + d.1];
                    if let Some(r) = self.run(session, "vertex.move", json!({ "vertex": id, "to": to }))
                        && let Some(nv) = r["vertex"].as_str()
                    {
                        self.selection = Selection::Vertex(nv.to_owned());
                    }
                }
            }
            Selection::Opening(id) => {
                if let Some(o) = session.document().openings.get(&id) {
                    let off = o.offset + d.0 + d.1;
                    self.run(session, "opening.update", json!({ "opening": id, "offset": off }));
                }
            }
            Selection::Item(id) => {
                let along = session
                    .document()
                    .items
                    .get(&id)
                    .is_some_and(|i| i.on_wall().is_some());
                let p = if along {
                    json!({ "item": id, "along": d.0 + d.1 })
                } else {
                    json!({ "item": id, "dx": d.0, "dy": d.1 })
                };
                self.run(session, "item.move", p);
            }
            Selection::Point(id) => {
                if let Some(e) = session.document().electrical.get(&id) {
                    let p = match &e.mount {
                        pw_doc::ElectricalMount::Wall { offset, .. } => {
                            json!({ "point": id, "offset": offset + d.0 + d.1 })
                        }
                        pw_doc::ElectricalMount::Ceiling { .. } => {
                            json!({ "point": id, "dx": d.0, "dy": d.1 })
                        }
                    };
                    self.run(session, "electrical.update", p);
                }
            }
            _ => {}
        }
    }

    pub fn delete_selection(&mut self, session: &mut Session) {
        match self.selection.clone() {
            Selection::Wall(id) => {
                if self.run(session, "wall.delete", json!({ "wall": id })).is_some() {
                    self.selection = Selection::None;
                }
            }
            Selection::Opening(id) => {
                if self
                    .run(session, "opening.delete", json!({ "opening": id }))
                    .is_some()
                {
                    self.selection = Selection::None;
                }
            }
            Selection::Vertex(id) => {
                // Deleting a corner deletes the walls that meet there.
                let walls = pw_topology::walls_at(session.document(), &id);
                if !walls.is_empty()
                    && self
                        .run(session, "wall.delete", json!({ "walls": walls }))
                        .is_some()
                {
                    self.selection = Selection::None;
                }
            }
            Selection::Room(p) => {
                self.run(session, "room.name", json!({ "at": [p.x, p.y], "name": "" }));
            }
            Selection::Item(id) => {
                if self.run(session, "item.delete", json!({ "item": id })).is_some() {
                    self.selection = Selection::None;
                }
            }
            Selection::Point(id) => {
                if self
                    .run(session, "electrical.delete", json!({ "point": id }))
                    .is_some()
                {
                    self.selection = Selection::None;
                }
            }
            Selection::None => {}
        }
    }

    fn enter(&mut self, session: &mut Session) {
        if self.tool != Tool::Wall {
            return;
        }
        let typed = std::mem::take(&mut self.typed);
        if typed.trim().is_empty() {
            self.end_chain();
            return;
        }
        match self.chain {
            None => {
                // "x,y" starts a chain at that point.
                let parts: Vec<&str> = typed.split([',', ' ']).filter(|s| !s.is_empty()).collect();
                match parts.as_slice() {
                    [x, y] => match (parse_mm(x), parse_mm(y)) {
                        (Some(x), Some(y)) => {
                            let p = V2::new(x as f64, y as f64);
                            self.chain = Some(p);
                            self.chain_start = Some(p);
                        }
                        _ => {
                            self.message =
                                Some((false, format!("could not read “{typed}” as x,y in millimetres")))
                        }
                    },
                    _ => {
                        self.message = Some((
                            false,
                            "to start a wall at a point, type x,y (for example 0,0)".into(),
                        ))
                    }
                }
            }
            Some(from) => {
                let (len_txt, ang_txt) = match typed.split_once('<') {
                    Some((l, a)) => (l, Some(a)),
                    None => (typed.as_str(), None),
                };
                let Some(len) = parse_mm(len_txt).filter(|l| *l > 0) else {
                    self.message = Some((
                        false,
                        format!("could not read “{len_txt}” as a length in millimetres"),
                    ));
                    return;
                };
                let dir = match ang_txt {
                    // Angles as on screen: 0° to the right, 90° up.
                    Some(a) => match a.trim().replace(',', ".").parse::<f64>() {
                        Ok(deg) => V2::new(deg.to_radians().cos(), -deg.to_radians().sin()),
                        Err(_) => {
                            self.message =
                                Some((false, format!("could not read “{a}” as an angle in degrees")));
                            return;
                        }
                    },
                    None => match self
                        .last_snap
                        .map(|s| s.point - from)
                        .and_then(|d| d.normalized())
                    {
                        Some(d) => d,
                        None => V2::new(1.0, 0.0),
                    },
                };
                let to = from + dir * len as f64;
                self.add_segment(session, from, V2::new(to.x.round(), to.y.round()));
            }
        }
    }

    fn add_segment(&mut self, session: &mut Session, from: V2, to: V2) {
        if (to - from).length() < 0.5 {
            return;
        }
        if self
            .run(
                session,
                "wall.add",
                json!({ "from": pt_json(from), "to": pt_json(to) }),
            )
            .is_some()
        {
            let closed = self.chain_start.is_some_and(|s| (s - to).length() < 0.5);
            if closed {
                self.end_chain();
            } else {
                self.chain = Some(to);
            }
        }
    }

    /// Handles the canvas pointer and draws the plan with the editor's overlays.
    pub fn canvas(&mut self, ui: &mut Ui, session: &mut Session, view: &PlanView, frame: &CanvasFrame) {
        self.refresh(session);
        let rect = frame.rect;
        let resp = &frame.response;
        let painter = ui.painter_at(rect);
        let tol = view.px_to_mm(PICK_PX);
        let cursor = resp
            .hover_pos()
            .or_else(|| resp.interact_pointer_pos())
            .map(|p| view.to_plan(rect, p));
        let free = ui.input(|i| i.modifiers.alt);

        if let Some(c) = cursor {
            if self.drag.is_none() {
                self.hovered = self.hit(session.document(), c, tol);
            }
        } else {
            self.hovered = Hit::None;
        }

        // Inline editors (a length or a room name typed on the canvas).
        self.inline_ui(ui, session);

        if !frame.panning && self.inline.is_none() {
            match self.tool {
                Tool::Select => self.select_tool(ui, session, view, frame, cursor, free),
                Tool::Wall => self.wall_tool(session, view, frame, cursor, free),
                Tool::Door | Tool::Window => self.opening_tool(session, frame, cursor, tol * 3.0),
                Tool::Cabinet | Tool::Furniture | Tool::Electrical => {
                    self.place_tool(session, view, frame, cursor, free);
                }
                Tool::Room => {
                    if resp.clicked()
                        && let Some(c) = cursor
                    {
                        match room_at(self.rooms(), c).cloned() {
                            Some(r) => {
                                self.inline = Some(Inline::RoomName {
                                    at: r.label_at.round_mm(),
                                    screen: view.to_screen(rect, c),
                                    text: r.name.clone().unwrap_or_default(),
                                });
                                self.inline_focus = true;
                                self.selection = Selection::Room(r.label_at.round_mm());
                            }
                            None => {
                                self.message = Some((
                                    false,
                                    "that point is not inside a room; close the walls around it first".into(),
                                ))
                            }
                        }
                    }
                }
                Tool::Measure => {
                    if let Some(c) = cursor {
                        let s =
                            self.snap_at(session.document(), view, c, self.measure.map(|m| m.0), &[], free);
                        self.last_snap = Some(s);
                        if resp.clicked() {
                            self.measure = match self.measure {
                                Some((a, None)) => Some((a, Some(s.point))),
                                _ => Some((s.point, None)),
                            };
                        }
                    }
                }
            }
        }
        if matches!(
            self.tool,
            Tool::Wall
                | Tool::Measure
                | Tool::Door
                | Tool::Window
                | Tool::Cabinet
                | Tool::Furniture
                | Tool::Electrical
        ) && resp.hovered()
        {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }

        // ---- paint ----
        let style = PaintStyle::default();
        self.recheck_suggestion(session);
        let (rooms, shapes): (&[Room], &[Shape]) = match (&self.preview, self.suggestion_plan()) {
            (Some((_, r, s)), _) => (r, s),
            (None, Some((r, s, _))) => (r, s),
            (None, None) => match &self.cache {
                Some(c) => (&c.rooms, &c.shapes),
                None => (&[], &[]),
            },
        };
        paint_shapes(&painter, rect, view, shapes, &style);
        for r in rooms {
            let p = view.to_screen(rect, r.label_at);
            if !rect.contains(p) {
                continue;
            }
            // Only write what fits inside the room on screen, so small rooms stay legible.
            let mut bb = Rect::NOTHING;
            for q in &r.floor {
                bb.extend_with(view.to_screen(rect, *q));
            }
            let name = r.name.as_deref().unwrap_or("Room");
            let area = format!("{:.2} m²", r.area_m2());
            let name_font = FontId::new(14.0, strong());
            let area_font = FontId::new(12.5, numbers());
            let name_w = painter
                .layout_no_wrap(name.to_owned(), name_font.clone(), TOKENS.ink)
                .size()
                .x;
            let area_w = painter
                .layout_no_wrap(area.clone(), area_font.clone(), TOKENS.ink)
                .size()
                .x;
            let colour = if r.name.is_some() {
                TOKENS.ink
            } else {
                TOKENS.ink_muted
            };
            if bb.width() >= name_w.max(area_w) + 12.0 && bb.height() >= 44.0 {
                text_centered(&painter, p - Vec2::new(0.0, 9.0), name, name_font, colour, 0.0);
                text_centered(
                    &painter,
                    p + Vec2::new(0.0, 9.0),
                    &area,
                    area_font,
                    TOKENS.ink_muted,
                    0.0,
                );
            } else if bb.width() >= area_w + 8.0 && bb.height() >= 20.0 {
                text_centered(&painter, p, &area, area_font, TOKENS.ink_muted, 0.0);
            }
        }
        let doc = match &self.preview {
            Some((d, _, _)) => d,
            None => session.document(),
        };
        if self.preview.is_none() {
            self.paint_suggestion(&painter, rect, view, doc);
        }
        self.paint_hover_and_selection(&painter, rect, view, doc, rooms);
        self.paint_tool(&painter, rect, view, doc, cursor);
        view.draw_scale_bar(&painter, rect);
    }

    fn select_tool(
        &mut self,
        ui: &Ui,
        session: &mut Session,
        view: &PlanView,
        frame: &CanvasFrame,
        cursor: Option<V2>,
        free: bool,
    ) {
        let resp = &frame.response;
        let rect = frame.rect;
        let doc = session.document();
        // The selected wall's length label can be clicked to type a new length.
        if resp.clicked()
            && let (Selection::Wall(id), Some(pos)) = (&self.selection, resp.interact_pointer_pos())
            && let Some(chip) = self.length_chip(doc, view, rect, id)
            && chip.0.contains(pos)
        {
            self.inline = Some(Inline::Length {
                wall: id.clone(),
                screen: chip.0.center(),
                text: chip.1,
            });
            self.inline_focus = true;
            return;
        }
        if resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(start) = resp
                .interact_pointer_pos()
                .map(|p| view.to_plan(rect, p - resp.drag_delta()))
        {
            let hit = self.hit(doc, start, view.px_to_mm(PICK_PX));
            self.drag = match hit {
                Hit::Vertex(id) => {
                    self.selection = Selection::Vertex(id.clone());
                    Some((Drag::Vertex(id), Value::Null))
                }
                Hit::Opening(id) => {
                    self.selection = Selection::Opening(id.clone());
                    Some((Drag::Opening(id), Value::Null))
                }
                Hit::Wall(id) => {
                    self.selection = Selection::Wall(id.clone());
                    Some((Drag::Wall { id, grab: start }, Value::Null))
                }
                Hit::Item(id) => {
                    self.selection = Selection::Item(id.clone());
                    Some((Drag::Item { id, grab: start }, Value::Null))
                }
                Hit::Point(id) => {
                    self.selection = Selection::Point(id.clone());
                    Some((Drag::Point(id), Value::Null))
                }
                _ => None,
            };
        }
        if let (Some((drag, _)), Some(c)) = (self.drag.clone(), cursor)
            && resp.dragged_by(egui::PointerButton::Primary)
        {
            let (id, params) = match &drag {
                Drag::Vertex(v) => {
                    let s = self.snap_at(doc, view, c, None, &[v.as_str()], free);
                    self.last_snap = Some(s);
                    ("vertex.move", json!({ "vertex": v, "to": pt_json(s.point) }))
                }
                Drag::Wall { id, grab } => {
                    let d = c - *grab;
                    let g = if self.snap_on && !free {
                        doc.meta.grid_size as f64
                    } else {
                        1.0
                    };
                    let (dx, dy) = ((d.x / g).round() * g, (d.y / g).round() * g);
                    (
                        "wall.move",
                        json!({ "wall": id, "dx": dx as i64, "dy": dy as i64 }),
                    )
                }
                Drag::Opening(o) => {
                    let width = doc.openings.get(o).map_or(0, |o| o.width) as f64;
                    match nearest_wall(doc, c, view.px_to_mm(PICK_PX * 3.0)) {
                        Some((w, pr)) => {
                            let len = doc.walls.get(&w).map_or(0.0, |w| doc.wall_length(w));
                            let step = if self.snap_on && !free { 10.0 } else { 1.0 };
                            let lo = width / 2.0 + pw_doc::OPENING_END_CLEARANCE as f64;
                            let off = ((pr.t * len / step).round() * step).clamp(lo, (len - lo).max(lo));
                            (
                                "opening.update",
                                json!({ "opening": o, "wall": w, "offset": off as i64 }),
                            )
                        }
                        None => ("", Value::Null),
                    }
                }
                Drag::Item { id, grab } => place::drag_item(doc, id, *grab, c, self.snap_on && !free),
                Drag::Point(id) => place::drag_point(doc, id, c, self.snap_on && !free),
            };
            if !id.is_empty() {
                match session.preview(id, &params) {
                    Ok(d) => {
                        let rooms = detect_rooms(&d);
                        let shapes = pw_drawings::plan(&d, &rooms, self.plan_options());
                        self.preview = Some((d, rooms, shapes));
                        self.message = None;
                    }
                    Err(e) => {
                        self.message = Some((false, e.to_string()));
                    }
                }
                if let Some(dr) = self.drag.as_mut() {
                    dr.1 = json!({ "id": id, "params": params });
                }
            }
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        if resp.drag_stopped()
            && let Some((drag, last)) = self.drag.take()
        {
            self.preview = None;
            if let (Some(id), Some(p)) = (last["id"].as_str(), last.get("params")) {
                let refused = session.preview(id, p).is_err();
                if refused {
                    // Leave the design as it was; the message already says why.
                } else if let Some(r) = self.run(session, id, p.clone())
                    && let (Drag::Vertex(_), Some(v)) = (&drag, r["vertex"].as_str())
                {
                    self.selection = Selection::Vertex(v.to_owned());
                }
            }
        }
        if resp.clicked() {
            self.selection = match self.hovered.clone() {
                Hit::None => Selection::None,
                Hit::Vertex(v) => Selection::Vertex(v),
                Hit::Wall(w) => Selection::Wall(w),
                Hit::Opening(o) => Selection::Opening(o),
                Hit::Room(p) => Selection::Room(p),
                Hit::Item(i) => Selection::Item(i),
                Hit::Point(e) => Selection::Point(e),
            };
        }
        if resp.double_clicked()
            && let Selection::Wall(id) = &self.selection
            && let Some(chip) = self.length_chip(session.document(), view, rect, id)
        {
            self.inline = Some(Inline::Length {
                wall: id.clone(),
                screen: chip.0.center(),
                text: chip.1,
            });
            self.inline_focus = true;
        }
        if resp.double_clicked()
            && let Selection::Room(p) = self.selection.clone()
            && let Some(r) = room_at(self.rooms(), pv(p))
        {
            self.inline = Some(Inline::RoomName {
                at: p,
                screen: view.to_screen(rect, r.label_at),
                text: r.name.clone().unwrap_or_default(),
            });
            self.inline_focus = true;
        }
        if resp.hovered() && self.drag.is_none() && !matches!(self.hovered, Hit::None | Hit::Room(_)) {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
    }

    fn wall_tool(
        &mut self,
        session: &mut Session,
        view: &PlanView,
        frame: &CanvasFrame,
        cursor: Option<V2>,
        free: bool,
    ) {
        let resp = &frame.response;
        let Some(c) = cursor else { return };
        let s = self.snap_at(session.document(), view, c, self.chain, &[], free);
        self.last_snap = Some(s);
        if resp.secondary_clicked() {
            self.end_chain();
            return;
        }
        if resp.double_clicked() {
            // The first click of the double-click already placed the corner.
            self.end_chain();
            return;
        }
        if resp.clicked() {
            match self.chain {
                None => {
                    self.chain = Some(s.point);
                    self.chain_start = Some(s.point);
                }
                Some(from) => self.add_segment(session, from, s.point),
            }
        }
    }

    fn opening_tool(&mut self, session: &mut Session, frame: &CanvasFrame, cursor: Option<V2>, tol: f64) {
        let Some(c) = cursor else { return };
        if !frame.response.clicked() {
            return;
        }
        let kind = if self.tool == Tool::Door {
            OpeningKind::Door
        } else {
            OpeningKind::Window
        };
        let Some(g) = self.opening_ghost(session.document(), c, tol, kind) else {
            self.message = Some((false, "click on a wall to place it".into()));
            return;
        };
        let params = json!({
            "wall": g.wall,
            "kind": if kind == OpeningKind::Door { "door" } else { "window" },
            "offset": g.offset,
            "swing": if g.positive { "positive" } else { "negative" },
        });
        if let Some(r) = self.run(session, "opening.add", params)
            && let Some(id) = r["opening"].as_str()
        {
            self.selection = Selection::Opening(id.to_owned());
        }
    }

    fn opening_ghost(&self, doc: &DesignDocument, c: V2, tol: f64, kind: OpeningKind) -> Option<Ghost> {
        let (wid, pr) = nearest_wall(doc, c, tol)?;
        let w = doc.walls.get(&wid)?;
        let f = WallFrame::of(doc, w)?;
        let (width, _, _) = pw_engine_defaults(kind);
        let lo = width as f64 / 2.0 + pw_doc::OPENING_END_CLEARANCE as f64;
        let fits = f.len >= 2.0 * lo;
        let step = if self.snap_on { 10.0 } else { 1.0 };
        let off = if fits {
            ((pr.t * f.len / step).round() * step).clamp(lo, f.len - lo)
        } else {
            f.len / 2.0
        };
        Some(Ghost {
            wall: wid,
            offset: off.round() as i64,
            width,
            positive: (c - f.a).dot(f.n) >= 0.0,
            frame: f,
            fits,
        })
    }

    fn length_chip(
        &self,
        doc: &DesignDocument,
        view: &PlanView,
        rect: Rect,
        wall: &str,
    ) -> Option<(Rect, String)> {
        let w = doc.walls.get(wall)?;
        let f = WallFrame::of(doc, w)?;
        let off = f.half + view.px_to_mm(22.0);
        let mid = view.to_screen(rect, f.at(f.len / 2.0, -off));
        let text = format_mm(round_mm(f.len));
        let size = Vec2::new(8.0 * text.chars().count() as f32 + 16.0, 22.0);
        Some((Rect::from_center_size(mid, size), round_mm(f.len).to_string()))
    }

    fn inline_ui(&mut self, ui: &mut Ui, session: &mut Session) {
        let Some(edit) = self.inline.clone() else { return };
        let (screen, label, mut text) = match &edit {
            Inline::Length { screen, text, .. } => (*screen, "Length", text.clone()),
            Inline::RoomName { screen, text, .. } => (*screen, "Room name", text.clone()),
        };
        let mut done: Option<bool> = None; // Some(true) commit, Some(false) cancel
        egui::Area::new(egui::Id::unique("pw-inline-edit"))
            .fixed_pos(screen - Vec2::new(70.0, 16.0))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(label);
                        let mono = matches!(edit, Inline::Length { .. });
                        let mut te = egui::TextEdit::singleline(&mut text).desired_width(if mono {
                            90.0
                        } else {
                            160.0
                        });
                        if mono {
                            te = te.font(FontId::new(14.0, numbers()));
                        }
                        let r = ui.add(te);
                        if self.inline_focus {
                            r.request_focus();
                            self.inline_focus = false;
                        }
                        if mono {
                            ui.label("mm");
                        }
                        if ui.input(|i| i.key_pressed(Key::Escape)) {
                            done = Some(false);
                        } else if r.lost_focus() {
                            done = Some(ui.input(|i| i.key_pressed(Key::Enter)));
                        }
                    });
                });
            });
        match done {
            None => {
                self.inline = Some(match edit {
                    Inline::Length { wall, screen, .. } => Inline::Length { wall, screen, text },
                    Inline::RoomName { at, screen, .. } => Inline::RoomName { at, screen, text },
                });
            }
            Some(false) => self.inline = None,
            Some(true) => {
                self.inline = None;
                match edit {
                    Inline::Length { wall, .. } => match parse_mm(&text) {
                        Some(len) => {
                            self.run(session, "wall.setLength", json!({ "wall": wall, "length": len }));
                        }
                        None => {
                            self.message = Some((
                                false,
                                format!("could not read “{text}” as a length in millimetres"),
                            ))
                        }
                    },
                    Inline::RoomName { at, .. } => {
                        self.run(session, "room.name", json!({ "at": [at.x, at.y], "name": text }));
                    }
                }
            }
        }
    }

    fn paint_hover_and_selection(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        view: &PlanView,
        doc: &DesignDocument,
        rooms: &[Room],
    ) {
        let accent = TOKENS.accent;
        let px = |p: V2| view.to_screen(rect, p);
        let wall_outline = |id: &str, stroke: Stroke| {
            if let Some(f) = doc.walls.get(id).and_then(|w| WallFrame::of(doc, w)) {
                let pts: Vec<Pos2> = f.band(0.0, f.len).into_iter().map(px).collect();
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
        };
        let opening_outline = |id: &str, stroke: Stroke| {
            if let Some(o) = doc.openings.get(id)
                && let Some(f) = doc.walls.get(&o.wall_id).and_then(|w| WallFrame::of(doc, w))
            {
                let (s0, s1) = (
                    o.offset as f64 - o.width as f64 / 2.0,
                    o.offset as f64 + o.width as f64 / 2.0,
                );
                let pts: Vec<Pos2> = f.band(s0, s1).into_iter().map(px).collect();
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
        };
        let room_outline = |p: PointMm, stroke: Stroke| {
            if let Some(r) = room_at(rooms, pv(p)) {
                let pts: Vec<Pos2> = r.floor.iter().map(|q| px(*q)).collect();
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
        };
        let grip = |p: V2, filled: bool| {
            let r = Rect::from_center_size(px(p), Vec2::splat(9.0));
            painter.rect_filled(r, 1.0, if filled { accent } else { TOKENS.chip });
            painter.rect_stroke(r, 1.0, Stroke::new(1.5, accent), egui::StrokeKind::Middle);
        };
        let thin = Stroke::new(1.0, accent.gamma_multiply(0.7));
        if self.drag.is_none() && self.tool == Tool::Select {
            match &self.hovered {
                Hit::Wall(id) => wall_outline(id, thin),
                Hit::Opening(id) => opening_outline(id, thin),
                Hit::Vertex(id) => {
                    if let Some(p) = doc.vertex_point(id) {
                        painter.circle_stroke(px(pv(p)), 6.0, thin);
                    }
                }
                Hit::Room(p) => room_outline(*p, Stroke::new(1.0, accent.gamma_multiply(0.45))),
                Hit::Item(id) => place::outline_item(painter, rect, view, doc, id, thin),
                Hit::Point(id) => place::outline_point(painter, rect, view, doc, id, thin),
                Hit::None => {}
            }
        }
        let strong_s = Stroke::new(2.0, accent);
        match &self.selection {
            Selection::Wall(id) => {
                wall_outline(id, strong_s);
                if let Some(w) = doc.walls.get(id) {
                    for v in [&w.a, &w.b] {
                        if let Some(p) = doc.vertex_point(v) {
                            grip(pv(p), false);
                        }
                    }
                }
                if let Some((chip, _)) = self.length_chip(doc, view, rect, id) {
                    let text = doc
                        .walls
                        .get(id)
                        .map(|w| format_mm(round_mm(doc.wall_length(w))))
                        .unwrap_or_default();
                    painter.rect_filled(chip, 4.0, TOKENS.chip);
                    painter.rect_stroke(chip, 4.0, Stroke::new(1.0, accent), egui::StrokeKind::Inside);
                    painter.text(
                        chip.center(),
                        Align2::CENTER_CENTER,
                        text,
                        FontId::new(13.0, numbers()),
                        accent,
                    );
                }
            }
            Selection::Opening(id) => {
                opening_outline(id, strong_s);
                if let Some(o) = doc.openings.get(id)
                    && let Some(f) = doc.walls.get(&o.wall_id).and_then(|w| WallFrame::of(doc, w))
                {
                    // Distances to each end of the wall, the numbers a site check needs.
                    let s0 = o.offset as f64 - o.width as f64 / 2.0;
                    let s1 = o.offset as f64 + o.width as f64 / 2.0;
                    let side = -(f.half + view.px_to_mm(10.0));
                    let text_side = -(f.half + view.px_to_mm(20.0));
                    for (a, b) in [(0.0, s0), (s1, f.len)] {
                        let mid = px(f.at((a + b) / 2.0, text_side));
                        let t = format_mm(round_mm(b - a));
                        painter
                            .line_segment([px(f.at(a, side)), px(f.at(b, side))], Stroke::new(1.0, accent));
                        text_centered(painter, mid, &t, FontId::new(12.0, numbers()), accent, upright(f));
                    }
                }
            }
            Selection::Vertex(id) => {
                if let Some(p) = doc.vertex_point(id) {
                    grip(pv(p), true);
                }
            }
            Selection::Room(p) => room_outline(*p, strong_s),
            Selection::Item(id) => place::outline_item(painter, rect, view, doc, id, strong_s),
            Selection::Point(id) => place::outline_point(painter, rect, view, doc, id, strong_s),
            Selection::None => {}
        }
    }

    fn paint_tool(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        view: &PlanView,
        doc: &DesignDocument,
        cursor: Option<V2>,
    ) {
        let accent = TOKENS.accent;
        let px = |p: V2| view.to_screen(rect, p);
        let snap_marker = |s: &Snap| {
            let c = px(s.point);
            let st = Stroke::new(1.5, accent);
            match s.kind {
                SnapKind::Corner => {
                    painter.rect_stroke(
                        Rect::from_center_size(c, Vec2::splat(11.0)),
                        0.0,
                        st,
                        egui::StrokeKind::Middle,
                    );
                }
                SnapKind::Midpoint => {
                    let pts = vec![
                        c + Vec2::new(0.0, -7.0),
                        c + Vec2::new(6.5, 5.0),
                        c + Vec2::new(-6.5, 5.0),
                    ];
                    painter.add(egui::Shape::closed_line(pts, st));
                }
                SnapKind::Perpendicular => {
                    painter.line_segment([c + Vec2::new(-6.0, 5.0), c + Vec2::new(6.0, 5.0)], st);
                    painter.line_segment([c + Vec2::new(0.0, 5.0), c + Vec2::new(0.0, -7.0)], st);
                }
                SnapKind::OnWall => {
                    painter.line_segment([c + Vec2::new(-5.0, -5.0), c + Vec2::new(5.0, 5.0)], st);
                    painter.line_segment([c + Vec2::new(-5.0, 5.0), c + Vec2::new(5.0, -5.0)], st);
                }
                SnapKind::Grid | SnapKind::Angle | SnapKind::Free => {
                    painter.circle_filled(c, 2.5, accent);
                }
            }
            if let Some((a, b)) = s.guide {
                painter.extend(egui::Shape::dashed_line(
                    &[px(a), px(b)],
                    Stroke::new(1.0, accent.gamma_multiply(0.6)),
                    6.0,
                    4.0,
                ));
            }
        };
        match self.tool {
            Tool::Wall => {
                let Some(s) = self.last_snap.filter(|_| cursor.is_some()) else {
                    return;
                };
                if let Some(from) = self.chain {
                    let to = if self.typed.is_empty() {
                        s.point
                    } else {
                        self.typed_target(from, s.point).unwrap_or(s.point)
                    };
                    let d = to - from;
                    if let Some(u) = d.normalized() {
                        let half = doc.meta.default_wall_thickness as f64 / 2.0;
                        let n = u.normal() * half;
                        let pts = vec![px(from - n), px(to - n), px(to + n), px(from + n)];
                        painter.add(egui::Shape::convex_polygon(
                            pts,
                            TOKENS.ink.gamma_multiply(0.35),
                            Stroke::new(1.0, accent),
                        ));
                        let len = d.length().round() as i64;
                        let ang = (-d.y).atan2(d.x).to_degrees().rem_euclid(360.0);
                        chip(
                            painter,
                            px(to) + Vec2::new(16.0, 18.0),
                            &format!("{}  {:.1}°", format_mm(len), ang),
                        );
                    }
                }
                snap_marker(&s);
                if !self.typed.is_empty() {
                    let label = if self.chain.is_some() {
                        "Length"
                    } else {
                        "Start x,y"
                    };
                    chip(
                        painter,
                        px(s.point) + Vec2::new(16.0, 42.0),
                        &format!("{label}: {}▏  Enter", self.typed),
                    );
                }
            }
            Tool::Measure => {
                if let Some(s) = self.last_snap.filter(|_| cursor.is_some()) {
                    snap_marker(&s);
                }
                let (a, b) = match self.measure {
                    Some((a, Some(b))) => (a, b),
                    Some((a, None)) => match self.last_snap {
                        Some(s) => (a, s.point),
                        None => return,
                    },
                    None => return,
                };
                painter.line_segment([px(a), px(b)], Stroke::new(1.5, accent));
                for p in [a, b] {
                    painter.circle_filled(px(p), 3.0, accent);
                }
                let d = b - a;
                chip(
                    painter,
                    px(b) + Vec2::new(16.0, 18.0),
                    &format!(
                        "{}   Δx {}   Δy {}",
                        format_mm(round_mm(d.length())),
                        format_mm(round_mm(d.x)),
                        format_mm(round_mm(-d.y))
                    ),
                );
            }
            Tool::Door | Tool::Window => {
                let Some(c) = cursor else { return };
                let kind = if self.tool == Tool::Door {
                    OpeningKind::Door
                } else {
                    OpeningKind::Window
                };
                let Some(g) = self.opening_ghost(doc, c, view.px_to_mm(PICK_PX * 3.0), kind) else {
                    return;
                };
                let f = g.frame;
                let (s0, s1) = (
                    g.offset as f64 - g.width as f64 / 2.0,
                    g.offset as f64 + g.width as f64 / 2.0,
                );
                let colour = if g.fits { accent } else { TOKENS.ink_muted };
                let pts: Vec<Pos2> = f.band(s0, s1).into_iter().map(px).collect();
                fill_polygon(painter, &pts, TOKENS.paper);
                painter.add(egui::Shape::closed_line(pts, Stroke::new(1.5, colour)));
                if kind == OpeningKind::Door && g.fits {
                    let side = if g.positive { 1.0 } else { -1.0 };
                    let hinge = f.at(s0, side * f.half);
                    painter.line_segment(
                        [px(hinge), px(hinge + f.n * (side * g.width as f64))],
                        Stroke::new(1.5, colour),
                    );
                }
                let label = if g.fits {
                    format!(
                        "{} wide · {} from the end",
                        format_mm(g.width),
                        format_mm(round_mm(s0))
                    )
                } else {
                    "too short for this opening".to_owned()
                };
                chip(painter, px(c) + Vec2::new(16.0, 18.0), &label);
            }
            Tool::Select => {
                if self.drag.is_some()
                    && let Some(s) = self.last_snap
                    && matches!(self.drag, Some((Drag::Vertex(_), _)))
                {
                    snap_marker(&s);
                }
            }
            Tool::Room => {}
            Tool::Cabinet | Tool::Furniture | Tool::Electrical => {
                self.paint_place_ghost(painter, rect, view, cursor);
            }
        }
    }

    fn typed_target(&self, from: V2, toward: V2) -> Option<V2> {
        let (l, a) = match self.typed.split_once('<') {
            Some((l, a)) => (l, Some(a)),
            None => (self.typed.as_str(), None),
        };
        let len = parse_mm(l)? as f64;
        let dir = match a.and_then(|a| a.trim().parse::<f64>().ok()) {
            Some(deg) => V2::new(deg.to_radians().cos(), -deg.to_radians().sin()),
            None => (toward - from).normalized()?,
        };
        Some(from + dir * len)
    }

    /// One line describing the canvas for screen readers.
    pub fn describe(&self, doc: &DesignDocument) -> String {
        format!(
            "Floor plan: {} walls, {} doors and windows, {} rooms. Tool: {}.",
            doc.walls.len(),
            doc.openings.len(),
            self.rooms().len(),
            self.tool.name()
        )
    }

    pub fn snap_word(&self) -> Option<&'static str> {
        match self.tool {
            Tool::Wall | Tool::Measure => self.last_snap.map(|s| s.kind.word()),
            _ => None,
        }
    }
}

struct Ghost {
    wall: String,
    offset: i64,
    width: i64,
    positive: bool,
    frame: WallFrame,
    fits: bool,
}

fn pw_engine_defaults(kind: OpeningKind) -> (i64, i64, i64) {
    pw_engine::opening_defaults(kind)
}

fn upright(f: WallFrame) -> f32 {
    pw_drawings::upright(f.u.y.atan2(f.u.x)) as f32
}

/// A small white label near the pointer.
fn chip(painter: &egui::Painter, at: Pos2, text: &str) {
    let galley = painter.layout_no_wrap(text.to_owned(), FontId::new(12.5, numbers()), TOKENS.ink);
    let r = Rect::from_min_size(at, galley.size() + Vec2::new(12.0, 6.0));
    painter.rect_filled(r, 4.0, TOKENS.chip);
    painter.rect_stroke(r, 4.0, Stroke::new(1.0, TOKENS.border), egui::StrokeKind::Inside);
    painter.galley(at + Vec2::new(6.0, 3.0), galley, TOKENS.ink);
}
