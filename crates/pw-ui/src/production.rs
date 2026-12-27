//! The "Cut list & quote" view: what to cut, the sheet layouts, the quote, and the price list
//! behind it. Everything shown is derived from the design (`pw_engine::production`); prices and
//! settings change only through commands, so they undo like any other edit.

use egui::{Color32, Id, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, vec2};
use pw_engine::Session;
use pw_engine::production::{Production, production};
use serde_json::json;

use crate::editor::{Editor, ExportRequest};
use crate::theme::{self, TOKENS};
use crate::widgets::{mm_field, money_field, text_field};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    CutList,
    Sheets,
    Quote,
    Prices,
}

#[derive(Default)]
pub struct ProductionView {
    tab: Tab,
    /// The design revision the numbers were worked out for.
    cache: Option<(u64, Production)>,
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text).family(theme::strong()).size(15.0));
    ui.add_space(4.0);
}

fn num(ui: &mut Ui, text: String) {
    ui.label(RichText::new(text).family(theme::numbers()));
}

fn money(v: i64) -> String {
    pw_geom::format_mm(v).trim_end_matches(" mm").to_owned()
}

impl ProductionView {
    /// Shows a tab by name (`cutlist`, `sheets`, `quote`, `prices`), for the control channel.
    pub fn select(&mut self, tab: &str) -> Result<&'static str, String> {
        let (t, name) = match tab {
            "cutlist" => (Tab::CutList, "cutlist"),
            "sheets" => (Tab::Sheets, "sheets"),
            "quote" => (Tab::Quote, "quote"),
            "prices" => (Tab::Prices, "prices"),
            _ => return Err("`tab` is cutlist, sheets, quote or prices".into()),
        };
        self.tab = t;
        Ok(name)
    }

    pub fn show(&mut self, ui: &mut Ui, session: &mut Session, ed: &mut Editor) {
        let rev = session.revision();
        if self.cache.as_ref().is_none_or(|(r, _)| *r != rev) {
            self.cache = Some((rev, production(session.document())));
        }
        ui.horizontal(|ui| {
            for (t, label) in [
                (Tab::CutList, "Cut list"),
                (Tab::Sheets, "Sheets"),
                (Tab::Quote, "Quote"),
                (Tab::Prices, "Prices and settings"),
            ] {
                if ui.selectable_label(self.tab == t, label).clicked() {
                    self.tab = t;
                }
            }
            ui.separator();
            let export = |ed: &mut Editor,
                          command: &'static str,
                          name: &str,
                          ext: &'static str,
                          mime: &'static str,
                          key: &'static str| {
                ed.export_request = Some(ExportRequest {
                    command,
                    params: json!({}),
                    name: name.into(),
                    ext,
                    mime,
                    key,
                });
            };
            if ui
                .button("Production pack (PDF)")
                .on_hover_text("Cut list, sheet layouts, bill of materials and quote")
                .clicked()
            {
                export(
                    ed,
                    "export.production",
                    "production",
                    "pdf",
                    "application/pdf",
                    "pdf",
                );
            }
            ui.menu_button("CSV", |ui| {
                if ui.button("Cut list").clicked() {
                    export(ed, "export.cutlist", "cut list", "csv", "text/csv", "csv");
                }
                if ui.button("Bill of materials").clicked() {
                    export(ed, "export.bom", "bill of materials", "csv", "text/csv", "csv");
                }
                if ui.button("Quote").clicked() {
                    export(ed, "export.quote", "quote", "csv", "text/csv", "csv");
                }
            });
        });
        ui.separator();
        let Some((_, pd)) = &self.cache else { return };
        if pd.list.groups.is_empty() && self.tab != Tab::Prices {
            ui.add_space(24.0);
            ui.label(RichText::new("No cabinets yet. Place cabinets with the Cabinet tool (K); their panels are listed here, laid out on sheets and priced.").color(TOKENS.ink_muted));
            return;
        }
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match self.tab {
                Tab::CutList => cut_list(ui, pd),
                Tab::Sheets => sheets(ui, pd),
                Tab::Quote => quote(ui, pd),
                Tab::Prices => prices(ui, session, ed, Some(&pd.list)),
            });
    }
}

fn cut_list(ui: &mut Ui, pd: &Production) {
    for u in &pd.unplaced {
        ui.label(
            RichText::new(format!("Not on any sheet: {} part(s), {}", u.qty, u.why)).color(TOKENS.danger),
        );
    }
    for (gi, g) in pd.list.groups.iter().enumerate() {
        let n = pd.sheets.iter().filter(|s| s.group == gi).count();
        heading(
            ui,
            &format!(
                "{} {} mm · {} parts · {} sheet{}",
                g.material_name,
                g.thickness,
                g.parts(),
                n,
                if n == 1 { "" } else { "s" }
            ),
        );
        if g.grain {
            ui.label(
                RichText::new("Grain along the length: parts are not turned on the sheet.")
                    .color(TOKENS.ink_muted),
            );
        }
        egui::Grid::new(("cut", gi))
            .striped(true)
            .spacing([14.0, 4.0])
            .show(ui, |ui| {
                for h in [
                    "#", "Part", "Cabinets", "Length", "Width", "Qty", "Banding", "Holes",
                ] {
                    ui.label(RichText::new(h).color(TOKENS.ink_muted));
                }
                ui.end_row();
                for (ri, r) in g.rows.iter().enumerate() {
                    num(ui, format!("P{}", ri + 1));
                    ui.label(&r.name);
                    ui.label(RichText::new(r.items.join(" ")).color(TOKENS.ink_muted));
                    num(ui, r.length.to_string());
                    num(ui, r.width.to_string());
                    num(ui, r.qty.to_string());
                    let names = ["L1", "L2", "W1", "W2"];
                    let e: Vec<&str> = names
                        .iter()
                        .zip(r.edges)
                        .filter(|(_, b)| *b)
                        .map(|(n, _)| *n)
                        .collect();
                    ui.label(if e.is_empty() {
                        "—".to_owned()
                    } else {
                        e.join(" ")
                    });
                    num(ui, r.holes.to_string());
                    ui.end_row();
                }
            });
    }
    ui.add_space(8.0);
    ui.label(
        RichText::new("Sizes in mm, length along the grain. Banding L1 L2: long edges; W1 W2: short edges.")
            .color(TOKENS.ink_muted),
    );
}

/// Fills for parts on a sheet, cycling by part mark.
fn part_fill(i: usize) -> Color32 {
    theme::PART_FILLS[i % theme::PART_FILLS.len()]
}

fn sheets(ui: &mut Ui, pd: &Production) {
    let width = (ui.available_width() - 16.0).clamp(240.0, 900.0);
    let mut nth = vec![0usize; pd.list.groups.len()];
    for s in &pd.sheets {
        let Some(g) = pd.list.groups.get(s.group) else {
            continue;
        };
        nth[s.group] += 1;
        let total = pd.sheets.iter().filter(|x| x.group == s.group).count();
        heading(
            ui,
            &format!(
                "{} {} mm · sheet {} of {} · {} parts · {:.0} % used",
                g.material_name,
                g.thickness,
                nth[s.group],
                total,
                s.placements.len(),
                s.used() * 100.0
            ),
        );
        let k = width / s.size[0] as f32;
        let (rect, resp) = ui.allocate_exact_size(vec2(width, s.size[1] as f32 * k), Sense::hover());
        let p = ui.painter_at(rect);
        let at = |x: i64, y: i64| Pos2::new(rect.min.x + x as f32 * k, rect.min.y + y as f32 * k);
        p.rect_filled(rect, 0.0, TOKENS.floor);
        p.rect_stroke(rect, 0.0, Stroke::new(1.0, TOKENS.ink), StrokeKind::Inside);
        let mut hovered = None;
        for pl in &s.placements {
            let r = Rect::from_min_max(at(pl.x, pl.y), at(pl.x + pl.w, pl.y + pl.h));
            p.rect_filled(r, 0.0, part_fill(pl.row));
            p.rect_stroke(r, 0.0, Stroke::new(1.0, TOKENS.ink), StrokeKind::Inside);
            if r.width() > 34.0 && r.height() > 14.0 {
                p.text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("P{}", pl.row + 1),
                    egui::FontId::new(11.0, theme::numbers()),
                    TOKENS.ink,
                );
            }
            if resp.hover_pos().is_some_and(|h| r.contains(h)) {
                hovered = Some(pl);
            }
        }
        for o in &s.offcuts {
            let r = Rect::from_min_max(at(o.x, o.y), at(o.x + o.w, o.y + o.h));
            let dash = egui::Shape::dashed_line(
                &[
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                    r.left_top(),
                ],
                Stroke::new(1.0, TOKENS.ink_muted),
                5.0,
                4.0,
            );
            p.extend(dash);
            if r.width() > 70.0 && r.height() > 14.0 {
                p.text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("offcut {}×{}", o.w, o.h),
                    egui::FontId::new(11.0, theme::numbers()),
                    TOKENS.ink_muted,
                );
            }
        }
        if let Some(pl) = hovered
            && let Some(r) = g.rows.get(pl.row)
        {
            resp.on_hover_text(format!(
                "P{} {} · {} × {} mm{} · {}",
                pl.row + 1,
                r.name,
                r.length,
                r.width,
                if pl.rotated { ", turned" } else { "" },
                r.items.join(" ")
            ));
        }
    }
    ui.add_space(8.0);
    ui.label(
        RichText::new(
            "Every cut runs edge to edge, so a panel saw can make them. Sheet length runs left to right. Dashed: offcuts big enough to keep.",
        )
        .color(TOKENS.ink_muted),
    );
}

fn quote(ui: &mut Ui, pd: &Production) {
    let q = &pd.quote;
    heading(ui, &format!("Quote · total {} {}", q.currency, money(q.total)));
    if !q.missing.is_empty() {
        ui.label(
            RichText::new(format!("No price yet for: {}. These lines are left out of the total; add their prices under Prices and settings.", q.missing.join("; ")))
                .color(TOKENS.danger),
        );
        ui.add_space(4.0);
    }
    egui::Grid::new("quote")
        .striped(true)
        .spacing([14.0, 4.0])
        .show(ui, |ui| {
            for h in ["Item", "Qty", "Unit", "Unit price", "Amount"] {
                ui.label(RichText::new(h).color(TOKENS.ink_muted));
            }
            ui.end_row();
            let price = |v: Option<i64>| v.map_or_else(|| "—".to_owned(), money);
            for l in &q.lines {
                ui.label(&l.description);
                num(ui, l.qty.clone());
                ui.label(&l.unit);
                num(ui, price(l.unit_price));
                num(ui, price(l.amount));
                ui.end_row();
            }
            let mut totals = vec![
                ("Subtotal".to_owned(), money(q.subtotal), true),
                (format!("Markup {} %", q.markup_percent), money(q.markup), false),
            ];
            if q.discount_percent > 0 {
                totals.push((
                    format!("Discount {} %", q.discount_percent),
                    format!("−{}", money(q.discount)),
                    false,
                ));
            }
            totals.push((format!("VAT {} %", q.vat_percent), money(q.vat), false));
            totals.push((format!("Total ({})", q.currency), money(q.total), true));
            if q.deposit_percent > 0 {
                totals.push((
                    format!("Deposit {} %", q.deposit_percent),
                    money(q.deposit),
                    false,
                ));
            }
            for (label, v, strong) in totals {
                let t = RichText::new(label);
                ui.label(if strong { t.family(theme::strong()) } else { t });
                ui.label("");
                ui.label("");
                ui.label("");
                num(ui, v);
                ui.end_row();
            }
        });
    let t = &q.terms;
    ui.add_space(8.0);
    let mut lines = Vec::new();
    if !t.client.is_empty() {
        lines.push(format!("For {}", t.client));
    }
    if !t.reference.is_empty() {
        lines.push(format!("Quote {}", t.reference));
    }
    if t.valid_days > 0 {
        lines.push(format!("Prices hold for {} days", t.valid_days));
    }
    if !lines.is_empty() {
        ui.label(lines.join(" · "));
    }
    if !t.terms.is_empty() {
        ui.label(&t.terms);
    }
    ui.label(RichText::new("Amounts are quantity × unit price, rounded half up to a whole unit; metres are rounded up to the centimetre. Client, discount, deposit and terms are under Prices and settings.").color(TOKENS.ink_muted));
}

fn prices(ui: &mut Ui, session: &mut Session, ed: &mut Editor, list: Option<&pw_cutlist::CutList>) {
    let d = session.document();
    let prod = d.production.clone();
    let pr = prod.prices.clone();
    let mut cmds: Vec<(&str, serde_json::Value)> = Vec::new();
    heading(ui, "Sheets and saw");
    egui::Grid::new("prod-settings")
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            let lim = pw_doc::production::limits::SHEET;
            ui.label("Sheet length");
            ui.horizontal(|ui| {
                if let Some(v) = mm_field(
                    ui,
                    Id::unique("sheet-l"),
                    prod.sheet[0],
                    lim.0..=lim.1,
                    "Sheet length, along the grain",
                ) {
                    cmds.push(("production.set", json!({ "sheet": [v, prod.sheet[1]] })));
                }
            });
            ui.end_row();
            ui.label("Sheet width");
            ui.horizontal(|ui| {
                if let Some(v) = mm_field(
                    ui,
                    Id::unique("sheet-w"),
                    prod.sheet[1],
                    lim.0..=lim.1,
                    "Sheet width",
                ) {
                    cmds.push(("production.set", json!({ "sheet": [prod.sheet[0], v] })));
                }
            });
            ui.end_row();
            for (label, key, value, (lo, hi), tip) in [
                (
                    "Saw kerf",
                    "kerf",
                    prod.kerf,
                    pw_doc::production::limits::KERF,
                    "Width of the saw cut between parts",
                ),
                (
                    "Edge trim",
                    "trim",
                    prod.trim,
                    pw_doc::production::limits::TRIM,
                    "Trimmed off every edge of a sheet first",
                ),
                (
                    "Banding allowance",
                    "bandingAllowance",
                    prod.banding_allowance,
                    pw_doc::production::limits::BANDING_ALLOWANCE,
                    "Extra banding per edge",
                ),
            ] {
                ui.label(label);
                ui.horizontal(|ui| {
                    if let Some(v) = mm_field(ui, Id::unique(("prod", key)), value, lo..=hi, tip) {
                        cmds.push(("production.set", json!({ key: v })));
                    }
                });
                ui.end_row();
            }
            let olim = pw_doc::production::limits::OFFCUT;
            ui.label("Keep offcuts from");
            ui.horizontal(|ui| {
                if let Some(v) = mm_field(
                    ui,
                    Id::unique("offcut-l"),
                    prod.offcut_min[0],
                    olim.0..=olim.1,
                    "Smallest offcut length worth keeping",
                ) {
                    cmds.push(("production.set", json!({ "offcutMin": [v, prod.offcut_min[1]] })));
                }
                ui.label("×");
                if let Some(v) = mm_field(
                    ui,
                    Id::unique("offcut-w"),
                    prod.offcut_min[1],
                    olim.0..=olim.1,
                    "Smallest offcut width worth keeping",
                ) {
                    cmds.push(("production.set", json!({ "offcutMin": [prod.offcut_min[0], v] })));
                }
            });
            ui.end_row();
        });

    // Boards sold in another size: one row per board in use.
    if let Some(l) = list
        && !l.groups.is_empty()
    {
        heading(ui, "Board sizes");
        ui.label(
            RichText::new("Leave as standard, or set the size your supplier sells this board in.")
                .color(TOKENS.ink_muted),
        );
        egui::Grid::new("board-sizes")
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                let lim = pw_doc::production::limits::SHEET;
                for g in &l.groups {
                    let own = prod.sheets.iter().find(|x| {
                        x.material == g.material && x.thickness == Some(g.thickness)
                    });
                    let size = prod.sheet_for(&g.material, g.thickness);
                    ui.label(format!("{} {} mm", g.material_name, g.thickness));
                    ui.horizontal(|ui| {
                        let set = |v: [i64; 2]| {
                            (
                                "production.set",
                                json!({ "sheets": [{ "material": g.material, "thickness": g.thickness, "size": v }] }),
                            )
                        };
                        if let Some(v) = mm_field(
                            ui,
                            Id::unique(("bs-l", &g.material, g.thickness)),
                            size[0],
                            lim.0..=lim.1,
                            "Sheet length for this board",
                        ) {
                            cmds.push(set([v, size[1]]));
                        }
                        ui.label("×");
                        if let Some(v) = mm_field(
                            ui,
                            Id::unique(("bs-w", &g.material, g.thickness)),
                            size[1],
                            lim.0..=lim.1,
                            "Sheet width for this board",
                        ) {
                            cmds.push(set([size[0], v]));
                        }
                        if own.is_some() && ui.small_button("Standard").clicked() {
                            cmds.push((
                                "production.set",
                                json!({ "sheets": [{ "material": g.material, "thickness": g.thickness, "size": null }] }),
                            ));
                        }
                    });
                    ui.end_row();
                }
            });
    }

    heading(ui, "Quote");
    egui::Grid::new("quote-terms")
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            let t = &prod.quote;
            for (label, key, value, hint) in [
                ("Client", "client", &t.client, "Client name"),
                ("Reference", "reference", &t.reference, "Your quote number"),
                ("Terms", "terms", &t.terms, "Payment terms"),
            ] {
                ui.label(label);
                if let Some(v) = text_field(ui, Id::unique(("terms", key)), value, 320.0, hint) {
                    cmds.push(("quote.setTerms", json!({ key: v })));
                }
                ui.end_row();
            }
            for (label, key, value) in [
                ("Prices hold, days", "validDays", t.valid_days),
                ("Discount %", "discountPercent", t.discount_percent),
                ("Deposit %", "depositPercent", t.deposit_percent),
            ] {
                ui.label(label);
                if let Some(v) = money_field(ui, Id::unique(("terms", key)), Some(value)) {
                    cmds.push(("quote.setTerms", json!({ key: v.unwrap_or(0) })));
                }
                ui.end_row();
            }
        });

    heading(ui, &format!("Prices ({}, whole units)", pr.currency));
    ui.label(
        RichText::new("Empty means no price yet: the quote names it instead of guessing.")
            .color(TOKENS.ink_muted),
    );
    egui::Grid::new("prices")
        .striped(true)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            // Boards in use first, then any priced ones no longer in use.
            let mut boards: Vec<(String, String, i64)> = list
                .map(|l| {
                    l.groups
                        .iter()
                        .map(|g| (g.material.clone(), g.material_name.clone(), g.thickness))
                        .collect()
                })
                .unwrap_or_default();
            for b in &pr.boards {
                if !boards
                    .iter()
                    .any(|(m, _, t)| *m == b.material && *t == b.thickness)
                {
                    boards.push((
                        b.material.clone(),
                        d.material_name(&b.material).unwrap_or_else(|| b.material.clone()),
                        b.thickness,
                    ));
                }
            }
            for (m, name, t) in &boards {
                ui.label(format!("{name} {t} mm, per sheet"));
                if let Some(v) = money_field(ui, Id::unique(("board", m, t)), pr.board(m, *t)) {
                    cmds.push((
                        "price.set",
                        json!({ "boards": [{ "material": m, "thickness": t, "perSheet": v }] }),
                    ));
                }
                ui.end_row();
            }
            let mut seen = std::collections::BTreeSet::new();
            for (m, name, _) in &boards {
                if !seen.insert(m.clone()) {
                    continue;
                }
                ui.label(format!("Banding for {name}, per metre"));
                ui.horizontal(|ui| {
                    if let Some(v) = money_field(ui, Id::unique(("band", m)), pr.banding_for(m)) {
                        cmds.push((
                            "price.set",
                            json!({ "banding": [{ "material": m, "perMetre": v }] }),
                        ));
                    }
                    if let Some(v) = text_field(
                        ui,
                        Id::unique(("band-label", m)),
                        pr.banding_label(m).unwrap_or_default(),
                        160.0,
                        "e.g. 1 mm PVC, white",
                    ) {
                        cmds.push(("price.set", json!({ "banding": [{ "material": m, "label": v }] })));
                    }
                });
                ui.end_row();
            }
            let mut tops: Vec<String> = d
                .items
                .values()
                .filter_map(|i| match &i.kind {
                    pw_doc::ItemKind::Worktop(w) => Some(w.material.clone()),
                    _ => None,
                })
                .collect();
            tops.sort();
            tops.dedup();
            for m in tops {
                ui.label(format!(
                    "Worktop {}, per metre",
                    d.material_name(&m).unwrap_or_else(|| m.clone())
                ));
                ui.horizontal(|ui| {
                    if let Some(v) = money_field(ui, Id::unique(("top", &m)), pr.worktop(&m)) {
                        cmds.push((
                            "price.set",
                            json!({ "worktops": [{ "material": m, "perMetre": v }] }),
                        ));
                    }
                    if let Some(v) = text_field(
                        ui,
                        Id::unique(("top-label", &m)),
                        pr.worktop_label(&m).unwrap_or_default(),
                        160.0,
                        "e.g. 38 mm, square edge",
                    ) {
                        cmds.push((
                            "price.set",
                            json!({ "worktops": [{ "material": m, "label": v }] }),
                        ));
                    }
                });
                ui.end_row();
            }
            for (label, key, value) in [
                ("Worktop cut-out (sink, hob)", "worktopCutout", pr.worktop_cutout),
                ("Worktop joint", "worktopJoint", pr.worktop_joint),
            ] {
                ui.label(label);
                if let Some(v) = money_field(ui, Id::unique(("top-work", key)), value) {
                    cmds.push(("price.set", json!({ key: v })));
                }
                ui.end_row();
            }
            let h = &pr.hardware;
            for (label, group, key, value) in [
                ("Hinge with plate", "hardware", "hinge", h.hinge),
                (
                    "Drawer runners, per pair",
                    "hardware",
                    "runnerPair",
                    h.runner_pair,
                ),
                ("Handle", "hardware", "handle", h.handle),
                ("Shelf pin", "hardware", "shelfPin", h.shelf_pin),
                (
                    "Assembly and fitting, per cabinet",
                    "labour",
                    "perCabinet",
                    pr.labour.per_cabinet,
                ),
                (
                    "Cutting and edging, per sheet",
                    "labour",
                    "perSheet",
                    pr.labour.per_sheet,
                ),
            ] {
                ui.label(label);
                if let Some(v) = money_field(ui, Id::unique((group, key)), value) {
                    cmds.push(("price.set", json!({ group: { key: v } })));
                }
                ui.end_row();
            }
            for (label, key, value) in [
                ("Markup %", "markupPercent", pr.markup_percent),
                ("VAT %", "vatPercent", pr.vat_percent),
            ] {
                ui.label(label);
                if let Some(v) = money_field(ui, Id::unique(key), Some(value)) {
                    cmds.push(("price.set", json!({ key: v.unwrap_or(0) })));
                }
                ui.end_row();
            }
        });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui
            .button("Use a price list…")
            .on_hover_text("Replace these prices with a list saved from another design")
            .clicked()
        {
            ed.price_import_request = true;
        }
        if ui.button("Save price list").clicked() {
            ed.export_request = Some(ExportRequest {
                command: "price.export",
                params: json!({}),
                name: "price list".into(),
                ext: "json",
                mime: "application/json",
                key: "json",
            });
        }
    });
    for (id, p) in cmds {
        ed.run(session, id, p);
    }
}
