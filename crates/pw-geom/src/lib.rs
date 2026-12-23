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
    fn long_lengths_group_thousands() {
        assert!(format_mm(12450).contains('\u{2009}'));
        assert!(!format_mm(450).contains('\u{2009}'));
    }
}
