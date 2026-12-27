//! Suggestions (stage 7): steps that would change the design, worked out but not applied.
//!
//! Everything that proposes changes, here and in the AI service, returns a list of ordinary
//! commands. The designer sees them drawn as a preview and applies them with `batch.run` as one
//! undo step, or throws them away. Nothing here touches the open design.
//!
//! `electrical.suggest` places sockets, cooker units, lights and switches from rules the designer
//! sets ([`ElectricalRules`]). The defaults are examples only: every number in them is a rule of
//! thumb the designer is expected to replace with the regulations and the client's wishes.

use pw_doc::{DesignDocument, ElectricalKind, ItemKind, OpeningKind, Side};
use pw_geom::{Mm, Vec2, point_in_polygon};
use pw_topology::outline::WallFrame;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{CmdError, Session};

type R = Result<Value, CmdError>;

/// Rules given to the command: a rule left out (or null) is off. With no rules at all, the
/// examples in `Default` apply.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ElectricalRules {
    /// Sockets above worktops.
    #[serde(default)]
    pub worktop_sockets: Option<WorktopSockets>,
    /// A cooker control unit beside each hob cut-out.
    #[serde(default)]
    pub cooker_units: Option<CookerUnits>,
    /// Sockets along the walls of rooms.
    #[serde(default)]
    pub room_sockets: Option<RoomSockets>,
    /// Ceiling lights by floor area.
    #[serde(default)]
    pub room_lights: Option<RoomLights>,
    /// A switch inside each room, on the latch side of its door, for the room's lights.
    #[serde(default)]
    pub door_switches: Option<DoorSwitches>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktopSockets {
    pub double: bool,
    /// Spacing along each worktop (one per `every`, at least one).
    pub every: Mm,
    /// Centre above the worktop surface.
    pub above_worktop: Mm,
    /// Keep this far (centre to cut-out edge, along the wall) from a sink.
    pub away_from_sink: Mm,
    pub circuit: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CookerUnits {
    /// Centre height above the floor.
    pub height: Mm,
    /// From the hob's edge, along the wall.
    pub beside_hob: Mm,
    pub circuit: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomSockets {
    pub double: bool,
    /// Spacing along each wall of a room.
    pub every: Mm,
    pub height: Mm,
    /// Clear of door and window openings by this much.
    pub clear_of_openings: Mm,
    /// Room names (as labelled) that get none, compared without case.
    pub skip_rooms: Vec<String>,
    pub circuit: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomLights {
    pub spotlights: bool,
    /// Square metres of floor per light (rounded up, at least one light per room).
    pub m2_per_light: f64,
    pub circuit: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoorSwitches {
    pub height: Mm,
    /// From the door opening's edge to the switch centre.
    pub from_opening: Mm,
    pub circuit: String,
}

impl Default for ElectricalRules {
    fn default() -> Self {
        Self {
            worktop_sockets: Some(WorktopSockets {
                double: true,
                every: 1200,
                above_worktop: 150,
                away_from_sink: 300,
                circuit: "Kitchen sockets".into(),
            }),
            cooker_units: Some(CookerUnits {
                height: 1100,
                beside_hob: 300,
                circuit: "Cooker".into(),
            }),
            room_sockets: Some(RoomSockets {
                double: true,
                every: 3000,
                height: 300,
                clear_of_openings: 150,
                skip_rooms: vec!["Bathroom".into()],
                circuit: "Sockets".into(),
            }),
            room_lights: Some(RoomLights {
                spotlights: false,
                m2_per_light: 12.0,
                circuit: "Lighting".into(),
            }),
            door_switches: Some(DoorSwitches {
                height: 1200,
                from_opening: 150,
                circuit: "Lighting".into(),
            }),
        }
    }
}

/// Collects steps by running them on a scratch copy, so later steps can name the points earlier
/// ones made (a switch linking the lights just added) and every step is known to be accepted.
struct Plan {
    scratch: Session,
    steps: Vec<(String, Value)>,
    notes: Vec<String>,
}

impl Plan {
    fn try_step(&mut self, cmd: &str, params: Value) -> Option<Value> {
        match self.scratch.execute(cmd, &params) {
            Ok(v) => {
                self.steps.push((cmd.to_owned(), params));
                Some(v)
            }
            Err(e) => {
                self.notes.push(format!("skipped a {cmd}: {e}"));
                None
            }
        }
    }
}

fn wall_free_at(doc: &DesignDocument, wall: &str, side: Side, offset: Mm, height: Mm, clear: Mm) -> bool {
    let near_opening = doc.openings.values().any(|o| {
        o.wall_id == wall
            && offset > o.offset - o.width / 2 - clear
            && offset < o.offset + o.width / 2 + clear
            && height > o.sill_height - clear
            && height < o.sill_height + o.height + clear
    });
    // Anything standing against this face of the wall at that height hides the point.
    let behind_item = doc.items.values().any(|it| {
        let Some((w, s, off)) = it.on_wall() else {
            return false;
        };
        let z0 = it.elevation();
        w == wall
            && s == side
            && offset > off - 50
            && offset < off + it.width() + 50
            && height > z0 - 50
            && height < z0 + it.height() + 50
    });
    let socket_near = doc.electrical.values().any(|e| {
        e.on_wall()
            .is_some_and(|(w, s, off)| w == wall && s == side && (off - offset).abs() < 300)
            && !e.kind.on_ceiling()
            && e.height().is_some_and(|h| (h - height).abs() < 300)
    });
    !near_opening && !behind_item && !socket_near
}

fn socket_kind(double: bool) -> &'static str {
    if double { "doubleSocket" } else { "socket" }
}

/// The side of `wall` that faces into `floor` (the room), if either does.
fn side_into(f: &WallFrame, floor: &[Vec2], along: f64) -> Option<Side> {
    let p = f.a + f.u * along;
    for (side, sign) in [(Side::Positive, 1.0), (Side::Negative, -1.0)] {
        if point_in_polygon(p + f.n * ((f.half + 120.0) * sign), floor) {
            return Some(side);
        }
    }
    None
}

pub fn electrical_suggest(s: &mut Session, p: &Value) -> R {
    let rules: ElectricalRules = match p.get("rules") {
        None | Some(Value::Null) => ElectricalRules::default(),
        Some(v) => serde_json::from_value(v.clone())
            .map_err(|e| CmdError::Refused(format!("these are not electrical rules: {e}")))?,
    };
    let doc = s.document().clone();
    let rooms = pw_topology::detect_rooms(&doc);
    let mut plan = Plan {
        scratch: Session::with_document(doc.clone()),
        steps: Vec::new(),
        notes: Vec::new(),
    };
    // Worktops: sockets along them, a cooker unit by each hob.
    for it in doc.items.values() {
        let ItemKind::Worktop(w) = &it.kind else { continue };
        let Some((wall, side, offset)) = it.on_wall() else {
            continue;
        };
        let top = it.elevation() + w.thickness;
        if let Some(r) = &rules.worktop_sockets {
            let n = (w.length / r.every.max(300)).max(1);
            let gap = w.length / n;
            for k in 0..n {
                let x = gap / 2 + k * gap;
                let by_sink = w.cutouts.iter().any(|c| {
                    c.kind == pw_doc::CutoutKind::Sink
                        && x > c.x - r.away_from_sink
                        && x < c.x + c.width + r.away_from_sink
                });
                let h = top + r.above_worktop;
                if by_sink || !wall_free_at(plan.scratch.document(), wall, side, offset + x, h, 50) {
                    continue;
                }
                plan.try_step(
                    "electrical.add",
                    json!({ "kind": socket_kind(r.double), "wall": wall, "side": side_word(side), "offset": offset + x, "height": h, "circuit": r.circuit }),
                );
            }
        }
        if let Some(r) = &rules.cooker_units {
            for c in w.cutouts.iter().filter(|c| c.kind == pw_doc::CutoutKind::Hob) {
                for x in [c.x + c.width + r.beside_hob, c.x - r.beside_hob] {
                    if x < 0 || x > w.length {
                        continue;
                    }
                    if wall_free_at(plan.scratch.document(), wall, side, offset + x, r.height, 50) {
                        plan.try_step(
                            "electrical.add",
                            json!({ "kind": "cookerUnit", "wall": wall, "side": side_word(side), "offset": offset + x, "height": r.height, "circuit": r.circuit }),
                        );
                        break;
                    }
                }
            }
        }
    }
    for room in &rooms {
        let name = room.name.clone().unwrap_or_default();
        // Room sockets.
        if let Some(r) = &rules.room_sockets
            && !r.skip_rooms.iter().any(|n| n.eq_ignore_ascii_case(name.trim()))
        {
            for wid in &room.walls {
                let Some(wall) = doc.walls.get(wid) else { continue };
                let Some(f) = WallFrame::of(&doc, wall) else {
                    continue;
                };
                let Some(side) = side_into(&f, &room.floor, f.len / 2.0) else {
                    continue;
                };
                let usable = f.len - 2.0 * (f.half + 300.0);
                if usable <= 0.0 {
                    continue;
                }
                let n = ((usable / r.every.max(600) as f64).floor() as i64 + 1).max(1);
                for k in 0..n {
                    let along = f.half + 300.0 + usable * (k as f64 + 0.5) / n as f64;
                    let off = along.round() as Mm;
                    // Keep sockets in one room apart (walls meeting at a corner, a wall in pieces).
                    let at = f.a + f.u * along;
                    let apart = (r.every as f64 / 2.0).max(900.0);
                    let crowded = plan.scratch.document().electrical.values().any(|e| {
                        !e.kind.on_ceiling()
                            && e.kind != ElectricalKind::Switch
                            && pw_topology::placement::electrical_position(plan.scratch.document(), e)
                                .is_some_and(|(p, _, facing)| {
                                    // In this room: a step out from its face lands inside.
                                    let into = facing.map_or(p, |n| p + n * 150.0);
                                    point_in_polygon(into, &room.floor) && (p - at).length() < apart
                                })
                    });
                    if crowded {
                        continue;
                    }
                    if wall_free_at(
                        plan.scratch.document(),
                        wid,
                        side,
                        off,
                        r.height,
                        r.clear_of_openings,
                    ) {
                        plan.try_step(
                            "electrical.add",
                            json!({ "kind": socket_kind(r.double), "wall": wid, "side": side_word(side), "offset": off, "height": r.height, "circuit": r.circuit }),
                        );
                    }
                }
            }
        }
        // Lights already in this room.
        let mut lights: Vec<String> = plan
            .scratch
            .document()
            .electrical
            .values()
            .filter(|e| e.kind.on_ceiling())
            .filter(|e| {
                pw_topology::placement::electrical_position(plan.scratch.document(), e)
                    .is_some_and(|(at, _, _)| point_in_polygon(at, &room.floor))
            })
            .map(|e| e.id.clone())
            .collect();
        if let Some(r) = &rules.room_lights
            && lights.is_empty()
        {
            let n = (room.area_m2() / r.m2_per_light.max(1.0)).ceil().max(1.0) as usize;
            // Along the room's longer side, through its middle.
            let (mut lo, mut hi) = (Vec2::new(f64::MAX, f64::MAX), Vec2::new(f64::MIN, f64::MIN));
            for q in &room.floor {
                lo = Vec2::new(lo.x.min(q.x), lo.y.min(q.y));
                hi = Vec2::new(hi.x.max(q.x), hi.y.max(q.y));
            }
            let centre = if point_in_polygon(pw_geom::centroid(&room.floor), &room.floor) {
                pw_geom::centroid(&room.floor)
            } else {
                room.label_at
            };
            let wide = hi.x - lo.x >= hi.y - lo.y;
            for k in 0..n {
                let t = (k as f64 + 0.5) / n as f64;
                let at = if n == 1 {
                    centre
                } else if wide {
                    Vec2::new(lo.x + (hi.x - lo.x) * t, centre.y)
                } else {
                    Vec2::new(centre.x, lo.y + (hi.y - lo.y) * t)
                };
                if !point_in_polygon(at, &room.floor) {
                    continue;
                }
                let kind = if r.spotlights { "spotlight" } else { "light" };
                if let Some(v) = plan.try_step(
                    "electrical.add",
                    json!({ "kind": kind, "at": [at.x.round() as i64, at.y.round() as i64], "circuit": r.circuit }),
                ) && let Some(id) = v.get("point").and_then(Value::as_str)
                {
                    lights.push(id.to_owned());
                }
            }
        }
        // A switch by the door, unless one already works these lights.
        if let Some(r) = &rules.door_switches
            && !lights.is_empty()
        {
            let switched =
                plan.scratch.document().electrical.values().any(|e| {
                    e.kind == ElectricalKind::Switch && e.controls.iter().any(|c| lights.contains(c))
                });
            if switched {
                continue;
            }
            let mut placed = false;
            for o in doc.openings.values().filter(|o| o.kind == OpeningKind::Door) {
                if placed || !room.walls.contains(&o.wall_id) {
                    continue;
                }
                let Some(wall) = doc.walls.get(&o.wall_id) else {
                    continue;
                };
                let Some(f) = WallFrame::of(&doc, wall) else {
                    continue;
                };
                let Some(side) = side_into(&f, &room.floor, o.offset as f64) else {
                    continue;
                };
                // Latch side first (away from the hinge), then the other.
                let toward_b = o.hinge == pw_doc::End::A;
                let reach = o.width / 2 + r.from_opening;
                let tries = if toward_b {
                    [o.offset + reach, o.offset - reach]
                } else {
                    [o.offset - reach, o.offset + reach]
                };
                for off in tries {
                    if off < 100 || off as f64 > f.len - 100.0 {
                        continue;
                    }
                    if !wall_free_at(plan.scratch.document(), &o.wall_id, side, off, r.height, 0) {
                        continue;
                    }
                    let Some(v) = plan.try_step(
                        "electrical.add",
                        json!({ "kind": "switch", "wall": o.wall_id, "side": side_word(side), "offset": off, "height": r.height, "circuit": r.circuit }),
                    ) else {
                        continue;
                    };
                    if let Some(id) = v.get("point").and_then(Value::as_str) {
                        plan.try_step("electrical.link", json!({ "switch": id, "lights": lights }));
                    }
                    placed = true;
                    break;
                }
            }
            if !placed {
                plan.notes.push(format!(
                    "{}: no door with room for a switch",
                    if name.is_empty() { "a room" } else { name.as_str() }
                ));
            }
        }
    }
    let steps: Vec<Value> = plan
        .steps
        .iter()
        .map(|(c, p)| json!({ "cmd": c, "params": p }))
        .collect();
    Ok(json!({
        "steps": steps,
        "summary": crate::batch::summary(&doc, plan.scratch.document()),
        "notes": plan.notes,
        "rules": rules,
    }))
}

fn side_word(s: Side) -> &'static str {
    match s {
        Side::Positive => "positive",
        Side::Negative => "negative",
    }
}
