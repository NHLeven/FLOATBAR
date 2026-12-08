use crate::model::{premul_bgra, IconImage};
use crate::win32::{to_wide, OwnedHbitmap, OwnedHdc, OwnedHicon, OwnedScreenDc};
use std::collections::{HashMap, VecDeque};
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::Arc;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, GetDC, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS,
};
use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClassLongPtrW, GetIconInfo, PrivateExtractIconsW, SendMessageTimeoutW, GCLP_HICON,
    GCLP_HICONSM, HICON, ICONINFO, ICON_BIG, ICON_SMALL2, SMTO_ABORTIFHUNG, SMTO_BLOCK,
    WM_GETICON,
};

const MAX_CACHE_ENTRIES: usize = 64;

pub struct IconCache {
    entries: HashMap<String, Arc<IconImage>>,
    order: VecDeque<String>,
}

impl Default for IconCache {
    fn default() -> Self {
        Self::new()
    }
}

impl IconCache {
    pub fn new() -> Self {
        Self {
            entries: HashMap::with_capacity(MAX_CACHE_ENTRIES),
            order: VecDeque::with_capacity(MAX_CACHE_ENTRIES),
        }
    }

    pub fn get(&mut self, key: &str) -> Option<Arc<IconImage>> {
        if let Some(icon) = self.entries.get(key).cloned() {
            if let Some(pos) = self.order.iter().position(|k| k == key) {
                self.order.remove(pos);
                self.order.push_back(key.to_string());
            }
            Some(icon)
        } else {
            None
        }
    }

    pub fn insert(&mut self, key: String, icon: Arc<IconImage>) {
        if self.entries.contains_key(&key) {
            self.entries.insert(key.clone(), icon);
            if let Some(pos) = self.order.iter().position(|k| k == &key) {
                self.order.remove(pos);
            }
            self.order.push_back(key);
            return;
        }
        while self.entries.len() >= MAX_CACHE_ENTRIES {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, icon);
    }

    pub fn get_or_extract_path(
        &mut self,
        key: &str,
        path: &str,
        icon_override: Option<&str>,
        title: &str,
    ) -> Arc<IconImage> {
        if let Some(cached) = self.get(key) {
            return cached;
        }
        let target = icon_override.unwrap_or(path);
        let extracted = extract_icon_from_file(target)
            .or_else(|| {
                if target != path {
                    extract_icon_from_file(path)
                } else {
                    None
                }
            })
            .unwrap_or_else(|| IconImage::procedural_app_badge(title, 7, 64));

        let arc = Arc::new(extracted);
        self.insert(key.to_string(), arc.clone());
        arc
    }

    pub fn get_or_extract_hwnd(
        &mut self,
        key: &str,
        hwnd: HWND,
        exe_path: &str,
        title: &str,
        prefer_hwnd: bool,
    ) -> Arc<IconImage> {
        if let Some(cached) = self.get(key) {
            return cached;
        }

        let extracted = if prefer_hwnd {
            extract_hwnd_icon(hwnd)
                .or_else(|| extract_icon_from_file(exe_path))
                .unwrap_or_else(|| IconImage::procedural_app_badge(title, 19, 64))
        } else {
            extract_icon_from_file(exe_path)
                .or_else(|| extract_hwnd_icon(hwnd))
                .unwrap_or_else(|| IconImage::procedural_app_badge(title, 19, 64))
        };

        let arc = Arc::new(extracted);
        self.insert(key.to_string(), arc.clone());
        arc
    }
}

pub fn load_recycle_bin_icon() -> Arc<IconImage> {
    let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
    let imageres = format!("{sys_root}\\System32\\imageres.dll");
    let shell32 = format!("{sys_root}\\System32\\shell32.dll");

    if let Some(img) = extract_icon_at_index(&imageres, 54, 64)
        .or_else(|| extract_icon_at_index(&shell32, 31, 64))
    {
        return Arc::new(img);
    }
    Arc::new(IconImage::recycle_bin_icon(64))
}

fn extract_icon_at_index(path: &str, index: i32, size: i32) -> Option<IconImage> {
    if path.is_empty() || path.starts_with("ms-") {
        return None;
    }
    unsafe {
        let wpath = to_wide(path);
        let mut hicon: HICON = null_mut();
        let mut icon_id: u32 = 0;
        let count = PrivateExtractIconsW(
            wpath.as_ptr(),
            index,
            size,
            size,
            &mut hicon,
            &mut icon_id,
            1,
            0,
        );
        if count > 0 && !hicon.is_null() {
            let _guard = OwnedHicon(hicon);
            return hicon_to_icon_image(hicon);
        }
    }
    None
}

fn extract_icon_from_file(path: &str) -> Option<IconImage> {
    if path.is_empty() || path.starts_with("ms-") {
        return None;
    }
    if let Some(img) = extract_icon_at_index(path, 0, 64) {
        return Some(img);
    }
    unsafe {
        let wpath = to_wide(path);
        let mut sfi: SHFILEINFOW = zeroed();
        let res = SHGetFileInfoW(
            wpath.as_ptr(),
            0,
            &mut sfi,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res != 0 && !sfi.hIcon.is_null() {
            let _guard = OwnedHicon(sfi.hIcon);
            return hicon_to_icon_image(sfi.hIcon);
        }
    }
    None
}

fn extract_hwnd_icon(hwnd: HWND) -> Option<IconImage> {
    if hwnd.is_null() {
        return None;
    }
    unsafe {
        for msg_param in [ICON_BIG as usize, ICON_SMALL2 as usize] {
            let mut result: usize = 0;
            let ok = SendMessageTimeoutW(
                hwnd,
                WM_GETICON,
                msg_param,
                0,
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                100,
                &mut result,
            );
            if ok != 0 && result != 0 {
                // Note: WM_GETICON does NOT transfer ownership; do not DestroyIcon.
                if let Some(img) = hicon_to_icon_image(result as HICON) {
                    return Some(img);
                }
            }
        }
        for cls_idx in [GCLP_HICON, GCLP_HICONSM] {
            let ptr = GetClassLongPtrW(hwnd, cls_idx);
            if ptr != 0 {
                if let Some(img) = hicon_to_icon_image(ptr as HICON) {
                    return Some(img);
                }
            }
        }
    }
    None
}

pub fn hicon_to_icon_image(hicon: HICON) -> Option<IconImage> {
    if hicon.is_null() {
        return None;
    }
    unsafe {
        let mut info: ICONINFO = zeroed();
        if GetIconInfo(hicon, &mut info) == 0 {
            return None;
        }
        let _mask_guard = OwnedHbitmap(info.hbmMask);
        let _color_guard = OwnedHbitmap(info.hbmColor);

        if info.hbmColor.is_null() {
            return None;
        }

        let mut bm: BITMAP = zeroed();
        if GetObjectW(
            info.hbmColor as _,
            size_of::<BITMAP>() as i32,
            &mut bm as *mut _ as *mut _,
        ) == 0
        {
            return None;
        }

        let w = bm.bmWidth.max(0) as u32;
        let h = bm.bmHeight.max(0) as u32;
        if w == 0 || h == 0 || w > 512 || h > 512 {
            return None;
        }

        let screen_dc = OwnedScreenDc(GetDC(null_mut()));
        let mem_dc = OwnedHdc(CreateCompatibleDC(screen_dc.0));
        if mem_dc.0.is_null() {
            return None;
        }

        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w as i32;
        bmi.bmiHeader.biHeight = -(h as i32); // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let count = (w * h) as usize;
        let mut raw_pixels = vec![0u32; count];
        let lines = GetDIBits(
            mem_dc.0,
            info.hbmColor,
            0,
            h,
            raw_pixels.as_mut_ptr() as *mut _,
            &mut bmi,
            DIB_RGB_COLORS,
        );
        if lines == 0 {
            return None;
        }

        let has_alpha = raw_pixels.iter().any(|&px| ((px >> 24) & 0xFF) != 0);
        if !has_alpha && !info.hbmMask.is_null() {
            let mut mask_pixels = vec![0u32; count];
            let mut mask_bmi: BITMAPINFO = zeroed();
            mask_bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            mask_bmi.bmiHeader.biWidth = w as i32;
            mask_bmi.bmiHeader.biHeight = -(h as i32);
            mask_bmi.bmiHeader.biPlanes = 1;
            mask_bmi.bmiHeader.biBitCount = 32;
            mask_bmi.bmiHeader.biCompression = BI_RGB;

            let m_lines = GetDIBits(
                mem_dc.0,
                info.hbmMask,
                0,
                h,
                mask_pixels.as_mut_ptr() as *mut _,
                &mut mask_bmi,
                DIB_RGB_COLORS,
            );
            if m_lines > 0 {
                for (px, &m) in raw_pixels.iter_mut().zip(mask_pixels.iter()) {
                    let transparent = (m & 0x00FF_FFFF) != 0;
                    let r = ((*px >> 16) & 0xFF) as u8;
                    let g = ((*px >> 8) & 0xFF) as u8;
                    let b = (*px & 0xFF) as u8;
                    *px = if transparent {
                        0
                    } else {
                        premul_bgra(r, g, b, 255)
                    };
                }
                return Some(IconImage {
                    width: w,
                    height: h,
                    bgra_premul: raw_pixels,
                });
            }
        }

        for px in &mut raw_pixels {
            let a = ((*px >> 24) & 0xFF) as u8;
            let r = ((*px >> 16) & 0xFF) as u8;
            let g = ((*px >> 8) & 0xFF) as u8;
            let b = (*px & 0xFF) as u8;
            *px = premul_bgra(r, g, b, a);
        }

        Some(IconImage {
            width: w,
            height: h,
            bgra_premul: raw_pixels,
        })
    }
}
