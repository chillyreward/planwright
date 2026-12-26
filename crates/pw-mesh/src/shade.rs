//! How surfaces are lit and coloured. The GPU shader in `pw-ui` (`view3d.wgsl`) uses exactly these
//! numbers, so a picture from the CPU renderer (tests, the CLI) looks like the app.
//!
//! The model is deliberately simple and calm: a soft sky-and-ground fill, one sun from above and a
//! weak light at the camera so faces turned straight at the viewer never go flat. Faces are lit
//! from whichever side the viewer sees (two-sided), so looking at a wall from inside a room and
//! from outside both work without separate geometry.

use glam::Vec3;

use crate::scene::Material;

/// Material colours as sRGB with alpha (0–255). Glass is the only see-through one.
pub fn srgba(m: Material) -> [u8; 4] {
    match m {
        Material::Wall => [0xEC, 0xE8, 0xE1, 0xFF],
        Material::WallTop => [0x2B, 0x2F, 0x33, 0xFF],
        Material::Floor => [0xCF, 0xC1, 0xA9, 0xFF],
        Material::Ceiling => [0xF6, 0xF4, 0xF0, 0xFF],
        Material::DoorLeaf => [0x9A, 0x8A, 0x77, 0xFF],
        Material::WindowFrame => [0x3B, 0x40, 0x45, 0xFF],
        Material::Glass => [0x9C, 0xC3, 0xD0, 0x5C],
        Material::Paint([r, g, b]) => [r, g, b, 0xFF],
        Material::Fitting => [0x5A, 0x5E, 0x63, 0xFF],
    }
}

/// Background behind the model: the plan's paper colour, so both views feel like one document.
pub const BACKGROUND: [u8; 4] = [0xF7, 0xF5, 0xF0, 0xFF];

/// Direction toward the sun (normalised in [`sun`]).
const SUN: [f32; 3] = [-0.35, 0.85, -0.40];
pub const SKY: f32 = 0.58;
pub const GROUND: f32 = 0.34;
pub const SUN_STRENGTH: f32 = 0.38;
pub const HEADLIGHT: f32 = 0.14;

pub fn sun() -> Vec3 {
    Vec3::from(SUN).normalize()
}

pub fn srgb_to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn linear_to_srgb(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0 + 0.5) as u8
}

/// How much light a face receives. `normal` is the face normal, `to_eye` points from the surface
/// to the camera (it only decides which side of the face is seen), and `forward` is the direction
/// the camera looks. The camera light depends on the look direction, not the position, so a flat
/// wall is one even tone instead of showing the triangles it is made of. Returns a multiplier for
/// the linear base colour.
pub fn light(normal: Vec3, to_eye: Vec3, forward: Vec3) -> f32 {
    let n = if normal.dot(to_eye) < 0.0 { -normal } else { normal };
    let hemi = GROUND + (SKY - GROUND) * (n.y * 0.5 + 0.5);
    let sun = SUN_STRENGTH * n.dot(sun()).max(0.0);
    let head = HEADLIGHT * n.dot(-forward.normalize_or(Vec3::NEG_Z)).max(0.0);
    hemi + sun + head
}

/// The final linear colour (rgb) and alpha of a face.
pub fn shade(m: Material, normal: Vec3, to_eye: Vec3, forward: Vec3) -> ([f32; 3], f32) {
    let [r, g, b, a] = srgba(m);
    let k = light(normal, to_eye, forward);
    (
        [
            srgb_to_linear(r) * k,
            srgb_to_linear(g) * k,
            srgb_to_linear(b) * k,
        ],
        a as f32 / 255.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_round_trips() {
        for c in [0u8, 1, 10, 100, 200, 255] {
            assert_eq!(linear_to_srgb(srgb_to_linear(c)), c);
        }
    }

    #[test]
    fn a_wall_is_lit_the_same_from_either_side() {
        let n = Vec3::X;
        let (eye, fwd) = (Vec3::new(1.0, 0.2, 0.0), Vec3::new(-1.0, -0.2, 0.0));
        assert_eq!(light(n, eye, fwd), light(-n, eye, fwd));
    }

    #[test]
    fn a_floor_seen_from_above_is_brighter_than_a_ceiling_seen_from_below() {
        assert!(light(Vec3::Y, Vec3::Y, Vec3::NEG_Y) > light(Vec3::NEG_Y, Vec3::NEG_Y, Vec3::Y));
    }
}
