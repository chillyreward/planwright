//! Stage 4 and 5 behaviour through commands: cabinets, runs, worktops, furniture, floors and the
//! electrical layer, the way the editor, the CLI and agents drive them.

#![allow(clippy::unwrap_used, clippy::panic)] // test helpers outside #[test] functions

use pw_doc::{ItemKind, Mount, Side};
use pw_engine::Session;
use pw_topology::placement::item_frame;
use serde_json::{Value, json};

/// A 4 m × 3 m room with 200 mm walls. The top wall runs (0,0) → (4000,0), so its positive side
/// faces into the room and its inner face is at y = 100.
fn room() -> (Session, String) {
    let mut s = Session::new();
    s.execute(
        "wall.addChain",
        &json!({ "points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true }),
    )
    .unwrap();
    let top = s
        .document()
        .walls
        .values()
        .find(|w| {
            let (a, b) = s.document().wall_ends(w).unwrap();
            a.y == 0 && b.y == 0 && a.x == 0
        })
        .unwrap()
        .id
        .clone();
    (s, top)
}

fn add(s: &mut Session, p: Value) -> String {
    s.execute("item.add", &p).unwrap()["item"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn offset_of(s: &Session, id: &str) -> i64 {
    s.document().items[id].on_wall().unwrap().2
}

#[test]
fn a_cabinet_is_refused_where_it_would_run_into_the_next_wall() {
    let (mut s, top) = room();
    // The side wall's inner face is at x = 100: starting at 0 runs into it.
    let err = s
        .execute(
            "item.add",
            &json!({ "kind": "base", "wall": top, "side": "positive", "offset": 0 }),
        )
        .unwrap_err();
    assert!(err.to_string().contains("runs into wall"), "{err}");
    assert!(s.document().items.is_empty());
    let id = add(
        &mut s,
        json!({ "kind": "base", "wall": top, "side": "positive", "offset": 100 }),
    );
    // Its back is on the wall face, its front faces into the room.
    let f = item_frame(s.document(), &s.document().items[&id]).unwrap();
    assert_eq!((f.origin.x, f.origin.y), (100.0, 100.0));
    assert!(f.ay.y > 0.99);
}

#[test]
fn two_cabinets_cannot_share_space() {
    let (mut s, top) = room();
    add(
        &mut s,
        json!({ "kind": "base", "wall": top, "side": "positive", "offset": 100 }),
    );
    let err = s
        .execute(
            "item.add",
            &json!({ "kind": "base", "wall": top, "side": "positive", "offset": 650 }),
        )
        .unwrap_err();
    assert!(err.to_string().contains("runs into base unit"), "{err}");
    // A wall unit above it is fine: they do not share height.
    add(
        &mut s,
        json!({ "kind": "wall", "wall": top, "side": "positive", "offset": 650 }),
    );
}

#[test]
fn filling_a_wall_uses_the_whole_free_stretch() {
    let (mut s, top) = room();
    let r = s
        .execute("run.fill", &json!({ "wall": top, "side": "positive" }))
        .unwrap();
    let added: Vec<String> = r["added"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    // The free face runs from 100 to 3 900 (3 800 mm): 4 × 800 + 600 exactly, no filler needed.
    let total: i64 = added.iter().map(|id| s.document().items[id].width()).sum();
    assert_eq!(total, 3800);
    assert_eq!(added.len(), 5);
    let mut offs: Vec<i64> = added.iter().map(|id| offset_of(&s, id)).collect();
    offs.sort_unstable();
    assert_eq!(offs[0], 100);
    // All of it is one undo step.
    s.execute("undo", &json!({})).unwrap();
    assert!(s.document().items.is_empty());
}

#[test]
fn fill_leaves_a_filler_for_an_odd_length() {
    let (mut s, top) = room();
    s.execute(
        "run.fill",
        &json!({ "wall": top, "side": "positive", "from": 100, "to": 1937 }),
    )
    .unwrap();
    let mut widths: Vec<i64> = s.document().items.values().map(|i| i.width()).collect();
    widths.sort_unstable();
    assert_eq!(widths.iter().sum::<i64>(), 1837);
    assert!(widths.contains(&37), "{widths:?}"); // the filler
}

#[test]
fn a_wider_cabinet_pushes_the_rest_of_its_run_along() {
    let (mut s, top) = room();
    let a = add(
        &mut s,
        json!({ "kind": "base", "wall": top, "side": "positive", "offset": 100, "width": 400 }),
    );
    let b = add(
        &mut s,
        json!({ "kind": "base", "wall": top, "side": "positive", "offset": 500 }),
    );
    let c = add(
        &mut s,
        json!({ "kind": "base", "wall": top, "side": "positive", "offset": 1100 }),
    );
    // A separate unit with a gap before it stays put.
    let far = add(
        &mut s,
        json!({ "kind": "base", "wall": top, "side": "positive", "offset": 2500 }),
    );
    s.execute("item.update", &json!({ "item": a, "width": 500 }))
        .unwrap();
    assert_eq!(offset_of(&s, &b), 600);
    assert_eq!(offset_of(&s, &c), 1200);
    assert_eq!(offset_of(&s, &far), 2500);
    // Narrower again: everything comes back.
    s.execute("item.update", &json!({ "item": a, "width": 400 }))
        .unwrap();
    assert_eq!(offset_of(&s, &c), 1100);
    // Too wide for the wall: the whole change is refused.
    let before = s.document().clone();
    assert!(
        s.execute("item.update", &json!({ "item": far, "width": 1500 }))
            .is_err()
    );
    assert_eq!(s.document(), &before);
}

#[test]
fn worktops_cover_each_line_of_base_units() {
    let (mut s, top) = room();
    add(
        &mut s,
        json!({ "kind": "base", "wall": top, "side": "positive", "offset": 100 }),
    );
    add(
        &mut s,
        json!({ "kind": "base", "wall": top, "side": "positive", "offset": 700, "width": 500 }),
    );
    add(
        &mut s,
        json!({ "kind": "base", "wall": top, "side": "positive", "offset": 2000 }),
    );
    let r = s
        .execute("worktop.fit", &json!({ "wall": top, "side": "positive" }))
        .unwrap();
    assert_eq!(r["added"].as_array().unwrap().len(), 2);
    let mut tops: Vec<(i64, i64, i64)> = s
        .document()
        .items
        .values()
        .filter(|i| matches!(i.kind, ItemKind::Worktop(_)))
        .map(|i| (offset_of(&s, &i.id), i.width(), i.elevation()))
        .collect();
    tops.sort_unstable();
    assert_eq!(tops, vec![(100, 1100, 870), (2000, 600, 870)]);
    // Fitting again replaces rather than doubling.
    s.execute("worktop.fit", &json!({ "wall": top, "side": "positive" }))
        .unwrap();
    assert_eq!(
        s.document()
            .items
            .values()
            .filter(|i| matches!(i.kind, ItemKind::Worktop(_)))
            .count(),
        2
    );
}

#[test]
fn cabinets_may_not_cover_doors_or_windows() {
    let (mut s, top) = room();
    s.execute("opening.add", &json!({ "kind": "window", "wall": top, "offset": 2000, "width": 1200, "sillHeight": 1000, "height": 1200 }))
        .unwrap();
    // A base unit under the window is fine; a wall unit across it is not.
    add(
        &mut s,
        json!({ "kind": "base", "wall": top, "side": "positive", "offset": 1700 }),
    );
    let err = s
        .execute(
            "item.add",
            &json!({ "kind": "wall", "wall": top, "side": "positive", "offset": 1700 }),
        )
        .unwrap_err();
    assert!(err.to_string().contains("covers window"), "{err}");
}

#[test]
fn splitting_a_wall_carries_cabinets_and_refuses_to_cut_one() {
    let (mut s, top) = room();
    let a = add(
        &mut s,
        json!({ "kind": "base", "wall": top, "side": "positive", "offset": 100 }),
    );
    let b = add(
        &mut s,
        json!({ "kind": "base", "wall": top, "side": "positive", "offset": 2500 }),
    );
    assert!(
        s.execute("wall.split", &json!({ "wall": top, "offset": 400 }))
            .is_err()
    );
    let r = s
        .execute("wall.split", &json!({ "wall": top, "offset": 2000 }))
        .unwrap();
    let new_wall = r["wall"].as_str().unwrap();
    assert_eq!(s.document().items[&a].on_wall().unwrap().0, top);
    assert_eq!(
        s.document().items[&b].on_wall().unwrap(),
        (new_wall, Side::Positive, 500)
    );
}

#[test]
fn rejoining_a_wall_keeps_cabinets_and_doors_where_they_were() {
    // Two halves meeting at a T, the second drawn backwards; deleting the stem rejoins them.
    let mut s = Session::new();
    s.execute("wall.add", &json!({ "from": [0, 0], "to": [2000, 0] }))
        .unwrap();
    s.execute("wall.add", &json!({ "from": [4000, 0], "to": [2000, 0] }))
        .unwrap();
    s.execute("wall.add", &json!({ "from": [2000, 0], "to": [2000, -2000] }))
        .unwrap();
    let doc = s.document().clone();
    let back = doc
        .walls
        .values()
        .find(|w| doc.vertex_point(&w.a).unwrap().x == 4000)
        .unwrap()
        .id
        .clone();
    let stem = doc
        .walls
        .values()
        .find(|w| doc.vertex_point(&w.b).is_some_and(|p| p.y == -2000))
        .unwrap()
        .id
        .clone();
    // On the backwards half, "positive" faces plan −y.
    let cab = add(
        &mut s,
        json!({ "kind": "base", "wall": back, "side": "positive", "offset": 300 }),
    );
    s.execute(
        "opening.add",
        &json!({ "kind": "door", "wall": back, "offset": 1500, "swing": "negative", "hinge": "a" }),
    )
    .unwrap();
    let before = item_frame(s.document(), &s.document().items[&cab])
        .unwrap()
        .footprint();
    s.execute("wall.delete", &json!({ "wall": stem })).unwrap();
    assert_eq!(s.document().walls.len(), 1);
    let after = item_frame(s.document(), &s.document().items[&cab])
        .unwrap()
        .footprint();
    for p in before {
        assert!(
            after.iter().any(|q| (*q - p).length() < 0.6),
            "{before:?} vs {after:?}"
        );
    }
    // The door still swings into plan +y and is hinged at the same physical end (x = 2 900).
    let d = s.document();
    let o = d.openings.values().next().unwrap();
    assert_eq!(o.offset, 2500);
    assert_eq!(o.swing, Side::Positive);
    assert_eq!(o.hinge, pw_doc::End::B);
}

#[test]
fn furniture_stands_free_and_turns() {
    let (mut s, _) = room();
    let sofa = add(
        &mut s,
        json!({ "kind": "sofa", "at": [2000, 1500], "rotation": 180 }),
    );
    let Mount::Floor { rotation, .. } = s.document().items[&sofa].mount else {
        panic!()
    };
    assert_eq!(rotation, 180);
    // Pushed into the bottom wall it is refused.
    assert!(
        s.execute("item.move", &json!({ "item": sofa, "dy": 1000 }))
            .is_err()
    );
    s.execute("item.move", &json!({ "item": sofa, "rotation": 450 }))
        .unwrap();
    let Mount::Floor { rotation, .. } = s.document().items[&sofa].mount else {
        panic!()
    };
    assert_eq!(rotation, 90);
}

#[test]
fn twelve_unit_kitchen_by_script_is_exact() {
    // The stage 4 checkpoint kitchen: an L of base units, wall units above, a tall unit and
    // worktops, placed by commands alone.
    let (mut s, top) = room();
    let left = s
        .document()
        .walls
        .values()
        .find(|w| {
            let (a, b) = s.document().wall_ends(w).unwrap();
            a.x == 0 && b.x == 0
        })
        .unwrap()
        .id
        .clone();
    let corner = add(
        &mut s,
        json!({ "kind": "corner", "wall": top, "side": "positive", "offset": 100, "width": 1000, "blindEnd": "a" }),
    );
    for (i, off) in [1100, 1700, 2300].iter().enumerate() {
        add(
            &mut s,
            json!({ "kind": "base", "wall": top, "side": "positive", "offset": off, "drawers": if i == 0 { 3 } else { 0 }, "doors": if i == 0 { 0 } else { 2 } }),
        );
    }
    add(
        &mut s,
        json!({ "kind": "tall", "wall": top, "side": "positive", "offset": 3300 }),
    );
    // Down the left wall (it runs from y = 3 000 up to 0, so offsets count from the bottom).
    // Its units start clear of the corner unit's depth.
    for off in [1100, 1700] {
        add(
            &mut s,
            json!({ "kind": "base", "wall": left, "side": "positive", "offset": off }),
        );
    }
    for off in [1100, 1700, 2300] {
        add(
            &mut s,
            json!({ "kind": "wall", "wall": top, "side": "positive", "offset": off }),
        );
    }
    add(
        &mut s,
        json!({ "kind": "wall", "wall": top, "side": "positive", "offset": 2900, "width": 400 }),
    );
    add(
        &mut s,
        json!({ "kind": "wall", "wall": top, "side": "positive", "offset": 500 }),
    );
    let cabinets = s.document().items.len();
    assert_eq!(cabinets, 12);
    s.execute("worktop.fit", &json!({ "wall": top, "side": "positive" }))
        .unwrap();
    s.execute("worktop.fit", &json!({ "wall": left, "side": "positive" }))
        .unwrap();
    assert!(pw_engine::problems(s.document()).is_empty());
    // Narrow the first base unit after the corner: the two after it close up, the tall unit
    // (with a gap before it) and the wall units above stay put.
    let on_top = |s: &Session, off: i64, z: i64| {
        s.document()
            .items
            .values()
            .find(|i| {
                i.on_wall().is_some_and(|(w, _, o)| w == top && o == off)
                    && i.elevation() == z
                    && !matches!(i.kind, ItemKind::Worktop(_))
            })
            .map(|i| i.id.clone())
    };
    let first = on_top(&s, 1100, 0).unwrap();
    let last = on_top(&s, 2300, 0).unwrap();
    s.execute("item.update", &json!({ "item": first, "width": 500 }))
        .unwrap();
    assert_eq!(offset_of(&s, &last), 2200);
    assert!(on_top(&s, 3300, 0).is_some());
    assert!(on_top(&s, 2300, 1450).is_some());
    let parts = s.execute("item.parts", &json!({ "item": corner })).unwrap();
    assert!(
        parts["parts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "Blind panel")
    );
}

#[test]
fn a_room_keeps_its_floor_when_renamed() {
    let (mut s, _) = room();
    s.execute(
        "room.setFloor",
        &json!({ "at": [2000, 1500], "material": "oak-floor" }),
    )
    .unwrap();
    s.execute("room.name", &json!({ "at": [2000, 1500], "name": "Kitchen" }))
        .unwrap();
    let l = s.document().room_labels.values().next().unwrap();
    assert_eq!(
        (l.name.as_str(), l.floor.as_deref()),
        ("Kitchen", Some("oak-floor"))
    );
    s.execute("room.name", &json!({ "at": [2000, 1500], "name": "" }))
        .unwrap();
    assert_eq!(
        s.document().room_labels.values().next().unwrap().floor.as_deref(),
        Some("oak-floor")
    );
    assert!(
        s.execute(
            "room.setFloor",
            &json!({ "at": [2000, 1500], "material": "nope" })
        )
        .is_err()
    );
}

#[test]
fn materials_can_be_added_and_used_but_not_deleted_while_used() {
    let (mut s, top) = room();
    let m = s
        .execute(
            "material.add",
            &json!({ "name": "Client green", "usedFor": "board", "color": "#4a6b52" }),
        )
        .unwrap()["material"]
        .as_str()
        .unwrap()
        .to_owned();
    let c = add(
        &mut s,
        json!({ "kind": "base", "wall": top, "side": "positive", "offset": 100, "frontMaterial": m }),
    );
    assert!(s.execute("material.delete", &json!({ "material": m })).is_err());
    s.execute("item.delete", &json!({ "item": c })).unwrap();
    s.execute("material.delete", &json!({ "material": m })).unwrap();
    assert!(
        s.execute(
            "material.add",
            &json!({ "name": "x", "usedFor": "board", "color": "green" })
        )
        .is_err()
    );
}

#[test]
fn electrical_points_link_and_unlink() {
    let (mut s, top) = room();
    let sock = s
        .execute(
            "electrical.add",
            &json!({ "kind": "doubleSocket", "at": [1000, 150], "circuit": "C1" }),
        )
        .unwrap()["point"]
        .as_str()
        .unwrap()
        .to_owned();
    let e = &s.document().electrical[&sock];
    assert_eq!(e.on_wall(), Some((top.as_str(), Side::Positive, 1000)));
    let light = s
        .execute("electrical.add", &json!({ "kind": "light", "at": [2000, 1500] }))
        .unwrap()["point"]
        .as_str()
        .unwrap()
        .to_owned();
    let sw = s
        .execute("electrical.add", &json!({ "kind": "switch", "at": [300, 150] }))
        .unwrap()["point"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        s.execute("electrical.link", &json!({ "switch": sw, "lights": [sock] }))
            .is_err()
    );
    s.execute("electrical.link", &json!({ "switch": sw, "lights": [light] }))
        .unwrap();
    s.execute("electrical.delete", &json!({ "point": light }))
        .unwrap();
    assert!(s.document().electrical[&sw].controls.is_empty());
    // A socket cannot hang from the ceiling, nor sit above the wall.
    assert!(
        s.execute("electrical.update", &json!({ "point": sock, "height": 5000 }))
            .is_err()
    );
}
