//! Layer 4: the session and its commands.
//!
//! Everything a user can do is a command with an id and JSON parameters. The editor, keyboard
//! shortcuts, the CLI, the MCP server, scripts and the AI service all call [`Session::execute`], so
//! anything one of them can do, all of them can. A command that changes the design is one undo
//! step, and the document invariants are checked after it: a change that would break one is
//! refused and leaves the design exactly as it was.

use pw_doc::DesignDocument;
use serde_json::{Value, json};

pub mod batch;
mod cmds;
mod elec;
mod files;
mod items;
mod params;
pub mod production;
mod registry;
pub mod render;
pub mod snap;
pub mod suggest;
pub use cmds::opening_defaults;
pub use elec::kind_id as electrical_kind_id;
pub use items::{FILL_WIDTHS, WALL_UNIT_ELEVATION, cabinet_kind_id, choose_widths, furniture_kind_id};
pub use registry::{COMMANDS, CommandSpec};
/// The design file version this engine writes.
pub const SCHEMA_VERSION: u32 = pw_doc::SCHEMA_VERSION;

/// One open design with its undo history.
#[derive(Debug, Default)]
pub struct Session {
    doc: DesignDocument,
    undo: Vec<DesignDocument>,
    redo: Vec<DesignDocument>,
    dirty: bool,
    /// Bumped on every change, so views can cache what they derive from the document.
    revision: u64,
    /// Where the design was last opened from or saved to, when that was a file.
    path: Option<String>,
    /// Notes from the last open (for example, what was fixed in a damaged file).
    warnings: Vec<String>,
    /// Set while a batch runs: commands inside it do not push their own undo steps.
    in_batch: bool,
    /// Folders commands may read and write (resolved). `None`: anywhere (the desktop app, the
    /// CLI); empty: no files at all.
    file_roots: Option<Vec<std::path::PathBuf>>,
}

/// Everything that makes a design inconsistent: the document invariants, then anything that runs
/// into a wall or another item (which needs the wall outlines, so it lives here, not in `pw-doc`).
pub fn problems(doc: &DesignDocument) -> Vec<String> {
    let mut out: Vec<String> = pw_doc::check(doc).into_iter().map(|v| v.message).collect();
    if out.is_empty() {
        out.extend(pw_topology::placement::clashes(doc));
    }
    out
}

/// Undo history is capped so a long session cannot exhaust memory.
pub const UNDO_LIMIT: usize = 500;

#[derive(Clone, Debug, PartialEq)]
pub enum CmdError {
    /// No command has this id. `suggestion` is the closest id, for "did you mean".
    Unknown {
        id: String,
        suggestion: Option<&'static str>,
    },
    /// The command exists but refused these parameters or this state.
    Refused(String),
}

impl std::fmt::Display for CmdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CmdError::Unknown {
                id,
                suggestion: Some(s),
            } => write!(f, "unknown command `{id}`; did you mean `{s}`?"),
            CmdError::Unknown { id, suggestion: None } => write!(f, "unknown command `{id}`"),
            CmdError::Refused(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for CmdError {}

impl From<String> for CmdError {
    fn from(s: String) -> Self {
        CmdError::Refused(s)
    }
}

impl Session {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_document(doc: DesignDocument) -> Self {
        Self {
            doc,
            ..Self::default()
        }
    }

    pub fn document(&self) -> &DesignDocument {
        &self.doc
    }

    /// Confines file commands to these folders (each must exist). `None` lifts the limit.
    pub fn set_file_roots(&mut self, roots: Option<&[std::path::PathBuf]>) -> Result<(), String> {
        self.file_roots = match roots {
            None => None,
            Some(list) => Some(
                list.iter()
                    .map(|r| {
                        std::fs::canonicalize(r)
                            .map_err(|e| format!("cannot use folder {}: {e}", r.display()))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            ),
        };
        Ok(())
    }

    pub fn file_roots(&self) -> Option<&[std::path::PathBuf]> {
        self.file_roots.as_deref()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// True when there are changes since the last save.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn mark_saved(&mut self) {
        self.dirty = false;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Runs a command by id. A command that changes the design is one undo step; if it fails or
    /// would break a document rule, the design is left exactly as it was.
    pub fn execute(&mut self, id: &str, params: &Value) -> Result<Value, CmdError> {
        let spec = registry::find(id).ok_or_else(|| CmdError::Unknown {
            id: id.to_owned(),
            suggestion: registry::closest(id),
        })?;
        if !spec.mutates {
            return (spec.run)(self, params);
        }
        let before = self.doc.clone();
        let result = (spec.run)(self, params).and_then(|v| match problems(&self.doc).into_iter().next() {
            None => Ok(v),
            Some(broken) => Err(CmdError::Refused(broken)),
        });
        match result {
            Ok(v) => {
                if self.doc != before {
                    self.commit(before);
                }
                Ok(v)
            }
            Err(e) => {
                self.doc = before;
                Err(e)
            }
        }
    }

    /// Runs several commands as one undo step: all of them, or none if any fails. Used by scripts,
    /// multi-select edits and (later) AI suggestions.
    pub fn batch(&mut self, steps: &[(String, Value)]) -> Result<Vec<Value>, (usize, CmdError)> {
        if self.in_batch {
            return Err((0, CmdError::Refused("batches cannot be nested".into())));
        }
        let before = self.doc.clone();
        let (undo_len, redo) = (self.undo.len(), self.redo.clone());
        self.in_batch = true;
        let mut out = Vec::with_capacity(steps.len());
        let mut failed = None;
        for (i, (id, p)) in steps.iter().enumerate() {
            match self.execute(id, p) {
                Ok(v) => out.push(v),
                Err(e) => {
                    failed = Some((i, e));
                    break;
                }
            }
        }
        self.in_batch = false;
        self.undo.truncate(undo_len);
        if let Some(f) = failed {
            self.doc = before;
            self.redo = redo;
            return Err(f);
        }
        if self.doc != before {
            self.commit(before);
        }
        Ok(out)
    }

    /// Runs a command on a copy of the design and returns the copy, without touching the session.
    /// The editor uses this to show a drag before it is dropped.
    pub fn preview(&self, id: &str, params: &Value) -> Result<DesignDocument, CmdError> {
        let mut scratch = Session::with_document(self.doc.clone());
        scratch.in_batch = true;
        scratch.execute(id, params)?;
        Ok(scratch.doc)
    }

    /// Runs a command on a copy of the design without checking the document rules afterwards.
    /// Only for drawing what a refused command would have done (a red ghost); never stored.
    pub fn preview_unchecked(&self, id: &str, params: &Value) -> Result<DesignDocument, CmdError> {
        let spec = registry::find(id).ok_or_else(|| CmdError::Unknown {
            id: id.to_owned(),
            suggestion: registry::closest(id),
        })?;
        let mut scratch = Session::with_document(self.doc.clone());
        scratch.in_batch = true;
        (spec.run)(&mut scratch, params)?;
        Ok(scratch.doc)
    }

    fn commit(&mut self, before: DesignDocument) {
        self.revision += 1;
        self.dirty = true;
        if self.in_batch {
            return;
        }
        self.undo.push(before);
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Replaces the design (new or opened), clearing the undo history.
    pub fn replace(&mut self, doc: DesignDocument, path: Option<String>, warnings: Vec<String>) {
        self.doc = doc;
        self.undo.clear();
        self.redo.clear();
        self.dirty = false;
        self.revision += 1;
        self.path = path;
        self.warnings = warnings;
    }

    /// Opens design text. A damaged design is repaired, with a note for each fix, rather than
    /// refused; text that is not a design at all is an error.
    pub fn open_text(&mut self, text: &str, path: Option<String>) -> Result<Vec<String>, CmdError> {
        let mut doc = DesignDocument::from_json(text).map_err(|e| CmdError::Refused(e.to_string()))?;
        let notes = pw_doc::repair(&mut doc);
        self.replace(doc, path, notes.clone());
        Ok(notes)
    }

    pub(crate) fn set_path(&mut self, path: Option<String>) {
        self.path = path;
    }

    pub(crate) fn doc_mut(&mut self) -> &mut DesignDocument {
        &mut self.doc
    }

    pub(crate) fn step_back(&mut self) -> Result<Value, CmdError> {
        if self.in_batch {
            return Err(CmdError::Refused("undo cannot run inside a batch".into()));
        }
        let prev = self
            .undo
            .pop()
            .ok_or_else(|| CmdError::Refused("nothing to undo".into()))?;
        self.redo.push(std::mem::replace(&mut self.doc, prev));
        self.dirty = true;
        self.revision += 1;
        Ok(json!({ "canUndo": self.can_undo(), "canRedo": self.can_redo() }))
    }

    pub(crate) fn step_forward(&mut self) -> Result<Value, CmdError> {
        if self.in_batch {
            return Err(CmdError::Refused("redo cannot run inside a batch".into()));
        }
        let next = self
            .redo
            .pop()
            .ok_or_else(|| CmdError::Refused("nothing to redo".into()))?;
        self.undo.push(std::mem::replace(&mut self.doc, next));
        self.dirty = true;
        self.revision += 1;
        Ok(json!({ "canUndo": self.can_undo(), "canRedo": self.can_redo() }))
    }
}

#[cfg(test)]
mod tests;
