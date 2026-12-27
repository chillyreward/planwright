//! The server through the protocol, as an MCP client sees it.

use super::*;

fn rpc(b: &mut Backend, id: i64, method: &str, params: Value) -> Value {
    handle(
        b,
        &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }),
    )
    .unwrap_or(Value::Null)
}

fn local() -> Backend {
    let mut s = Session::new();
    let _ = s.set_file_roots(Some(&[]));
    Backend::Local(Box::new(s))
}

#[test]
fn an_agent_can_list_tools_draw_walls_preview_apply_and_undo() {
    let mut b = local();
    let init = rpc(
        &mut b,
        1,
        "initialize",
        json!({ "protocolVersion": "2025-06-18" }),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert!(
        handle(
            &mut b,
            &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
        )
        .is_none()
    );
    let tools = rpc(&mut b, 2, "tools/list", json!({}));
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(names, ["commands", "run", "apply", "document", "picture"]);

    let room = json!({ "steps": [
        { "cmd": "wall.addChain", "params": { "points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true } },
        { "cmd": "opening.add", "params": { "wall": "w1", "kind": "window", "offset": 2000, "width": 1200 } }
    ] });
    // Preview changes nothing.
    let pv = rpc(
        &mut b,
        3,
        "tools/call",
        json!({ "name": "apply", "arguments": { "steps": room["steps"], "preview": true } }),
    );
    assert_eq!(pv["result"]["isError"], false, "{pv}");
    let doc = rpc(
        &mut b,
        4,
        "tools/call",
        json!({ "name": "document", "arguments": {} }),
    );
    let text = doc["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(text.contains("\"walls\": {}"), "{text}");
    // Apply: one undo step brings the empty design back.
    let ap = rpc(
        &mut b,
        5,
        "tools/call",
        json!({ "name": "apply", "arguments": { "steps": room["steps"] } }),
    );
    assert_eq!(ap["result"]["isError"], false, "{ap}");
    let Backend::Local(s) = &b else { return };
    assert_eq!(s.document().walls.len(), 4);
    assert_eq!(s.document().openings.len(), 1);
    let un = rpc(
        &mut b,
        6,
        "tools/call",
        json!({ "name": "run", "arguments": { "command": "undo" } }),
    );
    assert_eq!(un["result"]["isError"], false);
    let Backend::Local(s) = &b else { return };
    assert!(s.document().walls.is_empty() && s.document().openings.is_empty());
}

#[test]
fn a_refused_step_changes_nothing_and_is_reported() {
    let mut b = local();
    let bad = json!({ "steps": [
        { "cmd": "wall.add", "params": { "from": [0, 0], "to": [3000, 0] } },
        { "cmd": "opening.add", "params": { "wall": "w1", "kind": "door", "offset": 100, "width": 900 } }
    ] });
    let r = rpc(
        &mut b,
        1,
        "tools/call",
        json!({ "name": "apply", "arguments": bad }),
    );
    assert_eq!(r["result"]["isError"], true, "{r}");
    let msg = r["result"]["content"][0]["text"].as_str().unwrap_or_default();
    assert!(msg.contains("step 2"), "{msg}");
    let Backend::Local(s) = &b else { return };
    assert!(s.document().walls.is_empty());
}

#[test]
fn files_outside_the_given_folders_are_refused() {
    let mut b = local();
    let r = rpc(
        &mut b,
        1,
        "tools/call",
        json!({ "name": "run", "arguments": { "command": "file.save", "params": { "path": "/tmp/planwright-mcp-test.planwright" } } }),
    );
    assert_eq!(r["result"]["isError"], true);
    assert!(!std::path::Path::new("/tmp/planwright-mcp-test.planwright").exists());
}

#[test]
fn a_picture_comes_back_as_an_image() {
    let mut b = local();
    rpc(
        &mut b,
        1,
        "tools/call",
        json!({ "name": "run", "arguments": { "command": "wall.addChain", "params": { "points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true } } }),
    );
    let r = rpc(
        &mut b,
        2,
        "tools/call",
        json!({ "name": "picture", "arguments": { "width": 64, "height": 40 } }),
    );
    assert_eq!(r["result"]["content"][0]["type"], "image", "{r}");
    assert_eq!(r["result"]["content"][0]["mimeType"], "image/png");
    let unknown = rpc(&mut b, 3, "nope", json!({}));
    assert_eq!(unknown["error"]["code"], -32601);
}
