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

/// A command from outside the window (the MCP server, a script) through the desktop app's
/// control channel. The app runs it like a menu would and answers through `reply`.
pub struct ControlRequest {
    pub cmd: String,
    pub params: serde_json::Value,
    pub reply: Box<dyn FnOnce(Result<serde_json::Value, String>) + Send>,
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
    /// Starts choosing a picture (PNG or JPEG) for a texture. The bytes arrive later through
    /// [`Host::poll_image`]. Hosts without files do nothing.
    fn choose_image(&mut self) {}
    /// The picture chosen with [`Host::choose_image`]: its file name and bytes.
    fn poll_image(&mut self) -> Option<Result<(String, Vec<u8>), String>> {
        None
    }
    /// Starts choosing a floor plan to read (a photo, a scan or a PDF). The bytes arrive later
    /// through [`Host::poll_plan`].
    fn choose_plan(&mut self) {}
    fn poll_plan(&mut self) -> Option<Result<(String, Vec<u8>), String>> {
        None
    }
    /// Gives the person a binary file (a PNG render): a download, or a save dialog.
    fn deliver_bytes(&mut self, _name: &str, _mime: &str, _bytes: &[u8]) -> Result<(), String> {
        Err("files are not available here".into())
    }
    /// Called once with the window's context, so a host can wake the window when something
    /// arrives from outside.
    fn attach(&mut self, _ctx: &egui::Context) {}
    /// The next command from the control channel, if the host has one.
    fn poll_control(&mut self) -> Option<ControlRequest> {
        None
    }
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
