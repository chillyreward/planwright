//! A small CPU renderer for the 3D model.
//!
//! It exists so the 3D view can be checked without a graphics card: tests render a picture and
//! look at its pixels, and the CLI renders PNGs of any camera (`planwright-cli render`). It uses the
//! same camera matrices and the same lighting ([`crate::shade`]) as the GPU view, draws with a
//! depth buffer, clips triangles at the near plane (needed when walking through), blends glass after
//! everything solid, and anti-aliases by rendering at a higher resolution and averaging down.

use glam::{Vec3, Vec4};

use crate::camera::Camera;
use crate::scene::{Material, Scene};
use crate::shade::{BACKGROUND, linear_to_srgb, shade, srgb_to_linear};

/// An RGBA image, 8 bits per channel, sRGB, rows top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Image {
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        match self.rgba.get(i..i + 4) {
            Some(p) => [p[0], p[1], p[2], p[3]],
            None => [0; 4],
        }
    }
}

/// Renders the scene as seen by `camera` into a `width` × `height` image. `supersample` is 1 (no
/// anti-aliasing) to 4.
pub fn render(scene: &Scene, camera: &Camera, width: u32, height: u32, supersample: u32) -> Image {
    let ss = supersample.clamp(1, 4);
    let (w, h) = ((width.max(1) * ss) as usize, (height.max(1) * ss) as usize);
    let bg = [
        srgb_to_linear(BACKGROUND[0]),
        srgb_to_linear(BACKGROUND[1]),
        srgb_to_linear(BACKGROUND[2]),
    ];
    let mut color: Vec<[f32; 3]> = vec![bg; w * h];
    let mut depth: Vec<f32> = vec![f32::INFINITY; w * h];
    let vp = camera.view_proj(width.max(1) as f32 / height.max(1) as f32);
    let mut target = Target {
        w,
        h,
        color: &mut color,
        depth: &mut depth,
    };
    for pass_transparent in [false, true] {
        for m in Material::ALL {
            if m.is_transparent() != pass_transparent {
                continue;
            }
            let Some(mesh) = scene.mesh(m) else { continue };
            for (tri, n) in mesh.triangles().zip(mesh.normals.as_chunks::<3>().0) {
                let centroid = (tri[0] + tri[1] + tri[2]) / 3.0;
                let (rgb, alpha) = shade(m, n[0], camera.eye - centroid, camera.forward());
                let clip = tri.map(|p| vp * Vec4::new(p.x, p.y, p.z, 1.0));
                for piece in clip_near(&clip) {
                    target.triangle(piece, rgb, alpha, !pass_transparent);
                }
            }
        }
    }
    // Average each ss × ss block and encode as sRGB.
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    let ssu = ss as usize;
    for y in 0..height as usize {
        for x in 0..width as usize {
            let mut acc = [0.0f32; 3];
            for dy in 0..ssu {
                for dx in 0..ssu {
                    let c = color
                        .get((y * ssu + dy) * w + x * ssu + dx)
                        .copied()
                        .unwrap_or(bg);
                    for k in 0..3 {
                        acc[k] += c[k];
                    }
                }
            }
            let n = (ssu * ssu) as f32;
            rgba.extend(acc.map(|c| linear_to_srgb(c / n)));
            rgba.push(255);
        }
    }
    Image { width, height, rgba }
}

struct Target<'a> {
    w: usize,
    h: usize,
    color: &'a mut [[f32; 3]],
    depth: &'a mut [f32],
}

impl Target<'_> {
    fn triangle(&mut self, clip: [Vec4; 3], rgb: [f32; 3], alpha: f32, write_depth: bool) {
        let (wf, hf) = (self.w as f32, self.h as f32);
        let s = clip.map(|c| {
            let n = c.truncate() / c.w;
            Vec3::new((n.x * 0.5 + 0.5) * wf, (0.5 - n.y * 0.5) * hf, n.z)
        });
        let area = edge(s[0], s[1], s[2]);
        if area.abs() < 1e-9 {
            return;
        }
        let min_x = s
            .iter()
            .map(|p| p.x)
            .fold(f32::INFINITY, f32::min)
            .floor()
            .max(0.0) as usize;
        let max_x = s
            .iter()
            .map(|p| p.x)
            .fold(f32::NEG_INFINITY, f32::max)
            .ceil()
            .min(wf) as usize;
        let min_y = s
            .iter()
            .map(|p| p.y)
            .fold(f32::INFINITY, f32::min)
            .floor()
            .max(0.0) as usize;
        let max_y = s
            .iter()
            .map(|p| p.y)
            .fold(f32::NEG_INFINITY, f32::max)
            .ceil()
            .min(hf) as usize;
        for y in min_y..max_y {
            for x in min_x..max_x {
                let p = Vec3::new(x as f32 + 0.5, y as f32 + 0.5, 0.0);
                let w0 = edge(s[1], s[2], p) / area;
                let w1 = edge(s[2], s[0], p) / area;
                let w2 = edge(s[0], s[1], p) / area;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * s[0].z + w1 * s[1].z + w2 * s[2].z;
                if !(0.0..=1.0).contains(&z) {
                    continue;
                }
                let i = y * self.w + x;
                let (Some(d), Some(c)) = (self.depth.get_mut(i), self.color.get_mut(i)) else {
                    continue;
                };
                if z >= *d {
                    continue;
                }
                if write_depth {
                    *d = z;
                    *c = rgb;
                } else {
                    for k in 0..3 {
                        c[k] = c[k] * (1.0 - alpha) + rgb[k] * alpha;
                    }
                }
            }
        }
    }
}

fn edge(a: Vec3, b: Vec3, p: Vec3) -> f32 {
    (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
}

/// Clips a clip-space triangle against the near plane (z ≥ 0), returning 0–2 triangles.
fn clip_near(t: &[Vec4; 3]) -> Vec<[Vec4; 3]> {
    let inside = |v: &Vec4| v.z >= 0.0;
    if t.iter().all(inside) {
        return vec![*t];
    }
    let mut poly: Vec<Vec4> = Vec::with_capacity(4);
    for i in 0..3 {
        let (a, b) = (t[i], t[(i + 1) % 3]);
        if inside(&a) {
            poly.push(a);
        }
        if inside(&a) != inside(&b) {
            let k = a.z / (a.z - b.z);
            poly.push(a + (b - a) * k);
        }
    }
    (1..poly.len().saturating_sub(1))
        .filter_map(|i| Some([*poly.first()?, *poly.get(i)?, *poly.get(i + 1)?]))
        .collect()
}
