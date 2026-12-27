//! Pictures of the 3D model: a quick view (the same shading as the app) and a photo render (path
//! traced, with the sun, the sky and the electrical layout's lights), plus depth, normal and edge
//! passes for guiding an image model.

use pw_mesh::{Image, Orbit, SceneOptions, TraceSettings, Walker, build_scene};
use serde_json::{Value, json};

use crate::params;
use crate::{CmdError, Session};

type R = Result<Value, CmdError>;

pub fn png_bytes(img: &Image) -> Result<Vec<u8>, CmdError> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.width, img.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let mut w = enc
            .write_header()
            .map_err(|e| CmdError::Refused(format!("could not encode the picture: {e}")))?;
        w.write_image_data(&img.rgba)
            .map_err(|e| CmdError::Refused(format!("could not encode the picture: {e}")))?;
    }
    Ok(out)
}

/// Writes a picture to `path`, or returns it as base64 PNG under `key`.
fn deliver(s: &Session, path: Option<&str>, key: &str, img: &Image) -> R {
    let bytes = png_bytes(img)?;
    match path {
        Some(path) => {
            crate::files::write(s, path, &bytes)?;
            Ok(json!({ "path": path, "bytes": bytes.len() }))
        }
        None => Ok(json!({ key: pw_doc::texture::base64_encode(&bytes) })),
    }
}

fn int(p: &Value, key: &str, default: i64, lo: i64, hi: i64) -> Result<i64, CmdError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => match v.as_i64() {
            Some(n) if (lo..=hi).contains(&n) => Ok(n),
            _ => Err(CmdError::Refused(format!(
                "`{key}` is a whole number from {lo} to {hi}"
            ))),
        },
    }
}

fn num(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

/// The scene and camera for `view: { yaw, pitch }` (orbit, degrees) or
/// `walk: { x, y, yaw, pitch }` (plan mm, degrees; ceilings on).
pub fn scene_and_camera(
    s: &Session,
    p: &Value,
    width: u32,
    height: u32,
) -> Result<(pw_mesh::Scene, pw_mesh::Camera, Vec<pw_mesh::CeilingLight>), CmdError> {
    let doc = s.document();
    let rooms = pw_topology::detect_rooms(doc);
    let walk = p.get("walk").filter(|v| v.is_object());
    let scene = build_scene(
        doc,
        &rooms,
        SceneOptions {
            ceilings: walk.is_some(),
            ..Default::default()
        },
    );
    if scene.is_empty() {
        return Err(CmdError::Refused("there is nothing to draw yet".into()));
    }
    let camera = match walk {
        Some(w) => {
            let (Some(x), Some(y)) = (num(w, "x"), num(w, "y")) else {
                return Err(CmdError::Refused("`walk` needs x and y in plan mm".into()));
            };
            let mut k = Walker::new(x, y, num(w, "yaw").unwrap_or(0.0).to_radians() as f32);
            k.pitch = num(w, "pitch").unwrap_or(0.0).clamp(-80.0, 80.0).to_radians() as f32;
            k.camera()
        }
        None => {
            let v = p.get("view").cloned().unwrap_or_else(|| json!({}));
            let mut o = Orbit::default();
            if let Some(y) = num(&v, "yaw") {
                o.yaw = (y as f32).to_radians();
            }
            if let Some(pi) = num(&v, "pitch") {
                o.pitch = (pi.clamp(-89.0, 89.0) as f32).to_radians();
            }
            o.frame(scene.min, scene.max, width as f32 / height.max(1) as f32);
            o.camera()
        }
    };
    let lamps = pw_mesh::ceiling_lights(doc, &rooms);
    Ok((scene, camera, lamps))
}

/// `render.view`: the model as the 3D view shows it.
pub fn render_view(s: &mut Session, p: &Value) -> R {
    let width = int(p, "width", 1280, 16, 8192)? as u32;
    let height = int(p, "height", 800, 16, 8192)? as u32;
    let (scene, camera, _) = scene_and_camera(s, p, width, height)?;
    let img = pw_mesh::render(&scene, &camera, width, height, 2);
    let mut out = deliver(s, params::opt_str(p, "path"), "png", &img)?;
    out["triangles"] = json!(scene.triangle_count());
    Ok(out)
}

/// `render.photo`: a path-traced picture; `guides: true` adds depth, normal and edge passes.
pub fn render_photo(s: &mut Session, p: &Value) -> R {
    let width = int(p, "width", 1280, 16, 4096)? as u32;
    let height = int(p, "height", 800, 16, 4096)? as u32;
    let samples = int(p, "samples", 64, 1, 4096)? as u32;
    let settings = TraceSettings {
        max_bounces: int(p, "bounces", 4, 0, 12)? as u32,
        sun: p.get("sun").and_then(Value::as_bool).unwrap_or(true),
        lights: p.get("lights").and_then(Value::as_bool).unwrap_or(true),
        ..Default::default()
    };
    let (scene, camera, lamps) = scene_and_camera(s, p, width, height)?;
    let lamp_count = lamps.len();
    let tracer = pw_mesh::Tracer::new(&scene, lamps, settings);
    let mut prog = pw_mesh::Progressive::new(tracer, camera, width, height);
    for _ in 0..samples {
        prog.pass();
    }
    let img = prog.image(p.get("denoise").and_then(Value::as_bool).unwrap_or(true));
    let path = params::opt_str(p, "path");
    let mut out = deliver(s, path, "png", &img)?;
    if p.get("guides").and_then(Value::as_bool).unwrap_or(false) {
        let (depth, normal, edges) = prog.guides();
        for (key, g) in [("depth", depth), ("normal", normal), ("edges", edges)] {
            let gp = path.map(|p| {
                let stem = p.strip_suffix(".png").unwrap_or(p);
                format!("{stem}.{key}.png")
            });
            let v = deliver(s, gp.as_deref(), key, &g)?;
            out[key] = v
                .get("path")
                .or_else(|| v.get(key))
                .cloned()
                .unwrap_or(Value::Null);
        }
    }
    out["samples"] = json!(samples);
    out["lights"] = json!(lamp_count);
    out["triangles"] = json!(scene.triangle_count());
    Ok(out)
}
