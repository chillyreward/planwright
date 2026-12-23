//! The plan canvas: a view onto plan space (millimetres, +y down) with pan, zoom and the grid. The
//! editor draws the plan and its tools on top of the frame this returns.

use egui::{Align2, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use pw_geom::{PointMm, Vec2 as V2, round_mm};

use crate::theme::{TOKENS, numbers};

/// Screen pixels per millimetre, clamped to a range that keeps 1 mm to 200 m readable.
const MIN_SCALE: f32 = 0.002;
const MAX_SCALE: f32 = 8.0;
/// The plan area "Fit" shows when the design is empty: 12 m × 9 m.
const EMPTY_EXTENT_MM: (f32, f32) = (12_000.0, 9_000.0);

#[derive(Clone, Debug)]
pub struct PlanView {
    /// Where plan (0, 0) sits, in canvas-local pixels.
    origin: Vec2,
    /// Pixels per millimetre.
    scale: f32,
    fitted: bool,
}

impl Default for PlanView {
    fn default() -> Self {
        Self {
            origin: Vec2::new(40.0, 40.0),
            scale: 0.06,
            fitted: false,
        }
    }
}

pub struct CanvasFrame {
    pub rect: Rect,
    pub response: egui::Response,
    /// True while the view itself is being dragged (tools ignore that drag).
    pub panning: bool,
    /// The plan point under the pointer, rounded to whole millimetres.
    pub hover: Option<PointMm>,
}

impl PlanView {
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Frames the default empty extent in the given canvas size.
    pub fn fit(&mut self, size: Vec2) {
        let (w, h) = EMPTY_EXTENT_MM;
        self.fit_bounds(size, V2::new(0.0, 0.0), V2::new(w as f64, h as f64));
    }

    /// Frames the plan box `lo..hi` (mm) in the given canvas size, with a margin.
    pub fn fit_bounds(&mut self, size: Vec2, lo: V2, hi: V2) {
        let (w, h) = (
            ((hi.x - lo.x) as f32).max(1000.0),
            ((hi.y - lo.y) as f32).max(1000.0),
        );
        let margin = 56.0;
        self.scale = ((size.x - 2.0 * margin) / w)
            .min((size.y - 2.0 * margin) / h)
            .clamp(MIN_SCALE, MAX_SCALE);
        let c = V2::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0);
        self.origin = size / 2.0 - Vec2::new(c.x as f32, c.y as f32) * self.scale;
        self.fitted = true;
    }

    /// Asks for a fit on the next frame (when the canvas size is known).
    pub fn request_fit(&mut self) {
        self.fitted = false;
    }

    pub fn to_screen(&self, rect: Rect, p: V2) -> Pos2 {
        rect.min + self.origin + Vec2::new(p.x as f32, p.y as f32) * self.scale
    }

    /// Screen pixels to millimetres, for snapping tolerances.
    pub fn px_to_mm(&self, px: f32) -> f64 {
        (px / self.scale) as f64
    }

    pub fn to_plan(&self, rect: Rect, s: Pos2) -> V2 {
        let local = (s - rect.min - self.origin) / self.scale;
        V2::new(local.x as f64, local.y as f64)
    }

    fn zoom_about(&mut self, rect: Rect, anchor: Pos2, factor: f32) {
        let before = self.to_plan(rect, anchor);
        self.scale = (self.scale * factor).clamp(MIN_SCALE, MAX_SCALE);
        let after = self.to_screen(rect, before);
        self.origin += anchor - after;
    }

    /// Lays out the canvas, handles pan and zoom, and paints paper, grid, origin and scale bar.
    /// `fit_to` is the plan's bounds, used when a fit was requested.
    pub fn frame(&mut self, ui: &mut Ui, grid_mm: i64, fit_to: Option<(V2, V2)>) -> CanvasFrame {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        if !self.fitted && rect.width() > 10.0 {
            match fit_to {
                Some((lo, hi)) => self.fit_bounds(rect.size(), lo, hi),
                None => self.fit(rect.size()),
            }
        }

        // Pan: drag with the middle or right button, or with the primary button while Space is held.
        let space = ui.input(|i| i.key_down(egui::Key::Space));
        let panning = response.dragged_by(egui::PointerButton::Middle)
            || response.dragged_by(egui::PointerButton::Secondary)
            || (space && response.dragged_by(egui::PointerButton::Primary));
        if panning {
            self.origin += response.drag_delta();
        }
        if response.hovered() {
            let (scroll, zoom, pointer) =
                ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.pointer.hover_pos()));
            if let Some(p) = pointer {
                if (zoom - 1.0).abs() > f32::EPSILON {
                    self.zoom_about(rect, p, zoom);
                } else if scroll != Vec2::ZERO {
                    // A plain wheel zooms (CAD habit); a trackpad's two-finger scroll pans.
                    if scroll.x == 0.0 && ui.input(|i| !i.any_touches()) {
                        self.zoom_about(rect, p, (scroll.y * 0.0015).exp());
                    } else {
                        self.origin += scroll;
                    }
                }
            }
        }
        if response.double_clicked_by(egui::PointerButton::Middle) {
            self.fitted = false;
            ui.ctx().request_repaint();
        }

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, TOKENS.paper);
        self.draw_grid(&painter, rect, grid_mm.max(1));
        self.draw_origin(&painter, rect);

        let hover = response
            .hover_pos()
            .map(|p| self.to_plan(rect, p))
            .map(|p| PointMm::new(round_mm(p.x), round_mm(p.y)));
        CanvasFrame {
            rect,
            response,
            panning,
            hover,
        }
    }

    fn draw_grid(&self, painter: &egui::Painter, rect: Rect, grid_mm: i64) {
        let tl = self.to_plan(rect, rect.min);
        let br = self.to_plan(rect, rect.max);
        // Minor lines only when they are at least 12 px apart; major lines every metre (or coarser
        // when zoomed far out), so the grid never turns into a grey wash.
        let mut major = 1000_i64;
        while (major as f32) * self.scale < 24.0 {
            major *= 10;
        }
        let minor = grid_mm;
        let show_minor = (minor as f32) * self.scale >= 12.0 && minor < major;
        let lines = |step: i64, color: egui::Color32, skip_major: bool| {
            let x0 = (tl.x / step as f64).floor() as i64;
            let x1 = (br.x / step as f64).ceil() as i64;
            for i in x0..=x1 {
                let x = i * step;
                if skip_major && x % major == 0 {
                    continue;
                }
                let s = self.to_screen(rect, V2::new(x as f64, 0.0)).x;
                painter.vline(s, rect.y_range(), Stroke::new(1.0, color));
            }
            let y0 = (tl.y / step as f64).floor() as i64;
            let y1 = (br.y / step as f64).ceil() as i64;
            for i in y0..=y1 {
                let y = i * step;
                if skip_major && y % major == 0 {
                    continue;
                }
                let s = self.to_screen(rect, V2::new(0.0, y as f64)).y;
                painter.hline(rect.x_range(), s, Stroke::new(1.0, color));
            }
        };
        if show_minor {
            // Zoomed right in, a finer tenth of the grid appears too (10 mm on a 100 mm grid).
            let fine = minor / 10;
            if fine >= 1 && (fine as f32) * self.scale >= 12.0 {
                lines(fine, TOKENS.grid_minor.gamma_multiply(0.5), false);
            }
            lines(minor, TOKENS.grid_minor, true);
        }
        lines(major, TOKENS.grid_major, false);
    }

    fn draw_origin(&self, painter: &egui::Painter, rect: Rect) {
        let o = self.to_screen(rect, V2::new(0.0, 0.0));
        if !rect.expand(20.0).contains(o) {
            return;
        }
        let s = Stroke::new(1.5, TOKENS.ink_muted);
        painter.line_segment([o, o + Vec2::new(18.0, 0.0)], s);
        painter.line_segment([o, o + Vec2::new(0.0, 18.0)], s);
        painter.circle_stroke(o, 3.0, s);
        let font = FontId::new(11.0, numbers());
        painter.text(
            o + Vec2::new(21.0, 0.0),
            Align2::LEFT_CENTER,
            "x",
            font.clone(),
            TOKENS.ink_muted,
        );
        painter.text(
            o + Vec2::new(0.0, 21.0),
            Align2::CENTER_TOP,
            "y",
            font,
            TOKENS.ink_muted,
        );
    }

    /// A scale bar in the bottom-left corner with a round length (100 mm, 500 mm, 1 m, 5 m …).
    pub fn draw_scale_bar(&self, painter: &egui::Painter, rect: Rect) {
        let candidates = [
            10_i64, 50, 100, 200, 500, 1000, 2000, 5000, 10_000, 20_000, 50_000, 100_000,
        ];
        let mm = candidates
            .iter()
            .copied()
            .find(|c| (*c as f32) * self.scale >= 60.0)
            .unwrap_or(100_000);
        let len = mm as f32 * self.scale;
        let a = Pos2::new(rect.left() + 16.0, rect.bottom() - 16.0);
        let b = a + Vec2::new(len, 0.0);
        let s = Stroke::new(1.5, TOKENS.ink);
        painter.line_segment([a, b], s);
        painter.line_segment([a, a - Vec2::new(0.0, 6.0)], s);
        painter.line_segment([b, b - Vec2::new(0.0, 6.0)], s);
        let label = if mm >= 1000 {
            format!("{} m", mm / 1000)
        } else {
            format!("{mm} mm")
        };
        painter.text(
            a + Vec2::new(len / 2.0, -8.0),
            Align2::CENTER_BOTTOM,
            label,
            FontId::new(11.0, numbers()),
            TOKENS.ink,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooming_keeps_the_point_under_the_pointer_still() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let mut v = PlanView::default();
        v.fit(rect.size());
        let anchor = Pos2::new(300.0, 200.0);
        let before = v.to_plan(rect, anchor);
        v.zoom_about(rect, anchor, 2.5);
        let after = v.to_plan(rect, anchor);
        assert!((before.x - after.x).abs() < 0.01 && (before.y - after.y).abs() < 0.01);
    }

    #[test]
    fn plan_y_grows_downwards_on_screen() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let v = PlanView::default();
        let top = v.to_screen(rect, V2::new(0.0, 0.0));
        let lower = v.to_screen(rect, V2::new(0.0, 1000.0));
        assert!(lower.y > top.y);
    }
}
