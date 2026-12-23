use pw_doc::check;
use serde_json::json;

use super::*;
use crate::snap::{SnapKind, SnapQuery, snap};

#[test]
fn a_misspelt_command_suggests_the_right_one() {
    let err = Session::new().execute("doc.inf", &json!({})).unwrap_err();
    assert_eq!(
        err,
        CmdError::Unknown {
            id: "doc.inf".into(),
            suggestion: Some("doc.info")
        }
    );
}

#[test]
fn a_change_can_be_undone_and_redone() {
    let mut s = Session::new();
    s.execute("doc.setGrid", &json!({ "size": 50 })).unwrap();
    assert_eq!(s.document().meta.grid_size, 50);
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.document().meta.grid_size, 100);
    s.execute("redo", &json!({})).unwrap();
    assert_eq!(s.document().meta.grid_size, 50);
}

#[test]
fn a_refused_change_leaves_the_design_untouched() {
    let mut s = Session::new();
    assert!(s.execute("doc.setGrid", &json!({ "size": -5 })).is_err());
    assert!(!s.can_undo() && !s.is_dirty());
}

#[test]
fn every_command_id_is_unique() {
    let mut ids: Vec<_> = COMMANDS.iter().map(|c| c.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), COMMANDS.len());
}

fn square(s: &mut Session) {
    s.execute(
        "wall.addChain",
        &json!({ "points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true, "thickness": 100 }),
    )
    .unwrap();
}

#[test]
fn a_chain_of_walls_is_one_undo_step() {
    let mut s = Session::new();
    square(&mut s);
    assert_eq!(s.document().walls.len(), 4);
    s.execute("undo", &json!({})).unwrap();
    assert!(s.document().walls.is_empty());
}

#[test]
fn a_door_that_does_not_fit_is_refused_with_a_reason() {
    let mut s = Session::new();
    square(&mut s);
    let w = s.document().walls.keys().next().unwrap().clone();
    let err = s
        .execute(
            "opening.add",
            &json!({ "wall": w, "kind": "door", "offset": 200 }),
        )
        .unwrap_err();
    assert!(err.to_string().contains("does not fit"), "{err}");
    assert!(s.document().openings.is_empty());
}

#[test]
fn setting_a_length_moves_only_the_far_end() {
    let mut s = Session::new();
    let r = s
        .execute("wall.add", &json!({ "from": [0, 0], "to": [3000, 0] }))
        .unwrap();
    let w = r["walls"][0].as_str().unwrap().to_owned();
    s.execute("wall.setLength", &json!({ "wall": w, "length": 3456 }))
        .unwrap();
    let d = s.document();
    assert_eq!(d.wall_length(&d.walls[&w]).round() as i64, 3456);
    assert_eq!(
        d.vertex_point(&d.walls[&w].a).unwrap(),
        pw_geom::PointMm::new(0, 0)
    );
}

#[test]
fn naming_a_room_shows_in_the_room_list() {
    let mut s = Session::new();
    square(&mut s);
    s.execute("room.name", &json!({ "at": [2000, 1500], "name": "Kitchen" }))
        .unwrap();
    let rooms = s.execute("room.detect", &json!({})).unwrap();
    assert_eq!(rooms["rooms"][0]["name"], "Kitchen");
    assert_eq!(rooms["rooms"][0]["areaM2"], 11.31); // 3.9 × 2.9
    s.execute("room.name", &json!({ "at": [100, 100], "name": "Pantry" }))
        .unwrap();
    assert_eq!(
        s.document().room_labels.len(),
        1,
        "renaming replaces the old name"
    );
}

#[test]
fn a_failed_batch_changes_nothing() {
    let mut s = Session::new();
    square(&mut s);
    let before = s.document().clone();
    let steps = vec![
        ("doc.setGrid".to_owned(), json!({ "size": 50 })),
        ("wall.delete".to_owned(), json!({ "wall": "nope" })),
    ];
    assert!(s.batch(&steps).is_err());
    assert_eq!(*s.document(), before);
    s.execute("undo", &json!({})).unwrap();
    assert!(
        s.document().walls.is_empty(),
        "the batch left no undo step of its own"
    );
}

#[test]
fn a_damaged_file_opens_repaired_with_warnings() {
    let mut s = Session::new();
    let text = r#"{"schemaVersion":2,"units":"mm","meta":{"gridSize":100,"defaultWallThickness":200,"defaultWallHeight":2700},
      "vertices":{"v1":{"id":"v1","x":0,"y":0},"v2":{"id":"v2","x":3000,"y":0},"v9":{"id":"v9","x":5,"y":5}},
      "walls":{"w1":{"id":"w1","a":"v1","b":"v2","thickness":200,"height":2700},
               "w2":{"id":"w2","a":"v1","b":"v404","thickness":200,"height":2700}},
      "openings":{},"roomLabels":{},"items":[],"electrical":[]}"#;
    let notes = s.open_text(text, None).unwrap();
    assert!(notes.len() >= 2, "{notes:?}");
    assert!(check(s.document()).is_empty());
    assert_eq!(s.document().walls.len(), 1);
}

#[test]
fn snapping_prefers_a_corner_over_the_grid() {
    let mut s = Session::new();
    square(&mut s);
    let q = SnapQuery {
        cursor: pw_geom::Vec2::new(4012.0, 7.0),
        tolerance: 40.0,
        from: None,
        grid: Some(100.0),
        angle_step: Some(15.0),
        ignore: &[],
        objects: true,
    };
    let r = snap(s.document(), &q);
    assert_eq!(
        (r.kind, r.point),
        (SnapKind::Corner, pw_geom::Vec2::new(4000.0, 0.0))
    );
}

#[test]
fn an_angle_snap_keeps_the_direction_exact() {
    let doc = pw_doc::DesignDocument::new();
    let q = SnapQuery {
        cursor: pw_geom::Vec2::new(2004.0, 31.0),
        tolerance: 40.0,
        from: Some(pw_geom::Vec2::new(0.0, 0.0)),
        grid: Some(100.0),
        angle_step: Some(15.0),
        ignore: &[],
        objects: true,
    };
    let r = snap(&doc, &q);
    assert_eq!(r.kind, SnapKind::Angle);
    assert_eq!(r.point.y, 0.0);
}

mod props {
    use proptest::prelude::*;

    use super::*;

    #[derive(Clone, Debug)]
    enum Op {
        Wall(i64, i64, i64, i64),
        Move(usize, i64, i64),
        Delete(usize),
        Door(usize, i64),
        Split(usize, i64),
        Length(usize, i64),
        Undo,
        Redo,
    }

    fn coord() -> impl Strategy<Value = i64> {
        (0i64..12).prop_map(|v| v * 500)
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            4 => (coord(), coord(), coord(), coord()).prop_map(|(a, b, c, d)| Op::Wall(a, b, c, d)),
            1 => (0usize..50, -2i64..3, -2i64..3).prop_map(|(i, x, y)| Op::Move(i, x * 250, y * 250)),
            1 => (0usize..50).prop_map(Op::Delete),
            2 => (0usize..50, 0i64..4000).prop_map(|(i, o)| Op::Door(i, o)),
            1 => (0usize..50, 0i64..4000).prop_map(|(i, o)| Op::Split(i, o)),
            1 => (0usize..50, 100i64..6000).prop_map(|(i, l)| Op::Length(i, l)),
            1 => Just(Op::Undo),
            1 => Just(Op::Redo),
        ]
    }

    fn nth(v: &std::collections::BTreeMap<String, impl Sized>, i: usize) -> String {
        v.keys().nth(i % v.len().max(1)).cloned().unwrap_or_default()
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

        /// Thousands of random edits (96 runs × up to 60 edits) never leave a broken design, and a
        /// refused edit never changes anything.
        #[test]
        fn random_edits_keep_every_invariant(ops in proptest::collection::vec(op(), 1..60)) {
            let mut s = Session::new();
            for op in ops {
                let before = s.document().clone();
                let d = s.document();
                let (id, p) = match op {
                    Op::Wall(a, b, c, e) => ("wall.add", json!({ "from": [a, b], "to": [c, e] })),
                    Op::Move(i, dx, dy) => ("wall.move", json!({ "wall": nth(&d.walls, i), "dx": dx, "dy": dy })),
                    Op::Delete(i) => ("wall.delete", json!({ "wall": nth(&d.walls, i) })),
                    Op::Door(i, o) => ("opening.add", json!({ "wall": nth(&d.walls, i), "kind": "door", "offset": o })),
                    Op::Split(i, o) => ("wall.split", json!({ "wall": nth(&d.walls, i), "offset": o })),
                    Op::Length(i, l) => ("wall.setLength", json!({ "wall": nth(&d.walls, i), "length": l })),
                    Op::Undo => ("undo", json!({})),
                    Op::Redo => ("redo", json!({})),
                };
                let ok = s.execute(id, &p).is_ok();
                let broken = check(s.document());
                prop_assert!(broken.is_empty(), "{id} {p} broke: {broken:?}");
                if !ok {
                    prop_assert_eq!(s.document(), &before, "refused {} {} still changed the design", id, p);
                }
                let _ = pw_topology::detect_rooms(s.document());
            }
            while s.can_undo() {
                s.execute("undo", &json!({})).map_err(|e| TestCaseError::fail(e.to_string()))?;
            }
            prop_assert!(s.document().walls.is_empty());
        }
    }
}
