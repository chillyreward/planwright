//! SVG export of a plan or an elevation. Units are millimetres, so the file measures true at 1:1.

use std::fmt::Write;

use pw_geom::Vec2;

use crate::{Ink, Shape, bounds};

/// Colours and weights for the exported drawing (the editor's paper look).
#[derive(Clone, Debug)]
pub struct SvgStyle {
    pub paper: &'static str,
    pub ink: &'static str,
    pub floor: &'static str,
    pub muted: &'static str,
    pub margin_mm: f64,
}

impl Default for SvgStyle {
    fn default() -> Self {
        Self {
            paper: "#F7F5F0",
            ink: "#2B2F33",
            floor: "#EFEBE2",
            muted: "#5F6368",
            margin_mm: 600.0,
        }
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn pt(p: Vec2) -> String {
    format!("{:.1},{:.1}", p.x, p.y)
}

/// Line weight (mm), colour and dash pattern for a stroke of each kind.
fn stroke(ink: Ink, style: &SvgStyle) -> (f64, &'static str, String) {
    let dashed = r#" stroke-dasharray="60 40""#.to_owned();
    match ink {
        Ink::Window | Ink::Front | Ink::ItemAbove => (10.0, style.ink, String::new()),
        Ink::Item | Ink::Electrical => (12.0, style.ink, String::new()),
        Ink::Dimension | Ink::Beyond => (6.0, style.muted, String::new()),
        Ink::Swing | Ink::Circuit => (8.0, style.muted, dashed),
        _ => (18.0, style.ink, String::new()),
    }
}

/// The shapes as a standalone SVG document. `title` goes into `<title>` for screen readers.
pub fn to_svg(shapes: &[Shape], title: &str, style: &SvgStyle) -> String {
    let (lo, hi) = bounds(shapes).unwrap_or((Vec2::new(0.0, 0.0), Vec2::new(1000.0, 1000.0)));
    let m = style.margin_mm;
    let (x, y, w, h) = (lo.x - m, lo.y - m, hi.x - lo.x + 2.0 * m, hi.y - lo.y + 2.0 * m);
    let mut s = String::new();
    let _ = writeln!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{x:.0} {y:.0} {w:.0} {h:.0}" width="{:.0}mm" height="{:.0}mm" role="img">"#,
        w / 50.0,
        h / 50.0
    );
    let _ = writeln!(s, "<title>{}</title>", esc(title));
    let _ = writeln!(
        s,
        "<desc>Floor plan at 1:50, drawn by Planwright. Units in the drawing are millimetres.</desc>"
    );
    let _ = writeln!(
        s,
        r#"<rect x="{x:.0}" y="{y:.0}" width="{w:.0}" height="{h:.0}" fill="{}"/>"#,
        style.paper
    );
    let shapes = crate::explode(shapes);
    for shape in shapes.iter() {
        match shape {
            Shape::Dimension { .. } => {} // already exploded above
            Shape::Polygon { pts, ink } => {
                let fill = match ink {
                    Ink::Floor => style.floor,
                    Ink::Fill => "#FFFFFF",
                    _ => style.ink,
                };
                let d: Vec<String> = pts.iter().map(|p| pt(*p)).collect();
                let _ = writeln!(s, r#"<polygon points="{}" fill="{fill}"/>"#, d.join(" "));
            }
            Shape::Line { a, b, ink } => {
                let (wgt, colour, dash) = stroke(*ink, style);
                let _ = writeln!(
                    s,
                    r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{colour}" stroke-width="{wgt}"{dash}/>"#,
                    a.x, a.y, b.x, b.y
                );
            }
            Shape::Polyline {
                pts,
                closed,
                dashed,
                ink,
            } => {
                let (wgt, colour, dash) = stroke(*ink, style);
                let dash = if *dashed {
                    r#" stroke-dasharray="60 40""#.to_owned()
                } else {
                    dash
                };
                let tag = if *closed { "polygon" } else { "polyline" };
                let d: Vec<String> = pts.iter().map(|p| pt(*p)).collect();
                let _ = writeln!(
                    s,
                    r#"<{tag} points="{}" fill="none" stroke="{colour}" stroke-width="{wgt}" stroke-linejoin="round"{dash}/>"#,
                    d.join(" ")
                );
            }
            Shape::Arc {
                c,
                r,
                sweep,
                ink: Ink::Electrical,
                ..
            } if sweep.abs() >= std::f64::consts::TAU - 1e-9 => {
                let _ = writeln!(
                    s,
                    r##"<circle cx="{:.1}" cy="{:.1}" r="{r:.1}" fill="#FFFFFF" stroke="{}" stroke-width="12"/>"##,
                    c.x, c.y, style.ink
                );
            }
            Shape::Arc {
                c, r, start, sweep, ..
            } => {
                let p0 = *c + Vec2::new(start.cos(), start.sin()) * *r;
                let e = start + sweep;
                let p1 = *c + Vec2::new(e.cos(), e.sin()) * *r;
                let large = u8::from(sweep.abs() > std::f64::consts::PI);
                let flag = u8::from(*sweep > 0.0);
                let _ = writeln!(
                    s,
                    r#"<path d="M{} A{r:.1},{r:.1} 0 {large} {flag} {}" fill="none" stroke="{}" stroke-width="10" stroke-dasharray="40 30"/>"#,
                    pt(p0),
                    pt(p1),
                    style.muted
                );
            }
            Shape::Text {
                at,
                text,
                size,
                angle,
                ink,
                mono,
            } => {
                let fam = if *mono {
                    "IBM Plex Mono, ui-monospace, monospace"
                } else {
                    "IBM Plex Sans, system-ui, sans-serif"
                };
                let colour = if matches!(ink, Ink::Dimension | Ink::Label) {
                    style.muted
                } else {
                    style.ink
                };
                let weight = if *ink == Ink::Caption && !mono { 600 } else { 400 };
                let _ = writeln!(
                    s,
                    r#"<text x="{:.1}" y="{:.1}" font-family="{fam}" font-size="{size:.0}" font-weight="{weight}" fill="{colour}" text-anchor="middle" dominant-baseline="middle" transform="rotate({:.2} {:.1} {:.1})">{}</text>"#,
                    at.x,
                    at.y,
                    angle.to_degrees(),
                    at.x,
                    at.y,
                    esc(text)
                );
            }
        }
    }
    s.push_str("</svg>\n");
    s
}
