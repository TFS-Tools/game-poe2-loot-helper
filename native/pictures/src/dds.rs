//! Pictures from the game files (DDS): items are uncompressed, gem icons BC1, parts of the interface BC7.
use crate::{u32_at, Picture, Result};

const HEADER: usize = 148; // DDS header with DX10 part
const DXGI_RGBA8: u32 = 28;
const DXGI_BC1: u32 = 71;
const DXGI_BC7: u32 = 98;

pub fn decode(dds: &[u8], path: &str) -> Result<Picture> {
    let unknown = || format!("{path}: unknown picture format");
    let number = |at| u32_at(dds, at).ok_or_else(unknown);
    if dds.len() < HEADER || !dds.starts_with(b"DDS ") || &dds[84..88] != b"DX10" {
        return Err(unknown());
    }
    let (height, width, format) = (number(12)?, number(16)?, number(128)?);
    let (w, h) = (u64::from(width), u64::from(height));
    let size = match format {
        DXGI_RGBA8 => (w * h).checked_mul(4),
        DXGI_BC1 => (w.div_ceil(4) * h.div_ceil(4)).checked_mul(8),
        DXGI_BC7 => (w.div_ceil(4) * h.div_ceil(4)).checked_mul(16),
        _ => return Err(unknown()),
    };
    let data = &dds[HEADER..];
    let size = size.filter(|&s| s > 0 && s <= data.len() as u64).ok_or_else(|| format!("{path}: wrong picture size"))?;
    let data = &data[..size as usize];
    let (w, h) = (width as usize, height as usize);
    let rgba = match format {
        DXGI_BC1 => decode_bc1(data, w, h),
        DXGI_BC7 => decode_bc7(data, w, h),
        _ => data.to_vec(),
    };
    let picture = Picture { width, height, rgba };
    // Flasks: front, back and liquid lie next to each other.
    Ok(if path.to_lowercase().contains("/flasks/") && width > height && width >= 3 { stack_flask(&picture) } else { picture })
}

/// Decodes BC7: blocks of 4 × 4 pixels, 16 bytes each.
fn decode_bc7(data: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut out = vec![0; width * height * 4];
    for (i, block) in data.as_chunks::<16>().0.iter().enumerate() {
        let (left, top) = (i % width.div_ceil(4) * 4, i / width.div_ceil(4) * 4);
        let mut pixels = [0; 64];
        bcdec_rs::bc7(block, &mut pixels, 16);
        for y in top..(top + 4).min(height) {
            let n = (width - left).min(4) * 4;
            out[(y * width + left) * 4..][..n].copy_from_slice(&pixels[(y - top) * 16..][..n]);
        }
    }
    out
}

/// Decodes BC1 (DXT1): blocks of 4 × 4 pixels, each with two colours and 2 bits per pixel.
fn decode_bc1(data: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut out = vec![0; width * height * 4];
    let rgb = |c: u16| {
        let (r, g, b) = (c >> 11, (c >> 5) & 63, c & 31);
        [(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2), 255]
    };
    for (i, block) in data.as_chunks::<8>().0.iter().enumerate() {
        let (left, top) = (i % width.div_ceil(4) * 4, i / width.div_ceil(4) * 4);
        let (c0, c1) = (u16::from_le_bytes([block[0], block[1]]), u16::from_le_bytes([block[2], block[3]]));
        let (a, b) = (rgb(c0), rgb(c1));
        let mix = |wa, wb| std::array::from_fn(|i| (a[i] * wa + b[i] * wb + (wa + wb) / 2) / (wa + wb));
        // c0 <= c1: one middle colour, and index 3 is transparent.
        let colors: [[u16; 4]; 4] = if c0 > c1 { [a, b, mix(2, 1), mix(1, 2)] } else { [a, b, mix(1, 1), [0; 4]] };
        for p in 0..16 {
            let (x, y) = (left + p % 4, top + p / 4);
            if x < width && y < height {
                let color = colors[usize::from(block[4 + p / 4] >> (p % 4 * 2) & 3)];
                out[(y * width + x) * 4..][..4].copy_from_slice(&color.map(|c| c as u8));
            }
        }
    }
    out
}

/// Puts the three parts on top of each other: back, liquid, front.
fn stack_flask(flask: &Picture) -> Picture {
    let (width, w) = (flask.width as usize, flask.width as usize / 3);
    let mut out = vec![0u8; w * flask.height as usize * 4];
    for layer in [1, 2, 0] {
        for (row, below) in flask.rgba.chunks_exact(width * 4).zip(out.chunks_exact_mut(w * 4)) {
            for (s, d) in row[layer * w * 4..].as_chunks::<4>().0.iter().zip(below.as_chunks_mut::<4>().0) {
                let a = f64::from(s[3]) / 255.0;
                let under = f64::from(d[3]) / 255.0 * (1.0 - a);
                let total = a + under;
                if total > 0.0 {
                    for c in 0..3 {
                        d[c] = ((f64::from(s[c]) * a + f64::from(d[c]) * under) / total).round() as u8;
                    }
                    d[3] = (total * 255.0).round() as u8;
                }
            }
        }
    }
    Picture { width: w as u32, height: flask.height, rgba: out }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// DDS as the game stores it (148-byte header).
    pub fn dds(width: u32, height: u32, data: &[u8], format: u32) -> Vec<u8> {
        let mut b = vec![0; HEADER];
        b[..4].copy_from_slice(b"DDS ");
        b[84..88].copy_from_slice(b"DX10");
        for (at, n) in [(4, 124), (12, height), (16, width), (128, format)] {
            b[at..at + 4].copy_from_slice(&n.to_le_bytes());
        }
        b.extend_from_slice(data);
        b
    }

    #[test]
    fn reads_an_uncompressed_picture() {
        let px = [[255, 0, 0, 255], [0, 255, 0, 128], [0, 0, 255, 0], [9, 8, 7, 6]].concat();
        assert_eq!(decode(&dds(2, 2, &px, 28), "Art/2DItems/Belts/B.dds").unwrap(), Picture { width: 2, height: 2, rgba: px });
    }

    #[test]
    fn puts_the_three_flask_layers_on_top_of_each_other() {
        let front = [[10, 20, 30, 255], [0, 0, 0, 0]];
        let back = [[1, 1, 1, 255], [100, 100, 100, 255]];
        let liquid = [[200, 0, 0, 255], [200, 0, 0, 0]];
        let row = [front, back, liquid].concat().concat();
        assert_eq!(decode(&dds(6, 1, &row, 28), "Art/2DItems/Flasks/F.dds").unwrap(), Picture { width: 2, height: 1, rgba: [front[0], back[1]].concat() });
    }

    #[test]
    fn refuses_unknown_formats_and_cut_off_files() {
        assert!(decode(&dds(1, 1, &[0; 4], 200), "x").unwrap_err().contains("format"));
        assert!(decode(&dds(4, 4, &[0; 4], 98), "x").is_err()); // BC7, a block has 16 bytes
        assert!(decode(&dds(4, 4, &[0; 12], 28), "x").unwrap_err().contains("size"));
        assert!(decode(&dds(0, 4, &[0; 12], 28), "x").unwrap_err().contains("size"));
        assert!(decode(&dds(u32::MAX, u32::MAX, &[0; 12], 28), "x").unwrap_err().contains("size"));
        assert!(decode(&dds(u32::MAX, u32::MAX, &[0; 12], 71), "x").unwrap_err().contains("size"));
        assert!(decode(b"DDS ", "x").unwrap_err().contains("format"));
    }

    #[test]
    fn decodes_bc1_icons_with_and_without_transparency() {
        // The first four pixels use the colours 0, 1, 2, 3.
        let icon = |c0: u16, c1: u16| {
            let block = [&c0.to_le_bytes()[..], &c1.to_le_bytes(), &[0b1110_0100, 0, 0, 0]].concat();
            decode(&dds(4, 4, &block, 71), "icon.dds").unwrap().rgba[..16].to_vec()
        };
        assert_eq!(icon(0xf800, 0x001f), [[255, 0, 0, 255], [0, 0, 255, 255], [170, 0, 85, 255], [85, 0, 170, 255]].concat());
        assert_eq!(icon(0x001f, 0xf800), [[0, 0, 255, 255], [255, 0, 0, 255], [128, 0, 128, 255], [0, 0, 0, 0]].concat());
    }

    #[test]
    fn decodes_a_bc1_icon_whose_size_is_no_multiple_of_four() {
        let picture = decode(&dds(5, 2, &[0; 16], 71), "icon.dds").unwrap();
        assert_eq!((picture.width, picture.height, picture.rgba), (5, 2, [0, 0, 0, 255].repeat(10)));
    }
}
