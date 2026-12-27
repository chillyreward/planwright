//! A suggestion waiting for the designer: steps from the AI service, the electrical rules or an
//! agent, drawn over the plan as they would turn out, with Apply (one undo step) and Discard.
//! Nothing changes until Apply.

use egui::{Pos2, Rect, Stroke};
use pw_doc::DesignDocument;
use pw_drawings::Shape;
use pw_engine::Session;
use pw_topology::Room;
use serde_json::{Value, json};

use super::Editor;
use crate::canvas::PlanView;
use crate::theme::TOKENS;

pub struct Suggestion {
    pub title: String,
    /// Where it came from: "electrical rules", "sketch (line finder)", "model: …".
    pub source: String,
    pub steps: Vec<(String, Value)>,
    pub notes: Vec<String>,
    /// The design as it would be, and its plan; `Err` when a step would be refused.
    pub preview: Result<(DesignDocument, Vec<Room>, Vec<Shape>), String>,
    /// What changes: counts of added, removed and changed things.
    pub counts: String,
    /// The design revision it was worked out for: after any other change it is checked again.
    pub revision: u64,
}

fn count(v: &Value, kind: &str, what: &str) -> Vec<String> {
    let n = |k: &str| v[kind][k].as_array().map_or(0, Vec::len);
    let mut out = Vec::new();
    for (k, verb) in [("added", "new"), ("changed", "changed"), ("removed", "removed")] {
        if n(k) > 0 {
            out.push(format!("{} {verb} {what}", n(k)));
        }
    }
    out
}

impl Editor {
    /// Takes `{ title, source, steps: [{ cmd, params }], notes }` and previews it.
    pub fn suggest_from_value(&mut self, session: &Session, p: &Value) -> Result<Value, String> {
        let steps = pw_engine::batch::steps_of(p).map_err(|e| e.to_string())?;
        let notes = p["notes"]
            .as_array()
            .map(|a| a.iter().filter_map(|n| n.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        self.suggest(
            session,
            p["title"].as_str().unwrap_or("Suggestion").to_owned(),
            p["source"].as_str().unwrap_or("agent").to_owned(),
            steps,
            notes,
        );
        Ok(json!({ "pending": true, "counts": self.suggestion.as_ref().map(|s| s.counts.clone()) }))
    }

    pub fn suggest(
        &mut self,
        session: &Session,
        title: String,
        source: String,
        steps: Vec<(String, Value)>,
        notes: Vec<String>,
    ) {
        let preview = match pw_engine::batch::preview_document(session, &steps) {
            Ok(d) => {
                let rooms = pw_topology::detect_rooms(&d);
                let shapes = pw_drawings::plan(&d, &rooms, self.plan_options());
                Ok((d, rooms, shapes))
            }
            Err((i, e)) => Err(format!(
                "step {} ({}) would be refused: {e}",
                i + 1,
                steps.get(i).map_or("?", |(c, _)| c.as_str())
            )),
        };
        let counts = match &preview {
            Ok((d, _, _)) => {
                let v = pw_engine::batch::summary(session.document(), d);
                let mut parts = Vec::new();
                for (kind, what) in [
                    ("walls", "walls"),
                    ("openings", "doors and windows"),
                    ("items", "cabinets and furniture"),
                    ("electrical", "electrical points"),
                    ("rooms", "room names"),
                ] {
                    parts.extend(count(&v, kind, what));
                }
                if parts.is_empty() {
                    "no change".to_owned()
                } else {
                    parts.join(", ")
                }
            }
            Err(_) => String::new(),
        };
        self.suggestion = Some(Suggestion {
            title,
            source,
            steps,
            notes,
            preview,
            counts,
            revision: session.revision(),
        });
    }

    /// Applies the waiting suggestion as one undo step.
    pub fn apply_suggestion(&mut self, session: &mut Session) {
        let Some(s) = self.suggestion.take() else { return };
        let steps: Vec<Value> = s
            .steps
            .iter()
            .map(|(c, p)| json!({ "cmd": c, "params": p }))
            .collect();
        if self
            .run(session, "batch.run", json!({ "steps": steps }))
            .is_some()
        {
            self.message = Some((
                true,
                format!("{}: applied ({}). Undo takes it all back.", s.title, s.counts),
            ));
        } else {
            // Refused: keep it so the designer can read why.
            self.suggestion = Some(s);
        }
    }

    /// Re-checks the suggestion after the design changed underneath it.
    pub(super) fn recheck_suggestion(&mut self, session: &Session) {
        let stale = self
            .suggestion
            .as_ref()
            .is_some_and(|s| s.revision != session.revision());
        if stale && let Some(s) = self.suggestion.take() {
            self.suggest(session, s.title, s.source, s.steps, s.notes);
        }
    }

    /// The plan to draw while a suggestion waits: the design as it would be.
    pub(super) fn suggestion_plan(&self) -> Option<(&[Room], &[Shape], &DesignDocument)> {
        match &self.suggestion {
            Some(Suggestion {
                preview: Ok((d, r, s)),
                ..
            }) => Some((r, s, d)),
            _ => None,
        }
    }

    /// Outlines everything the suggestion adds or changes in the accent colour.
    pub(super) fn paint_suggestion(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        view: &PlanView,
        before: &DesignDocument,
    ) {
        let Some((_, _, d)) = self.suggestion_plan() else {
            return;
        };
        let px = |p: pw_geom::Vec2| view.to_screen(rect, p);
        let stroke = Stroke::new(2.0, TOKENS.accent);
        let new_or_changed = |id: &str, old: Option<bool>| old.is_none_or(|same| !same) && !id.is_empty();
        for o in pw_topology::outline::wall_outlines(d) {
            let old = before
                .walls
                .get(&o.wall_id)
                .map(|w| d.walls.get(&o.wall_id) == Some(w) && before.wall_ends(w) == d.wall_ends(w));
            if new_or_changed(&o.wall_id, old) {
                let band = o.band(0.0, o.frame.len);
                let mut pts: Vec<Pos2> = band.iter().map(|p| px(*p)).collect();
                pts.push(pts[0]);
                painter.add(egui::Shape::line(pts, stroke));
            }
        }
        for it in d.items.values() {
            if before.items.get(&it.id) == Some(it) {
                continue;
            }
            if let Some(f) = pw_topology::placement::item_frame(d, it) {
                let pts: Vec<Pos2> = f.footprint().iter().map(|p| px(*p)).collect();
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
        }
        for e in d.electrical.values() {
            if before.electrical.get(&e.id) == Some(e) {
                continue;
            }
            if let Some((at, _, _)) = pw_topology::placement::electrical_position(d, e) {
                painter.circle_stroke(px(at), 9.0, stroke);
            }
        }
        for o in d.openings.values() {
            if before.openings.get(&o.id) == Some(o) {
                continue;
            }
            if let Some(w) = d.walls.get(&o.wall_id)
                && let Some((a, b)) = d.wall_ends(w)
            {
                let (a, b) = (a.to_vec2(), b.to_vec2());
                let Some(u) = (b - a).normalized() else { continue };
                let c = a + u * o.offset as f64;
                let h = u * (o.width as f64 / 2.0);
                painter.line_segment([px(c - h), px(c + h)], Stroke::new(4.0, TOKENS.accent));
            }
        }
    }
}
