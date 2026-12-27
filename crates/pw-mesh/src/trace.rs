//! Photo renders: a path tracer over the same model the 3D view draws.
//!
//! Light comes from three places: the sky (a soft dome, brighter at the horizon), the sun (the same
//! direction as the 3D view, a disc of about half a degree) and the ceiling lights and spotlights
//! of the electrical layout. Surfaces are matt (Lambert) with a thin satin coat on cabinet paint,
//! fittings and door leaves; glass is a thin pane that lets most light through and tints it.
//!
//! The renderer is progressive: [`Progressive::pass`] adds one sample to every pixel, so the app
//! can show the picture getting cleaner and stop when it is good enough. Samples are seeded by
//! pixel and pass, so the same design, camera and sample count always give the same picture. On
//! the desktop a pass runs on every core; on the web, on one.
//!
//! Units: radiance in arbitrary but consistent units (the sky's zenith is about 1); distances in
//! metres. The final picture is exposed automatically and tone-mapped (ACES fit) to sRGB.

use glam::{Vec2, Vec3};

use crate::camera::Camera;
use crate::raster::{Image, sample};
use crate::scene::{CeilingLight, Material, Scene};
use crate::shade::{srgb_to_linear, srgba, sun};

/// How a render is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceSettings {
    /// Bounces after the first hit (3–5 is plenty indoors).
    pub max_bounces: u32,
    pub sun: bool,
    pub sky: bool,
    /// The electrical layout's ceiling lights, switched on.
    pub lights: bool,
    /// Light from one ceiling light (all round), in the same units as the sky.
    pub lamp_power: f32,
    /// Sun irradiance on a face turned straight at it.
    pub sun_strength: f32,
    /// Sky radiance at the zenith.
    pub sky_strength: f32,
    /// A sky of one even radiance (for tests: the "furnace").
    pub uniform_sky: bool,
    pub seed: u64,
}

impl Default for TraceSettings {
    fn default() -> Self {
        Self {
            max_bounces: 4,
            sun: true,
            sky: true,
            lights: true,
            lamp_power: 6.0,
            sun_strength: 3.2,
            sky_strength: 0.9,
            uniform_sky: false,
            seed: 0x5EED,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Surface {
    /// Matt.
    Diffuse,
    /// Matt with a thin glossy coat (reflects about 4 % at normal incidence, more at grazing).
    Coated { roughness: f32 },
    /// A thin pane: mostly through, a little reflected.
    Glass,
}

#[derive(Clone, Copy, Debug)]
struct Mat {
    albedo: Vec3,
    surface: Surface,
    texture: Option<u16>,
}

#[derive(Clone, Copy, Debug)]
struct Tri {
    v0: Vec3,
    e1: Vec3,
    e2: Vec3,
    n: Vec3,
    uv: [Vec2; 3],
    mat: u16,
}

#[derive(Clone, Copy, Debug)]
struct Aabb {
    lo: Vec3,
    hi: Vec3,
}

impl Aabb {
    const EMPTY: Aabb = Aabb {
        lo: Vec3::splat(f32::INFINITY),
        hi: Vec3::splat(f32::NEG_INFINITY),
    };

    fn grow(&mut self, p: Vec3) {
        self.lo = self.lo.min(p);
        self.hi = self.hi.max(p);
    }

    fn merge(&mut self, o: &Aabb) {
        self.lo = self.lo.min(o.lo);
        self.hi = self.hi.max(o.hi);
    }

    fn area(&self) -> f32 {
        let d = (self.hi - self.lo).max(Vec3::ZERO);
        2.0 * (d.x * d.y + d.y * d.z + d.z * d.x)
    }

    /// Entry distance of a ray, if it enters before `t_max`.
    fn hit(&self, o: Vec3, inv: Vec3, t_max: f32) -> Option<f32> {
        let t0 = (self.lo - o) * inv;
        let t1 = (self.hi - o) * inv;
        let tmin = t0.min(t1).max_element().max(0.0);
        let tmax = t0.max(t1).min_element().min(t_max);
        (tmin <= tmax).then_some(tmin)
    }
}

/// A flat bounding volume hierarchy: leaves hold up to four triangles.
#[derive(Clone, Copy, Debug)]
struct Node {
    bounds: Aabb,
    /// Leaf: first triangle; inner: index of the right child (the left is the next node).
    start: u32,
    /// Leaf: triangle count (> 0); inner: 0.
    count: u32,
}

/// A hit: distance, triangle and barycentrics.
#[derive(Clone, Copy, Debug)]
struct Hit {
    t: f32,
    tri: u32,
    u: f32,
    v: f32,
}

/// The scene prepared for tracing rays.
pub struct Tracer {
    tris: Vec<Tri>,
    nodes: Vec<Node>,
    mats: Vec<Mat>,
    textures: Vec<crate::scene::SceneTexture>,
    lut: Vec<f32>,
    lamps: Vec<CeilingLight>,
    settings: TraceSettings,
    sun_dir: Vec3,
    /// Panes of glass, sampled as "portals": the sky is reached through them directly instead of
    /// waiting for a bounce to find a window, which is what makes rooms clean quickly.
    portals: Vec<u32>,
}

/// Half the sun's angular diameter (radians).
const SUN_HALF_ANGLE: f32 = 0.0047;
const EPS: f32 = 1e-4;

fn material_of(m: Material) -> Mat {
    let [r, g, b, _] = srgba(m);
    let albedo = Vec3::new(srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b));
    let surface = match m {
        Material::Glass => Surface::Glass,
        Material::Paint(_) | Material::DoorLeaf | Material::Fitting | Material::WindowFrame => {
            Surface::Coated { roughness: 0.25 }
        }
        Material::Texture(_) => Surface::Coated { roughness: 0.35 },
        _ => Surface::Diffuse,
    };
    Mat {
        // Nothing reflects all the light that falls on it.
        albedo: albedo.min(Vec3::splat(0.9)),
        surface,
        texture: match m {
            Material::Texture(i) => Some(i),
            _ => None,
        },
    }
}

impl Tracer {
    pub fn new(scene: &Scene, lamps: Vec<CeilingLight>, settings: TraceSettings) -> Self {
        let mut tris = Vec::new();
        let mut mats = Vec::new();
        for (m, mesh) in &scene.parts {
            let id = mats.len() as u16;
            mats.push(material_of(*m));
            for t in mesh.indices.as_chunks::<3>().0 {
                let get = |i: u32| {
                    let i = i as usize;
                    Some((
                        *mesh.positions.get(i)?,
                        mesh.uvs.get(i).copied().unwrap_or(Vec2::ZERO),
                    ))
                };
                let (Some((a, ua)), Some((b, ub)), Some((c, uc))) = (get(t[0]), get(t[1]), get(t[2])) else {
                    continue;
                };
                let n = (b - a).cross(c - a);
                if n.length_squared() < 1e-14 {
                    continue;
                }
                tris.push(Tri {
                    v0: a,
                    e1: b - a,
                    e2: c - a,
                    n: n.normalize(),
                    uv: [ua, ub, uc],
                    mat: id,
                });
            }
        }
        let mut tracer = Self {
            nodes: Vec::new(),
            tris,
            mats,
            textures: scene.textures.clone(),
            lut: (0..=255u8).map(srgb_to_linear).collect(),
            lamps,
            settings,
            sun_dir: sun(),
            portals: Vec::new(),
        };
        tracer.build();
        for (i, t) in tracer.tris.iter().enumerate() {
            let glass = tracer
                .mats
                .get(t.mat as usize)
                .is_some_and(|m| matches!(m.surface, Surface::Glass));
            if glass {
                tracer.portals.push(i as u32);
            }
        }
        // Too many panes to weigh at every bounce: fall back to finding windows by bouncing.
        if tracer.portals.len() > 256 {
            tracer.portals.clear();
        }
        tracer
    }

    /// Sky light arriving through the windows at a matt point (next-event estimation over the
    /// panes of glass). A pane is picked in proportion to how much of the point's view it fills
    /// (area, angles and distance from its centre), so the near window of the same room is chosen
    /// far more often than a pane in another room.
    fn through_windows(&self, p: Vec3, n: Vec3, rng: &mut Rng) -> Vec3 {
        if !self.settings.sky || self.portals.is_empty() {
            return Vec3::ZERO;
        }
        let mut weights = [0.0f32; 256];
        let count = self.portals.len().min(weights.len());
        let mut total = 0.0;
        for (k, slot) in weights.iter_mut().enumerate().take(count) {
            let Some(t) = self.portals.get(k).and_then(|i| self.tris.get(*i as usize)) else {
                continue;
            };
            let c = t.v0 + (t.e1 + t.e2) / 3.0 - p;
            let d2 = c.length_squared().max(0.01);
            let l = c / d2.sqrt();
            let area = t.e1.cross(t.e2).length() / 2.0;
            let w = area * n.dot(l).max(0.0) * t.n.dot(l).abs() / d2;
            total += w;
            *slot = total;
        }
        if total <= 0.0 {
            return Vec3::ZERO;
        }
        let pick = rng.f() * total;
        let k = weights[..count].partition_point(|c| *c < pick).min(count - 1);
        let prob = (weights[k] - if k == 0 { 0.0 } else { weights[k - 1] }) / total;
        let Some(t) = self.portals.get(k).and_then(|i| self.tris.get(*i as usize)) else {
            return Vec3::ZERO;
        };
        if prob <= 0.0 {
            return Vec3::ZERO;
        }
        let (mut u, mut v) = (rng.f(), rng.f());
        if u + v > 1.0 {
            (u, v) = (1.0 - u, 1.0 - v);
        }
        let q = t.v0 + t.e1 * u + t.e2 * v;
        let to = q - p;
        let dist2 = to.length_squared();
        if dist2 < 1e-6 {
            return Vec3::ZERO;
        }
        let l = to / dist2.sqrt();
        let c = n.dot(l);
        let cg = t.n.dot(l).abs();
        let area = t.e1.cross(t.e2).length() / 2.0;
        if c <= 0.0 || cg < 1e-3 {
            return Vec3::ZERO;
        }
        // Light comes from the sky beyond the pane, through it and anything else in the way.
        let tr = self.transmittance(p + n * EPS * 4.0, l, 1e4);
        if tr == Vec3::ZERO {
            return Vec3::ZERO;
        }
        // pdf in solid angle = prob · dist² / (area · cos at the pane).
        let inv_pdf = area * cg / (dist2 * prob);
        tr * self.sky(l) * c * inv_pdf / std::f32::consts::PI
    }

    pub fn triangle_count(&self) -> usize {
        self.tris.len()
    }

    /// Binned surface-area-heuristic build.
    fn build(&mut self) {
        let n = self.tris.len();
        let centroid = |t: &Tri| t.v0 + (t.e1 + t.e2) / 3.0;
        let bounds_of = |t: &Tri| {
            let mut b = Aabb::EMPTY;
            b.grow(t.v0);
            b.grow(t.v0 + t.e1);
            b.grow(t.v0 + t.e2);
            b
        };
        self.nodes.clear();
        if n == 0 {
            return;
        }
        // (node index, start, end) still to split.
        let mut root = Aabb::EMPTY;
        for t in &self.tris {
            root.merge(&bounds_of(t));
        }
        self.nodes.push(Node {
            bounds: root,
            start: 0,
            count: n as u32,
        });
        let mut work = vec![(0usize, 0usize, n)];
        const BINS: usize = 12;
        while let Some((ni, start, end)) = work.pop() {
            let count = end - start;
            if count <= 4 {
                continue;
            }
            let mut cb = Aabb::EMPTY;
            for t in &self.tris[start..end] {
                cb.grow(centroid(t));
            }
            let ext = cb.hi - cb.lo;
            let axis = if ext.x >= ext.y && ext.x >= ext.z {
                0
            } else if ext.y >= ext.z {
                1
            } else {
                2
            };
            if ext[axis] < 1e-6 {
                continue;
            }
            let bin_of = |t: &Tri| {
                let f = (centroid(t)[axis] - cb.lo[axis]) / ext[axis];
                ((f * BINS as f32) as usize).min(BINS - 1)
            };
            let mut bins = [(Aabb::EMPTY, 0usize); BINS];
            for t in &self.tris[start..end] {
                let b = bin_of(t);
                bins[b].0.merge(&bounds_of(t));
                bins[b].1 += 1;
            }
            let mut best = (f32::INFINITY, 0usize);
            for split in 1..BINS {
                let (mut l, mut r) = (Aabb::EMPTY, Aabb::EMPTY);
                let (mut nl, mut nr) = (0, 0);
                for (b, (bb, c)) in bins.iter().enumerate() {
                    if *c == 0 {
                        continue;
                    }
                    if b < split {
                        l.merge(bb);
                        nl += c;
                    } else {
                        r.merge(bb);
                        nr += c;
                    }
                }
                if nl == 0 || nr == 0 {
                    continue;
                }
                let cost = l.area() * nl as f32 + r.area() * nr as f32;
                if cost < best.0 {
                    best = (cost, split);
                }
            }
            let parent_cost = self.nodes[ni].bounds.area() * count as f32;
            if best.1 == 0 || (best.0 >= parent_cost && count <= 16) {
                continue;
            }
            // Partition in place.
            let mut i = start;
            let mut j = end;
            while i < j {
                if bin_of(&self.tris[i]) < best.1 {
                    i += 1;
                } else {
                    j -= 1;
                    self.tris.swap(i, j);
                }
            }
            let mid = i;
            if mid == start || mid == end {
                continue;
            }
            let mut lb = Aabb::EMPTY;
            for t in &self.tris[start..mid] {
                lb.merge(&bounds_of(t));
            }
            let mut rb = Aabb::EMPTY;
            for t in &self.tris[mid..end] {
                rb.merge(&bounds_of(t));
            }
            // Children are pushed as a pair, so an inner node's left child is always the node just
            // before its right one.
            let left = self.nodes.len();
            self.nodes.push(Node {
                bounds: lb,
                start: start as u32,
                count: (mid - start) as u32,
            });
            work.push((left, start, mid));
            let right = self.nodes.len();
            self.nodes.push(Node {
                bounds: rb,
                start: mid as u32,
                count: (end - mid) as u32,
            });
            work.push((right, mid, end));
            self.nodes[ni].start = right as u32;
            self.nodes[ni].count = 0;
        }
    }

    fn intersect_tri(t: &Tri, o: Vec3, d: Vec3, t_max: f32) -> Option<(f32, f32, f32)> {
        let p = d.cross(t.e2);
        let det = t.e1.dot(p);
        if det.abs() < 1e-12 {
            return None;
        }
        let inv = 1.0 / det;
        let s = o - t.v0;
        let u = s.dot(p) * inv;
        if !(0.0..=1.0).contains(&u) {
            return None;
        }
        let q = s.cross(t.e1);
        let v = d.dot(q) * inv;
        if v < 0.0 || u + v > 1.0 {
            return None;
        }
        let dist = t.e2.dot(q) * inv;
        (dist > EPS && dist < t_max).then_some((dist, u, v))
    }

    fn intersect(&self, o: Vec3, d: Vec3, t_max: f32) -> Option<Hit> {
        if self.nodes.is_empty() {
            return None;
        }
        let inv = Vec3::new(1.0 / d.x, 1.0 / d.y, 1.0 / d.z);
        let mut best: Option<Hit> = None;
        let mut limit = t_max;
        let mut stack = [0u32; 64];
        let mut sp = 1usize;
        while sp > 0 {
            sp -= 1;
            let Some(node) = self.nodes.get(stack[sp] as usize) else {
                continue;
            };
            if node.bounds.hit(o, inv, limit).is_none() {
                continue;
            }
            if node.count > 0 {
                let (s, e) = (node.start as usize, (node.start + node.count) as usize);
                for (k, t) in self.tris[s..e].iter().enumerate() {
                    if let Some((dist, u, v)) = Self::intersect_tri(t, o, d, limit) {
                        limit = dist;
                        best = Some(Hit {
                            t: dist,
                            tri: (s + k) as u32,
                            u,
                            v,
                        });
                    }
                }
            } else if sp + 2 <= stack.len() {
                let right = node.start;
                let left = right - 1;
                // Visit the nearer child first.
                let dl = self
                    .nodes
                    .get(left as usize)
                    .and_then(|n| n.bounds.hit(o, inv, limit));
                let dr = self
                    .nodes
                    .get(right as usize)
                    .and_then(|n| n.bounds.hit(o, inv, limit));
                match (dl, dr) {
                    (Some(a), Some(b)) => {
                        let (near, far) = if a <= b { (left, right) } else { (right, left) };
                        stack[sp] = far;
                        stack[sp + 1] = near;
                        sp += 2;
                    }
                    (Some(_), None) => {
                        stack[sp] = left;
                        sp += 1;
                    }
                    (None, Some(_)) => {
                        stack[sp] = right;
                        sp += 1;
                    }
                    (None, None) => {}
                }
            }
        }
        best
    }

    /// How much light gets from `o` along `d` for `dist`: 0 when something opaque is in the way;
    /// panes of glass let most of it through.
    fn transmittance(&self, mut o: Vec3, d: Vec3, mut dist: f32) -> Vec3 {
        let mut through = Vec3::ONE;
        for _ in 0..8 {
            let Some(h) = self.intersect(o, d, dist) else {
                return through;
            };
            let Some(t) = self.tris.get(h.tri as usize) else {
                return through;
            };
            let m = self
                .mats
                .get(t.mat as usize)
                .copied()
                .unwrap_or(material_of(Material::Wall));
            match m.surface {
                Surface::Glass => {
                    let cos = t.n.dot(d).abs();
                    through *= glass_tint(m.albedo) * (1.0 - fresnel(cos, 0.04));
                    o += d * (h.t + EPS);
                    dist -= h.t + EPS;
                }
                _ => return Vec3::ZERO,
            }
        }
        through
    }

    fn sky(&self, d: Vec3) -> Vec3 {
        let k = self.settings.sky_strength;
        if !self.settings.sky {
            return Vec3::ZERO;
        }
        if self.settings.uniform_sky {
            return Vec3::splat(k);
        }
        if d.y < 0.0 {
            // The ground outside, lit by the sky and sun.
            return Vec3::new(0.32, 0.30, 0.27) * k;
        }
        let zenith = Vec3::new(0.55, 0.70, 1.0);
        let horizon = Vec3::new(1.05, 1.08, 1.1);
        let t = d.y.clamp(0.0, 1.0).powf(0.5);
        (horizon * (1.0 - t) + zenith * t) * k
    }

    fn albedo_at(&self, t: &Tri, m: &Mat, u: f32, v: f32) -> Vec3 {
        match m.texture.and_then(|i| self.textures.get(i as usize)) {
            Some(tex) => {
                let uv = t.uv[0] * (1.0 - u - v) + t.uv[1] * u + t.uv[2] * v;
                let c = sample(tex, uv, &self.lut);
                Vec3::from(c).min(Vec3::splat(0.9))
            }
            None => m.albedo,
        }
    }

    /// Direct light at a matt point: the sun (if it can see it) and every ceiling light.
    fn direct(&self, p: Vec3, n: Vec3, rng: &mut Rng) -> Vec3 {
        let mut sum = Vec3::ZERO;
        let s = &self.settings;
        if s.sun && !s.uniform_sky {
            // A point on the sun's disc.
            let l = cone_sample(self.sun_dir, SUN_HALF_ANGLE, rng);
            let c = n.dot(l);
            if c > 0.0 {
                let tr = self.transmittance(p + n * EPS * 4.0, l, 1e4);
                sum += tr * s.sun_strength * c / std::f32::consts::PI;
            }
        }
        if s.lights {
            for lamp in &self.lamps {
                // A small sphere (5 cm), so shadows are soft at the edges.
                let jitter = uniform_sphere(rng) * 0.05;
                let to = lamp.at + jitter - p;
                // Softened near the lamp, so the ceiling right beside it does not blow out.
                let dist2 = to.length_squared().max(0.04);
                let dist = dist2.sqrt();
                let l = to / dist;
                let c = n.dot(l);
                if c <= 0.0 {
                    continue;
                }
                // Intensity: all round, or a downward cone for spotlights.
                let i = if lamp.spot {
                    let down = (-l.y).max(0.0);
                    s.lamp_power * 2.5 * down.powf(6.0)
                } else {
                    s.lamp_power
                } / (4.0 * std::f32::consts::PI);
                if i <= 0.0 {
                    continue;
                }
                let tr = self.transmittance(p + n * EPS * 4.0, l, dist - 0.06);
                sum += tr * i * c / dist2 / std::f32::consts::PI;
            }
        }
        sum
    }

    /// Light arriving at the camera along one ray, and what the first surface looked like (for
    /// the denoiser): albedo, normal, distance.
    fn radiance(&self, mut o: Vec3, mut d: Vec3, rng: &mut Rng) -> (Vec3, Vec3, Vec3, f32) {
        let mut out = Vec3::ZERO;
        let mut through = Vec3::ONE;
        let (mut first_albedo, mut first_normal, mut first_t) = (Vec3::ONE, Vec3::ZERO, 1e4f32);
        // After a mirror-like bounce the sun disc may be seen directly (it is not sampled there).
        let mut specular = true;
        // Since the last matt bounce the path went through glass: the sky there was already
        // counted through the windows (when there are any).
        let mut via_glass = false;
        let mut diffuse_seen = false;
        let s = self.settings;
        // Passing straight through a pane is not a bounce; `panes` stops a ray caught between
        // many panes.
        let (mut bounce, mut panes) = (0u32, 0u32);
        while bounce <= s.max_bounces && panes < 16 {
            let Some(h) = self.intersect(o, d, 1e4) else {
                let counted = via_glass && !specular && !self.portals.is_empty();
                let mut sky = if counted { Vec3::ZERO } else { self.sky(d) };
                // The sun disc itself only in mirror-like paths straight from the camera (a glint
                // on a worktop); after a matt bounce the sun is counted by sampling it.
                if specular
                    && !diffuse_seen
                    && s.sun
                    && !s.uniform_sky
                    && d.dot(self.sun_dir) > SUN_HALF_ANGLE.cos()
                {
                    let solid = std::f32::consts::TAU * (1.0 - SUN_HALF_ANGLE.cos());
                    sky += Vec3::splat(s.sun_strength / solid);
                }
                out += through * sky;
                if bounce == 0 {
                    first_albedo = sky.min(Vec3::ONE);
                }
                break;
            };
            let Some(t) = self.tris.get(h.tri as usize) else {
                break;
            };
            let m = self
                .mats
                .get(t.mat as usize)
                .copied()
                .unwrap_or(material_of(Material::Wall));
            let p = o + d * h.t;
            // Two-sided: the face as seen from the ray.
            let n = if t.n.dot(d) < 0.0 { t.n } else { -t.n };
            let albedo = self.albedo_at(t, &m, h.u, h.v);
            if bounce == 0 {
                first_albedo = albedo;
                first_normal = n;
                first_t = h.t;
            }
            match m.surface {
                Surface::Glass => {
                    let f = fresnel(n.dot(-d).abs(), 0.04);
                    if rng.f() < f {
                        d = reflect(d, n);
                        o = p + n * EPS * 4.0;
                    } else {
                        through *= glass_tint(m.albedo);
                        o = p + d * EPS * 4.0;
                        via_glass = true;
                        panes += 1;
                        // Passing straight through keeps the path "diffuse" for the sky rule.
                        continue;
                    }
                    specular = true;
                    via_glass = false;
                    bounce += 1;
                    continue;
                }
                Surface::Coated { roughness } => {
                    let f = fresnel(n.dot(-d).max(0.0), 0.04);
                    if rng.f() < f {
                        // The coat: a glossy reflection.
                        let r = reflect(d, n);
                        let g = cone_sample(r, roughness * 0.6, rng);
                        d = if g.dot(n) > 0.0 { g } else { r };
                        o = p + n * EPS * 4.0;
                        specular = true;
                        via_glass = false;
                        bounce += 1;
                        continue;
                    }
                }
                Surface::Diffuse => {}
            }
            // Matt: direct light, then a cosine-weighted bounce.
            out += through * albedo * (self.direct(p, n, rng) + self.through_windows(p, n, rng));
            through *= albedo;
            specular = false;
            via_glass = false;
            diffuse_seen = true;
            if bounce >= 2 {
                let q = through.max_element().clamp(0.05, 0.95);
                if rng.f() > q {
                    break;
                }
                through /= q;
            }
            d = cosine_sample(n, rng);
            o = p + n * EPS * 4.0;
            bounce += 1;
        }
        (out, first_albedo, first_normal, first_t)
    }
}

fn glass_tint(albedo: Vec3) -> Vec3 {
    // The pane's colour as a faint tint: clear glass passes about 90 %.
    (Vec3::splat(0.9) * (albedo * 0.25 + Vec3::splat(0.75))).min(Vec3::splat(0.95))
}

fn fresnel(cos: f32, f0: f32) -> f32 {
    f0 + (1.0 - f0) * (1.0 - cos.clamp(0.0, 1.0)).powi(5)
}

fn reflect(d: Vec3, n: Vec3) -> Vec3 {
    d - n * 2.0 * d.dot(n)
}

fn basis(n: Vec3) -> (Vec3, Vec3) {
    let a = if n.x.abs() > 0.9 { Vec3::Y } else { Vec3::X };
    let t = n.cross(a).normalize();
    (t, n.cross(t))
}

fn cosine_sample(n: Vec3, rng: &mut Rng) -> Vec3 {
    let (u1, u2) = (rng.f(), rng.f());
    let r = u1.sqrt();
    let phi = std::f32::consts::TAU * u2;
    let (t, b) = basis(n);
    (t * (r * phi.cos()) + b * (r * phi.sin()) + n * (1.0 - u1).max(0.0).sqrt()).normalize()
}

/// A direction within `half_angle` of `axis`, uniform over the cap.
fn cone_sample(axis: Vec3, half_angle: f32, rng: &mut Rng) -> Vec3 {
    let cos_max = half_angle.cos();
    let c = 1.0 - rng.f() * (1.0 - cos_max);
    let s = (1.0 - c * c).max(0.0).sqrt();
    let phi = std::f32::consts::TAU * rng.f();
    let (t, b) = basis(axis);
    (t * (s * phi.cos()) + b * (s * phi.sin()) + axis * c).normalize()
}

fn uniform_sphere(rng: &mut Rng) -> Vec3 {
    let z = 1.0 - 2.0 * rng.f();
    let r = (1.0 - z * z).max(0.0).sqrt();
    let phi = std::f32::consts::TAU * rng.f();
    Vec3::new(r * phi.cos(), r * phi.sin(), z)
}

/// PCG32: small, fast and the same on every platform.
struct Rng(u64);

impl Rng {
    fn new(seed: u64, stream: u64) -> Self {
        let mut r = Rng(0);
        r.next();
        r.0 =
            r.0.wrapping_add(seed ^ stream.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        r.next();
        r
    }

    fn next(&mut self) -> u32 {
        let old = self.0;
        self.0 = old
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        let rot = (old >> 59) as u32;
        xorshifted.rotate_right(rot)
    }

    /// Uniform in [0, 1).
    fn f(&mut self) -> f32 {
        (self.next() >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// A render in progress: the sum of all samples so far, and the first-hit guides the denoiser
/// uses.
pub struct Progressive {
    tracer: Tracer,
    camera: Camera,
    pub width: u32,
    pub height: u32,
    sum: Vec<Vec3>,
    albedo: Vec<Vec3>,
    normal: Vec<Vec3>,
    depth: Vec<f32>,
    /// Samples per pixel so far.
    pub samples: u32,
    /// The next row of the sample in progress, when rendering a few rows at a time.
    cursor: u32,
}

impl Progressive {
    pub fn new(tracer: Tracer, camera: Camera, width: u32, height: u32) -> Self {
        let n = (width.max(1) * height.max(1)) as usize;
        Self {
            tracer,
            camera,
            width: width.max(1),
            height: height.max(1),
            sum: vec![Vec3::ZERO; n],
            albedo: vec![Vec3::ZERO; n],
            normal: vec![Vec3::ZERO; n],
            depth: vec![0.0; n],
            samples: 0,
            cursor: 0,
        }
    }

    /// Traces the next `rows` rows of the sample in progress, on this thread. Returns true when
    /// the sample is complete. For a page that must stay responsive (the browser).
    pub fn advance(&mut self, rows: u32) -> bool {
        let (w, h) = (self.width, self.height);
        let y0 = self.cursor;
        let y1 = (y0 + rows.max(1)).min(h);
        let mut buf = vec![(Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, 0.0f32); ((y1 - y0) * w) as usize];
        self.rows(y0, y1, self.samples, &mut buf);
        self.accumulate(y0, buf);
        self.cursor = y1;
        if self.cursor >= h {
            self.cursor = 0;
            self.samples += 1;
            true
        } else {
            false
        }
    }

    fn ray(&self, px: f32, py: f32) -> (Vec3, Vec3) {
        let (w, h) = (self.width as f32, self.height as f32);
        let f = self.camera.forward();
        let right = f.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = right.cross(f);
        let tan = (self.camera.fov_deg.to_radians() / 2.0).tan();
        let x = (2.0 * px / w - 1.0) * tan * (w / h);
        let y = (1.0 - 2.0 * py / h) * tan;
        (self.camera.eye, (f + right * x + up * y).normalize())
    }

    /// Traces rows `y0..y1` for sample number `pass` into `out` (radiance, albedo, normal, depth).
    fn rows(&self, y0: u32, y1: u32, pass: u32, out: &mut [(Vec3, Vec3, Vec3, f32)]) {
        let seed = self.tracer.settings.seed;
        for y in y0..y1 {
            for x in 0..self.width {
                let i = (y * self.width + x) as usize;
                let mut rng = Rng::new(seed ^ u64::from(pass) << 40, i as u64);
                let (jx, jy) = (rng.f(), rng.f());
                let (o, d) = self.ray(x as f32 + jx, y as f32 + jy);
                if let Some(slot) = out.get_mut(((y - y0) * self.width + x) as usize) {
                    *slot = self.tracer.radiance(o, d, &mut rng);
                }
            }
        }
    }

    /// Adds one sample to every pixel.
    pub fn pass(&mut self) {
        let (w, h) = (self.width, self.height);
        let mut buf = vec![(Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, 0.0f32); (w * h) as usize];
        let pass = self.samples;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let threads = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
                .clamp(1, 32) as u32;
            let chunk = h.div_ceil(threads).max(1);
            let this = &*self;
            std::thread::scope(|scope| {
                for (k, part) in buf.chunks_mut((chunk * w) as usize).enumerate() {
                    let y0 = k as u32 * chunk;
                    let y1 = (y0 + chunk).min(h);
                    scope.spawn(move || this.rows(y0, y1, pass, part));
                }
            });
        }
        #[cfg(target_arch = "wasm32")]
        self.rows(0, h, pass, &mut buf);
        self.accumulate(0, buf);
        self.samples += 1;
    }

    /// Adds traced rows (starting at row `y0`) to the running sums.
    fn accumulate(&mut self, y0: u32, buf: Vec<(Vec3, Vec3, Vec3, f32)>) {
        let first = (y0 * self.width) as usize;
        let n = self.samples as f32;
        for (k, (rad, alb, nor, dep)) in buf.into_iter().enumerate() {
            let i = first + k;
            if let Some(s) = self.sum.get_mut(i) {
                // A single very bright sample (a ray finding the sun through a gap) is clamped so
                // it cannot leave a white speck.
                *s += rad.min(Vec3::splat(12.0));
            }
            // Guides: running means.
            if let (Some(a), Some(b), Some(c)) = (
                self.albedo.get_mut(i),
                self.normal.get_mut(i),
                self.depth.get_mut(i),
            ) {
                *a = (*a * n + alb) / (n + 1.0);
                *b = (*b * n + nor) / (n + 1.0);
                *c = (*c * n + dep) / (n + 1.0);
            }
        }
    }

    /// The mean radiance per pixel so far (linear, not exposed).
    pub fn radiance(&self) -> Vec<Vec3> {
        let k = 1.0 / self.samples.max(1) as f32;
        self.sum.iter().map(|s| *s * k).collect()
    }

    /// The picture so far: denoised (optional), exposed and tone-mapped to sRGB.
    pub fn image(&self, denoise: bool) -> Image {
        let mut rad = self.radiance();
        if denoise && self.samples > 0 {
            rad = self.denoised(&rad);
        }
        // Exposure: the scene's average log luminance maps to mid grey.
        let lum = |c: Vec3| c.dot(Vec3::new(0.2126, 0.7152, 0.0722));
        let n = rad.len().max(1) as f32;
        let log_avg = (rad.iter().map(|c| (lum(*c) + 1e-4).ln()).sum::<f32>() / n).exp();
        let exposure = 0.22 / log_avg.max(1e-4);
        let mut rgba = Vec::with_capacity(rad.len() * 4);
        for c in rad {
            let m = aces(c * exposure);
            rgba.extend([
                crate::shade::linear_to_srgb(m.x),
                crate::shade::linear_to_srgb(m.y),
                crate::shade::linear_to_srgb(m.z),
                255,
            ]);
        }
        Image {
            width: self.width,
            height: self.height,
            rgba,
        }
    }

    /// Edge-avoiding à-trous wavelet filter on the light (radiance divided by albedo), guided by
    /// normals, albedo and depth so edges and textures stay sharp.
    fn denoised(&self, rad: &[Vec3]) -> Vec<Vec3> {
        let (w, h) = (self.width as i32, self.height as i32);
        let alb: Vec<Vec3> = self.albedo.iter().map(|a| a.max(Vec3::splat(0.02))).collect();
        let mut light: Vec<Vec3> = rad.iter().zip(&alb).map(|(r, a)| *r / *a).collect();
        // Strength falls as samples grow: a clean render is left almost alone.
        let sigma_l = 10.0 / (self.samples as f32).sqrt();
        let kernel = [1.0 / 16.0, 1.0 / 4.0, 3.0 / 8.0, 1.0 / 4.0, 1.0 / 16.0];
        for level in 0..6 {
            let step = 1i32 << level;
            let src = light.clone();
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) as usize;
                    let (Some(c), Some(nc), Some(ac), Some(dc)) =
                        (src.get(i), self.normal.get(i), alb.get(i), self.depth.get(i))
                    else {
                        continue;
                    };
                    let (mut acc, mut wsum) = (Vec3::ZERO, 0.0f32);
                    for (ky, wy) in kernel.iter().enumerate() {
                        for (kx, wx) in kernel.iter().enumerate() {
                            let (sx, sy) = (x + (kx as i32 - 2) * step, y + (ky as i32 - 2) * step);
                            if sx < 0 || sy < 0 || sx >= w || sy >= h {
                                continue;
                            }
                            let j = (sy * w + sx) as usize;
                            let (Some(cj), Some(nj), Some(aj), Some(dj)) =
                                (src.get(j), self.normal.get(j), alb.get(j), self.depth.get(j))
                            else {
                                continue;
                            };
                            let wn = nc.dot(*nj).max(0.0).powi(32);
                            let wa = (-(*ac - *aj).length_squared() / 0.01).exp();
                            let wd = (-((dc - dj).abs() / (0.05 * dc.max(0.1) * step as f32))).exp();
                            let wl = (-(lum3(*c) - lum3(*cj)).abs() / (sigma_l * (1.0 + lum3(*c)))).exp();
                            let k = wx * wy * wn * wa * wd * wl;
                            acc += *cj * k;
                            wsum += k;
                        }
                    }
                    if let Some(slot) = light.get_mut(i) {
                        *slot = if wsum > 1e-8 { acc / wsum } else { *c };
                    }
                }
            }
        }
        light.iter().zip(&alb).map(|(l, a)| *l * *a).collect()
    }

    /// Depth, normal and edge passes as greyscale and colour pictures, for guiding an image model
    /// (depth near = white; normals as colours; edges where depth or normal jump).
    pub fn guides(&self) -> (Image, Image, Image) {
        let (w, h) = (self.width, self.height);
        let far = self
            .depth
            .iter()
            .copied()
            .filter(|d| *d < 1e3)
            .fold(0.0f32, f32::max)
            .max(0.1);
        let mut depth = Vec::with_capacity((w * h * 4) as usize);
        let mut normal = Vec::with_capacity((w * h * 4) as usize);
        let mut edges = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                let d = self.depth.get(i).copied().unwrap_or(far);
                let g = (255.0 * (1.0 - (d / far).clamp(0.0, 1.0))) as u8;
                depth.extend([g, g, g, 255]);
                let n = self.normal.get(i).copied().unwrap_or(Vec3::ZERO);
                normal.extend([
                    ((n.x * 0.5 + 0.5) * 255.0) as u8,
                    ((n.y * 0.5 + 0.5) * 255.0) as u8,
                    ((n.z * 0.5 + 0.5) * 255.0) as u8,
                    255,
                ]);
                let mut edge = false;
                for (dx, dy) in [(1i64, 0i64), (0, 1)] {
                    let (sx, sy) = (x as i64 + dx, y as i64 + dy);
                    if sx >= w as i64 || sy >= h as i64 {
                        continue;
                    }
                    let j = (sy as u32 * w + sx as u32) as usize;
                    let dj = self.depth.get(j).copied().unwrap_or(far);
                    let nj = self.normal.get(j).copied().unwrap_or(Vec3::ZERO);
                    if (d - dj).abs() > 0.04 * d.min(dj).max(0.1) || n.dot(nj) < 0.9 {
                        edge = true;
                    }
                }
                let e = if edge { 255 } else { 0 };
                edges.extend([e, e, e, 255]);
            }
        }
        let img = |rgba| Image {
            width: w,
            height: h,
            rgba,
        };
        (img(depth), img(normal), img(edges))
    }
}

fn lum3(c: Vec3) -> f32 {
    c.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

/// ACES filmic tone curve (Narkowicz fit).
fn aces(x: Vec3) -> Vec3 {
    let (a, b, c, d, e) = (2.51, 0.03, 2.43, 0.59, 0.14);
    ((x * (x * a + Vec3::splat(b))) / (x * (x * c + Vec3::splat(d)) + Vec3::splat(e)))
        .clamp(Vec3::ZERO, Vec3::ONE)
}

/// Renders a picture in one go: `samples` passes, denoised.
pub fn photo(
    scene: &Scene,
    lamps: Vec<CeilingLight>,
    camera: &Camera,
    width: u32,
    height: u32,
    samples: u32,
    settings: TraceSettings,
) -> Image {
    let mut p = Progressive::new(Tracer::new(scene, lamps, settings), *camera, width, height);
    for _ in 0..samples.max(1) {
        p.pass();
    }
    p.image(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Mesh;

    fn plane(albedo: [u8; 3]) -> Scene {
        let mut s = Scene::default();
        let mut m = Mesh::default();
        let (a, b, c, d) = (
            Vec3::new(-50.0, 0.0, -50.0),
            Vec3::new(50.0, 0.0, -50.0),
            Vec3::new(50.0, 0.0, 50.0),
            Vec3::new(-50.0, 0.0, 50.0),
        );
        m.positions = vec![a, b, c, a, c, d];
        m.normals = vec![Vec3::Y; 6];
        m.uvs = vec![Vec2::ZERO; 6];
        m.indices = vec![0, 2, 1, 3, 5, 4];
        s.parts.insert(Material::Paint(albedo), m);
        s.min = Vec3::new(-50.0, 0.0, -50.0);
        s.max = Vec3::new(50.0, 0.0, 50.0);
        s
    }

    fn down() -> Camera {
        Camera {
            eye: Vec3::new(0.0, 3.0, 0.001),
            target: Vec3::ZERO,
            fov_deg: 30.0,
            near: 0.05,
            far: 100.0,
        }
    }

    #[test]
    fn a_matt_plane_under_an_even_sky_reflects_its_albedo() {
        // The furnace test: a surface that sees only a sky of radiance L sends back albedo × L
        // (through the coat's Fresnel the albedo is that of the base, less what the coat
        // reflects, plus the sky it reflects: still within a few per cent).
        let settings = TraceSettings {
            uniform_sky: true,
            sun: false,
            lights: false,
            sky_strength: 1.0,
            ..Default::default()
        };
        let scene = plane([200, 200, 200]);
        let mut p = Progressive::new(Tracer::new(&scene, vec![], settings), down(), 24, 16);
        for _ in 0..64 {
            p.pass();
        }
        let a = srgb_to_linear(200).min(0.9);
        let mean = p.radiance().iter().map(|c| c.x).sum::<f32>() / (24.0 * 16.0);
        assert!((mean - a).abs() < 0.03 * a + 0.01, "mean {mean}, albedo {a}");
    }

    #[test]
    fn the_same_settings_give_the_same_picture_and_more_samples_less_noise() {
        let settings = TraceSettings::default();
        let scene = plane([180, 170, 160]);
        let render = |n: u32| {
            let mut p = Progressive::new(Tracer::new(&scene, vec![], settings), down(), 16, 12);
            for _ in 0..n {
                p.pass();
            }
            p.radiance()
        };
        assert_eq!(render(4), render(4));
        let spread = |v: &[Vec3]| {
            let m = v.iter().map(|c| c.y).sum::<f32>() / v.len() as f32;
            v.iter().map(|c| (c.y - m).powi(2)).sum::<f32>() / v.len() as f32
        };
        assert!(spread(&render(64)) < spread(&render(2)));
    }

    #[test]
    fn the_bvh_finds_the_same_nearest_hit_as_testing_every_triangle() {
        // Many small random triangles.
        let mut rng = Rng::new(7, 1);
        let mut s = Scene::default();
        let mut m = Mesh::default();
        for k in 0..600u32 {
            let c = Vec3::new(rng.f() * 10.0 - 5.0, rng.f() * 3.0, rng.f() * 10.0 - 5.0);
            let a = c + Vec3::new(rng.f() - 0.5, rng.f() - 0.5, rng.f() - 0.5) * 0.6;
            let b = c + Vec3::new(rng.f() - 0.5, rng.f() - 0.5, rng.f() - 0.5) * 0.6;
            let d = c + Vec3::new(rng.f() - 0.5, rng.f() - 0.5, rng.f() - 0.5) * 0.6;
            m.positions.extend([a, b, d]);
            m.normals.extend([Vec3::Y; 3]);
            m.uvs.extend([Vec2::ZERO; 3]);
            m.indices.extend([3 * k, 3 * k + 1, 3 * k + 2]);
        }
        s.parts.insert(Material::Wall, m);
        let t = Tracer::new(&s, vec![], TraceSettings::default());
        for _ in 0..500 {
            let o = Vec3::new(rng.f() * 14.0 - 7.0, rng.f() * 5.0 - 1.0, rng.f() * 14.0 - 7.0);
            let d = uniform_sphere(&mut rng);
            let fast = t.intersect(o, d, 1e4).map(|h| h.t);
            let slow = t
                .tris
                .iter()
                .filter_map(|tri| Tracer::intersect_tri(tri, o, d, 1e4).map(|x| x.0))
                .fold(None, |b: Option<f32>, x| Some(b.map_or(x, |b| b.min(x))));
            match (fast, slow) {
                (Some(a), Some(b)) => assert!((a - b).abs() < 1e-5, "{a} vs {b}"),
                (None, None) => {}
                other => panic!("bvh and brute force disagree: {other:?}"),
            }
        }
    }

    fn quad(m: &mut Mesh, a: Vec3, b: Vec3, c: Vec3, d: Vec3) {
        let base = m.positions.len() as u32;
        m.positions.extend([a, b, c, d]);
        m.normals.extend([Vec3::Y; 4]);
        m.uvs.extend([Vec2::ZERO; 4]);
        m.indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// A 4 × 3 × 4 m room closed on every side but for a 1.2 × 1.2 m window of glass.
    fn room_with_window() -> Scene {
        let mut walls = Mesh::default();
        let mut glass = Mesh::default();
        let p = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
        quad(
            &mut walls,
            p(0.0, 0.0, 0.0),
            p(4.0, 0.0, 0.0),
            p(4.0, 0.0, 4.0),
            p(0.0, 0.0, 4.0),
        );
        quad(
            &mut walls,
            p(0.0, 3.0, 0.0),
            p(4.0, 3.0, 0.0),
            p(4.0, 3.0, 4.0),
            p(0.0, 3.0, 4.0),
        );
        quad(
            &mut walls,
            p(0.0, 0.0, 0.0),
            p(0.0, 3.0, 0.0),
            p(0.0, 3.0, 4.0),
            p(0.0, 0.0, 4.0),
        );
        quad(
            &mut walls,
            p(4.0, 0.0, 0.0),
            p(4.0, 3.0, 0.0),
            p(4.0, 3.0, 4.0),
            p(4.0, 0.0, 4.0),
        );
        quad(
            &mut walls,
            p(0.0, 0.0, 4.0),
            p(4.0, 0.0, 4.0),
            p(4.0, 3.0, 4.0),
            p(0.0, 3.0, 4.0),
        );
        // The wall at z = 0 with a hole from x 1.4–2.6, y 0.9–2.1.
        quad(
            &mut walls,
            p(0.0, 0.0, 0.0),
            p(1.4, 0.0, 0.0),
            p(1.4, 3.0, 0.0),
            p(0.0, 3.0, 0.0),
        );
        quad(
            &mut walls,
            p(2.6, 0.0, 0.0),
            p(4.0, 0.0, 0.0),
            p(4.0, 3.0, 0.0),
            p(2.6, 3.0, 0.0),
        );
        quad(
            &mut walls,
            p(1.4, 0.0, 0.0),
            p(2.6, 0.0, 0.0),
            p(2.6, 0.9, 0.0),
            p(1.4, 0.9, 0.0),
        );
        quad(
            &mut walls,
            p(1.4, 2.1, 0.0),
            p(2.6, 2.1, 0.0),
            p(2.6, 3.0, 0.0),
            p(1.4, 3.0, 0.0),
        );
        quad(
            &mut glass,
            p(1.4, 0.9, 0.0),
            p(2.6, 0.9, 0.0),
            p(2.6, 2.1, 0.0),
            p(1.4, 2.1, 0.0),
        );
        let mut s = Scene::default();
        s.parts.insert(Material::Wall, walls);
        s.parts.insert(Material::Glass, glass);
        s.min = Vec3::ZERO;
        s.max = p(4.0, 3.0, 4.0);
        s
    }

    #[test]
    fn sampling_the_windows_gives_the_same_light_as_finding_them_by_bouncing() {
        let settings = TraceSettings {
            sun: false,
            lights: false,
            max_bounces: 3,
            ..Default::default()
        };
        let cam = Camera {
            eye: Vec3::new(2.0, 1.6, 3.6),
            target: Vec3::new(2.0, 0.4, 1.0),
            fov_deg: 70.0,
            near: 0.05,
            far: 100.0,
        };
        let scene = room_with_window();
        let mean = |portals: bool, n: u32| {
            let mut t = Tracer::new(&scene, vec![], settings);
            assert!(!t.portals.is_empty());
            if !portals {
                t.portals.clear();
            }
            let mut p = Progressive::new(t, cam, 12, 8);
            for _ in 0..n {
                p.pass();
            }
            let r = p.radiance();
            r.iter().map(|c| c.y).sum::<f32>() / r.len() as f32
        };
        let (with, without) = (mean(true, 256), mean(false, 2048));
        assert!(with > 0.0);
        assert!(
            (with - without).abs() < 0.08 * without,
            "through the windows {with}, by bouncing {without}"
        );
    }
}
