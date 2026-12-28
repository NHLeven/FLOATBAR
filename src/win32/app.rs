use crate::config::{
    config_file_path, load_or_create_config, same_windows_exe_path, save_config, AutoHideMode,
    DockConfig, PinnedApp, TaskbarMode, ThemeMode,
};
use crate::layout::{ComputedLayout, DockAnimator, RectF};
use crate::model::{
    canonical_app_key, merge_dock_items, normalize_app_key, pinned_app_key,
    stabilize_running_groups, AudioSnapshot, AudioVolumeLevel, DockItem, DockItemKind, IconImage,
    MergeOptions, SystemSnapshot, UtilIconSet,
};
use crate::renderer::{render_dock_frame, ThemePalette};
use crate::weather::{ClockSnapshot, WeatherCondition, WeatherInfo, WeatherUnit};
use crate::win32::audio::{
    adjust_master_volume_delta, enumerate_audio_output_devices, media_next_track,
    media_play_pause, media_prev_track, open_volume_flyout, open_volume_mixer,
    query_audio_snapshot, set_default_audio_output_device, set_master_volume_pct,
    toggle_master_mute, AudioEndpointWatcher, AudioOutputDevice, WM_APP_AUDIO_CHANGED,
};
use crate::win32::dpi::{enable_per_monitor_v2_dpi, select_monitor, MonitorInfo};
use crate::win32::icons::{load_recycle_bin_icon, save_pinned_icon_to_disk, IconCache};
use crate::win32::preview::PreviewPopup;
use crate::win32::startup::{
    install_self_and_relaunch, is_running_from_canonical_install, is_startup_enabled,
    set_startup_enabled, sync_startup_path_if_enabled,
};
use crate::win32::system::{
    open_clipboard_history, open_display_settings, open_night_light_settings, open_power_settings,
    open_project_display, open_screen_snip, open_storage_settings, SystemTelemetryTracker,
};
use crate::win32::taskbar::{
    apply_taskbar_mode, enforce_hidden_taskbar_if_needed, install_panic_restore_hook,
    is_windows_taskbar_autohide, restore_taskbar_if_hidden,
};
use crate::win32::text::GdiPlusText;
use crate::win32::tray::{
    show_app_context_menu, show_bluetooth_context_menu, show_clock_context_menu,
    show_main_dock_menu, show_recycle_bin_context_menu, show_screenshot_context_menu,
    show_start_context_menu, show_system_utility_context_menu, show_taskbar_toggle_context_menu,
    show_utility_open_menu, show_volume_context_menu, show_weather_context_menu,
    show_wifi_context_menu, TrayManager, CMD_AUDIO_DEVICE_BASE, CMD_AUTOHIDE_ALWAYS,
    CMD_AUTOHIDE_NEVER, CMD_AUTOHIDE_SMART, CMD_BT_CAST, CMD_BT_QUICK_SETTINGS, CMD_BT_SETTINGS,
    CMD_BT_SOUND, CMD_BT_WIFI, CMD_CLOCK_CALENDAR, CMD_CLOCK_SETTINGS, CMD_EXIT,
    CMD_INSTALL_CANONICAL, CMD_ITEM_ACTIVATE_OR_LAUNCH, CMD_ITEM_CLOSE_WINDOWS,
    CMD_ITEM_FOCUS_WINDOW_BASE, CMD_ITEM_NEW_WINDOW, CMD_ITEM_TOGGLE_PIN, CMD_MONITOR_AUTO,
    CMD_MONITOR_BASE, CMD_OPACITY_0, CMD_OPACITY_100, CMD_OPACITY_20, CMD_OPACITY_40,
    CMD_OPACITY_60, CMD_OPACITY_75, CMD_OPACITY_90, CMD_OPACITY_DEC_10, CMD_OPACITY_INC_10,
    CMD_OPEN_CONFIG, CMD_OPEN_WIN_TASKBAR_SETTINGS, CMD_REFRESH_WEATHER, CMD_RELOAD_CONFIG,
    CMD_SHOT_CLIPBOARD, CMD_SHOT_HIDE_ICON, CMD_SHOT_SNIP, CMD_START_LOCK, CMD_START_OPEN,
    CMD_START_QUICK_SETTINGS, CMD_START_TASKMGR, CMD_START_WIN_SETTINGS, CMD_SYS_CLIPBOARD,
    CMD_SYS_DISPLAY_SETTINGS, CMD_SYS_HIDE_ICON, CMD_SYS_LOCK, CMD_SYS_NIGHT_LIGHT,
    CMD_SYS_POWER_SETTINGS, CMD_SYS_PROJECT, CMD_SYS_QUICK_SETTINGS, CMD_SYS_SNIP,
    CMD_SYS_STORAGE_SETTINGS, CMD_SYS_TASKMGR, CMD_TASKBAR_COEXIST, CMD_TASKBAR_HIDE,
    CMD_TASKBAR_HIDE_ALL, CMD_TASKBAR_RECLAIM_AREA, CMD_TB_OPEN_SETTINGS, CMD_TB_TOGGLE_ALL_MON,
    CMD_TB_TOGGLE_NOW, CMD_THEME_AUTO, CMD_THEME_DARK, CMD_THEME_LIGHT, CMD_TOGGLE_BLUETOOTH_BTN,
    CMD_TOGGLE_CLOCK_WIDGET, CMD_TOGGLE_DESKTOP_BTN, CMD_TOGGLE_HOVER_BULGE,
    CMD_TOGGLE_RECYCLE_BIN, CMD_TOGGLE_SCREENSHOT_BTN, CMD_TOGGLE_STARTUP, CMD_TOGGLE_START_BTN,
    CMD_TOGGLE_SYSTEM_BTN, CMD_TOGGLE_TASKBAR_BTN, CMD_TOGGLE_VOLUME_BTN,
    CMD_TOGGLE_WEATHER_WIDGET, CMD_TOGGLE_WIFI_BTN, CMD_TOGGLE_WINDOW_PREVIEWS, CMD_TRASH_EMPTY,
    CMD_TRASH_HIDE_ICON, CMD_TRASH_OPEN, CMD_VOL_DEC_10, CMD_VOL_FLYOUT, CMD_VOL_HIDE_ICON,
    CMD_VOL_INC_10, CMD_VOL_MEDIA_NEXT, CMD_VOL_MEDIA_PLAY_PAUSE, CMD_VOL_MEDIA_PREV,
    CMD_VOL_MIXER, CMD_VOL_MUTE_TOGGLE, CMD_VOL_SETTINGS, CMD_VOL_SET_100, CMD_VOL_SET_25,
    CMD_VOL_SET_50, CMD_VOL_SET_75, CMD_WEATHER_OPEN_APP, CMD_WEATHER_REFRESH_NOW,
    CMD_WEATHER_UNIT_C, CMD_WEATHER_UNIT_F, CMD_WIFI_FLYOUT, CMD_WIFI_HIDE_ICON,
    CMD_WIFI_NETWORK_SETTINGS, CMD_WIFI_QUICK_SETTINGS, CMD_WIFI_SETTINGS, WM_APP_TRAY,
};
use crate::win32::weather::{
    query_local_clock, spawn_weather_refresh, WM_APP_WEATHER_UPDATED,
};
use crate::win32::windows::{
    activate_or_toggle_app, close_app_windows, empty_recycle_bin, enumerate_running_apps,
    focus_specific_window, heal_pinned_app_target, is_foreground_overlapping_dock, launch_app,
    launch_app_entry, lock_workstation, open_bluetooth_settings, open_cast_connect,
    open_datetime_settings, open_network_settings, open_notification_calendar,
    open_quick_settings, open_recycle_bin, open_sound_settings, open_start_menu,
    open_task_manager, open_weather_app, open_wifi_flyout, open_wifi_settings,
    open_windows_settings, open_windows_taskbar_settings, toggle_show_desktop, WinEventWatcher,
    WM_APP_REFRESH_WINDOWS,
};
use crate::win32::{from_wide_slice, to_wide, OwnedHandle, OwnedHbitmap, OwnedHdc, OwnedScreenDc};
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows_sys::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, GetDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
};
use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, OpenProcess, QueryFullProcessImageNameW,
    SetProcessWorkingSetSize, WaitForSingleObject, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos,
    GetMessageW, GetWindowLongPtrW, GetWindowThreadProcessId, IsWindow, KillTimer, LoadCursorW,
    PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetTimer,
    SetWindowLongPtrW, SetWindowPos, TranslateMessage, UpdateLayeredWindow, CREATESTRUCTW,
    GWLP_USERDATA, HTCLIENT, HTTRANSPARENT, HWND_TOPMOST, IDC_ARROW, MSG, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, ULW_ALPHA, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_DROPFILES, WM_ENDSESSION, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCCREATE, WM_NCDESTROY, WM_NCHITTEST, WM_POWERBROADCAST,
    WM_QUERYENDSESSION, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

const TIMER_ANIMATION: usize = 1;
const TIMER_WATCHDOG: usize = 2;
const TIMER_DEBOUNCE_REFRESH: usize = 3;
const TIMER_TRIM_RAM: usize = 4;
const TIMER_CLOCK: usize = 5;
const TIMER_WEATHER_INITIAL: usize = 6;
const TIMER_WEATHER_POLL: usize = 7;
const TIMER_HOVER_PREVIEW: usize = 8;

fn lo_i16(lparam: isize) -> i32 {
    (lparam & 0xFFFF) as i16 as i32
}

fn hi_i16(lparam: isize) -> i32 {
    ((lparam >> 16) & 0xFFFF) as i16 as i32
}

struct LayeredSurface {
    mem_dc: OwnedHdc,
    _bmp: OwnedHbitmap,
    old_obj: *mut c_void,
    bits: *mut u32,
    width: u32,
    height: u32,
}

impl LayeredSurface {
    fn new(width: u32, height: u32) -> Option<Self> {
        let w = width.max(1);
        let h = height.max(1);
        unsafe {
            let screen_dc = OwnedScreenDc(GetDC(null_mut()));
            let mem_dc = OwnedHdc(CreateCompatibleDC(screen_dc.0));
            if mem_dc.0.is_null() {
                return None;
            }

            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w as i32;
            bmi.bmiHeader.biHeight = -(h as i32); // top-down DIB
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;

            let mut bits_ptr: *mut c_void = null_mut();
            let bmp = OwnedHbitmap(CreateDIBSection(
                screen_dc.0,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits_ptr,
                null_mut(),
                0,
            ));
            if bmp.0.is_null() || bits_ptr.is_null() {
                return None;
            }

            let old_obj = SelectObject(mem_dc.0, bmp.0 as _);
            Some(Self {
                mem_dc,
                _bmp: bmp,
                old_obj,
                bits: bits_ptr as *mut u32,
                width: w,
                height: h,
            })
        }
    }

    fn pixels_mut(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.width * self.height) as usize) }
    }

    fn present(&self, hwnd: HWND, win_x: i32, win_y: i32) {
        unsafe {
            let screen_dc = OwnedScreenDc(GetDC(null_mut()));
            let pt_dst = POINT { x: win_x, y: win_y };
            let size = SIZE {
                cx: self.width as i32,
                cy: self.height as i32,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                hwnd,
                screen_dc.0,
                &pt_dst,
                &size,
                self.mem_dc.0,
                &pt_src,
                0,
                &blend,
                ULW_ALPHA,
            );
        }
    }
}

impl Drop for LayeredSurface {
    fn drop(&mut self) {
        if !self.mem_dc.0.is_null() && !self.old_obj.is_null() {
            unsafe {
                SelectObject(self.mem_dc.0, self.old_obj);
            }
        }
    }
}

fn is_windows_light_theme() -> bool {
    unsafe {
        let mut hkey: HKEY = null_mut();
        let subkey =
            to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return false;
        }
        let val_name = to_wide("AppsUseLightTheme");
        let mut val: u32 = 0;
        let mut val_type: u32 = 0;
        let mut size: u32 = size_of::<u32>() as u32;
        let ok = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            null_mut(),
            &mut val_type,
            &mut val as *mut _ as *mut u8,
            &mut size,
        );
        RegCloseKey(hkey);
        ok == 0 && val_type == REG_DWORD && val != 0
    }
}

fn resolve_palette(mode: ThemeMode, background_opacity: u8) -> ThemePalette {
    let base = match mode {
        ThemeMode::Dark => ThemePalette::dark(),
        ThemeMode::Light => ThemePalette::light(),
        ThemeMode::Auto => {
            if is_windows_light_theme() {
                ThemePalette::light()
            } else {
                ThemePalette::dark()
            }
        }
    };
    base.with_opacity(background_opacity)
}

fn heal_all_pinned_apps(cfg: &mut DockConfig) -> bool {
    let mut any_changed = false;
    for p in &mut cfg.pinned_apps {
        if heal_pinned_app_target(p) {
            any_changed = true;
        }
    }
    any_changed
}

fn dock_reserved_height_px(cfg: &DockConfig, dpi_scale: f32) -> i32 {
    ((cfg.icon_size + cfg.bottom_margin + cfg.pill_padding_y * 1.5 + 10.0) * dpi_scale).round()
        as i32
}

struct DockApp {
    hwnd: HWND,
    cfg: DockConfig,
    palette: ThemePalette,
    monitor: MonitorInfo,
    monitors: Vec<MonitorInfo>,
    win_x: i32,
    win_y: i32,
    anchor_bottom: i32,
    canvas_w: u32,
    canvas_h: u32,
    surface: Option<LayeredSurface>,
    icon_cache: IconCache,
    pinned_icons: HashMap<String, Arc<IconImage>>,
    running_order: Vec<String>,
    window_orders: HashMap<String, Vec<isize>>,
    util_icons: UtilIconSet,
    audio_snapshot: AudioSnapshot,
    volume_icon_cache: (AudioVolumeLevel, Arc<IconImage>),
    last_audio_menu_devices: Vec<AudioOutputDevice>,
    system_tracker: SystemTelemetryTracker,
    system_snapshot: SystemSnapshot,
    system_icon_cache: ((bool, bool, u8), Arc<IconImage>),
    clock_tick_counter: u32,
    weather_shared: Arc<Mutex<WeatherInfo>>,
    weather_snapshot: WeatherInfo,
    weather_icon_cache: (WeatherCondition, Arc<IconImage>),
    clock_snapshot: ClockSnapshot,
    items: Vec<DockItem>,
    animator: DockAnimator,
    last_layout: Option<ComputedLayout>,
    last_frame: Instant,
    last_click_action: Option<(String, Instant, bool)>,
    tracking_mouse: bool,
    anim_timer_active: bool,
    watchdog_active: bool,
    hover_preview_candidate: Option<String>,
    hover_preview_timer_armed: bool,
    preview_leave_since: Option<Instant>,
    preview: Option<PreviewPopup>,
    taskbar_created_msg: u32,
    tray: Option<TrayManager>,
    _watcher: Option<WinEventWatcher>,
    _audio_watcher: Option<AudioEndpointWatcher>,
    text: GdiPlusText,
}

impl DockApp {
    fn new(
        mut cfg: DockConfig,
        monitor: MonitorInfo,
        monitors: Vec<MonitorInfo>,
        taskbar_created_msg: u32,
    ) -> Self {
        let text = GdiPlusText::new();
        if heal_all_pinned_apps(&mut cfg) {
            let _ = save_config(&cfg);
        }

        let (win_x, win_y, anchor_bottom, canvas_w, canvas_h) =
            Self::compute_window_bounds(&cfg, &monitor);
        let palette = resolve_palette(cfg.theme, cfg.background_opacity);

        let mut util_icons = UtilIconSet::default();
        util_icons.trash = load_recycle_bin_icon();

        let audio_snapshot = query_audio_snapshot();
        let audio_lvl = audio_snapshot.level();
        let volume_icon_cache = (
            audio_lvl,
            Arc::new(IconImage::volume_tile_icon(64, audio_lvl)),
        );

        let mut system_tracker = SystemTelemetryTracker::new();
        let system_snapshot = system_tracker.sample();
        let sys_pct = system_snapshot.primary_pct();
        let sys_bucket = (
            system_snapshot.has_battery,
            system_snapshot.is_charging,
            sys_pct / 5,
        );
        let system_icon_cache = (
            sys_bucket,
            Arc::new(IconImage::system_utility_tile_icon(
                64,
                system_snapshot.has_battery,
                system_snapshot.is_charging,
                sys_pct,
            )),
        );

        let weather_snapshot = WeatherInfo::loading();
        let weather_icon_cache = (
            weather_snapshot.condition,
            Arc::new(IconImage::weather_tile_icon(64, weather_snapshot.condition)),
        );
        let weather_shared = Arc::new(Mutex::new(weather_snapshot.clone()));
        let clock_snapshot = query_local_clock();

        let mut app = Self {
            hwnd: null_mut(),
            cfg,
            palette,
            monitor,
            monitors,
            win_x,
            win_y,
            anchor_bottom,
            canvas_w,
            canvas_h,
            surface: LayeredSurface::new(canvas_w, canvas_h),
            icon_cache: IconCache::new(),
            pinned_icons: HashMap::new(),
            running_order: Vec::new(),
            window_orders: HashMap::new(),
            util_icons,
            audio_snapshot,
            volume_icon_cache,
            last_audio_menu_devices: Vec::new(),
            system_tracker,
            system_snapshot,
            system_icon_cache,
            clock_tick_counter: 0,
            weather_shared,
            weather_snapshot,
            weather_icon_cache,
            clock_snapshot,
            items: Vec::new(),
            animator: DockAnimator::new(),
            last_layout: None,
            last_frame: Instant::now(),
            last_click_action: None,
            tracking_mouse: false,
            anim_timer_active: false,
            watchdog_active: false,
            hover_preview_candidate: None,
            hover_preview_timer_armed: false,
            preview_leave_since: None,
            preview: None,
            taskbar_created_msg,
            tray: None,
            _watcher: None,
            _audio_watcher: None,
            text,
        };
        app.reload_pinned_icons();
        app
    }

    fn ensure_volume_icon(&mut self) -> Arc<IconImage> {
        let lvl = self.audio_snapshot.level();
        if self.volume_icon_cache.0 != lvl {
            self.volume_icon_cache = (lvl, Arc::new(IconImage::volume_tile_icon(64, lvl)));
        }
        self.volume_icon_cache.1.clone()
    }

    fn ensure_system_icon(&mut self) -> Arc<IconImage> {
        let pct = self.system_snapshot.primary_pct();
        let key = (
            self.system_snapshot.has_battery,
            self.system_snapshot.is_charging,
            pct / 5,
        );
        if self.system_icon_cache.0 != key {
            self.system_icon_cache = (
                key,
                Arc::new(IconImage::system_utility_tile_icon(
                    64,
                    self.system_snapshot.has_battery,
                    self.system_snapshot.is_charging,
                    pct,
                )),
            );
        }
        self.system_icon_cache.1.clone()
    }

    /// Zero-EnumWindows fast path for real-time audio callbacks and mouse-wheel volume scrolling.
    fn sync_volume_item_in_place(&mut self) -> bool {
        let v_icon = self.ensure_volume_icon();
        let title = self.audio_snapshot.tooltip_text();
        let short_label = self.audio_snapshot.short_label();
        let volume_pct = self.audio_snapshot.volume_pct.min(100);
        let muted = self.audio_snapshot.muted;

        let mut updated = false;
        for it in &mut self.items {
            if it.id == "util:volume" {
                it.title = title;
                it.icon = Some(v_icon);
                it.kind = DockItemKind::Volume {
                    volume_pct,
                    muted,
                    short_label,
                };
                updated = true;
                break;
            }
        }
        updated
    }

    /// Zero-EnumWindows fast path for periodic CPU/RAM/Battery telemetry updates.
    fn sync_system_item_in_place(&mut self) -> bool {
        let s_icon = self.ensure_system_icon();
        let title = self.system_snapshot.tooltip_text();
        let short_label = self.system_snapshot.short_label();
        let has_battery = self.system_snapshot.has_battery;
        let is_charging = self.system_snapshot.is_charging;
        let pct = self.system_snapshot.primary_pct();

        let mut updated = false;
        for it in &mut self.items {
            if it.id == "util:system" {
                let changed = it.title != title
                    || !matches!(
                        &it.kind,
                        DockItemKind::SystemUtility {
                            short_label: prev_lbl,
                            has_battery: prev_bat,
                            is_charging: prev_chg,
                            pct: prev_pct,
                        } if prev_lbl == &short_label
                            && *prev_bat == has_battery
                            && *prev_chg == is_charging
                            && *prev_pct == pct
                    );
                it.title = title;
                it.icon = Some(s_icon);
                it.kind = DockItemKind::SystemUtility {
                    short_label,
                    has_battery,
                    is_charging,
                    pct,
                };
                updated = changed;
                break;
            }
        }
        updated
    }

    fn compute_window_bounds(
        cfg: &DockConfig,
        monitor: &MonitorInfo,
    ) -> (i32, i32, i32, u32, u32) {
        let dpi = monitor.dpi_scale;
        let anchor_bottom = if cfg.taskbar_mode == TaskbarMode::Coexist
            && !is_windows_taskbar_autohide()
            && monitor.work_rect.bottom < monitor.monitor_rect.bottom
        {
            monitor.work_rect.bottom
        } else {
            monitor.monitor_rect.bottom
        };

        let mon_w = monitor.width();
        let mon_h = monitor.height();
        let desired_w = (1600.0 * dpi).round() as i32;
        let canvas_w = mon_w.min(desired_w).max(320).min(mon_w) as u32;
        let canvas_h = (176.0 * dpi).round().max(120.0).min(mon_h as f32) as u32;

        let max_x = (monitor.monitor_rect.right - canvas_w as i32).max(monitor.monitor_rect.left);
        let win_x = (monitor.monitor_rect.left + (mon_w - canvas_w as i32) / 2)
            .clamp(monitor.monitor_rect.left, max_x);
        let win_y = anchor_bottom - canvas_h as i32;
        (win_x, win_y, anchor_bottom, canvas_w, canvas_h)
    }

    fn reload_pinned_icons(&mut self) {
        let previous = std::mem::take(&mut self.pinned_icons);
        for p in &self.cfg.pinned_apps {
            let ckey = pinned_app_key(p);
            let raw_key = normalize_app_key(&p.path);
            let resolved = self
                .icon_cache
                .get_or_extract_pinned(
                    &ckey,
                    &p.path,
                    p.icon_path.as_deref(),
                    p.aumid.as_deref(),
                )
                .or_else(|| previous.get(&ckey).cloned())
                .or_else(|| previous.get(&raw_key).cloned());
            if let Some(icon) = resolved {
                self.pinned_icons.insert(ckey, icon.clone());
                if !raw_key.is_empty() {
                    self.pinned_icons.entry(raw_key).or_insert(icon);
                }
            }
        }
    }

    fn refresh_items(&mut self) {
        let mut running = enumerate_running_apps(self.hwnd, &mut self.icon_cache);
        stabilize_running_groups(&mut running, &mut self.running_order, &mut self.window_orders);

        // Backfill pinned_icons, icon_cache, and persistent disk cache whenever a running app
        // resolves its real icon and matches a pinned app by canonical key OR AUMID.
        let mut newly_learned_aumid = false;
        for g in &running {
            for p in &mut self.cfg.pinned_apps {
                let pkey = pinned_app_key(p);
                let aumid_matches = match (p.aumid.as_deref(), g.aumid.as_deref()) {
                    (Some(pa), Some(ga)) => pa.eq_ignore_ascii_case(ga),
                    _ => false,
                };
                if pkey == g.key || aumid_matches {
                    if p.aumid.is_none() {
                        if let Some(ref ga) = g.aumid {
                            if ga.contains('!') {
                                p.aumid = Some(ga.clone());
                                newly_learned_aumid = true;
                            }
                        }
                    }
                    if let Some(ref icon) = g.icon {
                        let pkey_now = pinned_app_key(p);
                        if !self.pinned_icons.contains_key(&pkey_now) {
                            save_pinned_icon_to_disk(&pkey_now, icon);
                            self.icon_cache.insert(pkey_now.clone(), icon.clone());
                            self.pinned_icons.insert(pkey_now, icon.clone());
                        }
                        let raw_key = normalize_app_key(&p.path);
                        if !raw_key.is_empty() {
                            self.pinned_icons
                                .entry(raw_key)
                                .or_insert_with(|| icon.clone());
                        }
                    }
                }
            }
        }
        if newly_learned_aumid {
            let _ = save_config(&self.cfg);
        }

        let vol_icon = self.ensure_volume_icon();
        let sys_icon = self.ensure_system_icon();
        if self.weather_icon_cache.0 != self.weather_snapshot.condition {
            self.weather_icon_cache = (
                self.weather_snapshot.condition,
                Arc::new(IconImage::weather_tile_icon(
                    64,
                    self.weather_snapshot.condition,
                )),
            );
        }
        let opts = MergeOptions {
            show_start: self.cfg.show_start_button,
            show_wifi: self.cfg.show_wifi_button,
            show_bluetooth: self.cfg.show_bluetooth_button,
            show_volume: self.cfg.show_volume_button,
            audio: &self.audio_snapshot,
            volume_icon: Some(vol_icon),
            show_system_utility: self.cfg.show_system_utility_button,
            system: &self.system_snapshot,
            system_icon: Some(sys_icon),
            show_screenshot: self.cfg.show_screenshot_button,
            show_taskbar_toggle: self.cfg.show_taskbar_toggle_button,
            windows_taskbar_visible: self.cfg.taskbar_mode == TaskbarMode::Coexist,
            show_weather: self.cfg.show_weather_widget,
            weather: &self.weather_snapshot,
            weather_unit: self.cfg.weather_unit,
            weather_icon: Some(self.weather_icon_cache.1.clone()),
            show_clock: self.cfg.show_clock_widget,
            clock: &self.clock_snapshot,
            show_desktop: self.cfg.show_desktop_button,
            show_recycle_bin: self.cfg.show_recycle_bin,
            is_dark: self.palette.is_dark,
        };
        self.items = merge_dock_items(
            &self.cfg.pinned_apps,
            &running,
            &self.pinned_icons,
            &opts,
            &self.util_icons,
        );

        // Keep open preview popup synchronized if a window closed or changed title
        if let Some(open_key) = self
            .preview
            .as_ref()
            .and_then(|p| p.current_app_key())
            .map(|s| s.to_string())
        {
            let matching = self.items.iter().enumerate().find_map(|(idx, it)| {
                if let DockItemKind::App {
                    key, window_titles, ..
                } = &it.kind
                {
                    if key == &open_key && !window_titles.is_empty() {
                        return Some((idx, window_titles.clone(), it.icon.clone()));
                    }
                }
                None
            });
            if let Some((idx, wins, icon)) = matching {
                if let (Some(layout), Some(preview)) = (&self.last_layout, self.preview.as_mut()) {
                    let anchor_x = layout
                        .items
                        .get(idx)
                        .map(|ci| self.win_x as f32 + ci.rect.center_x())
                        .unwrap_or((self.win_x + self.canvas_w as i32 / 2) as f32);
                    let anchor_top = layout
                        .items
                        .get(idx)
                        .map(|ci| self.win_y as f32 + layout.pill_rect.y.min(ci.rect.y))
                        .unwrap_or(self.win_y as f32 + layout.pill_rect.y);
                    preview.show(
                        &open_key,
                        &wins,
                        icon,
                        anchor_x,
                        anchor_top,
                        &self.monitor,
                        self.palette,
                    );
                }
            } else {
                self.hide_preview_popup();
            }
        }
    }

    fn apply_taskbar_and_geometry(&mut self) {
        let (mon, list) = select_monitor(self.cfg.monitor_index, Some(self.hwnd));
        self.monitor = mon;
        self.monitors = list;

        let reserved_h = dock_reserved_height_px(&self.cfg, self.monitor.dpi_scale);
        apply_taskbar_mode(
            self.cfg.taskbar_mode,
            &self.monitor,
            self.cfg.hide_all_monitor_taskbars,
            self.cfg.auto_hide,
            reserved_h,
            self.cfg.reclaim_taskbar_work_area,
        );

        // Refresh monitor work rect after SPI_SETWORKAREA
        let (mon2, list2) = select_monitor(self.cfg.monitor_index, Some(self.hwnd));
        self.monitor = mon2;
        self.monitors = list2;
        self.update_geometry_and_surface();
    }

    fn update_geometry_and_surface(&mut self) {
        let (mon, list) = select_monitor(self.cfg.monitor_index, Some(self.hwnd));
        self.monitor = mon;
        self.monitors = list;

        let (wx, wy, ab, cw, ch) = Self::compute_window_bounds(&self.cfg, &self.monitor);
        let size_changed = cw != self.canvas_w || ch != self.canvas_h;
        self.win_x = wx;
        self.win_y = wy;
        self.anchor_bottom = ab;
        self.canvas_w = cw;
        self.canvas_h = ch;
        if size_changed || self.surface.is_none() {
            self.surface = LayeredSurface::new(cw, ch);
        }
        unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                self.win_x,
                self.win_y,
                self.canvas_w as i32,
                self.canvas_h as i32,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    fn render_and_present(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.001, 0.05);
        self.last_frame = now;

        let dpi = self.monitor.dpi_scale;
        let font_px = 12.5 * dpi;
        let cw = self.canvas_w as f32;
        let ch = self.canvas_h as f32;

        let text_ref = &self.text;
        let layout = self.animator.step_with_measure(
            dt,
            &self.items,
            &self.cfg,
            dpi,
            cw,
            ch,
            |label| text_ref.measure_tooltip_text(label, font_px),
        );

        if let Some(surface) = self.surface.as_mut() {
            let w = surface.width;
            let h = surface.height;
            let pixels = surface.pixels_mut();
            render_dock_frame(pixels, w, h, &layout, &self.items, &self.palette, dpi);

            // Render dynamic widget labels (Weather temp & Clock HH:MM / DD/MM)
            for ci in &layout.items {
                if ci.is_separator {
                    continue;
                }
                let Some(item) = self.items.get(ci.index) else {
                    continue;
                };
                match &item.kind {
                    DockItemKind::Volume { short_label, .. }
                    | DockItemKind::SystemUtility { short_label, .. } => {
                        let lbl_rect = RectF::new(
                            ci.rect.x + ci.rect.w * 0.04,
                            ci.rect.y + ci.rect.h * 0.50,
                            ci.rect.w * 0.92,
                            ci.rect.h * 0.40,
                        );
                        let px_sz = (ci.rect.h * 0.235).clamp(8.5, 19.0);
                        self.text.draw_widget_text(
                            pixels,
                            w,
                            h,
                            short_label,
                            lbl_rect,
                            px_sz,
                            true,
                            0xFFFF_FFFF,
                            165,
                        );
                    }
                    DockItemKind::Weather { short_temp, .. } => {
                        let temp_rect = RectF::new(
                            ci.rect.x + ci.rect.w * 0.04,
                            ci.rect.y + ci.rect.h * 0.48,
                            ci.rect.w * 0.92,
                            ci.rect.h * 0.44,
                        );
                        let px_sz = (ci.rect.h * 0.28).clamp(9.0, 22.0);
                        self.text.draw_widget_text(
                            pixels,
                            w,
                            h,
                            short_temp,
                            temp_rect,
                            px_sz,
                            true,
                            0xFFFF_FFFF,
                            155,
                        );
                    }
                    DockItemKind::Clock {
                        time_hhmm,
                        date_short,
                    } => {
                        let time_rect = RectF::new(
                            ci.rect.x + ci.rect.w * 0.05,
                            ci.rect.y + ci.rect.h * 0.14,
                            ci.rect.w * 0.90,
                            ci.rect.h * 0.42,
                        );
                        let date_rect = RectF::new(
                            ci.rect.x + ci.rect.w * 0.05,
                            ci.rect.y + ci.rect.h * 0.54,
                            ci.rect.w * 0.90,
                            ci.rect.h * 0.34,
                        );
                        let time_px = (ci.rect.h * 0.295).clamp(9.5, 22.0);
                        let date_px = (ci.rect.h * 0.205).clamp(8.0, 16.0);
                        let (time_col, date_col, shadow_a) = if self.palette.is_dark {
                            (0xFFF6_F9FE, 0xFFD2_DEF2, 120u8)
                        } else {
                            (0xFF14_1924, 0xFF47_546C, 0u8)
                        };
                        self.text.draw_widget_text(
                            pixels, w, h, time_hhmm, time_rect, time_px, true, time_col, shadow_a,
                        );
                        self.text.draw_widget_text(
                            pixels, w, h, date_short, date_rect, date_px, false, date_col, 0,
                        );
                    }
                    _ => {}
                }
            }

            if let Some(tip) = &layout.tooltip {
                if tip.alpha > 0.02 {
                    self.text.draw_tooltip_text(
                        pixels,
                        w,
                        h,
                        &tip.text,
                        tip.pill_rect,
                        font_px,
                        self.palette.tooltip_text_argb,
                        tip.alpha,
                    );
                }
            }
            surface.present(self.hwnd, self.win_x, self.win_y);
        }

        self.last_layout = Some(layout);
        self.update_hover_preview_tracking();
        self.sync_timers();
    }

    fn preview_is_visible(&self) -> bool {
        self.preview.as_ref().map(|p| p.is_visible()).unwrap_or(false)
    }

    fn disarm_hover_preview_timer(&mut self) {
        if self.hover_preview_timer_armed && !self.hwnd.is_null() {
            unsafe {
                KillTimer(self.hwnd, TIMER_HOVER_PREVIEW);
            }
        }
        self.hover_preview_timer_armed = false;
        self.hover_preview_candidate = None;
    }

    fn hide_preview_popup(&mut self) {
        self.disarm_hover_preview_timer();
        self.preview_leave_since = None;
        if let Some(preview) = self.preview.as_mut() {
            preview.hide();
        }
        self.animator.set_suppress_tooltip(false);
    }

    fn hovered_running_app_key(&self) -> Option<String> {
        let idx = self.animator.hovered_index()?;
        let item = self.items.get(idx)?;
        if let DockItemKind::App { key, hwnds, .. } = &item.kind {
            if !hwnds.is_empty() {
                return Some(key.clone());
            }
        }
        None
    }

    fn update_hover_preview_tracking(&mut self) {
        if !self.cfg.show_window_previews || self.animator.is_hidden() || self.hwnd.is_null() {
            self.disarm_hover_preview_timer();
            self.animator.set_suppress_tooltip(false);
            return;
        }

        let open_key = self
            .preview
            .as_ref()
            .and_then(|p| p.current_app_key())
            .map(|s| s.to_string());
        let hovered_key = self.hovered_running_app_key();

        if let Some(hkey) = hovered_key {
            if open_key.as_deref() == Some(hkey.as_str()) {
                self.disarm_hover_preview_timer();
                self.preview_leave_since = None;
                self.animator.set_suppress_tooltip(true);
            } else if self.hover_preview_candidate.as_deref() != Some(hkey.as_str()) {
                self.hover_preview_candidate = Some(hkey);
                self.hover_preview_timer_armed = true;
                unsafe {
                    SetTimer(
                        self.hwnd,
                        TIMER_HOVER_PREVIEW,
                        self.cfg.preview_hover_delay_ms,
                        None,
                    );
                }
            }
        } else {
            self.disarm_hover_preview_timer();
            if open_key.is_none() {
                self.animator.set_suppress_tooltip(false);
            }
        }
    }

    fn trigger_hover_preview_from_timer(&mut self) {
        self.hover_preview_timer_armed = false;
        if !self.hwnd.is_null() {
            unsafe {
                KillTimer(self.hwnd, TIMER_HOVER_PREVIEW);
            }
        }
        if !self.cfg.show_window_previews || self.animator.is_hidden() {
            return;
        }
        let Some(candidate_key) = self.hover_preview_candidate.clone() else {
            return;
        };

        // If cursor already moved up into an existing open preview popup, don't hijack it
        let mut cursor = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut cursor);
        }
        if let Some(preview) = &self.preview {
            if preview.is_visible()
                && preview.current_app_key() != Some(candidate_key.as_str())
                && self.hovered_running_app_key().as_deref() != Some(candidate_key.as_str())
                && preview.contains_or_bridges_cursor(cursor)
            {
                return;
            }
        }

        let Some(idx) = self.animator.hovered_index() else {
            return;
        };
        let Some(item) = self.items.get(idx) else {
            return;
        };
        let DockItemKind::App {
            key, window_titles, ..
        } = &item.kind
        else {
            return;
        };
        if key != &candidate_key || window_titles.is_empty() {
            return;
        }
        let Some(layout) = &self.last_layout else {
            return;
        };
        let Some(ci) = layout.items.get(idx) else {
            return;
        };

        let anchor_screen_x = self.win_x as f32 + ci.rect.center_x();
        let anchor_screen_top_y = self.win_y as f32 + layout.pill_rect.y.min(ci.rect.y);

        if let Some(preview) = self.preview.as_mut() {
            preview.show(
                key,
                window_titles,
                item.icon.clone(),
                anchor_screen_x,
                anchor_screen_top_y,
                &self.monitor,
                self.palette,
            );
            self.preview_leave_since = None;
            self.animator.set_suppress_tooltip(true);
            self.render_and_present();
        }
    }

    fn sync_timers(&mut self) {
        unsafe {
            if self.hwnd.is_null() {
                return;
            }
            let need_anim = self.animator.is_animating();
            if need_anim && !self.anim_timer_active {
                SetTimer(self.hwnd, TIMER_ANIMATION, 16, None);
                self.anim_timer_active = true;
            } else if !need_anim && self.anim_timer_active {
                KillTimer(self.hwnd, TIMER_ANIMATION);
                self.anim_timer_active = false;
            }

            let need_watchdog = self.cfg.auto_hide != AutoHideMode::Never
                || self.tracking_mouse
                || self.animator.is_hidden()
                || self.preview_is_visible()
                || self.cfg.taskbar_mode == TaskbarMode::HideTaskbar;
            if need_watchdog && !self.watchdog_active {
                SetTimer(self.hwnd, TIMER_WATCHDOG, 150, None);
                self.watchdog_active = true;
            } else if !need_watchdog && self.watchdog_active {
                KillTimer(self.hwnd, TIMER_WATCHDOG);
                self.watchdog_active = false;
            }

            SetTimer(self.hwnd, TIMER_TRIM_RAM, 30_000, None);
        }
    }

    fn evaluate_auto_hide(&mut self) {
        if self.cfg.taskbar_mode == TaskbarMode::HideTaskbar {
            enforce_hidden_taskbar_if_needed(&self.monitor, self.cfg.hide_all_monitor_taskbars);
        }

        let mut cursor = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut cursor);
        }
        let local_x = (cursor.x - self.win_x) as f32;
        let local_y = (cursor.y - self.win_y) as f32;

        if self.tracking_mouse {
            if let Some(layout) = &self.last_layout {
                if !layout.hit_test_interactive(local_x, local_y, self.canvas_h as f32) {
                    self.tracking_mouse = false;
                    self.animator.clear_cursor();
                    self.render_and_present();
                }
            }
        }

        let in_preview = self
            .preview
            .as_ref()
            .map(|p| p.contains_or_bridges_cursor(cursor))
            .unwrap_or(false);

        if self.preview_is_visible() {
            let same_dock_icon = match (
                self.preview.as_ref().and_then(|p| p.current_app_key()),
                self.hovered_running_app_key(),
            ) {
                (Some(open_k), Some(hov_k)) => open_k == hov_k.as_str(),
                _ => false,
            };
            if in_preview || same_dock_icon {
                self.preview_leave_since = None;
            } else {
                let since = *self.preview_leave_since.get_or_insert_with(Instant::now);
                if since.elapsed().as_millis() >= 180 {
                    self.hide_preview_popup();
                    self.render_and_present();
                }
            }
        }

        let in_wake_strip = cursor.x >= self.win_x
            && cursor.x <= self.win_x + self.canvas_w as i32
            && cursor.y >= self.anchor_bottom - (6.0 * self.monitor.dpi_scale).round() as i32
            && cursor.y <= self.anchor_bottom + 4;

        let in_pill = if let Some(layout) = &self.last_layout {
            !self.animator.is_hidden()
                && layout.hit_test_interactive(local_x, local_y, self.canvas_h as f32)
        } else {
            false
        };

        let should_hide = match self.cfg.auto_hide {
            AutoHideMode::Never => false,
            AutoHideMode::Always => !(in_wake_strip || in_pill || in_preview),
            AutoHideMode::Smart => {
                if in_wake_strip || in_pill || in_preview {
                    false
                } else {
                    let zone_h = ((self.cfg.icon_size + self.cfg.bottom_margin + 18.0)
                        * self.monitor.dpi_scale)
                        .round() as i32;
                    is_foreground_overlapping_dock(
                        self.hwnd,
                        &self.monitor,
                        self.anchor_bottom,
                        zone_h,
                    )
                }
            }
        };

        if should_hide != self.animator.is_hidden() {
            if should_hide {
                self.hide_preview_popup();
            }
            self.animator.set_hidden(should_hide);
            self.render_and_present();
        }
    }

    fn toggle_windows_taskbar(&mut self) {
        self.cfg.taskbar_mode = match self.cfg.taskbar_mode {
            TaskbarMode::Coexist => TaskbarMode::HideTaskbar,
            TaskbarMode::HideTaskbar => TaskbarMode::Coexist,
        };
        let _ = save_config(&self.cfg);
        self.apply_taskbar_and_geometry();
        self.refresh_items();
        self.evaluate_auto_hide();
        self.render_and_present();
    }

    fn trigger_weather_fetch(&self) {
        if !self.cfg.show_weather_widget || self.hwnd.is_null() {
            return;
        }
        spawn_weather_refresh(
            self.hwnd,
            self.cfg.weather_location.clone(),
            self.weather_shared.clone(),
        );
    }

    fn handle_left_click(&mut self, x: f32, y: f32) {
        self.hide_preview_popup();

        let Some(idx) = self
            .last_layout
            .as_ref()
            .and_then(|l| l.hit_test_icon(x, y))
        else {
            return;
        };
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };

        let now = Instant::now();
        let rapid_repeat = self.last_click_action.as_ref().and_then(|(prev_id, ts, was_launch)| {
            if prev_id == &item.id {
                Some((now.duration_since(*ts).as_millis(), *was_launch))
            } else {
                None
            }
        });

        match item.kind {
            DockItemKind::StartMenu => {
                open_start_menu();
            }
            DockItemKind::App {
                path,
                args,
                aumid,
                hwnds,
                ..
            } => {
                if !hwnds.is_empty() {
                    if matches!(rapid_repeat, Some((ms, _)) if ms < 450) {
                        // Second click of a double-click: keep window focused rather than minimizing it back
                        focus_specific_window(hwnds[0]);
                    } else {
                        self.last_click_action = Some((item.id.clone(), now, false));
                        activate_or_toggle_app(&hwnds);
                    }
                } else {
                    if matches!(rapid_repeat, Some((ms, true)) if ms < 650) {
                        // Ignore duplicate launch click within a double-click gesture
                        return;
                    }
                    self.last_click_action = Some((item.id.clone(), now, true));
                    self.animator.trigger_bounce(&item.id);
                    launch_app_entry(&path, args.as_deref(), aumid.as_deref());
                    self.render_and_present();
                }
            }
            DockItemKind::Wifi => {
                open_wifi_flyout();
            }
            DockItemKind::Bluetooth => {
                open_bluetooth_settings();
            }
            DockItemKind::Volume { .. } => {
                open_volume_flyout();
            }
            DockItemKind::SystemUtility { .. } => {
                open_quick_settings();
            }
            DockItemKind::Screenshot => {
                self.animator.trigger_bounce(&item.id);
                open_screen_snip();
                self.render_and_present();
            }
            DockItemKind::ToggleTaskbar { .. } => {
                self.toggle_windows_taskbar();
            }
            DockItemKind::Weather { .. } => {
                if self.weather_snapshot.temperature_c.is_none() {
                    self.trigger_weather_fetch();
                } else {
                    open_weather_app();
                }
            }
            DockItemKind::Clock { .. } => {
                open_notification_calendar();
            }
            DockItemKind::ShowDesktop => {
                toggle_show_desktop();
            }
            DockItemKind::RecycleBin => {
                self.animator.trigger_bounce(&item.id);
                open_recycle_bin();
                self.render_and_present();
            }
            DockItemKind::Separator => {}
        }
    }

    fn handle_middle_click(&mut self, x: f32, y: f32) {
        self.hide_preview_popup();
        let Some(idx) = self
            .last_layout
            .as_ref()
            .and_then(|l| l.hit_test_icon(x, y))
        else {
            return;
        };
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };
        match item.kind {
            DockItemKind::Volume { .. } => {
                if let Some(snap) = toggle_master_mute() {
                    self.audio_snapshot = snap;
                    if !self.sync_volume_item_in_place() {
                        self.refresh_items();
                    }
                    self.render_and_present();
                }
            }
            DockItemKind::SystemUtility { .. } | DockItemKind::Screenshot => {
                self.animator.trigger_bounce(&item.id);
                open_screen_snip();
                self.render_and_present();
            }
            DockItemKind::App {
                path, args, aumid, ..
            } => {
                self.animator.trigger_bounce(&item.id);
                launch_app_entry(&path, args.as_deref(), aumid.as_deref());
                self.render_and_present();
            }
            _ => {}
        }
    }

    fn handle_mouse_wheel(&mut self, local_x: f32, local_y: f32, wheel_delta: i16) {
        if wheel_delta == 0 {
            return;
        }
        let Some(idx) = self
            .last_layout
            .as_ref()
            .and_then(|l| l.hit_test_icon(local_x, local_y))
        else {
            return;
        };
        let Some(item) = self.items.get(idx) else {
            return;
        };
        if matches!(item.kind, DockItemKind::Volume { .. }) {
            let scaled = (wheel_delta as i32 * 4) / 120;
            let step = if scaled != 0 {
                scaled
            } else if wheel_delta > 0 {
                2
            } else {
                -2
            };
            if let Some(snap) = adjust_master_volume_delta(step) {
                self.audio_snapshot = snap;
                if !self.sync_volume_item_in_place() {
                    self.refresh_items();
                }
                self.render_and_present();
            }
        }
    }

    fn prepare_right_click(&self, x: f32, y: f32) -> Option<DockItem> {
        let hit_idx = self
            .last_layout
            .as_ref()
            .and_then(|l| l.hit_test_icon(x, y))?;
        let item = self.items.get(hit_idx)?.clone();
        if item.is_separator() {
            None
        } else {
            Some(item)
        }
    }

    fn apply_item_menu_cmd(&mut self, item: DockItem, cmd: u32) {
        match item.kind {
            DockItemKind::StartMenu => match cmd {
                CMD_START_OPEN => open_start_menu(),
                CMD_START_QUICK_SETTINGS => open_quick_settings(),
                CMD_START_WIN_SETTINGS => open_windows_settings(),
                CMD_START_TASKMGR => open_task_manager(),
                CMD_START_LOCK => lock_workstation(),
                _ => {}
            },
            DockItemKind::App {
                key,
                path,
                args,
                aumid,
                pinned,
                hwnds,
                window_titles,
                ..
            } => {
                if cmd >= CMD_ITEM_FOCUS_WINDOW_BASE && cmd < CMD_ITEM_FOCUS_WINDOW_BASE + 16 {
                    let idx = (cmd - CMD_ITEM_FOCUS_WINDOW_BASE) as usize;
                    if let Some(&(hwnd_val, _)) = window_titles.get(idx) {
                        focus_specific_window(hwnd_val);
                    }
                    return;
                }
                match cmd {
                    CMD_ITEM_ACTIVATE_OR_LAUNCH => {
                        if !hwnds.is_empty() {
                            activate_or_toggle_app(&hwnds);
                        } else {
                            self.animator.trigger_bounce(&item.id);
                            launch_app_entry(&path, args.as_deref(), aumid.as_deref());
                        }
                    }
                    CMD_ITEM_NEW_WINDOW => {
                        self.animator.trigger_bounce(&item.id);
                        launch_app_entry(&path, args.as_deref(), aumid.as_deref());
                    }
                    CMD_ITEM_TOGGLE_PIN => {
                        if pinned {
                            self.cfg
                                .pinned_apps
                                .retain(|p| pinned_app_key(p) != key);
                        } else {
                            let mut entry = PinnedApp {
                                name: item.title.clone(),
                                path,
                                args: None,
                                icon_path: None,
                                aumid,
                            };
                            let _ = heal_pinned_app_target(&mut entry);
                            let pkey = pinned_app_key(&entry);
                            if let Some(real_icon) = self.icon_cache.get(&key) {
                                save_pinned_icon_to_disk(&pkey, &real_icon);
                                self.icon_cache.insert(pkey.clone(), real_icon.clone());
                                self.pinned_icons.insert(pkey, real_icon);
                            }
                            self.cfg.pinned_apps.push(entry);
                        }
                        let _ = save_config(&self.cfg);
                        self.reload_pinned_icons();
                        self.refresh_items();
                    }
                    CMD_ITEM_CLOSE_WINDOWS => {
                        close_app_windows(&hwnds);
                    }
                    _ => {}
                }
                self.render_and_present();
            }
            DockItemKind::Wifi => match cmd {
                CMD_WIFI_FLYOUT => open_wifi_flyout(),
                CMD_WIFI_SETTINGS => open_wifi_settings(),
                CMD_WIFI_QUICK_SETTINGS => open_quick_settings(),
                CMD_WIFI_NETWORK_SETTINGS => open_network_settings(),
                CMD_WIFI_HIDE_ICON => {
                    self.cfg.show_wifi_button = false;
                    let _ = save_config(&self.cfg);
                    self.refresh_items();
                    self.render_and_present();
                }
                _ => {}
            },
            DockItemKind::Bluetooth => match cmd {
                CMD_BT_SETTINGS => open_bluetooth_settings(),
                CMD_BT_QUICK_SETTINGS => open_quick_settings(),
                CMD_BT_CAST => open_cast_connect(),
                CMD_BT_WIFI => open_wifi_settings(),
                CMD_BT_SOUND => open_sound_settings(),
                _ => {}
            },
            DockItemKind::Volume { .. } => {
                if cmd >= CMD_AUDIO_DEVICE_BASE && cmd < CMD_AUDIO_DEVICE_BASE + 16 {
                    let idx = (cmd - CMD_AUDIO_DEVICE_BASE) as usize;
                    if let Some(dev) = self.last_audio_menu_devices.get(idx).cloned() {
                        if set_default_audio_output_device(&dev.id) {
                            if let Some(watcher) = self._audio_watcher.as_mut() {
                                watcher.rebind_default_endpoint();
                            }
                            self.audio_snapshot = query_audio_snapshot();
                            if !self.sync_volume_item_in_place() {
                                self.refresh_items();
                            }
                            self.render_and_present();
                        }
                    }
                    return;
                }
                let mut next_snap: Option<AudioSnapshot> = None;
                match cmd {
                    CMD_VOL_FLYOUT => open_volume_flyout(),
                    CMD_VOL_MUTE_TOGGLE => next_snap = toggle_master_mute(),
                    CMD_VOL_SET_100 => next_snap = set_master_volume_pct(100),
                    CMD_VOL_SET_75 => next_snap = set_master_volume_pct(75),
                    CMD_VOL_SET_50 => next_snap = set_master_volume_pct(50),
                    CMD_VOL_SET_25 => next_snap = set_master_volume_pct(25),
                    CMD_VOL_INC_10 => next_snap = adjust_master_volume_delta(10),
                    CMD_VOL_DEC_10 => next_snap = adjust_master_volume_delta(-10),
                    CMD_VOL_MEDIA_PLAY_PAUSE => media_play_pause(),
                    CMD_VOL_MEDIA_NEXT => media_next_track(),
                    CMD_VOL_MEDIA_PREV => media_prev_track(),
                    CMD_VOL_MIXER => open_volume_mixer(),
                    CMD_VOL_SETTINGS => open_sound_settings(),
                    CMD_VOL_HIDE_ICON => {
                        self.cfg.show_volume_button = false;
                        let _ = save_config(&self.cfg);
                        self.refresh_items();
                        self.render_and_present();
                    }
                    _ => {}
                }
                if let Some(snap) = next_snap {
                    self.audio_snapshot = snap;
                    if !self.sync_volume_item_in_place() {
                        self.refresh_items();
                    }
                    self.render_and_present();
                }
            }
            DockItemKind::SystemUtility { .. } => match cmd {
                CMD_SYS_SNIP => open_screen_snip(),
                CMD_SYS_CLIPBOARD => open_clipboard_history(),
                CMD_SYS_PROJECT => open_project_display(),
                CMD_SYS_QUICK_SETTINGS => open_quick_settings(),
                CMD_SYS_DISPLAY_SETTINGS => open_display_settings(),
                CMD_SYS_NIGHT_LIGHT => open_night_light_settings(),
                CMD_SYS_POWER_SETTINGS => open_power_settings(),
                CMD_SYS_STORAGE_SETTINGS => open_storage_settings(),
                CMD_SYS_TASKMGR => open_task_manager(),
                CMD_SYS_LOCK => lock_workstation(),
                CMD_SYS_HIDE_ICON => {
                    self.cfg.show_system_utility_button = false;
                    let _ = save_config(&self.cfg);
                    self.refresh_items();
                    self.render_and_present();
                }
                _ => {}
            },
            DockItemKind::Screenshot => match cmd {
                CMD_SHOT_SNIP => open_screen_snip(),
                CMD_SHOT_CLIPBOARD => open_clipboard_history(),
                CMD_SHOT_HIDE_ICON => {
                    self.cfg.show_screenshot_button = false;
                    let _ = save_config(&self.cfg);
                    self.refresh_items();
                    self.render_and_present();
                }
                _ => {}
            },
            DockItemKind::ToggleTaskbar { .. } => match cmd {
                CMD_TB_TOGGLE_NOW => self.toggle_windows_taskbar(),
                CMD_TB_TOGGLE_ALL_MON => {
                    self.cfg.hide_all_monitor_taskbars = !self.cfg.hide_all_monitor_taskbars;
                    let _ = save_config(&self.cfg);
                    self.apply_taskbar_and_geometry();
                    self.render_and_present();
                }
                CMD_TB_OPEN_SETTINGS => open_windows_taskbar_settings(),
                _ => {}
            },
            DockItemKind::Weather { .. } => match cmd {
                CMD_WEATHER_REFRESH_NOW => self.trigger_weather_fetch(),
                CMD_WEATHER_OPEN_APP => open_weather_app(),
                _ => {}
            },
            DockItemKind::Clock { .. } => match cmd {
                CMD_CLOCK_CALENDAR => open_notification_calendar(),
                CMD_CLOCK_SETTINGS => open_datetime_settings(),
                _ => {}
            },
            DockItemKind::ShowDesktop => {
                if cmd == CMD_ITEM_ACTIVATE_OR_LAUNCH {
                    toggle_show_desktop();
                }
            }
            DockItemKind::RecycleBin => match cmd {
                CMD_ITEM_ACTIVATE_OR_LAUNCH | CMD_TRASH_OPEN => {
                    self.animator.trigger_bounce(&item.id);
                    open_recycle_bin();
                    self.render_and_present();
                }
                CMD_TRASH_EMPTY => {
                    empty_recycle_bin(self.hwnd);
                }
                CMD_TRASH_HIDE_ICON => {
                    self.cfg.show_recycle_bin = false;
                    let _ = save_config(&self.cfg);
                    self.refresh_items();
                    self.render_and_present();
                }
                _ => {}
            },
            DockItemKind::Separator => {}
        }
    }

    fn apply_main_menu_cmd(&mut self, cmd: u32, startup_was_enabled: bool) {
        let mut cfg_changed = false;
        let mut need_reapply_taskbar = false;
        let mut need_refresh_items = false;

        if cmd == CMD_MONITOR_AUTO {
            self.cfg.monitor_index = None;
            cfg_changed = true;
            need_reapply_taskbar = true;
        } else if cmd >= CMD_MONITOR_BASE && cmd < CMD_MONITOR_BASE + 16 {
            let idx = (cmd - CMD_MONITOR_BASE) as usize;
            self.cfg.monitor_index = Some(idx);
            cfg_changed = true;
            need_reapply_taskbar = true;
        } else {
            match cmd {
                CMD_AUTOHIDE_SMART => {
                    self.cfg.auto_hide = AutoHideMode::Smart;
                    cfg_changed = true;
                    need_reapply_taskbar = true;
                }
                CMD_AUTOHIDE_ALWAYS => {
                    self.cfg.auto_hide = AutoHideMode::Always;
                    cfg_changed = true;
                    need_reapply_taskbar = true;
                }
                CMD_AUTOHIDE_NEVER => {
                    self.cfg.auto_hide = AutoHideMode::Never;
                    self.animator.set_hidden(false);
                    cfg_changed = true;
                    need_reapply_taskbar = true;
                }
                CMD_THEME_AUTO => {
                    self.cfg.theme = ThemeMode::Auto;
                    self.palette = resolve_palette(self.cfg.theme, self.cfg.background_opacity);
                    cfg_changed = true;
                    need_refresh_items = true;
                }
                CMD_THEME_DARK => {
                    self.cfg.theme = ThemeMode::Dark;
                    self.palette = resolve_palette(self.cfg.theme, self.cfg.background_opacity);
                    cfg_changed = true;
                    need_refresh_items = true;
                }
                CMD_THEME_LIGHT => {
                    self.cfg.theme = ThemeMode::Light;
                    self.palette = resolve_palette(self.cfg.theme, self.cfg.background_opacity);
                    cfg_changed = true;
                    need_refresh_items = true;
                }
                CMD_TOGGLE_HOVER_BULGE => {
                    self.cfg.hover_pill_bulge = !self.cfg.hover_pill_bulge;
                    cfg_changed = true;
                }
                CMD_OPACITY_0 | CMD_OPACITY_20 | CMD_OPACITY_40 | CMD_OPACITY_60
                | CMD_OPACITY_75 | CMD_OPACITY_90 | CMD_OPACITY_100 | CMD_OPACITY_DEC_10
                | CMD_OPACITY_INC_10 => {
                    let next_op = match cmd {
                        CMD_OPACITY_0 => 0,
                        CMD_OPACITY_20 => 20,
                        CMD_OPACITY_40 => 40,
                        CMD_OPACITY_60 => 60,
                        CMD_OPACITY_75 => 75,
                        CMD_OPACITY_90 => 90,
                        CMD_OPACITY_100 => 100,
                        CMD_OPACITY_DEC_10 => self.cfg.background_opacity.saturating_sub(10),
                        CMD_OPACITY_INC_10 => (self.cfg.background_opacity + 10).min(100),
                        _ => self.cfg.background_opacity,
                    };
                    self.cfg.background_opacity = next_op;
                    self.palette = resolve_palette(self.cfg.theme, self.cfg.background_opacity);
                    cfg_changed = true;
                }
                CMD_TASKBAR_COEXIST => {
                    self.cfg.taskbar_mode = TaskbarMode::Coexist;
                    cfg_changed = true;
                    need_reapply_taskbar = true;
                    need_refresh_items = true;
                }
                CMD_TASKBAR_HIDE => {
                    self.cfg.taskbar_mode = TaskbarMode::HideTaskbar;
                    cfg_changed = true;
                    need_reapply_taskbar = true;
                    need_refresh_items = true;
                }
                CMD_TASKBAR_HIDE_ALL => {
                    self.cfg.hide_all_monitor_taskbars = !self.cfg.hide_all_monitor_taskbars;
                    cfg_changed = true;
                    need_reapply_taskbar = true;
                }
                CMD_TASKBAR_RECLAIM_AREA => {
                    self.cfg.reclaim_taskbar_work_area = !self.cfg.reclaim_taskbar_work_area;
                    cfg_changed = true;
                    need_reapply_taskbar = true;
                }
                CMD_TOGGLE_START_BTN => {
                    self.cfg.show_start_button = !self.cfg.show_start_button;
                    cfg_changed = true;
                    need_refresh_items = true;
                }
                CMD_TOGGLE_VOLUME_BTN => {
                    self.cfg.show_volume_button = !self.cfg.show_volume_button;
                    if self.cfg.show_volume_button {
                        self.audio_snapshot = query_audio_snapshot();
                    }
                    cfg_changed = true;
                    need_refresh_items = true;
                }
                CMD_TOGGLE_WIFI_BTN => {
                    self.cfg.show_wifi_button = !self.cfg.show_wifi_button;
                    cfg_changed = true;
                    need_refresh_items = true;
                }
                CMD_TOGGLE_BLUETOOTH_BTN => {
                    self.cfg.show_bluetooth_button = !self.cfg.show_bluetooth_button;
                    cfg_changed = true;
                    need_refresh_items = true;
                }
                CMD_TOGGLE_SYSTEM_BTN => {
                    self.cfg.show_system_utility_button = !self.cfg.show_system_utility_button;
                    if self.cfg.show_system_utility_button {
                        self.system_snapshot = self.system_tracker.sample();
                    }
                    cfg_changed = true;
                    need_refresh_items = true;
                }
                CMD_TOGGLE_SCREENSHOT_BTN => {
                    self.cfg.show_screenshot_button = !self.cfg.show_screenshot_button;
                    cfg_changed = true;
                    need_refresh_items = true;
                }
                CMD_TOGGLE_TASKBAR_BTN => {
                    self.cfg.show_taskbar_toggle_button = !self.cfg.show_taskbar_toggle_button;
                    cfg_changed = true;
                    need_refresh_items = true;
                }
                CMD_TOGGLE_DESKTOP_BTN => {
                    self.cfg.show_desktop_button = !self.cfg.show_desktop_button;
                    cfg_changed = true;
                    need_refresh_items = true;
                }
                CMD_TOGGLE_RECYCLE_BIN => {
                    self.cfg.show_recycle_bin = !self.cfg.show_recycle_bin;
                    cfg_changed = true;
                    need_refresh_items = true;
                }
                CMD_TOGGLE_WINDOW_PREVIEWS => {
                    self.cfg.show_window_previews = !self.cfg.show_window_previews;
                    if !self.cfg.show_window_previews {
                        self.hide_preview_popup();
                    }
                    cfg_changed = true;
                }
                CMD_TOGGLE_WEATHER_WIDGET => {
                    self.cfg.show_weather_widget = !self.cfg.show_weather_widget;
                    cfg_changed = true;
                    need_refresh_items = true;
                    if self.cfg.show_weather_widget {
                        self.trigger_weather_fetch();
                    }
                }
                CMD_TOGGLE_CLOCK_WIDGET => {
                    self.cfg.show_clock_widget = !self.cfg.show_clock_widget;
                    cfg_changed = true;
                    need_refresh_items = true;
                }
                CMD_WEATHER_UNIT_C => {
                    self.cfg.weather_unit = WeatherUnit::Celsius;
                    cfg_changed = true;
                    need_refresh_items = true;
                }
                CMD_WEATHER_UNIT_F => {
                    self.cfg.weather_unit = WeatherUnit::Fahrenheit;
                    cfg_changed = true;
                    need_refresh_items = true;
                }
                CMD_REFRESH_WEATHER => {
                    self.trigger_weather_fetch();
                }
                CMD_INSTALL_CANONICAL => {
                    let _ = install_self_and_relaunch(|| {});
                }
                CMD_TOGGLE_STARTUP => {
                    let _ = set_startup_enabled(!startup_was_enabled);
                }
                CMD_OPEN_WIN_TASKBAR_SETTINGS => {
                    open_windows_taskbar_settings();
                }
                CMD_OPEN_CONFIG => {
                    let _ = save_config(&self.cfg);
                    let path_str = config_file_path().to_string_lossy().into_owned();
                    launch_app("notepad.exe", Some(&path_str));
                }
                CMD_RELOAD_CONFIG => {
                    self.cfg = load_or_create_config();
                    if heal_all_pinned_apps(&mut self.cfg) {
                        let _ = save_config(&self.cfg);
                    }
                    self.palette = resolve_palette(self.cfg.theme, self.cfg.background_opacity);
                    if !self.cfg.show_window_previews {
                        self.hide_preview_popup();
                    }
                    self.audio_snapshot = query_audio_snapshot();
                    self.system_snapshot = self.system_tracker.sample();
                    self.reload_pinned_icons();
                    need_reapply_taskbar = true;
                    need_refresh_items = true;
                    self.trigger_weather_fetch();
                }
                CMD_EXIT => unsafe {
                    self.hide_preview_popup();
                    restore_taskbar_if_hidden();
                    DestroyWindow(self.hwnd);
                    return;
                },
                _ => {}
            }
        }

        if cfg_changed {
            let _ = save_config(&self.cfg);
        }
        if need_reapply_taskbar {
            self.apply_taskbar_and_geometry();
        }
        if need_refresh_items {
            self.refresh_items();
        }
        self.evaluate_auto_hide();
        self.render_and_present();
    }

    fn handle_drop_files(&mut self, hdrop: HDROP) {
        unsafe {
            let count = DragQueryFileW(hdrop, u32::MAX, null_mut(), 0);
            let mut added = false;
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, null_mut(), 0);
                if len == 0 {
                    continue;
                }
                let mut buf = vec![0u16; (len as usize) + 1];
                let copied = DragQueryFileW(hdrop, i, buf.as_mut_ptr(), buf.len() as u32);
                if copied == 0 {
                    continue;
                }
                let path_str = from_wide_slice(&buf[..copied as usize]);
                let name = Path::new(&path_str)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "App".to_string());
                let mut candidate = PinnedApp {
                    name,
                    path: path_str,
                    args: None,
                    icon_path: None,
                    aumid: None,
                };
                let _ = heal_pinned_app_target(&mut candidate);
                let key = pinned_app_key(&candidate);
                if key.is_empty()
                    || self
                        .cfg
                        .pinned_apps
                        .iter()
                        .any(|p| pinned_app_key(p) == key)
                {
                    continue;
                }
                self.cfg.pinned_apps.push(candidate);
                added = true;
            }
            DragFinish(hdrop);

            if added {
                let _ = save_config(&self.cfg);
                self.reload_pinned_icons();
                self.refresh_items();
                self.render_and_present();
            }
        }
    }
}

unsafe fn open_main_menu_modal(hwnd: HWND, app_ptr: *mut DockApp) {
    let (cfg_snapshot, monitors_snapshot, startup, running_from_install) = {
        let app = &mut *app_ptr;
        app.hide_preview_popup();
        (
            app.cfg.clone(),
            app.monitors.clone(),
            is_startup_enabled(),
            is_running_from_canonical_install(),
        )
    };
    let Some(cmd) = show_main_dock_menu(
        hwnd,
        &cfg_snapshot,
        &monitors_snapshot,
        startup,
        running_from_install,
    ) else {
        return;
    };
    let current_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DockApp;
    if !current_ptr.is_null() {
        (&mut *current_ptr).apply_main_menu_cmd(cmd, startup);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        let app_ptr = cs.lpCreateParams as *mut DockApp;
        if !app_ptr.is_null() {
            (*app_ptr).hwnd = hwnd;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, app_ptr as isize);
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let app_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DockApp;
    if app_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let taskbar_created_msg = (*app_ptr).taskbar_created_msg;
    if taskbar_created_msg != 0 && msg == taskbar_created_msg {
        let app = &mut *app_ptr;
        if let Some(tray) = app.tray.as_mut() {
            tray.re_register();
        }
        app.apply_taskbar_and_geometry();
        app.render_and_present();
        return 0;
    }

    match msg {
        WM_NCHITTEST => {
            let app = &*app_ptr;
            let sx = lo_i16(lparam);
            let sy = hi_i16(lparam);
            let lx = (sx - app.win_x) as f32;
            let ly = (sy - app.win_y) as f32;
            if let Some(layout) = &app.last_layout {
                if layout.hit_test_interactive(lx, ly, app.canvas_h as f32) {
                    return HTCLIENT as LRESULT;
                }
            }
            HTTRANSPARENT as LRESULT
        }
        WM_MOUSEMOVE => {
            let app = &mut *app_ptr;
            if !app.tracking_mouse {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tme);
                app.tracking_mouse = true;
            }
            let x = lo_i16(lparam) as f32;
            let y = hi_i16(lparam) as f32;
            if app.animator.is_hidden() {
                app.animator.set_hidden(false);
            }
            app.animator.set_cursor(x, y);
            app.render_and_present();
            0
        }
        WM_MOUSELEAVE => {
            let app = &mut *app_ptr;
            app.tracking_mouse = false;
            app.disarm_hover_preview_timer();
            app.animator.clear_cursor();
            app.render_and_present();
            0
        }
        WM_LBUTTONUP => {
            let x = lo_i16(lparam) as f32;
            let y = hi_i16(lparam) as f32;
            (&mut *app_ptr).handle_left_click(x, y);
            0
        }
        WM_MBUTTONUP => {
            let x = lo_i16(lparam) as f32;
            let y = hi_i16(lparam) as f32;
            (&mut *app_ptr).handle_middle_click(x, y);
            0
        }
        WM_MOUSEWHEEL => {
            let sx = lo_i16(lparam);
            let sy = hi_i16(lparam);
            let wheel_delta = ((wparam >> 16) & 0xFFFF) as i16;
            let app = &mut *app_ptr;
            let lx = (sx - app.win_x) as f32;
            let ly = (sy - app.win_y) as f32;
            app.handle_mouse_wheel(lx, ly, wheel_delta);
            0
        }
        WM_RBUTTONUP => {
            let x = lo_i16(lparam) as f32;
            let y = hi_i16(lparam) as f32;
            let (hit_item, hide_all) = {
                let app = &mut *app_ptr;
                app.hide_preview_popup();
                (
                    app.prepare_right_click(x, y),
                    app.cfg.hide_all_monitor_taskbars,
                )
            };
            if let Some(item) = hit_item {
                let cmd_opt = match &item.kind {
                    DockItemKind::StartMenu => show_start_context_menu(hwnd),
                    DockItemKind::App {
                        pinned,
                        window_titles,
                        ..
                    } => show_app_context_menu(hwnd, *pinned, window_titles),
                    DockItemKind::Wifi => show_wifi_context_menu(hwnd),
                    DockItemKind::Bluetooth => show_bluetooth_context_menu(hwnd),
                    DockItemKind::Volume { .. } => {
                        let (snap, devices) = {
                            let app = &mut *app_ptr;
                            app.audio_snapshot = query_audio_snapshot();
                            let devs = enumerate_audio_output_devices();
                            app.last_audio_menu_devices = devs.clone();
                            (app.audio_snapshot.clone(), devs)
                        };
                        show_volume_context_menu(hwnd, &snap, &devices)
                    }
                    DockItemKind::SystemUtility { .. } => {
                        let sys_snap = {
                            let app = &mut *app_ptr;
                            app.system_snapshot = app.system_tracker.sample();
                            app.system_snapshot.clone()
                        };
                        show_system_utility_context_menu(hwnd, &sys_snap)
                    }
                    DockItemKind::Screenshot => show_screenshot_context_menu(hwnd),
                    DockItemKind::ToggleTaskbar {
                        windows_taskbar_visible,
                    } => show_taskbar_toggle_context_menu(
                        hwnd,
                        *windows_taskbar_visible,
                        hide_all,
                    ),
                    DockItemKind::Weather { .. } => show_weather_context_menu(hwnd),
                    DockItemKind::Clock { .. } => show_clock_context_menu(hwnd),
                    DockItemKind::ShowDesktop => show_utility_open_menu(hwnd, "Hiện Desktop"),
                    DockItemKind::RecycleBin => show_recycle_bin_context_menu(hwnd),
                    DockItemKind::Separator => None,
                };
                if let Some(cmd) = cmd_opt {
                    let current_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DockApp;
                    if !current_ptr.is_null() {
                        (&mut *current_ptr).apply_item_menu_cmd(item, cmd);
                    }
                }
            } else {
                open_main_menu_modal(hwnd, app_ptr);
            }
            0
        }
        WM_DROPFILES => {
            (&mut *app_ptr).handle_drop_files(wparam as HDROP);
            0
        }
        WM_APP_REFRESH_WINDOWS => {
            SetTimer(hwnd, TIMER_DEBOUNCE_REFRESH, 65, None);
            0
        }
        WM_APP_AUDIO_CHANGED => {
            let app = &mut *app_ptr;
            if wparam != 0 {
                if let Some(watcher) = app._audio_watcher.as_mut() {
                    watcher.rebind_default_endpoint();
                }
            }
            let next_audio = query_audio_snapshot();
            if next_audio != app.audio_snapshot {
                app.audio_snapshot = next_audio;
                if app.cfg.show_volume_button {
                    if !app.sync_volume_item_in_place() {
                        app.refresh_items();
                    }
                    app.render_and_present();
                }
            }
            0
        }
        WM_POWERBROADCAST => {
            let app = &mut *app_ptr;
            app.system_snapshot = app.system_tracker.sample();
            if app.cfg.show_system_utility_button {
                let _ = app.sync_system_item_in_place();
                app.render_and_present();
            }
            1
        }
        WM_APP_WEATHER_UPDATED => {
            let app = &mut *app_ptr;
            if let Ok(guard) = app.weather_shared.lock() {
                app.weather_snapshot = guard.clone();
            }
            app.refresh_items();
            app.render_and_present();
            0
        }
        WM_APP_TRAY => {
            let event = (lparam & 0xFFFF) as u32;
            if event == WM_RBUTTONUP || event == WM_LBUTTONUP || event == WM_CONTEXTMENU {
                open_main_menu_modal(hwnd, app_ptr);
            }
            0
        }
        WM_TIMER => {
            let app = &mut *app_ptr;
            match wparam {
                TIMER_ANIMATION => {
                    app.render_and_present();
                }
                TIMER_WATCHDOG => {
                    app.evaluate_auto_hide();
                }
                TIMER_DEBOUNCE_REFRESH => {
                    KillTimer(hwnd, TIMER_DEBOUNCE_REFRESH);
                    app.refresh_items();
                    app.evaluate_auto_hide();
                    app.render_and_present();
                }
                TIMER_TRIM_RAM => {
                    KillTimer(hwnd, TIMER_TRIM_RAM);
                    if !app.animator.is_animating() && !app.preview_is_visible() {
                        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
                    }
                }
                TIMER_CLOCK => {
                    app.clock_tick_counter = app.clock_tick_counter.wrapping_add(1);
                    let mut need_present = false;
                    let next_clock = query_local_clock();
                    if next_clock.minute_key != app.clock_snapshot.minute_key {
                        app.clock_snapshot = next_clock;
                        if app.cfg.show_clock_widget {
                            app.refresh_items();
                            need_present = true;
                        }
                    }
                    // Piggyback lightweight CPU/RAM/Battery sample every 20s (zero extra OS timers)
                    if app.cfg.show_system_utility_button && (app.clock_tick_counter % 2 == 0) {
                        app.system_snapshot = app.system_tracker.sample();
                        if app.sync_system_item_in_place() {
                            need_present = true;
                        }
                    }
                    if need_present {
                        app.render_and_present();
                    }
                }
                TIMER_WEATHER_INITIAL => {
                    KillTimer(hwnd, TIMER_WEATHER_INITIAL);
                    app.trigger_weather_fetch();
                }
                TIMER_WEATHER_POLL => {
                    app.trigger_weather_fetch();
                }
                TIMER_HOVER_PREVIEW => {
                    app.trigger_hover_preview_from_timer();
                }
                _ => {}
            }
            0
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            let app = &mut *app_ptr;
            app.hide_preview_popup();
            app.update_geometry_and_surface();
            app.render_and_present();
            0
        }
        WM_SETTINGCHANGE => {
            let app = &mut *app_ptr;
            let new_palette = resolve_palette(app.cfg.theme, app.cfg.background_opacity);
            let theme_changed = new_palette.is_dark != app.palette.is_dark;
            app.palette = new_palette;
            if theme_changed {
                app.refresh_items();
            }
            app.update_geometry_and_surface();
            app.render_and_present();
            0
        }
        WM_QUERYENDSESSION => {
            restore_taskbar_if_hidden();
            1
        }
        WM_ENDSESSION | WM_CLOSE => {
            (&mut *app_ptr).hide_preview_popup();
            restore_taskbar_if_hidden();
            if msg == WM_CLOSE {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_DESTROY => {
            (&mut *app_ptr).hide_preview_popup();
            restore_taskbar_if_hidden();
            PostQuitMessage(0);
            0
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(app_ptr));
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn stop_existing_instance(only_if_different_exe: bool) -> bool {
    unsafe {
        let cls = to_wide("FloatDockWindowClass");
        let existing_hwnd = FindWindowW(cls.as_ptr(), null());
        if existing_hwnd.is_null() {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(existing_hwnd, &mut pid);
        if pid == 0 || pid == std::process::id() {
            return false;
        }

        let proc_handle = OwnedHandle(OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        ));
        if only_if_different_exe && !proc_handle.0.is_null() {
            let mut buf = vec![0u16; 1024];
            let mut size = buf.len() as u32;
            if QueryFullProcessImageNameW(
                proc_handle.0,
                PROCESS_NAME_WIN32,
                buf.as_mut_ptr(),
                &mut size,
            ) != 0
            {
                let existing_path = from_wide_slice(&buf[..size as usize]);
                if let Ok(cur_exe) = std::env::current_exe() {
                    if same_windows_exe_path(&existing_path, &cur_exe.to_string_lossy()) {
                        return false;
                    }
                }
            }
        }

        PostMessageW(existing_hwnd, WM_CLOSE, 0, 0);
        if !proc_handle.0.is_null() {
            WaitForSingleObject(proc_handle.0, 2500);
        }
        true
    }
}

pub fn run_dock_app(force_replace: bool) -> Result<(), String> {
    install_panic_restore_hook();
    enable_per_monitor_v2_dpi();
    unsafe {
        // Required on GUI thread for IShellItemImageFactory, ShellExecuteW on shell:AppsFolder\<AUMID>,
        // Core Audio COM endpoint enumeration, and COM-backed MSI/Store .lnk shortcuts.
        let _ = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
    }

    let mutex_name = to_wide("Local\\FloatDock_SingleInstance_v1");
    let mut mutex_handle = unsafe { OwnedHandle(CreateMutexW(null(), 0, mutex_name.as_ptr())) };
    if mutex_handle.0.is_null() {
        return Err("Failed creating single-instance mutex".to_string());
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        drop(mutex_handle);
        if !stop_existing_instance(!force_replace) {
            return Ok(());
        }
        let mut acquired = None;
        for _ in 0..20 {
            let h = unsafe { OwnedHandle(CreateMutexW(null(), 0, mutex_name.as_ptr())) };
            if !h.0.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
                acquired = Some(h);
                break;
            }
            drop(h);
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        match acquired {
            Some(h) => mutex_handle = h,
            None => return Ok(()),
        }
    }
    let _mutex_keepalive = mutex_handle;
    sync_startup_path_if_enabled();

    let cfg = load_or_create_config();
    let (monitor, _monitors) = select_monitor(cfg.monitor_index, None);
    let reserved_h = dock_reserved_height_px(&cfg, monitor.dpi_scale);
    apply_taskbar_mode(
        cfg.taskbar_mode,
        &monitor,
        cfg.hide_all_monitor_taskbars,
        cfg.auto_hide,
        reserved_h,
        cfg.reclaim_taskbar_work_area,
    );
    let (monitor, monitors) = select_monitor(cfg.monitor_index, None);

    unsafe {
        let hinstance = GetModuleHandleW(null());
        let cls_name = to_wide("FloatDockWindowClass");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: cls_name.as_ptr(),
            hIconSm: null_mut(),
        };
        if RegisterClassExW(&wc) == 0 {
            restore_taskbar_if_hidden();
            return Err("RegisterClassExW failed".to_string());
        }

        let taskbar_created_msg = RegisterWindowMessageW(to_wide("TaskbarCreated").as_ptr());
        let app_box = Box::new(DockApp::new(cfg, monitor, monitors, taskbar_created_msg));
        let win_x = app_box.win_x;
        let win_y = app_box.win_y;
        let win_w = app_box.canvas_w as i32;
        let win_h = app_box.canvas_h as i32;
        let app_raw = Box::into_raw(app_box);

        let title = to_wide("FloatDock");
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            cls_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            win_x,
            win_y,
            win_w,
            win_h,
            null_mut(),
            null_mut(),
            hinstance,
            app_raw as *const c_void,
        );
        if hwnd.is_null() {
            drop(Box::from_raw(app_raw));
            restore_taskbar_if_hidden();
            return Err("CreateWindowExW failed".to_string());
        }

        DragAcceptFiles(hwnd, 1);
        let _ = canonical_app_key;

        {
            let app = &mut *app_raw;
            app.preview = Some(PreviewPopup::new(hwnd));
            app.tray = Some(TrayManager::new(hwnd));
            app._watcher = Some(WinEventWatcher::install(hwnd));
            app._audio_watcher = Some(AudioEndpointWatcher::install(hwnd));
            app.refresh_items();
            app.evaluate_auto_hide();
            app.render_and_present();
        }

        // Minute-precision low-overhead clock timer + non-blocking weather timers
        SetTimer(hwnd, TIMER_CLOCK, 10_000, None);
        SetTimer(hwnd, TIMER_WEATHER_INITIAL, 1_500, None);
        SetTimer(hwnd, TIMER_WEATHER_POLL, 1_800_000, None);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if IsWindow(hwnd) != 0 {
            DestroyWindow(hwnd);
        }
        restore_taskbar_if_hidden();
        Ok(())
    }
}
