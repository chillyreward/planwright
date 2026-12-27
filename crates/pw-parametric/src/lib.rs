//! Layer 2: cabinets, worktops and furniture as exact panels.
//!
//! Every item becomes a list of [`Part`]s: boxes in the item's own frame, in whole millimetres. The
//! 3D model draws them, the elevations draw their fronts, and (in stage 6) the cut list counts them,
//! so all three always agree.
//!
//! The item's frame: **x** runs along its width (along the wall, from the end nearer wall end `a`),
//! **y** runs from its back (the wall) to its front, **z** runs up from its underside. Where that
//! frame sits in the plan is [`pw_topology`]'s job (`placement`), not this crate's.
//!
//! How a cabinet is put together (18 mm boards on the 32 mm system by default):
//! - The back panel covers the whole carcass behind the sides; the sides stand on the plinth
//!   zone's top and run from the back panel to the front edge. The bottom sits between the sides.
//! - Base and corner units have two 100 mm rails at the top (the worktop closes them); wall and
//!   tall units have a full top panel.
//! - Shelves sit between the sides, 20 mm back from the front edge, evenly spaced.
//! - The plinth (kickboard) is set back 50 mm from the carcass front.
//! - Fronts stand 2 mm proud of the carcass with 2 mm gaps at the edges and 3 mm between fronts.
//!   With doors and drawers together, drawers take 150 mm each at the top and doors fill the rest.
//! - Drawer boxes are cut from the carcass board for ball-bearing side-mount runners: 13 mm
//!   clearance each side, the longest standard runner that fits the depth, a 6 mm bottom
//!   (the back panel's board) under the box. The runners themselves are hardware, not parts.
//! - Drilling follows the 32 mm system: 5 mm shelf-pin holes in two rows 37 mm from the front and
//!   back of each side under every shelf; 35 mm hinge cups 22 mm from the door's hinge edge
//!   (2 to 5 hinges by door height, 100 mm from each end); and each hinge's mounting plate as two
//!   5 mm holes 37 mm from the side's front edge, 32 mm apart.

use pw_doc::{Cabinet, CabinetKind, End, Furniture, FurnitureKind, Item, ItemKind, Worktop};
use pw_geom::Mm;

/// Gap between a front and the carcass edge, and between fronts and the carcass face.
pub const FRONT_GAP: Mm = 2;
/// Gap between two neighbouring fronts.
pub const FRONT_JOINT: Mm = 3;
/// Height of each drawer front when the cabinet also has doors.
pub const DRAWER_FRONT: Mm = 150;
/// Width of the top rails on base units.
pub const RAIL: Mm = 100;
/// How far shelves sit back from the carcass front.
pub const SHELF_SETBACK: Mm = 20;
/// How far the plinth sits back from the carcass front.
pub const PLINTH_SETBACK: Mm = 50;
/// Space each side of a drawer box for ball-bearing side-mount runners.
pub const RUNNER_CLEARANCE: Mm = 13;
/// Standard runner lengths; a box is as deep as the longest one that fits.
pub const RUNNER_LENGTHS: [Mm; 8] = [250, 300, 350, 400, 450, 500, 550, 600];
/// The 32 mm system: front and rear hole rows sit this far in from the side's edges.
pub const SYSTEM_ROW: Mm = 37;
/// Hinge cup: diameter, depth, and centre distance from the door's hinge edge.
pub const HINGE_CUP: (Mm, Mm, Mm) = (35, 13, 22);
/// Hinges sit this far from the top and bottom of a door.
pub const HINGE_INSET: Mm = 100;

/// What a hole is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HolePurpose {
    ShelfPin,
    HingeCup,
    HingePlate,
}

impl HolePurpose {
    pub fn word(self) -> &'static str {
        match self {
            HolePurpose::ShelfPin => "shelf pin",
            HolePurpose::HingeCup => "hinge cup",
            HolePurpose::HingePlate => "hinge plate",
        }
    }
}

/// A drilled hole, in the item's frame: `at` is the centre on the face it is drilled from and
/// `normal` points out of that face (the drill goes the other way, `depth` mm into the board).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hole {
    pub at: [Mm; 3],
    pub normal: [i8; 3],
    pub diameter: Mm,
    pub depth: Mm,
    pub purpose: HolePurpose,
}

/// How many hinges a door of this height needs.
pub fn hinge_count(height: Mm) -> usize {
    match height {
        ..=900 => 2,
        901..=1600 => 3,
        1601..=2000 => 4,
        _ => 5,
    }
}

/// Hinge centre heights along a door, measured from its bottom edge.
pub fn hinge_positions(height: Mm) -> Vec<Mm> {
    let n = hinge_count(height) as Mm;
    let (lo, hi) = (HINGE_INSET.min(height / 4), height - HINGE_INSET.min(height / 4));
    (0..n).map(|k| lo + (hi - lo) * k / (n - 1)).collect()
}

/// The longest standard runner for an inside depth (10 mm left behind it), if any fits.
pub fn runner_length(inside_depth: Mm) -> Option<Mm> {
    RUNNER_LENGTHS
        .iter()
        .rev()
        .copied()
        .find(|&l| l <= inside_depth - 10)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    /// Sides, bottom, top, rails and shelves.
    Carcass,
    Back,
    /// Doors, drawer fronts, blind panels and fillers: what you see.
    Front,
    Plinth,
    /// Drawer box sides, fronts, backs and bottoms (inside the cabinet, behind the drawer front).
    Drawer,
    Worktop,
    /// Furniture blocks: shown in 3D and on drawings, never cut.
    Furniture,
}

/// A door or drawer front, so drawings can show how it opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrontKind {
    /// Hinged on the given side of the frame (x = 0 side is `A`).
    Door {
        hinge: End,
    },
    Drawer,
    /// Does not open (a filler or a corner unit's blind panel).
    Fixed,
}

/// One panel (or furniture block), as a box in the item's frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// "Left side", "Door 2", "Shelf 1".
    pub name: String,
    pub role: Role,
    pub material: String,
    /// The box's lowest corner and its highest, in the item's frame (mm).
    pub min: [Mm; 3],
    pub max: [Mm; 3],
    /// Cut sizes: `length` runs with the grain, `width` across it, `thickness` through the board.
    pub length: Mm,
    pub width: Mm,
    pub thickness: Mm,
    /// Lengths of the edges that get edge banding.
    pub banded: Vec<Mm>,
    pub front: Option<FrontKind>,
    /// Holes drilled into this part (see [`Hole`]).
    pub holes: Vec<Hole>,
}

impl Part {
    pub fn size(&self) -> [Mm; 3] {
        [
            self.max[0] - self.min[0],
            self.max[1] - self.min[1],
            self.max[2] - self.min[2],
        ]
    }

    /// Volume in mm³ (used by tests to check nothing overlaps).
    pub fn volume(&self) -> i128 {
        self.size().iter().map(|&d| d as i128).product()
    }

    /// True when two parts share some volume (touching faces do not count).
    pub fn overlaps(&self, o: &Part) -> bool {
        (0..3).all(|i| self.min[i] < o.max[i] && o.min[i] < self.max[i])
    }
}

/// Which axis the grain (cut length) runs along.
#[derive(Clone, Copy)]
enum Grain {
    X,
    Y,
    Z,
}

struct Builder {
    parts: Vec<Part>,
}

impl Builder {
    #[allow(clippy::too_many_arguments)]
    fn panel(
        &mut self,
        name: impl Into<String>,
        role: Role,
        material: &str,
        min: [Mm; 3],
        max: [Mm; 3],
        grain: Grain,
        banded: Vec<Mm>,
        front: Option<FrontKind>,
    ) {
        let s = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
        if s.iter().any(|&d| d <= 0) {
            return;
        }
        let along = match grain {
            Grain::X => 0,
            Grain::Y => 1,
            Grain::Z => 2,
        };
        // Thickness is the smallest side; length is the grain side; width is the one left.
        let thin = (0..3).filter(|&i| i != along).min_by_key(|&i| s[i]).unwrap_or(0);
        let other = (0..3).find(|&i| i != along && i != thin).unwrap_or(0);
        self.parts.push(Part {
            name: name.into(),
            role,
            material: material.to_owned(),
            min,
            max,
            length: s[along],
            width: s[other],
            thickness: s[thin],
            banded,
            front,
            holes: Vec::new(),
        });
    }

    fn drill(&mut self, name: &str, hole: Hole) {
        if let Some(p) = self.parts.iter_mut().find(|p| p.name == name) {
            p.holes.push(hole);
        }
    }
}

/// Every part of an item, in its own frame.
pub fn parts(item: &Item) -> Vec<Part> {
    match &item.kind {
        ItemKind::Cabinet(c) => cabinet_parts(c),
        ItemKind::Worktop(w) => worktop_parts(w),
        ItemKind::Furniture(f) => furniture_parts(f),
    }
}

/// Splits `total` into `n` whole-millimetre pieces with `joint` between them; the last piece takes
/// any remainder, so the pieces and joints add up to `total` exactly.
pub fn split(total: Mm, n: Mm, joint: Mm) -> Vec<Mm> {
    if n <= 0 {
        return Vec::new();
    }
    let net = total - joint * (n - 1);
    let each = net.div_euclid(n);
    let mut v = vec![each; n as usize];
    if let Some(last) = v.last_mut() {
        *last += net - each * n;
    }
    v
}

pub fn cabinet_parts(c: &Cabinet) -> Vec<Part> {
    let mut b = Builder { parts: Vec::new() };
    let (w, d, t, bk, p) = (c.width, c.depth, c.board, c.back, c.plinth);
    let (z0, z1) = (p, p + c.height);
    let carcass = c.carcass_material.as_str();
    let front = c.front_material.as_str();
    let face = d + FRONT_GAP; // the fronts' back face

    if c.kind == CabinetKind::Filler {
        b.panel(
            "Filler",
            Role::Front,
            front,
            [0, d - t, 0],
            [w, d, z1],
            Grain::Z,
            vec![z1],
            Some(FrontKind::Fixed),
        );
        return b.parts;
    }

    // Carcass.
    b.panel(
        "Back",
        Role::Back,
        carcass,
        [0, 0, z0],
        [w, bk, z1],
        Grain::Z,
        vec![],
        None,
    );
    b.panel(
        "Left side",
        Role::Carcass,
        carcass,
        [0, bk, z0],
        [t, d, z1],
        Grain::Z,
        vec![c.height],
        None,
    );
    b.panel(
        "Right side",
        Role::Carcass,
        carcass,
        [w - t, bk, z0],
        [w, d, z1],
        Grain::Z,
        vec![c.height],
        None,
    );
    b.panel(
        "Bottom",
        Role::Carcass,
        carcass,
        [t, bk, z0],
        [w - t, d, z0 + t],
        Grain::X,
        vec![w - 2 * t],
        None,
    );
    if matches!(c.kind, CabinetKind::Base | CabinetKind::Corner) {
        b.panel(
            "Front rail",
            Role::Carcass,
            carcass,
            [t, d - RAIL, z1 - t],
            [w - t, d, z1],
            Grain::X,
            vec![w - 2 * t],
            None,
        );
        b.panel(
            "Back rail",
            Role::Carcass,
            carcass,
            [t, bk, z1 - t],
            [w - t, bk + RAIL, z1],
            Grain::X,
            vec![],
            None,
        );
    } else {
        b.panel(
            "Top",
            Role::Carcass,
            carcass,
            [t, bk, z1 - t],
            [w - t, d, z1],
            Grain::X,
            vec![w - 2 * t],
            None,
        );
    }
    // Plinth.
    if p > 0 {
        b.panel(
            "Plinth",
            Role::Plinth,
            front,
            [0, d - PLINTH_SETBACK - t, 0],
            [w, d - PLINTH_SETBACK, p],
            Grain::X,
            vec![w],
            None,
        );
    }

    // Fronts: the area they cover runs from x0 to x1, with the corner unit's blind panel beside it.
    let (mut x0, mut x1) = (0, w);
    if c.kind == CabinetKind::Corner && c.blind > 0 {
        let (b0, b1) = if c.blind_end == End::A {
            (FRONT_GAP, c.blind)
        } else {
            (w - c.blind, w - FRONT_GAP)
        };
        b.panel(
            "Blind panel",
            Role::Front,
            front,
            [b0, face, z0 + FRONT_GAP],
            [b1, face + t, z1 - FRONT_GAP],
            Grain::Z,
            vec![],
            Some(FrontKind::Fixed),
        );
        if c.blind_end == End::A {
            x0 = c.blind + FRONT_JOINT;
        } else {
            x1 = w - c.blind - FRONT_JOINT;
        }
    }
    let fx0 = x0 + if x0 == 0 { FRONT_GAP } else { 0 };
    let fx1 = x1 - if x1 == w { FRONT_GAP } else { 0 };
    let (fz0, fz1) = (z0 + FRONT_GAP, z1 - FRONT_GAP);
    let (doors, drawers) = (c.doors as Mm, c.drawers as Mm);

    // Drawers from the top down.
    let mut door_top = fz1;
    if drawers > 0 {
        let heights = if doors > 0 {
            vec![DRAWER_FRONT; drawers as usize]
        } else {
            split(fz1 - fz0, drawers, FRONT_JOINT)
        };
        let mut top = fz1;
        for (k, h) in heights.iter().enumerate() {
            let bottom = top - h;
            b.panel(
                format!("Drawer front {}", k + 1),
                Role::Front,
                front,
                [fx0, face, bottom],
                [fx1, face + t, top],
                Grain::X,
                vec![fx1 - fx0, fx1 - fx0, *h, *h],
                Some(FrontKind::Drawer),
            );
            top = bottom - FRONT_JOINT;
        }
        door_top = top;
    }
    if doors > 0 && door_top - fz0 > 0 {
        let widths = split(fx1 - fx0, doors, FRONT_JOINT);
        let h = door_top - fz0;
        let mut x = fx0;
        for (k, dw) in widths.iter().enumerate() {
            // Pairs open from the middle; a single door hinges on the side away from the blind part.
            let hinge = if doors == 1 {
                if c.kind == CabinetKind::Corner && c.blind_end == End::B {
                    End::A
                } else if c.kind == CabinetKind::Corner {
                    End::B
                } else {
                    End::A
                }
            } else if k % 2 == 0 {
                End::A
            } else {
                End::B
            };
            b.panel(
                format!("Door {}", k + 1),
                Role::Front,
                front,
                [x, face, fz0],
                [x + dw, face + t, door_top],
                Grain::Z,
                vec![h, h, *dw, *dw],
                Some(FrontKind::Door { hinge }),
            );
            x += dw + FRONT_JOINT;
        }
    }

    // Drawer boxes behind each drawer front, between the runners.
    let inside0 = t.max(x0) + RUNNER_CLEARANCE;
    let inside1 = (w - t).min(x1) - RUNNER_CLEARANCE;
    let runner = runner_length(d - bk);
    let mut lowest_box = z1 - t;
    if let Some(len) = runner {
        let y0 = d - len;
        let fronts: Vec<(String, Mm, Mm)> = b
            .parts
            .iter()
            .filter(|p| p.front == Some(FrontKind::Drawer))
            .map(|p| (p.name.clone(), p.min[2], p.max[2]))
            .collect();
        for (k, (_, fb, ft)) in fronts.iter().enumerate() {
            let zb = (*fb).max(z0 + t) + 5;
            let zt = (*ft).min(z1 - t) - 15;
            if zt - zb < 60 || inside1 - inside0 < 2 * t + 50 {
                continue;
            }
            lowest_box = lowest_box.min(zb);
            let n = k + 1;
            let zs = zb + bk;
            b.panel(
                format!("Drawer {n} bottom"),
                Role::Drawer,
                carcass,
                [inside0, y0, zb],
                [inside1, d, zs],
                Grain::X,
                vec![],
                None,
            );
            b.panel(
                format!("Drawer {n} left side"),
                Role::Drawer,
                carcass,
                [inside0, y0, zs],
                [inside0 + t, d, zt],
                Grain::Y,
                vec![len],
                None,
            );
            b.panel(
                format!("Drawer {n} right side"),
                Role::Drawer,
                carcass,
                [inside1 - t, y0, zs],
                [inside1, d, zt],
                Grain::Y,
                vec![len],
                None,
            );
            b.panel(
                format!("Drawer {n} front"),
                Role::Drawer,
                carcass,
                [inside0 + t, d - t, zs],
                [inside1 - t, d, zt],
                Grain::X,
                vec![inside1 - inside0 - 2 * t],
                None,
            );
            b.panel(
                format!("Drawer {n} back"),
                Role::Drawer,
                carcass,
                [inside0 + t, y0, zs],
                [inside1 - t, y0 + t, zt],
                Grain::X,
                vec![inside1 - inside0 - 2 * t],
                None,
            );
        }
    }

    // Shelves, evenly spaced in the clear height between the bottom and the top (or the lowest
    // drawer box), each resting on four 5 mm pins.
    let clear0 = z0 + t;
    let clear_top = if drawers > 0 {
        lowest_box.min(door_top)
    } else {
        z1 - t
    };
    let clear = clear_top - clear0;
    let n = c.shelves as Mm;
    if clear > (n + 1) * (t + 40) {
        for k in 1..=n {
            let zc = clear0 + clear * k / (n + 1);
            let under = zc - t / 2;
            let name = format!("Shelf {k}");
            b.panel(
                &name,
                Role::Carcass,
                carcass,
                [t, bk, under],
                [w - t, d - SHELF_SETBACK, under + t],
                Grain::X,
                vec![w - 2 * t],
                None,
            );
            let pin_z = under - 3;
            for y in [d - SYSTEM_ROW, bk + SYSTEM_ROW] {
                for (side, x, nx) in [("Left side", t, 1), ("Right side", w - t, -1)] {
                    b.drill(
                        side,
                        Hole {
                            at: [x, y, pin_z],
                            normal: [nx, 0, 0],
                            diameter: 5,
                            depth: 12,
                            purpose: HolePurpose::ShelfPin,
                        },
                    );
                }
            }
        }
    }

    // Hinges: cups in the doors, mounting plates on the carcass side they hang from.
    let doors_now: Vec<(String, [Mm; 3], [Mm; 3], End)> = b
        .parts
        .iter()
        .filter_map(|p| match p.front {
            Some(FrontKind::Door { hinge }) => Some((p.name.clone(), p.min, p.max, hinge)),
            _ => None,
        })
        .collect();
    let (cup_d, cup_depth, cup_in) = HINGE_CUP;
    for (name, min, max, hinge) in doors_now {
        let h = max[2] - min[2];
        let edge_x = if hinge == End::A { min[0] } else { max[0] };
        let cup_x = if hinge == End::A {
            edge_x + cup_in
        } else {
            edge_x - cup_in
        };
        // The plate goes on a side only when the door hangs at that side.
        let side = match hinge {
            End::A if min[0] <= t + FRONT_GAP => Some(("Left side", t, 1)),
            End::B if max[0] >= w - t - FRONT_GAP => Some(("Right side", w - t, -1)),
            _ => None,
        };
        for zh in hinge_positions(h) {
            let z = min[2] + zh;
            b.drill(
                &name,
                Hole {
                    at: [cup_x, min[1], z],
                    normal: [0, -1, 0],
                    diameter: cup_d,
                    depth: cup_depth,
                    purpose: HolePurpose::HingeCup,
                },
            );
            if let Some((sname, x, nx)) = side {
                for dz in [-16, 16] {
                    b.drill(
                        sname,
                        Hole {
                            at: [x, d - SYSTEM_ROW, z + dz],
                            normal: [nx, 0, 0],
                            diameter: 5,
                            depth: 12,
                            purpose: HolePurpose::HingePlate,
                        },
                    );
                }
            }
        }
    }
    b.parts
}

/// A worktop as one slab, or as the pieces of slab around its cut-outs (so the 3D view and the
/// walkthrough show the holes). `x` runs along the worktop, `y` from the wall.
pub fn worktop_parts(w: &Worktop) -> Vec<Part> {
    // Rectangles [x0, y0, x1, y1] still solid.
    let mut solid = vec![[0, 0, w.length, w.depth]];
    for c in &w.cutouts {
        let hole = [c.x, c.y, c.x + c.width, c.y + c.depth];
        let mut next = Vec::with_capacity(solid.len() + 3);
        for r in solid {
            let touches = hole[0] < r[2] && r[0] < hole[2] && hole[1] < r[3] && r[1] < hole[3];
            if !touches {
                next.push(r);
                continue;
            }
            let (hx0, hy0) = (hole[0].max(r[0]), hole[1].max(r[1]));
            let (hx1, hy1) = (hole[2].min(r[2]), hole[3].min(r[3]));
            // Full-length strips behind and in front of the hole, then the two ends beside it.
            for piece in [
                [r[0], r[1], r[2], hy0],
                [r[0], hy1, r[2], r[3]],
                [r[0], hy0, hx0, hy1],
                [hx1, hy0, r[2], hy1],
            ] {
                if piece[2] > piece[0] && piece[3] > piece[1] {
                    next.push(piece);
                }
            }
        }
        solid = next;
    }
    let mut b = Builder { parts: Vec::new() };
    let n = solid.len();
    for (k, r) in solid.into_iter().enumerate() {
        let name = if n == 1 {
            "Worktop".to_owned()
        } else {
            format!("Worktop piece {}", k + 1)
        };
        // The front edge is finished where a piece reaches the front.
        let banded = if r[3] == w.depth {
            vec![r[2] - r[0]]
        } else {
            vec![]
        };
        b.panel(
            &name,
            Role::Worktop,
            &w.material,
            [r[0], r[1], 0],
            [r[2], r[3], w.thickness],
            Grain::X,
            banded,
            None,
        );
    }
    b.parts
}

/// Furniture as a few honest blocks: enough to plan with and to see in the walkthrough.
pub fn furniture_parts(f: &Furniture) -> Vec<Part> {
    let mut b = Builder { parts: Vec::new() };
    let (w, d, h) = (f.width, f.depth, f.height);
    let m = f.material.as_str();
    let mut block = |name: &str, min: [Mm; 3], max: [Mm; 3]| {
        b.panel(name, Role::Furniture, m, min, max, Grain::X, vec![], None);
    };
    match f.kind {
        FurnitureKind::Sofa => {
            let arm = (w / 10).clamp(80, 250);
            let seat = (h * 45 / 100).max(1);
            block("Base", [arm, 0, 0], [w - arm, d, seat]);
            block("Back", [arm, 0, seat], [w - arm, d / 4, h]);
            block("Left arm", [0, 0, 0], [arm, d, h * 7 / 10]);
            block("Right arm", [w - arm, 0, 0], [w, d, h * 7 / 10]);
        }
        FurnitureKind::Bed => {
            let head = 60.min(d / 4);
            let mattress = (h * 55 / 100).max(1);
            block("Headboard", [0, 0, 0], [w, head, h]);
            block("Base and mattress", [0, head, 0], [w, d, mattress]);
        }
        FurnitureKind::Table | FurnitureKind::Desk => {
            let top = 30.min(h / 2);
            let leg = 60.min(w / 4).min(d / 4);
            block("Top", [0, 0, h - top], [w, d, h]);
            for (k, (x, y)) in [(0, 0), (w - leg, 0), (0, d - leg), (w - leg, d - leg)]
                .into_iter()
                .enumerate()
            {
                block(&format!("Leg {}", k + 1), [x, y, 0], [x + leg, y + leg, h - top]);
            }
        }
        FurnitureKind::Chair => {
            let seat = (h * 52 / 100).max(1);
            let leg = 40.min(w / 4).min(d / 4);
            block("Seat", [0, 0, seat - 40], [w, d, seat]);
            block("Back", [0, 0, seat], [w, 40.min(d / 4), h]);
            for (k, (x, y)) in [(0, 0), (w - leg, 0), (0, d - leg), (w - leg, d - leg)]
                .into_iter()
                .enumerate()
            {
                block(
                    &format!("Leg {}", k + 1),
                    [x, y, 0],
                    [x + leg, y + leg, seat - 40],
                );
            }
        }
        FurnitureKind::Wardrobe | FurnitureKind::Block => {
            block("Body", [0, 0, 0], [w, d, h]);
        }
    }
    b.parts
}

#[cfg(test)]
mod tests;
