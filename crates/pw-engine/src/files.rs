//! Every file the engine reads or writes goes through here, so a session can be confined to a
//! few folders (the MCP server and the AI service run that way: an agent can only touch the
//! folders it was given).

use std::path::{Path, PathBuf};

use crate::{CmdError, Session};

fn refuse<T>(msg: String) -> Result<T, CmdError> {
    Err(CmdError::Refused(msg))
}

/// The real path a command may use, or why not. For a write the file need not exist, but its
/// folder must; symbolic links are resolved first, so a link cannot lead outside the roots.
pub(crate) fn allowed(s: &Session, path: &str) -> Result<PathBuf, CmdError> {
    let Some(roots) = s.file_roots() else {
        return Ok(PathBuf::from(path));
    };
    if roots.is_empty() {
        return refuse("this session cannot read or write files; pass the content instead".into());
    }
    let p = Path::new(path);
    let real = match std::fs::canonicalize(p) {
        Ok(r) => r,
        Err(_) => {
            // A new file: its folder must exist and be inside a root.
            let (Some(parent), Some(name)) = (p.parent(), p.file_name()) else {
                return refuse(format!("{path} is not a file path"));
            };
            let parent = if parent.as_os_str().is_empty() {
                Path::new(".")
            } else {
                parent
            };
            match std::fs::canonicalize(parent) {
                Ok(dir) => dir.join(name),
                Err(e) => return refuse(format!("could not use {path}: {e}")),
            }
        }
    };
    if roots.iter().any(|r| real.starts_with(r)) {
        Ok(real)
    } else {
        refuse(format!(
            "{path} is outside the folders this session may use ({})",
            roots
                .iter()
                .map(|r| r.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ))
    }
}

pub(crate) fn read_text(s: &Session, path: &str) -> Result<String, CmdError> {
    let real = allowed(s, path)?;
    std::fs::read_to_string(real).map_err(|e| CmdError::Refused(format!("could not read {path}: {e}")))
}

pub(crate) fn read_bytes(s: &Session, path: &str) -> Result<Vec<u8>, CmdError> {
    let real = allowed(s, path)?;
    std::fs::read(real).map_err(|e| CmdError::Refused(format!("could not read {path}: {e}")))
}

/// Writes beside the target and renames, so a crash mid-write never leaves half a file.
pub(crate) fn write(s: &Session, path: &str, bytes: &[u8]) -> Result<(), CmdError> {
    let real = allowed(s, path)?;
    let mut tmp = real.clone().into_os_string();
    tmp.push(".saving");
    std::fs::write(&tmp, bytes).map_err(|e| CmdError::Refused(format!("could not write {path}: {e}")))?;
    std::fs::rename(&tmp, &real).map_err(|e| CmdError::Refused(format!("could not write {path}: {e}")))
}
