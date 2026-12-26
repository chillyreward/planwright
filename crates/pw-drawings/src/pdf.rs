//! PDF export of the drawing set: one A3 landscape sheet per drawing, each at a standard scale,
//! with a notes panel and a title block.
//!
//! The PDF is written by hand (no dependency): vector lines and fills, and the standard Helvetica
//! font every PDF reader has. Every byte of the file is ASCII, so it can travel as text.

use std::fmt::Write;

use pw_geom::Vec2;

use crate::{Ink, Shape, Sheet, bounds};

/// A3 landscape, millimetres.
pub const PAGE_W: f64 = 420.0;
pub const PAGE_H: f64 = 297.0;
const MARGIN: f64 = 10.0;
/// The title block across the bottom and the notes panel on the right.
const BLOCK_H: f64 = 28.0;
const NOTES_W: f64 = 80.0;
/// Scales a drawing may be printed at (1:n).
pub const SCALES: [f64; 12] = [
    5.0, 10.0, 20.0, 25.0, 50.0, 75.0, 100.0, 150.0, 200.0, 250.0, 500.0, 1000.0,
];

const PT: f64 = 72.0 / 25.4;

/// Where the drawing goes on the sheet: (x0, y0, x1, y1) in page mm, y down.
pub fn drawing_area() -> (f64, f64, f64, f64) {
    (
        MARGIN,
        MARGIN,
        PAGE_W - MARGIN - NOTES_W,
        PAGE_H - MARGIN - BLOCK_H,
    )
}

/// The largest standard scale (smallest n in 1:n) at which `size` (model mm) fits in `room`
/// (page mm).
pub fn choose_scale(size: Vec2, room: Vec2) -> f64 {
    SCALES
        .iter()
        .copied()
        .find(|s| size.x / s <= room.x && size.y / s <= room.y)
        .unwrap_or(SCALES[SCALES.len() - 1])
}

/// Helvetica advance widths (per 1000 em) for ASCII 32–126, from the standard AFM.
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556,
    556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278,
    500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469,
    556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500,
    278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

/// A character as a byte of the PDF's WinAnsi encoding, with its width.
fn win_ansi(c: char) -> (u8, u16) {
    let code = c as u32;
    match c {
        ' '..='~' => (code as u8, HELVETICA[(code - 32) as usize]),
        // Thin and no-break spaces (used as thousands separators) print as plain spaces.
        '\u{2009}' | '\u{202F}' | '\u{00A0}' => (b' ', 278),
        '\u{2212}' => (b'-', 333),
        '²' => (0xB2, 333),
        '·' => (0xB7, 278),
        '×' => (0xD7, 584),
        '–' => (0x96, 556),
        '—' => (0x97, 1000),
        '‘' => (0x91, 222),
        '’' => (0x92, 222),
        '“' => (0x93, 333),
        '”' => (0x94, 333),
        '°' => (0xB0, 400),
        '\u{00A1}'..='\u{00FF}' => (code as u8, 556),
        _ => (b'?', 556),
    }
}

/// A PDF string literal (ASCII only: other bytes as octal escapes) and the text's width at `size`.
fn pdf_text(s: &str, size: f64) -> (String, f64) {
    let mut out = String::from("(");
    let mut w = 0.0;
    for c in s.chars() {
        let (b, adv) = win_ansi(c);
        w += adv as f64 * size / 1000.0;
        match b {
            b'(' | b')' | b'\\' => {
                out.push('\\');
                out.push(b as char);
            }
            0x20..=0x7E => out.push(b as char),
            _ => {
                let _ = write!(out, "\\{b:03o}");
            }
        }
    }
    out.push(')');
    (out, w)
}

struct Page {
    ops: String,
}

#[derive(Clone, Copy)]
struct Rgb(f64, f64, f64);

const INK: Rgb = Rgb(0x2B as f64 / 255.0, 0x2F as f64 / 255.0, 0x33 as f64 / 255.0);
const MUTED: Rgb = Rgb(0x5F as f64 / 255.0, 0x63 as f64 / 255.0, 0x68 as f64 / 255.0);
const FLOOR: Rgb = Rgb(0xF1 as f64 / 255.0, 0xEE as f64 / 255.0, 0xE6 as f64 / 255.0);
const FILL: Rgb = Rgb(1.0, 1.0, 1.0);

impl Page {
    fn new() -> Self {
        Self { ops: String::new() }
    }

    fn xy(&mut self, p: Vec2) -> (f64, f64) {
        (p.x * PT, (PAGE_H - p.y) * PT)
    }

    fn path(&mut self, pts: &[Vec2], close: bool) {
        for (i, p) in pts.iter().enumerate() {
            let (x, y) = self.xy(*p);
            let _ = write!(self.ops, "{x:.2} {y:.2} {} ", if i == 0 { "m" } else { "l" });
        }
        if close {
            self.ops.push_str("h ");
        }
    }

    fn fill(&mut self, pts: &[Vec2], c: Rgb) {
        if pts.len() < 3 {
            return;
        }
        let _ = write!(self.ops, "{:.3} {:.3} {:.3} rg ", c.0, c.1, c.2);
        self.path(pts, true);
        self.ops.push_str("f\n");
    }

    fn stroke(&mut self, pts: &[Vec2], close: bool, width_mm: f64, c: Rgb, dashed: bool) {
        if pts.len() < 2 {
            return;
        }
        let _ = write!(
            self.ops,
            "{:.3} w {:.3} {:.3} {:.3} RG {} 0 d ",
            width_mm * PT,
            c.0,
            c.1,
            c.2,
            if dashed { "[3 2]" } else { "[]" }
        );
        self.path(pts, close);
        self.ops.push_str("S\n");
    }

    /// Text centred on `at` (page mm) or starting there, turned `angle` radians clockwise (as on
    /// the plan).
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, at: Vec2, s: &str, size_mm: f64, angle: f64, bold: bool, c: Rgb, centred: bool) {
        if s.is_empty() {
            return;
        }
        let size = size_mm * PT;
        let (lit, w) = pdf_text(s, size);
        let (x, y) = self.xy(at);
        // The plan turns clockwise for positive angles with y down; PDF's y is up.
        let (sn, cs) = (-angle).sin_cos();
        let (dx, dy) = if centred {
            (-w / 2.0, -0.35 * size)
        } else {
            (0.0, -0.35 * size)
        };
        let tx = x + cs * dx - sn * dy;
        let ty = y + sn * dx + cs * dy;
        let _ = writeln!(
            self.ops,
            "BT {:.3} {:.3} {:.3} rg /{} {size:.2} Tf {cs:.4} {sn:.4} {:.4} {cs:.4} {tx:.2} {ty:.2} Tm {lit} Tj ET",
            c.0,
            c.1,
            c.2,
            if bold { "F2" } else { "F1" },
            -sn
        );
    }
}

fn weight(ink: Ink) -> (f64, Rgb, bool) {
    match ink {
        Ink::Wall => (0.4, INK, false),
        Ink::Door => (0.35, INK, false),
        Ink::Swing => (0.18, MUTED, true),
        Ink::Window => (0.18, INK, false),
        Ink::Item => (0.25, INK, false),
        Ink::ItemAbove => (0.18, INK, true),
        Ink::Front => (0.18, INK, false),
        Ink::Electrical => (0.25, INK, false),
        Ink::Circuit => (0.18, MUTED, true),
        Ink::Dimension => (0.13, MUTED, false),
        Ink::Sheet => (0.35, INK, false),
        Ink::Floor | Ink::Fill | Ink::Caption | Ink::Label => (0.18, INK, false),
    }
}

/// How big a text prints: its model size at this scale, kept readable.
fn text_size(ink: Ink, model: f64, scale: f64) -> f64 {
    let (lo, hi) = match ink {
        Ink::Caption => (2.6, 4.5),
        Ink::Dimension => (1.8, 2.6),
        _ => (1.6, 2.4),
    };
    (model / scale).clamp(lo, hi)
}

fn draw(page: &mut Page, shapes: &[Shape], map: &dyn Fn(Vec2) -> Vec2, scale: f64) {
    for s in shapes {
        match s {
            Shape::Polygon { pts, ink } => {
                let pts: Vec<Vec2> = pts.iter().map(|p| map(*p)).collect();
                let c = match ink {
                    Ink::Floor => FLOOR,
                    Ink::Fill => FILL,
                    _ => INK,
                };
                page.fill(&pts, c);
            }
            Shape::Line { a, b, ink } => {
                let (w, c, d) = weight(*ink);
                page.stroke(&[map(*a), map(*b)], false, w, c, d);
            }
            Shape::Polyline {
                pts,
                closed,
                dashed,
                ink,
            } => {
                let (w, c, d) = weight(*ink);
                let pts: Vec<Vec2> = pts.iter().map(|p| map(*p)).collect();
                page.stroke(&pts, *closed, w, c, d || *dashed);
            }
            Shape::Arc {
                c,
                r,
                start,
                sweep,
                ink,
            } => {
                let (w, col, d) = weight(*ink);
                let n = ((r * sweep.abs() / scale) as usize).clamp(12, 72);
                let pts: Vec<Vec2> = (0..=n)
                    .map(|i| {
                        let a = start + sweep * i as f64 / n as f64;
                        map(*c + Vec2::new(a.cos(), a.sin()) * *r)
                    })
                    .collect();
                page.stroke(&pts, false, w, col, d);
            }
            Shape::Text {
                at,
                text,
                size,
                angle,
                ink,
                mono,
            } => {
                let c = if *ink == Ink::Dimension { MUTED } else { INK };
                let bold = *ink == Ink::Caption && !mono;
                page.text(
                    map(*at),
                    text,
                    text_size(*ink, *size, scale),
                    *angle,
                    bold,
                    c,
                    true,
                );
            }
        }
    }
}

/// One sheet: the drawing at a standard scale, the notes panel and the title block.
fn sheet_page(sheet: &Sheet, project: &str, date: &str, n: usize, total: usize) -> String {
    let mut page = Page::new();
    let (x0, y0, x1, y1) = drawing_area();
    let pad = 8.0;
    let room = Vec2::new(x1 - x0 - 2.0 * pad, y1 - y0 - 2.0 * pad);
    let (lo, hi) = bounds(&sheet.shapes).unwrap_or((Vec2::new(0.0, 0.0), Vec2::new(1000.0, 1000.0)));
    let scale = choose_scale(hi - lo, room);
    let centre_model = (lo + hi) * 0.5;
    let centre_page = Vec2::new((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let map = move |p: Vec2| centre_page + (p - centre_model) * (1.0 / scale);
    draw(&mut page, &sheet.shapes, &map, scale);

    // Frame, notes panel and title block.
    let frame = [
        Vec2::new(MARGIN, MARGIN),
        Vec2::new(PAGE_W - MARGIN, MARGIN),
        Vec2::new(PAGE_W - MARGIN, PAGE_H - MARGIN),
        Vec2::new(MARGIN, PAGE_H - MARGIN),
    ];
    page.stroke(&frame, true, 0.5, INK, false);
    let by = PAGE_H - MARGIN - BLOCK_H;
    let nx = PAGE_W - MARGIN - NOTES_W;
    page.stroke(
        &[Vec2::new(MARGIN, by), Vec2::new(PAGE_W - MARGIN, by)],
        false,
        0.35,
        INK,
        false,
    );
    page.stroke(
        &[Vec2::new(nx, MARGIN), Vec2::new(nx, by)],
        false,
        0.35,
        INK,
        false,
    );
    let cols = [MARGIN, 160.0, 300.0, 360.0, PAGE_W - MARGIN];
    for x in &cols[1..4] {
        page.stroke(
            &[Vec2::new(*x, by), Vec2::new(*x, PAGE_H - MARGIN)],
            false,
            0.25,
            INK,
            false,
        );
    }
    let small = |page: &mut Page, x: f64, y: f64, t: &str| {
        page.text(Vec2::new(x, y), t, 2.0, 0.0, false, MUTED, false)
    };
    let big = |page: &mut Page, x: f64, y: f64, t: &str, bold: bool| {
        page.text(Vec2::new(x, y), t, 3.6, 0.0, bold, INK, false)
    };
    small(&mut page, cols[0] + 3.0, by + 5.0, "Project");
    big(&mut page, cols[0] + 3.0, by + 12.5, project, true);
    small(
        &mut page,
        cols[0] + 3.0,
        by + 21.0,
        &format!("{date} · drawn with Planwright"),
    );
    small(&mut page, cols[1] + 3.0, by + 5.0, "Drawing");
    big(&mut page, cols[1] + 3.0, by + 12.5, &sheet.title, true);
    page.text(
        Vec2::new(cols[1] + 3.0, by + 20.5),
        &sheet.subtitle,
        2.6,
        0.0,
        false,
        INK,
        false,
    );
    small(&mut page, cols[2] + 3.0, by + 5.0, "Scale (A3)");
    big(
        &mut page,
        cols[2] + 3.0,
        by + 13.5,
        &format!("1:{scale:.0}"),
        false,
    );
    small(&mut page, cols[3] + 3.0, by + 5.0, "Sheet");
    big(
        &mut page,
        cols[3] + 3.0,
        by + 13.5,
        &format!("{n} of {total}"),
        false,
    );

    small(&mut page, nx + 4.0, MARGIN + 6.0, "Notes");
    let mut y = MARGIN + 13.0;
    for line in &sheet.notes {
        for chunk in wrap(line, 40) {
            page.text(Vec2::new(nx + 4.0, y), &chunk, 2.4, 0.0, false, INK, false);
            y += 4.2;
        }
        y += 1.5;
    }
    // A scale bar: one metre at the sheet's scale, in 4 parts.
    let bar = 1000.0 / scale;
    let (bx, bby) = (nx + 4.0, by - 10.0);
    for i in 0..4 {
        let xa = bx + bar * i as f64 / 4.0;
        let seg = [
            Vec2::new(xa, bby),
            Vec2::new(xa + bar / 4.0, bby),
            Vec2::new(xa + bar / 4.0, bby + 1.5),
            Vec2::new(xa, bby + 1.5),
        ];
        if i % 2 == 0 {
            page.fill(&seg, INK);
        }
        page.stroke(&seg, true, 0.18, INK, false);
    }
    small(&mut page, bx, bby - 2.5, "0");
    small(&mut page, bx + bar - 1.5, bby - 2.5, "1 m");
    page.ops
}

/// Breaks a line into chunks of at most `n` characters at spaces.
fn wrap(s: &str, n: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in s.split(' ') {
        if !cur.is_empty() && cur.chars().count() + 1 + word.chars().count() > n {
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The whole drawing set as a PDF (ASCII text). `project` and `date` go into every title block.
pub fn to_pdf(sheets: &[Sheet], project: &str, date: &str) -> String {
    let mut objects: Vec<String> = Vec::new();
    // 1 catalog, 2 pages, 3 Helvetica, 4 Helvetica-Bold, then a page and its contents per sheet.
    let n = sheets.len();
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 5 + 2 * i)).collect();
    objects.push("<< /Type /Catalog /Pages 2 0 R >>".into());
    objects.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {n} >>",
        kids.join(" ")
    ));
    objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into());
    objects.push(
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".into(),
    );
    for (i, sh) in sheets.iter().enumerate() {
        let content = sheet_page(sh, project, date, i + 1, n);
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
            PAGE_W * PT,
            PAGE_H * PT,
            6 + 2 * i
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len() + 1
        ));
    }
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        let _ = write!(out, "{} 0 obj\n{o}\nendobj\n", i + 1);
    }
    let xref = out.len();
    let _ = write!(out, "xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for off in offsets {
        let _ = writeln!(out, "{off:010} 00000 n ");
    }
    let _ = write!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R /Info << /Producer (Planwright) /Title {} >> >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1,
        pdf_text(project, 1.0).0
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_is_the_largest_that_fits() {
        let room = Vec2::new(300.0, 230.0);
        assert_eq!(choose_scale(Vec2::new(4000.0, 3000.0), room), 20.0);
        assert_eq!(choose_scale(Vec2::new(12_000.0, 9_000.0), room), 50.0);
        assert_eq!(choose_scale(Vec2::new(40_000.0, 9_000.0), room), 150.0);
    }

    #[test]
    fn the_file_is_ascii_with_a_correct_cross_reference_table() {
        let sheet = Sheet {
            title: "Plan".into(),
            subtitle: "12.50 m² · 3 × rooms".into(),
            shapes: vec![Shape::Line {
                a: Vec2::new(0.0, 0.0),
                b: Vec2::new(1000.0, 0.0),
                ink: Ink::Wall,
            }],
            notes: vec!["(brackets) and \\ backslash".into()],
        };
        let pdf = to_pdf(&[sheet.clone(), sheet], "Test", "2026-12-26");
        assert!(pdf.is_ascii());
        // Every offset in the xref table points at the object it names.
        let xref_at: usize = pdf
            .rsplit("startxref\n")
            .next()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let table = &pdf[xref_at..];
        for (i, line) in table.lines().skip(3).take(8).enumerate() {
            let off: usize = line[..10].parse().unwrap();
            assert!(
                pdf[off..].starts_with(&format!("{} 0 obj", i + 1)),
                "object {}",
                i + 1
            );
        }
        // Stream lengths match.
        for (k, _) in pdf.match_indices("/Length ") {
            let rest = &pdf[k + 8..];
            let len: usize = rest[..rest.find(' ').unwrap()].parse().unwrap();
            let start = k + pdf[k..].find("stream\n").unwrap() + 7;
            assert!(pdf[start + len..].starts_with("endstream"));
        }
        assert!(pdf.contains("\\262")); // ² in WinAnsi
    }
}
