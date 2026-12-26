//! Cabinet sections: each kind of cabinet in the design cut through its front, seen from the side,
//! so a carpenter sees how the boards meet, where shelves and drawer boxes sit, the plinth set-back
//! and the worktop over it.
//!
//! Coordinates: x runs from the wall (0) out to the front; y is minus the height above the floor,
//! so the drawing reads the right way up in the same y-down space as the plan.

use std::collections::BTreeMap;

use pw_doc::{CabinetKind, DesignDocument, ItemKind};
use pw_geom::Vec2;
use pw_parametric::{FrontKind, Part, Role};

use crate::{Ink, Shape};

/// One cabinet configuration cut through: its title, the items it stands for and the drawing.
#[derive(Clone, Debug)]
pub struct Section {
    pub title: String,
    pub items: Vec<String>,
    pub shapes: Vec<Shape>,
}

/// What makes two cabinets look the same in section (the width does not change a section).
type Key = (u8, i64, i64, i64, i64, u8, u8, u8, i64, i64);

fn key(c: &pw_doc::Cabinet, elevation: i64) -> Key {
    (
        CabinetKind::ALL.iter().position(|k| *k == c.kind).unwrap_or(0) as u8,
        c.height,
        c.depth,
        c.plinth,
        elevation,
        c.doors,
        c.drawers,
        c.shelves,
        c.board,
        c.back,
    )
}

/// Where to cut: through the middle of the first door or drawer front, so a pair of doors is not
/// cut through the 3 mm joint between them.
pub fn cut_at(parts: &[Part], width: i64) -> i64 {
    parts
        .iter()
        .find(|p| matches!(p.front, Some(FrontKind::Door { .. }) | Some(FrontKind::Drawer)))
        .map_or(width / 2, |p| (p.min[0] + p.max[0]) / 2)
}

/// One section per distinct cabinet (fillers have nothing to show), laid out left to right.
pub fn cabinet_sections(doc: &DesignDocument) -> Vec<Section> {
    let mut groups: BTreeMap<Key, Vec<&pw_doc::Item>> = BTreeMap::new();
    for it in doc.items.values() {
        if let ItemKind::Cabinet(c) = &it.kind
            && c.kind != CabinetKind::Filler
        {
            groups.entry(key(c, it.elevation())).or_default().push(it);
        }
    }
    let mut out = Vec::new();
    for items in groups.values() {
        let Some(first) = items.first() else { continue };
        let ItemKind::Cabinet(c) = &first.kind else {
            continue;
        };
        let z_base = first.elevation() as f64;
        let parts = pw_parametric::parts(first);
        let xc = cut_at(&parts, c.width);
        let mut sh: Vec<Shape> = Vec::new();
        let rect = |y0: f64, z0: f64, y1: f64, z1: f64| {
            vec![
                Vec2::new(y0, -z0),
                Vec2::new(y1, -z0),
                Vec2::new(y1, -z1),
                Vec2::new(y0, -z1),
            ]
        };
        let top = z_base + c.total_height() as f64;

        // The wall behind and the floor.
        sh.push(Shape::Polyline {
            pts: vec![
                Vec2::new(-120.0, 0.0),
                Vec2::new(0.0, 0.0),
                Vec2::new(0.0, -(top + 250.0)),
                Vec2::new(-120.0, -(top + 250.0)),
            ],
            closed: false,
            dashed: false,
            ink: Ink::Wall,
        });
        sh.push(Shape::Line {
            a: Vec2::new(0.0, 0.0),
            b: Vec2::new(c.reach() as f64 + 300.0, 0.0),
            ink: Ink::Wall,
        });

        // Beyond first (outlines), then the cut boards on top (solid).
        for cut in [false, true] {
            for p in &parts {
                let is_cut = p.min[0] < xc && xc < p.max[0];
                let beyond = p.min[0] >= xc;
                if is_cut != cut || (!is_cut && !beyond) {
                    continue;
                }
                let r = rect(
                    p.min[1] as f64,
                    z_base + p.min[2] as f64,
                    p.max[1] as f64,
                    z_base + p.max[2] as f64,
                );
                if is_cut {
                    let ink = if p.role == Role::Front {
                        Ink::Front
                    } else {
                        Ink::Cut
                    };
                    if ink == Ink::Front {
                        // Fronts cut through: outlined and filled white, so they read as a door.
                        sh.push(Shape::Polygon {
                            pts: r.clone(),
                            ink: Ink::Fill,
                        });
                        sh.push(Shape::Polyline {
                            pts: r,
                            closed: true,
                            dashed: false,
                            ink: Ink::Cut,
                        });
                    } else {
                        sh.push(Shape::Polygon { pts: r, ink });
                    }
                } else {
                    sh.push(Shape::Polyline {
                        pts: r,
                        closed: true,
                        dashed: false,
                        ink: Ink::Beyond,
                    });
                }
            }
        }

        // A worktop over this cabinet, if one is fitted over any of these units.
        let mut levels: Vec<f64> = vec![0.0, z_base, z_base + c.plinth as f64, top];
        let worktop = if c.kind.on_floor() {
            items.iter().find_map(|it| worktop_over(doc, it))
        } else {
            None
        };
        if let Some((d, t, z)) = worktop {
            let (z0, z1) = (z as f64, (z + t) as f64);
            sh.push(Shape::Polygon {
                pts: rect(0.0, z0, d as f64, z1),
                ink: Ink::Cut,
            });
            levels.push(z1);
            sh.push(Shape::Dimension {
                from: Vec2::new(0.0, -z1),
                to: Vec2::new(d as f64, -z1),
                vertical: false,
                line: -(z1 + 200.0),
            });
        }

        // Dimensions: depth and front under the floor, heights on the right.
        let (d, reach) = (c.depth as f64, c.reach() as f64);
        sh.push(Shape::Dimension {
            from: Vec2::new(0.0, 0.0),
            to: Vec2::new(d, 0.0),
            vertical: false,
            line: 260.0,
        });
        sh.push(Shape::Dimension {
            from: Vec2::new(0.0, 0.0),
            to: Vec2::new(reach, 0.0),
            vertical: false,
            line: 480.0,
        });
        levels.sort_by(f64::total_cmp);
        levels.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        let xr = reach + 320.0;
        for pair in levels.windows(2) {
            sh.push(Shape::Dimension {
                from: Vec2::new(xr, -pair[0]),
                to: Vec2::new(xr, -pair[1]),
                vertical: true,
                line: xr,
            });
        }

        let ids: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
        let mut kind = c.kind.word().to_owned();
        if let Some(f) = kind.get_mut(0..1) {
            f.make_ascii_uppercase();
        }
        let head = format!("{kind} {} × {}", c.total_height(), c.depth);
        let mut what: Vec<String> = Vec::new();
        if c.doors > 0 {
            what.push(format!("{} door{}", c.doors, if c.doors == 1 { "" } else { "s" }));
        }
        if c.drawers > 0 {
            what.push(format!(
                "{} drawer{}",
                c.drawers,
                if c.drawers == 1 { "" } else { "s" }
            ));
        }
        if c.shelves > 0 {
            what.push(format!(
                "{} shel{}",
                c.shelves,
                if c.shelves == 1 { "f" } else { "ves" }
            ));
        }
        let title = format!("{head}, {}", what.join(", "));
        let mut lines = vec![(head, Ink::Caption), (what.join(", "), Ink::Label)];
        // Long lists of units wrap, five ids to a line.
        for chunk in ids.chunks(5) {
            lines.push((chunk.join(" "), Ink::Label));
        }
        for (k, (text, ink)) in lines.into_iter().enumerate() {
            sh.push(Shape::Text {
                at: Vec2::new(reach / 2.0, -(top + 900.0) + 130.0 * k as f64),
                text,
                size: 90.0,
                angle: 0.0,
                ink,
                mono: false,
            });
        }
        out.push(Section {
            title,
            items: ids,
            shapes: sh,
        });
    }
    out
}

/// Depth, thickness and underside height of a worktop on the same wall face as `it`, over it.
fn worktop_over(doc: &DesignDocument, it: &pw_doc::Item) -> Option<(i64, i64, i64)> {
    let (wall, side, off) = it.on_wall()?;
    let (a0, a1) = (off, off + it.width());
    doc.items.values().find_map(|w| {
        let ItemKind::Worktop(t) = &w.kind else {
            return None;
        };
        let (ww, ws, wo) = w.on_wall()?;
        let overlaps = ww == wall && ws == side && wo < a1 && a0 < wo + t.length;
        overlaps.then_some((t.depth, t.thickness, w.elevation()))
    })
}

/// All sections side by side, 900 mm apart, as one drawing.
pub fn sections_sheet(sections: &[Section]) -> Vec<Shape> {
    let mut out = Vec::new();
    let mut x = 0.0;
    for s in sections {
        let Some((lo, hi)) = crate::bounds(&s.shapes) else {
            continue;
        };
        let shift = Vec2::new(x - lo.x, 0.0);
        out.extend(s.shapes.iter().map(|sh| shifted(sh, shift)));
        x += hi.x - lo.x + 900.0;
    }
    out
}

fn shifted(s: &Shape, d: Vec2) -> Shape {
    let m = |p: &Vec2| *p + d;
    match s {
        Shape::Polygon { pts, ink } => Shape::Polygon {
            pts: pts.iter().map(m).collect(),
            ink: *ink,
        },
        Shape::Line { a, b, ink } => Shape::Line {
            a: m(a),
            b: m(b),
            ink: *ink,
        },
        Shape::Polyline {
            pts,
            closed,
            dashed,
            ink,
        } => Shape::Polyline {
            pts: pts.iter().map(m).collect(),
            closed: *closed,
            dashed: *dashed,
            ink: *ink,
        },
        Shape::Arc {
            c,
            r,
            start,
            sweep,
            ink,
        } => Shape::Arc {
            c: m(c),
            r: *r,
            start: *start,
            sweep: *sweep,
            ink: *ink,
        },
        Shape::Text {
            at,
            text,
            size,
            angle,
            ink,
            mono,
        } => Shape::Text {
            at: m(at),
            text: text.clone(),
            size: *size,
            angle: *angle,
            ink: *ink,
            mono: *mono,
        },
        Shape::Dimension {
            from,
            to,
            vertical,
            line,
        } => Shape::Dimension {
            from: m(from),
            to: m(to),
            vertical: *vertical,
            line: line + if *vertical { d.x } else { d.y },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_doc::{Cabinet, CabinetKind};

    #[test]
    fn the_cut_misses_the_joint_between_two_doors() {
        let c = Cabinet::standard(CabinetKind::Base, 600);
        let item = pw_doc::Item {
            id: "i1".into(),
            kind: ItemKind::Cabinet(c),
            mount: pw_doc::Mount::Floor {
                x: 0,
                y: 0,
                rotation: 0,
            },
        };
        let parts = pw_parametric::parts(&item);
        let xc = cut_at(&parts, 600);
        let cut: Vec<&str> = parts
            .iter()
            .filter(|p| p.min[0] < xc && xc < p.max[0])
            .map(|p| p.name.as_str())
            .collect();
        for name in [
            "Door 1",
            "Bottom",
            "Shelf 1",
            "Back",
            "Plinth",
            "Front rail",
            "Back rail",
        ] {
            assert!(cut.contains(&name), "{name} not cut: {cut:?}");
        }
        assert!(!cut.contains(&"Door 2"));
    }
}
