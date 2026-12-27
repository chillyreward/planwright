//! The window: menu bar, tool rail, the plan canvas, the properties panel and the status bar.

use egui::{Button, CentralPanel, Frame, Key, KeyboardShortcut, Margin, Modifiers, Panel, RichText, Ui};
use pw_engine::Session;
use pw_geom::format_mm;
use serde_json::{Value, json};

use crate::canvas::PlanView;
use crate::editor::{Editor, Tool};
use crate::host::Host;
use crate::theme::{self, TOKENS};
use crate::view3d::View3d;

const UNDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
const REDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);
const REDO_ALT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);
const SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
const SAVE_AS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::S);
const OPEN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const NEW: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::N);
const FIT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F);

/// Storage keys for the autosave (local storage in the browser, a file on the desktop).
const AUTOSAVE: &str = "planwright.autosave";
const AUTOSAVE_PATH: &str = "planwright.autosave.path";
/// Which views were showing (plan, plan and 3D, or 3D), restored on the next start.
const LAYOUT: &str = "planwright.layout";

/// What the main area shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layout {
    Plan,
    Split,
    Model,
    /// Cut list, sheet layouts and the quote.
    Production,
}

pub struct PlanwrightApp {
    session: Session,
    view: PlanView,
    view3d: View3d,
    layout: Layout,
    editor: Editor,
    host: Box<dyn Host>,
    hover: Option<pw_geom::PointMm>,
    /// Shown once in the status bar (for example "Restored your last design").
    notice: Option<String>,
    /// A design waiting to be opened once the person confirms losing unsaved changes.
    confirm_discard: Option<Pending>,
    /// The design revision the notice belongs to; any later change hides it.
    notice_revision: u64,
    /// The material waiting for the picture being chosen.
    texture_for: Option<String>,
    production: crate::production::ProductionView,
    assist: crate::assist::Assist,
    cloud: crate::cloud::Cloud,
    /// The read-only walkthrough of a shared link: its token, and whether the design arrived.
    viewer: Option<(String, bool)>,
    /// The next file opened is a price list, not a design.
    importing_prices: bool,
}

enum Pending {
    New,
    Open,
    Cloud(crate::cloud::Opened),
}

impl PlanwrightApp {
    pub fn new(cc: &eframe::CreationContext<'_>, mut host: Box<dyn Host>) -> Self {
        theme::install(&cc.egui_ctx);
        host.attach(&cc.egui_ctx);
        let mut session = Session::new();
        let mut notice = None;
        if let Some(storage) = cc.storage
            && let Some(text) = storage.get_string(AUTOSAVE)
            && !text.is_empty()
        {
            let path = storage.get_string(AUTOSAVE_PATH).filter(|p| !p.is_empty());
            if session.open_text(&text, path).is_ok() && !session.document().walls.is_empty() {
                notice = Some("Restored the design from your last session".to_owned());
            }
        }
        let layout = match cc.storage.and_then(|s| s.get_string(LAYOUT)).as_deref() {
            Some("split") => Layout::Split,
            Some("3d") => Layout::Model,
            Some("production") => Layout::Production,
            _ => Layout::Plan,
        };
        let session_rev = session.revision();
        Self {
            session,
            view: PlanView::default(),
            view3d: View3d::default(),
            layout,
            editor: Editor::default(),
            host,
            hover: None,
            notice,
            confirm_discard: None,
            notice_revision: session_rev,
            texture_for: None,
            production: Default::default(),
            assist: {
                let mut a = crate::assist::Assist::default();
                if let Some(url) = cc.storage.and_then(|s| s.get_string(crate::assist::SERVICE_KEY))
                    && !url.is_empty()
                {
                    a.service = url;
                }
                a
            },
            importing_prices: false,
            cloud: {
                let mut c = crate::cloud::Cloud::default();
                c.restore(cc.storage);
                c
            },
            viewer: None,
        }
    }

    /// The read-only walkthrough a share link opens: the shared design, 3D only, nothing editable
    /// and nothing kept in this browser.
    pub fn viewer(cc: &eframe::CreationContext<'_>, host: Box<dyn Host>, token: &str) -> Self {
        let mut app = Self::new(cc, host);
        app.session = Session::new();
        app.layout = Layout::Model;
        app.cloud.auth = None;
        app.cloud.fetch_shared(&cc.egui_ctx, token);
        app.view3d.touch_controls = true;
        app.viewer = Some((token.to_owned(), false));
        app
    }

    /// Where a client starts: in the room with the most cabinets (the kitchen, usually), standing
    /// back from them and facing them; else in the largest room.
    fn start_viewer_walk(&mut self) {
        let doc = self.session.document();
        let rooms = pw_topology::detect_rooms(doc);
        let centres: Vec<pw_geom::Vec2> = doc
            .items
            .values()
            .filter(|i| matches!(i.kind, pw_doc::ItemKind::Cabinet(_)))
            .filter_map(|i| pw_topology::placement::item_frame(doc, i))
            .map(|f| f.at(f.width / 2.0, f.depth / 2.0))
            .collect();
        let best = rooms
            .iter()
            .enumerate()
            .map(|(k, r)| {
                (
                    k,
                    centres
                        .iter()
                        .filter(|c| pw_geom::point_in_polygon(**c, &r.floor))
                        .count(),
                )
            })
            .max_by_key(|(_, n)| *n)
            .filter(|(_, n)| *n > 0);
        let Some((k, _)) = best else {
            self.view3d.walk_in(&rooms, None);
            return;
        };
        let Some(r) = rooms.get(k) else { return };
        let inside: Vec<pw_geom::Vec2> = centres
            .iter()
            .copied()
            .filter(|c| pw_geom::point_in_polygon(*c, &r.floor))
            .collect();
        let n = inside.len().max(1) as f64;
        let target = inside.iter().fold(pw_geom::Vec2::new(0.0, 0.0), |a, c| a + *c) * (1.0 / n);
        // Stand on the far side of the room from the cabinets, so they fill the view.
        let far = r
            .floor
            .iter()
            .max_by(|a, b| (**a - target).length().total_cmp(&(**b - target).length()))
            .copied()
            .unwrap_or(r.label_at);
        let mut at = far + (target - far) * 0.25;
        if !pw_geom::point_in_polygon(at, &r.floor) {
            at = r.label_at;
        }
        let d = target - at;
        self.view3d.walk_at(at.x, at.y, d.y.atan2(d.x) as f32);
    }

    fn viewer_ui(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.cloud.poll(&ctx, &self.session);
        let mut title = None;
        if let Some((_, loaded)) = &mut self.viewer
            && !*loaded
        {
            match self.cloud.shared.take() {
                Some(Ok((name, version, text))) => {
                    if self.session.open_text(&text, None).is_ok() {
                        *loaded = true;
                        self.start_viewer_walk();
                        self.notice = Some(format!("{name} · version {version}"));
                    }
                    title = Some(name);
                }
                Some(Err(e)) => self.notice = Some(e),
                None => {}
            }
        }
        if let Some(t) = title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
                "{t} · {}",
                crate::PRODUCT_NAME
            )));
        }
        let bar = Frame::new()
            .fill(TOKENS.chrome_raised)
            .inner_margin(Margin::symmetric(10, 6));
        let loaded = self.viewer.as_ref().is_some_and(|(_, l)| *l);
        let rooms = pw_topology::detect_rooms(self.session.document());
        Panel::top("viewer-bar").frame(bar).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::PRODUCT_NAME).family(theme::strong()));
                if let Some(n) = &self.notice {
                    ui.label(n);
                }
                ui.label(RichText::new("view only").color(TOKENS.ink_muted));
            });
            if loaded {
                self.view3d.toolbar(ui, &rooms);
            }
        });
        CentralPanel::no_frame().show(ui, |ui| {
            if loaded {
                self.view3d.show(ui, frame, &self.session, &rooms);
            } else {
                ui.centered_and_justified(|ui| {
                    if self.cloud.shared.is_none() && self.notice.is_none() {
                        ui.spinner();
                    } else {
                        ui.label(self.notice.clone().unwrap_or_default());
                    }
                });
            }
        });
    }

    /// Commands from the control channel. Design commands run as if from a menu (one undo step
    /// each); `ui.*` commands drive the window itself.
    fn control(&mut self, ctx: &egui::Context) {
        while let Some(req) = self.host.poll_control() {
            let r = match req.cmd.as_str() {
                "ui.layout" => {
                    let layout = match req.params["layout"].as_str() {
                        Some("plan") => Some(Layout::Plan),
                        Some("split") => Some(Layout::Split),
                        Some("3d") => Some(Layout::Model),
                        Some("production") => Some(Layout::Production),
                        _ => None,
                    };
                    match layout {
                        Some(l) => {
                            self.layout = l;
                            Ok(json!({ "layout": req.params["layout"] }))
                        }
                        None => Err("`layout` is plan, split, 3d or production".to_owned()),
                    }
                }
                "ui.production" => self
                    .production
                    .select(req.params["tab"].as_str().unwrap_or_default())
                    .map(|t| json!({ "tab": t })),
                "ui.screenshot" => {
                    let reply = req.reply;
                    ctx.request_screenshot(move |img| {
                        let [w, h] = img.resolution();
                        let rgba: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
                        let png = pw_engine::render::png_bytes(&pw_mesh::Image {
                            width: w as u32,
                            height: h as u32,
                            rgba,
                        });
                        reply(
                            png.map(|b| json!({ "png": pw_doc::texture::base64_encode(&b), "width": w, "height": h }))
                                .map_err(|e| e.to_string()),
                        );
                    });
                    ctx.request_repaint();
                    continue;
                }
                "ui.suggest" => self.editor.suggest_from_value(&self.session, &req.params),
                _ => {
                    let r = self
                        .session
                        .execute(&req.cmd, &req.params)
                        .map_err(|e| e.to_string());
                    self.editor.invalidate();
                    r
                }
            };
            (req.reply)(r);
            ctx.request_repaint();
        }
    }

    fn notify(&mut self, text: String) {
        self.notice = Some(text);
        self.notice_revision = self.session.revision();
    }

    fn run(&mut self, id: &str, params: Value) -> Option<Value> {
        self.editor.run(&mut self.session, id, params)
    }

    fn file_name(&self) -> String {
        self.session
            .path()
            .and_then(|p| p.rsplit(['/', '\\']).next())
            .map(str::to_owned)
            .unwrap_or_else(|| "Untitled.planwright".into())
    }

    fn save(&mut self, as_new: bool) {
        if self.host.has_paths() {
            let path = match (as_new, self.session.path()) {
                (false, Some(p)) => Some(p.to_owned()),
                _ => self
                    .host
                    .choose_save_path(&self.file_name(), "planwright", "Planwright design"),
            };
            if let Some(path) = path
                && self.run("file.save", json!({ "path": path })).is_some()
            {
                self.notify(format!("Saved {}", self.file_name()));
            }
        } else if let Some(r) = self.run("export.json", json!({})) {
            let text = r["text"].as_str().unwrap_or_default().to_owned();
            match self.host.deliver(&self.file_name(), "application/json", &text) {
                Ok(()) => {
                    self.session.mark_saved();
                    self.notify(format!("Downloaded {}", self.file_name()));
                }
                Err(e) => self.editor.message = Some((false, e)),
            }
        }
    }

    fn export_svg(&mut self) {
        self.export("export.svg", "svg", "svg", "image/svg+xml", "");
    }

    /// Runs an export command and hands the file to the platform (a save dialog or a download).
    /// Every export is text: SVG, an ASCII PDF, DXF and glTF with its data embedded.
    fn export(&mut self, cmd: &str, key: &str, ext: &str, mime: &str, suffix: &str) {
        let title = self.file_name().trim_end_matches(".planwright").to_owned();
        self.export_with(
            cmd,
            json!({ "title": title }),
            key,
            &format!("{title}{suffix}.{ext}"),
            mime,
        );
    }

    fn export_with(&mut self, cmd: &str, params: serde_json::Value, key: &str, name: &str, mime: &str) {
        if let Some(r) = self.run(cmd, params) {
            let text = r[key].as_str().unwrap_or_default().to_owned();
            let name = name.to_owned();
            match self.host.deliver(&name, mime, &text) {
                Ok(()) => self.notify(format!("Exported {name}")),
                Err(e) => self.editor.message = Some((false, e)),
            }
        }
    }

    fn request(&mut self, what: Pending) {
        if self.session.is_dirty() && !self.session.document().walls.is_empty() {
            self.confirm_discard = Some(what);
        } else {
            self.act(what);
        }
    }

    fn act(&mut self, what: Pending) {
        match what {
            Pending::New => {
                self.run("doc.new", json!({}));
                self.editor = Editor::default();
                self.view.request_fit();
            }
            Pending::Open => self.host.choose_open(),
            Pending::Cloud(o) => match self.session.open_text(&o.text, None) {
                Ok(_) => {
                    self.session.mark_saved();
                    self.editor = Editor::default();
                    self.view.request_fit();
                    self.notify(format!("Opened {} from the cloud", o.name));
                }
                Err(e) => self.editor.message = Some((false, e.to_string())),
            },
        }
    }

    fn poll_files(&mut self) {
        if let Some(result) = self.host.poll_opened() {
            if std::mem::take(&mut self.importing_prices) {
                match result.and_then(|o| {
                    serde_json::from_str::<serde_json::Value>(&o.text)
                        .map_err(|e| format!("{} is not a price list: {e}", o.name))
                }) {
                    Ok(list) => {
                        if self.run("price.import", json!({ "list": list })).is_some() {
                            self.notify("Price list replaced".to_owned());
                        }
                    }
                    Err(e) => self.editor.message = Some((false, e)),
                }
                return;
            }
            match result {
                Ok(opened) => {
                    let name = opened.path.clone().unwrap_or(opened.name.clone());
                    match self.session.open_text(&opened.text, Some(name)) {
                        Ok(notes) => {
                            self.editor = Editor::default();
                            self.view.request_fit();
                            self.notify(if notes.is_empty() {
                                format!("Opened {}", opened.name)
                            } else {
                                format!(
                                    "Opened {} and fixed {} problem(s): {}",
                                    opened.name,
                                    notes.len(),
                                    notes.join("; ")
                                )
                            });
                        }
                        Err(e) => {
                            self.editor.message =
                                Some((false, format!("Could not open {}: {e}", opened.name)))
                        }
                    }
                }
                Err(e) => self.editor.message = Some((false, e)),
            }
        }
    }

    fn shortcuts(&mut self, ui: &Ui) {
        // The 3D view takes keyboard focus to walk; it is not a text field, so undo still works.
        let in_3d = self.view3d.has_focus(ui);
        let typing = ui.memory(|m| m.focused().is_some()) && !in_3d;
        if ui.input_mut(|i| i.consume_shortcut(&SAVE_AS)) {
            self.save(true);
        } else if ui.input_mut(|i| i.consume_shortcut(&SAVE)) {
            self.save(false);
        }
        if ui.input_mut(|i| i.consume_shortcut(&OPEN)) {
            self.request(Pending::Open);
        }
        if ui.input_mut(|i| i.consume_shortcut(&NEW)) {
            self.request(Pending::New);
        }
        // Undo/redo only when no text field has focus, so they never fight a field's own undo.
        if typing {
            return;
        }
        if ui.input_mut(|i| i.consume_shortcut(&REDO) || i.consume_shortcut(&REDO_ALT)) {
            if self.session.can_redo() {
                self.run("redo", json!({}));
            }
        } else if ui.input_mut(|i| i.consume_shortcut(&UNDO)) && self.session.can_undo() {
            self.run("undo", json!({}));
        }
        if in_3d || self.layout == Layout::Model {
            return;
        }
        if !self.editor.drawing() && ui.input_mut(|i| i.consume_shortcut(&FIT)) {
            self.view.request_fit();
        }
        self.editor.keys(ui, &mut self.session);
    }

    fn plan_canvas(&mut self, ui: &mut Ui) {
        let grid = self.session.document().meta.grid_size;
        let bounds = self.editor.bounds();
        let frame = self.view.frame(ui, grid, bounds);
        let desc = self.editor.describe(self.session.document());
        frame
            .response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, &desc));
        self.editor.canvas(ui, &mut self.session, &self.view, &frame);
        if let Some(wk) = self.view3d.walker() {
            // Where the walker stands in the 3D view, and which way they look.
            let painter = ui.painter_at(frame.rect);
            let at = self.view.to_screen(frame.rect, pw_geom::Vec2::new(wk.x, wk.y));
            let f = wk.facing();
            for side in [-0.5_f64, 0.5] {
                let (s, c) = side.sin_cos();
                let d = pw_geom::Vec2::new(f.x * c - f.y * s, f.x * s + f.y * c);
                let tip = at + egui::vec2(d.x as f32, d.y as f32) * 34.0;
                painter.line_segment([at, tip], egui::Stroke::new(1.5, TOKENS.accent));
            }
            painter.circle(
                at,
                6.0,
                TOKENS.accent,
                egui::Stroke::new(2.0, TOKENS.chrome_raised),
            );
        }
        if frame.hover != self.hover {
            // The status bar was drawn before the canvas this frame: draw once more so it is current.
            self.hover = frame.hover;
            ui.ctx().request_repaint();
        }
    }

    fn menu_bar(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.label(RichText::new(crate::PRODUCT_NAME).family(theme::strong()).size(15.0));
            ui.add_space(12.0);
            ui.menu_button("File", |ui| {
                let sc = |s: &KeyboardShortcut| ui.ctx().format_shortcut(s);
                let (new, open, save, save_as) = (sc(&NEW), sc(&OPEN), sc(&SAVE), sc(&SAVE_AS));
                if ui.add(Button::new("New design").shortcut_text(new)).clicked() {
                    self.request(Pending::New);
                }
                if ui.add(Button::new("Open…").shortcut_text(open)).clicked() {
                    self.request(Pending::Open);
                }
                let save_label = if self.host.has_paths() { "Save" } else { "Download design" };
                if ui.add(Button::new(save_label).shortcut_text(save)).clicked() {
                    self.save(false);
                }
                if self.host.has_paths() && ui.add(Button::new("Save as…").shortcut_text(save_as)).clicked() {
                    self.save(true);
                }
                ui.separator();
                if ui.button("Export plan as SVG").clicked() {
                    self.export_svg();
                }
                if ui
                    .button("Export drawing set (PDF)")
                    .on_hover_text("A3 sheets: plan, electrical layout and an elevation of every wall with cabinets or electrical points")
                    .clicked()
                {
                    self.export("export.pdf", "pdf", "pdf", "application/pdf", " drawings");
                }
                if ui
                    .button("Export drawings for CAD (DXF)")
                    .on_hover_text("The same drawings at 1:1 in millimetres, on named layers")
                    .clicked()
                {
                    self.export("export.dxf", "dxf", "dxf", "application/dxf", " drawings");
                }
                if ui
                    .button("Export 3D model (glTF)")
                    .on_hover_text("Opens in Blender, SketchUp importers and most 3D viewers")
                    .clicked()
                {
                    self.export("export.gltf", "gltf", "gltf", "model/gltf+json", "");
                }
            });
            ui.menu_button("Edit", |ui| {
                let shortcut = ui.ctx().format_shortcut(&UNDO);
                if ui.add_enabled(self.session.can_undo(), Button::new("Undo").shortcut_text(shortcut)).clicked() {
                    self.run("undo", json!({}));
                }
                let shortcut = ui.ctx().format_shortcut(&REDO);
                if ui.add_enabled(self.session.can_redo(), Button::new("Redo").shortcut_text(shortcut)).clicked() {
                    self.run("redo", json!({}));
                }
                ui.separator();
                let has_sel = self.editor.selection != crate::editor::Selection::None;
                if ui.add_enabled(has_sel, Button::new("Delete").shortcut_text("Del")).clicked() {
                    self.editor.delete_selection(&mut self.session);
                }
            });
            ui.menu_button("View", |ui| {
                for (l, label) in [(Layout::Plan, "Plan"), (Layout::Split, "Plan and 3D"), (Layout::Model, "3D"), (Layout::Production, "Cut list and quote")] {
                    if ui.radio(self.layout == l, label).clicked() {
                        self.layout = l;
                    }
                }
                ui.separator();
                if ui.add(Button::new("Fit plan").shortcut_text("F")).clicked() {
                    self.view.request_fit();
                }
                let label = if self.editor.snap_on { "Turn snapping off" } else { "Turn snapping on" };
                if ui.add(Button::new(label).shortcut_text("S")).clicked() {
                    self.editor.snap_on = !self.editor.snap_on;
                }
                if ui.checkbox(&mut self.editor.show_electrical, "Electrical points on the plan").changed() {
                    self.editor.invalidate();
                }
            });
            ui.add_space(16.0);
            ui.separator();
            for (l, label, tip) in [
                (Layout::Plan, "Plan", "Draw and edit the floor plan"),
                (Layout::Split, "Plan + 3D", "Edit the plan and see the model update beside it"),
                (Layout::Model, "3D", "Look at and walk through the model"),
                (Layout::Production, "Cut list & quote", "Cut list, sheet layouts, bill of materials and the quote"),
            ] {
                if ui.selectable_label(self.layout == l, label).on_hover_text(tip).clicked() {
                    self.layout = l;
                }
            }
            ui.menu_button("Cloud", |ui| {
                self.cloud.menu(ui, &self.session);
            });
            ui.menu_button("Assist", |ui| {
                self.assist
                    .menu(ui, &mut self.session, &mut self.editor, self.host.as_mut());
            });
            ui.separator();
            ui.menu_button("Help", |ui| {
                ui.set_max_width(380.0);
                for line in [
                    "Tools: V select · W wall · D door · N window · R room name · K cabinet · U furniture · E electrical · M measure.",
                    "Cabinets: pick a type and width, then click along a wall on the side it stands. Select a wall to fill it with cabinets or fit worktops. Select a cabinet to type its sizes; the units after it move along.",
                    "Walls: click corner to corner. Type a length and press Enter for an exact wall (3450, 3.45m, or 3450<90 for an angle). Double-click or Esc ends the run.",
                    "Snapping finds corners, midpoints, walls, 15° steps and the grid. Hold Alt to place freely; S turns snapping off.",
                    "Edit: drag corners, walls, doors and windows. Arrow keys nudge by 10 mm (Shift: one grid step). Double-click a wall to type its length.",
                    "Pan: drag with the middle or right button, or hold Space and drag. Zoom: wheel or pinch. F fits the plan.",
                    "Your design is kept in this browser or on this computer between sessions; use File to save a copy.",
                ] {
                    ui.label(line);
                    ui.add_space(4.0);
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let dirty = if self.session.is_dirty() { " ·  unsaved changes" } else { "" };
                let name = self.cloud.caption().unwrap_or_else(|| self.file_name());
                ui.label(RichText::new(format!("{name}{dirty}")).color(TOKENS.ink_muted));
            });
        });
    }

    fn tool_rail(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.vertical_centered_justified(|ui| {
            for t in Tool::ALL {
                let selected = self.editor.tool == t;
                let label = RichText::new(t.name());
                let label = if selected {
                    label.family(theme::strong())
                } else {
                    label
                };
                let resp = ui
                    .add(Button::selectable(selected, label).min_size(egui::vec2(0.0, 40.0)))
                    .on_hover_text(format!("{} ({})", t.name(), t.key_label()));
                if resp.clicked() {
                    self.editor.set_tool(t);
                    // The tools draw on the plan: picking one while only the 3D view shows brings
                    // the plan back beside it.
                    if matches!(self.layout, Layout::Model | Layout::Production) {
                        self.layout = Layout::Split;
                    }
                }
            }
            ui.add_space(12.0);
            ui.separator();
            ui.add_space(4.0);
            ui.checkbox(&mut self.editor.snap_on, "Snap")
                .on_hover_text("Snap to corners, walls, angles and the grid (S)");
        });
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let pos = match self.hover {
                Some(p) => format!("x {}   y {}", format_mm(p.x), format_mm(p.y)),
                None => "x —   y —".to_owned(),
            };
            ui.label(RichText::new(pos).family(theme::numbers()));
            ui.separator();
            // The drawing scale 1:N, taking a screen pixel as 1/96 inch (0.2646 mm).
            let one_to = ((96.0 / 25.4) / self.view.scale()).round();
            ui.label(RichText::new(format!("1:{one_to}")).family(theme::numbers()));
            if let Some(w) = self.editor.snap_word() {
                ui.separator();
                ui.label(RichText::new(format!("snap: {w}")).color(TOKENS.ink_muted));
            }
            ui.separator();
            let notice = self
                .notice
                .as_ref()
                .filter(|_| self.session.revision() == self.notice_revision);
            match (&self.editor.message, notice) {
                (Some((false, m)), _) => {
                    ui.colored_label(TOKENS.accent, m);
                }
                (_, Some(n)) => {
                    ui.label(n);
                }
                _ => {
                    ui.label(
                        RichText::new(self.editor.tool.hint(self.editor.drawing())).color(TOKENS.ink_muted),
                    );
                }
            }
        });
    }

    fn discard_dialog(&mut self, ui: &mut Ui) {
        let Some(what) = &self.confirm_discard else { return };
        let action = match what {
            Pending::New => "start a new design",
            Pending::Open | Pending::Cloud(_) => "open another design",
        };
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("discard")).show(ui.ctx(), |ui| {
            ui.set_max_width(360.0);
            ui.label(
                RichText::new("Unsaved changes")
                    .family(theme::strong())
                    .size(15.0),
            );
            ui.add_space(6.0);
            ui.label(format!(
                "This design has changes that are not saved to a file. Save a copy before you {action}?"
            ));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Save a copy").clicked() {
                    choice = Some(1);
                }
                if ui.button("Don't save").clicked() {
                    choice = Some(2);
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    choice = Some(0);
                }
            });
        });
        if let Some(c) = choice
            && let Some(what) = self.confirm_discard.take()
        {
            if c == 1 {
                self.save(false);
            }
            if c != 0 {
                self.act(what);
            }
        }
    }
}

impl eframe::App for PlanwrightApp {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        if self.viewer.is_some() {
            self.viewer_ui(ui, frame);
            return;
        }
        self.control(&ui.ctx().clone());
        self.cloud.windows(&ui.ctx().clone(), &self.session);
        if std::mem::take(&mut self.cloud.just_saved) {
            self.session.mark_saved();
        }
        if let Some(o) = self.cloud.opened.take() {
            self.request(Pending::Cloud(o));
        }
        if let Some(m) = self.cloud.take_message() {
            self.editor.message = Some(m);
        }
        self.poll_files();
        self.shortcuts(ui);
        let bar = Frame::new()
            .fill(TOKENS.chrome_raised)
            .inner_margin(Margin::symmetric(10, 6));
        let side = Frame::new()
            .fill(TOKENS.chrome)
            .inner_margin(Margin::symmetric(10, 6));
        Panel::top("menu").frame(bar).show(ui, |ui| self.menu_bar(ui));
        Panel::bottom("status")
            .frame(bar)
            .show(ui, |ui| self.status_bar(ui));
        self.assist
            .show(ui, &mut self.session, &mut self.editor, self.host.as_mut());
        if self.assist.has_bar(&self.editor) {
            Panel::top("suggestion").frame(bar).show(ui, |ui| {
                self.assist
                    .suggestion_bar(ui, &mut self.session, &mut self.editor)
            });
        }
        Panel::left("tools")
            .frame(side)
            .exact_size(104.0)
            .show(ui, |ui| self.tool_rail(ui));
        Panel::right("properties")
            .frame(side)
            .resizable(false)
            .exact_size(288.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    crate::props::panel(ui, &mut self.session, &mut self.editor)
                });
            });
        if let Some(m) = self.editor.texture_request.take() {
            self.texture_for = Some(m);
            self.host.choose_image();
        }
        if let Some(picked) = self.host.poll_image() {
            match (picked, self.texture_for.take()) {
                (Ok((name, bytes)), Some(m)) => match pw_doc::texture::data_url(&bytes) {
                    Ok(url) => {
                        let size = self
                            .session
                            .document()
                            .materials
                            .get(&m)
                            .and_then(|d| d.texture.as_ref().map(|t| t.size))
                            .unwrap_or([600, 600]);
                        if self
                            .run(
                                "material.update",
                                serde_json::json!({ "material": m, "texture": { "image": url, "size": size } }),
                            )
                            .is_some()
                        {
                            self.notify(format!("{name} is now the texture of {m}"));
                        }
                    }
                    Err(e) => self.editor.message = Some((false, format!("{name}: {e}"))),
                },
                (Err(e), _) => self.editor.message = Some((false, e)),
                (Ok(_), None) => {}
            }
        }
        if let Some(x) = self.editor.export_request.take() {
            let title = self.file_name().trim_end_matches(".planwright").to_owned();
            let name = format!("{title} {}.{}", x.name, x.ext);
            self.export_with(x.command, x.params, x.key, &name, x.mime);
        }
        if std::mem::take(&mut self.editor.price_import_request) {
            self.importing_prices = true;
            self.host.choose_open();
        }
        if self.layout == Layout::Production {
            CentralPanel::default()
                .frame(
                    Frame::new()
                        .fill(TOKENS.paper)
                        .inner_margin(Margin::symmetric(16, 10)),
                )
                .show(ui, |ui| {
                    self.editor.refresh(&self.session);
                    self.hover = None;
                    self.production.show(ui, &mut self.session, &mut self.editor);
                });
            self.discard_dialog(ui);
            return;
        }
        CentralPanel::no_frame().show(ui, |ui| {
            self.editor.refresh(&self.session);
            let full = ui.available_rect_before_wrap();
            let half = full.width() / 2.0;
            let (plan, model) = match self.layout {
                Layout::Production => (None, None),
                Layout::Plan => (Some(full), None),
                Layout::Model => (None, Some(full)),
                Layout::Split => (
                    Some(egui::Rect::from_min_max(
                        full.min,
                        egui::pos2(full.min.x + half - 0.5, full.max.y),
                    )),
                    Some(egui::Rect::from_min_max(
                        egui::pos2(full.min.x + half + 0.5, full.min.y),
                        full.max,
                    )),
                ),
            };
            if let Some(r) = plan {
                ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| self.plan_canvas(ui));
            } else {
                self.hover = None;
            }
            if let Some(r) = model {
                if plan.is_some() {
                    ui.painter()
                        .vline(r.min.x - 0.5, r.y_range(), egui::Stroke::new(1.0, TOKENS.border));
                }
                let rooms = self.editor.rooms().to_vec();
                ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    Frame::new()
                        .fill(TOKENS.chrome_raised)
                        .inner_margin(Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            self.view3d.toolbar(ui, &rooms);
                        });
                    self.view3d.show(ui, frame, &self.session, &rooms);
                });
            }
        });
        self.discard_dialog(ui);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if self.viewer.is_some() {
            // A shared walkthrough leaves nothing behind in the client's browser.
            return;
        }
        self.cloud.persist(storage);
        if let Ok(text) = self.session.document().to_json() {
            storage.set_string(AUTOSAVE, text);
            storage.set_string(AUTOSAVE_PATH, self.session.path().unwrap_or_default().to_owned());
        }
        let layout = match self.layout {
            Layout::Plan => "plan",
            Layout::Split => "split",
            Layout::Model => "3d",
            Layout::Production => "production",
        };
        storage.set_string(LAYOUT, layout.to_owned());
        storage.set_string(crate::assist::SERVICE_KEY, self.assist.service.clone());
    }

    fn auto_save_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(5)
    }
}
