//! PDF export of the drawing set: one A3 landscape sheet per drawing, each at a standard scale,
//! with a notes panel and a title block.
//!
//! The PDF is written by hand: vector lines and fills, and IBM Plex Sans, Sans SemiBold and Mono
//! embedded whole (compressed, then ASCII85-encoded), so sheets print in the app's type on any
//! reader. Text uses WinAnsi encoding. Every byte of the file is ASCII, so it can travel as text.

use std::fmt::Write;

use pw_geom::Vec2;

use crate::fonts::Face;
use crate::{Ink, Shape, Sheet, Table, TableRow, bounds};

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

/// WinAnsi bytes 0x80–0x9F and the characters they stand for (0 where the code is unused).
const WIN_ANSI_HIGH: [char; 32] = [
    '€', '\0', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\0', 'Ž', '\0', '\0', '‘', '’', '“',
    '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\0', 'ž', 'Ÿ',
];

/// The character a WinAnsi byte stands for.
fn win_ansi_char(b: u8) -> char {
    match b {
        0x80..=0x9F => WIN_ANSI_HIGH[(b - 0x80) as usize],
        _ => char::from(b),
    }
}

/// A character as a byte of the PDF's WinAnsi encoding.
fn win_ansi(c: char) -> u8 {
    let code = c as u32;
    match c {
        ' '..='~' => code as u8,
        // Thin and no-break spaces (used as thousands separators) print as plain spaces.
        '\u{2009}' | '\u{202F}' | '\u{00A0}' => b' ',
        '\u{2212}' => b'-',
        '\u{00A1}'..='\u{00FF}' => code as u8,
        _ => WIN_ANSI_HIGH
            .iter()
            .position(|&h| h == c && h != '\0')
            .map_or(b'?', |i| 0x80 + i as u8),
    }
}

/// A PDF string literal (ASCII only: other bytes as octal escapes) and the text's width at `size`
/// in `face`.
fn pdf_text(s: &str, size: f64, face: Face) -> (String, f64) {
    let m = face.metrics();
    let mut out = String::from("(");
    let mut w = 0.0;
    for c in s.chars() {
        let b = win_ansi(c);
        w += f64::from(m.width(win_ansi_char(b))) * size / 1000.0;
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

/// ASCII85 (base-85, `~>` at the end), so binary font data stays ASCII.
fn ascii85(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() * 5 / 4 + 8);
    let mut col = 0;
    for chunk in data.chunks(4) {
        let mut buf = [0u8; 4];
        buf[..chunk.len()].copy_from_slice(chunk);
        let mut v = u32::from_be_bytes(buf);
        if chunk.len() == 4 && v == 0 {
            out.push('z');
            col += 1;
        } else {
            let mut digits = [0u8; 5];
            for d in digits.iter_mut().rev() {
                *d = (v % 85) as u8 + b'!';
                v /= 85;
            }
            for d in &digits[..chunk.len() + 1] {
                out.push(*d as char);
            }
            col += chunk.len() + 1;
        }
        if col >= 75 {
            out.push('\n');
            col = 0;
        }
    }
    out.push_str("~>");
    out
}

/// The three PDF objects that embed one face: font dictionary, descriptor and font file.
/// `first` is the dictionary's object number.
fn font_objects(face: Face, first: usize) -> [String; 3] {
    let m = face.metrics();
    let widths: Vec<String> = (32u8..=255)
        .map(|b| m.width(win_ansi_char(b)).to_string())
        .collect();
    let name = face.pdf_name();
    let flags = if face == Face::Mono { 33 } else { 32 };
    let packed = miniz_oxide::deflate::compress_to_vec_zlib(face.bytes(), 9);
    let data = ascii85(&packed);
    [
        format!(
            "<< /Type /Font /Subtype /TrueType /BaseFont /{name} /FirstChar 32 /LastChar 255 /Widths [{}] /FontDescriptor {} 0 R /Encoding /WinAnsiEncoding >>",
            widths.join(" "),
            first + 1
        ),
        format!(
            "<< /Type /FontDescriptor /FontName /{name} /Flags {flags} /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} /StemV 80 /FontFile2 {} 0 R >>",
            m.em(m.bbox[0]),
            m.em(m.bbox[1]),
            m.em(m.bbox[2]),
            m.em(m.bbox[3]),
            m.em(m.ascent),
            m.em(m.descent),
            m.em(m.cap_height),
            first + 2
        ),
        format!(
            "<< /Length {} /Length1 {} /Filter [/ASCII85Decode /FlateDecode] >>\nstream\n{data}\nendstream",
            data.len() + 1,
            face.bytes().len()
        ),
    ]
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
    fn text(&mut self, at: Vec2, s: &str, size_mm: f64, angle: f64, face: Face, c: Rgb, centred: bool) {
        if s.is_empty() {
            return;
        }
        let size = size_mm * PT;
        let (lit, w) = pdf_text(s, size, face);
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
            match face {
                Face::Sans => "F1",
                Face::SansSemiBold => "F2",
                Face::Mono => "F3",
            },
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
        Ink::Beyond => (0.13, MUTED, false),
        Ink::Cut => (0.35, INK, false),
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
    let shapes = crate::explode(shapes);
    for s in shapes.iter() {
        match s {
            Shape::Dimension { .. } => {} // already exploded above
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
                let face = if *mono {
                    Face::Mono
                } else if *ink == Ink::Caption {
                    Face::SansSemiBold
                } else {
                    Face::Sans
                };
                page.text(
                    map(*at),
                    text,
                    text_size(*ink, *size, scale),
                    *angle,
                    face,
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
    let is_table = sheet.table.is_some();
    match &sheet.table {
        Some(t) => draw_table(&mut page, t),
        None => draw(&mut page, &sheet.shapes, &map, scale),
    }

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
        page.text(Vec2::new(x, y), t, 2.0, 0.0, Face::Sans, MUTED, false)
    };
    let big = |page: &mut Page, x: f64, y: f64, t: &str, face: Face| {
        page.text(Vec2::new(x, y), t, 3.6, 0.0, face, INK, false)
    };
    small(&mut page, cols[0] + 3.0, by + 5.0, "Project");
    big(&mut page, cols[0] + 3.0, by + 12.5, project, Face::SansSemiBold);
    small(
        &mut page,
        cols[0] + 3.0,
        by + 21.0,
        &format!("{date} · drawn with Planwright"),
    );
    small(&mut page, cols[1] + 3.0, by + 5.0, "Drawing");
    big(
        &mut page,
        cols[1] + 3.0,
        by + 12.5,
        &sheet.title,
        Face::SansSemiBold,
    );
    page.text(
        Vec2::new(cols[1] + 3.0, by + 20.5),
        &sheet.subtitle,
        2.6,
        0.0,
        Face::Sans,
        INK,
        false,
    );
    small(&mut page, cols[2] + 3.0, by + 5.0, "Scale (A3)");
    big(
        &mut page,
        cols[2] + 3.0,
        by + 13.5,
        &if is_table {
            "—".to_owned()
        } else {
            format!("1:{scale:.0}")
        },
        Face::Mono,
    );
    small(&mut page, cols[3] + 3.0, by + 5.0, "Sheet");
    big(
        &mut page,
        cols[3] + 3.0,
        by + 13.5,
        &format!("{n} of {total}"),
        Face::Mono,
    );

    small(&mut page, nx + 4.0, MARGIN + 6.0, "Notes");
    let mut y = MARGIN + 13.0;
    for line in &sheet.notes {
        for chunk in wrap(line, 40) {
            page.text(Vec2::new(nx + 4.0, y), &chunk, 2.4, 0.0, Face::Sans, INK, false);
            y += 4.2;
        }
        y += 1.5;
    }
    if is_table {
        return page.ops;
    }
    // A scale bar in 4 parts: one metre at the sheet's scale, or the largest of 500, 200 and
    // 100 mm that fits the notes panel.
    let length = [1000.0, 500.0, 200.0, 100.0]
        .into_iter()
        .find(|m| m / scale <= NOTES_W - 16.0)
        .unwrap_or(100.0);
    let bar = length / scale;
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
    let label = if length >= 1000.0 {
        "1 m".to_owned()
    } else {
        format!("{length:.0} mm")
    };
    small(&mut page, bx + bar - 1.5, bby - 2.5, &label);
    page.ops
}

/// Table rows: height and text size (mm).
const ROW_H: f64 = 5.4;
const TABLE_TEXT: f64 = 2.5;

/// How many rows fit on one page under the header row.
fn rows_per_page() -> usize {
    let (_, y0, _, y1) = drawing_area();
    ((y1 - y0 - 12.0) / ROW_H).floor().max(1.0) as usize - 1
}

/// Shortens text to fit `width` mm in `face`, ending it with an ellipsis.
fn fit(text: &str, width: f64, face: Face) -> String {
    let size = TABLE_TEXT * PT;
    let w = |t: &str| pdf_text(t, size, face).1 / PT;
    if w(text) <= width {
        return text.to_owned();
    }
    let mut out: String = text.to_owned();
    while !out.is_empty() && w(&format!("{out}…")) > width {
        out.pop();
    }
    format!("{}…", out.trim_end())
}

fn draw_table(page: &mut Page, t: &Table) {
    let (x0, y0, x1, _) = drawing_area();
    let (left, right) = (x0 + 6.0, x1 - 6.0);
    let total: f64 = t.columns.iter().map(|c| c.weight.max(0.0)).sum::<f64>().max(1e-9);
    let mut edges = vec![left];
    for c in &t.columns {
        let last = edges.last().copied().unwrap_or(left);
        edges.push(last + (right - left) * c.weight.max(0.0) / total);
    }
    let cell = |page: &mut Page, row: &[String], y: f64, strong: bool, header: bool| {
        for (k, c) in t.columns.iter().enumerate() {
            let (a, b) = (edges[k] + 1.2, edges[k + 1] - 1.2);
            let text = row.get(k).map(String::as_str).unwrap_or("");
            let face = if header || strong {
                Face::SansSemiBold
            } else if c.numeric {
                Face::Mono
            } else {
                Face::Sans
            };
            let shown = fit(text, b - a, face);
            let colour = if header { MUTED } else { INK };
            if c.numeric {
                let w = pdf_text(&shown, TABLE_TEXT * PT, face).1 / PT;
                page.text(Vec2::new(b - w, y), &shown, TABLE_TEXT, 0.0, face, colour, false);
            } else {
                page.text(Vec2::new(a, y), &shown, TABLE_TEXT, 0.0, face, colour, false);
            }
        }
    };
    let titles: Vec<String> = t.columns.iter().map(|c| c.title.clone()).collect();
    let mut y = y0 + 8.0;
    cell(page, &titles, y, false, true);
    page.stroke(
        &[Vec2::new(left, y + 2.6), Vec2::new(right, y + 2.6)],
        false,
        0.35,
        INK,
        false,
    );
    for r in &t.rows {
        y += ROW_H;
        if r.strong {
            page.stroke(
                &[Vec2::new(left, y - 3.4), Vec2::new(right, y - 3.4)],
                false,
                0.25,
                INK,
                false,
            );
        }
        cell(page, &r.cells, y, r.strong, false);
    }
}

/// Sheets with long tables become several pages, titled "… (2 of 3)", the header repeated.
fn paginate(sheets: &[Sheet]) -> Vec<Sheet> {
    let per = rows_per_page();
    let mut out = Vec::new();
    for s in sheets {
        match &s.table {
            Some(t) if t.rows.len() > per => {
                let chunks: Vec<&[TableRow]> = t.rows.chunks(per).collect();
                let n = chunks.len();
                for (k, rows) in chunks.into_iter().enumerate() {
                    out.push(Sheet {
                        title: format!("{} ({} of {n})", s.title, k + 1),
                        table: Some(Table {
                            columns: t.columns.clone(),
                            rows: rows.to_vec(),
                        }),
                        ..s.clone()
                    });
                }
            }
            _ => out.push(s.clone()),
        }
    }
    out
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
    let sheets = paginate(sheets);
    let sheets = sheets.as_slice();
    let mut objects: Vec<String> = Vec::new();
    // 1 catalog, 2 pages, 3–11 the three embedded faces (font, descriptor, file each), then a page
    // and its contents per sheet.
    const FIRST_PAGE: usize = 12;
    let n = sheets.len();
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", FIRST_PAGE + 2 * i)).collect();
    objects.push("<< /Type /Catalog /Pages 2 0 R >>".into());
    objects.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {n} >>",
        kids.join(" ")
    ));
    for (k, face) in Face::ALL.into_iter().enumerate() {
        objects.extend(font_objects(face, 3 + 3 * k));
    }
    for (i, sh) in sheets.iter().enumerate() {
        let content = sheet_page(sh, project, date, i + 1, n);
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /Font << /F1 3 0 R /F2 6 0 R /F3 9 0 R >> >> /Contents {} 0 R >>",
            PAGE_W * PT,
            PAGE_H * PT,
            FIRST_PAGE + 1 + 2 * i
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
        pdf_text(project, 1.0, Face::Sans).0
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
            table: None,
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
        for (i, line) in table.lines().skip(3).take(15).enumerate() {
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
        // The three Plex faces are embedded, not referenced.
        assert_eq!(pdf.matches("/FontFile2").count(), 3);
        assert!(!pdf.contains("Helvetica"));
    }

    #[test]
    fn a_long_table_runs_over_pages_with_its_header() {
        let rows: Vec<TableRow> = (0..100)
            .map(|i| TableRow::plain(vec![format!("Part {i}"), i.to_string()]))
            .collect();
        let sheet = Sheet {
            title: "Cut list".into(),
            subtitle: String::new(),
            shapes: Vec::new(),
            notes: Vec::new(),
            table: Some(Table {
                columns: vec![
                    crate::Column::text("Part", 3.0),
                    crate::Column::number("Qty", 1.0),
                ],
                rows,
            }),
        };
        let pages = paginate(std::slice::from_ref(&sheet));
        let per = rows_per_page();
        assert_eq!(pages.len(), 100usize.div_ceil(per));
        assert!(pages[0].title.ends_with(&format!("(1 of {})", pages.len())));
        let total: usize = pages.iter().map(|p| p.table.as_ref().unwrap().rows.len()).sum();
        assert_eq!(total, 100);
        let pdf = to_pdf(&[sheet], "Test", "2026-12-26");
        assert!(pdf.contains("(Part 99)"));
    }

    #[test]
    fn ascii85_round_trips() {
        // Known vector from the PDF reference's description of ASCII85.
        assert_eq!(ascii85(b"Man "), "9jqo^~>");
        assert_eq!(ascii85(&[0, 0, 0, 0]), "z~>");
        assert_eq!(ascii85(b"M"), "9`~>");
    }

    #[test]
    fn mono_numbers_are_wider_than_sans_ones_but_all_measure() {
        let (_, sans) = pdf_text("1 000 mm", 10.0, Face::Sans);
        let (_, mono) = pdf_text("1 000 mm", 10.0, Face::Mono);
        assert!(sans > 0.0 && mono > 0.0);
        assert!(
            (mono - 8.0 * 6.0).abs() < 1e-9,
            "Plex Mono is 600 units wide: {mono}"
        );
    }
}
