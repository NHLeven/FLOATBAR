use crate::model::{premul_bgra, IconImage};
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

/// Configuration for FloatDock's built-in `winclean-rs v1.1.0` RAM cleaner & blocker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RamCleanerConfig {
    pub show_button: bool,
    /// `0` = disabled; otherwise clamped to `60..=98` (presets: `0`, `80`, `85`, `90`).
    pub auto_trim_threshold_pct: u8,
    pub enforce_blocked_apps: bool,
}

impl Default for RamCleanerConfig {
    fn default() -> Self {
        Self {
            show_button: true,
            auto_trim_threshold_pct: 0,
            enforce_blocked_apps: true,
        }
    }
}

impl RamCleanerConfig {
    pub fn clamp_values(&mut self) {
        if self.auto_trim_threshold_pct != 0 {
            self.auto_trim_threshold_pct = self.auto_trim_threshold_pct.clamp(60, 98);
        }
    }
}

/// Verdict rank follows enum declaration order:
/// `RecommendedKill` < `BackgroundOptional` < `ActiveInUse` < `SystemProtected`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProcessVerdict {
    RecommendedKill,
    BackgroundOptional,
    ActiveInUse,
    SystemProtected,
}

/// Exact `winclean-rs v1.1.0` protected list plus FloatDock & SpotiIsland self-protection.
const PROTECTED_EXACT: &[&str] = &[
    "system",
    "system idle process",
    "idle",
    "registry",
    "memory compression",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "services.exe",
    "lsass.exe",
    "lsm.exe",
    "svchost.exe",
    "winlogon.exe",
    "explorer.exe",
    "dwm.exe",
    "fontdrvhost.exe",
    "sihost.exe",
    "taskhostw.exe",
    "ctfmon.exe",
    "conhost.exe",
    "dllhost.exe",
    "rundll32.exe",
    "spoolsv.exe",
    "audiodg.exe",
    "wlanext.exe",
    "dashost.exe",
    "wmiprvse.exe",
    "msmpeng.exe",
    "nissrv.exe",
    "securityhealthservice.exe",
    "securityhealthsystray.exe",
    "mpdefendercoreservice.exe",
    "smartscreen.exe",
    "searchindexer.exe",
    "runtimebroker.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "systemsettings.exe",
    "textinputhost.exe",
    "chsime.exe",
    "unsecapp.exe",
    "vmmem",
    "vmmemwsl",
    "wslservice.exe",
    // Vietnamese input methods (must stay running!)
    "unikeynt.exe",
    "unikey.exe",
    "evkey64.exe",
    "evkey32.exe",
    "gotiengviet.exe",
    // System tools, shells, IFEO stub, and self/companion protection
    "taskmgr.exe",
    "regedit.exe",
    "msiexec.exe",
    "systray.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "wincleanrs.exe",
    "floatdock.exe",
    "spotiisland.exe",
];

/// Exact 35-entry `winclean-rs v1.1.0` known bloat list (takes precedence over System32 guard).
const KNOWN_BLOAT: &[(&str, &str)] = &[
    ("widgets.exe", "Windows 11 Widgets chạy ngầm ngốn RAM"),
    ("widgetservice.exe", "Dịch vụ Windows Widgets chạy ngầm"),
    ("gamebar.exe", "Xbox Game Bar chạy ngầm"),
    ("gamebarftserver.exe", "Dịch vụ Xbox Game Bar chạy ngầm"),
    (
        "gamebarpresencewriter.exe",
        "Trình theo dõi Xbox Game Bar chạy ngầm",
    ),
    ("xboxpcappft.exe", "Dịch vụ nền Xbox App"),
    (
        "phoneexperiencehost.exe",
        "Phone Link chạy ngầm không cần thiết",
    ),
    ("yourphone.exe", "Ứng dụng Your Phone / Phone Link chạy ngầm"),
    (
        "crossdeviceservice.exe",
        "Dịch vụ đồng bộ thiết bị di động chạy ngầm",
    ),
    ("compattelrunner.exe", "Microsoft Telemetry quét dữ liệu nền"),
    ("cortana.exe", "Trợ lý Cortana chạy ngầm"),
    ("googleupdate.exe", "Trình cập nhật Google chạy ngầm"),
    ("googlecrashhandler.exe", "Trình báo lỗi Google chạy ngầm"),
    (
        "googlecrashhandler64.exe",
        "Trình báo lỗi Google 64-bit chạy ngầm",
    ),
    (
        "microsoftedgeupdate.exe",
        "Trình cập nhật Microsoft Edge chạy ngầm",
    ),
    ("coccocupdate.exe", "Trình cập nhật Cốc Cốc chạy ngầm"),
    ("coccoccrashhandler.exe", "Trình báo lỗi Cốc Cốc chạy ngầm"),
    (
        "coccoccrashhandler64.exe",
        "Trình báo lỗi Cốc Cốc 64-bit chạy ngầm",
    ),
    ("braveupdate.exe", "Trình cập nhật Brave chạy ngầm"),
    (
        "mozillamaintenanceservice.exe",
        "Dịch vụ bảo trì Firefox chạy ngầm",
    ),
    ("adobearm.exe", "Trình cập nhật Adobe chạy ngầm"),
    ("adobecollabsync.exe", "Dịch vụ đồng bộ Adobe chạy ngầm"),
    ("ccxprocess.exe", "Dịch vụ nền Adobe Creative Cloud tốn RAM"),
    (
        "cclibrary.exe",
        "Adobe Creative Cloud Library chạy ngầm",
    ),
    ("adobeipcbroker.exe", "Adobe IPC Broker chạy ngầm"),
    (
        "acrocef.exe",
        "Tiến trình trình duyệt phụ Adobe Acrobat ngốn RAM",
    ),
    ("agsservice.exe", "Dịch vụ bản quyền Adobe chạy ngầm"),
    (
        "creative cloud helper.exe",
        "Trình phụ trợ Creative Cloud chạy ngầm",
    ),
    ("ituneshelper.exe", "Trình phụ trợ iTunes chạy ngầm"),
    ("jusched.exe", "Trình cập nhật Java chạy ngầm"),
    (
        "onedrivestandaloneupdater.exe",
        "Trình cập nhật OneDrive chạy ngầm",
    ),
    ("skypeapp.exe", "Skype chạy ngầm không sử dụng"),
    ("overwolf.exe", "Overwolf overlay chạy ngầm tốn RAM"),
    ("overwolfhelper.exe", "Trình phụ trợ Overwolf chạy ngầm"),
    (
        "overwolfhelper64.exe",
        "Trình phụ trợ Overwolf 64-bit chạy ngầm",
    ),
];

const DAEMON_KEEP_PREFIXES: &[&str] = &[
    "docker",
    "postgres",
    "mysqld",
    "sqlservr",
    "cloudflared",
    "cloudflare-warp",
    "synaptics",
    "realtek",
];

const DAEMON_KEEP_EXACT: &[&str] = &[
    "node.exe",
    "python.exe",
    "pythonw.exe",
    "cargo.exe",
    "rust-analyzer.exe",
    "onedrive.exe",
    "zalo.exe",
    "telegram.exe",
    "wireguard.exe",
    "openvpn.exe",
    "nvcontainer.exe",
    "nvdisplay.container.exe",
    "audiodg.exe",
    "discord.exe",
    "code.exe",
    "steamwebhelper.exe",
    "epicwebhelper.exe",
];

pub fn normalize_exe_name(exe_name: &str) -> String {
    exe_name.trim().to_lowercase()
}

pub fn is_protected_process_name(exe_name: &str) -> bool {
    let normalized = normalize_exe_name(exe_name);
    PROTECTED_EXACT.contains(&normalized.as_str())
}

pub fn is_known_bloat(exe_name: &str) -> bool {
    let normalized = normalize_exe_name(exe_name);
    KNOWN_BLOAT.iter().any(|(exe, _)| *exe == normalized)
}

pub fn known_bloat_reason(exe_name: &str) -> Option<&'static str> {
    let normalized = normalize_exe_name(exe_name);
    KNOWN_BLOAT
        .iter()
        .find(|(exe, _)| *exe == normalized)
        .map(|(_, reason)| *reason)
}

fn is_daemon_keep(name_lower: &str) -> bool {
    if DAEMON_KEEP_EXACT.contains(&name_lower) {
        return true;
    }
    DAEMON_KEEP_PREFIXES
        .iter()
        .any(|prefix| name_lower.starts_with(prefix))
}

pub fn is_in_windows_system_dir(exe_path: Option<&str>) -> bool {
    let Some(path) = exe_path else {
        return false;
    };
    let lower = path.to_lowercase().replace('/', "\\");
    lower.contains(r"\windows\system32\") || lower.contains(r"\windows\syswow64\")
}

/// Pure `winclean-rs v1.1.0` process classification engine.
pub fn classify_process_group(
    exe_name: &str,
    exe_path: Option<&str>,
    ram_bytes: u64,
    cpu_pct: f32,
    has_visible_window: bool,
    parent_active: bool,
) -> ProcessVerdict {
    let normalized = normalize_exe_name(exe_name);

    if PROTECTED_EXACT.contains(&normalized.as_str()) {
        return ProcessVerdict::SystemProtected;
    }

    // Known bloat takes precedence over generic System32 / SysWOW64 path check.
    if KNOWN_BLOAT.iter().any(|(exe, _)| *exe == normalized) {
        return ProcessVerdict::RecommendedKill;
    }

    if (normalized == "steamwebhelper.exe" || normalized == "epicwebhelper.exe")
        && !parent_active
        && !has_visible_window
    {
        return ProcessVerdict::RecommendedKill;
    }

    if is_in_windows_system_dir(exe_path) {
        return ProcessVerdict::SystemProtected;
    }

    let ram_mb = ram_bytes / (1024 * 1024);

    if has_visible_window || cpu_pct >= 0.5 {
        return ProcessVerdict::ActiveInUse;
    }

    if ram_mb >= 100 && cpu_pct < 0.5 && !is_daemon_keep(&normalized) {
        return ProcessVerdict::RecommendedKill;
    }

    if ram_mb >= 25 {
        return ProcessVerdict::BackgroundOptional;
    }

    ProcessVerdict::ActiveInUse
}

/// Returns `true` if the executable name and optional path may be safely blocked.
pub fn can_block_exe(exe_name: &str, exe_path: Option<&str>) -> bool {
    let normalized = normalize_exe_name(exe_name);
    if normalized.is_empty()
        || !normalized.ends_with(".exe")
        || normalized.contains('/')
        || normalized.contains('\\')
        || normalized.contains('\0')
    {
        return false;
    }

    if PROTECTED_EXACT.contains(&normalized.as_str()) {
        return false;
    }

    if is_in_windows_system_dir(exe_path)
        && !KNOWN_BLOAT.iter().any(|(exe, _)| *exe == normalized)
    {
        return false;
    }

    true
}

/// Returns `true` if a running process group may be safely terminated and blocked.
pub fn can_block_group(group: &RamProcessGroup) -> bool {
    if group.verdict == ProcessVerdict::SystemProtected {
        return false;
    }
    if group.pids.iter().any(|&pid| pid <= 4) {
        return false;
    }
    if !can_block_exe(&group.exe_name_lower, group.exe_path.as_deref()) {
        return false;
    }
    let normalized = normalize_exe_name(&group.exe_name_lower);
    if group.verdict == ProcessVerdict::ActiveInUse
        && group.has_visible_window
        && !KNOWN_BLOAT.iter().any(|(exe, _)| *exe == normalized)
    {
        return false;
    }
    true
}

/// Layer-2 `StartupApproved\Run` rollback record.
/// Uses `alias` to read `winclean-rs`'s `scope`/`value_name` JSON keys directly.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StartupApprovalRecord {
    #[serde(alias = "scope")]
    pub hive: String,
    #[serde(alias = "value_name")]
    pub name: String,
    pub had_prior_approved_bytes: Option<Vec<u8>>,
}

/// Serde-compatible `WinCleanRS` blocklist entry (`%LOCALAPPDATA%\WinCleanRS\blocked_apps.json`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BlockedAppEntry {
    pub exe_name_lower: String,
    pub display_name: String,
    pub reason: String,
    pub blocked_at_unix: u64,
    pub ifeo_active: bool,
    pub startup_records: Vec<StartupApprovalRecord>,
    pub auto_terminated_count: u64,
}

#[derive(Clone, Debug)]
pub struct RamProcessGroup {
    pub exe_name_lower: String,
    pub display_name: String,
    pub exe_path: Option<String>,
    pub pids: Vec<u32>,
    pub ram_bytes: u64,
    pub has_visible_window: bool,
    pub verdict: ProcessVerdict,
    pub is_blocked: bool,
}

#[derive(Clone, Debug, Default)]
pub struct RamOptimizeReport {
    pub trimmed_processes: u32,
    pub skipped_processes: u32,
    pub killed_processes: u32,
    pub before_used_bytes: u64,
    pub after_used_bytes: u64,
    pub freed_bytes: u64,
    pub before_pct: u8,
    pub after_pct: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RamCleanerPhase {
    Idle,
    Scanning,
    Optimizing,
    ShowingResult,
}

#[derive(Clone, Debug)]
pub struct RamCleanerSnapshot {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub usage_pct: u8,
    pub phase: RamCleanerPhase,
    pub groups: Vec<RamProcessGroup>,
    pub last_report: Option<RamOptimizeReport>,
    pub result_until_ms: u64,
    pub blocked_apps_count: usize,
    pub last_error: Option<String>,
}

impl Default for RamCleanerSnapshot {
    fn default() -> Self {
        Self {
            total_bytes: 0,
            used_bytes: 0,
            available_bytes: 0,
            usage_pct: 0,
            phase: RamCleanerPhase::Idle,
            groups: Vec::new(),
            last_report: None,
            result_until_ms: 0,
            blocked_apps_count: 0,
            last_error: None,
        }
    }
}

fn format_bytes_short(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * MB;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else {
        format!("{} MB", (b / MB).round() as u64)
    }
}

impl RamCleanerSnapshot {
    /// Short badge label overlaid in the lower region of the dock RAM tile.
    pub fn short_label(&self, now_ms: u64) -> String {
        match self.phase {
            RamCleanerPhase::Scanning | RamCleanerPhase::Optimizing => "QUÉT".to_string(),
            RamCleanerPhase::ShowingResult if now_ms < self.result_until_ms => {
                let freed_bytes = self
                    .last_report
                    .as_ref()
                    .map(|r| r.freed_bytes)
                    .unwrap_or(0);
                let freed_mb = freed_bytes as f64 / (1024.0 * 1024.0);
                if freed_mb >= 1024.0 {
                    format!("-{:.1}G", freed_mb / 1024.0)
                } else if freed_mb >= 1.0 {
                    format!("-{}M", freed_mb.round() as u64)
                } else {
                    "OK".to_string()
                }
            }
            _ => format!("{}%", self.usage_pct.min(100)),
        }
    }

    /// Vietnamese tooltip summary for the dock tile.
    pub fn tooltip_text(&self) -> String {
        const GB: f64 = 1024.0 * 1024.0 * 1024.0;
        let mut lines = Vec::with_capacity(4);

        if self.total_bytes > 0 {
            let used_gb = self.used_bytes as f64 / GB;
            let total_gb = self.total_bytes as f64 / GB;
            lines.push(format!(
                "RAM {}% ({used_gb:.1}/{total_gb:.1} GB)",
                self.usage_pct.min(100)
            ));
        } else {
            lines.push(format!("RAM {}%", self.usage_pct.min(100)));
        }

        if let Some(report) = &self.last_report {
            let freed_str = format_bytes_short(report.freed_bytes);
            if report.killed_processes > 0 {
                lines.push(format!(
                    "Vừa giải phóng {freed_str} ({} trim, {} tắt)",
                    report.trimmed_processes, report.killed_processes
                ));
            } else {
                lines.push(format!(
                    "Vừa tối ưu {freed_str} ({} tiến trình)",
                    report.trimmed_processes
                ));
            }
        } else {
            let rec_groups: Vec<&RamProcessGroup> = self
                .groups
                .iter()
                .filter(|g| g.verdict == ProcessVerdict::RecommendedKill)
                .collect();
            if !rec_groups.is_empty() {
                let reclaimable_bytes: u64 = rec_groups.iter().map(|g| g.ram_bytes).sum();
                let reclaimable_mb = reclaimable_bytes / (1024 * 1024);
                lines.push(format!(
                    "Có thể dọn ~{reclaimable_mb} MB ({} nhóm app ngầm)",
                    rec_groups.len()
                ));
            } else {
                lines.push("Nhấn để tối ưu RAM".to_string());
            }
        }

        if self.blocked_apps_count > 0 {
            lines.push(format!("Đang chặn {} app ngầm", self.blocked_apps_count));
        }

        if let Some(err) = &self.last_error {
            lines.push(format!("Lỗi: {err}"));
        }

        lines.join("\n")
    }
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
fn smooth_cov(sdf: f32) -> f32 {
    (0.5 - sdf).clamp(0.0, 1.0)
}

#[inline]
fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    a + (b - a) * t
}

/// Shortest signed distance from `(fx, fy)` to a circular arc centered at `(cx, cy)`
/// of radius `r`, spanning from `a0` clockwise to `a0 + sweep` (radians, +y down).
fn sd_arc_px(fx: f32, fy: f32, cx: f32, cy: f32, r: f32, a0: f32, sweep: f32) -> f32 {
    let dx = fx - cx;
    let dy = fy - cy;
    let dist = dx.hypot(dy);
    let sweep = sweep.clamp(0.0, 2.0 * PI);
    if sweep <= 1e-4 {
        let ex = cx + a0.cos() * r;
        let ey = cy + a0.sin() * r;
        return (fx - ex).hypot(fy - ey);
    }

    let mut rel = dy.atan2(dx) - a0;
    rel = rel.rem_euclid(2.0 * PI);
    if rel <= sweep {
        (dist - r).abs()
    } else {
        let start_x = cx + a0.cos() * r;
        let start_y = cy + a0.sin() * r;
        let end_a = a0 + sweep;
        let end_x = cx + end_a.cos() * r;
        let end_y = cy + end_a.sin() * r;
        let d_start = (fx - start_x).hypot(fy - start_y);
        let d_end = (fx - end_x).hypot(fy - end_y);
        d_start.min(d_end)
    }
}

/// Pure-black obsidian squircle (`#050508` -> `#0F1218`) with Sky-300 rim (`#7DD3FC`)
/// and radial RAM speedometer gauge in the top half, leaving the lower 38% dark & clean
/// for the dynamic text label (`45%`, `QUÉT`, `-1.2G`).
pub fn ram_cleaner_tile_icon(size: u32, usage_pct: u8, phase: RamCleanerPhase) -> IconImage {
    let size = size.max(16);
    let mut pixels = vec![0u32; (size * size) as usize];
    let s = size as f32;
    let cx = s * 0.5;
    let cy = s * 0.5;
    let half = s * 0.44;
    let radius = s * 0.21;

    let pct_norm = (usage_pct.min(100) as f32) / 100.0;

    // Accent palette matching `winclean-rs` theme.rs thresholds.
    let accent: (f32, f32, f32) = match phase {
        RamCleanerPhase::ShowingResult => (110.0, 231.0, 183.0), // #6EE7B7 Mint
        RamCleanerPhase::Scanning | RamCleanerPhase::Optimizing => (186.0, 230.0, 253.0), // #BAE6FD Ice Blue
        RamCleanerPhase::Idle => {
            if usage_pct >= 85 {
                (251.0, 113.0, 133.0) // #FB7185 Rose
            } else if usage_pct >= 68 {
                (252.0, 211.0, 77.0) // #FCD34D Amber
            } else {
                (125.0, 211.0, 252.0) // #7DD3FC Sky-300
            }
        }
    };

    let rim_rgb: (f32, f32, f32) = match phase {
        RamCleanerPhase::ShowingResult => (110.0, 231.0, 183.0), // mint confirmation rim
        RamCleanerPhase::Scanning | RamCleanerPhase::Optimizing => (186.0, 230.0, 253.0), // ice-blue sweep rim
        RamCleanerPhase::Idle => (125.0, 211.0, 252.0), // Sky-300 cyan rim
    };

    // Gauge geometry placed in upper ~60% so bottom 38% stays dark & uncluttered for text.
    let g_cx = cx;
    let g_cy = s * 0.405;
    let g_r = s * 0.235;
    let arc_half_w = (s * 0.036).max(0.9);
    // 220° arc: 160° (left-lower) clockwise through 270° (top) to 380° (right-lower).
    let start_angle = 160.0_f32.to_radians();
    let total_sweep = 220.0_f32.to_radians();
    let active_sweep = match phase {
        RamCleanerPhase::Scanning | RamCleanerPhase::Optimizing => total_sweep * 0.82,
        RamCleanerPhase::ShowingResult => total_sweep * pct_norm.max(0.18),
        RamCleanerPhase::Idle => total_sweep * pct_norm.max(0.04),
    };
    let needle_angle = start_angle + active_sweep;
    let needle_len = g_r * 0.78;
    let needle_x = g_cx + needle_angle.cos() * needle_len;
    let needle_y = g_cy + needle_angle.sin() * needle_len;
    let needle_half_w = (s * 0.017).max(0.55);

    // Lower text-safe band starts at 62% of tile height.
    let label_zone_y = s * 0.62;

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

            // Pure-black obsidian squircle base (#050508 -> #0F1218).
            let mut r = lerp_f32(15.0, 5.0, ty * 0.85 + tx * 0.15);
            let mut g = lerp_f32(18.0, 5.0, ty * 0.85 + tx * 0.15);
            let mut b = lerp_f32(24.0, 8.0, ty * 0.85 + tx * 0.15);

            // Very subtle ambient radial glow behind the gauge in the upper half.
            let g_dist = (fx - g_cx).hypot(fy - g_cy);
            let glow_radius = s * 0.36;
            if g_dist < glow_radius && fy < label_zone_y + s * 0.04 {
                let norm = 1.0 - (g_dist / glow_radius);
                let strength = match phase {
                    RamCleanerPhase::ShowingResult => 0.18,
                    RamCleanerPhase::Scanning | RamCleanerPhase::Optimizing => 0.16,
                    RamCleanerPhase::Idle => 0.10,
                };
                let glow = norm * norm * strength;
                r += (accent.0 - r) * glow;
                g += (accent.1 - g) * glow;
                b += (accent.2 - b) * glow;
            }

            // Crisp cyan/state rim stroke around the squircle edge.
            let rim_width = (s * 0.028).max(1.0);
            if sdf > -rim_width && sdf <= 0.0 {
                let rim_alpha = match phase {
                    RamCleanerPhase::Scanning | RamCleanerPhase::Optimizing => 0.72,
                    RamCleanerPhase::ShowingResult => 0.68,
                    RamCleanerPhase::Idle => 0.48,
                } * (1.0 - ty * 0.42);
                r = r * (1.0 - rim_alpha) + rim_rgb.0 * rim_alpha;
                g = g * (1.0 - rim_alpha) + rim_rgb.1 * rim_alpha;
                b = b * (1.0 - rim_alpha) + rim_rgb.2 * rim_alpha;
            }

            // Keep lower 38% deeply dark & clean for dynamic text legibility.
            if fy < label_zone_y {
                // Background gauge track arc.
                let d_track = sd_arc_px(fx, fy, g_cx, g_cy, g_r, start_angle, total_sweep)
                    - arc_half_w;
                let tcov = smooth_cov(d_track);
                if tcov > 0.0 {
                    let ta = tcov * 0.90;
                    r = r * (1.0 - ta) + 32.0 * ta;
                    g = g * (1.0 - ta) + 44.0 * ta;
                    b = b * (1.0 - ta) + 60.0 * ta;
                }

                // Active gauge arc + soft outer halo.
                let d_active_raw = sd_arc_px(fx, fy, g_cx, g_cy, g_r, start_angle, active_sweep);
                let d_active = d_active_raw - arc_half_w;
                if d_active > 0.0 && d_active < s * 0.075 {
                    let hg = (1.0 - d_active / (s * 0.075)).powi(2) * 0.30;
                    r += (accent.0 - r) * hg;
                    g += (accent.1 - g) * hg;
                    b += (accent.2 - b) * hg;
                }
                let acov = smooth_cov(d_active);
                if acov > 0.0 {
                    r = r * (1.0 - acov) + accent.0 * acov;
                    g = g * (1.0 - acov) + accent.1 * acov;
                    b = b * (1.0 - acov) + accent.2 * acov;
                }

                // Subtle outer tick dots (0%, 50%, 68%, 85%, 100%).
                let tick_r = g_r + arc_half_w + (s * 0.045).max(1.2);
                let tick_dot_r = (s * 0.012).max(0.45);
                for frac in [0.0_f32, 0.5, 0.68, 0.85, 1.0] {
                    let ta = start_angle + total_sweep * frac;
                    let tx_p = g_cx + ta.cos() * tick_r;
                    let ty_p = g_cy + ta.sin() * tick_r;
                    let d_tick = sd_circle_px(fx, fy, tx_p, ty_p, tick_dot_r);
                    let dc = smooth_cov(d_tick);
                    if dc > 0.0 {
                        let (tr, tg, tb) = if frac >= 0.85 {
                            (251.0, 113.0, 133.0)
                        } else if frac >= 0.68 {
                            (252.0, 211.0, 77.0)
                        } else {
                            (138.0, 155.0, 180.0)
                        };
                        let da = dc * 0.72;
                        r = r * (1.0 - da) + tr * da;
                        g = g * (1.0 - da) + tg * da;
                        b = b * (1.0 - da) + tb * da;
                    }
                }

                // Speedometer needle + pivot hub.
                let d_needle =
                    sd_segment_px(fx, fy, g_cx, g_cy, needle_x, needle_y) - needle_half_w;
                let ncov = smooth_cov(d_needle);
                if ncov > 0.0 {
                    r = r * (1.0 - ncov) + 248.0 * ncov;
                    g = g * (1.0 - ncov) + 250.0 * ncov;
                    b = b * (1.0 - ncov) + 252.0 * ncov;
                }

                // Tiny spark glint at needle tip when showing result or scanning.
                if phase != RamCleanerPhase::Idle {
                    let d_tip = sd_circle_px(fx, fy, needle_x, needle_y, (s * 0.032).max(1.0));
                    let pc = smooth_cov(d_tip);
                    if pc > 0.0 {
                        r = r * (1.0 - pc) + 255.0 * pc;
                        g = g * (1.0 - pc) + 255.0 * pc;
                        b = b * (1.0 - pc) + 255.0 * pc;
                    }
                }

                let d_hub = sd_circle_px(fx, fy, g_cx, g_cy, (s * 0.038).max(1.2));
                let hcov = smooth_cov(d_hub);
                if hcov > 0.0 {
                    r = r * (1.0 - hcov) + accent.0 * hcov;
                    g = g * (1.0 - hcov) + accent.1 * hcov;
                    b = b * (1.0 - hcov) + accent.2 * hcov;
                }
                let d_hub_core = sd_circle_px(fx, fy, g_cx, g_cy, (s * 0.018).max(0.6));
                let hccov = smooth_cov(d_hub_core);
                if hccov > 0.0 {
                    r = r * (1.0 - hccov) + 248.0 * hccov;
                    g = g * (1.0 - hccov) + 250.0 * hccov;
                    b = b * (1.0 - hccov) + 252.0 * hccov;
                }
            } else {
                // Darken lower 38% band slightly so overlaid badge text pops clearly.
                let shade = ((fy - label_zone_y) / (s * 0.14)).clamp(0.0, 1.0) * 0.35;
                r *= 1.0 - shade;
                g *= 1.0 - shade;
                b *= 1.0 - shade;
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

    IconImage {
        width: size,
        height: size,
        bgra_premul: pixels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::unpack_bgra;

    #[test]
    fn protects_windows_core_ime_and_self_processes() {
        for exe in [
            "system",
            "system idle process",
            "idle",
            "registry",
            "memory compression",
            "lsass.exe",
            "LSASS.EXE",
            "svchost.exe",
            "explorer.exe",
            "dwm.exe",
            "msmpeng.exe",
            "unikeynt.exe",
            "unikey.exe",
            "evkey64.exe",
            "evkey32.exe",
            "gotiengviet.exe",
            "systray.exe",
            "wincleanrs.exe",
            "floatdock.exe",
            "FloatDock.exe",
            "spotiisland.exe",
            "SpotiIsland.exe",
        ] {
            assert!(is_protected_process_name(exe), "{exe} must be protected");
            assert_eq!(
                classify_process_group(exe, None, 500 * 1024 * 1024, 0.0, false, false),
                ProcessVerdict::SystemProtected,
                "{exe} must classify as SystemProtected"
            );
            assert!(!can_block_exe(exe, None), "{exe} must not be blockable");
        }
    }

    #[test]
    fn known_bloat_overrides_system32_guard() {
        assert_eq!(KNOWN_BLOAT.len(), 35);
        for exe in [
            "widgets.exe",
            "googleupdate.exe",
            "compattelrunner.exe",
            "ccxprocess.exe",
            "overwolfhelper64.exe",
            "creative cloud helper.exe",
        ] {
            assert!(is_known_bloat(exe), "{exe} must be known bloat");
            assert_eq!(
                classify_process_group(
                    exe,
                    Some(r"C:\Windows\System32\compat.exe"),
                    20 * 1024 * 1024,
                    0.0,
                    false,
                    false
                ),
                ProcessVerdict::RecommendedKill
            );
            assert!(can_block_exe(exe, Some(r"C:\Windows\System32\compat.exe")));
        }

        // Unknown exe in System32 / SysWOW64 must be protected and unblockable.
        assert_eq!(
            classify_process_group(
                "mystery.exe",
                Some(r"C:\Windows\System32\mystery.exe"),
                250 * 1024 * 1024,
                0.0,
                false,
                false
            ),
            ProcessVerdict::SystemProtected
        );
        assert!(!can_block_exe(
            "mystery.exe",
            Some(r"C:/Windows/SysWOW64/mystery.exe")
        ));
    }

    #[test]
    fn conditional_steam_and_epic_webhelpers() {
        assert_eq!(
            classify_process_group("steamwebhelper.exe", None, 200 * 1024 * 1024, 0.0, false, false),
            ProcessVerdict::RecommendedKill
        );
        assert_eq!(
            classify_process_group("steamwebhelper.exe", None, 200 * 1024 * 1024, 0.0, false, true),
            ProcessVerdict::BackgroundOptional
        );
        assert_eq!(
            classify_process_group("epicwebhelper.exe", None, 150 * 1024 * 1024, 0.0, false, false),
            ProcessVerdict::RecommendedKill
        );
        assert_eq!(
            classify_process_group("epicwebhelper.exe", None, 150 * 1024 * 1024, 0.0, false, true),
            ProcessVerdict::BackgroundOptional
        );
    }

    #[test]
    fn heuristic_and_daemon_keep_rules() {
        assert_eq!(
            classify_process_group(
                "someunusedhelper.exe",
                Some(r"C:\Program Files\Random\someunusedhelper.exe"),
                180 * 1024 * 1024,
                0.1,
                false,
                false
            ),
            ProcessVerdict::RecommendedKill
        );
        assert_eq!(
            classify_process_group("node.exe", None, 250 * 1024 * 1024, 0.1, false, false),
            ProcessVerdict::BackgroundOptional
        );
        assert_eq!(
            classify_process_group("dockerd.exe", None, 300 * 1024 * 1024, 0.0, false, false),
            ProcessVerdict::BackgroundOptional
        );
        assert_eq!(
            classify_process_group("smallhelper.exe", None, 10 * 1024 * 1024, 0.0, false, false),
            ProcessVerdict::ActiveInUse
        );
        assert_eq!(
            classify_process_group("chrome.exe", None, 500 * 1024 * 1024, 0.0, true, false),
            ProcessVerdict::ActiveInUse
        );
    }

    #[test]
    fn can_block_group_rejects_foreground_non_bloat_and_invalid_names() {
        let fg = RamProcessGroup {
            exe_name_lower: "chrome.exe".to_string(),
            display_name: "chrome.exe".to_string(),
            exe_path: Some(r"C:\Program Files\Google\Chrome\chrome.exe".to_string()),
            pids: vec![2000],
            ram_bytes: 500 * 1024 * 1024,
            has_visible_window: true,
            verdict: ProcessVerdict::ActiveInUse,
            is_blocked: false,
        };
        assert!(!can_block_group(&fg));

        let bloat_fg = RamProcessGroup {
            exe_name_lower: "widgets.exe".to_string(),
            display_name: "Widgets.exe".to_string(),
            exe_path: None,
            pids: vec![2001],
            ram_bytes: 80 * 1024 * 1024,
            has_visible_window: true,
            verdict: ProcessVerdict::RecommendedKill,
            is_blocked: false,
        };
        assert!(can_block_group(&bloat_fg));

        assert!(!can_block_exe("notepad", None));
        assert!(!can_block_exe(r"sub\app.exe", None));
        assert!(!can_block_exe("sub/app.exe", None));
    }

    #[test]
    fn config_clamp_values_preserves_zero_and_clamps_nonzero() {
        let mut cfg = RamCleanerConfig::default();
        assert!(cfg.show_button);
        assert_eq!(cfg.auto_trim_threshold_pct, 0);
        assert!(cfg.enforce_blocked_apps);

        cfg.clamp_values();
        assert_eq!(cfg.auto_trim_threshold_pct, 0);

        cfg.auto_trim_threshold_pct = 15;
        cfg.clamp_values();
        assert_eq!(cfg.auto_trim_threshold_pct, 60);

        cfg.auto_trim_threshold_pct = 99;
        cfg.clamp_values();
        assert_eq!(cfg.auto_trim_threshold_pct, 98);

        cfg.auto_trim_threshold_pct = 85;
        cfg.clamp_values();
        assert_eq!(cfg.auto_trim_threshold_pct, 85);
    }

    #[test]
    fn short_label_and_tooltip_text_states() {
        let mut snap = RamCleanerSnapshot {
            total_bytes: 16 * 1024 * 1024 * 1024,
            used_bytes: 8 * 1024 * 1024 * 1024,
            available_bytes: 8 * 1024 * 1024 * 1024,
            usage_pct: 50,
            phase: RamCleanerPhase::Idle,
            groups: vec![RamProcessGroup {
                exe_name_lower: "widgets.exe".to_string(),
                display_name: "Widgets.exe".to_string(),
                exe_path: None,
                pids: vec![123],
                ram_bytes: 210 * 1024 * 1024,
                has_visible_window: false,
                verdict: ProcessVerdict::RecommendedKill,
                is_blocked: false,
            }],
            last_report: None,
            result_until_ms: 0,
            blocked_apps_count: 2,
            last_error: None,
        };

        assert_eq!(snap.short_label(1000), "50%");
        let tip = snap.tooltip_text();
        assert!(tip.contains("RAM 50% (8.0/16.0 GB)"));
        assert!(tip.contains("~210 MB"));
        assert!(tip.contains("Đang chặn 2 app ngầm"));

        snap.phase = RamCleanerPhase::Scanning;
        assert_eq!(snap.short_label(1000), "QUÉT");
        snap.phase = RamCleanerPhase::Optimizing;
        assert_eq!(snap.short_label(1000), "QUÉT");

        snap.phase = RamCleanerPhase::ShowingResult;
        snap.result_until_ms = 5000;
        snap.last_report = Some(RamOptimizeReport {
            trimmed_processes: 42,
            skipped_processes: 5,
            killed_processes: 3,
            before_used_bytes: 10 * 1024 * 1024 * 1024,
            after_used_bytes: 8 * 1024 * 1024 * 1024,
            freed_bytes: 1536 * 1024 * 1024,
            before_pct: 62,
            after_pct: 50,
        });
        assert_eq!(snap.short_label(2000), "-1.5G");
        assert_eq!(snap.short_label(6000), "50%");
        let tip_after = snap.tooltip_text();
        assert!(tip_after.contains("1.5 GB"));
        assert!(tip_after.contains("42 trim, 3 tắt"));

        snap.last_report.as_mut().unwrap().freed_bytes = 256 * 1024 * 1024;
        assert_eq!(snap.short_label(2000), "-256M");

        snap.last_report.as_mut().unwrap().freed_bytes = 200 * 1024;
        assert_eq!(snap.short_label(2000), "OK");
    }

    #[test]
    fn blocked_app_entry_json_roundtrip_and_wincleanrs_alias() {
        let entry = BlockedAppEntry {
            exe_name_lower: "widgets.exe".to_string(),
            display_name: "Widgets.exe".to_string(),
            reason: "Windows 11 Widgets".to_string(),
            blocked_at_unix: 1_760_000_000,
            ifeo_active: true,
            startup_records: vec![StartupApprovalRecord {
                hive: "HKCU".to_string(),
                name: "Widgets".to_string(),
                had_prior_approved_bytes: Some(vec![2, 0, 0, 0]),
            }],
            auto_terminated_count: 4,
        };
        let json = serde_json::to_string(&entry).unwrap();
        let decoded: BlockedAppEntry = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, entry);

        // Also accepts `winclean-rs` v1.1.0 `scope`/`value_name`/`command` JSON layout.
        let legacy = r#"{
            "exe_name_lower": "googleupdate.exe",
            "display_name": "GoogleUpdate.exe",
            "reason": "Updater",
            "blocked_at_unix": 1700000000,
            "ifeo_active": false,
            "startup_records": [
                {
                    "scope": "HKCU",
                    "value_name": "GoogleUpdater",
                    "command": "\"C:\\Google\\GoogleUpdate.exe\" /c",
                    "had_prior_approved_bytes": null
                }
            ],
            "auto_terminated_count": 2
        }"#;
        let parsed: BlockedAppEntry = serde_json::from_str(legacy).unwrap();
        assert_eq!(parsed.startup_records[0].hive, "HKCU");
        assert_eq!(parsed.startup_records[0].name, "GoogleUpdater");
        assert_eq!(parsed.auto_terminated_count, 2);
    }

    #[test]
    fn icon_preserves_premul_bgra_invariant_across_phases_and_pcts() {
        let phases = [
            RamCleanerPhase::Idle,
            RamCleanerPhase::Scanning,
            RamCleanerPhase::Optimizing,
            RamCleanerPhase::ShowingResult,
        ];
        for phase in phases {
            for pct in [0u8, 35, 67, 68, 84, 85, 100] {
                let icon = ram_cleaner_tile_icon(48, pct, phase);
                assert_eq!(icon.width, 48);
                assert_eq!(icon.height, 48);
                assert_eq!(icon.bgra_premul.len(), 48 * 48);
                let mut non_empty = 0usize;
                for &px in &icon.bgra_premul {
                    let (r, g, b, a) = unpack_bgra(px);
                    assert!(
                        r <= a && g <= a && b <= a,
                        "premul invariant violated: r={r}, g={g}, b={b}, a={a}"
                    );
                    if a > 0 {
                        non_empty += 1;
                    }
                }
                assert!(non_empty > 1000, "icon should have visible pixels");
            }
        }
    }
}
