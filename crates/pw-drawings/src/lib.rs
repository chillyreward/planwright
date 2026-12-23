//! Layer 3: drawings.
//!
//! [`plan`] turns the design into a list of simple shapes in millimetres: wall outlines with gaps
//! for openings, door leaves and swings, window frames, room captions and wall lengths. The editor
//! paints these same shapes on screen and [`svg::to_svg`] writes them to a file, so the exported
//! plan always matches what the designer saw.

use std::collections::BTreeMap;

use pw_doc::{DesignDocument, End, OpeningKind, Side, Wall};
use pw_geom::{Vec2, cross, format_mm, round_mm};
use pw_topology::Room;

pub mod svg;

/// What a shape represents; each renderer picks the colour and line weight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ink {
    /// Solid wall fill.
    Wall,
    /// Floor of a room (a very light fill).
    Floor,
    /// Door leaf and jambs.
    Door,
    /// Door swing arc.
    Swing,
    /// Window frame and glass.
    Window,
    /// Room name and area.
    Caption,
    /// Wall lengths.
    Dimension,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Polygon {
        pts: Vec<Vec2>,
        ink: Ink,
    },
    Line {
        a: Vec2,
        b: Vec2,
        ink: Ink,
    },
    /// Angles in radians in plan space (+y down); `sweep` is signed.
    Arc {
        c: Vec2,
        r: f64,
        start: f64,
        sweep: f64,
        ink: Ink,
    },
    /// `size` is the text height in mm; `angle` in radians, already turned to read upright.
    Text {
        at: Vec2,
        text: String,
        size: f64,
        angle: f64,
        ink: Ink,
        mono: bool,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct PlanOptions {
    pub floors: bool,
    pub captions: bool,
    pub dimensions: bool,
}

impl Default for PlanOptions {
    fn default() -> Self {
        Self {
            floors: true,
            captions: true,
            dimensions: true,
        }
    }
}

/// The geometry of one wall that renderers and hit tests share.
#[derive(Clone, Copy, Debug)]
pub struct WallFrame {
    pub a: Vec2,
    pub b: Vec2,
    /// Unit direction a → b.
    pub u: Vec2,
    /// Unit normal (positive side).
    pub n: Vec2,
    pub len: f64,
    pub half: f64,
}

impl WallFrame {
    pub fn of(doc: &DesignDocument, w: &Wall) -> Option<Self> {
        let (a, b) = doc.wall_ends(w)?;
        let (a, b) = (a.to_vec2(), b.to_vec2());
        let u = (b - a).normalized()?;
        Some(Self {
            a,
            b,
            u,
            n: u.normal(),
            len: (b - a).length(),
            half: w.thickness as f64 / 2.0,
        })
    }

    /// The point `s` mm along the centreline and `side` mm off it (positive side is +).
    pub fn at(&self, s: f64, side: f64) -> Vec2 {
        self.a + self.u * s + self.n * side
    }

    /// The rectangle of the wall between `s0` and `s1` along it.
    pub fn band(&self, s0: f64, s1: f64) -> Vec<Vec2> {
        vec![
            self.at(s0, -self.half),
            self.at(s1, -self.half),
            self.at(s1, self.half),
            self.at(s0, self.half),
        ]
    }
}

/// How far each wall end runs past its corner so joined walls meet without a notch: half the
/// thickness of the thickest other wall that meets it at an angle.
fn end_extensions(doc: &DesignDocument) -> BTreeMap<(String, bool), f64> {
    let mut out = BTreeMap::new();
    let frames: BTreeMap<&str, WallFrame> = doc
        .walls
        .values()
        .filter_map(|w| WallFrame::of(doc, w).map(|f| (w.id.as_str(), f)))
        .collect();
    for w in doc.walls.values() {
        let Some(f) = frames.get(w.id.as_str()) else {
            continue;
        };
        for (vid, is_a) in [(&w.a, true), (&w.b, false)] {
            let ext = doc
                .walls
                .values()
                .filter(|o| o.id != w.id && (o.a == *vid || o.b == *vid))
                .filter_map(|o| frames.get(o.id.as_str()).map(|of| (o, of)))
                .filter(|(_, of)| cross(f.u, of.u).abs() > 1e-6)
                .map(|(o, _)| o.thickness as f64 / 2.0)
                .fold(0.0_f64, f64::max);
            out.insert((w.id.clone(), is_a), ext);
        }
    }
    out
}

/// The plan as shapes, in drawing order (floors, walls, openings, text).
pub fn plan(doc: &DesignDocument, rooms: &[Room], opts: PlanOptions) -> Vec<Shape> {
    let mut shapes = Vec::new();
    if opts.floors {
        for r in rooms {
            shapes.push(Shape::Polygon {
                pts: r.floor.clone(),
                ink: Ink::Floor,
            });
        }
    }
    let ext = end_extensions(doc);
    let mut texts = Vec::new();
    for w in doc.walls.values() {
        let Some(f) = WallFrame::of(doc, w) else { continue };
        let ea = ext.get(&(w.id.clone(), true)).copied().unwrap_or(0.0);
        let eb = ext.get(&(w.id.clone(), false)).copied().unwrap_or(0.0);
        let mut gaps: Vec<(f64, f64)> = doc
            .openings
            .values()
            .filter(|o| o.wall_id == w.id)
            .map(|o| {
                (
                    o.offset as f64 - o.width as f64 / 2.0,
                    o.offset as f64 + o.width as f64 / 2.0,
                )
            })
            .collect();
        gaps.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut s = -ea;
        for (g0, g1) in &gaps {
            if *g0 > s {
                shapes.push(Shape::Polygon {
                    pts: f.band(s, *g0),
                    ink: Ink::Wall,
                });
            }
            s = s.max(*g1);
        }
        if f.len + eb > s {
            shapes.push(Shape::Polygon {
                pts: f.band(s, f.len + eb),
                ink: Ink::Wall,
            });
        }
        if opts.dimensions {
            let mid = f.at(f.len / 2.0, f.half + 160.0);
            texts.push(Shape::Text {
                at: mid,
                text: format_mm(round_mm(f.len)),
                size: 110.0,
                angle: upright(f.u.y.atan2(f.u.x)),
                ink: Ink::Dimension,
                mono: true,
            });
        }
    }
    for o in doc.openings.values() {
        let Some(w) = doc.walls.get(&o.wall_id) else {
            continue;
        };
        let Some(f) = WallFrame::of(doc, w) else { continue };
        let (s0, s1) = (
            o.offset as f64 - o.width as f64 / 2.0,
            o.offset as f64 + o.width as f64 / 2.0,
        );
        match o.kind {
            OpeningKind::Door => {
                let side = if o.swing == Side::Positive { 1.0 } else { -1.0 };
                let (sh, so) = if o.hinge == End::A { (s0, s1) } else { (s1, s0) };
                let hinge = f.at(sh, side * f.half);
                let closed = f.at(so, side * f.half);
                let tip = hinge + f.n * (side * o.width as f64);
                shapes.push(Shape::Line {
                    a: f.at(s0, -f.half),
                    b: f.at(s0, f.half),
                    ink: Ink::Door,
                });
                shapes.push(Shape::Line {
                    a: f.at(s1, -f.half),
                    b: f.at(s1, f.half),
                    ink: Ink::Door,
                });
                shapes.push(Shape::Line {
                    a: hinge,
                    b: tip,
                    ink: Ink::Door,
                });
                let start = (tip - hinge).y.atan2((tip - hinge).x);
                let end = (closed - hinge).y.atan2((closed - hinge).x);
                let mut sweep = end - start;
                while sweep > std::f64::consts::PI {
                    sweep -= std::f64::consts::TAU;
                }
                while sweep < -std::f64::consts::PI {
                    sweep += std::f64::consts::TAU;
                }
                shapes.push(Shape::Arc {
                    c: hinge,
                    r: o.width as f64,
                    start,
                    sweep,
                    ink: Ink::Swing,
                });
            }
            OpeningKind::Window => {
                for side in [-f.half, 0.0, f.half] {
                    shapes.push(Shape::Line {
                        a: f.at(s0, side),
                        b: f.at(s1, side),
                        ink: Ink::Window,
                    });
                }
                shapes.push(Shape::Line {
                    a: f.at(s0, -f.half),
                    b: f.at(s0, f.half),
                    ink: Ink::Window,
                });
                shapes.push(Shape::Line {
                    a: f.at(s1, -f.half),
                    b: f.at(s1, f.half),
                    ink: Ink::Window,
                });
            }
        }
    }
    if opts.captions {
        for r in rooms {
            let name = r.name.clone().unwrap_or_else(|| "Room".into());
            shapes.push(Shape::Text {
                at: r.label_at + Vec2::new(0.0, -90.0),
                text: name,
                size: 170.0,
                angle: 0.0,
                ink: Ink::Caption,
                mono: false,
            });
            shapes.push(Shape::Text {
                at: r.label_at + Vec2::new(0.0, 130.0),
                text: format!("{:.2} m²", r.area_m2()),
                size: 130.0,
                angle: 0.0,
                ink: Ink::Caption,
                mono: true,
            });
        }
    }
    shapes.extend(texts);
    shapes
}

/// Turns a text angle so the text never reads upside down.
pub fn upright(a: f64) -> f64 {
    use std::f64::consts::{FRAC_PI_2, PI};
    let mut a = a;
    if a > FRAC_PI_2 + 1e-9 {
        a -= PI;
    } else if a <= -FRAC_PI_2 + 1e-9 {
        a += PI;
    }
    a
}

/// Smallest box around the shapes: (min, max).
pub fn bounds(shapes: &[Shape]) -> Option<(Vec2, Vec2)> {
    let mut lo = Vec2::new(f64::INFINITY, f64::INFINITY);
    let mut hi = Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut add = |p: Vec2| {
        lo = Vec2::new(lo.x.min(p.x), lo.y.min(p.y));
        hi = Vec2::new(hi.x.max(p.x), hi.y.max(p.y));
    };
    for s in shapes {
        match s {
            Shape::Polygon { pts, .. } => pts.iter().for_each(|p| add(*p)),
            Shape::Line { a, b, .. } => {
                add(*a);
                add(*b);
            }
            Shape::Arc { c, r, .. } => {
                add(*c + Vec2::new(-r, -r));
                add(*c + Vec2::new(*r, *r));
            }
            Shape::Text { at, .. } => add(*at),
        }
    }
    lo.x.is_finite().then_some((lo, hi))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_geom::PointMm;

    #[test]
    fn a_door_leaves_a_gap_in_its_wall() {
        let mut d = DesignDocument::new();
        let w = pw_topology::add_wall(&mut d, PointMm::new(0, 0), PointMm::new(3000, 0), 100, 2700)
            .unwrap()
            .remove(0);
        d.openings.insert(
            "o1".into(),
            pw_doc::Opening {
                id: "o1".into(),
                wall_id: w,
                kind: OpeningKind::Door,
                offset: 1500,
                width: 800,
                height: 2100,
                sill_height: 0,
                hinge: End::A,
                swing: Side::Positive,
            },
        );
        let shapes = plan(&d, &[], PlanOptions::default());
        let walls = shapes
            .iter()
            .filter(|s| matches!(s, Shape::Polygon { ink: Ink::Wall, .. }))
            .count();
        assert_eq!(walls, 2);
        assert!(
            shapes
                .iter()
                .any(|s| matches!(s, Shape::Arc { r, .. } if (*r - 800.0).abs() < 1e-9))
        );
    }

    #[test]
    fn text_never_reads_upside_down() {
        for deg in [-180.0_f64, -135.0, -90.0, 0.0, 90.0, 135.0, 180.0] {
            let a = upright(deg.to_radians());
            assert!(
                a > -std::f64::consts::FRAC_PI_2 - 1e-9 && a <= std::f64::consts::FRAC_PI_2 + 1e-9,
                "{deg}"
            );
        }
    }
}
