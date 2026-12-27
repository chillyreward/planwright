use pw_doc::{Cabinet, CabinetKind, End, Furniture, FurnitureKind, Worktop};

use super::*;

fn named<'a>(parts: &'a [Part], name: &str) -> &'a Part {
    parts
        .iter()
        .find(|p| p.name == name)
        .unwrap_or_else(|| panic!("no part {name}"))
}

#[test]
fn a_600_base_unit_has_exact_panels() {
    let c = Cabinet::standard(CabinetKind::Base, 600);
    let p = cabinet_parts(&c);
    // 720 high, 560 deep incl. a 6 mm back, 18 mm boards, 150 mm plinth.
    let side = named(&p, "Left side");
    assert_eq!((side.length, side.width, side.thickness), (720, 554, 18));
    let bottom = named(&p, "Bottom");
    assert_eq!((bottom.length, bottom.width, bottom.thickness), (564, 554, 18));
    let back = named(&p, "Back");
    assert_eq!((back.length, back.width, back.thickness), (720, 600, 6));
    let rail = named(&p, "Front rail");
    assert_eq!((rail.length, rail.width), (564, 100));
    let shelf = named(&p, "Shelf 1");
    assert_eq!((shelf.length, shelf.width), (564, 534));
    let plinth = named(&p, "Plinth");
    assert_eq!((plinth.length, plinth.width), (600, 150));
    // Two doors: 600 − 2 × 2 mm edge gaps − 3 mm joint = 593, so 296 + 297.
    let (d1, d2) = (named(&p, "Door 1"), named(&p, "Door 2"));
    assert_eq!(d1.length, 716);
    assert_eq!(d1.width + d2.width, 593);
    assert_eq!(d1.max[0] + FRONT_JOINT, d2.min[0]);
    assert_eq!(d1.min[0], FRONT_GAP);
    assert_eq!(d2.max[0], 600 - FRONT_GAP);
}

#[test]
fn no_two_panels_share_space() {
    for kind in CabinetKind::ALL {
        for w in [300, 450, 600, 1000] {
            let mut c = Cabinet::standard(kind, w.min(if kind == CabinetKind::Filler { 300 } else { w }));
            c.drawers = 2;
            let p = cabinet_parts(&c);
            for (i, a) in p.iter().enumerate() {
                for b in &p[i + 1..] {
                    assert!(!a.overlaps(b), "{kind:?} {w}: {} overlaps {}", a.name, b.name);
                }
            }
        }
    }
}

#[test]
fn every_panel_stays_inside_the_cabinet() {
    for kind in CabinetKind::ALL {
        let c = Cabinet::standard(kind, if kind == CabinetKind::Filler { 100 } else { 800 });
        let reach = c.reach();
        for p in cabinet_parts(&c) {
            assert!(p.min.iter().all(|&v| v >= 0), "{}", p.name);
            assert!(
                p.max[0] <= c.width && p.max[1] <= reach && p.max[2] <= c.total_height(),
                "{kind:?} {}",
                p.name
            );
        }
    }
}

#[test]
fn changing_the_width_changes_only_what_it_should() {
    let a = cabinet_parts(&Cabinet::standard(CabinetKind::Wall, 600));
    let mut c = Cabinet::standard(CabinetKind::Wall, 600);
    c.width = 500;
    let b = cabinet_parts(&c);
    assert_eq!(named(&a, "Left side").size(), named(&b, "Left side").size());
    assert_eq!(named(&a, "Top").length - 100, named(&b, "Top").length);
    assert_eq!(named(&b, "Shelf 2").length, 500 - 36);
}

#[test]
fn drawers_above_doors_and_drawers_alone_fill_the_front() {
    let mut c = Cabinet::standard(CabinetKind::Base, 600);
    c.doors = 1;
    c.drawers = 1;
    let p = cabinet_parts(&c);
    let drawer = named(&p, "Drawer front 1");
    let door = named(&p, "Door 1");
    assert_eq!(drawer.size()[2], DRAWER_FRONT);
    assert_eq!(door.max[2] + FRONT_JOINT, drawer.min[2]);
    assert_eq!(door.min[2], c.plinth + FRONT_GAP);

    c.doors = 0;
    c.drawers = 3;
    let p = cabinet_parts(&c);
    let total: Mm = p
        .iter()
        .filter(|p| p.front == Some(FrontKind::Drawer))
        .map(|p| p.size()[2])
        .sum();
    assert_eq!(total + 2 * FRONT_JOINT, c.height - 2 * FRONT_GAP);
}

#[test]
fn a_corner_unit_has_a_blind_panel_and_one_door_away_from_it() {
    let mut c = Cabinet::standard(CabinetKind::Corner, 1000);
    assert_eq!(c.blind, 550);
    for end in [End::A, End::B] {
        c.blind_end = end;
        let p = cabinet_parts(&c);
        let blind = named(&p, "Blind panel");
        let door = named(&p, "Door 1");
        let Some(FrontKind::Door { hinge }) = door.front else {
            panic!()
        };
        if end == End::A {
            assert!(blind.max[0] < door.min[0]);
            assert_eq!(hinge, End::B);
        } else {
            assert!(door.max[0] < blind.min[0]);
            assert_eq!(hinge, End::A);
        }
    }
}

#[test]
fn split_always_adds_up() {
    for total in [100, 593, 1000, 1001] {
        for n in 1..=5 {
            let v = split(total, n, FRONT_JOINT);
            assert_eq!(v.iter().sum::<Mm>() + FRONT_JOINT * (n - 1), total);
        }
    }
}

#[test]
fn worktops_and_furniture_are_their_stated_size() {
    let w = worktop_parts(&Worktop {
        length: 2400,
        depth: 600,
        thickness: 38,
        material: "oak-block".into(),
        cutouts: Vec::new(),
    });
    assert_eq!(w[0].size(), [2400, 600, 38]);
    for kind in FurnitureKind::ALL {
        let (fw, fd, fh) = kind.standard_size();
        let f = Furniture {
            kind,
            width: fw,
            depth: fd,
            height: fh,
            material: "linen".into(),
            label: String::new(),
        };
        let parts = furniture_parts(&f);
        assert!(!parts.is_empty());
        let max = |i: usize| parts.iter().map(|p| p.max[i]).max().unwrap_or(0);
        assert_eq!([max(0), max(1), max(2)], [fw, fd, fh], "{kind:?}");
        assert!(parts.iter().all(|p| p.role == Role::Furniture));
    }
}

#[test]
fn drawer_boxes_fit_between_the_runners_and_behind_their_fronts() {
    let mut c = Cabinet::standard(CabinetKind::Base, 600);
    (c.doors, c.drawers, c.shelves) = (0, 3, 1);
    let p = cabinet_parts(&c);
    // Inside 600 − 2 × 18 = 564, less 13 mm per runner = 538; 554 mm inside depth takes a 500 runner.
    for n in 1..=3 {
        let bottom = named(&p, &format!("Drawer {n} bottom"));
        assert_eq!((bottom.length, bottom.width, bottom.thickness), (538, 500, 6));
        let side = named(&p, &format!("Drawer {n} left side"));
        assert_eq!((side.length, side.thickness), (500, 18));
        let front = named(&p, &format!("Drawer front {n}"));
        assert!(
            bottom.min[2] > front.min[2] && side.max[2] < front.max[2],
            "box {n} inside its front"
        );
        assert_eq!(side.max[1], c.depth, "box front flush with the carcass front");
    }
    // All drawers and no doors: no room left for a shelf.
    assert!(p.iter().all(|q| !q.name.starts_with("Shelf")));
}

#[test]
fn runner_length_is_the_longest_that_fits() {
    assert_eq!(runner_length(554), Some(500));
    assert_eq!(runner_length(560), Some(550));
    assert_eq!(runner_length(255), None);
}

#[test]
fn every_shelf_rests_on_four_pins_just_below_it() {
    let c = Cabinet::standard(CabinetKind::Wall, 600);
    let p = cabinet_parts(&c);
    let pins: Vec<&Hole> = p
        .iter()
        .flat_map(|q| q.holes.iter())
        .filter(|h| h.purpose == HolePurpose::ShelfPin)
        .collect();
    assert_eq!(pins.len(), 4 * c.shelves as usize);
    for k in 1..=c.shelves {
        let shelf = named(&p, &format!("Shelf {k}"));
        let under = pins.iter().filter(|h| h.at[2] == shelf.min[2] - 3).count();
        assert_eq!(under, 4, "shelf {k}");
    }
}

#[test]
fn hinges_follow_door_height_and_hang_from_the_right_side() {
    assert_eq!(hinge_count(700), 2);
    assert_eq!(hinge_count(1200), 3);
    assert_eq!(hinge_count(1800), 4);
    assert_eq!(hinge_count(2096), 5);
    let c = Cabinet::standard(CabinetKind::Tall, 600);
    let p = cabinet_parts(&c);
    let d1 = named(&p, "Door 1");
    let cups: Vec<&Hole> = d1
        .holes
        .iter()
        .filter(|h| h.purpose == HolePurpose::HingeCup)
        .collect();
    let h = d1.max[2] - d1.min[2];
    assert_eq!(cups.len(), hinge_count(h));
    assert_eq!(cups[0].at[2] - d1.min[2], HINGE_INSET);
    assert_eq!(d1.max[2] - cups[cups.len() - 1].at[2], HINGE_INSET);
    assert!(cups.iter().all(|c| c.at[0] == d1.min[0] + 22 && c.diameter == 35));
    // Door 1 hangs on the left side: two plate holes per hinge, 32 mm apart.
    let plates = named(&p, "Left side")
        .holes
        .iter()
        .filter(|h| h.purpose == HolePurpose::HingePlate)
        .count();
    assert_eq!(plates, 2 * cups.len());
}

#[test]
fn every_hole_is_on_a_face_of_its_part() {
    for kind in CabinetKind::ALL {
        let mut c = Cabinet::standard(kind, if kind == CabinetKind::Filler { 100 } else { 800 });
        c.drawers = 1;
        for q in cabinet_parts(&c) {
            for h in &q.holes {
                let axis = h.normal.iter().position(|&v| v != 0).unwrap_or(0);
                let face = if h.normal[axis] > 0 {
                    q.max[axis]
                } else {
                    q.min[axis]
                };
                assert_eq!(h.at[axis], face, "{kind:?} {}: {:?}", q.name, h.purpose);
                for i in (0..3).filter(|&i| i != axis) {
                    assert!(
                        h.at[i] > q.min[i] && h.at[i] < q.max[i],
                        "{kind:?} {} {:?}",
                        q.name,
                        h.purpose
                    );
                }
                assert!(h.depth < q.thickness, "{} drilled through", q.name);
            }
        }
    }
}

#[test]
fn a_sink_cut_out_leaves_a_hole_and_keeps_the_rest_of_the_slab() {
    let w = Worktop {
        length: 2400,
        depth: 600,
        thickness: 38,
        material: "oak-block".into(),
        cutouts: vec![pw_doc::Cutout {
            kind: pw_doc::CutoutKind::Sink,
            x: 800,
            y: 80,
            width: 760,
            depth: 440,
        }],
    };
    let parts = worktop_parts(&w);
    assert_eq!(parts.len(), 4);
    let area: i128 = parts
        .iter()
        .map(|p| i128::from(p.size()[0]) * i128::from(p.size()[1]))
        .sum();
    assert_eq!(area, 2400 * 600 - 760 * 440);
    for (i, a) in parts.iter().enumerate() {
        for b in parts.iter().skip(i + 1) {
            assert!(!a.overlaps(b), "{} overlaps {}", a.name, b.name);
        }
        // Nothing solid inside the hole.
        let inside = a.min[0] < 1560 && 800 < a.max[0] && a.min[1] < 520 && 80 < a.max[1];
        assert!(!inside, "{} covers the sink", a.name);
    }
}
