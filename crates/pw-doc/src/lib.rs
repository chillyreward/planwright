//! Layer 1: the design document.
//!
//! One design is one JSON document. The 2D plan, the 3D model, drawings, cut lists and quotes are all
//! derived from it; nothing derived is ever stored here. Room *names* are stored (as labels at a
//! point); room outlines and areas are derived from the walls.

use std::collections::BTreeMap;

use pw_geom::{Mm, PointMm};

mod ids;
mod invariants;
pub mod items;
pub mod production;
pub mod texture;
pub use ids::next_id;
pub use invariants::{Violation, check, repair};
pub use items::{
    BUILTIN_MATERIALS, Cabinet, CabinetKind, Cutout, CutoutKind, ElectricalKind, ElectricalMount,
    ElectricalPoint, Furniture, FurnitureKind, Item, ItemKind, MaterialDef, MaterialUse, Mount, Worktop,
    parse_color,
};
use serde::{Deserialize, Serialize};

/// The schema version this build writes. Older documents are migrated on load; newer ones are refused.
pub const SCHEMA_VERSION: u32 = 5;

/// Allowed ranges, shared by the commands and the invariant check.
pub const WALL_THICKNESS: std::ops::RangeInclusive<Mm> = 50..=600;
pub const WALL_HEIGHT: std::ops::RangeInclusive<Mm> = 1000..=6000;
pub const MIN_WALL_LENGTH: Mm = 100;
/// Clear space between an opening and either end of its wall.
pub const OPENING_END_CLEARANCE: Mm = 50;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignDocument {
    pub schema_version: u32,
    pub units: Units,
    pub meta: Meta,
    pub vertices: BTreeMap<String, Vertex>,
    pub walls: BTreeMap<String, Wall>,
    pub openings: BTreeMap<String, Opening>,
    /// Room names, placed at a point inside the room they name (schema 2).
    #[serde(default)]
    pub room_labels: BTreeMap<String, RoomLabel>,
    /// Cabinets, worktops and furniture (schema 3).
    #[serde(default)]
    pub items: BTreeMap<String, Item>,
    /// Sockets, switches and lights (schema 3).
    #[serde(default)]
    pub electrical: BTreeMap<String, ElectricalPoint>,
    /// Materials added to this design, beside the built-in ones (schema 3).
    #[serde(default)]
    pub materials: BTreeMap<String, MaterialDef>,
    /// Sheet size, kerf and the price list for cut lists and quotes (schema 4).
    #[serde(default)]
    pub production: production::Production,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Units {
    Mm,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub grid_size: Mm,
    pub default_wall_thickness: Mm,
    pub default_wall_height: Mm,
}

impl Default for Meta {
    fn default() -> Self {
        Self {
            grid_size: 100,
            default_wall_thickness: 200,
            default_wall_height: 2700,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vertex {
    pub id: String,
    pub x: Mm,
    pub y: Mm,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wall {
    pub id: String,
    pub a: String,
    pub b: String,
    pub thickness: Mm,
    pub height: Mm,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomLabel {
    pub id: String,
    pub x: Mm,
    pub y: Mm,
    /// May be empty when the label only carries a floor finish.
    pub name: String,
    /// The floor material of the room this label sits in (schema 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OpeningKind {
    Door,
    Window,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum End {
    A,
    B,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Positive,
    Negative,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Opening {
    pub id: String,
    pub wall_id: String,
    pub kind: OpeningKind,
    /// From vertex `a` to the opening's centre, along the wall.
    pub offset: Mm,
    pub width: Mm,
    pub height: Mm,
    pub sill_height: Mm,
    pub hinge: End,
    pub swing: Side,
}

impl Default for DesignDocument {
    fn default() -> Self {
        Self::new()
    }
}

impl DesignDocument {
    /// An empty design with the default grid, wall thickness and wall height.
    pub fn new() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            units: Units::Mm,
            meta: Meta::default(),
            vertices: BTreeMap::new(),
            walls: BTreeMap::new(),
            openings: BTreeMap::new(),
            room_labels: BTreeMap::new(),
            items: BTreeMap::new(),
            electrical: BTreeMap::new(),
            materials: BTreeMap::new(),
            production: production::Production::default(),
        }
    }

    /// The `.planwright` file text: pretty JSON with keys in a stable order, so files diff cleanly.
    pub fn to_json(&self) -> Result<String, DocError> {
        serde_json::to_string_pretty(self).map_err(|e| DocError::Write(e.to_string()))
    }

    /// Reads a `.planwright` file, migrating older schemas. A document from a newer build is refused
    /// rather than half-read. The result is not yet checked against the invariants: call [`check`].
    pub fn from_json(text: &str) -> Result<Self, DocError> {
        if text.len() > MAX_FILE_BYTES {
            return Err(DocError::Read(format!(
                "the file is larger than {} MB",
                MAX_FILE_BYTES >> 20
            )));
        }
        let mut v: serde_json::Value =
            serde_json::from_str(text).map_err(|e| DocError::Read(e.to_string()))?;
        let version = v
            .get("schemaVersion")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| DocError::Read("this is not a Planwright design (no schemaVersion)".into()))?
            as u32;
        if version > SCHEMA_VERSION {
            return Err(DocError::TooNew {
                found: version,
                supported: SCHEMA_VERSION,
            });
        }
        if version < 1 {
            return Err(DocError::Read(format!("unknown schema version {version}")));
        }
        if version == 1 {
            migrate_v1_to_v2(&mut v);
        }
        if version <= 2 {
            migrate_v2_to_v3(&mut v);
        }
        if version <= 3 {
            migrate_v3_to_v4(&mut v);
        }
        if version <= 4 {
            migrate_v4_to_v5(&mut v);
        }
        serde_json::from_value(v).map_err(|e| DocError::Read(e.to_string()))
    }

    pub fn vertex_point(&self, id: &str) -> Option<PointMm> {
        self.vertices.get(id).map(|v| PointMm::new(v.x, v.y))
    }

    /// The two end points of a wall.
    pub fn wall_ends(&self, wall: &Wall) -> Option<(PointMm, PointMm)> {
        Some((self.vertex_point(&wall.a)?, self.vertex_point(&wall.b)?))
    }

    /// Centreline length of a wall in millimetres (not rounded).
    pub fn wall_length(&self, wall: &Wall) -> f64 {
        self.wall_ends(wall).map_or(0.0, |(a, b)| a.distance(b))
    }
}

/// Files larger than this are refused before parsing (a design with thousands of walls is ~2 MB).
pub const MAX_FILE_BYTES: usize = 64 << 20;

/// Schema 2 added room labels.
fn migrate_v1_to_v2(v: &mut serde_json::Value) {
    if let Some(o) = v.as_object_mut() {
        o.entry("roomLabels").or_insert_with(|| serde_json::json!({}));
        o.insert("schemaVersion".into(), serde_json::json!(2));
    }
}

/// Schema 4 added textures on materials and the price list for quotes. Both are optional, so a
/// version 3 design needs nothing but the new number.
fn migrate_v3_to_v4(v: &mut serde_json::Value) {
    if let Some(o) = v.as_object_mut() {
        o.insert("schemaVersion".into(), serde_json::json!(4));
    }
}

/// Schema 5 added per-board sheet sizes, offcuts, quote terms, banding and worktop labels,
/// cut-out and joint prices, and worktop cut-outs. All are optional with defaults.
fn migrate_v4_to_v5(v: &mut serde_json::Value) {
    if let Some(o) = v.as_object_mut() {
        o.insert("schemaVersion".into(), serde_json::json!(5));
    }
}

/// Schema 3 turned the reserved `items` and `electrical` lists into maps by id and added
/// `materials`. Before schema 3 both lists had to be empty, so nothing is lost.
fn migrate_v2_to_v3(v: &mut serde_json::Value) {
    if let Some(o) = v.as_object_mut() {
        for key in ["items", "electrical", "materials"] {
            let empty_list = o
                .get(key)
                .and_then(serde_json::Value::as_array)
                .is_some_and(Vec::is_empty);
            if empty_list || !o.contains_key(key) {
                o.insert(key.into(), serde_json::json!({}));
            }
        }
        o.insert("schemaVersion".into(), serde_json::json!(3));
    }
}

impl DesignDocument {
    /// The colour of a material: one added to this design, or a built-in one.
    pub fn material_color(&self, id: &str) -> Option<[u8; 3]> {
        if let Some(m) = self.materials.get(id) {
            return parse_color(&m.color);
        }
        BUILTIN_MATERIALS
            .iter()
            .find(|(bid, ..)| *bid == id)
            .and_then(|(_, _, _, c)| parse_color(c))
    }

    /// Whether a board has a grain the cut list must respect (veneers and pictures of wood do;
    /// plain melamine and lacquer can turn either way on the sheet).
    pub fn material_has_grain(&self, id: &str) -> bool {
        if let Some(m) = self.materials.get(id) {
            return m.grain.unwrap_or(m.texture.is_some());
        }
        matches!(id, "oak-veneer" | "walnut-veneer")
    }

    /// A material's name, for drawings and lists.
    pub fn material_name(&self, id: &str) -> Option<String> {
        if let Some(m) = self.materials.get(id) {
            return Some(m.name.clone());
        }
        BUILTIN_MATERIALS
            .iter()
            .find(|(bid, ..)| *bid == id)
            .map(|(_, n, ..)| (*n).to_owned())
    }

    /// Every material (built-in first, then this design's), as `(id, name, use)`.
    pub fn all_materials(&self) -> Vec<(String, String, MaterialUse)> {
        let mut out: Vec<(String, String, MaterialUse)> = BUILTIN_MATERIALS
            .iter()
            .map(|(id, n, u, _)| ((*id).to_owned(), (*n).to_owned(), *u))
            .collect();
        out.extend(
            self.materials
                .values()
                .map(|m| (m.id.clone(), m.name.clone(), m.used_for)),
        );
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocError {
    Read(String),
    Write(String),
    TooNew { found: u32, supported: u32 },
}

impl std::fmt::Display for DocError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DocError::Read(e) => write!(f, "could not read the design: {e}"),
            DocError::Write(e) => write!(f, "could not write the design: {e}"),
            DocError::TooNew { found, supported } => write!(
                f,
                "this design was saved by a newer Planwright (schema {found}); this version reads up to schema {supported}"
            ),
        }
    }
}

impl std::error::Error for DocError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_design_reads_back_identical() {
        let mut doc = DesignDocument::new();
        doc.vertices.insert(
            "v_1".into(),
            Vertex {
                id: "v_1".into(),
                x: 0,
                y: 0,
            },
        );
        doc.vertices.insert(
            "v_2".into(),
            Vertex {
                id: "v_2".into(),
                x: 4200,
                y: 0,
            },
        );
        doc.walls.insert(
            "w_1".into(),
            Wall {
                id: "w_1".into(),
                a: "v_1".into(),
                b: "v_2".into(),
                thickness: 200,
                height: 2700,
            },
        );
        let back = DesignDocument::from_json(&doc.to_json().unwrap()).unwrap();
        assert_eq!(back, doc);
    }

    #[test]
    fn a_design_from_a_newer_build_is_refused() {
        let text = DesignDocument::new().to_json().unwrap().replace(
            &format!("\"schemaVersion\": {SCHEMA_VERSION}"),
            "\"schemaVersion\": 99",
        );
        assert!(matches!(
            DesignDocument::from_json(&text),
            Err(DocError::TooNew { .. })
        ));
    }

    #[test]
    fn garbage_is_an_error_not_a_crash() {
        assert!(DesignDocument::from_json("{not json").is_err());
    }

    #[test]
    fn a_schema_1_file_opens_and_gains_room_labels() {
        let v1 = r#"{"schemaVersion":1,"units":"mm","meta":{"gridSize":100,"defaultWallThickness":200,
            "defaultWallHeight":2700},"vertices":{},"walls":{},"openings":{},"items":[],"electrical":[]}"#;
        let doc = DesignDocument::from_json(v1).unwrap();
        assert_eq!(doc.schema_version, SCHEMA_VERSION);
        assert!(doc.room_labels.is_empty());
        assert!(doc.items.is_empty() && doc.electrical.is_empty() && doc.materials.is_empty());
    }

    #[test]
    fn a_schema_2_file_opens_with_empty_items_and_electrical() {
        let v2 = r#"{"schemaVersion":2,"units":"mm","meta":{"gridSize":100,"defaultWallThickness":200,
            "defaultWallHeight":2700},"vertices":{},"walls":{},"openings":{},"roomLabels":{},
            "items":[],"electrical":[]}"#;
        let doc = DesignDocument::from_json(v2).unwrap();
        assert_eq!(doc.schema_version, SCHEMA_VERSION);
        assert!(doc.items.is_empty());
        let again = DesignDocument::from_json(&doc.to_json().unwrap()).unwrap();
        assert_eq!(again, doc);
    }

    #[test]
    fn cabinets_and_sockets_survive_a_save() {
        let mut doc = DesignDocument::new();
        doc.items.insert(
            "i1".into(),
            Item {
                id: "i1".into(),
                kind: ItemKind::Cabinet(Cabinet::standard(CabinetKind::Base, 600)),
                mount: Mount::Wall {
                    wall_id: "w1".into(),
                    side: Side::Positive,
                    offset: 100,
                    elevation: 0,
                },
            },
        );
        doc.electrical.insert(
            "e1".into(),
            ElectricalPoint {
                id: "e1".into(),
                kind: ElectricalKind::Light,
                mount: ElectricalMount::Ceiling { x: 10, y: 20 },
                circuit: "C1".into(),
                controls: vec![],
            },
        );
        let text = doc.to_json().unwrap();
        assert!(text.contains("\"type\": \"cabinet\""), "{text}");
        assert_eq!(DesignDocument::from_json(&text).unwrap(), doc);
    }

    #[test]
    fn built_in_materials_have_colours() {
        let d = DesignDocument::new();
        for (id, ..) in BUILTIN_MATERIALS {
            assert!(d.material_color(id).is_some(), "{id}");
        }
        assert_eq!(parse_color("#C44608"), Some([0xC4, 0x46, 0x08]));
        assert_eq!(parse_color("C44608"), None);
    }

    #[test]
    fn a_damaged_file_is_an_error_not_a_crash() {
        for text in [
            "",
            "{",
            "[]",
            "{\"schemaVersion\":\"x\"}",
            "{\"schemaVersion\":2,\"walls\":7}",
        ] {
            assert!(DesignDocument::from_json(text).is_err(), "{text}");
        }
    }
}
