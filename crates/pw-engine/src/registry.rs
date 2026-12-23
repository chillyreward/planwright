//! The command registry: every action, its id, label and parameters.

use serde_json::{Value, json};

use crate::{CmdError, Session, cmds};

/// One user-visible action.
pub struct CommandSpec {
    /// Stable id, `group.verb` in camelCase. Never renamed once shipped.
    pub id: &'static str,
    /// What the menu and the command palette show.
    pub label: &'static str,
    /// Parameters, for the CLI and agents: `name: type (default) — meaning`. Lengths are whole mm.
    pub params: &'static str,
    /// True when the command can change the design (it then becomes one undo step).
    pub mutates: bool,
    pub run: fn(&mut Session, &Value) -> Result<Value, CmdError>,
}

macro_rules! cmd {
    ($id:literal, $label:literal, $params:literal, $mutates:literal, $run:expr) => {
        CommandSpec {
            id: $id,
            label: $label,
            params: $params,
            mutates: $mutates,
            run: $run,
        }
    };
}

pub static COMMANDS: &[CommandSpec] = &[
    cmd!("help", "List commands", "", false, |_, _| {
        Ok(Value::Array(
            COMMANDS
                .iter()
                .map(|c| json!({ "id": c.id, "label": c.label, "params": c.params, "changesDesign": c.mutates }))
                .collect(),
        ))
    }),
    cmd!("doc.info", "Design information", "", false, cmds::doc_info),
    cmd!("doc.new", "New design", "", false, cmds::doc_new),
    cmd!(
        "doc.setGrid",
        "Set grid size",
        "size: mm, 10..=1000 — snapping and display grid",
        true,
        cmds::doc_set_grid
    ),
    cmd!(
        "doc.setDefaults",
        "Set new-wall defaults",
        "thickness: mm (optional); height: mm (optional)",
        true,
        cmds::doc_set_defaults
    ),
    cmd!("undo", "Undo", "", false, |s, _| s.step_back()),
    cmd!("redo", "Redo", "", false, |s, _| s.step_forward()),
    cmd!(
        "wall.add",
        "Add wall",
        "from: [x, y]; to: [x, y]; thickness: mm (default); height: mm (default). Splits walls it crosses.",
        true,
        cmds::wall_add
    ),
    cmd!(
        "wall.addChain",
        "Add connected walls",
        "points: [[x, y], …]; closed: bool (false); thickness; height",
        true,
        cmds::wall_add_chain
    ),
    cmd!(
        "wall.split",
        "Split wall",
        "wall: id; offset: mm from end a, or at: [x, y]",
        true,
        cmds::wall_split
    ),
    cmd!(
        "wall.move",
        "Move wall",
        "wall: id or walls: [ids]; dx: mm (0); dy: mm (0)",
        true,
        cmds::wall_move
    ),
    cmd!(
        "wall.setLength",
        "Set wall length",
        "wall: id; length: mm; keep: \"a\" or \"b\" (a) — the end that stays put",
        true,
        cmds::wall_set_length
    ),
    cmd!(
        "wall.setThickness",
        "Set wall thickness",
        "wall: id or walls: [ids]; thickness: mm, 50..=600",
        true,
        cmds::wall_set_thickness
    ),
    cmd!(
        "wall.setHeight",
        "Set wall height",
        "wall: id or walls: [ids]; height: mm, 1000..=6000",
        true,
        cmds::wall_set_height
    ),
    cmd!(
        "wall.delete",
        "Delete wall",
        "wall: id or walls: [ids] — removes its doors and windows too",
        true,
        cmds::wall_delete
    ),
    cmd!(
        "vertex.move",
        "Move corner",
        "vertex: id; to: [x, y] — merges with a corner it lands on",
        true,
        cmds::vertex_move
    ),
    cmd!(
        "opening.add",
        "Add door or window",
        "kind: door|window; wall: id + offset: mm from end a to centre (middle), or at: [x, y] on a wall; width; height; sillHeight; hinge: a|b; swing: positive|negative, or swingToward: [x, y]",
        true,
        cmds::opening_add
    ),
    cmd!(
        "opening.update",
        "Change door or window",
        "opening: id; any of wall, kind, offset, width, height, sillHeight, hinge, swing",
        true,
        cmds::opening_update
    ),
    cmd!(
        "opening.delete",
        "Delete door or window",
        "opening: id or openings: [ids]",
        true,
        cmds::opening_delete
    ),
    cmd!("room.detect", "List rooms", "", false, cmds::room_detect),
    cmd!(
        "room.name",
        "Name room",
        "at: [x, y] inside the room; name: text (empty removes it)",
        true,
        cmds::room_name
    ),
    cmd!("export.json", "Design as JSON", "", false, cmds::export_json),
    cmd!(
        "export.svg",
        "Export plan as SVG",
        "path: file (optional, else the SVG is returned); title: text; dimensions: bool (true)",
        false,
        cmds::export_svg
    ),
    cmd!(
        "file.save",
        "Save",
        "path: file (optional after the first save)",
        false,
        cmds::file_save
    ),
    cmd!(
        "file.open",
        "Open",
        "path: file — a damaged design opens repaired, with warnings",
        false,
        cmds::file_open
    ),
    cmd!(
        "file.load",
        "Open from text",
        "text: design JSON; name: label (optional)",
        false,
        cmds::file_load
    ),
];

pub(crate) fn find(id: &str) -> Option<&'static CommandSpec> {
    COMMANDS.iter().find(|c| c.id == id)
}

/// The registered id closest to `id`, if it is close enough to be a typo.
pub(crate) fn closest(id: &str) -> Option<&'static str> {
    COMMANDS
        .iter()
        .map(|c| (distance(id, c.id), c.id))
        .filter(|(d, _)| *d <= 3)
        .min_by_key(|(d, _)| *d)
        .map(|(_, id)| id)
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let sub = prev[j] + usize::from(ca != *cb);
            cur.push(sub.min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}
