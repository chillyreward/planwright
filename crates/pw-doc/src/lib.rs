//! Layer 1: the design document.
//!
//! One design is one JSON document. The 2D plan, the 3D model, drawings, cut lists and quotes are all
//! derived from it; nothing derived is ever stored here. Stage 0 defines the schema and the file
//! format; the topology rules and invariants arrive in stage 1.

use std::collections::BTreeMap;

use pw_geom::Mm;
use serde::{Deserialize, Serialize};

/// The schema version this build writes. Older documents are migrated on load; newer ones are refused.
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignDocument {
    pub schema_version: u32,
    pub units: Units,
    pub meta: Meta,
    pub vertices: BTreeMap<String, Vertex>,
    pub walls: BTreeMap<String, Wall>,
    pub openings: BTreeMap<String, Opening>,
    /// Reserved for stage 4 (cabinets and furniture). Must stay empty until then.
    pub items: Vec<serde_json::Value>,
    /// Reserved for stage 5 (electrical layer). Must stay empty until then.
    pub electrical: Vec<serde_json::Value>,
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
            items: Vec::new(),
            electrical: Vec::new(),
        }
    }

    /// The `.planwright` file text: pretty JSON with keys in a stable order, so files diff cleanly.
    pub fn to_json(&self) -> Result<String, DocError> {
        serde_json::to_string_pretty(self).map_err(|e| DocError::Write(e.to_string()))
    }

    /// Reads a `.planwright` file. A document from a newer build is refused rather than half-read.
    pub fn from_json(text: &str) -> Result<Self, DocError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Head {
            schema_version: u32,
        }
        let head: Head = serde_json::from_str(text).map_err(|e| DocError::Read(e.to_string()))?;
        if head.schema_version > SCHEMA_VERSION {
            return Err(DocError::TooNew {
                found: head.schema_version,
                supported: SCHEMA_VERSION,
            });
        }
        serde_json::from_str(text).map_err(|e| DocError::Read(e.to_string()))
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
        let text = DesignDocument::new()
            .to_json()
            .unwrap()
            .replace("\"schemaVersion\": 1", "\"schemaVersion\": 99");
        assert!(matches!(
            DesignDocument::from_json(&text),
            Err(DocError::TooNew { .. })
        ));
    }

    #[test]
    fn garbage_is_an_error_not_a_crash() {
        assert!(DesignDocument::from_json("{not json").is_err());
    }
}
