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

#[test]
fn every_cabinet_is_in_a_section_and_the_set_ends_with_them() {
    let s = kitchen_flat();
    let d = s.document();
    let sections = pw_drawings::cabinet_sections(d);
    for it in d.items.values() {
        if let pw_doc::ItemKind::Cabinet(c) = &it.kind
            && c.kind != pw_doc::CabinetKind::Filler
        {
            assert!(
                sections.iter().filter(|x| x.items.contains(&it.id)).count() == 1,
                "{} is in exactly one section",
                it.id
            );
        }
    }
    let rooms = pw_topology::detect_rooms(d);
    let set = pw_drawings::drawing_set(d, &rooms);
    assert!(set.last().unwrap().title.starts_with("Cabinet sections"));
    // Every section's cut boards are drawn solid.
    for x in &sections {
        assert!(x.shapes.iter().any(|sh| matches!(
            sh,
            pw_drawings::Shape::Polygon {
                ink: pw_drawings::Ink::Cut,
                ..
            }
        )));
    }
}

#[test]
fn an_elevation_shows_what_stands_in_front_of_the_wall() {
    let s = kitchen_flat();
    let d = s.document();
    let rooms = pw_topology::detect_rooms(d);
    let faces = pw_drawings::elevation_faces(d, &rooms);
    let beyond = faces.iter().any(|(w, side, _)| {
        pw_drawings::elevation(d, &rooms, w, *side)
            .unwrap()
            .shapes
            .iter()
            .any(|sh| {
                matches!(
                    sh,
                    pw_drawings::Shape::Polyline {
                        ink: pw_drawings::Ink::Beyond,
                        ..
                    }
                )
            })
    });
    assert!(
        beyond,
        "no elevation shows the kitchen's side wall or the table in front"
    );
}

#[test]
fn the_dxf_has_real_dimensions_and_solid_walls() {
    let mut s = kitchen_flat();
    let dxf = s.execute("export.dxf", &json!({})).unwrap()["dxf"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(dxf.contains("0\nDIMENSION\n8\nDIMENSIONS\n2\n*D1\n"));
    assert!(dxf.contains("0\nBLOCK\n8\nDIMENSIONS\n2\n*D1\n"));
    assert!(dxf.contains("0\nSOLID\n8\nFILLS\n"));
    // BLOCKS come before ENTITIES, and every block a dimension names exists.
    let blocks = dxf.find("2\nBLOCKS").unwrap();
    let ents = dxf.find("2\nENTITIES").unwrap();
    assert!(blocks < ents);
    let named = dxf.matches("DIMENSION\n8\nDIMENSIONS\n2\n*D").count();
    let defined = dxf.matches("BLOCK\n8\nDIMENSIONS\n2\n*D").count();
    assert_eq!(named, defined);
}
