//! Commands for making and pricing the design (stage 6): production settings, the price list,
//! the cut list, sheet layouts, bill of materials and quote, and their CSV and PDF exports.

use serde_json::{Value, json};

use pw_cutlist::{CutList, SheetLayout};
use pw_doc::production::{BoardPrice, MaterialPrice, PriceList, SheetSize};
use pw_drawings::{Column, Ink, Shape, Sheet, Table, TableRow};
use pw_geom::{Vec2, format_mm};

use crate::params::{self, refuse};
use crate::{CmdError, Session};

type R = Result<Value, CmdError>;

/// Everything derived for production, computed together so the numbers agree.
pub struct Production {
    pub list: CutList,
    pub sheets: Vec<SheetLayout>,
    pub unplaced: Vec<pw_cutlist::Unplaced>,
    pub bom: pw_cutlist::Bom,
    pub quote: pw_cutlist::Quote,
}

pub fn production(doc: &pw_doc::DesignDocument) -> Production {
    let list = pw_cutlist::cut_list(doc);
    let (sheets, unplaced) = pw_cutlist::nest(&list, &doc.production);
    let bom = pw_cutlist::bom(doc, &list, &sheets);
    let quote = pw_cutlist::quote(doc, &bom, sheets.len());
    Production {
        list,
        sheets,
        unplaced,
        bom,
        quote,
    }
}

fn int(v: &Value, key: &str) -> Result<Option<i64>, CmdError> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => x
            .as_i64()
            .map(Some)
            .ok_or_else(|| CmdError::Refused(format!("`{key}` must be a whole number"))),
    }
}

/// `production.set`: sheet size, kerf, trim, banding allowance.
pub fn production_set(s: &mut Session, p: &Value) -> R {
    let mut prod = s.document().production.clone();
    if let Some(a) = p.get("sheet").and_then(Value::as_array) {
        let (Some(l), Some(w)) = (
            a.first().and_then(Value::as_i64),
            a.get(1).and_then(Value::as_i64),
        ) else {
            return refuse("`sheet` is [length, width] in mm");
        };
        prod.sheet = [l.max(w), l.min(w)];
    }
    if let Some(v) = int(p, "kerf")? {
        prod.kerf = v;
    }
    if let Some(v) = int(p, "trim")? {
        prod.trim = v;
    }
    if let Some(v) = int(p, "bandingAllowance")? {
        prod.banding_allowance = v;
    }
    if let Some(a) = p.get("offcutMin").and_then(Value::as_array) {
        let (Some(l), Some(w)) = (
            a.first().and_then(Value::as_i64),
            a.get(1).and_then(Value::as_i64),
        ) else {
            return refuse("`offcutMin` is [length, width] in mm");
        };
        prod.offcut_min = [l.max(w), l.min(w)];
    }
    // Board sizes: upserted by material and thickness; `size: null` removes one.
    if let Some(list) = p.get("sheets").and_then(Value::as_array) {
        for b in list {
            let material = params::str(b, "material")?.to_owned();
            if s.document().material_name(&material).is_none() {
                return refuse(format!("there is no material {material}"));
            }
            let thickness = int(b, "thickness")?;
            prod.sheets
                .retain(|x| !(x.material == material && x.thickness == thickness));
            match b.get("size") {
                None | Some(Value::Null) => {}
                Some(Value::Array(a)) => {
                    let (Some(l), Some(w)) = (
                        a.first().and_then(Value::as_i64),
                        a.get(1).and_then(Value::as_i64),
                    ) else {
                        return refuse("a board's `size` is [length, width] in mm");
                    };
                    prod.sheets.push(SheetSize {
                        material,
                        thickness,
                        size: [l.max(w), l.min(w)],
                    });
                }
                Some(_) => return refuse("a board's `size` is [length, width] in mm"),
            }
        }
        prod.sheets
            .sort_by(|a, b| (&a.material, a.thickness).cmp(&(&b.material, b.thickness)));
    }
    let terms = s.document().production.quote.clone();
    let prices = s.document().production.prices.clone();
    prod.quote = terms;
    prod.prices = prices;
    s.doc_mut().production = prod.clone();
    Ok(json!({
        "sheet": prod.sheet, "kerf": prod.kerf, "trim": prod.trim, "bandingAllowance": prod.banding_allowance,
        "offcutMin": prod.offcut_min,
        "sheets": prod.sheets.iter().map(|x| json!({ "material": x.material, "thickness": x.thickness, "size": x.size })).collect::<Vec<_>>(),
    }))
}

/// `quote.setTerms`: the words around the prices.
pub fn quote_set_terms(s: &mut Session, p: &Value) -> R {
    let mut t = s.document().production.quote.clone();
    for (key, slot) in [
        ("client", &mut t.client),
        ("reference", &mut t.reference),
        ("terms", &mut t.terms),
    ] {
        if let Some(v) = params::opt_str(p, key) {
            *slot = v.trim().to_owned();
        }
    }
    if let Some(v) = int(p, "validDays")? {
        t.valid_days = v;
    }
    if let Some(v) = int(p, "discountPercent")? {
        t.discount_percent = v;
    }
    if let Some(v) = int(p, "depositPercent")? {
        t.deposit_percent = v;
    }
    s.doc_mut().production.quote = t.clone();
    serde_json::to_value(&t).map_err(|e| CmdError::Refused(e.to_string()))
}

/// `price.set`: changes some prices. Material prices are upserted; a price of null removes one.
pub fn price_set(s: &mut Session, p: &Value) -> R {
    let mut pr = s.document().production.prices.clone();
    if let Some(c) = params::opt_str(p, "currency") {
        pr.currency = c.trim().to_uppercase();
    }
    if let Some(list) = p.get("boards").and_then(Value::as_array) {
        for b in list {
            let material = params::str(b, "material")?.to_owned();
            let thickness = params::mm(b, "thickness")?;
            pr.boards
                .retain(|x| !(x.material == material && x.thickness == thickness));
            if let Some(v) = int(b, "perSheet")? {
                pr.boards.push(BoardPrice {
                    material,
                    thickness,
                    per_sheet: v,
                });
            }
        }
    }
    for (key, list) in [("banding", &mut pr.banding), ("worktops", &mut pr.worktops)] {
        if let Some(arr) = p.get(key).and_then(Value::as_array) {
            for b in arr {
                let material = params::str(b, "material")?.to_owned();
                // A label alone keeps the price; a price alone keeps the label.
                let old = list.iter().find(|x| x.material == material).cloned();
                let label = match b.get("label") {
                    None => old.as_ref().and_then(|o| o.label.clone()),
                    Some(Value::Null) => None,
                    Some(Value::String(t)) if t.trim().is_empty() => None,
                    Some(Value::String(t)) => Some(t.trim().to_owned()),
                    Some(_) => return refuse("`label` is text"),
                };
                let price = if b.get("perMetre").is_some() {
                    int(b, "perMetre")?
                } else {
                    old.as_ref().map(|o| o.per_metre)
                };
                list.retain(|x| x.material != material);
                if let Some(v) = price {
                    list.push(MaterialPrice {
                        material,
                        per_metre: v,
                        label,
                    });
                }
            }
        }
    }
    let set = |slot: &mut Option<i64>, v: &Value, key: &str| -> Result<(), CmdError> {
        if v.get(key).is_some() {
            *slot = int(v, key)?;
        }
        Ok(())
    };
    if let Some(h) = p.get("hardware") {
        set(&mut pr.hardware.hinge, h, "hinge")?;
        set(&mut pr.hardware.runner_pair, h, "runnerPair")?;
        set(&mut pr.hardware.handle, h, "handle")?;
        set(&mut pr.hardware.shelf_pin, h, "shelfPin")?;
    }
    if let Some(l) = p.get("labour") {
        set(&mut pr.labour.per_cabinet, l, "perCabinet")?;
        set(&mut pr.labour.per_sheet, l, "perSheet")?;
    }
    set(&mut pr.worktop_cutout, p, "worktopCutout")?;
    set(&mut pr.worktop_joint, p, "worktopJoint")?;
    if let Some(v) = int(p, "markupPercent")? {
        pr.markup_percent = v;
    }
    if let Some(v) = int(p, "vatPercent")? {
        pr.vat_percent = v;
    }
    pr.boards
        .sort_by(|a, b| (&a.material, a.thickness).cmp(&(&b.material, b.thickness)));
    pr.banding.sort_by(|a, b| a.material.cmp(&b.material));
    pr.worktops.sort_by(|a, b| a.material.cmp(&b.material));
    s.doc_mut().production.prices = pr;
    price_list(s, &json!({}))
}

pub fn price_list(s: &mut Session, _: &Value) -> R {
    serde_json::to_value(&s.document().production.prices).map_err(|e| CmdError::Refused(e.to_string()))
}

/// `price.import`: replaces the whole price list, from a file or inline JSON (a list exported from
/// another design, so a workshop keeps one list).
pub fn price_import(s: &mut Session, p: &Value) -> R {
    let v = if let Some(path) = params::opt_str(p, "file") {
        let text = std::fs::read_to_string(path)
            .map_err(|e| CmdError::Refused(format!("could not read {path}: {e}")))?;
        serde_json::from_str::<Value>(&text)
            .map_err(|e| CmdError::Refused(format!("{path} is not a price list: {e}")))?
    } else {
        p.get("list")
            .cloned()
            .ok_or_else(|| CmdError::Refused("give `file` (a path) or `list` (the price list)".into()))?
    };
    let list: PriceList =
        serde_json::from_value(v).map_err(|e| CmdError::Refused(format!("not a price list: {e}")))?;
    s.doc_mut().production.prices = list;
    price_list(s, &json!({}))
}

pub fn price_export(s: &mut Session, p: &Value) -> R {
    let text = serde_json::to_string_pretty(&s.document().production.prices)
        .map_err(|e| CmdError::Refused(e.to_string()))?;
    crate::cmds::write_or_return(params::opt_str(p, "path"), "json", text)
}

/// `cutlist.get`: the cut list, sheet use and anything too big to cut, as data.
pub fn cutlist_get(s: &mut Session, _: &Value) -> R {
    let pd = production(s.document());
    let groups: Vec<Value> = pd
        .list
        .groups
        .iter()
        .enumerate()
        .map(|(gi, g)| {
            json!({
                "material": g.material, "name": g.material_name, "thickness": g.thickness, "grain": g.grain,
                "parts": g.parts(), "areaM2": g.area() as f64 / 1e6, "bandingMm": g.banded_mm(),
                "sheets": pd.sheets.iter().filter(|x| x.group == gi).count(),
                "rows": g.rows.iter().enumerate().map(|(ri, r)| json!({
                    "mark": format!("P{}", ri + 1), "name": r.name, "items": r.items, "length": r.length, "width": r.width,
                    "qty": r.qty, "edges": r.edges, "holes": r.holes,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let layouts: Vec<Value> = pd
        .sheets
        .iter()
        .map(|x| {
            json!({
                "group": x.group, "material": x.material, "thickness": x.thickness, "size": x.size,
                "used": (x.used() * 1000.0).round() / 1000.0,
                "parts": x.placements.iter().map(|p| json!({ "mark": format!("P{}", p.row + 1), "x": p.x, "y": p.y, "w": p.w, "h": p.h, "rotated": p.rotated })).collect::<Vec<_>>(),
                "offcuts": x.offcuts.iter().map(|o| json!({ "x": o.x, "y": o.y, "w": o.w, "h": o.h })).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(json!({
        "groups": groups,
        "parts": pd.list.parts(),
        "sheets": pd.sheets.len(),
        "layouts": layouts,
        "unplaced": pd.unplaced.iter().map(|u| json!({ "group": u.group, "row": u.row, "qty": u.qty, "why": u.why })).collect::<Vec<_>>(),
    }))
}

pub fn quote_get(s: &mut Session, _: &Value) -> R {
    let pd = production(s.document());
    let q = &pd.quote;
    Ok(json!({
        "currency": q.currency,
        "lines": q.lines.iter().map(|l| json!({ "item": l.description, "qty": l.qty, "unit": l.unit, "unitPrice": l.unit_price, "amount": l.amount })).collect::<Vec<_>>(),
        "subtotal": q.subtotal, "markupPercent": q.markup_percent, "markup": q.markup,
        "discountPercent": q.discount_percent, "discount": q.discount,
        "vatPercent": q.vat_percent, "vat": q.vat, "total": q.total,
        "depositPercent": q.deposit_percent, "deposit": q.deposit, "missingPrices": q.missing,
        "terms": q.terms,
    }))
}

pub fn export_cutlist_csv(s: &mut Session, p: &Value) -> R {
    let list = pw_cutlist::cut_list(s.document());
    crate::cmds::write_or_return(params::opt_str(p, "path"), "csv", pw_cutlist::cut_list_csv(&list))
}

pub fn export_bom_csv(s: &mut Session, p: &Value) -> R {
    let pd = production(s.document());
    crate::cmds::write_or_return(params::opt_str(p, "path"), "csv", pw_cutlist::bom_csv(&pd.bom))
}

pub fn export_quote_csv(s: &mut Session, p: &Value) -> R {
    let pd = production(s.document());
    crate::cmds::write_or_return(
        params::opt_str(p, "path"),
        "csv",
        pw_cutlist::quote_csv(&pd.quote),
    )
}

/// Thousands with thin spaces, as everywhere else in the product.
fn money(v: i64) -> String {
    format_mm(v).trim_end_matches(" mm").to_owned()
}

/// One sheet layout as a drawing: the sheet, its trimmed edge and every part with its mark.
pub fn layout_shapes(list: &CutList, s: &SheetLayout) -> Vec<Shape> {
    let mut out = Vec::new();
    let rect = |x0: f64, y0: f64, x1: f64, y1: f64| {
        vec![
            Vec2::new(x0, y0),
            Vec2::new(x1, y0),
            Vec2::new(x1, y1),
            Vec2::new(x0, y1),
        ]
    };
    let [l, w] = s.size.map(|v| v as f64);
    out.push(Shape::Polygon {
        pts: rect(0.0, 0.0, l, w),
        ink: Ink::Floor,
    });
    out.push(Shape::Polyline {
        pts: rect(0.0, 0.0, l, w),
        closed: true,
        dashed: false,
        ink: Ink::Item,
    });
    if let Some(g) = list.groups.get(s.group) {
        for p in &s.placements {
            let (x0, y0, x1, y1) = (p.x as f64, p.y as f64, (p.x + p.w) as f64, (p.y + p.h) as f64);
            out.push(Shape::Polygon {
                pts: rect(x0, y0, x1, y1),
                ink: Ink::Fill,
            });
            out.push(Shape::Polyline {
                pts: rect(x0, y0, x1, y1),
                closed: true,
                dashed: false,
                ink: Ink::Front,
            });
            let size = (p.w.min(p.h) as f64 * 0.22).clamp(28.0, 70.0);
            let label = match g.rows.get(p.row) {
                Some(r) => format!("P{} {}×{}", p.row + 1, r.length, r.width),
                None => format!("P{}", p.row + 1),
            };
            let tall = p.h > p.w;
            out.push(Shape::Text {
                at: Vec2::new((x0 + x1) / 2.0, (y0 + y1) / 2.0),
                text: label,
                size,
                angle: if tall { -std::f64::consts::FRAC_PI_2 } else { 0.0 },
                ink: Ink::Label,
                mono: true,
            });
        }
    }
    // Offcuts worth keeping: dashed, with their size.
    for o in &s.offcuts {
        let (x0, y0, x1, y1) = (o.x as f64, o.y as f64, (o.x + o.w) as f64, (o.y + o.h) as f64);
        out.push(Shape::Polyline {
            pts: rect(x0, y0, x1, y1),
            closed: true,
            dashed: true,
            ink: Ink::Dimension,
        });
        let tall = o.h > o.w;
        out.push(Shape::Text {
            at: Vec2::new((x0 + x1) / 2.0, (y0 + y1) / 2.0),
            text: format!("offcut {}×{}", o.w, o.h),
            size: (o.w.min(o.h) as f64 * 0.18).clamp(24.0, 55.0),
            angle: if tall { -std::f64::consts::FRAC_PI_2 } else { 0.0 },
            ink: Ink::Dimension,
            mono: true,
        });
    }
    // The grain runs along the sheet's length: an arrow under the sheet says so.
    out.push(Shape::Line {
        a: Vec2::new(0.0, w + 120.0),
        b: Vec2::new(600.0, w + 120.0),
        ink: Ink::Dimension,
    });
    out.push(Shape::Line {
        a: Vec2::new(560.0, w + 100.0),
        b: Vec2::new(600.0, w + 120.0),
        ink: Ink::Dimension,
    });
    out.push(Shape::Line {
        a: Vec2::new(560.0, w + 140.0),
        b: Vec2::new(600.0, w + 120.0),
        ink: Ink::Dimension,
    });
    out.push(Shape::Text {
        at: Vec2::new(900.0, w + 120.0),
        text: "sheet length".into(),
        size: 60.0,
        angle: 0.0,
        ink: Ink::Label,
        mono: false,
    });
    out
}

/// The production pack: cut list, sheet layouts, bill of materials and quote.
pub fn production_sheets(doc: &pw_doc::DesignDocument) -> Vec<Sheet> {
    let pd = production(doc);
    let mut out = Vec::new();
    let edges = |e: [bool; 4]| {
        let names = ["L1", "L2", "W1", "W2"];
        let v: Vec<&str> = names.iter().zip(e).filter(|(_, b)| *b).map(|(n, _)| *n).collect();
        if v.is_empty() {
            "—".to_owned()
        } else {
            v.join(" ")
        }
    };
    let mut rows = Vec::new();
    for g in &pd.list.groups {
        rows.push(TableRow::strong(vec![
            String::new(),
            format!(
                "{} {} mm{}",
                g.material_name,
                g.thickness,
                if g.grain { ", grain along the length" } else { "" }
            ),
            String::new(),
            String::new(),
            String::new(),
            g.parts().to_string(),
            String::new(),
            String::new(),
        ]));
        for (ri, r) in g.rows.iter().enumerate() {
            rows.push(TableRow::plain(vec![
                format!("P{}", ri + 1),
                r.name.clone(),
                r.items.join(" "),
                r.length.to_string(),
                r.width.to_string(),
                r.qty.to_string(),
                edges(r.edges),
                r.holes.to_string(),
            ]));
        }
    }
    let prod = &doc.production;
    out.push(Sheet {
        title: "Cut list".into(),
        subtitle: format!("{} parts on {} sheets", pd.list.parts(), pd.sheets.len()),
        shapes: Vec::new(),
        notes: vec![
            "Sizes in millimetres: length along the grain × width.".into(),
            "Banding: L1 L2 the long edges, W1 W2 the short ones.".into(),
            format!(
                "Banding allowance {} mm per edge (in the bill of materials).",
                prod.banding_allowance
            ),
            "Holes: per part (hinge cups, hinge plates, shelf pins).".into(),
            "P numbers match the sheet layouts.".into(),
        ],
        table: Some(Table {
            columns: vec![
                Column::text("#", 0.6),
                Column::text("Part", 3.2),
                Column::text("Cabinets", 2.2),
                Column::number("Length", 1.0),
                Column::number("Width", 1.0),
                Column::number("Qty", 0.7),
                Column::text("Banding", 1.4),
                Column::number("Holes", 0.8),
            ],
            rows,
        }),
    });
    let counts: Vec<usize> = (0..pd.list.groups.len())
        .map(|gi| pd.sheets.iter().filter(|s| s.group == gi).count())
        .collect();
    let mut nth = vec![0usize; pd.list.groups.len()];
    for s in &pd.sheets {
        let Some(g) = pd.list.groups.get(s.group) else {
            continue;
        };
        nth[s.group] += 1;
        out.push(Sheet {
            title: format!(
                "Sheet {} of {}: {} {} mm",
                nth[s.group], counts[s.group], g.material_name, g.thickness
            ),
            subtitle: format!(
                "{} parts · {:.0} % of the sheet used",
                s.placements.len(),
                s.used() * 100.0
            ),
            shapes: layout_shapes(&pd.list, s),
            notes: vec![
                format!(
                    "Sheet {} × {} mm, trimmed {} mm each edge.",
                    s.size[0], s.size[1], prod.trim
                ),
                if s.offcuts.is_empty() {
                    "No offcut big enough to keep.".to_owned()
                } else {
                    format!(
                        "Keep {} offcut{} (dashed).",
                        s.offcuts.len(),
                        if s.offcuts.len() == 1 { "" } else { "s" }
                    )
                },
                format!("Saw kerf {} mm between parts.", prod.kerf),
                "Every cut runs edge to edge (panel saw).".into(),
                if g.grain {
                    "Grain along the sheet's length; no part is turned.".into()
                } else {
                    "No grain: parts may be turned.".into()
                },
                "P numbers: the cut list.".into(),
            ],
            table: None,
        });
    }
    let mut rows: Vec<TableRow> = pd
        .bom
        .lines
        .iter()
        .map(|l| TableRow::plain(vec![l.description.clone(), l.qty_text(), l.unit.to_owned()]))
        .collect();
    for u in &pd.unplaced {
        rows.push(TableRow::strong(vec![
            format!("Not on a sheet: {} × P{}, {}", u.qty, u.row + 1, u.why),
            String::new(),
            String::new(),
        ]));
    }
    out.push(Sheet {
        title: "Bill of materials".into(),
        subtitle: format!("{} cabinets", pd.bom.hardware.cabinets),
        shapes: Vec::new(),
        notes: vec![
            "Sheets: as laid out on the sheet layouts.".into(),
            "Metres rounded up to the centimetre.".into(),
            "Banding includes the allowance on every edge.".into(),
        ],
        table: Some(Table {
            columns: vec![
                Column::text("Item", 6.0),
                Column::number("Quantity", 1.2),
                Column::text("Unit", 1.0),
            ],
            rows,
        }),
    });
    let q = &pd.quote;
    let price = |v: Option<i64>| v.map_or_else(|| "no price".to_owned(), money);
    let mut rows: Vec<TableRow> = q
        .lines
        .iter()
        .map(|l| {
            TableRow::plain(vec![
                l.description.clone(),
                l.qty.clone(),
                l.unit.clone(),
                price(l.unit_price),
                price(l.amount),
            ])
        })
        .collect();
    let blank = String::new;
    rows.push(TableRow::strong(vec![
        "Subtotal".into(),
        blank(),
        blank(),
        blank(),
        money(q.subtotal),
    ]));
    rows.push(TableRow::plain(vec![
        format!("Markup {} %", q.markup_percent),
        blank(),
        blank(),
        blank(),
        money(q.markup),
    ]));
    if q.discount_percent > 0 {
        rows.push(TableRow::plain(vec![
            format!("Discount {} %", q.discount_percent),
            blank(),
            blank(),
            blank(),
            format!("−{}", money(q.discount)),
        ]));
    }
    rows.push(TableRow::plain(vec![
        format!("VAT {} %", q.vat_percent),
        blank(),
        blank(),
        blank(),
        money(q.vat),
    ]));
    rows.push(TableRow::strong(vec![
        format!("Total ({})", q.currency),
        blank(),
        blank(),
        blank(),
        money(q.total),
    ]));
    if q.deposit_percent > 0 {
        rows.push(TableRow::plain(vec![
            format!("Deposit {} % before work starts", q.deposit_percent),
            blank(),
            blank(),
            blank(),
            money(q.deposit),
        ]));
    }
    let t = &q.terms;
    let mut notes = Vec::new();
    if !t.client.is_empty() {
        notes.push(format!("For: {}", t.client));
    }
    if !t.reference.is_empty() {
        notes.push(format!("Quote {}", t.reference));
    }
    if t.valid_days > 0 {
        notes.push(format!("Prices hold for {} days.", t.valid_days));
    }
    notes.extend([
        format!("Prices in {}, whole units.", q.currency),
        "Amount = quantity × unit price, rounded half up.".into(),
        if q.discount_percent > 0 {
            "Markup on the subtotal; discount on subtotal + markup; VAT on the rest.".into()
        } else {
            "Markup on the subtotal; VAT on subtotal + markup.".into()
        },
    ]);
    if !t.terms.is_empty() {
        notes.push(t.terms.clone());
    }
    if !q.missing.is_empty() {
        notes.push(format!(
            "Not priced, left out of the total: {}.",
            q.missing.join("; ")
        ));
    }
    out.push(Sheet {
        title: "Quote".into(),
        subtitle: format!("Total {} {}", q.currency, money(q.total)),
        shapes: Vec::new(),
        notes,
        table: Some(Table {
            columns: vec![
                Column::text("Item", 5.0),
                Column::number("Qty", 1.0),
                Column::text("Unit", 1.0),
                Column::number("Unit price", 1.3),
                Column::number("Amount", 1.4),
            ],
            rows,
        }),
    });
    out
}

pub fn export_production_pdf(s: &mut Session, p: &Value) -> R {
    let sheets = production_sheets(s.document());
    let project = params::opt_str(p, "title").unwrap_or("Untitled design");
    let date = params::opt_str(p, "date").map_or_else(crate::cmds::today, str::to_owned);
    let pdf = pw_drawings::pdf::to_pdf(&sheets, project, &date);
    let mut out = crate::cmds::write_or_return(params::opt_str(p, "path"), "pdf", pdf)?;
    out["sheets"] = json!(sheets.iter().map(|x| x.title.clone()).collect::<Vec<_>>());
    Ok(out)
}
