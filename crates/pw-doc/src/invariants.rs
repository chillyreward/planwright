//! The document invariants from AGENTS.md §6. The engine checks them after every command and
//! refuses any change that breaks one, so a saved design is always consistent.

use std::collections::{BTreeMap, BTreeSet};

use pw_geom::{Vec2, collinear_overlap, segment_intersection};

use crate::{
    DesignDocument, MIN_WALL_LENGTH, OPENING_END_CLEARANCE, OpeningKind, WALL_HEIGHT, WALL_THICKNESS,
};

/// One broken rule, with a sentence a designer can act on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// The invariant number in AGENTS.md §6 (9 is "values in range" for this build).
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
        } else if doc.openings.contains_key(id) {
            doc.openings.remove(id);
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
