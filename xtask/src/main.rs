//! Project checks.
//!
//! `cargo xtask ci`     formatting, lints, tests and the layer rule (what CI runs)
//! `cargo xtask layers` only the layer rule
//! `cargo xtask wasm`   compile the web build for wasm32 (needs `rustup target add wasm32-unknown-unknown`)

use std::process::{Command, ExitCode};

/// Every Planwright crate and its layer. A crate may only depend on crates in lower layers, and
/// nothing below layer 5 may depend on a windowing or GPU crate, so the core runs headless, in the
/// CLI, in Python and in tests. A new crate must be added here or the check fails.
const LAYERS: &[(&str, u8)] = &[
    ("pw-geom", 0),
    ("pw-doc", 1),
    ("pw-topology", 2),
    ("pw-mesh", 2),
    ("pw-parametric", 2),
    ("pw-drawings", 3),
    ("pw-cutlist", 3),
    ("pw-engine", 4),
    ("pw-ui", 5),
    ("pw-mcp", 5),
    ("pw-py", 5),
    ("planwright", 6),
    ("planwright-web", 6),
    ("planwright-cli", 6),
];

const UI_ONLY: &[&str] = &[
    "egui",
    "eframe",
    "egui-wgpu",
    "egui-winit",
    "wgpu",
    "winit",
    "rfd",
];

fn main() -> ExitCode {
    let task = std::env::args().nth(1).unwrap_or_default();
    let result = match task.as_str() {
        "ci" => ci(),
        "layers" => layers(),
        "wasm" => wasm(),
        _ => Err("usage: cargo xtask <ci|layers|wasm>".to_owned()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask: {e}");
            ExitCode::FAILURE
        }
    }
}

fn cargo(args: &[&str]) -> Result<(), String> {
    eprintln!("$ cargo {}", args.join(" "));
    let status = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args(args)
        .status()
        .map_err(|e| format!("could not run cargo: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`cargo {}` failed", args.join(" ")))
    }
}

fn ci() -> Result<(), String> {
    cargo(&["fmt", "--all", "--check"])?;
    cargo(&["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"])?;
    cargo(&["test", "--workspace", "--quiet"])?;
    layers()?;
    eprintln!("xtask: ci passed");
    Ok(())
}

fn wasm() -> Result<(), String> {
    cargo(&[
        "build",
        "-p",
        "planwright-web",
        "--target",
        "wasm32-unknown-unknown",
        "--profile",
        "web",
    ])
}

fn layers() -> Result<(), String> {
    let out = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .output()
        .map_err(|e| format!("could not run cargo metadata: {e}"))?;
    let meta: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("bad cargo metadata: {e}"))?;
    let layer = |name: &str| LAYERS.iter().find(|(n, _)| *n == name).map(|(_, l)| *l);
    let mut problems = Vec::new();
    for pkg in meta["packages"].as_array().into_iter().flatten() {
        let name = pkg["name"].as_str().unwrap_or_default();
        if name == "xtask" {
            continue;
        }
        let Some(own) = layer(name) else {
            problems.push(format!(
                "`{name}` has no layer: add it to LAYERS in xtask/src/main.rs"
            ));
            continue;
        };
        for dep in pkg["dependencies"].as_array().into_iter().flatten() {
            let dep_name = dep["name"].as_str().unwrap_or_default();
            if let Some(dl) = layer(dep_name)
                && dl >= own
            {
                problems.push(format!(
                    "`{name}` (layer {own}) depends on `{dep_name}` (layer {dl})"
                ));
            }
            if own < 5 && UI_ONLY.contains(&dep_name) {
                problems.push(format!(
                    "`{name}` (layer {own}) depends on the UI crate `{dep_name}`"
                ));
            }
        }
    }
    if problems.is_empty() {
        eprintln!("xtask: layers ok");
        Ok(())
    } else {
        Err(format!("layer rule broken:\n  {}", problems.join("\n  ")))
    }
}
