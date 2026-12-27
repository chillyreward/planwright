//! An MCP (Model Context Protocol) server for Planwright, over stdio (JSON-RPC 2.0, one message
//! per line).
//!
//! Agents get a handful of tools that all come down to engine commands, so an agent can do exactly
//! what the menus, the CLI and scripts can, and nothing else:
//!
//! - `commands`: every command with its parameters;
//! - `run`: one command (a change is one undo step; a refused one changes nothing);
//! - `apply`: several steps as one change, or `preview: true` to see what they would do;
//! - `document`: the design as JSON;
//! - `picture`: the 3D model as an image (quick, or a photo render).
//!
//! Headless, the server owns a session (optionally opened from a file) and file commands are
//! confined to the folders given with `--root` (none: no file access at all). Bridged, it forwards
//! every command to the running desktop app's control channel, so the designer watches the agent
//! work and can undo anything it did.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;

use pw_engine::Session;
use serde_json::{Value, json};

/// Where commands run.
pub enum Backend {
    Local(Box<Session>),
    /// The desktop app's control channel.
    Remote {
        reader: BufReader<TcpStream>,
        writer: TcpStream,
        token: String,
    },
}

impl Backend {
    pub fn connect(addr: &str, token: &str) -> Result<Self, String> {
        let writer = TcpStream::connect(addr).map_err(|e| format!("cannot reach the app at {addr}: {e}"))?;
        let reader = BufReader::new(
            writer
                .try_clone()
                .map_err(|e| format!("cannot use the connection: {e}"))?,
        );
        Ok(Backend::Remote {
            reader,
            writer,
            token: token.to_owned(),
        })
    }

    pub fn exec(&mut self, cmd: &str, params: Value) -> Result<Value, String> {
        match self {
            Backend::Local(s) => s.execute(cmd, &params).map_err(|e| e.to_string()),
            Backend::Remote {
                reader,
                writer,
                token,
            } => {
                let msg = json!({ "token": token, "cmd": cmd, "params": params });
                writeln!(writer, "{msg}").map_err(|e| format!("the app stopped answering: {e}"))?;
                let mut line = String::new();
                reader
                    .read_line(&mut line)
                    .map_err(|e| format!("the app stopped answering: {e}"))?;
                if line.is_empty() {
                    return Err("the app closed the connection".into());
                }
                let v: Value =
                    serde_json::from_str(&line).map_err(|e| format!("bad reply from the app: {e}"))?;
                if v["ok"].as_bool() == Some(true) {
                    Ok(v["result"].clone())
                } else {
                    Err(v["error"].as_str().unwrap_or("the app refused").to_owned())
                }
            }
        }
    }
}

pub const PROTOCOL: &str = "2025-06-18";

fn tools() -> Value {
    let view = json!({
        "type": "object",
        "description": "Orbit view: { yaw, pitch } in degrees around the model",
        "properties": { "yaw": { "type": "number" }, "pitch": { "type": "number" } }
    });
    let walk = json!({
        "type": "object",
        "description": "Stand in the plan: x, y in plan millimetres (+x right, +y down), yaw and pitch in degrees (yaw 0 looks along +x, 90 along +y)",
        "properties": { "x": { "type": "number" }, "y": { "type": "number" }, "yaw": { "type": "number" }, "pitch": { "type": "number" } },
        "required": ["x", "y"]
    });
    json!([
        {
            "name": "commands",
            "description": "Every Planwright command: id, label, parameters (lengths are whole millimetres; plan +x right, +y down) and whether it changes the design.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "run",
            "description": "Runs one command. A change is one undo step; a refused command changes nothing and says why. Use `commands` for ids and parameters.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "e.g. wall.addChain, item.add, export.svg, undo" },
                    "params": { "type": "object" }
                },
                "required": ["command"]
            }
        },
        {
            "name": "apply",
            "description": "Several commands as ONE change: all of them or none, undone in one step. With preview: true nothing changes and the result says what would (added, removed and changed ids), or which step would be refused.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "steps": { "type": "array", "items": { "type": "object", "properties": { "cmd": { "type": "string" }, "params": { "type": "object" } }, "required": ["cmd"] } },
                    "preview": { "type": "boolean" }
                },
                "required": ["steps"]
            }
        },
        {
            "name": "document",
            "description": "The whole design as JSON (schema in the repository's AGENTS.md).",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "picture",
            "description": "A picture of the 3D model: the quick view, or photo: true for a path-traced render (slower; samples 16–64).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "width": { "type": "integer", "minimum": 16, "maximum": 2048 },
                    "height": { "type": "integer", "minimum": 16, "maximum": 2048 },
                    "view": view,
                    "walk": walk,
                    "photo": { "type": "boolean" },
                    "samples": { "type": "integer", "minimum": 1, "maximum": 256 }
                }
            },
            "annotations": { "readOnlyHint": true }
        }
    ])
}

fn text(v: &Value) -> Value {
    let t = match v {
        Value::String(s) => s.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    };
    json!({ "type": "text", "text": t })
}

fn tool_result(r: Result<Value, String>) -> Value {
    match r {
        Ok(content) => json!({ "content": content, "isError": false }),
        Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
    }
}

fn call(backend: &mut Backend, name: &str, args: &Value) -> Result<Value, String> {
    let get = |k: &str| args.get(k).cloned().unwrap_or(Value::Null);
    match name {
        "commands" => backend.exec("help", json!({})).map(|v| json!([text(&v)])),
        "run" => {
            let cmd = args
                .get("command")
                .and_then(Value::as_str)
                .ok_or("`command` is required")?;
            let params = match get("params") {
                Value::Null => json!({}),
                p => p,
            };
            backend.exec(cmd, params).map(|v| json!([text(&v)]))
        }
        "apply" => {
            let steps = get("steps");
            let preview = args.get("preview").and_then(Value::as_bool).unwrap_or(false);
            let cmd = if preview { "batch.preview" } else { "batch.run" };
            backend
                .exec(cmd, json!({ "steps": steps }))
                .map(|v| json!([text(&v)]))
        }
        "document" => backend
            .exec("export.json", json!({}))
            .map(|v| json!([text(&v.get("text").cloned().unwrap_or(v))])),
        "picture" => {
            let photo = args.get("photo").and_then(Value::as_bool).unwrap_or(false);
            let mut p = json!({
                "width": args.get("width").and_then(Value::as_u64).unwrap_or(960).clamp(16, 2048),
                "height": args.get("height").and_then(Value::as_u64).unwrap_or(600).clamp(16, 2048),
            });
            for k in ["view", "walk"] {
                if let Some(v) = args.get(k).filter(|v| v.is_object()) {
                    p[k] = v.clone();
                }
            }
            if photo {
                p["samples"] = json!(
                    args.get("samples")
                        .and_then(Value::as_u64)
                        .unwrap_or(24)
                        .clamp(1, 256)
                );
            }
            let r = backend.exec(if photo { "render.photo" } else { "render.view" }, p)?;
            let data = r["png"].as_str().ok_or("the picture came back empty")?;
            Ok(json!([{ "type": "image", "data": data, "mimeType": "image/png" }]))
        }
        other => Err(format!("unknown tool `{other}`")),
    }
}

/// Handles one JSON-RPC message; `None` for notifications (no reply).
pub fn handle(backend: &mut Backend, msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(Value::as_str).unwrap_or_default();
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
    let result: Result<Value, (i64, String)> = match method {
        "initialize" => {
            let version = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(PROTOCOL)
                .to_owned();
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "planwright", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "Planwright: interior design plans in integer millimetres (plan +x right, +y down). Change the design only through `run` or `apply`; check with `document` or `picture`. Prefer `apply` with preview first for anything larger than one step."
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            Ok(tool_result(call(backend, name, &args)))
        }
        m if m.starts_with("notifications/") => return None,
        _ => Err((-32601, format!("method not found: {method}"))),
    };
    let id = id?;
    Some(match result {
        Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
        Err((code, message)) => {
            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
        }
    })
}

/// Serves until stdin closes.
pub fn serve(backend: &mut Backend, input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => handle(backend, &msg),
            Err(e) => Some(
                json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": format!("parse error: {e}") } }),
            ),
        };
        if let Some(r) = reply {
            writeln!(output, "{r}")?;
            output.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
