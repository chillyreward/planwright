//! Layer 5: the egui front end, shared by the desktop app and the web build.
//!
//! Panels never change the design directly: they call engine commands, so everything here can
//! also be done from the CLI, MCP or a script.

mod app;
mod assist;
mod canvas;
mod cloud;
mod editor;
mod host;
mod paint;
mod production;
mod props;
pub mod theme;
mod view3d;
mod widgets;

pub use app::PlanwrightApp;
pub use host::{ControlRequest, Host, NoFiles, Opened};

/// Product name, in one place so it can be renamed.
pub const PRODUCT_NAME: &str = "Planwright";
