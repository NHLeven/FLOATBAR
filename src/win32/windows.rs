use crate::model::{canonical_app_key, normalize_app_key, RunningAppGroup};
use crate::win32::dpi::MonitorInfo;
use crate::win32::icons::IconCache;
use crate::win32::{from_wide_slice, to_wide, OwnedHandle, OwnedWinEventHook};
use std::collections::HashMap;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_LWIN,
};
use windows_sys::Win32::UI::Shell::{SHEmptyRecycleBinW, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetClassNameW, GetForegroundWindow, GetWindow,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, PostMessageW,
    SetForegroundWindow, ShowWindow, EVENT_OBJECT_CREATE, EVENT_OBJECT_DESTROY,
    EVENT_OBJECT_HIDE, EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GWL_EXSTYLE, GW_OWNER, SW_MINIMIZE,
    SW_RESTORE, SW_SHOWNORMAL, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_CLOSE,
    WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

struct EnumContext<'a> {
    own_hwnd: HWND,
    fg_hwnd: HWND,
    icon_cache: &'a mut IconCache,
    groups: Vec<RunningAppGroup>,
    index_by_key: HashMap<String, usize>,
}

fn get_window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 0 {
        String::new()
    } else {
        from_wide_slice(&buf[..len as usize])
    }
}

fn get_window_title(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if copied <= 0 {
            String::new()
        } else {
            from_wide_slice(&buf[..copied as usize])
        }
    }
}

fn get_process_exe_path(hwnd: HWND) -> String {
    unsafe {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return String::new();
        }
        let proc_handle = OwnedHandle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid));
        if proc_handle.0.is_null() {
            return String::new();
        }
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        if QueryFullProcessImageNameW(
            proc_handle.0,
            PROCESS_NAME_WIN32,
            buf.as_mut_ptr(),
            &mut size,
        ) != 0
        {
            from_wide_slice(&buf[..size as usize])
        } else {
            String::new()
        }
    }
}

fn is_window_cloaked(hwnd: HWND) -> bool {
    unsafe {
        let mut cloaked: u32 = 0;
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut _ as *mut _,
            size_of::<u32>() as u32,
        );
        hr >= 0 && cloaked != 0
    }
}

fn is_ignored_shell_class(cls: &str) -> bool {
    matches!(
        cls,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "FloatDockWindowClass"
            | "FloatDockPreviewWindowClass"
    )
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam as *mut EnumContext);
    if hwnd == ctx.own_hwnd || IsWindowVisible(hwnd) == 0 {
        return 1;
    }

    if is_window_cloaked(hwnd) {
        return 1;
    }

    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let is_tool = (ex_style & WS_EX_TOOLWINDOW) != 0;
    let is_app = (ex_style & WS_EX_APPWINDOW) != 0;
    if is_tool && !is_app {
        return 1;
    }

    let owner = GetWindow(hwnd, GW_OWNER);
    if !owner.is_null() && !is_app {
        return 1;
    }

    let cls = get_window_class(hwnd);
    if is_ignored_shell_class(&cls) {
        return 1;
    }

    let title = get_window_title(hwnd);
    if title.trim().is_empty() {
        return 1;
    }

    let exe_path = get_process_exe_path(hwnd);
    if exe_path.is_empty() {
        return 1;
    }

    let base_key = normalize_app_key(&exe_path);
    let is_uwp = base_key == "applicationframehost";
    let raw_key = if is_uwp {
        format!("uwp:{}", title.trim().to_ascii_lowercase())
    } else {
        base_key
    };
    let key = canonical_app_key(&raw_key);

    let is_active = hwnd == ctx.fg_hwnd;
    let hwnd_val = hwnd as isize;

    if let Some(&idx) = ctx.index_by_key.get(&key) {
        let g = &mut ctx.groups[idx];
        g.hwnds.push(hwnd_val);
        g.window_titles.push((hwnd_val, title.clone()));
        if is_active {
            g.is_active = true;
            g.title = title;
        }
    } else {
        let icon = ctx
            .icon_cache
            .get_or_extract_hwnd(&key, hwnd, &exe_path, &title, is_uwp);
        let idx = ctx.groups.len();
        ctx.index_by_key.insert(key.clone(), idx);
        ctx.groups.push(RunningAppGroup {
            key,
            title: title.clone(),
            exe_path,
            hwnds: vec![hwnd_val],
            window_titles: vec![(hwnd_val, title)],
            is_active,
            icon: Some(icon),
        });
    }

    1
}

pub fn enumerate_running_apps(own_hwnd: HWND, icon_cache: &mut IconCache) -> Vec<RunningAppGroup> {
    unsafe {
        let fg_hwnd = GetForegroundWindow();
        let mut ctx = EnumContext {
            own_hwnd,
            fg_hwnd,
            icon_cache,
            groups: Vec::new(),
            index_by_key: HashMap::new(),
        };
        EnumWindows(Some(enum_windows_proc), &mut ctx as *mut _ as LPARAM);
        ctx.groups
    }
}

pub fn is_foreground_overlapping_dock(
    own_hwnd: HWND,
    monitor: &MonitorInfo,
    anchor_bottom: i32,
    dock_zone_height: i32,
) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() || fg == own_hwnd || IsWindowVisible(fg) == 0 || IsIconic(fg) != 0 {
            return false;
        }
        let cls = get_window_class(fg);
        if matches!(
            cls.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "FloatDockPreviewWindowClass"
        ) {
            return false;
        }
        let mut rect: RECT = zeroed();
        if GetWindowRect(fg, &mut rect) == 0 {
            return false;
        }

        // Scope strictly to the dock's single chosen monitor (horizontal + vertical)
        if rect.right <= monitor.monitor_rect.left
            || rect.left >= monitor.monitor_rect.right
            || rect.bottom <= monitor.monitor_rect.top
            || rect.top >= monitor.monitor_rect.bottom
        {
            return false;
        }

        let is_fullscreen = rect.left <= monitor.monitor_rect.left
            && rect.top <= monitor.monitor_rect.top
            && rect.right >= monitor.monitor_rect.right
            && rect.bottom >= monitor.monitor_rect.bottom;
        if is_fullscreen {
            return true;
        }

        rect.bottom > (anchor_bottom - dock_zone_height)
    }
}

pub fn active_foreground_hwnd() -> isize {
    unsafe { GetForegroundWindow() as isize }
}

unsafe fn force_focus_hwnd(target: HWND) {
    if IsIconic(target) != 0 {
        ShowWindow(target, SW_RESTORE);
    }
    if SetForegroundWindow(target) != 0 {
        return;
    }
    let fg = GetForegroundWindow();
    let cur_tid = GetCurrentThreadId();
    let fg_tid = if !fg.is_null() {
        GetWindowThreadProcessId(fg, null_mut())
    } else {
        0
    };
    if fg_tid != 0 && fg_tid != cur_tid {
        AttachThreadInput(cur_tid, fg_tid, 1);
        BringWindowToTop(target);
        SetForegroundWindow(target);
        AttachThreadInput(cur_tid, fg_tid, 0);
    } else {
        BringWindowToTop(target);
        SetForegroundWindow(target);
    }
}

pub fn focus_specific_window(hwnd_val: isize) {
    unsafe {
        let target = hwnd_val as HWND;
        if !target.is_null() && IsWindow(target) != 0 {
            force_focus_hwnd(target);
        }
    }
}

pub fn activate_or_toggle_app(hwnds: &[isize]) {
    unsafe {
        let valid: Vec<HWND> = hwnds
            .iter()
            .map(|&h| h as HWND)
            .filter(|&h| !h.is_null() && IsWindow(h) != 0)
            .collect();
        if valid.is_empty() {
            return;
        }

        let fg = GetForegroundWindow();
        if valid.len() == 1 {
            let target = valid[0];
            if target == fg && IsIconic(target) == 0 {
                ShowWindow(target, SW_MINIMIZE);
            } else {
                force_focus_hwnd(target);
            }
            return;
        }

        if let Some(pos) = valid.iter().position(|&h| h == fg) {
            let next = valid[(pos + 1) % valid.len()];
            force_focus_hwnd(next);
        } else {
            force_focus_hwnd(valid[0]);
        }
    }
}

pub fn close_single_window(hwnd_val: isize) {
    unsafe {
        let hwnd = hwnd_val as HWND;
        if !hwnd.is_null() && IsWindow(hwnd) != 0 {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }
}

pub fn close_app_windows(hwnds: &[isize]) {
    for &h in hwnds {
        close_single_window(h);
    }
}

pub fn launch_app(path: &str, args: Option<&str>) {
    unsafe {
        let op = to_wide("open");
        let file = to_wide(path);
        let params_buf = args.map(to_wide);
        let params_ptr = params_buf.as_ref().map(|v| v.as_ptr()).unwrap_or(null_mut());
        ShellExecuteW(
            null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            params_ptr,
            null_mut(),
            SW_SHOWNORMAL,
        );
    }
}

fn send_win_chord(extra_vk: Option<u16>) {
    unsafe {
        let kb = |vk: u16, flags: u32| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        if let Some(vk) = extra_vk {
            let inputs = [
                kb(VK_LWIN, 0),
                kb(vk, 0),
                kb(vk, KEYEVENTF_KEYUP),
                kb(VK_LWIN, KEYEVENTF_KEYUP),
            ];
            SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32);
        } else {
            let inputs = [kb(VK_LWIN, 0), kb(VK_LWIN, KEYEVENTF_KEYUP)];
            SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32);
        }
    }
}

pub fn toggle_show_desktop() {
    send_win_chord(Some(0x44)); // Win+D
}

pub fn open_start_menu() {
    send_win_chord(None); // Win key
}

pub fn open_quick_settings() {
    send_win_chord(Some(0x41)); // Win+A
}

pub fn open_notification_calendar() {
    send_win_chord(Some(0x4E)); // Win+N
}

pub fn open_cast_connect() {
    send_win_chord(Some(0x4B)); // Win+K
}

pub fn open_recycle_bin() {
    launch_app("explorer.exe", Some("shell:RecycleBinFolder"));
}

pub fn empty_recycle_bin(owner_hwnd: HWND) {
    unsafe {
        let _ = SHEmptyRecycleBinW(owner_hwnd, null(), 0);
    }
}

pub fn open_windows_taskbar_settings() {
    launch_app("ms-settings:taskbar", None);
}

pub fn open_bluetooth_settings() {
    launch_app("ms-settings:bluetooth", None);
}

pub fn open_wifi_flyout() {
    unsafe {
        let op = to_wide("open");
        let uri = to_wide("ms-availablenetworks:");
        let ret = ShellExecuteW(
            null_mut(),
            op.as_ptr(),
            uri.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
        if (ret as isize) <= 32 {
            open_wifi_settings();
        }
    }
}

pub fn open_wifi_settings() {
    launch_app("ms-settings:network-wifi", None);
}

pub fn open_network_settings() {
    launch_app("ms-settings:network", None);
}

pub fn open_sound_settings() {
    launch_app("ms-settings:sound", None);
}

pub fn open_datetime_settings() {
    launch_app("ms-settings:dateandtime", None);
}

pub fn open_windows_settings() {
    launch_app("ms-settings:", None);
}

pub fn open_task_manager() {
    launch_app("taskmgr.exe", None);
}

pub fn lock_workstation() {
    launch_app("rundll32.exe", Some("user32.dll,LockWorkStation"));
}

pub fn open_weather_app() {
    launch_app("bingweather:", None);
}

pub const WM_APP_REFRESH_WINDOWS: u32 = 0x8001; // WM_APP + 1

static HOOK_TARGET_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

unsafe extern "system" fn win_event_callback(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if id_object != 0 || hwnd.is_null() {
        return;
    }
    let target = HOOK_TARGET_HWND.load(std::sync::atomic::Ordering::Relaxed) as HWND;
    if !target.is_null() && hwnd != target {
        PostMessageW(target, WM_APP_REFRESH_WINDOWS, 0 as WPARAM, 0 as LPARAM);
    }
}

pub struct WinEventWatcher {
    _hooks: Vec<OwnedWinEventHook>,
}

impl WinEventWatcher {
    pub fn install(target_hwnd: HWND) -> Self {
        unsafe {
            HOOK_TARGET_HWND.store(target_hwnd as isize, std::sync::atomic::Ordering::SeqCst);
            let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
            let ranges = [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
                (EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE),
                (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
            ];
            let mut hooks = Vec::new();
            for (min_ev, max_ev) in ranges {
                let h = SetWinEventHook(
                    min_ev,
                    max_ev,
                    null_mut(),
                    Some(win_event_callback),
                    0,
                    0,
                    flags,
                );
                if !h.is_null() {
                    hooks.push(OwnedWinEventHook(h));
                }
            }
            let _ = (EVENT_OBJECT_SHOW, EVENT_OBJECT_DESTROY);
            Self { _hooks: hooks }
        }
    }
}
