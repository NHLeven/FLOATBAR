use floatdock::config::{discover_default_pinned_apps, DockConfig};
use floatdock::island_layout::{IslandAnimator, IslandDockAnchor};
use floatdock::island_renderer::render_island_frame_v2;
use floatdock::layout::DockAnimator;
use floatdock::media::{
    format_mmss, LyricLine, LyricsState, MediaIslandConfig, MediaIslandPlacement, MediaIslandSide,
    MediaSnapshot, PlaybackStatus, RepeatMode, SpectrumAnalyzer,
};
use floatdock::model::{
    merge_dock_items, AudioSnapshot, DockItemKind, IconImage, MergeOptions, RunningAppGroup,
    SystemSnapshot, UtilIconSet,
};
use floatdock::ram_cleaner::{RamCleanerPhase, RamCleanerSnapshot, RamOptimizeReport};
use floatdock::renderer::{render_dock_frame, ThemePalette};
use floatdock::weather::{ClockSnapshot, WeatherInfo, WeatherUnit};
use std::collections::HashMap;
use std::fs::File;
use std::io::BufWriter;
use std::sync::Arc;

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
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        '°' => [0b01100, 0b10010, 0b10010, 0b01100, 0b00000, 0b00000, 0b00000],
        '·' => [0b00000, 0b00000, 0b00000, 0b00100, 0b00000, 0b00000, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100],
        '文' => [0b00100, 0b11111, 0b01010, 0b01010, 0b00100, 0b01010, 0b10001],
        ' ' => [0; 7],
        _ => [0b01110, 0b10001, 0b00001, 0b00110, 0b00100, 0b00000, 0b00100],
    }
}

fn fold_vn_char(ch: char) -> (char, i8, bool) {
    // Returns (base_ascii, top_mark: 0=none 1=acute 2=grave 3=circ/breve 4=hook/tilde, dot_below)
    match ch {
        'Á' | 'á' => ('A', 1, false),
        'À' | 'à' => ('A', 2, false),
        'Ả' | 'ả' | 'Ã' | 'ã' => ('A', 4, false),
        'Ạ' | 'ạ' => ('A', 0, true),
        'Â' | 'â' | 'Ă' | 'ă' => ('A', 3, false),
        'Ấ' | 'ấ' | 'Ắ' | 'ắ' => ('A', 1, false),
        'Ầ' | 'ầ' | 'Ằ' | 'ằ' => ('A', 2, false),
        'Ẩ' | 'ẩ' | 'Ẫ' | 'ẫ' | 'Ẳ' | 'ẳ' | 'Ẵ' | 'ẵ' => ('A', 4, false),
        'Ậ' | 'ậ' | 'Ặ' | 'ặ' => ('A', 3, true),
        'Đ' | 'đ' => ('D', 0, false),
        'É' | 'é' | 'Ế' | 'ế' => ('E', 1, false),
        'È' | 'è' | 'Ề' | 'ề' => ('E', 2, false),
        'Ẻ' | 'ẻ' | 'Ẽ' | 'ẽ' | 'Ể' | 'ể' | 'Ễ' | 'ễ' => ('E', 4, false),
        'Ẹ' | 'ẹ' => ('E', 0, true),
        'Ê' | 'ê' => ('E', 3, false),
        'Ệ' | 'ệ' => ('E', 3, true),
        'Í' | 'í' => ('I', 1, false),
        'Ì' | 'ì' => ('I', 2, false),
        'Ỉ' | 'ỉ' | 'Ĩ' | 'ĩ' => ('I', 4, false),
        'Ị' | 'ị' => ('I', 0, true),
        'Ó' | 'ó' | 'Ố' | 'ố' | 'Ớ' | 'ớ' => ('O', 1, false),
        'Ò' | 'ò' | 'Ồ' | 'ồ' | 'Ờ' | 'ờ' => ('O', 2, false),
        'Ỏ' | 'ỏ' | 'Õ' | 'õ' | 'Ổ' | 'ổ' | 'Ỗ' | 'ỗ' | 'Ở' | 'ở' | 'Ỡ' | 'ỡ' => ('O', 4, false),
        'Ọ' | 'ọ' => ('O', 0, true),
        'Ô' | 'ô' | 'Ơ' | 'ơ' => ('O', 3, false),
        'Ộ' | 'ộ' | 'Ợ' | 'ợ' => ('O', 3, true),
        'Ú' | 'ú' | 'Ứ' | 'ứ' => ('U', 1, false),
        'Ù' | 'ù' | 'Ừ' | 'ừ' => ('U', 2, false),
        'Ủ' | 'ủ' | 'Ũ' | 'ũ' | 'Ử' | 'ử' | 'Ữ' | 'ữ' => ('U', 4, false),
        'Ụ' | 'ụ' => ('U', 0, true),
        'Ư' | 'ư' => ('U', 3, false),
        'Ự' | 'ự' => ('U', 3, true),
        'Ý' | 'ý' => ('Y', 1, false),
        'Ỳ' | 'ỳ' => ('Y', 2, false),
        'Ỷ' | 'ỷ' | 'Ỹ' | 'ỹ' => ('Y', 4, false),
        'Ỵ' | 'ỵ' => ('Y', 0, true),
        other => (other, 0, false),
    }
}

fn char_advance(ch: char) -> i32 {
    match ch {
        ':' | '.' | '·' => 1,
        ' ' => 3,
        _ => 5,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_preview_label(
    rgba: &mut [u8],
    w: u32,
    h: u32,
    cx: f32,
    cy: f32,
    text: &str,
    scale: i32,
    gap: i32,
    color: [u8; 3],
) {
    let total_w: i32 = text
        .chars()
        .enumerate()
        .map(|(i, c)| char_advance(c) * scale + if i > 0 { gap } else { 0 })
        .sum();
    let mut ox = (cx.round() as i32) - total_w / 2;
    let start_y = (cy.round() as i32) - (7 * scale) / 2;

    let mut set_px = |px: i32, py: i32| {
        if px >= 0 && px < w as i32 && py >= 0 && py < h as i32 {
            let idx = ((py as u32 * w + px as u32) * 4) as usize;
            rgba[idx] = color[0];
            rgba[idx + 1] = color[1];
            rgba[idx + 2] = color[2];
            rgba[idx + 3] = 255;
        }
    };

    for ch in text.chars() {
        let (base, top_mark, dot_below) = fold_vn_char(ch);
        let rows = glyph_5x7(base);
        let adv = char_advance(base);
        let col_start = if matches!(base, ':' | '.' | '·') { 2 } else { 0 };
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..adv {
                let bit_col = col_start + rx;
                if (bits >> (4 - bit_col)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            set_px(ox + rx * scale + sx, start_y + (ry as i32) * scale + sy);
                        }
                    }
                }
            }
        }
        // Subtle stroke for Vietnamese Đ/đ
        if matches!(ch, 'Đ' | 'đ') {
            for sx in 0..(3 * scale) {
                set_px(ox + sx, start_y + 3 * scale);
            }
        }
        // Subtle diacritic hints for Vietnamese vowels
        if top_mark == 1 {
            set_px(ox + 2 * scale, start_y - scale);
            set_px(ox + 3 * scale, start_y - 2 * scale);
        } else if top_mark == 2 {
            set_px(ox + 2 * scale, start_y - scale);
            set_px(ox + scale, start_y - 2 * scale);
        } else if top_mark == 3 {
            set_px(ox + 2 * scale, start_y - 2 * scale);
            set_px(ox + scale, start_y - scale);
            set_px(ox + 3 * scale, start_y - scale);
        } else if top_mark == 4 {
            set_px(ox + 2 * scale, start_y - 2 * scale);
            set_px(ox + 3 * scale, start_y - scale);
        }
        if dot_below {
            set_px(ox + 2 * scale, start_y + 8 * scale);
        }
        ox += adv * scale + gap;
    }
}

#[allow(clippy::too_many_arguments)]
fn composite_premul_layer(
    dst_rgba: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    src_bgra: &[u32],
    src_w: u32,
    src_h: u32,
    off_x: i32,
    off_y: i32,
) {
    for sy in 0..src_h {
        let dy = off_y + sy as i32;
        if dy < 0 || dy >= dst_h as i32 {
            continue;
        }
        for sx in 0..src_w {
            let dx = off_x + sx as i32;
            if dx < 0 || dx >= dst_w as i32 {
                continue;
            }
            let px = src_bgra[(sy * src_w + sx) as usize];
            let sa = ((px >> 24) & 0xFF) as f32 / 255.0;
            if sa <= 0.001 {
                continue;
            }
            let sr = ((px >> 16) & 0xFF) as f32;
            let sg = ((px >> 8) & 0xFF) as f32;
            let sb = (px & 0xFF) as f32;
            let idx = ((dy as u32 * dst_w + dx as u32) * 4) as usize;
            let inv = 1.0 - sa;
            dst_rgba[idx] = (sr + dst_rgba[idx] as f32 * inv).round().clamp(0.0, 255.0) as u8;
            dst_rgba[idx + 1] = (sg + dst_rgba[idx + 1] as f32 * inv)
                .round()
                .clamp(0.0, 255.0) as u8;
            dst_rgba[idx + 2] = (sb + dst_rgba[idx + 2] as f32 * inv)
                .round()
                .clamp(0.0, 255.0) as u8;
            dst_rgba[idx + 3] = 255;
        }
    }
}

fn sample_media_snapshot() -> MediaSnapshot {
    let album_art = Arc::new(IconImage::procedural_app_badge("Midnight", 7, 96));
    let lyrics = LyricsState {
        track_key: "sample:midnight".to_string(),
        provider: "Spotify".to_string(),
        sync_type: "LINE_SYNCED".to_string(),
        lines: vec![
            LyricLine {
                start_time_ms: 42_000,
                end_time_ms: 48_000,
                text: "CITY LIGHTS FADE INTO THE SKY".to_string(),
                words: Vec::new(),
                translated_text: Some("ÁNH ĐÈN PHỐ TAN VÀO BẦU TRỜI".to_string()),
            },
            LyricLine {
                start_time_ms: 48_000,
                end_time_ms: 56_000,
                text: "DRIFTING THROUGH THE MIDNIGHT GLASS".to_string(),
                words: Vec::new(),
                translated_text: Some("TRÔI QUA LỚP KÍNH LÚC NỬA ĐÊM".to_string()),
            },
            LyricLine {
                start_time_ms: 56_000,
                end_time_ms: 63_000,
                text: "EVERY BEAT FLOATS RIGHT BESIDE YOU".to_string(),
                words: Vec::new(),
                translated_text: Some("TỪNG NHỊP ĐẬP TRÔI NGAY BÊN BẠN".to_string()),
            },
        ],
    };
    MediaSnapshot {
        connected: true,
        source_label: "Spotify".to_string(),
        sync_source_label: "Spicetify".to_string(),
        source_app_id: "Spotify.exe".to_string(),
        track_id: "sample_track".to_string(),
        title: "MIDNIGHT GLASS".to_string(),
        artist: "LOFI COLLECTIVE".to_string(),
        album: "NEON HORIZON".to_string(),
        art_url: String::new(),
        status: PlaybackStatus::Playing,
        position_ms: 51_500,
        duration_ms: 214_000,
        updated_at_ms: 0,
        can_seek: true,
        volume: 0.72,
        is_muted: false,
        is_liked: true,
        is_shuffle: true,
        repeat_mode: RepeatMode::Context,
        supports_spotify_extras: true,
        album_art: Some(album_art),
        accent_rgb: (29, 185, 84),
        lyrics,
        spectrum: SpectrumAnalyzer::procedural_bands(1.85, true),
        vocal_activity: 0.78,
        vocal_onset: 0.35,
        vocal_ratio: 0.72,
        vocal_progress: 0.44,
        has_recent_audio: true,
    }
}

fn save_preview(path: &str, dark: bool) {
    let w = 1520u32;
    let h = if dark { 260u32 } else { 620u32 };
    let dock_h = 240u32;
    let dock_y_off = (h - dock_h) as i32;

    let cfg = DockConfig::default();
    let pinned = discover_default_pinned_apps();
    let running = vec![
        RunningAppGroup {
            key: "explorer".to_string(),
            title: "Explorer".to_string(),
            exe_path: "explorer.exe".to_string(),
            aumid: None,
            hwnds: vec![10, 11],
            window_titles: vec![(10, "Home".to_string()), (11, "Projects".to_string())],
            is_active: false,
            icon: None,
        },
        RunningAppGroup {
            key: "wt".to_string(),
            title: "Terminal".to_string(),
            exe_path: "wt.exe".to_string(),
            aumid: Some("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".to_string()),
            hwnds: vec![20],
            window_titles: vec![(20, "PowerShell".to_string())],
            is_active: true,
            icon: None,
        },
        RunningAppGroup {
            key: "discord".to_string(),
            title: "Discord".to_string(),
            exe_path: "discord.exe".to_string(),
            aumid: None,
            hwnds: vec![30],
            window_titles: vec![(30, "Discord".to_string())],
            is_active: false,
            icon: None,
        },
    ];

    let util_icons = UtilIconSet::default();
    let audio = AudioSnapshot {
        volume_pct: 72,
        muted: false,
        device_name: "Speakers (Realtek Audio)".to_string(),
        available: true,
    };
    let system = SystemSnapshot {
        cpu_pct: 12,
        ram_pct: if dark { 42 } else { 54 },
        ram_used_gb: if dark { 6.7 } else { 8.6 },
        ram_total_gb: 16.0,
        has_battery: dark,
        battery_pct: 86,
        is_charging: true,
    };
    let ram_cleaner = if dark {
        RamCleanerSnapshot {
            total_bytes: 16 * 1024 * 1024 * 1024,
            used_bytes: (6.7 * 1024.0 * 1024.0 * 1024.0) as u64,
            available_bytes: (9.3 * 1024.0 * 1024.0 * 1024.0) as u64,
            usage_pct: 42,
            phase: RamCleanerPhase::Idle,
            blocked_apps_count: 3,
            ..RamCleanerSnapshot::default()
        }
    } else {
        RamCleanerSnapshot {
            total_bytes: 16 * 1024 * 1024 * 1024,
            used_bytes: (8.6 * 1024.0 * 1024.0 * 1024.0) as u64,
            available_bytes: (7.4 * 1024.0 * 1024.0 * 1024.0) as u64,
            usage_pct: 54,
            phase: RamCleanerPhase::ShowingResult,
            last_report: Some(RamOptimizeReport {
                trimmed_processes: 42,
                skipped_processes: 6,
                killed_processes: 2,
                before_used_bytes: (9.8 * 1024.0 * 1024.0 * 1024.0) as u64,
                after_used_bytes: (8.6 * 1024.0 * 1024.0 * 1024.0) as u64,
                freed_bytes: 1_288_490_189, // ~1.2 GB -> "-1.2G"
                before_pct: 61,
                after_pct: 54,
            }),
            result_until_ms: 6_000,
            blocked_apps_count: 3,
            ..RamCleanerSnapshot::default()
        }
    };
    let weather = if dark {
        WeatherInfo::from_wmo_code(24.0, 63, false, "Hanoi".to_string())
    } else {
        WeatherInfo::from_wmo_code(28.0, 1, true, "Ho Chi Minh City".to_string())
    };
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
        show_screenshot: false,
        show_taskbar_toggle: true,
        windows_taskbar_visible: !dark,
        show_weather: true,
        weather: &weather,
        weather_unit: WeatherUnit::Celsius,
        weather_icon: None,
        show_clock: true,
        clock: &clock,
        show_desktop: true,
        show_recycle_bin: true,
        is_dark: dark,
    };
    let items = merge_dock_items(&pinned, &running, &HashMap::new(), &opts, &util_icons);

    let mut anim = DockAnimator::new();
    let measure_preview_text = |text: &str| {
        let count = text.chars().count().max(1) as f32;
        (count * 12.0 - 2.0, 14.0)
    };
    let rest = anim.step_with_measure(
        0.016,
        &items,
        &cfg,
        1.0,
        w as f32,
        dock_h as f32,
        measure_preview_text,
    );
    let hover_cx = rest.items[4].rect.center_x();
    let hover_cy = rest.items[4].rect.center_y();
    anim.set_cursor(hover_cx, hover_cy);

    let mut layout = rest;
    for _ in 0..50 {
        layout = anim.step_with_measure(
            0.016,
            &items,
            &cfg,
            1.0,
            w as f32,
            dock_h as f32,
            measure_preview_text,
        );
    }

    let palette = if dark {
        ThemePalette::dark()
    } else {
        ThemePalette::light()
    };

    // 1. Wallpaper background
    let mut out_rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let ty = y as f32 / h as f32;
        for x in 0..w {
            let tx = x as f32 / w as f32;
            let wave = ((tx * 5.0 + ty * 2.5).sin() * 0.5 + 0.5) * 26.0;
            let (bg_r, bg_g, bg_b) = if dark {
                (
                    (18.0 + ty * 28.0 + wave * 0.6).min(255.0),
                    (30.0 + tx * 48.0 + ty * 34.0).min(255.0),
                    (64.0 + (1.0 - tx) * 72.0 + wave).min(255.0),
                )
            } else {
                (
                    (178.0 + ty * 45.0 - wave * 0.3).clamp(0.0, 255.0),
                    (206.0 + tx * 28.0).clamp(0.0, 255.0),
                    (242.0 - ty * 14.0).clamp(0.0, 255.0),
                )
            };
            let idx = ((y * w + x) * 4) as usize;
            out_rgba[idx] = bg_r.round() as u8;
            out_rgba[idx + 1] = bg_g.round() as u8;
            out_rgba[idx + 2] = bg_b.round() as u8;
            out_rgba[idx + 3] = 255;
        }
    }

    // 2. Render FloatDock and composite at bottom
    let mut dock_buf = vec![0u32; (w * dock_h) as usize];
    render_dock_frame(&mut dock_buf, w, dock_h, &layout, &items, &palette, 1.0);
    composite_premul_layer(&mut out_rgba, w, h, &dock_buf, w, dock_h, 0, dock_y_off);

    // 3. Render SPOTIISLAND v2.0.0:
    //    - preview_dark.png: Dock-Adjacent pill right beside the FloatDock taskbar pill
    //    - preview_light.png: Top Center expanded SPOTIISLAND v2.0.0 card with A/文 & dual-line Vietnamese karaoke lyrics
    let media = sample_media_snapshot();
    let translate_enabled = !dark;
    let island_cfg = MediaIslandConfig {
        enabled: true,
        placement: if dark {
            MediaIslandPlacement::DockAdjacent
        } else {
            MediaIslandPlacement::TopCenter
        },
        dock_side: MediaIslandSide::Right,
        top_margin: 14.0,
        show_lyrics: true,
        translate_lyrics: translate_enabled,
        ..MediaIslandConfig::default()
    };
    let anchor = IslandDockAnchor {
        mon_left: 0,
        mon_top: 0,
        mon_right: w as i32,
        mon_bottom: h as i32,
        work_top: 0,
        work_bottom: h as i32,
        dpi_scale: 1.0,
        dock_pill_screen_x: layout.pill_rect.x,
        dock_pill_screen_y: dock_y_off as f32 + layout.pill_rect.y,
        dock_pill_w: layout.pill_rect.w,
        dock_pill_h: layout.pill_rect.h,
        dock_hide_offset_y: layout.hide_offset_y,
        dock_corner_radius: layout.corner_radius,
    };
    let mut island_anim = IslandAnimator::new();
    island_anim.set_expanded(!dark);
    island_anim.set_badge_width_dip(106.0);
    let mut isl_layout = island_anim.step(0.016, &anchor, &island_cfg, true, true);
    for _ in 0..80 {
        isl_layout = island_anim.step(0.016, &anchor, &island_cfg, true, true);
    }

    let mut isl_buf = vec![0u32; (isl_layout.canvas_w * isl_layout.canvas_h) as usize];
    let active_idx = media.lyrics.active_index(media.position_ms);
    let active_prog = active_idx
        .map(|i| media.lyrics.active_line_progress(i, media.position_ms))
        .unwrap_or(0.0);
    render_island_frame_v2(
        &mut isl_buf,
        isl_layout.canvas_w,
        isl_layout.canvas_h,
        &isl_layout,
        &media,
        &palette,
        1.0,
        island_anim.eq_phase(),
        active_idx,
        active_prog,
        translate_enabled,
        false,
        true,
    );
    let isl_ox = isl_layout.screen_x.round() as i32;
    let isl_oy = isl_layout.screen_y.round() as i32;
    composite_premul_layer(
        &mut out_rgba,
        w,
        h,
        &isl_buf,
        isl_layout.canvas_w,
        isl_layout.canvas_h,
        isl_ox,
        isl_oy,
    );

    if !dark {
        // Draw expanded SPOTIISLAND v2.0.0 text labels for light preview
        let primary = [20, 25, 36];
        let secondary = [76, 88, 110];
        let trans_active = [15, 118, 110]; // readable teal-emerald on light glass
        let trans_dim = [48, 112, 106];
        draw_preview_label(
            &mut out_rgba,
            w,
            h,
            isl_ox as f32 + isl_layout.title_rect.x + 86.0,
            isl_oy as f32 + isl_layout.title_rect.center_y(),
            &media.title,
            2,
            1,
            primary,
        );
        draw_preview_label(
            &mut out_rgba,
            w,
            h,
            isl_ox as f32 + isl_layout.artist_rect.x + 56.0,
            isl_oy as f32 + isl_layout.artist_rect.center_y(),
            &media.artist,
            1,
            1,
            secondary,
        );
        draw_preview_label(
            &mut out_rgba,
            w,
            h,
            isl_ox as f32 + isl_layout.badge_rect.center_x(),
            isl_oy as f32 + isl_layout.badge_rect.center_y(),
            "SPICETIFY · SPOTIFY",
            1,
            1,
            primary,
        );

        // Dual-line translated Vietnamese karaoke lyrics rows
        for (row_i, row_rect) in isl_layout.lyric_row_rects.iter().enumerate() {
            let is_active = row_i == 1;
            let orig_col = if is_active { primary } else { [92, 102, 122] };
            let tr_col = if is_active { trans_active } else { trans_dim };
            draw_preview_label(
                &mut out_rgba,
                w,
                h,
                isl_ox as f32 + row_rect.center_x(),
                isl_oy as f32 + row_rect.y + row_rect.h * 0.31,
                &media.lyrics.lines[row_i].text,
                1,
                1,
                orig_col,
            );
            if let Some(tr) = &media.lyrics.lines[row_i].translated_text {
                draw_preview_label(
                    &mut out_rgba,
                    w,
                    h,
                    isl_ox as f32 + row_rect.center_x(),
                    isl_oy as f32 + row_rect.y + row_rect.h * 0.72,
                    tr,
                    1,
                    1,
                    tr_col,
                );
            }
        }

        // Active A/文 translation toggle button glyph
        draw_preview_label(
            &mut out_rgba,
            w,
            h,
            isl_ox as f32 + isl_layout.translate_rect.center_x(),
            isl_oy as f32 + isl_layout.translate_rect.center_y(),
            "A/文",
            1,
            1,
            trans_active,
        );

        draw_preview_label(
            &mut out_rgba,
            w,
            h,
            isl_ox as f32 + isl_layout.elapsed_rect.x + 14.0,
            isl_oy as f32 + isl_layout.elapsed_rect.center_y(),
            &format_mmss(media.position_ms),
            1,
            1,
            secondary,
        );
        draw_preview_label(
            &mut out_rgba,
            w,
            h,
            isl_ox as f32 + isl_layout.duration_rect.right() - 14.0,
            isl_oy as f32 + isl_layout.duration_rect.center_y(),
            &format_mmss(media.duration_ms),
            1,
            1,
            secondary,
        );
    }

    // 4. Draw Volume %, System %, WinClean RAM, Weather temp & Clock date/time overlays on FloatDock
    for ci in &layout.items {
        if let Some(item) = items.get(ci.index) {
            match &item.kind {
                DockItemKind::Volume { short_label, .. }
                | DockItemKind::SystemUtility { short_label, .. } => {
                    draw_preview_label(
                        &mut out_rgba,
                        w,
                        h,
                        ci.rect.center_x(),
                        dock_y_off as f32 + ci.rect.y + ci.rect.h * 0.72,
                        short_label,
                        1,
                        1,
                        [255, 255, 255],
                    );
                }
                DockItemKind::RamCleaner {
                    phase, short_label, ..
                } => {
                    let col = match phase {
                        RamCleanerPhase::ShowingResult => [110, 231, 183], // #6EE7B7 mint
                        RamCleanerPhase::Scanning | RamCleanerPhase::Optimizing => [248, 250, 252],
                        RamCleanerPhase::Idle => [186, 230, 253], // #BAE6FD ice-blue
                    };
                    draw_preview_label(
                        &mut out_rgba,
                        w,
                        h,
                        ci.rect.center_x(),
                        dock_y_off as f32 + ci.rect.y + ci.rect.h * 0.73,
                        short_label,
                        1,
                        1,
                        col,
                    );
                }
                DockItemKind::Weather { short_temp, .. } => {
                    draw_preview_label(
                        &mut out_rgba,
                        w,
                        h,
                        ci.rect.center_x(),
                        dock_y_off as f32 + ci.rect.y + ci.rect.h * 0.72,
                        short_temp,
                        2,
                        2,
                        [255, 255, 255],
                    );
                }
                DockItemKind::Clock {
                    time_hhmm,
                    date_short,
                } => {
                    let (tcol, dcol) = if dark {
                        ([245, 248, 255], [190, 206, 232])
                    } else {
                        ([24, 30, 44], [78, 90, 112])
                    };
                    draw_preview_label(
                        &mut out_rgba,
                        w,
                        h,
                        ci.rect.center_x(),
                        dock_y_off as f32 + ci.rect.y + ci.rect.h * 0.36,
                        time_hhmm,
                        2,
                        1,
                        tcol,
                    );
                    draw_preview_label(
                        &mut out_rgba,
                        w,
                        h,
                        ci.rect.center_x(),
                        dock_y_off as f32 + ci.rect.y + ci.rect.h * 0.72,
                        date_short,
                        1,
                        1,
                        dcol,
                    );
                }
                _ => {}
            }
        }
    }

    if let Some(tip) = &layout.tooltip {
        let text_col = if dark { [245, 248, 252] } else { [24, 28, 36] };
        draw_preview_label(
            &mut out_rgba,
            w,
            h,
            tip.pill_rect.center_x(),
            dock_y_off as f32 + tip.pill_rect.center_y(),
            &tip.text,
            2,
            2,
            text_col,
        );
    }

    let file = File::create(path).expect("create preview png");
    let writer = BufWriter::new(file);
    let mut enc = png::Encoder::new(writer, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut pw = enc.write_header().expect("write png header");
    pw.write_image_data(&out_rgba).expect("write png data");
}

fn main() {
    save_preview("preview_dark.png", true);
    save_preview("preview_light.png", false);
    println!("Generated v0.6.0 preview_dark.png (WinClean RAM + Dock-Adjacent SPOTIISLAND) and preview_light.png (WinClean -1.2G + Top Expanded SPOTIISLAND v2.0.0)");
}
