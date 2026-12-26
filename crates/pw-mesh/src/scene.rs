//! The 3D model of a design, derived from the document every time it changes. Never stored.
//!
//! Plan millimetres become world metres: world X = x / 1000, world Y (up) = height / 1000,
//! world Z = y / 1000. Because plan +y points down the screen, a camera looking straight down
//! with plan "up" at the top of the image sees the plan exactly as the editor draws it.
//!
//! Walls are extruded from the same outlines the plan drawing fills ([`pw_topology::outline`]),
//! so corners match the 2D view. Doors and windows cut holes through their wall with finished
//! reveals (jambs, sill and head); doors get a leaf standing open the way the plan's swing arc
//! shows; windows get a frame and glass. Every face carries its own normal (flat shading), and every
//! triangle is wound counter-clockwise when seen from the side its normal points to.

use std::collections::BTreeMap;

use glam::Vec3;
use pw_doc::{DesignDocument, End, OpeningKind, Side};
use pw_geom::{Vec2, triangulate};
use pw_topology::Room;
use pw_topology::outline::{WallOutline, wall_outlines};
use pw_topology::placement::{electrical_position, item_frame};

/// What a surface is made of. Each one is drawn in its own colour; glass is see-through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Material {
    /// The painted faces of walls, including the reveals of openings.
    Wall,
    /// The top of a wall, where it is "cut" (drawn dark like the plan when there is no ceiling).
    WallTop,
    Floor,
    Ceiling,
    DoorLeaf,
    WindowFrame,
    Glass,
    /// Cabinets, worktops, furniture and finished floors: the colour of the material the designer
    /// chose (sRGB).
    Paint([u8; 3]),
    /// Handles, switch plates and light fittings.
    Fitting,
}

impl Material {
    pub const ALL: [Material; 7] = [
        Material::Wall,
        Material::WallTop,
        Material::Floor,
        Material::Ceiling,
        Material::DoorLeaf,
        Material::WindowFrame,
        Material::Glass,
    ];

    /// Glass is drawn after everything else, blended over it.
    pub fn is_transparent(self) -> bool {
        self == Material::Glass
    }
}

/// Triangles of one material, each vertex with the normal of its face.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Total surface area in square metres.
    pub fn area(&self) -> f32 {
        self.triangles()
            .map(|[a, b, c]| (b - a).cross(c - a).length() / 2.0)
            .sum()
    }

    /// The corners of every triangle.
    pub fn triangles(&self) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        self.indices.as_chunks::<3>().0.iter().filter_map(|t| {
            let p = |i: u32| self.positions.get(i as usize).copied();
            Some([p(t[0])?, p(t[1])?, p(t[2])?])
        })
    }

    /// Adds a flat polygon (convex or not) facing `normal`.
    fn polygon(&mut self, pts: &[Vec3], normal: Vec3) {
        if pts.len() < 3 {
            return;
        }
        // Triangulate in the plane of the polygon: project onto the two axes the normal is not.
        let (u, v) = plane_axes(normal);
        let flat: Vec<Vec2> = pts
            .iter()
            .map(|p| Vec2::new(p.dot(u) as f64, p.dot(v) as f64))
            .collect();
        for [i, j, k] in triangulate(&flat) {
            if let (Some(a), Some(b), Some(c)) = (pts.get(i), pts.get(j), pts.get(k)) {
                self.triangle(*a, *b, *c, normal);
            }
        }
    }

    /// Adds one triangle, turned if needed so it winds counter-clockwise seen from its normal.
    fn triangle(&mut self, a: Vec3, b: Vec3, c: Vec3, normal: Vec3) {
        let area2 = (b - a).cross(c - a);
        if area2.length_squared() < 1e-12 {
            return;
        }
        let (b, c) = if area2.dot(normal) < 0.0 { (c, b) } else { (b, c) };
        let base = self.positions.len() as u32;
        self.positions.extend([a, b, c]);
        self.normals.extend([normal; 3]);
        self.indices.extend([base, base + 1, base + 2]);
    }

    /// A box whose footprint is the plan quad `q` (any order around), from height `h0` to `h1`.
    fn prism(&mut self, q: [Vec2; 4], h0: f64, h1: f64) {
        let ccw_on_screen = pw_geom::signed_area(&q) < 0.0;
        let q = if ccw_on_screen {
            [q[0], q[3], q[2], q[1]]
        } else {
            q
        };
        // Now the quad is clockwise on screen (positive signed area with +y down): walking it, the
        // outside is on the left of each edge in plan maths, i.e. normal = (d.y, -d.x).
        for i in 0..4 {
            let (a, b) = (q[i], q[(i + 1) % 4]);
            let Some(d) = (b - a).normalized() else { continue };
            let n = Vec2::new(d.y, -d.x);
            let nn = Vec3::new(n.x as f32, 0.0, n.y as f32);
            self.polygon(&[w(a, h0), w(b, h0), w(b, h1), w(a, h1)], nn);
        }
        self.polygon(&q.map(|p| w(p, h1)), Vec3::Y);
        self.polygon(&q.map(|p| w(p, h0)), Vec3::NEG_Y);
    }
}

fn plane_axes(n: Vec3) -> (Vec3, Vec3) {
    let helper = if n.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
    let u = helper.cross(n).normalize_or_zero();
    let v = n.cross(u);
    (u, v)
}

/// A plan point (mm) at a height (mm), in world metres.
pub fn w(p: Vec2, h: f64) -> Vec3 {
    Vec3::new((p.x / 1000.0) as f32, (h / 1000.0) as f32, (p.y / 1000.0) as f32)
}

/// A plan direction as a world direction (horizontal).
fn wd(d: Vec2) -> Vec3 {
    Vec3::new(d.x as f32, 0.0, d.y as f32)
}

/// What to include in the model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneOptions {
    /// Ceilings close the rooms from above: on for walking through, off for the doll's-house view.
    pub ceilings: bool,
    /// How far doors stand open, in degrees (0 = shut, 90 = open as drawn on the plan).
    pub door_open_deg: f64,
}

impl Default for SceneOptions {
    fn default() -> Self {
        Self {
            ceilings: false,
            door_open_deg: 90.0,
        }
    }
}

/// The 3D model: triangles grouped by material, and its bounding box.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub parts: BTreeMap<Material, Mesh>,
    pub min: Vec3,
    pub max: Vec3,
}

impl Scene {
    pub fn mesh(&self, m: Material) -> Option<&Mesh> {
        self.parts.get(&m)
    }

    pub fn triangle_count(&self) -> usize {
        self.parts.values().map(Mesh::triangle_count).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.triangle_count() == 0
    }

    pub fn center(&self) -> Vec3 {
        (self.min + self.max) / 2.0
    }

    fn part(&mut self, m: Material) -> &mut Mesh {
        self.parts.entry(m).or_default()
    }
}

/// One opening as the wall builder needs it: where along the wall, and from what height to what.
#[derive(Clone, Copy, Debug)]
struct Hole {
    s0: f64,
    s1: f64,
    bottom: f64,
    top: f64,
}

/// Builds the 3D model of the design. `rooms` are the rooms the editor already found
/// ([`pw_topology::detect_rooms`]); floors and ceilings come from them.
pub fn build_scene(doc: &DesignDocument, rooms: &[Room], opts: SceneOptions) -> Scene {
    let mut scene = Scene::default();
    for o in wall_outlines(doc) {
        wall(&mut scene, doc, &o, opts);
    }
    for r in rooms {
        let floor: Vec<Vec3> = r.floor.iter().map(|p| w(*p, 0.0)).collect();
        let finish = r
            .label_id
            .as_ref()
            .and_then(|id| doc.room_labels.get(id))
            .and_then(|l| l.floor.as_deref())
            .and_then(|m| doc.material_color(m));
        let m = finish.map_or(Material::Floor, Material::Paint);
        scene.part(m).polygon(&floor, Vec3::Y);
        if opts.ceilings {
            let h = r
                .walls
                .iter()
                .filter_map(|id| doc.walls.get(id))
                .map(|wl| wl.height)
                .min()
                .unwrap_or(doc.meta.default_wall_height) as f64;
            let ceil: Vec<Vec3> = r.floor.iter().map(|p| w(*p, h)).collect();
            scene.part(Material::Ceiling).polygon(&ceil, Vec3::NEG_Y);
        }
    }
    for item in doc.items.values() {
        add_item(&mut scene, doc, item);
    }
    for e in doc.electrical.values() {
        // Lights hang from ceilings; without ceilings (the doll's-house view) they would float.
        if opts.ceilings || !e.kind.on_ceiling() {
            add_electrical(&mut scene, doc, rooms, e);
        }
    }
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for m in scene.parts.values() {
        for p in &m.positions {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
    }
    if lo.x.is_finite() {
        scene.min = lo;
        scene.max = hi;
    }
    scene
}

/// A cabinet, worktop or piece of furniture: every panel as a box in its material's colour, and a
/// handle on each door and drawer front.
fn add_item(scene: &mut Scene, doc: &DesignDocument, item: &pw_doc::Item) {
    let Some(f) = item_frame(doc, item) else { return };
    for part in pw_parametric::parts(item) {
        let [x0, y0, z0] = part.min.map(|v| v as f64);
        let [x1, y1, z1] = part.max.map(|v| v as f64);
        let rgb = doc.material_color(&part.material).unwrap_or([0x99, 0x99, 0x99]);
        scene
            .part(Material::Paint(rgb))
            .prism(f.rect(x0, y0, x1, y1), f.z0 + z0, f.z0 + z1);
        // Handles: 128 mm bars, 12 mm square, 30 mm in from the opening edge of a door and
        // centred near the top of a drawer front.
        let (hy0, hy1) = (y1, y1 + 25.0);
        match part.front {
            Some(pw_parametric::FrontKind::Door { hinge }) => {
                let x = if hinge == End::A { x1 - 42.0 } else { x0 + 30.0 };
                // Base units have handles near the top, wall units near the bottom.
                let mid = if f.z0 > 1000.0 { z0 + 40.0 } else { z1 - 168.0 };
                scene.part(Material::Fitting).prism(
                    f.rect(x, hy0, x + 12.0, hy1),
                    f.z0 + mid,
                    f.z0 + mid + 128.0,
                );
            }
            Some(pw_parametric::FrontKind::Drawer) => {
                let xm = (x0 + x1) / 2.0;
                let z = z1 - 45.0;
                scene.part(Material::Fitting).prism(
                    f.rect(xm - 64.0, hy0, xm + 64.0, hy1),
                    f.z0 + z - 12.0,
                    f.z0 + z,
                );
            }
            _ => {}
        }
    }
}

/// Sockets and switches as plates on the wall face; lights as discs under the ceiling.
fn add_electrical(scene: &mut Scene, doc: &DesignDocument, rooms: &[Room], e: &pw_doc::ElectricalPoint) {
    let Some((p, height, facing)) = electrical_position(doc, e) else {
        return;
    };
    match (height, facing) {
        (Some(h), Some(n)) => {
            let along = Vec2::new(-n.y, n.x);
            let half_w = match e.kind {
                pw_doc::ElectricalKind::DoubleSocket => 73.0,
                pw_doc::ElectricalKind::CookerUnit => 73.0,
                _ => 43.0,
            };
            let q = [
                p - along * half_w,
                p + along * half_w,
                p + along * half_w + n * 10.0,
                p - along * half_w + n * 10.0,
            ];
            scene.part(Material::Fitting).prism(q, h - 43.0, h + 43.0);
        }
        _ => {
            // Under the lowest wall of the room the light is in (or the default height).
            let ceiling = pw_topology::room_at(rooms, p)
                .and_then(|r| {
                    r.walls
                        .iter()
                        .filter_map(|id| doc.walls.get(id))
                        .map(|wl| wl.height)
                        .min()
                })
                .unwrap_or(doc.meta.default_wall_height) as f64;
            let r = if e.kind == pw_doc::ElectricalKind::Spotlight {
                45.0
            } else {
                150.0
            };
            let q = [
                p + Vec2::new(-r, -r),
                p + Vec2::new(r, -r),
                p + Vec2::new(r, r),
                p + Vec2::new(-r, r),
            ];
            scene
                .part(Material::Paint([0xF4, 0xF2, 0xEE]))
                .prism(q, ceiling - 60.0, ceiling - 1.0);
        }
    }
}

fn wall(scene: &mut Scene, doc: &DesignDocument, o: &WallOutline, opts: SceneOptions) {
    let f = o.frame;
    let height = o.height;
    let mut holes: Vec<(Hole, &pw_doc::Opening)> = doc
        .openings
        .values()
        .filter(|op| op.wall_id == o.wall_id)
        .map(|op| {
            let half = op.width as f64 / 2.0;
            let bottom = op.sill_height as f64;
            (
                Hole {
                    s0: (op.offset as f64 - half).max(0.0),
                    s1: (op.offset as f64 + half).min(f.len),
                    bottom,
                    top: (bottom + op.height as f64).min(height),
                },
                op,
            )
        })
        .collect();
    holes.sort_by(|a, b| a.0.s0.total_cmp(&b.0.s0));

    // Cut the wall along its length at every opening edge. Each piece is either solid wall from
    // floor to top, or an opening with wall below its sill and above its head.
    let mut cuts: Vec<f64> = vec![0.0, f.len];
    for (h, _) in &holes {
        cuts.push(h.s0);
        cuts.push(h.s1);
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-9);

    let side_point = |s: f64, positive: bool| -> Vec2 {
        let (an, ap) = o.end_a();
        let (bn, bp) = o.end_b();
        if s <= 0.0 {
            if positive { ap } else { an }
        } else if s >= f.len {
            if positive { bp } else { bn }
        } else {
            f.at(s, if positive { f.half } else { -f.half })
        }
    };

    for pair in cuts.windows(2) {
        let (s0, s1) = (pair[0], pair[1]);
        if s1 - s0 < 1e-6 {
            continue;
        }
        let mid = (s0 + s1) / 2.0;
        let hole = holes
            .iter()
            .find(|(h, _)| mid > h.s0 && mid < h.s1)
            .map(|(h, _)| *h);
        // Height bands of solid wall in this piece.
        let bands: Vec<(f64, f64)> = match hole {
            None => vec![(0.0, height)],
            Some(h) => [(0.0, h.bottom), (h.top, height)]
                .into_iter()
                .filter(|(a, b)| b - a > 1e-6)
                .collect(),
        };
        for (positive, n) in [(false, f.n * -1.0), (true, f.n)] {
            let (p0, p1) = (side_point(s0, positive), side_point(s1, positive));
            for (h0, h1) in &bands {
                scene
                    .part(Material::Wall)
                    .polygon(&[w(p0, *h0), w(p1, *h0), w(p1, *h1), w(p0, *h1)], wd(n));
            }
        }
        // The top of the wall, unless an opening goes all the way up here.
        if bands.last().is_some_and(|(_, top)| (*top - height).abs() < 1e-6) {
            let q = o.band(s0, s1);
            let mat = if opts.ceilings {
                Material::Wall
            } else {
                Material::WallTop
            };
            scene.part(mat).polygon(&q.map(|p| w(p, height)), Vec3::Y);
        }
    }

    // Free ends (touching no other wall) are closed off.
    if o.free_a {
        let (n, p) = o.end_a();
        scene.part(Material::Wall).polygon(
            &[w(n, 0.0), w(p, 0.0), w(p, height), w(n, height)],
            wd(f.u * -1.0),
        );
    }
    if o.free_b {
        let (n, p) = o.end_b();
        scene
            .part(Material::Wall)
            .polygon(&[w(n, 0.0), w(p, 0.0), w(p, height), w(n, height)], wd(f.u));
    }

    for (h, op) in holes {
        let (neg0, pos0) = (f.at(h.s0, -f.half), f.at(h.s0, f.half));
        let (neg1, pos1) = (f.at(h.s1, -f.half), f.at(h.s1, f.half));
        let wall_mesh = scene.part(Material::Wall);
        // Jambs face into the opening.
        wall_mesh.polygon(
            &[
                w(neg0, h.bottom),
                w(pos0, h.bottom),
                w(pos0, h.top),
                w(neg0, h.top),
            ],
            wd(f.u),
        );
        wall_mesh.polygon(
            &[
                w(neg1, h.bottom),
                w(pos1, h.bottom),
                w(pos1, h.top),
                w(neg1, h.top),
            ],
            wd(f.u * -1.0),
        );
        if h.bottom > 1e-6 {
            wall_mesh.polygon(
                &[
                    w(neg0, h.bottom),
                    w(neg1, h.bottom),
                    w(pos1, h.bottom),
                    w(pos0, h.bottom),
                ],
                Vec3::Y,
            );
        }
        if h.top < height - 1e-6 {
            wall_mesh.polygon(
                &[w(neg0, h.top), w(neg1, h.top), w(pos1, h.top), w(pos0, h.top)],
                Vec3::NEG_Y,
            );
        }
        match op.kind {
            OpeningKind::Door => {
                // The floor carries on through the doorway (the threshold).
                scene
                    .part(Material::Floor)
                    .polygon(&[w(neg0, 0.0), w(neg1, 0.0), w(pos1, 0.0), w(pos0, 0.0)], Vec3::Y);
                door_leaf(scene, &f, h, op.hinge, op.swing, opts.door_open_deg)
            }
            OpeningKind::Window => window(scene, &f, h),
        }
    }
}

/// Leaf thickness and the gap left around it, in mm.
const LEAF: f64 = 40.0;
const LEAF_GAP: f64 = 5.0;

fn door_leaf(
    scene: &mut Scene,
    f: &pw_topology::outline::WallFrame,
    h: Hole,
    hinge: End,
    swing: Side,
    open_deg: f64,
) {
    let side = if swing == Side::Positive { 1.0 } else { -1.0 };
    let (s_hinge, toward) = if hinge == End::A {
        (h.s0, 1.0)
    } else {
        (h.s1, -1.0)
    };
    // The leaf hangs at the face of the wall it opens into, like the plan symbol.
    let pivot = f.at(s_hinge + toward * LEAF_GAP, side * (f.half - LEAF / 2.0));
    let length = (h.s1 - h.s0) - 2.0 * LEAF_GAP;
    let a = open_deg.to_radians();
    let shut = f.u * toward;
    let dir = shut * a.cos() + f.n * (side * a.sin());
    let across = Vec2::new(-dir.y, dir.x) * (LEAF / 2.0);
    let tip = pivot + dir * length;
    scene.part(Material::DoorLeaf).prism(
        [pivot - across, tip - across, tip + across, pivot + across],
        LEAF_GAP,
        h.top - LEAF_GAP,
    );
}

/// Window frame profile (face width) and depth, in mm.
const FRAME: f64 = 50.0;
const FRAME_DEPTH: f64 = 70.0;

fn window(scene: &mut Scene, f: &pw_topology::outline::WallFrame, h: Hole) {
    let d = FRAME_DEPTH / 2.0;
    let quad = |s0: f64, s1: f64| [f.at(s0, -d), f.at(s1, -d), f.at(s1, d), f.at(s0, d)];
    let frame = scene.part(Material::WindowFrame);
    frame.prism(quad(h.s0, h.s0 + FRAME), h.bottom, h.top);
    frame.prism(quad(h.s1 - FRAME, h.s1), h.bottom, h.top);
    frame.prism(quad(h.s0 + FRAME, h.s1 - FRAME), h.bottom, h.bottom + FRAME);
    frame.prism(quad(h.s0 + FRAME, h.s1 - FRAME), h.top - FRAME, h.top);
    let (g0, g1) = (f.at(h.s0 + FRAME, 0.0), f.at(h.s1 - FRAME, 0.0));
    scene.part(Material::Glass).polygon(
        &[
            w(g0, h.bottom + FRAME),
            w(g1, h.bottom + FRAME),
            w(g1, h.top - FRAME),
            w(g0, h.top - FRAME),
        ],
        wd(f.n),
    );
}
