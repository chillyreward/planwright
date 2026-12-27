//! The properties panel: what is selected and its values, each change sent as a command.

use egui::{Id, RichText, Ui};
use pw_doc::{
    CabinetKind, ElectricalKind, End, FurnitureKind, ItemKind, MaterialUse, OpeningKind, Side, WALL_HEIGHT,
    WALL_THICKNESS,
};
use pw_engine::Session;
use pw_geom::{format_mm, round_mm};
use serde_json::json;

use crate::editor::{Editor, Selection, Tool};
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
    if matches!(ed.tool, Tool::Cabinet | Tool::Furniture | Tool::Electrical) {
        catalog(ui, session, ed);
        ui.separator();
    }
    match ed.selection.clone() {
        Selection::None => design(ui, session, ed),
        Selection::Wall(id) => {
            wall(ui, session, ed, &id);
            wall_cabinets(ui, session, ed, &id);
        }
        Selection::Opening(id) => opening(ui, session, ed, &id),
        Selection::Vertex(id) => vertex(ui, session, ed, &id),
        Selection::Room(_) => room(ui, session, ed),
        Selection::Item(id) => item(ui, session, ed, &id),
        Selection::Point(id) => point(ui, session, ed, &id),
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
    materials(ui, session, ed);
    let d = session.document();
    ui.add_space(10.0);
    ui.label(
        RichText::new(format!(
            "{} walls · {} doors and windows · {} cabinets and furniture · {} electrical points",
            d.walls.len(),
            d.openings.len(),
            d.items.len(),
            d.electrical.len()
        ))
        .color(TOKENS.ink_muted),
    );
}

/// This design's own materials: name, colour, an optional picture and how big one tile of it is.
fn materials(ui: &mut Ui, session: &mut Session, ed: &mut Editor) {
    heading(ui, "Materials");
    let mats: Vec<pw_doc::MaterialDef> = session.document().materials.values().cloned().collect();
    let mut cmds: Vec<(&str, serde_json::Value)> = Vec::new();
    if mats.is_empty() {
        ui.label(
            RichText::new("Built-in boards, worktops and floors are always there. Add your own to give a colour a name, or a picture of the real thing.")
                .color(TOKENS.ink_muted),
        );
    }
    for m in &mats {
        ui.push_id(("material", &m.id), |ui| {
            ui.horizontal(|ui| {
                if let Some([r, g, b]) = pw_doc::parse_color(&m.color) {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(rect, 3.0, egui::Color32::from_rgb(r, g, b));
                    ui.painter().rect_stroke(
                        rect,
                        3.0,
                        egui::Stroke::new(1.0, TOKENS.border),
                        egui::StrokeKind::Inside,
                    );
                }
                if let Some(name) = text_field(ui, Id::unique(("mat-name", &m.id)), &m.name, 150.0, "Name") {
                    cmds.push(("material.update", json!({ "material": m.id, "name": name })));
                }
                value(ui, m.id.clone());
            });
            ui.horizontal(|ui| {
                ui.label("Colour");
                if let Some(c) = text_field(ui, Id::unique(("mat-colour", &m.id)), &m.color, 72.0, "#RRGGBB")
                {
                    cmds.push(("material.update", json!({ "material": m.id, "color": c })));
                }
                ui.label(RichText::new(m.used_for.word()).color(TOKENS.ink_muted));
            });
            ui.horizontal_wrapped(|ui| {
                let label = if m.texture.is_some() {
                    "Change picture…"
                } else {
                    "Add picture…"
                };
                if ui
                    .button(label)
                    .on_hover_text("A PNG or JPEG photo of the material, repeated across surfaces")
                    .clicked()
                {
                    ed.texture_request = Some(m.id.clone());
                }
                if m.texture.is_some() && ui.button("Remove picture").clicked() {
                    cmds.push(("material.update", json!({ "material": m.id, "texture": null })));
                }
            });
            if let Some(t) = &m.texture {
                let range = pw_doc::texture::TILE_RANGE.0..=pw_doc::texture::TILE_RANGE.1;
                grid(ui, &format!("tile-{}", m.id), |ui| {
                    ui.label("Tile width");
                    ui.horizontal(|ui| {
                        if let Some(w) = mm_field(
                            ui,
                            Id::unique(("tile-w", &m.id)),
                            t.size[0],
                            range.clone(),
                            "Width one copy of the picture covers",
                        ) {
                            cmds.push((
                                "material.update",
                                json!({ "material": m.id, "texture": { "size": [w, t.size[1]] } }),
                            ));
                        }
                    });
                    ui.end_row();
                    ui.label("Tile height");
                    ui.horizontal(|ui| {
                        if let Some(h) = mm_field(
                            ui,
                            Id::unique(("tile-h", &m.id)),
                            t.size[1],
                            range.clone(),
                            "Height one copy of the picture covers",
                        ) {
                            cmds.push((
                                "material.update",
                                json!({ "material": m.id, "texture": { "size": [t.size[0], h] } }),
                            ));
                        }
                    });
                    ui.end_row();
                });
                ui.label(
                    RichText::new("The picture's width runs with the board's grain.").color(TOKENS.ink_muted),
                );
            }
            ui.add_space(6.0);
        });
    }
    ui.horizontal_wrapped(|ui| {
        for (word, use_id, colour) in [
            ("board", "board", "#D8D2C4"),
            ("worktop", "worktop", "#B9A58A"),
            ("floor", "floor", "#C9B79A"),
        ] {
            if ui
                .button(format!("+ {word}"))
                .on_hover_text(format!("Add a {word} material to this design"))
                .clicked()
            {
                cmds.push((
                    "material.add",
                    json!({ "name": format!("New {word}"), "usedFor": use_id, "color": colour }),
                ));
            }
        }
    });
    for (id, p) in cmds {
        ed.run(session, id, p);
    }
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
    let floor = r
        .label_id
        .as_ref()
        .and_then(|l| session.document().room_labels.get(l))
        .and_then(|l| l.floor.clone());
    ui.add_space(4.0);
    room_floor(ui, session, ed, r.label_at.round_mm(), floor);
    ui.add_space(8.0);
    ui.label(RichText::new("Areas are measured to the inside faces of the walls.").color(TOKENS.ink_muted));
}

/// A small number field (counts: doors, drawers, shelves).
fn count_field(ui: &mut Ui, id: Id, value: u8, label: &str) -> Option<u8> {
    let mut v = value;
    let r = ui
        .push_id(id, |ui| ui.add(egui::DragValue::new(&mut v).range(0..=8)))
        .inner
        .on_hover_text(label);
    (r.changed() && v != value).then_some(v)
}

/// A material picker: built-in and this design's materials for one use.
fn material_pick(
    ui: &mut Ui,
    session: &Session,
    id: Id,
    current: &str,
    uses: &[MaterialUse],
) -> Option<String> {
    let d = session.document();
    let name = d.material_name(current).unwrap_or_else(|| current.to_owned());
    let mut out = None;
    egui::ComboBox::from_id_salt(id)
        .selected_text(name)
        .width(150.0)
        .show_ui(ui, |ui| {
            for (mid, mname, u) in d.all_materials() {
                if uses.contains(&u) && ui.selectable_label(mid == current, mname).clicked() && mid != current
                {
                    out = Some(mid);
                }
            }
        });
    out
}

/// While a placing tool is on: what it will place next.
pub fn catalog(ui: &mut Ui, session: &mut Session, ed: &mut Editor) {
    let c = &mut ed.catalog;
    match ed.tool {
        Tool::Cabinet => {
            heading(ui, "Place a cabinet");
            grid(ui, "cat-cab", |ui| {
                ui.label("Type");
                egui::ComboBox::from_id_salt("cat-kind")
                    .selected_text(c.cabinet.word())
                    .show_ui(ui, |ui| {
                        for k in CabinetKind::ALL {
                            if ui.selectable_label(c.cabinet == k, k.word()).clicked() {
                                c.cabinet = k;
                                c.width = match k {
                                    CabinetKind::Corner => 1000,
                                    CabinetKind::Filler => 50,
                                    _ => c.width.clamp(300, 1000),
                                };
                            }
                        }
                    });
                ui.end_row();
                ui.label("Width");
                ui.horizontal(|ui| {
                    if let Some(v) = mm_field(
                        ui,
                        Id::unique("cat-w"),
                        c.width,
                        10..=1500,
                        "Width of the next cabinet",
                    ) {
                        c.width = v;
                    }
                });
                ui.end_row();
                ui.label("Fronts");
                if let Some(m) = material_pick(
                    ui,
                    session,
                    Id::unique("cat-front"),
                    &c.front_material,
                    &[MaterialUse::Board],
                ) {
                    c.front_material = m;
                }
                ui.end_row();
            });
            ui.horizontal_wrapped(|ui| {
                for w in [300, 400, 450, 500, 600, 800, 1000] {
                    if ui
                        .selectable_label(
                            c.width == w,
                            RichText::new(w.to_string()).family(theme::numbers()),
                        )
                        .clicked()
                    {
                        c.width = w;
                    }
                }
            });
            ui.add_space(6.0);
            ui.label(RichText::new("Click along a wall, on the side the cabinet stands. It snaps to wall ends, openings and its neighbours. Select a wall to fill it with cabinets in one go.").color(TOKENS.ink_muted));
        }
        Tool::Furniture => {
            heading(ui, "Place furniture");
            grid(ui, "cat-fur", |ui| {
                ui.label("Piece");
                egui::ComboBox::from_id_salt("cat-fkind")
                    .selected_text(c.furniture.word())
                    .show_ui(ui, |ui| {
                        for k in FurnitureKind::ALL {
                            if ui.selectable_label(c.furniture == k, k.word()).clicked() {
                                c.furniture = k;
                            }
                        }
                    });
                ui.end_row();
                ui.label("Turn");
                ui.horizontal(|ui| {
                    for r in [0, 90, 180, 270] {
                        if ui
                            .selectable_label(
                                c.rotation == r,
                                RichText::new(format!("{r}°")).family(theme::numbers()),
                            )
                            .clicked()
                        {
                            c.rotation = r;
                        }
                    }
                });
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Sizes are typical; select the piece after placing it to type its own. [ and ] turn it.",
                )
                .color(TOKENS.ink_muted),
            );
        }
        Tool::Electrical => {
            heading(ui, "Place an electrical point");
            grid(ui, "cat-el", |ui| {
                ui.label("Point");
                egui::ComboBox::from_id_salt("cat-ekind")
                    .selected_text(c.electrical.word())
                    .show_ui(ui, |ui| {
                        for k in ElectricalKind::ALL {
                            if ui.selectable_label(c.electrical == k, k.word()).clicked() {
                                c.electrical = k;
                            }
                        }
                    });
                ui.end_row();
                ui.label("Circuit");
                if let Some(t) = text_field(ui, Id::unique("cat-circ"), &c.circuit, 150.0, "for example C1") {
                    c.circuit = t;
                }
                ui.end_row();
            });
            ui.add_space(6.0);
            let how = if c.electrical.on_ceiling() {
                "Click anywhere in a room to place the light."
            } else {
                "Click near a wall, on the side it goes. It sits at the usual height; select it to change that."
            };
            ui.label(RichText::new(how).color(TOKENS.ink_muted));
            if !ed.show_electrical {
                ed.show_electrical = true;
                ed.invalidate();
            }
        }
        _ => {}
    }
}

fn item(ui: &mut Ui, session: &mut Session, ed: &mut Editor, id: &str) {
    let d = session.document();
    let Some(it) = d.items.get(id).cloned() else {
        return;
    };
    heading(ui, &format!("{} {id}", capitalise(&it.word())));
    let mut cmds: Vec<(&str, serde_json::Value)> = Vec::new();
    let upd = |p: serde_json::Value| {
        let mut p = p;
        p["item"] = json!(id);
        ("item.update", p)
    };
    grid(ui, "item-props", |ui| {
        let mut mm_row =
            |ui: &mut Ui, label: &str, key: &str, v: i64, range: std::ops::RangeInclusive<i64>| {
                ui.label(label);
                ui.horizontal(|ui| {
                    if let Some(n) = mm_field(ui, Id::unique((key, id)), v, range, label) {
                        cmds.push(upd(json!({ key: n })));
                    }
                });
                ui.end_row();
            };
        match &it.kind {
            ItemKind::Cabinet(c) => {
                mm_row(ui, "Width", "width", c.width, 10..=1500);
                mm_row(ui, "Height", "height", c.height, 150..=2700);
                mm_row(ui, "Depth", "depth", c.depth, 100..=900);
                if c.kind != CabinetKind::Wall {
                    mm_row(ui, "Plinth", "plinth", c.plinth, 0..=250);
                }
                if c.kind == CabinetKind::Corner {
                    mm_row(ui, "Blind part", "blind", c.blind, 0..=1200);
                }
                if c.kind != CabinetKind::Filler {
                    for (label, key, v) in [
                        ("Doors", "doors", c.doors),
                        ("Drawers", "drawers", c.drawers),
                        ("Shelves", "shelves", c.shelves),
                    ] {
                        ui.label(label);
                        if let Some(n) = count_field(ui, Id::unique((key, id)), v, label) {
                            cmds.push(upd(json!({ key: n })));
                        }
                        ui.end_row();
                    }
                }
                ui.label("Fronts");
                if let Some(m) = material_pick(
                    ui,
                    session,
                    Id::unique(("front", id)),
                    &c.front_material,
                    &[MaterialUse::Board],
                ) {
                    cmds.push(upd(json!({ "frontMaterial": m })));
                }
                ui.end_row();
                ui.label("Carcass");
                if let Some(m) = material_pick(
                    ui,
                    session,
                    Id::unique(("carcass", id)),
                    &c.carcass_material,
                    &[MaterialUse::Board],
                ) {
                    cmds.push(upd(json!({ "carcassMaterial": m })));
                }
                ui.end_row();
                ui.label("Boards");
                value(ui, format!("{} mm, back {} mm", c.board, c.back));
                ui.end_row();
            }
            ItemKind::Worktop(w) => {
                mm_row(ui, "Length", "width", w.length, 100..=6000);
                mm_row(ui, "Depth", "depth", w.depth, 200..=1500);
                mm_row(ui, "Thickness", "thickness", w.thickness, 10..=100);
                ui.label("Material");
                if let Some(m) = material_pick(
                    ui,
                    session,
                    Id::unique(("wt", id)),
                    &w.material,
                    &[MaterialUse::Worktop],
                ) {
                    cmds.push(upd(json!({ "material": m })));
                }
                ui.end_row();
            }
            ItemKind::Furniture(f) => {
                mm_row(ui, "Width", "width", f.width, 50..=6000);
                mm_row(ui, "Depth", "depth", f.depth, 50..=6000);
                mm_row(ui, "Height", "height", f.height, 50..=6000);
                ui.label("Material");
                if let Some(m) = material_pick(
                    ui,
                    session,
                    Id::unique(("fm", id)),
                    &f.material,
                    &[MaterialUse::Furniture, MaterialUse::Board],
                ) {
                    cmds.push(upd(json!({ "material": m })));
                }
                ui.end_row();
            }
        }
        match &it.mount {
            pw_doc::Mount::Wall {
                offset, elevation, ..
            } => {
                ui.label("From end a");
                ui.horizontal(|ui| {
                    if let Some(n) = mm_field(
                        ui,
                        Id::unique(("off", id)),
                        *offset,
                        0..=200_000,
                        "Distance along the wall from end a",
                    ) {
                        cmds.push(("item.move", json!({ "item": id, "offset": n })));
                    }
                });
                ui.end_row();
                ui.label("Off the floor");
                ui.horizontal(|ui| {
                    if let Some(n) = mm_field(
                        ui,
                        Id::unique(("elev", id)),
                        *elevation,
                        0..=5000,
                        "Height of its underside above the floor",
                    ) {
                        cmds.push(("item.move", json!({ "item": id, "elevation": n })));
                    }
                });
                ui.end_row();
            }
            pw_doc::Mount::Floor { rotation, .. } => {
                ui.label("Turn");
                ui.horizontal(|ui| {
                    for r in [0, 90, 180, 270] {
                        if ui
                            .selectable_label(
                                *rotation == r,
                                RichText::new(format!("{r}°")).family(theme::numbers()),
                            )
                            .clicked()
                        {
                            cmds.push(("item.move", json!({ "item": id, "rotation": r })));
                        }
                    }
                });
                ui.end_row();
            }
        }
    });
    if let ItemKind::Cabinet(_) = it.kind {
        let parts = pw_parametric::parts(&it);
        ui.add_space(6.0);
        egui::CollapsingHeader::new(format!("Panels ({})", parts.len()))
            .id_salt(("panels", id))
            .show(ui, |ui| {
                egui::Grid::new(("parts", id)).num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                    for p in &parts {
                        ui.label(&p.name);
                        value(ui, format!("{} × {} × {}", p.length, p.width, p.thickness));
                        ui.end_row();
                    }
                });
                let holes: usize = parts.iter().map(|p| p.holes.len()).sum();
                let hinges = parts
                    .iter()
                    .flat_map(|p| &p.holes)
                    .filter(|h| h.purpose == pw_parametric::HolePurpose::HingeCup)
                    .count();
                ui.label(
                    RichText::new(format!(
                        "Length runs with the grain. {holes} holes drilled ({hinges} hinges). Drawer boxes are sized for ball-bearing side-mount runners."
                    ))
                    .color(TOKENS.ink_muted),
                );
            });
    }
    if let ItemKind::Worktop(w) = &it.kind {
        heading(ui, "Cut-outs");
        if w.cutouts.is_empty() {
            ui.label(
                RichText::new("None. Use the sink's or hob's own cut-out template for the size.")
                    .color(TOKENS.ink_muted),
            );
        }
        for (k, c) in w.cutouts.iter().enumerate() {
            ui.label(RichText::new(format!("{} {}", c.kind.word(), k + 1)).family(theme::strong()));
            grid(ui, &format!("cutout-{id}-{k}"), |ui| {
                let lim = pw_doc::items::limits::CUTOUT_SIZE;
                for (label, key, v, range) in [
                    ("From left end", "x", c.x, 0..=w.length),
                    ("From back edge", "y", c.y, 0..=w.depth),
                    ("Width", "width", c.width, lim.clone()),
                    ("Depth", "depth", c.depth, lim.clone()),
                ] {
                    ui.label(label);
                    ui.horizontal(|ui| {
                        if let Some(n) = mm_field(ui, Id::unique(("co", id, k, key)), v, range, label) {
                            cmds.push(("worktop.updateCutout", json!({ "item": id, "index": k, key: n })));
                        }
                    });
                    ui.end_row();
                }
            });
            if ui
                .small_button(format!("Remove {}", c.kind.word().to_lowercase()))
                .clicked()
            {
                cmds.push(("worktop.deleteCutout", json!({ "item": id, "index": k })));
            }
        }
        ui.horizontal(|ui| {
            // Starting sizes only; the designer types the template's own.
            if ui.button("+ Sink").on_hover_text("A 760 × 440 mm hole, centred; change it to the sink's template").clicked() {
                cmds.push((
                    "worktop.addCutout",
                    json!({ "item": id, "kind": "sink", "width": 760.min(w.length - 80), "depth": 440.min(w.depth - 80) }),
                ));
            }
            if ui.button("+ Hob").on_hover_text("A 560 × 490 mm hole, centred; change it to the hob's template").clicked() {
                cmds.push((
                    "worktop.addCutout",
                    json!({ "item": id, "kind": "hob", "width": 560.min(w.length - 80), "depth": 490.min(w.depth - 80) }),
                ));
            }
        });
    }
    ui.add_space(8.0);
    if ui.button("Delete").on_hover_text("Delete (Del)").clicked() {
        cmds.push(("item.delete", json!({ "item": id })));
    }
    ui.label(
        RichText::new("A wider or narrower cabinet moves the units after it along the wall.")
            .color(TOKENS.ink_muted),
    );
    for (cid, p) in cmds {
        ed.run(session, cid, p);
    }
}

fn point(ui: &mut Ui, session: &mut Session, ed: &mut Editor, id: &str) {
    let d = session.document();
    let Some(e) = d.electrical.get(id).cloned() else {
        return;
    };
    heading(ui, &format!("{} {id}", capitalise(e.kind.word())));
    let lights: Vec<(String, String)> = d
        .electrical
        .values()
        .filter(|l| l.kind.on_ceiling())
        .map(|l| (l.id.clone(), format!("{} {}", l.kind.word(), l.id)))
        .collect();
    let mut cmds: Vec<(&str, serde_json::Value)> = Vec::new();
    grid(ui, "point-props", |ui| {
        ui.label("Circuit");
        if let Some(t) = text_field(ui, Id::unique(("circ", id)), &e.circuit, 150.0, "for example C1") {
            cmds.push(("electrical.update", json!({ "point": id, "circuit": t })));
        }
        ui.end_row();
        if let pw_doc::ElectricalMount::Wall { offset, height, .. } = &e.mount {
            ui.label("Height");
            ui.horizontal(|ui| {
                if let Some(n) = mm_field(
                    ui,
                    Id::unique(("eh", id)),
                    *height,
                    0..=6000,
                    "Height of its centre above the floor",
                ) {
                    cmds.push(("electrical.update", json!({ "point": id, "height": n })));
                }
            });
            ui.end_row();
            ui.label("From end a");
            ui.horizontal(|ui| {
                if let Some(n) = mm_field(
                    ui,
                    Id::unique(("eo", id)),
                    *offset,
                    0..=200_000,
                    "Distance along the wall from end a to its centre",
                ) {
                    cmds.push(("electrical.update", json!({ "point": id, "offset": n })));
                }
            });
            ui.end_row();
        }
    });
    if e.kind == ElectricalKind::Switch {
        heading(ui, "Turns on");
        if lights.is_empty() {
            ui.label(
                RichText::new("No lights yet. Place some with the Electrical tool (E).")
                    .color(TOKENS.ink_muted),
            );
        }
        for (lid, label) in lights {
            let mut on = e.controls.contains(&lid);
            if ui.checkbox(&mut on, label).changed() {
                let mut list: Vec<String> = e.controls.iter().filter(|c| **c != lid).cloned().collect();
                if on {
                    list.push(lid.clone());
                }
                cmds.push(("electrical.link", json!({ "switch": id, "lights": list })));
            }
        }
    }
    ui.add_space(8.0);
    if ui.button("Delete").on_hover_text("Delete (Del)").clicked() {
        cmds.push(("electrical.delete", json!({ "point": id })));
    }
    for (cid, p) in cmds {
        ed.run(session, cid, p);
    }
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// On a selected wall: fill either face with cabinets, or fit worktops.
fn wall_cabinets(ui: &mut Ui, session: &mut Session, ed: &mut Editor, id: &str) {
    let d = session.document();
    let Some(f) = d
        .walls
        .get(id)
        .and_then(|w| pw_topology::outline::WallFrame::of(d, w))
    else {
        return;
    };
    heading(ui, "Cabinets on this wall");
    let mut cmds: Vec<(&str, serde_json::Value)> = Vec::new();
    for (side, word) in [
        (pw_doc::Side::Positive, "positive"),
        (pw_doc::Side::Negative, "negative"),
    ] {
        let k = if side == pw_doc::Side::Positive { 1.0 } else { -1.0 };
        let probe = f.at(f.len / 2.0, k * (f.half + 300.0));
        let room = pw_topology::room_at(ed.rooms(), probe)
            .map(|r| r.name.clone().unwrap_or_else(|| "the room".into()));
        let Some(room) = room else { continue };
        ui.label(RichText::new(format!("Facing {room}")).family(theme::strong()));
        ui.horizontal_wrapped(|ui| {
            let front = ed.catalog.front_material.clone();
            if ui
                .button("Fill with base units")
                .on_hover_text("Standard widths across every free stretch, a filler for what is left")
                .clicked()
            {
                cmds.push((
                    "run.fill",
                    json!({ "wall": id, "side": word, "row": "base", "frontMaterial": front }),
                ));
            }
            if ui.button("Fill with wall units").clicked() {
                cmds.push((
                    "run.fill",
                    json!({ "wall": id, "side": word, "row": "wall", "frontMaterial": front }),
                ));
            }
            if ui
                .button("Fit worktop")
                .on_hover_text("Over every line of base units on this face")
                .clicked()
            {
                cmds.push(("worktop.fit", json!({ "wall": id, "side": word })));
            }
            if ui
                .button("Export elevation (SVG)")
                .on_hover_text("This face of the wall, with its cabinets, openings, points and dimensions")
                .clicked()
            {
                ed.export_request = Some(crate::editor::ExportRequest {
                    command: "export.elevation",
                    params: json!({ "wall": id, "side": word }),
                    name: format!("elevation {room} {id}"),
                    ext: "svg",
                    mime: "image/svg+xml",
                    key: "svg",
                });
            }
        });
        ui.add_space(4.0);
    }
    for (cid, p) in cmds {
        ed.run(session, cid, p);
    }
}

/// The floor finish of the selected room.
fn room_floor(
    ui: &mut Ui,
    session: &mut Session,
    ed: &mut Editor,
    at: pw_geom::PointMm,
    current: Option<String>,
) {
    ui.horizontal(|ui| {
        ui.label("Floor");
        let cur = current.clone().unwrap_or_default();
        let shown = if cur.is_empty() {
            "Not set".to_owned()
        } else {
            session.document().material_name(&cur).unwrap_or(cur.clone())
        };
        let mut pick: Option<Option<String>> = None;
        egui::ComboBox::from_id_salt(("floor", at.x, at.y))
            .selected_text(shown)
            .width(150.0)
            .show_ui(ui, |ui| {
                if ui.selectable_label(cur.is_empty(), "Not set").clicked() && !cur.is_empty() {
                    pick = Some(None);
                }
                for (mid, name, u) in session.document().all_materials() {
                    if u == MaterialUse::Floor
                        && ui.selectable_label(mid == cur, name).clicked()
                        && mid != cur
                    {
                        pick = Some(Some(mid));
                    }
                }
            });
        if let Some(m) = pick {
            ed.run(
                session,
                "room.setFloor",
                json!({ "at": [at.x, at.y], "material": m }),
            );
        }
    });
}
