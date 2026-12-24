//! Wall outlines: the footprint of every wall, with its ends finished where walls meet.
//!
//! The plan drawing fills these outlines and the 3D model extrudes them, so a corner looks the same
//! in both. At a corner where exactly two walls meet at an angle, both ends are mitred to a shared
//! point on each side. Anywhere else (T-junctions, crossings, straight joins) a wall's end is square
//! and pushed past the corner by half the thickest wall it meets, so joined walls overlap instead of
//! leaving a notch. A wall end that touches nothing is a free end: square, exactly at the corner.

use std::collections::BTreeMap;

use pw_doc::{DesignDocument, Wall};
use pw_geom::{Vec2, cross, line_intersection};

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

/// How a wall end is finished where it meets other walls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EndCap {
    /// Square end, this far past the corner (0 for a free end).
    Extend(f64),
    /// Mitred against the one other wall at this corner: the corner points on the wall's
    /// negative and positive sides.
    Mitre { neg: Vec2, pos: Vec2 },
}

/// One wall's footprint.
#[derive(Clone, Debug)]
pub struct WallOutline {
    pub wall_id: String,
    pub frame: WallFrame,
    pub height: f64,
    pub cap_a: EndCap,
    pub cap_b: EndCap,
    /// True when nothing else touches this end of the wall.
    pub free_a: bool,
    pub free_b: bool,
}

impl WallOutline {
    /// The corner points (negative side, positive side) where the wall's `a` end finishes.
    pub fn end_a(&self) -> (Vec2, Vec2) {
        let f = &self.frame;
        match self.cap_a {
            EndCap::Mitre { neg, pos } => (neg, pos),
            EndCap::Extend(e) => (f.at(-e, -f.half), f.at(-e, f.half)),
        }
    }

    /// The corner points (negative side, positive side) where the wall's `b` end finishes.
    pub fn end_b(&self) -> (Vec2, Vec2) {
        let f = &self.frame;
        match self.cap_b {
            EndCap::Mitre { neg, pos } => (neg, pos),
            EndCap::Extend(e) => (f.at(f.len + e, -f.half), f.at(f.len + e, f.half)),
        }
    }

    /// The footprint of the wall between `s0` and `s1` mm along it, as
    /// `[neg at s0, neg at s1, pos at s1, pos at s0]`. A run that starts at (or before) the `a` end
    /// or finishes at (or past) the `b` end takes that end's finish.
    pub fn band(&self, s0: f64, s1: f64) -> [Vec2; 4] {
        let f = &self.frame;
        let (a_neg, a_pos) = if s0 <= 0.0 {
            self.end_a()
        } else {
            (f.at(s0, -f.half), f.at(s0, f.half))
        };
        let (b_neg, b_pos) = if s1 >= f.len {
            self.end_b()
        } else {
            (f.at(s1, -f.half), f.at(s1, f.half))
        };
        [a_neg, b_neg, b_pos, a_pos]
    }
}

/// Every wall's outline, in wall-id order.
pub fn wall_outlines(doc: &DesignDocument) -> Vec<WallOutline> {
    let frames: BTreeMap<&str, WallFrame> = doc
        .walls
        .values()
        .filter_map(|w| WallFrame::of(doc, w).map(|f| (w.id.as_str(), f)))
        .collect();
    let mut out = Vec::new();
    for w in doc.walls.values() {
        let Some(f) = frames.get(w.id.as_str()) else {
            continue;
        };
        let mut caps = [EndCap::Extend(0.0); 2];
        let mut free = [true; 2];
        for (i, (vid, is_a)) in [(&w.a, true), (&w.b, false)].into_iter().enumerate() {
            let others: Vec<(&Wall, &WallFrame)> = doc
                .walls
                .values()
                .filter(|o| o.id != w.id && (o.a == *vid || o.b == *vid))
                .filter_map(|o| frames.get(o.id.as_str()).map(|of| (o, of)))
                .collect();
            free[i] = others.is_empty();
            let angled: Vec<&(&Wall, &WallFrame)> = others
                .iter()
                .filter(|(_, of)| cross(f.u, of.u).abs() > 1e-6)
                .collect();
            caps[i] = match others.as_slice() {
                [(o, of)] if !angled.is_empty() => {
                    mitre(f, is_a, of, o.a == *vid).unwrap_or(EndCap::Extend(of.half))
                }
                _ => EndCap::Extend(
                    angled
                        .iter()
                        .map(|(o, _)| o.thickness as f64 / 2.0)
                        .fold(0.0_f64, f64::max),
                ),
            };
        }
        out.push(WallOutline {
            wall_id: w.id.clone(),
            frame: *f,
            height: w.height as f64,
            cap_a: caps[0],
            cap_b: caps[1],
            free_a: free[0],
            free_b: free[1],
        });
    }
    out
}

/// Mitre between wall `f` (meeting the corner at its `a` end when `f_at_a`) and wall `g`.
fn mitre(f: &WallFrame, f_at_a: bool, g: &WallFrame, g_at_a: bool) -> Option<EndCap> {
    let v = if f_at_a { f.a } else { f.b };
    // Directions pointing away from the corner, and their normals.
    let d1 = if f_at_a { f.u } else { f.u * -1.0 };
    let d2 = if g_at_a { g.u } else { g.u * -1.0 };
    let (n1, n2) = (d1.normal(), d2.normal());
    let p_plus = line_intersection(v + n1 * f.half, d1, v - n2 * g.half, d2)?;
    let p_minus = line_intersection(v - n1 * f.half, d1, v + n2 * g.half, d2)?;
    let limit = 4.0 * f.half.max(g.half) + 1.0;
    if (p_plus - v).length() > limit || (p_minus - v).length() > limit {
        return None;
    }
    // `n1` is the wall's own normal at end a and the reverse at end b.
    Some(if f_at_a {
        EndCap::Mitre {
            neg: p_minus,
            pos: p_plus,
        }
    } else {
        EndCap::Mitre {
            neg: p_plus,
            pos: p_minus,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_geom::PointMm;

    #[test]
    fn a_lone_wall_has_two_free_square_ends() {
        let mut d = DesignDocument::new();
        crate::add_wall(&mut d, PointMm::new(0, 0), PointMm::new(3000, 0), 200, 2700).unwrap();
        let o = &wall_outlines(&d)[0];
        assert!(o.free_a && o.free_b);
        let [a_neg, b_neg, b_pos, a_pos] = o.band(0.0, 3000.0);
        // +y is down, so the positive side (normal (0, 1)) is below the wall.
        assert_eq!(a_neg, Vec2::new(0.0, -100.0));
        assert_eq!(b_neg, Vec2::new(3000.0, -100.0));
        assert_eq!(b_pos, Vec2::new(3000.0, 100.0));
        assert_eq!(a_pos, Vec2::new(0.0, 100.0));
    }

    #[test]
    fn a_t_stem_reaches_the_far_face_of_the_wall_it_meets() {
        let mut d = DesignDocument::new();
        crate::add_wall(&mut d, PointMm::new(0, 0), PointMm::new(4000, 0), 200, 2700).unwrap();
        crate::add_wall(&mut d, PointMm::new(2000, 0), PointMm::new(2000, 3000), 100, 2700).unwrap();
        let stem = wall_outlines(&d)
            .into_iter()
            .find(|o| o.frame.u.y.abs() > 0.5)
            .unwrap();
        // The stem runs (2000,0) → (2000,3000) or back; its corner end is pushed 100 mm past y = 0.
        let (n, p) = if stem.frame.a.y == 0.0 {
            stem.end_a()
        } else {
            stem.end_b()
        };
        assert!(
            (n.y + 100.0).abs() < 1e-9 && (p.y + 100.0).abs() < 1e-9,
            "{n:?} {p:?}"
        );
        assert!(!stem.free_a && !stem.free_b || stem.free_a != stem.free_b);
    }
}
