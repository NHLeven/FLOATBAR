use crate::model::SystemSnapshot;
use crate::win32::windows::launch_app;
use std::mem::{size_of, zeroed};
use windows_sys::Win32::Foundation::BOOL;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_LSHIFT, VK_LWIN,
};

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawFileTime {
    low: u32,
    high: u32,
}

impl RawFileTime {
    fn to_u64(self) -> u64 {
        ((self.high as u64) << 32) | (self.low as u64)
    }
}

#[repr(C)]
struct RawMemoryStatusEx {
    dw_length: u32,
    dw_memory_load: u32,
    ull_total_phys: u64,
    ull_avail_phys: u64,
    ull_total_page_file: u64,
    ull_avail_page_file: u64,
    ull_total_virtual: u64,
    ull_avail_virtual: u64,
    ull_avail_extended_virtual: u64,
}

#[repr(C)]
struct RawSystemPowerStatus {
    ac_line_status: u8,
    battery_flag: u8,
    battery_life_percent: u8,
    system_status_flag: u8,
    battery_life_time: u32,
    battery_full_life_time: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetSystemTimes(
        lp_idle_time: *mut RawFileTime,
        lp_kernel_time: *mut RawFileTime,
        lp_user_time: *mut RawFileTime,
    ) -> BOOL;
    fn GlobalMemoryStatusEx(lp_buffer: *mut RawMemoryStatusEx) -> BOOL;
    fn GetSystemPowerStatus(lp_system_power_status: *mut RawSystemPowerStatus) -> BOOL;
}

#[link(name = "user32")]
extern "system" {
    fn LockWorkStation() -> BOOL;
}

pub struct SystemTelemetryTracker {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    last_cpu_pct: u8,
}

impl Default for SystemTelemetryTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemTelemetryTracker {
    pub fn new() -> Self {
        let mut tracker = Self {
            prev_idle: 0,
            prev_kernel: 0,
            prev_user: 0,
            last_cpu_pct: 0,
        };
        let _ = tracker.sample();
        tracker
    }

    pub fn sample(&mut self) -> SystemSnapshot {
        let cpu_pct = unsafe {
            let mut idle = RawFileTime::default();
            let mut kernel = RawFileTime::default();
            let mut user = RawFileTime::default();
            if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
                let i = idle.to_u64();
                let k = kernel.to_u64();
                let u = user.to_u64();
                let pct = if self.prev_kernel > 0 || self.prev_user > 0 {
                    let di = i.saturating_sub(self.prev_idle);
                    let dk = k.saturating_sub(self.prev_kernel);
                    let du = u.saturating_sub(self.prev_user);
                    let total = dk.saturating_add(du);
                    if total > 0 {
                        let busy = total.saturating_sub(di);
                        (((busy as f64) / (total as f64)) * 100.0)
                            .round()
                            .clamp(0.0, 100.0) as u8
                    } else {
                        self.last_cpu_pct
                    }
                } else {
                    0
                };
                self.prev_idle = i;
                self.prev_kernel = k;
                self.prev_user = u;
                self.last_cpu_pct = pct;
                pct
            } else {
                self.last_cpu_pct
            }
        };

        let (ram_pct, ram_used_gb, ram_total_gb) = unsafe {
            let mut mem: RawMemoryStatusEx = zeroed();
            mem.dw_length = size_of::<RawMemoryStatusEx>() as u32;
            if GlobalMemoryStatusEx(&mut mem) != 0 && mem.ull_total_phys > 0 {
                let total_gb = (mem.ull_total_phys as f64) / (1024.0 * 1024.0 * 1024.0);
                let used_bytes = mem.ull_total_phys.saturating_sub(mem.ull_avail_phys);
                let used_gb = (used_bytes as f64) / (1024.0 * 1024.0 * 1024.0);
                (
                    mem.dw_memory_load.min(100) as u8,
                    used_gb as f32,
                    total_gb as f32,
                )
            } else {
                (0, 0.0, 0.0)
            }
        };

        let (has_battery, battery_pct, is_charging) = unsafe {
            let mut pwr: RawSystemPowerStatus = zeroed();
            if GetSystemPowerStatus(&mut pwr) != 0 {
                let present = pwr.battery_flag != 255
                    && (pwr.battery_flag & 128) == 0
                    && pwr.battery_life_percent <= 100;
                if present {
                    let charging = (pwr.battery_flag & 8) != 0 || pwr.ac_line_status == 1;
                    (true, pwr.battery_life_percent.min(100), charging)
                } else {
                    (false, 100, false)
                }
            } else {
                (false, 100, false)
            }
        };

        SystemSnapshot {
            cpu_pct,
            ram_pct,
            ram_used_gb,
            ram_total_gb,
            has_battery,
            battery_pct,
            is_charging,
        }
    }
}

pub fn open_screen_snip() {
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
        // Win + Shift + S (Snipping Tool / Screen Snip overlay)
        let inputs = [
            kb(VK_LWIN, 0),
            kb(VK_LSHIFT, 0),
            kb(0x53, 0), // 'S'
            kb(0x53, KEYEVENTF_KEYUP),
            kb(VK_LSHIFT, KEYEVENTF_KEYUP),
            kb(VK_LWIN, KEYEVENTF_KEYUP),
        ];
        SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32);
    }
}

pub fn open_clipboard_history() {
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
        // Win + V (Windows Clipboard History flyout)
        let inputs = [
            kb(VK_LWIN, 0),
            kb(0x56, 0), // 'V'
            kb(0x56, KEYEVENTF_KEYUP),
            kb(VK_LWIN, KEYEVENTF_KEYUP),
        ];
        SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32);
    }
}

pub fn open_project_display() {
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
        // Win + P (Multi-Display Projection Mode flyout)
        let inputs = [
            kb(VK_LWIN, 0),
            kb(0x50, 0), // 'P'
            kb(0x50, KEYEVENTF_KEYUP),
            kb(VK_LWIN, KEYEVENTF_KEYUP),
        ];
        SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32);
    }
}

pub fn open_display_settings() {
    launch_app("ms-settings:display", None);
}

pub fn open_night_light_settings() {
    launch_app("ms-settings:nightlight", None);
}

pub fn open_power_settings() {
    launch_app("ms-settings:powersleep", None);
}

pub fn open_storage_settings() {
    launch_app("ms-settings:storagesense", None);
}

pub fn lock_pc_native() {
    unsafe {
        let _ = LockWorkStation();
    }
}
