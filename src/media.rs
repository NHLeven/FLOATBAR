use crate::model::IconImage;
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

pub const DEFAULT_ACCENT_RGB: (u8, u8, u8) = (29, 185, 84);
pub const DEFAULT_SPICETIFY_PORT: u16 = 29741;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaIslandPlacement {
    TopCenter,
    DockAdjacent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaIslandSide {
    Right,
    Left,
}

pub const LYRIC_MANUAL_SCROLL_RESUME_MS: u64 = 8_000;
pub const LYRIC_WHEEL_STEP_DIP: f32 = 32.0;
pub const LYRIC_DRAG_THRESHOLD_DIP: f32 = 6.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaIslandConfig {
    pub enabled: bool,
    pub placement: MediaIslandPlacement,
    pub dock_side: MediaIslandSide,
    pub top_margin: f32,
    pub show_lyrics: bool,
    pub translate_lyrics: bool,
    pub translation_language: String,
    pub auto_show_with_spotify: bool,
    pub hide_when_spotify_visible: bool,
    pub hide_in_fullscreen: bool,
    pub spicetify_port: u16,
}

impl Default for MediaIslandConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            placement: MediaIslandPlacement::DockAdjacent,
            dock_side: MediaIslandSide::Right,
            top_margin: 10.0,
            show_lyrics: true,
            translate_lyrics: false,
            translation_language: "vi".to_string(),
            auto_show_with_spotify: false,
            hide_when_spotify_visible: false,
            hide_in_fullscreen: true,
            spicetify_port: DEFAULT_SPICETIFY_PORT,
        }
    }
}

impl MediaIslandConfig {
    pub fn clamp_values(&mut self) {
        if !self.top_margin.is_finite() {
            self.top_margin = 10.0;
        }
        self.top_margin = self.top_margin.clamp(2.0, 64.0);
        if self.translation_language.trim().is_empty() {
            self.translation_language = "vi".to_string();
        } else {
            self.translation_language = self.translation_language.trim().to_string();
        }
        if self.spicetify_port == 0 {
            self.spicetify_port = DEFAULT_SPICETIFY_PORT;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackStatus {
    Stopped,
    Paused,
    Playing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepeatMode {
    Off,
    Context,
    Track,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LyricWord {
    pub start_time_ms: u64,
    pub end_time_ms: u64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LyricLine {
    pub start_time_ms: u64,
    pub end_time_ms: u64,
    pub text: String,
    pub words: Vec<LyricWord>,
    pub translated_text: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LyricsState {
    pub track_key: String,
    pub provider: String,
    pub sync_type: String,
    pub lines: Vec<LyricLine>,
}

impl LyricsState {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn is_synced(&self) -> bool {
        if self.lines.is_empty() {
            return false;
        }
        !self.sync_type.eq_ignore_ascii_case("UNSYNCED")
            && !self.sync_type.eq_ignore_ascii_case("NONE")
    }

    pub fn merge_translations_from(&mut self, prev: &LyricsState) {
        if self.lines.is_empty() || prev.lines.is_empty() || self.track_key != prev.track_key {
            return;
        }
        for line in &mut self.lines {
            if line.translated_text.is_some() {
                continue;
            }
            if let Some(m) = prev.lines.iter().find(|p| {
                p.start_time_ms == line.start_time_ms
                    && p.text == line.text
                    && p.translated_text.is_some()
            }) {
                line.translated_text = m.translated_text.clone();
            }
        }
    }

    pub fn active_index(&self, pos_ms: u64) -> Option<usize> {
        if self.lines.is_empty() {
            return None;
        }
        // 60ms lead matches SPOTIISLAND LyricsSyncEngine so active highlight feels snappy.
        let target = pos_ms.saturating_add(60);
        if target < self.lines[0].start_time_ms {
            return None;
        }

        let mut low = 0usize;
        let mut high = self.lines.len() - 1;
        let mut best = 0usize;
        while low <= high {
            let mid = low + (high - low) / 2;
            if self.lines[mid].start_time_ms <= target {
                best = mid;
                low = mid + 1;
            } else if mid == 0 {
                break;
            } else {
                high = mid - 1;
            }
        }
        Some(best)
    }

    pub fn active_line_progress(&self, idx: usize, pos_ms: u64) -> f32 {
        let Some(line) = self.lines.get(idx) else {
            return 0.0;
        };
        if pos_ms <= line.start_time_ms {
            return 0.0;
        }
        let span = line.end_time_ms.saturating_sub(line.start_time_ms);
        if span == 0 {
            return 1.0;
        }
        let elapsed = pos_ms.saturating_sub(line.start_time_ms);
        (elapsed as f32 / span as f32).clamp(0.0, 1.0)
    }

    pub fn parse_lrc(lrc: &str, track_key: String, provider: String) -> Self {
        let mut raw_entries: Vec<(u64, String, Vec<LyricWord>)> = Vec::new();
        let mut any_words = false;

        for raw_line in lrc.lines() {
            let trimmed_line = raw_line.trim();
            if trimmed_line.is_empty() {
                continue;
            }

            let mut timestamps = Vec::new();
            let rest = trimmed_line;

            // Collect all [mm:ss.xx] tags anywhere in the line (typically leading).
            let mut body_out = String::new();
            let bytes = rest.as_bytes();
            let mut i = 0usize;
            while i < bytes.len() {
                if bytes[i] == b'[' {
                    if let Some(close_rel) = rest[i + 1..].find(']') {
                        let inner = &rest[i + 1..i + 1 + close_rel];
                        if let Some(ms) = parse_timestamp_inner(inner) {
                            timestamps.push(ms);
                            i += close_rel + 2;
                            continue;
                        }
                    }
                }
                if let Some(ch) = rest[i..].chars().next() {
                    body_out.push(ch);
                    i += ch.len_utf8();
                } else {
                    break;
                }
            }

            if timestamps.is_empty() {
                continue;
            }

            let body_trimmed = body_out.trim();
            let single_tag = timestamps.len() == 1;
            let inline_words = if single_tag {
                parse_inline_word_tags(body_trimmed, timestamps[0])
            } else {
                Vec::new()
            };
            if !inline_words.is_empty() {
                any_words = true;
            }
            let clean_text = strip_inline_word_tags(&body_out).trim().to_string();
            for ts in timestamps {
                raw_entries.push((ts, clean_text.clone(), inline_words.clone()));
            }
        }

        if raw_entries.is_empty() {
            return Self {
                track_key,
                provider,
                sync_type: "NONE".to_string(),
                lines: Vec::new(),
            };
        }

        raw_entries.sort_by_key(|(ts, _, _)| *ts);

        let mut lines: Vec<LyricLine> = Vec::with_capacity(raw_entries.len());
        for i in 0..raw_entries.len() {
            let (start_ms, ref text, ref raw_words) = raw_entries[i];
            if text.is_empty() {
                if let Some(last) = lines.last_mut() {
                    if last.end_time_ms == 0 && start_ms > last.start_time_ms {
                        last.end_time_ms = start_ms;
                    }
                }
                continue;
            }

            let mut end_ms = 0u64;
            for &(next_start, _, _) in &raw_entries[i + 1..] {
                if next_start > start_ms {
                    end_ms = next_start;
                    break;
                }
            }
            if end_ms == 0 {
                end_ms = start_ms.saturating_add(3500);
            }

            let words = finalize_word_end_times(raw_words, Some(end_ms));
            lines.push(LyricLine {
                start_time_ms: start_ms,
                end_time_ms: end_ms,
                text: text.clone(),
                words,
                translated_text: None,
            });
        }

        let sync_type = if any_words {
            "WORD_SYNCED".to_string()
        } else {
            "LINE_SYNCED".to_string()
        };

        Self {
            track_key,
            provider,
            sync_type,
            lines,
        }
    }
}

fn parse_inline_word_tags(text: &str, line_start_ms: u64) -> Vec<LyricWord> {
    let mut tags: Vec<(usize, usize, u64)> = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(close_rel) = text[i + 1..].find('>') {
                let inner = &text[i + 1..i + 1 + close_rel];
                if let Some(ms) = parse_timestamp_inner(inner) {
                    tags.push((i, i + close_rel + 2, ms));
                    i += close_rel + 2;
                    continue;
                }
            }
        }
        if let Some(ch) = text[i..].chars().next() {
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    if tags.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(tags.len() + 1);
    if tags[0].0 > 0 {
        let lead = &text[..tags[0].0];
        if !lead.trim().is_empty() {
            out.push(LyricWord {
                start_time_ms: line_start_ms,
                end_time_ms: 0,
                text: lead.to_string(),
            });
        }
    }

    for (idx, &(_tag_start, tag_end, start_ms)) in tags.iter().enumerate() {
        let seg_end = if idx + 1 < tags.len() {
            tags[idx + 1].0
        } else {
            text.len()
        };
        let seg = strip_inline_word_tags(&text[tag_end..seg_end]);
        if seg.trim().is_empty() {
            continue;
        }
        out.push(LyricWord {
            start_time_ms: start_ms,
            end_time_ms: 0,
            text: seg,
        });
    }
    out
}

fn finalize_word_end_times(raw_words: &[LyricWord], line_end_ms: Option<u64>) -> Vec<LyricWord> {
    if raw_words.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(raw_words.len());
    for (i, w) in raw_words.iter().enumerate() {
        let mut end_ms = if w.end_time_ms > w.start_time_ms {
            w.end_time_ms
        } else if i + 1 < raw_words.len() {
            raw_words[i + 1].start_time_ms.max(w.start_time_ms + 40)
        } else if let Some(le) = line_end_ms.filter(|&e| e > w.start_time_ms) {
            le.min(w.start_time_ms.saturating_add(2_500))
                .max(w.start_time_ms.saturating_add(40))
        } else {
            w.start_time_ms.saturating_add(450)
        };
        if i + 1 == raw_words.len() {
            if let Some(le) = line_end_ms.filter(|&e| e > w.start_time_ms) {
                end_ms = le
                    .min(w.start_time_ms.saturating_add(2_500))
                    .max(w.start_time_ms.saturating_add(40));
            }
        }
        out.push(LyricWord {
            start_time_ms: w.start_time_ms,
            end_time_ms: end_ms.max(w.start_time_ms.saturating_add(40)),
            text: w.text.clone(),
        });
    }
    out
}

fn parse_timestamp_inner(inner: &str) -> Option<u64> {
    let inner = inner.trim();
    let colon = inner.find(':')?;
    let min_str = &inner[..colon];
    if min_str.is_empty() || min_str.len() > 3 || !min_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let minutes: u64 = min_str.parse().ok()?;
    let after_colon = &inner[colon + 1..];

    let (sec_str, frac_str) = if let Some(sep) = after_colon.find(|c| c == '.' || c == ':') {
        (&after_colon[..sep], Some(&after_colon[sep + 1..]))
    } else {
        (after_colon, None)
    };

    if sec_str.is_empty() || sec_str.len() > 2 || !sec_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let seconds: u64 = sec_str.parse().ok()?;

    let millis = if let Some(frac) = frac_str {
        if frac.is_empty() || frac.len() > 3 || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let val: u64 = frac.parse().ok()?;
        match frac.len() {
            1 => val * 100,
            2 => val * 10,
            _ => val,
        }
    } else {
        0
    };

    Some(minutes * 60_000 + seconds * 1_000 + millis)
}

fn strip_inline_word_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(close_rel) = text[i + 1..].find('>') {
                let inner = &text[i + 1..i + 1 + close_rel];
                if parse_timestamp_inner(inner).is_some() {
                    i += close_rel + 2;
                    continue;
                }
            }
        }
        if let Some(ch) = text[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

#[derive(Clone, Debug)]
pub struct MediaSnapshot {
    pub connected: bool,
    pub source_label: String,
    pub sync_source_label: String,
    pub source_app_id: String,
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: String,
    pub status: PlaybackStatus,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub updated_at_ms: u64,
    pub can_seek: bool,
    pub volume: f32,
    pub is_muted: bool,
    pub is_liked: bool,
    pub is_shuffle: bool,
    pub repeat_mode: RepeatMode,
    pub supports_spotify_extras: bool,
    pub album_art: Option<Arc<IconImage>>,
    pub accent_rgb: (u8, u8, u8),
    pub lyrics: LyricsState,
    pub spectrum: [f32; 16],
    pub vocal_activity: f32,
    pub vocal_onset: f32,
    pub vocal_ratio: f32,
    pub vocal_progress: f32,
    pub has_recent_audio: bool,
}

impl Default for MediaSnapshot {
    fn default() -> Self {
        Self {
            connected: false,
            source_label: String::new(),
            sync_source_label: String::new(),
            source_app_id: String::new(),
            track_id: String::new(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            art_url: String::new(),
            status: PlaybackStatus::Stopped,
            position_ms: 0,
            duration_ms: 0,
            updated_at_ms: 0,
            can_seek: false,
            volume: 1.0,
            is_muted: false,
            is_liked: false,
            is_shuffle: false,
            repeat_mode: RepeatMode::Off,
            supports_spotify_extras: false,
            album_art: None,
            accent_rgb: DEFAULT_ACCENT_RGB,
            lyrics: LyricsState::default(),
            spectrum: [0.0; 16],
            vocal_activity: 0.0,
            vocal_onset: 0.0,
            vocal_ratio: 0.0,
            vocal_progress: 0.0,
            has_recent_audio: false,
        }
    }
}

impl MediaSnapshot {
    pub fn is_playing(&self) -> bool {
        self.status == PlaybackStatus::Playing
    }

    pub fn has_track(&self) -> bool {
        !self.title.trim().is_empty() || !self.track_id.trim().is_empty()
    }

    pub fn interpolated_position_ms(&self, now_ms: u64) -> u64 {
        let base = self.position_ms;
        let max_dur = if self.duration_ms > 0 {
            self.duration_ms
        } else {
            u64::MAX
        };
        if !self.is_playing() || self.updated_at_ms == 0 {
            return base.min(max_dur);
        }
        let elapsed = now_ms.saturating_sub(self.updated_at_ms);
        base.saturating_add(elapsed).min(max_dur)
    }

    pub fn track_cache_key(&self) -> String {
        let tid = self.track_id.trim();
        if !tid.is_empty() {
            return format!("id:{}", tid);
        }
        let t = self.title.trim().to_lowercase();
        let a = self.artist.trim().to_lowercase();
        if t.is_empty() && a.is_empty() {
            String::new()
        } else {
            format!("meta:{}|{}", t, a)
        }
    }
}

pub fn now_monotonic_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    let origin = START.get_or_init(Instant::now);
    origin.elapsed().as_millis().min(u64::MAX as u128) as u64
}

pub fn format_mmss(ms: u64) -> String {
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{}:{:02}", mins, secs)
}

pub fn brighten_accent_rgb(rgb: (u8, u8, u8)) -> (u8, u8, u8) {
    let max_ch = rgb.0.max(rgb.1).max(rgb.2);
    if max_ch >= 140 {
        return rgb;
    }
    let scale = if max_ch > 20 {
        185.0 / max_ch as f32
    } else {
        1.0
    };
    let r = ((rgb.0 as f32 * scale) as i32 + 35).clamp(70, 245) as u8;
    let g = ((rgb.1 as f32 * scale) as i32 + 35).clamp(70, 245) as u8;
    let b = ((rgb.2 as f32 * scale) as i32 + 35).clamp(70, 245) as u8;
    (r, g, b)
}

pub fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let clean = hex.trim().trim_start_matches('#');
    let rgb_str = match clean.len() {
        6 => clean,
        8 => &clean[2..8],
        _ => return None,
    };
    let r = u8::from_str_radix(&rgb_str[0..2], 16).ok()?;
    let g = u8::from_str_radix(&rgb_str[2..4], 16).ok()?;
    let b = u8::from_str_radix(&rgb_str[4..6], 16).ok()?;
    Some((r, g, b))
}

pub fn extract_accent_rgb(img: &IconImage) -> (u8, u8, u8) {
    if img.width == 0 || img.height == 0 || img.bgra_premul.is_empty() {
        return DEFAULT_ACCENT_RGB;
    }

    let step_x = (img.width / 24).max(1);
    let step_y = (img.height / 24).max(1);

    let mut sum_r = 0.0_f64;
    let mut sum_g = 0.0_f64;
    let mut sum_b = 0.0_f64;
    let mut total_w = 0.0_f64;

    let mut fb_r = 0.0_f64;
    let mut fb_g = 0.0_f64;
    let mut fb_b = 0.0_f64;
    let mut fb_count = 0.0_f64;

    let mut y = 0;
    while y < img.height {
        let mut x = 0;
        while x < img.width {
            let idx = (y * img.width + x) as usize;
            if let Some(&px) = img.bgra_premul.get(idx) {
                let a = (px >> 24) & 0xFF;
                if a >= 96 {
                    let pr = (px >> 16) & 0xFF;
                    let pg = (px >> 8) & 0xFF;
                    let pb = px & 0xFF;

                    let r = ((pr * 255) / a).min(255) as f64;
                    let g = ((pg * 255) / a).min(255) as f64;
                    let b = ((pb * 255) / a).min(255) as f64;

                    let max_c = r.max(g).max(b);
                    let min_c = r.min(g).min(b);
                    let sat = if max_c > 1.0 {
                        (max_c - min_c) / max_c
                    } else {
                        0.0
                    };
                    let luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;

                    fb_r += r;
                    fb_g += g;
                    fb_b += b;
                    fb_count += 1.0;

                    // Prefer vibrant mid-tone colors over muddy darks or washed whites.
                    if sat >= 0.18 && luma >= 0.12 && luma <= 0.88 {
                        let w = sat * sat * (1.0 - (luma - 0.52).abs() * 1.15).max(0.15);
                        sum_r += r * w;
                        sum_g += g * w;
                        sum_b += b * w;
                        total_w += w;
                    }
                }
            }
            x += step_x;
        }
        y += step_y;
    }

    let raw = if total_w > 0.001 {
        (
            (sum_r / total_w).round().clamp(0.0, 255.0) as u8,
            (sum_g / total_w).round().clamp(0.0, 255.0) as u8,
            (sum_b / total_w).round().clamp(0.0, 255.0) as u8,
        )
    } else if fb_count > 0.0 {
        (
            (fb_r / fb_count).round().clamp(0.0, 255.0) as u8,
            (fb_g / fb_count).round().clamp(0.0, 255.0) as u8,
            (fb_b / fb_count).round().clamp(0.0, 255.0) as u8,
        )
    } else {
        return DEFAULT_ACCENT_RGB;
    };

    brighten_accent_rgb(raw)
}

// =============================================================================
// 16-Band Real-Time FFT Spectrum Analyzer (matching SPOTIISLAND DSP parameters)
// =============================================================================

const FFT_SIZE: usize = 1024;
const FFT_HOP: usize = 256;
const BAND_COUNT: usize = 16;

const BAND_RANGES: [(f32, f32); BAND_COUNT] = [
    (45.0, 75.0),
    (75.0, 115.0),
    (115.0, 165.0),
    (165.0, 230.0),
    (230.0, 320.0),
    (320.0, 440.0),
    (440.0, 600.0),
    (600.0, 820.0),
    (820.0, 1120.0),
    (1120.0, 1550.0),
    (1550.0, 2150.0),
    (2150.0, 3000.0),
    (3000.0, 4200.0),
    (4200.0, 5800.0),
    (5800.0, 8200.0),
    (8200.0, 12000.0),
];

pub struct SpectrumAnalyzer {
    ring: [f32; FFT_SIZE],
    hann: [f32; FFT_SIZE],
    fft_re: [f32; FFT_SIZE],
    fft_im: [f32; FFT_SIZE],
    bands: [f32; BAND_COUNT],
    write_pos: usize,
    filled: usize,
    samples_since_fft: usize,
    sample_rate: u32,
    running_peak: f32,
}

impl SpectrumAnalyzer {
    pub fn new(sample_rate: u32) -> Self {
        let mut hann = [0.0_f32; FFT_SIZE];
        let denom = (FFT_SIZE - 1) as f32;
        for (i, slot) in hann.iter_mut().enumerate() {
            *slot = 0.5 * (1.0 - (2.0 * PI * i as f32 / denom).cos());
        }
        Self {
            ring: [0.0; FFT_SIZE],
            hann,
            fft_re: [0.0; FFT_SIZE],
            fft_im: [0.0; FFT_SIZE],
            bands: [0.0; BAND_COUNT],
            write_pos: 0,
            filled: 0,
            samples_since_fft: 0,
            sample_rate: sample_rate.max(8_000),
            running_peak: 0.04,
        }
    }

    pub fn push_mono_samples(&mut self, samples: &[f32]) -> Option<[f32; 16]> {
        if samples.is_empty() {
            return None;
        }
        let mut ran = false;
        for &s in samples {
            self.ring[self.write_pos] = if s.is_finite() { s } else { 0.0 };
            self.write_pos = (self.write_pos + 1) % FFT_SIZE;
            if self.filled < FFT_SIZE {
                self.filled += 1;
            }
            self.samples_since_fft += 1;
            if self.filled >= FFT_SIZE && self.samples_since_fft >= FFT_HOP {
                self.samples_since_fft = 0;
                self.process_window();
                ran = true;
            }
        }
        if self.filled >= FFT_SIZE && self.samples_since_fft > 0 && samples.len() >= FFT_SIZE {
            self.samples_since_fft = 0;
            self.process_window();
            ran = true;
        }
        if ran {
            Some(self.bands)
        } else {
            None
        }
    }

    pub fn bands(&self) -> [f32; 16] {
        self.bands
    }

    pub fn decay_idle(&mut self) -> [f32; 16] {
        for b in &mut self.bands {
            *b *= 0.78;
            if *b < 0.005 {
                *b = 0.0;
            }
        }
        self.bands
    }

    pub fn procedural_bands(phase: f32, playing: bool) -> [f32; 16] {
        let mut out = [0.0_f32; BAND_COUNT];
        let center = (BAND_COUNT - 1) as f32 * 0.5;
        let half = BAND_COUNT as f32 * 0.5;
        if !playing {
            for (i, slot) in out.iter_mut().enumerate() {
                let dist = (i as f32 - center).abs() / half;
                *slot = (0.04 + (1.0 - dist) * 0.11).clamp(0.0, 1.0);
            }
            return out;
        }
        for (i, slot) in out.iter_mut().enumerate() {
            let idx = i as f32;
            let dist = (idx - center).abs() / half;
            let envelope = 1.0 - dist * 0.34;
            let w1 = (phase * 1.45 + idx * 0.62).sin() * 0.5 + 0.5;
            let w2 = (phase * 2.35 - idx * 0.41 + 1.1).sin() * 0.5 + 0.5;
            let w3 = (phase * 3.70 + idx * 1.15).cos() * 0.5 + 0.5;
            let raw = (w1 * 0.48 + w2 * 0.34 + w3 * 0.18) * envelope;
            *slot = (0.14 + raw * 0.82).clamp(0.0, 1.0);
        }
        out
    }

    fn process_window(&mut self) {
        let mut sum_sq = 0.0_f32;
        for i in 0..FFT_SIZE {
            let idx = (self.write_pos + i) % FFT_SIZE;
            let sample = self.ring[idx];
            sum_sq += sample * sample;
            self.fft_re[i] = sample * self.hann[i];
            self.fft_im[i] = 0.0;
        }

        let rms = (sum_sq / FFT_SIZE as f32).sqrt();
        if rms < 0.0012 {
            self.decay_idle();
            return;
        }

        compute_fft_radix2(&mut self.fft_re, &mut self.fft_im);

        let hz_per_bin = self.sample_rate as f32 / FFT_SIZE as f32;
        let half_bins = FFT_SIZE / 2;
        let inv_n = 1.0 / FFT_SIZE as f32;

        let mut raw_bands = [0.0_f32; BAND_COUNT];
        let mut frame_peak = 0.0_f32;

        for (b, &(low_hz, high_hz)) in BAND_RANGES.iter().enumerate() {
            let start_bin = ((low_hz / hz_per_bin).floor() as usize).clamp(1, half_bins - 1);
            let end_bin = ((high_hz / hz_per_bin).ceil() as usize)
                .clamp(start_bin, half_bins - 1);

            let mut sum_mag = 0.0_f32;
            let mut max_mag = 0.0_f32;
            let mut count = 0u32;

            for bin in start_bin..=end_bin {
                let re = self.fft_re[bin];
                let im = self.fft_im[bin];
                let mag = (re * re + im * im).sqrt() * inv_n;
                sum_mag += mag;
                if mag > max_mag {
                    max_mag = mag;
                }
                count += 1;
            }

            let avg_mag = if count > 0 {
                sum_mag / count as f32
            } else {
                0.0
            };
            let tilt = 1.0 + b as f32 * 0.035;
            let energy = (max_mag * 0.65 + avg_mag * 0.35) * tilt;
            raw_bands[b] = energy;
            if energy > frame_peak {
                frame_peak = energy;
            }
        }

        self.running_peak = frame_peak.max((self.running_peak * 0.992).max(0.025));

        let mut spatial = [0.0_f32; BAND_COUNT];
        for b in 0..BAND_COUNT {
            let prev = if b > 0 { raw_bands[b - 1] } else { raw_bands[b] };
            let next = if b + 1 < BAND_COUNT {
                raw_bands[b + 1]
            } else {
                raw_bands[b]
            };
            let blended = prev * 0.18 + raw_bands[b] * 0.64 + next * 0.18;
            let norm = (blended / self.running_peak).clamp(0.0, 1.0);
            spatial[b] = norm.powf(0.68);
        }

        for b in 0..BAND_COUNT {
            let target = spatial[b];
            let alpha = if target > self.bands[b] { 0.64 } else { 0.22 };
            self.bands[b] = (self.bands[b] + (target - self.bands[b]) * alpha).clamp(0.0, 1.0);
        }
    }
}

fn compute_fft_radix2(re: &mut [f32; FFT_SIZE], im: &mut [f32; FFT_SIZE]) {
    let n = FFT_SIZE;
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= n {
        let angle = -2.0 * PI / len as f32;
        let wlen_re = angle.cos();
        let wlen_im = angle.sin();
        let half = len >> 1;

        let mut i = 0usize;
        while i < n {
            let mut w_re = 1.0_f32;
            let mut w_im = 0.0_f32;
            for k in 0..half {
                let u_re = re[i + k];
                let u_im = im[i + k];
                let t_re = re[i + k + half];
                let t_im = im[i + k + half];
                let v_re = t_re * w_re - t_im * w_im;
                let v_im = t_re * w_im + t_im * w_re;

                re[i + k] = u_re + v_re;
                im[i + k] = u_im + v_im;
                re[i + k + half] = u_re - v_re;
                im[i + k + half] = u_im - v_im;

                let next_w_re = w_re * wlen_re - w_im * wlen_im;
                let next_w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_w_re;
                w_im = next_w_im;
            }
            i += len;
        }
        len <<= 1;
    }
}

// =============================================================================
// Spicetify Bridge JSON Parsers (SPOTIISLAND Protocol)
// =============================================================================

fn normalize_spotify_art_url(raw: &str) -> String {
    let s = raw.trim();
    if let Some(id) = s.strip_prefix("spotify:image:") {
        if !id.is_empty() {
            return format!("https://i.scdn.co/image/{}", id);
        }
    }
    if s.starts_with("https://") || s.starts_with("http://") {
        return s.to_string();
    }
    String::new()
}

pub fn parse_spicetify_state_json(json: &str, prev: &MediaSnapshot) -> Option<MediaSnapshot> {
    let val: serde_json::Value = serde_json::from_str(json).ok()?;
    let obj = val.as_object()?;
    let msg_type = obj.get("type")?.as_str()?;
    if !msg_type.eq_ignore_ascii_case("state") {
        return None;
    }

    let track_id = obj
        .get("trackId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let title = obj
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let artist = obj
        .get("artist")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let album = obj
        .get("album")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let art_url = normalize_spotify_art_url(
        obj.get("artUrl").and_then(|v| v.as_str()).unwrap_or(""),
    );
    let is_playing = obj
        .get("isPlaying")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let position_ms = obj
        .get("positionMs")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .max(0) as u64;
    let duration_ms = obj
        .get("durationMs")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .max(0) as u64;
    let volume = obj
        .get("volume")
        .and_then(|v| v.as_f64())
        .map(|v| (v as f32).clamp(0.0, 1.0))
        .unwrap_or(1.0);
    let is_muted = obj
        .get("isMuted")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let is_liked = obj
        .get("isLiked")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let is_shuffle = obj
        .get("isShuffle")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let repeat_mode = match obj.get("repeatMode").and_then(|v| v.as_i64()).unwrap_or(0) {
        1 => RepeatMode::Context,
        2 => RepeatMode::Track,
        _ => RepeatMode::Off,
    };

    let has_any_track = !title.trim().is_empty() || !track_id.trim().is_empty();
    let status = if is_playing && has_any_track {
        PlaybackStatus::Playing
    } else if has_any_track {
        PlaybackStatus::Paused
    } else {
        PlaybackStatus::Stopped
    };

    let mut next = MediaSnapshot {
        connected: true,
        source_label: "Spotify".to_string(),
        sync_source_label: "Spicetify".to_string(),
        source_app_id: "Spotify.exe".to_string(),
        track_id,
        title,
        artist,
        album,
        art_url,
        status,
        position_ms,
        duration_ms,
        updated_at_ms: now_monotonic_ms(),
        can_seek: duration_ms > 0,
        volume,
        is_muted,
        is_liked,
        is_shuffle,
        repeat_mode,
        supports_spotify_extras: true,
        album_art: None,
        accent_rgb: DEFAULT_ACCENT_RGB,
        lyrics: LyricsState::default(),
        spectrum: prev.spectrum,
        vocal_activity: prev.vocal_activity,
        vocal_onset: prev.vocal_onset,
        vocal_ratio: prev.vocal_ratio,
        vocal_progress: prev.vocal_progress,
        has_recent_audio: prev.has_recent_audio,
    };

    let prev_key = prev.track_cache_key();
    let next_key = next.track_cache_key();
    if !next_key.is_empty() && next_key == prev_key {
        if next.art_url == prev.art_url || next.art_url.is_empty() {
            next.album_art = prev.album_art.clone();
        }
        next.accent_rgb = prev.accent_rgb;
        next.lyrics = prev.lyrics.clone();
    }

    Some(next)
}

fn parse_flexible_words_array(val: Option<&serde_json::Value>) -> Vec<LyricWord> {
    let Some(arr) = val.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let text = obj
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if text.is_empty() {
            continue;
        }
        let start_time_ms = obj
            .get("startTimeMs")
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
            .max(0) as u64;
        let end_time_ms = obj
            .get("endTimeMs")
            .and_then(|v| v.as_i64())
            .filter(|&e| e > 0)
            .map(|e| e as u64)
            .unwrap_or(0);
        out.push(LyricWord {
            start_time_ms,
            end_time_ms,
            text,
        });
    }
    out
}

pub fn parse_spicetify_lyrics_json(
    json: &str,
) -> Option<(String, Option<(u8, u8, u8)>, LyricsState)> {
    let val: serde_json::Value = serde_json::from_str(json).ok()?;
    let obj = val.as_object()?;
    let msg_type = obj.get("type")?.as_str()?;
    if !msg_type.eq_ignore_ascii_case("lyrics") {
        return None;
    }

    let track_id = obj
        .get("trackId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let sync_type = obj
        .get("syncType")
        .and_then(|v| v.as_str())
        .unwrap_or("NONE");
    let provider = obj
        .get("provider")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Spotify")
        .to_string();
    let accent_rgb = obj
        .get("accentHex")
        .and_then(|v| v.as_str())
        .and_then(parse_hex_rgb)
        .map(brighten_accent_rgb);

    let track_key = if !track_id.is_empty() {
        format!("id:{}", track_id)
    } else {
        String::new()
    };

    if sync_type.eq_ignore_ascii_case("NONE") {
        return Some((
            track_id,
            accent_rgb,
            LyricsState {
                track_key,
                provider,
                sync_type: "NONE".to_string(),
                lines: Vec::new(),
            },
        ));
    }

    let is_synced = sync_type.eq_ignore_ascii_case("LINE_SYNCED")
        || sync_type.eq_ignore_ascii_case("SYLLABLE_SYNCED")
        || sync_type.eq_ignore_ascii_case("WORD_SYNCED");

    let raw_lines = obj.get("lines").and_then(|v| v.as_array())?;
    let mut parsed: Vec<(u64, Option<u64>, String, Vec<LyricWord>)> =
        Vec::with_capacity(raw_lines.len());

    for (idx, item) in raw_lines.iter().enumerate() {
        let text = item
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if text.is_empty() {
            continue;
        }
        let start_ms = if is_synced {
            item.get("startTimeMs")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .max(0) as u64
        } else {
            (idx as u64) * 3500
        };
        let end_ms = if is_synced {
            item.get("endTimeMs")
                .and_then(|v| v.as_i64())
                .filter(|&e| e > 0)
                .map(|e| e as u64)
        } else {
            Some(start_ms + 3500)
        };
        let words = if is_synced {
            parse_flexible_words_array(item.get("words"))
        } else {
            Vec::new()
        };
        parsed.push((start_ms, end_ms, text, words));
    }

    if is_synced {
        parsed.sort_by_key(|(start, _, _, _)| *start);
    }

    let mut lines = Vec::with_capacity(parsed.len());
    for i in 0..parsed.len() {
        let (start_ms, end_opt, ref text, ref raw_words) = parsed[i];
        let mut end_ms = end_opt.unwrap_or(0);
        if end_ms <= start_ms {
            for &(next_start, _, _, _) in &parsed[i + 1..] {
                if next_start > start_ms {
                    end_ms = next_start;
                    break;
                }
            }
        }
        if end_ms <= start_ms {
            end_ms = start_ms.saturating_add(3500);
        }
        let words = finalize_word_end_times(raw_words, Some(end_ms));
        lines.push(LyricLine {
            start_time_ms: start_ms,
            end_time_ms: end_ms,
            text: text.clone(),
            words,
            translated_text: None,
        });
    }

    let normalized_sync_type = if is_synced {
        if sync_type.eq_ignore_ascii_case("SYLLABLE_SYNCED") {
            "SYLLABLE_SYNCED"
        } else if sync_type.eq_ignore_ascii_case("WORD_SYNCED") {
            "WORD_SYNCED"
        } else {
            "LINE_SYNCED"
        }
    } else {
        "UNSYNCED"
    }
    .to_string();

    Some((
        track_id,
        accent_rgb,
        LyricsState {
            track_key,
            provider,
            sync_type: normalized_sync_type,
            lines,
        },
    ))
}

// =============================================================================
// Pure Rust SHA-1 & Base64 (for RFC 6455 WebSocket Handshake, Zero New Crates)
// =============================================================================

pub fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0x00);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 80];
    for chunk in msg.chunks_exact(64) {
        for i in 0..16 {
            let off = i * 4;
            w[i] = u32::from_be_bytes([chunk[off], chunk[off + 1], chunk[off + 2], chunk[off + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let mut a = h0;
        let mut b = h1;
        let mut c = h2;
        let mut d = h3;
        let mut e = h4;

        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

pub fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((data.len() + 2) / 3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

// =============================================================================
// Vocal Activity Detector (Center-Channel Formant + Syllable Onset, Zero Crates)
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct VocalFrameMetrics {
    pub vocal_activity: f64,
    pub syllable_onset: f64,
    pub vocal_ratio: f64,
    pub has_recent_audio: bool,
}

impl VocalFrameMetrics {
    pub fn new(
        vocal_activity: f64,
        syllable_onset: f64,
        vocal_ratio: f64,
        has_recent_audio: bool,
    ) -> Self {
        Self {
            vocal_activity,
            syllable_onset,
            vocal_ratio,
            has_recent_audio,
        }
    }
}

pub struct VocalActivityDetector {
    mid_ring: [f32; FFT_SIZE],
    side_ring: [f32; FFT_SIZE],
    hann: [f32; FFT_SIZE],
    mid_re: [f64; FFT_SIZE],
    mid_im: [f64; FFT_SIZE],
    side_re: [f64; FFT_SIZE],
    side_im: [f64; FFT_SIZE],
    prev_log_vocal: [f64; FFT_SIZE / 2],
    write_pos: usize,
    filled: usize,
    samples_since_fft: usize,
    sample_rate: u32,
    vocal_peak: f64,
    vocal_floor: f64,
    flux_avg: f64,
    flux_peak: f64,
    vocal_activity: f64,
    syllable_onset: f64,
    vocal_ratio: f64,
}

impl Default for VocalActivityDetector {
    fn default() -> Self {
        Self::new(48_000)
    }
}

impl VocalActivityDetector {
    pub fn new(sample_rate: u32) -> Self {
        let mut hann = [0.0_f32; FFT_SIZE];
        let denom = (FFT_SIZE - 1) as f64;
        for (i, slot) in hann.iter_mut().enumerate() {
            *slot = (0.5 * (1.0 - (2.0 * std::f64::consts::PI * i as f64 / denom).cos())) as f32;
        }
        Self {
            mid_ring: [0.0; FFT_SIZE],
            side_ring: [0.0; FFT_SIZE],
            hann,
            mid_re: [0.0; FFT_SIZE],
            mid_im: [0.0; FFT_SIZE],
            side_re: [0.0; FFT_SIZE],
            side_im: [0.0; FFT_SIZE],
            prev_log_vocal: [0.0; FFT_SIZE / 2],
            write_pos: 0,
            filled: 0,
            samples_since_fft: 0,
            sample_rate: sample_rate.max(8_000),
            vocal_peak: 0.008,
            vocal_floor: 0.001,
            flux_avg: 0.015,
            flux_peak: 0.04,
            vocal_activity: 0.0,
            syllable_onset: 0.0,
            vocal_ratio: 0.0,
        }
    }

    pub fn feed_mono_samples(&mut self, mono_samples: &[f32], sample_rate: u32) {
        self.feed_stereo_samples(mono_samples, &[], sample_rate);
    }

    pub fn feed_stereo_samples(
        &mut self,
        mid_samples: &[f32],
        side_samples: &[f32],
        sample_rate: u32,
    ) {
        if mid_samples.is_empty() || sample_rate == 0 {
            return;
        }
        self.sample_rate = sample_rate.max(8_000);
        let has_side = !side_samples.is_empty();

        for (i, &mid) in mid_samples.iter().enumerate() {
            let pos = self.write_pos;
            self.mid_ring[pos] = if mid.is_finite() { mid } else { 0.0 };
            let side = if has_side && i < side_samples.len() {
                side_samples[i]
            } else {
                0.0
            };
            self.side_ring[pos] = if side.is_finite() { side } else { 0.0 };
            self.write_pos = (pos + 1) % FFT_SIZE;

            if self.filled < FFT_SIZE {
                self.filled += 1;
            }
            self.samples_since_fft += 1;
            if self.filled >= FFT_SIZE && self.samples_since_fft >= FFT_HOP {
                self.samples_since_fft = 0;
                self.process_window();
            }
        }

        if self.filled >= FFT_SIZE && self.samples_since_fft > 0 && mid_samples.len() >= FFT_SIZE {
            self.samples_since_fft = 0;
            self.process_window();
        }
    }

    pub fn metrics(&self, has_recent_audio: bool) -> VocalFrameMetrics {
        VocalFrameMetrics {
            vocal_activity: self.vocal_activity,
            syllable_onset: self.syllable_onset,
            vocal_ratio: self.vocal_ratio,
            has_recent_audio,
        }
    }

    pub fn decay_toward_silence(&mut self, factor: f64) {
        let clamped = factor.clamp(0.0, 0.99);
        if clamped == 0.0 {
            self.vocal_activity = 0.0;
            self.syllable_onset = 0.0;
            self.vocal_ratio = 0.0;
            return;
        }
        self.vocal_activity *= clamped;
        self.syllable_onset *= clamped * 0.78;
        self.vocal_ratio *= clamped.max(0.80);

        if self.vocal_activity < 0.004 {
            self.vocal_activity = 0.0;
        }
        if self.syllable_onset < 0.004 {
            self.syllable_onset = 0.0;
        }
        if self.vocal_ratio < 0.004 {
            self.vocal_ratio = 0.0;
        }
    }

    fn process_window(&mut self) {
        let mut mid_sum_sq = 0.0_f64;
        let mut side_sum_sq = 0.0_f64;

        for i in 0..FFT_SIZE {
            let idx = (self.write_pos + i) % FFT_SIZE;
            let m = self.mid_ring[idx] as f64;
            let s = self.side_ring[idx] as f64;
            mid_sum_sq += m * m;
            side_sum_sq += s * s;

            let win = self.hann[i] as f64;
            self.mid_re[i] = m * win;
            self.mid_im[i] = 0.0;
            self.side_re[i] = s * win;
            self.side_im[i] = 0.0;
        }

        let mid_rms = (mid_sum_sq / FFT_SIZE as f64).sqrt();
        if mid_rms < 0.0012 {
            self.prev_log_vocal.fill(0.0);
            self.vocal_activity *= 0.72;
            self.syllable_onset *= 0.65;
            self.vocal_ratio *= 0.75;
            if self.vocal_activity < 0.004 {
                self.vocal_activity = 0.0;
            }
            if self.syllable_onset < 0.004 {
                self.syllable_onset = 0.0;
            }
            if self.vocal_ratio < 0.004 {
                self.vocal_ratio = 0.0;
            }
            return;
        }

        compute_fft_radix2_f64(&mut self.mid_re, &mut self.mid_im);
        let side_rms = (side_sum_sq / FFT_SIZE as f64).sqrt();
        let use_side = side_rms >= 0.0005;
        if use_side {
            compute_fft_radix2_f64(&mut self.side_re, &mut self.side_im);
        }

        let hz_per_bin = self.sample_rate as f64 / FFT_SIZE as f64;
        let half_bins = FFT_SIZE / 2;
        let inv_n = 1.0 / FFT_SIZE as f64;

        let mut bass_sq = 0.0_f64;
        let mut chest_sq = 0.0_f64;
        let mut formant_sq = 0.0_f64;
        let mut presence_sq = 0.0_f64;
        let mut side_vocal_sq = 0.0_f64;

        let mut flux_sum = 0.0_f64;
        let mut flux_max = 0.0_f64;
        let mut flux_bins = 0usize;

        for bin in 1..half_bins {
            let freq = bin as f64 * hz_per_bin;
            if !(45.0..=4600.0).contains(&freq) {
                continue;
            }

            let mid_mag =
                (self.mid_re[bin] * self.mid_re[bin] + self.mid_im[bin] * self.mid_im[bin]).sqrt()
                    * inv_n;
            let side_mag = if use_side {
                (self.side_re[bin] * self.side_re[bin] + self.side_im[bin] * self.side_im[bin])
                    .sqrt()
                    * inv_n
            } else {
                0.0
            };

            if freq <= 190.0 {
                bass_sq += mid_mag * mid_mag;
                continue;
            }

            if (200.0..650.0).contains(&freq) {
                let center_mag = (mid_mag - 0.78 * side_mag).max(0.0);
                chest_sq += center_mag * center_mag;
            } else if (650.0..2600.0).contains(&freq) {
                let center_mag = (mid_mag - 0.85 * side_mag).max(0.0);
                formant_sq += center_mag * center_mag;
            } else if (2600.0..=4600.0).contains(&freq) {
                let center_mag = (mid_mag - 0.75 * side_mag).max(0.0);
                presence_sq += center_mag * center_mag;
            }

            if (250.0..=3400.0).contains(&freq) {
                side_vocal_sq += side_mag * side_mag;
            }

            if (250.0..=4200.0).contains(&freq) {
                let flux_center = (mid_mag - 0.82 * side_mag).max(0.0);
                let curr_log = (1.0 + 24.0 * flux_center).ln();
                let diff = curr_log - self.prev_log_vocal[bin];
                if diff > 0.0 {
                    flux_sum += diff;
                    if diff > flux_max {
                        flux_max = diff;
                    }
                }
                self.prev_log_vocal[bin] = curr_log;
                flux_bins += 1;
            }
        }

        let bass_energy = bass_sq.sqrt();
        let chest_energy = chest_sq.sqrt();
        let formant_energy = formant_sq.sqrt();
        let presence_energy = presence_sq.sqrt();
        let side_vocal_energy = side_vocal_sq.sqrt();
        let flux = if flux_bins > 0 {
            (flux_sum / flux_bins as f64) + flux_max * 0.04
        } else {
            0.0
        };

        let vocal_energy = chest_energy * 0.24 + formant_energy * 0.56 + presence_energy * 0.20;
        let accompaniment = bass_energy * 0.55 + side_vocal_energy * 0.75 + 0.0004;
        let ratio = (vocal_energy / (vocal_energy + accompaniment)).clamp(0.0, 1.0);
        self.vocal_ratio = ratio;

        let dominance_gate = ((ratio - 0.14) / 0.42).clamp(0.0, 1.0);

        self.vocal_peak = vocal_energy.max((self.vocal_peak * 0.996).max(0.006));
        if vocal_energy < self.vocal_floor {
            self.vocal_floor = self.vocal_floor * 0.85 + vocal_energy * 0.15;
        } else {
            self.vocal_floor =
                (self.vocal_peak * 0.35).min(self.vocal_floor * 0.997 + vocal_energy * 0.003);
        }

        let norm_energy = ((vocal_energy - self.vocal_floor)
            / (self.vocal_peak - self.vocal_floor).max(0.004))
        .clamp(0.0, 1.0);
        let target_activity = norm_energy.powf(0.72) * dominance_gate;
        let alpha = if target_activity > self.vocal_activity {
            0.45
        } else {
            0.20
        };
        self.vocal_activity =
            (self.vocal_activity + (target_activity - self.vocal_activity) * alpha).clamp(0.0, 1.0);

        self.flux_avg = self.flux_avg * 0.88 + flux * 0.12;
        self.flux_peak = flux.max((self.flux_peak * 0.994).max(0.02));
        let raw_onset = if flux > self.flux_avg * 1.35 + 0.012 {
            ((flux - self.flux_avg) / self.flux_peak.max(0.025)).clamp(0.0, 1.0) * dominance_gate
        } else {
            0.0
        };
        self.syllable_onset = if raw_onset > self.syllable_onset {
            raw_onset
        } else {
            self.syllable_onset * 0.84
        };

        if self.vocal_activity < 0.004 {
            self.vocal_activity = 0.0;
        }
        if self.syllable_onset < 0.004 {
            self.syllable_onset = 0.0;
        }
    }
}

fn compute_fft_radix2_f64(re: &mut [f64; FFT_SIZE], im: &mut [f64; FFT_SIZE]) {
    let n = FFT_SIZE;
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= n {
        let angle = -2.0 * std::f64::consts::PI / len as f64;
        let wlen_re = angle.cos();
        let wlen_im = angle.sin();
        let half = len >> 1;

        let mut i = 0usize;
        while i < n {
            let mut w_re = 1.0_f64;
            let mut w_im = 0.0_f64;
            for k in 0..half {
                let u_re = re[i + k];
                let u_im = im[i + k];
                let t_re = re[i + k + half];
                let t_im = im[i + k + half];
                let v_re = t_re * w_re - t_im * w_im;
                let v_im = t_re * w_im + t_im * w_re;

                re[i + k] = u_re + v_re;
                im[i + k] = u_im + v_im;
                re[i + k + half] = u_re - v_re;
                im[i + k + half] = u_im - v_im;

                let next_w_re = w_re * wlen_re - w_im * wlen_im;
                let next_w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_w_re;
                w_im = next_w_im;
            }
            i += len;
        }
        len <<= 1;
    }
}

// =============================================================================
// Vocal-Aware Karaoke Tracker & Word Timing Helpers (Pure Rust, No Regex)
// =============================================================================

#[derive(Debug, Clone, Default)]
pub struct VocalKaraokeTracker {
    line_start_ms: i64,
    line_span_ms: f64,
    est_singing_ms: f64,
    word_count: usize,
    last_position_ms: i64,
    progress: f64,
    is_initialized: bool,
}

impl VocalKaraokeTracker {
    pub fn new() -> Self {
        Self {
            word_count: 1,
            ..Self::default()
        }
    }

    pub fn progress(&self) -> f64 {
        self.progress
    }

    pub fn reset(
        &mut self,
        line_start_ms: i64,
        line_end_ms: Option<i64>,
        word_count: usize,
        syllable_count: usize,
        current_position_ms: i64,
    ) {
        let safe_syllables = syllable_count.max(1) as i64;
        let raw_gap = match line_end_ms {
            Some(end) if end > line_start_ms => end - line_start_ms,
            _ => 2200_i64.max(safe_syllables * 340),
        };

        self.line_start_ms = line_start_ms;
        self.line_span_ms = (raw_gap as f64).clamp(500.0, 14_000.0);

        let syllable_target_ms = (safe_syllables as f64 * 320.0).max(1400.0);
        self.est_singing_ms =
            (raw_gap as f64 * 0.90).clamp(500.0, syllable_target_ms.max(2200.0));
        if (raw_gap as f64) < self.est_singing_ms {
            self.est_singing_ms = (raw_gap as f64 * 0.94).max(450.0);
        }

        self.word_count = word_count.max(1);
        self.progress =
            ((current_position_ms - line_start_ms) as f64 / self.est_singing_ms).clamp(0.0, 1.0);
        self.last_position_ms = current_position_ms;
        self.is_initialized = true;
    }

    pub fn clear(&mut self) {
        self.is_initialized = false;
        self.progress = 0.0;
        self.last_position_ms = 0;
    }

    pub fn update(
        &mut self,
        position_ms: i64,
        is_playing: bool,
        vocal: VocalFrameMetrics,
    ) -> f64 {
        if !self.is_initialized {
            return 0.0;
        }

        // Detect seek jumps cleanly and snap progress immediately.
        if position_ms < self.last_position_ms - 160 || position_ms > self.last_position_ms + 900 {
            self.progress =
                ((position_ms - self.line_start_ms) as f64 / self.est_singing_ms).clamp(0.0, 1.0);
            self.last_position_ms = position_ms;
            return self.progress;
        }

        let dt_ms = (position_ms - self.last_position_ms).clamp(0, 250);
        self.last_position_ms = position_ms;

        if !is_playing || dt_ms <= 0 {
            return self.progress;
        }

        let t_sing =
            ((position_ms - self.line_start_ms) as f64 / self.est_singing_ms).clamp(0.0, 1.0);
        let t_line =
            ((position_ms - self.line_start_ms) as f64 / self.line_span_ms).clamp(0.0, 1.0);

        if !vocal.has_recent_audio {
            self.progress = self.progress.max(t_sing).clamp(0.0, 1.0);
            return self.progress;
        }

        let base_rate = 1.0 / (self.est_singing_ms / 1000.0);
        let dt_sec = dt_ms as f64 / 1000.0;

        let rate_scale = if vocal.vocal_activity < 0.14 {
            if self.progress < 0.04 && t_line < 0.28 {
                0.05
            } else {
                0.14
            }
        } else {
            0.72 + 1.25 * vocal.vocal_activity
        };

        let word_count_f = self.word_count as f64;
        let onset_nudge = if vocal.vocal_activity >= 0.14 && vocal.syllable_onset > 0.20 {
            (0.18 / word_count_f).min((vocal.syllable_onset - 0.20) * (0.28 / word_count_f))
        } else {
            0.0
        };

        let next = self.progress + (base_rate * rate_scale * dt_sec) + onset_nudge;

        let max_lead = (t_sing * 1.42 + 0.14).min(1.0);
        let min_floor = if t_line >= 0.84 {
            ((t_line - 0.84) / 0.14).clamp(0.0, 1.0)
        } else if t_sing > 0.24 {
            (t_sing - 0.26).max(0.0)
        } else {
            0.0
        };

        self.progress = self.progress.max(next.min(max_lead)).clamp(min_floor, 1.0);
        self.progress
    }
}

fn split_word_tokens_with_trailing_ws(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some(&(start, ch)) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        while let Some(&(_, c)) = chars.peek() {
            if c.is_whitespace() {
                break;
            }
            chars.next();
        }
        while let Some(&(_, c)) = chars.peek() {
            if !c.is_whitespace() {
                break;
            }
            chars.next();
        }
        let end = chars.peek().map(|&(idx, _)| idx).unwrap_or(text.len());
        out.push(&text[start..end]);
    }
    out
}

pub fn build_word_timings(line: &LyricLine, fallback_duration_ms: u64) -> Vec<LyricWord> {
    if !line.words.is_empty() {
        return line.words.clone();
    }
    if line.text.trim().is_empty() {
        return Vec::new();
    }

    let tokens = split_word_tokens_with_trailing_ws(&line.text);
    if tokens.is_empty() {
        return Vec::new();
    }

    let raw_gap = if line.end_time_ms > line.start_time_ms {
        line.end_time_ms - line.start_time_ms
    } else {
        fallback_duration_ms
    };
    let char_len = line.text.chars().count() as u64;
    let max_sensible_ms = 2200_u64.max(char_len * 145);
    let effective_ms = raw_gap.clamp(550, max_sensible_ms);

    let mut weights = Vec::with_capacity(tokens.len());
    let mut total_weight = 0.0_f64;
    for token in &tokens {
        let trimmed = token.trim();
        let mut w = trimmed.chars().count() as f64 + 1.4;
        if let Some(last_ch) = trimmed.chars().last() {
            if matches!(last_ch, ',' | '.' | '!' | '?' | ';' | ':') {
                w += 1.2;
            }
        }
        weights.push(w);
        total_weight += w;
    }

    let mut result = Vec::with_capacity(tokens.len());
    let mut cursor_ms = line.start_time_ms as f64;
    let line_end_ms = line.start_time_ms.saturating_add(effective_ms);

    for (i, token) in tokens.iter().enumerate() {
        let word_start = cursor_ms.round() as u64;
        cursor_ms += effective_ms as f64 * (weights[i] / total_weight.max(0.001));
        let word_end = if i + 1 == tokens.len() {
            line_end_ms
        } else {
            word_start.saturating_add(40).max(cursor_ms.round() as u64)
        };
        result.push(LyricWord {
            start_time_ms: word_start,
            end_time_ms: word_end.max(word_start),
            text: (*token).to_string(),
        });
    }
    result
}

pub fn compute_word_progress(word: &LyricWord, position_ms: u64) -> f64 {
    if position_ms <= word.start_time_ms {
        return 0.0;
    }
    if position_ms >= word.end_time_ms {
        return 1.0;
    }
    let span = word.end_time_ms.saturating_sub(word.start_time_ms);
    if span == 0 {
        return 1.0;
    }
    ((position_ms - word.start_time_ms) as f64 / span as f64).clamp(0.0, 1.0)
}

/// Computes continuous line-level sweep progress `[0.0, 1.0]` from explicit `LyricWord[]`
/// timings weighted by character length so the clip edge tracks sung words precisely.
pub fn compute_words_line_progress(words: &[LyricWord], position_ms: u64) -> f32 {
    if words.is_empty() {
        return 0.0;
    }
    let mut total_chars = 0.0_f64;
    let mut done_chars = 0.0_f64;
    for w in words {
        let len = (w.text.chars().count().max(1)) as f64;
        total_chars += len;
        done_chars += len * compute_word_progress(w, position_ms);
    }
    if total_chars <= 0.0 {
        return 0.0;
    }
    (done_chars / total_chars).clamp(0.0, 1.0) as f32
}

pub fn estimate_syllable_count(text: &str) -> usize {
    if text.trim().is_empty() {
        return 0;
    }
    let mut total = 0usize;
    for token in split_word_tokens_with_trailing_ws(text) {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut syllables = 0usize;
        let mut in_vowel_cluster = false;
        for ch in trimmed.chars() {
            if is_cjk_or_syllabic_char(ch) {
                syllables += 1;
                in_vowel_cluster = false;
            } else if is_latin_vowel(ch) {
                if !in_vowel_cluster {
                    syllables += 1;
                    in_vowel_cluster = true;
                }
            } else {
                in_vowel_cluster = false;
            }
        }
        total += syllables.max(1);
    }
    total
}

fn is_latin_vowel(ch: char) -> bool {
    let lower = ch.to_lowercase().next().unwrap_or(ch);
    if matches!(lower, 'a' | 'e' | 'i' | 'o' | 'u' | 'y') {
        return true;
    }
    matches!(
        lower,
        '\u{00C0}'..='\u{00D6}'
            | '\u{00D8}'..='\u{00DE}'
            | '\u{00E0}'..='\u{00F6}'
            | '\u{00F8}'..='\u{00FF}'
            | '\u{0102}'..='\u{0103}'
            | '\u{0128}'..='\u{0129}'
            | '\u{0168}'..='\u{0169}'
            | '\u{01A0}'..='\u{01B0}'
            | '\u{1EA0}'..='\u{1EF9}'
    )
}

fn is_cjk_or_syllabic_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{3040}'..='\u{30FF}' | '\u{4E00}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7AF}'
    )
}

// =============================================================================
// Google Translate GTX Response Parsing & Normalization
// =============================================================================

pub fn parse_google_translate_text(json: &str) -> Option<String> {
    if json.trim().is_empty() {
        return None;
    }
    let root: serde_json::Value = serde_json::from_str(json).ok()?;

    // Modern `dj=1` object format: { "sentences": [ { "trans": "..." }, ... ] }
    if let Some(sentences) = root.get("sentences").and_then(|v| v.as_array()) {
        let mut sb = String::new();
        for s in sentences {
            if let Some(trans) = s.get("trans").and_then(|v| v.as_str()) {
                sb.push_str(trans);
            }
        }
        return if sb.is_empty() { None } else { Some(sb) };
    }

    // Legacy nested array format: [ [ ["trans", "orig", ...], ... ], ... ]
    if let Some(top) = root.as_array() {
        if let Some(segments) = top.first().and_then(|v| v.as_array()) {
            let mut sb = String::new();
            for seg in segments {
                if let Some(text) = seg
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|v| v.as_str())
                {
                    sb.push_str(text);
                }
            }
            return if sb.is_empty() { None } else { Some(sb) };
        }
    }

    None
}

pub fn parse_google_translate_response(json: &str, expected_lines: usize) -> Option<Vec<String>> {
    let raw = parse_google_translate_text(json)?;
    if raw.trim().is_empty() {
        return None;
    }
    if expected_lines <= 1 {
        return Some(vec![raw.trim().to_string()]);
    }
    let normalized = raw.replace("\r\n", "\n");
    let lines: Vec<String> = normalized.split('\n').map(|s| s.to_string()).collect();
    if lines.len() == expected_lines {
        Some(lines)
    } else {
        None
    }
}

pub fn normalize_translation(original: &str, translated: Option<&str>) -> Option<String> {
    let clean_trans = translated?.trim();
    if clean_trans.is_empty() {
        return None;
    }
    if original.trim().to_lowercase() == clean_trans.to_lowercase() {
        return None;
    }
    Some(clean_trans.to_string())
}

// =============================================================================
// Scrollable Lyric Viewport Layout Helper (SPOTIISLAND v2.0.0 metrics)
// =============================================================================

#[derive(Clone, Debug, PartialEq)]
pub struct LyricRowLayout {
    pub index: usize,
    pub y: f32,
    pub height: f32,
    pub main_height: f32,
    pub trans_height: f32,
    pub main_lines: usize,
    pub trans_lines: usize,
}

#[derive(Clone, Debug, Default)]
pub struct LyricsScrollLayout {
    pub rows: Vec<LyricRowLayout>,
    pub content_height: f32,
    pub max_scroll: f32,
    pub active_target_scroll_y: f32,
}

fn estimate_wrapped_lines(text: &str, avail_w_dip: f32, approx_char_dip: f32) -> usize {
    let len = text.trim().chars().count();
    if len == 0 {
        return 1;
    }
    let chars_per_line = (avail_w_dip / approx_char_dip.max(3.5)).floor().max(8.0) as usize;
    ((len + chars_per_line - 1) / chars_per_line).clamp(1, 3)
}

pub fn compute_lyric_rows(
    lines: &[LyricLine],
    active_idx: Option<usize>,
    viewport_w: f32,
    viewport_h: f32,
    translate_enabled: bool,
    dpi: f32,
) -> LyricsScrollLayout {
    if lines.is_empty() || viewport_h <= 1.0 {
        return LyricsScrollLayout::default();
    }
    let d = dpi.max(0.5);
    let top_pad = if translate_enabled { 58.0 } else { 44.0 } * d;
    let bot_pad = top_pad;
    let inner_text_w_dip = ((viewport_w / d) - 36.0).max(80.0);
    let gap = 3.0 * d;

    let mut rows = Vec::with_capacity(lines.len());
    let mut y = top_pad;

    for (idx, line) in lines.iter().enumerate() {
        let is_active = active_idx == Some(idx);
        let main_lines = estimate_wrapped_lines(
            &line.text,
            inner_text_w_dip,
            if is_active { 7.8 } else { 7.0 },
        );
        let main_line_h = if is_active { 20.0 } else { 18.0 } * d;
        let main_height = main_lines as f32 * main_line_h;

        let (trans_lines, trans_height) = if translate_enabled {
            if let Some(ref tr) = line.translated_text {
                if !tr.trim().is_empty() {
                    let tl = estimate_wrapped_lines(tr, inner_text_w_dip, 6.5);
                    let th = tl as f32 * (if is_active { 16.5 } else { 15.0 } * d);
                    (tl, th + 2.5 * d)
                } else {
                    (0, 0.0)
                }
            } else {
                (0, 0.0)
            }
        } else {
            (0, 0.0)
        };

        let height = 10.0 * d + main_height + trans_height;
        rows.push(LyricRowLayout {
            index: idx,
            y,
            height,
            main_height,
            trans_height,
            main_lines,
            trans_lines,
        });
        y += height + gap;
    }

    let content_height = (y - gap) + bot_pad;
    let max_scroll = (content_height - viewport_h).max(0.0);
    let active_target_scroll_y = active_idx
        .and_then(|idx| rows.get(idx))
        .map(|row| ((row.y + row.height * 0.5) - viewport_h * 0.5).clamp(0.0, max_scroll))
        .unwrap_or(0.0);

    LyricsScrollLayout {
        rows,
        content_height,
        max_scroll,
        active_target_scroll_y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::premul_bgra;

    #[test]
    fn rfc6455_websocket_accept_vector() {
        // RFC 6455 Section 1.3 canonical test vector
        let key = "dGhlIHNhbXBsZSBub25jZQ==258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
        let digest = sha1_digest(key.as_bytes());
        let accept = base64_encode(&digest);
        assert_eq!(accept, "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    }

    #[test]
    fn config_defaults_and_clamping() {
        let mut cfg = MediaIslandConfig::default();
        assert!(cfg.enabled);
        assert_eq!(cfg.placement, MediaIslandPlacement::DockAdjacent);
        assert_eq!(cfg.dock_side, MediaIslandSide::Right);
        assert_eq!(cfg.spicetify_port, 29741);
        assert!(!cfg.translate_lyrics);
        assert_eq!(cfg.translation_language, "vi");
        assert!(!cfg.auto_show_with_spotify);

        cfg.top_margin = 999.0;
        cfg.spicetify_port = 0;
        cfg.translation_language = "   ".to_string();
        cfg.clamp_values();
        assert_eq!(cfg.top_margin, 64.0);
        assert_eq!(cfg.spicetify_port, 29741);
        assert_eq!(cfg.translation_language, "vi");

        cfg.top_margin = f32::NAN;
        cfg.clamp_values();
        assert_eq!(cfg.top_margin, 10.0);

        // Ensure legacy JSON without v2.0.0 fields still deserializes cleanly.
        let legacy = r#"{"enabled":true,"placement":"top_center","dock_side":"left","top_margin":12.0,"show_lyrics":true,"hide_when_spotify_visible":false,"hide_in_fullscreen":true,"spicetify_port":29741}"#;
        let parsed: MediaIslandConfig = serde_json::from_str(legacy).expect("legacy config");
        assert!(!parsed.translate_lyrics);
        assert_eq!(parsed.translation_language, "vi");
        assert!(!parsed.auto_show_with_spotify);
    }

    #[test]
    fn lrc_parser_handles_inline_word_tags_and_active_sync() {
        let lrc = "\
[ar:Artist]
[00:05.00]First <00:05.50>line <00:06.10>here
[00:10.50][00:20.00]Chorus line
[00:14.00]
";
        let state = LyricsState::parse_lrc(lrc, "id:abc".to_string(), "LRCLIB".to_string());
        assert_eq!(state.lines.len(), 3);
        assert_eq!(state.sync_type, "WORD_SYNCED");
        assert!(state.is_synced());
        assert_eq!(state.lines[0].start_time_ms, 5000);
        assert_eq!(state.lines[0].end_time_ms, 10500);
        assert_eq!(state.lines[0].text, "First line here");
        assert_eq!(state.lines[0].words.len(), 3);
        assert_eq!(state.lines[0].words[0].text, "First ");
        assert_eq!(state.lines[0].words[0].start_time_ms, 5000);
        assert_eq!(state.lines[0].words[0].end_time_ms, 5500);
        assert_eq!(state.lines[0].words[1].text, "line ");
        assert_eq!(state.lines[0].words[1].start_time_ms, 5500);
        assert_eq!(state.lines[0].words[1].end_time_ms, 6100);
        assert_eq!(state.lines[0].words[2].text, "here");
        assert_eq!(state.lines[0].words[2].start_time_ms, 6100);
        assert_eq!(state.lines[0].words[2].end_time_ms, 8600); // clamped +2500ms

        // Multi-timestamp line must NOT duplicate inline words.
        assert_eq!(state.lines[1].start_time_ms, 10500);
        assert_eq!(state.lines[1].end_time_ms, 14000);
        assert!(state.lines[1].words.is_empty());
        assert_eq!(state.lines[2].start_time_ms, 20000);

        assert_eq!(state.active_index(1000), None);
        assert_eq!(state.active_index(4950), Some(0)); // 60ms lead
        assert_eq!(state.active_index(12000), Some(1));
        let prog = state.active_line_progress(1, 12250);
        assert!(prog > 0.45 && prog < 0.55);
    }

    #[test]
    fn spicetify_state_and_lyrics_json_parsing_with_flexible_words() {
        let prev = MediaSnapshot::default();
        let state_json = r#"{
            "type": "state",
            "trackId": "4cOdK2wGLETKBW3PvgPWqT",
            "title": "Never Gonna Give You Up",
            "artist": "Rick Astley",
            "album": "Whenever You Need Somebody",
            "artUrl": "spotify:image:ab67616d0000b2735755e164993798e0c9ef7d7a",
            "isPlaying": true,
            "positionMs": 42000,
            "durationMs": 213000,
            "volume": 0.72,
            "isMuted": false,
            "isLiked": true,
            "isShuffle": true,
            "repeatMode": 2
        }"#;

        let parsed = parse_spicetify_state_json(state_json, &prev).expect("valid state");
        assert!(parsed.connected);
        assert!(parsed.is_playing());
        assert_eq!(parsed.sync_source_label, "Spicetify");
        assert_eq!(parsed.title, "Never Gonna Give You Up");
        assert_eq!(
            parsed.art_url,
            "https://i.scdn.co/image/ab67616d0000b2735755e164993798e0c9ef7d7a"
        );
        assert!(parsed.is_liked);
        assert!(parsed.is_shuffle);
        assert_eq!(parsed.repeat_mode, RepeatMode::Track);

        let lyrics_json = r##"{
            "type": "lyrics",
            "trackId": "4cOdK2wGLETKBW3PvgPWqT",
            "syncType": "SYLLABLE_SYNCED",
            "provider": "Spotify",
            "accentHex": "#204080",
            "lines": [
                {
                    "startTimeMs": 18000,
                    "text": "We're no strangers",
                    "words": [
                        {"startTimeMs": 18000, "endTimeMs": 18500, "text": "We're "},
                        {"startTimeMs": 18500, "text": "no "},
                        {"startTimeMs": 18900, "text": "strangers"}
                    ]
                },
                {
                    "startTimeMs": 22000,
                    "text": "You know the rules",
                    "words": "raw string should be ignored safely"
                }
            ]
        }"##;
        let (tid, accent, lyrics) =
            parse_spicetify_lyrics_json(lyrics_json).expect("valid lyrics");
        assert_eq!(tid, "4cOdK2wGLETKBW3PvgPWqT");
        assert!(accent.is_some());
        assert_eq!(lyrics.sync_type, "SYLLABLE_SYNCED");
        assert_eq!(lyrics.lines.len(), 2);
        assert_eq!(lyrics.lines[0].end_time_ms, 22000);
        assert_eq!(lyrics.lines[0].words.len(), 3);
        assert_eq!(lyrics.lines[0].words[1].end_time_ms, 18900);
        assert_eq!(lyrics.lines[0].words[2].end_time_ms, 21400); // clamped +2500ms
        assert!(lyrics.lines[1].words.is_empty());

        let wp = compute_words_line_progress(&lyrics.lines[0].words, 18500);
        assert!(wp > 0.25 && wp < 0.50);
    }

    #[test]
    fn vocal_activity_detector_tracks_center_formants_and_decays_silence() {
        let mut vad = VocalActivityDetector::new(48_000);
        let mut mid = vec![0.0_f32; 4096];
        let mut side = vec![0.0_f32; 4096];
        for i in 0..mid.len() {
            let t = i as f32 / 48_000.0;
            // Strong center-panned vocal formant (1200 Hz)
            mid[i] = 0.35 * (2.0 * PI * 1200.0 * t).sin();
            side[i] = 0.0;
        }
        vad.feed_stereo_samples(&mid, &side, 48_000);
        let active = vad.metrics(true);
        assert!(active.vocal_activity > 0.3, "expected vocal activity > 0.3, got {}", active.vocal_activity);
        assert!(active.vocal_ratio > 0.7, "expected vocal ratio > 0.7, got {}", active.vocal_ratio);

        // Wide stereo accompaniment in formant band should be heavily suppressed by side subtraction.
        let mut vad_side = VocalActivityDetector::new(48_000);
        for i in 0..mid.len() {
            let t = i as f32 / 48_000.0;
            let wave = 0.35 * (2.0 * PI * 1200.0 * t).sin();
            mid[i] = wave;
            side[i] = wave;
        }
        vad_side.feed_stereo_samples(&mid, &side, 48_000);
        let side_metrics = vad_side.metrics(true);
        assert!(side_metrics.vocal_ratio < 0.4, "side-heavy audio should suppress ratio, got {}", side_metrics.vocal_ratio);

        vad.decay_toward_silence(0.5);
        let decayed = vad.metrics(false);
        assert!(decayed.vocal_activity < active.vocal_activity);
        vad.decay_toward_silence(0.0);
        assert_eq!(vad.metrics(false).vocal_activity, 0.0);
    }

    #[test]
    fn vocal_karaoke_tracker_holds_on_silence_advances_on_vocal_and_snaps_on_seek() {
        let mut tracker = VocalKaraokeTracker::new();
        tracker.reset(10_000, Some(14_000), 6, 8, 10_000);
        let silent = VocalFrameMetrics::new(0.0, 0.0, 0.0, true);
        let singing = VocalFrameMetrics::new(0.85, 0.65, 0.90, true);

        let mut p_silent = 0.0;
        for step in 1..=6 {
            p_silent = tracker.update(10_000 + step * 50, true, silent);
        }
        assert!(p_silent < 0.05, "should hold during silent lead-in, got {}", p_silent);

        let mut p_vocal = p_silent;
        for step in 7..=14 {
            p_vocal = tracker.update(10_000 + step * 50, true, singing);
        }
        assert!(p_vocal > p_silent + 0.10, "should advance rapidly on active vocal, got {} vs {}", p_vocal, p_silent);

        // Seek jump forward snaps cleanly
        let snapped = tracker.update(13_500, true, silent);
        assert!(snapped > 0.85);

        assert!(estimate_syllable_count("Anh yêu em nhiều lắm") >= 5);
        assert_eq!(estimate_syllable_count("君の名は"), 4);

        let line = LyricLine {
            start_time_ms: 1000,
            end_time_ms: 4000,
            text: "Hello world!".to_string(),
            words: Vec::new(),
            translated_text: None,
        };
        let built = build_word_timings(&line, 3200);
        assert_eq!(built.len(), 2);
        assert_eq!(built[0].start_time_ms, 1000);
        assert!(built[1].end_time_ms <= 4000);
    }

    #[test]
    fn google_translate_parser_supports_dj1_and_legacy() {
        let dj1 = r#"{"sentences":[{"trans":"Xin chào thế giới\n","orig":"Hello world\n"},{"trans":"Hôm nay trời đẹp","orig":"Nice day"}]}"#;
        let lines = parse_google_translate_response(dj1, 2).expect("dj1 parsed");
        assert_eq!(lines, vec!["Xin chào thế giới", "Hôm nay trời đẹp"]);
        assert!(parse_google_translate_response(dj1, 3).is_none());

        let legacy = r#"[[["Chào em\n","Hello\n",null,null,1],["Đêm nay","Tonight",null,null,1]]]"#;
        let legacy_lines = parse_google_translate_response(legacy, 2).expect("legacy parsed");
        assert_eq!(legacy_lines, vec!["Chào em", "Đêm nay"]);

        assert_eq!(normalize_translation("Hello", Some("Hello")), None);
        assert_eq!(normalize_translation("Hello", Some("  Xin chào  ")), Some("Xin chào".to_string()));
        assert_eq!(normalize_translation("Hello", Some("   ")), None);
    }

    #[test]
    fn compute_lyric_rows_expands_for_translations_and_bounds_scroll() {
        let lines = vec![
            LyricLine {
                start_time_ms: 0,
                end_time_ms: 3000,
                text: "First line of the song".to_string(),
                words: Vec::new(),
                translated_text: Some("Câu đầu tiên của bài hát".to_string()),
            },
            LyricLine {
                start_time_ms: 3000,
                end_time_ms: 6000,
                text: "Second line of the song".to_string(),
                words: Vec::new(),
                translated_text: Some("Câu thứ hai của bài hát".to_string()),
            },
            LyricLine {
                start_time_ms: 6000,
                end_time_ms: 9000,
                text: "Third line of the song".to_string(),
                words: Vec::new(),
                translated_text: Some("Câu thứ ba của bài hát".to_string()),
            },
        ];
        let plain = compute_lyric_rows(&lines, Some(1), 378.0, 120.0, false, 1.0);
        let trans = compute_lyric_rows(&lines, Some(1), 378.0, 190.0, true, 1.0);
        assert_eq!(plain.rows.len(), 3);
        assert!(trans.rows[1].height > plain.rows[1].height);
        assert!(trans.content_height > plain.content_height);
        assert!(plain.active_target_scroll_y >= 0.0 && plain.active_target_scroll_y <= plain.max_scroll);
    }

    #[test]
    fn spectrum_analyzer_produces_bounded_16_bands() {
        let mut analyzer = SpectrumAnalyzer::new(48_000);
        let mut samples = vec![0.0_f32; 2048];
        for (i, s) in samples.iter_mut().enumerate() {
            let t = i as f32 / 48_000.0;
            *s = 0.5 * (2.0 * PI * 440.0 * t).sin() + 0.3 * (2.0 * PI * 2000.0 * t).sin();
        }
        let bands = analyzer.push_mono_samples(&samples).expect("fft ran");
        for &b in &bands {
            assert!((0.0..=1.0).contains(&b), "band out of range: {}", b);
        }
        // 440Hz lands around band 5-6; should have noticeable energy.
        assert!(bands[5].max(bands[6]) > 0.25);

        let proc_playing = SpectrumAnalyzer::procedural_bands(1.2, true);
        let proc_paused = SpectrumAnalyzer::procedural_bands(1.2, false);
        assert!(proc_playing.iter().all(|&b| (0.0..=1.0).contains(&b)));
        assert!(proc_paused.iter().all(|&b| (0.0..=0.25).contains(&b)));
    }

    #[test]
    fn accent_extraction_and_mmss_formatting() {
        assert_eq!(format_mmss(0), "0:00");
        assert_eq!(format_mmss(65_400), "1:05");
        assert_eq!(parse_hex_rgb("#1DB954"), Some((29, 185, 84)));

        let px = premul_bgra(220, 60, 140, 255);
        let img = IconImage {
            width: 8,
            height: 8,
            bgra_premul: vec![px; 64],
        };
        let accent = extract_accent_rgb(&img);
        assert!(accent.0 > 180 && accent.2 > 100);
    }
}
