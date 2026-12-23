//! `planwright-cli`: the engine without a screen.
//!
//! ```text
//! planwright-cli run --script plan.json [--open in.planwright] [--save out.planwright] [--export plan.svg]
//! planwright-cli exec <command> [json-params] [--open file] [--save file]
//! planwright-cli export <file.planwright> --svg plan.svg
//! planwright-cli info <file.planwright>
//! planwright-cli commands
//! ```
//!
//! A script is a JSON list of steps, `{ "cmd": "wall.add", "params": { … } }`, or an object with a
//! `steps` list. Steps run in order; the first refusal stops the run and names the step.

use std::process::ExitCode;

use pw_engine::Session;
use serde_json::{Value, json};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(out) => {
            if !out.is_empty() {
                println!("{out}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("planwright-cli: {e}");
            ExitCode::FAILURE
        }
    }
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn exec(s: &mut Session, id: &str, p: Value) -> Result<Value, String> {
    s.execute(id, &p).map_err(|e| format!("{id}: {e}"))
}

fn open_and_save(s: &mut Session, args: &[String]) -> Result<(), String> {
    if let Some(path) = flag(args, "--open") {
        let r = exec(s, "file.open", json!({ "path": path }))?;
        warn(&r);
    }
    Ok(())
}

fn finish(s: &mut Session, args: &[String]) -> Result<Vec<String>, String> {
    let mut done = Vec::new();
    if let Some(path) = flag(args, "--save") {
        exec(s, "file.save", json!({ "path": path }))?;
        done.push(format!("saved {path}"));
    }
    if let Some(path) = flag(args, "--export").or_else(|| flag(args, "--svg")) {
        exec(s, "export.svg", json!({ "path": path }))?;
        done.push(format!("exported {path}"));
    }
    Ok(done)
}

fn warn(r: &Value) {
    for w in r["warnings"].as_array().into_iter().flatten() {
        if let Some(w) = w.as_str() {
            eprintln!("warning: {w}");
        }
    }
}

fn run(args: &[String]) -> Result<String, String> {
    let mut s = Session::new();
    match args.first().map(String::as_str) {
        Some("run") => {
            let path = flag(args, "--script").ok_or("run needs --script <file.json>")?;
            let text = std::fs::read_to_string(path).map_err(|e| format!("could not read {path}: {e}"))?;
            let script: Value =
                serde_json::from_str(&text).map_err(|e| format!("{path} is not valid JSON: {e}"))?;
            let steps = script
                .get("steps")
                .unwrap_or(&script)
                .as_array()
                .ok_or("a script is a list of steps")?;
            open_and_save(&mut s, args)?;
            let batch: Vec<(String, Value)> = steps
                .iter()
                .enumerate()
                .map(|(i, st)| {
                    let cmd = st
                        .get("cmd")
                        .and_then(Value::as_str)
                        .ok_or(format!("step {} has no `cmd`", i + 1))?;
                    Ok((
                        cmd.to_owned(),
                        st.get("params").cloned().unwrap_or_else(|| json!({})),
                    ))
                })
                .collect::<Result<_, String>>()?;
            s.batch(&batch)
                .map_err(|(i, e)| format!("step {} ({}): {e}", i + 1, batch[i].0))?;
            let info = exec(&mut s, "doc.info", json!({}))?;
            let rooms = exec(&mut s, "room.detect", json!({}))?;
            let mut out = vec![format!(
                "{} steps ok: {} walls, {} openings, {} rooms, {} m² of floor",
                batch.len(),
                info["walls"],
                info["openings"],
                info["rooms"],
                rooms["totalAreaM2"]
            )];
            for r in rooms["rooms"].as_array().into_iter().flatten() {
                out.push(format!(
                    "  {:<14} {:>7.2} m²",
                    r["name"].as_str().unwrap_or("Room"),
                    r["areaM2"].as_f64().unwrap_or(0.0)
                ));
            }
            out.extend(finish(&mut s, args)?);
            Ok(out.join("\n"))
        }
        Some("exec") => {
            let id = args.get(1).ok_or("exec needs a command id")?;
            let params = match args.get(2).filter(|a| !a.starts_with("--")) {
                Some(p) => serde_json::from_str(p).map_err(|e| format!("params are not valid JSON: {e}"))?,
                None => json!({}),
            };
            open_and_save(&mut s, args)?;
            let r = exec(&mut s, id, params)?;
            let mut out = vec![serde_json::to_string_pretty(&r).map_err(|e| e.to_string())?];
            out.extend(finish(&mut s, args)?);
            Ok(out.join("\n"))
        }
        Some("export") => {
            let file = args.get(1).ok_or("export needs a .planwright file")?;
            warn(&exec(&mut s, "file.open", json!({ "path": file }))?);
            Ok(finish(&mut s, args)?.join("\n"))
        }
        Some("info") => {
            let file = args.get(1).ok_or("info needs a .planwright file")?;
            warn(&exec(&mut s, "file.open", json!({ "path": file }))?);
            let info = exec(&mut s, "doc.info", json!({}))?;
            let rooms = exec(&mut s, "room.detect", json!({}))?;
            serde_json::to_string_pretty(&json!({ "info": info, "rooms": rooms["rooms"] }))
                .map_err(|e| e.to_string())
        }
        Some("commands") => {
            let list = exec(&mut s, "help", json!({}))?;
            Ok(list
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| {
                    format!(
                        "{:<20} {}\n{:<20} {}",
                        c["id"].as_str().unwrap_or(""),
                        c["label"].as_str().unwrap_or(""),
                        "",
                        c["params"].as_str().unwrap_or("")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"))
        }
        _ => Err(
            "usage: planwright-cli <run|exec|export|info|commands> (see --help in the source header)".into(),
        ),
    }
}
