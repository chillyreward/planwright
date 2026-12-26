//! Stage 6 checkpoint, as behaviour: the cut list adds up to the parts, nesting never overlaps
//! parts or turns grained ones, every layout can be cut with straight saw cuts, and a quote
//! reproduces by hand.

use pw_doc::production::{BoardPrice, MaterialPrice};
use pw_doc::{Cabinet, CabinetKind, DesignDocument, Item, ItemKind, Mount, Side, Vertex, Wall, Worktop};

use super::*;

fn kitchen(units: &[(CabinetKind, i64, &str)]) -> DesignDocument {
    let mut d = DesignDocument::new();
    for (id, x) in [("v1", 0), ("v2", 8000)] {
        d.vertices.insert(
            id.into(),
            Vertex {
                id: id.into(),
                x,
                y: 0,
            },
        );
    }
    d.walls.insert(
        "w1".into(),
        Wall {
            id: "w1".into(),
            a: "v1".into(),
            b: "v2".into(),
            thickness: 200,
            height: 2700,
        },
    );
    let mut offset = 0;
    for (k, (kind, width, front)) in units.iter().enumerate() {
        let mut c = Cabinet::standard(*kind, *width);
        c.front_material = (*front).into();
        let id = format!("i{}", k + 1);
        d.items.insert(
            id.clone(),
            Item {
                id,
                kind: ItemKind::Cabinet(c),
                mount: Mount::Wall {
                    wall_id: "w1".into(),
                    side: Side::Positive,
                    offset,
                    elevation: if *kind == CabinetKind::Wall { 1450 } else { 0 },
                },
            },
        );
        offset += width;
    }
    d
}

fn board_parts(d: &DesignDocument) -> Vec<pw_parametric::Part> {
    d.items
        .values()
        .filter(|i| matches!(i.kind, ItemKind::Cabinet(_)))
        .flat_map(pw_parametric::parts)
        .filter(|p| is_board(p.role))
        .collect()
}

#[test]
fn the_cut_list_adds_up_to_the_parts() {
    let d = kitchen(&[
        (CabinetKind::Base, 600, "white-melamine"),
        (CabinetKind::Base, 600, "white-melamine"),
        (CabinetKind::Base, 450, "oak-veneer"),
        (CabinetKind::Tall, 600, "oak-veneer"),
        (CabinetKind::Wall, 800, "white-melamine"),
    ]);
    let list = cut_list(&d);
    let parts = board_parts(&d);
    assert_eq!(list.parts(), parts.len());
    let area: i128 = parts
        .iter()
        .map(|p| i128::from(p.length) * i128::from(p.width))
        .sum();
    assert_eq!(list.groups.iter().map(Group::area).sum::<i128>(), area);
    let banded: i64 = parts.iter().map(|p| p.banded.iter().sum::<i64>()).sum();
    assert_eq!(list.groups.iter().map(Group::banded_mm).sum::<i64>(), banded);
    // Groups: white melamine at 18 and 6 mm, oak veneer at 18 mm.
    let keys: Vec<(&str, i64)> = list
        .groups
        .iter()
        .map(|g| (g.material.as_str(), g.thickness))
        .collect();
    assert_eq!(
        keys,
        vec![("oak-veneer", 18), ("white-melamine", 6), ("white-melamine", 18)]
    );
    // The three base units' sides are all 720 × 554 with the front edge banded. They share rows
    // where they are drilled alike: the 450 unit's single door leaves one side without hinge
    // plates, so that side is a row of its own.
    let white = &list.groups[2];
    let sides: Vec<&Row> = white
        .rows
        .iter()
        .filter(|r| (r.length, r.width) == (720, 554))
        .collect();
    assert_eq!(sides.iter().map(|r| r.qty).sum::<usize>(), 6);
    assert!(sides.iter().all(|r| r.edges == [true, false, false, false]));
    let shared = sides.iter().find(|r| r.qty == 5).unwrap();
    assert_eq!(shared.name, "Left side, Right side");
    assert_eq!(
        shared.items,
        vec!["i1".to_owned(), "i2".to_owned(), "i3".to_owned()]
    );
    // Oak has a grain; white melamine does not.
    assert!(list.groups[0].grain && !white.grain);
}

#[test]
fn doors_are_banded_all_round() {
    let d = kitchen(&[(CabinetKind::Base, 600, "white-melamine")]);
    let list = cut_list(&d);
    let door = list
        .groups
        .iter()
        .flat_map(|g| &g.rows)
        .find(|r| r.name.starts_with("Door"))
        .unwrap();
    assert_eq!(door.edges, [true; 4]);
    assert_eq!(door.banded_mm(), 2 * 716 + 2 * door.width);
}

/// True when straight saw cuts can free every part: some full-width or full-height line through
/// the region misses all parts, and both sides can be cut the same way, down to single parts.
fn guillotine(rects: &[(i64, i64, i64, i64)], x0: i64, y0: i64, x1: i64, y1: i64) -> bool {
    if rects.len() <= 1 {
        return true;
    }
    let mut xs: Vec<i64> = rects
        .iter()
        .flat_map(|r| [r.0, r.0 + r.2])
        .filter(|&x| x > x0 && x < x1)
        .collect();
    xs.sort_unstable();
    for &x in &xs {
        if rects.iter().all(|r| r.0 + r.2 <= x || r.0 >= x) {
            let (l, r): (Vec<_>, Vec<_>) = rects.iter().partition(|r| r.0 + r.2 <= x);
            return guillotine(&l, x0, y0, x, y1) && guillotine(&r, x, y0, x1, y1);
        }
    }
    let mut ys: Vec<i64> = rects
        .iter()
        .flat_map(|r| [r.1, r.1 + r.3])
        .filter(|&y| y > y0 && y < y1)
        .collect();
    ys.sort_unstable();
    for &y in &ys {
        if rects.iter().all(|r| r.1 + r.3 <= y || r.1 >= y) {
            let (t, b): (Vec<_>, Vec<_>) = rects.iter().partition(|r| r.1 + r.3 <= y);
            return guillotine(&t, x0, y0, x1, y) && guillotine(&b, x0, y, x1, y1);
        }
    }
    false
}

#[test]
fn nesting_never_overlaps_turns_grain_or_leaves_a_part_out() {
    let d = kitchen(&[
        (CabinetKind::Base, 600, "oak-veneer"),
        (CabinetKind::Base, 800, "oak-veneer"),
        (CabinetKind::Base, 450, "oak-veneer"),
        (CabinetKind::Tall, 600, "oak-veneer"),
        (CabinetKind::Corner, 1000, "oak-veneer"),
        (CabinetKind::Wall, 600, "white-melamine"),
        (CabinetKind::Wall, 800, "white-melamine"),
        (CabinetKind::Wall, 500, "white-melamine"),
    ]);
    let list = cut_list(&d);
    let prod = &d.production;
    let (sheets, unplaced) = nest(&list, prod);
    assert!(unplaced.is_empty(), "{unplaced:?}");
    let (kerf, trim) = (prod.kerf, prod.trim);
    for (gi, g) in list.groups.iter().enumerate() {
        // Every part exactly once.
        let mut count = vec![0usize; g.rows.len()];
        for s in sheets.iter().filter(|s| s.group == gi) {
            for p in &s.placements {
                count[p.row] += 1;
                let r = &g.rows[p.row];
                // The right size, turned only without grain.
                if p.rotated {
                    assert!(!g.grain, "a grained part was turned");
                    assert_eq!((p.w, p.h), (r.width, r.length));
                } else {
                    assert_eq!((p.w, p.h), (r.length, r.width));
                }
                // Inside the trimmed sheet.
                assert!(p.x >= trim && p.y >= trim);
                assert!(
                    p.x + p.w <= s.size[0] - trim && p.y + p.h <= s.size[1] - trim,
                    "{p:?} off the sheet"
                );
            }
            // No two parts closer than a saw cut.
            for (i, a) in s.placements.iter().enumerate() {
                for b in &s.placements[i + 1..] {
                    let apart = a.x + a.w + kerf <= b.x
                        || b.x + b.w + kerf <= a.x
                        || a.y + a.h + kerf <= b.y
                        || b.y + b.h + kerf <= a.y;
                    assert!(apart, "{a:?} and {b:?} overlap or share a cut");
                }
            }
            // Straight cuts free everything (parts with their kerf).
            let rects: Vec<(i64, i64, i64, i64)> = s
                .placements
                .iter()
                .map(|p| (p.x, p.y, p.w + kerf, p.h + kerf))
                .collect();
            assert!(
                guillotine(&rects, 0, 0, s.size[0] + kerf, s.size[1] + kerf),
                "a sheet needs a cut that does not go edge to edge"
            );
        }
        let want: Vec<usize> = g.rows.iter().map(|r| r.qty).collect();
        assert_eq!(count, want, "{}", g.material);
    }
}

#[test]
fn a_part_bigger_than_the_sheet_is_named_not_dropped() {
    let mut d = kitchen(&[(CabinetKind::Tall, 600, "oak-veneer")]);
    d.production.sheet = [1800, 1220];
    let (_, unplaced) = nest(&cut_list(&d), &d.production);
    // The tall unit's sides, back and doors are 2100 mm long, along the grain of oak.
    assert!(!unplaced.is_empty());
    assert!(
        unplaced
            .iter()
            .all(|u| u.why.contains("grain") || u.why.contains("larger"))
    );
}

#[test]
fn a_quote_reproduces_by_hand() {
    let mut d = kitchen(&[
        (CabinetKind::Base, 600, "white-melamine"),
        (CabinetKind::Base, 600, "white-melamine"),
    ]);
    d.items.insert(
        "i9".into(),
        Item {
            id: "i9".into(),
            kind: ItemKind::Worktop(Worktop {
                length: 1200,
                depth: 600,
                thickness: 38,
                material: "oak-block".into(),
            }),
            mount: Mount::Wall {
                wall_id: "w1".into(),
                side: Side::Positive,
                offset: 0,
                elevation: 870,
            },
        },
    );
    let pr = &mut d.production.prices;
    pr.boards.push(BoardPrice {
        material: "white-melamine".into(),
        thickness: 18,
        per_sheet: 6500,
    });
    pr.boards.push(BoardPrice {
        material: "white-melamine".into(),
        thickness: 6,
        per_sheet: 2200,
    });
    pr.banding.push(MaterialPrice {
        material: "white-melamine".into(),
        per_metre: 45,
    });
    pr.worktops.push(MaterialPrice {
        material: "oak-block".into(),
        per_metre: 9000,
    });
    pr.hardware.hinge = Some(350);
    pr.hardware.handle = Some(400);
    pr.hardware.shelf_pin = Some(5);
    pr.labour.per_cabinet = Some(2500);
    // No runner price and no cutting price: those lines are named as missing.
    pr.markup_percent = 20;
    pr.vat_percent = 16;

    let list = cut_list(&d);
    let (sheets, _) = nest(&list, &d.production);
    let b = bom(&d, &list, &sheets);
    let q = quote(&d, &b, sheets.len());

    // By hand. Sheets: count them from the layout.
    let n18 = sheets.iter().filter(|s| s.thickness == 18).count() as i64;
    let n6 = sheets.iter().filter(|s| s.thickness == 6).count() as i64;
    // Banding: each unit bands 2 sides × 720 (front edges), bottom 564, front rail 564, shelf 564,
    // plinth 600, and two doors all round (2 × (2 × 716 + 296 + 297)). Plus 30 mm on every edge.
    let doors = 2 * 716 + 2 * 716 + 296 * 2 + 297 * 2;
    let per_unit = 2 * 720 + 564 * 3 + 600 + doors;
    let edges_per_unit = 2 + 3 + 1 + 8;
    let band_mm = 2 * (per_unit + edges_per_unit * 30);
    let band_cm = (band_mm + 9) / 10;
    let band_amount = (band_cm * 45 * 2 + 100) / 200; // cm × price / 100, half up
    // Hardware: 2 doors × 2 hinges, 2 handles, 1 shelf × 4 pins, per unit.
    let hinges = 2 * 4 * 350;
    let handles = 2 * 2 * 400;
    let pins = 2 * 4 * 5;
    let worktop = 120 * 9000 / 100;
    let assembly = 2 * 2500;
    let subtotal = n18 * 6500 + n6 * 2200 + band_amount + worktop + hinges + handles + pins + assembly;
    let markup = (subtotal * 20 * 2 + 100) / 200;
    let vat = ((subtotal + markup) * 16 * 2 + 100) / 200;
    assert_eq!(q.subtotal, subtotal, "{:#?}", q.lines);
    assert_eq!((q.markup, q.vat, q.total), (markup, vat, subtotal + markup + vat));
    assert_eq!(q.missing, vec!["Cutting and edging".to_owned()]);
    let csv = quote_csv(&q);
    assert!(csv.contains(&format!("Total,,,,{}", q.total)));
}
