use crate::media::MediaIslandConfig;
use crate::ram_cleaner::RamCleanerConfig;
use crate::weather::WeatherUnit;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Auto,
    Dark,
    Light,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum AutoHideMode {
    #[default]
    Smart,
    Always,
    Never,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarMode {
    #[default]
    Coexist,
    HideTaskbar,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct PinnedApp {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub args: Option<String>,
    #[serde(default)]
    pub icon_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aumid: Option<String>,
}

fn default_background_opacity() -> u8 {
    75
}
fn default_icon_size() -> f32 {
    46.0
}
fn default_magnification() -> f32 {
    1.55
}
fn default_magnification_radius() -> f32 {
    145.0
}
fn default_bottom_margin() -> f32 {
    10.0
}
fn default_pill_padding_x() -> f32 {
    12.0
}
fn default_pill_padding_y() -> f32 {
    8.0
}
fn default_icon_spacing() -> f32 {
    8.0
}
fn default_true() -> bool {
    true
}
fn default_weather_location() -> String {
    "auto".to_string()
}
fn default_preview_hover_delay_ms() -> u32 {
    420
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DockConfig {
    #[serde(default)]
    pub theme: ThemeMode,
    #[serde(default = "default_background_opacity")]
    pub background_opacity: u8,
    #[serde(default = "default_true")]
    pub hover_pill_bulge: bool,
    #[serde(default)]
    pub auto_hide: AutoHideMode,
    #[serde(default)]
    pub taskbar_mode: TaskbarMode,
    #[serde(default)]
    pub monitor_index: Option<usize>,
    #[serde(default = "default_true")]
    pub hide_all_monitor_taskbars: bool,
    #[serde(default = "default_true")]
    pub reclaim_taskbar_work_area: bool,
    #[serde(default = "default_icon_size")]
    pub icon_size: f32,
    #[serde(default = "default_magnification")]
    pub magnification: f32,
    #[serde(default = "default_magnification_radius")]
    pub magnification_radius: f32,
    #[serde(default = "default_bottom_margin")]
    pub bottom_margin: f32,
    #[serde(default = "default_pill_padding_x")]
    pub pill_padding_x: f32,
    #[serde(default = "default_pill_padding_y")]
    pub pill_padding_y: f32,
    #[serde(default = "default_icon_spacing")]
    pub icon_spacing: f32,
    #[serde(default = "default_true")]
    pub show_running_dots: bool,
    #[serde(default = "default_true")]
    pub show_tooltips: bool,
    #[serde(default = "default_true")]
    pub show_window_previews: bool,
    #[serde(default = "default_preview_hover_delay_ms")]
    pub preview_hover_delay_ms: u32,
    #[serde(default = "default_true")]
    pub show_start_button: bool,
    #[serde(default = "default_true")]
    pub show_wifi_button: bool,
    #[serde(default = "default_true")]
    pub show_bluetooth_button: bool,
    #[serde(default = "default_true")]
    pub show_volume_button: bool,
    #[serde(default = "default_true")]
    pub show_system_utility_button: bool,
    #[serde(default)]
    pub show_screenshot_button: bool,
    #[serde(default = "default_true")]
    pub show_taskbar_toggle_button: bool,
    #[serde(default = "default_true")]
    pub show_weather_widget: bool,
    #[serde(default = "default_true")]
    pub show_clock_widget: bool,
    #[serde(default = "default_weather_location")]
    pub weather_location: String,
    #[serde(default)]
    pub weather_unit: WeatherUnit,
    #[serde(default = "default_true")]
    pub show_recycle_bin: bool,
    #[serde(default = "default_true")]
    pub show_desktop_button: bool,
    #[serde(default)]
    pub media_island: MediaIslandConfig,
    #[serde(default)]
    pub ram_cleaner: RamCleanerConfig,
    #[serde(default)]
    pub pinned_apps: Vec<PinnedApp>,
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Auto,
            background_opacity: default_background_opacity(),
            hover_pill_bulge: true,
            auto_hide: AutoHideMode::Smart,
            taskbar_mode: TaskbarMode::Coexist,
            monitor_index: None,
            hide_all_monitor_taskbars: true,
            reclaim_taskbar_work_area: true,
            icon_size: default_icon_size(),
            magnification: default_magnification(),
            magnification_radius: default_magnification_radius(),
            bottom_margin: default_bottom_margin(),
            pill_padding_x: default_pill_padding_x(),
            pill_padding_y: default_pill_padding_y(),
            icon_spacing: default_icon_spacing(),
            show_running_dots: true,
            show_tooltips: true,
            show_window_previews: true,
            preview_hover_delay_ms: default_preview_hover_delay_ms(),
            show_start_button: true,
            show_wifi_button: true,
            show_bluetooth_button: true,
            show_volume_button: true,
            show_system_utility_button: true,
            show_screenshot_button: false,
            show_taskbar_toggle_button: true,
            show_weather_widget: true,
            show_clock_widget: true,
            weather_location: default_weather_location(),
            weather_unit: WeatherUnit::Celsius,
            show_recycle_bin: true,
            show_desktop_button: true,
            media_island: MediaIslandConfig::default(),
            ram_cleaner: RamCleanerConfig::default(),
            pinned_apps: Vec::new(),
        }
    }
}

impl DockConfig {
    pub fn clamp_values(&mut self) {
        self.background_opacity = self.background_opacity.min(100);
        self.icon_size = self.icon_size.clamp(32.0, 72.0);
        self.magnification = self.magnification.clamp(1.0, 2.0);
        self.magnification_radius = self.magnification_radius.clamp(60.0, 320.0);
        self.bottom_margin = self.bottom_margin.clamp(0.0, 48.0);
        self.pill_padding_x = self.pill_padding_x.clamp(4.0, 32.0);
        self.pill_padding_y = self.pill_padding_y.clamp(4.0, 24.0);
        self.icon_spacing = self.icon_spacing.clamp(2.0, 24.0);
        self.preview_hover_delay_ms = self.preview_hover_delay_ms.clamp(150, 2500);
        if self.weather_location.trim().is_empty() {
            self.weather_location = default_weather_location();
        }
        self.media_island.clamp_values();
        self.ram_cleaner.clamp_values();
    }
}

pub fn config_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(appdata) = env::var("APPDATA") {
            if !appdata.trim().is_empty() {
                return PathBuf::from(appdata).join("FloatDock");
            }
        }
        if let Ok(profile) = env::var("USERPROFILE") {
            if !profile.trim().is_empty() {
                return PathBuf::from(profile).join(".floatdock");
            }
        }
        PathBuf::from("FloatDock")
    }
    #[cfg(not(windows))]
    {
        if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg).join("floatdock");
            }
        }
        if let Ok(home) = env::var("HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home).join(".config").join("floatdock");
            }
        }
        PathBuf::from(".floatdock")
    }
}

pub fn normalize_windows_exe_path(raw: &str) -> String {
    let trimmed = raw.trim();
    let unquoted = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or(rest)
    } else {
        trimmed
    };
    let clean = unquoted.trim();
    let stripped = clean.strip_prefix(r"\\?\").unwrap_or(clean);
    stripped.replace('/', "\\").to_ascii_lowercase()
}

pub fn same_windows_exe_path(a: &str, b: &str) -> bool {
    let na = normalize_windows_exe_path(a);
    let nb = normalize_windows_exe_path(b);
    !na.is_empty() && na == nb
}

pub fn config_file_path() -> PathBuf {
    config_dir().join("config.json")
}

pub fn load_config_from_path(path: &Path) -> Result<DockConfig, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("Failed reading config: {e}"))?;
    let mut cfg: DockConfig =
        serde_json::from_str(&raw).map_err(|e| format!("Failed parsing config JSON: {e}"))?;
    cfg.clamp_values();
    Ok(cfg)
}

pub fn save_config_to_path(cfg: &DockConfig, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating config directory: {e}"))?;
    }
    let mut normalized = cfg.clone();
    normalized.clamp_values();
    let json = serde_json::to_string_pretty(&normalized)
        .map_err(|e| format!("Failed serializing config: {e}"))?;

    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, json.as_bytes())
        .map_err(|e| format!("Failed writing temporary config: {e}"))?;

    if let Err(rename_err) = fs::rename(&tmp_path, path) {
        // Fallback if atomic replace hits an OS quirk
        let _ = fs::remove_file(path);
        fs::rename(&tmp_path, path).map_err(|_| format!("Failed replacing config: {rename_err}"))?;
    }
    Ok(())
}

pub fn load_or_create_config() -> DockConfig {
    let path = config_file_path();
    if path.exists() {
        if let Ok(cfg) = load_config_from_path(&path) {
            return cfg;
        }
    }

    let mut cfg = DockConfig {
        pinned_apps: discover_default_pinned_apps(),
        ..DockConfig::default()
    };
    cfg.clamp_values();
    let _ = save_config_to_path(&cfg, &path);
    cfg
}

pub fn save_config(cfg: &DockConfig) -> Result<(), String> {
    save_config_to_path(cfg, &config_file_path())
}

pub fn discover_default_pinned_apps() -> Vec<PinnedApp> {
    #[cfg(windows)]
    {
        let mut apps = Vec::new();
        let sys_root = env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
        let prog_files =
            env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".to_string());
        let prog_files_x86 = env::var("ProgramFiles(x86)")
            .unwrap_or_else(|_| "C:\\Program Files (x86)".to_string());
        let local_appdata = env::var("LOCALAPPDATA").unwrap_or_default();

        let explorer = format!("{sys_root}\\explorer.exe");
        if Path::new(&explorer).exists() {
            apps.push(PinnedApp {
                name: "File Explorer".to_string(),
                path: explorer,
                args: None,
                icon_path: None,
                aumid: None,
            });
        }

        // Preferred browser
        let browser_candidates = [
            (
                "Microsoft Edge",
                format!("{prog_files_x86}\\Microsoft\\Edge\\Application\\msedge.exe"),
            ),
            (
                "Microsoft Edge",
                format!("{prog_files}\\Microsoft\\Edge\\Application\\msedge.exe"),
            ),
            (
                "Google Chrome",
                format!("{prog_files}\\Google\\Chrome\\Application\\chrome.exe"),
            ),
            (
                "Google Chrome",
                format!("{prog_files_x86}\\Google\\Chrome\\Application\\chrome.exe"),
            ),
            (
                "Brave",
                format!("{prog_files}\\BraveSoftware\\Brave-Browser\\Application\\brave.exe"),
            ),
            (
                "Firefox",
                format!("{prog_files}\\Mozilla Firefox\\firefox.exe"),
            ),
        ];
        for (name, path) in browser_candidates {
            if Path::new(&path).exists() {
                apps.push(PinnedApp {
                    name: name.to_string(),
                    path,
                    args: None,
                    icon_path: None,
                    aumid: None,
                });
                break;
            }
        }

        // Terminal
        let wt_path = if !local_appdata.is_empty() {
            format!("{local_appdata}\\Microsoft\\WindowsApps\\wt.exe")
        } else {
            String::new()
        };
        let ps_path = format!("{sys_root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe");
        if !wt_path.is_empty() && Path::new(&wt_path).exists() {
            apps.push(PinnedApp {
                name: "Terminal".to_string(),
                path: wt_path,
                args: None,
                icon_path: None,
                aumid: Some("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".to_string()),
            });
        } else if Path::new(&ps_path).exists() {
            apps.push(PinnedApp {
                name: "PowerShell".to_string(),
                path: ps_path,
                args: None,
                icon_path: None,
                aumid: None,
            });
        }

        // Code editor if installed
        let vscode_candidates = [
            if !local_appdata.is_empty() {
                format!("{local_appdata}\\Programs\\Microsoft VS Code\\Code.exe")
            } else {
                String::new()
            },
            format!("{prog_files}\\Microsoft VS Code\\Code.exe"),
        ];
        for path in vscode_candidates {
            if !path.is_empty() && Path::new(&path).exists() {
                apps.push(PinnedApp {
                    name: "VS Code".to_string(),
                    path,
                    args: None,
                    icon_path: None,
                    aumid: None,
                });
                break;
            }
        }

        // Notepad
        let notepad = format!("{sys_root}\\System32\\notepad.exe");
        if Path::new(&notepad).exists() {
            apps.push(PinnedApp {
                name: "Notepad".to_string(),
                path: notepad,
                args: None,
                icon_path: None,
                aumid: None,
            });
        }

        // Windows Settings URI (with official UWP AUMID so Shell extracts the real Win11 Settings icon)
        let shell32 = format!("{sys_root}\\System32\\control.exe");
        apps.push(PinnedApp {
            name: "Settings".to_string(),
            path: "ms-settings:".to_string(),
            args: None,
            icon_path: if Path::new(&shell32).exists() {
                Some(shell32)
            } else {
                None
            },
            aumid: Some(
                "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"
                    .to_string(),
            ),
        });

        apps
    }
    #[cfg(not(windows))]
    {
        vec![
            PinnedApp {
                name: "Explorer".to_string(),
                path: "C:\\Windows\\explorer.exe".to_string(),
                args: None,
                icon_path: None,
                aumid: None,
            },
            PinnedApp {
                name: "Browser".to_string(),
                path: "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe"
                    .to_string(),
                args: None,
                icon_path: None,
                aumid: None,
            },
            PinnedApp {
                name: "Terminal".to_string(),
                path: "wt.exe".to_string(),
                args: None,
                icon_path: None,
                aumid: Some("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".to_string()),
            },
            PinnedApp {
                name: "VS Code".to_string(),
                path: "Code.exe".to_string(),
                args: None,
                icon_path: None,
                aumid: None,
            },
            PinnedApp {
                name: "Notes".to_string(),
                path: "notepad.exe".to_string(),
                args: None,
                icon_path: None,
                aumid: None,
            },
            PinnedApp {
                name: "Settings".to_string(),
                path: "ms-settings:".to_string(),
                args: None,
                icon_path: None,
                aumid: Some(
                    "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"
                        .to_string(),
                ),
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_json_uses_sensible_defaults() {
        let json = r#"{
            "theme": "dark",
            "icon_size": 52.0
        }"#;
        let mut cfg: DockConfig = serde_json::from_str(json).expect("valid partial json");
        cfg.clamp_values();

        assert_eq!(cfg.theme, ThemeMode::Dark);
        assert_eq!(cfg.background_opacity, 75);
        assert!(cfg.hover_pill_bulge);
        assert_eq!(cfg.auto_hide, AutoHideMode::Smart);
        assert_eq!(cfg.taskbar_mode, TaskbarMode::Coexist);
        assert_eq!(cfg.icon_size, 52.0);
        assert_eq!(cfg.magnification, 1.55);
        assert!(cfg.show_running_dots);
        assert!(cfg.show_tooltips);
        assert!(cfg.show_window_previews);
        assert_eq!(cfg.preview_hover_delay_ms, 420);
        assert!(cfg.show_recycle_bin);
        assert!(cfg.show_desktop_button);
        assert_eq!(cfg.monitor_index, None);
        assert!(cfg.hide_all_monitor_taskbars);
        assert!(cfg.reclaim_taskbar_work_area);
        assert!(cfg.show_start_button);
        assert!(cfg.show_wifi_button);
        assert!(cfg.show_bluetooth_button);
        assert!(cfg.show_volume_button);
        assert!(cfg.show_system_utility_button);
        assert!(!cfg.show_screenshot_button);
        assert!(cfg.show_taskbar_toggle_button);
        assert!(cfg.show_weather_widget);
        assert!(cfg.show_clock_widget);
        assert_eq!(cfg.weather_location, "auto");
        assert_eq!(cfg.weather_unit, WeatherUnit::Celsius);
        assert!(cfg.media_island.enabled);
        assert_eq!(
            cfg.media_island.placement,
            crate::media::MediaIslandPlacement::DockAdjacent
        );
        assert_eq!(
            cfg.media_island.dock_side,
            crate::media::MediaIslandSide::Right
        );
        assert_eq!(cfg.media_island.spicetify_port, 29741);
        assert!(cfg.ram_cleaner.show_button);
        assert_eq!(cfg.ram_cleaner.auto_trim_threshold_pct, 0);
        assert!(cfg.ram_cleaner.enforce_blocked_apps);
    }

    #[test]
    fn clamp_values_keeps_safe_bounds() {
        let mut cfg = DockConfig {
            background_opacity: 250,
            icon_size: 4.0,
            magnification: 9.0,
            magnification_radius: 10.0,
            bottom_margin: -20.0,
            pill_padding_x: 100.0,
            pill_padding_y: 0.0,
            icon_spacing: 99.0,
            preview_hover_delay_ms: 20,
            media_island: MediaIslandConfig {
                top_margin: 999.0,
                spicetify_port: 0,
                ..MediaIslandConfig::default()
            },
            ram_cleaner: RamCleanerConfig {
                show_button: true,
                auto_trim_threshold_pct: 42,
                enforce_blocked_apps: false,
            },
            ..DockConfig::default()
        };
        cfg.clamp_values();

        assert_eq!(cfg.background_opacity, 100);
        assert_eq!(cfg.icon_size, 32.0);
        assert_eq!(cfg.magnification, 2.0);
        assert_eq!(cfg.magnification_radius, 60.0);
        assert_eq!(cfg.bottom_margin, 0.0);
        assert_eq!(cfg.pill_padding_x, 32.0);
        assert_eq!(cfg.pill_padding_y, 4.0);
        assert_eq!(cfg.icon_spacing, 24.0);
        assert_eq!(cfg.preview_hover_delay_ms, 150);
        assert_eq!(cfg.media_island.top_margin, 64.0);
        assert_eq!(cfg.media_island.spicetify_port, 29741);
        assert_eq!(cfg.ram_cleaner.auto_trim_threshold_pct, 60);
    }

    #[test]
    fn roundtrip_save_and_load() {
        let tmp = env::temp_dir().join(format!(
            "floatdock_cfg_test_{}.json",
            std::process::id()
        ));
        let mut cfg = DockConfig::default();
        cfg.theme = ThemeMode::Light;
        cfg.auto_hide = AutoHideMode::Always;
        cfg.pinned_apps = discover_default_pinned_apps();

        save_config_to_path(&cfg, &tmp).expect("save config");
        let loaded = load_config_from_path(&tmp).expect("load config");
        assert_eq!(cfg, loaded);
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn same_windows_exe_path_handles_quotes_slashes_case_and_unc_prefix() {
        assert!(same_windows_exe_path(
            r#""C:\Users\User\AppData\Local\FloatDock\floatdock.exe""#,
            r"\\?\c:/users/user/appdata/local/floatdock/FloatDock.exe"
        ));
        assert!(same_windows_exe_path(
            r#""C:\Tools\FloatDock\floatdock.exe" --replace"#,
            r"C:\Tools\FloatDock\floatdock.exe"
        ));
        assert!(!same_windows_exe_path(
            r"C:\Tools\v1\floatdock.exe",
            r"C:\Tools\v2\floatdock.exe"
        ));
        assert!(!same_windows_exe_path("", ""));
    }
}
