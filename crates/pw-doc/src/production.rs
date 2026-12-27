//! How the design is made and priced (schema 4): the board sheet size, saw kerf, edge trim and
//! banding allowance the cut list uses, and the designer's price list for quotes.
//!
//! Money is whole units of the list's currency (KES by default), never fractions: a quote adds up
//! the same way on paper. A price that has not been entered is `None`, and the quote says so
//! instead of guessing.

use serde::{Deserialize, Serialize};

use pw_geom::Mm;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Production {
    /// Board sheets as bought: length (along the grain) × width, mm.
    pub sheet: [Mm; 2],
    /// Width of the saw cut between parts.
    pub kerf: Mm,
    /// Trimmed off every edge of a sheet before parts are cut.
    pub trim: Mm,
    /// Extra edge banding per banded edge, for trimming flush.
    pub banding_allowance: Mm,
    /// Sheet sizes for particular boards, where a supplier sells them in another size (schema 5).
    /// The first entry for the material at that thickness wins, then one for the material at any
    /// thickness; otherwise `sheet`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sheets: Vec<SheetSize>,
    /// Leftover pieces at least this big (length × width, mm) are listed as offcuts to keep.
    pub offcut_min: [Mm; 2],
    pub prices: PriceList,
    /// What the quote says besides prices: client, reference, validity, discount, deposit, terms.
    pub quote: QuoteTerms,
}

/// A board sold in a size other than the standard sheet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetSize {
    pub material: String,
    /// `None`: every thickness of the material.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness: Option<Mm>,
    /// Length (along the grain) × width, mm.
    pub size: [Mm; 2],
}

/// The words around the prices on a quote. Discount and deposit are whole percentages; the
/// discount comes off the subtotal plus markup, before VAT.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuoteTerms {
    pub client: String,
    /// The designer's own quote number.
    pub reference: String,
    /// Days the prices hold; 0 leaves the line off.
    pub valid_days: i64,
    pub discount_percent: i64,
    /// Asked for before work starts, as a share of the total.
    pub deposit_percent: i64,
    /// Payment terms and anything else, printed under the totals.
    pub terms: String,
}

impl Default for QuoteTerms {
    fn default() -> Self {
        Self {
            client: String::new(),
            reference: String::new(),
            valid_days: 30,
            discount_percent: 0,
            deposit_percent: 0,
            terms: String::new(),
        }
    }
}

impl Production {
    /// The sheet size a board is bought in.
    pub fn sheet_for(&self, material: &str, thickness: Mm) -> [Mm; 2] {
        self.sheets
            .iter()
            .find(|s| s.material == material && s.thickness == Some(thickness))
            .or_else(|| {
                self.sheets
                    .iter()
                    .find(|s| s.material == material && s.thickness.is_none())
            })
            .map_or(self.sheet, |s| s.size)
    }
}

impl Default for Production {
    fn default() -> Self {
        Self {
            sheet: [2440, 1220],
            kerf: 4,
            trim: 10,
            banding_allowance: 30,
            sheets: Vec::new(),
            offcut_min: [300, 100],
            prices: PriceList::default(),
            quote: QuoteTerms::default(),
        }
    }
}

/// Limits for [`Production`] (checked as document rule 14).
pub mod limits {
    use pw_geom::Mm;
    pub const SHEET: (Mm, Mm) = (300, 6000);
    pub const KERF: (Mm, Mm) = (0, 10);
    pub const TRIM: (Mm, Mm) = (0, 50);
    pub const BANDING_ALLOWANCE: (Mm, Mm) = (0, 200);
    pub const PERCENT: (i64, i64) = (0, 100);
    pub const OFFCUT: (Mm, Mm) = (50, 3000);
    pub const VALID_DAYS: (i64, i64) = (0, 365);
    /// Characters in the client, reference and banding labels.
    pub const SHORT_TEXT: usize = 80;
    pub const TERMS_TEXT: usize = 1000;
    pub const SHEET_SIZES: usize = 50;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PriceList {
    /// ISO 4217 code shown on quotes.
    pub currency: String,
    /// Price of one sheet of a board material at a thickness.
    pub boards: Vec<BoardPrice>,
    /// Edge banding per metre, by the board material it matches.
    pub banding: Vec<MaterialPrice>,
    /// Worktops per metre of length, by material.
    pub worktops: Vec<MaterialPrice>,
    pub hardware: Hardware,
    pub labour: Labour,
    /// Cutting one sink, hob or tap hole in a worktop.
    pub worktop_cutout: Option<i64>,
    /// Joining two worktops (a mitre or butt joint with its bolts).
    pub worktop_joint: Option<i64>,
    /// Added to the subtotal.
    pub markup_percent: i64,
    /// Charged on the subtotal plus markup.
    pub vat_percent: i64,
}

impl Default for PriceList {
    fn default() -> Self {
        Self {
            currency: "KES".into(),
            boards: Vec::new(),
            banding: Vec::new(),
            worktops: Vec::new(),
            hardware: Hardware::default(),
            labour: Labour::default(),
            worktop_cutout: None,
            worktop_joint: None,
            markup_percent: 0,
            vat_percent: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardPrice {
    pub material: String,
    pub thickness: Mm,
    pub per_sheet: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialPrice {
    pub material: String,
    pub per_metre: i64,
    /// What exactly is bought, for the bill of materials: "1 mm PVC, white" for a banding,
    /// "40 mm, square edge" for a worktop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Unit prices of the hardware every cabinet needs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Hardware {
    /// One concealed hinge with its mounting plate.
    pub hinge: Option<i64>,
    /// One pair of drawer runners.
    pub runner_pair: Option<i64>,
    /// One door or drawer handle.
    pub handle: Option<i64>,
    pub shelf_pin: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Labour {
    /// Assembly and fitting, per cabinet (fillers not counted).
    pub per_cabinet: Option<i64>,
    /// Cutting and edging, per board sheet used.
    pub per_sheet: Option<i64>,
}

impl PriceList {
    pub fn board(&self, material: &str, thickness: Mm) -> Option<i64> {
        self.boards
            .iter()
            .find(|b| b.material == material && b.thickness == thickness)
            .map(|b| b.per_sheet)
    }

    pub fn banding_for(&self, material: &str) -> Option<i64> {
        self.banding
            .iter()
            .find(|b| b.material == material)
            .map(|b| b.per_metre)
    }

    pub fn banding_label(&self, material: &str) -> Option<&str> {
        self.banding
            .iter()
            .find(|b| b.material == material)
            .and_then(|b| b.label.as_deref())
    }

    pub fn worktop_label(&self, material: &str) -> Option<&str> {
        self.worktops
            .iter()
            .find(|b| b.material == material)
            .and_then(|b| b.label.as_deref())
    }

    pub fn worktop(&self, material: &str) -> Option<i64> {
        self.worktops
            .iter()
            .find(|b| b.material == material)
            .map(|b| b.per_metre)
    }

    /// Every price in the list, for range checks.
    pub fn amounts(&self) -> Vec<i64> {
        let mut v: Vec<i64> = self.boards.iter().map(|b| b.per_sheet).collect();
        v.extend(self.banding.iter().map(|b| b.per_metre));
        v.extend(self.worktops.iter().map(|b| b.per_metre));
        let h = &self.hardware;
        v.extend(
            [
                h.hinge,
                h.runner_pair,
                h.handle,
                h.shelf_pin,
                self.labour.per_cabinet,
                self.labour.per_sheet,
                self.worktop_cutout,
                self.worktop_joint,
            ]
            .into_iter()
            .flatten(),
        );
        v
    }
}

/// Why the production settings are not usable, if they are not.
pub fn problems(p: &Production) -> Vec<String> {
    let mut out = Vec::new();
    let within = |v: i64, (lo, hi): (i64, i64)| (lo..=hi).contains(&v);
    if !p.sheet.iter().all(|&s| within(s, limits::SHEET)) {
        out.push(format!(
            "sheets are {}–{} mm on each side, not {} × {}",
            limits::SHEET.0,
            limits::SHEET.1,
            p.sheet[0],
            p.sheet[1]
        ));
    }
    if !within(p.kerf, limits::KERF) {
        out.push(format!(
            "the saw kerf is {}–{} mm, not {}",
            limits::KERF.0,
            limits::KERF.1,
            p.kerf
        ));
    }
    if !within(p.trim, limits::TRIM) {
        out.push(format!(
            "the sheet trim is {}–{} mm, not {}",
            limits::TRIM.0,
            limits::TRIM.1,
            p.trim
        ));
    }
    if !within(p.banding_allowance, limits::BANDING_ALLOWANCE) {
        out.push(format!(
            "the banding allowance is {}–{} mm per edge, not {}",
            limits::BANDING_ALLOWANCE.0,
            limits::BANDING_ALLOWANCE.1,
            p.banding_allowance
        ));
    }
    if p.sheets.len() > limits::SHEET_SIZES {
        out.push(format!("at most {} board sizes", limits::SHEET_SIZES));
    }
    let mut seen_size = std::collections::BTreeSet::new();
    for s in &p.sheets {
        if !s.size.iter().all(|&v| within(v, limits::SHEET)) {
            out.push(format!(
                "{} sheets are {}–{} mm on each side, not {} × {}",
                s.material,
                limits::SHEET.0,
                limits::SHEET.1,
                s.size[0],
                s.size[1]
            ));
        }
        if !seen_size.insert((s.material.as_str(), s.thickness)) {
            out.push(format!("{} has two sheet sizes", s.material));
        }
    }
    if !p.offcut_min.iter().all(|&v| within(v, limits::OFFCUT)) {
        out.push(format!(
            "the smallest offcut kept is {}–{} mm on each side",
            limits::OFFCUT.0,
            limits::OFFCUT.1
        ));
    }
    let q = &p.quote;
    for (what, v) in [("discount", q.discount_percent), ("deposit", q.deposit_percent)] {
        if !within(v, limits::PERCENT) {
            out.push(format!("the {what} is 0–100 %, not {v}"));
        }
    }
    if !within(q.valid_days, limits::VALID_DAYS) {
        out.push(format!(
            "a quote holds for 0–{} days, not {}",
            limits::VALID_DAYS.1,
            q.valid_days
        ));
    }
    if q.client.chars().count() > limits::SHORT_TEXT || q.reference.chars().count() > limits::SHORT_TEXT {
        out.push(format!(
            "the client and reference are at most {} characters",
            limits::SHORT_TEXT
        ));
    }
    if q.terms.chars().count() > limits::TERMS_TEXT {
        out.push(format!("the terms are at most {} characters", limits::TERMS_TEXT));
    }
    let pr = &p.prices;
    if pr
        .banding
        .iter()
        .chain(&pr.worktops)
        .filter_map(|b| b.label.as_ref())
        .any(|l| l.chars().count() > limits::SHORT_TEXT)
    {
        out.push(format!(
            "price labels are at most {} characters",
            limits::SHORT_TEXT
        ));
    }
    if pr.amounts().iter().any(|&a| a < 0) {
        out.push("prices cannot be negative".into());
    }
    for (what, v) in [("markup", pr.markup_percent), ("VAT", pr.vat_percent)] {
        if !within(v, limits::PERCENT) {
            out.push(format!("{what} is 0–100 %, not {v}"));
        }
    }
    let code = pr.currency.trim();
    if code.len() != 3 || !code.chars().all(|c| c.is_ascii_uppercase()) {
        out.push(format!(
            "the currency is a three-letter code such as KES, not `{}`",
            pr.currency
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for b in &pr.boards {
        if !seen.insert((b.material.as_str(), b.thickness)) {
            out.push(format!("{} at {} mm has two prices", b.material, b.thickness));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_board_can_have_its_own_sheet_size() {
        let mut p = Production::default();
        p.sheets.push(SheetSize {
            material: "oak-veneer".into(),
            thickness: None,
            size: [2800, 2070],
        });
        p.sheets.push(SheetSize {
            material: "oak-veneer".into(),
            thickness: Some(6),
            size: [2440, 1830],
        });
        assert_eq!(p.sheet_for("oak-veneer", 18), [2800, 2070]);
        assert_eq!(p.sheet_for("oak-veneer", 6), [2440, 1830]);
        assert_eq!(p.sheet_for("white-board", 18), [2440, 1220]);
        assert!(problems(&p).is_empty());
        p.sheets.push(SheetSize {
            material: "oak-veneer".into(),
            thickness: None,
            size: [100, 100],
        });
        p.quote.deposit_percent = 120;
        let all = problems(&p).join(" | ");
        assert!(
            all.contains("two sheet sizes") && all.contains("deposit"),
            "{all}"
        );
    }

    #[test]
    fn defaults_are_a_standard_sheet_and_an_empty_price_list() {
        let p = Production::default();
        assert_eq!(p.sheet, [2440, 1220]);
        assert_eq!(p.sheet_for("white-board", 18), [2440, 1220]);
        assert_eq!(p.quote.valid_days, 30);
        assert!(problems(&p).is_empty());
        assert_eq!(p.prices.currency, "KES");
        assert!(p.prices.amounts().is_empty());
    }

    #[test]
    fn bad_settings_are_named() {
        let mut p = Production {
            kerf: 30,
            ..Default::default()
        };
        p.prices.vat_percent = 160;
        p.prices.boards.push(BoardPrice {
            material: "a".into(),
            thickness: 18,
            per_sheet: -5,
        });
        let all = problems(&p).join(" | ");
        assert!(
            all.contains("kerf") && all.contains("VAT") && all.contains("negative"),
            "{all}"
        );
    }
}
