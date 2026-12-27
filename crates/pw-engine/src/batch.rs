//! Running and previewing a list of steps as one change (stage 7). AI suggestions, scripts and
//! agents use these, so whatever they propose is applied whole or not at all, and undoes in one
//! step.

use std::collections::BTreeMap;

use pw_doc::DesignDocument;
use serde_json::{Value, json};

use crate::{CmdError, Session};

type R = Result<Value, CmdError>;

/// At most this many steps in one batch.
pub const MAX_STEPS: usize = 5000;

/// `[{ "cmd": id, "params": {…} }]` from a command's `steps`.
pub fn steps_of(p: &Value) -> Result<Vec<(String, Value)>, CmdError> {
    let list = p
        .get("steps")
        .and_then(Value::as_array)
        .ok_or_else(|| CmdError::Refused("`steps` is a list of { cmd, params }".into()))?;
    if list.len() > MAX_STEPS {
        return Err(CmdError::Refused(format!(
            "at most {MAX_STEPS} steps in one batch"
        )));
    }
    list.iter()
        .enumerate()
        .map(|(i, s)| {
            let cmd = s
                .get("cmd")
                .and_then(Value::as_str)
                .ok_or_else(|| CmdError::Refused(format!("step {}: `cmd` is missing", i + 1)))?;
            if cmd.starts_with("batch.") || matches!(cmd, "undo" | "redo") {
                return Err(CmdError::Refused(format!(
                    "step {}: `{cmd}` cannot run inside a batch",
                    i + 1
                )));
            }
            Ok((
                cmd.to_owned(),
                s.get("params").cloned().unwrap_or_else(|| json!({})),
            ))
        })
        .collect()
}

fn diff<T: PartialEq>(a: &BTreeMap<String, T>, b: &BTreeMap<String, T>) -> Value {
    let added: Vec<&String> = b.keys().filter(|k| !a.contains_key(*k)).collect();
    let removed: Vec<&String> = a.keys().filter(|k| !b.contains_key(*k)).collect();
    let changed: Vec<&String> = a
        .iter()
        .filter(|(k, v)| b.get(*k).is_some_and(|w| w != *v))
        .map(|(k, _)| k)
        .collect();
    json!({ "added": added, "removed": removed, "changed": changed })
}

/// What changes between two designs, by kind of thing, with ids.
pub fn summary(before: &DesignDocument, after: &DesignDocument) -> Value {
    json!({
        "walls": diff(&before.walls, &after.walls),
        "openings": diff(&before.openings, &after.openings),
        "items": diff(&before.items, &after.items),
        "electrical": diff(&before.electrical, &after.electrical),
        "rooms": diff(&before.room_labels, &after.room_labels),
        "materials": diff(&before.materials, &after.materials),
        "production": before.production != after.production,
    })
}

/// `batch.run`: every step or none, as one undo step.
pub fn batch_run(s: &mut Session, p: &Value) -> R {
    let steps = steps_of(p)?;
    let before = s.document().clone();
    match s.batch(&steps) {
        Ok(results) => Ok(json!({
            "steps": results.len(),
            "results": results,
            "summary": summary(&before, s.document()),
        })),
        Err((i, e)) => Err(CmdError::Refused(format!(
            "step {} ({}) was refused, so nothing changed: {e}",
            i + 1,
            steps.get(i).map_or("?", |(c, _)| c.as_str())
        ))),
    }
}

/// `batch.preview`: what the steps would do, without doing it. Refusals are reported, not raised,
/// so a caller can show which step is wrong.
pub fn batch_preview(s: &mut Session, p: &Value) -> R {
    let steps = steps_of(p)?;
    let mut scratch = Session::with_document(s.document().clone());
    scratch.set_file_roots(Some(&[])).map_err(CmdError::Refused)?;
    match scratch.batch(&steps) {
        Ok(_) => {
            let mut out = json!({ "ok": true, "summary": summary(s.document(), scratch.document()) });
            if p.get("document").and_then(Value::as_bool).unwrap_or(false) {
                out["document"] =
                    serde_json::to_value(scratch.document()).map_err(|e| CmdError::Refused(e.to_string()))?;
            }
            Ok(out)
        }
        Err((i, e)) => Ok(json!({
            "ok": false,
            "refused": { "step": i + 1, "cmd": steps.get(i).map(|(c, _)| c.clone()), "why": e.to_string() },
        })),
    }
}

/// The design after the steps, for drawing a preview. `None` with the refusal if a step fails.
pub fn preview_document(s: &Session, steps: &[(String, Value)]) -> Result<DesignDocument, (usize, CmdError)> {
    let mut scratch = Session::with_document(s.document().clone());
    scratch
        .set_file_roots(Some(&[]))
        .map_err(|e| (0, CmdError::Refused(e)))?;
    scratch.batch(steps)?;
    Ok(scratch.document().clone())
}
