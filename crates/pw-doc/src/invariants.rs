//! The document invariants from AGENTS.md §6. The engine checks them after every command and
//! refuses any change that breaks one, so a saved design is always consistent.

use std::collections::{BTreeMap, BTreeSet};

use pw_geom::{Vec2, collinear_overlap, segment_intersection};

use crate::items::limits;
use crate::{
    BUILTIN_MATERIALS, CabinetKind, DesignDocument, ElectricalMount, ItemKind, MIN_WALL_LENGTH, Mount,
    OPENING_END_CLEARANCE, OpeningKind, WALL_HEIGHT, WALL_THICKNESS, parse_color,
};

/// One broken rule, with a sentence a designer can act on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// The invariant number in AGENTS.md §6 (9 is "values in range" for this build; 10 to 13 are
    /// items, electrical points, materials and switch links, added in schema 3).
    pub rule: u8,
    pub message: String,
    /// The object to fix or remove: a wall, opening or corner id, or `meta`.
    pub subject: String,
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

fn v(rule: u8, subject: &str, message: String) -> Violation {
    Violation {
        rule,
        message,
        subject: subject.to_owned(),
    }
}

/// Every broken invariant, in a stable order. Empty means the document is consistent.
pub fn check(doc: &DesignDocument) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut pairs: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut used: BTreeSet<&str> = BTreeSet::new();

    for why in crate::production::problems(&doc.production) {
        out.push(v(14, "production", why));
    }
    if !(10..=1000).contains(&doc.meta.grid_size) {
        out.push(v(
            9,
            "meta",
            format!("grid size {} mm is outside 10 to 1000 mm", doc.meta.grid_size),
        ));
    }
    for (key, vx) in &doc.vertices {
        if *key != vx.id {
            out.push(v(
                9,
                key,
                format!("vertex stored as `{key}` calls itself `{}`", vx.id),
            ));
        }
    }

    for (key, w) in &doc.walls {
        if *key != w.id {
            out.push(v(
                9,
                key,
                format!("wall stored as `{key}` calls itself `{}`", w.id),
            ));
        }
        // 1. both ends exist and differ
        let (Some(a), Some(b)) = (doc.vertex_point(&w.a), doc.vertex_point(&w.b)) else {
            out.push(v(
                1,
                &w.id,
                format!("wall {} joins a corner that does not exist", w.id),
            ));
            continue;
        };
        if w.a == w.b {
            out.push(v(
                1,
                &w.id,
                format!("wall {} starts and ends at the same corner", w.id),
            ));
            continue;
        }
        used.insert(&w.a);
        used.insert(&w.b);
        // 2. long enough
        let len = a.distance(b);
        if len < MIN_WALL_LENGTH as f64 {
            out.push(v(
                2,
                &w.id,
                format!(
                    "wall {} is {len:.0} mm long; the shortest allowed is {MIN_WALL_LENGTH} mm",
                    w.id
                ),
            ));
        }
        // 3. no duplicate pair
        let pair = if w.a < w.b {
            (w.a.clone(), w.b.clone())
        } else {
            (w.b.clone(), w.a.clone())
        };
        if let Some(other) = pairs.insert(pair, w.id.clone()) {
            out.push(v(
                3,
                &w.id,
                format!("walls {other} and {} join the same two corners", w.id),
            ));
        }
        if !WALL_THICKNESS.contains(&w.thickness) {
            out.push(v(
                9,
                &w.id,
                format!(
                    "wall {} is {} mm thick; allowed is {} to {} mm",
                    w.id,
                    w.thickness,
                    WALL_THICKNESS.start(),
                    WALL_THICKNESS.end()
                ),
            ));
        }
        if !WALL_HEIGHT.contains(&w.height) {
            out.push(v(
                9,
                &w.id,
                format!(
                    "wall {} is {} mm high; allowed is {} to {} mm",
                    w.id,
                    w.height,
                    WALL_HEIGHT.start(),
                    WALL_HEIGHT.end()
                ),
            ));
        }
    }

    // 4. no orphaned vertices
    for id in doc.vertices.keys() {
        if !used.contains(id.as_str()) {
            out.push(v(4, id, format!("corner {id} is not part of any wall")));
        }
    }

    // 5–7. openings
    let mut by_wall: BTreeMap<&str, Vec<(i64, i64, &str)>> = BTreeMap::new();
    for (key, o) in &doc.openings {
        if *key != o.id {
            out.push(v(
                9,
                key,
                format!("opening stored as `{key}` calls itself `{}`", o.id),
            ));
        }
        let Some(w) = doc.walls.get(&o.wall_id) else {
            out.push(v(
                5,
                &o.id,
                format!("opening {} is on wall {}, which does not exist", o.id, o.wall_id),
            ));
            continue;
        };
        let len = doc.wall_length(w);
        if o.width <= 0 || o.height <= 0 || o.sill_height < 0 {
            out.push(v(
                9,
                &o.id,
                format!("opening {} has a size that is zero or negative", o.id),
            ));
        }
        let (lo, hi) = (o.offset * 2 - o.width, o.offset * 2 + o.width); // doubled, to stay integer
        if (lo as f64) < (2 * OPENING_END_CLEARANCE) as f64
            || hi as f64 > 2.0 * len - (2 * OPENING_END_CLEARANCE) as f64
        {
            out.push(v(5, &o.id, format!(
                "opening {} ({} mm wide) does not fit on wall {} ({len:.0} mm) with {OPENING_END_CLEARANCE} mm clear at each end",
                o.id, o.width, w.id
            )));
        }
        if o.sill_height + o.height > w.height {
            out.push(v(
                7,
                &o.id,
                format!(
                    "opening {} reaches {} mm, above wall {} ({} mm high)",
                    o.id,
                    o.sill_height + o.height,
                    w.id,
                    w.height
                ),
            ));
        }
        if o.kind == OpeningKind::Door && o.sill_height != 0 {
            out.push(v(
                7,
                &o.id,
                format!("door {} has a sill; doors start at the floor", o.id),
            ));
        }
        by_wall
            .entry(o.wall_id.as_str())
            .or_default()
            .push((lo, hi, o.id.as_str()));
    }
    for list in by_wall.values_mut() {
        list.sort_unstable();
        for pair in list.windows(2) {
            if pair[1].0 < pair[0].1 {
                out.push(v(
                    6,
                    pair[1].2,
                    format!("openings {} and {} overlap", pair[0].2, pair[1].2),
                ));
            }
        }
    }

    check_materials(doc, &mut out);
    check_items(doc, &mut out);
    check_electrical(doc, &mut out);

    // 8. walls never cross or overlap mid-span
    let segs: Vec<(&str, &str, &str, Vec2, Vec2)> = doc
        .walls
        .values()
        .filter_map(|w| {
            let (a, b) = doc.wall_ends(w)?;
            Some((
                w.id.as_str(),
                w.a.as_str(),
                w.b.as_str(),
                a.to_vec2(),
                b.to_vec2(),
            ))
        })
        .collect();
    for (i, s) in segs.iter().enumerate() {
        for t in &segs[i + 1..] {
            let shared = s.1 == t.1 || s.1 == t.2 || s.2 == t.1 || s.2 == t.2;
            if collinear_overlap(s.3, s.4, t.3, t.4) {
                out.push(v(8, t.0, format!("walls {} and {} overlap", s.0, t.0)));
            } else if !shared && segment_intersection(s.3, s.4, t.3, t.4).is_some() {
                out.push(v(
                    8,
                    t.0,
                    format!("walls {} and {} cross without a shared corner", s.0, t.0),
                ));
            }
        }
    }
    out
}

fn in_range<T: PartialOrd + Copy + std::fmt::Display>(
    out: &mut Vec<Violation>,
    rule: u8,
    id: &str,
    what: &str,
    value: T,
    range: &std::ops::RangeInclusive<T>,
) {
    if !range.contains(&value) {
        out.push(v(
            rule,
            id,
            format!(
                "{id}: {what} {value} is outside {} to {}",
                range.start(),
                range.end()
            ),
        ));
    }
}

fn check_materials(doc: &DesignDocument, out: &mut Vec<Violation>) {
    for (key, m) in &doc.materials {
        if *key != m.id {
            out.push(v(
                12,
                key,
                format!("material stored as `{key}` calls itself `{}`", m.id),
            ));
        }
        if BUILTIN_MATERIALS.iter().any(|(id, ..)| *id == key.as_str()) {
            out.push(v(
                12,
                key,
                format!("material {key} has the id of a built-in material"),
            ));
        }
        if parse_color(&m.color).is_none() {
            out.push(v(
                12,
                key,
                format!("material {key}: colour `{}` is not #RRGGBB", m.color),
            ));
        }
        if let Some(t) = &m.texture
            && let Some(why) = crate::texture::problem(t)
        {
            out.push(v(12, key, format!("material {key}'s texture: {why}")));
        }
        let n = m.name.trim().chars().count();
        if n == 0 || n > 60 {
            out.push(v(
                12,
                key,
                format!("material {key} needs a name of 1 to 60 characters"),
            ));
        }
    }
    for l in doc.room_labels.values() {
        if let Some(f) = &l.floor
            && doc.material_color(f).is_none()
        {
            out.push(v(
                12,
                &l.id,
                format!(
                    "the floor of room label {} is material {f}, which does not exist",
                    l.id
                ),
            ));
        }
    }
}

/// Items: sizes in range, materials that exist, and a place on a wall that fits it and does not
/// cover a door or window. Clashes between items and walls are checked in the engine, which knows
/// the wall outlines.
fn check_items(doc: &DesignDocument, out: &mut Vec<Violation>) {
    for (key, it) in &doc.items {
        let id = key.as_str();
        if *key != it.id {
            out.push(v(
                10,
                id,
                format!("item stored as `{key}` calls itself `{}`", it.id),
            ));
        }
        match &it.kind {
            ItemKind::Cabinet(c) => {
                let wr = if c.kind == CabinetKind::Filler {
                    limits::FILLER_WIDTH
                } else {
                    limits::CABINET_WIDTH
                };
                in_range(out, 10, id, "width", c.width, &wr);
                in_range(out, 10, id, "height", c.height, &limits::CABINET_HEIGHT);
                in_range(out, 10, id, "depth", c.depth, &limits::CABINET_DEPTH);
                in_range(out, 10, id, "plinth", c.plinth, &limits::PLINTH);
                in_range(out, 10, id, "board thickness", c.board, &limits::BOARD);
                in_range(out, 10, id, "back thickness", c.back, &limits::BACK);
                in_range(out, 10, id, "doors", c.doors, &limits::COUNT);
                in_range(out, 10, id, "drawers", c.drawers, &limits::COUNT);
                in_range(out, 10, id, "shelves", c.shelves, &limits::COUNT);
                if c.doors.saturating_add(c.drawers) > 8 {
                    out.push(v(10, id, format!("{id}: at most 8 doors and drawers together")));
                }
                if c.kind != CabinetKind::Filler
                    && (c.width < 2 * c.board + 50 || c.depth < c.back + 50 || c.height < 2 * c.board + 50)
                {
                    out.push(v(10, id, format!("{id} is too small for its boards")));
                }
                if c.kind == CabinetKind::Corner {
                    if c.blind < 0 || c.width - c.blind < 250 {
                        out.push(v(
                            10,
                            id,
                            format!(
                                "{id}: the blind part ({} mm) leaves less than 250 mm for the door",
                                c.blind
                            ),
                        ));
                    }
                } else if c.blind != 0 {
                    out.push(v(10, id, format!("{id}: only corner units have a blind part")));
                }
                if c.kind == CabinetKind::Wall && c.plinth != 0 {
                    out.push(v(
                        10,
                        id,
                        format!("{id}: wall units hang on the wall and have no plinth"),
                    ));
                }
            }
            ItemKind::Worktop(w) => {
                in_range(out, 10, id, "length", w.length, &limits::WORKTOP_LENGTH);
                in_range(out, 10, id, "depth", w.depth, &limits::WORKTOP_DEPTH);
                in_range(out, 10, id, "thickness", w.thickness, &limits::WORKTOP_THICKNESS);
                if w.cutouts.len() > limits::CUTOUTS {
                    out.push(v(10, id, format!("{id}: at most {} cut-outs", limits::CUTOUTS)));
                }
                let e = limits::CUTOUT_EDGE;
                for (k, c) in w.cutouts.iter().enumerate() {
                    let n = k + 1;
                    if !limits::CUTOUT_SIZE.contains(&c.width) || !limits::CUTOUT_SIZE.contains(&c.depth) {
                        out.push(v(
                            10,
                            id,
                            format!(
                                "{id}: cut-out {n} is {}–{} mm on each side",
                                limits::CUTOUT_SIZE.start(),
                                limits::CUTOUT_SIZE.end()
                            ),
                        ));
                    } else if c.x < e
                        || c.y < e
                        || c.x + c.width > w.length - e
                        || c.y + c.depth > w.depth - e
                    {
                        out.push(v(
                            10,
                            id,
                            format!("{id}: cut-out {n} needs {e} mm of worktop on every side"),
                        ));
                    }
                    for (j, o) in w.cutouts.iter().enumerate().skip(k + 1) {
                        let apart = c.x + c.width + e <= o.x
                            || o.x + o.width + e <= c.x
                            || c.y + c.depth + e <= o.y
                            || o.y + o.depth + e <= c.y;
                        if !apart {
                            out.push(v(
                                10,
                                id,
                                format!("{id}: cut-outs {n} and {} are less than {e} mm apart", j + 1),
                            ));
                        }
                    }
                }
            }
            ItemKind::Furniture(f) => {
                for (what, val) in [("width", f.width), ("depth", f.depth), ("height", f.height)] {
                    in_range(out, 10, id, what, val, &limits::FURNITURE_SIZE);
                }
                if f.label.chars().count() > 60 {
                    out.push(v(10, id, format!("{id}: labels are at most 60 characters")));
                }
            }
        }
        for m in it.materials() {
            if doc.material_color(m).is_none() {
                out.push(v(
                    10,
                    id,
                    format!("{id} is made of material {m}, which does not exist"),
                ));
            }
        }
        match &it.mount {
            Mount::Floor { rotation, .. } => {
                if !(0..360).contains(rotation) {
                    out.push(v(
                        10,
                        id,
                        format!("{id}: rotation {rotation}° is outside 0 to 359"),
                    ));
                }
            }
            Mount::Wall {
                wall_id,
                offset,
                elevation,
                ..
            } => {
                let Some(w) = doc.walls.get(wall_id) else {
                    out.push(v(
                        10,
                        id,
                        format!("{id} is on wall {wall_id}, which does not exist"),
                    ));
                    continue;
                };
                in_range(
                    out,
                    10,
                    id,
                    "height above the floor",
                    *elevation,
                    &limits::ELEVATION,
                );
                let len = doc.wall_length(w);
                let (s0, s1) = (*offset, *offset + it.width());
                if s0 < 0 || s1 as f64 > len + 0.5 {
                    out.push(v(
                        10,
                        id,
                        format!(
                            "{} {id} ({} mm) runs past the end of wall {wall_id} ({len:.0} mm)",
                            it.word(),
                            it.width()
                        ),
                    ));
                }
                let (z0, z1) = (*elevation, *elevation + it.height());
                if z1 > w.height {
                    out.push(v(
                        10,
                        id,
                        format!(
                            "{} {id} reaches {z1} mm, above wall {wall_id} ({} mm)",
                            it.word(),
                            w.height
                        ),
                    ));
                }
                for o in doc.openings.values().filter(|o| o.wall_id == *wall_id) {
                    // Doubled, so the opening's half width stays a whole number.
                    let (o0, o1) = (o.offset * 2 - o.width, o.offset * 2 + o.width);
                    let (oz0, oz1) = (o.sill_height, o.sill_height + o.height);
                    if 2 * s0 < o1 && o0 < 2 * s1 && z0 < oz1 && oz0 < z1 {
                        let word = if o.kind == OpeningKind::Door {
                            "door"
                        } else {
                            "window"
                        };
                        out.push(v(
                            10,
                            id,
                            format!("{} {id} covers {word} {} on wall {wall_id}", it.word(), o.id),
                        ));
                    }
                }
            }
        }
    }
}

fn check_electrical(doc: &DesignDocument, out: &mut Vec<Violation>) {
    for (key, e) in &doc.electrical {
        let id = key.as_str();
        if *key != e.id {
            out.push(v(
                11,
                id,
                format!("point stored as `{key}` calls itself `{}`", e.id),
            ));
        }
        if e.kind.on_ceiling() != matches!(e.mount, ElectricalMount::Ceiling { .. }) {
            let place = if e.kind.on_ceiling() {
                "the ceiling"
            } else {
                "a wall"
            };
            out.push(v(11, id, format!("{id}: a {} goes on {place}", e.kind.word())));
        }
        if e.circuit.chars().count() > 30 {
            out.push(v(
                11,
                id,
                format!("{id}: circuit names are at most 30 characters"),
            ));
        }
        if let ElectricalMount::Wall {
            wall_id,
            offset,
            height,
            ..
        } = &e.mount
        {
            let Some(w) = doc.walls.get(wall_id) else {
                out.push(v(
                    11,
                    id,
                    format!("{id} is on wall {wall_id}, which does not exist"),
                ));
                continue;
            };
            let len = doc.wall_length(w);
            if *offset < 0 || *offset as f64 > len + 0.5 || *height < 0 || *height > w.height {
                out.push(v(
                    11,
                    id,
                    format!("{} {id} is not on wall {wall_id}", e.kind.word()),
                ));
            }
        }
        if !e.controls.is_empty() && e.kind != crate::ElectricalKind::Switch {
            out.push(v(13, id, format!("{id}: only switches control lights")));
        }
        for c in &e.controls {
            let ok = doc.electrical.get(c).is_some_and(|l| l.kind.on_ceiling());
            if !ok {
                out.push(v(
                    13,
                    id,
                    format!("switch {id} controls {c}, which is not a light"),
                ));
            }
        }
    }
}

/// Makes a damaged document consistent: sizes out of range are clamped, and anything else that
/// breaks a rule is removed. Returns one sentence per fix, for the warning shown on open.
pub fn repair(doc: &mut DesignDocument) -> Vec<String> {
    let mut notes = Vec::new();
    for _ in 0..10_000 {
        let Some(first) = check(doc).into_iter().next() else {
            break;
        };
        notes.push(format!("{} (fixed)", first.message));
        let id = first.subject.as_str();
        if id == "meta" {
            doc.meta.grid_size = doc.meta.grid_size.clamp(10, 1000);
        } else if first.rule == 14 {
            // Production settings a file cannot use: back to the standard ones, prices kept
            // only where they make sense.
            let prices = doc.production.prices.clone();
            doc.production = crate::production::Production::default();
            doc.production.prices = prices;
            if !crate::production::problems(&doc.production).is_empty() {
                doc.production.prices = Default::default();
            }
        } else if first.rule == 10 && first.message.contains("cut-out") {
            // A cut-out that does not fit: drop the cut-outs, keep the worktop.
            if let Some(crate::ItemKind::Worktop(w)) = doc.items.get_mut(id).map(|i| &mut i.kind) {
                w.cutouts.clear();
            }
        } else if first.rule == 9
            && doc.walls.contains_key(id)
            && doc.walls.get(id).is_some_and(|w| w.id == id)
        {
            if let Some(w) = doc.walls.get_mut(id) {
                w.thickness = w.thickness.clamp(*WALL_THICKNESS.start(), *WALL_THICKNESS.end());
                w.height = w.height.clamp(*WALL_HEIGHT.start(), *WALL_HEIGHT.end());
            }
        } else if doc.walls.contains_key(id) {
            doc.walls.remove(id);
            doc.openings.retain(|_, o| o.wall_id != id);
            doc.items.retain(|_, i| i.on_wall().is_none_or(|(w, ..)| w != id));
            doc.electrical
                .retain(|_, e| e.on_wall().is_none_or(|(w, ..)| w != id));
        } else if doc.openings.contains_key(id) {
            doc.openings.remove(id);
        } else if first.rule == 13 {
            // A switch pointing at something that is not a light: drop just those links.
            let lights: BTreeSet<String> = doc
                .electrical
                .values()
                .filter(|e| e.kind.on_ceiling())
                .map(|e| e.id.clone())
                .collect();
            if let Some(e) = doc.electrical.get_mut(id) {
                if e.kind == crate::ElectricalKind::Switch {
                    e.controls.retain(|c| lights.contains(c));
                } else {
                    e.controls.clear();
                }
            }
        } else if doc.items.contains_key(id) {
            doc.items.remove(id);
        } else if doc.electrical.contains_key(id) {
            doc.electrical.remove(id);
        } else if doc.materials.contains_key(id) {
            doc.materials.remove(id);
        } else if let Some(l) = doc.room_labels.get_mut(id) {
            l.floor = None;
        } else {
            doc.vertices.remove(id);
        }
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{End, Opening, Side, Vertex, Wall};

    type Seg<'a> = (&'a str, (i64, i64), (i64, i64));

    fn doc_with(walls: &[Seg<'_>]) -> DesignDocument {
        let mut d = DesignDocument::new();
        for (id, a, b) in walls {
            for (vid, p) in [(format!("{id}a"), a), (format!("{id}b"), b)] {
                d.vertices.insert(
                    vid.clone(),
                    Vertex {
                        id: vid,
                        x: p.0,
                        y: p.1,
                    },
                );
            }
            d.walls.insert(
                (*id).into(),
                Wall {
                    id: (*id).into(),
                    a: format!("{id}a"),
                    b: format!("{id}b"),
                    thickness: 100,
                    height: 2700,
                },
            );
        }
        d
    }

    #[test]
    fn repair_leaves_a_consistent_design() {
        let mut d = doc_with(&[
            ("w1", (0, 0), (2000, 0)),
            ("w2", (1000, -1000), (1000, 1000)),
            ("w3", (0, 0), (50, 0)),
        ]);
        d.walls.get_mut("w1").unwrap().thickness = 5000;
        let notes = repair(&mut d);
        assert!(!notes.is_empty());
        assert!(check(&d).is_empty(), "{:?}", check(&d));
    }

    #[test]
    fn an_empty_design_is_consistent() {
        assert!(check(&DesignDocument::new()).is_empty());
    }

    #[test]
    fn crossing_walls_without_a_corner_are_caught() {
        let d = doc_with(&[("w1", (0, 0), (2000, 0)), ("w2", (1000, -1000), (1000, 1000))]);
        assert_eq!(check(&d).iter().map(|x| x.rule).collect::<Vec<_>>(), vec![8]);
    }

    #[test]
    fn a_door_too_wide_for_its_wall_is_caught() {
        let mut d = doc_with(&[("w1", (0, 0), (900, 0))]);
        d.openings.insert(
            "o1".into(),
            Opening {
                id: "o1".into(),
                wall_id: "w1".into(),
                kind: OpeningKind::Door,
                offset: 450,
                width: 900,
                height: 2100,
                sill_height: 0,
                hinge: End::A,
                swing: Side::Positive,
            },
        );
        assert!(check(&d).iter().any(|x| x.rule == 5));
    }
}
