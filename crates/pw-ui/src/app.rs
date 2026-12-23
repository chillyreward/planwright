//! The window: menu bar, tool rail, the plan canvas, the properties panel and the status bar.

use egui::{Button, CentralPanel, Frame, Key, KeyboardShortcut, Margin, Modifiers, Panel, RichText, Ui};
use pw_engine::Session;
use pw_geom::format_mm;
use serde_json::{Value, json};

use crate::canvas::PlanView;
use crate::editor::{Editor, Tool};
use crate::host::Host;
use crate::theme::{self, TOKENS};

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

pub struct PlanwrightApp {
    session: Session,
    view: PlanView,
    editor: Editor,
    host: Box<dyn Host>,
    hover: Option<pw_geom::PointMm>,
    /// Shown once in the status bar (for example "Restored your last design").
    notice: Option<String>,
    /// A design waiting to be opened once the person confirms losing unsaved changes.
    confirm_discard: Option<Pending>,
    /// The design revision the notice belongs to; any later change hides it.
    notice_revision: u64,
}

enum Pending {
    New,
    Open,
}

impl PlanwrightApp {
    pub fn new(cc: &eframe::CreationContext<'_>, host: Box<dyn Host>) -> Self {
        theme::install(&cc.egui_ctx);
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
        let session_rev = session.revision();
        Self {
            session,
            view: PlanView::default(),
            editor: Editor::default(),
            host,
            hover: None,
            notice,
            confirm_discard: None,
            notice_revision: session_rev,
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
        let title = self.file_name().trim_end_matches(".planwright").to_owned();
        if let Some(r) = self.run("export.svg", json!({ "title": title })) {
            let svg = r["svg"].as_str().unwrap_or_default().to_owned();
            let name = format!("{title}.svg");
            match self.host.deliver(&name, "image/svg+xml", &svg) {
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
        }
    }

    fn poll_files(&mut self) {
        if let Some(result) = self.host.poll_opened() {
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
        let typing = ui.memory(|m| m.focused().is_some());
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
        if !self.editor.drawing() && ui.input_mut(|i| i.consume_shortcut(&FIT)) {
            self.view.request_fit();
        }
        self.editor.keys(ui, &mut self.session);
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
                if ui.add(Button::new("Fit plan").shortcut_text("F")).clicked() {
                    self.view.request_fit();
                }
                let label = if self.editor.snap_on { "Turn snapping off" } else { "Turn snapping on" };
                if ui.add(Button::new(label).shortcut_text("S")).clicked() {
                    self.editor.snap_on = !self.editor.snap_on;
                }
            });
            ui.menu_button("Help", |ui| {
                ui.set_max_width(380.0);
                for line in [
                    "Tools: V select · W wall · D door · N window · R room name · M measure.",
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
                ui.label(RichText::new(format!("{}{dirty}", self.file_name())).color(TOKENS.ink_muted));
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
            Pending::Open => "open another design",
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
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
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
        CentralPanel::no_frame().show(ui, |ui| {
            self.editor.refresh(&self.session);
            let grid = self.session.document().meta.grid_size;
            let bounds = self.editor.bounds();
            let frame = self.view.frame(ui, grid, bounds);
            let desc = self.editor.describe(self.session.document());
            frame
                .response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, &desc));
            self.editor.canvas(ui, &mut self.session, &self.view, &frame);
            if frame.hover != self.hover {
                // The status bar was drawn before the canvas this frame: draw once more so it is current.
                self.hover = frame.hover;
                ui.ctx().request_repaint();
            }
        });
        self.discard_dialog(ui);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if let Ok(text) = self.session.document().to_json() {
            storage.set_string(AUTOSAVE, text);
            storage.set_string(AUTOSAVE_PATH, self.session.path().unwrap_or_default().to_owned());
        }
    }

    fn auto_save_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(5)
    }
}
