//! Snapping: where a click or drag should land.
//!
//! The editor passes the pointer position in millimetres and a tolerance (a few screen pixels in
//! mm); [`snap`] returns the point to use and why, so the canvas can show a marker and guide line.
//! Priority, highest first: an existing corner, a wall's midpoint, the foot of a perpendicular from
//! the previous point onto a wall, anywhere on a wall, an angle step from the previous point, the
//! grid.

use pw_doc::DesignDocument;
use pw_geom::{Vec2, project_on_segment};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapKind {
    Free,
    Grid,
    Corner,
    Midpoint,
    Perpendicular,
    OnWall,
    Angle,
}

impl SnapKind {
    /// Short word for the status bar and screen readers.
    pub fn word(self) -> &'static str {
        match self {
            SnapKind::Free => "free",
            SnapKind::Grid => "grid",
            SnapKind::Corner => "corner",
            SnapKind::Midpoint => "midpoint",
            SnapKind::Perpendicular => "perpendicular",
            SnapKind::OnWall => "on wall",
            SnapKind::Angle => "angle",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SnapQuery<'a> {
    pub cursor: Vec2,
    /// How close (mm) the pointer must be for object snaps.
    pub tolerance: f64,
    /// The previous point of a wall being drawn, for angle and perpendicular snaps.
    pub from: Option<Vec2>,
    pub grid: Option<f64>,
    /// Angle step in degrees (for example 15); `None` turns angle snapping off.
    pub angle_step: Option<f64>,
    /// Corners to ignore (the corner being dragged).
    pub ignore: &'a [&'a str],
    /// Snap to corners, midpoints and walls.
    pub objects: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    pub point: Vec2,
    pub kind: SnapKind,
    /// A guide line to draw (for angle and perpendicular snaps).
    pub guide: Option<(Vec2, Vec2)>,
}

fn round_to(v: f64, step: f64) -> f64 {
    (v / step).round() * step
}

pub fn snap(doc: &DesignDocument, q: &SnapQuery<'_>) -> Snap {
    let c = q.cursor;
    if q.objects {
        // Corners.
        let corner = doc
            .vertices
            .values()
            .filter(|v| !q.ignore.contains(&v.id.as_str()))
            .map(|v| Vec2::new(v.x as f64, v.y as f64))
            .map(|p| (p, (p - c).length()))
            .filter(|(_, d)| *d <= q.tolerance)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((p, _)) = corner {
            return Snap {
                point: p,
                kind: SnapKind::Corner,
                guide: None,
            };
        }
        let walls: Vec<(Vec2, Vec2)> = doc
            .walls
            .values()
            .filter(|w| !q.ignore.contains(&w.a.as_str()) && !q.ignore.contains(&w.b.as_str()))
            .filter_map(|w| doc.wall_ends(w).map(|(a, b)| (a.to_vec2(), b.to_vec2())))
            .collect();
        // Midpoints.
        for (a, b) in &walls {
            let m = (*a + *b) * 0.5;
            if (m - c).length() <= q.tolerance {
                return Snap {
                    point: Vec2::new(m.x.round(), m.y.round()),
                    kind: SnapKind::Midpoint,
                    guide: None,
                };
            }
        }
        // Perpendicular foot from the previous point.
        if let Some(f) = q.from {
            for (a, b) in &walls {
                let foot = project_on_segment(f, *a, *b);
                if foot.t > 0.0 && foot.t < 1.0 && (foot.point - c).length() <= q.tolerance {
                    return Snap {
                        point: foot.point,
                        kind: SnapKind::Perpendicular,
                        guide: Some((f, foot.point)),
                    };
                }
            }
        }
        // Anywhere on a wall's centreline.
        let on = walls
            .iter()
            .map(|(a, b)| project_on_segment(c, *a, *b))
            .filter(|p| p.distance <= q.tolerance)
            .min_by(|x, y| x.distance.total_cmp(&y.distance));
        if let Some(p) = on {
            // Keep a whole-mm position along the wall when it is axis-aligned.
            return Snap {
                point: p.point,
                kind: SnapKind::OnWall,
                guide: None,
            };
        }
    }
    // Angle steps from the previous point, with the length rounded to 10 mm (type a length for exact).
    if let (Some(f), Some(step)) = (q.from, q.angle_step) {
        let d = c - f;
        let len = d.length();
        if len > 1.0 {
            let ang = d.y.atan2(d.x);
            let st = step.to_radians();
            let snapped = round_to(ang, st);
            let dir = Vec2::new(snapped.cos(), snapped.sin());
            let off = (d - dir * d.dot(dir)).length();
            if off <= q.tolerance.max(len * 0.035) {
                let l = round_to(d.dot(dir), 10.0);
                let p = f + dir * l;
                let p = Vec2::new(p.x.round(), p.y.round());
                return Snap {
                    point: p,
                    kind: SnapKind::Angle,
                    guide: Some((f, p)),
                };
            }
        }
    }
    if let Some(g) = q.grid {
        return Snap {
            point: Vec2::new(round_to(c.x, g), round_to(c.y, g)),
            kind: SnapKind::Grid,
            guide: None,
        };
    }
    Snap {
        point: Vec2::new(c.x.round(), c.y.round()),
        kind: SnapKind::Free,
        guide: None,
    }
}
