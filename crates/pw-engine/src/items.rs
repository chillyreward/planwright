//! Commands for cabinets, worktops, furniture, materials and floors (stage 4).

use pw_doc::items::limits;
use pw_doc::{
    Cabinet, CabinetKind, DesignDocument, End, Furniture, FurnitureKind, Item, ItemKind, MaterialDef,
    MaterialUse, Mount, Side, Worktop, next_id, parse_color,
};
use pw_geom::{Mm, Vec2, point_in_polygon, round_mm};
use pw_topology as topo;
use pw_topology::outline::WallFrame;
use pw_topology::placement::free_runs;
use serde_json::{Value, json};

use crate::params::{self, refuse};
use crate::{CmdError, Session};

type R = Result<Value, CmdError>;

/// Where a new wall unit hangs by default: its underside 1 450 mm up, which leaves about 540 mm
/// above a standard 908 mm worktop.
pub const WALL_UNIT_ELEVATION: Mm = 1450;
/// Standard widths `run.fill` picks from, largest first.
pub const FILL_WIDTHS: [Mm; 6] = [800, 600, 500, 450, 400, 300];

/// What `kind` names: a cabinet type, `worktop`, or a furniture type.
enum Kind {
    Cabinet(CabinetKind),
    Worktop,
    Furniture(FurnitureKind),
}

fn parse_item_kind(s: &str) -> Result<Kind, CmdError> {
    Ok(match s {
        "base" => Kind::Cabinet(CabinetKind::Base),
        "wall" => Kind::Cabinet(CabinetKind::Wall),
        "tall" => Kind::Cabinet(CabinetKind::Tall),
        "corner" => Kind::Cabinet(CabinetKind::Corner),
        "filler" => Kind::Cabinet(CabinetKind::Filler),
        "worktop" => Kind::Worktop,
        "sofa" => Kind::Furniture(FurnitureKind::Sofa),
        "bed" => Kind::Furniture(FurnitureKind::Bed),
        "table" => Kind::Furniture(FurnitureKind::Table),
        "chair" => Kind::Furniture(FurnitureKind::Chair),
        "desk" => Kind::Furniture(FurnitureKind::Desk),
        "wardrobe" => Kind::Furniture(FurnitureKind::Wardrobe),
        "block" => Kind::Furniture(FurnitureKind::Block),
        o => {
            return refuse(format!(
                "`kind` is base, wall, tall, corner, filler, worktop, sofa, bed, table, chair, desk, wardrobe or block, not {o}"
            ));
        }
    })
}

/// The id `item.add` accepts for each cabinet type.
pub fn cabinet_kind_id(k: CabinetKind) -> &'static str {
    match k {
        CabinetKind::Base => "base",
        CabinetKind::Wall => "wall",
        CabinetKind::Tall => "tall",
        CabinetKind::Corner => "corner",
        CabinetKind::Filler => "filler",
    }
}

pub fn furniture_kind_id(k: FurnitureKind) -> &'static str {
    match k {
        FurnitureKind::Sofa => "sofa",
        FurnitureKind::Bed => "bed",
        FurnitureKind::Table => "table",
        FurnitureKind::Chair => "chair",
        FurnitureKind::Desk => "desk",
        FurnitureKind::Wardrobe => "wardrobe",
        FurnitureKind::Block => "block",
    }
}

fn parse_side(v: Option<&str>) -> Result<Option<Side>, CmdError> {
    match v {
        None => Ok(None),
        Some("positive") => Ok(Some(Side::Positive)),
        Some("negative") => Ok(Some(Side::Negative)),
        Some(o) => refuse(format!("`side` is positive or negative, not {o}")),
    }
}

fn count(p: &Value, key: &str) -> Result<Option<u8>, CmdError> {
    match params::opt_mm(p, key)? {
        None => Ok(None),
        Some(n) if (0..=8).contains(&n) => Ok(Some(n as u8)),
        Some(n) => refuse(format!("`{key}` must be 0 to 8, not {n}")),
    }
}

fn material(doc: &DesignDocument, p: &Value, key: &str) -> Result<Option<String>, CmdError> {
    match params::opt_str(p, key) {
        None => Ok(None),
        Some(m) if doc.material_color(m).is_some() => Ok(Some(m.to_owned())),
        Some(m) => refuse(format!("there is no material {m}; `material.list` shows them")),
    }
}

/// Applies the size and material fields in `p` to an item's kind.
fn apply_fields(doc: &DesignDocument, kind: &mut ItemKind, p: &Value) -> Result<(), CmdError> {
    match kind {
        ItemKind::Cabinet(c) => {
            c.width = params::opt_mm(p, "width")?.unwrap_or(c.width);
            c.height = params::opt_mm(p, "height")?.unwrap_or(c.height);
            c.depth = params::opt_mm(p, "depth")?.unwrap_or(c.depth);
            c.plinth = params::opt_mm(p, "plinth")?.unwrap_or(c.plinth);
            c.board = params::opt_mm(p, "board")?.unwrap_or(c.board);
            c.back = params::opt_mm(p, "back")?.unwrap_or(c.back);
            c.doors = count(p, "doors")?.unwrap_or(c.doors);
            c.drawers = count(p, "drawers")?.unwrap_or(c.drawers);
            c.shelves = count(p, "shelves")?.unwrap_or(c.shelves);
            c.blind = params::opt_mm(p, "blind")?.unwrap_or(c.blind);
            c.blind_end = match params::opt_str(p, "blindEnd") {
                None => c.blind_end,
                Some("a") => End::A,
                Some("b") => End::B,
                Some(o) => return refuse(format!("`blindEnd` is a or b, not {o}")),
            };
            if let Some(m) = material(doc, p, "carcassMaterial")? {
                c.carcass_material = m;
            }
            if let Some(m) = material(doc, p, "frontMaterial")? {
                c.front_material = m;
            }
            if let Some(m) = material(doc, p, "material")? {
                c.carcass_material = m.clone();
                c.front_material = m;
            }
        }
        ItemKind::Worktop(w) => {
            w.length = params::opt_mm(p, "width")?
                .or(params::opt_mm(p, "length")?)
                .unwrap_or(w.length);
            w.depth = params::opt_mm(p, "depth")?.unwrap_or(w.depth);
            w.thickness = params::opt_mm(p, "thickness")?.unwrap_or(w.thickness);
            if let Some(m) = material(doc, p, "material")? {
                w.material = m;
            }
        }
        ItemKind::Furniture(f) => {
            f.width = params::opt_mm(p, "width")?.unwrap_or(f.width);
            f.depth = params::opt_mm(p, "depth")?.unwrap_or(f.depth);
            f.height = params::opt_mm(p, "height")?.unwrap_or(f.height);
            if let Some(m) = material(doc, p, "material")? {
                f.material = m;
            }
            if let Some(l) = params::opt_str(p, "label") {
                f.label = l.trim().to_owned();
            }
        }
    }
    Ok(())
}

/// A wall, a side and the offset along the wall closest to a plan point.
fn wall_place_at(doc: &DesignDocument, at: Vec2, max: f64) -> Result<(String, Side, f64), CmdError> {
    let (w, pr) = topo::nearest_wall(doc, at, max).ok_or_else(|| {
        CmdError::Refused(format!(
            "there is no wall near {}, {}",
            round_mm(at.x),
            round_mm(at.y)
        ))
    })?;
    let wall = &doc.walls[&w];
    let f = WallFrame::of(doc, wall)
        .ok_or_else(|| CmdError::Refused(format!("wall {w} has a missing corner")))?;
    let side = if (at - f.a).dot(f.n) >= 0.0 {
        Side::Positive
    } else {
        Side::Negative
    };
    Ok((w, side, pr.t * f.len))
}

fn wall_exists(d: &DesignDocument, id: &str) -> Result<(), CmdError> {
    if d.walls.contains_key(id) {
        Ok(())
    } else {
        refuse(format!("there is no wall {id}"))
    }
}

pub fn item_add(s: &mut Session, p: &Value) -> R {
    let kind_word = params::str(p, "kind")?;
    let kind = parse_item_kind(kind_word)?;
    let mut item_kind = match kind {
        Kind::Cabinet(k) => {
            let w = params::opt_mm(p, "width")?.unwrap_or(match k {
                CabinetKind::Corner => 1000,
                CabinetKind::Filler => 50,
                _ => 600,
            });
            let mut c = Cabinet::standard(k, w);
            // A corner unit's blind part follows its width unless it is given.
            if k == CabinetKind::Corner && p.get("blind").is_none() {
                c.blind = (w - 450).max(0);
            }
            ItemKind::Cabinet(c)
        }
        Kind::Worktop => ItemKind::Worktop(Worktop {
            length: 600,
            depth: 600,
            thickness: 38,
            material: "white-quartz".into(),
            cutouts: Vec::new(),
        }),
        Kind::Furniture(f) => {
            let (w, d, h) = f.standard_size();
            ItemKind::Furniture(Furniture {
                kind: f,
                width: w,
                depth: d,
                height: h,
                material: match f {
                    FurnitureKind::Sofa | FurnitureKind::Bed | FurnitureKind::Chair => "linen".into(),
                    _ => "light-wood".into(),
                },
                label: String::new(),
            })
        }
    };
    apply_fields(s.document(), &mut item_kind, p)?;
    let id = next_id(s.document(), "i");
    let mut item = Item {
        id: id.clone(),
        kind: item_kind,
        mount: Mount::Floor {
            x: 0,
            y: 0,
            rotation: 0,
        },
    };
    let default_elevation = match &item.kind {
        ItemKind::Cabinet(c) if c.kind == CabinetKind::Wall => WALL_UNIT_ELEVATION,
        ItemKind::Worktop(_) => 870,
        _ => 0,
    };
    let free =
        matches!(item.kind, ItemKind::Furniture(_)) && p.get("wall").is_none() && p.get("onWall").is_none();
    if free {
        let at = params::point(p, "at")?;
        let rotation = params::opt_mm(p, "rotation")?.unwrap_or(0).rem_euclid(360);
        item.mount = Mount::Floor {
            x: at.x,
            y: at.y,
            rotation,
        };
    } else if let Some(wall) = params::opt_str(p, "wall") {
        wall_exists(s.document(), wall)?;
        let side = parse_side(params::opt_str(p, "side"))?.ok_or_else(|| {
            CmdError::Refused("`side` is required with `wall`: positive or negative".into())
        })?;
        item.mount = Mount::Wall {
            wall_id: wall.to_owned(),
            side,
            offset: params::mm(p, "offset")?,
            elevation: params::opt_mm(p, "elevation")?.unwrap_or(default_elevation),
        };
    } else {
        // `at`: the item is centred on the nearest point of the nearest wall, on the side clicked.
        let at = params::point(p, "at")?.to_vec2();
        let (wall, side, along) = wall_place_at(s.document(), at, 1500.0)?;
        let side = parse_side(params::opt_str(p, "side"))?.unwrap_or(side);
        item.mount = Mount::Wall {
            wall_id: wall,
            side,
            offset: round_mm(along - item.width() as f64 / 2.0),
            elevation: params::opt_mm(p, "elevation")?.unwrap_or(default_elevation),
        };
    }
    let out = json!({ "item": id, "mount": serde_json::to_value(&item.mount).unwrap_or(Value::Null) });
    s.doc_mut().items.insert(id, item);
    Ok(out)
}

/// When a wall-mounted item's width changes, the items standing in an unbroken line after it (on
/// the same wall face, at heights that meet it) move along by the same amount: the run re-flows.
fn reflow(doc: &mut DesignDocument, id: &str, old_end: Mm, delta: Mm) {
    let Some(me) = doc.items.get(id).cloned() else {
        return;
    };
    let Some((wall, side, _)) = me.on_wall() else {
        return;
    };
    let (wall, z0, z1) = (wall.to_owned(), me.elevation(), me.elevation() + me.height());
    let mut end = old_end;
    loop {
        let next = doc
            .items
            .values()
            .find(|i| {
                i.id != id
                    && i.on_wall()
                        .is_some_and(|(w, sd, off)| w == wall && sd == side && off == end)
                    && i.elevation() < z1
                    && z0 < i.elevation() + i.height()
            })
            .map(|i| i.id.clone());
        let Some(nid) = next else { break };
        let Some(n) = doc.items.get_mut(&nid) else { break };
        end += n.width();
        if let Mount::Wall { offset, .. } = &mut n.mount {
            *offset += delta;
        }
    }
}

pub fn item_update(s: &mut Session, p: &Value) -> R {
    let id = params::str(p, "item")?.to_owned();
    let mut item = s
        .document()
        .items
        .get(&id)
        .cloned()
        .ok_or_else(|| CmdError::Refused(format!("there is no item {id}")))?;
    let old_width = item.width();
    let old_end = item.on_wall().map(|(_, _, o)| o + old_width);
    apply_fields(s.document(), &mut item.kind, p)?;
    let delta = item.width() - old_width;
    s.doc_mut().items.insert(id.clone(), item);
    let reflowed = p.get("reflow").and_then(Value::as_bool).unwrap_or(true);
    if let (Some(end), true, true) = (old_end, delta != 0, reflowed) {
        reflow(s.doc_mut(), &id, end, delta);
    }
    Ok(json!({ "item": id }))
}

pub fn item_move(s: &mut Session, p: &Value) -> R {
    let id = params::str(p, "item")?.to_owned();
    let mut item = s
        .document()
        .items
        .get(&id)
        .cloned()
        .ok_or_else(|| CmdError::Refused(format!("there is no item {id}")))?;
    let (dx, dy) = (
        params::opt_mm(p, "dx")?.unwrap_or(0),
        params::opt_mm(p, "dy")?.unwrap_or(0),
    );
    match &mut item.mount {
        Mount::Wall {
            wall_id,
            side,
            offset,
            elevation,
        } => {
            if let Some(w) = params::opt_str(p, "wall") {
                wall_exists(s.document(), w)?;
                *wall_id = w.to_owned();
            }
            *side = parse_side(params::opt_str(p, "side"))?.unwrap_or(*side);
            *offset =
                params::opt_mm(p, "offset")?.unwrap_or(*offset) + params::opt_mm(p, "along")?.unwrap_or(0);
            *elevation = params::opt_mm(p, "elevation")?.unwrap_or(*elevation);
        }
        Mount::Floor { x, y, rotation } => {
            if let Some(at) = p.get("at") {
                let at = params::point_value(at)
                    .ok_or_else(|| CmdError::Refused("`at` must be [x, y] in whole millimetres".into()))?;
                (*x, *y) = (at.x, at.y);
            }
            *x += dx;
            *y += dy;
            *rotation = params::opt_mm(p, "rotation")?
                .unwrap_or(*rotation)
                .rem_euclid(360);
        }
    }
    s.doc_mut().items.insert(id.clone(), item);
    Ok(json!({ "item": id }))
}

pub fn item_delete(s: &mut Session, p: &Value) -> R {
    let ids = params::ids(p, "item", "items")?;
    for id in &ids {
        if s.doc_mut().items.remove(id).is_none() {
            return refuse(format!("there is no item {id}"));
        }
    }
    Ok(json!({ "deleted": ids }))
}

pub fn item_list(s: &mut Session, _: &Value) -> R {
    let d = s.document();
    let list: Vec<Value> = d
        .items
        .values()
        .map(|i| {
            json!({
                "item": i.id,
                "is": i.word(),
                "width": i.width(),
                "depth": i.depth(),
                "height": i.height(),
                "elevation": i.elevation(),
                "mount": serde_json::to_value(&i.mount).unwrap_or(Value::Null),
                "parts": pw_parametric::parts(i).len(),
            })
        })
        .collect();
    Ok(json!({ "items": list }))
}

pub fn item_parts(s: &mut Session, p: &Value) -> R {
    let id = params::str(p, "item")?;
    let item = s
        .document()
        .items
        .get(id)
        .ok_or_else(|| CmdError::Refused(format!("there is no item {id}")))?;
    let parts: Vec<Value> = pw_parametric::parts(item)
        .iter()
        .map(|q| {
            json!({
                "name": q.name,
                "material": q.material,
                "length": q.length,
                "width": q.width,
                "thickness": q.thickness,
                "bandedEdges": q.banded,
            })
        })
        .collect();
    Ok(json!({ "item": id, "parts": parts }))
}

/// Chooses standard widths that fill `len` as closely as possible with as few units as possible.
/// Returns the widths and what is left over (always less than 50 mm, or `len` if even the
/// narrowest unit does not fit).
pub fn choose_widths(len: Mm, widths: &[Mm]) -> (Vec<Mm>, Mm) {
    if len <= 0 {
        return (Vec::new(), len.max(0));
    }
    // Unbounded knapsack on whole millimetres: best[x] = fewest units summing to exactly x.
    let n = len as usize;
    let mut best: Vec<Option<(u32, Mm)>> = vec![None; n + 1];
    best[0] = Some((0, 0));
    for x in 1..=n {
        for &w in widths {
            let w_u = w as usize;
            if w > 0
                && w_u <= x
                && let Some((c, _)) = best[x - w_u]
                && best[x].is_none_or(|(bc, _)| c + 1 < bc)
            {
                best[x] = Some((c + 1, w));
            }
        }
    }
    // The largest fillable length not over `len`.
    let Some(fill) = (0..=n).rev().find(|&x| best[x].is_some()) else {
        return (Vec::new(), len);
    };
    let mut out = Vec::new();
    let mut x = fill;
    while x > 0 {
        let Some((_, w)) = best[x] else { break };
        out.push(w);
        x -= w as usize;
    }
    out.sort_unstable_by(|a, b| b.cmp(a));
    (out, len - fill as Mm)
}

/// Fills the free stretches of one wall face with standard cabinets, closing what is left with a
/// filler. Everything added is one undo step.
pub fn run_fill(s: &mut Session, p: &Value) -> R {
    let wall = params::str(p, "wall")?.to_owned();
    wall_exists(s.document(), &wall)?;
    let side = parse_side(params::opt_str(p, "side"))?
        .ok_or_else(|| CmdError::Refused("`side` is required: positive or negative".into()))?;
    let row = params::opt_str(p, "row").unwrap_or("base");
    let kind = match row {
        "base" => CabinetKind::Base,
        "wall" => CabinetKind::Wall,
        "tall" => CabinetKind::Tall,
        o => return refuse(format!("`row` is base, wall or tall, not {o}")),
    };
    let widths: Vec<Mm> = match p.get("widths").and_then(Value::as_array) {
        Some(a) => a
            .iter()
            .filter_map(Value::as_i64)
            .filter(|w| limits::CABINET_WIDTH.contains(w))
            .collect(),
        None => FILL_WIDTHS.to_vec(),
    };
    if widths.is_empty() {
        return refuse("`widths` needs at least one width between 100 and 1500 mm");
    }
    if p.get("width").is_some() {
        return refuse("run.fill chooses widths itself; give `widths` to choose from");
    }
    // Sizes and materials given here (height, depth, frontMaterial, …) apply to every unit.
    let mut template_kind = ItemKind::Cabinet(Cabinet::standard(kind, 600));
    apply_fields(s.document(), &mut template_kind, p)?;
    let ItemKind::Cabinet(template) = template_kind else {
        return refuse("internal: the template is not a cabinet");
    };
    let z0 = if kind == CabinetKind::Wall {
        params::opt_mm(p, "elevation")?.unwrap_or(WALL_UNIT_ELEVATION)
    } else {
        0
    };
    let z1 = z0 + template.total_height();
    let runs = free_runs(
        s.document(),
        &wall,
        side,
        template.reach() as f64,
        z0 as f64,
        z1 as f64,
        &[],
    );
    let from = params::opt_mm(p, "from")?;
    let to = params::opt_mm(p, "to")?;
    let mut added = Vec::new();
    for (a, b) in runs {
        // Whole millimetres inside the free stretch, clipped to from..to when given.
        let a = (a.ceil() as Mm).max(from.unwrap_or(Mm::MIN));
        let b = (b.floor() as Mm).min(to.unwrap_or(Mm::MAX));
        if b - a < *widths.iter().min().unwrap_or(&100) {
            continue;
        }
        let (chosen, left) = choose_widths(b - a, &widths);
        let mut at = a;
        for w in chosen {
            let id = next_id(s.document(), "i");
            let mut c = template.clone();
            c.width = w;
            c.doors = Cabinet::standard(kind, w).doors;
            let item = Item {
                id: id.clone(),
                kind: ItemKind::Cabinet(c),
                mount: Mount::Wall {
                    wall_id: wall.clone(),
                    side,
                    offset: at,
                    elevation: z0,
                },
            };
            s.doc_mut().items.insert(id.clone(), item);
            added.push(id);
            at += w;
        }
        if left >= *limits::FILLER_WIDTH.start() && !added.is_empty() {
            let id = next_id(s.document(), "i");
            let mut c = Cabinet::standard(CabinetKind::Filler, left);
            c.height = template.height;
            c.plinth = template.plinth;
            c.depth = template.reach();
            c.front_material = template.front_material.clone();
            c.carcass_material = template.carcass_material.clone();
            s.doc_mut().items.insert(
                id.clone(),
                Item {
                    id: id.clone(),
                    kind: ItemKind::Cabinet(c),
                    mount: Mount::Wall {
                        wall_id: wall.clone(),
                        side,
                        offset: at,
                        elevation: z0,
                    },
                },
            );
            added.push(id);
        }
    }
    if added.is_empty() {
        return refuse(format!(
            "there is no free stretch on that side of wall {wall} wide enough for a cabinet"
        ));
    }
    Ok(json!({ "added": added }))
}

/// Lays a worktop over every unbroken line of base and corner units on one wall face. Existing
/// worktops on that face are replaced. The worktop sits on the units, runs their full length and
/// reaches `overhang` mm past their doors.
pub fn worktop_fit(s: &mut Session, p: &Value) -> R {
    let wall = params::str(p, "wall")?.to_owned();
    wall_exists(s.document(), &wall)?;
    let side = parse_side(params::opt_str(p, "side"))?
        .ok_or_else(|| CmdError::Refused("`side` is required: positive or negative".into()))?;
    let thickness = params::opt_mm(p, "thickness")?.unwrap_or(38);
    let overhang = params::opt_mm(p, "overhang")?.unwrap_or(20);
    let mat = material(s.document(), p, "material")?.unwrap_or_else(|| "white-quartz".into());
    // Base-row units on this face, in order along the wall.
    let mut units: Vec<(Mm, Mm, Mm, Mm)> = s
        .document()
        .items
        .values()
        .filter_map(|i| {
            let ItemKind::Cabinet(c) = &i.kind else {
                return None;
            };
            if !matches!(
                c.kind,
                CabinetKind::Base | CabinetKind::Corner | CabinetKind::Filler
            ) || i.elevation() != 0
            {
                return None;
            }
            let (w, sd, off) = i.on_wall()?;
            (w == wall && sd == side).then_some((off, off + c.width, c.total_height(), c.reach()))
        })
        .collect();
    units.sort_unstable();
    if units.is_empty() {
        return refuse(format!("there are no base units on that side of wall {wall}"));
    }
    let old: Vec<String> = s
        .document()
        .items
        .values()
        .filter(|i| {
            matches!(i.kind, ItemKind::Worktop(_))
                && i.on_wall().is_some_and(|(w, sd, _)| w == wall && sd == side)
        })
        .map(|i| i.id.clone())
        .collect();
    for id in &old {
        s.doc_mut().items.remove(id);
    }
    // Group touching units into lines.
    let mut lines: Vec<(Mm, Mm, Mm, Mm)> = Vec::new();
    for u in units {
        match lines.last_mut() {
            Some(l) if u.0 <= l.1 => {
                if u.2 != l.2 {
                    return refuse(format!(
                        "the base units on wall {wall} are not all the same height ({} and {} mm); a worktop needs a level top",
                        l.2, u.2
                    ));
                }
                l.1 = l.1.max(u.1);
                l.3 = l.3.max(u.3);
            }
            _ => lines.push(u),
        }
    }
    let mut added = Vec::new();
    for (a, b, top, reach) in lines {
        let id = next_id(s.document(), "i");
        let depth = params::opt_mm(p, "depth")?.unwrap_or(reach + overhang);
        // Where another worktop (round a corner) or a wall is in the way, stop against it: the
        // two tops butt at the corner the way they are fitted.
        let free = free_runs(
            s.document(),
            &wall,
            side,
            depth as f64,
            top as f64,
            (top + thickness) as f64,
            &[],
        );
        let best = free
            .iter()
            .map(|(f0, f1)| ((f0.ceil() as Mm).max(a), (f1.floor() as Mm).min(b)))
            .filter(|(x0, x1)| x1 > x0)
            .max_by_key(|(x0, x1)| x1 - x0);
        let Some((a, b)) = best else { continue };
        s.doc_mut().items.insert(
            id.clone(),
            Item {
                id: id.clone(),
                kind: ItemKind::Worktop(Worktop {
                    length: b - a,
                    depth,
                    thickness,
                    material: mat.clone(),
                    cutouts: Vec::new(),
                }),
                mount: Mount::Wall {
                    wall_id: wall.clone(),
                    side,
                    offset: a,
                    elevation: top,
                },
            },
        );
        added.push(id);
    }
    Ok(json!({ "added": added, "replaced": old }))
}

fn parse_use(v: &str) -> Result<MaterialUse, CmdError> {
    Ok(match v {
        "board" => MaterialUse::Board,
        "worktop" => MaterialUse::Worktop,
        "floor" => MaterialUse::Floor,
        "furniture" => MaterialUse::Furniture,
        o => {
            return refuse(format!(
                "`usedFor` is board, worktop, floor or furniture, not {o}"
            ));
        }
    })
}

pub fn material_list(s: &mut Session, _: &Value) -> R {
    let d = s.document();
    let list: Vec<Value> = d
        .all_materials()
        .into_iter()
        .map(|(id, name, u)| {
            let [r, g, b] = d.material_color(&id).unwrap_or([0, 0, 0]);
            json!({
                "material": id,
                "name": name,
                "usedFor": serde_json::to_value(u).unwrap_or(Value::Null),
                "color": format!("#{r:02X}{g:02X}{b:02X}"),
                "builtIn": !d.materials.contains_key(&id),
            })
        })
        .collect();
    Ok(json!({ "materials": list }))
}

pub fn material_add(s: &mut Session, p: &Value) -> R {
    let name = params::str(p, "name")?.trim().to_owned();
    let used_for = parse_use(params::str(p, "usedFor")?)?;
    let color = params::str(p, "color")?.trim().to_uppercase();
    if parse_color(&color).is_none() {
        return refuse(format!("`color` must be #RRGGBB, not {color}"));
    }
    let texture = match p.get("texture") {
        None | Some(Value::Null) => None,
        Some(t) => Some(texture_param(t)?),
    };
    let id = next_id(s.document(), "m");
    s.doc_mut().materials.insert(
        id.clone(),
        MaterialDef {
            id: id.clone(),
            name,
            used_for,
            color,
            texture,
            grain: p.get("grain").and_then(Value::as_bool),
        },
    );
    Ok(json!({ "material": id }))
}

/// A texture from a command: `{ "image": data URL or base64 | "file": path, "size": [w, h] }`.
/// A file is read here (desktop and CLI); the browser passes the picture's data URL.
fn texture_param(t: &Value) -> Result<pw_doc::texture::TextureDef, CmdError> {
    let size = t
        .get("size")
        .and_then(Value::as_array)
        .and_then(|a| Some([a.first()?.as_i64()?, a.get(1)?.as_i64()?]))
        .ok_or_else(|| {
            CmdError::Refused("a texture needs `size`: [width, height] in mm of one tile".into())
        })?;
    let image = if let Some(path) = t.get("file").and_then(Value::as_str) {
        let bytes =
            std::fs::read(path).map_err(|e| CmdError::Refused(format!("could not read {path}: {e}")))?;
        pw_doc::texture::data_url(&bytes).map_err(CmdError::Refused)?
    } else {
        let raw = t.get("image").and_then(Value::as_str).ok_or_else(|| {
            CmdError::Refused("a texture needs `image` (a data URL) or `file` (a path)".into())
        })?;
        if raw.starts_with("data:") {
            raw.to_owned()
        } else {
            let bytes = pw_doc::texture::base64_decode(raw).map_err(CmdError::Refused)?;
            pw_doc::texture::data_url(&bytes).map_err(CmdError::Refused)?
        }
    };
    let def = pw_doc::texture::TextureDef { image, size };
    if let Some(why) = pw_doc::texture::problem(&def) {
        return Err(CmdError::Refused(why));
    }
    Ok(def)
}

pub fn material_update(s: &mut Session, p: &Value) -> R {
    let id = params::str(p, "material")?.to_owned();
    let mut m = s.document().materials.get(&id).cloned().ok_or_else(|| {
        CmdError::Refused(format!(
            "{id} is not a material of this design (built-in ones cannot change)"
        ))
    })?;
    if let Some(n) = params::opt_str(p, "name") {
        m.name = n.trim().to_owned();
    }
    if let Some(c) = params::opt_str(p, "color") {
        m.color = c.trim().to_uppercase();
    }
    match p.get("grain") {
        None => {}
        Some(Value::Null) => m.grain = None,
        Some(g) => {
            m.grain = Some(
                g.as_bool()
                    .ok_or_else(|| CmdError::Refused("`grain` is true, false or null".into()))?,
            );
        }
    }
    match p.get("texture") {
        None => {}
        Some(Value::Null) => m.texture = None,
        Some(t) if t.get("image").is_none() && t.get("file").is_none() => {
            // A new tile size for the picture it already has.
            let Some(old) = m.texture.clone() else {
                return refuse(format!("{id} has no texture yet; give `image` or `file`"));
            };
            let mut with_image = t.clone();
            with_image["image"] = json!(old.image);
            m.texture = Some(texture_param(&with_image)?);
        }
        Some(t) => {
            let def = texture_param(t)?;
            // A picture without a colour of its own is drawn in its average colour on plans.
            if params::opt_str(p, "color").is_none()
                && let Ok(d) = pw_doc::texture::decode(&def.image)
            {
                let [r, g, b] = d.average();
                m.color = format!("#{r:02X}{g:02X}{b:02X}");
            }
            m.texture = Some(def);
        }
    }
    s.doc_mut().materials.insert(id.clone(), m);
    Ok(json!({ "material": id }))
}

pub fn material_delete(s: &mut Session, p: &Value) -> R {
    let id = params::str(p, "material")?.to_owned();
    if !s.document().materials.contains_key(&id) {
        return refuse(format!("{id} is not a material of this design"));
    }
    if let Some(i) = s
        .document()
        .items
        .values()
        .find(|i| i.materials().contains(&id.as_str()))
    {
        return refuse(format!("{} {} is made of {id}; change it first", i.word(), i.id));
    }
    s.doc_mut().materials.remove(&id);
    for l in s.doc_mut().room_labels.values_mut() {
        if l.floor.as_deref() == Some(id.as_str()) {
            l.floor = None;
        }
    }
    Ok(json!({ "deleted": id }))
}

/// Sets (or, with `material: null`, clears) the floor finish of the room containing `at`.
pub fn room_set_floor(s: &mut Session, p: &Value) -> R {
    let at = params::point(p, "at")?;
    let mat = match p.get("material") {
        None | Some(Value::Null) => None,
        Some(_) => material(s.document(), p, "material")?,
    };
    let rooms = topo::detect_rooms(s.document());
    let room = topo::room_at(&rooms, at.to_vec2())
        .ok_or_else(|| CmdError::Refused("that point is not inside a room".into()))?;
    let poly: Vec<Vec2> = room.outline.iter().map(|q| q.to_vec2()).collect();
    let existing = s
        .document()
        .room_labels
        .values()
        .find(|l| point_in_polygon(Vec2::new(l.x as f64, l.y as f64), &poly))
        .map(|l| l.id.clone());
    match (existing, mat.clone()) {
        (Some(id), m) => {
            let empty_after = m.is_none()
                && s.document()
                    .room_labels
                    .get(&id)
                    .is_some_and(|l| l.name.is_empty());
            if empty_after {
                s.doc_mut().room_labels.remove(&id);
            } else if let Some(l) = s.doc_mut().room_labels.get_mut(&id) {
                l.floor = m;
            }
        }
        (None, Some(m)) => {
            let id = next_id(s.document(), "r");
            let pos = room.label_at.round_mm();
            s.doc_mut().room_labels.insert(
                id.clone(),
                pw_doc::RoomLabel {
                    id,
                    x: pos.x,
                    y: pos.y,
                    name: String::new(),
                    floor: Some(m),
                },
            );
        }
        (None, None) => {}
    }
    Ok(json!({ "room": room.key, "floor": mat }))
}

fn worktop_mut<'a>(s: &'a mut Session, id: &str) -> Result<&'a mut pw_doc::Worktop, CmdError> {
    match s.doc_mut().items.get_mut(id).map(|i| &mut i.kind) {
        Some(ItemKind::Worktop(w)) => Ok(w),
        Some(_) => refuse(format!("{id} is not a worktop")),
        None => refuse(format!("there is no item {id}")),
    }
}

fn cutout_kind(p: &Value, default: pw_doc::CutoutKind) -> Result<pw_doc::CutoutKind, CmdError> {
    match params::opt_str(p, "kind") {
        None => Ok(default),
        Some(k) => pw_doc::CutoutKind::ALL
            .into_iter()
            .find(|c| c.id() == k)
            .ok_or_else(|| CmdError::Refused(format!("`kind` is sink, hob or other, not {k}"))),
    }
}

fn cutouts_value(w: &pw_doc::Worktop) -> Value {
    json!(
        w.cutouts
            .iter()
            .enumerate()
            .map(|(i, c)| json!({
                "index": i, "kind": c.kind.id(), "x": c.x, "y": c.y, "width": c.width, "depth": c.depth,
            }))
            .collect::<Vec<_>>()
    )
}

/// `worktop.addCutout`: a sink, hob or other hole. Sizes come from the appliance's own template;
/// without `x`, the hole is centred along the worktop; without `y`, centred front to back.
pub fn worktop_add_cutout(s: &mut Session, p: &Value) -> R {
    let id = params::str(p, "item")?.to_owned();
    let kind = cutout_kind(p, pw_doc::CutoutKind::Sink)?;
    let width = params::mm(p, "width")?;
    let depth = params::mm(p, "depth")?;
    let x = params::opt_mm(p, "x")?;
    let y = params::opt_mm(p, "y")?;
    let w = worktop_mut(s, &id)?;
    let c = pw_doc::Cutout {
        kind,
        x: x.unwrap_or((w.length - width) / 2),
        y: y.unwrap_or((w.depth - depth) / 2),
        width,
        depth,
    };
    w.cutouts.push(c);
    Ok(json!({ "item": id, "index": w.cutouts.len() - 1, "cutouts": cutouts_value(w) }))
}

/// `worktop.updateCutout`: moves or resizes one cut-out.
pub fn worktop_update_cutout(s: &mut Session, p: &Value) -> R {
    let id = params::str(p, "item")?.to_owned();
    let index = params::mm(p, "index")?;
    let (x, y) = (params::opt_mm(p, "x")?, params::opt_mm(p, "y")?);
    let (width, depth) = (params::opt_mm(p, "width")?, params::opt_mm(p, "depth")?);
    let w = worktop_mut(s, &id)?;
    let n = w.cutouts.len();
    let Some(c) = usize::try_from(index).ok().and_then(|i| w.cutouts.get_mut(i)) else {
        return refuse(format!("{id} has {n} cut-outs; there is no number {index}"));
    };
    c.kind = cutout_kind(p, c.kind)?;
    c.x = x.unwrap_or(c.x);
    c.y = y.unwrap_or(c.y);
    c.width = width.unwrap_or(c.width);
    c.depth = depth.unwrap_or(c.depth);
    Ok(json!({ "item": id, "cutouts": cutouts_value(w) }))
}

pub fn worktop_delete_cutout(s: &mut Session, p: &Value) -> R {
    let id = params::str(p, "item")?.to_owned();
    let index = params::mm(p, "index")?;
    let w = worktop_mut(s, &id)?;
    let n = w.cutouts.len();
    let Some(i) = usize::try_from(index).ok().filter(|i| *i < n) else {
        return refuse(format!("{id} has {n} cut-outs; there is no number {index}"));
    };
    w.cutouts.remove(i);
    Ok(json!({ "item": id, "cutouts": cutouts_value(w) }))
}
