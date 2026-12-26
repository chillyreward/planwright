//! How surfaces are lit and coloured. The GPU shader in `pw-ui` (`view3d.wgsl`) uses exactly these
//! numbers, so a picture from the CPU renderer (tests, the CLI) looks like the app.
//!
//! The model is deliberately simple and calm: a soft sky-and-ground fill, one sun from above and a
//! weak light at the camera so faces turned straight at the viewer never go flat. Faces are lit
//! from whichever side the viewer sees (two-sided), so looking at a wall from inside a room and
//! from outside both work without separate geometry.

use glam::{Mat4, Vec3};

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
        // The picture gives the colour; the vertex colour only lets it through.
        Material::Texture(_) => [0xFF, 0xFF, 0xFF, 0xFF],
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

/// Shadows: the sun's depth map (built on the CPU, see `raster::ShadowMap`, and handed to the GPU
/// view as it is) is this many pixels square; a surface is lit when it is no
/// further from the sun than the map says, less `SHADOW_BIAS` (in the map's 0–1 depth), after
/// moving it `SHADOW_NORMAL_OFFSET` metres off its face. Nine taps soften the edge. The GPU view
/// uses the same numbers.
pub const SHADOW_MAP: u32 = 1024;
pub const SHADOW_BIAS: f32 = 0.0006;
pub const SHADOW_NORMAL_OFFSET: f32 = 0.025;

/// The sun's view of a box (the model's bounds): an orthographic projection looking along the
/// sunlight, fitted so the whole box casts and receives shadows, depth 0 (nearest the sun) to 1.
pub fn sun_view_proj(min: Vec3, max: Vec3) -> Mat4 {
    let centre = (min + max) / 2.0;
    let radius = ((max - min).length() / 2.0).max(0.5);
    let view = crate::camera::look_at(centre + sun() * radius * 2.0, centre, Vec3::Y);
    let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    for i in 0..8 {
        let c = Vec3::new(
            if i & 1 == 0 { min.x } else { max.x },
            if i & 2 == 0 { min.y } else { max.y },
            if i & 4 == 0 { min.z } else { max.z },
        );
        let v = view.transform_point3(c);
        lo = lo.min(v);
        hi = hi.max(v);
    }
    let pad = 0.05;
    // The view looks down −z: the nearest point has the largest z.
    crate::camera::orthographic(
        lo.x - pad,
        hi.x + pad,
        lo.y - pad,
        hi.y + pad,
        -hi.z - pad,
        -lo.z + pad,
    ) * view
}

/// The two parts of [`light`]: the even fill (sky, ground and camera light) and the sun's share,
/// which shadows can take away. `normal` is turned toward the viewer first.
pub fn light_parts(normal: Vec3, to_eye: Vec3, forward: Vec3) -> (f32, f32) {
    let n = if normal.dot(to_eye) < 0.0 { -normal } else { normal };
    let hemi = GROUND + (SKY - GROUND) * (n.y * 0.5 + 0.5);
    let sun = SUN_STRENGTH * n.dot(sun()).max(0.0);
    let head = HEADLIGHT * n.dot(-forward.normalize_or(Vec3::NEG_Z)).max(0.0);
    (hemi + head, sun)
}

/// How much light a face receives. `normal` is the face normal, `to_eye` points from the surface
/// to the camera (it only decides which side of the face is seen), and `forward` is the direction
/// the camera looks. The camera light depends on the look direction, not the position, so a flat
/// wall is one even tone instead of showing the triangles it is made of. Returns a multiplier for
/// the linear base colour.
/// Without shadows (a face in full sun).
pub fn light(normal: Vec3, to_eye: Vec3, forward: Vec3) -> f32 {
    let (fill, sun) = light_parts(normal, to_eye, forward);
    fill + sun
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
    fn the_sun_sees_the_whole_box_in_its_depth_range() {
        let (min, max) = (Vec3::new(-1.0, 0.0, -2.0), Vec3::new(5.0, 2.7, 4.0));
        let vp = sun_view_proj(min, max);
        for i in 0..8 {
            let c = Vec3::new(
                if i & 1 == 0 { min.x } else { max.x },
                if i & 2 == 0 { min.y } else { max.y },
                if i & 4 == 0 { min.z } else { max.z },
            );
            let p = vp.project_point3(c);
            assert!(
                p.x.abs() <= 1.0 && p.y.abs() <= 1.0 && (0.0..=1.0).contains(&p.z),
                "{p}"
            );
        }
        // Higher up is nearer the sun.
        let (lo, hi) = (
            vp.project_point3(Vec3::new(2.0, 0.0, 1.0)),
            vp.project_point3(Vec3::new(2.0, 2.0, 1.0)),
        );
        assert!(hi.z < lo.z);
    }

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
