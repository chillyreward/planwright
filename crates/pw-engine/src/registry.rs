//! The command registry: every action, its id, label and parameters.

use serde_json::{Value, json};

use crate::{CmdError, Session, batch, cmds, elec, items, production, render, suggest};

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
    cmd!(
        "production.set",
        "Set sheet size, kerf and trim",
        "sheet: [length, width] mm (2440 × 1220); kerf: mm (4); trim: mm per edge (10); bandingAllowance: mm per edge (30); offcutMin: [length, width] mm kept as offcuts (300 × 100); sheets: [{ material, thickness (optional), size: [length, width] | null }] — boards sold in another size",
        true,
        production::production_set
    ),
    cmd!(
        "price.set",
        "Change prices",
        "currency: KES; boards: [{ material, thickness, perSheet | null }]; banding / worktops: [{ material, perMetre | null, label: \"1 mm PVC, white\" }]; hardware: { hinge, runnerPair, handle, shelfPin }; labour: { perCabinet, perSheet }; worktopCutout; worktopJoint; markupPercent; vatPercent — whole currency units",
        true,
        production::price_set
    ),
    cmd!(
        "quote.setTerms",
        "Set quote terms",
        "client; reference; validDays (30); discountPercent; depositPercent; terms: payment terms text",
        true,
        production::quote_set_terms
    ),
    cmd!("price.list", "Price list", "", false, production::price_list),
    cmd!(
        "price.import",
        "Use a price list",
        "file: path to a price list (.json) | list: the price list — replaces this design's list",
        true,
        production::price_import
    ),
    cmd!(
        "price.export",
        "Save the price list",
        "path: file (optional; else returned as `json`)",
        false,
        production::price_export
    ),
    cmd!("cutlist.get", "Cut list", "", false, production::cutlist_get),
    cmd!("quote.get", "Quote", "", false, production::quote_get),
    cmd!(
        "export.cutlist",
        "Export cut list (CSV)",
        "path: file (optional; else returned as `csv`)",
        false,
        production::export_cutlist_csv
    ),
    cmd!(
        "export.bom",
        "Export bill of materials (CSV)",
        "path: file (optional)",
        false,
        production::export_bom_csv
    ),
    cmd!(
        "export.quote",
        "Export quote (CSV)",
        "path: file (optional)",
        false,
        production::export_quote_csv
    ),
    cmd!(
        "export.production",
        "Export production pack (PDF)",
        "path: file (optional); title: project name; date: YYYY-MM-DD — cut list, sheet layouts, bill of materials, quote",
        false,
        production::export_production_pdf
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
    cmd!(
        "room.setFloor",
        "Set room floor",
        "at: [x, y] inside the room; material: id, or null to clear",
        true,
        items::room_set_floor
    ),
    cmd!(
        "item.add",
        "Add cabinet or furniture",
        "kind: base|wall|tall|corner|filler|worktop|sofa|bed|table|chair|desk|wardrobe|block; on a wall: wall + side + offset (mm from end a to the item's start) or at: [x, y] near a wall; elevation (mm, underside above floor); furniture: at: [x, y] (centre), rotation (degrees). Sizes: width, height, depth, plinth, doors, drawers, shelves, board, back, blind, blindEnd: a|b, thickness (worktops), label. Materials: carcassMaterial, frontMaterial, material",
        true,
        items::item_add
    ),
    cmd!(
        "item.update",
        "Change cabinet or furniture",
        "item: id; any size or material field of item.add; reflow: bool (true) — a wider or narrower cabinet moves the units after it along",
        true,
        items::item_update
    ),
    cmd!(
        "item.move",
        "Move cabinet or furniture",
        "item: id; on a wall: offset, along (mm to add), elevation, side, wall; free-standing: at: [x, y], dx, dy, rotation",
        true,
        items::item_move
    ),
    cmd!(
        "item.delete",
        "Delete cabinet or furniture",
        "item: id or items: [ids]",
        true,
        items::item_delete
    ),
    cmd!(
        "item.list",
        "List cabinets and furniture",
        "",
        false,
        items::item_list
    ),
    cmd!(
        "item.parts",
        "List an item's panels",
        "item: id — every panel with its cut size (length with the grain × width × thickness)",
        false,
        items::item_parts
    ),
    cmd!(
        "run.fill",
        "Fill a wall with cabinets",
        "wall: id; side: positive|negative; row: base|wall|tall (base); from, to: mm along the wall (the free stretches); widths: [mm] (800, 600, 500, 450, 400, 300); height, depth, elevation, frontMaterial, carcassMaterial… for every unit",
        true,
        items::run_fill
    ),
    cmd!(
        "worktop.fit",
        "Fit worktops",
        "wall: id; side: positive|negative; material (white-quartz); thickness (38); overhang (20) past the doors, or depth",
        true,
        items::worktop_fit
    ),
    cmd!(
        "worktop.addCutout",
        "Add a sink or hob cut-out",
        "item: worktop id; kind: sink | hob | other (sink); width, depth: the hole in mm (from the appliance's template); x: mm from the worktop's left end (centred); y: mm from its back edge (centred)",
        true,
        items::worktop_add_cutout
    ),
    cmd!(
        "worktop.updateCutout",
        "Move or resize a cut-out",
        "item; index: 0 is the first; kind; x; y; width; depth",
        true,
        items::worktop_update_cutout
    ),
    cmd!(
        "worktop.deleteCutout",
        "Remove a cut-out",
        "item; index",
        true,
        items::worktop_delete_cutout
    ),
    cmd!("material.list", "List materials", "", false, items::material_list),
    cmd!(
        "material.add",
        "Add material",
        "name: text; usedFor: board|worktop|floor|furniture; color: #RRGGBB; texture?: { image: data URL | file: path, size: [w, h] mm per tile }",
        true,
        items::material_add
    ),
    cmd!(
        "material.update",
        "Change material",
        "material: id (this design's only); name; color: #RRGGBB; texture: { image | file, size: [w, h] } or null to remove",
        true,
        items::material_update
    ),
    cmd!(
        "material.delete",
        "Delete material",
        "material: id — refused while something is made of it",
        true,
        items::material_delete
    ),
    cmd!(
        "electrical.add",
        "Add electrical point",
        "kind: socket|doubleSocket|switch|cookerUnit|light|spotlight; wall points: wall + side + offset (to the centre) or at: [x, y] near a wall; height (mm, centre above floor); lights: at: [x, y]; circuit: name",
        true,
        elec::electrical_add
    ),
    cmd!(
        "electrical.update",
        "Change electrical point",
        "point: id; circuit; wall points: at, side, offset, height; lights: at, dx, dy",
        true,
        elec::electrical_update
    ),
    cmd!(
        "electrical.delete",
        "Delete electrical point",
        "point: id or points: [ids]",
        true,
        elec::electrical_delete
    ),
    cmd!(
        "electrical.link",
        "Link switch to lights",
        "switch: id; lights: [ids] (replaces the list; [] unlinks)",
        true,
        elec::electrical_link
    ),
    cmd!(
        "electrical.list",
        "List electrical points",
        "",
        false,
        elec::electrical_list
    ),
    cmd!(
        "electrical.suggest",
        "Suggest electrical points",
        "rules: { worktopSockets, cookerUnits, roomSockets, roomLights, doorSwitches } (a rule left out is off; no rules at all: the example rules, see `rules` in the result) — returns steps for batch.run, changes nothing",
        false,
        suggest::electrical_suggest
    ),
    cmd!(
        "batch.run",
        "Apply steps as one change",
        "steps: [{ cmd, params }] — all or nothing, one undo step",
        false,
        batch::batch_run
    ),
    cmd!(
        "batch.preview",
        "Preview steps",
        "steps: [{ cmd, params }]; document: true to return the resulting design — changes nothing",
        false,
        batch::batch_preview
    ),
    cmd!(
        "render.view",
        "Picture of the 3D view",
        "width (1280); height (800); view: { yaw, pitch } degrees, or walk: { x, y, yaw, pitch } plan mm; path: .png (else base64 `png`)",
        false,
        render::render_view
    ),
    cmd!(
        "render.photo",
        "Photo render",
        "width; height; view or walk (as render.view); samples (64); bounces (4); sun (true); lights (true: the electrical layout's lights); denoise (true); guides: true adds depth, normal and edge passes; path: .png",
        false,
        render::render_photo
    ),
    cmd!("export.json", "Design as JSON", "", false, cmds::export_json),
    cmd!(
        "export.svg",
        "Export plan as SVG",
        "path: file (optional, else the SVG is returned); title: text; dimensions: bool (true); electrical: bool (false)",
        false,
        cmds::export_svg
    ),
    cmd!(
        "export.elevation",
        "Export wall elevation as SVG",
        "wall: id; side: positive|negative (positive); path: file (optional)",
        false,
        cmds::export_elevation
    ),
    cmd!(
        "export.pdf",
        "Export drawing set as PDF",
        "path: file (optional, else the PDF text is returned); title: project name; date: text (today). A3 sheets: plan, electrical layout, an elevation of every wall face with cabinets or electrical points",
        false,
        cmds::export_pdf
    ),
    cmd!(
        "export.dxf",
        "Export drawings as DXF",
        "path: file (optional) — the same drawings as the PDF, side by side, at 1:1 in mm, on named layers",
        false,
        cmds::export_dxf
    ),
    cmd!(
        "export.gltf",
        "Export 3D model as glTF",
        "path: file (optional); title: text; ceilings: bool (false)",
        false,
        cmds::export_gltf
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
