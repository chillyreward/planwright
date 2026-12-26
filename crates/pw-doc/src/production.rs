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
    pub prices: PriceList,
}

impl Default for Production {
    fn default() -> Self {
        Self {
            sheet: [2440, 1220],
            kerf: 4,
            trim: 10,
            banding_allowance: 30,
            prices: PriceList::default(),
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
    let pr = &p.prices;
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
    fn defaults_are_a_standard_sheet_and_an_empty_price_list() {
        let p = Production::default();
        assert_eq!(p.sheet, [2440, 1220]);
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
