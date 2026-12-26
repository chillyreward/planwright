//! Laying parts out on sheets.
//!
//! A guillotine packer: every placement splits the free space it was put in by one straight cut
//! from edge to edge, so the whole sheet can be cut on a panel or beam saw. Parts are placed one
//! by one into the free rectangle they fit best, on the first sheet that has room; a new sheet is
//! opened only when none does. A few orders (longest side, area, width first), fits (short side,
//! area) and split rules are each tried, and the layout with the fewest sheets (then the fullest
//! sheets kept first, so the last one has the offcut) wins.
//!
//! Sizes: a sheet loses `trim` on every edge; each part takes its size plus `kerf` to its right
//! and below (the saw cut). Coordinates are mm from the sheet's top-left corner, x along its length.
//! Where a board has a grain, a part's length always runs along the sheet's length; without one,
//! parts may turn when that fits better.

use pw_doc::production::Production;
use pw_geom::Mm;

use crate::CutList;

/// One part on a sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    /// Index of the part's row in its cut-list group.
    pub row: usize,
    /// Top-left corner of the part on the sheet (mm).
    pub x: Mm,
    pub y: Mm,
    /// Size on the sheet: `w` along the sheet's length.
    pub w: Mm,
    pub h: Mm,
    /// Turned: the part's length runs across the sheet.
    pub rotated: bool,
}

/// One sheet of a board material, with its parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetLayout {
    /// Index of the cut-list group.
    pub group: usize,
    pub material: String,
    pub thickness: Mm,
    /// Sheet size as bought.
    pub size: [Mm; 2],
    pub placements: Vec<Placement>,
}

impl SheetLayout {
    /// Share of the sheet covered by parts, 0–1.
    pub fn used(&self) -> f64 {
        let parts: i128 = self
            .placements
            .iter()
            .map(|p| i128::from(p.w) * i128::from(p.h))
            .sum();
        parts as f64 / (i128::from(self.size[0]) * i128::from(self.size[1])) as f64
    }
}

/// A part too big for the sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unplaced {
    pub group: usize,
    pub row: usize,
    pub qty: usize,
    pub why: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Order {
    Longest,
    Area,
    Width,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fit {
    ShortSide,
    Area,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Split {
    MaxArea,
    ShorterLeftover,
}

/// Fewer sheets first; then the most used area on the sheets before the last.
fn score(open: &[Open]) -> (usize, i128) {
    let used = |o: &Open| {
        o.placements
            .iter()
            .map(|p| i128::from(p.w) * i128::from(p.h))
            .sum::<i128>()
    };
    let before_last: i128 = open.iter().rev().skip(1).map(used).sum();
    (open.len(), -before_last)
}

#[allow(clippy::too_many_arguments)]
fn pack(
    g: &crate::Group,
    parts: &[usize],
    order: Order,
    fit: Fit,
    split: Split,
    uw: Mm,
    uh: Mm,
    kerf: Mm,
    trim: Mm,
) -> Vec<Open> {
    let mut parts = parts.to_vec();
    let key = |ri: usize| -> (Mm, i128, Mm) {
        let r = &g.rows[ri];
        match order {
            Order::Longest => (r.length.max(r.width), r.area(), r.length.min(r.width)),
            Order::Area => (0, r.area(), r.length.max(r.width)),
            Order::Width => (r.length.min(r.width), r.area(), r.length.max(r.width)),
        }
    };
    parts.sort_by_key(|&a| std::cmp::Reverse((key(a), a)));
    pack_in_order(g, &parts, fit, split, uw, uh, kerf, trim)
}

/// Places the parts in the order given.
#[allow(clippy::too_many_arguments)]
fn pack_in_order(
    g: &crate::Group,
    parts: &[usize],
    fit: Fit,
    split: Split,
    uw: Mm,
    uh: Mm,
    kerf: Mm,
    trim: Mm,
) -> Vec<Open> {
    let mut open: Vec<Open> = Vec::new();
    for &ri in parts {
        let r = &g.rows[ri];
        let orientations: &[(Mm, Mm, bool)] = if g.grain {
            &[(r.length, r.width, false)]
        } else {
            &[(r.length, r.width, false), (r.width, r.length, true)]
        };
        let mut placed = false;
        for sheet in open.iter_mut() {
            let mut best: Option<(i128, usize, Mm, Mm, bool)> = None;
            for (fi, f) in sheet.free.iter().enumerate() {
                for &(w, h, rot) in orientations {
                    let (pw, ph) = (w + kerf, h + kerf);
                    if pw <= f.w && ph <= f.h {
                        let s = match fit {
                            Fit::ShortSide => i128::from((f.w - pw).min(f.h - ph)),
                            Fit::Area => i128::from(f.w) * i128::from(f.h) - i128::from(pw) * i128::from(ph),
                        };
                        if best.is_none_or(|b| s < b.0) {
                            best = Some((s, fi, w, h, rot));
                        }
                    }
                }
            }
            if let Some((_, fi, w, h, rot)) = best {
                place(sheet, fi, ri, w, h, rot, kerf, trim, split);
                placed = true;
                break;
            }
        }
        if !placed {
            let mut sheet = Open {
                free: vec![Free {
                    x: 0,
                    y: 0,
                    w: uw,
                    h: uh,
                }],
                placements: Vec::new(),
            };
            let &(w, h, rot) = orientations
                .iter()
                .find(|(w, h, _)| w + kerf <= uw && h + kerf <= uh)
                .unwrap_or(&orientations[0]);
            place(&mut sheet, 0, ri, w, h, rot, kerf, trim, split);
            open.push(sheet);
        }
    }
    open
}

#[derive(Clone, Copy, Debug)]
struct Free {
    x: Mm,
    y: Mm,
    w: Mm,
    h: Mm,
}

#[derive(Clone, Debug, Default)]
struct Open {
    free: Vec<Free>,
    placements: Vec<Placement>,
}

/// Lays every group of the cut list out on sheets.
pub fn nest(list: &CutList, prod: &Production) -> (Vec<SheetLayout>, Vec<Unplaced>) {
    let [sl, sw] = prod.sheet;
    let (kerf, trim) = (prod.kerf, prod.trim);
    // The usable area, with room for the kerf after the last part in a row (it falls off the
    // trimmed edge).
    let (uw, uh) = (sl - 2 * trim + kerf, sw - 2 * trim + kerf);
    let mut sheets = Vec::new();
    let mut unplaced = Vec::new();
    for (gi, g) in list.groups.iter().enumerate() {
        // Every part once, largest first (longest side, then area).
        let mut parts: Vec<usize> = Vec::new();
        for (ri, r) in g.rows.iter().enumerate() {
            let fits = |w: Mm, h: Mm| w + kerf <= uw && h + kerf <= uh;
            if !fits(r.length, r.width) && (g.grain || !fits(r.width, r.length)) {
                let why = if g.grain {
                    format!(
                        "{} × {} mm does not fit a {} × {} mm sheet with its grain along the sheet",
                        r.length, r.width, sl, sw
                    )
                } else {
                    format!(
                        "{} × {} mm is larger than a {} × {} mm sheet",
                        r.length, r.width, sl, sw
                    )
                };
                unplaced.push(Unplaced {
                    group: gi,
                    row: ri,
                    qty: r.qty,
                    why,
                });
                continue;
            }
            parts.extend(std::iter::repeat_n(ri, r.qty));
        }
        let mut best: Option<Vec<Open>> = None;
        for order in [Order::Longest, Order::Area, Order::Width] {
            for fit in [Fit::ShortSide, Fit::Area] {
                for split in [Split::MaxArea, Split::ShorterLeftover] {
                    let open = pack(g, &parts, order, fit, split, uw, uh, kerf, trim);
                    let better = match &best {
                        None => true,
                        Some(b) => score(&open) < score(b),
                    };
                    if better {
                        best = Some(open);
                    }
                }
            }
        }
        // Then a fixed set of shuffled orders (the same every time, so layouts never change by
        // themselves): small jobs often fit a sheet fewer that way.
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15 ^ parts.len() as u64;
        for _ in 0..48 {
            let mut order = parts.clone();
            for i in (1..order.len()).rev() {
                seed = seed
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let j = (seed >> 33) as usize % (i + 1);
                order.swap(i, j);
            }
            for split in [Split::MaxArea, Split::ShorterLeftover] {
                let open = pack_in_order(g, &order, Fit::ShortSide, split, uw, uh, kerf, trim);
                if best.as_ref().is_none_or(|b| score(&open) < score(b)) {
                    best = Some(open);
                }
            }
        }
        let open = best.unwrap_or_default();
        for s in open {
            sheets.push(SheetLayout {
                group: gi,
                material: g.material.clone(),
                thickness: g.thickness,
                size: prod.sheet,
                placements: s.placements,
            });
        }
    }
    (sheets, unplaced)
}

/// Puts a part at the top-left of free rectangle `fi` and splits what is left of it with one
/// straight cut: along the part's bottom edge or its right edge, whichever leaves the larger piece.
#[allow(clippy::too_many_arguments)]
fn place(
    sheet: &mut Open,
    fi: usize,
    row: usize,
    w: Mm,
    h: Mm,
    rotated: bool,
    kerf: Mm,
    trim: Mm,
    split: Split,
) {
    let f = sheet.free.swap_remove(fi);
    let (pw, ph) = (w + kerf, h + kerf);
    sheet.placements.push(Placement {
        row,
        x: trim + f.x,
        y: trim + f.y,
        w,
        h,
        rotated,
    });
    // Horizontal cut first: the strip below spans the whole width.
    let horizontal = [
        Free {
            x: f.x + pw,
            y: f.y,
            w: f.w - pw,
            h: ph,
        },
        Free {
            x: f.x,
            y: f.y + ph,
            w: f.w,
            h: f.h - ph,
        },
    ];
    // Vertical cut first: the strip to the right spans the whole height.
    let vertical = [
        Free {
            x: f.x + pw,
            y: f.y,
            w: f.w - pw,
            h: f.h,
        },
        Free {
            x: f.x,
            y: f.y + ph,
            w: pw,
            h: f.h - ph,
        },
    ];
    let pick = match split {
        Split::MaxArea => {
            let biggest = |s: &[Free; 2]| s.iter().map(|r| r.w * r.h).max().unwrap_or(0);
            if biggest(&horizontal) >= biggest(&vertical) {
                horizontal
            } else {
                vertical
            }
        }
        // Cut across the shorter leftover: keeps the long strip whole.
        Split::ShorterLeftover => {
            if f.w - pw < f.h - ph {
                horizontal
            } else {
                vertical
            }
        }
    };
    sheet
        .free
        .extend(pick.into_iter().filter(|r| r.w > kerf && r.h > kerf));
}
