//! 跨平台流式 PNG 解码 + PICA200 8×8 Morton Z-Order RGBA4444 编解码器
//!
//! 特点：
//! 1. 非隔行 PNG 走 `reader.next_row()` 逐行流式解码（峰值内存 < 16 KB）；
//! 2. 隔行扫描（Adam7 Interlaced）PNG 自动安全回退 `reader.next_frame()`（带 1024×1024 安全上限防 OOM）；
//! 3. 纯整数圆形裁切 + 1:1 居中 cover 裁切，直接输出 8 KB Morton4 字节；
//! 4. 提供 `morton4_to_rgba8` 反向解码器，方便 PC 本地双屏仿真 1:1 还原 3DS 显存画面！

use std::io::Cursor;

pub const TEX_DIM: usize = 64;
pub const MORTON4_BYTES: usize = TEX_DIM * TEX_DIM * 2;
const MAX_PNG_DIM: usize = 2048;
const MAX_INTERLACED_DIM: usize = 1024;

pub fn cache_key_hash(url: &str, circle_mask: bool) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in url.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash ^= if circle_mask { 0xA5 } else { 0x5A };
    hash = hash.wrapping_mul(0x100000001b3);
    format!("{hash:016x}")
}

#[inline(always)]
pub fn morton_index(x: usize, y: usize) -> usize {
    ((y & 1) << 1)
        | (x & 1)
        | (((y >> 1) & 1) << 3)
        | (((x >> 1) & 1) << 2)
        | (((y >> 2) & 1) << 5)
        | (((x >> 2) & 1) << 4)
}

#[inline]
fn sample_row_pixel(row_bytes: &[u8], sx: usize, color_type: png::ColorType) -> [u8; 4] {
    match color_type {
        png::ColorType::Rgba => {
            let p = sx * 4;
            if p + 3 < row_bytes.len() {
                [row_bytes[p], row_bytes[p + 1], row_bytes[p + 2], row_bytes[p + 3]]
            } else {
                [0, 0, 0, 255]
            }
        }
        png::ColorType::Rgb => {
            let p = sx * 3;
            if p + 2 < row_bytes.len() {
                [row_bytes[p], row_bytes[p + 1], row_bytes[p + 2], 255]
            } else {
                [0, 0, 0, 255]
            }
        }
        png::ColorType::GrayscaleAlpha => {
            let p = sx * 2;
            if p + 1 < row_bytes.len() {
                [row_bytes[p], row_bytes[p], row_bytes[p], row_bytes[p + 1]]
            } else {
                [0, 0, 0, 255]
            }
        }
        png::ColorType::Grayscale => {
            let v = *row_bytes.get(sx).unwrap_or(&0);
            [v, v, v, 255]
        }
        _ => [0, 0, 0, 255],
    }
}

#[inline]
fn write_morton_pixel(out: &mut [u8], dx: usize, dy: usize, mut px: [u8; 4], circle_mask: bool) {
    if circle_mask {
        let ix = (dx as i32) * 2 - 63;
        let iy = (dy as i32) * 2 - 63;
        let dist2 = ix * ix + iy * iy;
        if dist2 > 3844 {
            px[3] = 0;
        } else if dist2 > 3481 {
            px[3] >>= 1;
        }
    }
    let r = ((px[0] >> 4) & 0xF) as u16;
    let g = ((px[1] >> 4) & 0xF) as u16;
    let b = ((px[2] >> 4) & 0xF) as u16;
    let a = ((px[3] >> 4) & 0xF) as u16;
    let rgba4 = (r << 12) | (g << 8) | (b << 4) | a;

    let tiles_x = TEX_DIM / 8;
    let tx = dx / 8;
    let ty = dy / 8;
    let lx = dx % 8;
    let ly = dy % 8;
    let byte_off = ((ty * tiles_x + tx) * 64 + morton_index(lx, ly)) * 2;
    let le = rgba4.to_le_bytes();
    out[byte_off] = le[0];
    out[byte_off + 1] = le[1];
}

/// 将任意合法 PNG（兼容普通流式与隔行扫描 Adam7）解码为 8 KB PICA200 Morton4
pub fn decode_png_to_morton4(png_bytes: &[u8], circle_mask: bool) -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    let src_w = info.width as usize;
    let src_h = info.height as usize;
    let interlaced = info.interlaced;
    if src_w == 0 || src_h == 0 || src_w > MAX_PNG_DIM || src_h > MAX_PNG_DIM {
        return None;
    }
    let color_type = reader.output_color_type().0;

    let (crop_x, crop_y, crop_w, crop_h) = if circle_mask && src_w != src_h {
        let side = src_w.min(src_h);
        ((src_w - side) / 2, (src_h - side) / 2, side, side)
    } else {
        (0, 0, src_w, src_h)
    };

    let mut out = vec![0u8; MORTON4_BYTES];

    if interlaced {
        // 隔行扫描 PNG 无法用 next_row 单次顺序读取，安全回退整帧解码
        if src_w > MAX_INTERLACED_DIM || src_h > MAX_INTERLACED_DIM {
            return None;
        }
        let mut frame = vec![0u8; reader.output_buffer_size()];
        let out_info = reader.next_frame(&mut frame).ok()?;
        let row_stride = out_info.line_size;
        for dy in 0..TEX_DIM {
            let sy = crop_y + (dy * crop_h) / TEX_DIM;
            let row_start = sy * row_stride;
            let row_end = (row_start + row_stride).min(frame.len());
            let row_bytes = &frame[row_start..row_end];
            for dx in 0..TEX_DIM {
                let sx = crop_x + (dx * crop_w) / TEX_DIM;
                let px = sample_row_pixel(row_bytes, sx, color_type);
                write_morton_pixel(&mut out, dx, dy, px, circle_mask);
            }
        }
        return Some(out);
    }

    let mut target_sy = [0usize; TEX_DIM];
    for dy in 0..TEX_DIM {
        target_sy[dy] = crop_y + (dy * crop_h) / TEX_DIM;
    }

    let mut next_dy = 0usize;
    let mut sy = 0usize;
    while next_dy < TEX_DIM {
        let row = match reader.next_row().ok()? {
            Some(r) => r,
            None => break,
        };
        let row_bytes = row.data();
        while next_dy < TEX_DIM && target_sy[next_dy] == sy {
            let dy = next_dy;
            for dx in 0..TEX_DIM {
                let sx = crop_x + (dx * crop_w) / TEX_DIM;
                let px = sample_row_pixel(row_bytes, sx, color_type);
                write_morton_pixel(&mut out, dx, dy, px, circle_mask);
            }
            next_dy += 1;
        }
        sy += 1;
    }

    Some(out)
}

/// 将 8 KB PICA200 Morton4 反向解码回 64×64 RGBA8888（用于 PC 本地仿真渲染与自动化像素校验）
pub fn morton4_to_rgba8(morton4: &[u8]) -> Option<Vec<u8>> {
    if morton4.len() != MORTON4_BYTES {
        return None;
    }
    let mut rgba = vec![0u8; TEX_DIM * TEX_DIM * 4];
    let tiles_x = TEX_DIM / 8;
    for dy in 0..TEX_DIM {
        let ty = dy / 8;
        let ly = dy % 8;
        for dx in 0..TEX_DIM {
            let tx = dx / 8;
            let lx = dx % 8;
            let byte_off = ((ty * tiles_x + tx) * 64 + morton_index(lx, ly)) * 2;
            let val = u16::from_le_bytes([morton4[byte_off], morton4[byte_off + 1]]);
            let r = (((val >> 12) & 0xF) as u8) * 17;
            let g = (((val >> 8) & 0xF) as u8) * 17;
            let b = (((val >> 4) & 0xF) as u8) * 17;
            let a = ((val & 0xF) as u8) * 17;
            let o = (dy * TEX_DIM + dx) * 4;
            rgba[o] = r;
            rgba[o + 1] = g;
            rgba[o + 2] = b;
            rgba[o + 3] = a;
        }
    }
    Some(rgba)
}
