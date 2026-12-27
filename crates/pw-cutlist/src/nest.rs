//! Laying parts out on sheets.
//!
//! A guillotine packer: every placement splits the free space it was put in by one straight cut
//! from edge to edge, so the whole sheet can be cut on a panel or beam saw. Parts are placed one
//! by one into the free rectangle they fit best, on the first sheet that has room; a new sheet is
//! opened only when none does. A few orders (longest side, area, width first), fits (short side,
//! area) and split rules are each tried, and the layout with the fewest sheets (then the fullest
//! sheets kept first, so the last one has the offcut) wins. Last, the parts on the final two to
//! four sheets are searched again on their own, which often saves a sheet.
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
    /// Leftover pieces big enough to keep (see `Production::offcut_min`), largest first.
    pub offcuts: Vec<Offcut>,
}

/// A leftover rectangle on a sheet, after its parts and their saw cuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offcut {
    pub x: Mm,
    pub y: Mm,
    /// Along the sheet's length.
    pub w: Mm,
    pub h: Mm,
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

/// Lays every group of the cut list out on sheets, each board on its own sheet size.
pub fn nest(list: &CutList, prod: &Production) -> (Vec<SheetLayout>, Vec<Unplaced>) {
    let (kerf, trim) = (prod.kerf, prod.trim);
    let mut sheets = Vec::new();
    let mut unplaced = Vec::new();
    for (gi, g) in list.groups.iter().enumerate() {
        let size = prod.sheet_for(&g.material, g.thickness);
        let [sl, sw] = size;
        // The usable area, with room for the kerf after the last part in a row (it falls off the
        // trimmed edge).
        let (uw, uh) = (sl - 2 * trim + kerf, sw - 2 * trim + kerf);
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
        let mut open = best.unwrap_or_default();
        improve_tail(g, &mut open, uw, uh, kerf, trim);
        let [ml, mw] = prod.offcut_min;
        for s in open {
            // A free rectangle's size includes the kerf of the cut that frees it.
            let mut offcuts: Vec<Offcut> = s
                .free
                .iter()
                .map(|f| Offcut {
                    x: trim + f.x,
                    y: trim + f.y,
                    w: f.w - kerf,
                    h: f.h - kerf,
                })
                .filter(|o| {
                    let (a, b) = (o.w.max(o.h), o.w.min(o.h));
                    a >= ml.max(mw) && b >= ml.min(mw)
                })
                .collect();
            offcuts.sort_by_key(|o| std::cmp::Reverse((i128::from(o.w) * i128::from(o.h), o.x, o.y)));
            sheets.push(SheetLayout {
                group: gi,
                material: g.material.clone(),
                thickness: g.thickness,
                size,
                placements: s.placements,
                offcuts,
            });
        }
    }
    (sheets, unplaced)
}

/// Tries to fit the parts of the last few sheets onto one sheet fewer: the first sheets of a
/// layout are full, the waste is at the end, so a fresh search over just those parts often frees a
/// sheet. The search is seeded, so the same design always gives the same layout.
fn improve_tail(g: &crate::Group, open: &mut Vec<Open>, uw: Mm, uh: Mm, kerf: Mm, trim: Mm) {
    for k in [2usize, 3, 4] {
        if open.len() < k {
            break;
        }
        let tail_start = open.len() - k;
        let parts: Vec<usize> = open[tail_start..]
            .iter()
            .flat_map(|s| s.placements.iter().map(|p| p.row))
            .collect();
        // Area bound: k − 1 sheets cannot hold more than their area.
        let area: i128 = parts
            .iter()
            .map(|&r| i128::from(g.rows[r].length + kerf) * i128::from(g.rows[r].width + kerf))
            .sum();
        if area > i128::from(uw) * i128::from(uh) * (k as i128 - 1) {
            continue;
        }
        let mut seed: u64 = 0xD1B5_4A32_D192_ED03 ^ (parts.len() as u64) << 8 ^ k as u64;
        let mut order = parts.clone();
        order.sort_by_key(|&r| std::cmp::Reverse(g.rows[r].area()));
        for attempt in 0..600 {
            if attempt > 0 {
                for i in (1..order.len()).rev() {
                    seed = seed
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1_442_695_040_888_963_407);
                    let j = (seed >> 33) as usize % (i + 1);
                    order.swap(i, j);
                }
            }
            let fit = if attempt % 2 == 0 {
                Fit::ShortSide
            } else {
                Fit::Area
            };
            let split = if attempt % 4 < 2 {
                Split::MaxArea
            } else {
                Split::ShorterLeftover
            };
            let fresh = pack_in_order(g, &order, fit, split, uw, uh, kerf, trim);
            if fresh.len() < k {
                open.truncate(tail_start);
                open.extend(fresh);
                return;
            }
        }
    }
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
