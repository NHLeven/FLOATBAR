use crate::island_layout::{ComputedIslandLayout, IslandHitZone};
use crate::layout::RectF;
use crate::media::{
    now_monotonic_ms, MediaIslandPlacement, MediaSnapshot, RepeatMode, SpectrumAnalyzer,
};
use crate::model::{blend_over_premul, premul_bgra, unpack_bgra, IconImage};
use crate::renderer::ThemePalette;

const SPOTIFY_GREEN: (u8, u8, u8) = (29, 185, 84);
const MUTED_RED: (u8, u8, u8) = (224, 72, 72);
const DISCONNECTED_AMBER: (u8, u8, u8) = (245, 166, 35);

#[allow(clippy::too_many_arguments)]
pub fn render_island_frame(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    layout: &ComputedIslandLayout,
    media: &MediaSnapshot,
    palette: &ThemePalette,
    dpi_scale: f32,
    eq_phase: f32,
    active_lyric_idx: Option<usize>,
    active_lyric_progress: f32,
) {
    render_island_frame_v2(
        pixels,
        width,
        height,
        layout,
        media,
        palette,
        dpi_scale,
        eq_phase,
        active_lyric_idx,
        active_lyric_progress,
        false,
        false,
        true,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn render_island_frame_v2(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    layout: &ComputedIslandLayout,
    media: &MediaSnapshot,
    palette: &ThemePalette,
    dpi_scale: f32,
    eq_phase: f32,
    active_lyric_idx: Option<usize>,
    active_lyric_progress: f32,
    translate_enabled: bool,
    show_resume_pill: bool,
    draw_static_lyric_pills: bool,
) {
    let expected = (width as usize) * (height as usize);
    if pixels.len() < expected || width == 0 || height == 0 {
        return;
    }

    pixels[..expected].fill(0);

    let vis_alpha = layout.visibility_alpha.clamp(0.0, 1.0);
    if vis_alpha <= 0.005 {
        return;
    }

    let dpi = dpi_scale.max(0.5);
    let accent = media.accent_rgb;

    // 1. Background shell (or invisible alpha=1 hit layer when opacity == 0%)
    if palette.background_opacity == 0 {
        draw_invisible_shell_hit_layer(pixels, width, height, layout.shell_rect, layout.corner_radius);
    } else {
        draw_shell_shadow(
            pixels,
            width,
            height,
            layout.shell_rect,
            layout.corner_radius,
            palette.pill_shadow_alpha * vis_alpha,
            dpi,
        );
        draw_frosted_shell(
            pixels,
            width,
            height,
            layout.shell_rect,
            layout.corner_radius,
            accent,
            palette,
            vis_alpha,
            dpi,
        );
    }

    // 2. Compact Pill Mode vs Expanded Card Mode
    if layout.expand_t < 0.35 {
        let compact_alpha = ((1.0 - layout.expand_t / 0.35).clamp(0.0, 1.0)) * vis_alpha;
        render_compact_contents(
            pixels,
            width,
            height,
            layout,
            media,
            palette,
            dpi,
            eq_phase,
            compact_alpha,
        );
    } else {
        let content_alpha = (((layout.expand_t - 0.30) / 0.70).clamp(0.0, 1.0)) * vis_alpha;
        render_expanded_contents(
            pixels,
            width,
            height,
            layout,
            media,
            palette,
            dpi,
            active_lyric_idx,
            active_lyric_progress,
            translate_enabled,
            show_resume_pill,
            draw_static_lyric_pills,
            content_alpha,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_compact_contents(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    layout: &ComputedIslandLayout,
    media: &MediaSnapshot,
    palette: &ThemePalette,
    dpi: f32,
    eq_phase: f32,
    alpha: f32,
) {
    if alpha <= 0.01 {
        return;
    }

    // Circular album art (or frosted placeholder with accent dot)
    let art_r = layout.album_rect.w * 0.5;
    draw_album_art_tile(
        pixels,
        width,
        height,
        layout.album_rect,
        art_r,
        media.album_art.as_deref(),
        media.has_track(),
        media.accent_rgb,
        palette.is_dark,
        alpha,
        dpi,
    );

    // 16-Band Real-Time Equalizer Bars or Disconnected Amber Status Dot
    if media.connected || media.has_track() {
        let has_live_fft = media.spectrum.iter().any(|&v| v > 0.005);
        let levels = if has_live_fft {
            media.spectrum
        } else {
            SpectrumAnalyzer::procedural_bands(eq_phase, media.is_playing())
        };
        draw_equalizer_16_bands(
            pixels,
            width,
            height,
            layout.eq_rect,
            &levels,
            media.accent_rgb,
            alpha,
            dpi,
        );
    } else {
        // Amber status dot on left of eq_rect; GDI+ draws "Chờ Spotify..." to its right.
        let dot_r = 3.25 * dpi;
        let dot_cx = layout.eq_rect.x + dot_r + 3.0 * dpi;
        let dot_cy = layout.eq_rect.center_y();
        draw_filled_circle(
            pixels,
            width,
            height,
            dot_cx,
            dot_cy,
            dot_r,
            DISCONNECTED_AMBER,
            alpha,
        );
    }

    // Subtle 1-click Top <-> Dock swap button on right edge of compact pill
    let swap_hovered = layout.hovered_zone == IslandHitZone::TogglePlacement;
    if swap_hovered {
        let hover_rgb = if palette.is_dark { (255, 255, 255) } else { (16, 20, 30) };
        draw_filled_circle(
            pixels,
            width,
            height,
            layout.toggle_place_rect.center_x(),
            layout.toggle_place_rect.center_y(),
            layout.toggle_place_rect.w * 0.5,
            hover_rgb,
            0.16 * alpha,
        );
    }
    let icon_rgb = if palette.is_dark { (230, 236, 245) } else { (34, 40, 52) };
    let icon_a = if swap_hovered { 0.95 } else { 0.65 } * alpha;
    draw_placement_swap_icon(
        pixels,
        width,
        height,
        layout.toggle_place_rect,
        layout.effective_placement,
        icon_rgb,
        icon_a,
        dpi,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_expanded_contents(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    layout: &ComputedIslandLayout,
    media: &MediaSnapshot,
    palette: &ThemePalette,
    dpi: f32,
    active_lyric_idx: Option<usize>,
    active_lyric_progress: f32,
    translate_enabled: bool,
    show_resume_pill: bool,
    draw_static_lyric_pills: bool,
    alpha: f32,
) {
    if alpha <= 0.01 {
        return;
    }

    let primary_rgb = if palette.is_dark {
        (247, 248, 250)
    } else {
        (20, 24, 32)
    };
    let hover_rgb = if palette.is_dark {
        (255, 255, 255)
    } else {
        (16, 20, 32)
    };
    let track_bg_rgb = if palette.is_dark {
        (255, 255, 255)
    } else {
        (24, 30, 44)
    };

    // Row 0: Header — Rounded-square album art + provider pill + Heart / Swap / Collapse
    draw_album_art_tile(
        pixels,
        width,
        height,
        layout.album_rect,
        10.0 * dpi,
        media.album_art.as_deref(),
        media.has_track(),
        media.accent_rgb,
        palette.is_dark,
        alpha,
        dpi,
    );

    if media.has_track() && layout.badge_rect.w > 8.0 && layout.badge_rect.h > 4.0 {
        let badge_rgb = if palette.is_dark { (255, 255, 255) } else { (16, 20, 32) };
        let badge_a = if palette.is_dark { 0.13 } else { 0.09 } * alpha;
        draw_rounded_rect_fill(
            pixels,
            width,
            height,
            layout.badge_rect,
            6.0 * dpi,
            badge_rgb,
            badge_a,
        );
    }

    // Header icon buttons
    draw_icon_button_hover(
        pixels,
        width,
        height,
        layout.like_rect,
        layout.hovered_zone == IslandHitZone::Like,
        hover_rgb,
        alpha,
    );
    let heart_rgb = if media.is_liked {
        media.accent_rgb
    } else {
        primary_rgb
    };
    let heart_a = if media.is_liked { 0.98 } else { 0.52 } * alpha;
    draw_heart_icon(pixels, width, height, layout.like_rect, heart_rgb, heart_a, dpi);

    draw_icon_button_hover(
        pixels,
        width,
        height,
        layout.toggle_place_rect,
        layout.hovered_zone == IslandHitZone::TogglePlacement,
        hover_rgb,
        alpha,
    );
    draw_placement_swap_icon(
        pixels,
        width,
        height,
        layout.toggle_place_rect,
        layout.effective_placement,
        primary_rgb,
        0.82 * alpha,
        dpi,
    );

    draw_icon_button_hover(
        pixels,
        width,
        height,
        layout.collapse_rect,
        layout.hovered_zone == IslandHitZone::ToggleExpand,
        hover_rgb,
        alpha,
    );
    let collapse_up = layout.effective_placement == MediaIslandPlacement::TopCenter;
    draw_chevron_icon(
        pixels,
        width,
        height,
        layout.collapse_rect,
        collapse_up,
        primary_rgb,
        0.82 * alpha,
        dpi,
    );

    // Row 1: Lyrics Container + Active Row Highlight + Karaoke Progress Sweep Bar
    if layout.lyrics_box_rect.h > 8.0 {
        let lbox_bg = if palette.is_dark { (0, 0, 0) } else { (20, 28, 42) };
        let lbox_a = if palette.is_dark { 0.16 } else { 0.07 } * alpha;
        let lbox_border_rgb = if palette.is_dark { (255, 255, 255) } else { (24, 32, 48) };
        let lbox_border_a = if palette.is_dark { 0.11 } else { 0.10 } * alpha;
        draw_rounded_rect_with_border(
            pixels,
            width,
            height,
            layout.lyrics_box_rect,
            15.0 * dpi,
            lbox_bg,
            lbox_a,
            lbox_border_rgb,
            lbox_border_a,
            1.0 * dpi,
        );

        if draw_static_lyric_pills {
            // Highlight hovered non-active lyric row
            for (idx, row_rect) in layout.lyric_row_rects.iter().enumerate() {
                if idx == 1 {
                    continue;
                }
                if layout.hovered_zone == IslandHitZone::LyricLine(idx) && row_rect.h > 2.0 {
                    draw_rounded_rect_fill(
                        pixels,
                        width,
                        height,
                        *row_rect,
                        9.0 * dpi,
                        hover_rgb,
                        0.09 * alpha,
                    );
                }
            }

            // Active center row pill (index 1)
            let active_row = layout.lyric_row_rects[1];
            if active_row.h > 2.0 {
                let active_bg_a = if palette.is_dark { 0.13 } else { 0.10 } * alpha;
                draw_rounded_rect_fill(
                    pixels,
                    width,
                    height,
                    active_row,
                    10.0 * dpi,
                    hover_rgb,
                    active_bg_a,
                );

                // Subtle karaoke sweep bar along the bottom edge of the active lyric pill
                if active_lyric_idx.is_some() {
                    let sweep_w = ((active_row.w - 20.0 * dpi)
                        * active_lyric_progress.clamp(0.0, 1.0))
                    .max(0.0);
                    if sweep_w > 1.5 {
                        let bar_rect = RectF::new(
                            active_row.x + 10.0 * dpi,
                            active_row.bottom() - 2.6 * dpi,
                            sweep_w,
                            2.0 * dpi,
                        );
                        draw_rounded_rect_fill(
                            pixels,
                            width,
                            height,
                            bar_rect,
                            1.0 * dpi,
                            media.accent_rgb,
                            0.72 * alpha,
                        );
                    }
                }
            }
        }

        if show_resume_pill && layout.resume_scroll_rect.w > 8.0 {
            draw_resume_scroll_pill(
                pixels,
                width,
                height,
                layout.resume_scroll_rect,
                layout.hovered_zone == IslandHitZone::ResumeAutoScroll,
                palette.is_dark,
                alpha,
                dpi,
            );
        }
    }

    // Row 2: Seek Slider & White Circular Thumb
    let pos_ms = media.interpolated_position_ms(now_monotonic_ms());
    let progress = if media.duration_ms > 0 {
        (pos_ms as f32 / media.duration_ms as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let track_r = layout.seek_track_rect.h * 0.5;
    draw_rounded_rect_fill(
        pixels,
        width,
        height,
        layout.seek_track_rect,
        track_r,
        track_bg_rgb,
        (if palette.is_dark { 0.20 } else { 0.16 }) * alpha,
    );

    let fill_w = (layout.seek_track_rect.w * progress).max(0.0);
    if fill_w > 1.0 {
        let fill_rect = RectF::new(
            layout.seek_track_rect.x,
            layout.seek_track_rect.y,
            fill_w,
            layout.seek_track_rect.h,
        );
        draw_rounded_rect_fill(
            pixels,
            width,
            height,
            fill_rect,
            track_r,
            media.accent_rgb,
            0.96 * alpha,
        );
    }

    let thumb_cx = layout.seek_track_rect.x + layout.seek_track_rect.w * progress;
    let thumb_cy = layout.seek_track_rect.center_y();
    let thumb_r = if layout.hovered_zone == IslandHitZone::SeekBar {
        6.25 * dpi
    } else {
        5.0 * dpi
    };
    draw_filled_circle(
        pixels,
        width,
        height,
        thumb_cx,
        thumb_cy + 1.0 * dpi,
        thumb_r + 1.2 * dpi,
        (0, 0, 0),
        0.28 * alpha,
    );
    draw_filled_circle(
        pixels,
        width,
        height,
        thumb_cx,
        thumb_cy,
        thumb_r,
        (255, 255, 255),
        alpha,
    );

    // Row 3: A/文 Translate Toggle (left) + Centered Spotify Playback Controls
    if layout.translate_rect.w > 4.0 {
        let tr_hovered = layout.hovered_zone == IslandHitZone::TranslateToggle;
        if translate_enabled {
            draw_filled_circle(
                pixels,
                width,
                height,
                layout.translate_rect.center_x(),
                layout.translate_rect.center_y(),
                (14.0 * dpi).min(layout.translate_rect.w * 0.48),
                hover_rgb,
                (if tr_hovered { 0.22 } else { 0.14 }) * alpha,
            );
            draw_filled_circle(
                pixels,
                width,
                height,
                layout.translate_rect.center_x(),
                layout.translate_rect.bottom() - 2.0 * dpi,
                2.0 * dpi,
                SPOTIFY_GREEN,
                alpha,
            );
        } else {
            draw_icon_button_hover(
                pixels,
                width,
                height,
                layout.translate_rect,
                tr_hovered,
                hover_rgb,
                alpha,
            );
        }
    }

    draw_icon_button_hover(
        pixels,
        width,
        height,
        layout.shuffle_rect,
        layout.hovered_zone == IslandHitZone::Shuffle,
        hover_rgb,
        alpha,
    );
    let shuffle_rgb = if media.is_shuffle {
        SPOTIFY_GREEN
    } else {
        primary_rgb
    };
    let shuffle_a = if media.is_shuffle { 0.98 } else { 0.60 } * alpha;
    draw_shuffle_icon(pixels, width, height, layout.shuffle_rect, shuffle_rgb, shuffle_a, dpi);
    if media.is_shuffle {
        draw_filled_circle(
            pixels,
            width,
            height,
            layout.shuffle_rect.center_x(),
            layout.shuffle_rect.bottom() - 2.2 * dpi,
            2.0 * dpi,
            SPOTIFY_GREEN,
            alpha,
        );
    }

    draw_icon_button_hover(
        pixels,
        width,
        height,
        layout.prev_rect,
        layout.hovered_zone == IslandHitZone::Prev,
        hover_rgb,
        alpha,
    );
    draw_skip_icon(
        pixels,
        width,
        height,
        layout.prev_rect,
        false,
        primary_rgb,
        0.94 * alpha,
        dpi,
    );

    // Play / Pause solid white circle button
    let play_hovered = layout.hovered_zone == IslandHitZone::PlayPause;
    let play_scale = if play_hovered { 1.05 } else { 1.0 };
    let play_r = layout.play_pause_rect.w * 0.5 * play_scale;
    let play_bg = if palette.is_dark {
        if play_hovered { (255, 255, 255) } else { (245, 246, 248) }
    } else {
        if play_hovered { (16, 18, 26) } else { (26, 30, 40) }
    };
    let play_fg = if palette.is_dark {
        (9, 9, 13)
    } else {
        (250, 252, 255)
    };
    draw_filled_circle(
        pixels,
        width,
        height,
        layout.play_pause_rect.center_x(),
        layout.play_pause_rect.center_y(),
        play_r,
        play_bg,
        alpha,
    );
    if media.is_playing() {
        draw_pause_glyph(pixels, width, height, layout.play_pause_rect, play_fg, alpha, dpi);
    } else {
        draw_play_glyph(pixels, width, height, layout.play_pause_rect, play_fg, alpha, dpi);
    }

    draw_icon_button_hover(
        pixels,
        width,
        height,
        layout.next_rect,
        layout.hovered_zone == IslandHitZone::Next,
        hover_rgb,
        alpha,
    );
    draw_skip_icon(
        pixels,
        width,
        height,
        layout.next_rect,
        true,
        primary_rgb,
        0.94 * alpha,
        dpi,
    );

    draw_icon_button_hover(
        pixels,
        width,
        height,
        layout.repeat_rect,
        layout.hovered_zone == IslandHitZone::Repeat,
        hover_rgb,
        alpha,
    );
    let repeat_active = media.repeat_mode != RepeatMode::Off;
    let repeat_rgb = if repeat_active {
        SPOTIFY_GREEN
    } else {
        primary_rgb
    };
    let repeat_a = if repeat_active { 0.98 } else { 0.55 } * alpha;
    draw_repeat_icon(
        pixels,
        width,
        height,
        layout.repeat_rect,
        media.repeat_mode == RepeatMode::Track,
        repeat_rgb,
        repeat_a,
        dpi,
    );
    if repeat_active {
        draw_filled_circle(
            pixels,
            width,
            height,
            layout.repeat_rect.center_x(),
            layout.repeat_rect.bottom() - 2.2 * dpi,
            2.0 * dpi,
            SPOTIFY_GREEN,
            alpha,
        );
    }

    // Row 4: Always-Visible Inline DirectionalVolumeBar
    let vbar_r = layout.vol_bar_rect.h * 0.5;
    let vbar_bg = if palette.is_dark { (255, 255, 255) } else { (16, 22, 34) };
    let vbar_a = if palette.is_dark { 0.11 } else { 0.08 } * alpha;
    let vbar_border_a = if palette.is_dark { 0.18 } else { 0.13 } * alpha;
    draw_rounded_rect_with_border(
        pixels,
        width,
        height,
        layout.vol_bar_rect,
        vbar_r,
        vbar_bg,
        vbar_a,
        vbar_bg,
        vbar_border_a,
        1.0 * dpi,
    );

    // Minus button
    draw_icon_button_hover(
        pixels,
        width,
        height,
        layout.vol_minus_rect,
        layout.hovered_zone == IslandHitZone::VolumeDown,
        hover_rgb,
        alpha,
    );
    draw_minus_icon(
        pixels,
        width,
        height,
        layout.vol_minus_rect,
        primary_rgb,
        0.88 * alpha,
        dpi,
    );

    // Speaker / Mute toggle button
    let show_muted = media.is_muted || media.volume <= 0.005;
    let mute_hovered = layout.hovered_zone == IslandHitZone::VolumeMute;
    let knob_bg = if palette.is_dark {
        if mute_hovered { (255, 255, 255) } else { (245, 247, 250) }
    } else {
        if mute_hovered { (22, 26, 36) } else { (34, 40, 52) }
    };
    let knob_fg = if show_muted {
        MUTED_RED
    } else if palette.is_dark {
        (9, 9, 13)
    } else {
        (248, 250, 254)
    };
    draw_filled_circle(
        pixels,
        width,
        height,
        layout.vol_knob_rect.center_x(),
        layout.vol_knob_rect.center_y(),
        layout.vol_knob_rect.w * 0.48,
        knob_bg,
        alpha,
    );
    draw_speaker_icon(
        pixels,
        width,
        height,
        layout.vol_knob_rect,
        show_muted,
        knob_fg,
        alpha,
        dpi,
    );

    // Volume groove + accent fill + sliding white thumb
    let vol = if media.is_muted {
        0.0
    } else {
        media.volume.clamp(0.0, 1.0)
    };
    let groove_h = 5.5 * dpi;
    let pad = layout.vol_track_rect.h * 0.21;
    let groove_x = layout.vol_track_rect.x + pad;
    let groove_w = (layout.vol_track_rect.w - pad * 2.0).max(8.0);
    let groove_rect = RectF::new(
        groove_x,
        layout.vol_track_rect.center_y() - groove_h * 0.5,
        groove_w,
        groove_h,
    );
    let groove_r = groove_h * 0.5;
    draw_rounded_rect_fill(
        pixels,
        width,
        height,
        groove_rect,
        groove_r,
        track_bg_rgb,
        (if palette.is_dark { 0.18 } else { 0.15 }) * alpha,
    );
    let vol_fill_w = groove_w * vol;
    if vol_fill_w > 1.0 {
        let vfill = RectF::new(groove_rect.x, groove_rect.y, vol_fill_w, groove_rect.h);
        draw_rounded_rect_fill(
            pixels,
            width,
            height,
            vfill,
            groove_r,
            media.accent_rgb,
            0.94 * alpha,
        );
    }
    let vthumb_cx = groove_rect.x + groove_w * vol;
    let vthumb_cy = groove_rect.center_y();
    let vthumb_r = if layout.hovered_zone == IslandHitZone::VolumeTrack {
        6.5 * dpi
    } else {
        5.5 * dpi
    };
    draw_filled_circle(
        pixels,
        width,
        height,
        vthumb_cx,
        vthumb_cy + 1.0 * dpi,
        vthumb_r + 1.0 * dpi,
        (0, 0, 0),
        0.26 * alpha,
    );
    draw_filled_circle(
        pixels,
        width,
        height,
        vthumb_cx,
        vthumb_cy,
        vthumb_r,
        (255, 255, 255),
        alpha,
    );

    // Plus button
    draw_icon_button_hover(
        pixels,
        width,
        height,
        layout.vol_plus_rect,
        layout.hovered_zone == IslandHitZone::VolumeUp,
        hover_rgb,
        alpha,
    );
    draw_plus_icon(
        pixels,
        width,
        height,
        layout.vol_plus_rect,
        primary_rgb,
        0.88 * alpha,
        dpi,
    );
}

// =============================================================================
// Shell, Shadow, Glass & Album Art Primitives
// =============================================================================

fn draw_invisible_shell_hit_layer(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    radius: f32,
) {
    let x0 = rect.x.floor().max(0.0) as u32;
    let y0 = rect.y.floor().max(0.0) as u32;
    let x1 = rect.right().ceil().min(width as f32) as u32;
    let y1 = rect.bottom().ceil().min(height as f32) as u32;
    for y in y0..y1 {
        let fy = y as f32 + 0.5;
        let row = (y * width) as usize;
        for x in x0..x1 {
            let fx = x as f32 + 0.5;
            if sd_rounded_box(fx, fy, rect, radius) <= 0.5 {
                pixels[row + x as usize] = 0x0100_0000;
            }
        }
    }
}

fn draw_shell_shadow(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    shell: RectF,
    radius: f32,
    max_alpha: f32,
    dpi: f32,
) {
    if max_alpha <= 0.005 {
        return;
    }
    let shadow_rect = RectF::new(
        shell.x + 1.5 * dpi,
        shell.y + 5.0 * dpi,
        (shell.w - 3.0 * dpi).max(8.0),
        shell.h,
    );
    let blur = 18.0 * dpi;
    let x0 = (shadow_rect.x - blur).floor().max(0.0) as u32;
    let y0 = (shadow_rect.y - blur * 0.6).floor().max(0.0) as u32;
    let x1 = (shadow_rect.right() + blur).ceil().min(width as f32) as u32;
    let y1 = (shadow_rect.bottom() + blur).ceil().min(height as f32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    for y in y0..y1 {
        let fy = y as f32 + 0.5;
        let row = (y * width) as usize;
        for x in x0..x1 {
            let fx = x as f32 + 0.5;
            let sdf = sd_rounded_box(fx, fy, shadow_rect, radius);
            if sdf >= blur {
                continue;
            }
            let norm = (sdf.max(0.0) / blur).clamp(0.0, 1.0);
            let a = ((1.0 - norm).powf(2.35) * max_alpha * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
            if a > 0 {
                pixels[row + x as usize] =
                    blend_over_premul(pixels[row + x as usize], (a as u32) << 24);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_frosted_shell(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    shell: RectF,
    radius: f32,
    accent: (u8, u8, u8),
    palette: &ThemePalette,
    vis_alpha: f32,
    dpi: f32,
) {
    let pad = 2.0 * dpi;
    let x0 = (shell.x - pad).floor().max(0.0) as u32;
    let y0 = (shell.y - pad).floor().max(0.0) as u32;
    let x1 = (shell.right() + pad).ceil().min(width as f32) as u32;
    let y1 = (shell.bottom() + pad).ceil().min(height as f32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let (tr, tg, tb, ta) = palette.pill_top_rgba;
    let (br, bg, bb, ba) = palette.pill_bot_rgba;
    let (ir, ig, ib, ia) = palette.pill_inner_rim_rgba;
    let (or, og, ob, oa) = palette.pill_outer_border_rgba;

    // Slight accent tint harmonized with FloatDock's palette
    let tint_mix = if palette.is_dark { 0.11 } else { 0.06 };
    let top_r = lerp_f32(tr as f32, accent.0 as f32, tint_mix);
    let top_g = lerp_f32(tg as f32, accent.1 as f32, tint_mix);
    let top_b = lerp_f32(tb as f32, accent.2 as f32, tint_mix);

    let rim_thick = 1.25 * dpi;
    let glow_cx = shell.center_x();
    let glow_cy = shell.y + shell.h * 0.06;
    let glow_rx = (shell.w * 0.80).max(20.0);
    let glow_ry = (shell.h * 0.68).max(16.0);
    let glow_strength = if palette.is_dark { 0.24 } else { 0.12 };
    let sheen_h = (22.0 * dpi).min(shell.h * 0.65);

    for y in y0..y1 {
        let fy = y as f32 + 0.5;
        let ty = ((fy - shell.y) / shell.h.max(1.0)).clamp(0.0, 1.0);
        let base_r = lerp_f32(top_r, br as f32, ty);
        let base_g = lerp_f32(top_g, bg as f32, ty);
        let base_b = lerp_f32(top_b, bb as f32, ty);
        let base_a = lerp_f32(ta as f32, ba as f32, ty) * vis_alpha;

        let dy_g = (fy - glow_cy) / glow_ry;
        let sheen_t = if fy >= shell.y && fy <= shell.y + sheen_h {
            (1.0 - (fy - shell.y) / sheen_h).powf(1.6) * if palette.is_dark { 0.13 } else { 0.24 }
        } else {
            0.0
        };

        let row = (y * width) as usize;
        for x in x0..x1 {
            let fx = x as f32 + 0.5;
            let sdf = sd_rounded_box(fx, fy, shell, radius);
            if sdf > 1.5 {
                continue;
            }

            let body_cov = smooth_cov(sdf);
            if body_cov > 0.0 {
                let dx_g = (fx - glow_cx) / glow_rx;
                let d_g = (dx_g * dx_g + dy_g * dy_g).sqrt();
                let glow_t = ((1.0 - d_g).max(0.0)).powf(1.8) * glow_strength;

                let mut r = base_r + (accent.0 as f32 - base_r) * glow_t;
                let mut g = base_g + (accent.1 as f32 - base_g) * glow_t;
                let mut b = base_b + (accent.2 as f32 - base_b) * glow_t;

                if sheen_t > 0.0 {
                    r += (255.0 - r) * sheen_t;
                    g += (255.0 - g) * sheen_t;
                    b += (255.0 - b) * sheen_t;
                }

                let a = (base_a * body_cov).round().clamp(0.0, 255.0) as u8;
                if a > 0 {
                    let src = premul_bgra(
                        r.round().clamp(0.0, 255.0) as u8,
                        g.round().clamp(0.0, 255.0) as u8,
                        b.round().clamp(0.0, 255.0) as u8,
                        a,
                    );
                    pixels[row + x as usize] = blend_over_premul(pixels[row + x as usize], src);
                }

                // Crisp top-bright inner glass rim
                if sdf > -rim_thick - 0.8 && sdf <= 0.5 {
                    let inner_cov = (1.0 - (sdf + rim_thick * 0.5).abs() / (rim_thick * 0.5 + 0.6))
                        .clamp(0.0, 1.0)
                        * body_cov;
                    let rim_fade = lerp_f32(1.0, 0.34, ty);
                    let ra = (ia as f32 * inner_cov * rim_fade * vis_alpha)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    if ra > 0 {
                        let rim_src = premul_bgra(ir, ig, ib, ra);
                        pixels[row + x as usize] =
                            blend_over_premul(pixels[row + x as usize], rim_src);
                    }
                }
            }

            // Subtle outer crisp border
            if sdf > -0.5 && sdf < 1.25 {
                let border_cov = (1.0 - (sdf - 0.35).abs() / 0.85).clamp(0.0, 1.0);
                let ba_px = (oa as f32 * border_cov * vis_alpha)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                if ba_px > 0 {
                    let b_src = premul_bgra(or, og, ob, ba_px);
                    pixels[row + x as usize] = blend_over_premul(pixels[row + x as usize], b_src);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_album_art_tile(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    radius: f32,
    art: Option<&IconImage>,
    has_track: bool,
    accent: (u8, u8, u8),
    is_dark: bool,
    alpha: f32,
    dpi: f32,
) {
    if rect.w <= 1.0 || rect.h <= 1.0 {
        return;
    }

    let bg_rgb = if is_dark { (255, 255, 255) } else { (16, 20, 32) };
    draw_rounded_rect_fill(pixels, width, height, rect, radius, bg_rgb, 0.12 * alpha);

    if let Some(img) = art {
        if img.width > 0 && img.height > 0 && !img.bgra_premul.is_empty() {
            blit_icon_rounded(pixels, width, height, img, rect, radius, alpha);
            return;
        }
    }

    if !has_track {
        // SPOTIISLAND compact idle accent dot
        let dot_r = (rect.w * 0.20).clamp(3.5 * dpi, 6.0 * dpi);
        draw_filled_circle(
            pixels,
            width,
            height,
            rect.center_x(),
            rect.center_y(),
            dot_r,
            accent,
            alpha,
        );
    } else {
        // Crisp vector music note inside rounded tile when art hasn't loaded yet
        draw_music_note_icon(pixels, width, height, rect, accent, 0.92 * alpha, dpi);
    }
}

fn blit_icon_rounded(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    icon: &IconImage,
    dst: RectF,
    radius: f32,
    alpha_scale: f32,
) {
    let x0 = dst.x.floor().max(0.0) as u32;
    let y0 = dst.y.floor().max(0.0) as u32;
    let x1 = dst.right().ceil().min(width as f32) as u32;
    let y1 = dst.bottom().ceil().min(height as f32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let sw = icon.width as f32;
    let sh = icon.height as f32;
    let max_sx = (icon.width - 1) as i32;
    let max_sy = (icon.height - 1) as i32;

    for y in y0..y1 {
        let fy_px = y as f32 + 0.5;
        let v = (fy_px - dst.y) / dst.h.max(1.0);
        let sy_f = (v * sh - 0.5).clamp(0.0, (icon.height - 1) as f32);
        let sy0 = sy_f.floor() as i32;
        let sy1 = (sy0 + 1).min(max_sy);
        let fy = sy_f - sy0 as f32;
        let row = (y * width) as usize;

        for x in x0..x1 {
            let fx_px = x as f32 + 0.5;
            let mask_cov = smooth_cov(sd_rounded_box(fx_px, fy_px, dst, radius)) * alpha_scale;
            if mask_cov <= 0.002 {
                continue;
            }

            let u = (fx_px - dst.x) / dst.w.max(1.0);
            let sx_f = (u * sw - 0.5).clamp(0.0, (icon.width - 1) as f32);
            let sx0 = sx_f.floor() as i32;
            let sx1 = (sx0 + 1).min(max_sx);
            let fx = sx_f - sx0 as f32;

            let p00 = icon.bgra_premul[(sy0 as u32 * icon.width + sx0 as u32) as usize];
            let p10 = icon.bgra_premul[(sy0 as u32 * icon.width + sx1 as u32) as usize];
            let p01 = icon.bgra_premul[(sy1 as u32 * icon.width + sx0 as u32) as usize];
            let p11 = icon.bgra_premul[(sy1 as u32 * icon.width + sx1 as u32) as usize];

            let (r00, g00, b00, a00) = unpack_bgra(p00);
            let (r10, g10, b10, a10) = unpack_bgra(p10);
            let (r01, g01, b01, a01) = unpack_bgra(p01);
            let (r11, g11, b11, a11) = unpack_bgra(p11);

            let w00 = (1.0 - fx) * (1.0 - fy);
            let w10 = fx * (1.0 - fy);
            let w01 = (1.0 - fx) * fy;
            let w11 = fx * fy;

            let a_f = (a00 as f32 * w00 + a10 as f32 * w10 + a01 as f32 * w01 + a11 as f32 * w11)
                * mask_cov;
            let a = a_f.round().clamp(0.0, 255.0) as u32;
            if a == 0 {
                continue;
            }
            let r = ((r00 as f32 * w00 + r10 as f32 * w10 + r01 as f32 * w01 + r11 as f32 * w11)
                * mask_cov)
                .round()
                .clamp(0.0, a as f32) as u32;
            let g = ((g00 as f32 * w00 + g10 as f32 * w10 + g01 as f32 * w01 + g11 as f32 * w11)
                * mask_cov)
                .round()
                .clamp(0.0, a as f32) as u32;
            let b = ((b00 as f32 * w00 + b10 as f32 * w10 + b01 as f32 * w01 + b11 as f32 * w11)
                * mask_cov)
                .round()
                .clamp(0.0, a as f32) as u32;

            let src = (a << 24) | (r << 16) | (g << 8) | b;
            pixels[row + x as usize] = blend_over_premul(pixels[row + x as usize], src);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_equalizer_16_bands(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    eq_rect: RectF,
    levels: &[f32; 16],
    accent: (u8, u8, u8),
    alpha: f32,
    dpi: f32,
) {
    if eq_rect.w < 16.0 || eq_rect.h < 6.0 {
        return;
    }

    const COUNT: usize = 16;
    let bar_w = ((eq_rect.w / (COUNT as f32 * 2.15)).clamp(2.0 * dpi, 3.1 * dpi)).min(eq_rect.w / 20.0);
    let total_bars_w = bar_w * COUNT as f32;
    let gap = ((eq_rect.w - total_bars_w) / (COUNT as f32 - 1.0)).clamp(1.2 * dpi, 3.6 * dpi);
    let actual_w = total_bars_w + gap * (COUNT as f32 - 1.0);
    let start_x = eq_rect.x + (eq_rect.w - actual_w) * 0.5;
    let max_h = (eq_rect.h - 2.0 * dpi).max(6.0);
    let cy = eq_rect.center_y();
    let center_idx = (COUNT as f32 - 1.0) * 0.5;
    let half_count = COUNT as f32 * 0.5;

    for (i, &raw_lvl) in levels.iter().enumerate() {
        let lvl = raw_lvl.clamp(0.0, 1.0);
        let scale_y = 0.16 + 0.84 * lvl;
        let bh = (max_h * scale_y).max(bar_w);
        let bx = start_x + i as f32 * (bar_w + gap);
        let by = cy - bh * 0.5;
        let dist = (i as f32 - center_idx).abs() / half_count;
        let bar_alpha = (1.0 - dist * 0.28) * alpha;
        draw_rounded_rect_fill(
            pixels,
            width,
            height,
            RectF::new(bx, by, bar_w, bh),
            bar_w * 0.5,
            accent,
            bar_alpha,
        );
    }
}

// =============================================================================
// Crisp SDF Vector Icons
// =============================================================================

fn draw_icon_button_hover(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    hovered: bool,
    rgb: (u8, u8, u8),
    alpha: f32,
) {
    if !hovered || rect.w <= 1.0 {
        return;
    }
    draw_filled_circle(
        pixels,
        width,
        height,
        rect.center_x(),
        rect.center_y(),
        rect.w * 0.5,
        rgb,
        0.15 * alpha,
    );
}

fn draw_placement_swap_icon(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    placement: MediaIslandPlacement,
    rgb: (u8, u8, u8),
    alpha: f32,
    dpi: f32,
) {
    let cx = rect.center_x();
    let cy = rect.center_y();
    let s = (rect.w.min(rect.h) * 0.27).max(4.0 * dpi);
    let stroke = (1.45 * dpi).max(1.0);
    // Point UP when currently at taskbar (DockAdjacent -> click moves to TopCenter),
    // Point DOWN when currently at TopCenter (click moves to DockAdjacent).
    let dir = match placement {
        MediaIslandPlacement::DockAdjacent => -1.0_f32,
        MediaIslandPlacement::TopCenter => 1.0_f32,
    };

    let tip_y = cy + dir * s * 0.85;
    let tail_y = cy - dir * s * 0.55;
    let wing_y = cy + dir * s * 0.15;
    let bar_y = cy - dir * s * 1.05;

    rasterize_sdf(pixels, width, height, rect, rgb, alpha, |fx, fy| {
        let d_shaft = sd_segment(fx, fy, cx, tail_y, cx, tip_y);
        let d_left = sd_segment(fx, fy, cx - s * 0.72, wing_y, cx, tip_y);
        let d_right = sd_segment(fx, fy, cx + s * 0.72, wing_y, cx, tip_y);
        let d_bar = sd_segment(fx, fy, cx - s * 0.78, bar_y, cx + s * 0.78, bar_y);
        d_shaft.min(d_left).min(d_right).min(d_bar) - stroke * 0.5
    });
}

fn draw_chevron_icon(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    point_up: bool,
    rgb: (u8, u8, u8),
    alpha: f32,
    dpi: f32,
) {
    let cx = rect.center_x();
    let cy = rect.center_y();
    let s = (rect.w.min(rect.h) * 0.22).max(3.5 * dpi);
    let stroke = (1.6 * dpi).max(1.0);
    let dir = if point_up { -1.0_f32 } else { 1.0_f32 };
    let tip_y = cy + dir * s * 0.55;
    let base_y = cy - dir * s * 0.45;

    rasterize_sdf(pixels, width, height, rect, rgb, alpha, |fx, fy| {
        let d1 = sd_segment(fx, fy, cx - s, base_y, cx, tip_y);
        let d2 = sd_segment(fx, fy, cx + s, base_y, cx, tip_y);
        d1.min(d2) - stroke * 0.5
    });
}

fn draw_heart_icon(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    rgb: (u8, u8, u8),
    alpha: f32,
    dpi: f32,
) {
    let cx = rect.center_x();
    let cy = rect.center_y() + 0.5 * dpi;
    let s = (rect.w.min(rect.h) * 0.27).max(4.5 * dpi);

    rasterize_sdf(pixels, width, height, rect, rgb, alpha, |fx, fy| {
        // Exact analytical 2D heart SDF (Inigo Quilez)
        let x = ((fx - cx) / s).abs();
        let y = (cy - fy) / s + 0.55;
        let d = if y + x > 1.0 {
            let dx = x - 0.25;
            let dy = y - 0.75;
            (dx * dx + dy * dy).sqrt() - 0.353_553_4
        } else {
            let d1 = x * x + (y - 1.0) * (y - 1.0);
            let t = 0.5 * (x + y).max(0.0);
            let d2 = (x - t) * (x - t) + (y - t) * (y - t);
            let sign = if x > y { 1.0 } else { -1.0 };
            d1.min(d2).sqrt() * sign
        };
        d * s
    });
}

fn draw_music_note_icon(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    rgb: (u8, u8, u8),
    alpha: f32,
    dpi: f32,
) {
    let cx = rect.center_x();
    let cy = rect.center_y();
    let s = (rect.w.min(rect.h) * 0.30).max(4.5 * dpi);
    let stroke = (1.5 * dpi).max(1.0);

    rasterize_sdf(pixels, width, height, rect, rgb, alpha, |fx, fy| {
        let head = sd_circle(fx, fy, cx - s * 0.28, cy + s * 0.45, s * 0.36);
        let stem = sd_segment(fx, fy, cx + s * 0.04, cy + s * 0.40, cx + s * 0.04, cy - s * 0.65)
            - stroke * 0.55;
        let flag = sd_segment(fx, fy, cx + s * 0.04, cy - s * 0.65, cx + s * 0.58, cy - s * 0.42)
            - stroke * 0.65;
        head.min(stem).min(flag)
    });
}

fn draw_play_glyph(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    rgb: (u8, u8, u8),
    alpha: f32,
    dpi: f32,
) {
    let cx = rect.center_x() + 1.0 * dpi;
    let cy = rect.center_y();
    let r = rect.w * 0.20;
    let a = (cx - r * 0.75, cy - r * 1.05);
    let b = (cx - r * 0.75, cy + r * 1.05);
    let c = (cx + r * 1.10, cy);
    rasterize_sdf(pixels, width, height, rect, rgb, alpha, |fx, fy| {
        sd_triangle(fx, fy, a, b, c)
    });
}

fn draw_pause_glyph(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    rgb: (u8, u8, u8),
    alpha: f32,
    dpi: f32,
) {
    let cx = rect.center_x();
    let cy = rect.center_y();
    let bar_w = 3.2 * dpi;
    let bar_h = 11.5 * dpi;
    let gap = 3.2 * dpi;
    let r = 1.1 * dpi;
    let left_bar = RectF::new(cx - gap * 0.5 - bar_w, cy - bar_h * 0.5, bar_w, bar_h);
    let right_bar = RectF::new(cx + gap * 0.5, cy - bar_h * 0.5, bar_w, bar_h);
    draw_rounded_rect_fill(pixels, width, height, left_bar, r, rgb, alpha);
    draw_rounded_rect_fill(pixels, width, height, right_bar, r, rgb, alpha);
}

fn draw_skip_icon(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    is_next: bool,
    rgb: (u8, u8, u8),
    alpha: f32,
    dpi: f32,
) {
    let cx = rect.center_x();
    let cy = rect.center_y();
    let s = (rect.w * 0.24).max(4.5 * dpi);
    let dir = if is_next { 1.0_f32 } else { -1.0_f32 };
    let bar_x = cx + dir * s * 0.78;
    let tri_tip = cx + dir * s * 0.60;
    let tri_base = cx - dir * s * 0.85;
    let bar_rect = RectF::new(bar_x - 1.1 * dpi, cy - s * 0.82, 2.2 * dpi, s * 1.64);
    let a = (tri_base, cy - s * 0.82);
    let b = (tri_base, cy + s * 0.82);
    let c = (tri_tip, cy);

    rasterize_sdf(pixels, width, height, rect, rgb, alpha, |fx, fy| {
        let dt = sd_triangle(fx, fy, a, b, c);
        let db = sd_rounded_box(fx, fy, bar_rect, 0.8 * dpi);
        dt.min(db)
    });
}

fn draw_shuffle_icon(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    rgb: (u8, u8, u8),
    alpha: f32,
    dpi: f32,
) {
    // Spotify flowing crossing S-curves + right arrowheads
    let cx = rect.center_x();
    let cy = rect.center_y() - 0.8 * dpi;
    let s = (rect.w * 0.26).max(5.0 * dpi);
    let stroke = (1.45 * dpi).max(1.0);

    let x_l = cx - s * 0.95;
    let x_m1 = cx - s * 0.35;
    let x_m2 = cx + s * 0.35;
    let x_r = cx + s * 0.85;
    let y_t = cy - s * 0.56;
    let y_b = cy + s * 0.56;
    let ah = s * 0.36;

    rasterize_sdf(pixels, width, height, rect, rgb, alpha, |fx, fy| {
        // Bottom-left -> Top-right continuous S-curve
        let c1 = sd_segment(fx, fy, x_l, y_b, x_m1, y_b)
            .min(sd_segment(fx, fy, x_m1, y_b, x_m2, y_t))
            .min(sd_segment(fx, fy, x_m2, y_t, x_r, y_t));
        // Top-left -> Bottom-right cleanly broken at center crossing
        let c2 = sd_segment(fx, fy, x_l, y_t, x_m1, y_t)
            .min(sd_segment(fx, fy, x_m1, y_t, cx - s * 0.14, cy - s * 0.22))
            .min(sd_segment(fx, fy, cx + s * 0.14, cy + s * 0.22, x_m2, y_b))
            .min(sd_segment(fx, fy, x_m2, y_b, x_r, y_b));
        let line_d = c1.min(c2) - stroke * 0.5;
        let head_t = sd_triangle(
            fx,
            fy,
            (x_r - ah * 0.4, y_t - ah),
            (x_r - ah * 0.4, y_t + ah),
            (x_r + ah * 0.9, y_t),
        );
        let head_b = sd_triangle(
            fx,
            fy,
            (x_r - ah * 0.4, y_b - ah),
            (x_r - ah * 0.4, y_b + ah),
            (x_r + ah * 0.9, y_b),
        );
        line_d.min(head_t).min(head_b)
    });
}

fn draw_repeat_icon(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    repeat_one: bool,
    rgb: (u8, u8, u8),
    alpha: f32,
    dpi: f32,
) {
    let cx = rect.center_x();
    let cy = rect.center_y() - 0.8 * dpi;
    let s = (rect.w * 0.26).max(5.0 * dpi);
    let stroke = (1.45 * dpi).max(1.0);

    let x_l = cx - s * 0.85;
    let x_r = cx + s * 0.85;
    let y_t = cy - s * 0.52;
    let y_b = cy + s * 0.52;
    let ah = s * 0.34;

    rasterize_sdf(pixels, width, height, rect, rgb, alpha, |fx, fy| {
        let top = sd_segment(fx, fy, x_l, y_t, x_r - ah * 0.2, y_t)
            .min(sd_segment(fx, fy, x_l, y_t, x_l, cy));
        let bot = sd_segment(fx, fy, x_l + ah * 0.2, y_b, x_r, y_b)
            .min(sd_segment(fx, fy, x_r, cy, x_r, y_b));
        let mut d = top.min(bot) - stroke * 0.5;
        let head_tr = sd_triangle(
            fx,
            fy,
            (x_r - ah * 0.5, y_t - ah),
            (x_r - ah * 0.5, y_t + ah),
            (x_r + ah * 0.75, y_t),
        );
        let head_bl = sd_triangle(
            fx,
            fy,
            (x_l + ah * 0.5, y_b - ah),
            (x_l + ah * 0.5, y_b + ah),
            (x_l - ah * 0.75, y_b),
        );
        d = d.min(head_tr).min(head_bl);
        if repeat_one {
            // Crisp miniature "1" stem in center
            let one = sd_segment(fx, fy, cx, cy - s * 0.24, cx, cy + s * 0.26) - stroke * 0.45;
            d = d.min(one);
        }
        d
    });
}

fn draw_minus_icon(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    rgb: (u8, u8, u8),
    alpha: f32,
    dpi: f32,
) {
    let cx = rect.center_x();
    let cy = rect.center_y();
    let half = 4.8 * dpi;
    let stroke = 1.8 * dpi;
    rasterize_sdf(pixels, width, height, rect, rgb, alpha, |fx, fy| {
        sd_segment(fx, fy, cx - half, cy, cx + half, cy) - stroke * 0.5
    });
}

fn draw_plus_icon(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    rgb: (u8, u8, u8),
    alpha: f32,
    dpi: f32,
) {
    let cx = rect.center_x();
    let cy = rect.center_y();
    let half = 4.8 * dpi;
    let stroke = 1.8 * dpi;
    rasterize_sdf(pixels, width, height, rect, rgb, alpha, |fx, fy| {
        let dh = sd_segment(fx, fy, cx - half, cy, cx + half, cy);
        let dv = sd_segment(fx, fy, cx, cy - half, cx, cy + half);
        dh.min(dv) - stroke * 0.5
    });
}

fn draw_speaker_icon(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    muted: bool,
    rgb: (u8, u8, u8),
    alpha: f32,
    dpi: f32,
) {
    let cx = rect.center_x();
    let cy = rect.center_y();
    let s = (rect.w * 0.25).max(4.5 * dpi);
    let stroke = (1.3 * dpi).max(0.95);

    let body = RectF::new(cx - s * 0.95, cy - s * 0.36, s * 0.55, s * 0.72);
    let cone_a = (cx - s * 0.55, cy);
    let cone_b = (cx + s * 0.12, cy - s * 0.78);
    let cone_c = (cx + s * 0.12, cy + s * 0.78);

    rasterize_sdf(pixels, width, height, rect, rgb, alpha, |fx, fy| {
        let mut d = sd_rounded_box(fx, fy, body, 0.7 * dpi).min(sd_triangle(fx, fy, cone_a, cone_b, cone_c));
        if muted {
            let x1 = sd_segment(fx, fy, cx + s * 0.35, cy - s * 0.42, cx + s * 0.98, cy + s * 0.42);
            let x2 = sd_segment(fx, fy, cx + s * 0.98, cy - s * 0.42, cx + s * 0.35, cy + s * 0.42);
            d = d.min(x1.min(x2) - stroke * 0.5);
        } else {
            // Subtle sound wave arcs on right
            let dx = fx - (cx + s * 0.15);
            let dy = fy - cy;
            if dx > 0.0 && dy.abs() < dx * 1.15 {
                let dist = dx.hypot(dy);
                let w1 = (dist - s * 0.52).abs() - stroke * 0.45;
                let w2 = (dist - s * 0.88).abs() - stroke * 0.45;
                d = d.min(w1).min(w2);
            }
        }
        d
    });
}

// =============================================================================
// Generic SDF Geometry & Blitting Helpers
// =============================================================================

fn draw_rounded_rect_fill(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    radius: f32,
    rgb: (u8, u8, u8),
    alpha: f32,
) {
    if alpha <= 0.002 || rect.w <= 0.5 || rect.h <= 0.5 {
        return;
    }
    let x0 = (rect.x - 1.0).floor().max(0.0) as u32;
    let y0 = (rect.y - 1.0).floor().max(0.0) as u32;
    let x1 = (rect.right() + 1.0).ceil().min(width as f32) as u32;
    let y1 = (rect.bottom() + 1.0).ceil().min(height as f32) as u32;

    for y in y0..y1 {
        let fy = y as f32 + 0.5;
        let row = (y * width) as usize;
        for x in x0..x1 {
            let fx = x as f32 + 0.5;
            let cov = smooth_cov(sd_rounded_box(fx, fy, rect, radius)) * alpha;
            let a = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
            if a > 0 {
                let src = premul_bgra(rgb.0, rgb.1, rgb.2, a);
                pixels[row + x as usize] = blend_over_premul(pixels[row + x as usize], src);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_rounded_rect_with_border(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    radius: f32,
    fill_rgb: (u8, u8, u8),
    fill_alpha: f32,
    border_rgb: (u8, u8, u8),
    border_alpha: f32,
    border_w: f32,
) {
    let x0 = (rect.x - 1.5).floor().max(0.0) as u32;
    let y0 = (rect.y - 1.5).floor().max(0.0) as u32;
    let x1 = (rect.right() + 1.5).ceil().min(width as f32) as u32;
    let y1 = (rect.bottom() + 1.5).ceil().min(height as f32) as u32;

    for y in y0..y1 {
        let fy = y as f32 + 0.5;
        let row = (y * width) as usize;
        for x in x0..x1 {
            let fx = x as f32 + 0.5;
            let sdf = sd_rounded_box(fx, fy, rect, radius);
            if sdf > 1.2 {
                continue;
            }
            let cov = smooth_cov(sdf);
            if cov > 0.0 && fill_alpha > 0.002 {
                let fa = (cov * fill_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
                if fa > 0 {
                    let src = premul_bgra(fill_rgb.0, fill_rgb.1, fill_rgb.2, fa);
                    pixels[row + x as usize] = blend_over_premul(pixels[row + x as usize], src);
                }
            }
            if border_alpha > 0.002 && sdf > -border_w - 0.8 && sdf <= 0.8 {
                let b_cov = (1.0 - (sdf + border_w * 0.5).abs() / (border_w * 0.5 + 0.55))
                    .clamp(0.0, 1.0);
                let ba = (b_cov * border_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
                if ba > 0 {
                    let src = premul_bgra(border_rgb.0, border_rgb.1, border_rgb.2, ba);
                    pixels[row + x as usize] = blend_over_premul(pixels[row + x as usize], src);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_filled_circle(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    cx: f32,
    cy: f32,
    r: f32,
    rgb: (u8, u8, u8),
    alpha: f32,
) {
    if alpha <= 0.002 || r <= 0.2 {
        return;
    }
    let x0 = (cx - r - 1.5).floor().max(0.0) as u32;
    let y0 = (cy - r - 1.5).floor().max(0.0) as u32;
    let x1 = (cx + r + 1.5).ceil().min(width as f32) as u32;
    let y1 = (cy + r + 1.5).ceil().min(height as f32) as u32;

    for y in y0..y1 {
        let fy = y as f32 + 0.5;
        let row = (y * width) as usize;
        for x in x0..x1 {
            let fx = x as f32 + 0.5;
            let cov = smooth_cov(sd_circle(fx, fy, cx, cy, r)) * alpha;
            let a = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
            if a > 0 {
                let src = premul_bgra(rgb.0, rgb.1, rgb.2, a);
                pixels[row + x as usize] = blend_over_premul(pixels[row + x as usize], src);
            }
        }
    }
}

fn rasterize_sdf<F: Fn(f32, f32) -> f32>(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    bounds: RectF,
    rgb: (u8, u8, u8),
    alpha: f32,
    sdf_fn: F,
) {
    if alpha <= 0.002 || bounds.w <= 1.0 || bounds.h <= 1.0 {
        return;
    }
    let x0 = (bounds.x - 1.5).floor().max(0.0) as u32;
    let y0 = (bounds.y - 1.5).floor().max(0.0) as u32;
    let x1 = (bounds.right() + 1.5).ceil().min(width as f32) as u32;
    let y1 = (bounds.bottom() + 1.5).ceil().min(height as f32) as u32;

    for y in y0..y1 {
        let fy = y as f32 + 0.5;
        let row = (y * width) as usize;
        for x in x0..x1 {
            let fx = x as f32 + 0.5;
            let cov = smooth_cov(sdf_fn(fx, fy)) * alpha;
            let a = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
            if a > 0 {
                let src = premul_bgra(rgb.0, rgb.1, rgb.2, a);
                pixels[row + x as usize] = blend_over_premul(pixels[row + x as usize], src);
            }
        }
    }
}

#[inline]
fn sd_rounded_box(px: f32, py: f32, rect: RectF, radius: f32) -> f32 {
    let hw = rect.w * 0.5;
    let hh = rect.h * 0.5;
    let r = radius.min(hw).min(hh).max(0.0);
    let qx = (px - (rect.x + hw)).abs() - hw + r;
    let qy = (py - (rect.y + hh)).abs() - hh + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
fn sd_circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    (px - cx).hypot(py - cy) - r
}

#[inline]
fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = (bax * bax + bay * bay).max(1e-6);
    let h = ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0);
    (pax - bax * h).hypot(pay - bay * h)
}

#[inline]
fn sd_triangle(px: f32, py: f32, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32)) -> f32 {
    let e0 = (p1.0 - p0.0, p1.1 - p0.1);
    let e1 = (p2.0 - p1.0, p2.1 - p1.1);
    let e2 = (p0.0 - p2.0, p0.1 - p2.1);

    let v0 = (px - p0.0, py - p0.1);
    let v1 = (px - p1.0, py - p1.1);
    let v2 = (px - p2.0, py - p2.1);

    let t0 = ((v0.0 * e0.0 + v0.1 * e0.1) / (e0.0 * e0.0 + e0.1 * e0.1).max(1e-6)).clamp(0.0, 1.0);
    let t1 = ((v1.0 * e1.0 + v1.1 * e1.1) / (e1.0 * e1.0 + e1.1 * e1.1).max(1e-6)).clamp(0.0, 1.0);
    let t2 = ((v2.0 * e2.0 + v2.1 * e2.1) / (e2.0 * e2.0 + e2.1 * e2.1).max(1e-6)).clamp(0.0, 1.0);

    let pq0 = (v0.0 - e0.0 * t0, v0.1 - e0.1 * t0);
    let pq1 = (v1.0 - e1.0 * t1, v1.1 - e1.1 * t1);
    let pq2 = (v2.0 - e2.0 * t2, v2.1 - e2.1 * t2);

    let s = (e0.0 * e2.1 - e0.1 * e2.0).signum();
    let d0 = (pq0.0 * pq0.0 + pq0.1 * pq0.1, s * (v0.0 * e0.1 - v0.1 * e0.0));
    let d1 = (pq1.0 * pq1.0 + pq1.1 * pq1.1, s * (v1.0 * e1.1 - v1.1 * e1.0));
    let d2 = (pq2.0 * pq2.0 + pq2.1 * pq2.1, s * (v2.0 * e2.1 - v2.1 * e2.0));

    let min_dist_sq = d0.0.min(d1.0).min(d2.0);
    let min_cross = d0.1.min(d1.1).min(d2.1);
    -min_dist_sq.sqrt() * min_cross.signum()
}

#[inline]
fn smooth_cov(sdf: f32) -> f32 {
    (0.5 - sdf).clamp(0.0, 1.0)
}

#[inline]
fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

#[allow(clippy::too_many_arguments)]
pub fn draw_resume_scroll_pill(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    rect: RectF,
    hovered: bool,
    is_dark: bool,
    alpha: f32,
    dpi: f32,
) {
    if rect.w < 8.0 || rect.h < 6.0 || alpha <= 0.01 {
        return;
    }
    let (bg_rgb, bg_a, border_rgb, border_a) = if is_dark {
        (
            (20u8, 23u8, 31u8),
            (if hovered { 0.94 } else { 0.84 }) * alpha,
            (255u8, 255u8, 255u8),
            0.28 * alpha,
        )
    } else {
        (
            (248u8, 250u8, 254u8),
            (if hovered { 0.96 } else { 0.88 }) * alpha,
            (24u8, 32u8, 48u8),
            0.24 * alpha,
        )
    };
    draw_rounded_rect_with_border(
        pixels,
        width,
        height,
        rect,
        (12.0 * dpi).min(rect.h * 0.5),
        bg_rgb,
        bg_a,
        border_rgb,
        border_a,
        1.0 * dpi,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_lyric_row_pill_clipped(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    row_rect: RectF,
    clip_rect: RectF,
    radius: f32,
    rgb: (u8, u8, u8),
    alpha: f32,
) {
    if row_rect.w <= 2.0 || row_rect.h <= 2.0 || alpha <= 0.005 {
        return;
    }
    let x0 = row_rect.x.max(clip_rect.x).floor().max(0.0) as u32;
    let y0 = row_rect.y.max(clip_rect.y).floor().max(0.0) as u32;
    let x1 = row_rect
        .right()
        .min(clip_rect.right())
        .ceil()
        .min(width as f32) as u32;
    let y1 = row_rect
        .bottom()
        .min(clip_rect.bottom())
        .ceil()
        .min(height as f32) as u32;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    for y in y0..y1 {
        let fy = y as f32 + 0.5;
        let row_off = (y * width) as usize;
        for x in x0..x1 {
            let fx = x as f32 + 0.5;
            let cov = smooth_cov(sd_rounded_box(fx, fy, row_rect, radius));
            if cov > 0.001 {
                let a = (cov * alpha * 255.0).round().clamp(0.0, 255.0) as u8;
                if a > 0 {
                    let src = premul_bgra(rgb.0, rgb.1, rgb.2, a);
                    pixels[row_off + x as usize] =
                        blend_over_premul(pixels[row_off + x as usize], src);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_lyric_progress_bar_clipped(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    active_row: RectF,
    clip_rect: RectF,
    progress: f32,
    accent_rgb: (u8, u8, u8),
    alpha: f32,
    dpi: f32,
) {
    let sweep_w = ((active_row.w - 20.0 * dpi) * progress.clamp(0.0, 1.0)).max(0.0);
    if sweep_w <= 1.5 || alpha <= 0.005 {
        return;
    }
    let bar_rect = RectF::new(
        active_row.x + 10.0 * dpi,
        active_row.bottom() - 2.6 * dpi,
        sweep_w,
        2.0 * dpi,
    );
    draw_lyric_row_pill_clipped(
        pixels,
        width,
        height,
        bar_rect,
        clip_rect,
        1.0 * dpi,
        accent_rgb,
        0.78 * alpha,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island_layout::{IslandAnimator, IslandDockAnchor};
    use crate::media::{LyricsState, MediaIslandConfig, PlaybackStatus};
    use std::sync::Arc;

    fn assert_premul_invariant(pixels: &[u32]) {
        for &px in pixels {
            let (r, g, b, a) = unpack_bgra(px);
            assert!(
                r <= a && g <= a && b <= a,
                "premul violated: rgba=({},{},{},{})",
                r,
                g,
                b,
                a
            );
        }
    }

    fn make_test_media() -> MediaSnapshot {
        let mut m = MediaSnapshot::default();
        m.connected = true;
        m.source_label = "Spotify".to_string();
        m.title = "Blinding Lights".to_string();
        m.artist = "The Weeknd".to_string();
        m.status = PlaybackStatus::Playing;
        m.position_ms = 65_000;
        m.duration_ms = 200_000;
        m.volume = 0.7;
        m.is_liked = true;
        m.is_shuffle = true;
        m.repeat_mode = RepeatMode::Track;
        m.album_art = Some(Arc::new(IconImage::procedural_app_badge("S", 7, 48)));
        m.lyrics = LyricsState::parse_lrc(
            "[01:00.00]Line one\n[01:04.00]I said ooh I'm blinded by the lights\n[01:09.00]Line three",
            "id:1".to_string(),
            "Spotify".to_string(),
        );
        m
    }

    fn sample_anchor() -> IslandDockAnchor {
        IslandDockAnchor {
            mon_left: 0,
            mon_top: 0,
            mon_right: 1920,
            mon_bottom: 1080,
            work_top: 0,
            work_bottom: 1080,
            dpi_scale: 1.0,
            dock_pill_screen_x: 660.0,
            dock_pill_screen_y: 1010.0,
            dock_pill_w: 600.0,
            dock_pill_h: 58.0,
            dock_hide_offset_y: 0.0,
            dock_corner_radius: 20.0,
        }
    }

    #[test]
    fn renders_premul_valid_frames_across_themes_opacity_and_states() {
        let anchor = sample_anchor();
        let cfg = MediaIslandConfig::default();
        let media = make_test_media();

        let palettes = [
            ThemePalette::dark(),
            ThemePalette::light(),
            ThemePalette::dark().with_opacity(0),
            ThemePalette::light().with_opacity(100),
        ];

        for expanded in [false, true] {
            let mut anim = IslandAnimator::new();
            anim.set_expanded(expanded);
            let mut layout = anim.step(0.016, &anchor, &cfg, true, true);
            for _ in 0..45 {
                layout = anim.step(0.016, &anchor, &cfg, true, true);
            }

            for palette in &palettes {
                let mut buf = vec![0u32; (layout.canvas_w * layout.canvas_h) as usize];
                render_island_frame(
                    &mut buf,
                    layout.canvas_w,
                    layout.canvas_h,
                    &layout,
                    &media,
                    palette,
                    1.0,
                    1.5,
                    Some(1),
                    0.45,
                );
                assert_premul_invariant(&buf);
                // Ensure non-empty rendering inside shell
                assert!(buf.iter().any(|&p| (p >> 24) > 0));
                // Ensure outer corner (0,0) remains transparent
                assert_eq!(buf[0], 0);
            }
        }
    }

    #[test]
    fn render_v2_translate_and_resume_pill_preserve_premul() {
        let anchor = sample_anchor();
        let cfg = MediaIslandConfig {
            translate_lyrics: true,
            ..Default::default()
        };
        let media = make_test_media();
        let mut anim = IslandAnimator::new();
        anim.set_expanded(true);
        anim.set_resume_scroll_visible(true);
        let mut layout = anim.step(0.016, &anchor, &cfg, true, true);
        for _ in 0..50 {
            layout = anim.step(0.016, &anchor, &cfg, true, true);
        }

        for palette in [ThemePalette::dark(), ThemePalette::light(), ThemePalette::dark().with_opacity(0)] {
            let mut buf = vec![0u32; (layout.canvas_w * layout.canvas_h) as usize];
            render_island_frame_v2(
                &mut buf,
                layout.canvas_w,
                layout.canvas_h,
                &layout,
                &media,
                &palette,
                1.0,
                1.0,
                Some(1),
                0.65,
                true,
                true,
                false,
            );
            let row = RectF::new(
                layout.lyrics_box_rect.x + 8.0,
                layout.lyrics_box_rect.y + 12.0,
                layout.lyrics_box_rect.w - 16.0,
                40.0,
            );
            draw_lyric_row_pill_clipped(
                &mut buf,
                layout.canvas_w,
                layout.canvas_h,
                row,
                layout.lyrics_box_rect,
                10.0,
                (255, 255, 255),
                0.13,
            );
            draw_lyric_progress_bar_clipped(
                &mut buf,
                layout.canvas_w,
                layout.canvas_h,
                row,
                layout.lyrics_box_rect,
                0.65,
                media.accent_rgb,
                1.0,
                1.0,
            );
            draw_resume_scroll_pill(
                &mut buf,
                layout.canvas_w,
                layout.canvas_h,
                layout.resume_scroll_rect,
                true,
                palette.is_dark,
                1.0,
                1.0,
            );
            assert_premul_invariant(&buf);
            assert_eq!(buf[0], 0);
        }
    }
}
