pub mod app;
pub mod audio;
pub mod dpi;
pub mod icons;
pub mod preview;
pub mod startup;
pub mod system;
pub mod taskbar;
pub mod text;
pub mod tray;
pub mod weather;
pub mod windows;

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Graphics::Gdi::{DeleteDC, DeleteObject, ReleaseDC, HBITMAP, HDC};
use windows_sys::Win32::UI::Accessibility::{UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

pub fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn from_wide_slice(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub struct OwnedHdc(pub HDC);

impl Drop for OwnedHdc {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DeleteDC(self.0);
            }
        }
    }
}

pub struct OwnedScreenDc(pub HDC);

impl Drop for OwnedScreenDc {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                ReleaseDC(null_mut(), self.0);
            }
        }
    }
}

pub struct OwnedHbitmap(pub HBITMAP);

impl Drop for OwnedHbitmap {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
}

pub struct OwnedHicon(pub HICON);

impl Drop for OwnedHicon {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DestroyIcon(self.0);
            }
        }
    }
}

pub struct OwnedHandle(pub HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

pub struct OwnedWinEventHook(pub HWINEVENTHOOK);

impl Drop for OwnedWinEventHook {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                UnhookWinEvent(self.0);
            }
        }
    }
}
