//! Layer 3: drawings.
//!
//! [`plan`] turns the design into a list of simple shapes in millimetres: wall outlines with gaps
//! for openings, door leaves and swings, window frames, cabinets and furniture, electrical points,
//! room captions and wall lengths. [`elevation`] draws one wall face as seen from the room. The
//! editor paints these same shapes on screen, and [`svg`], [`pdf`] and [`dxf`] write them to
//! files, so every export matches what the designer saw.

use pw_doc::{CabinetKind, DesignDocument, ElectricalKind, End, ItemKind, OpeningKind, Side};
use pw_geom::{Vec2, format_mm, round_mm};
use pw_topology::Room;
pub use pw_topology::outline::{WallFrame, WallOutline, wall_outlines};
use pw_topology::placement::{electrical_position, item_frame};

pub mod dxf;
mod elevation;
pub mod fonts;
pub mod pdf;
mod section;
mod sheets;
pub mod svg;
pub use elevation::{Elevation, elevation, elevation_faces};
pub use section::{Section, cabinet_sections, cut_at, sections_sheet};
pub use sheets::{Column, Sheet, Table, TableRow, drawing_set};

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
    /// Wall lengths and dimension lines.
    Dimension,
    /// Outline of a floor-standing cabinet, worktop or piece of furniture.
    Item,
    /// Outline of something above the cut plane (wall units): dashed on plans.
    ItemAbove,
    /// Light fill under an item, so it reads over the floor.
    Fill,
    /// Fronts, doors and drawers seen in an elevation.
    Front,
    /// Electrical symbols.
    Electrical,
    /// A switch's link to the lights it turns on.
    Circuit,
    /// Small labels: cabinet widths, circuit names.
    Label,
    /// Sheet borders and title blocks.
    Sheet,
    /// Things seen beyond the drawn face (furniture in the room, cabinets on side walls).
    Beyond,
    /// Boards cut by a section plane: filled solid.
    Cut,
}

impl Ink {
    /// The DXF layer a shape of this kind goes on.
    pub fn layer(self) -> &'static str {
        match self {
            Ink::Wall => "WALLS",
            Ink::Floor => "FLOORS",
            Ink::Door | Ink::Swing => "DOORS",
            Ink::Window => "WINDOWS",
            Ink::Caption => "ROOMS",
            Ink::Dimension => "DIMENSIONS",
            Ink::Item | Ink::Fill | Ink::Front => "CABINETS",
            Ink::ItemAbove => "WALL-UNITS",
            Ink::Electrical | Ink::Circuit => "ELECTRICAL",
            Ink::Label => "LABELS",
            Ink::Sheet => "SHEET",
            Ink::Beyond => "BEYOND",
            Ink::Cut => "SECTIONS",
        }
    }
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
    /// An outline (closed) or a path (open), solid or dashed, never filled.
    Polyline {
        pts: Vec<Vec2>,
        closed: bool,
        dashed: bool,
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
    /// A linear dimension between `from` and `to`, measured horizontally (`vertical: false`) or
    /// vertically, with its dimension line at `line` (a y for horizontal, an x for vertical).
    /// Drawn as lines and text everywhere except DXF, which writes a real DIMENSION entity.
    Dimension {
        from: Vec2,
        to: Vec2,
        vertical: bool,
        line: f64,
    },
}

impl Shape {
    /// The value a dimension shows, in whole millimetres.
    pub fn dimension_value(from: Vec2, to: Vec2, vertical: bool) -> i64 {
        round_mm(if vertical {
            (to.y - from.y).abs()
        } else {
            (to.x - from.x).abs()
        })
    }

    /// A dimension as plain lines and text: the dimension line, a tick and a short extension at
    /// each end, the value centred above it (or to its left, turned, when vertical).
    pub fn explode_dimension(from: Vec2, to: Vec2, vertical: bool, line: f64) -> Vec<Shape> {
        let tick = 40.0;
        let ink = Ink::Dimension;
        let text = format_mm(Self::dimension_value(from, to, vertical));
        let mut out = Vec::new();
        if vertical {
            let (y0, y1) = (from.y, to.y);
            out.push(Shape::Line {
                a: Vec2::new(line, y0),
                b: Vec2::new(line, y1),
                ink,
            });
            for y in [y0, y1] {
                out.push(Shape::Line {
                    a: Vec2::new(line - 60.0, y),
                    b: Vec2::new(line + 60.0, y),
                    ink,
                });
                out.push(Shape::Line {
                    a: Vec2::new(line - tick, y + tick),
                    b: Vec2::new(line + tick, y - tick),
                    ink,
                });
            }
            out.push(Shape::Text {
                at: Vec2::new(line - 70.0, (y0 + y1) / 2.0),
                text,
                size: 75.0,
                angle: -std::f64::consts::FRAC_PI_2,
                ink,
                mono: true,
            });
        } else {
            let (x0, x1) = (from.x, to.x);
            out.push(Shape::Line {
                a: Vec2::new(x0, line),
                b: Vec2::new(x1, line),
                ink,
            });
            for x in [x0, x1] {
                out.push(Shape::Line {
                    a: Vec2::new(x, line - 60.0),
                    b: Vec2::new(x, line + 60.0),
                    ink,
                });
                out.push(Shape::Line {
                    a: Vec2::new(x - tick, line + tick),
                    b: Vec2::new(x + tick, line - tick),
                    ink,
                });
            }
            out.push(Shape::Text {
                at: Vec2::new((x0 + x1) / 2.0, line - 70.0),
                text,
                size: 75.0,
                angle: 0.0,
                ink,
                mono: true,
            });
        }
        out
    }
}

/// The shapes with every dimension turned into lines and text, for renderers that draw plain
/// geometry (SVG, PDF, the editor).
pub fn explode(shapes: &[Shape]) -> std::borrow::Cow<'_, [Shape]> {
    if !shapes.iter().any(|s| matches!(s, Shape::Dimension { .. })) {
        return std::borrow::Cow::Borrowed(shapes);
    }
    let mut out = Vec::with_capacity(shapes.len() + 16);
    for s in shapes {
        match s {
            Shape::Dimension {
                from,
                to,
                vertical,
                line,
            } => {
                out.extend(Shape::explode_dimension(*from, *to, *vertical, *line));
            }
            other => out.push(other.clone()),
        }
    }
    std::borrow::Cow::Owned(out)
}

#[derive(Clone, Copy, Debug)]
pub struct PlanOptions {
    pub floors: bool,
    pub captions: bool,
    pub dimensions: bool,
    /// Cabinets, worktops and furniture.
    pub items: bool,
    /// Sockets, switches, lights and their links.
    pub electrical: bool,
}

impl Default for PlanOptions {
    fn default() -> Self {
        Self {
            floors: true,
            captions: true,
            dimensions: true,
            items: true,
            electrical: false,
        }
    }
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
    let mut above = Vec::new();
    if opts.items {
        plan_items(doc, &mut shapes, &mut above);
    }
    let mut texts = Vec::new();
    for out in wall_outlines(doc) {
        let Some(w) = doc.walls.get(&out.wall_id) else {
            continue;
        };
        let f = out.frame;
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
        // Solid runs between openings, along the wall.
        let mut runs: Vec<(f64, f64)> = Vec::new();
        let mut s = 0.0;
        for (g0, g1) in &gaps {
            if *g0 > s {
                runs.push((s, *g0));
            }
            s = s.max(*g1);
        }
        if f.len > s {
            runs.push((s, f.len));
        }
        for (r0, r1) in runs {
            shapes.push(Shape::Polygon {
                pts: out.band(r0, r1).to_vec(),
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
    shapes.extend(above);
    if opts.electrical {
        plan_electrical(doc, &mut shapes);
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

/// Cabinets and furniture on the plan. Floor-standing things are filled and outlined, worktops
/// over them; wall units are dashed (they are above the plan's cut) and returned in `above` to be
/// drawn after the walls.
fn plan_items(doc: &DesignDocument, shapes: &mut Vec<Shape>, above: &mut Vec<Shape>) {
    let mut worktops = Vec::new();
    for it in doc.items.values() {
        let Some(f) = item_frame(doc, it) else { continue };
        let fp = f.footprint().to_vec();
        let angle = upright(f.ax.y.atan2(f.ax.x));
        let centre = f.at(f.width / 2.0, f.depth / 2.0);
        match &it.kind {
            ItemKind::Cabinet(c) if c.kind == CabinetKind::Wall => {
                above.push(Shape::Polyline {
                    pts: fp,
                    closed: true,
                    dashed: true,
                    ink: Ink::ItemAbove,
                });
            }
            ItemKind::Worktop(_) => worktops.push(it),
            ItemKind::Cabinet(c) => {
                shapes.push(Shape::Polygon {
                    pts: fp.clone(),
                    ink: Ink::Fill,
                });
                shapes.push(Shape::Polyline {
                    pts: fp,
                    closed: true,
                    dashed: false,
                    ink: Ink::Item,
                });
                if c.kind != CabinetKind::Filler {
                    // The door line: where the carcass ends and the fronts begin.
                    let y = c.depth as f64;
                    shapes.push(Shape::Line {
                        a: f.at(0.0, y),
                        b: f.at(f.width, y),
                        ink: Ink::Item,
                    });
                }
                shapes.push(Shape::Text {
                    at: centre,
                    text: format!("{}", c.width),
                    size: 90.0,
                    angle,
                    ink: Ink::Label,
                    mono: true,
                });
            }
            ItemKind::Furniture(_) => {
                shapes.push(Shape::Polygon {
                    pts: fp.clone(),
                    ink: Ink::Fill,
                });
                shapes.push(Shape::Polyline {
                    pts: fp,
                    closed: true,
                    dashed: false,
                    ink: Ink::Item,
                });
                for p in pw_parametric::parts(it)
                    .iter()
                    .filter(|p| p.max[2] - p.min[2] > 0)
                {
                    // Inner outlines (arms, back, headboard) so a sofa reads as a sofa.
                    let r = f.rect(p.min[0] as f64, p.min[1] as f64, p.max[0] as f64, p.max[1] as f64);
                    if p.min[0] > 0
                        || p.min[1] > 0
                        || (p.max[0] as f64) < f.width
                        || (p.max[1] as f64) < f.depth
                    {
                        shapes.push(Shape::Polyline {
                            pts: r.to_vec(),
                            closed: true,
                            dashed: false,
                            ink: Ink::Item,
                        });
                    }
                }
                shapes.push(Shape::Text {
                    at: centre,
                    text: it.word(),
                    size: 100.0,
                    angle,
                    ink: Ink::Label,
                    mono: false,
                });
            }
        }
    }
    for it in worktops {
        let Some(f) = item_frame(doc, it) else { continue };
        let fp = f.footprint().to_vec();
        shapes.push(Shape::Polygon {
            pts: fp.clone(),
            ink: Ink::Fill,
        });
        shapes.push(Shape::Polyline {
            pts: fp,
            closed: true,
            dashed: false,
            ink: Ink::Item,
        });
        if let ItemKind::Worktop(w) = &it.kind {
            for c in &w.cutouts {
                let (x0, y0) = (c.x as f64, c.y as f64);
                let (x1, y1) = (x0 + c.width as f64, y0 + c.depth as f64);
                shapes.push(Shape::Polyline {
                    pts: f.rect(x0, y0, x1, y1).to_vec(),
                    closed: true,
                    dashed: false,
                    ink: Ink::Item,
                });
                let (a, b) = (f.at(x0, y0), f.at(x1, y1));
                if c.kind == pw_doc::CutoutKind::Hob {
                    // Four burners, as hobs are drawn.
                    let r = (c.width.min(c.depth) as f64 / 5.0).max(20.0);
                    for (u, v) in [(0.28, 0.3), (0.72, 0.3), (0.28, 0.7), (0.72, 0.7)] {
                        let at = f.at(x0 + (x1 - x0) * u, y0 + (y1 - y0) * v);
                        let ring: Vec<Vec2> = (0..16)
                            .map(|k| {
                                let t = k as f64 / 16.0 * std::f64::consts::TAU;
                                at + Vec2::new(t.cos(), t.sin()) * r
                            })
                            .collect();
                        shapes.push(Shape::Polyline {
                            pts: ring,
                            closed: true,
                            dashed: false,
                            ink: Ink::Item,
                        });
                    }
                } else {
                    // A sink or other hole: crossed, as a void is drawn.
                    shapes.push(Shape::Line { a, b, ink: Ink::Item });
                    shapes.push(Shape::Line {
                        a: f.at(x1, y0),
                        b: f.at(x0, y1),
                        ink: Ink::Item,
                    });
                }
            }
        }
    }
}

/// A short code for each electrical point, drawn inside its circle and explained in the legend.
pub fn electrical_code(k: ElectricalKind) -> &'static str {
    match k {
        ElectricalKind::Socket => "S",
        ElectricalKind::DoubleSocket => "SS",
        ElectricalKind::Switch => "SW",
        ElectricalKind::CookerUnit => "CU",
        ElectricalKind::Light => "",
        ElectricalKind::Spotlight => "",
    }
}

/// Where a point's symbol is drawn: wall points just in front of their wall face.
pub fn electrical_symbol_at(doc: &DesignDocument, e: &pw_doc::ElectricalPoint) -> Option<Vec2> {
    let (p, _, facing) = electrical_position(doc, e)?;
    Some(match facing {
        Some(n) => p + n * 130.0,
        None => p,
    })
}

/// Electrical symbols: wall points as labelled circles joined to their wall, lights as crossed
/// circles, and dashed links from each switch to its lights.
fn plan_electrical(doc: &DesignDocument, shapes: &mut Vec<Shape>) {
    for e in doc.electrical.values() {
        let Some((p, _, facing)) = electrical_position(doc, e) else {
            continue;
        };
        let Some(c) = electrical_symbol_at(doc, e) else {
            continue;
        };
        if let Some(n) = facing {
            let r = 90.0;
            shapes.push(Shape::Line {
                a: p,
                b: c - n * r,
                ink: Ink::Electrical,
            });
            shapes.push(Shape::Arc {
                c,
                r,
                start: 0.0,
                sweep: std::f64::consts::TAU,
                ink: Ink::Electrical,
            });
            shapes.push(Shape::Text {
                at: c,
                text: electrical_code(e.kind).to_owned(),
                size: 70.0,
                angle: 0.0,
                ink: Ink::Electrical,
                mono: false,
            });
        } else {
            let r = if e.kind == ElectricalKind::Spotlight {
                70.0
            } else {
                140.0
            };
            shapes.push(Shape::Arc {
                c,
                r,
                start: 0.0,
                sweep: std::f64::consts::TAU,
                ink: Ink::Electrical,
            });
            let k = r * std::f64::consts::FRAC_1_SQRT_2;
            for (a, b) in [
                (Vec2::new(-k, -k), Vec2::new(k, k)),
                (Vec2::new(-k, k), Vec2::new(k, -k)),
            ] {
                shapes.push(Shape::Line {
                    a: c + a,
                    b: c + b,
                    ink: Ink::Electrical,
                });
            }
        }
        if !e.circuit.is_empty() {
            shapes.push(Shape::Text {
                at: c + Vec2::new(0.0, 190.0),
                text: e.circuit.clone(),
                size: 70.0,
                angle: 0.0,
                ink: Ink::Label,
                mono: true,
            });
        }
    }
    for sw in doc
        .electrical
        .values()
        .filter(|e| e.kind == ElectricalKind::Switch)
    {
        let Some(a) = electrical_symbol_at(doc, sw) else {
            continue;
        };
        for l in sw.controls.iter().filter_map(|id| doc.electrical.get(id)) {
            let Some(b) = electrical_symbol_at(doc, l) else {
                continue;
            };
            // A gentle bow, the way switch wiring is usually sketched on a layout.
            let d = b - a;
            let bow = Vec2::new(-d.y, d.x) * 0.12;
            let pts: Vec<Vec2> = (0..=16)
                .map(|i| {
                    let t = i as f64 / 16.0;
                    let q = a + d * t;
                    q + bow * (4.0 * t * (1.0 - t))
                })
                .collect();
            shapes.push(Shape::Polyline {
                pts,
                closed: false,
                dashed: true,
                ink: Ink::Circuit,
            });
        }
    }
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
            Shape::Polyline { pts, .. } => pts.iter().for_each(|p| add(*p)),
            Shape::Arc { c, r, .. } => {
                add(*c + Vec2::new(-r, -r));
                add(*c + Vec2::new(*r, *r));
            }
            Shape::Text { at, .. } => add(*at),
            Shape::Dimension {
                from,
                to,
                vertical,
                line,
            } => {
                for e in Shape::explode_dimension(*from, *to, *vertical, *line) {
                    if let Some((a, b)) = bounds(std::slice::from_ref(&e)) {
                        add(a);
                        add(b);
                    }
                }
            }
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
    fn an_l_corner_is_mitred_to_a_square_outer_corner() {
        let mut d = DesignDocument::new();
        pw_topology::add_wall(&mut d, PointMm::new(0, 0), PointMm::new(3000, 0), 200, 2700).unwrap();
        pw_topology::add_wall(&mut d, PointMm::new(3000, 0), PointMm::new(3000, 2000), 200, 2700).unwrap();
        let shapes = plan(&d, &[], PlanOptions::default());
        let pts: Vec<Vec2> = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Polygon { pts, ink: Ink::Wall } => Some(pts.clone()),
                _ => None,
            })
            .flatten()
            .collect();
        // Both walls reach the outer corner (3100, -100) and the inner corner (2900, 100).
        for c in [Vec2::new(3100.0, -100.0), Vec2::new(2900.0, 100.0)] {
            assert_eq!(
                pts.iter().filter(|p| (**p - c).length() < 1e-6).count(),
                2,
                "{c:?}"
            );
        }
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
