//! Schema 3: cabinets, worktops, furniture, materials (stage 4) and the electrical layer (stage 5).
//!
//! Only what a designer chose is stored: a cabinet's type and sizes, where it hangs, what it is
//! made of. Its panels, its 3D model, its drawings and its cut-list rows are derived (in
//! `pw-parametric` and above).

use pw_geom::Mm;
use serde::{Deserialize, Serialize};

use crate::{End, Side};

/// A cabinet, worktop or piece of furniture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    #[serde(flatten)]
    pub kind: ItemKind,
    pub mount: Mount,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ItemKind {
    Cabinet(Cabinet),
    Worktop(Worktop),
    Furniture(Furniture),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CabinetKind {
    /// Floor-standing, on a plinth, under a worktop.
    Base,
    /// Hung on the wall.
    Wall,
    /// Floor to (nearly) ceiling, on a plinth.
    Tall,
    /// A base unit whose `blind` part runs on behind the cabinets of the next wall at a corner.
    Corner,
    /// A single front panel that closes a gap between cabinets or against a wall.
    Filler,
}

impl CabinetKind {
    pub const ALL: [CabinetKind; 5] = [
        CabinetKind::Base,
        CabinetKind::Wall,
        CabinetKind::Tall,
        CabinetKind::Corner,
        CabinetKind::Filler,
    ];

    pub fn word(self) -> &'static str {
        match self {
            CabinetKind::Base => "base unit",
            CabinetKind::Wall => "wall unit",
            CabinetKind::Tall => "tall unit",
            CabinetKind::Corner => "corner unit",
            CabinetKind::Filler => "filler",
        }
    }

    /// Stands on the floor (and so belongs to the base row of a run).
    pub fn on_floor(self) -> bool {
        !matches!(self, CabinetKind::Wall)
    }
}

/// A parametric cabinet. Every size is a whole number of millimetres and can be typed.
///
/// `depth` is the carcass from the wall to its front edge, back panel included, doors not.
/// `height` is the carcass alone; a plinth (`plinth`) lifts base and tall units off the floor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cabinet {
    pub kind: CabinetKind,
    pub width: Mm,
    pub height: Mm,
    pub depth: Mm,
    pub plinth: Mm,
    pub doors: u8,
    pub drawers: u8,
    pub shelves: u8,
    /// Carcass and front board thickness.
    pub board: Mm,
    /// Back panel thickness.
    pub back: Mm,
    /// Corner units only: how much of the width is hidden behind the next run (0 otherwise).
    #[serde(default)]
    pub blind: Mm,
    /// Corner units only: the end of the cabinet (along the wall from `a` to `b`) the blind part is at.
    #[serde(default = "end_a")]
    pub blind_end: End,
    pub carcass_material: String,
    pub front_material: String,
}

fn end_a() -> End {
    End::A
}

impl Cabinet {
    /// The standard starting point for each kind, on 18 mm boards (the 32 mm system's usual board).
    pub fn standard(kind: CabinetKind, width: Mm) -> Self {
        let (height, depth, plinth, doors, drawers, shelves) = match kind {
            CabinetKind::Base => (720, 560, 150, if width > 500 { 2 } else { 1 }, 0, 1),
            CabinetKind::Wall => (720, 320, 0, if width > 500 { 2 } else { 1 }, 0, 2),
            CabinetKind::Tall => (2100, 560, 150, if width > 500 { 2 } else { 1 }, 0, 4),
            CabinetKind::Corner => (720, 560, 150, 1, 0, 1),
            CabinetKind::Filler => (720, 560, 150, 0, 0, 0),
        };
        Self {
            kind,
            width,
            height,
            depth,
            plinth,
            doors,
            drawers,
            shelves,
            board: 18,
            back: 6,
            blind: if kind == CabinetKind::Corner {
                (width - 450).max(0)
            } else {
                0
            },
            blind_end: End::A,
            carcass_material: "white-melamine".into(),
            front_material: "white-melamine".into(),
        }
    }

    /// Plinth plus carcass: how tall the unit stands.
    pub fn total_height(&self) -> Mm {
        self.plinth + self.height
    }

    /// How far the unit reaches from the wall, fronts included (2 mm gap + board).
    pub fn reach(&self) -> Mm {
        if self.kind == CabinetKind::Filler {
            self.depth
        } else {
            self.depth + 2 + self.board
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Worktop {
    pub length: Mm,
    pub depth: Mm,
    pub thickness: Mm,
    pub material: String,
    /// Holes cut through the worktop for a sink, a hob or anything else (schema 5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cutouts: Vec<Cutout>,
}

/// A rectangular hole through a worktop. `x` runs along the worktop from its left end, `y` from
/// its back edge (the wall), both to the hole's near corner; sizes are the hole itself, from the
/// sink's or hob's own cut-out template.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cutout {
    pub kind: CutoutKind,
    pub x: Mm,
    pub y: Mm,
    pub width: Mm,
    pub depth: Mm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CutoutKind {
    Sink,
    Hob,
    Other,
}

impl CutoutKind {
    pub const ALL: [CutoutKind; 3] = [CutoutKind::Sink, CutoutKind::Hob, CutoutKind::Other];

    pub fn id(self) -> &'static str {
        match self {
            CutoutKind::Sink => "sink",
            CutoutKind::Hob => "hob",
            CutoutKind::Other => "other",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            CutoutKind::Sink => "Sink",
            CutoutKind::Hob => "Hob",
            CutoutKind::Other => "Cut-out",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FurnitureKind {
    Sofa,
    Bed,
    Table,
    Chair,
    Desk,
    Wardrobe,
    /// A plain box, for anything the catalogue does not have yet.
    Block,
}

impl FurnitureKind {
    pub const ALL: [FurnitureKind; 7] = [
        FurnitureKind::Sofa,
        FurnitureKind::Bed,
        FurnitureKind::Table,
        FurnitureKind::Chair,
        FurnitureKind::Desk,
        FurnitureKind::Wardrobe,
        FurnitureKind::Block,
    ];

    pub fn word(self) -> &'static str {
        match self {
            FurnitureKind::Sofa => "sofa",
            FurnitureKind::Bed => "bed",
            FurnitureKind::Table => "table",
            FurnitureKind::Chair => "chair",
            FurnitureKind::Desk => "desk",
            FurnitureKind::Wardrobe => "wardrobe",
            FurnitureKind::Block => "block",
        }
    }

    /// Width (across), depth (front to back) and height of a typical one.
    pub fn standard_size(self) -> (Mm, Mm, Mm) {
        match self {
            FurnitureKind::Sofa => (2100, 900, 850),
            FurnitureKind::Bed => (1500, 2000, 1000),
            FurnitureKind::Table => (1600, 900, 750),
            FurnitureKind::Chair => (450, 500, 850),
            FurnitureKind::Desk => (1200, 600, 750),
            FurnitureKind::Wardrobe => (1200, 600, 2100),
            FurnitureKind::Block => (600, 600, 600),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Furniture {
    pub kind: FurnitureKind,
    pub width: Mm,
    pub depth: Mm,
    pub height: Mm,
    pub material: String,
    /// What the plan and the drawings call it (empty: the kind's own word).
    #[serde(default)]
    pub label: String,
}

/// Where an item stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "on", rename_all = "camelCase")]
pub enum Mount {
    /// Against one face of a wall. `offset` runs along the wall from end `a` to the item's end
    /// nearer `a`; the item's back is on the wall face on `side`; `elevation` is its underside above
    /// the floor.
    #[serde(rename_all = "camelCase")]
    Wall {
        wall_id: String,
        side: Side,
        offset: Mm,
        elevation: Mm,
    },
    /// Free-standing: the centre of its footprint, and a turn in whole degrees (0 = its width runs
    /// along plan +x and its front faces plan +y).
    #[serde(rename_all = "camelCase")]
    Floor { x: Mm, y: Mm, rotation: i64 },
}

impl Item {
    /// Length along the wall (or the item's width when free-standing).
    pub fn width(&self) -> Mm {
        match &self.kind {
            ItemKind::Cabinet(c) => c.width,
            ItemKind::Worktop(w) => w.length,
            ItemKind::Furniture(f) => f.width,
        }
    }

    /// From the back to the front, everything included.
    pub fn depth(&self) -> Mm {
        match &self.kind {
            ItemKind::Cabinet(c) => c.reach(),
            ItemKind::Worktop(w) => w.depth,
            ItemKind::Furniture(f) => f.depth,
        }
    }

    /// From its underside to its top.
    pub fn height(&self) -> Mm {
        match &self.kind {
            ItemKind::Cabinet(c) => c.total_height(),
            ItemKind::Worktop(w) => w.thickness,
            ItemKind::Furniture(f) => f.height,
        }
    }

    pub fn elevation(&self) -> Mm {
        match &self.mount {
            Mount::Wall { elevation, .. } => *elevation,
            Mount::Floor { .. } => 0,
        }
    }

    /// Wall id, side and offset when the item hangs on a wall.
    pub fn on_wall(&self) -> Option<(&str, Side, Mm)> {
        match &self.mount {
            Mount::Wall {
                wall_id,
                side,
                offset,
                ..
            } => Some((wall_id.as_str(), *side, *offset)),
            Mount::Floor { .. } => None,
        }
    }

    /// What the designer calls it: "base unit", "worktop", "sofa".
    pub fn word(&self) -> String {
        match &self.kind {
            ItemKind::Cabinet(c) => c.kind.word().to_owned(),
            ItemKind::Worktop(_) => "worktop".to_owned(),
            ItemKind::Furniture(f) if !f.label.trim().is_empty() => f.label.trim().to_owned(),
            ItemKind::Furniture(f) => f.kind.word().to_owned(),
        }
    }

    /// The materials it uses.
    pub fn materials(&self) -> Vec<&str> {
        match &self.kind {
            ItemKind::Cabinet(c) => vec![&c.carcass_material, &c.front_material],
            ItemKind::Worktop(w) => vec![&w.material],
            ItemKind::Furniture(f) => vec![&f.material],
        }
    }
}

/// What a material is for. The pickers only offer materials of the right use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MaterialUse {
    Board,
    Worktop,
    Floor,
    Furniture,
}

impl MaterialUse {
    pub fn word(self) -> &'static str {
        match self {
            MaterialUse::Board => "board",
            MaterialUse::Worktop => "worktop",
            MaterialUse::Floor => "floor",
            MaterialUse::Furniture => "furniture",
        }
    }
}

/// A named colour, optionally with a picture you supply (see [`crate::texture`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialDef {
    pub id: String,
    pub name: String,
    pub used_for: MaterialUse,
    /// sRGB, `#RRGGBB`. With a texture, the colour drawings use for it.
    pub color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<crate::texture::TextureDef>,
    /// Boards only: whether the cut list keeps parts' length along the sheet's length. Unset
    /// means "if it has a picture".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grain: Option<bool>,
}

/// Materials every design has without adding them. Their ids never change.
pub const BUILTIN_MATERIALS: &[(&str, &str, MaterialUse, &str)] = &[
    ("white-melamine", "White melamine", MaterialUse::Board, "#EEEDE8"),
    (
        "grey-melamine",
        "Light grey melamine",
        MaterialUse::Board,
        "#C9C8C3",
    ),
    ("graphite-matt", "Graphite matt", MaterialUse::Board, "#3E4246"),
    ("oak-veneer", "Oak veneer", MaterialUse::Board, "#C29A6B"),
    ("walnut-veneer", "Walnut veneer", MaterialUse::Board, "#6E4A33"),
    ("sage-lacquer", "Sage lacquer", MaterialUse::Board, "#9AA592"),
    ("navy-lacquer", "Navy lacquer", MaterialUse::Board, "#2F3D55"),
    ("white-quartz", "White quartz", MaterialUse::Worktop, "#E8E6E1"),
    ("black-granite", "Black granite", MaterialUse::Worktop, "#2A2B2D"),
    ("oak-block", "Oak block", MaterialUse::Worktop, "#B8854E"),
    ("concrete-grey", "Concrete grey", MaterialUse::Worktop, "#9C9A95"),
    ("oak-floor", "Oak boards", MaterialUse::Floor, "#C7A27A"),
    ("grey-tile", "Grey tile", MaterialUse::Floor, "#B9B7B1"),
    ("terrazzo", "Terrazzo", MaterialUse::Floor, "#DAD5CC"),
    ("cement-screed", "Cement screed", MaterialUse::Floor, "#A9A59D"),
    ("linen", "Linen", MaterialUse::Furniture, "#D8CFC0"),
    (
        "charcoal-fabric",
        "Charcoal fabric",
        MaterialUse::Furniture,
        "#4A4C50",
    ),
    ("light-wood", "Light wood", MaterialUse::Furniture, "#C9A77F"),
    ("dark-wood", "Dark wood", MaterialUse::Furniture, "#5E4330"),
];

/// Parses `#RRGGBB`.
pub fn parse_color(s: &str) -> Option<[u8; 3]> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

// ------------------------------------------------------------------ electrical (stage 5) ---

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ElectricalKind {
    Socket,
    DoubleSocket,
    Switch,
    /// A switched outlet for a cooker or oven.
    CookerUnit,
    Light,
    Spotlight,
}

impl ElectricalKind {
    pub const ALL: [ElectricalKind; 6] = [
        ElectricalKind::Socket,
        ElectricalKind::DoubleSocket,
        ElectricalKind::Switch,
        ElectricalKind::CookerUnit,
        ElectricalKind::Light,
        ElectricalKind::Spotlight,
    ];

    pub fn word(self) -> &'static str {
        match self {
            ElectricalKind::Socket => "socket",
            ElectricalKind::DoubleSocket => "double socket",
            ElectricalKind::Switch => "switch",
            ElectricalKind::CookerUnit => "cooker unit",
            ElectricalKind::Light => "ceiling light",
            ElectricalKind::Spotlight => "spotlight",
        }
    }

    /// Lights hang from the ceiling; everything else sits on a wall.
    pub fn on_ceiling(self) -> bool {
        matches!(self, ElectricalKind::Light | ElectricalKind::Spotlight)
    }

    /// The usual height of its centre above the floor.
    pub fn standard_height(self) -> Mm {
        match self {
            ElectricalKind::Socket | ElectricalKind::DoubleSocket => 300,
            ElectricalKind::Switch => 1200,
            ElectricalKind::CookerUnit => 1100,
            ElectricalKind::Light | ElectricalKind::Spotlight => 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "on", rename_all = "camelCase")]
pub enum ElectricalMount {
    /// On a wall face. `offset` runs from end `a` to the point's centre; `height` is the centre
    /// above the floor.
    #[serde(rename_all = "camelCase")]
    Wall {
        wall_id: String,
        side: Side,
        offset: Mm,
        height: Mm,
    },
    #[serde(rename_all = "camelCase")]
    Ceiling { x: Mm, y: Mm },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElectricalPoint {
    pub id: String,
    pub kind: ElectricalKind,
    pub mount: ElectricalMount,
    /// The circuit it is on, as the electrician labels it ("C1", "Kitchen ring").
    #[serde(default)]
    pub circuit: String,
    /// Switches only: the lights this switch turns on.
    #[serde(default)]
    pub controls: Vec<String>,
}

impl ElectricalPoint {
    pub fn on_wall(&self) -> Option<(&str, Side, Mm)> {
        match &self.mount {
            ElectricalMount::Wall {
                wall_id,
                side,
                offset,
                ..
            } => Some((wall_id.as_str(), *side, *offset)),
            ElectricalMount::Ceiling { .. } => None,
        }
    }

    /// Centre height above the floor of a wall point.
    pub fn height(&self) -> Option<Mm> {
        match &self.mount {
            ElectricalMount::Wall { height, .. } => Some(*height),
            ElectricalMount::Ceiling { .. } => None,
        }
    }
}

/// Size limits, shared by commands and the invariant check.
pub mod limits {
    use pw_geom::Mm;
    use std::ops::RangeInclusive;

    pub const CABINET_WIDTH: RangeInclusive<Mm> = 100..=1500;
    pub const FILLER_WIDTH: RangeInclusive<Mm> = 10..=600;
    pub const CABINET_HEIGHT: RangeInclusive<Mm> = 150..=2700;
    pub const CABINET_DEPTH: RangeInclusive<Mm> = 100..=900;
    pub const PLINTH: RangeInclusive<Mm> = 0..=250;
    pub const BOARD: RangeInclusive<Mm> = 8..=40;
    pub const BACK: RangeInclusive<Mm> = 3..=25;
    pub const COUNT: RangeInclusive<u8> = 0..=8;
    pub const WORKTOP_LENGTH: RangeInclusive<Mm> = 100..=6000;
    pub const WORKTOP_DEPTH: RangeInclusive<Mm> = 200..=1500;
    pub const WORKTOP_THICKNESS: RangeInclusive<Mm> = 10..=100;
    /// Worktop left around a cut-out on every side.
    pub const CUTOUT_EDGE: Mm = 40;
    pub const CUTOUT_SIZE: RangeInclusive<Mm> = 20..=1500;
    pub const CUTOUTS: usize = 6;
    pub const FURNITURE_SIZE: RangeInclusive<Mm> = 50..=6000;
    pub const ELEVATION: RangeInclusive<Mm> = 0..=5000;
}
