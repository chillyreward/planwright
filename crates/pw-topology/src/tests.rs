use pw_doc::{DesignDocument, End, Opening, OpeningKind, Side, check};
use pw_geom::PointMm;

use super::*;

fn p(x: i64, y: i64) -> PointMm {
    PointMm::new(x, y)
}

fn rect(doc: &mut DesignDocument, x0: i64, y0: i64, x1: i64, y1: i64) {
    for (a, b) in [
        ((x0, y0), (x1, y0)),
        ((x1, y0), (x1, y1)),
        ((x1, y1), (x0, y1)),
        ((x0, y1), (x0, y0)),
    ] {
        add_wall(doc, p(a.0, a.1), p(b.0, b.1), 100, 2700).unwrap();
    }
}

#[test]
fn a_closed_square_is_one_room_with_its_floor_area() {
    let mut d = DesignDocument::new();
    rect(&mut d, 0, 0, 4000, 3000);
    assert!(check(&d).is_empty(), "{:?}", check(&d));
    let rooms = detect_rooms(&d);
    assert_eq!(rooms.len(), 1);
    // 100 mm walls: floor is 3900 × 2900.
    assert!(
        (rooms[0].area_m2() - 3.9 * 2.9).abs() < 1e-6,
        "{}",
        rooms[0].area_m2()
    );
}

#[test]
fn a_crossing_wall_splits_both_and_makes_four_corners_meet() {
    let mut d = DesignDocument::new();
    add_wall(&mut d, p(0, 0), p(4000, 0), 100, 2700).unwrap();
    let ids = add_wall(&mut d, p(2000, -1000), p(2000, 1000), 100, 2700).unwrap();
    assert_eq!(ids.len(), 2);
    assert_eq!(d.walls.len(), 4);
    assert!(check(&d).is_empty());
}

#[test]
fn a_dividing_wall_makes_two_rooms() {
    let mut d = DesignDocument::new();
    rect(&mut d, 0, 0, 6000, 3000);
    add_wall(&mut d, p(3000, 0), p(3000, 3000), 100, 2700).unwrap();
    assert!(check(&d).is_empty(), "{:?}", check(&d));
    let rooms = detect_rooms(&d);
    assert_eq!(rooms.len(), 2);
    for r in &rooms {
        assert!((r.area_m2() - 2.9 * 2.9).abs() < 1e-6, "{}", r.area_m2());
    }
}

#[test]
fn a_stub_wall_stays_inside_its_room() {
    let mut d = DesignDocument::new();
    rect(&mut d, 0, 0, 4000, 4000);
    add_wall(&mut d, p(2000, 0), p(2000, 1500), 100, 2700).unwrap();
    let rooms = detect_rooms(&d);
    assert_eq!(rooms.len(), 1);
    // The stub takes 100 × 1450 mm (from the inner face) off the floor.
    let expect = 3.9 * 3.9 - 0.1 * 1.45;
    assert!(
        (rooms[0].area_m2() - expect).abs() < 1e-3,
        "{}",
        rooms[0].area_m2()
    );
}

#[test]
fn splitting_keeps_doors_where_they_are() {
    let mut d = DesignDocument::new();
    let w = add_wall(&mut d, p(0, 0), p(4000, 0), 100, 2700)
        .unwrap()
        .remove(0);
    d.openings.insert(
        "o1".into(),
        Opening {
            id: "o1".into(),
            wall_id: w.clone(),
            kind: OpeningKind::Door,
            offset: 3000,
            width: 800,
            height: 2100,
            sill_height: 0,
            hinge: End::A,
            swing: Side::Positive,
        },
    );
    let (_, nw) = split_wall(&mut d, &w, p(1000, 0)).unwrap();
    let o = &d.openings["o1"];
    assert_eq!((o.wall_id.as_str(), o.offset), (nw.as_str(), 2000));
    assert!(
        split_wall(&mut d, &nw, p(3000, 0)).is_err(),
        "cuts through the door"
    );
}

#[test]
fn deleting_a_divider_rejoins_the_wall_it_split() {
    let mut d = DesignDocument::new();
    rect(&mut d, 0, 0, 6000, 3000);
    let div = add_wall(&mut d, p(3000, 0), p(3000, 3000), 100, 2700)
        .unwrap()
        .remove(0);
    assert_eq!(d.walls.len(), 7);
    delete_wall(&mut d, &div).unwrap();
    assert_eq!(d.walls.len(), 4);
    assert!(check(&d).is_empty());
    assert_eq!(detect_rooms(&d).len(), 1);
}

#[test]
fn dragging_a_corner_onto_another_merges_them() {
    let mut d = DesignDocument::new();
    add_wall(&mut d, p(0, 0), p(3000, 0), 100, 2700).unwrap();
    add_wall(&mut d, p(3000, 0), p(3000, 3000), 100, 2700).unwrap();
    add_wall(&mut d, p(3000, 3000), p(0, 3000), 100, 2700).unwrap();
    add_wall(&mut d, p(0, 3000), p(0, 200), 100, 2700).unwrap();
    let loose = vertex_at(&d, p(0, 200)).unwrap();
    move_vertex(&mut d, &loose, p(0, 0)).unwrap();
    assert!(check(&d).is_empty(), "{:?}", check(&d));
    assert_eq!(detect_rooms(&d).len(), 1);
}

#[test]
fn a_wall_along_another_is_refused() {
    let mut d = DesignDocument::new();
    add_wall(&mut d, p(0, 0), p(3000, 0), 100, 2700).unwrap();
    assert!(add_wall(&mut d, p(1000, 0), p(5000, 0), 100, 2700).is_err());
}

#[test]
fn drawing_over_an_existing_wall_end_reuses_it() {
    let mut d = DesignDocument::new();
    add_wall(&mut d, p(0, 0), p(3000, 0), 100, 2700).unwrap();
    add_wall(&mut d, p(0, 0), p(3000, 0), 100, 2700).unwrap();
    assert_eq!(d.walls.len(), 1);
}
