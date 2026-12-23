//! Layer 4: the session and its commands.
//!
//! Everything a user can do is a command with an id and JSON parameters. The editor, keyboard
//! shortcuts, the CLI, the MCP server, scripts and the AI service all call [`Session::execute`], so
//! anything one of them can do, all of them can. Commands that change the design are undoable.

use pw_doc::DesignDocument;
use serde_json::{Value, json};

mod registry;
pub use registry::{COMMANDS, CommandSpec};

/// One open design with its undo history.
#[derive(Debug, Default)]
pub struct Session {
    doc: DesignDocument,
    undo: Vec<DesignDocument>,
    redo: Vec<DesignDocument>,
    dirty: bool,
}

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

    /// Runs a command by id. A command that changes the design is one undo step; if it fails, the
    /// design is left exactly as it was.
    pub fn execute(&mut self, id: &str, params: &Value) -> Result<Value, CmdError> {
        let spec = COMMANDS
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| CmdError::Unknown {
                id: id.to_owned(),
                suggestion: registry::closest(id),
            })?;
        if !spec.mutates {
            return (spec.run)(self, params);
        }
        let before = self.doc.clone();
        match (spec.run)(self, params) {
            Ok(v) => {
                if self.doc != before {
                    self.undo.push(before);
                    self.redo.clear();
                    self.dirty = true;
                }
                Ok(v)
            }
            Err(e) => {
                self.doc = before;
                Err(e)
            }
        }
    }

    pub(crate) fn doc_mut(&mut self) -> &mut DesignDocument {
        &mut self.doc
    }

    pub(crate) fn step_back(&mut self) -> Result<Value, CmdError> {
        let prev = self
            .undo
            .pop()
            .ok_or_else(|| CmdError::Refused("nothing to undo".into()))?;
        self.redo.push(std::mem::replace(&mut self.doc, prev));
        self.dirty = true;
        Ok(json!({ "canUndo": self.can_undo(), "canRedo": self.can_redo() }))
    }

    pub(crate) fn step_forward(&mut self) -> Result<Value, CmdError> {
        let next = self
            .redo
            .pop()
            .ok_or_else(|| CmdError::Refused("nothing to redo".into()))?;
        self.undo.push(std::mem::replace(&mut self.doc, next));
        self.dirty = true;
        Ok(json!({ "canUndo": self.can_undo(), "canRedo": self.can_redo() }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_misspelt_command_suggests_the_right_one() {
        let err = Session::new().execute("doc.inf", &json!({})).unwrap_err();
        assert_eq!(
            err,
            CmdError::Unknown {
                id: "doc.inf".into(),
                suggestion: Some("doc.info")
            }
        );
    }

    #[test]
    fn a_change_can_be_undone_and_redone() {
        let mut s = Session::new();
        s.execute("doc.setGrid", &json!({ "size": 50 })).unwrap();
        assert_eq!(s.document().meta.grid_size, 50);
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(s.document().meta.grid_size, 100);
        s.execute("redo", &json!({})).unwrap();
        assert_eq!(s.document().meta.grid_size, 50);
    }

    #[test]
    fn a_refused_change_leaves_the_design_untouched() {
        let mut s = Session::new();
        assert!(s.execute("doc.setGrid", &json!({ "size": -5 })).is_err());
        assert!(!s.can_undo() && !s.is_dirty());
    }

    #[test]
    fn every_command_id_is_unique() {
        let mut ids: Vec<_> = COMMANDS.iter().map(|c| c.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), COMMANDS.len());
    }
}
