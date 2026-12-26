//! Layer 2: the wall graph.
//!
//! Walls are edges between shared corners (vertices). These functions keep the graph tidy as walls
//! are added and moved: a new wall that crosses another splits both at a shared corner, a wall drawn
//! from the middle of another splits it into a T, corners dragged onto each other merge, and
//! deleting a wall rejoins the two straight halves it leaves behind. Rooms are found from the graph,
//! never stored. Every function either succeeds or returns a sentence saying why not; the engine
//! checks the document invariants afterwards and undoes anything that broke one.

use std::collections::{BTreeMap, BTreeSet};

use pw_doc::{DesignDocument, Vertex, Wall, next_id};
use pw_geom::{
    Mm, PointMm, Vec2, collinear_overlap, cross, project_on_segment, round_mm, segment_intersection,
};

pub mod outline;
pub mod placement;
mod rooms;
pub use rooms::{Room, detect_rooms, room_at};

/// Within this distance (mm) a point counts as lying on a wall or a corner.
pub const ON_TOLERANCE: f64 = 0.75;

pub type TopoResult<T> = Result<T, String>;

/// The corner exactly at `p`, if any.
pub fn vertex_at(doc: &DesignDocument, p: PointMm) -> Option<String> {
    doc.vertices
        .values()
        .find(|v| v.x == p.x && v.y == p.y)
        .map(|v| v.id.clone())
}

/// The wall whose middle `p` lies on (not its ends), with the distance from its `a` end.
pub fn wall_through(doc: &DesignDocument, p: PointMm, except: &[&str]) -> Option<(String, f64)> {
    let pv = p.to_vec2();
    doc.walls
        .values()
        .filter(|w| !except.contains(&w.id.as_str()))
        .find_map(|w| {
            let (a, b) = doc.wall_ends(w)?;
            if a == p || b == p {
                return None;
            }
            let pr = project_on_segment(pv, a.to_vec2(), b.to_vec2());
            (pr.distance <= ON_TOLERANCE && pr.t > 0.0 && pr.t < 1.0).then(|| (w.id.clone(), a.distance(p)))
        })
}

/// Walls that end at a corner.
pub fn walls_at(doc: &DesignDocument, vertex: &str) -> Vec<String> {
    doc.walls
        .values()
        .filter(|w| w.a == vertex || w.b == vertex)
        .map(|w| w.id.clone())
        .collect()
}

fn new_vertex(doc: &mut DesignDocument, p: PointMm) -> String {
    let id = next_id(doc, "v");
    doc.vertices.insert(
        id.clone(),
        Vertex {
            id: id.clone(),
            x: p.x,
            y: p.y,
        },
    );
    id
}

/// Splits a wall at `p` (which must lie on it) and returns the new corner and the new wall, which
/// runs from the corner to the old `b` end. Doors and windows stay where they are; one that `p`
/// would cut through refuses the split.
pub fn split_wall(doc: &mut DesignDocument, wall_id: &str, p: PointMm) -> TopoResult<(String, String)> {
    let wall = doc
        .walls
        .get(wall_id)
        .cloned()
        .ok_or_else(|| format!("there is no wall {wall_id}"))?;
    let (a, b) = doc
        .wall_ends(&wall)
        .ok_or_else(|| format!("wall {wall_id} has a missing corner"))?;
    let pr = project_on_segment(p.to_vec2(), a.to_vec2(), b.to_vec2());
    if pr.distance > ON_TOLERANCE * 2.0 || pr.t <= 0.0 || pr.t >= 1.0 {
        return Err(format!("that point is not on wall {wall_id}"));
    }
    let d = round_mm(a.distance(p));
    for o in doc.openings.values().filter(|o| o.wall_id == wall_id) {
        if o.offset * 2 - o.width < d * 2 && o.offset * 2 + o.width > d * 2 {
            return Err(format!(
                "a corner there would cut through {} {}",
                kind_word(o.kind),
                o.id
            ));
        }
    }
    for i in doc.items.values() {
        if let Some((w, _, off)) = i.on_wall()
            && w == wall_id
            && off < d
            && d < off + i.width()
        {
            return Err(format!("a corner there would cut through {} {}", i.word(), i.id));
        }
    }
    let vid = vertex_at(doc, p).unwrap_or_else(|| new_vertex(doc, p));
    let new_id = next_id(doc, "w");
    doc.walls.insert(
        new_id.clone(),
        Wall {
            id: new_id.clone(),
            a: vid.clone(),
            b: wall.b.clone(),
            ..wall.clone()
        },
    );
    if let Some(w) = doc.walls.get_mut(wall_id) {
        w.b = vid.clone();
    }
    for o in doc.openings.values_mut().filter(|o| o.wall_id == wall_id) {
        if o.offset * 2 - o.width >= d * 2 {
            o.wall_id = new_id.clone();
            o.offset -= d;
        }
    }
    for i in doc.items.values_mut() {
        if let pw_doc::Mount::Wall {
            wall_id: w, offset, ..
        } = &mut i.mount
            && w == wall_id
            && *offset >= d
        {
            *w = new_id.clone();
            *offset -= d;
        }
    }
    for e in doc.electrical.values_mut() {
        if let pw_doc::ElectricalMount::Wall {
            wall_id: w, offset, ..
        } = &mut e.mount
            && w == wall_id
            && *offset > d
        {
            *w = new_id.clone();
            *offset -= d;
        }
    }
    Ok((vid, new_id))
}

fn kind_word(k: pw_doc::OpeningKind) -> &'static str {
    match k {
        pw_doc::OpeningKind::Door => "door",
        pw_doc::OpeningKind::Window => "window",
    }
}

/// The corner at `p`: an existing one, one made by splitting a wall `p` lies on, or a new one.
pub fn ensure_vertex(doc: &mut DesignDocument, p: PointMm) -> TopoResult<String> {
    if let Some(v) = vertex_at(doc, p) {
        return Ok(v);
    }
    if let Some((w, _)) = wall_through(doc, p, &[]) {
        return split_wall(doc, &w, p).map(|(v, _)| v);
    }
    Ok(new_vertex(doc, p))
}

/// Adds a straight wall from `from` to `to`. Where it crosses or touches other walls, both are
/// split at a shared corner, so the result may be several walls; their ids are returned in order
/// from `from` to `to`. Pieces that already exist are reused, not doubled.
pub fn add_wall(
    doc: &mut DesignDocument,
    from: PointMm,
    to: PointMm,
    thickness: Mm,
    height: Mm,
) -> TopoResult<Vec<String>> {
    if from == to {
        return Err("a wall needs two different points".into());
    }
    let (fa, fb) = (from.to_vec2(), to.to_vec2());
    let len = from.distance(to);
    if len < pw_doc::MIN_WALL_LENGTH as f64 {
        return Err(format!(
            "that wall would be {len:.0} mm long; the shortest allowed is {} mm",
            pw_doc::MIN_WALL_LENGTH
        ));
    }
    // Drawing exactly over an existing wall reuses it.
    if let (Some(va), Some(vb)) = (vertex_at(doc, from), vertex_at(doc, to))
        && let Some(w) = doc
            .walls
            .values()
            .find(|w| (w.a == va && w.b == vb) || (w.a == vb && w.b == va))
    {
        return Ok(vec![w.id.clone()]);
    }
    // Refuse running along an existing wall: that would be two walls in one place.
    for w in doc.walls.values() {
        if let Some((a, b)) = doc.wall_ends(w)
            && collinear_overlap(fa, fb, a.to_vec2(), b.to_vec2())
        {
            return Err(format!("that runs along wall {}; walls cannot overlap", w.id));
        }
    }
    // Points where the new wall meets the existing graph, by distance along it.
    let mut stops: Vec<(f64, PointMm)> = vec![(0.0, from), (1.0, to)];
    let snapshot: Vec<(String, Vec2, Vec2)> = doc
        .walls
        .values()
        .filter_map(|w| {
            doc.wall_ends(w)
                .map(|(a, b)| (w.id.clone(), a.to_vec2(), b.to_vec2()))
        })
        .collect();
    for (_, a, b) in &snapshot {
        if let Some((t, _)) = segment_intersection(fa, fb, *a, *b) {
            let p = (fa + (fb - fa) * t).round_mm();
            stops.push((t, p));
        }
    }
    for v in doc.vertices.values() {
        let pv = Vec2::new(v.x as f64, v.y as f64);
        let pr = project_on_segment(pv, fa, fb);
        if pr.distance <= ON_TOLERANCE && pr.t > 0.0 && pr.t < 1.0 {
            stops.push((pr.t, PointMm::new(v.x, v.y)));
        }
    }
    stops.sort_by(|x, y| x.0.total_cmp(&y.0));
    stops.dedup_by(|x, y| x.1 == y.1);

    let mut ids = Vec::new();
    let mut prev: Option<String> = None;
    for (_, p) in &stops {
        let v = ensure_vertex(doc, *p)?;
        if let Some(pv) = prev.take()
            && pv != v
        {
            ids.push(join(doc, &pv, &v, thickness, height)?);
        }
        prev = Some(v);
    }
    Ok(ids)
}

/// The wall between two corners: the existing one, or a new one.
fn join(doc: &mut DesignDocument, a: &str, b: &str, thickness: Mm, height: Mm) -> TopoResult<String> {
    if let Some(w) = doc
        .walls
        .values()
        .find(|w| (w.a == a && w.b == b) || (w.a == b && w.b == a))
    {
        return Ok(w.id.clone());
    }
    let id = next_id(doc, "w");
    doc.walls.insert(
        id.clone(),
        Wall {
            id: id.clone(),
            a: a.into(),
            b: b.into(),
            thickness,
            height,
        },
    );
    Ok(id)
}

/// Moves a corner. Dropped on another corner it merges with it; dropped on the middle of a wall it
/// joins that wall in a T.
pub fn move_vertex(doc: &mut DesignDocument, id: &str, to: PointMm) -> TopoResult<String> {
    if !doc.vertices.contains_key(id) {
        return Err(format!("there is no corner {id}"));
    }
    if let Some(other) = vertex_at(doc, to).filter(|o| o != id) {
        merge_vertices(doc, &other, id)?;
        return Ok(other);
    }
    let own = walls_at(doc, id);
    let own_refs: Vec<&str> = own.iter().map(String::as_str).collect();
    let through = wall_through(doc, to, &own_refs);
    if let Some(v) = doc.vertices.get_mut(id) {
        v.x = to.x;
        v.y = to.y;
    }
    if let Some((w, _)) = through {
        let (nv, _) = split_wall(doc, &w, to)?;
        if nv != id {
            merge_vertices(doc, &nv, id)?;
            return Ok(nv);
        }
    }
    Ok(id.to_owned())
}

/// Moves every wall end at `drop` to `keep` and removes `drop`. Walls that shrink to nothing or
/// end up doubled are removed, unless they hold a door or window.
pub fn merge_vertices(doc: &mut DesignDocument, keep: &str, drop: &str) -> TopoResult<()> {
    for w in doc.walls.values_mut() {
        if w.a == drop {
            w.a = keep.into();
        }
        if w.b == drop {
            w.b = keep.into();
        }
    }
    doc.vertices.remove(drop);
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut remove = Vec::new();
    for w in doc.walls.values() {
        let pair = if w.a < w.b {
            (w.a.clone(), w.b.clone())
        } else {
            (w.b.clone(), w.a.clone())
        };
        if w.a == w.b || !seen.insert(pair) {
            remove.push(w.id.clone());
        }
    }
    for id in remove {
        if let Some(o) = doc.openings.values().find(|o| o.wall_id == id) {
            return Err(format!(
                "that would remove wall {id}, which holds {} {}",
                kind_word(o.kind),
                o.id
            ));
        }
        if let Some(i) = doc
            .items
            .values()
            .find(|i| i.on_wall().is_some_and(|(w, ..)| w == id))
        {
            return Err(format!(
                "that would remove wall {id}, which holds {} {}",
                i.word(),
                i.id
            ));
        }
        if let Some(e) = doc
            .electrical
            .values()
            .find(|e| e.on_wall().is_some_and(|(w, ..)| w == id))
        {
            return Err(format!(
                "that would remove wall {id}, which holds {} {}",
                e.kind.word(),
                e.id
            ));
        }
        doc.walls.remove(&id);
    }
    Ok(())
}

/// Moves a wall by `(dx, dy)`, carrying its two corners and stretching the walls joined to them.
pub fn move_wall(doc: &mut DesignDocument, id: &str, dx: Mm, dy: Mm) -> TopoResult<()> {
    let w = doc
        .walls
        .get(id)
        .cloned()
        .ok_or_else(|| format!("there is no wall {id}"))?;
    for vid in [&w.a, &w.b] {
        if let Some(v) = doc.vertices.get_mut(vid) {
            v.x += dx;
            v.y += dy;
        }
    }
    Ok(())
}

/// Deletes a wall with its doors and windows, removes corners left on their own, and rejoins two
/// straight halves that only met at a corner of the deleted wall.
pub fn delete_wall(doc: &mut DesignDocument, id: &str) -> TopoResult<()> {
    let w = doc
        .walls
        .remove(id)
        .ok_or_else(|| format!("there is no wall {id}"))?;
    doc.openings.retain(|_, o| o.wall_id != id);
    doc.items
        .retain(|_, i| i.on_wall().is_none_or(|(wid, ..)| wid != id));
    doc.electrical
        .retain(|_, e| e.on_wall().is_none_or(|(wid, ..)| wid != id));
    for vid in [&w.a, &w.b] {
        match walls_at(doc, vid).len() {
            0 => {
                doc.vertices.remove(vid);
            }
            2 => heal(doc, vid),
            _ => {}
        }
    }
    Ok(())
}

/// Merges the two walls at `vertex` into one when they run straight on with the same thickness and
/// height. Their doors and windows move onto the merged wall.
pub fn heal(doc: &mut DesignDocument, vertex: &str) {
    let ws = walls_at(doc, vertex);
    let [w1, w2] = ws.as_slice() else { return };
    let (Some(a1), Some(a2)) = (doc.walls.get(w1).cloned(), doc.walls.get(w2).cloned()) else {
        return;
    };
    if a1.thickness != a2.thickness || a1.height != a2.height {
        return;
    }
    let far = |w: &Wall| if w.a == vertex { w.b.clone() } else { w.a.clone() };
    let (p, q) = (far(&a1), far(&a2));
    let (Some(pp), Some(vp), Some(qp)) = (
        doc.vertex_point(&p),
        doc.vertex_point(vertex),
        doc.vertex_point(&q),
    ) else {
        return;
    };
    let (d1, d2) = (vp.to_vec2() - pp.to_vec2(), qp.to_vec2() - vp.to_vec2());
    if cross(d1, d2).abs() > 1e-6 * d1.length() * d2.length() || d1.dot(d2) <= 0.0 {
        return;
    }
    let len1 = round_mm(pp.distance(vp));
    let len2 = round_mm(vp.distance(qp));
    // The merged wall runs p → q. A half that ran the other way is mirrored: what was measured
    // from its far end is now measured from p, and its two sides swap.
    let flip1 = a1.a != p;
    let flip2 = a2.a != *vertex;
    let map = |wall: &str, start: Mm, width: Mm| -> Option<(Mm, bool)> {
        if wall == *w1 {
            Some(if flip1 {
                (len1 - start - width, true)
            } else {
                (start, false)
            })
        } else if wall == *w2 {
            Some(if flip2 {
                (len1 + len2 - start - width, true)
            } else {
                (len1 + start, false)
            })
        } else {
            None
        }
    };
    let swap = |s: pw_doc::Side| match s {
        pw_doc::Side::Positive => pw_doc::Side::Negative,
        pw_doc::Side::Negative => pw_doc::Side::Positive,
    };
    for o in doc.openings.values_mut() {
        // Openings are measured to their centre: a zero-width "start" mirrors the centre.
        if let Some((off, flipped)) = map(&o.wall_id, o.offset, 0) {
            o.offset = off;
            o.wall_id = w1.clone();
            if flipped {
                o.swing = swap(o.swing);
                o.hinge = match o.hinge {
                    pw_doc::End::A => pw_doc::End::B,
                    pw_doc::End::B => pw_doc::End::A,
                };
            }
        }
    }
    for i in doc.items.values_mut() {
        let width = i.width();
        let mut mirrored = false;
        if let pw_doc::Mount::Wall {
            wall_id,
            side,
            offset,
            ..
        } = &mut i.mount
            && let Some((off, flipped)) = map(wall_id, *offset, width)
        {
            *offset = off;
            *wall_id = w1.clone();
            if flipped {
                *side = swap(*side);
                mirrored = true;
            }
        }
        // Mirrored along the wall, a corner unit's blind part is now at its other end.
        if mirrored && let pw_doc::ItemKind::Cabinet(c) = &mut i.kind {
            c.blind_end = match c.blind_end {
                pw_doc::End::A => pw_doc::End::B,
                pw_doc::End::B => pw_doc::End::A,
            };
        }
    }
    for e in doc.electrical.values_mut() {
        if let pw_doc::ElectricalMount::Wall {
            wall_id,
            side,
            offset,
            ..
        } = &mut e.mount
            && let Some((off, flipped)) = map(wall_id, *offset, 0)
        {
            *offset = off;
            *wall_id = w1.clone();
            if flipped {
                *side = swap(*side);
            }
        }
    }
    if let Some(w) = doc.walls.get_mut(w1) {
        w.a = p;
        w.b = q;
    }
    doc.walls.remove(w2);
    doc.vertices.remove(vertex);
}

/// Nearest wall to `p` within `max` mm: its id and where `p` projects onto it.
pub fn nearest_wall(doc: &DesignDocument, p: Vec2, max: f64) -> Option<(String, pw_geom::Projection)> {
    doc.walls
        .values()
        .filter_map(|w| {
            let (a, b) = doc.wall_ends(w)?;
            let pr = project_on_segment(p, a.to_vec2(), b.to_vec2());
            let reach = max.max(w.thickness as f64 / 2.0);
            (pr.distance <= reach).then(|| (w.id.clone(), pr))
        })
        .min_by(|x, y| x.1.distance.total_cmp(&y.1.distance))
}

/// Nearest corner to `p` within `max` mm.
pub fn nearest_vertex(doc: &DesignDocument, p: Vec2, max: f64) -> Option<String> {
    doc.vertices
        .values()
        .map(|v| (v.id.clone(), (Vec2::new(v.x as f64, v.y as f64) - p).length()))
        .filter(|(_, d)| *d <= max)
        .min_by(|x, y| x.1.total_cmp(&y.1))
        .map(|(id, _)| id)
}

/// Degree of every corner (how many walls meet there).
pub fn degrees(doc: &DesignDocument) -> BTreeMap<String, usize> {
    let mut m: BTreeMap<String, usize> = doc.vertices.keys().map(|k| (k.clone(), 0)).collect();
    for w in doc.walls.values() {
        *m.entry(w.a.clone()).or_default() += 1;
        *m.entry(w.b.clone()).or_default() += 1;
    }
    m
}

#[cfg(test)]
mod tests;
