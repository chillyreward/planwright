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
//! - Drawer boxes are bought as runner systems, so only drawer *fronts* are parts here.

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    /// Sides, bottom, top, rails and shelves.
    Carcass,
    Back,
    /// Doors, drawer fronts, blind panels and fillers: what you see.
    Front,
    Plinth,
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
        });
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
    // Shelves, evenly spaced in the clear height between bottom and top.
    let clear0 = z0 + t;
    let clear = c.height - 2 * t;
    let n = c.shelves as Mm;
    for k in 1..=n {
        let zc = clear0 + clear * k / (n + 1);
        b.panel(
            format!("Shelf {k}"),
            Role::Carcass,
            carcass,
            [t, bk, zc - t / 2],
            [w - t, d - SHELF_SETBACK, zc - t / 2 + t],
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
    b.parts
}

pub fn worktop_parts(w: &Worktop) -> Vec<Part> {
    let mut b = Builder { parts: Vec::new() };
    b.panel(
        "Worktop",
        Role::Worktop,
        &w.material,
        [0, 0, 0],
        [w.length, w.depth, w.thickness],
        Grain::X,
        vec![w.length],
        None,
    );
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
