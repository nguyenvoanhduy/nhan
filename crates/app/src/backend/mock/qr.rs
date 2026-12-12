//! Ảnh "mã QR" giả (PNG xám 8-bit, deflate kiểu stored) — chỉ để trang trí màn đăng nhập.

const N: usize = 29;
const QUIET: usize = 2;
const SIZE: usize = N + 2 * QUIET;

/// PNG 33×33 px (1 px / module) — UI phóng to với `image-rendering: pixelated`.
pub(super) fn fake_qr_png(seed: u32) -> Vec<u8> {
    let mut grid = [[false; N]; N];
    let mut x = 0x9E37_79B9u32 ^ seed.wrapping_mul(0x85EB_CA6B);
    for row in grid.iter_mut() {
        for cell in row.iter_mut() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *cell = x & 1 == 1;
        }
    }
    for (i, row) in grid.iter_mut().enumerate() {
        row[6] = i % 2 == 0;
    }
    for (i, cell) in grid[6].iter_mut().enumerate() {
        *cell = i % 2 == 0;
    }
    // Ba ô định vị (kèm viền trắng ngăn cách).
    for (fr, fc) in [(0usize, 0usize), (0, N - 7), (N - 7, 0)] {
        for dr in -1i32..8 {
            for dc in -1i32..8 {
                let (r, c) = (fr as i32 + dr, fc as i32 + dc);
                if r < 0 || c < 0 || r >= N as i32 || c >= N as i32 {
                    continue;
                }
                let inside = (0..7).contains(&dr) && (0..7).contains(&dc);
                let ring = (dr - 3).abs().max((dc - 3).abs());
                grid[r as usize][c as usize] = inside && ring != 2;
            }
        }
    }
    // Ô căn chỉnh.
    for r in 0..5i32 {
        for c in 0..5i32 {
            grid[20 + r as usize][20 + c as usize] = (r - 2).abs().max((c - 2).abs()) != 1;
        }
    }

    let mut raw = Vec::with_capacity(SIZE * (SIZE + 1));
    for r in 0..SIZE {
        raw.push(0); // filter: none
        for c in 0..SIZE {
            let inside = (QUIET..QUIET + N).contains(&r) && (QUIET..QUIET + N).contains(&c);
            let dark = inside && grid[r - QUIET][c - QUIET];
            raw.push(if dark { 0x1b } else { 0xff });
        }
    }
    png_gray(SIZE as u32, SIZE as u32, &raw)
}

fn png_gray(w: u32, h: u32, raw: &[u8]) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 0, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);

    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(0xffff).collect();
    for (i, block) in blocks.iter().enumerate() {
        let len = block.len() as u16;
        z.push(u8::from(i + 1 == blocks.len()));
        z.extend(len.to_le_bytes());
        z.extend((!len).to_le_bytes());
        z.extend_from_slice(block);
    }
    z.extend(adler32(raw).to_be_bytes());
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend(crc.to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_and_png_header() {
        assert_eq!(crc32(b"IEND"), 0xae42_6082);
        let png = fake_qr_png(1);
        assert_eq!(&png[1..4], b"PNG");
    }
}
