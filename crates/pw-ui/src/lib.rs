//! Layer 5: the egui front end, shared by the desktop app and the web build.
//!
//! Panels never change the design directly: they call engine commands through
//! [`PlanwrightApp::run`], so everything here can also be done from the CLI, MCP or a script.

mod app;
mod canvas;
pub mod theme;

pub use app::PlanwrightApp;

/// Product name, in one place so it can be renamed.
pub const PRODUCT_NAME: &str = "Planwright";
