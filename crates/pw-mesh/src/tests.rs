//! Behaviour of the 3D model: surface areas match the walls and openings exactly, faces point
//! outward, and pictures come out the right way round.

use glam::Vec3;
use pw_doc::{DesignDocument, End, Opening, OpeningKind, Side};
use pw_geom::PointMm;

use crate::camera::{Orbit, Walker};
use crate::scene::{Material, SceneOptions, build_scene};
use crate::shade::{BACKGROUND, srgba};

fn wall(d: &mut DesignDocument, a: (i64, i64), b: (i64, i64), t: i64) -> String {
    pw_topology::add_wall(d, PointMm::new(a.0, a.1), PointMm::new(b.0, b.1), t, 2700)
        .unwrap()
        .remove(0)
}

fn opening(
    d: &mut DesignDocument,
    wall_id: &str,
    kind: OpeningKind,
    offset: i64,
    width: i64,
    height: i64,
    sill: i64,
) {
    let id = format!("o{}", d.openings.len() + 1);
    d.openings.insert(
        id.clone(),
        Opening {
            id,
            wall_id: wall_id.into(),
            kind,
            offset,
            width,
            height,
            sill_height: sill,
            hinge: End::A,
            swing: Side::Positive,
        },
    );
}

fn area(d: &DesignDocument, m: Material) -> f32 {
    let rooms = pw_topology::detect_rooms(d);
    build_scene(d, &rooms, SceneOptions::default())
        .mesh(m)
        .map_or(0.0, |x| x.area())
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn a_lone_wall_is_a_closed_box_of_the_right_size() {
    let mut d = DesignDocument::new();
    wall(&mut d, (0, 0), (4000, 0), 200);
    // Two 4 × 2.7 m faces and two 0.2 × 2.7 m ends; a 4 × 0.2 m top.
    assert!(close(area(&d, Material::Wall), 2.0 * 4.0 * 2.7 + 2.0 * 0.2 * 2.7));
    assert!(close(area(&d, Material::WallTop), 4.0 * 0.2));
}

#[test]
fn a_window_takes_its_hole_out_of_both_faces_and_adds_its_reveals() {
    let mut d = DesignDocument::new();
    let w = wall(&mut d, (0, 0), (4000, 0), 200);
    opening(&mut d, &w, OpeningKind::Window, 2000, 1200, 1200, 900);
    let faces = 2.0 * 4.0 * 2.7 + 2.0 * 0.2 * 2.7 - 2.0 * 1.2 * 1.2;
    let reveals = 2.0 * 0.2 * 1.2 + 2.0 * 1.2 * 0.2; // jambs, sill and head
    assert!(
        close(area(&d, Material::Wall), faces + reveals),
        "{}",
        area(&d, Material::Wall)
    );
    assert!(close(area(&d, Material::WallTop), 0.8));
    // Glass fills the frame's inside: 50 mm frame all round.
    assert!(close(area(&d, Material::Glass), 1.1 * 1.1));
}

#[test]
fn a_door_as_tall_as_its_wall_leaves_no_wall_top_over_it() {
    let mut d = DesignDocument::new();
    let w = wall(&mut d, (0, 0), (4000, 0), 200);
    opening(&mut d, &w, OpeningKind::Door, 2000, 900, 2700, 0);
    assert!(close(area(&d, Material::WallTop), 0.8 - 0.9 * 0.2));
    let faces = 2.0 * 4.0 * 2.7 + 2.0 * 0.2 * 2.7 - 2.0 * 0.9 * 2.7;
    assert!(close(area(&d, Material::Wall), faces + 2.0 * 0.2 * 2.7));
    assert!(area(&d, Material::DoorLeaf) > 0.0);
}

#[test]
fn every_face_points_away_from_the_wall_and_winds_counter_clockwise() {
    let mut d = DesignDocument::new();
    wall(&mut d, (1000, 500), (4000, 2500), 200);
    let rooms = pw_topology::detect_rooms(&d);
    let scene = build_scene(&d, &rooms, SceneOptions::default());
    let (a, b) = (Vec3::new(1.0, 0.0, 0.5), Vec3::new(4.0, 0.0, 2.5));
    for m in [Material::Wall, Material::WallTop] {
        let mesh = scene.mesh(m).unwrap();
        for (t, n) in mesh.triangles().zip(mesh.normals.as_chunks::<3>().0) {
            let n = n[0];
            assert!((t[1] - t[0]).cross(t[2] - t[0]).dot(n) > 0.0, "winding");
            let c = (t[0] + t[1] + t[2]) / 3.0;
            // Step a little off the face along its normal: that must be outside the solid wall,
            // and a little the other way inside it.
            let ab = b - a;
            let solid = |p: Vec3| {
                let along = (p - a).dot(ab) / ab.length();
                let off = (p - a - ab.normalize() * along).with_y(0.0).length();
                (0.0..=ab.length()).contains(&along) && off <= 0.1 && (0.0..=2.7).contains(&p.y)
            };
            assert!(
                !solid(c + n * 0.01) && solid(c - n * 0.01),
                "normal {n:?} at {c:?}"
            );
        }
    }
}

fn example_flat() -> DesignDocument {
    let text = include_str!("../../../examples/two-bedroom-flat.json");
    let script: serde_json::Value = serde_json::from_str(text).unwrap();
    let mut d = DesignDocument::new();
    // Build the walls of the example directly (the engine is a layer above this crate).
    for step in script["steps"].as_array().unwrap() {
        let p = &step["params"];
        let pt = |v: &serde_json::Value| PointMm::new(v[0].as_i64().unwrap(), v[1].as_i64().unwrap());
        match step["cmd"].as_str().unwrap() {
            "wall.addChain" => {
                let pts: Vec<PointMm> = p["points"].as_array().unwrap().iter().map(pt).collect();
                for i in 0..pts.len() {
                    pw_topology::add_wall(&mut d, pts[i], pts[(i + 1) % pts.len()], 200, 2700).unwrap();
                }
            }
            "wall.add" => {
                pw_topology::add_wall(&mut d, pt(&p["from"]), pt(&p["to"]), 100, 2700).unwrap();
            }
            _ => {}
        }
    }
    d
}

#[test]
fn the_floor_is_exactly_the_rooms() {
    let d = example_flat();
    let rooms = pw_topology::detect_rooms(&d);
    assert_eq!(rooms.len(), 4);
    let expected: f64 = rooms.iter().map(|r| r.area_m2()).sum();
    let scene = build_scene(&d, &rooms, SceneOptions::default());
    let floor = scene.mesh(Material::Floor).unwrap().area() as f64;
    assert!((floor - expected).abs() < 1e-3, "{floor} vs {expected}");
    // With ceilings on, the ceiling matches the floor.
    let with = build_scene(
        &d,
        &rooms,
        SceneOptions {
            ceilings: true,
            ..Default::default()
        },
    );
    let ceiling = with.mesh(Material::Ceiling).unwrap().area() as f64;
    assert!((ceiling - expected).abs() < 1e-3);
}

fn near(c: [u8; 4], d: [u8; 4], tol: i32) -> bool {
    (0..3).all(|k| (c[k] as i32 - d[k] as i32).abs() <= tol)
}

#[test]
fn a_view_from_above_shows_the_plan_the_right_way_round() {
    // An L of two walls: one along the top (plan +x), one down the left side (plan +y).
    let mut d = DesignDocument::new();
    wall(&mut d, (0, 0), (4000, 0), 300);
    wall(&mut d, (0, 0), (0, 4000), 300);
    let scene = build_scene(&d, &[], SceneOptions::default());
    let orbit = Orbit {
        target: Vec3::new(2.0, 0.0, 2.0),
        yaw: (-90f32).to_radians(),
        pitch: (-89.5f32).to_radians(),
        distance: 14.0,
    };
    let img = crate::render(&scene, &orbit.camera(), 200, 200, 1);
    let top = srgba(Material::WallTop);
    let dark = |x: u32, y: u32| {
        let p = img.pixel(x, y);
        (p[0] as i32) < 90 && near(p, top, 40)
    };
    // Find the dark wall tops: the horizontal wall must be in the upper half, spanning to the
    // right; the vertical wall in the left half, spanning down. Nothing dark in the bottom right.
    let row_with_wall = (0..100).find(|&y| (0..200).filter(|&x| dark(x, y)).count() > 40);
    let col_with_wall = (0..100).find(|&x| (0..200).filter(|&y| dark(x, y)).count() > 40);
    assert!(row_with_wall.is_some(), "no horizontal wall in the top half");
    assert!(col_with_wall.is_some(), "no vertical wall in the left half");
    assert!(
        near(img.pixel(170, 170), BACKGROUND, 2),
        "{:?}",
        img.pixel(170, 170)
    );
}

#[test]
fn walking_inside_a_room_and_facing_a_wall_sees_the_wall() {
    let d = example_flat();
    let rooms = pw_topology::detect_rooms(&d);
    let scene = build_scene(
        &d,
        &rooms,
        SceneOptions {
            ceilings: true,
            ..Default::default()
        },
    );
    // Stand in bedroom 1 (x 5600–10000, y 0–3800) facing the far wall at x = 10000 between its
    // window (y 1150–2650) and the corner: look along +x from y = 700.
    let walker = Walker::new(7000.0, 700.0, 0.0);
    let img = crate::render(&scene, &walker.camera(), 160, 100, 1);
    let c = img.pixel(80, 50);
    assert!(!near(c, BACKGROUND, 3), "the walker sees through the wall: {c:?}");
    // Rendering is deterministic.
    assert_eq!(img, crate::render(&scene, &walker.camera(), 160, 100, 1));
}

/// Timing for the stage 3 report: `cargo test -p pw-mesh --release -- --ignored --nocapture`.
#[test]
#[ignore]
fn time_building_a_large_plan() {
    // A 12 × 12 grid of 3 m rooms: 312 walls, 144 rooms, a door in every vertical wall.
    let mut d = DesignDocument::new();
    let n = 12;
    for i in 0..=n {
        let c = i * 3000;
        wall(&mut d, (0, c), (n * 3000, c), 100);
        wall(&mut d, (c, 0), (c, n * 3000), 100);
    }
    let ids: Vec<(String, i64)> = d
        .walls
        .values()
        .filter(|w| {
            let (a, b) = d.wall_ends(w).unwrap();
            a.x == b.x && a.x > 0 && a.x < n * 3000
        })
        .map(|w| (w.id.clone(), d.wall_length(w) as i64))
        .collect();
    for (id, len) in ids {
        opening(&mut d, &id, OpeningKind::Door, len / 2, 800, 2100, 0);
    }
    let t0 = std::time::Instant::now();
    let rooms = pw_topology::detect_rooms(&d);
    let t1 = std::time::Instant::now();
    let scene = build_scene(
        &d,
        &rooms,
        SceneOptions {
            ceilings: true,
            ..Default::default()
        },
    );
    let t2 = std::time::Instant::now();
    let obs = crate::Obstacles::from_doc(&d);
    let t3 = std::time::Instant::now();
    println!(
        "{} walls, {} openings, {} rooms, {} triangles: rooms {:?}, model {:?}, obstacles {:?} ({} segments)",
        d.walls.len(),
        d.openings.len(),
        rooms.len(),
        scene.triangle_count(),
        t1 - t0,
        t2 - t1,
        t3 - t2,
        obs.len()
    );
}

#[test]
fn a_cabinet_stands_on_the_floor_against_its_wall() {
    use pw_doc::{Cabinet, CabinetKind, Item, ItemKind, Mount, Side};
    let mut d = DesignDocument::new();
    for (id, x, y) in [("v1", 0, 0), ("v2", 3000, 0)] {
        d.vertices
            .insert(id.into(), pw_doc::Vertex { id: id.into(), x, y });
    }
    d.walls.insert(
        "w1".into(),
        pw_doc::Wall {
            id: "w1".into(),
            a: "v1".into(),
            b: "v2".into(),
            thickness: 200,
            height: 2700,
        },
    );
    d.items.insert(
        "i1".into(),
        Item {
            id: "i1".into(),
            kind: ItemKind::Cabinet(Cabinet::standard(CabinetKind::Base, 600)),
            mount: Mount::Wall {
                wall_id: "w1".into(),
                side: Side::Positive,
                offset: 1000,
                elevation: 0,
            },
        },
    );
    let scene = build_scene(&d, &[], SceneOptions::default());
    let paint: Vec<glam::Vec3> = scene
        .parts
        .iter()
        .filter(|(m, _)| matches!(m, Material::Paint(_)))
        .flat_map(|(_, mesh)| mesh.positions.iter().copied())
        .collect();
    let lo = paint.iter().fold(glam::Vec3::splat(f32::MAX), |a, p| a.min(*p));
    let hi = paint.iter().fold(glam::Vec3::splat(f32::MIN), |a, p| a.max(*p));
    // 600 wide from x = 1.0 m, back on the face at y = 0.1 m, 580 mm deep with its doors, 870 mm tall.
    for (got, want) in [
        (lo.x, 1.0),
        (hi.x, 1.6),
        (lo.z, 0.1),
        (hi.z, 0.68),
        (lo.y, 0.0),
        (hi.y, 0.87),
    ] {
        assert!((got - want).abs() < 1e-4, "{got} vs {want}");
    }
    // Two doors, two handles.
    assert!(
        scene
            .mesh(Material::Fitting)
            .is_some_and(|m| m.triangle_count() == 24)
    );
}

/// A 2 × 1 PNG: red on the left, blue on the right.
fn red_blue_png() -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, 2, 1);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&[255, 0, 0, 0, 0, 255]).unwrap();
    }
    out
}

#[test]
fn a_picture_on_a_door_runs_with_its_grain() {
    use pw_doc::{Cabinet, CabinetKind, Item, ItemKind, MaterialDef, MaterialUse, Mount, Side};
    let mut d = DesignDocument::new();
    wall(&mut d, (0, 0), (3000, 0), 200);
    let wid = d.walls.keys().next().unwrap().clone();
    d.materials.insert(
        "m1".into(),
        MaterialDef {
            id: "m1".into(),
            name: "Walnut".into(),
            used_for: MaterialUse::Board,
            color: "#5A3A22".into(),
            texture: Some(pw_doc::texture::TextureDef {
                image: pw_doc::texture::data_url(&red_blue_png()).unwrap(),
                size: [1000, 1000],
            }),
            grain: None,
        },
    );
    let mut cab = Cabinet::standard(CabinetKind::Base, 600);
    (cab.doors, cab.front_material) = (1, "m1".into());
    d.items.insert(
        "i1".into(),
        Item {
            id: "i1".into(),
            kind: ItemKind::Cabinet(cab),
            mount: Mount::Wall {
                wall_id: wid,
                side: Side::Positive,
                offset: 1000,
                elevation: 0,
            },
        },
    );
    let scene = build_scene(&d, &[], SceneOptions::default());
    assert_eq!(scene.textures.len(), 1);
    let mesh = scene.mesh(Material::Texture(0)).unwrap();
    assert_eq!(mesh.uvs.len(), mesh.positions.len());
    // The door's face (facing the room, above the plinth): its 716 mm height runs along u (the
    // picture's width) and its 596 mm width along v, in 1 m tiles.
    let door: Vec<glam::Vec2> = mesh
        .positions
        .iter()
        .zip(&mesh.normals)
        .zip(&mesh.uvs)
        .filter(|((p, n), _)| n.z.abs() > 0.9 && p.y > 0.151 && p.z > 0.65)
        .map(|(_, uv)| *uv)
        .collect();
    let span = |f: &dyn Fn(&glam::Vec2) -> f32| {
        door.iter().map(f).fold(f32::NEG_INFINITY, f32::max)
            - door.iter().map(f).fold(f32::INFINITY, f32::min)
    };
    assert!((span(&|u| u.x) - 0.716).abs() < 1e-3, "{}", span(&|u| u.x));
    assert!((span(&|u| u.y) - 0.596).abs() < 1e-3, "{}", span(&|u| u.y));
    // Sampling: the middle of the left texel is red, of the right one blue, and it repeats.
    let lut: Vec<f32> = (0..=255u8).map(crate::shade::srgb_to_linear).collect();
    let t = &scene.textures[0];
    let red = crate::raster::sample(t, glam::Vec2::new(0.25, 0.5), &lut);
    let blue = crate::raster::sample(t, glam::Vec2::new(1.75, -0.5), &lut);
    assert!(red[0] > 0.99 && red[2] < 0.01, "{red:?}");
    assert!(blue[2] > 0.99 && blue[0] < 0.01, "{blue:?}");
}

#[test]
fn a_wall_shades_the_floor_on_its_far_side_from_the_sun() {
    let mut d = DesignDocument::new();
    wall(&mut d, (0, 0), (4000, 0), 200);
    wall(&mut d, (4000, 0), (4000, 4000), 200);
    wall(&mut d, (4000, 4000), (0, 4000), 200);
    wall(&mut d, (0, 4000), (0, 0), 200);
    let rooms = pw_topology::detect_rooms(&d);
    let scene = build_scene(&d, &rooms, SceneOptions::default());
    let map = crate::ShadowMap::build(&scene, crate::shade::SHADOW_MAP);
    // The sun stands over plan −x / −y at about 58°: the 2.7 m wall along y = 0 throws about 1.4 m
    // of shadow into the room; the far corner is in sun.
    let shaded = map.visibility(Vec3::new(2.0, 0.0, 0.5), Vec3::Y);
    let sunny = map.visibility(Vec3::new(3.0, 0.0, 3.0), Vec3::Y);
    assert!(shaded < 0.05, "{shaded}");
    assert!(sunny > 0.95, "{sunny}");
    // With ceilings the whole floor is out of the sun.
    let closed = build_scene(
        &d,
        &rooms,
        SceneOptions {
            ceilings: true,
            ..Default::default()
        },
    );
    let map = crate::ShadowMap::build(&closed, crate::shade::SHADOW_MAP);
    assert!(map.visibility(Vec3::new(3.0, 0.0, 3.0), Vec3::Y) < 0.05);
}

/// Timing for the shadow map: `cargo test -p pw-mesh --release -- --ignored --nocapture shadow_map_time`.
#[test]
#[ignore]
fn shadow_map_time() {
    let d = example_flat();
    let rooms = pw_topology::detect_rooms(&d);
    let scene = build_scene(&d, &rooms, SceneOptions::default());
    let t = std::time::Instant::now();
    for _ in 0..5 {
        let _ = crate::ShadowMap::build(&scene, crate::shade::SHADOW_MAP);
    }
    println!(
        "shadow map {} px: {:.1} ms each",
        crate::shade::SHADOW_MAP,
        t.elapsed().as_secs_f64() * 200.0
    );
}
