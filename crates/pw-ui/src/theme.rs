//! Theme tokens. Every colour, size and font in the UI comes from here, never a literal in a panel.

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Visuals};
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    /// The drawing surface: warm paper.
    pub paper: Color32,
    pub grid_minor: Color32,
    pub grid_major: Color32,
    /// Walls and plan ink: graphite.
    pub ink: Color32,
    pub ink_muted: Color32,
    /// Selection and the one accent: signal orange.
    pub accent: Color32,
    pub chrome: Color32,
    pub chrome_raised: Color32,
    pub border: Color32,
    /// Room floors on the plan.
    pub floor: Color32,
    /// Door swings and dimension text.
    pub plan_muted: Color32,
    /// Background of the small labels that follow the pointer.
    pub chip: Color32,
    /// Fill under cabinets, worktops and furniture on the plan.
    pub item_fill: Color32,
    /// Refusals: where a placement would not be allowed. Always drawn dashed with a cross,
    /// so it never relies on colour alone next to the orange accent.
    pub danger: Color32,
}

pub const TOKENS: Tokens = Tokens {
    paper: Color32::from_rgb(0xF7, 0xF5, 0xF0),
    grid_minor: Color32::from_rgb(0xE4, 0xE0, 0xD6),
    grid_major: Color32::from_rgb(0xD3, 0xCE, 0xC1),
    ink: Color32::from_rgb(0x2B, 0x2F, 0x33),
    ink_muted: Color32::from_rgb(0x5C, 0x61, 0x66),
    accent: Color32::from_rgb(0xC4, 0x46, 0x08),
    chrome: Color32::from_rgb(0xEE, 0xEC, 0xE7),
    chrome_raised: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    border: Color32::from_rgb(0xD6, 0xD2, 0xC8),
    floor: Color32::from_rgb(0xEF, 0xEB, 0xE2),
    plan_muted: Color32::from_rgb(0x5F, 0x63, 0x68),
    chip: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    item_fill: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    danger: Color32::from_rgb(0xA5, 0x1D, 0x2D),
};

/// Pale fills that tell neighbouring parts apart on sheet layouts (ink stays readable on all).
pub const PART_FILLS: [Color32; 6] = [
    Color32::from_rgb(0xE9, 0xE4, 0xD8),
    Color32::from_rgb(0xDD, 0xE5, 0xE0),
    Color32::from_rgb(0xE6, 0xDF, 0xE6),
    Color32::from_rgb(0xE2, 0xE4, 0xEC),
    Color32::from_rgb(0xEC, 0xE6, 0xDA),
    Color32::from_rgb(0xDF, 0xE8, 0xE8),
];

/// Wall fill when a wall is hovered (graphite lifted towards the accent).
pub fn hover_tint() -> Color32 {
    Color32::from_rgb(0x6B, 0x4A, 0x37)
}

/// The family used for every number and dimension.
pub fn numbers() -> FontFamily {
    FontFamily::Monospace
}

/// Semibold UI text (headings, the wordmark).
pub fn strong() -> FontFamily {
    FontFamily::Name("strong".into())
}

/// Installs fonts and visuals. Call once at start-up.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let add = |fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    add(&mut fonts, "plex-sans", pw_drawings::fonts::PLEX_SANS);
    add(
        &mut fonts,
        "plex-sans-semibold",
        pw_drawings::fonts::PLEX_SANS_SEMIBOLD,
    );
    add(&mut fonts, "plex-mono", pw_drawings::fonts::PLEX_MONO);
    // Plex first; egui's bundled fonts stay behind it as fallback for symbols Plex lacks.
    if let Some(f) = fonts.families.get_mut(&FontFamily::Proportional) {
        f.insert(0, "plex-sans".into());
    }
    if let Some(f) = fonts.families.get_mut(&FontFamily::Monospace) {
        f.insert(0, "plex-mono".into());
    }
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut strong_chain = vec!["plex-sans-semibold".to_owned()];
    strong_chain.extend(fallback);
    fonts.families.insert(strong(), strong_chain);
    ctx.set_fonts(fonts);

    let t = TOKENS;
    let mut v = Visuals::light();
    v.panel_fill = t.chrome;
    v.window_fill = t.chrome_raised;
    v.extreme_bg_color = t.chrome_raised;
    v.faint_bg_color = t.chrome;
    v.override_text_color = Some(t.ink);
    v.selection.bg_fill = Color32::from_rgb(0xF6, 0xDF, 0xD2);
    v.selection.stroke = Stroke::new(1.0, t.accent);
    v.hyperlink_color = t.accent;
    v.window_stroke = Stroke::new(1.0, t.border);
    let radius = CornerRadius::same(4);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = radius;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, t.border);
    v.widgets.inactive.weak_bg_fill = t.chrome_raised;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, t.ink_muted);
    v.widgets.active.bg_stroke = Stroke::new(1.0, t.accent);
    ctx.set_visuals_of(egui::Theme::Light, v);
    ctx.set_theme(egui::ThemePreference::Light);
}
