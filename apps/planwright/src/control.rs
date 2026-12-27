//! The control channel: line-delimited JSON on 127.0.0.1, one request per line:
//! `{ "token": "…", "cmd": "wall.add", "params": { … } }` → `{ "ok": true, "result": … }` or
//! `{ "ok": false, "error": "…" }`. Requests run in the window, one at a time, exactly as a menu
//! would run them (each change one undo step). Every request must carry the token printed at
//! start (or set with PLANWRIGHT_CONTROL_TOKEN); others are refused without running.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use pw_ui::ControlRequest;
use serde_json::{Value, json};

pub struct Channel {
    pub port: u16,
    pub token: String,
    inbox: Receiver<ControlRequest>,
    ctx: Arc<Mutex<Option<eframe::egui::Context>>>,
}

/// A hard-to-guess token from the system's randomness (the OS seeds the std hasher keys).
fn new_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for k in 0..2u64 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(k);
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
        );
        h.write_u32(std::process::id());
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

impl Channel {
    pub fn start(port: u16) -> Result<Self, String> {
        let listener =
            TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("127.0.0.1:{port}: {e}"))?;
        let token = std::env::var("PLANWRIGHT_CONTROL_TOKEN")
            .ok()
            .filter(|t| t.len() >= 16)
            .unwrap_or_else(new_token);
        let (tx, rx) = channel();
        let ctx: Arc<Mutex<Option<eframe::egui::Context>>> = Arc::new(Mutex::new(None));
        let (t, c) = (token.clone(), ctx.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (t, tx, c) = (t.clone(), tx.clone(), c.clone());
                std::thread::spawn(move || serve(stream, &t, &tx, &c));
            }
        });
        Ok(Self {
            port,
            token,
            inbox: rx,
            ctx,
        })
    }

    pub fn attach(&self, ctx: eframe::egui::Context) {
        if let Ok(mut g) = self.ctx.lock() {
            *g = Some(ctx);
        }
    }

    pub fn poll(&self) -> Option<ControlRequest> {
        self.inbox.try_recv().ok()
    }
}

fn serve(
    stream: TcpStream,
    token: &str,
    tx: &Sender<ControlRequest>,
    ctx: &Arc<Mutex<Option<eframe::egui::Context>>>,
) {
    let Ok(mut out) = stream.try_clone() else { return };
    let reader = BufReader::new(stream);
    for line in reader.lines() {
        let Ok(line) = line else { return };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Err(e) => json!({ "ok": false, "error": format!("not JSON: {e}") }),
            Ok(msg) if msg["token"].as_str() != Some(token) => {
                json!({ "ok": false, "error": "wrong or missing token" })
            }
            Ok(msg) => {
                let (done_tx, done_rx) = channel();
                let req = ControlRequest {
                    cmd: msg["cmd"].as_str().unwrap_or_default().to_owned(),
                    params: msg.get("params").cloned().unwrap_or_else(|| json!({})),
                    reply: Box::new(move |r| {
                        let _ = done_tx.send(r);
                    }),
                };
                if tx.send(req).is_err() {
                    return;
                }
                if let Ok(Some(c)) = ctx.lock().map(|g| g.clone()) {
                    c.request_repaint();
                }
                match done_rx.recv() {
                    Ok(Ok(v)) => json!({ "ok": true, "result": v }),
                    Ok(Err(e)) => json!({ "ok": false, "error": e }),
                    Err(_) => return,
                }
            }
        };
        if writeln!(out, "{reply}").is_err() {
            return;
        }
    }
}
