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

    pub fn wifi_icon(size: u32) -> Self {
        let size = size.max(16);
        let mut pixels = vec![0u32; (size * size) as usize];
        let s = size as f32;
        let cx = s * 0.5;
        let cy = s * 0.5;
        let half = s * 0.44;
        let radius = s * 0.21;

        // 42-degree half-cone for crisp concentric Wi-Fi waves
        let sin_t = 42.0_f32.to_radians().sin();
        let cos_t = 42.0_f32.to_radians().cos();
        let origin_y = cy + s * 0.175;
        let stroke = s * 0.033;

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
                let mut r = lerp_u8(24, 10, ty) as f32 + tx * 8.0;
                let mut g = lerp_u8(192, 118, ty) as f32;
                let mut b = lerp_u8(238, 192, ty) as f32;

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

                // Exact round-capped upward circular arcs + base signal dot
                let adx = (fx - cx).abs();
                let dy = origin_y - fy;
                let mut d_wifi = sd_circle_px(fx, fy, cx, origin_y, s * 0.044);
                for arc_r in [s * 0.135, s * 0.232, s * 0.328] {
                    let d_arc = if cos_t * adx <= sin_t * dy {
                        (adx.hypot(dy) - arc_r).abs() - stroke
                    } else {
                        (adx - arc_r * sin_t).hypot(dy - arc_r * cos_t) - stroke
                    };
                    d_wifi = d_wifi.min(d_arc);
                }

                let wcov = smooth_cov(d_wifi);
                if wcov > 0.0 {
                    r = r * (1.0 - wcov) + 250.0 * wcov;
                    g = g * (1.0 - wcov) + 254.0 * wcov;
                    b = b * (1.0 - wcov) + 255.0 * wcov;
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

    pub fn volume_tile_icon(size: u32, level: AudioVolumeLevel) -> Self {
        let size = size.max(16);
        let mut pixels = vec![0u32; (size * size) as usize];
        let s = size as f32;
        let cx = s * 0.5;
        let cy = s * 0.5;
        let half = s * 0.43;
        let radius = s * 0.22;

        let (top_c, bot_c) = match level {
            AudioVolumeLevel::Muted => ((118u8, 62u8, 82u8), (64u8, 30u8, 44u8)),
            _ => ((42u8, 128u8, 242u8), (22u8, 68u8, 178u8)),
        };

        let spk_y = s * 0.35;
        let spk_x = s * 0.38;

        for y in 0..size {
            let fy = y as f32 + 0.5;
            let ty = ((fy - (cy - half)) / (half * 2.0)).clamp(0.0, 1.0);
            for x in 0..size {
                let fx = x as f32 + 0.5;
                let sdf = sd_rounded_box_px(fx, fy, cx, cy, half, half, radius);
                let cov = smooth_cov(sdf);
                if cov <= 0.0 {
                    continue;
                }

                let mut r = lerp_u8(top_c.0, bot_c.0, ty) as f32;
                let mut g = lerp_u8(top_c.1, bot_c.1, ty) as f32;
                let mut b = lerp_u8(top_c.2, bot_c.2, ty) as f32;

                if sdf > -1.3 && sdf <= 0.0 {
                    let rim = 0.28 * (1.0 - ty * 0.65);
                    r += (255.0 - r) * rim;
                    g += (255.0 - g) * rim;
                    b += (255.0 - b) * rim;
                }

                // Speaker body + flared acoustic cone in top half (leaving bottom for % label)
                let box_d = sd_rounded_box_px(
                    fx,
                    fy,
                    spk_x - s * 0.075,
                    spk_y,
                    s * 0.042,
                    s * 0.055,
                    s * 0.015,
                );
                let cone_t = ((fx - (spk_x - s * 0.05)) / (s * 0.10)).clamp(0.0, 1.0);
                let cone_half_h = s * (0.05 + 0.075 * cone_t);
                let cone_d = (fx - (spk_x - s * 0.005)).abs() - s * 0.052;
                let cone_yd = (fy - spk_y).abs() - cone_half_h;
                let spk_sdf = box_d.min(cone_d.max(cone_yd));
                let mut sym_cov = smooth_cov(spk_sdf);

                // Acoustic wave arcs or mute cross
                match level {
                    AudioVolumeLevel::Muted => {
                        let mx = spk_x + s * 0.135;
                        let arm = s * 0.058;
                        let d1 = sd_segment_px(fx, fy, mx - arm, spk_y - arm, mx + arm, spk_y + arm)
                            - s * 0.019;
                        let d2 = sd_segment_px(fx, fy, mx - arm, spk_y + arm, mx + arm, spk_y - arm)
                            - s * 0.019;
                        let x_cov = smooth_cov(d1.min(d2));
                        if x_cov > 0.0 {
                            r = r * (1.0 - x_cov) + 255.0 * x_cov;
                            g = g * (1.0 - x_cov) + 165.0 * x_cov;
                            b = b * (1.0 - x_cov) + 175.0 * x_cov;
                        }
                    }
                    _ => {
                        let waves = match level {
                            AudioVolumeLevel::Low => 1,
                            AudioVolumeLevel::Medium => 2,
                            AudioVolumeLevel::High => 3,
                            AudioVolumeLevel::Muted => 0,
                        };
                        let arc_cx = spk_x + s * 0.02;
                        let dx = fx - arc_cx;
                        let dy = fy - spk_y;
                        if dx > 0.0 && dy.abs() < dx * 0.92 {
                            let dist = dx.hypot(dy);
                            for wi in 0..waves {
                                let rad = s * (0.095 + wi as f32 * 0.062);
                                let arc_d = (dist - rad).abs() - s * 0.017;
                                sym_cov = sym_cov.max(smooth_cov(arc_d));
                            }
                        }
                    }
                }

                if sym_cov > 0.0 {
                    r = r * (1.0 - sym_cov) + 255.0 * sym_cov;
                    g = g * (1.0 - sym_cov) + 255.0 * sym_cov;
                    b = b * (1.0 - sym_cov) + 255.0 * sym_cov;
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

    pub fn system_utility_tile_icon(
        size: u32,
        has_battery: bool,
        is_charging: bool,
        pct: u8,
    ) -> Self {
        let size = size.max(16);
        let mut pixels = vec![0u32; (size * size) as usize];
        let s = size as f32;
        let cx = s * 0.5;
        let cy = s * 0.5;
        let half = s * 0.43;
        let radius = s * 0.22;

        let (top_c, bot_c) = if has_battery {
            if is_charging || pct >= 30 {
                ((34u8, 178u8, 118u8), (18u8, 108u8, 72u8))
            } else if pct >= 16 {
                ((230u8, 154u8, 36u8), (168u8, 92u8, 16u8))
            } else {
                ((224u8, 68u8, 68u8), (148u8, 32u8, 36u8))
            }
        } else {
            ((46u8, 86u8, 168u8), (24u8, 44u8, 96u8))
        };

        let fill_frac = (pct.min(100) as f32 / 100.0).clamp(0.08, 1.0);

        for y in 0..size {
            let fy = y as f32 + 0.5;
            let ty = ((fy - (cy - half)) / (half * 2.0)).clamp(0.0, 1.0);
            for x in 0..size {
                let fx = x as f32 + 0.5;
                let sdf = sd_rounded_box_px(fx, fy, cx, cy, half, half, radius);
                let cov = smooth_cov(sdf);
                if cov <= 0.0 {
                    continue;
                }

                let mut r = lerp_u8(top_c.0, bot_c.0, ty) as f32;
                let mut g = lerp_u8(top_c.1, bot_c.1, ty) as f32;
                let mut b = lerp_u8(top_c.2, bot_c.2, ty) as f32;

                if sdf > -1.3 && sdf <= 0.0 {
                    let rim = 0.28 * (1.0 - ty * 0.65);
                    r += (255.0 - r) * rim;
                    g += (255.0 - g) * rim;
                    b += (255.0 - b) * rim;
                }

                if has_battery {
                    let by = s * 0.34;
                    let bx = cx - s * 0.02;
                    let outer_b =
                        sd_rounded_box_px(fx, fy, bx, by, s * 0.20, s * 0.105, s * 0.035);
                    let inner_b =
                        sd_rounded_box_px(fx, fy, bx, by, s * 0.168, s * 0.073, s * 0.02);
                    let ring_d = outer_b.max(-inner_b);
                    let cap_d = sd_rounded_box_px(
                        fx,
                        fy,
                        bx + s * 0.222,
                        by,
                        s * 0.018,
                        s * 0.045,
                        s * 0.01,
                    );
                    let frame_cov = smooth_cov(ring_d.min(cap_d));

                    let bar_max_w = s * 0.145;
                    let bar_half_w = bar_max_w * fill_frac;
                    let bar_cx = (bx - bar_max_w) + bar_half_w;
                    let fill_d =
                        sd_rounded_box_px(fx, fy, bar_cx, by, bar_half_w, s * 0.055, s * 0.015);
                    let fill_cov = smooth_cov(fill_d);

                    let sym = frame_cov.max(fill_cov * 0.92);
                    if sym > 0.0 {
                        r = r * (1.0 - sym) + 255.0 * sym;
                        g = g * (1.0 - sym) + 255.0 * sym;
                        b = b * (1.0 - sym) + 255.0 * sym;
                    }

                    if is_charging {
                        let b1 = sd_segment_px(fx, fy, bx + s * 0.02, by - s * 0.08, bx - s * 0.025, by);
                        let b2 = sd_segment_px(fx, fy, bx - s * 0.025, by, bx + s * 0.025, by);
                        let b3 = sd_segment_px(fx, fy, bx + s * 0.025, by, bx - s * 0.02, by + s * 0.08);
                        let bolt_cov = smooth_cov(b1.min(b2).min(b3) - s * 0.016);
                        if bolt_cov > 0.0 {
                            r = r * (1.0 - bolt_cov) + 255.0 * bolt_cov;
                            g = g * (1.0 - bolt_cov) + 232.0 * bolt_cov;
                            b = b * (1.0 - bolt_cov) + 92.0 * bolt_cov;
                        }
                    }
                } else {
                    // Activity / System Monitor pulse waveform in top half
                    let py = s * 0.35;
                    let s1 = sd_segment_px(fx, fy, cx - s * 0.22, py, cx - s * 0.10, py);
                    let s2 = sd_segment_px(fx, fy, cx - s * 0.10, py, cx - s * 0.04, py - s * 0.12);
                    let s3 = sd_segment_px(fx, fy, cx - s * 0.04, py - s * 0.12, cx + s * 0.04, py + s * 0.10);
                    let s4 = sd_segment_px(fx, fy, cx + s * 0.04, py + s * 0.10, cx + s * 0.10, py);
                    let s5 = sd_segment_px(fx, fy, cx + s * 0.10, py, cx + s * 0.22, py);
                    let wave_d = s1.min(s2).min(s3).min(s4).min(s5) - s * 0.020;
                    let w_cov = smooth_cov(wave_d);
                    if w_cov > 0.0 {
                        r = r * (1.0 - w_cov) + 120.0 * w_cov;
                        g = g * (1.0 - w_cov) + 245.0 * w_cov;
                        b = b * (1.0 - w_cov) + 225.0 * w_cov;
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

    pub fn screenshot_icon(size: u32) -> Self {
        let size = size.max(16);
        let mut pixels = vec![0u32; (size * size) as usize];
        let s = size as f32;
        let cx = s * 0.5;
        let cy = s * 0.5;
        let half = s * 0.43;
        let radius = s * 0.22;

        for y in 0..size {
            let fy = y as f32 + 0.5;
            let ty = ((fy - (cy - half)) / (half * 2.0)).clamp(0.0, 1.0);
            for x in 0..size {
                let fx = x as f32 + 0.5;
                let sdf = sd_rounded_box_px(fx, fy, cx, cy, half, half, radius);
                let cov = smooth_cov(sdf);
                if cov <= 0.0 {
                    continue;
                }

                let mut r = lerp_u8(138, 82, ty) as f32;
                let mut g = lerp_u8(92, 46, ty) as f32;
                let mut b = lerp_u8(246, 178, ty) as f32;

                if sdf > -1.3 && sdf <= 0.0 {
                    let rim = 0.28 * (1.0 - ty * 0.65);
                    r += (255.0 - r) * rim;
                    g += (255.0 - g) * rim;
                    b += (255.0 - b) * rim;
                }

                // Crisp viewfinder brackets + center lens ring
                let qx = (fx - cx).abs();
                let qy = (fy - cy).abs();
                let bh = sd_segment_px(qx, qy, s * 0.14, s * 0.24, s * 0.24, s * 0.24);
                let bv = sd_segment_px(qx, qy, s * 0.24, s * 0.14, s * 0.24, s * 0.24);
                let lens = (sd_circle_px(fx, fy, cx, cy, s * 0.095)).abs();
                let dot = sd_circle_px(fx, fy, cx, cy, s * 0.032);
                let sym_d = (bh.min(bv).min(lens) - s * 0.020).min(dot);
                let sym_cov = smooth_cov(sym_d);
                if sym_cov > 0.0 {
                    r = r * (1.0 - sym_cov) + 255.0 * sym_cov;
                    g = g * (1.0 - sym_cov) + 255.0 * sym_cov;
                    b = b * (1.0 - sym_cov) + 255.0 * sym_cov;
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioVolumeLevel {
    Muted,
    Low,
    Medium,
    High,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioSnapshot {
    pub volume_pct: u8,
    pub muted: bool,
    pub device_name: String,
    pub available: bool,
}

impl Default for AudioSnapshot {
    fn default() -> Self {
        Self {
            volume_pct: 65,
            muted: false,
            device_name: "System Audio".to_string(),
            available: true,
        }
    }
}

impl AudioSnapshot {
    pub fn level(&self) -> AudioVolumeLevel {
        if !self.available || self.muted || self.volume_pct == 0 {
            AudioVolumeLevel::Muted
        } else if self.volume_pct <= 33 {
            AudioVolumeLevel::Low
        } else if self.volume_pct <= 67 {
            AudioVolumeLevel::Medium
        } else {
            AudioVolumeLevel::High
        }
    }

    pub fn short_label(&self) -> String {
        if !self.available {
            "--".to_string()
        } else if self.muted {
            "TẮT".to_string()
        } else {
            format!("{}%", self.volume_pct.min(100))
        }
    }

    pub fn tooltip_text(&self) -> String {
        if !self.available {
            "Âm thanh: Không tìm thấy thiết bị đầu ra".to_string()
        } else if self.muted {
            format!(
                "Âm thanh: Đã tắt tiếng ({}%) • {} (Cuộn chuột chỉnh âm lượng)",
                self.volume_pct.min(100),
                self.device_name
            )
        } else {
            format!(
                "Âm thanh: {}% • {} (Cuộn chuột chỉnh âm lượng)",
                self.volume_pct.min(100),
                self.device_name
            )
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SystemSnapshot {
    pub cpu_pct: u8,
    pub ram_pct: u8,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub has_battery: bool,
    pub battery_pct: u8,
    pub is_charging: bool,
}

impl Default for SystemSnapshot {
    fn default() -> Self {
        Self {
            cpu_pct: 8,
            ram_pct: 42,
            ram_used_gb: 6.7,
            ram_total_gb: 16.0,
            has_battery: false,
            battery_pct: 100,
            is_charging: false,
        }
    }
}

impl SystemSnapshot {
    pub fn primary_pct(&self) -> u8 {
        if self.has_battery {
            self.battery_pct.min(100)
        } else {
            self.ram_pct.min(100)
        }
    }

    pub fn short_label(&self) -> String {
        format!("{}%", self.primary_pct())
    }

    pub fn tooltip_text(&self) -> String {
        if self.has_battery {
            let state = if self.is_charging {
                "Đang sạc"
            } else {
                "Dùng pin"
            };
            format!(
                "Pin: {}% ({}) • CPU {}% • RAM {}% ({:.1}/{:.1} GB)",
                self.battery_pct.min(100),
                state,
                self.cpu_pct.min(100),
                self.ram_pct.min(100),
                self.ram_used_gb,
                self.ram_total_gb
            )
        } else {
            format!(
                "Hệ thống: CPU {}% • RAM {}% ({:.1}/{:.1} GB) — Tiện ích nhanh",
                self.cpu_pct.min(100),
                self.ram_pct.min(100),
                self.ram_used_gb,
                self.ram_total_gb
            )
        }
    }
}

#[derive(Clone, Debug)]
pub struct RunningAppGroup {
    pub key: String,
    pub title: String,
    pub exe_path: String,
    pub aumid: Option<String>,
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
        aumid: Option<String>,
        pinned: bool,
        hwnds: Vec<isize>,
        window_titles: Vec<(isize, String)>,
        is_active: bool,
    },
    Separator,
    Wifi,
    Bluetooth,
    Volume {
        volume_pct: u8,
        muted: bool,
        short_label: String,
    },
    SystemUtility {
        short_label: String,
        has_battery: bool,
        is_charging: bool,
        pct: u8,
    },
    RamCleaner {
        usage_pct: u8,
        phase: crate::ram_cleaner::RamCleanerPhase,
        short_label: String,
    },
    Screenshot,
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
    let lower_full = trimmed.to_ascii_lowercase();
    if let Some(aumid_part) = lower_full.strip_prefix("shell:appsfolder\\") {
        return aumid_part.trim().to_string();
    }
    if let Some(aumid_part) = lower_full.strip_prefix("shell:appsfolder/") {
        return aumid_part.trim().to_string();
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

fn canonicalize_aumid_key(lower_aumid: &str) -> String {
    let (family, app_id) = lower_aumid
        .split_once('!')
        .unwrap_or((lower_aumid, ""));
    let pkg_name = family.split('_').next().unwrap_or(family);

    if pkg_name.starts_with("microsoft.gamingapp")
        || pkg_name.starts_with("microsoft.xboxapp")
        || app_id == "microsoft.xbox.app"
    {
        return "xbox".to_string();
    }
    if pkg_name.starts_with("spotifyab.spotifymusic") || app_id == "spotify" {
        return "spotify".to_string();
    }
    if pkg_name.starts_with("microsoft.windowsterminal") {
        return "windowsterminal".to_string();
    }
    if pkg_name.starts_with("windows.immersivecontrolpanel") {
        return "ms-settings".to_string();
    }
    if pkg_name.starts_with("microsoft.windowsstore") {
        return "winstore".to_string();
    }
    if pkg_name.starts_with("microsoft.windowscalculator") {
        return "calculator".to_string();
    }
    if pkg_name.starts_with("microsoft.windows.photos") {
        return "photos".to_string();
    }
    if !app_id.is_empty() && app_id != "app" && !app_id.starts_with("app.") {
        let tail = app_id.rsplit('.').next().unwrap_or(app_id);
        if !tail.is_empty() && tail != "app" {
            return tail.to_string();
        }
    }
    pkg_name
        .rsplit('.')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(pkg_name)
        .to_string()
}

/// Maps Windows launcher stubs, MSIX/Store AUMIDs, localized UWP titles, and common
/// shortcut names to the same canonical app key as their actual running process.
pub fn canonical_app_key(path_or_name: &str) -> String {
    let norm = normalize_app_key(path_or_name);
    if norm.contains('!') {
        return canonicalize_aumid_key(&norm);
    }
    match norm.as_str() {
        "xboxpcapp" | "xboxapp" | "xbox" | "xbox:" | "xbox app" | "uwp:xbox" => {
            "xbox".to_string()
        }
        "wt" | "windowsterminal" | "windows terminal" => "windowsterminal".to_string(),
        "ms-settings:" | "ms-settings" | "systemsettings" | "uwp:settings" | "uwp:cài đặt" => {
            "ms-settings".to_string()
        }
        "winstore.app" | "microsoft store" | "uwp:microsoft store" => "winstore".to_string(),
        "calculatorapp" | "calc" | "calculator" | "uwp:calculator" | "uwp:máy tính" => {
            "calculator".to_string()
        }
        "photos" | "microsoft.photos" | "uwp:photos" => "photos".to_string(),
        "spotify:" | "spotify music" | "spotify" => "spotify".to_string(),
        "microsoft edge" | "msedge" => "msedge".to_string(),
        "google chrome" | "chrome" => "chrome".to_string(),
        "visual studio code" | "vs code" | "vscode" | "code" => "code".to_string(),
        "file explorer" | "windows explorer" | "explorer" => "explorer".to_string(),
        "mozilla firefox" | "firefox" => "firefox".to_string(),
        "brave browser" | "brave" => "brave".to_string(),
        "windows powershell" | "powershell" => "powershell".to_string(),
        _ => norm,
    }
}

/// Returns true when `path` points inside the protected `Program Files\WindowsApps\<Package>`
/// installation directory (which Windows forbids launching directly via `CreateProcess`/`ShellExecute`
/// and instead requires `shell:AppsFolder\<AUMID>` or an AppExecutionAlias).
pub fn is_program_files_windows_apps_path(path: &str) -> bool {
    let norm = path.trim().trim_matches('"').replace('/', "\\").to_ascii_lowercase();
    if !norm.contains("\\windowsapps\\") {
        return false;
    }
    // `%LOCALAPPDATA%\Microsoft\WindowsApps\<alias>.exe` is an AppExecutionAlias (directly runnable),
    // whereas `Program Files\WindowsApps\<PackageFullName>\...` is a restricted MSIX package folder.
    !norm.contains("\\appdata\\local\\microsoft\\windowsapps\\")
        && extract_windows_apps_package_full_name(path).is_some()
}

pub fn extract_windows_apps_package_full_name(path: &str) -> Option<String> {
    let clean = path.trim().trim_matches('"').replace('/', "\\");
    let lower = clean.to_ascii_lowercase();
    let marker = "\\windowsapps\\";
    let idx = lower.find(marker)?;
    let after = &clean[idx + marker.len()..];
    let pkg_folder = after.split('\\').next()?.trim();
    // MSIX PackageFullName has 5 underscore-separated parts: Name_Version_Arch_ResourceId_PublisherId
    if pkg_folder.matches('_').count() >= 4 {
        Some(pkg_folder.to_string())
    } else {
        None
    }
}

fn extract_xml_attr(tag: &str, attr_name: &str) -> Option<String> {
    let lower_tag = tag.to_ascii_lowercase();
    let needle = format!("{}=", attr_name.to_ascii_lowercase());
    let mut search_from = 0usize;
    while let Some(rel) = lower_tag[search_from..].find(&needle) {
        let pos = search_from + rel;
        let prev_ok = pos == 0
            || tag.as_bytes()[pos - 1].is_ascii_whitespace()
            || tag.as_bytes()[pos - 1] == b'<';
        let val_start = pos + needle.len();
        if prev_ok && val_start < tag.len() {
            let quote = tag.as_bytes()[val_start];
            if quote == b'"' || quote == b'\'' {
                let rest = &tag[val_start + 1..];
                if let Some(end) = rest.find(quote as char) {
                    let val = rest[..end].trim();
                    if !val.is_empty() {
                        return Some(val.to_string());
                    }
                }
            }
        }
        search_from = val_start;
    }
    None
}

fn tag_matches_element(tag_lower: &str, elem: &str) -> bool {
    if let Some(after) = tag_lower.strip_prefix('<') {
        let local = after
            .split_once(':')
            .map(|(_, r)| r)
            .unwrap_or(after);
        if let Some(rem) = local.strip_prefix(elem) {
            return rem.is_empty()
                || rem.starts_with('>')
                || rem.starts_with('/')
                || rem.as_bytes()[0].is_ascii_whitespace();
        }
    }
    false
}

/// Extracts `(Application Id, Preferred Logo relative path)` from an MSIX/AppX `AppxManifest.xml`
/// or Gaming Services `MicrosoftGame.config` (supporting multi-line XML tags).
pub fn parse_appx_manifest_app_id_and_logo(xml: &str) -> (Option<String>, Option<String>) {
    let mut app_id: Option<String> = None;
    let mut visual_logo: Option<String> = None;
    let mut shell_visuals_logo: Option<String> = None;
    let mut package_logo: Option<String> = None;

    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        rest = &rest[lt..];
        let Some(gt) = rest.find('>') else {
            break;
        };
        let tag = &rest[..=gt];
        let tag_lower = tag.to_ascii_lowercase();

        if app_id.is_none() && tag_matches_element(&tag_lower, "application") {
            app_id = extract_xml_attr(tag, "Id");
        }
        if visual_logo.is_none() && tag_matches_element(&tag_lower, "visualelements") {
            visual_logo = extract_xml_attr(tag, "Square44x44Logo")
                .or_else(|| extract_xml_attr(tag, "SmallLogo"))
                .or_else(|| extract_xml_attr(tag, "Square150x150Logo"))
                .or_else(|| extract_xml_attr(tag, "Logo"));
        }
        if shell_visuals_logo.is_none() && tag_matches_element(&tag_lower, "shellvisuals") {
            shell_visuals_logo = extract_xml_attr(tag, "Square44x44Logo")
                .or_else(|| extract_xml_attr(tag, "Square150x150Logo"))
                .or_else(|| extract_xml_attr(tag, "StoreLogo"));
        }
        if package_logo.is_none() && tag_matches_element(&tag_lower, "logo") && !tag_lower.ends_with("/>") {
            let after_tag = &rest[gt + 1..];
            if let Some(close) = after_tag.find('<') {
                let inner = after_tag[..close].trim();
                if !inner.is_empty() {
                    package_logo = Some(inner.to_string());
                }
            }
        }
        rest = &rest[gt + 1..];
    }

    (app_id, visual_logo.or(shell_visuals_logo).or(package_logo))
}

fn default_known_package_app_id(pkg_name: &str) -> &'static str {
    if pkg_name.eq_ignore_ascii_case("Microsoft.GamingApp")
        || pkg_name.eq_ignore_ascii_case("Microsoft.XboxApp")
    {
        "Microsoft.Xbox.App"
    } else if pkg_name.eq_ignore_ascii_case("SpotifyAB.SpotifyMusic") {
        "Spotify"
    } else if pkg_name.eq_ignore_ascii_case("windows.immersivecontrolpanel") {
        "microsoft.windows.immersivecontrolpanel"
    } else {
        "App"
    }
}

/// Infers `<PackageFamilyName>!<AppId>` directly from an `AppxManifest.xml` for MSIXVC / XboxGames
/// apps installed outside `C:\Program Files\WindowsApps` (e.g. `C:\XboxGames\Xbox App\Content\XboxPcApp.exe`).
pub fn infer_aumid_from_manifest_xml(xml: &str) -> Option<String> {
    let mut identity_name: Option<String> = None;
    let mut publisher: Option<String> = None;

    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        rest = &rest[lt..];
        let Some(gt) = rest.find('>') else {
            break;
        };
        let tag = &rest[..=gt];
        let tag_lower = tag.to_ascii_lowercase();
        if tag_matches_element(&tag_lower, "identity") {
            identity_name = extract_xml_attr(tag, "Name");
            publisher = extract_xml_attr(tag, "Publisher");
            break;
        }
        rest = &rest[gt + 1..];
    }

    let name = identity_name?;
    let pub_hash = if name.eq_ignore_ascii_case("SpotifyAB.SpotifyMusic") {
        Some("zpdnekdrzrea0")
    } else if let Some(pub_dn) = publisher.as_deref() {
        let lower_pub = pub_dn.to_ascii_lowercase();
        if lower_pub.starts_with("cn=microsoft corporation,") {
            Some("8wekyb3d8bbwe")
        } else if lower_pub.starts_with("cn=microsoft windows,") {
            Some("cw5n1h2txyewy")
        } else {
            None
        }
    } else {
        None
    }?;

    let app_id = parse_appx_manifest_app_id_and_logo(xml)
        .0
        .unwrap_or_else(|| default_known_package_app_id(&name).to_string());
    Some(format!("{name}_{pub_hash}!{app_id}"))
}

/// Reconstructs `<PackageFamilyName>!<AppId>` (AUMID) from a `C:\Program Files\WindowsApps\<PackageFullName>\...`
/// path (or embedded `AppxManifest.xml`) so Microsoft Store & Xbox apps can be launched and extract icons reliably.
pub fn infer_aumid_from_windows_apps_path(path: &str, manifest_xml: Option<&str>) -> Option<String> {
    if let Some(pkg_full) = extract_windows_apps_package_full_name(path) {
        let mut parts = pkg_full.split('_');
        let name = parts.next()?.trim();
        let publisher_id = pkg_full.rsplit('_').next()?.trim();
        if !name.is_empty() && !publisher_id.is_empty() {
            let family = format!("{name}_{publisher_id}");
            let manifest_app_id =
                manifest_xml.and_then(|xml| parse_appx_manifest_app_id_and_logo(xml).0);
            let app_id = manifest_app_id
                .unwrap_or_else(|| default_known_package_app_id(name).to_string());
            return Some(format!("{family}!{app_id}"));
        }
    }
    manifest_xml.and_then(infer_aumid_from_manifest_xml)
}

/// Pure safe MS-SHLLINK (`.lnk`) LinkInfo parser that extracts the target executable path
/// when a user drags or pins a `.lnk` shortcut file onto FloatDock.
pub fn parse_lnk_target_path(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 0x4C {
        return None;
    }
    let header_size = u32::from_le_bytes(bytes.get(0..4)?.try_into().ok()?);
    if header_size != 0x4C {
        return None;
    }
    let flags = u32::from_le_bytes(bytes.get(20..24)?.try_into().ok()?);
    let has_id_list = (flags & 0x01) != 0;
    let has_link_info = (flags & 0x02) != 0;
    if !has_link_info {
        return None;
    }

    let mut pos = 0x4Cusize;
    if has_id_list {
        let id_len = u16::from_le_bytes(bytes.get(pos..pos + 2)?.try_into().ok()?) as usize;
        pos = pos.checked_add(2)?.checked_add(id_len)?;
    }

    let li_size = u32::from_le_bytes(bytes.get(pos..pos + 4)?.try_into().ok()?) as usize;
    let li_hdr_size = u32::from_le_bytes(bytes.get(pos + 4..pos + 8)?.try_into().ok()?) as usize;
    let li_flags = u32::from_le_bytes(bytes.get(pos + 8..pos + 12)?.try_into().ok()?);
    if li_size < 0x1C || (li_flags & 0x01) == 0 || pos.checked_add(li_size)? > bytes.len() {
        return None;
    }

    // Prefer Unicode LocalBasePath when LinkInfoHeaderSize >= 0x24
    if li_hdr_size >= 0x24 {
        let uni_off =
            u32::from_le_bytes(bytes.get(pos + 0x1C..pos + 0x20)?.try_into().ok()?) as usize;
        if uni_off > 0 && uni_off < li_size {
            let start = pos + uni_off;
            let end = pos + li_size;
            let mut u16s = Vec::new();
            let mut cur = start;
            while cur + 1 < end {
                let ch = u16::from_le_bytes([bytes[cur], bytes[cur + 1]]);
                if ch == 0 {
                    break;
                }
                u16s.push(ch);
                cur += 2;
            }
            if !u16s.is_empty() {
                return Some(String::from_utf16_lossy(&u16s));
            }
        }
    }

    let ansi_off = u32::from_le_bytes(bytes.get(pos + 0x10..pos + 0x14)?.try_into().ok()?) as usize;
    if ansi_off > 0 && ansi_off < li_size {
        let slice = &bytes[pos + ansi_off..pos + li_size];
        let nul = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
        if nul > 0 {
            return Some(String::from_utf8_lossy(&slice[..nul]).into_owned());
        }
    }
    None
}

pub fn pinned_app_key(p: &PinnedApp) -> String {
    if let Some(aumid) = p.aumid.as_deref() {
        if aumid.contains('!') {
            let ak = canonical_app_key(aumid);
            if !ak.is_empty() {
                return ak;
            }
        }
    }
    let trimmed = p.path.trim().trim_matches('"');
    if trimmed.to_ascii_lowercase().ends_with(".lnk") {
        if let Ok(bytes) = std::fs::read(trimmed) {
            if let Some(target) = parse_lnk_target_path(&bytes) {
                let k = canonical_app_key(&target);
                if !k.is_empty() {
                    return k;
                }
            }
        }
    }
    let k = canonical_app_key(&p.path);
    if k.is_empty() {
        canonical_app_key(&p.name)
    } else {
        k
    }
}

/// Preserves stable first-seen session ordering for both running app groups AND
/// individual windows inside each app group so that focusing, opening, or switching
/// windows/tabs never scrambles dock icon positions or preview card positions.
pub fn stabilize_running_groups(
    groups: &mut Vec<RunningAppGroup>,
    running_order: &mut Vec<String>,
    window_orders: &mut HashMap<String, Vec<isize>>,
) {
    // 1. Canonicalize keys and coalesce any groups sharing a canonical key
    let mut coalesced: Vec<RunningAppGroup> = Vec::with_capacity(groups.len());
    let mut idx_by_key: HashMap<String, usize> = HashMap::with_capacity(groups.len());
    for mut g in groups.drain(..) {
        g.key = canonical_app_key(&g.key);
        if let Some(&idx) = idx_by_key.get(&g.key) {
            let existing = &mut coalesced[idx];
            for (h, t) in g.window_titles {
                if !existing.hwnds.contains(&h) {
                    existing.hwnds.push(h);
                    existing.window_titles.push((h, t));
                }
            }
            if g.is_active {
                existing.is_active = true;
                existing.title = g.title;
            }
            if existing.aumid.is_none() {
                existing.aumid = g.aumid;
            }
            if existing.icon.is_none() {
                existing.icon = g.icon;
            }
        } else {
            idx_by_key.insert(g.key.clone(), coalesced.len());
            coalesced.push(g);
        }
    }

    // 2. Update persistent app-level order (remove closed apps, append newly opened apps at end)
    running_order.retain(|k| idx_by_key.contains_key(k));
    for g in &coalesced {
        if !running_order.iter().any(|k| k == &g.key) {
            running_order.push(g.key.clone());
        }
    }

    let order_lookup: HashMap<&str, usize> = running_order
        .iter()
        .enumerate()
        .map(|(i, k)| (k.as_str(), i))
        .collect();
    coalesced.sort_by_key(|g| order_lookup.get(g.key.as_str()).copied().unwrap_or(usize::MAX));

    // 3. Stabilize per-app window order so window preview cards never swap when switching tabs/windows
    window_orders.retain(|k, _| idx_by_key.contains_key(k));
    for g in &mut coalesced {
        let w_order = window_orders.entry(g.key.clone()).or_default();
        w_order.retain(|h| g.hwnds.contains(h));
        for &h in &g.hwnds {
            if !w_order.contains(&h) {
                w_order.push(h);
            }
        }
        let pos_map: HashMap<isize, usize> = w_order
            .iter()
            .enumerate()
            .map(|(i, &h)| (h, i))
            .collect();
        g.hwnds
            .sort_by_key(|h| pos_map.get(h).copied().unwrap_or(usize::MAX));
        g.window_titles
            .sort_by_key(|(h, _)| pos_map.get(h).copied().unwrap_or(usize::MAX));
    }

    *groups = coalesced;
}

#[inline]
fn deterministic_key_hash(key: &str) -> u32 {
    key.bytes().fold(0x811c_9dc5u32, |acc, b| {
        (acc ^ b as u32).wrapping_mul(0x0100_0193)
    })
}

/// Moves the element at `from` to index `to` via slice rotation.
/// Returns `true` iff `from != to` and both indices are in bounds.
pub fn reorder_slice_element<T>(slice: &mut [T], from: usize, to: usize) -> bool {
    let len = slice.len();
    if from == to || from >= len || to >= len {
        return false;
    }
    if from < to {
        slice[from..=to].rotate_left(1);
    } else {
        slice[to..=from].rotate_right(1);
    }
    true
}

/// Computes the target slot index for a dragged app given ascending horizontal
/// `slot_centers`, the item's `current_slot`, its live horizontal center
/// `drag_center_x`, and a deadzone `hysteresis_px` to prevent boundary jitter.
pub fn compute_reorder_target_slot(
    slot_centers: &[f32],
    current_slot: usize,
    drag_center_x: f32,
    hysteresis_px: f32,
) -> usize {
    let len = slot_centers.len();
    if len == 0 {
        return 0;
    }
    let mut s = current_slot.min(len - 1);
    let h = hysteresis_px.max(0.0);
    while s + 1 < len && drag_center_x > slot_centers[s + 1] + h {
        s += 1;
    }
    while s > 0 && drag_center_x < slot_centers[s - 1] - h {
        s -= 1;
    }
    s
}

#[derive(Clone)]
pub struct UtilIconSet {
    pub start: Arc<IconImage>,
    pub wifi: Arc<IconImage>,
    pub bluetooth: Arc<IconImage>,
    pub screenshot: Arc<IconImage>,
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
            wifi: Arc::new(IconImage::wifi_icon(64)),
            bluetooth: Arc::new(IconImage::bluetooth_icon(64)),
            screenshot: Arc::new(IconImage::screenshot_icon(64)),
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
    pub show_wifi: bool,
    pub show_bluetooth: bool,
    pub show_volume: bool,
    pub audio: &'a AudioSnapshot,
    pub volume_icon: Option<Arc<IconImage>>,
    pub show_system_utility: bool,
    pub system: &'a SystemSnapshot,
    pub system_icon: Option<Arc<IconImage>>,
    pub show_ram_cleaner: bool,
    pub ram_cleaner: &'a crate::ram_cleaner::RamCleanerSnapshot,
    pub ram_cleaner_icon: Option<Arc<IconImage>>,
    pub now_ms: u64,
    pub show_screenshot: bool,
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
    let mut items = Vec::with_capacity(pinned.len() + running.len() + 14);
    let mut running_by_key: HashMap<String, &RunningAppGroup> = HashMap::new();
    let mut running_by_aumid: HashMap<String, &RunningAppGroup> = HashMap::new();
    for group in running {
        let ckey = canonical_app_key(&group.key);
        running_by_key.entry(ckey).or_insert(group);
        if let Some(aumid) = group.aumid.as_deref() {
            running_by_aumid
                .entry(aumid.to_ascii_lowercase())
                .or_insert(group);
        }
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
    let mut seen_pin_ids = HashSet::new();

    for (idx, p) in pinned.iter().enumerate() {
        let key = pinned_app_key(p);
        let pin_id = if seen_pin_ids.insert(key.clone()) {
            format!("pin:{key}")
        } else {
            format!("pin:{key}:{idx}")
        };
        let key_hash = deterministic_key_hash(&key);
        let run_match = p
            .aumid
            .as_deref()
            .and_then(|a| running_by_aumid.get(&a.to_ascii_lowercase()).copied())
            .or_else(|| running_by_key.get(&key).copied());
        if let Some(rm) = run_match {
            matched_keys.insert(canonical_app_key(&rm.key));
            matched_keys.insert(key.clone());
        }

        // Prefer live/real extracted icon over fallback procedural badge
        let icon = pinned_icons
            .get(&key)
            .cloned()
            .or_else(|| pinned_icons.get(&normalize_app_key(&p.path)).cloned())
            .or_else(|| run_match.and_then(|r| r.icon.clone()))
            .or_else(|| Some(Arc::new(IconImage::procedural_app_badge(&p.name, key_hash, 64))));

        let effective_aumid = p
            .aumid
            .clone()
            .or_else(|| run_match.and_then(|r| r.aumid.clone()));

        items.push(DockItem {
            id: pin_id,
            title: p.name.clone(),
            kind: DockItemKind::App {
                key,
                path: p.path.clone(),
                args: p.args.clone(),
                aumid: effective_aumid,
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
        .filter(|r| !matched_keys.contains(&canonical_app_key(&r.key)))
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
        let ckey = canonical_app_key(&group.key);
        let icon = group
            .icon
            .clone()
            .or_else(|| Some(Arc::new(IconImage::procedural_app_badge(&group.title, idx as u32 + 17, 64))));
        items.push(DockItem {
            id: format!("run:{ckey}"),
            title: group.title.clone(),
            kind: DockItemKind::App {
                key: ckey,
                path: group.exe_path.clone(),
                args: None,
                aumid: group.aumid.clone(),
                pinned: false,
                hwnds: group.hwnds.clone(),
                window_titles: group.window_titles.clone(),
                is_active: group.is_active,
            },
            icon,
            width_ratio: 1.0,
        });
    }

    let has_right_section = opts.show_wifi
        || opts.show_bluetooth
        || opts.show_volume
        || opts.show_system_utility
        || opts.show_ram_cleaner
        || opts.show_screenshot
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

    if opts.show_volume {
        let v_icon = opts.volume_icon.clone().unwrap_or_else(|| {
            Arc::new(IconImage::volume_tile_icon(64, opts.audio.level()))
        });
        items.push(DockItem {
            id: "util:volume".to_string(),
            title: opts.audio.tooltip_text(),
            kind: DockItemKind::Volume {
                volume_pct: opts.audio.volume_pct.min(100),
                muted: opts.audio.muted,
                short_label: opts.audio.short_label(),
            },
            icon: Some(v_icon),
            width_ratio: 1.0,
        });
    }

    if opts.show_wifi {
        items.push(DockItem {
            id: "util:wifi".to_string(),
            title: "Wi-Fi & Mạng không dây".to_string(),
            kind: DockItemKind::Wifi,
            icon: Some(util_icons.wifi.clone()),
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

    if opts.show_system_utility {
        let pct = opts.system.primary_pct();
        let s_icon = opts.system_icon.clone().unwrap_or_else(|| {
            Arc::new(IconImage::system_utility_tile_icon(
                64,
                opts.system.has_battery,
                opts.system.is_charging,
                pct,
            ))
        });
        items.push(DockItem {
            id: "util:system".to_string(),
            title: opts.system.tooltip_text(),
            kind: DockItemKind::SystemUtility {
                short_label: opts.system.short_label(),
                has_battery: opts.system.has_battery,
                is_charging: opts.system.is_charging,
                pct,
            },
            icon: Some(s_icon),
            width_ratio: 1.0,
        });
    }

    if opts.show_ram_cleaner {
        let usage_pct = opts.ram_cleaner.usage_pct.min(100);
        let phase = opts.ram_cleaner.phase;
        let r_icon = opts.ram_cleaner_icon.clone().unwrap_or_else(|| {
            Arc::new(crate::ram_cleaner::ram_cleaner_tile_icon(64, usage_pct, phase))
        });
        items.push(DockItem {
            id: "util:ram_cleaner".to_string(),
            title: opts.ram_cleaner.tooltip_text(),
            kind: DockItemKind::RamCleaner {
                usage_pct,
                phase,
                short_label: opts.ram_cleaner.short_label(opts.now_ms),
            },
            icon: Some(r_icon),
            width_ratio: 1.0,
        });
    }

    if opts.show_screenshot {
        items.push(DockItem {
            id: "util:screenshot".to_string(),
            title: "Chụp màn hình nhanh (Win+Shift+S)".to_string(),
            kind: DockItemKind::Screenshot,
            icon: Some(util_icons.screenshot.clone()),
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
        assert_eq!(canonical_app_key("wt.exe"), "windowsterminal");
        assert_eq!(canonical_app_key("WindowsTerminal.exe"), "windowsterminal");
        assert_eq!(canonical_app_key("ms-settings:"), "ms-settings");
        assert_eq!(canonical_app_key("uwp:settings"), "ms-settings");
        assert_eq!(canonical_app_key("uwp:cài đặt"), "ms-settings");
        assert_eq!(canonical_app_key(r"C:\Users\Me\Desktop\Google Chrome.lnk"), "chrome");
        assert_eq!(canonical_app_key(r"C:\Users\Me\Desktop\Visual Studio Code.lnk"), "code");
        assert_eq!(
            canonical_app_key(r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"),
            "spotify"
        );
    }

    #[test]
    fn infers_spotify_and_store_aumid_from_restricted_windows_apps_paths_and_manifests() {
        let spotify_path =
            r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.252.405.0_x64__zpdnekdrzrea0\Spotify.exe";
        assert!(is_program_files_windows_apps_path(spotify_path));
        assert!(!is_program_files_windows_apps_path(
            r"C:\Users\Me\AppData\Local\Microsoft\WindowsApps\Spotify.exe"
        ));
        assert_eq!(
            infer_aumid_from_windows_apps_path(spotify_path, None).as_deref(),
            Some("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify")
        );

        let sample_manifest = r#"
            <?xml version="1.0" encoding="utf-8"?>
            <Package>
              <Properties><Logo>Assets\StoreLogo.png</Logo></Properties>
              <Applications>
                <Application Id="CustomEntry" Executable="App.exe">
                  <uap:VisualElements DisplayName="MyApp" Square44x44Logo="Assets\App44.png" />
                </Application>
              </Applications>
            </Package>
        "#;
        let (app_id, logo) = parse_appx_manifest_app_id_and_logo(sample_manifest);
        assert_eq!(app_id.as_deref(), Some("CustomEntry"));
        assert_eq!(logo.as_deref(), Some(r"Assets\App44.png"));

        let custom_pkg =
            r"C:\Program Files\WindowsApps\Contoso.CoolApp_2.1.0.0_x64__8wekyb3d8bbwe\App.exe";
        assert_eq!(
            infer_aumid_from_windows_apps_path(custom_pkg, Some(sample_manifest)).as_deref(),
            Some("Contoso.CoolApp_8wekyb3d8bbwe!CustomEntry")
        );
    }

    #[test]
    fn merge_deduplicates_pinned_and_running_apps_and_includes_v02_widgets() {
        let pinned = vec![
            PinnedApp {
                name: "Explorer".to_string(),
                path: r"C:\Windows\explorer.exe".to_string(),
                args: None,
                icon_path: None,
                aumid: None,
            },
            PinnedApp {
                name: "Spotify".to_string(),
                path: r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".to_string(),
                args: None,
                icon_path: None,
                aumid: Some("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".to_string()),
            },
        ];
        let running = vec![
            RunningAppGroup {
                key: "explorer".to_string(),
                title: "File Explorer".to_string(),
                exe_path: r"C:\Windows\explorer.exe".to_string(),
                aumid: None,
                hwnds: vec![101, 102],
                window_titles: vec![
                    (101, "Downloads".to_string()),
                    (102, "Documents".to_string()),
                ],
                is_active: true,
                icon: None,
            },
            RunningAppGroup {
                key: "spotify".to_string(),
                title: "Spotify Free".to_string(),
                exe_path: r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.252.0.0_x64__zpdnekdrzrea0\Spotify.exe".to_string(),
                aumid: Some("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".to_string()),
                hwnds: vec![150],
                window_titles: vec![(150, "Spotify Free".to_string())],
                is_active: false,
                icon: None,
            },
            RunningAppGroup {
                key: "code".to_string(),
                title: "VS Code".to_string(),
                exe_path: r"C:\Apps\Code.exe".to_string(),
                aumid: None,
                hwnds: vec![201],
                window_titles: vec![(201, "main.rs - FloatDock".to_string())],
                is_active: false,
                icon: None,
            },
        ];

        let util_icons = UtilIconSet::default();
        let audio = AudioSnapshot {
            volume_pct: 72,
            muted: false,
            device_name: "Realtek Speakers".to_string(),
            available: true,
        };
        let system = SystemSnapshot {
            cpu_pct: 14,
            ram_pct: 48,
            ram_used_gb: 7.7,
            ram_total_gb: 16.0,
            has_battery: true,
            battery_pct: 85,
            is_charging: true,
        };
        let ram_cleaner = crate::ram_cleaner::RamCleanerSnapshot {
            usage_pct: 48,
            ..crate::ram_cleaner::RamCleanerSnapshot::default()
        };
        let weather = WeatherInfo::from_wmo_code(28.0, 0, true, "Hanoi".to_string());
        let clock = ClockSnapshot::from_parts(2026, 12, 7, 1, 9, 7);
        let opts = MergeOptions {
            show_start: true,
            show_wifi: true,
            show_bluetooth: true,
            show_volume: true,
            audio: &audio,
            volume_icon: None,
            show_system_utility: true,
            system: &system,
            system_icon: None,
            show_ram_cleaner: true,
            ram_cleaner: &ram_cleaner,
            ram_cleaner_icon: None,
            now_ms: 0,
            show_screenshot: true,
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

        assert_eq!(merged.len(), 18);
        assert!(matches!(merged[0].kind, DockItemKind::StartMenu));
        assert!(merged[1].is_separator());
        assert!(merged[2].is_running());
        assert_eq!(merged[2].window_count(), 2);
        assert!(merged[2].is_active());
        // Spotify Store app matched its shell:AppsFolder AUMID pin in-place!
        assert!(merged[3].is_running());
        assert_eq!(merged[3].window_count(), 1);
        assert!(merged[4].is_separator());
        assert!(merged[5].is_running());
        assert!(merged[6].is_separator());
        assert!(matches!(merged[7].kind, DockItemKind::Volume { volume_pct: 72, muted: false, .. }));
        assert!(matches!(merged[8].kind, DockItemKind::Wifi));
        assert!(matches!(merged[9].kind, DockItemKind::Bluetooth));
        assert!(matches!(merged[10].kind, DockItemKind::SystemUtility { pct: 85, has_battery: true, .. }));
        assert!(matches!(
            &merged[11].kind,
            DockItemKind::RamCleaner { usage_pct: 48, short_label, .. } if short_label == "48%"
        ));
        assert_eq!(merged[11].id, "util:ram_cleaner");
        assert!(matches!(merged[12].kind, DockItemKind::Screenshot));
        assert!(matches!(merged[13].kind, DockItemKind::ToggleTaskbar { .. }));
        assert!(matches!(merged[14].kind, DockItemKind::Weather { .. }));
        assert!(matches!(merged[15].kind, DockItemKind::Clock { .. }));
        assert!((merged[15].width_ratio - 1.36).abs() < 0.01);
        assert!(matches!(merged[16].kind, DockItemKind::ShowDesktop));
        assert!(matches!(merged[17].kind, DockItemKind::RecycleBin));
    }

    #[test]
    fn stabilize_running_groups_keeps_icon_and_window_positions_fixed_on_z_order_changes() {
        let mut running_order = Vec::new();
        let mut window_orders = HashMap::new();

        // Initial Z-order scan: Discord (windows 10, 11), Spotify (20), Steam (30)
        let mut scan1 = vec![
            RunningAppGroup {
                key: "discord".to_string(),
                title: "Discord".to_string(),
                exe_path: "Discord.exe".to_string(),
                aumid: None,
                hwnds: vec![10, 11],
                window_titles: vec![(10, "General".to_string()), (11, "Voice".to_string())],
                is_active: true,
                icon: None,
            },
            RunningAppGroup {
                key: "spotify".to_string(),
                title: "Spotify".to_string(),
                exe_path: "Spotify.exe".to_string(),
                aumid: None,
                hwnds: vec![20],
                window_titles: vec![(20, "Spotify".to_string())],
                is_active: false,
                icon: None,
            },
            RunningAppGroup {
                key: "steam".to_string(),
                title: "Steam".to_string(),
                exe_path: "steam.exe".to_string(),
                aumid: None,
                hwnds: vec![30],
                window_titles: vec![(30, "Steam".to_string())],
                is_active: false,
                icon: None,
            },
        ];
        stabilize_running_groups(&mut scan1, &mut running_order, &mut window_orders);
        let keys1: Vec<&str> = scan1.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys1, vec!["discord", "spotify", "steam"]);

        // Now user focuses Steam and clicks Discord's 2nd window (11 moves ahead of 10 in EnumWindows Z-order)
        let mut scan2 = vec![
            RunningAppGroup {
                key: "steam".to_string(),
                title: "Steam".to_string(),
                exe_path: "steam.exe".to_string(),
                aumid: None,
                hwnds: vec![30],
                window_titles: vec![(30, "Steam".to_string())],
                is_active: true,
                icon: None,
            },
            RunningAppGroup {
                key: "discord".to_string(),
                title: "Discord".to_string(),
                exe_path: "Discord.exe".to_string(),
                aumid: None,
                hwnds: vec![11, 10],
                window_titles: vec![(11, "Voice".to_string()), (10, "General".to_string())],
                is_active: false,
                icon: None,
            },
            RunningAppGroup {
                key: "spotify".to_string(),
                title: "Spotify".to_string(),
                exe_path: "Spotify.exe".to_string(),
                aumid: None,
                hwnds: vec![20],
                window_titles: vec![(20, "Spotify".to_string())],
                is_active: false,
                icon: None,
            },
        ];
        stabilize_running_groups(&mut scan2, &mut running_order, &mut window_orders);
        let keys2: Vec<&str> = scan2.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys2, vec!["discord", "spotify", "steam"]);
        assert_eq!(scan2[0].hwnds, vec![10, 11]);
        assert_eq!(scan2[0].window_titles[0].0, 10);
        assert_eq!(scan2[0].window_titles[1].0, 11);
    }

    #[test]
    fn procedural_icons_respect_premultiplied_invariant() {
        for icon in [
            IconImage::procedural_app_badge("Terminal", 1, 64),
            IconImage::start_menu_icon(64),
            IconImage::wifi_icon(64),
            IconImage::bluetooth_icon(64),
            IconImage::volume_tile_icon(64, AudioVolumeLevel::Muted),
            IconImage::volume_tile_icon(64, AudioVolumeLevel::Low),
            IconImage::volume_tile_icon(64, AudioVolumeLevel::Medium),
            IconImage::volume_tile_icon(64, AudioVolumeLevel::High),
            IconImage::system_utility_tile_icon(64, true, true, 88),
            IconImage::system_utility_tile_icon(64, true, false, 12),
            IconImage::system_utility_tile_icon(64, false, false, 42),
            IconImage::screenshot_icon(64),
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

    #[test]
    fn xbox_multiline_manifest_and_xboxgames_keys_unify_cleanly() {
        let xbox_manifest = r#"
            <?xml version="1.0" encoding="utf-8"?>
            <Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
                     xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10">
              <Identity
                Name="Microsoft.GamingApp"
                Publisher="CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US"
                Version="2411.1001.6.0" />
              <Applications>
                <Application
                  Id="Microsoft.Xbox.App"
                  Executable="XboxPcApp.exe"
                  EntryPoint="Windows.FullTrustApplication">
                  <uap:VisualElements
                    DisplayName="Xbox"
                    Square150x150Logo="Assets\XboxMedTile.png"
                    Square44x44Logo="Assets\XboxAppList.png" />
                </Application>
              </Applications>
            </Package>
        "#;

        let (app_id, logo) = parse_appx_manifest_app_id_and_logo(xbox_manifest);
        assert_eq!(app_id.as_deref(), Some("Microsoft.Xbox.App"));
        assert_eq!(logo.as_deref(), Some("Assets\\XboxAppList.png"));

        // Infer AUMID from C:\XboxGames\Xbox App\Content\XboxPcApp.exe + AppxManifest.xml
        let xboxgames_exe = r"C:\XboxGames\Xbox App\Content\XboxPcApp.exe";
        let inferred_xboxgames =
            infer_aumid_from_windows_apps_path(xboxgames_exe, Some(xbox_manifest));
        assert_eq!(
            inferred_xboxgames.as_deref(),
            Some("Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App")
        );

        // Infer AUMID from WindowsApps path even when AppxManifest.xml is unreadable (None)
        let winapps_xbox = r"C:\Program Files\WindowsApps\Microsoft.GamingApp_2411.1001.6.0_x64__8wekyb3d8bbwe\XboxPcApp.exe";
        let inferred_no_xml = infer_aumid_from_windows_apps_path(winapps_xbox, None);
        assert_eq!(
            inferred_no_xml.as_deref(),
            Some("Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App")
        );

        // MicrosoftGame.config ShellVisuals fallback
        let game_cfg = r#"<Game configVersion="1"><ShellVisuals DefaultDisplayName="Xbox" Square44x44Logo="Assets\SmallLogo.png"/></Game>"#;
        assert_eq!(
            parse_appx_manifest_app_id_and_logo(game_cfg).1.as_deref(),
            Some("Assets\\SmallLogo.png")
        );

        // Canonical keys unify across all Xbox representations
        for repr in [
            xboxgames_exe,
            winapps_xbox,
            r"shell:AppsFolder\Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App",
            "Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App",
            "Xbox.lnk",
            "uwp:xbox",
        ] {
            assert_eq!(canonical_app_key(repr), "xbox", "failed for {repr}");
        }
    }

    #[test]
    fn reorder_slice_element_rotates_in_both_directions_and_validates_bounds() {
        let mut items = vec!["a", "b", "c", "d", "e"];
        assert!(reorder_slice_element(&mut items, 1, 3));
        assert_eq!(items, vec!["a", "c", "d", "b", "e"]);

        assert!(reorder_slice_element(&mut items, 4, 0));
        assert_eq!(items, vec!["e", "a", "c", "d", "b"]);

        assert!(!reorder_slice_element(&mut items, 2, 2));
        assert!(!reorder_slice_element(&mut items, 0, 5));
        assert!(!reorder_slice_element(&mut items, 5, 0));
        assert_eq!(items, vec!["e", "a", "c", "d", "b"]);

        let mut empty: Vec<i32> = vec![];
        assert!(!reorder_slice_element(&mut empty, 0, 0));
    }

    #[test]
    fn compute_reorder_target_slot_respects_hysteresis_and_multi_slot_jumps() {
        let centers = [100.0, 200.0, 300.0, 400.0];
        let h = 12.0;

        // Inside deadzone around neighbor center -> stay put
        assert_eq!(compute_reorder_target_slot(&centers, 1, 300.0, h), 1);
        assert_eq!(compute_reorder_target_slot(&centers, 1, 311.5, h), 1);
        assert_eq!(compute_reorder_target_slot(&centers, 1, 312.5, h), 2);

        // Moving left requires clearing slot_centers[s - 1] - h
        assert_eq!(compute_reorder_target_slot(&centers, 2, 200.0, h), 2);
        assert_eq!(compute_reorder_target_slot(&centers, 2, 188.5, h), 2);
        assert_eq!(compute_reorder_target_slot(&centers, 2, 187.5, h), 1);

        // Multi-slot jump in one step
        assert_eq!(compute_reorder_target_slot(&centers, 0, 450.0, h), 3);
        assert_eq!(compute_reorder_target_slot(&centers, 3, 50.0, h), 0);

        // Edge cases: empty slice, clamped current_slot, negative hysteresis
        assert_eq!(compute_reorder_target_slot(&[], 0, 100.0, h), 0);
        assert_eq!(compute_reorder_target_slot(&centers, 99, 395.0, h), 3);
        assert_eq!(compute_reorder_target_slot(&centers, 1, 301.0, -5.0), 2);
    }

    #[test]
    fn merge_keeps_stable_pin_ids_and_badge_icons_across_swaps_and_disambiguates_dupes() {
        let make_pin = |name: &str, path: &str| PinnedApp {
            name: name.to_string(),
            path: path.to_string(),
            args: None,
            icon_path: None,
            aumid: None,
        };
        let util_icons = UtilIconSet::default();
        let audio = AudioSnapshot {
            volume_pct: 50,
            muted: false,
            device_name: "Speakers".to_string(),
            available: false,
        };
        let system = SystemSnapshot {
            cpu_pct: 0,
            ram_pct: 0,
            ram_used_gb: 0.0,
            ram_total_gb: 0.0,
            has_battery: false,
            battery_pct: 0,
            is_charging: false,
        };
        let ram_cleaner = crate::ram_cleaner::RamCleanerSnapshot::default();
        let weather = WeatherInfo::from_wmo_code(20.0, 0, true, "City".to_string());
        let clock = ClockSnapshot::from_parts(2026, 12, 28, 1, 12, 0);
        let opts = MergeOptions {
            show_start: false,
            show_wifi: false,
            show_bluetooth: false,
            show_volume: false,
            audio: &audio,
            volume_icon: None,
            show_system_utility: false,
            system: &system,
            system_icon: None,
            show_ram_cleaner: false,
            ram_cleaner: &ram_cleaner,
            ram_cleaner_icon: None,
            now_ms: 0,
            show_screenshot: false,
            show_taskbar_toggle: false,
            windows_taskbar_visible: false,
            show_weather: false,
            weather: &weather,
            weather_unit: WeatherUnit::Celsius,
            weather_icon: None,
            show_clock: false,
            clock: &clock,
            show_desktop: false,
            show_recycle_bin: false,
            is_dark: true,
        };

        let p1 = vec![
            make_pin("Alpha", r"C:\Apps\alpha.exe"),
            make_pin("Beta", r"C:\Apps\beta.exe"),
            make_pin("Alpha Copy", r"C:\Apps\alpha.exe"),
        ];
        let m1 = merge_dock_items(&p1, &[], &HashMap::new(), &opts, &util_icons);
        assert_eq!(m1[0].id, "pin:alpha");
        assert_eq!(m1[1].id, "pin:beta");
        assert_eq!(m1[2].id, "pin:alpha:2");

        // Swap Alpha and Beta order: IDs and procedural fallback badge pixels must stay identical
        let p2 = vec![
            make_pin("Beta", r"C:\Apps\beta.exe"),
            make_pin("Alpha", r"C:\Apps\alpha.exe"),
        ];
        let m2 = merge_dock_items(&p2, &[], &HashMap::new(), &opts, &util_icons);
        assert_eq!(m2[0].id, "pin:beta");
        assert_eq!(m2[1].id, "pin:alpha");
        assert_eq!(m1[0].icon, m2[1].icon);
        assert_eq!(m1[1].icon, m2[0].icon);
    }
}
