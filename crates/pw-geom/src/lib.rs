//! Layer 0: geometry for the plan.
//!
//! Stored values are integer millimetres ([`Mm`]); maths runs in `f64` and is rounded back with
//! [`round_mm`] only when a change is committed. Plan axes: +x right, +y down (like SVG).

use serde::{Deserialize, Serialize};

/// A length or coordinate in whole millimetres.
pub type Mm = i64;

/// A point in plan space, in millimetres.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PointMm {
    pub x: Mm,
    pub y: Mm,
}

impl PointMm {
    pub const fn new(x: Mm, y: Mm) -> Self {
        Self { x, y }
    }

    pub fn to_vec2(self) -> Vec2 {
        Vec2::new(self.x as f64, self.y as f64)
    }

    /// Distance to `other`, in millimetres (not rounded).
    pub fn distance(self, other: PointMm) -> f64 {
        (other.to_vec2() - self.to_vec2()).length()
    }
}

/// A free vector for maths, in millimetres.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

impl Vec2 {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn length(self) -> f64 {
        self.x.hypot(self.y)
    }

    pub fn dot(self, o: Vec2) -> f64 {
        self.x * o.x + self.y * o.y
    }

    /// Unit vector, or `None` for a zero-length vector.
    pub fn normalized(self) -> Option<Vec2> {
        let l = self.length();
        (l > f64::EPSILON).then(|| Vec2::new(self.x / l, self.y / l))
    }

    /// The wall normal convention from AGENTS.md: for direction `d`, `n = (-d.y, d.x)`.
    pub fn normal(self) -> Vec2 {
        Vec2::new(-self.y, self.x)
    }

    /// Rounds to the nearest whole millimetre.
    pub fn round_mm(self) -> PointMm {
        PointMm::new(round_mm(self.x), round_mm(self.y))
    }
}

impl std::ops::Add for Vec2 {
    type Output = Vec2;
    fn add(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x + o.x, self.y + o.y)
    }
}

impl std::ops::Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x - o.x, self.y - o.y)
    }
}

impl std::ops::Mul<f64> for Vec2 {
    type Output = Vec2;
    fn mul(self, s: f64) -> Vec2 {
        Vec2::new(self.x * s, self.y * s)
    }
}

/// Rounds a length to the nearest whole millimetre, halves away from zero.
pub fn round_mm(v: f64) -> Mm {
    v.round() as Mm
}

/// Formats a length for display: `2 450 mm`.
pub fn format_mm(v: Mm) -> String {
    let digits = v.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{2009}');
        }
        out.push(c);
    }
    format!("{}{} mm", if v < 0 { "\u{2212}" } else { "" }, out)
}

/// A point on segment `a → b` and how far along it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projection {
    /// 0 at `a`, 1 at `b` (clamped to the segment).
    pub t: f64,
    pub point: Vec2,
    pub distance: f64,
}

/// Closest point to `p` on segment `a → b`.
pub fn project_on_segment(p: Vec2, a: Vec2, b: Vec2) -> Projection {
    let ab = b - a;
    let len2 = ab.dot(ab);
    let t = if len2 <= f64::EPSILON {
        0.0
    } else {
        ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
    };
    let point = a + ab * t;
    Projection {
        t,
        point,
        distance: (p - point).length(),
    }
}

/// 2D cross product (z of the 3D cross).
pub fn cross(a: Vec2, b: Vec2) -> f64 {
    a.x * b.y - a.y * b.x
}

/// Where segment `p1 → p2` meets `q1 → q2`, as `(t, u)` along each, when they cross or touch.
/// Parallel and collinear segments return `None`; overlaps are found with [`collinear_overlap`].
pub fn segment_intersection(p1: Vec2, p2: Vec2, q1: Vec2, q2: Vec2) -> Option<(f64, f64)> {
    let r = p2 - p1;
    let s = q2 - q1;
    let denom = cross(r, s);
    if denom.abs() < 1e-9 {
        return None;
    }
    let qp = q1 - p1;
    let t = cross(qp, s) / denom;
    let u = cross(qp, r) / denom;
    const E: f64 = 1e-9;
    ((-E..=1.0 + E).contains(&t) && (-E..=1.0 + E).contains(&u)).then_some((t, u))
}

/// True when two segments lie on one line and share more than a point.
pub fn collinear_overlap(p1: Vec2, p2: Vec2, q1: Vec2, q2: Vec2) -> bool {
    let r = p2 - p1;
    let len = r.length();
    if len <= f64::EPSILON {
        return false;
    }
    // Both ends of q within 0.5 mm of the line through p.
    let off = |q: Vec2| cross(r, q - p1).abs() / len;
    if off(q1) > 0.5 || off(q2) > 0.5 {
        return false;
    }
    let along = |q: Vec2| (q - p1).dot(r) / (len * len);
    let (a, b) = (along(q1), along(q2));
    let (lo, hi) = (a.min(b), a.max(b));
    let overlap = hi.min(1.0) - lo.max(0.0);
    overlap * len > 0.5
}

/// Signed area of a polygon (shoelace). With +y down, a clockwise-on-screen ring is positive.
pub fn signed_area(poly: &[Vec2]) -> f64 {
    let n = poly.len();
    if n < 3 {
        return 0.0;
    }
    let mut s = 0.0;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        s += a.x * b.y - b.x * a.y;
    }
    s / 2.0
}

/// Area-weighted centre of a simple polygon (falls back to the vertex average).
pub fn centroid(poly: &[Vec2]) -> Vec2 {
    let a = signed_area(poly);
    let n = poly.len();
    if a.abs() < 1e-9 || n < 3 {
        let mut c = Vec2::default();
        for p in poly {
            c = c + *p;
        }
        return if n == 0 { c } else { c * (1.0 / n as f64) };
    }
    let (mut cx, mut cy) = (0.0, 0.0);
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        let f = p.x * q.y - q.x * p.y;
        cx += (p.x + q.x) * f;
        cy += (p.y + q.y) * f;
    }
    Vec2::new(cx / (6.0 * a), cy / (6.0 * a))
}

/// Even-odd point-in-polygon test.
pub fn point_in_polygon(p: Vec2, poly: &[Vec2]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Intersection of two infinite lines (point + direction), or `None` when parallel.
pub fn line_intersection(p: Vec2, d: Vec2, q: Vec2, e: Vec2) -> Option<Vec2> {
    let denom = cross(d, e);
    if denom.abs() < 1e-9 {
        return None;
    }
    let t = cross(q - p, e) / denom;
    Some(p + d * t)
}

/// A point of a label or polygon guaranteed inside: the centroid when it is inside, otherwise the
/// middle of the widest horizontal span through the centroid's height.
pub fn interior_point(poly: &[Vec2]) -> Vec2 {
    let c = centroid(poly);
    if point_in_polygon(c, poly) {
        return c;
    }
    let mut xs = Vec::new();
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a.y > c.y) != (b.y > c.y) {
            xs.push(a.x + (c.y - a.y) * (b.x - a.x) / (b.y - a.y));
        }
    }
    xs.sort_by(f64::total_cmp);
    let best = xs
        .chunks(2)
        .filter(|w| w.len() == 2)
        .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])));
    best.map_or(c, |w| Vec2::new((w[0] + w[1]) / 2.0, c.y))
}

/// Splits a simple polygon (either winding) into triangles by ear clipping. Returns index triples
/// into `poly`. Concave rooms (L-shapes, stub walls) fill correctly; O(n²), fine for room outlines.
pub fn triangulate(poly: &[Vec2]) -> Vec<[usize; 3]> {
    let n = poly.len();
    if n < 3 {
        return Vec::new();
    }
    let ccw = signed_area(poly) > 0.0;
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n - 2);
    let convex = |a: Vec2, b: Vec2, c: Vec2| {
        let z = cross(b - a, c - b);
        if ccw { z > 1e-9 } else { z < -1e-9 }
    };
    let inside = |p: Vec2, a: Vec2, b: Vec2, c: Vec2| {
        let (d1, d2, d3) = (cross(b - a, p - a), cross(c - b, p - b), cross(a - c, p - c));
        let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
        let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
        !(neg && pos)
    };
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut cut = None;
        for i in 0..m {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (poly[ia], poly[ib], poly[ic]);
            if !convex(a, b, c) {
                continue;
            }
            let blocked = idx
                .iter()
                .filter(|&&j| j != ia && j != ib && j != ic)
                .any(|&j| poly[j] != a && poly[j] != b && poly[j] != c && inside(poly[j], a, b, c));
            if !blocked {
                cut = Some(i);
                out.push([ia, ib, ic]);
                break;
            }
        }
        match cut {
            Some(i) => {
                idx.remove(i);
            }
            // Degenerate input (collinear runs, touching edges): drop a vertex and carry on.
            None => {
                idx.remove(0);
            }
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_points_to_the_positive_side_with_y_down() {
        // A wall running right (+x) has its positive side below it on screen (+y).
        let n = Vec2::new(1.0, 0.0).normal();
        assert!(n.y > 0.0);
    }

    #[test]
    fn rounding_happens_only_to_whole_millimetres() {
        assert_eq!(Vec2::new(1000.4, -2.6).round_mm(), PointMm::new(1000, -3));
    }

    #[test]
    fn crossing_segments_meet_in_the_middle() {
        let (t, u) = segment_intersection(
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(5.0, -5.0),
            Vec2::new(5.0, 5.0),
        )
        .unwrap();
        assert!((t - 0.5).abs() < 1e-9 && (u - 0.5).abs() < 1e-9);
    }

    #[test]
    fn a_square_has_its_area_and_centre() {
        let sq = [
            Vec2::new(0.0, 0.0),
            Vec2::new(4.0, 0.0),
            Vec2::new(4.0, 4.0),
            Vec2::new(0.0, 4.0),
        ];
        assert!((signed_area(&sq).abs() - 16.0).abs() < 1e-9);
        let c = centroid(&sq);
        assert!((c.x - 2.0).abs() < 1e-9 && (c.y - 2.0).abs() < 1e-9);
    }

    #[test]
    fn an_l_shape_fills_with_the_right_area() {
        let l = [
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(10.0, 1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 10.0),
            Vec2::new(0.0, 10.0),
        ];
        let tris = triangulate(&l);
        assert_eq!(tris.len(), 4);
        let area: f64 = tris
            .iter()
            .map(|t| signed_area(&[l[t[0]], l[t[1]], l[t[2]]]).abs())
            .sum();
        assert!((area - 19.0).abs() < 1e-9, "{area}");
    }

    #[test]
    fn an_l_shape_label_lands_inside() {
        let l = [
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(10.0, 1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 10.0),
            Vec2::new(0.0, 10.0),
        ];
        assert!(point_in_polygon(interior_point(&l), &l));
    }

    #[test]
    fn long_lengths_group_thousands() {
        assert!(format_mm(12450).contains('\u{2009}'));
        assert!(!format_mm(450).contains('\u{2009}'));
    }
}
