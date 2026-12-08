use crate::config::PinnedApp;
use crate::weather::{ClockSnapshot, WeatherCondition, WeatherInfo, WeatherUnit};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconImage {
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA pixels stored as little-endian u32 (0xAARRGGBB).
    /// Invariant: for every pixel, r <= a, g <= a, b <= a.
    pub bgra_premul: Vec<u32>,
}

#[inline]
pub fn premul_bgra(r: u8, g: u8, b: u8, a: u8) -> u32 {
    let a32 = a as u32;
    let pr = ((r as u32 * a32 + 127) / 255).min(a32);
    let pg = ((g as u32 * a32 + 127) / 255).min(a32);
    let pb = ((b as u32 * a32 + 127) / 255).min(a32);
    (a32 << 24) | (pr << 16) | (pg << 8) | pb
}

#[inline]
pub fn unpack_bgra(px: u32) -> (u8, u8, u8, u8) {
    let a = ((px >> 24) & 0xFF) as u8;
    let r = ((px >> 16) & 0xFF) as u8;
    let g = ((px >> 8) & 0xFF) as u8;
    let b = (px & 0xFF) as u8;
    (r, g, b, a)
}

#[inline]
pub fn blend_over_premul(dst: u32, src: u32) -> u32 {
    let sa = (src >> 24) & 0xFF;
    if sa == 0 {
        return dst;
    }
    if sa == 255 {
        return src;
    }
    let inv_a = 255 - sa;
    let da = (dst >> 24) & 0xFF;
    let dr = (dst >> 16) & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let db = dst & 0xFF;

    let sr = (src >> 16) & 0xFF;
    let sg = (src >> 8) & 0xFF;
    let sb = src & 0xFF;

    let out_a = (sa + (da * inv_a + 127) / 255).min(255);
    let out_r = (sr + (dr * inv_a + 127) / 255).min(out_a);
    let out_g = (sg + (dg * inv_a + 127) / 255).min(out_a);
    let out_b = (sb + (db * inv_a + 127) / 255).min(out_a);

    (out_a << 24) | (out_r << 16) | (out_g << 8) | out_b
}

#[inline]
fn sd_rounded_box_px(
    px: f32,
    py: f32,
    cx: f32,
    cy: f32,
    half_w: f32,
    half_h: f32,
    radius: f32,
) -> f32 {
    let qx = (px - cx).abs() - half_w + radius;
    let qy = (py - cy).abs() - half_h + radius;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - radius
}

#[inline]
fn sd_circle_px(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    (px - cx).hypot(py - cy) - r
}

#[inline]
fn sd_segment_px(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = (bax * bax + bay * bay).max(1e-6);
    let h = ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0);
    (pax - bax * h).hypot(pay - bay * h)
}

#[inline]
fn sd_cloud_px(fx: f32, fy: f32, cx: f32, cy: f32, s: f32) -> f32 {
    let base = sd_rounded_box_px(
        fx,
        fy,
        cx,
        cy + s * 0.045,
        s * 0.17,
        s * 0.065,
        s * 0.06,
    );
    let c1 = sd_circle_px(fx, fy, cx - s * 0.065, cy - s * 0.005, s * 0.095);
    let c2 = sd_circle_px(fx, fy, cx + s * 0.035, cy - s * 0.03, s * 0.11);
    let c3 = sd_circle_px(fx, fy, cx + s * 0.12, cy + s * 0.025, s * 0.072);
    base.min(c1).min(c2).min(c3)
}

#[inline]
fn smooth_cov(sdf: f32) -> f32 {
    (0.5 - sdf).clamp(0.0, 1.0)
}

#[inline]
fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    let t = t.clamp(0.0, 1.0);
    (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01111, 0b10000, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0'..='9' => match ch {
            '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
            '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
            '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
            '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
            '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
            '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
            '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
            '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
            '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
            _ => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        },
        _ => [0b01110, 0b10001, 0b10101, 0b10101, 0b10101, 0b10001, 0b01110],
    }
}

impl IconImage {
    pub fn procedural_app_badge(title: &str, seed: u32, size: u32) -> Self {
        let size = size.max(16);
        let palette: [((u8, u8, u8), (u8, u8, u8)); 6] = [
            ((56, 152, 255), (22, 86, 224)),   // macOS Cobalt Blue
            ((52, 211, 153), (16, 138, 108)),  // Emerald
            ((251, 146, 60), (225, 68, 52)),   // Sunset Coral
            ((167, 139, 250), (109, 40, 217)), // Sonoma Violet
            ((56, 189, 248), (14, 116, 144)),  // Ocean Cyan
            ((244, 114, 182), (190, 24, 93)),  // Rose
        ];
        let hash = title
            .bytes()
            .fold(seed, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
        let (top_c, bot_c) = palette[(hash as usize) % palette.len()];

        let mut pixels = vec![0u32; (size * size) as usize];
        let s = size as f32;
        let cx = s * 0.5;
        let cy = s * 0.5;
        let half = s * 0.44;
        let radius = s * 0.21;

        let ch = title
            .chars()
            .find(|c| c.is_ascii_alphanumeric())
            .unwrap_or('A');
        let bitmap = glyph_5x7(ch);

        for y in 0..size {
            for x in 0..size {
                let fx = x as f32 + 0.5;
                let fy = y as f32 + 0.5;
                let sdf = sd_rounded_box_px(fx, fy, cx, cy, half, half, radius);
                let cov = smooth_cov(sdf);
                if cov <= 0.0 {
                    continue;
                }

                let ty = ((fy - (cy - half)) / (half * 2.0)).clamp(0.0, 1.0);
                let tx = ((fx - (cx - half)) / (half * 2.0)).clamp(0.0, 1.0);
                let grad_t = (ty * 0.8 + tx * 0.2).clamp(0.0, 1.0);

                let mut r = lerp_u8(top_c.0, bot_c.0, grad_t) as f32;
                let mut g = lerp_u8(top_c.1, bot_c.1, grad_t) as f32;
                let mut b = lerp_u8(top_c.2, bot_c.2, grad_t) as f32;

                let sheen = (1.0 - ty * 2.1).max(0.0) * 0.22;
                r += (255.0 - r) * sheen;
                g += (255.0 - g) * sheen;
                b += (255.0 - b) * sheen;

                if sdf > -1.35 && sdf <= 0.0 {
                    let rim = 0.28 * (1.0 - ty * 0.65);
                    r += (255.0 - r) * rim;
                    g += (255.0 - g) * rim;
                    b += (255.0 - b) * rim;
                }

                let glyph_w = s * 0.42;
                let glyph_h = s * 0.50;
                let gx0 = cx - glyph_w * 0.5;
                let gy0 = cy - glyph_h * 0.5;
                let cell_w = glyph_w / 5.0;
                let cell_h = glyph_h / 7.0;

                let sample_glyph = |sx: f32, sy: f32| -> bool {
                    let col_f = (sx - gx0) / cell_w;
                    let row_f = (sy - gy0) / cell_h;
                    if col_f >= 0.0 && col_f < 5.0 && row_f >= 0.0 && row_f < 7.0 {
                        let col = col_f as usize;
                        let row = row_f as usize;
                        (bitmap[row] >> (4 - col)) & 1 == 1
                    } else {
                        false
                    }
                };

                if sample_glyph(fx, fy - s * 0.025) && !sample_glyph(fx, fy) {
                    r *= 0.72;
                    g *= 0.72;
                    b *= 0.72;
                }
                if sample_glyph(fx, fy) {
                    r = 250.0;
                    g = 252.0;
                    b = 255.0;
                }

                let a = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
                pixels[(y * size + x) as usize] = premul_bgra(
                    r.round().clamp(0.0, 255.0) as u8,
                    g.round().clamp(0.0, 255.0) as u8,
                    b.round().clamp(0.0, 255.0) as u8,
                    a,
                );
            }
        }

        Self {
            width: size,
            height: size,
            bgra_premul: pixels,
        }
    }

    pub fn start_menu_icon(size: u32) -> Self {
        let size = size.max(16);
        let mut pixels = vec![0u32; (size * size) as usize];
        let s = size as f32;
        let cx = s * 0.5;
        let cy = s * 0.5;
        let half = s * 0.44;
        let radius = s * 0.21;

        for y in 0..size {
            for x in 0..size {
                let fx = x as f32 + 0.5;
                let fy = y as f32 + 0.5;
                let sdf = sd_rounded_box_px(fx, fy, cx, cy, half, half, radius);
                let cov = smooth_cov(sdf);
                if cov <= 0.0 {
                    continue;
                }

                let ty = ((fy - (cy - half)) / (half * 2.0)).clamp(0.0, 1.0);
                let tx = ((fx - (cx - half)) / (half * 2.0)).clamp(0.0, 1.0);

                // Deep cobalt-sapphire Windows 11 glass card
                let mut r = lerp_u8(28, 12, ty) as f32 + tx * 8.0;
                let mut g = lerp_u8(98, 46, ty) as f32 + tx * 12.0;
                let mut b = lerp_u8(224, 148, ty) as f32;

                let sheen = (1.0 - ty * 2.1).max(0.0) * 0.18;
                r += (255.0 - r) * sheen;
                g += (255.0 - g) * sheen;
                b += (255.0 - b) * sheen;

                if sdf > -1.35 && sdf <= 0.0 {
                    let rim = 0.30 * (1.0 - ty * 0.65);
                    r += (255.0 - r) * rim;
                    g += (255.0 - g) * rim;
                    b += (255.0 - b) * rim;
                }

                // 4 crisp Windows 11 rounded panes
                let pane_half = s * 0.105;
                let offset = s * 0.125;
                let p_rad = s * 0.025;
                let d1 = sd_rounded_box_px(fx, fy, cx - offset, cy - offset, pane_half, pane_half, p_rad);
                let d2 = sd_rounded_box_px(fx, fy, cx + offset, cy - offset, pane_half, pane_half, p_rad);
                let d3 = sd_rounded_box_px(fx, fy, cx - offset, cy + offset, pane_half, pane_half, p_rad);
                let d4 = sd_rounded_box_px(fx, fy, cx + offset, cy + offset, pane_half, pane_half, p_rad);
                let dp = d1.min(d2).min(d3).min(d4);
                let pcov = smooth_cov(dp);
                if pcov > 0.0 {
                    let pt = ((fx - (cx - s * 0.24)) / (s * 0.48) + (fy - (cy - s * 0.24)) / (s * 0.48)) * 0.5;
                    let pr = lerp_u8(168, 86, pt) as f32;
                    let pg = lerp_u8(236, 198, pt) as f32;
                    let pb = 255.0;
                    r = r * (1.0 - pcov) + pr * pcov;
                    g = g * (1.0 - pcov) + pg * pcov;
                    b = b * (1.0 - pcov) + pb * pcov;
                }

                let a = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
                pixels[(y * size + x) as usize] = premul_bgra(
                    r.round().clamp(0.0, 255.0) as u8,
                    g.round().clamp(0.0, 255.0) as u8,
                    b.round().clamp(0.0, 255.0) as u8,
                    a,
                );
            }
        }

        Self {
            width: size,
            height: size,
            bgra_premul: pixels,
        }
    }

    pub fn bluetooth_icon(size: u32) -> Self {
        let size = size.max(16);
        let mut pixels = vec![0u32; (size * size) as usize];
        let s = size as f32;
        let cx = s * 0.5;
        let cy = s * 0.5;
        let half = s * 0.44;
        let radius = s * 0.21;

        for y in 0..size {
            for x in 0..size {
                let fx = x as f32 + 0.5;
                let fy = y as f32 + 0.5;
                let sdf = sd_rounded_box_px(fx, fy, cx, cy, half, half, radius);
                let cov = smooth_cov(sdf);
                if cov <= 0.0 {
                    continue;
                }

                let ty = ((fy - (cy - half)) / (half * 2.0)).clamp(0.0, 1.0);
                let mut r = lerp_u8(48, 16, ty) as f32;
                let mut g = lerp_u8(142, 74, ty) as f32;
                let mut b = lerp_u8(255, 218, ty) as f32;

                let sheen = (1.0 - ty * 2.1).max(0.0) * 0.20;
                r += (255.0 - r) * sheen;
                g += (255.0 - g) * sheen;
                b += (255.0 - b) * sheen;

                if sdf > -1.35 && sdf <= 0.0 {
                    let rim = 0.28 * (1.0 - ty * 0.65);
                    r += (255.0 - r) * rim;
                    g += (255.0 - g) * rim;
                    b += (255.0 - b) * rim;
                }

                // Crisp Bluetooth rune segments
                let top_y = cy - s * 0.23;
                let bot_y = cy + s * 0.23;
                let mid_top_y = cy - s * 0.115;
                let mid_bot_y = cy + s * 0.115;
                let wing_r = cx + s * 0.135;
                let tail_l = cx - s * 0.125;

                let d_spine = sd_segment_px(fx, fy, cx, top_y, cx, bot_y);
                let d_u1 = sd_segment_px(fx, fy, cx, top_y, wing_r, mid_top_y);
                let d_u2 = sd_segment_px(fx, fy, wing_r, mid_top_y, tail_l, mid_bot_y);
                let d_l1 = sd_segment_px(fx, fy, cx, bot_y, wing_r, mid_bot_y);
                let d_l2 = sd_segment_px(fx, fy, wing_r, mid_bot_y, tail_l, mid_top_y);

                let stroke = s * 0.036;
                let d_rune = d_spine.min(d_u1).min(d_u2).min(d_l1).min(d_l2) - stroke;
                let rcov = smooth_cov(d_rune);
                if rcov > 0.0 {
                    r = r * (1.0 - rcov) + 250.0 * rcov;
                    g = g * (1.0 - rcov) + 253.0 * rcov;
                    b = b * (1.0 - rcov) + 255.0 * rcov;
                }

                let a = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
                pixels[(y * size + x) as usize] = premul_bgra(
                    r.round().clamp(0.0, 255.0) as u8,
                    g.round().clamp(0.0, 255.0) as u8,
                    b.round().clamp(0.0, 255.0) as u8,
                    a,
                );
            }
        }

        Self {
            width: size,
            height: size,
            bgra_premul: pixels,
        }
    }

    pub fn taskbar_toggle_icon(size: u32, windows_taskbar_visible: bool) -> Self {
        let size = size.max(16);
        let mut pixels = vec![0u32; (size * size) as usize];
        let s = size as f32;
        let cx = s * 0.5;
        let cy = s * 0.5;
        let half = s * 0.44;
        let radius = s * 0.21;

        for y in 0..size {
            for x in 0..size {
                let fx = x as f32 + 0.5;
                let fy = y as f32 + 0.5;
                let sdf = sd_rounded_box_px(fx, fy, cx, cy, half, half, radius);
                let cov = smooth_cov(sdf);
                if cov <= 0.0 {
                    continue;
                }

                let ty = ((fy - (cy - half)) / (half * 2.0)).clamp(0.0, 1.0);
                let mut r = lerp_u8(54, 28, ty) as f32;
                let mut g = lerp_u8(62, 34, ty) as f32;
                let mut b = lerp_u8(84, 52, ty) as f32;

                if sdf > -1.35 && sdf <= 0.0 {
                    let rim = 0.28 * (1.0 - ty * 0.65);
                    r += (255.0 - r) * rim;
                    g += (255.0 - g) * rim;
                    b += (255.0 - b) * rim;
                }

                // Miniature monitor screen frame
                let scr_sdf = sd_rounded_box_px(fx, fy, cx, cy, s * 0.28, s * 0.21, s * 0.05);
                if scr_sdf <= 0.0 && scr_sdf > -s * 0.032 {
                    let fc = smooth_cov(scr_sdf) * 0.85;
                    r = r * (1.0 - fc) + 225.0 * fc;
                    g = g * (1.0 - fc) + 232.0 * fc;
                    b = b * (1.0 - fc) + 245.0 * fc;
                }

                // Bottom miniature Windows taskbar strip inside the screen
                let bar_sdf = sd_rounded_box_px(
                    fx,
                    fy,
                    cx,
                    cy + s * 0.135,
                    s * 0.23,
                    s * 0.042,
                    s * 0.025,
                );
                let bar_cov = smooth_cov(bar_sdf);
                if bar_cov > 0.0 {
                    if windows_taskbar_visible {
                        let a_bar = bar_cov * 0.95;
                        r = r * (1.0 - a_bar) + 56.0 * a_bar;
                        g = g * (1.0 - a_bar) + 206.0 * a_bar;
                        b = b * (1.0 - a_bar) + 255.0 * a_bar;
                    } else {
                        let a_bar = bar_cov * 0.36;
                        r = r * (1.0 - a_bar) + 170.0 * a_bar;
                        g = g * (1.0 - a_bar) + 180.0 * a_bar;
                        b = b * (1.0 - a_bar) + 200.0 * a_bar;
                    }
                }

                // When visible, add 3 tiny indicator ticks inside the glowing bar;
                // when hidden, draw a crisp coral/amber eye-off slash so state is instant.
                if windows_taskbar_visible {
                    for dx in [-0.09_f32, 0.0, 0.09] {
                        let dot = sd_circle_px(fx, fy, cx + dx * s, cy + s * 0.135, s * 0.018);
                        let dc = smooth_cov(dot);
                        if dc > 0.0 {
                            r = r * (1.0 - dc) + 250.0 * dc;
                            g = g * (1.0 - dc) + 252.0 * dc;
                            b = b * (1.0 - dc) + 255.0 * dc;
                        }
                    }
                } else {
                    let slash = sd_segment_px(
                        fx,
                        fy,
                        cx - s * 0.13,
                        cy + s * 0.19,
                        cx + s * 0.13,
                        cy + s * 0.07,
                    ) - s * 0.024;
                    let sc = smooth_cov(slash);
                    if sc > 0.0 {
                        r = r * (1.0 - sc) + 251.0 * sc;
                        g = g * (1.0 - sc) + 146.0 * sc;
                        b = b * (1.0 - sc) + 86.0 * sc;
                    }
                }

                let a = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
                pixels[(y * size + x) as usize] = premul_bgra(
                    r.round().clamp(0.0, 255.0) as u8,
                    g.round().clamp(0.0, 255.0) as u8,
                    b.round().clamp(0.0, 255.0) as u8,
                    a,
                );
            }
        }

        Self {
            width: size,
            height: size,
            bgra_premul: pixels,
        }
    }

    pub fn weather_tile_icon(size: u32, condition: WeatherCondition) -> Self {
        let size = size.max(16);
        let mut pixels = vec![0u32; (size * size) as usize];
        let s = size as f32;
        let cx = s * 0.5;
        let cy = s * 0.5;
        let half = s * 0.44;
        let radius = s * 0.21;

        let (top_c, bot_c) = match condition {
            WeatherCondition::ClearDay | WeatherCondition::PartlyCloudyDay => {
                ((42, 162, 252), (20, 96, 208))
            }
            WeatherCondition::ClearNight | WeatherCondition::PartlyCloudyNight => {
                ((26, 38, 92), (14, 20, 56))
            }
            WeatherCondition::Cloudy | WeatherCondition::Fog | WeatherCondition::Unknown => {
                ((92, 126, 168), (54, 78, 114))
            }
            WeatherCondition::Rain => ((52, 86, 134), (28, 50, 88)),
            WeatherCondition::Storm => ((54, 48, 102), (24, 22, 56)),
            WeatherCondition::Snow => ((86, 148, 214), (48, 96, 164)),
        };

        for y in 0..size {
            for x in 0..size {
                let fx = x as f32 + 0.5;
                let fy = y as f32 + 0.5;
                let sdf = sd_rounded_box_px(fx, fy, cx, cy, half, half, radius);
                let cov = smooth_cov(sdf);
                if cov <= 0.0 {
                    continue;
                }

                let ty = ((fy - (cy - half)) / (half * 2.0)).clamp(0.0, 1.0);
                let mut r = lerp_u8(top_c.0, bot_c.0, ty) as f32;
                let mut g = lerp_u8(top_c.1, bot_c.1, ty) as f32;
                let mut b = lerp_u8(top_c.2, bot_c.2, ty) as f32;

                if sdf > -1.35 && sdf <= 0.0 {
                    let rim = 0.26 * (1.0 - ty * 0.65);
                    r += (255.0 - r) * rim;
                    g += (255.0 - g) * rim;
                    b += (255.0 - b) * rim;
                }

                // Sun or Moon glyph in upper region
                match condition {
                    WeatherCondition::ClearDay => {
                        let d_sun = sd_circle_px(fx, fy, cx, s * 0.34, s * 0.13);
                        if d_sun > 0.0 && d_sun < s * 0.14 {
                            let glow = (1.0 - d_sun / (s * 0.14)).powi(2) * 0.45;
                            r += (255.0 - r) * glow;
                            g += (220.0 - g) * glow;
                            b += (95.0 - b) * glow;
                        }
                        let sc = smooth_cov(d_sun);
                        if sc > 0.0 {
                            r = r * (1.0 - sc) + 255.0 * sc;
                            g = g * (1.0 - sc) + 216.0 * sc;
                            b = b * (1.0 - sc) + 64.0 * sc;
                        }
                    }
                    WeatherCondition::ClearNight => {
                        let d_moon = sd_circle_px(fx, fy, cx - s * 0.02, s * 0.33, s * 0.125)
                            .max(-sd_circle_px(fx, fy, cx + s * 0.055, s * 0.285, s * 0.105));
                        let mc = smooth_cov(d_moon);
                        if mc > 0.0 {
                            r = r * (1.0 - mc) + 245.0 * mc;
                            g = g * (1.0 - mc) + 236.0 * mc;
                            b = b * (1.0 - mc) + 178.0 * mc;
                        }
                        let star = sd_circle_px(fx, fy, cx + s * 0.16, s * 0.24, s * 0.02);
                        let stc = smooth_cov(star);
                        if stc > 0.0 {
                            r = r * (1.0 - stc) + 255.0 * stc;
                            g = g * (1.0 - stc) + 255.0 * stc;
                            b = b * (1.0 - stc) + 255.0 * stc;
                        }
                    }
                    WeatherCondition::PartlyCloudyDay => {
                        let d_sun = sd_circle_px(fx, fy, cx - s * 0.09, s * 0.27, s * 0.095);
                        let sc = smooth_cov(d_sun);
                        if sc > 0.0 {
                            r = r * (1.0 - sc) + 255.0 * sc;
                            g = g * (1.0 - sc) + 212.0 * sc;
                            b = b * (1.0 - sc) + 62.0 * sc;
                        }
                        let cl = sd_cloud_px(fx, fy, cx + s * 0.02, s * 0.36, s);
                        let cc = smooth_cov(cl);
                        if cc > 0.0 {
                            r = r * (1.0 - cc) + 248.0 * cc;
                            g = g * (1.0 - cc) + 251.0 * cc;
                            b = b * (1.0 - cc) + 255.0 * cc;
                        }
                    }
                    WeatherCondition::PartlyCloudyNight => {
                        let d_moon = sd_circle_px(fx, fy, cx - s * 0.11, s * 0.27, s * 0.085)
                            .max(-sd_circle_px(fx, fy, cx - s * 0.06, s * 0.24, s * 0.072));
                        let mc = smooth_cov(d_moon);
                        if mc > 0.0 {
                            r = r * (1.0 - mc) + 245.0 * mc;
                            g = g * (1.0 - mc) + 236.0 * mc;
                            b = b * (1.0 - mc) + 178.0 * mc;
                        }
                        let cl = sd_cloud_px(fx, fy, cx + s * 0.02, s * 0.36, s);
                        let cc = smooth_cov(cl);
                        if cc > 0.0 {
                            r = r * (1.0 - cc) + 230.0 * cc;
                            g = g * (1.0 - cc) + 238.0 * cc;
                            b = b * (1.0 - cc) + 250.0 * cc;
                        }
                    }
                    WeatherCondition::Cloudy | WeatherCondition::Fog | WeatherCondition::Unknown => {
                        let cl = sd_cloud_px(fx, fy, cx, s * 0.34, s);
                        let cc = smooth_cov(cl);
                        if cc > 0.0 {
                            r = r * (1.0 - cc) + 244.0 * cc;
                            g = g * (1.0 - cc) + 248.0 * cc;
                            b = b * (1.0 - cc) + 255.0 * cc;
                        }
                    }
                    WeatherCondition::Rain => {
                        let cl = sd_cloud_px(fx, fy, cx, s * 0.30, s);
                        let cc = smooth_cov(cl);
                        if cc > 0.0 {
                            r = r * (1.0 - cc) + 235.0 * cc;
                            g = g * (1.0 - cc) + 243.0 * cc;
                            b = b * (1.0 - cc) + 255.0 * cc;
                        }
                        for dx in [-0.10_f32, 0.0, 0.10] {
                            let drop = sd_segment_px(
                                fx,
                                fy,
                                cx + dx * s,
                                s * 0.44,
                                cx + (dx - 0.03) * s,
                                s * 0.51,
                            ) - s * 0.018;
                            let dc = smooth_cov(drop);
                            if dc > 0.0 {
                                r = r * (1.0 - dc) + 118.0 * dc;
                                g = g * (1.0 - dc) + 214.0 * dc;
                                b = b * (1.0 - dc) + 255.0 * dc;
                            }
                        }
                    }
                    WeatherCondition::Storm => {
                        let cl = sd_cloud_px(fx, fy, cx, s * 0.30, s);
                        let cc = smooth_cov(cl);
                        if cc > 0.0 {
                            r = r * (1.0 - cc) + 215.0 * cc;
                            g = g * (1.0 - cc) + 220.0 * cc;
                            b = b * (1.0 - cc) + 238.0 * cc;
                        }
                        let b1 = sd_segment_px(fx, fy, cx + s * 0.02, s * 0.38, cx - s * 0.03, s * 0.45);
                        let b2 = sd_segment_px(fx, fy, cx - s * 0.03, s * 0.45, cx + s * 0.04, s * 0.45);
                        let b3 = sd_segment_px(fx, fy, cx + s * 0.04, s * 0.45, cx - s * 0.02, s * 0.53);
                        let bolt = b1.min(b2).min(b3) - s * 0.02;
                        let bc = smooth_cov(bolt);
                        if bc > 0.0 {
                            r = r * (1.0 - bc) + 255.0 * bc;
                            g = g * (1.0 - bc) + 216.0 * bc;
                            b = b * (1.0 - bc) + 72.0 * bc;
                        }
                    }
                    WeatherCondition::Snow => {
                        let cl = sd_cloud_px(fx, fy, cx, s * 0.30, s);
                        let cc = smooth_cov(cl);
                        if cc > 0.0 {
                            r = r * (1.0 - cc) + 245.0 * cc;
                            g = g * (1.0 - cc) + 250.0 * cc;
                            b = b * (1.0 - cc) + 255.0 * cc;
                        }
                        for (dx, dy) in [(-0.09_f32, 0.46), (0.0, 0.49), (0.09, 0.46)] {
                            let fl = sd_circle_px(fx, fy, cx + dx * s, s * dy, s * 0.022);
                            let fc = smooth_cov(fl);
                            if fc > 0.0 {
                                r = r * (1.0 - fc) + 255.0 * fc;
                                g = g * (1.0 - fc) + 255.0 * fc;
                                b = b * (1.0 - fc) + 255.0 * fc;
                            }
                        }
                    }
                }

                let a = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
                pixels[(y * size + x) as usize] = premul_bgra(
                    r.round().clamp(0.0, 255.0) as u8,
                    g.round().clamp(0.0, 255.0) as u8,
                    b.round().clamp(0.0, 255.0) as u8,
                    a,
                );
            }
        }

        Self {
            width: size,
            height: size,
            bgra_premul: pixels,
        }
    }

    pub fn clock_tile_background(width: u32, height: u32, is_dark: bool) -> Self {
        let width = width.max(20);
        let height = height.max(16);
        let mut pixels = vec![0u32; (width * height) as usize];
        let w = width as f32;
        let h = height as f32;
        let cx = w * 0.5;
        let cy = h * 0.5;
        let half_w = w * 0.45;
        let half_h = h * 0.44;
        let radius = h * 0.21;

        let (top_c, bot_c, alpha_base) = if is_dark {
            ((44, 50, 66), (24, 28, 38), 232u8)
        } else {
            ((252, 253, 255), (232, 238, 248), 236u8)
        };

        for y in 0..height {
            for x in 0..width {
                let fx = x as f32 + 0.5;
                let fy = y as f32 + 0.5;
                let sdf = sd_rounded_box_px(fx, fy, cx, cy, half_w, half_h, radius);
                let cov = smooth_cov(sdf);
                if cov <= 0.0 {
                    continue;
                }

                let ty = ((fy - (cy - half_h)) / (half_h * 2.0)).clamp(0.0, 1.0);
                let mut r = lerp_u8(top_c.0, bot_c.0, ty) as f32;
                let mut g = lerp_u8(top_c.1, bot_c.1, ty) as f32;
                let mut b = lerp_u8(top_c.2, bot_c.2, ty) as f32;

                if sdf > -1.3 && sdf <= 0.0 {
                    let rim = if is_dark { 0.25 } else { 0.55 } * (1.0 - ty * 0.55);
                    r += (255.0 - r) * rim;
                    g += (255.0 - g) * rim;
                    b += (255.0 - b) * rim;
                }

                let a = (cov * alpha_base as f32).round().clamp(0.0, 255.0) as u8;
                pixels[(y * width + x) as usize] = premul_bgra(
                    r.round().clamp(0.0, 255.0) as u8,
                    g.round().clamp(0.0, 255.0) as u8,
                    b.round().clamp(0.0, 255.0) as u8,
                    a,
                );
            }
        }

        Self {
            width,
            height,
            bgra_premul: pixels,
        }
    }

    pub fn show_desktop_icon(size: u32) -> Self {
        let size = size.max(16);
        let mut pixels = vec![0u32; (size * size) as usize];
        let s = size as f32;
        let cx = s * 0.5;
        let cy = s * 0.5;
        let half = s * 0.44;
        let radius = s * 0.21;

        for y in 0..size {
            for x in 0..size {
                let fx = x as f32 + 0.5;
                let fy = y as f32 + 0.5;
                let sdf = sd_rounded_box_px(fx, fy, cx, cy, half, half, radius);
                let cov = smooth_cov(sdf);
                if cov <= 0.0 {
                    continue;
                }

                let tx = ((fx - (cx - half)) / (half * 2.0)).clamp(0.0, 1.0);
                let ty = ((fy - (cy - half)) / (half * 2.0)).clamp(0.0, 1.0);

                let mut r = lerp_u8(54, 96, ty) as f32 + tx * 28.0;
                let mut g = lerp_u8(190, 110, ty) as f32;
                let mut b = lerp_u8(255, 245, ty * 0.7) as f32;

                let horizon = 0.63 + 0.07 * (tx * 3.8).sin();
                if ty > horizon {
                    let wt = ((ty - horizon) / 0.37).clamp(0.0, 1.0);
                    r = lerp_u8(28, 18, wt) as f32;
                    g = lerp_u8(78, 44, wt) as f32;
                    b = lerp_u8(168, 118, wt) as f32;
                }

                let mini_win = sd_rounded_box_px(
                    fx,
                    fy,
                    cx,
                    cy - s * 0.03,
                    s * 0.22,
                    s * 0.15,
                    s * 0.04,
                );
                if mini_win <= 0.0 {
                    let mc = smooth_cov(mini_win);
                    r = r * (1.0 - 0.88 * mc) + 248.0 * 0.88 * mc;
                    g = g * (1.0 - 0.88 * mc) + 251.0 * 0.88 * mc;
                    b = b * (1.0 - 0.88 * mc) + 255.0 * 0.88 * mc;
                }

                let mini_dock = sd_rounded_box_px(
                    fx,
                    fy,
                    cx,
                    cy + s * 0.27,
                    s * 0.24,
                    s * 0.042,
                    s * 0.03,
                );
                if mini_dock <= 0.0 {
                    let dc = smooth_cov(mini_dock) * 0.85;
                    r = r * (1.0 - dc) + 255.0 * dc;
                    g = g * (1.0 - dc) + 255.0 * dc;
                    b = b * (1.0 - dc) + 255.0 * dc;
                }

                if sdf > -1.3 && sdf <= 0.0 {
                    r += (255.0 - r) * 0.3;
                    g += (255.0 - g) * 0.3;
                    b += (255.0 - b) * 0.3;
                }

                let a = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
                pixels[(y * size + x) as usize] = premul_bgra(
                    r.round().clamp(0.0, 255.0) as u8,
                    g.round().clamp(0.0, 255.0) as u8,
                    b.round().clamp(0.0, 255.0) as u8,
                    a,
                );
            }
        }

        Self {
            width: size,
            height: size,
            bgra_premul: pixels,
        }
    }

    pub fn recycle_bin_icon(size: u32) -> Self {
        let size = size.max(16);
        let mut pixels = vec![0u32; (size * size) as usize];
        let s = size as f32;
        let cx = s * 0.5;

        for y in 0..size {
            for x in 0..size {
                let fx = x as f32 + 0.5;
                let fy = y as f32 + 0.5;

                let top_y = s * 0.24;
                let bot_y = s * 0.88;
                let ty = ((fy - top_y) / (bot_y - top_y)).clamp(0.0, 1.0);
                let half_w = s * (0.31 - 0.06 * ty);
                let sdf_body = sd_rounded_box_px(
                    fx,
                    fy,
                    cx,
                    (top_y + bot_y) * 0.5,
                    half_w,
                    (bot_y - top_y) * 0.5,
                    s * 0.08,
                );

                let sdf_rim = sd_rounded_box_px(
                    fx,
                    fy,
                    cx,
                    s * 0.23,
                    s * 0.34,
                    s * 0.055,
                    s * 0.04,
                );

                let sdf = sdf_body.min(sdf_rim);
                let cov = smooth_cov(sdf);
                if cov <= 0.0 {
                    continue;
                }

                let nx = ((fx - cx) / (s * 0.34)).clamp(-1.0, 1.0);
                let shine = 1.0 - (nx * 0.85).powi(2) * 0.32;
                let mut lum = (232.0 - ty * 45.0) * shine;

                if fy > s * 0.31 && fy < s * 0.82 {
                    let rib = ((nx * 9.5).cos()).max(0.0);
                    lum -= rib * 16.0;
                }
                if sdf_rim <= 0.0 {
                    let ry = ((fy - (s * 0.175)) / (s * 0.11)).clamp(0.0, 1.0);
                    lum = 245.0 - ry * 40.0;
                    if ry > 0.32 && ry < 0.72 && nx.abs() < 0.78 {
                        lum = 128.0;
                    }
                }

                let r = (lum * 0.96).round().clamp(0.0, 255.0) as u8;
                let g = (lum * 0.98).round().clamp(0.0, 255.0) as u8;
                let b = (lum * 1.02).round().clamp(0.0, 255.0) as u8;
                let a = (cov * 255.0).round().clamp(0.0, 255.0) as u8;

                pixels[(y * size + x) as usize] = premul_bgra(r, g, b, a);
            }
        }

        Self {
            width: size,
            height: size,
            bgra_premul: pixels,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RunningAppGroup {
    pub key: String,
    pub title: String,
    pub exe_path: String,
    pub hwnds: Vec<isize>,
    pub window_titles: Vec<(isize, String)>,
    pub is_active: bool,
    pub icon: Option<Arc<IconImage>>,
}

#[derive(Clone, Debug)]
pub enum DockItemKind {
    StartMenu,
    App {
        key: String,
        path: String,
        args: Option<String>,
        pinned: bool,
        hwnds: Vec<isize>,
        window_titles: Vec<(isize, String)>,
        is_active: bool,
    },
    Separator,
    Bluetooth,
    ToggleTaskbar {
        windows_taskbar_visible: bool,
    },
    Weather {
        short_temp: String,
        condition: WeatherCondition,
    },
    Clock {
        time_hhmm: String,
        date_short: String,
    },
    RecycleBin,
    ShowDesktop,
}

#[derive(Clone, Debug)]
pub struct DockItem {
    pub id: String,
    pub title: String,
    pub kind: DockItemKind,
    pub icon: Option<Arc<IconImage>>,
    pub width_ratio: f32,
}

impl DockItem {
    pub fn is_separator(&self) -> bool {
        matches!(self.kind, DockItemKind::Separator)
    }

    pub fn is_running(&self) -> bool {
        match &self.kind {
            DockItemKind::App { hwnds, .. } => !hwnds.is_empty(),
            _ => false,
        }
    }

    pub fn window_count(&self) -> usize {
        match &self.kind {
            DockItemKind::App { hwnds, .. } => hwnds.len(),
            _ => 0,
        }
    }

    pub fn is_active(&self) -> bool {
        match &self.kind {
            DockItemKind::App { is_active, .. } => *is_active,
            _ => false,
        }
    }
}

pub fn normalize_app_key(path_or_name: &str) -> String {
    let trimmed = path_or_name.trim().trim_matches('"');
    if trimmed.is_empty() {
        return String::new();
    }
    let base = if trimmed.contains('\\') || trimmed.contains('/') {
        trimmed
            .rsplit(|c| c == '\\' || c == '/')
            .find(|s| !s.is_empty())
            .unwrap_or(trimmed)
    } else {
        trimmed
    };
    let lower = base.to_ascii_lowercase();
    if let Some(stripped) = lower.strip_suffix(".exe") {
        stripped.to_string()
    } else if let Some(stripped) = lower.strip_suffix(".lnk") {
        stripped.to_string()
    } else {
        lower
    }
}

#[derive(Clone)]
pub struct UtilIconSet {
    pub start: Arc<IconImage>,
    pub bluetooth: Arc<IconImage>,
    pub taskbar_on: Arc<IconImage>,
    pub taskbar_off: Arc<IconImage>,
    pub clock_dark: Arc<IconImage>,
    pub clock_light: Arc<IconImage>,
    pub desktop: Arc<IconImage>,
    pub trash: Arc<IconImage>,
}

impl Default for UtilIconSet {
    fn default() -> Self {
        Self {
            start: Arc::new(IconImage::start_menu_icon(64)),
            bluetooth: Arc::new(IconImage::bluetooth_icon(64)),
            taskbar_on: Arc::new(IconImage::taskbar_toggle_icon(64, true)),
            taskbar_off: Arc::new(IconImage::taskbar_toggle_icon(64, false)),
            clock_dark: Arc::new(IconImage::clock_tile_background(88, 64, true)),
            clock_light: Arc::new(IconImage::clock_tile_background(88, 64, false)),
            desktop: Arc::new(IconImage::show_desktop_icon(64)),
            trash: Arc::new(IconImage::recycle_bin_icon(64)),
        }
    }
}

pub struct MergeOptions<'a> {
    pub show_start: bool,
    pub show_bluetooth: bool,
    pub show_taskbar_toggle: bool,
    pub windows_taskbar_visible: bool,
    pub show_weather: bool,
    pub weather: &'a WeatherInfo,
    pub weather_unit: WeatherUnit,
    pub weather_icon: Option<Arc<IconImage>>,
    pub show_clock: bool,
    pub clock: &'a ClockSnapshot,
    pub show_desktop: bool,
    pub show_recycle_bin: bool,
    pub is_dark: bool,
}

pub fn merge_dock_items(
    pinned: &[PinnedApp],
    running: &[RunningAppGroup],
    pinned_icons: &HashMap<String, Arc<IconImage>>,
    opts: &MergeOptions<'_>,
    util_icons: &UtilIconSet,
) -> Vec<DockItem> {
    let mut items = Vec::with_capacity(pinned.len() + running.len() + 10);
    let mut running_by_key: HashMap<String, &RunningAppGroup> = HashMap::new();
    for group in running {
        running_by_key.entry(group.key.clone()).or_insert(group);
    }

    if opts.show_start {
        items.push(DockItem {
            id: "util:start".to_string(),
            title: "Start".to_string(),
            kind: DockItemKind::StartMenu,
            icon: Some(util_icons.start.clone()),
            width_ratio: 1.0,
        });
        if !pinned.is_empty() || !running.is_empty() {
            items.push(DockItem {
                id: "sep:start".to_string(),
                title: String::new(),
                kind: DockItemKind::Separator,
                icon: None,
                width_ratio: 1.0,
            });
        }
    }

    let mut matched_keys = HashSet::new();

    for (idx, p) in pinned.iter().enumerate() {
        let key = normalize_app_key(&p.path);
        let run_match = running_by_key.get(&key).copied();
        if run_match.is_some() {
            matched_keys.insert(key.clone());
        }

        let icon = pinned_icons
            .get(&key)
            .cloned()
            .or_else(|| run_match.and_then(|r| r.icon.clone()))
            .or_else(|| Some(Arc::new(IconImage::procedural_app_badge(&p.name, idx as u32, 64))));

        items.push(DockItem {
            id: format!("pin:{key}:{idx}"),
            title: p.name.clone(),
            kind: DockItemKind::App {
                key,
                path: p.path.clone(),
                args: p.args.clone(),
                pinned: true,
                hwnds: run_match.map(|r| r.hwnds.clone()).unwrap_or_default(),
                window_titles: run_match
                    .map(|r| r.window_titles.clone())
                    .unwrap_or_default(),
                is_active: run_match.map(|r| r.is_active).unwrap_or(false),
            },
            icon,
            width_ratio: 1.0,
        });
    }

    let unpinned_running: Vec<&RunningAppGroup> = running
        .iter()
        .filter(|r| !matched_keys.contains(&r.key))
        .collect();

    if !unpinned_running.is_empty() && !pinned.is_empty() {
        items.push(DockItem {
            id: "sep:running".to_string(),
            title: String::new(),
            kind: DockItemKind::Separator,
            icon: None,
            width_ratio: 1.0,
        });
    }

    for (idx, group) in unpinned_running.into_iter().enumerate() {
        let icon = group
            .icon
            .clone()
            .or_else(|| Some(Arc::new(IconImage::procedural_app_badge(&group.title, idx as u32 + 17, 64))));
        items.push(DockItem {
            id: format!("run:{}", group.key),
            title: group.title.clone(),
            kind: DockItemKind::App {
                key: group.key.clone(),
                path: group.exe_path.clone(),
                args: None,
                pinned: false,
                hwnds: group.hwnds.clone(),
                window_titles: group.window_titles.clone(),
                is_active: group.is_active,
            },
            icon,
            width_ratio: 1.0,
        });
    }

    let has_right_section = opts.show_bluetooth
        || opts.show_taskbar_toggle
        || opts.show_weather
        || opts.show_clock
        || opts.show_desktop
        || opts.show_recycle_bin;

    if has_right_section && !items.is_empty() {
        items.push(DockItem {
            id: "sep:utils".to_string(),
            title: String::new(),
            kind: DockItemKind::Separator,
            icon: None,
            width_ratio: 1.0,
        });
    }

    if opts.show_bluetooth {
        items.push(DockItem {
            id: "util:bluetooth".to_string(),
            title: "Bluetooth & Quick Settings".to_string(),
            kind: DockItemKind::Bluetooth,
            icon: Some(util_icons.bluetooth.clone()),
            width_ratio: 1.0,
        });
    }

    if opts.show_taskbar_toggle {
        let title = if opts.windows_taskbar_visible {
            "Windows Taskbar: Đang hiện (Nhấn để ẩn)".to_string()
        } else {
            "Windows Taskbar: Đang ẩn (Nhấn để hiện)".to_string()
        };
        items.push(DockItem {
            id: "util:toggle_taskbar".to_string(),
            title,
            kind: DockItemKind::ToggleTaskbar {
                windows_taskbar_visible: opts.windows_taskbar_visible,
            },
            icon: Some(if opts.windows_taskbar_visible {
                util_icons.taskbar_on.clone()
            } else {
                util_icons.taskbar_off.clone()
            }),
            width_ratio: 1.0,
        });
    }

    if opts.show_weather {
        let short_temp = opts.weather.short_temp(opts.weather_unit);
        let w_icon = opts.weather_icon.clone().unwrap_or_else(|| {
            Arc::new(IconImage::weather_tile_icon(64, opts.weather.condition))
        });
        items.push(DockItem {
            id: "widget:weather".to_string(),
            title: opts.weather.tooltip_text(opts.weather_unit),
            kind: DockItemKind::Weather {
                short_temp,
                condition: opts.weather.condition,
            },
            icon: Some(w_icon),
            width_ratio: 1.0,
        });
    }

    if opts.show_clock {
        items.push(DockItem {
            id: "widget:clock".to_string(),
            title: opts.clock.tooltip_full.clone(),
            kind: DockItemKind::Clock {
                time_hhmm: opts.clock.time_hhmm.clone(),
                date_short: opts.clock.date_short.clone(),
            },
            icon: Some(if opts.is_dark {
                util_icons.clock_dark.clone()
            } else {
                util_icons.clock_light.clone()
            }),
            width_ratio: 1.36,
        });
    }

    if opts.show_desktop {
        items.push(DockItem {
            id: "util:desktop".to_string(),
            title: "Show Desktop".to_string(),
            kind: DockItemKind::ShowDesktop,
            icon: Some(util_icons.desktop.clone()),
            width_ratio: 1.0,
        });
    }

    if opts.show_recycle_bin {
        items.push(DockItem {
            id: "util:trash".to_string(),
            title: "Recycle Bin".to_string(),
            kind: DockItemKind::RecycleBin,
            icon: Some(util_icons.trash.clone()),
            width_ratio: 1.0,
        });
    }

    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_key_extracts_lowercase_stem_for_exe_and_lnk() {
        assert_eq!(
            normalize_app_key(r#""C:\Program Files\Mozilla Firefox\firefox.exe""#),
            "firefox"
        );
        assert_eq!(
            normalize_app_key("/mnt/c/Windows/explorer.exe"),
            "explorer"
        );
        assert_eq!(
            normalize_app_key(r"C:\Users\Me\Desktop\Code.lnk"),
            "code"
        );
        assert_eq!(normalize_app_key("ms-settings:"), "ms-settings:");
    }

    #[test]
    fn merge_deduplicates_pinned_and_running_apps_and_includes_v02_widgets() {
        let pinned = vec![
            PinnedApp {
                name: "Explorer".to_string(),
                path: r"C:\Windows\explorer.exe".to_string(),
                args: None,
                icon_path: None,
            },
            PinnedApp {
                name: "Edge".to_string(),
                path: r"C:\Program Files\Edge\msedge.exe".to_string(),
                args: None,
                icon_path: None,
            },
        ];
        let running = vec![
            RunningAppGroup {
                key: "explorer".to_string(),
                title: "File Explorer".to_string(),
                exe_path: r"C:\Windows\explorer.exe".to_string(),
                hwnds: vec![101, 102],
                window_titles: vec![
                    (101, "Downloads".to_string()),
                    (102, "Documents".to_string()),
                ],
                is_active: true,
                icon: None,
            },
            RunningAppGroup {
                key: "code".to_string(),
                title: "VS Code".to_string(),
                exe_path: r"C:\Apps\Code.exe".to_string(),
                hwnds: vec![201],
                window_titles: vec![(201, "main.rs - FloatDock".to_string())],
                is_active: false,
                icon: None,
            },
        ];

        let util_icons = UtilIconSet::default();
        let weather = WeatherInfo::from_wmo_code(28.0, 0, true, "Hanoi".to_string());
        let clock = ClockSnapshot::from_parts(2026, 12, 7, 1, 9, 7);
        let opts = MergeOptions {
            show_start: true,
            show_bluetooth: true,
            show_taskbar_toggle: true,
            windows_taskbar_visible: true,
            show_weather: true,
            weather: &weather,
            weather_unit: WeatherUnit::Celsius,
            weather_icon: None,
            show_clock: true,
            clock: &clock,
            show_desktop: true,
            show_recycle_bin: true,
            is_dark: true,
        };
        let merged = merge_dock_items(&pinned, &running, &HashMap::new(), &opts, &util_icons);

        // Start, Sep, Explorer(2 windows), Edge, Sep, Code, Sep, BT, TaskbarToggle, Weather, Clock, Desktop, Trash = 13
        assert_eq!(merged.len(), 13);
        assert!(matches!(merged[0].kind, DockItemKind::StartMenu));
        assert!(merged[1].is_separator());
        assert!(merged[2].is_running());
        assert_eq!(merged[2].window_count(), 2);
        assert!(merged[2].is_active());
        assert!(!merged[3].is_running());
        assert!(merged[4].is_separator());
        assert!(merged[5].is_running());
        assert!(merged[6].is_separator());
        assert!(matches!(merged[7].kind, DockItemKind::Bluetooth));
        assert!(matches!(merged[8].kind, DockItemKind::ToggleTaskbar { .. }));
        assert!(matches!(merged[9].kind, DockItemKind::Weather { .. }));
        assert!(matches!(merged[10].kind, DockItemKind::Clock { .. }));
        assert!((merged[10].width_ratio - 1.36).abs() < 0.01);
        assert!(matches!(merged[11].kind, DockItemKind::ShowDesktop));
        assert!(matches!(merged[12].kind, DockItemKind::RecycleBin));
    }

    #[test]
    fn procedural_icons_respect_premultiplied_invariant() {
        for icon in [
            IconImage::procedural_app_badge("Terminal", 1, 64),
            IconImage::start_menu_icon(64),
            IconImage::bluetooth_icon(64),
            IconImage::taskbar_toggle_icon(64, true),
            IconImage::taskbar_toggle_icon(64, false),
            IconImage::weather_tile_icon(64, WeatherCondition::ClearDay),
            IconImage::weather_tile_icon(64, WeatherCondition::ClearNight),
            IconImage::weather_tile_icon(64, WeatherCondition::PartlyCloudyDay),
            IconImage::weather_tile_icon(64, WeatherCondition::Rain),
            IconImage::weather_tile_icon(64, WeatherCondition::Storm),
            IconImage::weather_tile_icon(64, WeatherCondition::Snow),
            IconImage::clock_tile_background(88, 64, true),
            IconImage::clock_tile_background(88, 64, false),
            IconImage::show_desktop_icon(64),
            IconImage::recycle_bin_icon(64),
        ] {
            for &px in &icon.bgra_premul {
                let (r, g, b, a) = unpack_bgra(px);
                assert!(
                    r <= a && g <= a && b <= a,
                    "invalid premul pixel {r},{g},{b},{a}"
                );
            }
        }
    }
}
