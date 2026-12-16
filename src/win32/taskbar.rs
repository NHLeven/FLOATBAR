use crate::config::{AutoHideMode, TaskbarMode};
use crate::win32::dpi::{enumerate_monitors, MonitorInfo};
use crate::win32::to_wide;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::UI::Shell::{
    SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetWindowRect, IsWindowVisible, IsZoomed, ShowWindow,
    SystemParametersInfoW, SPIF_SENDCHANGE, SPI_SETWORKAREA, SW_HIDE, SW_MAXIMIZE, SW_SHOW,
};

type MonKey = (i32, i32, i32, i32);

static TASKBAR_HIDDEN: AtomicBool = AtomicBool::new(false);
static RECLAIM_ACTIVE: AtomicBool = AtomicBool::new(false);
static SAVED_WORK_AREAS: Mutex<Vec<(MonKey, RECT)>> = Mutex::new(Vec::new());
static SAVED_APPBAR_STATE: Mutex<Option<usize>> = Mutex::new(None);

fn mon_key(r: &RECT) -> MonKey {
    (r.left, r.top, r.right, r.bottom)
}

fn rects_eq(a: &RECT, b: &RECT) -> bool {
    a.left == b.left && a.top == b.top && a.right == b.right && a.bottom == b.bottom
}

pub fn is_windows_taskbar_autohide() -> bool {
    unsafe {
        let mut abd: APPBARDATA = zeroed();
        abd.cbSize = size_of::<APPBARDATA>() as u32;
        let state = SHAppBarMessage(ABM_GETSTATE, &mut abd);
        (state & ABS_AUTOHIDE as usize) != 0
    }
}

pub fn is_taskbar_currently_hidden() -> bool {
    TASKBAR_HIDDEN.load(Ordering::SeqCst)
}

fn primary_tray_hwnd() -> HWND {
    unsafe {
        let cls = to_wide("Shell_TrayWnd");
        FindWindowW(cls.as_ptr(), null())
    }
}

fn set_shell_appbar_autohide(enable_autohide: bool, force_unhide_if_unknown: bool) {
    unsafe {
        let tray = primary_tray_hwnd();
        let mut get_abd: APPBARDATA = zeroed();
        get_abd.cbSize = size_of::<APPBARDATA>() as u32;
        get_abd.hWnd = tray;
        let cur_state = SHAppBarMessage(ABM_GETSTATE, &mut get_abd);

        if enable_autohide {
            if let Ok(mut guard) = SAVED_APPBAR_STATE.lock() {
                if guard.is_none() {
                    *guard = Some(cur_state);
                }
            }
            if (cur_state & ABS_AUTOHIDE as usize) == 0 {
                let mut set_abd: APPBARDATA = zeroed();
                set_abd.cbSize = size_of::<APPBARDATA>() as u32;
                set_abd.hWnd = tray;
                set_abd.lParam = (ABS_AUTOHIDE | ABS_ALWAYSONTOP) as isize;
                SHAppBarMessage(ABM_SETSTATE, &mut set_abd);
            }
        } else {
            let saved = SAVED_APPBAR_STATE.lock().ok().and_then(|mut g| g.take());
            let target_state = if let Some(orig) = saved {
                Some(orig)
            } else if force_unhide_if_unknown {
                Some(ABS_ALWAYSONTOP as usize)
            } else {
                None
            };
            if let Some(orig) = target_state {
                let want_autohide = (orig & ABS_AUTOHIDE as usize) != 0;
                let cur_autohide = (cur_state & ABS_AUTOHIDE as usize) != 0;
                if want_autohide != cur_autohide {
                    let mut set_abd: APPBARDATA = zeroed();
                    set_abd.cbSize = size_of::<APPBARDATA>() as u32;
                    set_abd.hWnd = tray;
                    set_abd.lParam = if want_autohide {
                        (ABS_AUTOHIDE | ABS_ALWAYSONTOP) as isize
                    } else {
                        ABS_ALWAYSONTOP as isize
                    };
                    SHAppBarMessage(ABM_SETSTATE, &mut set_abd);
                }
            }
        }
    }
}

fn enum_taskbar_hwnds() -> Vec<(HWND, HMONITOR)> {
    unsafe {
        let mut result = Vec::new();
        let primary_cls = to_wide("Shell_TrayWnd");
        let secondary_cls = to_wide("Shell_SecondaryTrayWnd");

        let mut hwnd: HWND = null_mut();
        loop {
            hwnd = FindWindowExW(null_mut(), hwnd, primary_cls.as_ptr(), null_mut());
            if hwnd.is_null() {
                break;
            }
            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            result.push((hwnd, hmon));
        }

        let mut sec_hwnd: HWND = null_mut();
        loop {
            sec_hwnd = FindWindowExW(null_mut(), sec_hwnd, secondary_cls.as_ptr(), null_mut());
            if sec_hwnd.is_null() {
                break;
            }
            let hmon = MonitorFromWindow(sec_hwnd, MONITOR_DEFAULTTONEAREST);
            result.push((sec_hwnd, hmon));
        }
        result
    }
}

fn set_taskbars_visibility(
    visible: bool,
    target_hmon: Option<HMONITOR>,
    hide_all_monitors: bool,
) {
    unsafe {
        let cmd = if visible { SW_SHOW } else { SW_HIDE };
        for (hwnd, hmon) in enum_taskbar_hwnds() {
            if !visible && !hide_all_monitors {
                if let Some(target) = target_hmon {
                    if hmon != target {
                        if IsWindowVisible(hwnd) == 0 {
                            ShowWindow(hwnd, SW_SHOW);
                        }
                        continue;
                    }
                }
            }
            if visible {
                if IsWindowVisible(hwnd) == 0 {
                    ShowWindow(hwnd, cmd);
                }
            } else if IsWindowVisible(hwnd) != 0 {
                ShowWindow(hwnd, cmd);
            }
        }
    }
}

struct ResnapCtx {
    target_hmon: Option<HMONITOR>,
    all_monitors: bool,
}

unsafe extern "system" fn resnap_zoomed_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if IsWindowVisible(hwnd) == 0 || IsZoomed(hwnd) == 0 {
        return 1;
    }
    let ctx = &*(lparam as *const ResnapCtx);
    let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    if hmon.is_null() {
        return 1;
    }
    if !ctx.all_monitors {
        if let Some(target) = ctx.target_hmon {
            if hmon != target {
                return 1;
            }
        }
    }

    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(hmon, &mut mi) == 0 {
        return 1;
    }

    let mut wr: RECT = zeroed();
    if GetWindowRect(hwnd, &mut wr) == 0 {
        return 1;
    }

    // Re-maximize any zoomed window that is still leaving the old taskbar gap
    // at the bottom (or overflowing a newly restored taskbar).
    if wr.bottom < mi.rcWork.bottom - 4 || wr.bottom > mi.rcWork.bottom + 24 {
        ShowWindow(hwnd, SW_MAXIMIZE);
    }
    1
}

fn resnap_maximized_windows(target_hmon: Option<HMONITOR>, all_monitors: bool) {
    let ctx = ResnapCtx {
        target_hmon,
        all_monitors,
    };
    unsafe {
        EnumWindows(Some(resnap_zoomed_proc), &ctx as *const _ as LPARAM);
    }
}

/// Expands monitor `rcWork` to full `rcMonitor` on every monitor whose Windows taskbar
/// is hidden so maximized windows fill 100% of the screen with zero empty bottom gap.
fn reclaim_work_areas(target_monitor: &MonitorInfo, hide_all_monitors: bool) -> bool {
    let monitors = enumerate_monitors();
    let mut any_changed = false;

    if let Ok(mut saved) = SAVED_WORK_AREAS.lock() {
        for m in &monitors {
            let key = mon_key(&m.monitor_rect);
            if !rects_eq(&m.work_rect, &m.monitor_rect)
                && !saved.iter().any(|(k, _)| *k == key)
            {
                saved.push((key, m.work_rect));
            }
        }
    }

    for m in &monitors {
        let should_reclaim = hide_all_monitors || m.hmonitor == target_monitor.hmonitor;
        if should_reclaim {
            if !rects_eq(&m.work_rect, &m.monitor_rect) {
                let mut full_rect = m.monitor_rect;
                unsafe {
                    SystemParametersInfoW(
                        SPI_SETWORKAREA,
                        0,
                        &mut full_rect as *mut _ as *mut _,
                        SPIF_SENDCHANGE,
                    );
                }
                any_changed = true;
            }
        } else if let Ok(saved) = SAVED_WORK_AREAS.lock() {
            let key = mon_key(&m.monitor_rect);
            if let Some((_, orig)) = saved.iter().find(|(k, _)| *k == key) {
                if !rects_eq(&m.work_rect, orig) {
                    let mut restore_rect = *orig;
                    unsafe {
                        SystemParametersInfoW(
                            SPI_SETWORKAREA,
                            0,
                            &mut restore_rect as *mut _ as *mut _,
                            SPIF_SENDCHANGE,
                        );
                    }
                    any_changed = true;
                }
            }
        }
    }

    any_changed
}

fn restore_all_saved_work_areas() {
    RECLAIM_ACTIVE.store(false, Ordering::SeqCst);
    if let Ok(mut guard) = SAVED_WORK_AREAS.lock() {
        let entries: Vec<(MonKey, RECT)> = guard.drain(..).collect();
        drop(guard);
        for (_, mut orig) in entries {
            unsafe {
                SystemParametersInfoW(
                    SPI_SETWORKAREA,
                    0,
                    &mut orig as *mut _ as *mut _,
                    SPIF_SENDCHANGE,
                );
            }
        }
    }
}

pub fn apply_taskbar_mode(
    mode: TaskbarMode,
    target_monitor: &MonitorInfo,
    hide_all_monitors: bool,
    _auto_hide: AutoHideMode,
    _dock_reserved_h: i32,
    reclaim_work_area: bool,
) {
    match mode {
        TaskbarMode::Coexist => {
            restore_taskbar_if_hidden();
        }
        TaskbarMode::HideTaskbar => {
            // Capture original per-monitor work areas BEFORE toggling AppBar state
            let pre_monitors = enumerate_monitors();
            if let Ok(mut saved) = SAVED_WORK_AREAS.lock() {
                for m in &pre_monitors {
                    let key = mon_key(&m.monitor_rect);
                    if !rects_eq(&m.work_rect, &m.monitor_rect)
                        && !saved.iter().any(|(k, _)| *k == key)
                    {
                        saved.push((key, m.work_rect));
                    }
                }
            }

            if reclaim_work_area && hide_all_monitors {
                set_shell_appbar_autohide(true, false);
            } else {
                set_shell_appbar_autohide(false, false);
            }

            set_taskbars_visibility(false, Some(target_monitor.hmonitor), hide_all_monitors);
            TASKBAR_HIDDEN.store(true, Ordering::SeqCst);

            if reclaim_work_area {
                RECLAIM_ACTIVE.store(true, Ordering::SeqCst);
                reclaim_work_areas(target_monitor, hide_all_monitors);
                resnap_maximized_windows(Some(target_monitor.hmonitor), hide_all_monitors);
            } else {
                restore_all_saved_work_areas();
                resnap_maximized_windows(None, true);
            }
        }
    }
}

pub fn enforce_hidden_taskbar_if_needed(target_monitor: &MonitorInfo, hide_all_monitors: bool) {
    if !TASKBAR_HIDDEN.load(Ordering::SeqCst) {
        return;
    }
    set_taskbars_visibility(false, Some(target_monitor.hmonitor), hide_all_monitors);
    if RECLAIM_ACTIVE.load(Ordering::SeqCst)
        && reclaim_work_areas(target_monitor, hide_all_monitors)
    {
        resnap_maximized_windows(Some(target_monitor.hmonitor), hide_all_monitors);
    }
}

pub fn restore_taskbar_if_hidden() {
    let was_hidden = TASKBAR_HIDDEN.swap(false, Ordering::SeqCst);
    set_shell_appbar_autohide(false, false);
    if was_hidden {
        set_taskbars_visibility(true, None, true);
    }
    restore_all_saved_work_areas();
    if was_hidden {
        resnap_maximized_windows(None, true);
    }
}

pub fn force_restore_taskbar() {
    TASKBAR_HIDDEN.store(false, Ordering::SeqCst);
    set_shell_appbar_autohide(false, true);
    set_taskbars_visibility(true, None, true);
    restore_all_saved_work_areas();
    resnap_maximized_windows(None, true);
}

pub fn install_panic_restore_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_taskbar_if_hidden();
        default_hook(info);
    }));
}
