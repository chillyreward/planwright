//! The command registry. Stage 1 adds the wall, opening and room commands here.

use serde_json::{Value, json};

use crate::{CmdError, Session};

/// One user-visible action.
pub struct CommandSpec {
    /// Stable id, `group.verb` in camelCase. Never renamed once shipped.
    pub id: &'static str,
    /// What the menu and the command palette show.
    pub label: &'static str,
    /// Parameters, for the CLI and agents: `name: type (default) — meaning`.
    pub params: &'static str,
    /// True when the command can change the design (it then becomes one undo step).
    pub mutates: bool,
    pub run: fn(&mut Session, &Value) -> Result<Value, CmdError>,
}

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "doc.info",
        label: "Design information",
        params: "",
        mutates: false,
        run: |s, _| {
            let d = s.document();
            Ok(json!({
                "schemaVersion": d.schema_version,
                "vertices": d.vertices.len(),
                "walls": d.walls.len(),
                "openings": d.openings.len(),
                "gridSize": d.meta.grid_size,
                "dirty": s.is_dirty(),
            }))
        },
    },
    CommandSpec {
        id: "doc.setGrid",
        label: "Set grid size",
        params: "size: integer mm, 10..=1000 — snapping and display grid",
        mutates: true,
        run: |s, p| {
            let size = p
                .get("size")
                .and_then(Value::as_i64)
                .ok_or_else(|| CmdError::Refused("`size` is required, in whole millimetres".into()))?;
            if !(10..=1000).contains(&size) {
                return Err(CmdError::Refused(format!(
                    "grid size must be 10 to 1000 mm, not {size}"
                )));
            }
            s.doc_mut().meta.grid_size = size;
            Ok(json!({ "gridSize": size }))
        },
    },
    CommandSpec {
        id: "undo",
        label: "Undo",
        params: "",
        mutates: false,
        run: |s, _| s.step_back(),
    },
    CommandSpec {
        id: "redo",
        label: "Redo",
        params: "",
        mutates: false,
        run: |s, _| s.step_forward(),
    },
];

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
