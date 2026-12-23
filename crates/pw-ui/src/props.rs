//! The properties panel: what is selected and its values, each change sent as a command.

use egui::{Id, RichText, Ui};
use pw_doc::{End, OpeningKind, Side, WALL_HEIGHT, WALL_THICKNESS};
use pw_engine::Session;
use pw_geom::{format_mm, round_mm};
use serde_json::json;

use crate::editor::{Editor, Selection};
use crate::theme::{self, TOKENS};
use crate::widgets::{mm_field, text_field};

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(text).family(theme::strong()).size(14.0));
    ui.add_space(4.0);
}

fn value(ui: &mut Ui, text: String) {
    ui.label(RichText::new(text).family(theme::numbers()));
}

pub fn panel(ui: &mut Ui, session: &mut Session, ed: &mut Editor) {
    match ed.selection.clone() {
        Selection::None => design(ui, session, ed),
        Selection::Wall(id) => wall(ui, session, ed, &id),
        Selection::Opening(id) => opening(ui, session, ed, &id),
        Selection::Vertex(id) => vertex(ui, session, ed, &id),
        Selection::Room(_) => room(ui, session, ed),
    }
}

fn grid(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([10.0, 8.0])
        .show(ui, add);
}

fn design(ui: &mut Ui, session: &mut Session, ed: &mut Editor) {
    heading(ui, "Design");
    let m = session.document().meta.clone();
    let mut cmds: Vec<(&str, serde_json::Value)> = Vec::new();
    grid(ui, "design-props", |ui| {
        ui.label("Grid");
        ui.horizontal(|ui| {
            if let Some(v) = mm_field(ui, Id::unique("grid"), m.grid_size, 10..=1000, "Grid size") {
                cmds.push(("doc.setGrid", json!({ "size": v })));
            }
        });
        ui.end_row();
        ui.label("New wall thickness");
        ui.horizontal(|ui| {
            if let Some(v) = mm_field(
                ui,
                Id::unique("def-t"),
                m.default_wall_thickness,
                WALL_THICKNESS,
                "Thickness for new walls",
            ) {
                cmds.push(("doc.setDefaults", json!({ "thickness": v })));
            }
        });
        ui.end_row();
        ui.label("New wall height");
        ui.horizontal(|ui| {
            if let Some(v) = mm_field(
                ui,
                Id::unique("def-h"),
                m.default_wall_height,
                WALL_HEIGHT,
                "Height for new walls",
            ) {
                cmds.push(("doc.setDefaults", json!({ "height": v })));
            }
        });
        ui.end_row();
    });
    for (id, p) in cmds {
        ed.run(session, id, p);
    }

    heading(ui, "Rooms");
    let rooms: Vec<(String, f64, pw_geom::PointMm, bool)> = ed
        .rooms()
        .iter()
        .map(|r| {
            (
                r.name.clone().unwrap_or_else(|| "Room (unnamed)".into()),
                r.area_m2(),
                r.label_at.round_mm(),
                r.name.is_some(),
            )
        })
        .collect();
    if rooms.is_empty() {
        ui.label(RichText::new("No rooms yet. Close a ring of walls with the Wall tool (W) and the room appears here with its floor area.").color(TOKENS.ink_muted));
    } else {
        let total: f64 = rooms.iter().map(|r| r.1).sum();
        for (name, area, at, named) in rooms {
            ui.horizontal(|ui| {
                let text = RichText::new(name);
                let text = if named { text } else { text.color(TOKENS.ink_muted) };
                if ui.link(text).on_hover_text("Select this room").clicked() {
                    ed.selection = Selection::Room(at);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    value(ui, format!("{area:.2} m²"))
                });
            });
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Total floor").family(theme::strong()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                value(ui, format!("{total:.2} m²"))
            });
        });
    }
    let d = session.document();
    ui.add_space(10.0);
    ui.label(
        RichText::new(format!(
            "{} walls · {} doors and windows",
            d.walls.len(),
            d.openings.len()
        ))
        .color(TOKENS.ink_muted),
    );
}

fn wall(ui: &mut Ui, session: &mut Session, ed: &mut Editor, id: &str) {
    let d = session.document();
    let Some(w) = d.walls.get(id).cloned() else { return };
    let len = round_mm(d.wall_length(&w));
    let ang = d
        .wall_ends(&w)
        .map(|(a, b)| {
            ((a.y - b.y) as f64)
                .atan2((b.x - a.x) as f64)
                .to_degrees()
                .rem_euclid(360.0)
        })
        .unwrap_or(0.0);
    heading(ui, &format!("Wall {id}"));
    let mut cmds: Vec<(&str, serde_json::Value)> = Vec::new();
    grid(ui, "wall-props", |ui| {
        ui.label("Length");
        ui.horizontal(|ui| {
            if let Some(v) = mm_field(
                ui,
                Id::unique(("len", id)),
                len,
                pw_doc::MIN_WALL_LENGTH..=200_000,
                "Length (end b moves)",
            ) {
                cmds.push(("wall.setLength", json!({ "wall": id, "length": v })));
            }
        });
        ui.end_row();
        ui.label("Thickness");
        ui.horizontal(|ui| {
            if let Some(v) = mm_field(
                ui,
                Id::unique(("thk", id)),
                w.thickness,
                WALL_THICKNESS,
                "Thickness",
            ) {
                cmds.push(("wall.setThickness", json!({ "wall": id, "thickness": v })));
            }
        });
        ui.end_row();
        ui.label("Height");
        ui.horizontal(|ui| {
            if let Some(v) = mm_field(ui, Id::unique(("hgt", id)), w.height, WALL_HEIGHT, "Height") {
                cmds.push(("wall.setHeight", json!({ "wall": id, "height": v })));
            }
        });
        ui.end_row();
        ui.label("Angle");
        value(ui, format!("{ang:.1}°"));
        ui.end_row();
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui
            .button("Split in half")
            .on_hover_text("Adds a corner in the middle of this wall")
            .clicked()
        {
            cmds.push(("wall.split", json!({ "wall": id, "offset": len / 2 })));
        }
        if ui
            .button("Delete")
            .on_hover_text("Delete (Del) removes the wall and its doors and windows")
            .clicked()
        {
            cmds.push(("wall.delete", json!({ "wall": id })));
        }
    });
    for (cid, p) in cmds {
        ed.run(session, cid, p);
    }
    ui.add_space(8.0);
    ui.label(
        RichText::new("Tip: double-click the wall, or click its length on the plan, to type a new length.")
            .color(TOKENS.ink_muted),
    );
}

fn opening(ui: &mut Ui, session: &mut Session, ed: &mut Editor, id: &str) {
    let d = session.document();
    let Some(o) = d.openings.get(id).cloned() else {
        return;
    };
    let wall_len = d.walls.get(&o.wall_id).map_or(0, |w| round_mm(d.wall_length(w)));
    let is_door = o.kind == OpeningKind::Door;
    heading(ui, &format!("{} {id}", if is_door { "Door" } else { "Window" }));
    let mut cmds: Vec<serde_json::Value> = Vec::new();
    let mut delete = false;
    grid(ui, "opening-props", |ui| {
        ui.label("Kind");
        ui.horizontal(|ui| {
            for (k, label) in [(OpeningKind::Door, "Door"), (OpeningKind::Window, "Window")] {
                if ui.selectable_label(o.kind == k, label).clicked() && o.kind != k {
                    cmds.push(json!({ "kind": if k == OpeningKind::Door { "door" } else { "window" } }));
                }
            }
        });
        ui.end_row();
        ui.label("Width");
        ui.horizontal(|ui| {
            if let Some(v) = mm_field(ui, Id::unique(("ow", id)), o.width, 100..=6000, "Width") {
                cmds.push(json!({ "width": v }));
            }
        });
        ui.end_row();
        ui.label("Height");
        ui.horizontal(|ui| {
            if let Some(v) = mm_field(ui, Id::unique(("oh", id)), o.height, 100..=6000, "Height") {
                cmds.push(json!({ "height": v }));
            }
        });
        ui.end_row();
        ui.label("Sill");
        if is_door {
            ui.label(RichText::new("0 mm (doors start at the floor)").color(TOKENS.ink_muted));
        } else {
            ui.horizontal(|ui| {
                if let Some(v) = mm_field(ui, Id::unique(("os", id)), o.sill_height, 0..=5000, "Sill height")
                {
                    cmds.push(json!({ "sillHeight": v }));
                }
            });
        }
        ui.end_row();
        ui.label("From end a");
        ui.horizontal(|ui| {
            let left = o.offset - o.width / 2;
            if let Some(v) = mm_field(
                ui,
                Id::unique(("oa", id)),
                left,
                0..=wall_len,
                "Distance from wall end a to the near edge",
            ) {
                cmds.push(json!({ "offset": v + o.width / 2 }));
            }
        });
        ui.end_row();
        ui.label("From end b");
        ui.horizontal(|ui| {
            let right = wall_len - (o.offset + o.width / 2);
            if let Some(v) = mm_field(
                ui,
                Id::unique(("ob", id)),
                right,
                0..=wall_len,
                "Distance from wall end b to the near edge",
            ) {
                cmds.push(json!({ "offset": wall_len - v - o.width / 2 }));
            }
        });
        ui.end_row();
        if is_door {
            ui.label("Hinge");
            ui.horizontal(|ui| {
                for (e, label) in [(End::A, "End a"), (End::B, "End b")] {
                    if ui.selectable_label(o.hinge == e, label).clicked() && o.hinge != e {
                        cmds.push(json!({ "hinge": if e == End::A { "a" } else { "b" } }));
                    }
                }
            });
            ui.end_row();
            ui.label("Opens");
            if ui.button("Flip side").clicked() {
                cmds.push(
                    json!({ "swing": if o.swing == Side::Positive { "negative" } else { "positive" } }),
                );
            }
            ui.end_row();
        }
    });
    ui.add_space(8.0);
    if ui.button("Delete").clicked() {
        delete = true;
    }
    for mut p in cmds {
        p["opening"] = json!(id);
        ed.run(session, "opening.update", p);
    }
    if delete {
        ed.delete_selection(session);
    }
    ui.add_space(8.0);
    ui.label(
        RichText::new(format!("On wall {} ({}).", o.wall_id, format_mm(wall_len))).color(TOKENS.ink_muted),
    );
}

fn vertex(ui: &mut Ui, session: &mut Session, ed: &mut Editor, id: &str) {
    let d = session.document();
    let Some(v) = d.vertices.get(id).cloned() else {
        return;
    };
    let walls = pw_topology::walls_at(d, id).len();
    heading(ui, &format!("Corner {id}"));
    let mut to = None;
    grid(ui, "vertex-props", |ui| {
        ui.label("x");
        ui.horizontal(|ui| {
            if let Some(x) = mm_field(ui, Id::unique(("vx", id)), v.x, -1_000_000..=1_000_000, "x") {
                to = Some([x, v.y]);
            }
        });
        ui.end_row();
        ui.label("y");
        ui.horizontal(|ui| {
            if let Some(y) = mm_field(ui, Id::unique(("vy", id)), v.y, -1_000_000..=1_000_000, "y") {
                to = Some([v.x, y]);
            }
        });
        ui.end_row();
        ui.label("Walls here");
        value(ui, walls.to_string());
        ui.end_row();
    });
    if let Some(to) = to
        && let Some(r) = ed.run(session, "vertex.move", json!({ "vertex": id, "to": to }))
        && let Some(nv) = r["vertex"].as_str()
    {
        ed.selection = Selection::Vertex(nv.to_owned());
    }
}

fn room(ui: &mut Ui, session: &mut Session, ed: &mut Editor) {
    let Some(r) = ed.selected_room().cloned() else {
        return;
    };
    heading(ui, "Room");
    let mut rename = None;
    grid(ui, "room-props", |ui| {
        ui.label("Name");
        rename = text_field(
            ui,
            Id::unique(("room-name", &r.key)),
            r.name.as_deref().unwrap_or(""),
            150.0,
            "for example Kitchen",
        );
        ui.end_row();
        ui.label("Floor area");
        value(ui, format!("{:.2} m²", r.area_m2()));
        ui.end_row();
        let perim: f64 = (0..r.floor.len())
            .map(|i| (r.floor[(i + 1) % r.floor.len()] - r.floor[i]).length())
            .sum();
        ui.label("Perimeter");
        value(ui, format!("{:.2} m", perim / 1000.0));
        ui.end_row();
        ui.label("Walls");
        value(ui, r.walls.len().to_string());
        ui.end_row();
    });
    if let Some(name) = rename {
        let at = r.label_at.round_mm();
        ed.run(session, "room.name", json!({ "at": [at.x, at.y], "name": name }));
    }
    ui.add_space(8.0);
    ui.label(RichText::new("Areas are measured to the inside faces of the walls.").color(TOKENS.ink_muted));
}
