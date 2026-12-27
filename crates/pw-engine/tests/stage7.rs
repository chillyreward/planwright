//! Stage 7 through the commands: suggestions change nothing until applied, applying is one undo
//! step, a refused step leaves the design as it was, and file access can be confined.

#![allow(clippy::unwrap_used, clippy::panic)]

use pw_engine::Session;
use serde_json::{Value, json};

fn kitchen_flat() -> Session {
    let script: Value = serde_json::from_str(include_str!("../../../examples/kitchen-flat.json")).unwrap();
    let steps: Vec<(String, Value)> = script["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["cmd"].as_str().unwrap().to_owned(), s["params"].clone()))
        .collect();
    let mut s = Session::new();
    s.batch(&steps).unwrap();
    s
}

fn without_electrical() -> Session {
    let mut s = kitchen_flat();
    let ids: Vec<String> = s.document().electrical.keys().cloned().collect();
    s.execute("electrical.delete", &json!({ "points": ids })).unwrap();
    s
}

#[test]
fn electrical_suggestions_change_nothing_until_applied_and_undo_in_one_step() {
    let mut s = without_electrical();
    let before = s.document().clone();
    let rev = s.revision();
    let sug = s.execute("electrical.suggest", &json!({})).unwrap();
    assert_eq!(s.revision(), rev, "suggesting changed the design");
    assert_eq!(s.document(), &before);
    let steps = sug["steps"].as_array().unwrap();
    let kinds: Vec<&str> = steps
        .iter()
        .filter(|st| st["cmd"] == "electrical.add")
        .filter_map(|st| st["params"]["kind"].as_str())
        .collect();
    for k in ["doubleSocket", "light", "switch"] {
        assert!(kinds.contains(&k), "no {k} in {kinds:?}");
    }
    s.execute("batch.run", &json!({ "steps": steps })).unwrap();
    let after = s.document().clone();
    // Every room got at least one light, and every switch works lights that exist.
    let rooms = pw_topology::detect_rooms(&after);
    for r in &rooms {
        let lit = after.electrical.values().any(|e| {
            e.kind.on_ceiling()
                && pw_topology::placement::electrical_position(&after, e)
                    .is_some_and(|(at, _, _)| pw_geom::point_in_polygon(at, &r.floor))
        });
        assert!(lit, "{} has no light", r.caption());
    }
    for e in after
        .electrical
        .values()
        .filter(|e| e.kind == pw_doc::ElectricalKind::Switch)
    {
        assert!(!e.controls.is_empty(), "switch {} controls nothing", e.id);
    }
    // No socket behind a cabinet, in a window or a door.
    assert!(pw_engine::problems(&after).is_empty());
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.document(), &before);
}

#[test]
fn rules_can_be_switched_off_and_changed() {
    let mut s = without_electrical();
    let only_lights = json!({ "rules": {
        "roomLights": { "spotlights": true, "m2PerLight": 4.0, "circuit": "L1" }
    } });
    let sug = s.execute("electrical.suggest", &only_lights).unwrap();
    let steps = sug["steps"].as_array().unwrap();
    assert!(!steps.is_empty());
    assert!(steps.iter().all(|st| st["params"]["kind"] == "spotlight"));
    let bad = s.execute(
        "electrical.suggest",
        &json!({ "rules": { "roomLights": { "spotlights": "yes" } } }),
    );
    assert!(bad.is_err());
}

#[test]
fn a_batch_is_all_or_nothing_and_previews_say_which_step_fails() {
    let mut s = Session::new();
    let steps = json!([
        { "cmd": "wall.addChain", "params": { "points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true } },
        { "cmd": "opening.add", "params": { "wall": "w1", "kind": "door", "offset": 100, "width": 900 } }
    ]);
    let pv = s.execute("batch.preview", &json!({ "steps": steps })).unwrap();
    assert_eq!(pv["ok"], false);
    assert_eq!(pv["refused"]["step"], 2);
    let err = s.execute("batch.run", &json!({ "steps": steps })).unwrap_err();
    assert!(err.to_string().contains("step 2"), "{err}");
    assert!(s.document().walls.is_empty());
    assert!(!s.can_undo());
    // Nested batches and undo inside a batch are refused before anything runs.
    let nested = json!([{ "cmd": "batch.run", "params": { "steps": [] } }]);
    assert!(s.execute("batch.run", &json!({ "steps": nested })).is_err());
}

#[test]
fn a_confined_session_cannot_read_or_write_outside_its_folders() {
    let dir = std::env::temp_dir().join(format!("pw-roots-{}", std::process::id()));
    let inside = dir.join("in");
    std::fs::create_dir_all(&inside).unwrap();
    let mut s = Session::new();
    s.set_file_roots(Some(std::slice::from_ref(&inside))).unwrap();
    s.execute("wall.add", &json!({ "from": [0, 0], "to": [3000, 0] }))
        .unwrap();
    let ok = inside.join("a.planwright");
    s.execute("file.save", &json!({ "path": ok.to_string_lossy() }))
        .unwrap();
    assert!(ok.exists());
    // Outside, and through `..`, are refused.
    let out = dir.join("b.planwright");
    assert!(
        s.execute("file.save", &json!({ "path": out.to_string_lossy() }))
            .is_err()
    );
    let sneaky = inside.join("..").join("c.planwright");
    assert!(
        s.execute("export.svg", &json!({ "path": sneaky.to_string_lossy() }))
            .is_err()
    );
    assert!(!out.exists() && !dir.join("c.planwright").exists());
    assert!(
        s.execute("file.open", &json!({ "path": "/etc/hostname" }))
            .is_err()
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn photo_renders_and_guides_come_back_as_pictures() {
    let mut s = kitchen_flat();
    let r = s
        .execute(
            "render.photo",
            &json!({ "width": 48, "height": 32, "samples": 2, "walk": { "x": 1300, "y": 1900, "yaw": -90 }, "guides": true }),
        )
        .unwrap();
    for k in ["png", "depth", "normal", "edges"] {
        let b = pw_doc::texture::base64_decode(r[k].as_str().unwrap()).unwrap();
        assert_eq!(&b[..8], b"\x89PNG\r\n\x1a\n", "{k}");
    }
    assert!(r["lights"].as_u64().unwrap() > 0);
}
