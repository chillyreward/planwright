//! Stage 1 checkpoint: the example script builds a two-bedroom flat headless, with the room areas
//! a tape measure would give, and exports a plan.

use pw_engine::Session;
use serde_json::{Value, json};

#[test]
fn the_example_flat_builds_with_correct_room_areas() {
    let script: Value =
        serde_json::from_str(include_str!("../../../examples/two-bedroom-flat.json")).unwrap();
    let steps: Vec<(String, Value)> = script["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["cmd"].as_str().unwrap().to_owned(), s["params"].clone()))
        .collect();
    let mut s = Session::new();
    s.batch(&steps).unwrap();
    assert!(pw_doc::check(s.document()).is_empty());

    let rooms = s.execute("room.detect", &json!({})).unwrap();
    let area = |name: &str| {
        rooms["rooms"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == name)
            .unwrap()["areaM2"]
            .as_f64()
            .unwrap()
    };
    // Inner faces: outside walls 200 mm, inside walls 100 mm.
    assert_eq!(area("Bedroom 1"), 15.51); // 4.25 × 3.65
    assert_eq!(area("Bedroom 2"), 14.66); // 4.25 × 3.45
    assert_eq!(area("Bathroom"), 5.96); // 2.25 × 2.65
    assert_eq!(area("Living and kitchen"), 32.78); // 5.45 × 4.45 + 3.10 × 2.75

    let svg = s
        .execute("export.svg", &json!({ "title": "Two-bedroom flat" }))
        .unwrap();
    let svg = svg["svg"].as_str().unwrap();
    assert!(
        svg.starts_with("<svg")
            && svg.contains("Bedroom 2")
            && svg.contains("<title>Two-bedroom flat</title>")
    );

    // The whole build is one undo step.
    s.execute("undo", &json!({})).unwrap();
    assert!(s.document().walls.is_empty());
}

#[test]
fn a_saved_design_opens_identical() {
    let mut s = Session::new();
    s.execute(
        "wall.addChain",
        &json!({ "points": [[0, 0], [3000, 0], [3000, 2000]], "thickness": 150 }),
    )
    .unwrap();
    let dir = std::env::temp_dir().join(format!("pw-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.planwright");
    let path = path.to_str().unwrap();
    s.execute("file.save", &json!({ "path": path })).unwrap();
    assert!(!s.is_dirty());
    let mut t = Session::new();
    let r = t.execute("file.open", &json!({ "path": path })).unwrap();
    assert_eq!(r["warnings"], json!([]));
    assert_eq!(t.document(), s.document());
    let _ = std::fs::remove_dir_all(dir);
}
