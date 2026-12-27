//! CSV files for the workshop and the office (comma-separated, header row, UTF-8, quotes where a
//! field needs them). The cut list's columns follow the usual order of panel-optimiser imports:
//! material, thickness, length, width, quantity, grain, banding.

use std::fmt::Write;

use crate::{Bom, CutList, Quote};

fn field(s: &str) -> String {
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

fn line(out: &mut String, fields: &[String]) {
    let row: Vec<String> = fields.iter().map(|f| field(f)).collect();
    let _ = writeln!(out, "{}", row.join(","));
}

pub fn cut_list_csv(list: &CutList) -> String {
    let mut out = String::new();
    line(
        &mut out,
        &[
            "Material",
            "Material id",
            "Thickness",
            "Part",
            "Cabinets",
            "Length",
            "Width",
            "Qty",
            "Grain",
            "Band L1",
            "Band L2",
            "Band W1",
            "Band W2",
            "Holes",
        ]
        .map(str::to_owned),
    );
    for g in &list.groups {
        for r in &g.rows {
            let yes = |b: bool| if b { "1" } else { "0" }.to_owned();
            line(
                &mut out,
                &[
                    g.material_name.clone(),
                    g.material.clone(),
                    g.thickness.to_string(),
                    r.name.clone(),
                    r.items.join(" "),
                    r.length.to_string(),
                    r.width.to_string(),
                    r.qty.to_string(),
                    if g.grain { "length" } else { "none" }.to_owned(),
                    yes(r.edges[0]),
                    yes(r.edges[1]),
                    yes(r.edges[2]),
                    yes(r.edges[3]),
                    r.holes.to_string(),
                ],
            );
        }
    }
    out
}

pub fn bom_csv(bom: &Bom) -> String {
    let mut out = String::new();
    line(&mut out, &["Item", "Quantity", "Unit", "Key"].map(str::to_owned));
    for l in &bom.lines {
        line(
            &mut out,
            &[
                l.description.clone(),
                l.qty_text(),
                l.unit.to_owned(),
                l.key.clone(),
            ],
        );
    }
    out
}

pub fn quote_csv(q: &Quote) -> String {
    let mut out = String::new();
    let money = |v: Option<i64>| v.map_or_else(|| "no price".to_owned(), |v| v.to_string());
    line(
        &mut out,
        &[
            "Item",
            "Quantity",
            "Unit",
            &format!("Unit price ({})", q.currency),
            &format!("Amount ({})", q.currency),
        ]
        .map(str::to_owned),
    );
    for l in &q.lines {
        line(
            &mut out,
            &[
                l.description.clone(),
                l.qty.clone(),
                l.unit.clone(),
                money(l.unit_price),
                money(l.amount),
            ],
        );
    }
    let blank = String::new;
    line(
        &mut out,
        &[
            "Subtotal".into(),
            blank(),
            blank(),
            blank(),
            q.subtotal.to_string(),
        ],
    );
    line(
        &mut out,
        &[
            format!("Markup {} %", q.markup_percent),
            blank(),
            blank(),
            blank(),
            q.markup.to_string(),
        ],
    );
    if q.discount_percent > 0 {
        line(
            &mut out,
            &[
                format!("Discount {} %", q.discount_percent),
                blank(),
                blank(),
                blank(),
                format!("-{}", q.discount),
            ],
        );
    }
    line(
        &mut out,
        &[
            format!("VAT {} %", q.vat_percent),
            blank(),
            blank(),
            blank(),
            q.vat.to_string(),
        ],
    );
    line(
        &mut out,
        &["Total".into(), blank(), blank(), blank(), q.total.to_string()],
    );
    if q.deposit_percent > 0 {
        line(
            &mut out,
            &[
                format!("Deposit {} %", q.deposit_percent),
                blank(),
                blank(),
                blank(),
                q.deposit.to_string(),
            ],
        );
    }
    out
}
