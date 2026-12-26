//! `planwright-cli`: the engine without a screen.
//!
//! ```text
//! planwright-cli run --script plan.json [--open in.planwright] [--save out.planwright] [--export plan.svg]
//! planwright-cli exec <command> [json-params] [--open file] [--save file]
//! planwright-cli export <file.planwright> --svg plan.svg [--pdf set.pdf] [--dxf set.dxf] [--gltf model.gltf] [--title "Client name"]
//!     [--production pack.pdf] [--cutlist parts.csv] [--bom bom.csv] [--quote quote.csv]
//! planwright-cli render <file.planwright> --png view.png [view options]
//! planwright-cli info <file.planwright>
//! planwright-cli commands
//! ```
//!
//! A script is a JSON list of steps, `{ "cmd": "wall.add", "params": { … } }`, or an object with a
//! `steps` list. Steps run in order; the first refusal stops the run and names the step.
//!
//! `--png out.png` (with `run`, `exec`, `export` or `render`) draws the 3D model on the CPU:
//! `--size 1280x800`, `--yaw 60 --pitch -35` for the orbit view (degrees; the model is framed),
//! or `--walk 7000,700,0` to stand at plan point (7000, 700) facing 0° with ceilings on.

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
    let title = flag(args, "--title").unwrap_or("Untitled design");
    for (opt, cmd) in [
        ("--pdf", "export.pdf"),
        ("--dxf", "export.dxf"),
        ("--gltf", "export.gltf"),
        ("--production", "export.production"),
        ("--cutlist", "export.cutlist"),
        ("--bom", "export.bom"),
        ("--quote", "export.quote"),
    ] {
        if let Some(path) = flag(args, opt) {
            exec(s, cmd, json!({ "path": path, "title": title }))?;
            done.push(format!("exported {path}"));
        }
    }
    if let Some(path) = flag(args, "--png") {
        let tris = render_png(s, path, args)?;
        done.push(format!("rendered {path} ({tris} triangles)"));
    }
    Ok(done)
}

fn number<T: std::str::FromStr>(text: &str, what: &str) -> Result<T, String> {
    text.trim()
        .parse()
        .map_err(|_| format!("{what}: `{text}` is not a number"))
}

/// Draws the 3D model to a PNG. Returns the number of triangles drawn.
fn render_png(s: &Session, path: &str, args: &[String]) -> Result<usize, String> {
    use pw_mesh::{Orbit, SceneOptions, Walker, build_scene};
    let (width, height) = match flag(args, "--size") {
        Some(t) => {
            let (w, h) = t.split_once('x').ok_or("--size is WIDTHxHEIGHT, e.g. 1280x800")?;
            (number::<u32>(w, "--size")?, number::<u32>(h, "--size")?)
        }
        None => (1280, 800),
    };
    if !(16..=8192).contains(&width) || !(16..=8192).contains(&height) {
        return Err("--size must be between 16 and 8192 pixels each way".into());
    }
    let doc = s.document();
    let rooms = pw_topology::detect_rooms(doc);
    let walk = flag(args, "--walk");
    let scene = build_scene(
        doc,
        &rooms,
        SceneOptions {
            ceilings: walk.is_some(),
            ..Default::default()
        },
    );
    let camera = match walk {
        Some(t) => {
            let parts: Vec<&str> = t.split(',').collect();
            let [x, y, yaw] = parts.as_slice() else {
                return Err("--walk is x,y,yawDegrees in plan millimetres".into());
            };
            Walker::new(
                number(x, "--walk")?,
                number(y, "--walk")?,
                number::<f32>(yaw, "--walk")?.to_radians(),
            )
            .camera()
        }
        None => {
            let mut o = Orbit::default();
            if let Some(y) = flag(args, "--yaw") {
                o.yaw = number::<f32>(y, "--yaw")?.to_radians();
            }
            if let Some(p) = flag(args, "--pitch") {
                o.pitch = number::<f32>(p, "--pitch")?.clamp(-89.0, 89.0).to_radians();
            }
            o.frame(scene.min, scene.max, width as f32 / height as f32);
            o.camera()
        }
    };
    let img = pw_mesh::render(&scene, &camera, width, height, 2);
    let file = std::fs::File::create(path).map_err(|e| format!("could not write {path}: {e}"))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = enc.write_header().map_err(|e| format!("{path}: {e}"))?;
    writer
        .write_image_data(&img.rgba)
        .map_err(|e| format!("{path}: {e}"))?;
    Ok(scene.triangle_count())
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
        Some("render") => {
            let file = args.get(1).ok_or("render needs a .planwright file")?;
            if flag(args, "--png").is_none() {
                return Err("render needs --png <out.png>".into());
            }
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
            "usage: planwright-cli <run|exec|export|render|info|commands> (see --help in the source header)"
                .into(),
        ),
    }
}
