//! Walking through the model without passing through walls.
//!
//! The walker is a circle in the plan. Everything a person would bump into at body height is a set
//! of plan segments: the outline of every stretch of wall, with door openings left open. Windows
//! do not let anyone through, so the wall is treated as solid across them. A step is tried in a
//! few sub-steps; each one pushes the circle back out of any segment it overlaps, which makes the
//! walker slide along a wall instead of stopping dead when walking into it at an angle.

use pw_doc::{DesignDocument, OpeningKind};
use pw_geom::{Vec2, project_on_segment};
use pw_topology::outline::wall_outlines;

/// The plan segments a walker cannot cross, in mm.
#[derive(Clone, Debug, Default)]
pub struct Obstacles {
    segments: Vec<(Vec2, Vec2)>,
}

impl Obstacles {
    pub fn from_doc(doc: &DesignDocument) -> Self {
        let mut segments = Vec::new();
        for o in wall_outlines(doc) {
            let len = o.frame.len;
            let mut doors: Vec<(f64, f64)> = doc
                .openings
                .values()
                .filter(|op| op.wall_id == o.wall_id && op.kind == OpeningKind::Door)
                .map(|op| {
                    let half = op.width as f64 / 2.0;
                    (op.offset as f64 - half, op.offset as f64 + half)
                })
                .collect();
            doors.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut s = 0.0;
            let mut runs = Vec::new();
            for (d0, d1) in doors {
                if d0 > s {
                    runs.push((s, d0));
                }
                s = s.max(d1);
            }
            if len > s {
                runs.push((s, len));
            }
            for (r0, r1) in runs {
                let q = o.band(r0, r1);
                for i in 0..4 {
                    segments.push((q[i], q[(i + 1) % 4]));
                }
            }
        }
        Self { segments }
    }

    pub fn len(&self) -> usize {
        self.segments.len()
    }

    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    /// Where a circle of `radius` mm at `from` ends up when it tries to move by `delta` mm.
    pub fn slide(&self, from: Vec2, delta: Vec2, radius: f64) -> Vec2 {
        let steps = ((delta.length() / (radius / 2.0)).ceil() as usize).clamp(1, 64);
        let step = delta * (1.0 / steps as f64);
        let mut p = from;
        for _ in 0..steps {
            p = p + step;
            // A few passes settle corners where two segments push at once.
            for _ in 0..4 {
                let mut moved = false;
                for (a, b) in &self.segments {
                    let proj = project_on_segment(p, *a, *b);
                    let off = p - proj.point;
                    let d = off.length();
                    if d < radius {
                        let push = match off.normalized() {
                            Some(n) => n * (radius - d),
                            // Exactly on the line: push back the way we came.
                            None => step.normalized().map_or(Vec2::new(0.0, 0.0), |s| s * -(radius)),
                        };
                        p = p + push;
                        moved = true;
                    }
                }
                if !moved {
                    break;
                }
            }
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_doc::{End, Opening, Side};
    use pw_geom::PointMm;

    /// A 4 × 3 m room (200 mm walls) with a 900 mm door in the middle of the bottom wall.
    fn room_with_door() -> DesignDocument {
        let mut d = DesignDocument::new();
        let pts = [(0, 0), (4000, 0), (4000, 3000), (0, 3000)];
        for i in 0..4 {
            let (a, b) = (pts[i], pts[(i + 1) % 4]);
            pw_topology::add_wall(&mut d, PointMm::new(a.0, a.1), PointMm::new(b.0, b.1), 200, 2700).unwrap();
        }
        let (wid, w) = d
            .walls
            .iter()
            .find(|(_, w)| {
                let (a, b) = d.wall_ends(w).unwrap();
                a.y == 3000 && b.y == 3000
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .unwrap();
        let (a, _) = d.wall_ends(&w).unwrap();
        let offset = (a.x - 2000).abs();
        d.openings.insert(
            "o1".into(),
            Opening {
                id: "o1".into(),
                wall_id: wid,
                kind: OpeningKind::Door,
                offset,
                width: 900,
                height: 2100,
                sill_height: 0,
                hinge: End::A,
                swing: Side::Positive,
            },
        );
        d
    }

    #[test]
    fn walking_into_a_wall_stops_one_radius_from_its_face() {
        let obs = Obstacles::from_doc(&room_with_door());
        // Walk right from the middle of the room, far past the right wall (inner face x = 3900).
        let end = obs.slide(Vec2::new(2000.0, 1500.0), Vec2::new(5000.0, 0.0), 250.0);
        assert!((end.x - 3650.0).abs() < 1.0, "{end:?}");
        assert!((end.y - 1500.0).abs() < 1.0);
    }

    #[test]
    fn walking_at_an_angle_into_a_wall_slides_along_it() {
        let obs = Obstacles::from_doc(&room_with_door());
        let end = obs.slide(Vec2::new(1000.0, 1500.0), Vec2::new(4000.0, -400.0), 250.0);
        assert!((end.x - 3650.0).abs() < 1.0, "{end:?}");
        assert!(end.y < 1500.0 - 300.0, "kept moving along the wall: {end:?}");
    }

    #[test]
    fn a_door_lets_the_walker_out_and_a_wall_does_not() {
        let obs = Obstacles::from_doc(&room_with_door());
        let through_door = obs.slide(Vec2::new(2000.0, 2000.0), Vec2::new(0.0, 2500.0), 250.0);
        assert!(through_door.y > 4000.0, "{through_door:?}");
        let into_wall = obs.slide(Vec2::new(1000.0, 2000.0), Vec2::new(0.0, 2500.0), 250.0);
        assert!(into_wall.y < 2900.0 - 249.0, "{into_wall:?}");
    }
}
