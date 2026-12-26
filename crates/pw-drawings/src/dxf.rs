//! DXF export (AutoCAD R12, ASCII), the format every CAD program opens.
//!
//! Units are millimetres at 1:1. Every kind of line goes on its own named layer (WALLS, DOORS,
//! CABINETS, ELECTRICAL, …) so a draughtsman can switch them on and off. DXF's y axis points up, so
//! plan y is negated. Several drawings (the plan, the electrical layout, elevations) can share one
//! file, laid out side by side with their titles.

use std::fmt::Write;

use pw_geom::Vec2;

use crate::{Ink, Shape, bounds};

const LAYERS: [(&str, u8); 14] = [
    ("WALLS", 7),
    ("FLOORS", 9),
    ("DOORS", 7),
    ("WINDOWS", 5),
    ("ROOMS", 7),
    ("DIMENSIONS", 8),
    ("CABINETS", 3),
    ("WALL-UNITS", 3),
    ("ELECTRICAL", 1),
    ("LABELS", 8),
    ("SHEET", 7),
    ("BEYOND", 8),
    ("SECTIONS", 7),
    ("FILLS", 251),
];

struct Out {
    s: String,
    /// Anonymous blocks (`*D1`, `*D2`…) holding each dimension's drawn geometry.
    blocks: Vec<String>,
}

impl Out {
    fn pair(&mut self, code: i32, value: impl std::fmt::Display) {
        let _ = write!(self.s, "{code}\n{value}\n");
    }

    fn xy(&mut self, code: i32, p: Vec2) {
        self.pair(code, format!("{:.3}", p.x));
        self.pair(code + 10, format!("{:.3}", -p.y));
    }

    fn common(&mut self, kind: &str, ink: Ink, dashed: bool) {
        self.pair(0, kind);
        self.pair(8, ink.layer());
        if dashed {
            self.pair(6, "DASHED");
        }
    }

    fn polyline(&mut self, pts: &[Vec2], closed: bool, ink: Ink, dashed: bool) {
        if pts.len() < 2 {
            return;
        }
        self.common("POLYLINE", ink, dashed);
        self.pair(66, 1);
        self.pair(10, "0.0");
        self.pair(20, "0.0");
        self.pair(30, "0.0");
        self.pair(70, i32::from(closed));
        for p in pts {
            self.pair(0, "VERTEX");
            self.pair(8, ink.layer());
            self.xy(10, *p);
            self.pair(30, "0.0");
        }
        self.pair(0, "SEQEND");
        self.pair(8, ink.layer());
    }

    fn text(&mut self, at: Vec2, text: &str, height: f64, angle: f64, ink: Ink) {
        if text.is_empty() {
            return;
        }
        self.common("TEXT", ink, false);
        self.xy(10, at);
        self.pair(30, "0.0");
        self.pair(40, format!("{height:.1}"));
        self.pair(1, clean(text));
        // Plan angles turn clockwise (y down); DXF angles turn counter-clockwise (y up).
        self.pair(50, format!("{:.3}", -angle.to_degrees()));
        self.pair(72, 1); // centred
        self.xy(11, at);
        self.pair(31, "0.0");
        self.pair(73, 2); // middle
    }
}

/// R12 text is 8-bit; keep it plain ASCII so every program reads it the same.
fn clean(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{2009}' | '\u{202F}' | '\u{00A0}' => ' ',
            '²' => '2',
            '\u{2212}' => '-',
            '×' => 'x',
            '·' => '-',
            c if c.is_ascii() && !c.is_ascii_control() => c,
            _ => '?',
        })
        .collect()
}

fn entities(out: &mut Out, shapes: &[Shape], shift: Vec2) {
    let m = |p: Vec2| p + shift;
    for s in shapes {
        match s {
            Shape::Polygon { pts, ink } => {
                // Outlines on their layer; solid areas (walls, cut boards) also get SOLID
                // triangles on FILLS, so the fill can be switched off on its own.
                let pts: Vec<Vec2> = pts.iter().map(|p| m(*p)).collect();
                out.polyline(&pts, true, *ink, false);
                if matches!(ink, Ink::Wall | Ink::Cut) && pts.len() >= 3 {
                    for [a, b, c] in pw_geom::triangulate(&pts) {
                        out.pair(0, "SOLID");
                        out.pair(8, "FILLS");
                        out.xy(10, pts[a]);
                        out.pair(30, "0.0");
                        out.xy(11, pts[b]);
                        out.pair(31, "0.0");
                        out.xy(12, pts[c]);
                        out.pair(32, "0.0");
                        out.xy(13, pts[c]);
                        out.pair(33, "0.0");
                    }
                }
            }
            Shape::Dimension {
                from,
                to,
                vertical,
                line,
            } => {
                // A real DIMENSION: CAD programs read its value and can restyle it. Its look is
                // the anonymous block, drawn exactly as on the PDF.
                let (f, t) = (m(*from), m(*to));
                let ln = if *vertical { line + shift.x } else { line + shift.y };
                let name = format!("*D{}", out.blocks.len() + 1);
                let mut b = Out {
                    s: String::new(),
                    blocks: Vec::new(),
                };
                entities(
                    &mut b,
                    &Shape::explode_dimension(*from, *to, *vertical, *line),
                    shift,
                );
                out.blocks.push(format!(
                    "0\nBLOCK\n8\nDIMENSIONS\n2\n{name}\n70\n1\n10\n0.0\n20\n0.0\n30\n0.0\n3\n{name}\n{}0\nENDBLK\n8\nDIMENSIONS\n",
                    b.s
                ));
                let def = if *vertical {
                    Vec2::new(ln, t.y)
                } else {
                    Vec2::new(t.x, ln)
                };
                let mid = if *vertical {
                    Vec2::new(ln - 70.0, (f.y + t.y) / 2.0)
                } else {
                    Vec2::new((f.x + t.x) / 2.0, ln - 70.0)
                };
                out.pair(0, "DIMENSION");
                out.pair(8, "DIMENSIONS");
                out.pair(2, &name);
                out.pair(3, "STANDARD");
                out.xy(10, def);
                out.pair(30, "0.0");
                out.xy(11, mid);
                out.pair(31, "0.0");
                out.pair(70, 0);
                out.pair(1, "");
                out.xy(13, f);
                out.pair(33, "0.0");
                out.xy(14, t);
                out.pair(34, "0.0");
                out.pair(50, if *vertical { "90.0" } else { "0.0" });
            }
            Shape::Line { a, b, ink } => {
                out.common("LINE", *ink, matches!(ink, Ink::Swing | Ink::Circuit));
                out.xy(10, m(*a));
                out.pair(30, "0.0");
                out.xy(11, m(*b));
                out.pair(31, "0.0");
            }
            Shape::Polyline {
                pts,
                closed,
                dashed,
                ink,
            } => {
                let pts: Vec<Vec2> = pts.iter().map(|p| m(*p)).collect();
                out.polyline(&pts, *closed, *ink, *dashed);
            }
            Shape::Arc {
                c,
                r,
                start,
                sweep,
                ink,
            } => {
                let full = sweep.abs() >= std::f64::consts::TAU - 1e-9;
                out.common(if full { "CIRCLE" } else { "ARC" }, *ink, *ink == Ink::Swing);
                out.xy(10, m(*c));
                out.pair(30, "0.0");
                out.pair(40, format!("{r:.3}"));
                if !full {
                    // Flipping y reverses angles; DXF arcs always run counter-clockwise.
                    let (a0, a1) = (-start.to_degrees(), -(start + sweep).to_degrees());
                    let (from, to) = if a0 < a1 { (a0, a1) } else { (a1, a0) };
                    out.pair(50, format!("{:.4}", from.rem_euclid(360.0)));
                    out.pair(51, format!("{:.4}", to.rem_euclid(360.0)));
                }
            }
            Shape::Text {
                at,
                text,
                size,
                angle,
                ink,
                ..
            } => out.text(m(*at), text, *size, *angle, *ink),
        }
    }
}

/// One DXF holding every drawing in `drawings` (title, shapes), placed left to right with 3 m
/// between them and each title written above its drawing.
pub fn to_dxf(drawings: &[(String, Vec<Shape>)]) -> String {
    let mut out = Out {
        s: String::new(),
        blocks: Vec::new(),
    };
    out.pair(0, "SECTION");
    out.pair(2, "HEADER");
    out.pair(9, "$ACADVER");
    out.pair(1, "AC1009");
    out.pair(9, "$INSUNITS");
    out.pair(70, 4); // millimetres
    out.pair(0, "ENDSEC");

    out.pair(0, "SECTION");
    out.pair(2, "TABLES");
    out.pair(0, "TABLE");
    out.pair(2, "LTYPE");
    out.pair(70, 2);
    for (name, desc, pattern) in [
        ("CONTINUOUS", "Solid line", vec![]),
        ("DASHED", "Dashed __ __ __", vec![120.0, -80.0]),
    ] {
        out.pair(0, "LTYPE");
        out.pair(2, name);
        out.pair(70, 0);
        out.pair(3, desc);
        out.pair(72, 65);
        out.pair(73, pattern.len());
        out.pair(
            40,
            format!("{:.1}", pattern.iter().map(|v: &f64| v.abs()).sum::<f64>()),
        );
        for v in pattern {
            out.pair(49, format!("{v:.1}"));
        }
    }
    out.pair(0, "ENDTAB");
    out.pair(0, "TABLE");
    out.pair(2, "LAYER");
    out.pair(70, LAYERS.len());
    for (name, colour) in LAYERS {
        out.pair(0, "LAYER");
        out.pair(2, name);
        out.pair(70, 0);
        out.pair(62, colour);
        out.pair(6, "CONTINUOUS");
    }
    out.pair(0, "ENDTAB");
    out.pair(0, "TABLE");
    out.pair(2, "DIMSTYLE");
    out.pair(70, 1);
    out.pair(0, "DIMSTYLE");
    out.pair(2, "STANDARD");
    out.pair(70, 0);
    out.pair(0, "ENDTAB");
    out.pair(0, "ENDSEC");

    // Entities first (they create the dimension blocks), then BLOCKS before ENTITIES in the file.
    let mut ents = Out {
        s: String::new(),
        blocks: Vec::new(),
    };
    let mut x = 0.0;
    for (title, shapes) in drawings {
        let Some((lo, hi)) = bounds(shapes) else { continue };
        let shift = Vec2::new(x - lo.x, -lo.y);
        entities(&mut ents, shapes, shift);
        ents.text(
            Vec2::new(x + (hi.x - lo.x) / 2.0, -600.0),
            title,
            250.0,
            0.0,
            Ink::Sheet,
        );
        x += hi.x - lo.x + 3000.0;
    }
    out.pair(0, "SECTION");
    out.pair(2, "BLOCKS");
    for b in &ents.blocks {
        out.s.push_str(b);
    }
    out.pair(0, "ENDSEC");
    out.pair(0, "SECTION");
    out.pair(2, "ENTITIES");
    out.s.push_str(&ents.s);
    out.pair(0, "ENDSEC");
    out.pair(0, "EOF");
    out.s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_and_entities_are_written() {
        let shapes = vec![
            Shape::Line {
                a: Vec2::new(0.0, 0.0),
                b: Vec2::new(1000.0, 0.0),
                ink: Ink::Wall,
            },
            Shape::Text {
                at: Vec2::new(500.0, 500.0),
                text: "12.50 m²".into(),
                size: 100.0,
                angle: 0.0,
                ink: Ink::Caption,
                mono: true,
            },
        ];
        let dxf = to_dxf(&[("Plan".into(), shapes)]);
        assert!(dxf.is_ascii());
        assert!(dxf.contains("LAYER\n2\nWALLS"));
        assert!(dxf.contains("LINE\n8\nWALLS"));
        assert!(dxf.contains("12.50 m2"));
        assert!(dxf.trim_end().ends_with("EOF"));
        // y is flipped: the text 500 mm below the line in the plan is at y = −500 in the DXF.
        assert!(dxf.contains("TEXT\n8\nROOMS\n10\n500.000\n20\n-500.000"));
    }
}
