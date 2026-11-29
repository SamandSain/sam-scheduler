//! Thumbnails for the standard Images Manager. The standard behaviour draws each stored image small in
//! the Thumbnail column. SAM carries no image library, so this reads the two formats it can decode safely with no
//! dependency: PNG (8 bits per channel, not interlaced: grey, grey with alpha, RGB, RGBA and palette) through its own
//! inflate, and uncompressed 24- and 32-bit BMP. Anything else (JPEG, GIF, TIFF, other PNG kinds) keeps the
//! kind-and-size text. The picture is only shown; the stored bytes never change.
use eframe::egui;

/// The largest image read (pixels), so a huge file cannot take the memory of a thumbnail.
const MAX_PIXELS: usize = 4096 * 4096;

/// The image as a thumbnail at most `edge` pixels wide and high, or None when SAM cannot read it.
pub(crate) fn thumbnail(bytes: &[u8], edge: usize) -> Option<egui::ColorImage> {
    let (width, height, rgba) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(bytes)?
    } else if bytes.starts_with(b"BM") {
        bmp(bytes)?
    } else {
        return None;
    };
    Some(scaled(width, height, &rgba, edge))
}

/// Nearest-neighbour scaling into an `edge` box, keeping the aspect.
fn scaled(width: usize, height: usize, rgba: &[u8], edge: usize) -> egui::ColorImage {
    let scale = (edge as f32 / width.max(height) as f32).min(1.0);
    let (w, h) = (((width as f32 * scale).round() as usize).max(1), ((height as f32 * scale).round() as usize).max(1));
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let sy = (y * height / h).min(height - 1);
        for x in 0..w {
            let sx = (x * width / w).min(width - 1);
            let at = (sy * width + sx) * 4;
            out.extend_from_slice(&rgba[at..at + 4]);
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([w, h], &out)
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn le32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn le16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

/// PNG to RGBA: 8-bit grey (0), RGB (2), palette (3), grey and alpha (4), RGBA (6); no interlace.
fn png(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let mut at = 8;
    let (mut width, mut height, mut kind) = (0usize, 0usize, 0u8);
    let (mut palette, mut alpha, mut data) = (Vec::new(), Vec::new(), Vec::new());
    while at + 8 <= bytes.len() {
        let length = be32(bytes, at)? as usize;
        let name = bytes.get(at + 4..at + 8)?;
        let body = bytes.get(at + 8..at + 8 + length)?;
        match name {
            b"IHDR" => {
                width = be32(body, 0)? as usize;
                height = be32(body, 4)? as usize;
                let (depth, color, interlace) = (*body.get(8)?, *body.get(9)?, *body.get(12)?);
                if depth != 8 || interlace != 0 || ![0, 2, 3, 4, 6].contains(&color) {
                    return None;
                }
                kind = color;
            }
            b"PLTE" => palette = body.to_vec(),
            b"tRNS" => alpha = body.to_vec(),
            b"IDAT" => data.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        at += 12 + length;
    }
    if width == 0 || height == 0 || width.checked_mul(height)? > MAX_PIXELS {
        return None;
    }
    let channels = match kind { 0 => 1, 2 => 3, 3 => 1, 4 => 2, _ => 4 };
    let stride = width * channels;
    let raw = zlib(&data, (stride + 1) * height)?;
    if raw.len() < (stride + 1) * height {
        return None;
    }
    // Undo each row's filter (None, Sub, Up, Average, Paeth).
    let mut pixels = vec![0u8; stride * height];
    for y in 0..height {
        let filter = raw[y * (stride + 1)];
        let line = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        for x in 0..stride {
            let a = if x >= channels { pixels[y * stride + x - channels] } else { 0 };
            let b = if y > 0 { pixels[(y - 1) * stride + x] } else { 0 };
            let c = if x >= channels && y > 0 { pixels[(y - 1) * stride + x - channels] } else { 0 };
            let predicted = match filter {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => {
                    let p = i16::from(a) + i16::from(b) - i16::from(c);
                    let (pa, pb, pc) = ((p - i16::from(a)).abs(), (p - i16::from(b)).abs(), (p - i16::from(c)).abs());
                    if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c }
                }
                _ => return None,
            };
            pixels[y * stride + x] = line[x].wrapping_add(predicted);
        }
    }
    let mut rgba = Vec::with_capacity(width * height * 4);
    for p in pixels.chunks(channels) {
        match kind {
            0 => rgba.extend_from_slice(&[p[0], p[0], p[0], 255]),
            2 => rgba.extend_from_slice(&[p[0], p[1], p[2], 255]),
            3 => {
                let i = usize::from(p[0]);
                let color = palette.get(i * 3..i * 3 + 3)?;
                rgba.extend_from_slice(&[color[0], color[1], color[2], alpha.get(i).copied().unwrap_or(255)]);
            }
            4 => rgba.extend_from_slice(&[p[0], p[0], p[0], p[1]]),
            _ => rgba.extend_from_slice(&p[..4]),
        }
    }
    Some((width, height, rgba))
}

/// Uncompressed 24- and 32-bit BMP to RGBA (rows bottom-up unless the height is negative).
fn bmp(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let offset = le32(bytes, 10)? as usize;
    let width = le32(bytes, 18)? as i32;
    let height = le32(bytes, 22)? as i32;
    let bits = le16(bytes, 28)?;
    let compression = le32(bytes, 30)?;
    if width <= 0 || height == 0 || !matches!(bits, 24 | 32) || !(compression == 0 || (compression == 3 && bits == 32)) {
        return None;
    }
    let (w, h) = (width as usize, height.unsigned_abs() as usize);
    if w.checked_mul(h)? > MAX_PIXELS {
        return None;
    }
    let step = usize::from(bits / 8);
    let row = (w * step).div_ceil(4) * 4;
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let source = if height > 0 { h - 1 - y } else { y };
        let line = bytes.get(offset + source * row..offset + source * row + w * step)?;
        for p in line.chunks(step) {
            rgba.extend_from_slice(&[p[2], p[1], p[0], if step == 4 && compression == 0 { 255 } else { *p.get(3).unwrap_or(&255) }]);
        }
    }
    Some((w, h, rgba))
}

/// A zlib stream's inflated bytes, at most `limit`.
fn zlib(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let (cmf, flg) = (*data.first()?, *data.get(1)?);
    if cmf & 0x0f != 8 || (u16::from(cmf) << 8 | u16::from(flg)) % 31 != 0 || flg & 0x20 != 0 {
        return None;
    }
    inflate(&data[2..], limit)
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    buffer: u32,
    count: u32,
}

impl Bits<'_> {
    fn bits(&mut self, need: u32) -> Option<u32> {
        while self.count < need {
            let byte = *self.data.get(self.pos)?;
            self.pos += 1;
            self.buffer |= u32::from(byte) << self.count;
            self.count += 8;
        }
        let value = self.buffer & ((1u32 << need) - 1);
        self.buffer >>= need;
        self.count -= need;
        Some(value)
    }
}

/// Canonical Huffman codes (RFC 1951 3.2.2): how many codes of each length, and the symbols in code order.
struct Huffman {
    count: [u16; 16],
    symbol: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Self {
        let mut count = [0u16; 16];
        for &l in lengths {
            count[usize::from(l)] += 1;
        }
        count[0] = 0;
        let mut offsets = [0u16; 16];
        for len in 1..16 {
            offsets[len] = offsets[len - 1] + count[len - 1];
        }
        let mut symbol = vec![0u16; lengths.len()];
        for (s, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbol[usize::from(offsets[usize::from(l)])] = s as u16;
                offsets[usize::from(l)] += 1;
            }
        }
        Self { count, symbol }
    }

    fn decode(&self, bits: &mut Bits<'_>) -> Option<u16> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= bits.bits(1)? as i32;
            let count = i32::from(self.count[len]);
            if code - count < first {
                return self.symbol.get((index + code - first) as usize).copied();
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
}

const LENGTH_BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LENGTH_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DIST_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

/// Raw DEFLATE (RFC 1951): stored, fixed and dynamic blocks, stopping at `limit` bytes.
fn inflate(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let mut bits = Bits { data, pos: 0, buffer: 0, count: 0 };
    let mut out: Vec<u8> = Vec::new();
    loop {
        let last = bits.bits(1)? == 1;
        match bits.bits(2)? {
            0 => {
                // Stored: whole bytes after the header bits. Whole bytes already fetched into the buffer are read again.
                bits.pos -= (bits.count / 8) as usize;
                bits.buffer = 0;
                bits.count = 0;
                let len = usize::from(u16::from_le_bytes(data.get(bits.pos..bits.pos + 2)?.try_into().ok()?));
                bits.pos += 4;
                out.extend_from_slice(data.get(bits.pos..bits.pos + len)?);
                bits.pos += len;
            }
            kind @ (1 | 2) => {
                let (literals, distances) = if kind == 1 {
                    let mut l = [8u8; 288];
                    l[144..256].fill(9);
                    l[256..280].fill(7);
                    (Huffman::new(&l), Huffman::new(&[5u8; 30]))
                } else {
                    let (nlen, ndist, ncode) = (bits.bits(5)? as usize + 257, bits.bits(5)? as usize + 1, bits.bits(4)? as usize + 4);
                    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
                    let mut code_lengths = [0u8; 19];
                    for &i in ORDER.iter().take(ncode) {
                        code_lengths[i] = bits.bits(3)? as u8;
                    }
                    let codes = Huffman::new(&code_lengths);
                    let mut lengths = Vec::with_capacity(nlen + ndist);
                    while lengths.len() < nlen + ndist {
                        match codes.decode(&mut bits)? {
                            s @ 0..=15 => lengths.push(s as u8),
                            16 => {
                                let previous = *lengths.last()?;
                                for _ in 0..3 + bits.bits(2)? { lengths.push(previous); }
                            }
                            17 => for _ in 0..3 + bits.bits(3)? { lengths.push(0); },
                            _ => for _ in 0..11 + bits.bits(7)? { lengths.push(0); },
                        }
                    }
                    if lengths.len() != nlen + ndist {
                        return None;
                    }
                    (Huffman::new(&lengths[..nlen]), Huffman::new(&lengths[nlen..]))
                };
                loop {
                    let symbol = literals.decode(&mut bits)?;
                    if symbol < 256 {
                        out.push(symbol as u8);
                    } else if symbol == 256 {
                        break;
                    } else {
                        let i = usize::from(symbol - 257);
                        let length = usize::from(*LENGTH_BASE.get(i)?) + bits.bits(u32::from(LENGTH_EXTRA[i]))? as usize;
                        let d = usize::from(distances.decode(&mut bits)?);
                        let distance = usize::from(*DIST_BASE.get(d)?) + bits.bits(u32::from(DIST_EXTRA[d]))? as usize;
                        if distance > out.len() {
                            return None;
                        }
                        for _ in 0..length {
                            out.push(out[out.len() - distance]);
                        }
                    }
                    if out.len() > limit {
                        return None;
                    }
                }
            }
            _ => return None,
        }
        if out.len() > limit {
            return None;
        }
        if last {
            return Some(out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inflate_reads_fixed_and_stored_blocks() {
        // zlib's compression of "hello" (a fixed-Huffman block).
        assert_eq!(zlib(&[0x78, 0x9c, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x07, 0x00, 0x06, 0x2c, 0x02, 0x15], 100).unwrap(), b"hello");
        // A stored block.
        assert_eq!(inflate(&[0x01, 0x03, 0x00, 0xfc, 0xff, b'a', b'b', b'c'], 100).unwrap(), b"abc");
        assert!(inflate(&[0x07], 10).is_none(), "block type 3 is invalid");
    }

    fn png_of(width: u32, height: u32, color: u8, rows: &[u8]) -> Vec<u8> {
        let chunk = |name: &[u8], body: &[u8]| {
            let mut c = (body.len() as u32).to_be_bytes().to_vec();
            c.extend_from_slice(name);
            c.extend_from_slice(body);
            c.extend_from_slice(&[0, 0, 0, 0]); // CRC: not checked by the reader
            c
        };
        let mut ihdr = width.to_be_bytes().to_vec();
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, color, 0, 0, 0]);
        let mut idat = vec![0x78, 0x01, 0x01];
        idat.extend_from_slice(&(rows.len() as u16).to_le_bytes());
        idat.extend_from_slice(&(!(rows.len() as u16)).to_le_bytes());
        idat.extend_from_slice(rows);
        idat.extend_from_slice(&[0, 0, 0, 0]);
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend(chunk(b"IHDR", &ihdr));
        png.extend(chunk(b"IDAT", &idat));
        png.extend(chunk(b"IEND", &[]));
        png
    }

    #[test]
    fn a_png_and_a_bmp_become_thumbnails() {
        // 2x2 RGB, the second row with the Up filter.
        let rows = [0, 255, 0, 0, 0, 255, 0, 2, 0, 0, 0, 0, 0, 0];
        let image = thumbnail(&png_of(2, 2, 2, &rows), 48).expect("a PNG thumbnail");
        assert_eq!(image.size, [2, 2]);
        assert_eq!(image.pixels[0], egui::Color32::from_rgb(255, 0, 0));
        assert_eq!(image.pixels[2], egui::Color32::from_rgb(255, 0, 0), "Up adds the row above");
        // 1x1 24-bit BMP, blue.
        let mut bmp = b"BM".to_vec();
        bmp.extend_from_slice(&[0; 8]);
        bmp.extend_from_slice(&54u32.to_le_bytes());
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&1i32.to_le_bytes());
        bmp.extend_from_slice(&1i32.to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes());
        bmp.extend_from_slice(&24u16.to_le_bytes());
        bmp.extend_from_slice(&[0; 24]);
        bmp.extend_from_slice(&[255, 0, 0, 0]);
        assert_eq!(thumbnail(&bmp, 48).expect("a BMP thumbnail").pixels[0], egui::Color32::from_rgb(0, 0, 255));
        // A larger picture fits the box; a JPEG keeps its text.
        assert!(thumbnail(b"\xff\xd8\xff\xe0", 48).is_none());
        let wide = png_of(4, 1, 0, &[0, 1, 2, 3, 4]);
        assert_eq!(thumbnail(&wide, 2).unwrap().size, [2, 1]);
    }
}
