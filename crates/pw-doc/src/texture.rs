//! Textures you supply: a photo or scan of a board, worktop, floor or fabric, stored in the design
//! as a data URL (`data:image/png;base64,…` or JPEG) so a `.planwright` file carries its own
//! pictures, on the desktop and in the browser alike. One tile of the picture covers `size` mm.
//!
//! Decoding is cached by content, so checking and drawing the design on every edit does not
//! decode the same picture again.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use pw_geom::Mm;

/// The largest picture side accepted, in pixels, and the largest stored text (8 MiB).
pub const MAX_SIDE: u32 = 4096;
pub const MAX_DATA_URL: usize = 8 * 1024 * 1024;
/// A tile is between 10 mm and 10 m on each side.
pub const TILE_RANGE: (Mm, Mm) = (10, 10_000);

/// A texture on a material.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextureDef {
    /// `data:image/png;base64,…` or `data:image/jpeg;base64,…`.
    pub image: String,
    /// How much of the surface one copy of the picture covers: width and height in mm.
    pub size: [Mm; 2],
}

/// A decoded picture: 8-bit sRGB RGBA, rows top to bottom.
#[derive(Debug, PartialEq, Eq)]
pub struct Decoded {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Decoded {
    /// The average colour, for drawings and anywhere one colour has to stand for the picture.
    pub fn average(&self) -> [u8; 3] {
        let mut acc = [0u64; 3];
        let n = (self.rgba.len() / 4).max(1) as u64;
        for px in self.rgba.as_chunks::<4>().0 {
            for k in 0..3 {
                acc[k] += u64::from(px[k]);
            }
        }
        acc.map(|c| (c / n) as u8)
    }
}

fn b64_value(c: u8) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

/// Standard or URL-safe base64, padding and whitespace ignored.
pub fn base64_decode(s: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &c in s.as_bytes() {
        if c == b'=' || c.is_ascii_whitespace() {
            continue;
        }
        let v = b64_value(c)
            .ok_or_else(|| format!("the picture's text has a stray character {:?}", c as char))?;
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Ok(out)
}

pub fn base64_encode(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(A[((n >> (18 - 6 * k)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A data URL for picture bytes (PNG or JPEG, recognised by their first bytes).
pub fn data_url(bytes: &[u8]) -> Result<String, String> {
    let mime = sniff(bytes).ok_or("only PNG and JPEG pictures can be used as textures")?;
    Ok(format!("data:{mime};base64,{}", base64_encode(bytes)))
}

fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else {
        None
    }
}

fn decode_bytes(bytes: &[u8]) -> Result<Decoded, String> {
    match sniff(bytes) {
        Some("image/png") => decode_png(bytes),
        Some(_) => decode_jpeg(bytes),
        None => Err("only PNG and JPEG pictures can be used as textures".into()),
    }
}

fn decode_png(bytes: &[u8]) -> Result<Decoded, String> {
    let bad = |e: png::DecodingError| format!("the PNG could not be read: {e}");
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().map_err(bad)?;
    let (w, h) = (reader.info().width, reader.info().height);
    check_side(w, h)?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("the PNG is too large")?];
    let info = reader.next_frame(&mut buf).map_err(bad)?;
    let px = (w * h) as usize;
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf[..px * 4].to_vec(),
        png::ColorType::Rgb => buf[..px * 3]
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        png::ColorType::Grayscale => buf[..px].iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf[..px * 2]
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[0], c[0], c[1]])
            .collect(),
        png::ColorType::Indexed => return Err("the PNG's palette could not be expanded".into()),
    };
    Ok(Decoded {
        width: w,
        height: h,
        rgba,
    })
}

fn decode_jpeg(bytes: &[u8]) -> Result<Decoded, String> {
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    let opts = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGBA)
        .set_max_width(MAX_SIDE as usize)
        .set_max_height(MAX_SIDE as usize);
    let mut dec = zune_jpeg::JpegDecoder::new_with_options(std::io::Cursor::new(bytes), opts);
    let rgba = dec
        .decode()
        .map_err(|e| format!("the JPEG could not be read: {e:?}"))?;
    let info = dec.info().ok_or("the JPEG has no size")?;
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    check_side(w, h)?;
    if rgba.len() != (w * h * 4) as usize {
        return Err("the JPEG decoded to an unexpected size".into());
    }
    Ok(Decoded {
        width: w,
        height: h,
        rgba,
    })
}

fn check_side(w: u32, h: u32) -> Result<(), String> {
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return Err(format!(
            "pictures can be at most {MAX_SIDE} × {MAX_SIDE} pixels; this one is {w} × {h}"
        ));
    }
    Ok(())
}

/// Decodes a texture's data URL (or bare base64), using the cache.
pub fn decode(image: &str) -> Result<Arc<Decoded>, String> {
    if image.len() > MAX_DATA_URL {
        return Err(format!(
            "the picture is over {} MB; use a smaller one",
            MAX_DATA_URL / (1024 * 1024)
        ));
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    image.hash(&mut h);
    let key = h.finish();
    static CACHE: OnceLock<Mutex<HashMap<u64, Arc<Decoded>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(hit) = cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
        return Ok(hit);
    }
    let b64 = match image.split_once(',') {
        Some((head, rest)) if head.starts_with("data:") => rest,
        _ => image,
    };
    let decoded = Arc::new(decode_bytes(&base64_decode(b64)?)?);
    if let Ok(mut c) = cache.lock() {
        if c.len() >= 32 {
            c.clear();
        }
        c.insert(key, decoded.clone());
    }
    Ok(decoded)
}

/// Why a texture is not usable, if it is not.
pub fn problem(t: &TextureDef) -> Option<String> {
    let (lo, hi) = TILE_RANGE;
    if t.size.iter().any(|&s| !(lo..=hi).contains(&s)) {
        return Some(format!(
            "a texture tile is {lo}–{hi} mm on each side, not {} × {}",
            t.size[0], t.size[1]
        ));
    }
    decode(&t.image).err()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2 × 1 PNG: one red pixel, one blue.
    fn tiny_png() -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 2, 1);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[255, 0, 0, 0, 0, 255]).unwrap();
        }
        out
    }

    #[test]
    fn base64_round_trips() {
        for data in [&b""[..], b"a", b"ab", b"abc", b"abcd", &[0, 255, 128, 7, 9]] {
            assert_eq!(base64_decode(&base64_encode(data)).unwrap(), data);
        }
        assert_eq!(base64_encode(b"Man"), "TWFu");
    }

    #[test]
    fn a_png_data_url_decodes_to_its_pixels() {
        let url = data_url(&tiny_png()).unwrap();
        assert!(url.starts_with("data:image/png;base64,"));
        let d = decode(&url).unwrap();
        assert_eq!((d.width, d.height), (2, 1));
        assert_eq!(d.rgba, vec![255, 0, 0, 255, 0, 0, 255, 255]);
        assert_eq!(d.average(), [127, 0, 127]);
    }

    #[test]
    fn anything_else_is_refused_with_a_reason() {
        assert!(data_url(b"GIF89a").is_err());
        assert!(decode("data:image/png;base64,iVBORw0KGgo=").is_err());
        let t = TextureDef {
            image: data_url(&tiny_png()).unwrap(),
            size: [5, 600],
        };
        assert!(problem(&t).unwrap().contains("10"));
    }
}
