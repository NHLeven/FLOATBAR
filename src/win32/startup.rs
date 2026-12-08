use crate::config::same_windows_exe_path;
use crate::win32::{from_wide_slice, to_wide};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::thread;
use std::time::Duration;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE,
    REG_SZ,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const RUN_KEY_PATH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "FloatDock";

struct OwnedHkey(HKEY);
impl Drop for OwnedHkey {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
}

pub fn get_startup_registered_path() -> Option<String> {
    unsafe {
        let mut hkey: HKEY = null_mut();
        let subkey = to_wide(RUN_KEY_PATH);
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_READ,
            &mut hkey,
        );
        if status != ERROR_SUCCESS {
            return None;
        }
        let _guard = OwnedHkey(hkey);
        let val_name = to_wide(VALUE_NAME);
        let mut val_type = 0u32;
        let mut size = 0u32;
        let q = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            null_mut(),
            &mut val_type,
            null_mut(),
            &mut size,
        );
        if q != ERROR_SUCCESS || size <= 2 || val_type != REG_SZ {
            return None;
        }
        let wide_len = (size as usize).div_ceil(2) + 1;
        let mut buf = vec![0u16; wide_len];
        let mut actual_size = size;
        let q2 = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            null_mut(),
            &mut val_type,
            buf.as_mut_ptr() as *mut u8,
            &mut actual_size,
        );
        if q2 != ERROR_SUCCESS {
            return None;
        }
        let s = from_wide_slice(&buf);
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }
}

pub fn is_startup_enabled() -> bool {
    get_startup_registered_path().is_some()
}

pub fn set_startup_path(exe_path: &Path) -> Result<(), String> {
    unsafe {
        let subkey = to_wide(RUN_KEY_PATH);
        let val_name = to_wide(VALUE_NAME);
        let command = format!("\"{}\"", exe_path.to_string_lossy());
        let command_w = to_wide(&command);

        let mut hkey: HKEY = null_mut();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            null_mut(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            null_mut(),
            &mut hkey,
            null_mut(),
        );
        if status != ERROR_SUCCESS {
            return Err(format!("RegCreateKeyExW failed with code {status}"));
        }
        let _guard = OwnedHkey(hkey);

        let byte_len = (command_w.len() * std::mem::size_of::<u16>()) as u32;
        let set_status = RegSetValueExW(
            hkey,
            val_name.as_ptr(),
            0,
            REG_SZ,
            command_w.as_ptr() as *const u8,
            byte_len,
        );
        if set_status != ERROR_SUCCESS {
            return Err(format!("RegSetValueExW failed with code {set_status}"));
        }
        Ok(())
    }
}

pub fn set_startup_enabled(enable: bool) -> Result<(), String> {
    if enable {
        let exe = env::current_exe()
            .map_err(|e| format!("Failed resolving executable path: {e}"))?;
        set_startup_path(&exe)?;
        cleanup_legacy_startup_shortcuts();
        Ok(())
    } else {
        unsafe {
            let subkey = to_wide(RUN_KEY_PATH);
            let val_name = to_wide(VALUE_NAME);
            let mut hkey: HKEY = null_mut();
            let status = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            );
            if status != ERROR_SUCCESS {
                return Ok(());
            }
            let _guard = OwnedHkey(hkey);
            let del = RegDeleteValueW(hkey, val_name.as_ptr());
            if del != ERROR_SUCCESS && del != 2 {
                return Err(format!("RegDeleteValueW failed with code {del}"));
            }
            cleanup_legacy_startup_shortcuts();
            Ok(())
        }
    }
}

pub fn sync_startup_path_if_enabled() {
    let Some(reg_path) = get_startup_registered_path() else {
        return;
    };
    let Ok(cur) = env::current_exe() else {
        return;
    };
    let cur_str = cur.to_string_lossy();
    if !same_windows_exe_path(&reg_path, &cur_str) {
        let _ = set_startup_path(&cur);
    }
    cleanup_legacy_startup_shortcuts();
}

pub fn canonical_install_exe_path() -> PathBuf {
    let base = env::var("LOCALAPPDATA")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| env::var("APPDATA").ok().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| "C:\\Users\\Public".to_string());
    PathBuf::from(base).join("FloatDock").join("floatdock.exe")
}

pub fn is_running_from_canonical_install() -> bool {
    let Ok(cur) = env::current_exe() else {
        return false;
    };
    let target = canonical_install_exe_path();
    same_windows_exe_path(&cur.to_string_lossy(), &target.to_string_lossy())
}

pub fn cleanup_legacy_startup_shortcuts() {
    let Ok(appdata) = env::var("APPDATA") else {
        return;
    };
    if appdata.trim().is_empty() {
        return;
    }
    let startup_dir = PathBuf::from(appdata)
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("Startup");
    let Ok(entries) = fs::read_dir(startup_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            let lower = name.to_ascii_lowercase();
            if lower.starts_with("floatdock") && (lower.ends_with(".lnk") || lower.ends_with(".exe")) {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

pub fn install_self_and_relaunch<F: FnOnce()>(stop_existing: F) -> Result<PathBuf, String> {
    let cur = env::current_exe().map_err(|e| format!("Failed resolving current exe: {e}"))?;
    let target = canonical_install_exe_path();

    stop_existing();

    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating install dir {}: {e}", parent.display()))?;
    }

    if !same_windows_exe_path(&cur.to_string_lossy(), &target.to_string_lossy()) {
        let mut last_err = None;
        for _ in 0..15 {
            match fs::copy(&cur, &target) {
                Ok(_) => {
                    last_err = None;
                    break;
                }
                Err(e) => {
                    last_err = Some(e);
                    thread::sleep(Duration::from_millis(150));
                }
            }
        }
        if let Some(e) = last_err {
            return Err(format!(
                "Failed copying to {}: {e}",
                target.to_string_lossy()
            ));
        }
    }

    set_startup_path(&target)?;
    cleanup_legacy_startup_shortcuts();

    unsafe {
        let op = to_wide("open");
        let file = to_wide(&target.to_string_lossy());
        let args = to_wide("--replace");
        ShellExecuteW(
            null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            args.as_ptr(),
            null_mut(),
            SW_SHOWNORMAL,
        );
    }

    Ok(target)
}
