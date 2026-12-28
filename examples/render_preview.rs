use floatdock::config::{discover_default_pinned_apps, DockConfig};
use floatdock::layout::DockAnimator;
use floatdock::model::{
    merge_dock_items, AudioSnapshot, DockItemKind, MergeOptions, RunningAppGroup, SystemSnapshot,
    UtilIconSet,
};
use floatdock::renderer::{render_dock_frame, ThemePalette};
use floatdock::weather::{ClockSnapshot, WeatherInfo, WeatherUnit};
use std::collections::HashMap;
use std::fs::File;
use std::io::BufWriter;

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
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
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
        '%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        '°' => [0b01100, 0b10010, 0b10010, 0b01100, 0b00000, 0b00000, 0b00000],
        ' ' => [0; 7],
        _ => [0b01110, 0b10001, 0b00001, 0b00110, 0b00100, 0b00000, 0b00100],
    }
}

fn char_advance(ch: char) -> i32 {
    match ch {
        ':' => 1,
        ' ' => 3,
        _ => 5,
    }
}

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

    for ch in text.chars() {
        let rows = glyph_5x7(ch);
        let adv = char_advance(ch);
        let col_start = if ch == ':' { 2 } else { 0 };
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..adv {
                let bit_col = col_start + rx;
                if (bits >> (4 - bit_col)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = ox + rx * scale + sx;
                            let py = start_y + (ry as i32) * scale + sy;
                            if px >= 0 && px < w as i32 && py >= 0 && py < h as i32 {
                                let idx = ((py as u32 * w + px as u32) * 4) as usize;
                                rgba[idx] = color[0];
                                rgba[idx + 1] = color[1];
                                rgba[idx + 2] = color[2];
                                rgba[idx + 3] = 255;
                            }
                        }
                    }
                }
            }
        }
        ox += adv * scale + gap;
    }
}

fn save_preview(path: &str, dark: bool) {
    let w = 1320u32;
    let h = 240u32;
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
        volume_pct: 68,
        muted: false,
        device_name: "Speakers (Realtek Audio)".to_string(),
        available: true,
    };
    let system = SystemSnapshot {
        cpu_pct: 12,
        ram_pct: 42,
        ram_used_gb: 6.7,
        ram_total_gb: 16.0,
        has_battery: dark,
        battery_pct: 86,
        is_charging: true,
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
        h as f32,
        measure_preview_text,
    );
    // Hover Terminal (index 4: Start, Sep, Explorer, Browser, Terminal)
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
            h as f32,
            measure_preview_text,
        );
    }

    let mut dock_buf = vec![0u32; (w * h) as usize];
    let palette = if dark {
        ThemePalette::dark()
    } else {
        ThemePalette::light()
    };
    render_dock_frame(&mut dock_buf, w, h, &layout, &items, &palette, 1.0);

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

            let px = dock_buf[(y * w + x) as usize];
            let sa = ((px >> 24) & 0xFF) as f32 / 255.0;
            let sr = ((px >> 16) & 0xFF) as f32;
            let sg = ((px >> 8) & 0xFF) as f32;
            let sb = (px & 0xFF) as f32;

            let r = (sr + bg_r * (1.0 - sa)).round().clamp(0.0, 255.0) as u8;
            let g = (sg + bg_g * (1.0 - sa)).round().clamp(0.0, 255.0) as u8;
            let b = (sb + bg_b * (1.0 - sa)).round().clamp(0.0, 255.0) as u8;

            let idx = ((y * w + x) * 4) as usize;
            out_rgba[idx] = r;
            out_rgba[idx + 1] = g;
            out_rgba[idx + 2] = b;
            out_rgba[idx + 3] = 255;
        }
    }

    // Draw Volume %, System %, Weather temp & Clock date/time overlays in preview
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
                        ci.rect.y + ci.rect.h * 0.72,
                        short_label,
                        1,
                        1,
                        [255, 255, 255],
                    );
                }
                DockItemKind::Weather { short_temp, .. } => {
                    draw_preview_label(
                        &mut out_rgba,
                        w,
                        h,
                        ci.rect.center_x(),
                        ci.rect.y + ci.rect.h * 0.72,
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
                        ci.rect.y + ci.rect.h * 0.36,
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
                        ci.rect.y + ci.rect.h * 0.72,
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
            tip.pill_rect.center_y(),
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
    println!("Generated v0.4.0 preview_dark.png and preview_light.png");
}
