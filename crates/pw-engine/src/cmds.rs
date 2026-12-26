//! Command handlers. Each takes the session and JSON parameters and returns a JSON result.

use pw_doc::{
    DesignDocument, End, MIN_WALL_LENGTH, Opening, OpeningKind, RoomLabel, Side, WALL_HEIGHT, WALL_THICKNESS,
    next_id,
};
use pw_geom::{Mm, PointMm, Vec2, point_in_polygon, round_mm};
use pw_topology as topo;
use serde_json::{Value, json};

use crate::params::{self, refuse};
use crate::{CmdError, Session};

type R = Result<Value, CmdError>;

fn thickness_or_default(s: &Session, p: &Value) -> Result<Mm, CmdError> {
    let t = params::opt_mm(p, "thickness")?.unwrap_or(s.document().meta.default_wall_thickness);
    if !WALL_THICKNESS.contains(&t) {
        return refuse(format!(
            "wall thickness must be {} to {} mm, not {t}",
            WALL_THICKNESS.start(),
            WALL_THICKNESS.end()
        ));
    }
    Ok(t)
}

fn height_or_default(s: &Session, p: &Value) -> Result<Mm, CmdError> {
    let h = params::opt_mm(p, "height")?.unwrap_or(s.document().meta.default_wall_height);
    if !WALL_HEIGHT.contains(&h) {
        return refuse(format!(
            "wall height must be {} to {} mm, not {h}",
            WALL_HEIGHT.start(),
            WALL_HEIGHT.end()
        ));
    }
    Ok(h)
}

fn wall_exists(d: &DesignDocument, id: &str) -> Result<(), CmdError> {
    if d.walls.contains_key(id) {
        Ok(())
    } else {
        refuse(format!("there is no wall {id}"))
    }
}

pub fn doc_info(s: &mut Session, _: &Value) -> R {
    let d = s.document();
    Ok(json!({
        "schemaVersion": d.schema_version,
        "vertices": d.vertices.len(),
        "walls": d.walls.len(),
        "openings": d.openings.len(),
        "items": d.items.len(),
        "electrical": d.electrical.len(),
        "rooms": topo::detect_rooms(d).len(),
        "gridSize": d.meta.grid_size,
        "defaultWallThickness": d.meta.default_wall_thickness,
        "defaultWallHeight": d.meta.default_wall_height,
        "dirty": s.is_dirty(),
        "path": s.path(),
    }))
}

pub fn doc_new(s: &mut Session, _: &Value) -> R {
    s.replace(DesignDocument::new(), None, Vec::new());
    Ok(json!({}))
}

pub fn doc_set_grid(s: &mut Session, p: &Value) -> R {
    let size = params::mm(p, "size")?;
    if !(10..=1000).contains(&size) {
        return refuse(format!("grid size must be 10 to 1000 mm, not {size}"));
    }
    s.doc_mut().meta.grid_size = size;
    Ok(json!({ "gridSize": size }))
}

pub fn doc_set_defaults(s: &mut Session, p: &Value) -> R {
    if p.get("thickness").is_some() {
        let t = thickness_or_default(s, p)?;
        s.doc_mut().meta.default_wall_thickness = t;
    }
    if p.get("height").is_some() {
        let h = height_or_default(s, p)?;
        s.doc_mut().meta.default_wall_height = h;
    }
    let m = &s.document().meta;
    Ok(
        json!({ "defaultWallThickness": m.default_wall_thickness, "defaultWallHeight": m.default_wall_height }),
    )
}

pub fn wall_add(s: &mut Session, p: &Value) -> R {
    let (from, to) = (params::point(p, "from")?, params::point(p, "to")?);
    let (t, h) = (thickness_or_default(s, p)?, height_or_default(s, p)?);
    let walls = topo::add_wall(s.doc_mut(), from, to, t, h)?;
    Ok(json!({ "walls": walls }))
}

pub fn wall_add_chain(s: &mut Session, p: &Value) -> R {
    let pts: Vec<PointMm> = p
        .get("points")
        .and_then(Value::as_array)
        .ok_or_else(|| CmdError::Refused("`points` is required: a list of [x, y] in mm".into()))?
        .iter()
        .map(params::point_value)
        .collect::<Option<_>>()
        .ok_or_else(|| CmdError::Refused("every point must be [x, y] in whole millimetres".into()))?;
    if pts.len() < 2 {
        return refuse("a chain needs at least two points");
    }
    let closed = p.get("closed").and_then(Value::as_bool).unwrap_or(false);
    let (t, h) = (thickness_or_default(s, p)?, height_or_default(s, p)?);
    let mut all = Vec::new();
    let n = pts.len();
    let segs = if closed { n } else { n - 1 };
    for i in 0..segs {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        all.extend(topo::add_wall(s.doc_mut(), a, b, t, h).map_err(|e| format!("segment {}: {e}", i + 1))?);
    }
    Ok(json!({ "walls": all }))
}

pub fn wall_split(s: &mut Session, p: &Value) -> R {
    let id = params::str(p, "wall")?;
    wall_exists(s.document(), id)?;
    let at = if let Some(off) = params::opt_mm(p, "offset")? {
        let w = &s.document().walls[id];
        let f = pw_drawings::WallFrame::of(s.document(), w)
            .ok_or_else(|| CmdError::Refused(format!("wall {id} has a missing corner")))?;
        f.at(off as f64, 0.0).round_mm()
    } else {
        params::point(p, "at")?
    };
    let (vertex, wall) = topo::split_wall(s.doc_mut(), id, at)?;
    Ok(json!({ "vertex": vertex, "wall": wall }))
}

pub fn wall_move(s: &mut Session, p: &Value) -> R {
    let ids = params::ids(p, "wall", "walls")?;
    let (dx, dy) = (
        params::opt_mm(p, "dx")?.unwrap_or(0),
        params::opt_mm(p, "dy")?.unwrap_or(0),
    );
    // Move each corner once, even when several selected walls share it.
    let mut corners = std::collections::BTreeSet::new();
    for id in &ids {
        wall_exists(s.document(), id)?;
        let w = &s.document().walls[id];
        corners.insert(w.a.clone());
        corners.insert(w.b.clone());
    }
    for c in corners {
        if let Some(v) = s.doc_mut().vertices.get_mut(&c) {
            v.x += dx;
            v.y += dy;
        }
    }
    Ok(json!({ "walls": ids }))
}

pub fn wall_set_thickness(s: &mut Session, p: &Value) -> R {
    let ids = params::ids(p, "wall", "walls")?;
    let t = params::mm(p, "thickness")?;
    if !WALL_THICKNESS.contains(&t) {
        return refuse(format!(
            "wall thickness must be {} to {} mm, not {t}",
            WALL_THICKNESS.start(),
            WALL_THICKNESS.end()
        ));
    }
    for id in &ids {
        wall_exists(s.document(), id)?;
        if let Some(w) = s.doc_mut().walls.get_mut(id) {
            w.thickness = t;
        }
    }
    Ok(json!({ "walls": ids, "thickness": t }))
}

pub fn wall_set_height(s: &mut Session, p: &Value) -> R {
    let ids = params::ids(p, "wall", "walls")?;
    let h = params::mm(p, "height")?;
    if !WALL_HEIGHT.contains(&h) {
        return refuse(format!(
            "wall height must be {} to {} mm, not {h}",
            WALL_HEIGHT.start(),
            WALL_HEIGHT.end()
        ));
    }
    for id in &ids {
        wall_exists(s.document(), id)?;
        if let Some(w) = s.doc_mut().walls.get_mut(id) {
            w.height = h;
        }
    }
    Ok(json!({ "walls": ids, "height": h }))
}

/// Sets a wall's length by moving one end along the wall's direction. `keep` names the end that
/// stays put (`a` by default).
pub fn wall_set_length(s: &mut Session, p: &Value) -> R {
    let id = params::str(p, "wall")?;
    wall_exists(s.document(), id)?;
    let len = params::mm(p, "length")?;
    if len < MIN_WALL_LENGTH {
        return refuse(format!("a wall must be at least {MIN_WALL_LENGTH} mm long"));
    }
    let keep_b = params::opt_str(p, "keep") == Some("b");
    let w = s.document().walls[id].clone();
    let f = pw_drawings::WallFrame::of(s.document(), &w)
        .ok_or_else(|| CmdError::Refused(format!("wall {id} has a missing corner")))?;
    let (moving, target) = if keep_b {
        (w.a.clone(), f.b - f.u * len as f64)
    } else {
        (w.b.clone(), f.a + f.u * len as f64)
    };
    let target = target.round_mm();
    // Openings are measured from `a`; when `a` moves they keep their place from `b`.
    if keep_b {
        let delta = len - round_mm(f.len);
        let d = s.doc_mut();
        for o in d.openings.values_mut().filter(|o| o.wall_id == id) {
            o.offset += delta;
        }
        for i in d.items.values_mut() {
            if let pw_doc::Mount::Wall { wall_id, offset, .. } = &mut i.mount
                && wall_id == id
            {
                *offset += delta;
            }
        }
        for e in d.electrical.values_mut() {
            if let pw_doc::ElectricalMount::Wall { wall_id, offset, .. } = &mut e.mount
                && wall_id == id
            {
                *offset += delta;
            }
        }
    }
    let v = topo::move_vertex(s.doc_mut(), &moving, target)?;
    Ok(json!({ "wall": id, "length": len, "moved": v }))
}

pub fn wall_delete(s: &mut Session, p: &Value) -> R {
    let ids = params::ids(p, "wall", "walls")?;
    for id in &ids {
        if s.document().walls.contains_key(id) {
            topo::delete_wall(s.doc_mut(), id)?;
        } else {
            return refuse(format!("there is no wall {id}"));
        }
    }
    Ok(json!({ "deleted": ids }))
}

pub fn vertex_move(s: &mut Session, p: &Value) -> R {
    let id = params::str(p, "vertex")?;
    let to = params::point(p, "to")?;
    let v = topo::move_vertex(s.doc_mut(), id, to)?;
    Ok(json!({ "vertex": v }))
}

fn parse_kind(v: Option<&str>) -> Result<Option<OpeningKind>, CmdError> {
    match v {
        None => Ok(None),
        Some("door") => Ok(Some(OpeningKind::Door)),
        Some("window") => Ok(Some(OpeningKind::Window)),
        Some(o) => refuse(format!("`kind` is door or window, not {o}")),
    }
}

fn parse_end(v: Option<&str>) -> Result<Option<End>, CmdError> {
    match v {
        None => Ok(None),
        Some("a") => Ok(Some(End::A)),
        Some("b") => Ok(Some(End::B)),
        Some(o) => refuse(format!("`hinge` is a or b (the wall end it is nearer), not {o}")),
    }
}

fn parse_side(v: Option<&str>) -> Result<Option<Side>, CmdError> {
    match v {
        None => Ok(None),
        Some("positive") => Ok(Some(Side::Positive)),
        Some("negative") => Ok(Some(Side::Negative)),
        Some(o) => refuse(format!("`swing` is positive or negative, not {o}")),
    }
}

/// Starting sizes for a new opening. Every one can be changed straight after placing it.
pub fn opening_defaults(kind: OpeningKind) -> (Mm, Mm, Mm) {
    match kind {
        OpeningKind::Door => (800, 2100, 0),
        OpeningKind::Window => (1200, 1200, 900),
    }
}

/// Finds the wall for a new opening: `wall` + `offset`, or `at: [x, y]` on (or within half the
/// thickness of) a wall's centreline.
fn opening_host(s: &Session, p: &Value) -> Result<(String, Mm), CmdError> {
    if let Some(at) = p.get("at") {
        let at = params::point_value(at)
            .ok_or_else(|| CmdError::Refused("`at` must be [x, y] in whole millimetres".into()))?;
        let (w, pr) = topo::nearest_wall(s.document(), at.to_vec2(), 1.0)
            .ok_or_else(|| CmdError::Refused(format!("there is no wall at {}, {}", at.x, at.y)))?;
        let a = s
            .document()
            .vertex_point(&s.document().walls[&w].a)
            .map(|q| q.to_vec2())
            .unwrap_or(pr.point);
        return Ok((w, round_mm((pr.point - a).length())));
    }
    let wall = params::str(p, "wall")?.to_owned();
    wall_exists(s.document(), &wall)?;
    let len = s.document().wall_length(&s.document().walls[&wall]);
    let offset = params::opt_mm(p, "offset")?.unwrap_or_else(|| round_mm(len / 2.0));
    Ok((wall, offset))
}

/// `swing` given directly, or worked out from `swingToward: [x, y]` (a point in the room the door
/// should open into).
fn swing_side(s: &Session, p: &Value, wall: &str) -> Result<Option<Side>, CmdError> {
    if let Some(t) = p.get("swingToward") {
        let t = params::point_value(t)
            .ok_or_else(|| CmdError::Refused("`swingToward` must be [x, y] in mm".into()))?;
        let w = &s.document().walls[wall];
        let f = pw_drawings::WallFrame::of(s.document(), w)
            .ok_or_else(|| CmdError::Refused(format!("wall {wall} has a missing corner")))?;
        let side = (t.to_vec2() - f.a).dot(f.n);
        return Ok(Some(if side >= 0.0 {
            Side::Positive
        } else {
            Side::Negative
        }));
    }
    parse_side(params::opt_str(p, "swing"))
}

pub fn opening_add(s: &mut Session, p: &Value) -> R {
    let (wall, offset) = opening_host(s, p)?;
    let kind = parse_kind(params::opt_str(p, "kind"))?
        .ok_or_else(|| CmdError::Refused("`kind` is required: door or window".into()))?;
    let (dw, dh, ds) = opening_defaults(kind);
    let width = params::opt_mm(p, "width")?.unwrap_or(dw);
    let height = params::opt_mm(p, "height")?.unwrap_or(dh);
    let sill = params::opt_mm(p, "sillHeight")?.unwrap_or(ds);
    let id = next_id(s.document(), "o");
    let o = Opening {
        id: id.clone(),
        wall_id: wall.clone(),
        kind,
        offset,
        width,
        height,
        sill_height: sill,
        hinge: parse_end(params::opt_str(p, "hinge"))?.unwrap_or(End::A),
        swing: swing_side(s, p, &wall)?.unwrap_or(Side::Positive),
    };
    s.doc_mut().openings.insert(id.clone(), o);
    Ok(json!({ "opening": id, "wall": wall, "offset": offset }))
}

pub fn opening_update(s: &mut Session, p: &Value) -> R {
    let id = params::str(p, "opening")?.to_owned();
    let mut o = s
        .document()
        .openings
        .get(&id)
        .cloned()
        .ok_or_else(|| CmdError::Refused(format!("there is no opening {id}")))?;
    if let Some(w) = params::opt_str(p, "wall") {
        wall_exists(s.document(), w)?;
        o.wall_id = w.to_owned();
    }
    if let Some(k) = parse_kind(params::opt_str(p, "kind"))? {
        if k != o.kind {
            let (w, h, sill) = opening_defaults(k);
            (o.width, o.height, o.sill_height) = (w, h, sill);
        }
        o.kind = k;
    }
    o.offset = params::opt_mm(p, "offset")?.unwrap_or(o.offset);
    o.width = params::opt_mm(p, "width")?.unwrap_or(o.width);
    o.height = params::opt_mm(p, "height")?.unwrap_or(o.height);
    o.sill_height = params::opt_mm(p, "sillHeight")?.unwrap_or(o.sill_height);
    o.hinge = parse_end(params::opt_str(p, "hinge"))?.unwrap_or(o.hinge);
    let wall = o.wall_id.clone();
    o.swing = swing_side(s, p, &wall)?.unwrap_or(o.swing);
    s.doc_mut().openings.insert(id.clone(), o);
    Ok(json!({ "opening": id }))
}

pub fn opening_delete(s: &mut Session, p: &Value) -> R {
    let ids = params::ids(p, "opening", "openings")?;
    for id in &ids {
        if s.doc_mut().openings.remove(id).is_none() {
            return refuse(format!("there is no opening {id}"));
        }
    }
    Ok(json!({ "deleted": ids }))
}

pub fn room_detect(s: &mut Session, _: &Value) -> R {
    let rooms = topo::detect_rooms(s.document());
    let list: Vec<Value> = rooms
        .iter()
        .map(|r| {
            json!({
                "key": r.key,
                "name": r.name,
                "areaM2": (r.area_m2() * 100.0).round() / 100.0,
                "walls": r.walls,
                "outline": r.outline.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>(),
            })
        })
        .collect();
    let total: f64 = rooms.iter().map(|r| r.area_m2()).sum();
    Ok(json!({ "rooms": list, "totalAreaM2": (total * 100.0).round() / 100.0 }))
}

/// Names the room containing `at`. An empty name removes the name.
pub fn room_name(s: &mut Session, p: &Value) -> R {
    let at = params::point(p, "at")?;
    let name = params::str(p, "name")?.trim().to_owned();
    if name.chars().count() > 60 {
        return refuse("room names are at most 60 characters");
    }
    let rooms = topo::detect_rooms(s.document());
    let room = topo::room_at(&rooms, at.to_vec2())
        .ok_or_else(|| CmdError::Refused("that point is not inside a room".into()))?;
    let poly: Vec<Vec2> = room.outline.iter().map(|q| q.to_vec2()).collect();
    // Drop every label already in this room, then add one (unless the name is empty).
    let existing: Vec<String> = s
        .document()
        .room_labels
        .values()
        .filter(|l| point_in_polygon(Vec2::new(l.x as f64, l.y as f64), &poly))
        .map(|l| l.id.clone())
        .collect();
    let keep_at = existing
        .first()
        .and_then(|id| s.document().room_labels.get(id))
        .map(|l| PointMm::new(l.x, l.y));
    let floor = existing
        .iter()
        .find_map(|id| s.document().room_labels.get(id).and_then(|l| l.floor.clone()));
    for id in &existing {
        s.doc_mut().room_labels.remove(id);
    }
    if name.is_empty() && floor.is_none() {
        return Ok(json!({ "room": room.key, "name": null }));
    }
    let id = next_id(s.document(), "r");
    let pos = keep_at.unwrap_or(at);
    s.doc_mut().room_labels.insert(
        id.clone(),
        RoomLabel {
            id: id.clone(),
            x: pos.x,
            y: pos.y,
            name: name.clone(),
            floor,
        },
    );
    Ok(json!({ "room": room.key, "label": id, "name": if name.is_empty() { None } else { Some(name) } }))
}

pub fn export_json(s: &mut Session, _: &Value) -> R {
    let text = s
        .document()
        .to_json()
        .map_err(|e| CmdError::Refused(e.to_string()))?;
    Ok(json!({ "text": text }))
}

pub(crate) fn write_or_return(path: Option<&str>, key: &str, text: String) -> R {
    if let Some(path) = path {
        std::fs::write(path, &text).map_err(|e| CmdError::Refused(format!("could not write {path}: {e}")))?;
        return Ok(json!({ "path": path, "bytes": text.len() }));
    }
    Ok(json!({ key: text }))
}

pub fn export_svg(s: &mut Session, p: &Value) -> R {
    let rooms = topo::detect_rooms(s.document());
    let opts = pw_drawings::PlanOptions {
        dimensions: p.get("dimensions").and_then(Value::as_bool).unwrap_or(true),
        electrical: p.get("electrical").and_then(Value::as_bool).unwrap_or(false),
        ..Default::default()
    };
    let shapes = pw_drawings::plan(s.document(), &rooms, opts);
    let title = params::opt_str(p, "title").unwrap_or("Floor plan");
    let svg = pw_drawings::svg::to_svg(&shapes, title, &pw_drawings::svg::SvgStyle::default());
    write_or_return(params::opt_str(p, "path"), "svg", svg)
}

pub fn export_elevation(s: &mut Session, p: &Value) -> R {
    let wall = params::str(p, "wall")?;
    let side = parse_side(params::opt_str(p, "side"))?.unwrap_or(Side::Positive);
    let rooms = topo::detect_rooms(s.document());
    let e = pw_drawings::elevation(s.document(), &rooms, wall, side)
        .ok_or_else(|| CmdError::Refused(format!("there is no wall {wall}")))?;
    let svg = pw_drawings::svg::to_svg(&e.shapes, &e.name, &pw_drawings::svg::SvgStyle::default());
    write_or_return(params::opt_str(p, "path"), "svg", svg)
}

/// Today's date (UTC) as YYYY-MM-DD, for title blocks. Falls back to an empty string where the
/// platform has no clock.
pub(crate) fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    if secs == 0 {
        return String::new();
    }
    // Civil-from-days (Howard Hinnant's algorithm).
    let z = secs / 86_400 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn export_pdf(s: &mut Session, p: &Value) -> R {
    let rooms = topo::detect_rooms(s.document());
    let sheets = pw_drawings::drawing_set(s.document(), &rooms);
    let project = params::opt_str(p, "title").unwrap_or("Untitled design");
    let date = params::opt_str(p, "date").map_or_else(today, str::to_owned);
    let pdf = pw_drawings::pdf::to_pdf(&sheets, project, &date);
    let pages = sheets.len();
    let mut out = write_or_return(params::opt_str(p, "path"), "pdf", pdf)?;
    out["sheets"] = json!(
        sheets
            .iter()
            .map(|x| format!("{}: {}", x.title, x.subtitle))
            .collect::<Vec<_>>()
    );
    out["pages"] = json!(pages);
    Ok(out)
}

pub fn export_dxf(s: &mut Session, p: &Value) -> R {
    let rooms = topo::detect_rooms(s.document());
    let drawings: Vec<(String, Vec<pw_drawings::Shape>)> = pw_drawings::drawing_set(s.document(), &rooms)
        .into_iter()
        .map(|sh| (format!("{}: {}", sh.title, sh.subtitle), sh.shapes))
        .collect();
    write_or_return(
        params::opt_str(p, "path"),
        "dxf",
        pw_drawings::dxf::to_dxf(&drawings),
    )
}

pub fn export_gltf(s: &mut Session, p: &Value) -> R {
    let rooms = topo::detect_rooms(s.document());
    let scene = pw_mesh::build_scene(
        s.document(),
        &rooms,
        pw_mesh::SceneOptions {
            ceilings: p.get("ceilings").and_then(Value::as_bool).unwrap_or(false),
            ..Default::default()
        },
    );
    let name = params::opt_str(p, "title").unwrap_or("Planwright design");
    write_or_return(
        params::opt_str(p, "path"),
        "gltf",
        pw_mesh::gltf::to_gltf(&scene, name),
    )
}

pub fn file_save(s: &mut Session, p: &Value) -> R {
    let path = match params::opt_str(p, "path") {
        Some(p) => p.to_owned(),
        None => s
            .path()
            .map(str::to_owned)
            .ok_or_else(|| CmdError::Refused("`path` is required the first time a design is saved".into()))?,
    };
    let text = s
        .document()
        .to_json()
        .map_err(|e| CmdError::Refused(e.to_string()))?;
    // Write beside the target and rename, so a crash mid-save never leaves half a file.
    let tmp = format!("{path}.saving");
    std::fs::write(&tmp, &text).map_err(|e| CmdError::Refused(format!("could not save {path}: {e}")))?;
    std::fs::rename(&tmp, &path).map_err(|e| CmdError::Refused(format!("could not save {path}: {e}")))?;
    s.set_path(Some(path.clone()));
    s.mark_saved();
    Ok(json!({ "path": path, "bytes": text.len() }))
}

pub fn file_open(s: &mut Session, p: &Value) -> R {
    let path = params::str(p, "path")?.to_owned();
    let text = std::fs::read_to_string(&path)
        .map_err(|e| CmdError::Refused(format!("could not open {path}: {e}")))?;
    let notes = s.open_text(&text, Some(path.clone()))?;
    Ok(json!({ "path": path, "warnings": notes }))
}

pub fn file_load(s: &mut Session, p: &Value) -> R {
    let text = params::str(p, "text")?;
    let name = params::opt_str(p, "name").map(str::to_owned);
    let notes = s.open_text(text, name)?;
    Ok(json!({ "warnings": notes }))
}
