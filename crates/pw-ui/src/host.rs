//! What the app needs from the platform for files. The desktop app answers with real file
//! dialogs and paths; the browser answers with a file picker and downloads. Nothing in here
//! changes the design: opening hands text to the engine's `file.load` command.

/// A design the person picked to open.
pub struct Opened {
    /// File name to show (and to suggest when saving).
    pub name: String,
    /// Full path, when the platform has paths (desktop).
    pub path: Option<String>,
    pub text: String,
}

pub trait Host {
    /// True on the desktop: designs are saved to paths with the engine's `file.save` command.
    fn has_paths(&self) -> bool;
    /// Starts choosing a design to open. The result arrives later through [`Host::poll_opened`].
    fn choose_open(&mut self);
    /// Desktop: asks where to save and returns the path. The browser returns `None`.
    fn choose_save_path(&mut self, suggested: &str, extension: &str, label: &str) -> Option<String>;
    /// Gives the person a file: in the browser a download; on the desktop a save dialog.
    fn deliver(&mut self, name: &str, mime: &str, text: &str) -> Result<(), String>;
    fn poll_opened(&mut self) -> Option<Result<Opened, String>>;
}

/// For tests and headless use: no files at all.
pub struct NoFiles;

impl Host for NoFiles {
    fn has_paths(&self) -> bool {
        false
    }
    fn choose_open(&mut self) {}
    fn choose_save_path(&mut self, _: &str, _: &str, _: &str) -> Option<String> {
        None
    }
    fn deliver(&mut self, _: &str, _: &str, _: &str) -> Result<(), String> {
        Err("files are not available here".into())
    }
    fn poll_opened(&mut self) -> Option<Result<Opened, String>> {
        None
    }
}
