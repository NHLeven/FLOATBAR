use crate::win32::{to_wide, OwnedScreenDc};
use std::mem::size_of;
use std::ptr::null_mut;
use windows_sys::core::HRESULT;
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetDC, GetDeviceCaps, GetMonitorInfoW, MonitorFromPoint,
    MonitorFromWindow, HDC, HMONITOR, LOGPIXELSX, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT;
use windows_sys::Win32::UI::WindowsAndMessaging::{SetProcessDPIAware, MONITORINFOF_PRIMARY};

#[derive(Clone, Copy)]
pub struct MonitorInfo {
    pub index: usize,
    pub hmonitor: HMONITOR,
    pub monitor_rect: RECT,
    pub work_rect: RECT,
    pub dpi_scale: f32,
    pub is_primary: bool,
}

impl MonitorInfo {
    pub fn width(&self) -> i32 {
        (self.monitor_rect.right - self.monitor_rect.left).max(320)
    }

    pub fn height(&self) -> i32 {
        (self.monitor_rect.bottom - self.monitor_rect.top).max(240)
    }

    pub fn label(&self) -> String {
        if self.is_primary {
            format!(
                "Màn hình {} — {}×{} (Chính)",
                self.index + 1,
                self.width(),
                self.height()
            )
        } else {
            format!(
                "Màn hình {} — {}×{}",
                self.index + 1,
                self.width(),
                self.height()
            )
        }
    }
}

pub fn enable_per_monitor_v2_dpi() {
    unsafe {
        let user32 = GetModuleHandleW(to_wide("user32.dll").as_ptr());
        if !user32.is_null() {
            let proc = GetProcAddress(user32, b"SetProcessDpiAwarenessContext\0".as_ptr());
            if let Some(addr) = proc {
                type SetCtxFn = unsafe extern "system" fn(DPI_AWARENESS_CONTEXT) -> BOOL;
                let func: SetCtxFn = std::mem::transmute(addr);
                if func(-4isize as DPI_AWARENESS_CONTEXT) != 0 {
                    return;
                }
            }
        }
        SetProcessDPIAware();
    }
}

fn get_dpi_for_monitor_dynamic(hmon: HMONITOR) -> Option<u32> {
    if hmon.is_null() {
        return None;
    }
    unsafe {
        let shcore_name = to_wide("shcore.dll");
        let mut shcore = GetModuleHandleW(shcore_name.as_ptr());
        if shcore.is_null() {
            shcore = LoadLibraryW(shcore_name.as_ptr());
        }
        if !shcore.is_null() {
            if let Some(addr) = GetProcAddress(shcore, b"GetDpiForMonitor\0".as_ptr()) {
                type GetDpiFn =
                    unsafe extern "system" fn(HMONITOR, i32, *mut u32, *mut u32) -> HRESULT;
                let func: GetDpiFn = std::mem::transmute(addr);
                let mut dx = 0u32;
                let mut dy = 0u32;
                if func(hmon, 0, &mut dx, &mut dy) >= 0 && dx >= 72 {
                    return Some(dx);
                }
            }
        }
    }
    None
}

fn get_dpi_for_window_dynamic(hwnd: HWND) -> Option<u32> {
    if hwnd.is_null() {
        return None;
    }
    unsafe {
        let user32 = GetModuleHandleW(to_wide("user32.dll").as_ptr());
        if !user32.is_null() {
            if let Some(addr) = GetProcAddress(user32, b"GetDpiForWindow\0".as_ptr()) {
                type GetWinDpiFn = unsafe extern "system" fn(HWND) -> u32;
                let func: GetWinDpiFn = std::mem::transmute(addr);
                let dpi = func(hwnd);
                if dpi >= 72 {
                    return Some(dpi);
                }
            }
        }
    }
    None
}

fn fallback_screen_dpi() -> u32 {
    unsafe {
        let hdc = OwnedScreenDc(GetDC(null_mut()));
        if hdc.0.is_null() {
            96
        } else {
            (GetDeviceCaps(hdc.0, LOGPIXELSX as i32) as u32).max(72)
        }
    }
}

unsafe extern "system" fn enum_monitors_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let list = &mut *(lparam as *mut Vec<MonitorInfo>);
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        rcMonitor: RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        rcWork: RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
        },
        dwFlags: 0,
    };
    if GetMonitorInfoW(hmon, &mut mi) != 0 {
        let dpi = get_dpi_for_monitor_dynamic(hmon).unwrap_or_else(fallback_screen_dpi);
        list.push(MonitorInfo {
            index: 0,
            hmonitor: hmon,
            monitor_rect: mi.rcMonitor,
            work_rect: mi.rcWork,
            dpi_scale: (dpi as f32 / 96.0).clamp(0.75, 4.0),
            is_primary: (mi.dwFlags & MONITORINFOF_PRIMARY) != 0,
        });
    }
    1
}

pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    unsafe {
        let mut monitors: Vec<MonitorInfo> = Vec::new();
        EnumDisplayMonitors(
            null_mut(),
            null_mut(),
            Some(enum_monitors_proc),
            &mut monitors as *mut _ as LPARAM,
        );

        if monitors.is_empty() {
            let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                rcMonitor: RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                },
                rcWork: RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1032,
                },
                dwFlags: MONITORINFOF_PRIMARY,
            };
            if !hmon.is_null() {
                GetMonitorInfoW(hmon, &mut mi);
            }
            let dpi = get_dpi_for_monitor_dynamic(hmon).unwrap_or_else(fallback_screen_dpi);
            monitors.push(MonitorInfo {
                index: 0,
                hmonitor: hmon,
                monitor_rect: mi.rcMonitor,
                work_rect: mi.rcWork,
                dpi_scale: (dpi as f32 / 96.0).clamp(0.75, 4.0),
                is_primary: true,
            });
        }

        // Deterministic left-to-right, top-to-bottom sort
        monitors.sort_by_key(|m| (m.monitor_rect.left, m.monitor_rect.top));
        for (i, m) in monitors.iter_mut().enumerate() {
            m.index = i;
        }
        monitors
    }
}

pub fn select_monitor(preferred_index: Option<usize>, hwnd_for_dpi: Option<HWND>) -> (MonitorInfo, Vec<MonitorInfo>) {
    let monitors = enumerate_monitors();
    let mut chosen = if let Some(idx) = preferred_index {
        monitors.get(idx).copied()
    } else {
        monitors.iter().find(|m| m.is_primary).copied()
    }
    .unwrap_or(monitors[0]);

    // Refine DPI from HWND if window is currently positioned on this exact monitor
    if let Some(hwnd) = hwnd_for_dpi {
        if !hwnd.is_null() {
            let cur_mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY) };
            if cur_mon == chosen.hmonitor {
                if let Some(win_dpi) = get_dpi_for_window_dynamic(hwnd) {
                    chosen.dpi_scale = (win_dpi as f32 / 96.0).clamp(0.75, 4.0);
                }
            }
        }
    }

    (chosen, monitors)
}
