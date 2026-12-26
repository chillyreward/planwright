//! Small widgets: fields that commit a value once (on Enter or when focus leaves), so typing
//! "3450" is one command and one undo step, not four.

use egui::{Id, Response, RichText, TextEdit, Ui};
use pw_geom::Mm;

use crate::theme;

/// A millimetre field. Returns the new value when the person commits a valid, changed number.
/// Escape puts the old value back.
pub fn mm_field(
    ui: &mut Ui,
    id: Id,
    value: Mm,
    range: std::ops::RangeInclusive<Mm>,
    label: &str,
) -> Option<Mm> {
    let mut buf: String = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| value.to_string());
    let resp = ui.add(
        TextEdit::singleline(&mut buf)
            .id(id)
            .desired_width(84.0)
            .font(egui::FontId::new(14.0, theme::numbers()))
            .align(egui::Align2::RIGHT_CENTER),
    );
    let resp = resp.on_hover_text(format!(
        "{label}, in millimetres ({} to {})",
        range.start(),
        range.end()
    ));
    let result = commit(ui, &resp, id, &buf, value, |t| {
        let v = parse_mm(t)?;
        range.contains(&v).then_some(v)
    });
    ui.label(RichText::new("mm").color(theme::TOKENS.ink_muted));
    result
}

/// A money (or percentage) field in whole units: empty means "no price". Returns the new value,
/// `Some(None)` when cleared, once the person commits a change.
pub fn money_field(ui: &mut Ui, id: Id, value: Option<i64>) -> Option<Option<i64>> {
    let shown = value.map(|v| v.to_string()).unwrap_or_default();
    let mut buf: String = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| shown.clone());
    let resp = ui.add(
        TextEdit::singleline(&mut buf)
            .id(id)
            .desired_width(96.0)
            .hint_text("—")
            .font(egui::FontId::new(14.0, theme::numbers()))
            .align(egui::Align2::RIGHT_CENTER),
    );
    commit(ui, &resp, id, &buf, shown, |t| {
        let t: String = t
            .chars()
            .filter(|c| !c.is_whitespace() && *c != ',' && *c != '\u{2009}')
            .collect();
        if t.is_empty() {
            return Some(String::new());
        }
        t.parse::<i64>().ok().filter(|v| *v >= 0).map(|v| v.to_string())
    })
    .map(|t| t.parse::<i64>().ok())
}

/// A text field that commits on Enter or when focus leaves.
pub fn text_field(ui: &mut Ui, id: Id, value: &str, width: f32, hint: &str) -> Option<String> {
    let mut buf: String = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| value.to_owned());
    let resp = ui.add(
        TextEdit::singleline(&mut buf)
            .id(id)
            .desired_width(width)
            .hint_text(hint),
    );
    commit(ui, &resp, id, &buf, value.to_owned(), |t| {
        Some(t.trim().to_owned())
    })
}

fn commit<T: PartialEq + ToString>(
    ui: &mut Ui,
    resp: &Response,
    id: Id,
    buf: &str,
    current: T,
    parse: impl Fn(&str) -> Option<T>,
) -> Option<T> {
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if resp.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, buf.to_owned()));
        return None;
    }
    let edited: Option<String> = ui.data(|d| d.get_temp(id));
    ui.data_mut(|d| d.remove::<String>(id));
    // Escape puts the old value back; Enter or clicking elsewhere keeps the new one.
    if escape {
        return None;
    }
    if (resp.lost_focus() || enter)
        && let Some(v) = edited.as_deref().and_then(&parse)
        && v != current
    {
        return Some(v);
    }
    None
}

/// Reads "3450", "3 450", "3,450", "3450mm", "3.45m" or "345cm" as millimetres.
pub fn parse_mm(text: &str) -> Option<Mm> {
    let t: String = text
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{2009}')
        .collect();
    let (num, factor) = if let Some(n) = t.strip_suffix("mm") {
        (n, 1.0)
    } else if let Some(n) = t.strip_suffix("cm") {
        (n, 10.0)
    } else if let Some(n) = t.strip_suffix('m') {
        (n, 1000.0)
    } else {
        (t.as_str(), 1.0)
    };
    // A comma is a thousands separator in "3,450" but a decimal point in "3,45m".
    let num = if factor > 1.0 {
        num.replace(',', ".")
    } else {
        num.replace(',', "")
    };
    let v: f64 = num.parse().ok()?;
    let mm = v * factor;
    (mm.is_finite() && (mm - mm.round()).abs() < 1e-6 && mm.abs() < 1e9).then(|| mm.round() as Mm)
}

#[cfg(test)]
mod tests {
    use super::parse_mm;

    #[test]
    fn lengths_read_the_way_designers_write_them() {
        assert_eq!(parse_mm("3450"), Some(3450));
        assert_eq!(parse_mm("3 450"), Some(3450));
        assert_eq!(parse_mm("3,450"), Some(3450));
        assert_eq!(parse_mm("3450 mm"), Some(3450));
        assert_eq!(parse_mm("3.45m"), Some(3450));
        assert_eq!(parse_mm("3,45 m"), Some(3450));
        assert_eq!(parse_mm("90cm"), Some(900));
        assert_eq!(parse_mm("12.5"), None, "fractions of a millimetre are refused");
        assert_eq!(parse_mm("abc"), None);
    }
}
