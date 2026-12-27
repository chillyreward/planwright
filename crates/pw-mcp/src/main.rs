//! `planwright-mcp`: the MCP server.
//!
//! ```text
//! planwright-mcp [--open design.planwright] [--root folder]…      headless; files only under the roots
//! planwright-mcp --connect 127.0.0.1:7341 [--token …]             drive the running app
//! ```
//! The token can also come from `PLANWRIGHT_CONTROL_TOKEN`. Logs go to stderr; stdout is the
//! protocol.

use std::process::ExitCode;

use pw_engine::Session;
use pw_mcp::{Backend, serve};
use serde_json::json;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let values = |name: &str| -> Vec<String> {
        args.windows(2)
            .filter(|w| w[0] == name)
            .map(|w| w[1].clone())
            .collect()
    };
    let mut backend = if let Some(addr) = values("--connect").first() {
        let token = values("--token")
            .first()
            .cloned()
            .or_else(|| std::env::var("PLANWRIGHT_CONTROL_TOKEN").ok())
            .unwrap_or_default();
        match Backend::connect(addr, &token) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("planwright-mcp: {e}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        let mut s = Session::new();
        if let Some(path) = values("--open").first()
            && let Err(e) = s.execute("file.open", &json!({ "path": path }))
        {
            eprintln!("planwright-mcp: {e}");
            return ExitCode::FAILURE;
        }
        let roots: Vec<std::path::PathBuf> = values("--root").into_iter().map(Into::into).collect();
        if let Err(e) = s.set_file_roots(Some(&roots)) {
            eprintln!("planwright-mcp: {e}");
            return ExitCode::FAILURE;
        }
        Backend::Local(Box::new(s))
    };
    let stdin = std::io::stdin();
    match serve(&mut backend, stdin.lock(), std::io::stdout()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("planwright-mcp: {e}");
            ExitCode::FAILURE
        }
    }
}
