//! IBM Plex, the product's type: bundled once here, used by the app (`pw-ui`) and embedded in PDF
//! exports so drawings print in the same type as the screen. SIL Open Font License
//! (`assets/fonts/OFL-IBM-Plex.txt`).
//!
//! Only what a PDF needs is read from the font files: the em size, ascent, descent, cap height,
//! bounding box, and each character's advance width (`cmap` format 4 and `hmtx`).

use std::collections::HashMap;
use std::sync::OnceLock;

pub static PLEX_SANS: &[u8] = include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf");
pub static PLEX_SANS_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf");
pub static PLEX_MONO: &[u8] = include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf");

/// The three faces drawings use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Sans,
    SansSemiBold,
    Mono,
}

impl Face {
    pub const ALL: [Face; 3] = [Face::Sans, Face::SansSemiBold, Face::Mono];

    pub fn bytes(self) -> &'static [u8] {
        match self {
            Face::Sans => PLEX_SANS,
            Face::SansSemiBold => PLEX_SANS_SEMIBOLD,
            Face::Mono => PLEX_MONO,
        }
    }

    /// The PostScript-style name written into PDFs.
    pub fn pdf_name(self) -> &'static str {
        match self {
            Face::Sans => "IBMPlexSans",
            Face::SansSemiBold => "IBMPlexSans-SemiBold",
            Face::Mono => "IBMPlexMono",
        }
    }

    pub fn metrics(self) -> &'static Metrics {
        static CELLS: [OnceLock<Metrics>; 3] = [OnceLock::new(), OnceLock::new(), OnceLock::new()];
        let i = Face::ALL.iter().position(|f| *f == self).unwrap_or(0);
        CELLS[i].get_or_init(|| Metrics::parse(self.bytes()).unwrap_or_default())
    }
}

/// Font metrics in font units, and advance widths in thousandths of an em (as PDF wants them).
#[derive(Clone, Debug, Default)]
pub struct Metrics {
    pub units_per_em: u16,
    pub ascent: i16,
    pub descent: i16,
    pub cap_height: i16,
    pub bbox: [i16; 4],
    advances: Vec<u16>,
    cmap: HashMap<u32, u16>,
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]))
}

fn i16_at(b: &[u8], i: usize) -> Option<i16> {
    u16_at(b, i).map(|v| v as i16)
}

fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes([
        *b.get(i)?,
        *b.get(i + 1)?,
        *b.get(i + 2)?,
        *b.get(i + 3)?,
    ]))
}

impl Metrics {
    /// Reads the tables a PDF needs. `None` for anything that is not a TrueType font.
    pub fn parse(b: &[u8]) -> Option<Metrics> {
        let n = u16_at(b, 4)? as usize;
        let mut tables: HashMap<[u8; 4], usize> = HashMap::new();
        for k in 0..n {
            let r = 12 + 16 * k;
            let tag = [*b.get(r)?, *b.get(r + 1)?, *b.get(r + 2)?, *b.get(r + 3)?];
            tables.insert(tag, u32_at(b, r + 8)? as usize);
        }
        let head = *tables.get(b"head")?;
        let hhea = *tables.get(b"hhea")?;
        let hmtx = *tables.get(b"hmtx")?;
        let maxp = *tables.get(b"maxp")?;
        let cmap = *tables.get(b"cmap")?;
        let upem = u16_at(b, head + 18)?;
        let bbox = [
            i16_at(b, head + 36)?,
            i16_at(b, head + 38)?,
            i16_at(b, head + 40)?,
            i16_at(b, head + 42)?,
        ];
        let ascent = i16_at(b, hhea + 4)?;
        let descent = i16_at(b, hhea + 6)?;
        let n_hmetrics = u16_at(b, hhea + 34)? as usize;
        let n_glyphs = u16_at(b, maxp + 4)? as usize;
        let mut advances = Vec::with_capacity(n_glyphs);
        let mut last = 0;
        for g in 0..n_glyphs {
            if g < n_hmetrics {
                last = u16_at(b, hmtx + 4 * g)?;
            }
            advances.push(last);
        }
        let cap_height = tables
            .get(b"OS/2")
            .and_then(|&o| (u16_at(b, o)? >= 2).then(|| i16_at(b, o + 88)).flatten())
            .unwrap_or(ascent * 7 / 10);
        Some(Metrics {
            units_per_em: upem,
            ascent,
            descent,
            cap_height,
            bbox,
            advances,
            cmap: read_cmap(b, cmap)?,
        })
    }

    /// Advance width of a character in thousandths of an em (0 when the font lacks it).
    pub fn width(&self, c: char) -> u16 {
        let upem = u32::from(self.units_per_em.max(1));
        self.cmap
            .get(&(c as u32))
            .and_then(|&g| self.advances.get(g as usize))
            .map_or(0, |&a| (u32::from(a) * 1000 / upem) as u16)
    }

    pub fn has(&self, c: char) -> bool {
        self.cmap.contains_key(&(c as u32))
    }

    /// A font-unit value in thousandths of an em.
    pub fn em(&self, v: i16) -> i32 {
        i32::from(v) * 1000 / i32::from(self.units_per_em.max(1))
    }
}

/// The Windows Unicode BMP subtable (platform 3, encoding 1, format 4).
fn read_cmap(b: &[u8], cmap: usize) -> Option<HashMap<u32, u16>> {
    let n = u16_at(b, cmap + 2)? as usize;
    let sub = (0..n).find_map(|k| {
        let r = cmap + 4 + 8 * k;
        let (pid, eid) = (u16_at(b, r)?, u16_at(b, r + 2)?);
        let off = cmap + u32_at(b, r + 4)? as usize;
        (pid == 3 && eid == 1 && u16_at(b, off)? == 4).then_some(off)
    })?;
    let segs = u16_at(b, sub + 6)? as usize / 2;
    let ends = sub + 14;
    let starts = ends + 2 * segs + 2;
    let deltas = starts + 2 * segs;
    let ranges = deltas + 2 * segs;
    let mut map = HashMap::new();
    for s in 0..segs {
        let (end, start) = (u16_at(b, ends + 2 * s)?, u16_at(b, starts + 2 * s)?);
        let delta = u16_at(b, deltas + 2 * s)?;
        let ro = u16_at(b, ranges + 2 * s)? as usize;
        if start == 0xFFFF {
            continue;
        }
        for c in start..=end {
            let g = if ro == 0 {
                c.wrapping_add(delta)
            } else {
                let at = ranges + 2 * s + ro + 2 * (c - start) as usize;
                match u16_at(b, at)? {
                    0 => 0,
                    g => g.wrapping_add(delta),
                }
            };
            if g != 0 {
                map.insert(u32::from(c), g);
            }
        }
    }
    Some(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plex_reads_and_mono_is_monospaced() {
        for f in Face::ALL {
            let m = f.metrics();
            assert_eq!(m.units_per_em, 1000, "{f:?}");
            assert!(m.width('M') > 0 && m.has('×') && m.has('²'), "{f:?}");
        }
        let mono = Face::Mono.metrics();
        assert_eq!(mono.width('i'), mono.width('M'));
        assert_eq!(mono.width('0'), 600);
        let sans = Face::Sans.metrics();
        assert!(sans.width('i') < sans.width('M'));
    }
}
