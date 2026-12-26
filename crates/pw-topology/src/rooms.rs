//! Rooms: the closed areas the walls enclose, found by walking the wall graph.
//!
//! Each wall is two directed half-edges. Walking from a half-edge and always taking the next wall
//! clockwise at each corner traces one face of the plan. Bounded faces are rooms; the outside of
//! each group of walls comes out with the opposite winding and is dropped. A wall sticking into a
//! room (a stub) is walked down one side and back up the other, so it stays part of that room.

use std::collections::{BTreeMap, BTreeSet};

use pw_doc::DesignDocument;
use pw_geom::{PointMm, Vec2, interior_point, line_intersection, point_in_polygon, signed_area};

/// A room derived from the walls. Never stored: rebuilt whenever it is needed.
#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    /// Stable while the room's corners stay the same: its corner ids, sorted and joined.
    pub key: String,
    /// Corner ids around the room, along wall centrelines.
    pub vertices: Vec<String>,
    pub walls: Vec<String>,
    /// The centreline outline.
    pub outline: Vec<PointMm>,
    /// The floor: the outline moved in by half of each wall's thickness.
    pub floor: Vec<Vec2>,
    /// Floor area in square millimetres (divide by 1e6 for m²).
    pub area_mm2: f64,
    /// The name from a room label inside this room, if one has been given.
    pub name: Option<String>,
    pub label_id: Option<String>,
    /// Where to write the room's name and area: the label's point, or a point inside the floor.
    pub label_at: Vec2,
}

impl Room {
    pub fn area_m2(&self) -> f64 {
        self.area_mm2 / 1e6
    }

    /// "Bedroom 1 · 11.52 m²", or "Room · 11.52 m²" while unnamed.
    pub fn caption(&self) -> String {
        format!(
            "{} · {:.2} m²",
            self.name.as_deref().unwrap_or("Room"),
            self.area_m2()
        )
    }
}

/// Every room in the plan, largest first.
pub fn detect_rooms(doc: &DesignDocument) -> Vec<Room> {
    // Outgoing half-edges at each corner, sorted by angle.
    let mut out: BTreeMap<&str, Vec<(f64, &str, &str)>> = BTreeMap::new();
    for w in doc.walls.values() {
        let Some((a, b)) = doc.wall_ends(w) else { continue };
        let ang = |p: PointMm, q: PointMm| ((q.y - p.y) as f64).atan2((q.x - p.x) as f64);
        out.entry(&w.a).or_default().push((ang(a, b), &w.b, &w.id));
        out.entry(&w.b).or_default().push((ang(b, a), &w.a, &w.id));
    }
    for list in out.values_mut() {
        list.sort_by(|x, y| x.0.total_cmp(&y.0));
    }

    let mut seen: BTreeSet<(&str, &str)> = BTreeSet::new(); // (from, wall)
    let mut rooms = Vec::new();
    for (&start, list) in &out {
        for &(_, first_to, first_wall) in list {
            if seen.contains(&(start, first_wall)) {
                continue;
            }
            let mut verts: Vec<&str> = Vec::new();
            let mut walls: Vec<&str> = Vec::new();
            let (mut from, mut to, mut wall) = (start, first_to, first_wall);
            let mut guard = 0usize;
            while seen.insert((from, wall)) {
                verts.push(from);
                walls.push(wall);
                // At `to`, the edge back to `from` is at some index; the next edge of this face is the
                // one just before it in angle order.
                let Some(at) = out.get(to) else { break };
                let Some(idx) = at.iter().position(|e| e.2 == wall && e.1 == from) else {
                    break;
                };
                let next = at[(idx + at.len() - 1) % at.len()];
                from = to;
                to = next.1;
                wall = next.2;
                guard += 1;
                if guard > 4 * doc.walls.len() + 4 {
                    break;
                }
            }
            if let Some(r) = build_room(doc, &verts, &walls) {
                rooms.push(r);
            }
        }
    }
    rooms.sort_by(|a, b| b.area_mm2.total_cmp(&a.area_mm2).then_with(|| a.key.cmp(&b.key)));
    rooms
}

fn build_room(doc: &DesignDocument, verts: &[&str], walls: &[&str]) -> Option<Room> {
    let outline: Vec<PointMm> = verts.iter().map(|v| doc.vertex_point(v)).collect::<Option<_>>()?;
    let poly: Vec<Vec2> = outline.iter().map(|p| p.to_vec2()).collect();
    let area = signed_area(&poly);
    // Bounded faces wind with positive signed area under this walk; the outside is negative.
    if area <= 1.0 {
        return None;
    }
    let n = poly.len();
    let half: Vec<f64> = walls
        .iter()
        .map(|w| doc.walls.get(*w).map_or(0.0, |w| w.thickness as f64 / 2.0))
        .collect();
    let mut floor = Vec::with_capacity(n);
    for i in 0..n {
        let j = (i + 1) % n;
        let k = (i + 2) % n;
        let (d1, d2) = (poly[j] - poly[i], poly[k] - poly[j]);
        let (Some(u1), Some(u2)) = (d1.normalized(), d2.normalized()) else {
            continue;
        };
        let (n1, n2) = (u1.normal() * half[i], u2.normal() * half[j]);
        match line_intersection(poly[i] + n1, d1, poly[j] + n2, d2) {
            Some(c) if (c - poly[j]).length() < 4.0 * (half[i] + half[j]) + 1.0 => floor.push(c),
            _ => {
                // Straight on, or turning back at the free end of a stub: go across the end.
                floor.push(poly[j] + n1);
                if u1.dot(u2) < 0.0 {
                    floor.push(poly[j] + n2);
                }
            }
        }
    }
    // The floor list starts at corner 1; rotate so it lines up with the outline.
    if !floor.is_empty() {
        floor.rotate_right(1);
    }
    let area_mm2 = signed_area(&floor).max(0.0);
    let mut sorted: Vec<&str> = verts.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let key = sorted.join("-");
    let label = doc
        .room_labels
        .values()
        .find(|l| point_in_polygon(Vec2::new(l.x as f64, l.y as f64), &poly));
    let label_at = match label {
        Some(l) => Vec2::new(l.x as f64, l.y as f64),
        None => interior_point(if floor.len() >= 3 { &floor } else { &poly }),
    };
    Some(Room {
        key,
        vertices: verts.iter().map(|s| (*s).to_owned()).collect(),
        walls: walls.iter().map(|s| (*s).to_owned()).collect(),
        outline,
        floor,
        area_mm2,
        name: label.map(|l| l.name.clone()).filter(|n| !n.is_empty()),
        label_id: label.map(|l| l.id.clone()),
        label_at,
    })
}

/// The smallest room containing `p`.
pub fn room_at(rooms: &[Room], p: Vec2) -> Option<&Room> {
    rooms
        .iter()
        .filter(|r| point_in_polygon(p, &r.outline.iter().map(|q| q.to_vec2()).collect::<Vec<_>>()))
        .min_by(|a, b| a.area_mm2.total_cmp(&b.area_mm2))
}
