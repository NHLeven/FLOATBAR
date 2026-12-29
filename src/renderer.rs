use crate::layout::{ComputedLayout, PreviewPopupLayout, RectF, TooltipLayout};
use crate::model::{blend_over_premul, premul_bgra, IconImage};

#[derive(Clone, Copy, Debug)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub background_opacity: u8,
    pub pill_top_rgba: (u8, u8, u8, u8),
    pub pill_bot_rgba: (u8, u8, u8, u8),
    pub pill_inner_rim_rgba: (u8, u8, u8, u8),
    pub pill_outer_border_rgba: (u8, u8, u8, u8),
    pub pill_shadow_alpha: f32,
    pub separator_rgba: (u8, u8, u8, u8),
    pub dot_rgba: (u8, u8, u8, u8),
    pub dot_active_rgba: (u8, u8, u8, u8),
    pub tooltip_bg_rgba: (u8, u8, u8, u8),
    pub tooltip_border_rgba: (u8, u8, u8, u8),
    pub tooltip_text_argb: u32,
}

impl ThemePalette {
    pub fn dark() -> Self {
        Self {
            is_dark: true,
            background_opacity: 75,
            pill_top_rgba: (34, 38, 48, 176),
            pill_bot_rgba: (20, 22, 28, 192),
            pill_inner_rim_rgba: (255, 255, 255, 62),
            pill_outer_border_rgba: (10, 12, 16, 130),
            pill_shadow_alpha: 0.44,
            separator_rgba: (255, 255, 255, 68),
            dot_rgba: (235, 240, 248, 205),
            dot_active_rgba: (255, 255, 255, 248),
            tooltip_bg_rgba: (28, 31, 38, 226),
            tooltip_border_rgba: (255, 255, 255, 58),
            tooltip_text_argb: 0xFFF5_F7FA,
        }
    }

    pub fn light() -> Self {
        Self {
            is_dark: false,
            background_opacity: 75,
            pill_top_rgba: (248, 250, 254, 192),
            pill_bot_rgba: (226, 232, 242, 206),
            pill_inner_rim_rgba: (255, 255, 255, 165),
            pill_outer_border_rgba: (30, 40, 58, 42),
            pill_shadow_alpha: 0.25,
            separator_rgba: (24, 30, 42, 54),
            dot_rgba: (42, 48, 60, 188),
            dot_active_rgba: (20, 24, 32, 242),
            tooltip_bg_rgba: (246, 248, 252, 236),
            tooltip_border_rgba: (24, 32, 48, 38),
            tooltip_text_argb: 0xFF18_1C24,
        }
    }

    pub fn with_opacity(mut self, opacity_pct: u8) -> Self {
        let pct = opacity_pct.min(100);
        self.background_opacity = pct;
        if pct == 0 {
            self.pill_top_rgba.3 = 0;
            self.pill_bot_rgba.3 = 0;
            self.pill_inner_rim_rgba.3 = 0;
            self.pill_outer_border_rgba.3 = 0;
            self.pill_shadow_alpha = 0.0;
            return self;
        }
        if pct == 75 {
            return self;
        }

        let t = pct as f32 / 100.0;
        let (top_a, bot_a) = if pct == 100 {
            (255u8, 255u8)
        } else {
            let bot = (t * 255.0).round().clamp(3.0, 254.0) as u8;
            let top = ((t * 0.93) * 255.0).round().clamp(2.0, bot as f32) as u8;
            (top, bot)
        };
        self.pill_top_rgba.3 = top_a;
        self.pill_bot_rgba.3 = bot_a;

        let accent_scale = (pct as f32 / 75.0).clamp(0.18, 1.25);
        self.pill_inner_rim_rgba.3 = (self.pill_inner_rim_rgba.3 as f32 * accent_scale)
            .round()
            .clamp(6.0, 255.0) as u8;
        self.pill_outer_border_rgba.3 = (self.pill_outer_border_rgba.3 as f32 * accent_scale)
            .round()
            .clamp(6.0, 255.0) as u8;
        self.pill_shadow_alpha = (self.pill_shadow_alpha * accent_scale).clamp(0.03, 0.62);
        self
    }
}

#[inline]
fn sd_rounded_box(px: f32, py: f32, rect: RectF, radius: f32) -> f32 {
    let half_w = rect.w * 0.5;
    let half_h = rect.h * 0.5;
    let r = radius.min(half_w).min(half_h).max(0.0);
    let cx = rect.x + half_w;
    let cy = rect.y + half_h;
    let qx = (px - cx).abs() - half_w + r;
    let qy = (py - cy).abs() - half_h + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
fn sd_triangle_down(px: f32, py: f32, tip_x: f32, base_y: f32, half_w: f32, height: f32) -> f32 {
    // Signed distance approximation for smooth small downward arrow
    let dy = py - base_y;
    if dy < 0.0 {
        let dx = (px - tip_x).abs() - half_w;
        return dx.max(-dy);
    }
    if dy > height {
        let dx = px - tip_x;
        let oy = dy - height;
        return (dx * dx + oy * oy).sqrt();
    }
    let t = (dy / height).clamp(0.0, 1.0);
    let w_at_y = half_w * (1.0 - t);
    let dx = (px - tip_x).abs() - w_at_y;
    // Scale outward distance by cosine of slope angle (~0.707)
    let slope_scale = height / (height * height + half_w * half_w).sqrt();
    dx * slope_scale
}

#[inline]
fn smooth_cov(sdf: f32) -> f32 {
    (0.5 - sdf).clamp(0.0, 1.0)
}

#[inline]
fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

pub fn render_dock_frame(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    layout: &ComputedLayout,
    items: &[crate::model::DockItem],
    palette: &ThemePalette,
    dpi_scale: f32,
) {
    let expected = (width as usize) * (height as usize);
    if pixels.len() < expected || width == 0 || height == 0 {
        return;
    }

    pixels[..expected].fill(0);

    let dpi = dpi_scale.max(0.5);
    let max_lift = layout.hover_bulge_px.max(0.0);
    if layout.pill_rect.y - max_lift - 24.0 * dpi >= height as f32 {
        return;
    }

    if palette.background_opacity == 0 {
        // 100% visually transparent dock background: write alpha=1 (0.39%) inside lifted pill
        // so Win32 ULW_ALPHA preserves seamless mouse hover & right-click hit-testing across
        // gaps between icons while remaining invisible to the eye and click-through outside.
        draw_invisible_pill_hit_layer(pixels, width, height, layout);
    } else {
        // 1. Pill analytical drop shadow (arches smoothly with hover bulge)
        draw_pill_shadow(
            pixels,
            width,
            height,
            layout,
            palette.pill_shadow_alpha,
            dpi,
        );

        // 2. Frosted glass pill body with liquid-glass hover bulge & spotlight glow
        draw_glass_pill(pixels, width, height, layout, palette, dpi);
    }

    // 2b. Illuminated glass cushion pedestal directly behind the hovered app slot
    if layout.hover_intensity > 0.015 {
        if let Some(slot_rect) = layout.hover_slot_rect {
            draw_hovered_slot_pedestal(
                pixels,
                width,
                height,
                slot_rect,
                layout.hover_intensity,
                palette,
                dpi,
            );
        }
    }

    // 2c. Subtle glass landing-slot well beneath the active drag position
    if palette.background_opacity > 0 {
        if let Some(slot_rect) = layout.drag_drop_slot_rect {
            draw_drag_drop_slot(pixels, width, height, slot_rect, palette, dpi);
        }
    }

    // 3. Separators & non-dragged icons (pass 1)
    for ci in &layout.items {
        if ci.is_separator {
            draw_separator(pixels, width, height, ci.rect, palette.separator_rgba);
            continue;
        }
        if ci.is_dragged {
            continue;
        }

        // Subtle ground shadow beneath icon inside the pill
        draw_icon_ground_shadow(pixels, width, height, ci.rect, palette.is_dark, dpi);

        if let Some(icon) = items.get(ci.index).and_then(|it| it.icon.as_ref()) {
            blit_icon_high_quality(pixels, width, height, icon, ci.rect);
        }

        if let Some((dx, dy)) = ci.dot_center {
            draw_running_dot(
                pixels,
                width,
                height,
                dx,
                dy,
                ci.is_active,
                ci.window_count,
                palette,
                dpi,
            );
        }
    }

    // 3b. Dragged icon on top of neighbors with a deeper, wider floating shadow (pass 2)
    for ci in &layout.items {
        if ci.is_separator || !ci.is_dragged {
            continue;
        }

        draw_dragged_icon_shadow(pixels, width, height, ci.rect, palette.is_dark, dpi);

        if let Some(icon) = items.get(ci.index).and_then(|it| it.icon.as_ref()) {
            blit_icon_high_quality(pixels, width, height, icon, ci.rect);
        }

        if let Some((dx, dy)) = ci.dot_center {
            draw_running_dot(
                pixels,
                width,
                height,
                dx,
                dy,
                ci.is_active,
                ci.window_count,
                palette,
                dpi,
            );
        }
    }

    // 4. Floating tooltip bubble
    if let Some(tip) = &layout.tooltip {
        if tip.alpha > 0.01 {
            draw_tooltip_bubble(pixels, width, height, tip, palette, dpi);
        }
    }
}

fn draw_invisible_pill_hit_layer(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    layout: &ComputedLayout,
) {
    let pill = layout.pill_rect;
    let max_lift = layout.hover_bulge_px.max(0.0);
    let x0 = pill.x.floor().max(0.0) as u32;
    let y0 = (pill.y - max_lift).floor().max(0.0) as u32;
    let x1 = pill.right().ceil().min(width as f32) as u32;
    let y1 = pill.bottom().ceil().min(height as f32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let lifts: Vec<f32> = (x0..x1)
        .map(|x| layout.pill_top_lift_at(x as f32 + 0.5))
        .collect();

    for y in y0..y1 {
        let fy = y as f32 + 0.5;
        let row = (y * width) as usize;
        for (i, x) in (x0..x1).enumerate() {
            let fx = x as f32 + 0.5;
            let lift = lifts[i];
            let local_pill = RectF::new(pill.x, pill.y - lift, pill.w, pill.h + lift);
            if sd_rounded_box(fx, fy, local_pill, layout.corner_radius) <= 0.5 {
                pixels[row + x as usize] = 0x0100_0000;
            }
        }
    }
}

fn draw_pill_shadow(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    layout: &ComputedLayout,
    max_alpha: f32,
    dpi: f32,
) {
    let pill = layout.pill_rect;
    let max_lift = layout.hover_bulge_px.max(0.0);
    let base_shadow = RectF::new(
        pill.x + 2.0 * dpi,
        pill.y + 5.5 * dpi,
        (pill.w - 4.0 * dpi).max(8.0),
        pill.h,
    );
    let blur = 18.0 * dpi;
    let x0 = (base_shadow.x - blur).floor().max(0.0) as u32;
    let y0 = (base_shadow.y - max_lift - blur * 0.5).floor().max(0.0) as u32;
    let x1 = (base_shadow.right() + blur).ceil().min(width as f32) as u32;
    let y1 = (base_shadow.bottom() + blur).ceil().min(height as f32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let lifts: Vec<f32> = (x0..x1)
        .map(|x| layout.pill_top_lift_at(x as f32 + 0.5))
        .collect();

    for y in y0..y1 {
        let fy = y as f32 + 0.5;
        let row = (y * width) as usize;
        for (i, x) in (x0..x1).enumerate() {
            let fx = x as f32 + 0.5;
            let lift = lifts[i];
            let shadow_rect = RectF::new(
                base_shadow.x,
                base_shadow.y - lift,
                base_shadow.w,
                base_shadow.h + lift,
            );
            let sdf = sd_rounded_box(fx, fy, shadow_rect, layout.corner_radius);
            if sdf >= blur {
                continue;
            }
            let norm = (sdf.max(0.0) / blur).clamp(0.0, 1.0);
            let alpha_f = (1.0 - norm).powf(2.35) * max_alpha;
            let a = (alpha_f * 255.0).round().clamp(0.0, 255.0) as u8;
            if a > 0 {
                let src = (a as u32) << 24;
                pixels[row + x as usize] = blend_over_premul(pixels[row + x as usize], src);
            }
        }
    }
}

fn draw_glass_pill(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    layout: &ComputedLayout,
    palette: &ThemePalette,
    dpi: f32,
) {
    let pill = layout.pill_rect;
    let radius = layout.corner_radius;
    let max_lift = layout.hover_bulge_px.max(0.0);
    let pad = 2.0 * dpi;
    let x0 = (pill.x - pad).floor().max(0.0) as u32;
    let y0 = (pill.y - max_lift - pad).floor().max(0.0) as u32;
    let x1 = (pill.right() + pad).ceil().min(width as f32) as u32;
    let y1 = (pill.bottom() + pad).ceil().min(height as f32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let (tr, tg, tb, ta) = palette.pill_top_rgba;
    let (br, bg, bb, ba) = palette.pill_bot_rgba;
    let (ir, ig, ib, ia) = palette.pill_inner_rim_rgba;
    let (or, og, ob, oa) = palette.pill_outer_border_rgba;

    let rim_thickness = 1.35 * dpi;
    let outer_thickness = 0.9 * dpi;
    let sigma_spot = (layout.hover_sigma_px * 0.92).max(16.0);

    // Precompute 1D contour lift & horizontal spotlight intensity per X column
    let col_count = (x1 - x0) as usize;
    let mut lifts = Vec::with_capacity(col_count);
    let mut spots = Vec::with_capacity(col_count);
    for x in x0..x1 {
        let fx = x as f32 + 0.5;
        lifts.push(layout.pill_top_lift_at(fx));
        let sp = if let Some(hx) = layout.hover_focus_x {
            let dx = (fx - hx) / sigma_spot;
            if dx.abs() < 2.8 {
                (-0.5 * dx * dx).exp() * layout.hover_intensity.clamp(0.0, 1.0)
            } else {
                0.0
            }
        } else {
            0.0
        };
        spots.push(sp);
    }

    for y in y0..y1 {
        let fy = y as f32 + 0.5;
        let row = (y * width) as usize;

        for (i, x) in (x0..x1).enumerate() {
            let fx = x as f32 + 0.5;
            let lift = lifts[i];
            let spot = spots[i];
            let local_pill = RectF::new(pill.x, pill.y - lift, pill.w, pill.h + lift);
            let sdf = sd_rounded_box(fx, fy, local_pill, radius);
            if sdf > outer_thickness + 1.0 {
                continue;
            }

            let ty = ((fy - local_pill.y) / local_pill.h.max(1.0)).clamp(0.0, 1.0);
            let base_r = lerp_f32(tr as f32, br as f32, ty);
            let base_g = lerp_f32(tg as f32, bg as f32, ty);
            let base_b = lerp_f32(tb as f32, bb as f32, ty);
            let mut base_a = lerp_f32(ta as f32, ba as f32, ty);

            let sheen = (1.0 - ty * 2.4).max(0.0) * if palette.is_dark { 18.0 } else { 12.0 };
            let fill_cov = smooth_cov(sdf);

            let mut out_px = pixels[row + x as usize];

            if fill_cov > 0.0 {
                let mut r = (base_r + sheen).min(255.0);
                let mut g = (base_g + sheen).min(255.0);
                let mut b = (base_b + sheen + 2.0).min(255.0);

                // Radial liquid-glass spotlight glow on the hovered app section
                if spot > 0.005 {
                    let vert_glow = (1.0 - ty * 0.65).clamp(0.25, 1.0);
                    let glow = spot * vert_glow;
                    if palette.is_dark {
                        r = (r + 30.0 * glow).min(255.0);
                        g = (g + 42.0 * glow).min(255.0);
                        b = (b + 62.0 * glow).min(255.0);
                        base_a = (base_a + 22.0 * spot).min(255.0);
                    } else {
                        r = (r + 18.0 * glow).min(255.0);
                        g = (g + 22.0 * glow).min(255.0);
                        b = (b + 30.0 * glow).min(255.0);
                        base_a = (base_a + 18.0 * spot).min(255.0);
                    }
                }

                let a = (base_a * fill_cov).round().clamp(0.0, 255.0) as u8;

                // Inner specular highlight rim (gleams brighter along the raised wave crest)
                if sdf > -rim_thickness {
                    let rim_band = (1.0 - (-sdf).max(0.0) / rim_thickness).clamp(0.0, 1.0);
                    let top_bias = (1.0 - ty * 0.72).clamp(0.22, 1.0);
                    let crest_boost = 1.0 + spot * if palette.is_dark { 1.35 } else { 0.65 };
                    let rim_alpha =
                        ((ia as f32 / 255.0) * rim_band * top_bias * crest_boost).clamp(0.0, 0.92);
                    r = lerp_f32(r, ir as f32, rim_alpha);
                    g = lerp_f32(g, ig as f32, rim_alpha);
                    b = lerp_f32(b, ib as f32, rim_alpha);
                }

                let src = premul_bgra(
                    r.round().clamp(0.0, 255.0) as u8,
                    g.round().clamp(0.0, 255.0) as u8,
                    b.round().clamp(0.0, 255.0) as u8,
                    a,
                );
                out_px = blend_over_premul(out_px, src);
            }

            // Outer 1px hairline border for crisp separation on any wallpaper
            let border_dist = (sdf - 0.15).abs();
            if border_dist < outer_thickness {
                let b_cov = (1.0 - border_dist / outer_thickness).clamp(0.0, 1.0);
                let ba_u8 = (oa as f32 * b_cov).round().clamp(0.0, 255.0) as u8;
                if ba_u8 > 0 {
                    out_px = blend_over_premul(out_px, premul_bgra(or, og, ob, ba_u8));
                }
            }

            pixels[row + x as usize] = out_px;
        }
    }
}

fn draw_hovered_slot_pedestal(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    slot: RectF,
    intensity: f32,
    palette: &ThemePalette,
    dpi: f32,
) {
    let radius = (13.0 * dpi).min(slot.w * 0.34).min(slot.h * 0.34);
    let pad = 2.0 * dpi;
    let x0 = (slot.x - pad).floor().max(0.0) as u32;
    let y0 = (slot.y - pad).floor().max(0.0) as u32;
    let x1 = (slot.right() + pad).ceil().min(width as f32) as u32;
    let y1 = (slot.bottom() + pad).ceil().min(height as f32) as u32;

    let k = intensity.clamp(0.0, 1.0);
    let (fill_top, fill_bot, rim_rgba) = if palette.is_dark {
        ((130.0, 175.0, 255.0, 44.0 * k), (80.0, 115.0, 195.0, 22.0 * k), (210, 232, 255, (92.0 * k) as u8))
    } else {
        ((255.0, 255.0, 255.0, 96.0 * k), (210.0, 226.0, 252.0, 56.0 * k), (95, 138, 220, (78.0 * k) as u8))
    };
    let rim_w = 1.1 * dpi;

    for y in y0..y1 {
        let fy = y as f32 + 0.5;
        let ty = ((fy - slot.y) / slot.h.max(1.0)).clamp(0.0, 1.0);
        let row = (y * width) as usize;

        let r_base = lerp_f32(fill_top.0, fill_bot.0, ty);
        let g_base = lerp_f32(fill_top.1, fill_bot.1, ty);
        let b_base = lerp_f32(fill_top.2, fill_bot.2, ty);
        let a_base = lerp_f32(fill_top.3, fill_bot.3, ty);

        for x in x0..x1 {
            let fx = x as f32 + 0.5;
            let sdf = sd_rounded_box(fx, fy, slot, radius);
            let cov = smooth_cov(sdf);
            if cov <= 0.0 {
                continue;
            }
            let mut out = pixels[row + x as usize];
            let a = (a_base * cov).round().clamp(0.0, 255.0) as u8;
            if a > 0 {
                out = blend_over_premul(
                    out,
                    premul_bgra(
                        r_base.round() as u8,
                        g_base.round() as u8,
                        b_base.round() as u8,
                        a,
                    ),
                );
            }
            if sdf > -rim_w {
                let rb = (1.0 - (-sdf).max(0.0) / rim_w).clamp(0.0, 1.0) * (1.0 - ty * 0.55);
                let ra = (rim_rgba.3 as f32 * rb * cov).round().clamp(0.0, 255.0) as u8;
                if ra > 0 {
                    out = blend_over_premul(
                        out,
                        premul_bgra(rim_rgba.0, rim_rgba.1, rim_rgba.2, ra),
                    );
                }
            }
            pixels[row + x as usize] = out;
        }
    }
}

fn draw_drag_drop_slot(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    slot: RectF,
    palette: &ThemePalette,
    dpi: f32,
) {
    let pad = 2.0 * dpi;
    let well = RectF::new(
        slot.x + pad,
        slot.y + pad,
        (slot.w - pad * 2.0).max(8.0),
        (slot.h - pad * 2.0).max(8.0),
    );
    let radius = (well.w.min(well.h) * 0.22).max(6.0 * dpi);
    let (fill_rgba, border_rgba) = if palette.is_dark {
        ((255, 255, 255, 22), (210, 228, 255, 78))
    } else {
        ((28, 42, 68, 18), (64, 108, 186, 68))
    };
    draw_rounded_rect_fill_border(
        pixels,
        width,
        height,
        well,
        radius,
        fill_rgba,
        border_rgba,
        1.15 * dpi,
    );
}

fn draw_separator(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    rgba: (u8, u8, u8, u8),
) {
    let x0 = rect.x.floor().max(0.0) as u32;
    let y0 = rect.y.floor().max(0.0) as u32;
    let x1 = rect.right().ceil().min(width as f32) as u32;
    let y1 = rect.bottom().ceil().min(height as f32) as u32;
    let radius = (rect.w * 0.5).max(0.5);

    for y in y0..y1 {
        let fy = y as f32 + 0.5;
        let row = (y * width) as usize;
        for x in x0..x1 {
            let fx = x as f32 + 0.5;
            let sdf = sd_rounded_box(fx, fy, rect, radius);
            let cov = smooth_cov(sdf);
            if cov > 0.0 {
                let a = (rgba.3 as f32 * cov).round().clamp(0.0, 255.0) as u8;
                if a > 0 {
                    let src = premul_bgra(rgba.0, rgba.1, rgba.2, a);
                    pixels[row + x as usize] = blend_over_premul(pixels[row + x as usize], src);
                }
            }
        }
    }
}

fn draw_icon_ground_shadow(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    icon_rect: RectF,
    is_dark: bool,
    dpi: f32,
) {
    let cx = icon_rect.center_x();
    let cy = icon_rect.bottom() + 1.0 * dpi;
    let rx = icon_rect.w * 0.36;
    let ry = 3.2 * dpi;
    let max_a = if is_dark { 0.24 } else { 0.14 };

    let x0 = (cx - rx).floor().max(0.0) as u32;
    let y0 = (cy - ry).floor().max(0.0) as u32;
    let x1 = (cx + rx).ceil().min(width as f32) as u32;
    let y1 = (cy + ry).ceil().min(height as f32) as u32;

    for y in y0..y1 {
        let dy = ((y as f32 + 0.5) - cy) / ry;
        let row = (y * width) as usize;
        for x in x0..x1 {
            let dx = ((x as f32 + 0.5) - cx) / rx;
            let d2 = dx * dx + dy * dy;
            if d2 < 1.0 {
                let falloff = (1.0 - d2).powi(2);
                let a = (falloff * max_a * 255.0).round().clamp(0.0, 255.0) as u8;
                if a > 0 {
                    pixels[row + x as usize] =
                        blend_over_premul(pixels[row + x as usize], (a as u32) << 24);
                }
            }
        }
    }
}

fn draw_dragged_icon_shadow(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    icon_rect: RectF,
    is_dark: bool,
    dpi: f32,
) {
    let cx = icon_rect.center_x();
    let cy = icon_rect.bottom() + 4.5 * dpi;
    let rx = icon_rect.w * 0.46;
    let ry = 5.5 * dpi;
    let max_a = if is_dark { 0.42 } else { 0.28 };

    let x0 = (cx - rx).floor().max(0.0) as u32;
    let y0 = (cy - ry).floor().max(0.0) as u32;
    let x1 = (cx + rx).ceil().min(width as f32) as u32;
    let y1 = (cy + ry).ceil().min(height as f32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    for y in y0..y1 {
        let dy = ((y as f32 + 0.5) - cy) / ry;
        let row = (y * width) as usize;
        for x in x0..x1 {
            let dx = ((x as f32 + 0.5) - cx) / rx;
            let d2 = dx * dx + dy * dy;
            if d2 < 1.0 {
                let falloff = (1.0 - d2).powi(2);
                let a = (falloff * max_a * 255.0).round().clamp(0.0, 255.0) as u8;
                if a > 0 {
                    pixels[row + x as usize] =
                        blend_over_premul(pixels[row + x as usize], (a as u32) << 24);
                }
            }
        }
    }
}

fn downsample_2x(icon: &IconImage) -> IconImage {
    let nw = (icon.width / 2).max(1);
    let nh = (icon.height / 2).max(1);
    let mut out = vec![0u32; (nw * nh) as usize];
    for y in 0..nh {
        let sy = (y * 2).min(icon.height - 1);
        let sy1 = (sy + 1).min(icon.height - 1);
        for x in 0..nw {
            let sx = (x * 2).min(icon.width - 1);
            let sx1 = (sx + 1).min(icon.width - 1);
            let p00 = icon.bgra_premul[(sy * icon.width + sx) as usize];
            let p10 = icon.bgra_premul[(sy * icon.width + sx1) as usize];
            let p01 = icon.bgra_premul[(sy1 * icon.width + sx) as usize];
            let p11 = icon.bgra_premul[(sy1 * icon.width + sx1) as usize];

            let a = (((p00 >> 24) & 0xFF)
                + ((p10 >> 24) & 0xFF)
                + ((p01 >> 24) & 0xFF)
                + ((p11 >> 24) & 0xFF)
                + 2)
                / 4;
            let r = ((((p00 >> 16) & 0xFF)
                + ((p10 >> 16) & 0xFF)
                + ((p01 >> 16) & 0xFF)
                + ((p11 >> 16) & 0xFF)
                + 2)
                / 4)
            .min(a);
            let g = ((((p00 >> 8) & 0xFF)
                + ((p10 >> 8) & 0xFF)
                + ((p01 >> 8) & 0xFF)
                + ((p11 >> 8) & 0xFF)
                + 2)
                / 4)
            .min(a);
            let b = (((p00 & 0xFF) + (p10 & 0xFF) + (p01 & 0xFF) + (p11 & 0xFF) + 2) / 4).min(a);
            out[(y * nw + x) as usize] = (a << 24) | (r << 16) | (g << 8) | b;
        }
    }
    IconImage {
        width: nw,
        height: nh,
        bgra_premul: out,
    }
}

pub fn blit_icon_high_quality(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    icon: &IconImage,
    dst: RectF,
) {
    if icon.width == 0 || icon.height == 0 || dst.w <= 1.0 || dst.h <= 1.0 {
        return;
    }

    // Pre-downsample if source is significantly larger than destination to eliminate shimmering
    let mut owned_ds: IconImage;
    let mut src_ref = icon;
    while src_ref.width as f32 > dst.w * 1.9 && src_ref.width >= 32 {
        owned_ds = downsample_2x(src_ref);
        src_ref = &owned_ds;
    }

    let x0 = dst.x.floor().max(0.0) as u32;
    let y0 = dst.y.floor().max(0.0) as u32;
    let x1 = dst.right().ceil().min(width as f32) as u32;
    let y1 = dst.bottom().ceil().min(height as f32) as u32;

    let sw = src_ref.width as f32;
    let sh = src_ref.height as f32;
    let max_sx = (src_ref.width - 1) as i32;
    let max_sy = (src_ref.height - 1) as i32;

    for y in y0..y1 {
        let v = ((y as f32 + 0.5) - dst.y) / dst.h;
        if v < -0.02 || v > 1.02 {
            continue;
        }
        let sy_f = (v * sh - 0.5).clamp(0.0, (src_ref.height - 1) as f32);
        let sy0 = sy_f.floor() as i32;
        let sy1 = (sy0 + 1).min(max_sy);
        let fy = sy_f - sy0 as f32;

        let row = (y * width) as usize;
        for x in x0..x1 {
            let u = ((x as f32 + 0.5) - dst.x) / dst.w;
            if u < -0.02 || u > 1.02 {
                continue;
            }
            let sx_f = (u * sw - 0.5).clamp(0.0, (src_ref.width - 1) as f32);
            let sx0 = sx_f.floor() as i32;
            let sx1 = (sx0 + 1).min(max_sx);
            let fx = sx_f - sx0 as f32;

            let p00 = src_ref.bgra_premul[(sy0 as u32 * src_ref.width + sx0 as u32) as usize];
            let p10 = src_ref.bgra_premul[(sy0 as u32 * src_ref.width + sx1 as u32) as usize];
            let p01 = src_ref.bgra_premul[(sy1 as u32 * src_ref.width + sx0 as u32) as usize];
            let p11 = src_ref.bgra_premul[(sy1 as u32 * src_ref.width + sx1 as u32) as usize];

            let w00 = (1.0 - fx) * (1.0 - fy);
            let w10 = fx * (1.0 - fy);
            let w01 = (1.0 - fx) * fy;
            let w11 = fx * fy;

            let interp_ch = |shift: u32| -> u32 {
                let c00 = ((p00 >> shift) & 0xFF) as f32;
                let c10 = ((p10 >> shift) & 0xFF) as f32;
                let c01 = ((p01 >> shift) & 0xFF) as f32;
                let c11 = ((p11 >> shift) & 0xFF) as f32;
                (c00 * w00 + c10 * w10 + c01 * w01 + c11 * w11)
                    .round()
                    .clamp(0.0, 255.0) as u32
            };

            let a = interp_ch(24);
            if a == 0 {
                continue;
            }
            let r = interp_ch(16).min(a);
            let g = interp_ch(8).min(a);
            let b = interp_ch(0).min(a);
            let src = (a << 24) | (r << 16) | (g << 8) | b;

            pixels[row + x as usize] = blend_over_premul(pixels[row + x as usize], src);
        }
    }
}

fn draw_running_dot(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    cx: f32,
    cy: f32,
    is_active: bool,
    window_count: usize,
    palette: &ThemePalette,
    dpi: f32,
) {
    let rgba = if is_active {
        palette.dot_active_rgba
    } else {
        palette.dot_rgba
    };

    if window_count >= 2 {
        let sep = 3.6 * dpi;
        let half_w = if is_active { 2.3 * dpi } else { 1.75 * dpi };
        let half_h = 1.85 * dpi;
        let radius = 1.85 * dpi;
        for offset_x in [-sep, sep] {
            draw_single_dot_pill(
                pixels,
                width,
                height,
                RectF::new(cx + offset_x - half_w, cy - half_h, half_w * 2.0, half_h * 2.0),
                radius,
                rgba,
                is_active,
                dpi,
            );
        }
    } else {
        let half_w = if is_active { 3.5 * dpi } else { 2.0 * dpi };
        let half_h = 2.0 * dpi;
        let radius = 2.0 * dpi;
        draw_single_dot_pill(
            pixels,
            width,
            height,
            RectF::new(cx - half_w, cy - half_h, half_w * 2.0, half_h * 2.0),
            radius,
            rgba,
            is_active,
            dpi,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_single_dot_pill(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    radius: f32,
    rgba: (u8, u8, u8, u8),
    is_active: bool,
    dpi: f32,
) {
    let glow = if is_active { 2.5 * dpi } else { 1.0 * dpi };
    let x0 = (rect.x - glow).floor().max(0.0) as u32;
    let y0 = (rect.y - glow).floor().max(0.0) as u32;
    let x1 = (rect.right() + glow).ceil().min(width as f32) as u32;
    let y1 = (rect.bottom() + glow).ceil().min(height as f32) as u32;

    for y in y0..y1 {
        let fy = y as f32 + 0.5;
        let row = (y * width) as usize;
        for x in x0..x1 {
            let fx = x as f32 + 0.5;
            let sdf = sd_rounded_box(fx, fy, rect, radius);
            let cov = smooth_cov(sdf);
            if cov > 0.0 {
                let a = (rgba.3 as f32 * cov).round().clamp(0.0, 255.0) as u8;
                if a > 0 {
                    let src = premul_bgra(rgba.0, rgba.1, rgba.2, a);
                    pixels[row + x as usize] = blend_over_premul(pixels[row + x as usize], src);
                }
            } else if is_active && sdf < glow {
                let g_cov = (1.0 - sdf / glow).powi(2) * 0.25;
                let a = (rgba.3 as f32 * g_cov).round().clamp(0.0, 255.0) as u8;
                if a > 0 {
                    let src = premul_bgra(rgba.0, rgba.1, rgba.2, a);
                    pixels[row + x as usize] = blend_over_premul(pixels[row + x as usize], src);
                }
            }
        }
    }
}

fn draw_tooltip_bubble(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    tip: &TooltipLayout,
    palette: &ThemePalette,
    dpi: f32,
) {
    let rect = tip.pill_rect;
    let radius = (rect.h * 0.34).min(9.0 * dpi);
    let arrow_h = 5.5 * dpi;
    let arrow_half_w = 5.5 * dpi;
    let shadow_blur = 8.0 * dpi;

    let x0 = (rect.x - shadow_blur).floor().max(0.0) as u32;
    let y0 = (rect.y - shadow_blur * 0.5).floor().max(0.0) as u32;
    let x1 = (rect.right() + shadow_blur).ceil().min(width as f32) as u32;
    let y1 = (rect.bottom() + arrow_h + shadow_blur).ceil().min(height as f32) as u32;

    let (br, bg, bb, ba) = palette.tooltip_bg_rgba;
    let (er, eg, eb, ea) = palette.tooltip_border_rgba;
    let alpha_mul = tip.alpha.clamp(0.0, 1.0);

    for y in y0..y1 {
        let fy = y as f32 + 0.5;
        let row = (y * width) as usize;
        for x in x0..x1 {
            let fx = x as f32 + 0.5;
            let sdf_box = sd_rounded_box(fx, fy, rect, radius);
            let sdf_arrow =
                sd_triangle_down(fx, fy, tip.arrow_x, rect.bottom() - 0.8 * dpi, arrow_half_w, arrow_h);
            let sdf = sdf_box.min(sdf_arrow);

            let mut px = pixels[row + x as usize];

            // Soft tooltip drop shadow
            if sdf > 0.0 && sdf < shadow_blur {
                let s_norm = sdf / shadow_blur;
                let sa = ((1.0 - s_norm).powi(2) * 0.24 * alpha_mul * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                if sa > 0 {
                    px = blend_over_premul(px, (sa as u32) << 24);
                }
            }

            let cov = smooth_cov(sdf);
            if cov > 0.0 {
                let a = (ba as f32 * cov * alpha_mul).round().clamp(0.0, 255.0) as u8;
                if a > 0 {
                    px = blend_over_premul(px, premul_bgra(br, bg, bb, a));
                }
            }

            let edge = (sdf - 0.1).abs();
            if edge < 0.95 * dpi {
                let ecov = (1.0 - edge / (0.95 * dpi)).clamp(0.0, 1.0);
                let b_a = (ea as f32 * ecov * alpha_mul).round().clamp(0.0, 255.0) as u8;
                if b_a > 0 {
                    px = blend_over_premul(px, premul_bgra(er, eg, eb, b_a));
                }
            }

            pixels[row + x as usize] = px;
        }
    }
}

#[inline]
fn sd_segment_2d(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = (bax * bax + bay * bay).max(1e-6);
    let h = ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0);
    (pax - bax * h).hypot(pay - bay * h)
}

#[allow(clippy::too_many_arguments)]
fn draw_rounded_rect_fill_border(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    radius: f32,
    fill_rgba: (u8, u8, u8, u8),
    border_rgba: (u8, u8, u8, u8),
    border_w: f32,
) {
    let pad = (border_w + 1.5).ceil();
    let x0 = (rect.x - pad).floor().max(0.0) as u32;
    let y0 = (rect.y - pad).floor().max(0.0) as u32;
    let x1 = (rect.right() + pad).ceil().min(width as f32) as u32;
    let y1 = (rect.bottom() + pad).ceil().min(height as f32) as u32;

    for y in y0..y1 {
        let fy = y as f32 + 0.5;
        let row = (y * width) as usize;
        for x in x0..x1 {
            let fx = x as f32 + 0.5;
            let sdf = sd_rounded_box(fx, fy, rect, radius);
            let mut px = pixels[row + x as usize];

            if fill_rgba.3 > 0 {
                let cov = smooth_cov(sdf);
                if cov > 0.0 {
                    let a = (fill_rgba.3 as f32 * cov).round().clamp(0.0, 255.0) as u8;
                    if a > 0 {
                        px = blend_over_premul(
                            px,
                            premul_bgra(fill_rgba.0, fill_rgba.1, fill_rgba.2, a),
                        );
                    }
                }
            }

            if border_rgba.3 > 0 && border_w > 0.05 {
                let b_dist = (sdf + border_w * 0.35).abs();
                if b_dist < border_w {
                    let b_cov = (1.0 - b_dist / border_w).clamp(0.0, 1.0);
                    let ba = (border_rgba.3 as f32 * b_cov).round().clamp(0.0, 255.0) as u8;
                    if ba > 0 {
                        px = blend_over_premul(
                            px,
                            premul_bgra(border_rgba.0, border_rgba.1, border_rgba.2, ba),
                        );
                    }
                }
            }

            pixels[row + x as usize] = px;
        }
    }
}

/// Renders the opaque glass card surface for the live Window Preview Popup
/// (card frames, active/hover accents, header icons, close buttons, and fallback thumbnail wells).
#[allow(clippy::too_many_arguments)]
pub fn render_preview_popup_surface(
    pixels: &mut [u32],
    popup: &PreviewPopupLayout,
    app_icon: Option<&IconImage>,
    hovered_card: Option<usize>,
    hovered_close: Option<usize>,
    palette: &ThemePalette,
    dpi_scale: f32,
) {
    let width = popup.width;
    let height = popup.height;
    let expected = (width as usize) * (height as usize);
    if pixels.len() < expected || width == 0 || height == 0 {
        return;
    }
    let dpi = dpi_scale.max(0.75);

    // 1. Opaque backdrop gradient matching Dark/Light Glass theme
    let ((tr, tg, tb), (br, bg, bb), outer_border) = if palette.is_dark {
        ((30u8, 34u8, 45u8), (20u8, 23u8, 31u8), (255u8, 255u8, 255u8, 44u8))
    } else {
        ((249u8, 251u8, 255u8), (235u8, 240u8, 248u8), (28u8, 38u8, 56u8, 42u8))
    };

    let h_f = (height.max(1)) as f32;
    for y in 0..height {
        let ty = (y as f32 + 0.5) / h_f;
        let r = lerp_f32(tr as f32, br as f32, ty).round().clamp(0.0, 255.0) as u8;
        let g = lerp_f32(tg as f32, bg as f32, ty).round().clamp(0.0, 255.0) as u8;
        let b = lerp_f32(tb as f32, bb as f32, ty).round().clamp(0.0, 255.0) as u8;
        let px = premul_bgra(r, g, b, 255);
        let row = (y * width) as usize;
        pixels[row..row + width as usize].fill(px);
    }

    draw_rounded_rect_fill_border(
        pixels,
        width,
        height,
        RectF::new(0.5, 0.5, width as f32 - 1.0, height as f32 - 1.0),
        popup.corner_radius,
        (0, 0, 0, 0),
        outer_border,
        1.1 * dpi,
    );

    // 2. Individual window preview cards
    let card_radius = (9.0 * dpi).round();
    let thumb_radius = (6.0 * dpi).round();

    for card in &popup.cards {
        let is_hov = hovered_card == Some(card.index);
        let is_close_hov = hovered_close == Some(card.index);

        let (card_fill, card_border, border_w) = if palette.is_dark {
            if is_hov {
                ((255, 255, 255, 34), (96, 178, 255, 205), 1.35 * dpi)
            } else if card.is_active {
                ((72, 148, 255, 24), (88, 166, 255, 132), 1.15 * dpi)
            } else {
                ((255, 255, 255, 14), (255, 255, 255, 34), 1.0 * dpi)
            }
        } else if is_hov {
            ((255, 255, 255, 220), (36, 122, 236, 195), 1.35 * dpi)
        } else if card.is_active {
            ((232, 242, 255, 195), (42, 128, 238, 138), 1.15 * dpi)
        } else {
            ((255, 255, 255, 155), (28, 38, 56, 28), 1.0 * dpi)
        };

        draw_rounded_rect_fill_border(
            pixels,
            width,
            height,
            card.card_rect,
            card_radius,
            card_fill,
            card_border,
            border_w,
        );

        // Thumbnail screen well (serves as letterbox backdrop & fallback when window has no DWM surface)
        let (well_fill, well_border) = if palette.is_dark {
            ((12, 14, 20, 235), (255, 255, 255, 24))
        } else {
            ((216, 223, 235, 235), (24, 32, 48, 24))
        };
        draw_rounded_rect_fill_border(
            pixels,
            width,
            height,
            card.thumb_rect,
            thumb_radius,
            well_fill,
            well_border,
            0.95 * dpi,
        );

        if let Some(icon) = app_icon {
            blit_icon_high_quality(pixels, width, height, icon, card.icon_rect);
            let fb_sz = (34.0 * dpi).round().min(card.thumb_rect.h * 0.52);
            let fb_rect = RectF::new(
                card.thumb_rect.center_x() - fb_sz * 0.5,
                card.thumb_rect.center_y() - fb_sz * 0.5,
                fb_sz,
                fb_sz,
            );
            blit_icon_high_quality(pixels, width, height, icon, fb_rect);
        }

        // Close `×` button in card header
        if is_close_hov {
            draw_rounded_rect_fill_border(
                pixels,
                width,
                height,
                card.close_rect,
                (5.5 * dpi).round(),
                (228, 62, 62, 244),
                (255, 160, 160, 90),
                0.9 * dpi,
            );
        } else if is_hov {
            let subtle = if palette.is_dark {
                (255, 255, 255, 26)
            } else {
                (20, 28, 42, 18)
            };
            draw_rounded_rect_fill_border(
                pixels,
                width,
                height,
                card.close_rect,
                (5.5 * dpi).round(),
                subtle,
                (0, 0, 0, 0),
                0.0,
            );
        }

        let x_col = if is_close_hov {
            (255u8, 255u8, 255u8, 252u8)
        } else if palette.is_dark {
            if is_hov {
                (232, 238, 248, 224)
            } else {
                (180, 190, 208, 150)
            }
        } else if is_hov {
            (32, 40, 56, 220)
        } else {
            (86, 98, 118, 150)
        };

        let ccx = card.close_rect.center_x();
        let ccy = card.close_rect.center_y();
        let arm = (3.8 * dpi).max(2.5);
        let stroke = (0.85 * dpi).max(0.65);
        let x0 = card.close_rect.x.floor().max(0.0) as u32;
        let y0 = card.close_rect.y.floor().max(0.0) as u32;
        let x1 = card.close_rect.right().ceil().min(width as f32) as u32;
        let y1 = card.close_rect.bottom().ceil().min(height as f32) as u32;
        for y in y0..y1 {
            let fy = y as f32 + 0.5;
            let row = (y * width) as usize;
            for x in x0..x1 {
                let fx = x as f32 + 0.5;
                let d1 = sd_segment_2d(fx, fy, ccx - arm, ccy - arm, ccx + arm, ccy + arm) - stroke;
                let d2 = sd_segment_2d(fx, fy, ccx - arm, ccy + arm, ccx + arm, ccy - arm) - stroke;
                let cov = smooth_cov(d1.min(d2));
                if cov > 0.0 {
                    let a = (x_col.3 as f32 * cov).round().clamp(0.0, 255.0) as u8;
                    if a > 0 {
                        pixels[row + x as usize] = blend_over_premul(
                            pixels[row + x as usize],
                            premul_bgra(x_col.0, x_col.1, x_col.2, a),
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DockConfig;
    use crate::layout::{compute_preview_popup_layout, DockAnimator};
    use crate::model::{unpack_bgra, DockItem, DockItemKind};
    use std::sync::Arc;

    #[test]
    fn rendered_frames_preserve_premul_alpha_and_transparent_margins() {
        let items: Vec<DockItem> = (0..5)
            .map(|i| DockItem {
                id: format!("app:{i}"),
                title: format!("App {i}"),
                kind: DockItemKind::App {
                    key: format!("app{i}"),
                    path: format!("app{i}.exe"),
                    args: None,
                    aumid: None,
                    pinned: true,
                    hwnds: if i == 1 { vec![42, 43] } else { vec![] },
                    window_titles: vec![],
                    is_active: i == 1,
                },
                icon: Some(Arc::new(IconImage::procedural_app_badge("App", i, 64))),
                width_ratio: 1.0,
            })
            .collect();

        let cfg = DockConfig::default();
        let mut anim = DockAnimator::new();
        anim.set_cursor(420.0, 130.0);
        let mut layout = anim.step(0.016, &items, &cfg, 1.0, 900.0, 170.0);
        for _ in 0..35 {
            layout = anim.step(0.016, &items, &cfg, 1.0, 900.0, 170.0);
        }

        let w = 900u32;
        let h = 170u32;
        let mut buf = vec![0u32; (w * h) as usize];

        for palette in [ThemePalette::dark(), ThemePalette::light()] {
            render_dock_frame(&mut buf, w, h, &layout, &items, &palette, 1.0);

            // Top-left corner outside pill & tooltip must be fully transparent (click-through)
            assert_eq!((buf[0] >> 24) & 0xFF, 0);
            assert_eq!((buf[5 * w as usize + 5] >> 24) & 0xFF, 0);

            // Every pixel must satisfy premultiplied alpha invariant
            for &px in &buf {
                let (r, g, b, a) = unpack_bgra(px);
                assert!(r <= a && g <= a && b <= a, "invalid premul pixel {r},{g},{b},{a}");
            }

            // Center of pill must have visible opaque/translucent pixels
            let cx = (layout.pill_rect.center_x() as u32).min(w - 1);
            let cy = (layout.pill_rect.center_y() as u32).min(h - 1);
            assert!(((buf[(cy * w + cx) as usize] >> 24) & 0xFF) > 100);
        }
    }

    #[test]
    fn background_opacity_supports_full_transparent_hit_layer_and_monotonic_alpha() {
        let items: Vec<DockItem> = (0..2)
            .map(|i| DockItem {
                id: format!("app:{i}"),
                title: format!("App {i}"),
                kind: DockItemKind::App {
                    key: format!("app{i}"),
                    path: format!("app{i}.exe"),
                    args: None,
                    aumid: None,
                    pinned: true,
                    hwnds: vec![],
                    window_titles: vec![],
                    is_active: false,
                },
                icon: Some(Arc::new(IconImage::procedural_app_badge("App", i, 64))),
                width_ratio: 1.0,
            })
            .collect();

        let mut cfg = DockConfig::default();
        cfg.icon_spacing = 24.0;
        let mut anim = DockAnimator::new();
        let layout = anim.step(0.016, &items, &cfg, 1.0, 600.0, 160.0);

        let w = 600u32;
        let h = 160u32;
        let mut buf = vec![0u32; (w * h) as usize];

        // Sample a gap pixel squarely inside pill_rect between item 0 and item 1
        let gap_x = ((layout.items[0].rect.right() + layout.items[1].rect.x) * 0.5).round() as u32;
        let gap_y = (layout.pill_rect.y + 4.0).round() as u32;
        let gap_idx = (gap_y * w + gap_x) as usize;

        // 0% opacity: invisible hit-test alpha=1 inside pill gap, 0 outside pill
        let p0 = ThemePalette::dark().with_opacity(0);
        render_dock_frame(&mut buf, w, h, &layout, &items, &p0, 1.0);
        assert_eq!(buf[0], 0);
        assert_eq!(buf[gap_idx], 0x0100_0000);

        // Monotonically increasing alpha across 20% -> 60% -> 100%
        let mut prev_a = 1u8;
        for pct in [20u8, 60, 100] {
            let pal = ThemePalette::dark().with_opacity(pct);
            render_dock_frame(&mut buf, w, h, &layout, &items, &pal, 1.0);
            let (_, _, _, a) = unpack_bgra(buf[gap_idx]);
            assert!(a > prev_a, "expected alpha at {pct}% ({a}) > {prev_a}");
            prev_a = a;
        }
        assert_eq!(prev_a, 255);
    }

    #[test]
    fn preview_popup_surface_renders_valid_opaque_premul_pixels() {
        let wins = vec![(1, "Window A".to_string()), (2, "Window B".to_string())];
        let popup = compute_preview_popup_layout(&wins, 1, 600.0, 920.0, 0, 0, 1920, 1.0)
            .expect("preview layout");
        let icon = IconImage::procedural_app_badge("Chrome", 3, 64);
        let mut buf = vec![0u32; (popup.width * popup.height) as usize];

        for palette in [ThemePalette::dark(), ThemePalette::light()] {
            render_preview_popup_surface(
                &mut buf,
                &popup,
                Some(&icon),
                Some(0),
                Some(1),
                &palette,
                1.0,
            );
            for &px in &buf {
                let (r, g, b, a) = unpack_bgra(px);
                assert_eq!(a, 255);
                assert!(r <= a && g <= a && b <= a);
            }
        }
    }

    #[test]
    fn active_drag_preserves_premul_in_all_modes_and_draws_dragged_icon_on_top() {
        let solid_icon = |r: u8, g: u8, b: u8| {
            Arc::new(IconImage {
                width: 16,
                height: 16,
                bgra_premul: vec![premul_bgra(r, g, b, 255); 16 * 16],
            })
        };
        let items = vec![
            DockItem {
                id: "pin:red".to_string(),
                title: "Red".to_string(),
                kind: DockItemKind::App {
                    key: "red".to_string(),
                    path: "red.exe".to_string(),
                    args: None,
                    aumid: None,
                    pinned: true,
                    hwnds: vec![],
                    window_titles: vec![],
                    is_active: false,
                },
                icon: Some(solid_icon(240, 40, 40)),
                width_ratio: 1.0,
            },
            DockItem {
                id: "pin:blue".to_string(),
                title: "Blue".to_string(),
                kind: DockItemKind::App {
                    key: "blue".to_string(),
                    path: "blue.exe".to_string(),
                    args: None,
                    aumid: None,
                    pinned: true,
                    hwnds: vec![1],
                    window_titles: vec![],
                    is_active: true,
                },
                icon: Some(solid_icon(30, 90, 245)),
                width_ratio: 1.0,
            },
        ];

        let cfg = DockConfig::default();
        let mut anim = DockAnimator::new();
        let rest = anim.step(0.016, &items, &cfg, 1.0, 600.0, 170.0);

        // Drag red icon directly over the blue icon so the two rects overlap
        let blue_cx = rest.items[1].slot_center_x;
        let grab = rest.items[0].rect.w * 0.5;
        anim.start_drag("pin:red".to_string(), rest.items[0].slot_center_x, grab);
        anim.update_drag_x(blue_cx);
        let mut layout = rest;
        for _ in 0..30 {
            layout = anim.step(0.016, &items, &cfg, 1.0, 600.0, 170.0);
        }
        assert!(layout.drag_drop_slot_rect.is_some());
        assert_eq!(layout.dragged_item_index, Some(0));

        let w = 600u32;
        let h = 170u32;
        let mut buf = vec![0u32; (w * h) as usize];

        let modes = [
            ThemePalette::dark(),
            ThemePalette::light(),
            ThemePalette::dark().with_opacity(0),
        ];
        for palette in modes {
            render_dock_frame(&mut buf, w, h, &layout, &items, &palette, 1.0);

            for &px in &buf {
                let (r, g, b, a) = unpack_bgra(px);
                assert!(r <= a && g <= a && b <= a, "invalid premul pixel {r},{g},{b},{a}");
            }

            // Center of the overlapped blue slot must show the dragged red icon on top
            let ox = (layout.items[1].rect.center_x().round() as u32).min(w - 1);
            let oy = (layout.items[1].rect.center_y().round() as u32).min(h - 1);
            let (r, _g, b, a) = unpack_bgra(buf[(oy * w + ox) as usize]);
            assert_eq!(a, 255);
            assert!(r > 200 && b < 80, "expected dragged red icon on top, got r={r} b={b}");

            // At 0% opacity, the vacated landing-slot well must stay invisible hit-layer alpha=1
            if palette.background_opacity == 0 {
                let slot = layout.drag_drop_slot_rect.unwrap();
                let sx = (slot.x + 8.0).round() as u32;
                let sy = (slot.y + 8.0).round() as u32;
                let slot_px = buf[(sy * w + sx) as usize];
                assert_eq!(
                    slot_px, 0x0100_0000,
                    "expected invisible hit-layer inside vacated slot at 0% opacity, got 0x{slot_px:08x}"
                );
            }
        }
    }
}
