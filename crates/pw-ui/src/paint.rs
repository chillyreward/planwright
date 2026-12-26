//! Paints plan shapes from `pw-drawings` onto the egui canvas, so the screen and the exported SVG
//! come from the same geometry.

use egui::epaint::{Mesh, TextShape};
use egui::{Color32, FontId, Painter, Pos2, Rect, Shape as ES, Stroke, emath::Rot2};
use pw_drawings::{Ink, Shape};
use pw_geom::{Vec2 as V2, triangulate};

use crate::canvas::PlanView;
use crate::theme::{TOKENS, numbers, strong};

/// Fills any simple polygon (concave too) with one colour.
pub fn fill_polygon(painter: &Painter, pts: &[Pos2], color: Color32) {
    let plan: Vec<V2> = pts.iter().map(|p| V2::new(p.x as f64, p.y as f64)).collect();
    let mut mesh = Mesh::default();
    for p in pts {
        mesh.colored_vertex(*p, color);
    }
    for t in triangulate(&plan) {
        mesh.add_triangle(t[0] as u32, t[1] as u32, t[2] as u32);
    }
    painter.add(ES::mesh(mesh));
}

/// Text centred on `at`, turned by `angle` radians.
pub fn text_centered(painter: &Painter, at: Pos2, text: &str, font: FontId, color: Color32, angle: f32) {
    let galley = painter.layout_no_wrap(text.to_owned(), font, color);
    let half = galley.size() / 2.0;
    let pos = at - Rot2::from_angle(angle) * half;
    painter.add(TextShape::new(pos, galley, color).with_angle(angle));
}

pub struct PaintStyle {
    pub wall: Color32,
}

impl Default for PaintStyle {
    fn default() -> Self {
        Self { wall: TOKENS.ink }
    }
}

pub fn paint_shapes(painter: &Painter, rect: Rect, view: &PlanView, shapes: &[Shape], style: &PaintStyle) {
    let s = view.scale();
    let px = |p: V2| view.to_screen(rect, p);
    let clip = rect.expand(40.0);
    let shapes = pw_drawings::explode(shapes);
    for shape in shapes.iter() {
        match shape {
            Shape::Dimension { .. } => {} // already exploded above
            Shape::Polygon { pts, ink } => {
                let pts: Vec<Pos2> = pts.iter().map(|p| px(*p)).collect();
                if !pts.iter().any(|p| clip.contains(*p)) && !poly_overlaps(&pts, clip) {
                    continue;
                }
                let color = match ink {
                    Ink::Floor => TOKENS.floor,
                    Ink::Fill => TOKENS.item_fill,
                    _ => style.wall,
                };
                fill_polygon(painter, &pts, color);
                if *ink == Ink::Wall {
                    // Meshes are not anti-aliased, so joined walls show no seam; a hairline of the
                    // same colour smooths the outer edges.
                    painter.add(ES::closed_line(pts, Stroke::new(1.0, color)));
                }
            }
            Shape::Line { a, b, ink } => {
                let (w, colour) = line_style(*ink);
                painter.line_segment([px(*a), px(*b)], Stroke::new(w, colour));
            }
            Shape::Polyline {
                pts,
                closed,
                dashed,
                ink,
            } => {
                let mut pts: Vec<Pos2> = pts.iter().map(|p| px(*p)).collect();
                if !poly_overlaps(&pts, clip) {
                    continue;
                }
                let (w, colour) = line_style(*ink);
                let stroke = Stroke::new(w, colour);
                if *dashed {
                    if *closed && let Some(first) = pts.first().copied() {
                        pts.push(first);
                    }
                    painter.extend(ES::dashed_line(&pts, stroke, 5.0, 3.0));
                } else if *closed {
                    painter.add(ES::closed_line(pts, stroke));
                } else {
                    painter.add(ES::line(pts, stroke));
                }
            }
            Shape::Arc { c, r, sweep, ink, .. }
                if *ink == Ink::Electrical && sweep.abs() >= std::f64::consts::TAU - 1e-9 =>
            {
                let radius = (*r as f32 * s).max(3.0);
                painter.circle(px(*c), radius, TOKENS.item_fill, Stroke::new(1.1, TOKENS.ink));
            }
            Shape::Arc {
                c, r, start, sweep, ..
            } => {
                let steps = ((sweep.abs() * r * s as f64) / 6.0).clamp(8.0, 64.0) as usize;
                let pts: Vec<Pos2> = (0..=steps)
                    .map(|i| {
                        let a = start + sweep * i as f64 / steps as f64;
                        px(*c + V2::new(a.cos(), a.sin()) * *r)
                    })
                    .collect();
                painter.extend(ES::dashed_line(
                    &pts,
                    Stroke::new(1.0, TOKENS.plan_muted),
                    5.0,
                    4.0,
                ));
            }
            Shape::Text {
                at,
                text,
                size,
                angle,
                ink,
                mono,
            } => {
                let mut px_size = (*size as f32) * s;
                match ink {
                    Ink::Caption => px_size = px_size.clamp(10.5, 20.0),
                    // Cabinet widths and electrical codes only once there is room for them.
                    Ink::Label | Ink::Electrical if s < 0.05 => continue,
                    Ink::Label | Ink::Electrical => px_size = px_size.clamp(9.0, 12.0),
                    // Wall lengths stay readable until the plan is zoomed far out (below 1:125).
                    Ink::Dimension if s < 0.03 => continue,
                    _ => px_size = px_size.clamp(10.5, 13.0),
                }
                let p = px(*at);
                if !clip.contains(p) {
                    continue;
                }
                let family = if *mono {
                    numbers()
                } else if *ink == Ink::Caption {
                    strong()
                } else {
                    egui::FontFamily::Proportional
                };
                let color = if matches!(ink, Ink::Dimension | Ink::Label) {
                    TOKENS.plan_muted
                } else {
                    TOKENS.ink
                };
                text_centered(
                    painter,
                    p,
                    text,
                    FontId::new(px_size, family),
                    color,
                    *angle as f32,
                );
            }
        }
    }
}

/// Line width (px) and colour for each kind of stroke on the plan.
fn line_style(ink: Ink) -> (f32, Color32) {
    match ink {
        Ink::Window | Ink::Front | Ink::Item | Ink::ItemAbove => (1.0, TOKENS.ink),
        Ink::Electrical => (1.1, TOKENS.ink),
        Ink::Dimension | Ink::Circuit | Ink::Swing | Ink::Beyond => (1.0, TOKENS.plan_muted),
        _ => (1.4, TOKENS.ink),
    }
}

fn poly_overlaps(pts: &[Pos2], clip: Rect) -> bool {
    let mut r = Rect::NOTHING;
    for p in pts {
        r.extend_with(*p);
    }
    r.intersects(clip)
}
