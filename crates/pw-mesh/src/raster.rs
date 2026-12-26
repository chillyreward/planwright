//! A small CPU renderer for the 3D model.
//!
//! It exists so the 3D view can be checked without a graphics card: tests render a picture and
//! look at its pixels, and the CLI renders PNGs of any camera (`planwright-cli render`). It uses the
//! same camera matrices, lighting and shadows ([`crate::shade`]) as the GPU view, draws with a
//! depth buffer, clips triangles at the near plane (needed when walking through), samples textures
//! with perspective-correct coordinates, blends glass after everything solid, and anti-aliases by
//! rendering at a higher resolution and averaging down.

use glam::{Mat4, Vec2, Vec3, Vec4};

use crate::camera::Camera;
use crate::scene::{Material, Scene, SceneTexture};
use crate::shade::{
    BACKGROUND, SHADOW_BIAS, SHADOW_MAP, SHADOW_NORMAL_OFFSET, light_parts, linear_to_srgb, srgb_to_linear,
    srgba, sun_view_proj,
};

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

/// The sun's depth map: how far from the sun the nearest surface is, per map pixel.
pub struct ShadowMap {
    pub view_proj: Mat4,
    size: usize,
    depth: Vec<f32>,
}

impl ShadowMap {
    /// Draws every solid triangle as the sun sees it (glass lets light through).
    pub fn build(scene: &Scene, size: u32) -> ShadowMap {
        let n = size.max(1) as usize;
        let view_proj = sun_view_proj(scene.min, scene.max);
        let mut depth = vec![f32::INFINITY; n * n];
        let mut colour: Vec<[f32; 3]> = Vec::new();
        let mut t = Target {
            w: n,
            h: n,
            color: &mut colour,
            depth: &mut depth,
        };
        for (&m, mesh) in &scene.parts {
            if m.is_transparent() {
                continue;
            }
            for tri in mesh.triangles() {
                let clip = tri.map(|p| view_proj * p.extend(1.0));
                t.depth_only(clip);
            }
        }
        ShadowMap {
            view_proj,
            size: n,
            depth,
        }
    }

    pub fn size(&self) -> u32 {
        self.size as u32
    }

    /// The map as an RGBA8 image, depth 0–1 packed into 24 bits (red the top 8, green the middle,
    /// blue the bottom; white where nothing is), the way the GPU view reads it back.
    pub fn packed_rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.depth.len() * 4);
        for &d in &self.depth {
            let v = if d.is_finite() {
                (d.clamp(0.0, 1.0) * 16_777_215.0).floor() as u32
            } else {
                16_777_215
            };
            out.extend([(v >> 16) as u8, (v >> 8) as u8, v as u8, 255]);
        }
        out
    }

    fn depth_at(&self, x: i64, y: i64) -> f32 {
        if x < 0 || y < 0 || x as usize >= self.size || y as usize >= self.size {
            return f32::INFINITY;
        }
        self.depth
            .get(y as usize * self.size + x as usize)
            .copied()
            .unwrap_or(f32::INFINITY)
    }

    /// How much sun reaches `world` on a face with normal `n` (turned toward the viewer): 0 to 1,
    /// the share of 9 map pixels around it that do not hide it.
    pub fn visibility(&self, world: Vec3, n: Vec3) -> f32 {
        let p = self.view_proj.project_point3(world + n * SHADOW_NORMAL_OFFSET);
        if p.x.abs() > 1.0 || p.y.abs() > 1.0 || p.z > 1.0 {
            return 1.0;
        }
        let s = self.size as f32;
        let (fx, fy) = ((p.x * 0.5 + 0.5) * s, (0.5 - p.y * 0.5) * s);
        let (cx, cy) = (fx.floor() as i64, fy.floor() as i64);
        let mut lit = 0.0;
        for dy in -1..=1 {
            for dx in -1..=1 {
                if p.z - SHADOW_BIAS <= self.depth_at(cx + dx, cy + dy) {
                    lit += 1.0;
                }
            }
        }
        lit / 9.0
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
    let shadows = ShadowMap::build(scene, SHADOW_MAP);
    let lut: Vec<f32> = (0..=255u8).map(srgb_to_linear).collect();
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
        for (&m, mesh) in &scene.parts {
            if m.is_transparent() != pass_transparent {
                continue;
            }
            let [r, g, b, a] = srgba(m);
            let base = [lut[r as usize], lut[g as usize], lut[b as usize]];
            let alpha = a as f32 / 255.0;
            let texture = match m {
                Material::Texture(i) => scene.textures.get(i as usize),
                _ => None,
            };
            for tri in mesh.indices.as_chunks::<3>().0 {
                let get = |i: u32| {
                    Some((
                        *mesh.positions.get(i as usize)?,
                        *mesh.uvs.get(i as usize)?,
                        *mesh.normals.get(i as usize)?,
                    ))
                };
                let (Some(v0), Some(v1), Some(v2)) = (get(tri[0]), get(tri[1]), get(tri[2])) else {
                    continue;
                };
                let centroid = (v0.0 + v1.0 + v2.0) / 3.0;
                let to_eye = camera.eye - centroid;
                let n = if v0.2.dot(to_eye) < 0.0 { -v0.2 } else { v0.2 };
                let (fill, sun) = light_parts(v0.2, to_eye, camera.forward());
                let shade_px = |world: Vec3, uv: Vec2| -> [f32; 3] {
                    let vis = if sun > 0.0 {
                        shadows.visibility(world, n)
                    } else {
                        1.0
                    };
                    let k = fill + sun * vis;
                    let c = texture.map_or(base, |t| sample(t, uv, &lut));
                    [c[0] * k, c[1] * k, c[2] * k]
                };
                let verts = [
                    Vert {
                        clip: vp * v0.0.extend(1.0),
                        world: v0.0,
                        uv: v0.1,
                    },
                    Vert {
                        clip: vp * v1.0.extend(1.0),
                        world: v1.0,
                        uv: v1.1,
                    },
                    Vert {
                        clip: vp * v2.0.extend(1.0),
                        world: v2.0,
                        uv: v2.1,
                    },
                ];
                for piece in clip_near(&verts) {
                    target.triangle(&piece, &shade_px, alpha, !pass_transparent);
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

/// The picture's linear colour at `uv` (in tiles, repeating), bilinear.
pub fn sample(t: &SceneTexture, uv: Vec2, lut: &[f32]) -> [f32; 3] {
    let (w, h) = (t.image.width.max(1) as f32, t.image.height.max(1) as f32);
    let x = (uv.x - uv.x.floor()) * w - 0.5;
    let y = (uv.y - uv.y.floor()) * h - 0.5;
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let texel = |xi: f32, yi: f32| -> [f32; 3] {
        let xi = (xi as i64).rem_euclid(w as i64) as usize;
        let yi = (yi as i64).rem_euclid(h as i64) as usize;
        let i = (yi * w as usize + xi) * 4;
        match t.image.rgba.get(i..i + 3) {
            Some(p) => [
                lut.get(p[0] as usize).copied().unwrap_or(0.0),
                lut.get(p[1] as usize).copied().unwrap_or(0.0),
                lut.get(p[2] as usize).copied().unwrap_or(0.0),
            ],
            None => [0.5; 3],
        }
    };
    let (a, b, c, d) = (
        texel(x0, y0),
        texel(x0 + 1.0, y0),
        texel(x0, y0 + 1.0),
        texel(x0 + 1.0, y0 + 1.0),
    );
    let mut out = [0.0; 3];
    for k in 0..3 {
        let top = a[k] + (b[k] - a[k]) * fx;
        let bot = c[k] + (d[k] - c[k]) * fx;
        out[k] = top + (bot - top) * fy;
    }
    out
}

#[derive(Clone, Copy)]
struct Vert {
    clip: Vec4,
    world: Vec3,
    uv: Vec2,
}

impl Vert {
    fn lerp(a: Vert, b: Vert, k: f32) -> Vert {
        Vert {
            clip: a.clip + (b.clip - a.clip) * k,
            world: a.world + (b.world - a.world) * k,
            uv: a.uv + (b.uv - a.uv) * k,
        }
    }
}

struct Target<'a> {
    w: usize,
    h: usize,
    color: &'a mut [[f32; 3]],
    depth: &'a mut [f32],
}

/// Screen position (pixels, depth 0–1) of a clip-space point.
fn to_screen(c: Vec4, wf: f32, hf: f32) -> Vec3 {
    let n = c.truncate() / c.w;
    Vec3::new((n.x * 0.5 + 0.5) * wf, (0.5 - n.y * 0.5) * hf, n.z)
}

/// The pixel rectangle a screen triangle covers.
fn bounds(s: &[Vec3; 3], wf: f32, hf: f32) -> (usize, usize, usize, usize) {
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
    (min_x, max_x, min_y, max_y)
}

impl Target<'_> {
    fn triangle(
        &mut self,
        v: &[Vert; 3],
        shade_px: &dyn Fn(Vec3, Vec2) -> [f32; 3],
        alpha: f32,
        write_depth: bool,
    ) {
        let (wf, hf) = (self.w as f32, self.h as f32);
        let s = v.map(|q| to_screen(q.clip, wf, hf));
        let area = edge(s[0], s[1], s[2]);
        if area.abs() < 1e-9 {
            return;
        }
        let inv_w = v.map(|q| 1.0 / q.clip.w);
        let (min_x, max_x, min_y, max_y) = bounds(&s, wf, hf);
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
                if self.depth.get(i).is_none_or(|d| z >= *d) {
                    continue;
                }
                // Perspective-correct weights for the surface position and texture coordinates.
                let (p0, p1, p2) = (w0 * inv_w[0], w1 * inv_w[1], w2 * inv_w[2]);
                let sum = p0 + p1 + p2;
                let (p0, p1, p2) = (p0 / sum, p1 / sum, p2 / sum);
                let world = v[0].world * p0 + v[1].world * p1 + v[2].world * p2;
                let uv = v[0].uv * p0 + v[1].uv * p1 + v[2].uv * p2;
                let rgb = shade_px(world, uv);
                let (Some(d), Some(c)) = (self.depth.get_mut(i), self.color.get_mut(i)) else {
                    continue;
                };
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

    /// Depth only (the sun's map). Orthographic, so no near-plane clipping is needed.
    fn depth_only(&mut self, clip: [Vec4; 3]) {
        let (wf, hf) = (self.w as f32, self.h as f32);
        let s = clip.map(|c| to_screen(c, wf, hf));
        let area = edge(s[0], s[1], s[2]);
        if area.abs() < 1e-12 {
            return;
        }
        let (min_x, max_x, min_y, max_y) = bounds(&s, wf, hf);
        for y in min_y..max_y {
            for x in min_x..max_x {
                let p = Vec3::new(x as f32 + 0.5, y as f32 + 0.5, 0.0);
                let (w0, w1, w2) = (
                    edge(s[1], s[2], p) / area,
                    edge(s[2], s[0], p) / area,
                    edge(s[0], s[1], p) / area,
                );
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * s[0].z + w1 * s[1].z + w2 * s[2].z;
                if let Some(d) = self.depth.get_mut(y * self.w + x)
                    && z < *d
                {
                    *d = z;
                }
            }
        }
    }
}

fn edge(a: Vec3, b: Vec3, p: Vec3) -> f32 {
    (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
}

/// Clips a triangle against the near plane (clip z ≥ 0), returning 0–2 triangles.
fn clip_near(t: &[Vert; 3]) -> Vec<[Vert; 3]> {
    let inside = |v: &Vert| v.clip.z >= 0.0;
    if t.iter().all(inside) {
        return vec![*t];
    }
    let mut poly: Vec<Vert> = Vec::with_capacity(4);
    for i in 0..3 {
        let (a, b) = (t[i], t[(i + 1) % 3]);
        if inside(&a) {
            poly.push(a);
        }
        if inside(&a) != inside(&b) {
            let k = a.clip.z / (a.clip.z - b.clip.z);
            poly.push(Vert::lerp(a, b, k));
        }
    }
    (1..poly.len().saturating_sub(1))
        .filter_map(|i| Some([*poly.first()?, *poly.get(i)?, *poly.get(i + 1)?]))
        .collect()
}
