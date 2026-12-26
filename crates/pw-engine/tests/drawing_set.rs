//! Stage 5 checkpoint, headless: the example flat with its kitchen and electrical layout exports a
//! drawing set (plan, electrical layout, elevations) as PDF and DXF, and a 3D model as glTF.

#![allow(clippy::unwrap_used, clippy::panic)] // test helpers outside #[test] functions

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
    assert!(pw_engine::problems(s.document()).is_empty());
    s
}

#[test]
fn the_example_kitchen_is_consistent_and_exact() {
    let s = kitchen_flat();
    let d = s.document();
    assert!(d.items.len() >= 20, "{}", d.items.len());
    // Every cabinet panel is a whole number of millimetres and positive.
    for it in d.items.values() {
        for p in pw_parametric::parts(it) {
            assert!(
                p.length > 0 && p.width > 0 && p.thickness > 0,
                "{} {}",
                it.id,
                p.name
            );
        }
    }
}

#[test]
fn the_drawing_set_has_plan_electrical_and_elevations() {
    let mut s = kitchen_flat();
    let r = s
        .execute(
            "export.pdf",
            &json!({ "title": "Example flat", "date": "2026-12-26" }),
        )
        .unwrap();
    let sheets: Vec<String> = r["sheets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    assert!(sheets[0].starts_with("Floor plan"));
    assert!(sheets[1].starts_with("Electrical layout"));
    assert!(
        sheets
            .iter()
            .any(|t| t.starts_with("Elevation A: Living and kitchen"))
    );
    let pdf = r["pdf"].as_str().unwrap();
    assert!(pdf.starts_with("%PDF-1.4") && pdf.trim_end().ends_with("%%EOF") && pdf.is_ascii());
    assert_eq!(pdf.matches("/Type /Page ").count(), sheets.len());

    let dxf = s.execute("export.dxf", &json!({})).unwrap()["dxf"]
        .as_str()
        .unwrap()
        .to_owned();
    for layer in [
        "WALLS",
        "DOORS",
        "WINDOWS",
        "CABINETS",
        "WALL-UNITS",
        "ELECTRICAL",
        "DIMENSIONS",
    ] {
        assert!(dxf.contains(&format!("0\nLAYER\n2\n{layer}\n")), "{layer}");
        assert!(dxf.contains(&format!("\n8\n{layer}\n")), "nothing on {layer}");
    }

    let gltf: Value = serde_json::from_str(
        s.execute("export.gltf", &json!({})).unwrap()["gltf"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(gltf["asset"]["version"], "2.0");
    assert!(gltf["meshes"][0]["primitives"].as_array().unwrap().len() > 5);
}

#[test]
fn an_elevation_shows_the_cabinets_on_its_face() {
    let mut s = kitchen_flat();
    let svg = s
        .execute("export.elevation", &json!({ "wall": "w11", "side": "positive" }))
        .unwrap()["svg"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(svg.contains("Living and kitchen, wall w11"));
    // The widths of the units filled along it, and the 1 100 mm socket height.
    assert!(svg.contains(">800<") || svg.contains(">600<"));
    assert!(
        svg.contains("h 1\u{2009}100") || svg.contains("h 1 100"),
        "socket height label missing"
    );
}
