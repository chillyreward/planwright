//! Commands for the electrical layer (stage 5): sockets, switches, lights and their circuits.

use pw_doc::{DesignDocument, ElectricalKind, ElectricalMount, ElectricalPoint, Side, next_id};
use pw_geom::{Vec2, round_mm};
use pw_topology as topo;
use pw_topology::outline::WallFrame;
use serde_json::{Value, json};

use crate::params::{self, refuse};
use crate::{CmdError, Session};

type R = Result<Value, CmdError>;

pub fn kind_id(k: ElectricalKind) -> &'static str {
    match k {
        ElectricalKind::Socket => "socket",
        ElectricalKind::DoubleSocket => "doubleSocket",
        ElectricalKind::Switch => "switch",
        ElectricalKind::CookerUnit => "cookerUnit",
        ElectricalKind::Light => "light",
        ElectricalKind::Spotlight => "spotlight",
    }
}

fn parse_kind(s: &str) -> Result<ElectricalKind, CmdError> {
    ElectricalKind::ALL
        .into_iter()
        .find(|k| kind_id(*k) == s)
        .ok_or_else(|| {
            CmdError::Refused(format!(
                "`kind` is socket, doubleSocket, switch, cookerUnit, light or spotlight, not {s}"
            ))
        })
}

fn parse_side(v: Option<&str>) -> Result<Option<Side>, CmdError> {
    match v {
        None => Ok(None),
        Some("positive") => Ok(Some(Side::Positive)),
        Some("negative") => Ok(Some(Side::Negative)),
        Some(o) => refuse(format!("`side` is positive or negative, not {o}")),
    }
}

fn circuit(p: &Value) -> Result<Option<String>, CmdError> {
    match params::opt_str(p, "circuit") {
        None => Ok(None),
        Some(c) if c.trim().chars().count() <= 30 => Ok(Some(c.trim().to_owned())),
        Some(_) => refuse("circuit names are at most 30 characters"),
    }
}

/// A wall point for `at`: the nearest wall within 600 mm, the side the point is on, and how far
/// along the wall it is.
fn on_wall_at(doc: &DesignDocument, at: Vec2) -> Result<(String, Side, i64), CmdError> {
    let (w, pr) = topo::nearest_wall(doc, at, 600.0).ok_or_else(|| {
        CmdError::Refused(format!(
            "there is no wall near {}, {}",
            round_mm(at.x),
            round_mm(at.y)
        ))
    })?;
    let f = WallFrame::of(doc, &doc.walls[&w])
        .ok_or_else(|| CmdError::Refused(format!("wall {w} has a missing corner")))?;
    let side = if (at - f.a).dot(f.n) >= 0.0 {
        Side::Positive
    } else {
        Side::Negative
    };
    Ok((w, side, round_mm(pr.t * f.len)))
}

pub fn electrical_add(s: &mut Session, p: &Value) -> R {
    let kind = parse_kind(params::str(p, "kind")?)?;
    let mount = if kind.on_ceiling() {
        let at = params::point(p, "at")?;
        ElectricalMount::Ceiling { x: at.x, y: at.y }
    } else if let Some(wall) = params::opt_str(p, "wall") {
        if !s.document().walls.contains_key(wall) {
            return refuse(format!("there is no wall {wall}"));
        }
        ElectricalMount::Wall {
            wall_id: wall.to_owned(),
            side: parse_side(params::opt_str(p, "side"))?
                .ok_or_else(|| CmdError::Refused("`side` is required with `wall`".into()))?,
            offset: params::mm(p, "offset")?,
            height: params::opt_mm(p, "height")?.unwrap_or(kind.standard_height()),
        }
    } else {
        let at = params::point(p, "at")?.to_vec2();
        let (wall, side, offset) = on_wall_at(s.document(), at)?;
        ElectricalMount::Wall {
            wall_id: wall,
            side: parse_side(params::opt_str(p, "side"))?.unwrap_or(side),
            offset,
            height: params::opt_mm(p, "height")?.unwrap_or(kind.standard_height()),
        }
    };
    let id = next_id(s.document(), "e");
    let point = ElectricalPoint {
        id: id.clone(),
        kind,
        mount,
        circuit: circuit(p)?.unwrap_or_default(),
        controls: Vec::new(),
    };
    s.doc_mut().electrical.insert(id.clone(), point);
    Ok(json!({ "point": id }))
}

pub fn electrical_update(s: &mut Session, p: &Value) -> R {
    let id = params::str(p, "point")?.to_owned();
    let mut e = s
        .document()
        .electrical
        .get(&id)
        .cloned()
        .ok_or_else(|| CmdError::Refused(format!("there is no electrical point {id}")))?;
    if let Some(c) = circuit(p)? {
        e.circuit = c;
    }
    let (dx, dy) = (
        params::opt_mm(p, "dx")?.unwrap_or(0),
        params::opt_mm(p, "dy")?.unwrap_or(0),
    );
    match &mut e.mount {
        ElectricalMount::Wall {
            wall_id,
            side,
            offset,
            height,
        } => {
            if let Some(at) = p.get("at") {
                let at = params::point_value(at)
                    .ok_or_else(|| CmdError::Refused("`at` must be [x, y] in whole millimetres".into()))?;
                let (w, sd, off) = on_wall_at(s.document(), at.to_vec2())?;
                (*wall_id, *side, *offset) = (w, sd, off);
            }
            *side = parse_side(params::opt_str(p, "side"))?.unwrap_or(*side);
            *offset = params::opt_mm(p, "offset")?.unwrap_or(*offset);
            *height = params::opt_mm(p, "height")?.unwrap_or(*height);
        }
        ElectricalMount::Ceiling { x, y } => {
            if let Some(at) = p.get("at") {
                let at = params::point_value(at)
                    .ok_or_else(|| CmdError::Refused("`at` must be [x, y] in whole millimetres".into()))?;
                (*x, *y) = (at.x, at.y);
            }
            *x += dx;
            *y += dy;
        }
    }
    s.doc_mut().electrical.insert(id.clone(), e);
    Ok(json!({ "point": id }))
}

pub fn electrical_delete(s: &mut Session, p: &Value) -> R {
    let ids = params::ids(p, "point", "points")?;
    for id in &ids {
        if s.doc_mut().electrical.remove(id).is_none() {
            return refuse(format!("there is no electrical point {id}"));
        }
    }
    // Switches stop controlling lights that are gone.
    for e in s.doc_mut().electrical.values_mut() {
        e.controls.retain(|c| !ids.contains(c));
    }
    Ok(json!({ "deleted": ids }))
}

/// Sets the lights a switch turns on (replacing the list; an empty list unlinks it).
pub fn electrical_link(s: &mut Session, p: &Value) -> R {
    let sw = params::str(p, "switch")?.to_owned();
    let lights: Vec<String> = p
        .get("lights")
        .and_then(Value::as_array)
        .ok_or_else(|| CmdError::Refused("`lights` is required: a list of light ids".into()))?
        .iter()
        .map(|v| v.as_str().map(str::to_owned))
        .collect::<Option<_>>()
        .ok_or_else(|| CmdError::Refused("`lights` must be a list of ids".into()))?;
    let e = s
        .doc_mut()
        .electrical
        .get_mut(&sw)
        .ok_or_else(|| CmdError::Refused(format!("there is no electrical point {sw}")))?;
    let mut lights = lights;
    lights.sort();
    lights.dedup();
    e.controls = lights.clone();
    Ok(json!({ "switch": sw, "lights": lights }))
}

pub fn electrical_list(s: &mut Session, _: &Value) -> R {
    let d = s.document();
    let list: Vec<Value> = d
        .electrical
        .values()
        .map(|e| {
            json!({
                "point": e.id,
                "kind": kind_id(e.kind),
                "circuit": e.circuit,
                "controls": e.controls,
                "mount": serde_json::to_value(&e.mount).unwrap_or(Value::Null),
            })
        })
        .collect();
    Ok(json!({ "points": list }))
}
