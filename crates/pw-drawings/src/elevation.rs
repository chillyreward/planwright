//! Elevations: one wall face as you see it standing in the room, with its doors and windows, the
//! cabinets against it, its electrical points, and the dimensions a carpenter and an electrician
//! work from.
//!
//! Coordinates: x runs left to right as seen by someone facing the wall, from the wall's left end
//! (mm); y is minus the height above the floor, so the drawing reads the right way up in the same
//! y-down space as the plan.

use pw_doc::{DesignDocument, End, ItemKind, OpeningKind, Side};
use pw_geom::{Vec2, format_mm};
use pw_parametric::{FrontKind, Role};
use pw_topology::Room;
use pw_topology::outline::WallFrame;

use crate::{Ink, Shape, electrical_code};

/// One drawn wall face.
#[derive(Clone, Debug)]
pub struct Elevation {
    pub wall_id: String,
    pub side: Side,
    /// "Kitchen, wall w3", or "Wall w3, positive side" when the room has no name.
    pub name: String,
    pub shapes: Vec<Shape>,
}

/// Every wall face with a cabinet or an electrical point on it, in a stable order.
pub fn elevation_faces(doc: &DesignDocument, rooms: &[Room]) -> Vec<(String, Side, String)> {
    let mut faces: Vec<(String, Side)> = Vec::new();
    for (w, s, _) in doc.items.values().filter_map(|i| i.on_wall()) {
        faces.push((w.to_owned(), s));
    }
    for (w, s, _) in doc.electrical.values().filter_map(|e| e.on_wall()) {
        faces.push((w.to_owned(), s));
    }
    faces.sort_by(|a, b| (a.0.as_str(), side_rank(a.1)).cmp(&(b.0.as_str(), side_rank(b.1))));
    faces.dedup();
    faces
        .into_iter()
        .map(|(w, s)| {
            let name = face_name(doc, rooms, &w, s);
            (w, s, name)
        })
        .collect()
}

fn side_rank(s: Side) -> u8 {
    match s {
        Side::Positive => 0,
        Side::Negative => 1,
    }
}

fn sign(s: Side) -> f64 {
    match s {
        Side::Positive => 1.0,
        Side::Negative => -1.0,
    }
}

fn face_name(doc: &DesignDocument, rooms: &[Room], wall: &str, side: Side) -> String {
    let room = doc
        .walls
        .get(wall)
        .and_then(|w| WallFrame::of(doc, w))
        .and_then(|f| pw_topology::room_at(rooms, f.at(f.len / 2.0, sign(side) * (f.half + 300.0))))
        .and_then(|r| r.name.clone());
    match room {
        Some(r) => format!("{r}, wall {wall}"),
        None => format!(
            "Wall {wall}, {} side",
            if side == Side::Positive {
                "positive"
            } else {
                "negative"
            }
        ),
    }
}

/// Draws one wall face. `None` when the wall does not exist.
pub fn elevation(doc: &DesignDocument, rooms: &[Room], wall_id: &str, side: Side) -> Option<Elevation> {
    let w = doc.walls.get(wall_id)?;
    let f = WallFrame::of(doc, w)?;
    let len = f.len;
    let height = w.height as f64;
    // Along the wall (from end a) to the x the viewer sees.
    let x_of = |s: f64| if side == Side::Positive { s } else { len - s };
    let mut sh: Vec<Shape> = Vec::new();
    let rect = |x0: f64, z0: f64, x1: f64, z1: f64| -> Vec<Vec2> {
        vec![
            Vec2::new(x0.min(x1), -z0),
            Vec2::new(x0.max(x1), -z0),
            Vec2::new(x0.max(x1), -z1),
            Vec2::new(x0.min(x1), -z1),
        ]
    };
    let outline = |sh: &mut Vec<Shape>, pts: Vec<Vec2>, ink: Ink, dashed: bool| {
        sh.push(Shape::Polyline {
            pts,
            closed: true,
            dashed,
            ink,
        });
    };

    // The wall face and the floor.
    outline(&mut sh, rect(0.0, 0.0, len, height), Ink::Wall, false);
    sh.push(Shape::Line {
        a: Vec2::new(-250.0, 0.0),
        b: Vec2::new(len + 250.0, 0.0),
        ink: Ink::Wall,
    });

    // Doors and windows.
    for o in doc.openings.values().filter(|o| o.wall_id == wall_id) {
        let (s0, s1) = (
            o.offset as f64 - o.width as f64 / 2.0,
            o.offset as f64 + o.width as f64 / 2.0,
        );
        let (x0, x1) = (x_of(s0).min(x_of(s1)), x_of(s0).max(x_of(s1)));
        let (z0, z1) = (o.sill_height as f64, (o.sill_height + o.height) as f64);
        match o.kind {
            OpeningKind::Window => {
                outline(&mut sh, rect(x0, z0, x1, z1), Ink::Window, false);
                outline(
                    &mut sh,
                    rect(x0 + 50.0, z0 + 50.0, x1 - 50.0, z1 - 50.0),
                    Ink::Window,
                    false,
                );
            }
            OpeningKind::Door => {
                outline(&mut sh, rect(x0, z0, x1, z1), Ink::Door, false);
                // The usual mark: two lines from the opening edge meet at the hinge side.
                let hinge_s = if o.hinge == End::A { s0 } else { s1 };
                let hx = x_of(hinge_s);
                let ox = if (hx - x0).abs() < 1e-6 { x1 } else { x0 };
                let mid = Vec2::new(hx, -(z0 + z1) / 2.0);
                for z in [z0, z1] {
                    sh.push(Shape::Line {
                        a: Vec2::new(ox, -z),
                        b: mid,
                        ink: Ink::Swing,
                    });
                }
            }
        }
    }

    // What stands in the room in front of this face, drawn faintly behind the face's own items:
    // cabinets on the side walls in profile, furniture in the nearer half of the room.
    let k = sign(side);
    if let Some(room) = pw_topology::room_at(rooms, f.at(len / 2.0, k * (f.half + 300.0))) {
        let depth_of = |p: Vec2| (p - f.a).dot(f.n) * k - f.half;
        let reach = room.floor.iter().map(|p| depth_of(*p)).fold(0.0_f64, f64::max) / 2.0;
        for it in doc.items.values() {
            if it
                .on_wall()
                .is_some_and(|(wid, sd, _)| wid == wall_id && sd == side)
            {
                continue;
            }
            let Some(fr) = pw_topology::placement::item_frame(doc, it) else {
                continue;
            };
            let centre = fr.at(fr.width / 2.0, fr.depth / 2.0);
            if !pw_topology::room_at(rooms, centre).is_some_and(|r| std::ptr::eq(r, room)) {
                continue;
            }
            let near = fr
                .footprint()
                .iter()
                .map(|p| depth_of(*p))
                .fold(f64::INFINITY, f64::min);
            if near > reach {
                continue;
            }
            for p in pw_parametric::parts(it) {
                // Only what shows from outside: no backs, drawer boxes or shelves.
                if matches!(p.role, Role::Drawer | Role::Back) || p.name.starts_with("Shelf") {
                    continue;
                }
                let xs: Vec<f64> = [
                    (p.min[0], p.min[1]),
                    (p.max[0], p.min[1]),
                    (p.max[0], p.max[1]),
                    (p.min[0], p.max[1]),
                ]
                .iter()
                .map(|&(x, y)| x_of((fr.at(x as f64, y as f64) - f.a).dot(f.u)))
                .collect();
                let x0 = xs.iter().copied().fold(f64::INFINITY, f64::min).max(0.0);
                let x1 = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max).min(len);
                if x1 - x0 < 1.0 {
                    continue;
                }
                let (z0, z1) = (fr.z0 + p.min[2] as f64, fr.z0 + p.max[2] as f64);
                outline(&mut sh, rect(x0, z0, x1, z1.min(height)), Ink::Beyond, false);
            }
        }
    }

    // Cabinets, worktops and furniture against this face.
    let mut base_marks: Vec<f64> = Vec::new();
    let mut upper_marks: Vec<f64> = Vec::new();
    let mut levels: Vec<f64> = vec![0.0, height];
    for it in doc.items.values() {
        let Some((wid, sd, off)) = it.on_wall() else {
            continue;
        };
        if wid != wall_id || sd != side {
            continue;
        }
        let z_base = it.elevation() as f64;
        // An item's own x (along its width) to the viewer's x.
        let ix = |x: f64| x_of(off as f64 + x);
        let (a, b) = (ix(0.0), ix(it.width() as f64));
        let (xl, xr) = (a.min(b), a.max(b));
        let top = z_base + it.height() as f64;
        levels.push(top);
        if z_base > 0.0 {
            levels.push(z_base);
        }
        let marks = if z_base >= 1000.0 {
            &mut upper_marks
        } else {
            &mut base_marks
        };
        if !matches!(it.kind, ItemKind::Worktop(_)) {
            marks.extend([xl, xr]);
        }
        match &it.kind {
            ItemKind::Worktop(_) => {
                sh.push(Shape::Polygon {
                    pts: rect(xl, z_base, xr, top),
                    ink: Ink::Fill,
                });
                outline(&mut sh, rect(xl, z_base, xr, top), Ink::Item, false);
            }
            ItemKind::Furniture(_) => {
                for p in pw_parametric::parts(it) {
                    let (a, b) = (ix(p.min[0] as f64), ix(p.max[0] as f64));
                    outline(
                        &mut sh,
                        rect(a, z_base + p.min[2] as f64, b, z_base + p.max[2] as f64),
                        Ink::Item,
                        false,
                    );
                }
            }
            ItemKind::Cabinet(c) => {
                if c.plinth > 0 {
                    levels.push(z_base + c.plinth as f64);
                }
                // Carcass silhouette, then what you see in front of it.
                outline(
                    &mut sh,
                    rect(xl, z_base + c.plinth as f64, xr, top),
                    Ink::Item,
                    false,
                );
                for p in pw_parametric::parts(it) {
                    if !matches!(p.role, Role::Front | Role::Plinth) {
                        continue;
                    }
                    let (a, b) = (ix(p.min[0] as f64), ix(p.max[0] as f64));
                    let (pz0, pz1) = (z_base + p.min[2] as f64, z_base + p.max[2] as f64);
                    let r = rect(a, pz0, b, pz1);
                    sh.push(Shape::Polygon {
                        pts: r.clone(),
                        ink: Ink::Fill,
                    });
                    outline(&mut sh, r, Ink::Front, false);
                    if let Some(FrontKind::Door { hinge }) = p.front {
                        // Hinge end A is the item's x = 0 side; the viewer may see it on the right.
                        let hx = if hinge == End::A { a } else { b };
                        let ox = if hinge == End::A { b } else { a };
                        let mid = Vec2::new(hx, -(pz0 + pz1) / 2.0);
                        for z in [pz0, pz1] {
                            sh.push(Shape::Polyline {
                                pts: vec![Vec2::new(ox, -z), mid],
                                closed: false,
                                dashed: true,
                                ink: Ink::Swing,
                            });
                        }
                    }
                }
                sh.push(Shape::Text {
                    at: Vec2::new((xl + xr) / 2.0, -(z_base + top) / 2.0),
                    text: format!("{}", c.width),
                    size: 80.0,
                    angle: 0.0,
                    ink: Ink::Label,
                    mono: true,
                });
            }
        }
    }

    // Electrical points on this face, with their heights.
    for e in doc.electrical.values() {
        let Some((wid, sd, off)) = e.on_wall() else {
            continue;
        };
        if wid != wall_id || sd != side {
            continue;
        }
        let pw_doc::ElectricalMount::Wall { height: h, .. } = e.mount else {
            continue;
        };
        let (x, z) = (x_of(off as f64), h as f64);
        let half = match e.kind {
            pw_doc::ElectricalKind::DoubleSocket | pw_doc::ElectricalKind::CookerUnit => 73.0,
            _ => 43.0,
        };
        outline(
            &mut sh,
            rect(x - half, z - 43.0, x + half, z + 43.0),
            Ink::Electrical,
            false,
        );
        sh.push(Shape::Text {
            at: Vec2::new(x, -z),
            text: electrical_code(e.kind).to_owned(),
            size: 50.0,
            angle: 0.0,
            ink: Ink::Electrical,
            mono: false,
        });
        sh.push(Shape::Text {
            at: Vec2::new(x, -z + 110.0),
            text: format!("h {}", format_mm(h)),
            size: 55.0,
            angle: 0.0,
            ink: Ink::Label,
            mono: true,
        });
    }

    // Dimensions: cabinet widths under the floor line (and over the wall units), the whole wall on
    // top, and the heights of every level at the left.
    for (marks, y) in [(&mut base_marks, 280.0), (&mut upper_marks, -(height + 160.0))] {
        marks.sort_by(f64::total_cmp);
        marks.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        for pair in marks.windows(2) {
            if pair[1] - pair[0] >= 1.0 {
                dim_h(&mut sh, pair[0], pair[1], y);
            }
        }
    }
    dim_h(&mut sh, 0.0, len, -(height + 420.0));
    levels.sort_by(f64::total_cmp);
    levels.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    for pair in levels.windows(2) {
        if pair[1] - pair[0] >= 1.0 {
            dim_v(&mut sh, -320.0, pair[0], pair[1]);
        }
    }
    Some(Elevation {
        wall_id: wall_id.to_owned(),
        side,
        name: face_name(doc, rooms, wall_id, side),
        shapes: sh,
    })
}

/// A horizontal dimension from x0 to x1 drawn at height `y` (drawing coordinates).
fn dim_h(sh: &mut Vec<Shape>, x0: f64, x1: f64, y: f64) {
    sh.push(Shape::Dimension {
        from: Vec2::new(x0, y),
        to: Vec2::new(x1, y),
        vertical: false,
        line: y,
    });
}

/// A vertical dimension at `x` between heights z0 and z1 (mm above the floor).
fn dim_v(sh: &mut Vec<Shape>, x: f64, z0: f64, z1: f64) {
    sh.push(Shape::Dimension {
        from: Vec2::new(x, -z0),
        to: Vec2::new(x, -z1),
        vertical: true,
        line: x,
    });
}
