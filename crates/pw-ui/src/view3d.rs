//! The 3D view: the design as a model you can turn around, or walk through at eye height.
//!
//! The model is rebuilt from the document whenever the design changes (`pw_mesh::build_scene`), so
//! an edit in the plan shows in 3D in the same frame. It is drawn with wgpu into a texture of its
//! own (multisampled, with a depth buffer) and that texture is shown as an image, which keeps the
//! 3D pass independent of how egui sets up its own pass on each platform (WebGPU, WebGL2, Vulkan,
//! DirectX, Metal). The lighting is the same as the CPU renderer's (`pw_mesh::shade`), so test
//! pictures and the CLI's PNGs look like the app.

use eframe::egui_wgpu;
use eframe::wgpu;
use eframe::wgpu::util::DeviceExt;
use egui::{Key, Rect, Response, Sense, Ui};
use pw_engine::Session;
use pw_mesh::shade::{self, BACKGROUND};
use pw_mesh::{Obstacles, Orbit, Scene, SceneOptions, Walker, build_scene};
use pw_topology::Room;

use crate::theme::TOKENS;

/// How the camera moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraMode {
    /// Turn around the model from outside (no ceilings, wall tops drawn dark like the plan).
    Orbit,
    /// Stand in a room at eye height and walk (ceilings on, walls stop you).
    Walk,
}

pub struct View3d {
    pub mode: CameraMode,
    orbit: Orbit,
    walker: Option<Walker>,
    /// The design revision and ceiling setting the current scene was built for.
    built_for: Option<(u64, bool)>,
    scene: Scene,
    obstacles: Obstacles,
    framed: bool,
    gpu: Option<Gpu>,
    error: Option<String>,
    id: egui::Id,
    /// Width / height of the view last frame, for framing.
    aspect: f32,
    /// True once the person has turned, panned or zoomed: then the view stays where they put it.
    framed_by_user: bool,
    /// Take keyboard focus on the next frame (after starting to walk from the toolbar), so W A S D
    /// drive the walker straight away.
    want_focus: bool,
    /// An on-screen stick for walking (phones and tablets; switched on by the first touch).
    pub touch_controls: bool,
    /// Where the stick's knob is (its centre and the knob), drawn over the picture.
    stick: Option<(egui::Pos2, egui::Pos2)>,
}

impl Default for View3d {
    fn default() -> Self {
        Self {
            mode: CameraMode::Orbit,
            orbit: Orbit::default(),
            walker: None,
            built_for: None,
            scene: Scene::default(),
            obstacles: Obstacles::default(),
            framed: false,
            touch_controls: false,
            stick: None,
            gpu: None,
            error: None,
            id: egui::Id::unique("planwright.view3d"),
            aspect: 1.5,
            framed_by_user: false,
            want_focus: false,
        }
    }
}

/// Walking speed in mm per second, and with Shift held.
const WALK: f64 = 1400.0;
const RUN: f64 = 3200.0;
/// Radius of the on-screen walking stick, in points (big enough for a thumb).
const STICK_RADIUS: f32 = 52.0;
/// Radians per pixel of drag.
const TURN: f32 = 0.007;
const LOOK: f32 = 0.004;

impl View3d {
    pub fn has_focus(&self, ui: &Ui) -> bool {
        ui.memory(|m| m.has_focus(self.id))
    }

    /// The walker, while walking (the plan shows where they stand).
    pub fn walker(&self) -> Option<&Walker> {
        match self.mode {
            CameraMode::Walk => self.walker.as_ref(),
            CameraMode::Orbit => None,
        }
    }

    /// Starts walking in a room (the largest one if `room` is None).
    pub fn walk_in(&mut self, rooms: &[Room], room: Option<usize>) {
        let pick = room.and_then(|i| rooms.get(i)).or_else(|| rooms.first());
        let (x, y) = pick.map_or_else(
            || {
                let c = self.scene.center();
                (c.x as f64 * 1000.0, c.z as f64 * 1000.0)
            },
            |r| (r.label_at.x, r.label_at.y),
        );
        // Face the far side of the room: toward the floor point furthest away.
        let yaw = pick
            .and_then(|r| {
                r.floor
                    .iter()
                    .max_by(|a, b| {
                        let da = (a.x - x).hypot(a.y - y);
                        let db = (b.x - x).hypot(b.y - y);
                        da.total_cmp(&db)
                    })
                    .map(|p| ((p.y - y).atan2(p.x - x)) as f32)
            })
            .unwrap_or(0.0);
        self.walker = Some(Walker::new(x, y, yaw));
        self.mode = CameraMode::Walk;
        self.want_focus = true;
    }

    /// Starts walking at a plan point, facing `yaw` (radians, plan angles).
    pub fn walk_at(&mut self, x: f64, y: f64, yaw: f32) {
        self.walker = Some(Walker::new(x, y, yaw));
        self.mode = CameraMode::Walk;
        self.want_focus = true;
    }

    pub fn orbit(&mut self) {
        self.mode = CameraMode::Orbit;
    }

    /// Re-frames the whole model in the orbit view.
    pub fn frame_all(&mut self) {
        if !self.scene.is_empty() {
            self.orbit.frame(self.scene.min, self.scene.max, self.aspect);
        }
    }

    fn rebuild(&mut self, session: &Session, rooms: &[Room]) {
        let ceilings = self.mode == CameraMode::Walk;
        let key = (session.revision(), ceilings);
        if self.built_for == Some(key) {
            return;
        }
        let doc = session.document();
        self.scene = build_scene(
            doc,
            rooms,
            SceneOptions {
                ceilings,
                ..Default::default()
            },
        );
        self.obstacles = Obstacles::from_doc(doc);
        self.built_for = Some(key);
        if let Some(gpu) = &mut self.gpu {
            gpu.upload(&self.scene);
        }
        if !self.framed && !self.scene.is_empty() {
            self.frame_all();
            self.framed = true;
        }
    }

    /// The camera controls above the view.
    pub fn toolbar(&mut self, ui: &mut Ui, rooms: &[Room]) {
        ui.horizontal(|ui| {
            let orbit = ui
                .selectable_label(self.mode == CameraMode::Orbit, "Orbit")
                .on_hover_text("Turn around the model from outside");
            if orbit.clicked() {
                self.orbit();
            }
            let walk = ui
                .selectable_label(self.mode == CameraMode::Walk, "Walk through")
                .on_hover_text("Stand in a room at eye height (1.6 m) and walk with W A S D");
            if walk.clicked() && self.mode != CameraMode::Walk {
                self.walk_in(rooms, None);
            }
            if self.mode == CameraMode::Walk && !rooms.is_empty() {
                egui::ComboBox::from_id_salt("walk-room")
                    .selected_text("Go to room…")
                    .show_ui(ui, |ui| {
                        for (i, r) in rooms.iter().enumerate() {
                            let name = r.name.clone().unwrap_or_else(|| format!("Room {}", i + 1));
                            if ui.selectable_label(false, name).clicked() {
                                self.walk_in(rooms, Some(i));
                            }
                        }
                    });
            }
            if self.mode == CameraMode::Orbit
                && ui
                    .button("Frame")
                    .on_hover_text("Fit the whole model in view (F, or double-click the view)")
                    .clicked()
            {
                self.frame_all();
            }
        });
    }

    /// Draws the 3D view in the rest of `ui`.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        frame: &eframe::Frame,
        session: &Session,
        rooms: &[Room],
    ) -> Response {
        let rect = ui.available_rect_before_wrap();
        let aspect = rect.width().max(1.0) / rect.height().max(1.0);
        if (aspect - self.aspect).abs() > 0.05 && !self.framed_by_user {
            // Re-frame when the view changes shape (e.g. switching to split view) until the
            // person moves the camera themselves.
            self.aspect = aspect;
            self.frame_all();
        }
        self.aspect = aspect;
        self.rebuild(session, rooms);
        let resp = ui.interact(rect, self.id, Sense::click_and_drag());
        ui.advance_cursor_after_rect(rect);
        let what = match self.mode {
            CameraMode::Orbit => "3D view of the design, orbiting",
            CameraMode::Walk => "3D view of the design, walking through at eye height",
        };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, what));
        if resp.clicked() || resp.drag_started() || resp.double_clicked() || self.want_focus {
            resp.request_focus();
            self.want_focus = false;
        }
        if resp.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    self.id,
                    egui::EventFilter {
                        tab: false,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                );
            });
        }
        self.input(ui, &resp, rect);

        let painter = ui.painter_at(rect);
        painter.rect_filled(
            rect,
            0.0,
            egui::Color32::from_rgb(BACKGROUND[0], BACKGROUND[1], BACKGROUND[2]),
        );
        if self.scene.is_empty() {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Draw walls in the plan to see them here in 3D.",
                egui::FontId::new(14.0, egui::FontFamily::Proportional),
                TOKENS.ink_muted,
            );
            return resp;
        }
        match self.draw(ui, frame, rect) {
            Ok(id) => {
                let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                painter.image(id, rect, uv, egui::Color32::WHITE);
            }
            Err(e) => {
                self.error = Some(e);
            }
        }
        if let Some(e) = &self.error {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("The 3D view could not start: {e}"),
                egui::FontId::new(14.0, egui::FontFamily::Proportional),
                TOKENS.ink,
            );
        }
        if self.mode == CameraMode::Walk
            && let Some((centre, knob)) = self.stick
        {
            painter.circle(
                centre,
                STICK_RADIUS,
                TOKENS.chrome_raised.gamma_multiply(0.85),
                egui::Stroke::new(1.0, TOKENS.border),
            );
            painter.circle_filled(knob, STICK_RADIUS * 0.42, TOKENS.ink.gamma_multiply(0.75));
        }
        let hint = match self.mode {
            CameraMode::Orbit => "Drag to turn · right-drag to pan · scroll to zoom · F to frame",
            CameraMode::Walk if self.touch_controls => "Drag the stick to walk · drag anywhere else to look",
            CameraMode::Walk => "W A S D or arrows to walk · Shift to hurry · drag to look · Esc to stop",
        };
        painter.text(
            rect.left_bottom() + egui::vec2(10.0, -10.0),
            egui::Align2::LEFT_BOTTOM,
            hint,
            egui::FontId::new(12.0, egui::FontFamily::Proportional),
            TOKENS.ink_muted,
        );
        if resp.has_focus() {
            painter.rect_stroke(
                rect.shrink(1.0),
                0.0,
                egui::Stroke::new(2.0, TOKENS.accent),
                egui::StrokeKind::Inside,
            );
        }
        resp
    }

    fn input(&mut self, ui: &Ui, resp: &Response, rect: Rect) {
        let focused = resp.has_focus();
        match self.mode {
            CameraMode::Orbit => {
                if resp.dragged_by(egui::PointerButton::Primary) && !ui.input(|i| i.modifiers.shift) {
                    let d = resp.drag_delta();
                    self.orbit.rotate(d.x * TURN, -d.y * TURN);
                    self.framed_by_user = true;
                } else if resp.dragged_by(egui::PointerButton::Secondary)
                    || resp.dragged_by(egui::PointerButton::Middle)
                    || (resp.dragged_by(egui::PointerButton::Primary) && ui.input(|i| i.modifiers.shift))
                {
                    let d = resp.drag_delta();
                    let per_px = self.orbit.distance * 2.0 * (Orbit::FOV_DEG.to_radians() / 2.0).tan()
                        / rect.height().max(1.0);
                    self.orbit.pan(-d.x * per_px, d.y * per_px);
                    self.framed_by_user = true;
                }
                if resp.hovered() {
                    let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
                    if scroll != 0.0 {
                        self.orbit.zoom((-scroll * 0.002).exp());
                        self.framed_by_user = true;
                    }
                    if pinch != 1.0 {
                        self.orbit.zoom(1.0 / pinch);
                        self.framed_by_user = true;
                    }
                }
                if resp.double_clicked()
                    || (focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::F)))
                {
                    self.frame_all();
                }
            }
            CameraMode::Walk => {
                let Some(mut wk) = self.walker else {
                    self.mode = CameraMode::Orbit;
                    return;
                };
                if resp.dragged() {
                    let d = resp.drag_delta();
                    wk.look(d.x * LOOK, -d.y * LOOK);
                }
                if ui.input(|i| i.any_touches()) {
                    self.touch_controls = true;
                }
                if self.touch_controls {
                    // The stick: drag it the way you want to walk; the further, the faster.
                    let r = STICK_RADIUS;
                    let centre = rect.left_bottom() + egui::vec2(r + 24.0, -(r + 40.0));
                    let area = Rect::from_center_size(centre, egui::vec2(r * 2.0, r * 2.0));
                    let stick = ui.interact(area, self.id.with("stick"), Sense::drag());
                    stick.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Slider,
                            true,
                            "Walk: drag the way you want to go",
                        )
                    });
                    let mut knob = centre;
                    if let Some(p) = stick.interact_pointer_pos().filter(|_| stick.dragged()) {
                        let v = p - centre;
                        let v = if v.length() > r { v * (r / v.length()) } else { v };
                        knob = centre + v;
                        let dt = ui.input(|i| (i.stable_dt as f64).min(0.05));
                        self.step(&mut wk, (-v.y / r) as f64, (v.x / r) as f64, false, dt);
                        ui.ctx().request_repaint();
                    }
                    self.stick = Some((centre, knob));
                } else {
                    self.stick = None;
                }
                if focused {
                    let (fwd, side, hurry, dt, esc) = ui.input_mut(|i| {
                        let k = |a: Key, b: Key| (i.key_down(a) || i.key_down(b)) as i32 as f64;
                        (
                            k(Key::W, Key::ArrowUp) - k(Key::S, Key::ArrowDown),
                            k(Key::D, Key::ArrowRight) - k(Key::A, Key::ArrowLeft),
                            i.modifiers.shift,
                            (i.stable_dt as f64).min(0.05),
                            i.consume_key(egui::Modifiers::NONE, Key::Escape),
                        )
                    });
                    if esc {
                        self.mode = CameraMode::Orbit;
                        return;
                    }
                    if fwd != 0.0 || side != 0.0 {
                        self.step(&mut wk, fwd, side, hurry, dt);
                        ui.ctx().request_repaint();
                    }
                }
                self.walker = Some(wk);
            }
        }
    }

    /// Moves the walker `fwd` ahead and `side` to the right (each −1 to 1), sliding along walls.
    fn step(&self, wk: &mut Walker, fwd: f64, side: f64, hurry: bool, dt: f64) {
        let f = wk.facing();
        let right = pw_geom::Vec2::new(-f.y, f.x);
        let dir = f * fwd + right * side;
        let len = dir.length();
        if len < 1e-6 {
            return;
        }
        let speed = if hurry { RUN } else { WALK } * len.min(1.0);
        let step = dir * (speed * dt / len);
        let to = self
            .obstacles
            .slide(pw_geom::Vec2::new(wk.x, wk.y), step, Walker::RADIUS);
        wk.x = to.x;
        wk.y = to.y;
    }

    /// Renders the model into the view's texture and returns the texture to show.
    fn draw(&mut self, ui: &Ui, frame: &eframe::Frame, rect: Rect) -> Result<egui::TextureId, String> {
        let rs = frame
            .wgpu_render_state()
            .ok_or("this build has no GPU renderer")?;
        if self.gpu.is_none() {
            let mut gpu = Gpu::new(rs);
            gpu.upload(&self.scene);
            self.gpu = Some(gpu);
        }
        let gpu = self.gpu.as_mut().ok_or("no GPU")?;
        let ppp = ui.ctx().pixels_per_point();
        let max = rs.device.limits().max_texture_dimension_2d;
        let size = [
            ((rect.width() * ppp).round() as u32).clamp(1, max),
            ((rect.height() * ppp).round() as u32).clamp(1, max),
        ];
        let camera = match (self.mode, self.walker) {
            (CameraMode::Walk, Some(w)) => w.camera(),
            _ => self.orbit.camera(),
        };
        gpu.render(rs, size, &camera)
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    pos: [f32; 3],
    normal: [f32; 3],
    color: [f32; 4],
    uv: [f32; 2],
    /// Texture layer, or −1 for a plain colour.
    layer: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
    sun_view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    forward: [f32; 4],
    sun: [f32; 4],
    k: [f32; 4],
    /// x: one shadow-map texel in map coordinates, y: depth bias, z: normal offset (metres).
    shadow: [f32; 4],
}

/// The image is a plain 8-bit texture holding sRGB-encoded colour (the shader encodes it): egui
/// shows images as stored, and this way no backend's own sRGB handling is involved (some GL drivers
/// skip the encode when rendering into an sRGB texture).
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// The sun's depth, packed into 24 bits of an ordinary 8-bit image (see view3d.wgsl).
const SHADOW: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Material pictures are resized to this square and stacked in one array texture, with mipmaps.
const TEX_SIDE: u32 = 512;
const TEX_MIPS: u32 = 10;

struct Target {
    size: [u32; 2],
    multisampled: Option<wgpu::TextureView>,
    resolved: wgpu::TextureView,
    depth: wgpu::TextureView,
    texture_id: egui::TextureId,
}

struct Gpu {
    opaque_pipeline: wgpu::RenderPipeline,
    glass_pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    surfaces_layout: wgpu::BindGroupLayout,
    /// Material pictures and the sun's shadow map.
    surfaces: wgpu::BindGroup,
    /// What the picture array was built from, so it is only rebuilt when pictures change.
    texture_key: Vec<(String, usize, [u64; 2])>,
    sampler: wgpu::Sampler,
    /// The sun's depth map, built on the CPU (see view3d.wgsl).
    shadow: wgpu::Texture,
    shadow_view: wgpu::TextureView,
    vertices: Option<wgpu::Buffer>,
    indices: Option<wgpu::Buffer>,
    opaque_count: u32,
    glass_count: u32,
    /// The sun's view of the current model.
    sun_view_proj: [[f32; 4]; 4],
    samples: u32,
    target: Option<Target>,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

/// One picture as a `TEX_SIDE`² sRGB image and its mip levels, each half the size of the last.
fn mip_chain(img: &pw_doc::texture::Decoded) -> Vec<Vec<u8>> {
    let side = TEX_SIDE as usize;
    let (w, h) = (img.width.max(1) as usize, img.height.max(1) as usize);
    let px = |x: usize, y: usize, k: usize| {
        f32::from(
            img.rgba
                .get((y.min(h - 1) * w + x.min(w - 1)) * 4 + k)
                .copied()
                .unwrap_or(0),
        )
    };
    let mut level = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let (fx, fy) = (
                (x as f32 + 0.5) * w as f32 / side as f32 - 0.5,
                (y as f32 + 0.5) * h as f32 / side as f32 - 0.5,
            );
            let (x0, y0) = (fx.floor().max(0.0) as usize, fy.floor().max(0.0) as usize);
            let (tx, ty) = ((fx - x0 as f32).clamp(0.0, 1.0), (fy - y0 as f32).clamp(0.0, 1.0));
            for k in 0..4 {
                let top = px(x0, y0, k) * (1.0 - tx) + px(x0 + 1, y0, k) * tx;
                let bot = px(x0, y0 + 1, k) * (1.0 - tx) + px(x0 + 1, y0 + 1, k) * tx;
                level.push((top * (1.0 - ty) + bot * ty).round().clamp(0.0, 255.0) as u8);
            }
        }
    }
    let mut chain = vec![level];
    let mut s = side;
    while s > 1 && chain.len() < TEX_MIPS as usize {
        let prev = chain.last().map(Vec::as_slice).unwrap_or(&[]);
        let n = s / 2;
        let mut next = Vec::with_capacity(n * n * 4);
        for y in 0..n {
            for x in 0..n {
                for k in 0..4 {
                    let at = |xx: usize, yy: usize| {
                        u32::from(prev.get((yy * s + xx) * 4 + k).copied().unwrap_or(0))
                    };
                    let sum = at(2 * x, 2 * y)
                        + at(2 * x + 1, 2 * y)
                        + at(2 * x, 2 * y + 1)
                        + at(2 * x + 1, 2 * y + 1);
                    next.push(((sum + 2) / 4) as u8);
                }
            }
        }
        chain.push(next);
        s = n;
    }
    chain
}

impl Gpu {
    fn new(rs: &egui_wgpu::RenderState) -> Self {
        let device = &rs.device;
        let samples = if rs
            .adapter
            .get_texture_format_features(COLOR)
            .flags
            .sample_count_supported(4)
        {
            4
        } else {
            1
        };
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("planwright 3d"),
            source: wgpu::ShaderSource::Wgsl(include_str!("view3d.wgsl").into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("planwright 3d uniforms"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let tex_entry = |binding: u32, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let surfaces_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("planwright 3d surfaces"),
            entries: &[
                tex_entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                ),
                tex_entry(1, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                tex_entry(
                    2,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
            ],
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("planwright 3d uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("planwright 3d uniforms"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("planwright 3d"),
            bind_group_layouts: &[Some(&bgl), Some(&surfaces_layout)],
            immediate_size: 0,
        });
        let attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32x2, 4 => Float32];
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attrs,
        })];
        let pipeline = |transparent: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(if transparent {
                    "planwright 3d glass"
                } else {
                    "planwright 3d"
                }),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &buffers,
                },
                primitive: wgpu::PrimitiveState {
                    // Faces are lit from whichever side is seen, so nothing is culled.
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(!transparent),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR,
                        blend: transparent.then_some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::SrcAlpha,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                            // Keep the texture opaque: egui shows it as a premultiplied image.
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::Zero,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let side = shade::SHADOW_MAP;
        let map_texture = |label: &str, format: wgpu::TextureFormat, usage: wgpu::TextureUsages| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let shadow = map_texture(
            "planwright 3d shadow map",
            SHADOW,
            wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let shadow_view = shadow.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("planwright 3d pictures"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let surfaces = Self::surfaces(device, &rs.queue, &surfaces_layout, &[], &sampler, &shadow_view);
        Self {
            opaque_pipeline: pipeline(false),
            glass_pipeline: pipeline(true),
            uniforms,
            bind_group,
            surfaces_layout,
            surfaces,
            texture_key: Vec::new(),
            sampler,
            shadow,
            shadow_view,
            vertices: None,
            indices: None,
            opaque_count: 0,
            glass_count: 0,
            sun_view_proj: [[0.0; 4]; 4],
            samples,
            target: None,
            device: device.clone(),
            queue: rs.queue.clone(),
        }
    }

    /// The picture array (at least one white layer) and the shadow map, as one bind group.
    fn surfaces(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        pictures: &[&pw_doc::texture::Decoded],
        sampler: &wgpu::Sampler,
        shadow_view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        // At least two layers: OpenGL (WebGL2 included) decides a texture's kind from its layer
        // count when it is created, and one layer would make it a plain 2D texture.
        let layers = pictures.len().max(2) as u32;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("planwright 3d pictures"),
            size: wgpu::Extent3d {
                width: TEX_SIDE,
                height: TEX_SIDE,
                depth_or_array_layers: layers,
            },
            mip_level_count: TEX_MIPS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let white = pw_doc::texture::Decoded {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        };
        let mut list: Vec<&pw_doc::texture::Decoded> = pictures.to_vec();
        while list.len() < layers as usize {
            list.push(&white);
        }
        for (layer, img) in list.iter().enumerate() {
            for (mip, data) in mip_chain(img).iter().enumerate() {
                let side = (TEX_SIDE >> mip).max(1);
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: mip as u32,
                        origin: wgpu::Origin3d {
                            x: 0,
                            y: 0,
                            z: layer as u32,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    data,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(4 * side),
                        rows_per_image: Some(side),
                    },
                    wgpu::Extent3d {
                        width: side,
                        height: side,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("planwright 3d surfaces"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(shadow_view),
                },
            ],
        })
    }

    /// Sends the model to the GPU: everything solid first, then the glass; and its pictures when
    /// they changed.
    fn upload(&mut self, scene: &Scene) {
        let max_layers = self.device.limits().max_texture_array_layers as usize;
        let usable = scene.textures.len().min(max_layers);
        let key: Vec<(String, usize, [u64; 2])> = scene
            .textures
            .iter()
            .take(usable)
            .map(|t| {
                (
                    t.material.clone(),
                    t.source.len(),
                    [t.image.width as u64, t.image.height as u64],
                )
            })
            .collect();
        if key != self.texture_key {
            let pictures: Vec<&pw_doc::texture::Decoded> = scene
                .textures
                .iter()
                .take(usable)
                .map(|t| t.image.as_ref())
                .collect();
            self.surfaces = Self::surfaces(
                &self.device,
                &self.queue,
                &self.surfaces_layout,
                &pictures,
                &self.sampler,
                &self.shadow_view,
            );
            self.texture_key = key;
        }
        // The same shadow map the CPU renderer uses, so the app and its test pictures agree.
        let map = pw_mesh::ShadowMap::build(scene, shade::SHADOW_MAP);
        self.sun_view_proj = map.view_proj.to_cols_array_2d();
        let side = map.size();
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.shadow,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &map.packed_rgba(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * side),
                rows_per_image: Some(side),
            },
            wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 1,
            },
        );
        let mut verts: Vec<Vertex> = Vec::new();
        let mut opaque: Vec<u32> = Vec::new();
        let mut glass: Vec<u32> = Vec::new();
        for (&m, mesh) in &scene.parts {
            let (rgba, layer) = match m {
                pw_mesh::Material::Texture(i) if (i as usize) < usable => (shade::srgba(m), f32::from(i)),
                // More pictures than the GPU can stack: the rest show their average colour.
                pw_mesh::Material::Texture(i) => {
                    let [r, g, b] = scene
                        .textures
                        .get(i as usize)
                        .map_or([0x99; 3], |t| t.image.average());
                    ([r, g, b, 255], -1.0)
                }
                _ => (shade::srgba(m), -1.0),
            };
            let [r, g, b, a] = rgba;
            let color = [
                shade::srgb_to_linear(r),
                shade::srgb_to_linear(g),
                shade::srgb_to_linear(b),
                a as f32 / 255.0,
            ];
            let base = verts.len() as u32;
            verts.extend(
                mesh.positions
                    .iter()
                    .zip(&mesh.normals)
                    .enumerate()
                    .map(|(i, (p, n))| Vertex {
                        pos: p.to_array(),
                        normal: n.to_array(),
                        color,
                        uv: mesh.uvs.get(i).map_or([0.0; 2], |u| u.to_array()),
                        layer,
                    }),
            );
            let out = if m.is_transparent() {
                &mut glass
            } else {
                &mut opaque
            };
            out.extend(mesh.indices.iter().map(|i| i + base));
        }
        self.opaque_count = opaque.len() as u32;
        self.glass_count = glass.len() as u32;
        opaque.extend(glass);
        if verts.is_empty() {
            self.vertices = None;
            self.indices = None;
            return;
        }
        self.vertices = Some(self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("planwright 3d vertices"),
            contents: bytemuck::cast_slice(&verts),
            usage: wgpu::BufferUsages::VERTEX,
        }));
        self.indices = Some(self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("planwright 3d indices"),
            contents: bytemuck::cast_slice(&opaque),
            usage: wgpu::BufferUsages::INDEX,
        }));
    }

    fn ensure_target(&mut self, rs: &egui_wgpu::RenderState, size: [u32; 2]) {
        let stale = self.target.as_ref().is_none_or(|t| t.size != size);
        if stale {
            let device = &rs.device;
            let extent = wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            };
            let texture = |label: &str, format, samples: u32, usage| {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some(label),
                        size: extent,
                        mip_level_count: 1,
                        sample_count: samples,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage,
                        view_formats: &[],
                    })
                    .create_view(&wgpu::TextureViewDescriptor::default())
            };
            let resolved = texture(
                "planwright 3d image",
                COLOR,
                1,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            );
            let multisampled = (self.samples > 1).then(|| {
                texture(
                    "planwright 3d msaa",
                    COLOR,
                    self.samples,
                    wgpu::TextureUsages::RENDER_ATTACHMENT,
                )
            });
            let depth = texture(
                "planwright 3d depth",
                DEPTH,
                self.samples,
                wgpu::TextureUsages::RENDER_ATTACHMENT,
            );
            let mut renderer = rs.renderer.write();
            let texture_id = match &self.target {
                Some(old) => {
                    renderer.update_egui_texture_from_wgpu_texture(
                        device,
                        &resolved,
                        wgpu::FilterMode::Linear,
                        old.texture_id,
                    );
                    old.texture_id
                }
                None => renderer.register_native_texture(device, &resolved, wgpu::FilterMode::Linear),
            };
            self.target = Some(Target {
                size,
                multisampled,
                resolved,
                depth,
                texture_id,
            });
        }
    }

    fn render(
        &mut self,
        rs: &egui_wgpu::RenderState,
        size: [u32; 2],
        camera: &pw_mesh::Camera,
    ) -> Result<egui::TextureId, String> {
        let aspect = size[0] as f32 / size[1].max(1) as f32;
        let sun = shade::sun();
        let fwd = camera.forward();
        let side = shade::SHADOW_MAP;
        let u = Uniforms {
            view_proj: camera.view_proj(aspect).to_cols_array_2d(),
            sun_view_proj: self.sun_view_proj,
            eye: [camera.eye.x, camera.eye.y, camera.eye.z, 1.0],
            forward: [fwd.x, fwd.y, fwd.z, 0.0],
            sun: [sun.x, sun.y, sun.z, 0.0],
            k: [shade::SKY, shade::GROUND, shade::SUN_STRENGTH, shade::HEADLIGHT],
            shadow: [
                1.0 / side as f32,
                shade::SHADOW_BIAS,
                shade::SHADOW_NORMAL_OFFSET,
                0.0,
            ],
        };
        rs.queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&u));
        let (opaque_count, glass_count) = (self.opaque_count, self.glass_count);
        self.ensure_target(rs, size);
        let target = self.target.as_ref().ok_or("could not create the 3D image")?;
        let texture_id = target.texture_id;
        let bg = |c: u8| c as f64 / 255.0;
        let clear = wgpu::Color {
            r: bg(BACKGROUND[0]),
            g: bg(BACKGROUND[1]),
            b: bg(BACKGROUND[2]),
            a: 1.0,
        };
        let (view, resolve) = match &target.multisampled {
            Some(ms) => (ms, Some(&target.resolved)),
            None => (&target.resolved, None),
        };
        let mut encoder = rs.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("planwright 3d"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("planwright 3d"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: resolve,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let (Some(vb), Some(ib)) = (&self.vertices, &self.indices) {
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.set_bind_group(1, &self.surfaces, &[]);
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                pass.set_pipeline(&self.opaque_pipeline);
                pass.draw_indexed(0..opaque_count, 0, 0..1);
                if glass_count > 0 {
                    pass.set_pipeline(&self.glass_pipeline);
                    pass.draw_indexed(opaque_count..opaque_count + glass_count, 0, 0..1);
                }
            }
        }
        rs.queue.submit(Some(encoder.finish()));
        Ok(texture_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn two_rooms() -> Session {
        let mut s = Session::new();
        s.execute(
            "wall.addChain",
            &json!({ "points": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "closed": true, "thickness": 200 }),
        )
        .unwrap();
        s.execute("wall.add", &json!({ "from": [4000, 0], "to": [4000, 4000] }))
            .unwrap();
        s
    }

    #[test]
    fn walking_starts_inside_the_largest_room_facing_into_it() {
        let s = two_rooms();
        let rooms = pw_topology::detect_rooms(s.document());
        let mut v = View3d::default();
        v.walk_in(&rooms, None);
        let w = v.walker().copied().unwrap();
        // The larger room is the 4 m one on the left (x 0–4000).
        assert!(w.x > 0.0 && w.x < 4000.0 && w.y > 0.0 && w.y < 4000.0, "{w:?}");
        // Looking a little way ahead stays in the room.
        let ahead = pw_geom::Vec2::new(w.x, w.y) + w.facing() * 500.0;
        assert!(pw_geom::point_in_polygon(ahead, &rooms[0].floor));
        assert_eq!(v.mode, CameraMode::Walk);
    }

    #[test]
    fn the_model_follows_every_change_to_the_design() {
        let mut s = two_rooms();
        let rooms = pw_topology::detect_rooms(s.document());
        let mut v = View3d::default();
        v.rebuild(&s, &rooms);
        let before = v.scene.triangle_count();
        s.execute("wall.add", &json!({ "from": [4000, 2000], "to": [6000, 2000] }))
            .unwrap();
        let rooms = pw_topology::detect_rooms(s.document());
        v.rebuild(&s, &rooms);
        assert!(v.scene.triangle_count() > before);
        // Walking adds ceilings, which also rebuilds the model.
        let orbit_tris = v.scene.triangle_count();
        v.walk_in(&rooms, None);
        v.rebuild(&s, &rooms);
        assert!(v.scene.mesh(pw_mesh::Material::Ceiling).is_some());
        assert!(v.scene.triangle_count() > orbit_tris);
    }
}

#[cfg(test)]
mod shader_tests {
    #[test]
    fn the_shader_validates_and_translates_for_webgl2() {
        let module = naga::front::wgsl::parse_str(include_str!("view3d.wgsl")).unwrap();
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap();
        for (stage, entry) in [
            (naga::ShaderStage::Vertex, "vs"),
            (naga::ShaderStage::Fragment, "fs"),
        ] {
            let mut out = String::new();
            let options = naga::back::glsl::Options {
                version: naga::back::glsl::Version::Embedded {
                    version: 300,
                    is_webgl: true,
                },
                ..Default::default()
            };
            let pipeline = naga::back::glsl::PipelineOptions {
                shader_stage: stage,
                entry_point: entry.into(),
                multiview: None,
            };
            let mut w = naga::back::glsl::Writer::new(
                &mut out,
                &module,
                &info,
                &options,
                &pipeline,
                naga::proc::BoundsCheckPolicies::default(),
            )
            .unwrap();
            w.write().unwrap();
            assert!(out.contains("void main"), "{entry}");
        }
    }
}
