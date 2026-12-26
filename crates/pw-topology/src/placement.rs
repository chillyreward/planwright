//! Where items and electrical points sit in the plan, and whether anything runs into anything.
//!
//! An item's own frame (see `pw-parametric`) has x along its width, y from its back to its front
//! and z up. [`ItemFrame`] places that frame in the plan. On a wall, the item's back lies on the
//! wall face of its side and x runs along the wall from end `a` towards `b`; free-standing, it is
//! centred on its point and turned by its rotation.

use pw_doc::{DesignDocument, ElectricalMount, ElectricalPoint, Item, Mount, Side};
use pw_geom::Vec2;

use crate::outline::{WallFrame, wall_outlines};

/// An item's frame in the plan: `origin` is its back corner at x = 0, `ax` the unit direction of
/// its width, `ay` the unit direction from its back to its front.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemFrame {
    pub origin: Vec2,
    pub ax: Vec2,
    pub ay: Vec2,
    /// Underside above the floor (mm).
    pub z0: f64,
    pub width: f64,
    pub depth: f64,
    pub height: f64,
}

impl ItemFrame {
    /// A point of the item's frame (mm along its width, mm out from its back) in the plan.
    pub fn at(&self, x: f64, y: f64) -> Vec2 {
        self.origin + self.ax * x + self.ay * y
    }

    /// The footprint: back left, back right, front right, front left.
    pub fn footprint(&self) -> [Vec2; 4] {
        [
            self.at(0.0, 0.0),
            self.at(self.width, 0.0),
            self.at(self.width, self.depth),
            self.at(0.0, self.depth),
        ]
    }

    /// The footprint of part of the item, between `x0..x1` across and `y0..y1` out from the back.
    pub fn rect(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> [Vec2; 4] {
        [self.at(x0, y0), self.at(x1, y0), self.at(x1, y1), self.at(x0, y1)]
    }
}

fn side_sign(s: Side) -> f64 {
    match s {
        Side::Positive => 1.0,
        Side::Negative => -1.0,
    }
}

/// Where an item stands in the plan. `None` when its wall is missing.
pub fn item_frame(doc: &DesignDocument, item: &Item) -> Option<ItemFrame> {
    let (width, depth, height) = (item.width() as f64, item.depth() as f64, item.height() as f64);
    match &item.mount {
        Mount::Wall {
            wall_id,
            side,
            offset,
            elevation,
        } => {
            let w = doc.walls.get(wall_id)?;
            let f = WallFrame::of(doc, w)?;
            let k = side_sign(*side);
            Some(ItemFrame {
                origin: f.at(*offset as f64, k * f.half),
                ax: f.u,
                ay: f.n * k,
                z0: *elevation as f64,
                width,
                depth,
                height,
            })
        }
        Mount::Floor { x, y, rotation } => {
            let r = (*rotation as f64).to_radians();
            let ax = Vec2::new(r.cos(), r.sin());
            let ay = Vec2::new(-r.sin(), r.cos());
            let centre = Vec2::new(*x as f64, *y as f64);
            Some(ItemFrame {
                origin: centre - ax * (width / 2.0) - ay * (depth / 2.0),
                ax,
                ay,
                z0: 0.0,
                width,
                depth,
                height,
            })
        }
    }
}

/// Where an electrical point is: its plan position, the height of its centre (for a ceiling point,
/// the lowest wall height near it is not known here, so `None`) and, on a wall, the direction it
/// faces (out of the wall face).
pub fn electrical_position(
    doc: &DesignDocument,
    e: &ElectricalPoint,
) -> Option<(Vec2, Option<f64>, Option<Vec2>)> {
    match &e.mount {
        ElectricalMount::Wall {
            wall_id,
            side,
            offset,
            height,
        } => {
            let w = doc.walls.get(wall_id)?;
            let f = WallFrame::of(doc, w)?;
            let k = side_sign(*side);
            Some((
                f.at(*offset as f64, k * f.half),
                Some(*height as f64),
                Some(f.n * k),
            ))
        }
        ElectricalMount::Ceiling { x, y } => Some((Vec2::new(*x as f64, *y as f64), None, None)),
    }
}

/// True when two convex polygons share more than a sliver of area (overlapping by more than
/// `eps` mm along every axis; touching does not count).
pub fn convex_overlap(p: &[Vec2], q: &[Vec2], eps: f64) -> bool {
    for poly in [p, q] {
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            let Some(d) = (b - a).normalized() else { continue };
            let axis = d.normal();
            let span = |pts: &[Vec2]| {
                pts.iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                        let x = v.dot(axis);
                        (lo.min(x), hi.max(x))
                    })
            };
            let (p0, p1) = span(p);
            let (q0, q1) = span(q);
            if p1.min(q1) - p0.max(q0) <= eps {
                return false;
            }
        }
    }
    true
}

/// Every place where an item runs into a wall or into another item it shares height with, as a
/// sentence. Empty means everything fits. Loose furniture may overlap other loose furniture
/// (chairs tuck under tables); it may not run into walls or cabinets.
pub fn clashes(doc: &DesignDocument) -> Vec<String> {
    const EPS: f64 = 0.5;
    let mut out = Vec::new();
    let frames: Vec<(&Item, ItemFrame)> = doc
        .items
        .values()
        .filter_map(|i| item_frame(doc, i).map(|f| (i, f)))
        .collect();
    let walls: Vec<(String, [Vec2; 4])> = wall_outlines(doc)
        .into_iter()
        .map(|o| (o.wall_id.clone(), o.band(0.0, o.frame.len)))
        .collect();
    for (k, (item, f)) in frames.iter().enumerate() {
        let fp = f.footprint();
        for (wid, band) in &walls {
            if convex_overlap(&fp, band, EPS) {
                out.push(format!("{} {} runs into wall {wid}", item.word(), item.id));
            }
        }
        for (other, g) in &frames[k + 1..] {
            let loose = |i: &Item| matches!(i.kind, pw_doc::ItemKind::Furniture(_));
            if loose(item) && loose(other) {
                continue;
            }
            let shares_height = f.z0 < g.z0 + g.height - EPS && g.z0 < f.z0 + f.height - EPS;
            if shares_height && convex_overlap(&fp, &g.footprint(), EPS) {
                out.push(format!(
                    "{} {} runs into {} {}",
                    item.word(),
                    item.id,
                    other.word(),
                    other.id
                ));
            }
        }
    }
    out
}

/// Keeps the part of a convex polygon where `d · p >= c`.
fn clip(poly: &[Vec2], d: Vec2, c: f64) -> Vec<Vec2> {
    let mut out = Vec::new();
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (fa, fb) = (d.dot(a) - c, d.dot(b) - c);
        if fa >= 0.0 {
            out.push(a);
        }
        if (fa >= 0.0) != (fb >= 0.0) {
            let t = fa / (fa - fb);
            out.push(a + (b - a) * t);
        }
    }
    out
}

/// The stretches along one face of a wall where an item `depth` deep, spanning heights `z0..z1`,
/// can stand without running into another wall, a door or window it would cover, or an item
/// (other than those in `ignore`). Offsets are measured from wall end `a`, as items store them.
pub fn free_runs(
    doc: &DesignDocument,
    wall_id: &str,
    side: Side,
    depth: f64,
    z0: f64,
    z1: f64,
    ignore: &[&str],
) -> Vec<(f64, f64)> {
    let Some(w) = doc.walls.get(wall_id) else {
        return Vec::new();
    };
    let Some(f) = WallFrame::of(doc, w) else {
        return Vec::new();
    };
    let k = side_sign(side);
    let (ay, face) = (f.n * k, f.half);
    // Within the strip from the face to `depth` in front of it, what does each obstacle cover?
    let strip = |poly: &[Vec2]| -> Option<(f64, f64)> {
        let rel: Vec<Vec2> = poly.iter().map(|p| *p - f.a).collect();
        let c1 = clip(&rel, ay, face + 0.5);
        let c2 = clip(&c1, ay * -1.0, -(face + depth - 0.5));
        if c2.len() < 3 {
            return None;
        }
        let xs = c2.iter().map(|p| p.dot(f.u));
        let (lo, hi) = xs.fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| {
            (l.min(x), h.max(x))
        });
        (hi - lo > 0.5).then_some((lo, hi))
    };
    let mut blocked: Vec<(f64, f64)> = Vec::new();
    for o in wall_outlines(doc) {
        if o.wall_id != wall_id
            && let Some(b) = strip(&o.band(0.0, o.frame.len))
        {
            blocked.push(b);
        }
    }
    for o in doc.openings.values().filter(|o| o.wall_id == wall_id) {
        let (oz0, oz1) = (o.sill_height as f64, (o.sill_height + o.height) as f64);
        if z0 < oz1 && oz0 < z1 {
            let half = o.width as f64 / 2.0;
            blocked.push((o.offset as f64 - half, o.offset as f64 + half));
        }
    }
    for i in doc.items.values().filter(|i| !ignore.contains(&i.id.as_str())) {
        let Some(g) = item_frame(doc, i) else { continue };
        if z0 < g.z0 + g.height
            && g.z0 < z1
            && let Some(b) = strip(&g.footprint())
        {
            blocked.push(b);
        }
    }
    blocked.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut free = Vec::new();
    let mut at = 0.0_f64;
    for (lo, hi) in blocked {
        if lo > at {
            free.push((at, lo.min(f.len)));
        }
        at = at.max(hi);
    }
    if at < f.len {
        free.push((at, f.len));
    }
    free.retain(|(a, b)| b - a >= 1.0);
    free
}
