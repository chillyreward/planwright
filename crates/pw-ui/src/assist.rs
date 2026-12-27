//! The Assist menu (stage 7): read a floor plan from a photo, scan or PDF; lay out a room from a
//! description; suggest electrical points from rules; make a photo render.
//!
//! Plans and layouts come from the AI service (`services/ai`, run beside the app). Every answer is
//! a list of engine commands, shown as a suggestion on the plan; nothing changes until the
//! designer presses Apply, and then it is one undo step. Electrical suggestions and photo renders
//! run in the app itself and need no service.

use std::sync::{Arc, Mutex};

use egui::{Id, RichText, TextureHandle, Ui};
use pw_engine::Session;
use serde_json::{Value, json};

use crate::editor::Editor;
use crate::host::Host;
use crate::theme::{self, TOKENS};

/// Where the AI service listens unless the designer changes it.
pub const DEFAULT_SERVICE: &str = "http://127.0.0.1:8765";
pub const SERVICE_KEY: &str = "planwright.assist.service";

type Inbox = Arc<Mutex<Option<Result<Value, String>>>>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    Plan,
    Layout,
    Health,
}

pub struct Assist {
    pub service: String,
    service_draft: String,
    settings_open: bool,
    /// The service's last health answer: provider and whether a model is set up.
    health: Option<Result<String, String>>,
    waiting: Option<(Asked, Inbox, String)>,
    /// The plan import dialog: the file read, and the length the designer knows.
    plan_file: Option<(String, Vec<u8>)>,
    known_length: String,
    layout_open: bool,
    layout_text: String,
    photo: Option<PhotoRender>,
}

impl Default for Assist {
    fn default() -> Self {
        Self {
            service: DEFAULT_SERVICE.into(),
            service_draft: DEFAULT_SERVICE.into(),
            settings_open: false,
            health: None,
            waiting: None,
            plan_file: None,
            known_length: String::new(),
            layout_open: false,
            layout_text: String::new(),
            photo: None,
        }
    }
}

fn post(url: String, body: &Value, ctx: &egui::Context) -> Inbox {
    let inbox: Inbox = Arc::new(Mutex::new(None));
    let out = inbox.clone();
    let ctx = ctx.clone();
    let mut req = ehttp::Request::post(url, body.to_string().into_bytes());
    req.headers.insert("Content-Type", "application/json");
    ehttp::fetch(req, move |r| {
        let v = match r {
            Ok(resp) if resp.ok => serde_json::from_slice::<Value>(&resp.bytes)
                .map_err(|e| format!("the service answered something that is not JSON: {e}")),
            Ok(resp) => Err(serde_json::from_slice::<Value>(&resp.bytes)
                .ok()
                .and_then(|v| v["detail"].as_str().map(str::to_owned))
                .unwrap_or_else(|| format!("the service said {} {}", resp.status, resp.status_text))),
            Err(e) => Err(format!(
                "cannot reach the assistant service ({e}). Start it with `planwright-ai` (see services/ai/README.md) or change its address under Assist › Service."
            )),
        };
        if let Ok(mut g) = out.lock() {
            *g = Some(v);
        }
        ctx.request_repaint();
    });
    inbox
}

fn get(url: String, ctx: &egui::Context) -> Inbox {
    let inbox: Inbox = Arc::new(Mutex::new(None));
    let out = inbox.clone();
    let ctx = ctx.clone();
    ehttp::fetch(ehttp::Request::get(url), move |r| {
        let v = match r {
            Ok(resp) if resp.ok => serde_json::from_slice::<Value>(&resp.bytes).map_err(|e| e.to_string()),
            Ok(resp) => Err(format!("{} {}", resp.status, resp.status_text)),
            Err(e) => Err(e),
        };
        if let Ok(mut g) = out.lock() {
            *g = Some(v);
        }
        ctx.request_repaint();
    });
    inbox
}

impl Assist {
    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.service.trim_end_matches('/'))
    }

    pub fn menu(&mut self, ui: &mut Ui, session: &mut Session, ed: &mut Editor, host: &mut dyn Host) {
        let busy = self.waiting.is_some();
        if ui
            .add_enabled(!busy, egui::Button::new("Plan from a photo, scan or PDF…"))
            .on_hover_text("Reads walls from a picture or a CAD PDF; you check them before anything changes")
            .clicked()
        {
            host.choose_plan();
            ui.close();
        }
        if ui
            .add_enabled(!busy, egui::Button::new("Lay out from a description…"))
            .on_hover_text("\"L-shaped kitchen 3600 by 2800, sink under the window\"")
            .clicked()
        {
            self.layout_open = true;
            ui.close();
        }
        if ui
            .button("Suggest electrical points")
            .on_hover_text(
                "Sockets, cooker units, lights and switches from the rules; nothing changes until you apply",
            )
            .clicked()
        {
            match session.execute("electrical.suggest", &json!({})) {
                Ok(v) => {
                    let steps = v["steps"].clone();
                    let mut notes: Vec<Value> = v["notes"].as_array().cloned().unwrap_or_default();
                    notes.push(json!("The rules are examples (spacing, heights): check them against the regulations you work to."));
                    let _ = ed.suggest_from_value(
                        session,
                        &json!({ "title": "Electrical points", "source": "electrical rules", "steps": steps, "notes": notes }),
                    );
                    ed.show_electrical = true;
                    ed.invalidate();
                }
                Err(e) => ed.message = Some((false, e.to_string())),
            }
            ui.close();
        }
        ui.separator();
        if ui.button("Photo render…").clicked() {
            self.photo = Some(PhotoRender::default());
            ui.close();
        }
        ui.separator();
        if ui.button("Service…").clicked() {
            self.settings_open = true;
            self.service_draft = self.service.clone();
            self.waiting = Some((
                Asked::Health,
                get(self.url("/v1/health"), ui.ctx()),
                String::new(),
            ));
            ui.close();
        }
    }

    /// Dialogs, answers from the service, and the suggestion bar.
    pub fn show(&mut self, ui: &mut Ui, session: &mut Session, ed: &mut Editor, host: &mut dyn Host) {
        let ctx = ui.ctx().clone();
        if let Some(picked) = host.poll_plan() {
            match picked {
                Ok(f) => self.plan_file = Some(f),
                Err(e) => ed.message = Some((false, e)),
            }
        }
        // An answer from the service.
        let done = self
            .waiting
            .as_ref()
            .and_then(|(_, inbox, _)| inbox.lock().ok().and_then(|mut g| g.take()));
        if let Some(answer) = done
            && let Some((asked, _, what)) = self.waiting.take()
        {
            match (asked, answer) {
                (Asked::Health, Ok(v)) => {
                    self.health = Some(Ok(format!(
                        "Connected. {}",
                        v["summary"].as_str().unwrap_or("The service is running.")
                    )))
                }
                (Asked::Health, Err(e)) => self.health = Some(Err(e)),
                (_, Ok(v)) => {
                    let _ = ed.suggest_from_value(
                        session,
                        &json!({
                            "title": v["title"].as_str().unwrap_or(&what),
                            "source": v["source"].as_str().unwrap_or("assistant"),
                            "steps": v["steps"],
                            "notes": v["notes"],
                        }),
                    );
                    ed.invalidate();
                }
                (_, Err(e)) => ed.message = Some((false, e)),
            }
        }
        if self.waiting.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }

        // Plan import: one question first (a length the designer knows sets the scale).
        let mut send_plan = None;
        if let Some((name, _)) = &self.plan_file {
            let mut open = true;
            egui::Window::new("Read a floor plan")
                .id(Id::unique("assist-plan"))
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    ui.label(format!("File: {name}"));
                    ui.add_space(4.0);
                    ui.label("The length of the longest wall, if you know it (mm). Without it, a PDF uses its own scale and a photo is read at 10 mm per pixel; you can correct lengths afterwards.");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.known_length)
                                .desired_width(120.0)
                                .hint_text("e.g. 5600"),
                        );
                        ui.label("mm");
                    });
                    ui.add_space(6.0);
                    if ui.button("Read walls").clicked() {
                        send_plan = Some(());
                    }
                });
            if !open {
                self.plan_file = None;
            }
        }
        if send_plan.is_some()
            && let Some((name, bytes)) = self.plan_file.take()
        {
            let known = crate::widgets::parse_mm(&self.known_length);
            let body = json!({
                "filename": name,
                "data": pw_doc::texture::base64_encode(&bytes),
                "knownLengthMm": known,
                "thickness": session.document().meta.default_wall_thickness,
                "height": session.document().meta.default_wall_height,
            });
            self.waiting = Some((
                Asked::Plan,
                post(self.url("/v1/plan/import"), &body, &ctx),
                format!("Plan from {name}"),
            ));
        }

        let mut send_layout = false;
        if self.layout_open {
            let mut open = true;
            egui::Window::new("Lay out from a description")
                .id(Id::unique("assist-layout"))
                .collapsible(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    ui.label("Describe the room. Sizes in mm or metres; say where the window, door, sink, hob and tall units go.");
                    ui.add(
                        egui::TextEdit::multiline(&mut self.layout_text)
                            .desired_rows(4)
                            .desired_width(420.0)
                            .hint_text("L-shaped kitchen 3600 x 2800, window on the long wall with the sink under it, hob on the short wall, fridge at the end, wall units"),
                    );
                    if ui
                        .add_enabled(!self.layout_text.trim().is_empty(), egui::Button::new("Lay it out"))
                        .clicked()
                    {
                        send_layout = true;
                    }
                });
            self.layout_open = open && !send_layout;
        }
        if send_layout {
            let design = serde_json::to_value(session.document()).unwrap_or(Value::Null);
            let body = json!({ "text": self.layout_text, "design": design });
            self.waiting = Some((
                Asked::Layout,
                post(self.url("/v1/layout/from-text"), &body, &ctx),
                "Layout".into(),
            ));
        }

        if self.settings_open {
            let mut open = true;
            let mut check = false;
            egui::Window::new("Assistant service")
                .id(Id::unique("assist-service"))
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    ui.label("Reading plans and descriptions runs in a separate service on this computer or your network. Electrical suggestions and photo renders need none.");
                    ui.horizontal(|ui| {
                        ui.label("Address");
                        ui.add(egui::TextEdit::singleline(&mut self.service_draft).desired_width(260.0));
                    });
                    if ui.button("Use and check").clicked() {
                        check = true;
                    }
                    match &self.health {
                        Some(Ok(t)) => {
                            ui.label(RichText::new(t).color(TOKENS.ink));
                        }
                        Some(Err(e)) => {
                            ui.label(RichText::new(format!("⚠ {e}")).color(TOKENS.danger));
                        }
                        None => {
                            ui.label(RichText::new("Checking…").color(TOKENS.ink_muted));
                        }
                    }
                });
            self.settings_open = open;
            if check {
                self.service = self.service_draft.trim().to_owned();
                self.health = None;
                self.waiting = Some((Asked::Health, get(self.url("/v1/health"), &ctx), String::new()));
            }
        }

        if let Some(p) = &mut self.photo
            && !p.show(&ctx, session, host)
        {
            self.photo = None;
        }
    }

    /// The bar above the plan while something waits: what it would change, Apply and Discard.
    pub fn suggestion_bar(&mut self, ui: &mut Ui, session: &mut Session, ed: &mut Editor) {
        if let Some((asked, _, what)) = &self.waiting
            && *asked != Asked::Health
        {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("{what}: the assistant is working…"));
            });
            return;
        }
        let Some(s) = &ed.suggestion else { return };
        let (mut apply, mut discard) = (false, false);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&s.title).family(theme::strong()));
            ui.label(RichText::new(format!("from {}", s.source)).color(TOKENS.ink_muted));
            match &s.preview {
                Ok(_) => {
                    ui.label(format!("· {}", s.counts));
                    if ui
                        .button(RichText::new("Apply").color(TOKENS.accent))
                        .on_hover_text("One change: Undo takes all of it back")
                        .clicked()
                    {
                        apply = true;
                    }
                }
                Err(e) => {
                    ui.label(RichText::new(format!("⚠ cannot apply: {e}")).color(TOKENS.danger));
                }
            }
            if ui.button("Discard").clicked() {
                discard = true;
            }
        });
        if !s.notes.is_empty() {
            egui::CollapsingHeader::new(format!("Notes ({})", s.notes.len()))
                .id_salt("suggestion-notes")
                .show(ui, |ui| {
                    for n in &s.notes {
                        ui.label(RichText::new(n).color(TOKENS.ink_muted));
                    }
                });
        }
        if apply {
            ed.apply_suggestion(session);
        }
        if discard {
            ed.suggestion = None;
        }
    }

    pub fn has_bar(&self, ed: &Editor) -> bool {
        ed.suggestion.is_some() || self.waiting.as_ref().is_some_and(|(a, _, _)| *a != Asked::Health)
    }
}

/// The photo render window: a path-traced picture of the current 3D view or a walkthrough point,
/// getting cleaner pass by pass.
pub struct PhotoRender {
    size: (u32, u32),
    target: u32,
    walk: bool,
    running: Option<Running>,
    texture: Option<TextureHandle>,
    last: Option<pw_mesh::Image>,
    error: Option<String>,
}

impl Default for PhotoRender {
    fn default() -> Self {
        Self {
            size: (960, 600),
            target: 64,
            walk: false,
            running: None,
            texture: None,
            last: None,
            error: None,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct Running {
    shared: Arc<Mutex<(u32, Option<pw_mesh::Image>, bool)>>,
}

#[cfg(target_arch = "wasm32")]
struct Running {
    prog: pw_mesh::Progressive,
    target: u32,
}

impl PhotoRender {
    fn start(&mut self, session: &Session, ctx: &egui::Context) {
        let (w, h) = self.size;
        let mut p = json!({ "width": w, "height": h });
        if self.walk {
            // Stand in the middle of the largest room, looking along its longer side.
            let rooms = pw_topology::detect_rooms(session.document());
            if let Some(r) = rooms.iter().max_by(|a, b| a.area_mm2.total_cmp(&b.area_mm2)) {
                let c = r.label_at;
                p["walk"] = json!({ "x": c.x, "y": c.y, "yaw": 0.0 });
            }
        } else {
            p["view"] = json!({ "yaw": 35.0, "pitch": -35.0 });
        }
        let (scene, camera, lamps) = match pw_engine::render::scene_and_camera(session, &p, w, h) {
            Ok(x) => x,
            Err(e) => {
                self.error = Some(e.to_string());
                return;
            }
        };
        self.error = None;
        let tracer = pw_mesh::Tracer::new(&scene, lamps, pw_mesh::TraceSettings::default());
        let prog = pw_mesh::Progressive::new(tracer, camera, w, h);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let shared = Arc::new(Mutex::new((0u32, None, false)));
            let out = shared.clone();
            let target = self.target;
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let mut prog = prog;
                while prog.samples < target {
                    if out.lock().map(|g| g.2).unwrap_or(true) {
                        return;
                    }
                    prog.pass();
                    // Denoise the picture shown; the last one is the final.
                    let img = prog.image(true);
                    if let Ok(mut g) = out.lock() {
                        g.0 = prog.samples;
                        g.1 = Some(img);
                    }
                    ctx.request_repaint();
                }
            });
            self.running = Some(Running { shared });
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = ctx;
            self.running = Some(Running {
                prog,
                target: self.target,
            });
        }
    }

    /// Returns false when the window was closed.
    fn show(&mut self, ctx: &egui::Context, session: &Session, host: &mut dyn Host) -> bool {
        let mut open = true;
        let mut samples = 0;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(r) = &self.running
            && let Ok(mut g) = r.shared.lock()
        {
            samples = g.0;
            if let Some(img) = g.1.take() {
                self.last = Some(img);
                self.texture = None;
            }
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(r) = &mut self.running {
            // A few rows per frame keep the page responsive.
            if r.prog.samples < r.target {
                if r.prog.advance(24) {
                    self.last = Some(r.prog.image(true));
                    self.texture = None;
                }
                ctx.request_repaint();
            }
            samples = r.prog.samples;
        }
        if self.texture.is_none()
            && let Some(img) = &self.last
        {
            let c = egui::ColorImage::from_rgba_unmultiplied(
                [img.width as usize, img.height as usize],
                &img.rgba,
            );
            self.texture = Some(ctx.load_texture("photo-render", c, egui::TextureOptions::LINEAR));
        }
        let mut start = false;
        let mut save = false;
        egui::Window::new("Photo render")
            .id(Id::unique("assist-photo"))
            .open(&mut open)
            .default_width(720.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.walk, false, "Whole model");
                    ui.radio_value(&mut self.walk, true, "Inside the largest room");
                    ui.separator();
                    for (w, h) in [(640, 400), (960, 600), (1600, 1000)] {
                        ui.radio_value(&mut self.size, (w, h), format!("{w}×{h}"));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Samples");
                    ui.add(egui::Slider::new(&mut self.target, 8..=512).logarithmic(true));
                    if ui.button("Render").clicked() {
                        start = true;
                    }
                    if self.last.is_some() && ui.button("Save PNG…").clicked() {
                        save = true;
                    }
                });
                if let Some(e) = &self.error {
                    ui.label(RichText::new(format!("⚠ {e}")).color(TOKENS.danger));
                }
                if self.running.is_some() {
                    ui.label(
                        RichText::new(format!("{samples} of {} samples", self.target)).color(TOKENS.ink_muted),
                    );
                }
                if let Some(t) = &self.texture {
                    let avail = ui.available_width().max(200.0);
                    let size = t.resolution_vec2();
                    let k = (avail / size.x).min(1.0);
                    ui.add(egui::Image::new((t.id(), size * k)).alt_text("Photo render of the design"));
                } else {
                    ui.label(
                        RichText::new("Sun, sky and the ceiling lights of your electrical layout. The picture gets cleaner with every sample.")
                            .color(TOKENS.ink_muted),
                    );
                }
            });
        if start {
            self.stop();
            self.start(session, ctx);
        }
        if save
            && let Some(img) = &self.last
            && let Ok(bytes) = pw_engine::render::png_bytes(img)
            && let Err(e) = host.deliver_bytes("render.png", "image/png", &bytes)
        {
            self.error = Some(e);
        }
        if !open {
            self.stop();
        }
        open
    }

    fn stop(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(r) = self.running.take()
            && let Ok(mut g) = r.shared.lock()
        {
            g.2 = true;
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.running = None;
        }
    }
}
