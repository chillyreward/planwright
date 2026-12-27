//! Layer 3: what to cut, how to lay it out on sheets, what to buy, and what it costs.
//!
//! Everything here is derived from the design (`pw_parametric::parts` for every cabinet), so the
//! cut list, the 3D model and the drawings always agree:
//!
//! - [`cut_list`]: every board part, grouped by material and thickness, identical parts merged,
//!   with the edges that get banding.
//! - [`nest`]: parts laid out on sheets (guillotine cuts only, so a panel saw can make them),
//!   with saw kerf and edge trim, keeping the grain along the sheet's length where the board has
//!   one.
//! - [`bom`]: sheets, edge banding, worktops and hardware.
//! - [`quote`]: the bill of materials priced from the design's price list, in whole currency
//!   units, with every rounding rule written on the quote.

mod csv;
mod nest;
mod quote;

pub use csv::{bom_csv, cut_list_csv, quote_csv};
pub use nest::{Offcut, Placement, SheetLayout, Unplaced, nest};
pub use quote::{Bom, BomKind, BomLine, Quote, QuoteLine, bom, quote, worktop_joints};

use std::collections::BTreeMap;

use pw_doc::{DesignDocument, ItemKind};
use pw_geom::Mm;
use pw_parametric::{HolePurpose, Role};

/// One kind of part: the same size, banding and material, however many there are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The parts' names, joined when parts of different names are the same size ("Left side,
    /// Right side").
    pub name: String,
    /// The cabinets these parts belong to, in id order, each once.
    pub items: Vec<String>,
    /// Along the grain.
    pub length: Mm,
    pub width: Mm,
    pub qty: usize,
    /// Edge banding on [long edge 1, long edge 2, short edge 1, short edge 2].
    pub edges: [bool; 4],
    /// Holes drilled in one part.
    pub holes: usize,
}

impl Row {
    /// Banded length of one part, mm (without the allowance).
    pub fn banded_mm(&self) -> Mm {
        let [l1, l2, w1, w2] = self.edges;
        self.length * (Mm::from(l1) + Mm::from(l2)) + self.width * (Mm::from(w1) + Mm::from(w2))
    }

    pub fn banded_edges(&self) -> usize {
        self.edges.iter().filter(|e| **e).count()
    }

    /// Area of one part in mm².
    pub fn area(&self) -> i128 {
        i128::from(self.length) * i128::from(self.width)
    }
}

/// All parts of one board material at one thickness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub material: String,
    pub material_name: String,
    pub thickness: Mm,
    /// Parts keep their length along the sheet's length.
    pub grain: bool,
    pub rows: Vec<Row>,
}

impl Group {
    pub fn parts(&self) -> usize {
        self.rows.iter().map(|r| r.qty).sum()
    }

    /// Total part area, mm².
    pub fn area(&self) -> i128 {
        self.rows.iter().map(|r| r.area() * r.qty as i128).sum()
    }

    /// Total banded edge length (without allowances), mm.
    pub fn banded_mm(&self) -> Mm {
        self.rows.iter().map(|r| r.banded_mm() * r.qty as Mm).sum()
    }

    pub fn banded_edges(&self) -> usize {
        self.rows.iter().map(|r| r.banded_edges() * r.qty).sum()
    }
}

/// The cut list: groups in (material, thickness) order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CutList {
    pub groups: Vec<Group>,
}

impl CutList {
    pub fn parts(&self) -> usize {
        self.groups.iter().map(Group::parts).sum()
    }
}

/// Which roles are cut from board: everything on a cabinet except worktops and furniture blocks.
pub fn is_board(role: Role) -> bool {
    matches!(
        role,
        Role::Carcass | Role::Back | Role::Front | Role::Plinth | Role::Drawer
    )
}

/// Which of a part's edges are banded, from the lengths `pw_parametric` lists: each length equal
/// to the part's length bands a long edge, each equal to its width a short one.
fn edges_of(length: Mm, width: Mm, banded: &[Mm]) -> [bool; 4] {
    let mut e = [false; 4];
    for &b in banded {
        let slot = if b == length && !e[0] {
            Some(0)
        } else if b == length && !e[1] {
            Some(1)
        } else if b == width && !e[2] {
            Some(2)
        } else if b == width && !e[3] {
            Some(3)
        } else {
            None
        };
        if let Some(i) = slot {
            e[i] = true;
        }
    }
    e
}

/// Every board part of every cabinet in the design.
pub fn cut_list(doc: &DesignDocument) -> CutList {
    type Key = (String, Mm, Mm, Mm, [bool; 4], usize);
    let mut groups: BTreeMap<(String, Mm), BTreeMap<Key, Row>> = BTreeMap::new();
    for it in doc.items.values() {
        if !matches!(it.kind, ItemKind::Cabinet(_)) {
            continue;
        }
        for p in pw_parametric::parts(it) {
            if !is_board(p.role) {
                continue;
            }
            let grain = doc.material_has_grain(&p.material);
            // Without grain, a part is listed long side first; with grain, as cut.
            let (length, width) = if grain {
                (p.length, p.width)
            } else {
                (p.length.max(p.width), p.length.min(p.width))
            };
            let edges = edges_of(p.length, p.width, &p.banded);
            let edges = if !grain && p.width > p.length {
                [edges[2], edges[3], edges[0], edges[1]]
            } else {
                edges
            };
            let holes = p.holes.len();
            let key = (p.material.clone(), length, width, p.thickness, edges, holes);
            let rows = groups.entry((p.material.clone(), p.thickness)).or_default();
            let row = rows.entry(key).or_insert_with(|| Row {
                name: String::new(),
                items: Vec::new(),
                length,
                width,
                qty: 0,
                edges,
                holes,
            });
            row.qty += 1;
            if !row.name.split(", ").any(|n| n == p.name) {
                if !row.name.is_empty() {
                    row.name.push_str(", ");
                }
                row.name.push_str(&p.name);
            }
            if !row.items.contains(&it.id) {
                row.items.push(it.id.clone());
            }
        }
    }
    CutList {
        groups: groups
            .into_iter()
            .map(|((material, thickness), rows)| {
                let mut rows: Vec<Row> = rows.into_values().collect();
                // Largest first, as a saw operator works.
                rows.sort_by(|a, b| (b.length, b.width, &a.name).cmp(&(a.length, a.width, &b.name)));
                Group {
                    material_name: doc.material_name(&material).unwrap_or_else(|| material.clone()),
                    grain: doc.material_has_grain(&material),
                    material,
                    thickness,
                    rows,
                }
            })
            .collect(),
    }
}

/// Counts of the hardware the cabinets need.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HardwareCount {
    pub hinges: usize,
    pub runner_pairs: usize,
    pub handles: usize,
    pub shelf_pins: usize,
    /// Cabinets to assemble (fillers are not counted).
    pub cabinets: usize,
}

pub fn hardware(doc: &DesignDocument) -> HardwareCount {
    let mut h = HardwareCount::default();
    for it in doc.items.values() {
        let ItemKind::Cabinet(c) = &it.kind else { continue };
        if c.kind != pw_doc::CabinetKind::Filler {
            h.cabinets += 1;
        }
        let parts = pw_parametric::parts(it);
        for p in &parts {
            h.hinges += p
                .holes
                .iter()
                .filter(|x| x.purpose == HolePurpose::HingeCup)
                .count();
            h.shelf_pins += p
                .holes
                .iter()
                .filter(|x| x.purpose == HolePurpose::ShelfPin)
                .count();
            if matches!(
                p.front,
                Some(pw_parametric::FrontKind::Door { .. }) | Some(pw_parametric::FrontKind::Drawer)
            ) {
                h.handles += 1;
            }
            if p.role == Role::Drawer && p.name.ends_with(" bottom") {
                h.runner_pairs += 1;
            }
        }
    }
    h
}

#[cfg(test)]
mod tests;
