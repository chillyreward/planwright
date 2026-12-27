//! The bill of materials and the quote.
//!
//! Quantities are whole numbers: sheets and pieces as counted, metres in whole centimetres
//! (rounded up, so there is always enough). Each line's amount is its quantity times its unit
//! price, rounded half up to a whole currency unit; markup is a percentage of the subtotal, a
//! discount a percentage of subtotal plus markup, VAT a percentage of what is left, and a deposit a
//! percentage of the total, each rounded the same way. That is all, so a quote can
//! be checked on paper.

use std::collections::BTreeMap;

use pw_doc::{DesignDocument, ItemKind};
use pw_geom::Mm;

use crate::{CutList, HardwareCount, SheetLayout};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BomKind {
    Board,
    Banding,
    Worktop,
    /// Cut-outs and joints in worktops (work, priced per piece).
    WorktopWork,
    Hardware,
}

/// A quantity in whole units (`hundredths == false`) or in hundredths (metres to the centimetre).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BomLine {
    pub kind: BomKind,
    /// What the price list is looked up by: a material id, `material@thickness`, or a hardware name.
    pub key: String,
    pub description: String,
    pub qty: i64,
    pub hundredths: bool,
    /// "sheets", "m", "pcs", "pairs".
    pub unit: &'static str,
}

impl BomLine {
    pub fn qty_text(&self) -> String {
        if self.hundredths {
            format!("{}.{:02}", self.qty / 100, self.qty % 100)
        } else {
            self.qty.to_string()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bom {
    pub lines: Vec<BomLine>,
    pub hardware: HardwareCount,
}

/// Places where two worktops meet (end to end or at a corner), each needing a joint. Worktops
/// whose outlines touch or overlap within 3 mm count once per pair.
pub fn worktop_joints(doc: &DesignDocument) -> usize {
    let tops: Vec<[pw_geom::Vec2; 4]> = doc
        .items
        .values()
        .filter(|it| matches!(it.kind, ItemKind::Worktop(_)))
        .filter_map(|it| pw_topology::placement::item_frame(doc, it))
        .map(|f| f.footprint())
        .collect();
    let mut n = 0;
    for (i, a) in tops.iter().enumerate() {
        for b in tops.iter().skip(i + 1) {
            if pw_topology::placement::convex_overlap(a, b, -3.0) {
                n += 1;
            }
        }
    }
    n
}

/// mm to centimetres, rounded up.
fn cm_up(mm: Mm) -> i64 {
    (mm + 9).div_euclid(10)
}

pub fn bom(doc: &DesignDocument, list: &CutList, sheets: &[SheetLayout]) -> Bom {
    let mut lines = Vec::new();
    // Boards: sheets used per material and thickness.
    for (gi, g) in list.groups.iter().enumerate() {
        let n = sheets.iter().filter(|s| s.group == gi).count() as i64;
        lines.push(BomLine {
            kind: BomKind::Board,
            key: format!("{}@{}", g.material, g.thickness),
            description: {
                let [l, w] = doc.production.sheet_for(&g.material, g.thickness);
                format!("{} {} mm, {l} × {w} mm sheets", g.material_name, g.thickness)
            },
            qty: n,
            hundredths: false,
            unit: "sheets",
        });
    }
    // Edge banding per material, every edge with its allowance.
    let mut banding: BTreeMap<&str, (Mm, String)> = BTreeMap::new();
    for g in &list.groups {
        let mm = g.banded_mm() + g.banded_edges() as Mm * doc.production.banding_allowance;
        if mm > 0 {
            let e = banding
                .entry(g.material.as_str())
                .or_insert((0, g.material_name.clone()));
            e.0 += mm;
        }
    }
    let prices = &doc.production.prices;
    for (m, (mm, name)) in banding {
        lines.push(BomLine {
            kind: BomKind::Banding,
            key: m.to_owned(),
            description: match prices.banding_label(m) {
                Some(label) => format!("Edge banding, {label}, for {name}"),
                None => format!("Edge banding to match {name}"),
            },
            qty: cm_up(mm),
            hundredths: true,
            unit: "m",
        });
    }
    // Worktops by material, by length.
    let mut tops: BTreeMap<String, Mm> = BTreeMap::new();
    let mut cutouts = 0usize;
    for it in doc.items.values() {
        if let ItemKind::Worktop(w) = &it.kind {
            *tops.entry(w.material.clone()).or_default() += w.length;
            cutouts += w.cutouts.len();
        }
    }
    for (m, mm) in tops {
        let name = doc.material_name(&m).unwrap_or_else(|| m.clone());
        lines.push(BomLine {
            kind: BomKind::Worktop,
            description: match prices.worktop_label(&m) {
                Some(label) => format!("Worktop, {name}, {label}"),
                None => format!("Worktop, {name}"),
            },
            key: m,
            qty: cm_up(mm),
            hundredths: true,
            unit: "m",
        });
    }
    for (key, description, n) in [
        ("cutout", "Worktop cut-outs (sink, hob)", cutouts),
        ("joint", "Worktop joints", worktop_joints(doc)),
    ] {
        if n > 0 {
            lines.push(BomLine {
                kind: BomKind::WorktopWork,
                key: key.into(),
                description: description.into(),
                qty: n as i64,
                hundredths: false,
                unit: "pcs",
            });
        }
    }
    let h = crate::hardware(doc);
    for (key, description, n, unit) in [
        ("hinge", "Concealed hinges with mounting plates", h.hinges, "pcs"),
        (
            "runnerPair",
            "Ball-bearing drawer runners",
            h.runner_pairs,
            "pairs",
        ),
        ("handle", "Handles", h.handles, "pcs"),
        ("shelfPin", "Shelf pins, 5 mm", h.shelf_pins, "pcs"),
    ] {
        if n > 0 {
            lines.push(BomLine {
                kind: BomKind::Hardware,
                key: key.into(),
                description: description.into(),
                qty: n as i64,
                hundredths: false,
                unit,
            });
        }
    }
    Bom { lines, hardware: h }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuoteLine {
    pub description: String,
    pub qty: String,
    pub unit: String,
    pub unit_price: Option<i64>,
    pub amount: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quote {
    pub currency: String,
    pub lines: Vec<QuoteLine>,
    /// Sum of the priced lines.
    pub subtotal: i64,
    pub markup_percent: i64,
    pub markup: i64,
    pub discount_percent: i64,
    /// Taken off subtotal plus markup, before VAT.
    pub discount: i64,
    pub vat_percent: i64,
    pub vat: i64,
    pub total: i64,
    pub deposit_percent: i64,
    /// Asked for before work starts (a share of the total).
    pub deposit: i64,
    /// Lines with no price in the list: the total leaves them out.
    pub missing: Vec<String>,
    pub terms: pw_doc::production::QuoteTerms,
}

/// `a × b / divisor`, rounded half up (all values are non-negative).
fn mul_round(a: i64, b: i64, divisor: i64) -> i64 {
    let p = i128::from(a) * i128::from(b);
    let d = i128::from(divisor.max(1));
    ((p * 2 + d) / (2 * d)) as i64
}

pub fn quote(doc: &DesignDocument, bom: &Bom, sheets: usize) -> Quote {
    let pr = &doc.production.prices;
    let mut lines = Vec::new();
    let mut missing = Vec::new();
    let mut push = |description: String, qty: i64, hundredths: bool, unit: &str, price: Option<i64>| {
        let amount = price.map(|p| mul_round(qty, p, if hundredths { 100 } else { 1 }));
        if price.is_none() {
            missing.push(description.clone());
        }
        let qty = if hundredths {
            format!("{}.{:02}", qty / 100, qty % 100)
        } else {
            qty.to_string()
        };
        lines.push(QuoteLine {
            description,
            qty,
            unit: unit.into(),
            unit_price: price,
            amount,
        });
    };
    for l in &bom.lines {
        let price = match l.kind {
            BomKind::Board => l
                .key
                .rsplit_once('@')
                .and_then(|(m, t)| pr.board(m, t.parse().ok()?)),
            BomKind::Banding => pr.banding_for(&l.key),
            BomKind::Worktop => pr.worktop(&l.key),
            BomKind::WorktopWork => match l.key.as_str() {
                "cutout" => pr.worktop_cutout,
                _ => pr.worktop_joint,
            },
            BomKind::Hardware => match l.key.as_str() {
                "hinge" => pr.hardware.hinge,
                "runnerPair" => pr.hardware.runner_pair,
                "handle" => pr.hardware.handle,
                _ => pr.hardware.shelf_pin,
            },
        };
        push(l.description.clone(), l.qty, l.hundredths, l.unit, price);
    }
    if bom.hardware.cabinets > 0 {
        push(
            "Assembly and fitting".into(),
            bom.hardware.cabinets as i64,
            false,
            "cabinets",
            pr.labour.per_cabinet,
        );
    }
    if sheets > 0 {
        push(
            "Cutting and edging".into(),
            sheets as i64,
            false,
            "sheets",
            pr.labour.per_sheet,
        );
    }
    let subtotal: i64 = lines.iter().filter_map(|l| l.amount).sum();
    let terms = doc.production.quote.clone();
    let markup = mul_round(subtotal, pr.markup_percent, 100);
    let discount = mul_round(subtotal + markup, terms.discount_percent, 100);
    let taxable = subtotal + markup - discount;
    let vat = mul_round(taxable, pr.vat_percent, 100);
    let total = taxable + vat;
    Quote {
        currency: pr.currency.clone(),
        lines,
        subtotal,
        markup_percent: pr.markup_percent,
        markup,
        discount_percent: terms.discount_percent,
        discount,
        vat_percent: pr.vat_percent,
        vat,
        total,
        deposit_percent: terms.deposit_percent,
        deposit: mul_round(total, terms.deposit_percent, 100),
        missing,
        terms,
    }
}

#[cfg(test)]
mod tests {
    use super::mul_round;

    #[test]
    fn rounding_is_half_up() {
        assert_eq!(mul_round(1250, 1, 100), 13); // 12.50 → 13
        assert_eq!(mul_round(1249, 1, 100), 12);
        assert_eq!(mul_round(735, 450, 100), 3308); // 7.35 m × 450 = 3307.5 → 3308
        assert_eq!(mul_round(0, 99, 100), 0);
    }
}
