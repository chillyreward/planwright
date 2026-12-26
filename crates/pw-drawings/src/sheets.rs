//! The drawing set: the plan, the electrical layout and an elevation of every wall face that has
//! cabinets or electrical points, each as a sheet with a title and notes for the title block.

use pw_doc::{DesignDocument, ElectricalKind};
use pw_topology::Room;

use crate::{
    PlanOptions, Shape, cabinet_sections, electrical_code, elevation, elevation_faces, plan, sections_sheet,
};

#[derive(Clone, Debug)]
pub struct Sheet {
    /// "Floor plan", "Electrical layout", "Elevation A".
    pub title: String,
    /// What it shows, under the title.
    pub subtitle: String,
    /// The drawing, in model millimetres (plan space, or elevation space for elevations).
    pub shapes: Vec<Shape>,
    /// Lines for the notes box: a legend, or how to read the drawing.
    pub notes: Vec<String>,
    /// A table printed instead of a drawing (cut lists, bills of materials, quotes). Long tables
    /// run over as many pages as they need.
    pub table: Option<Table>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub columns: Vec<Column>,
    pub rows: Vec<TableRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub title: String,
    /// Share of the table's width (the weights are added up).
    pub weight: f64,
    /// Numbers: right-aligned, in the mono face.
    pub numeric: bool,
}

impl Column {
    pub fn text(title: &str, weight: f64) -> Self {
        Self {
            title: title.into(),
            weight,
            numeric: false,
        }
    }

    pub fn number(title: &str, weight: f64) -> Self {
        Self {
            title: title.into(),
            weight,
            numeric: true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableRow {
    pub cells: Vec<String>,
    /// Headings and totals: semibold, with a rule above.
    pub strong: bool,
}

impl TableRow {
    pub fn plain(cells: Vec<String>) -> Self {
        Self { cells, strong: false }
    }

    pub fn strong(cells: Vec<String>) -> Self {
        Self { cells, strong: true }
    }
}

/// Elevation letters: A, B, … Z, then AA, AB.
fn letter(i: usize) -> String {
    let abc = |k: usize| char::from(b'A' + (k % 26) as u8);
    if i < 26 {
        abc(i).to_string()
    } else {
        format!("{}{}", abc(i / 26 - 1), abc(i))
    }
}

pub fn drawing_set(doc: &DesignDocument, rooms: &[Room]) -> Vec<Sheet> {
    let mut sheets = vec![Sheet {
        title: "Floor plan".into(),
        subtitle: format!(
            "{} rooms · {:.2} m² floor area",
            rooms.len(),
            rooms.iter().map(Room::area_m2).sum::<f64>()
        ),
        shapes: plan(doc, rooms, PlanOptions::default()),
        notes: vec![
            "Dimensions in millimetres.".into(),
            "Wall lengths are measured along wall centrelines.".into(),
            "Dashed outlines: wall units, above the cut.".into(),
            "Numbers on cabinets: their widths.".into(),
        ],
        table: None,
    }];
    if !doc.electrical.is_empty() {
        let mut notes = vec!["Legend:".to_owned()];
        for k in ElectricalKind::ALL {
            let n = doc.electrical.values().filter(|e| e.kind == k).count();
            if n > 0 {
                let code = electrical_code(k);
                let mark = if code.is_empty() {
                    "(x)".to_owned()
                } else {
                    code.to_owned()
                };
                notes.push(format!("{mark}  {} × {n}", k.word()));
            }
        }
        notes.push("Dashed curves: switch to the lights it controls.".into());
        notes.push("Labels under symbols: circuit names.".into());
        sheets.push(Sheet {
            title: "Electrical layout".into(),
            subtitle: format!("{} points", doc.electrical.len()),
            shapes: plan(
                doc,
                rooms,
                PlanOptions {
                    dimensions: false,
                    electrical: true,
                    ..Default::default()
                },
            ),
            notes,
            table: None,
        });
    }
    for (i, (wall, side, name)) in elevation_faces(doc, rooms).into_iter().enumerate() {
        if let Some(e) = elevation(doc, rooms, &wall, side) {
            sheets.push(Sheet {
                title: format!("Elevation {}", letter(i)),
                subtitle: name,
                shapes: e.shapes,
                notes: vec![
                    "Seen from the room, facing the wall.".into(),
                    "Dimensions in millimetres; heights from the finished floor.".into(),
                    "Dashed lines on doors meet at the hinge side.".into(),
                    "Electrical points: h = height to their centre.".into(),
                    "Faint outlines: cabinets and furniture in front of the wall.".into(),
                ],
                table: None,
            });
        }
    }
    let sections = cabinet_sections(doc);
    // Three to a sheet keeps them at 1:20 or larger on A3.
    let pages = sections.chunks(3).count();
    for (k, chunk) in sections.chunks(3).enumerate() {
        sheets.push(Sheet {
            title: if pages > 1 {
                format!("Cabinet sections {} of {pages}", k + 1)
            } else {
                "Cabinet sections".into()
            },
            subtitle: "Cut through the front, wall on the left".into(),
            shapes: sections_sheet(chunk),
            notes: vec![
                "Solid: boards cut by the section.".into(),
                "Thin outlines: boards beyond the cut.".into(),
                "Fronts stand 2 mm off the carcass.".into(),
                "Dimensions in millimetres from the floor.".into(),
                "Unit ids under each title.".into(),
            ],
            table: None,
        });
    }
    sheets
}

#[cfg(test)]
mod tests {
    use super::letter;

    #[test]
    fn elevation_letters_run_past_z() {
        assert_eq!(letter(0), "A");
        assert_eq!(letter(25), "Z");
        assert_eq!(letter(26), "AA");
        assert_eq!(letter(27), "AB");
    }
}
