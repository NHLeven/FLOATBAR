use crate::config::{AutoHideMode, DockConfig, TaskbarMode, ThemeMode};
use crate::layout::RectF;
use crate::media::{MediaIslandConfig, MediaIslandPlacement, MediaIslandSide, MediaSnapshot};
use crate::model::{blend_over_premul, premul_bgra, AudioSnapshot, SystemSnapshot};
use crate::ram_cleaner::{can_block_group, ProcessVerdict, RamCleanerConfig, RamCleanerSnapshot};
use crate::weather::WeatherUnit;
use crate::win32::audio::AudioOutputDevice;
use crate::win32::dpi::MonitorInfo;
use crate::win32::{to_wide, OwnedHbitmap, OwnedHicon, OwnedScreenDc};
use std::mem::{size_of, zeroed};
use std::ptr::{copy_nonoverlapping, null, null_mut};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, GetDC, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyMenu, GetCursorPos,
    SetForegroundWindow, TrackPopupMenuEx, HMENU, ICONINFO, MF_CHECKED, MF_DISABLED, MF_GRAYED,
    MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RETURNCMD,
};

pub const WM_APP_TRAY: u32 = 0x8002; // WM_APP + 2
const TRAY_UID: u32 = 1;

pub const CMD_AUTOHIDE_SMART: u32 = 1001;
pub const CMD_AUTOHIDE_ALWAYS: u32 = 1002;
pub const CMD_AUTOHIDE_NEVER: u32 = 1003;

pub const CMD_THEME_AUTO: u32 = 1010;
pub const CMD_THEME_DARK: u32 = 1011;
pub const CMD_THEME_LIGHT: u32 = 1012;

pub const CMD_TASKBAR_COEXIST: u32 = 1020;
pub const CMD_TASKBAR_HIDE: u32 = 1021;
pub const CMD_TASKBAR_HIDE_ALL: u32 = 1022;
pub const CMD_TASKBAR_RECLAIM_AREA: u32 = 1023;

pub const CMD_TOGGLE_STARTUP: u32 = 1030;
pub const CMD_OPEN_WIN_TASKBAR_SETTINGS: u32 = 1031;
pub const CMD_OPEN_CONFIG: u32 = 1032;
pub const CMD_RELOAD_CONFIG: u32 = 1033;
pub const CMD_INSTALL_CANONICAL: u32 = 1034;

pub const CMD_TOGGLE_START_BTN: u32 = 1040;
pub const CMD_TOGGLE_BLUETOOTH_BTN: u32 = 1041;
pub const CMD_TOGGLE_TASKBAR_BTN: u32 = 1042;
pub const CMD_TOGGLE_WEATHER_WIDGET: u32 = 1043;
pub const CMD_TOGGLE_CLOCK_WIDGET: u32 = 1044;
pub const CMD_WEATHER_UNIT_C: u32 = 1045;
pub const CMD_WEATHER_UNIT_F: u32 = 1046;
pub const CMD_REFRESH_WEATHER: u32 = 1047;
pub const CMD_TOGGLE_WIFI_BTN: u32 = 1048;
pub const CMD_TOGGLE_RECYCLE_BIN: u32 = 1049;
pub const CMD_TOGGLE_DESKTOP_BTN: u32 = 1050;
pub const CMD_TOGGLE_WINDOW_PREVIEWS: u32 = 1051;
pub const CMD_TOGGLE_HOVER_BULGE: u32 = 1052;
pub const CMD_TOGGLE_VOLUME_BTN: u32 = 1053;
pub const CMD_TOGGLE_SYSTEM_BTN: u32 = 1054;
pub const CMD_TOGGLE_SCREENSHOT_BTN: u32 = 1055;
pub const CMD_TOGGLE_RAM_CLEANER_BTN: u32 = 1056;

pub const CMD_OPACITY_0: u32 = 1060;
pub const CMD_OPACITY_20: u32 = 1061;
pub const CMD_OPACITY_40: u32 = 1062;
pub const CMD_OPACITY_60: u32 = 1063;
pub const CMD_OPACITY_75: u32 = 1064;
pub const CMD_OPACITY_90: u32 = 1065;
pub const CMD_OPACITY_100: u32 = 1066;
pub const CMD_OPACITY_DEC_10: u32 = 1067;
pub const CMD_OPACITY_INC_10: u32 = 1068;

pub const CMD_MONITOR_AUTO: u32 = 1100;
pub const CMD_MONITOR_BASE: u32 = 1101;

pub const CMD_EXIT: u32 = 1099;

pub const CMD_ITEM_ACTIVATE_OR_LAUNCH: u32 = 2001;
pub const CMD_ITEM_TOGGLE_PIN: u32 = 2002;
pub const CMD_ITEM_CLOSE_WINDOWS: u32 = 2003;
pub const CMD_ITEM_NEW_WINDOW: u32 = 2004;
pub const CMD_ITEM_FOCUS_WINDOW_BASE: u32 = 2100;

pub const CMD_START_OPEN: u32 = 3001;
pub const CMD_START_QUICK_SETTINGS: u32 = 3002;
pub const CMD_START_WIN_SETTINGS: u32 = 3003;
pub const CMD_START_TASKMGR: u32 = 3004;
pub const CMD_START_LOCK: u32 = 3005;

pub const CMD_BT_SETTINGS: u32 = 3101;
pub const CMD_BT_QUICK_SETTINGS: u32 = 3102;
pub const CMD_BT_CAST: u32 = 3103;
pub const CMD_BT_WIFI: u32 = 3104;
pub const CMD_BT_SOUND: u32 = 3105;

pub const CMD_WIFI_FLYOUT: u32 = 3151;
pub const CMD_WIFI_SETTINGS: u32 = 3152;
pub const CMD_WIFI_QUICK_SETTINGS: u32 = 3153;
pub const CMD_WIFI_NETWORK_SETTINGS: u32 = 3154;
pub const CMD_WIFI_HIDE_ICON: u32 = 3155;

pub const CMD_TB_TOGGLE_NOW: u32 = 3201;
pub const CMD_TB_TOGGLE_ALL_MON: u32 = 3202;
pub const CMD_TB_OPEN_SETTINGS: u32 = 3203;

pub const CMD_WEATHER_REFRESH_NOW: u32 = 3301;
pub const CMD_WEATHER_OPEN_APP: u32 = 3302;

pub const CMD_CLOCK_CALENDAR: u32 = 3401;
pub const CMD_CLOCK_SETTINGS: u32 = 3402;

pub const CMD_TRASH_OPEN: u32 = 3501;
pub const CMD_TRASH_EMPTY: u32 = 3502;
pub const CMD_TRASH_HIDE_ICON: u32 = 3503;

pub const CMD_VOL_FLYOUT: u32 = 3601;
pub const CMD_VOL_MUTE_TOGGLE: u32 = 3602;
pub const CMD_VOL_SET_100: u32 = 3603;
pub const CMD_VOL_SET_75: u32 = 3604;
pub const CMD_VOL_SET_50: u32 = 3605;
pub const CMD_VOL_SET_25: u32 = 3606;
pub const CMD_VOL_INC_10: u32 = 3607;
pub const CMD_VOL_DEC_10: u32 = 3608;
pub const CMD_VOL_MEDIA_PLAY_PAUSE: u32 = 3609;
pub const CMD_VOL_MEDIA_NEXT: u32 = 3610;
pub const CMD_VOL_MEDIA_PREV: u32 = 3611;
pub const CMD_VOL_MIXER: u32 = 3612;
pub const CMD_VOL_SETTINGS: u32 = 3613;
pub const CMD_VOL_HIDE_ICON: u32 = 3614;
pub const CMD_AUDIO_DEVICE_BASE: u32 = 3650;

pub const CMD_SYS_SNIP: u32 = 3701;
pub const CMD_SYS_CLIPBOARD: u32 = 3702;
pub const CMD_SYS_PROJECT: u32 = 3703;
pub const CMD_SYS_QUICK_SETTINGS: u32 = 3704;
pub const CMD_SYS_DISPLAY_SETTINGS: u32 = 3705;
pub const CMD_SYS_NIGHT_LIGHT: u32 = 3706;
pub const CMD_SYS_POWER_SETTINGS: u32 = 3707;
pub const CMD_SYS_STORAGE_SETTINGS: u32 = 3708;
pub const CMD_SYS_TASKMGR: u32 = 3709;
pub const CMD_SYS_LOCK: u32 = 3710;
pub const CMD_SYS_HIDE_ICON: u32 = 3711;

pub const CMD_SHOT_SNIP: u32 = 3751;
pub const CMD_SHOT_CLIPBOARD: u32 = 3752;
pub const CMD_SHOT_HIDE_ICON: u32 = 3753;

pub const CMD_ISLAND_TOGGLE_ENABLED: u32 = 3801;
pub const CMD_ISLAND_PLACE_TOP: u32 = 3802;
pub const CMD_ISLAND_PLACE_DOCK: u32 = 3803;
pub const CMD_ISLAND_SIDE_RIGHT: u32 = 3804;
pub const CMD_ISLAND_SIDE_LEFT: u32 = 3805;
pub const CMD_ISLAND_TOGGLE_LYRICS: u32 = 3806;
pub const CMD_ISLAND_TOGGLE_HIDE_SPOTIFY: u32 = 3807;
pub const CMD_ISLAND_TOGGLE_HIDE_FULLSCREEN: u32 = 3808;
pub const CMD_ISLAND_FOCUS_SPOTIFY: u32 = 3809;
pub const CMD_ISLAND_TOGGLE_TRANSLATE: u32 = 3810;
pub const CMD_ISLAND_TOGGLE_AUTO_SPOTIFY: u32 = 3811;
pub const CMD_ISLAND_REPAIR_SPICETIFY: u32 = 3812;
pub const CMD_ISLAND_INSTALL_SPICETIFY: u32 = 3813;

pub const CMD_RAM_QUICK_OPTIMIZE: u32 = 3850;
pub const CMD_RAM_DEEP_OPTIMIZE: u32 = 3851;
pub const CMD_RAM_SCAN_ONLY: u32 = 3852;
pub const CMD_RAM_AUTO_OFF: u32 = 3853;
pub const CMD_RAM_AUTO_80: u32 = 3854;
pub const CMD_RAM_AUTO_85: u32 = 3855;
pub const CMD_RAM_AUTO_90: u32 = 3856;
pub const CMD_RAM_TOGGLE_BLOCKER: u32 = 3857;
pub const CMD_RAM_OPEN_APP: u32 = 3858;
pub const CMD_RAM_TASKMGR: u32 = 3859;
pub const CMD_RAM_HIDE_ICON: u32 = 3860;
pub const CMD_RAM_KILL_BASE: u32 = 3900;
pub const CMD_RAM_BLOCK_BASE: u32 = 3910;

pub struct TrayManager {
    hwnd: HWND,
    icon: OwnedHicon,
    registered: bool,
}

impl TrayManager {
    pub fn new(hwnd: HWND) -> Self {
        let icon = create_tray_hicon();
        let mut mgr = Self {
            hwnd,
            icon,
            registered: false,
        };
        mgr.register();
        mgr
    }

    pub fn register(&mut self) {
        if self.hwnd.is_null() {
            return;
        }
        unsafe {
            let mut nid = self.build_nid();
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = WM_APP_TRAY;
            nid.hIcon = self.icon.0;
            let tip_str = format!("FloatDock v{} - macOS Floating Dock", env!("CARGO_PKG_VERSION"));
            let tip = to_wide(&tip_str);
            let copy_len = tip.len().min(nid.szTip.len());
            nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
            if Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
                self.registered = true;
            }
        }
    }

    pub fn re_register(&mut self) {
        self.registered = false;
        self.register();
    }

    fn build_nid(&self) -> NOTIFYICONDATAW {
        let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = TRAY_UID;
        nid
    }
}

impl Drop for TrayManager {
    fn drop(&mut self) {
        if self.registered && !self.hwnd.is_null() {
            unsafe {
                let nid = self.build_nid();
                Shell_NotifyIconW(NIM_DELETE, &nid);
            }
        }
    }
}

struct OwnedHmenu(HMENU);
impl Drop for OwnedHmenu {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DestroyMenu(self.0);
            }
        }
    }
}

fn append_item(menu: HMENU, id: u32, label: &str, checked: bool) {
    let w = to_wide(label);
    let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
    unsafe {
        AppendMenuW(menu, flags, id as usize, w.as_ptr());
    }
}

fn append_item_enabled(menu: HMENU, id: u32, label: &str, checked: bool, enabled: bool) {
    let w = to_wide(label);
    let mut flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
    if !enabled {
        flags |= MF_DISABLED | MF_GRAYED;
    }
    unsafe {
        AppendMenuW(menu, flags, id as usize, w.as_ptr());
    }
}

fn append_disabled_header(menu: HMENU, label: &str) {
    let w = to_wide(label);
    unsafe {
        AppendMenuW(menu, MF_STRING | MF_DISABLED | MF_GRAYED, 0, w.as_ptr());
    }
}

unsafe fn track_menu(hwnd: HWND, menu: HMENU) -> Option<u32> {
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenuEx(
        menu,
        TPM_RETURNCMD | TPM_LEFTALIGN | TPM_BOTTOMALIGN,
        pt.x,
        pt.y,
        hwnd,
        null(),
    );
    if cmd > 0 {
        Some(cmd as u32)
    } else {
        None
    }
}

pub fn show_main_dock_menu(
    hwnd: HWND,
    cfg: &DockConfig,
    monitors: &[MonitorInfo],
    startup_enabled: bool,
    running_from_canonical_install: bool,
) -> Option<u32> {
    unsafe {
        let menu = OwnedHmenu(CreatePopupMenu());
        if menu.0.is_null() {
            return None;
        }

        append_disabled_header(menu.0, &format!("FloatDock v{} (Pure Rust)", env!("CARGO_PKG_VERSION")));
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());

        // Display / Monitor submenu (strict single-monitor selection)
        let mon_menu = CreatePopupMenu();
        if !mon_menu.is_null() {
            append_item(
                mon_menu,
                CMD_MONITOR_AUTO,
                "Màn hình chính (Mặc định)",
                cfg.monitor_index.is_none(),
            );
            for (idx, m) in monitors.iter().take(16).enumerate() {
                append_item(
                    mon_menu,
                    CMD_MONITOR_BASE + idx as u32,
                    &m.label(),
                    cfg.monitor_index == Some(idx),
                );
            }
            let title = to_wide("Màn hình hiển thị (1 màn hình)");
            AppendMenuW(menu.0, MF_POPUP, mon_menu as usize, title.as_ptr());
        }

        // Auto-Hide submenu
        let ah_menu = CreatePopupMenu();
        if !ah_menu.is_null() {
            append_item(
                ah_menu,
                CMD_AUTOHIDE_SMART,
                "Thông minh (Né cửa sổ phóng to)",
                cfg.auto_hide == AutoHideMode::Smart,
            );
            append_item(
                ah_menu,
                CMD_AUTOHIDE_ALWAYS,
                "Luôn tự động ẩn",
                cfg.auto_hide == AutoHideMode::Always,
            );
            append_item(
                ah_menu,
                CMD_AUTOHIDE_NEVER,
                "Luôn hiển thị",
                cfg.auto_hide == AutoHideMode::Never,
            );
            let title = to_wide("Tự động ẩn (Auto-Hide)");
            AppendMenuW(menu.0, MF_POPUP, ah_menu as usize, title.as_ptr());
        }

        // Theme & Hover Effect submenu
        let th_menu = CreatePopupMenu();
        if !th_menu.is_null() {
            append_item(
                th_menu,
                CMD_THEME_AUTO,
                "Tự động (Theo Windows)",
                cfg.theme == ThemeMode::Auto,
            );
            append_item(
                th_menu,
                CMD_THEME_DARK,
                "Kính tối (Dark Glass)",
                cfg.theme == ThemeMode::Dark,
            );
            append_item(
                th_menu,
                CMD_THEME_LIGHT,
                "Kính sáng (Light Glass)",
                cfg.theme == ThemeMode::Light,
            );
            AppendMenuW(th_menu, MF_SEPARATOR, 0, null());
            append_item(
                th_menu,
                CMD_TOGGLE_HOVER_BULGE,
                "Hiệu ứng nổi & phát sáng khúc thanh Dock khi rê chuột",
                cfg.hover_pill_bulge,
            );
            let title = to_wide("Giao diện & Hiệu ứng");
            AppendMenuW(menu.0, MF_POPUP, th_menu as usize, title.as_ptr());
        }

        // Background Transparency / Opacity submenu (0% ..= 100%)
        let op_menu = CreatePopupMenu();
        if !op_menu.is_null() {
            let cur_op = cfg.background_opacity.min(100);
            append_item(
                op_menu,
                CMD_OPACITY_0,
                "Trong suốt hoàn toàn — Chỉ Icon (0% nền)",
                cur_op == 0,
            );
            append_item(
                op_menu,
                CMD_OPACITY_20,
                "Kính siêu trong (20% nền)",
                cur_op == 20,
            );
            append_item(
                op_menu,
                CMD_OPACITY_40,
                "Kính trong nhẹ (40% nền)",
                cur_op == 40,
            );
            append_item(
                op_menu,
                CMD_OPACITY_60,
                "Kính mờ vừa (60% nền)",
                cur_op == 60,
            );
            append_item(
                op_menu,
                CMD_OPACITY_75,
                "Kính mờ chuẩn macOS (75% - Mặc định)",
                cur_op == 75,
            );
            append_item(
                op_menu,
                CMD_OPACITY_90,
                "Đậm rõ nét (90% nền)",
                cur_op == 90,
            );
            append_item(
                op_menu,
                CMD_OPACITY_100,
                "Đặc hoàn toàn (100% nền)",
                cur_op == 100,
            );
            AppendMenuW(op_menu, MF_SEPARATOR, 0, null());
            append_item(
                op_menu,
                CMD_OPACITY_DEC_10,
                "Trong suốt hơn (-10% độ đậm nền)",
                false,
            );
            append_item(
                op_menu,
                CMD_OPACITY_INC_10,
                "Đậm nền hơn (+10% độ đậm nền)",
                false,
            );
            let title = to_wide(&format!("Độ trong suốt nền Dock ({cur_op}%)"));
            AppendMenuW(menu.0, MF_POPUP, op_menu as usize, title.as_ptr());
        }

        // Windows Taskbar replacement submenu
        let tb_menu = CreatePopupMenu();
        if !tb_menu.is_null() {
            append_item(
                tb_menu,
                CMD_TASKBAR_COEXIST,
                "Giữ Taskbar gốc (Coexist)",
                cfg.taskbar_mode == TaskbarMode::Coexist,
            );
            append_item(
                tb_menu,
                CMD_TASKBAR_HIDE,
                "Thay thế & Ẩn Taskbar gốc",
                cfg.taskbar_mode == TaskbarMode::HideTaskbar,
            );
            AppendMenuW(tb_menu, MF_SEPARATOR, 0, null());
            append_item(
                tb_menu,
                CMD_TASKBAR_HIDE_ALL,
                "Ẩn Taskbar trên tất cả màn hình",
                cfg.hide_all_monitor_taskbars,
            );
            append_item(
                tb_menu,
                CMD_TASKBAR_RECLAIM_AREA,
                "Mở rộng vùng cửa sổ khi ẩn Taskbar",
                cfg.reclaim_taskbar_work_area,
            );
            let title = to_wide("Taskbar mặc định Windows");
            AppendMenuW(menu.0, MF_POPUP, tb_menu as usize, title.as_ptr());
        }

        // Widgets & Quick Actions submenu
        let wid_menu = CreatePopupMenu();
        if !wid_menu.is_null() {
            append_item(
                wid_menu,
                CMD_TOGGLE_START_BTN,
                "Nút Windows Start",
                cfg.show_start_button,
            );
            append_item(
                wid_menu,
                CMD_TOGGLE_VOLUME_BTN,
                "Nút Âm thanh đồng bộ & Đổi loa/tai nghe",
                cfg.show_volume_button,
            );
            append_item(
                wid_menu,
                CMD_TOGGLE_WIFI_BTN,
                "Nút Mạng Wi-Fi nhanh",
                cfg.show_wifi_button,
            );
            append_item(
                wid_menu,
                CMD_TOGGLE_BLUETOOTH_BTN,
                "Nút Bluetooth nhanh",
                cfg.show_bluetooth_button,
            );
            append_item(
                wid_menu,
                CMD_TOGGLE_SYSTEM_BTN,
                "Tiện ích Hệ thống (Pin / CPU • RAM & Tác vụ nhanh)",
                cfg.show_system_utility_button,
            );
            append_item(
                wid_menu,
                CMD_TOGGLE_RAM_CLEANER_BTN,
                "Nút Tối ưu RAM & Dọn ngầm (WinClean RS)",
                cfg.ram_cleaner.show_button,
            );
            append_item(
                wid_menu,
                CMD_TOGGLE_SCREENSHOT_BTN,
                "Nút Chụp màn hình nhanh (Win+Shift+S)",
                cfg.show_screenshot_button,
            );
            append_item(
                wid_menu,
                CMD_TOGGLE_TASKBAR_BTN,
                "Nút bật/tắt Taskbar Windows",
                cfg.show_taskbar_toggle_button,
            );
            append_item(
                wid_menu,
                CMD_TOGGLE_DESKTOP_BTN,
                "Nút Hiện Desktop",
                cfg.show_desktop_button,
            );
            append_item(
                wid_menu,
                CMD_TOGGLE_RECYCLE_BIN,
                "Thùng rác (Recycle Bin)",
                cfg.show_recycle_bin,
            );
            AppendMenuW(wid_menu, MF_SEPARATOR, 0, null());
            append_item(
                wid_menu,
                CMD_TOGGLE_WINDOW_PREVIEWS,
                "Xem trước cửa sổ khi giữ chuột",
                cfg.show_window_previews,
            );
            AppendMenuW(wid_menu, MF_SEPARATOR, 0, null());
            append_item(
                wid_menu,
                CMD_TOGGLE_WEATHER_WIDGET,
                "Widget Thời tiết",
                cfg.show_weather_widget,
            );
            append_item(
                wid_menu,
                CMD_TOGGLE_CLOCK_WIDGET,
                "Widget Đồng hồ & Ngày",
                cfg.show_clock_widget,
            );
            AppendMenuW(wid_menu, MF_SEPARATOR, 0, null());
            append_item(
                wid_menu,
                CMD_WEATHER_UNIT_C,
                "Độ C (°C)",
                cfg.weather_unit == WeatherUnit::Celsius,
            );
            append_item(
                wid_menu,
                CMD_WEATHER_UNIT_F,
                "Độ F (°F)",
                cfg.weather_unit == WeatherUnit::Fahrenheit,
            );
            append_item(
                wid_menu,
                CMD_REFRESH_WEATHER,
                "Cập nhật thời tiết ngay",
                false,
            );
            let title = to_wide("Tiện ích & Tác vụ nhanh");
            AppendMenuW(menu.0, MF_POPUP, wid_menu as usize, title.as_ptr());
        }

        // WinClean RS (RAM Cleaner & 3-Layer Blocker) submenu
        let ram_menu = CreatePopupMenu();
        if !ram_menu.is_null() {
            let rc = &cfg.ram_cleaner;
            append_item(
                ram_menu,
                CMD_TOGGLE_RAM_CLEANER_BTN,
                "Hiện nút Tối ưu RAM trên Dock",
                rc.show_button,
            );
            AppendMenuW(ram_menu, MF_SEPARATOR, 0, null());
            append_item(
                ram_menu,
                CMD_RAM_QUICK_OPTIMIZE,
                "Quét & Tối ưu RAM ngay (EmptyWorkingSet)",
                false,
            );
            append_item(
                ram_menu,
                CMD_RAM_DEEP_OPTIMIZE,
                "Tối ưu sâu & Đóng app ngầm ngốn RAM",
                false,
            );
            append_item(
                ram_menu,
                CMD_RAM_SCAN_ONLY,
                "Quét phân tích lại tiến trình",
                false,
            );
            AppendMenuW(ram_menu, MF_SEPARATOR, 0, null());
            let auto_menu = CreatePopupMenu();
            if !auto_menu.is_null() {
                append_item(auto_menu, CMD_RAM_AUTO_OFF, "Tắt", rc.auto_trim_threshold_pct == 0);
                append_item(auto_menu, CMD_RAM_AUTO_80, "80%", rc.auto_trim_threshold_pct == 80);
                append_item(auto_menu, CMD_RAM_AUTO_85, "85%", rc.auto_trim_threshold_pct == 85);
                append_item(auto_menu, CMD_RAM_AUTO_90, "90%", rc.auto_trim_threshold_pct == 90);
                let title = to_wide("Tự động tối ưu khi RAM vượt");
                AppendMenuW(ram_menu, MF_POPUP, auto_menu as usize, title.as_ptr());
            }
            append_item(
                ram_menu,
                CMD_RAM_TOGGLE_BLOCKER,
                "Đồng bộ chặn app ngầm (blocked_apps.json)",
                rc.enforce_blocked_apps,
            );
            AppendMenuW(ram_menu, MF_SEPARATOR, 0, null());
            append_item(ram_menu, CMD_RAM_OPEN_APP, "Mở ứng dụng WinCleanRS.exe", false);
            append_item(
                ram_menu,
                CMD_RAM_TASKMGR,
                "Quản lý tác vụ (Task Manager)",
                false,
            );
            let title = to_wide("WinClean RS (Quét & Tối ưu RAM)");
            AppendMenuW(menu.0, MF_POPUP, ram_menu as usize, title.as_ptr());
        }

        // SPOTIISLAND (Media Island) submenu
        let isl_menu = CreatePopupMenu();
        if !isl_menu.is_null() {
            let isl = &cfg.media_island;
            append_item(
                isl_menu,
                CMD_ISLAND_TOGGLE_ENABLED,
                "Bật SPOTIISLAND (Thanh nhạc nổi)",
                isl.enabled,
            );
            AppendMenuW(isl_menu, MF_SEPARATOR, 0, null());
            append_item(
                isl_menu,
                CMD_ISLAND_PLACE_TOP,
                "Đặt trên đỉnh màn hình (Top Island)",
                isl.placement == MediaIslandPlacement::TopCenter,
            );
            append_item(
                isl_menu,
                CMD_ISLAND_PLACE_DOCK,
                "Đặt ngay kế bên Taskbar (Dock-Adjacent)",
                isl.placement == MediaIslandPlacement::DockAdjacent,
            );
            AppendMenuW(isl_menu, MF_SEPARATOR, 0, null());
            append_item(
                isl_menu,
                CMD_ISLAND_SIDE_RIGHT,
                "Vị trí kế bên Taskbar: Bên phải",
                isl.dock_side == MediaIslandSide::Right,
            );
            append_item(
                isl_menu,
                CMD_ISLAND_SIDE_LEFT,
                "Vị trí kế bên Taskbar: Bên trái",
                isl.dock_side == MediaIslandSide::Left,
            );
            AppendMenuW(isl_menu, MF_SEPARATOR, 0, null());
            append_item(
                isl_menu,
                CMD_ISLAND_TOGGLE_LYRICS,
                "Hiển thị lời bài hát đồng bộ (Lyrics)",
                isl.show_lyrics,
            );
            append_item(
                isl_menu,
                CMD_ISLAND_TOGGLE_TRANSLATE,
                "Dịch lời bài hát Tiếng Việt (A/文)",
                isl.translate_lyrics,
            );
            append_item(
                isl_menu,
                CMD_ISLAND_TOGGLE_AUTO_SPOTIFY,
                "Tự bật/tắt theo Spotify",
                isl.auto_show_with_spotify,
            );
            append_item(
                isl_menu,
                CMD_ISLAND_TOGGLE_HIDE_SPOTIFY,
                "Tự ẩn khi đang mở cửa sổ Spotify",
                isl.hide_when_spotify_visible,
            );
            append_item(
                isl_menu,
                CMD_ISLAND_TOGGLE_HIDE_FULLSCREEN,
                "Tự ẩn khi toàn màn hình (Fullscreen)",
                isl.hide_in_fullscreen,
            );
            AppendMenuW(isl_menu, MF_SEPARATOR, 0, null());
            append_item(
                isl_menu,
                CMD_ISLAND_REPAIR_SPICETIFY,
                "Cài / Sửa kết nối Spicetify Bridge",
                false,
            );
            append_item(
                isl_menu,
                CMD_ISLAND_INSTALL_SPICETIFY,
                "Mở trình cài đặt Spicetify CLI...",
                false,
            );
            append_item(
                isl_menu,
                CMD_ISLAND_FOCUS_SPOTIFY,
                "Mở / Đưa Spotify lên trước",
                false,
            );
            let title = to_wide("SPOTIISLAND (Trình phát nhạc)");
            AppendMenuW(menu.0, MF_POPUP, isl_menu as usize, title.as_ptr());
        }

        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        if !running_from_canonical_install {
            append_item(
                menu.0,
                CMD_INSTALL_CANONICAL,
                "Cài đặt cố định vào hệ thống (Khuyên dùng)",
                false,
            );
        }
        append_item(
            menu.0,
            CMD_TOGGLE_STARTUP,
            "Khởi chạy cùng Windows",
            startup_enabled,
        );
        append_item(
            menu.0,
            CMD_OPEN_WIN_TASKBAR_SETTINGS,
            "Cài đặt Taskbar Windows...",
            false,
        );
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(menu.0, CMD_OPEN_CONFIG, "Mở config.json", false);
        append_item(menu.0, CMD_RELOAD_CONFIG, "Tải lại cấu hình", false);
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(menu.0, CMD_EXIT, "Thoát FloatDock", false);

        track_menu(hwnd, menu.0)
    }
}

pub fn show_app_context_menu(
    hwnd: HWND,
    pinned: bool,
    window_titles: &[(isize, String)],
) -> Option<u32> {
    unsafe {
        let menu = OwnedHmenu(CreatePopupMenu());
        if menu.0.is_null() {
            return None;
        }
        let is_running = !window_titles.is_empty();

        if window_titles.len() >= 2 {
            for (idx, (_, title)) in window_titles.iter().take(6).enumerate() {
                let short: String = title.chars().take(42).collect();
                append_item(menu.0, CMD_ITEM_FOCUS_WINDOW_BASE + idx as u32, &short, false);
            }
            AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        } else {
            append_item(
                menu.0,
                CMD_ITEM_ACTIVATE_OR_LAUNCH,
                if is_running {
                    "Mở / Thu nhỏ"
                } else {
                    "Khởi chạy"
                },
                false,
            );
        }

        if is_running {
            append_item(menu.0, CMD_ITEM_NEW_WINDOW, "Cửa sổ mới", false);
        }
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(
            menu.0,
            CMD_ITEM_TOGGLE_PIN,
            if pinned {
                "Bỏ ghim khỏi Dock"
            } else {
                "Ghim lên Dock"
            },
            false,
        );
        if is_running {
            AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
            append_item(menu.0, CMD_ITEM_CLOSE_WINDOWS, "Đóng cửa sổ", false);
        }

        track_menu(hwnd, menu.0)
    }
}

pub fn show_start_context_menu(hwnd: HWND) -> Option<u32> {
    unsafe {
        let menu = OwnedHmenu(CreatePopupMenu());
        if menu.0.is_null() {
            return None;
        }
        append_item(menu.0, CMD_START_OPEN, "Mở Start Menu", false);
        append_item(
            menu.0,
            CMD_START_QUICK_SETTINGS,
            "Quick Settings (Win+A)",
            false,
        );
        append_item(menu.0, CMD_START_WIN_SETTINGS, "Cài đặt Windows", false);
        append_item(menu.0, CMD_START_TASKMGR, "Task Manager", false);
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(menu.0, CMD_START_LOCK, "Khóa máy", false);
        track_menu(hwnd, menu.0)
    }
}

pub fn show_bluetooth_context_menu(hwnd: HWND) -> Option<u32> {
    unsafe {
        let menu = OwnedHmenu(CreatePopupMenu());
        if menu.0.is_null() {
            return None;
        }
        append_item(menu.0, CMD_BT_SETTINGS, "Cài đặt Bluetooth", false);
        append_item(
            menu.0,
            CMD_BT_QUICK_SETTINGS,
            "Quick Settings (Win+A)",
            false,
        );
        append_item(
            menu.0,
            CMD_BT_CAST,
            "Kết nối âm thanh / Chiếu màn hình (Win+K)",
            false,
        );
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(menu.0, CMD_BT_WIFI, "Cài đặt Wi-Fi", false);
        append_item(menu.0, CMD_BT_SOUND, "Cài đặt Âm thanh", false);
        track_menu(hwnd, menu.0)
    }
}

pub fn show_volume_context_menu(
    hwnd: HWND,
    snapshot: &AudioSnapshot,
    devices: &[AudioOutputDevice],
) -> Option<u32> {
    unsafe {
        let menu = OwnedHmenu(CreatePopupMenu());
        if menu.0.is_null() {
            return None;
        }

        let hdr = if !snapshot.available {
            "Âm thanh: Không có thiết bị đầu ra".to_string()
        } else if snapshot.muted {
            format!("Âm lượng: Đang tắt tiếng ({}%)", snapshot.volume_pct.min(100))
        } else {
            format!("Âm lượng hiện tại: {}%", snapshot.volume_pct.min(100))
        };
        append_disabled_header(menu.0, &hdr);

        if !devices.is_empty() {
            AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
            append_disabled_header(menu.0, "Thiết bị phát âm thanh đang dùng:");
            for (idx, dev) in devices.iter().take(16).enumerate() {
                let short_name: String = dev.name.chars().take(48).collect();
                append_item(
                    menu.0,
                    CMD_AUDIO_DEVICE_BASE + idx as u32,
                    &short_name,
                    dev.is_default,
                );
            }
        }

        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(
            menu.0,
            CMD_VOL_MUTE_TOGGLE,
            if snapshot.muted {
                "Bật lại âm thanh (Unmute)"
            } else {
                "Tắt tiếng ngay (Mute - Chuột giữa)"
            },
            snapshot.muted,
        );
        append_item(menu.0, CMD_VOL_INC_10, "Tăng âm lượng (+10%)", false);
        append_item(menu.0, CMD_VOL_DEC_10, "Giảm âm lượng (-10%)", false);

        // Quick volume presets submenu
        let preset_menu = CreatePopupMenu();
        if !preset_menu.is_null() {
            let cur = snapshot.volume_pct.min(100);
            append_item(preset_menu, CMD_VOL_SET_100, "100% (Tối đa)", !snapshot.muted && cur == 100);
            append_item(preset_menu, CMD_VOL_SET_75, "75% (Rõ ràng)", !snapshot.muted && cur == 75);
            append_item(preset_menu, CMD_VOL_SET_50, "50% (Cân bằng)", !snapshot.muted && cur == 50);
            append_item(preset_menu, CMD_VOL_SET_25, "25% (Nhỏ nhẹ)", !snapshot.muted && cur == 25);
            let title = to_wide("Mức âm lượng nhanh");
            AppendMenuW(menu.0, MF_POPUP, preset_menu as usize, title.as_ptr());
        }

        // Media transport controls submenu
        let media_menu = CreatePopupMenu();
        if !media_menu.is_null() {
            append_item(media_menu, CMD_VOL_MEDIA_PLAY_PAUSE, "Phát / Tạm dừng (Play / Pause)", false);
            append_item(media_menu, CMD_VOL_MEDIA_NEXT, "Bài tiếp theo (Next Track)", false);
            append_item(media_menu, CMD_VOL_MEDIA_PREV, "Bài trước đó (Previous Track)", false);
            let title = to_wide("Điều khiển Nhạc / Media");
            AppendMenuW(menu.0, MF_POPUP, media_menu as usize, title.as_ptr());
        }

        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(menu.0, CMD_VOL_FLYOUT, "Bảng chọn âm thanh Windows", false);
        append_item(menu.0, CMD_VOL_MIXER, "Bộ trộn âm lượng từng ứng dụng (Volume Mixer)", false);
        append_item(menu.0, CMD_VOL_SETTINGS, "Cài đặt Âm thanh hệ thống...", false);
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(menu.0, CMD_VOL_HIDE_ICON, "Ẩn nút Âm thanh khỏi Dock", false);

        track_menu(hwnd, menu.0)
    }
}

pub fn show_system_utility_context_menu(hwnd: HWND, sys: &SystemSnapshot) -> Option<u32> {
    unsafe {
        let menu = OwnedHmenu(CreatePopupMenu());
        if menu.0.is_null() {
            return None;
        }

        let stats_hdr = if sys.has_battery {
            let st = if sys.is_charging { "Đang sạc" } else { "Pin" };
            format!(
                "{}: {}% • CPU {}% • RAM {}% ({:.1}/{:.1} GB)",
                st,
                sys.battery_pct.min(100),
                sys.cpu_pct.min(100),
                sys.ram_pct.min(100),
                sys.ram_used_gb,
                sys.ram_total_gb
            )
        } else {
            format!(
                "CPU {}% • RAM {}% ({:.1}/{:.1} GB)",
                sys.cpu_pct.min(100),
                sys.ram_pct.min(100),
                sys.ram_used_gb,
                sys.ram_total_gb
            )
        };
        append_disabled_header(menu.0, &stats_hdr);
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());

        append_item(menu.0, CMD_SYS_SNIP, "Chụp màn hình nhanh (Win+Shift+S)", false);
        append_item(menu.0, CMD_SYS_CLIPBOARD, "Lịch sử Clipboard (Win+V)", false);
        append_item(menu.0, CMD_SYS_PROJECT, "Chế độ nhiều màn hình (Win+P)", false);
        append_item(menu.0, CMD_SYS_QUICK_SETTINGS, "Trung tâm điều khiển nhanh (Win+A)", false);
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(menu.0, CMD_SYS_DISPLAY_SETTINGS, "Cài đặt Màn hình & Độ sáng", false);
        append_item(menu.0, CMD_SYS_NIGHT_LIGHT, "Chế độ Ánh sáng ban đêm (Night Light)", false);
        append_item(menu.0, CMD_SYS_POWER_SETTINGS, "Cài đặt Nguồn điện & Pin", false);
        append_item(menu.0, CMD_SYS_STORAGE_SETTINGS, "Dung lượng ổ đĩa (Storage)", false);
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(menu.0, CMD_SYS_TASKMGR, "Quản lý tác vụ (Task Manager)", false);
        append_item(menu.0, CMD_SYS_LOCK, "Khóa máy ngay (Lock PC)", false);
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(menu.0, CMD_SYS_HIDE_ICON, "Ẩn tiện ích Hệ thống khỏi Dock", false);

        track_menu(hwnd, menu.0)
    }
}

pub fn show_screenshot_context_menu(hwnd: HWND) -> Option<u32> {
    unsafe {
        let menu = OwnedHmenu(CreatePopupMenu());
        if menu.0.is_null() {
            return None;
        }
        append_item(menu.0, CMD_SHOT_SNIP, "Chụp vùng màn hình (Win+Shift+S)", false);
        append_item(menu.0, CMD_SHOT_CLIPBOARD, "Mở lịch sử Clipboard (Win+V)", false);
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(menu.0, CMD_SHOT_HIDE_ICON, "Ẩn nút Chụp màn hình khỏi Dock", false);
        track_menu(hwnd, menu.0)
    }
}

pub fn show_taskbar_toggle_context_menu(
    hwnd: HWND,
    windows_taskbar_visible: bool,
    hide_all_monitors: bool,
) -> Option<u32> {
    unsafe {
        let menu = OwnedHmenu(CreatePopupMenu());
        if menu.0.is_null() {
            return None;
        }
        append_item(
            menu.0,
            CMD_TB_TOGGLE_NOW,
            if windows_taskbar_visible {
                "Ẩn Taskbar Windows ngay"
            } else {
                "Hiện lại Taskbar Windows"
            },
            false,
        );
        append_item(
            menu.0,
            CMD_TB_TOGGLE_ALL_MON,
            "Ẩn trên tất cả màn hình",
            hide_all_monitors,
        );
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(
            menu.0,
            CMD_TB_OPEN_SETTINGS,
            "Cài đặt Taskbar Windows...",
            false,
        );
        track_menu(hwnd, menu.0)
    }
}

pub fn show_weather_context_menu(hwnd: HWND) -> Option<u32> {
    unsafe {
        let menu = OwnedHmenu(CreatePopupMenu());
        if menu.0.is_null() {
            return None;
        }
        append_item(menu.0, CMD_WEATHER_REFRESH_NOW, "Cập nhật thời tiết", false);
        append_item(menu.0, CMD_WEATHER_OPEN_APP, "Mở ứng dụng Thời tiết", false);
        track_menu(hwnd, menu.0)
    }
}

pub fn show_clock_context_menu(hwnd: HWND) -> Option<u32> {
    unsafe {
        let menu = OwnedHmenu(CreatePopupMenu());
        if menu.0.is_null() {
            return None;
        }
        append_item(
            menu.0,
            CMD_CLOCK_CALENDAR,
            "Lịch & Thông báo (Win+N)",
            false,
        );
        append_item(menu.0, CMD_CLOCK_SETTINGS, "Cài đặt Ngày & Giờ", false);
        track_menu(hwnd, menu.0)
    }
}

pub fn show_utility_open_menu(hwnd: HWND, label: &str) -> Option<u32> {
    unsafe {
        let menu = OwnedHmenu(CreatePopupMenu());
        if menu.0.is_null() {
            return None;
        }
        append_item(menu.0, CMD_ITEM_ACTIVATE_OR_LAUNCH, label, false);
        track_menu(hwnd, menu.0)
    }
}

pub fn show_wifi_context_menu(hwnd: HWND) -> Option<u32> {
    unsafe {
        let menu = OwnedHmenu(CreatePopupMenu());
        if menu.0.is_null() {
            return None;
        }
        append_item(menu.0, CMD_WIFI_FLYOUT, "Chọn mạng Wi-Fi nhanh", false);
        append_item(menu.0, CMD_WIFI_SETTINGS, "Cài đặt Wi-Fi (Settings)", false);
        append_item(
            menu.0,
            CMD_WIFI_QUICK_SETTINGS,
            "Quick Settings (Win+A)",
            false,
        );
        append_item(
            menu.0,
            CMD_WIFI_NETWORK_SETTINGS,
            "Cài đặt Mạng & Internet",
            false,
        );
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(menu.0, CMD_WIFI_HIDE_ICON, "Ẩn nút Wi-Fi khỏi Dock", false);
        track_menu(hwnd, menu.0)
    }
}

pub fn show_recycle_bin_context_menu(hwnd: HWND) -> Option<u32> {
    unsafe {
        let menu = OwnedHmenu(CreatePopupMenu());
        if menu.0.is_null() {
            return None;
        }
        append_item(menu.0, CMD_TRASH_OPEN, "Mở Thùng rác (Recycle Bin)", false);
        append_item(menu.0, CMD_TRASH_EMPTY, "Dọn sạch Thùng rác...", false);
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(
            menu.0,
            CMD_TRASH_HIDE_ICON,
            "Ẩn Thùng rác khỏi Dock",
            false,
        );
        track_menu(hwnd, menu.0)
    }
}

pub fn show_island_context_menu(
    hwnd: HWND,
    cfg: &MediaIslandConfig,
    media: &MediaSnapshot,
) -> Option<u32> {
    unsafe {
        let menu = OwnedHmenu(CreatePopupMenu());
        if menu.0.is_null() {
            return None;
        }

        let header = if media.has_track() {
            let title: String = media.title.chars().take(34).collect();
            let artist: String = media.artist.chars().take(24).collect();
            if artist.is_empty() {
                format!("SPOTIISLAND • {title}")
            } else {
                format!("{title} — {artist}")
            }
        } else if media.connected {
            let src = if media.source_label.is_empty() {
                "Spotify"
            } else {
                media.source_label.as_str()
            };
            format!("SPOTIISLAND • Đã kết nối ({src})")
        } else {
            "SPOTIISLAND • Đang chờ Spotify / Media".to_string()
        };
        append_disabled_header(menu.0, &header);
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());

        append_item(
            menu.0,
            CMD_ISLAND_PLACE_TOP,
            "Chuyển lên đỉnh màn hình (Top Island)",
            cfg.placement == MediaIslandPlacement::TopCenter,
        );
        append_item(
            menu.0,
            CMD_ISLAND_PLACE_DOCK,
            "Đặt ngay kế bên Taskbar (Dock-Adjacent)",
            cfg.placement == MediaIslandPlacement::DockAdjacent,
        );
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(
            menu.0,
            CMD_ISLAND_SIDE_RIGHT,
            "Kế bên Taskbar: Bên phải",
            cfg.dock_side == MediaIslandSide::Right,
        );
        append_item(
            menu.0,
            CMD_ISLAND_SIDE_LEFT,
            "Kế bên Taskbar: Bên trái",
            cfg.dock_side == MediaIslandSide::Left,
        );
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(
            menu.0,
            CMD_ISLAND_TOGGLE_LYRICS,
            "Hiển thị lời bài hát đồng bộ (Lyrics)",
            cfg.show_lyrics,
        );
        append_item(
            menu.0,
            CMD_ISLAND_TOGGLE_TRANSLATE,
            "Dịch lời bài hát Tiếng Việt (A/文)",
            cfg.translate_lyrics,
        );
        append_item(
            menu.0,
            CMD_ISLAND_TOGGLE_AUTO_SPOTIFY,
            "Tự bật/tắt theo Spotify",
            cfg.auto_show_with_spotify,
        );
        append_item(
            menu.0,
            CMD_ISLAND_TOGGLE_HIDE_SPOTIFY,
            "Tự ẩn khi mở Spotify",
            cfg.hide_when_spotify_visible,
        );
        append_item(
            menu.0,
            CMD_ISLAND_TOGGLE_HIDE_FULLSCREEN,
            "Tự ẩn khi toàn màn hình (Fullscreen)",
            cfg.hide_in_fullscreen,
        );
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(
            menu.0,
            CMD_ISLAND_REPAIR_SPICETIFY,
            "Cài / Sửa kết nối Spicetify Bridge",
            false,
        );
        append_item(
            menu.0,
            CMD_ISLAND_INSTALL_SPICETIFY,
            "Mở trình cài đặt Spicetify CLI...",
            false,
        );
        append_item(
            menu.0,
            CMD_ISLAND_FOCUS_SPOTIFY,
            "Mở / Đưa Spotify lên trước",
            false,
        );
        append_item(
            menu.0,
            CMD_ISLAND_TOGGLE_ENABLED,
            "Ẩn SPOTIISLAND",
            false,
        );

        track_menu(hwnd, menu.0)
    }
}

pub fn show_ram_cleaner_context_menu(
    hwnd: HWND,
    cfg: &RamCleanerConfig,
    snap: &RamCleanerSnapshot,
) -> Option<u32> {
    unsafe {
        let menu = OwnedHmenu(CreatePopupMenu());
        if menu.0.is_null() {
            return None;
        }

        const GB: f64 = 1024.0 * 1024.0 * 1024.0;
        const MB: f64 = 1024.0 * 1024.0;
        let hdr = if snap.total_bytes > 0 {
            let used_gb = snap.used_bytes as f64 / GB;
            let total_gb = snap.total_bytes as f64 / GB;
            format!(
                "RAM {}% ({used_gb:.1}/{total_gb:.1} GB) • Đã chặn: {}",
                snap.usage_pct.min(100),
                snap.blocked_apps_count
            )
        } else {
            format!(
                "RAM {}% • Đã chặn: {}",
                snap.usage_pct.min(100),
                snap.blocked_apps_count
            )
        };
        append_disabled_header(menu.0, &hdr);

        if let Some(report) = &snap.last_report {
            let freed_mb = report.freed_bytes as f64 / MB;
            let freed_str = if freed_mb >= 1024.0 {
                format!("{:.1} GB", freed_mb / 1024.0)
            } else {
                format!("{} MB", freed_mb.round() as u64)
            };
            let sub = format!(
                "Lần dọn gần nhất: -{freed_str} ({} trim, {} tắt)",
                report.trimmed_processes, report.killed_processes
            );
            append_disabled_header(menu.0, &sub);
        }

        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(
            menu.0,
            CMD_RAM_QUICK_OPTIMIZE,
            "Quét & Tối ưu RAM ngay (EmptyWorkingSet)",
            false,
        );
        append_item(
            menu.0,
            CMD_RAM_DEEP_OPTIMIZE,
            "Tối ưu sâu & Đóng app ngầm ngốn RAM",
            false,
        );
        append_item(
            menu.0,
            CMD_RAM_SCAN_ONLY,
            "Quét phân tích lại tiến trình",
            false,
        );

        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());

        // Top 8 process groups submenu
        let top_menu = CreatePopupMenu();
        if !top_menu.is_null() {
            if snap.groups.is_empty() {
                append_disabled_header(top_menu, "Đang quét danh sách tiến trình...");
            } else {
                for (idx, group) in snap.groups.iter().take(8).enumerate() {
                    let mb = (group.ram_bytes as f64 / MB).round() as u64;
                    let verdict_tag = match group.verdict {
                        ProcessVerdict::RecommendedKill => "Nên dọn",
                        ProcessVerdict::BackgroundOptional => "Chạy ngầm",
                        ProcessVerdict::ActiveInUse => "Đang dùng",
                        ProcessVerdict::SystemProtected => "Hệ thống",
                    };
                    let blocked_tag = if group.is_blocked { " • Đã chặn" } else { "" };
                    let short_name: String = group.display_name.chars().take(26).collect();
                    let label = format!("{short_name} — {mb} MB [{verdict_tag}{blocked_tag}]");

                    let grp_menu = CreatePopupMenu();
                    if !grp_menu.is_null() {
                        let is_protected = group.verdict == ProcessVerdict::SystemProtected;
                        let block_allowed = can_block_group(group);
                        append_item_enabled(
                            grp_menu,
                            CMD_RAM_KILL_BASE + idx as u32,
                            "Đóng ngay",
                            false,
                            !is_protected,
                        );
                        let block_label = if group.is_blocked {
                            "Bỏ chặn chạy ngầm (WinCleanRS)"
                        } else {
                            "Chặn chạy ngầm (WinCleanRS 3-lớp)"
                        };
                        append_item_enabled(
                            grp_menu,
                            CMD_RAM_BLOCK_BASE + idx as u32,
                            block_label,
                            group.is_blocked,
                            block_allowed || group.is_blocked,
                        );
                        let w_label = to_wide(&label);
                        AppendMenuW(top_menu, MF_POPUP, grp_menu as usize, w_label.as_ptr());
                    }
                }
            }
            let title = to_wide("Top 8 tiến trình ngốn RAM");
            AppendMenuW(menu.0, MF_POPUP, top_menu as usize, title.as_ptr());
        }

        // Auto-trim threshold submenu
        let auto_menu = CreatePopupMenu();
        if !auto_menu.is_null() {
            append_item(
                auto_menu,
                CMD_RAM_AUTO_OFF,
                "Tắt",
                cfg.auto_trim_threshold_pct == 0,
            );
            append_item(
                auto_menu,
                CMD_RAM_AUTO_80,
                "80%",
                cfg.auto_trim_threshold_pct == 80,
            );
            append_item(
                auto_menu,
                CMD_RAM_AUTO_85,
                "85%",
                cfg.auto_trim_threshold_pct == 85,
            );
            append_item(
                auto_menu,
                CMD_RAM_AUTO_90,
                "90%",
                cfg.auto_trim_threshold_pct == 90,
            );
            let title = to_wide("Tự động tối ưu khi RAM vượt");
            AppendMenuW(menu.0, MF_POPUP, auto_menu as usize, title.as_ptr());
        }

        append_item(
            menu.0,
            CMD_RAM_TOGGLE_BLOCKER,
            "Đồng bộ chặn app ngầm (blocked_apps.json)",
            cfg.enforce_blocked_apps,
        );

        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(menu.0, CMD_RAM_OPEN_APP, "Mở ứng dụng WinCleanRS.exe", false);
        append_item(
            menu.0,
            CMD_RAM_TASKMGR,
            "Quản lý tác vụ (Task Manager)",
            false,
        );
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        append_item(
            menu.0,
            CMD_RAM_HIDE_ICON,
            "Ẩn nút Tối ưu RAM khỏi Dock",
            false,
        );

        track_menu(hwnd, menu.0)
    }
}

fn create_tray_hicon() -> OwnedHicon {
    let size = 32usize;
    let mut pixels = vec![0u32; size * size];

    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;

            let qx = (fx - 16.0).abs() - 13.5 + 6.5;
            let qy = (fy - 16.0).abs() - 13.5 + 6.5;
            let sdf = (qx.max(0.0).hypot(qy.max(0.0))) + qx.max(qy).min(0.0) - 6.5;
            let cov = (0.5 - sdf).clamp(0.0, 1.0);
            if cov > 0.0 {
                let ty = (fy / 32.0).clamp(0.0, 1.0);
                let r = (36.0 + (18.0 - 36.0) * ty) as u8;
                let g = (48.0 + (24.0 - 48.0) * ty) as u8;
                let b = (78.0 + (42.0 - 78.0) * ty) as u8;
                let a = (cov * 255.0) as u8;
                pixels[y * size + x] = premul_bgra(r, g, b, a);
            }

            let pill = RectF::new(4.0, 18.0, 24.0, 8.0);
            let pqx = (fx - pill.center_x()).abs() - pill.w * 0.5 + 3.5;
            let pqy = (fy - pill.center_y()).abs() - pill.h * 0.5 + 3.5;
            let psdf = pqx.max(0.0).hypot(pqy.max(0.0)) + pqx.max(pqy).min(0.0) - 3.5;
            let pcov = (0.5 - psdf).clamp(0.0, 1.0);
            if pcov > 0.0 {
                let pa = (pcov * 220.0) as u8;
                pixels[y * size + x] =
                    blend_over_premul(pixels[y * size + x], premul_bgra(235, 242, 255, pa));
            }

            let dots = [
                (9.5_f32, 19.5_f32, (64u8, 156u8, 255u8)),
                (16.0_f32, 18.5_f32, (52u8, 211u8, 153u8)),
                (22.5_f32, 19.5_f32, (251u8, 146u8, 60u8)),
            ];
            for (cx, cy, (dr, dg, db)) in dots {
                let d = (fx - cx).hypot(fy - cy) - 2.4;
                let dcov = (0.5 - d).clamp(0.0, 1.0);
                if dcov > 0.0 {
                    let da = (dcov * 255.0) as u8;
                    pixels[y * size + x] =
                        blend_over_premul(pixels[y * size + x], premul_bgra(dr, dg, db, da));
                }
            }
        }
    }

    unsafe {
        let screen_dc = OwnedScreenDc(GetDC(null_mut()));
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = size as i32;
        bmi.bmiHeader.biHeight = -(size as i32);
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits_ptr: *mut core::ffi::c_void = null_mut();
        let hbm_color = OwnedHbitmap(CreateDIBSection(
            screen_dc.0,
            &bmi,
            DIB_RGB_COLORS,
            &mut bits_ptr,
            null_mut(),
            0,
        ));
        if hbm_color.0.is_null() || bits_ptr.is_null() {
            return OwnedHicon(null_mut());
        }
        copy_nonoverlapping(pixels.as_ptr(), bits_ptr as *mut u32, pixels.len());

        let hbm_mask = OwnedHbitmap(CreateBitmap(size as i32, size as i32, 1, 1, null()));
        let ii = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask.0,
            hbmColor: hbm_color.0,
        };
        OwnedHicon(CreateIconIndirect(&ii))
    }
}
