//! The window: menu bar, tool rail, the plan canvas, the properties panel and the status bar.

use egui::{Button, CentralPanel, Frame, Key, KeyboardShortcut, Margin, Modifiers, Panel, RichText, Ui};
use pw_engine::Session;
use pw_geom::{PointMm, format_mm};
use serde_json::{Value, json};

use crate::canvas::PlanView;
use crate::theme::{self, TOKENS};

const UNDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
const REDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);
const REDO_ALT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);
const FIT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F);

/// Drawing tools, shown now so the layout is real; they switch on in stage 2.
const TOOLS: &[(&str, &str)] = &[
    ("Select", "V"),
    ("Wall", "W"),
    ("Door", "D"),
    ("Window", "N"),
    ("Room", "R"),
    ("Measure", "M"),
];

pub struct PlanwrightApp {
    session: Session,
    view: PlanView,
    hover: Option<PointMm>,
    /// The last command result or error, for the status bar.
    message: Option<(bool, String)>,
    grid_edit: i64,
}

impl PlanwrightApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        let session = Session::new();
        let grid_edit = session.document().meta.grid_size;
        Self {
            session,
            view: PlanView::default(),
            hover: None,
            message: None,
            grid_edit,
        }
    }

    /// The only way the UI changes the design: through an engine command.
    fn run(&mut self, id: &str, params: Value) {
        match self.session.execute(id, &params) {
            Ok(_) => self.message = None,
            Err(e) => self.message = Some((false, e.to_string())),
        }
        self.grid_edit = self.session.document().meta.grid_size;
    }

    fn shortcuts(&mut self, ui: &Ui) {
        // Undo/redo only when no text field has focus, so they never fight a field's own undo.
        if ui.memory(|m| m.focused().is_some()) {
            return;
        }
        if ui.input_mut(|i| i.consume_shortcut(&REDO) || i.consume_shortcut(&REDO_ALT)) {
            if self.session.can_redo() {
                self.run("redo", json!({}));
            }
        } else if ui.input_mut(|i| i.consume_shortcut(&UNDO)) && self.session.can_undo() {
            self.run("undo", json!({}));
        }
        if ui.input_mut(|i| i.consume_shortcut(&FIT)) {
            self.view = PlanView::default();
        }
    }

    fn menu_bar(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.label(
                RichText::new(crate::PRODUCT_NAME)
                    .family(theme::strong())
                    .size(15.0),
            );
            ui.add_space(12.0);
            ui.menu_button("File", |ui| {
                for item in ["New design", "Open…", "Save", "Save as…", "Export…"] {
                    ui.add_enabled(false, Button::new(item))
                        .on_disabled_hover_text("Opening and saving designs arrives in stage 1.");
                }
            });
            ui.menu_button("Edit", |ui| {
                let shortcut = ui.ctx().format_shortcut(&UNDO);
                if ui
                    .add_enabled(
                        self.session.can_undo(),
                        Button::new("Undo").shortcut_text(shortcut),
                    )
                    .clicked()
                {
                    self.run("undo", json!({}));
                }
                let shortcut = ui.ctx().format_shortcut(&REDO);
                if ui
                    .add_enabled(
                        self.session.can_redo(),
                        Button::new("Redo").shortcut_text(shortcut),
                    )
                    .clicked()
                {
                    self.run("redo", json!({}));
                }
            });
            ui.menu_button("View", |ui| {
                if ui.add(Button::new("Fit plan").shortcut_text("F")).clicked() {
                    self.view = PlanView::default();
                }
            });
            ui.menu_button("Help", |ui| {
                ui.label("Pan: drag with the middle or right button, or hold Space and drag.");
                ui.label("Zoom: mouse wheel or pinch. Fit: F or double-click the middle button.");
            });
        });
    }

    fn tool_rail(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.vertical_centered_justified(|ui| {
            for (name, key) in TOOLS {
                ui.add_enabled(false, Button::new(*name).min_size(egui::vec2(0.0, 36.0)))
                    .on_disabled_hover_text(format!("{name} ({key}) arrives in stage 2."));
            }
        });
    }

    fn properties(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.label(RichText::new("Design").family(theme::strong()).size(14.0));
        ui.add_space(6.0);
        let doc = self.session.document();
        let (thick, height) = (doc.meta.default_wall_thickness, doc.meta.default_wall_height);
        egui::Grid::new("design-props")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label("Grid");
                let resp = ui.add(
                    egui::DragValue::new(&mut self.grid_edit)
                        .range(10..=1000)
                        .speed(5)
                        .suffix(" mm"),
                );
                if resp.lost_focus() || resp.drag_stopped() || (resp.changed() && !resp.has_focus()) {
                    let size = self.grid_edit;
                    if size != self.session.document().meta.grid_size {
                        self.run("doc.setGrid", json!({ "size": size }));
                    }
                }
                ui.end_row();
                ui.label("Wall thickness");
                ui.label(RichText::new(format_mm(thick)).family(theme::numbers()));
                ui.end_row();
                ui.label("Wall height");
                ui.label(RichText::new(format_mm(height)).family(theme::numbers()));
                ui.end_row();
            });
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(8.0);
        ui.label(RichText::new("Nothing selected").color(TOKENS.ink_muted));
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
            ui.separator();
            match &self.message {
                Some((false, m)) => ui.colored_label(TOKENS.accent, m),
                _ => ui.label(RichText::new("Stage 0 preview").color(TOKENS.ink_muted)),
            };
        });
    }
}

impl eframe::App for PlanwrightApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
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
            .resizable(true)
            .default_size(260.0)
            .show(ui, |ui| self.properties(ui));
        CentralPanel::no_frame().show(ui, |ui| {
            let grid = self.session.document().meta.grid_size;
            let hover = self.view.show(ui, grid).hover;
            if hover != self.hover {
                // The status bar was drawn before the canvas this frame: draw once more so it is current.
                self.hover = hover;
                ui.ctx().request_repaint();
            }
        });
    }
}
