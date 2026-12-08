use crate::config::{AutoHideMode, TaskbarMode};
use crate::win32::dpi::MonitorInfo;
use crate::win32::to_wide;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{MonitorFromWindow, HMONITOR, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, IsWindowVisible, ShowWindow, SystemParametersInfoW, SPIF_SENDCHANGE,
    SPI_GETWORKAREA, SPI_SETWORKAREA, SW_HIDE, SW_SHOW,
};

static TASKBAR_HIDDEN: AtomicBool = AtomicBool::new(false);
static SAVED_PRIMARY_WORK_AREA: Mutex<Option<RECT>> = Mutex::new(None);

pub fn is_windows_taskbar_autohide() -> bool {
    unsafe {
        let mut abd = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: null_mut(),
            uCallbackMessage: 0,
            uEdge: 0,
            rc: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            lParam: 0,
        };
        let state = SHAppBarMessage(ABM_GETSTATE, &mut abd);
        (state & ABS_AUTOHIDE as usize) != 0
    }
}

pub fn is_taskbar_currently_hidden() -> bool {
    TASKBAR_HIDDEN.load(Ordering::SeqCst)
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

fn update_primary_work_area(
    target_monitor: &MonitorInfo,
    auto_hide: AutoHideMode,
    dock_reserved_h: i32,
) {
    if !target_monitor.is_primary {
        return;
    }
    unsafe {
        if let Ok(mut guard) = SAVED_PRIMARY_WORK_AREA.lock() {
            if guard.is_none() {
                let mut current_work: RECT = zeroed();
                if SystemParametersInfoW(
                    SPI_GETWORKAREA,
                    0,
                    &mut current_work as *mut _ as *mut _,
                    0,
                ) != 0
                {
                    *guard = Some(current_work);
                } else {
                    *guard = Some(target_monitor.work_rect);
                }
            }
        }

        let mut new_work = target_monitor.monitor_rect;
        if auto_hide == AutoHideMode::Never {
            let max_reserve = (target_monitor.height() / 3).max(40);
            let reserve = dock_reserved_h.clamp(0, max_reserve);
            new_work.bottom = (target_monitor.monitor_rect.bottom - reserve)
                .max(target_monitor.monitor_rect.top + 120);
        }

        SystemParametersInfoW(
            SPI_SETWORKAREA,
            0,
            &mut new_work as *mut _ as *mut _,
            SPIF_SENDCHANGE,
        );
    }
}

fn restore_primary_work_area_if_saved() {
    if let Ok(mut guard) = SAVED_PRIMARY_WORK_AREA.lock() {
        if let Some(mut orig) = guard.take() {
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
    auto_hide: AutoHideMode,
    dock_reserved_h: i32,
    reclaim_work_area: bool,
) {
    match mode {
        TaskbarMode::Coexist => {
            restore_taskbar_if_hidden();
        }
        TaskbarMode::HideTaskbar => {
            set_taskbars_visibility(false, Some(target_monitor.hmonitor), hide_all_monitors);
            TASKBAR_HIDDEN.store(true, Ordering::SeqCst);
            if reclaim_work_area {
                update_primary_work_area(target_monitor, auto_hide, dock_reserved_h);
            } else {
                restore_primary_work_area_if_saved();
            }
        }
    }
}

pub fn enforce_hidden_taskbar_if_needed(target_monitor: &MonitorInfo, hide_all_monitors: bool) {
    if TASKBAR_HIDDEN.load(Ordering::SeqCst) {
        set_taskbars_visibility(false, Some(target_monitor.hmonitor), hide_all_monitors);
    }
}

pub fn restore_taskbar_if_hidden() {
    restore_primary_work_area_if_saved();
    if TASKBAR_HIDDEN.swap(false, Ordering::SeqCst) {
        set_taskbars_visibility(true, None, true);
    }
}

pub fn force_restore_taskbar() {
    restore_primary_work_area_if_saved();
    set_taskbars_visibility(true, None, true);
    TASKBAR_HIDDEN.store(false, Ordering::SeqCst);
}

pub fn install_panic_restore_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_taskbar_if_hidden();
        default_hook(info);
    }));
}
