use crate::model::{
    infer_aumid_from_windows_apps_path, is_program_files_windows_apps_path,
    parse_appx_manifest_app_id_and_logo, premul_bgra, IconImage,
};
use crate::win32::{
    from_wide_slice, to_wide, OwnedHandle, OwnedHbitmap, OwnedHdc, OwnedHicon, OwnedScreenDc,
};
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::fs;
use std::mem::{size_of, zeroed};
use std::path::{Path, PathBuf};
use std::ptr::{copy_nonoverlapping, null, null_mut};
use std::sync::Arc;
use std::time::Instant;
use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::Foundation::{BOOL, HWND, INVALID_HANDLE_VALUE, LPARAM, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, GetDC, GetDIBits, GetObjectW, SelectObject, BITMAP,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows_sys::Win32::Graphics::GdiPlus::{
    BitmapData, GdipBitmapLockBits, GdipBitmapUnlockBits, GdipCreateBitmapFromFile,
    GdipDisposeImage, GdipGetImageHeight, GdipGetImageWidth, GdiplusShutdown, GdiplusStartup,
    GdiplusStartupInput, GpBitmap, GpImage, ImageLockModeRead, PixelFormatAlpha, PixelFormatGDI,
    PixelFormatPAlpha, Rect,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, GetFinalPathNameByHandleW, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::UI::Shell::{
    SHCreateItemFromParsingName, SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DrawIconEx, EnumChildWindows, GetClassLongPtrW, GetIconInfo, PrivateExtractIconsW,
    SendMessageTimeoutW, DI_MASK, DI_NORMAL, GCLP_HICON, GCLP_HICONSM, HICON, ICONINFO, ICON_BIG,
    ICON_SMALL, ICON_SMALL2, SMTO_ABORTIFHUNG, SMTO_BLOCK, WM_GETICON,
};

const MAX_CACHE_ENTRIES: usize = 96;
const FAILED_HWND_RETRY_MS: u128 = 1_500;

const IID_ISHELL_ITEM_IMAGE_FACTORY: GUID =
    GUID::from_u128(0xbcc18b79_ba16_442f_80c4_8a59c30c463b);

const PIXEL_FORMAT_32BPP_PARGB: i32 =
    (11 | (32 << 8) | PixelFormatAlpha | PixelFormatPAlpha | PixelFormatGDI) as i32;

#[repr(C)]
struct IShellItemImageFactoryVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_image: unsafe extern "system" fn(*mut c_void, SIZE, i32, *mut HBITMAP) -> HRESULT,
}

pub struct IconCache {
    entries: HashMap<String, Arc<IconImage>>,
    order: VecDeque<String>,
    failed_hwnds: HashMap<isize, Instant>,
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
            failed_hwnds: HashMap::new(),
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
        if key.is_empty() {
            return;
        }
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

    /// Extracts a real icon for a pinned entry. Never caches procedural letter badges,
    /// preventing startup cache poisoning if a package or shortcut resolves later.
    pub fn get_or_extract_pinned(
        &mut self,
        key: &str,
        path: &str,
        icon_override: Option<&str>,
        aumid: Option<&str>,
    ) -> Option<Arc<IconImage>> {
        if let Some(cached) = self.get(key) {
            return Some(cached);
        }

        let extracted = extract_pinned_icon_multi_tier(path, icon_override, aumid)?;
        let arc = Arc::new(extracted);
        self.insert(key.to_string(), arc.clone());
        Some(arc)
    }

    /// Extracts a real icon for a running window. Never caches procedural letter badges,
    /// and throttles retries per HWND so apps that set WM_SETICON or attach UWP CoreWindow
    /// slightly after window creation automatically upgrade to their real icon.
    pub fn get_or_extract_hwnd(
        &mut self,
        key: &str,
        hwnd: HWND,
        exe_path: &str,
        aumid: Option<&str>,
        is_uwp: bool,
    ) -> Option<Arc<IconImage>> {
        if let Some(cached) = self.get(key) {
            return Some(cached);
        }

        let hwnd_key = hwnd as isize;
        if let Some(last_fail) = self.failed_hwnds.get(&hwnd_key) {
            if last_fail.elapsed().as_millis() < FAILED_HWND_RETRY_MS {
                return None;
            }
        }

        let is_packaged = is_uwp || is_program_files_windows_apps_path(exe_path) || aumid.is_some();
        let extracted = if is_packaged {
            aumid
                .and_then(extract_aumid_icon)
                .or_else(|| extract_appx_manifest_logo(exe_path))
                .or_else(|| {
                    infer_aumid_with_disk_manifest(exe_path)
                        .as_deref()
                        .and_then(extract_aumid_icon)
                })
                .or_else(|| extract_hwnd_icon(hwnd, is_uwp))
                .or_else(|| extract_icon_from_file(exe_path))
        } else {
            extract_icon_from_file(exe_path)
                .or_else(|| extract_hwnd_icon(hwnd, false))
                .or_else(|| aumid.and_then(extract_aumid_icon))
                .or_else(|| extract_appx_manifest_logo(exe_path))
        };

        if let Some(img) = extracted {
            self.failed_hwnds.remove(&hwnd_key);
            let arc = Arc::new(img);
            self.insert(key.to_string(), arc.clone());
            Some(arc)
        } else {
            if self.failed_hwnds.len() > 256 {
                self.failed_hwnds.clear();
            }
            self.failed_hwnds.insert(hwnd_key, Instant::now());
            None
        }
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

fn is_icon_visibly_non_empty(img: &IconImage) -> bool {
    if img.width == 0 || img.height == 0 || img.bgra_premul.is_empty() {
        return false;
    }
    let visible_pixels = img
        .bgra_premul
        .iter()
        .filter(|&&px| ((px >> 24) & 0xFF) >= 20)
        .take(12)
        .count();
    visible_pixels >= 8
}

fn normalize_bgra_pixels_to_premul(raw_pixels: &mut [u32]) {
    let has_alpha = raw_pixels.iter().any(|&px| ((px >> 24) & 0xFF) != 0);
    if !has_alpha {
        for px in raw_pixels.iter_mut() {
            let r = ((*px >> 16) & 0xFF) as u8;
            let g = ((*px >> 8) & 0xFF) as u8;
            let b = (*px & 0xFF) as u8;
            *px = premul_bgra(r, g, b, 255);
        }
        return;
    }

    // Detect whether pixels are straight alpha (any channel > alpha) vs already premultiplied.
    let mut definitely_straight = false;
    let mut has_translucent_color = false;
    for &px in raw_pixels.iter() {
        let a = ((px >> 24) & 0xFF) as u8;
        let r = ((px >> 16) & 0xFF) as u8;
        let g = ((px >> 8) & 0xFF) as u8;
        let b = (px & 0xFF) as u8;
        if r > a || g > a || b > a {
            definitely_straight = true;
            break;
        }
        if a > 0 && a < 255 && (r > 0 || g > 0 || b > 0) {
            has_translucent_color = true;
        }
    }

    if definitely_straight || !has_translucent_color {
        for px in raw_pixels.iter_mut() {
            let a = ((*px >> 24) & 0xFF) as u8;
            let r = ((*px >> 16) & 0xFF) as u8;
            let g = ((*px >> 8) & 0xFF) as u8;
            let b = (*px & 0xFF) as u8;
            *px = premul_bgra(r, g, b, a);
        }
    }
}

fn known_uri_or_alias_aumid(path: &str) -> Option<&'static str> {
    let trimmed = path.trim().trim_matches('"');
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("ms-settings:") {
        return Some(
            "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
        );
    }
    if lower.starts_with("bingweather:") {
        return Some("Microsoft.BingWeather_8wekyb3d8bbwe!App");
    }
    let leaf = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    if leaf.eq_ignore_ascii_case("wt.exe") || leaf.eq_ignore_ascii_case("wt") {
        return Some("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App");
    }
    None
}

pub fn infer_aumid_with_disk_manifest(exe_path: &str) -> Option<String> {
    if !is_program_files_windows_apps_path(exe_path) {
        return None;
    }
    let manifest_xml = find_package_manifest_path(exe_path)
        .and_then(|mp| fs::read_to_string(mp).ok());
    infer_aumid_from_windows_apps_path(exe_path, manifest_xml.as_deref())
}

fn extract_pinned_icon_multi_tier(
    path: &str,
    icon_override: Option<&str>,
    aumid: Option<&str>,
) -> Option<IconImage> {
    // Tier 1: Explicit user icon_path override (.png, .ico, .exe, .dll)
    if let Some(ov) = icon_override.map(str::trim).filter(|s| !s.is_empty()) {
        // For ms-settings:, prefer the modern UWP Settings icon via AUMID over legacy control.exe
        let is_legacy_control_fallback = path.trim().to_ascii_lowercase().starts_with("ms-settings:")
            && ov.to_ascii_lowercase().ends_with("control.exe");
        if !is_legacy_control_fallback {
            if let Some(img) = extract_image_via_gdiplus(ov).or_else(|| extract_icon_from_file(ov))
            {
                return Some(img);
            }
        }
    }

    // Tier 2: Explicit AUMID or shell:AppsFolder\<AUMID>
    let trimmed = path.trim().trim_matches('"');
    let lower = trimmed.to_ascii_lowercase();
    if let Some(id) = aumid.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(img) = extract_aumid_icon(id) {
            return Some(img);
        }
    }
    if let Some(idx) = lower.find("appsfolder\\") {
        let id = &trimmed[idx + "appsfolder\\".len()..];
        if let Some(img) = extract_aumid_icon(id) {
            return Some(img);
        }
    }

    // Tier 3: Known system URI / AppExecutionAlias AUMID (Settings, Weather, Terminal)
    if let Some(known_id) = known_uri_or_alias_aumid(trimmed) {
        if let Some(img) = extract_aumid_icon(known_id) {
            return Some(img);
        }
    }

    // Tier 4: MSIX / WindowsApps package path or 0-byte AppExecutionAlias reparse point
    let resolved_target = resolve_reparse_target_path(trimmed);
    let candidate_pkg_path = resolved_target.as_deref().unwrap_or(trimmed);
    if is_program_files_windows_apps_path(candidate_pkg_path) {
        if let Some(inferred_id) = infer_aumid_with_disk_manifest(candidate_pkg_path) {
            if let Some(img) = extract_aumid_icon(&inferred_id) {
                return Some(img);
            }
        }
        if let Some(img) = extract_appx_manifest_logo(candidate_pkg_path) {
            return Some(img);
        }
    }

    // Tier 5: Direct file / .lnk shortcut / Shell item image factory / PE icon
    if let Some(img) = extract_icon_from_file(trimmed) {
        return Some(img);
    }
    if let Some(real_target) = resolved_target.as_deref() {
        if let Some(img) = extract_icon_from_file(real_target) {
            return Some(img);
        }
    }

    // Tier 6: Fallback to icon_override if skipped earlier (e.g., control.exe for Settings)
    if let Some(ov) = icon_override.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(img) = extract_icon_from_file(ov) {
            return Some(img);
        }
    }

    None
}

pub fn extract_aumid_icon(aumid: &str) -> Option<IconImage> {
    let clean = aumid.trim().trim_matches('"');
    if clean.is_empty() {
        return None;
    }
    let parsing_name = if clean.to_ascii_lowercase().starts_with("shell:appsfolder\\") {
        clean.to_string()
    } else {
        format!("shell:AppsFolder\\{clean}")
    };
    extract_shell_item_image(&parsing_name, 64)
}

fn extract_shell_item_image(parsing_name: &str, size: i32) -> Option<IconImage> {
    if parsing_name.is_empty() {
        return None;
    }
    unsafe {
        let wname = to_wide(parsing_name);
        let mut factory_ptr: *mut c_void = null_mut();
        let hr = SHCreateItemFromParsingName(
            wname.as_ptr(),
            null_mut(),
            &IID_ISHELL_ITEM_IMAGE_FACTORY,
            &mut factory_ptr,
        );
        if hr < 0 || factory_ptr.is_null() {
            return None;
        }

        let vtbl = &**(factory_ptr as *mut *const IShellItemImageFactoryVtbl);
        let target_size = SIZE { cx: size, cy: size };
        let mut hbmp: HBITMAP = null_mut();

        let mut img_hr = (vtbl.get_image)(
            factory_ptr,
            target_size,
            SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY,
            &mut hbmp,
        );
        if (img_hr < 0 || hbmp.is_null()) && !parsing_name.starts_with("ms-") {
            hbmp = null_mut();
            img_hr = (vtbl.get_image)(factory_ptr, target_size, SIIGBF_BIGGERSIZEOK, &mut hbmp);
        }

        (vtbl.release)(factory_ptr);

        if img_hr < 0 || hbmp.is_null() {
            return None;
        }
        let _bmp_guard = OwnedHbitmap(hbmp);
        hbitmap_to_icon_image(hbmp).filter(is_icon_visibly_non_empty)
    }
}

fn hbitmap_to_icon_image(hbmp: HBITMAP) -> Option<IconImage> {
    if hbmp.is_null() {
        return None;
    }
    unsafe {
        let mut bm: BITMAP = zeroed();
        if GetObjectW(
            hbmp as _,
            size_of::<BITMAP>() as i32,
            &mut bm as *mut _ as *mut _,
        ) == 0
        {
            return None;
        }
        let w = bm.bmWidth.max(0) as u32;
        let h = bm.bmHeight.unsigned_abs();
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

        let mut raw_pixels = vec![0u32; (w * h) as usize];
        let lines = GetDIBits(
            mem_dc.0,
            hbmp,
            0,
            h,
            raw_pixels.as_mut_ptr() as *mut _,
            &mut bmi,
            DIB_RGB_COLORS,
        );
        if lines == 0 {
            return None;
        }

        normalize_bgra_pixels_to_premul(&mut raw_pixels);
        Some(IconImage {
            width: w,
            height: h,
            bgra_premul: raw_pixels,
        })
    }
}

fn find_package_manifest_path(exe_path: &str) -> Option<PathBuf> {
    let p = Path::new(exe_path);
    for anc in p.ancestors().take(5) {
        let candidate = anc.join("AppxManifest.xml");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn extract_appx_manifest_logo(exe_path: &str) -> Option<IconImage> {
    let manifest_path = find_package_manifest_path(exe_path)?;
    let pkg_dir = manifest_path.parent()?;
    let xml = fs::read_to_string(&manifest_path).ok()?;
    let (_, logo_rel_opt) = parse_appx_manifest_app_id_and_logo(&xml);
    let logo_rel = logo_rel_opt?;

    let rel_norm = logo_rel.replace('/', "\\");
    let full_logo = pkg_dir.join(&rel_norm);
    if full_logo.is_file() {
        if let Some(img) = extract_image_via_gdiplus(&full_logo.to_string_lossy()) {
            return Some(img);
        }
    }

    let asset_dir = full_logo.parent()?;
    let stem = full_logo.file_stem()?.to_string_lossy();
    let ext = full_logo
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_else(|| "png".to_string());

    let preferred_qualifiers = [
        "targetsize-64_altform-unplated",
        "targetsize-64_altform-lightunplated",
        "targetsize-256_altform-unplated",
        "targetsize-48_altform-unplated",
        "targetsize-64",
        "targetsize-256",
        "targetsize-48",
        "scale-200",
        "scale-150",
        "scale-125",
        "scale-100",
        "scale-400",
    ];
    for qual in preferred_qualifiers {
        let candidate = asset_dir.join(format!("{stem}.{qual}.{ext}"));
        if candidate.is_file() {
            if let Some(img) = extract_image_via_gdiplus(&candidate.to_string_lossy()) {
                return Some(img);
            }
        }
    }

    // Scan asset_dir for any MRT qualified PNG matching `<stem>.*.<ext>`
    let prefix = format!("{}.", stem.to_ascii_lowercase());
    let ext_lower = ext.to_ascii_lowercase();
    if let Ok(entries) = fs::read_dir(asset_dir) {
        let mut matches: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                name.starts_with(&prefix) && name.ends_with(&ext_lower) && p.is_file()
            })
            .collect();
        // Prefer unplated icons over plated squares
        matches.sort_by_key(|p| {
            let n = p.to_string_lossy().to_ascii_lowercase();
            if n.contains("unplated") {
                0usize
            } else if n.contains("targetsize") {
                1
            } else {
                2
            }
        });
        for candidate in matches.into_iter().take(4) {
            if let Some(img) = extract_image_via_gdiplus(&candidate.to_string_lossy()) {
                return Some(img);
            }
        }
    }

    None
}

fn extract_image_via_gdiplus(file_path: &str) -> Option<IconImage> {
    let lower = file_path.to_ascii_lowercase();
    if !(lower.ends_with(".png") || lower.ends_with(".ico") || lower.ends_with(".bmp")) {
        return None;
    }
    if !Path::new(file_path).is_file() {
        return None;
    }
    unsafe {
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            DebugEventCallback: 0,
            SuppressBackgroundThread: 0,
            SuppressExternalCodecs: 0,
        };
        let mut token: usize = 0;
        if GdiplusStartup(&mut token, &input, null_mut()) != 0 {
            return None;
        }

        let result = (|| {
            let wpath = to_wide(file_path);
            let mut bmp: *mut GpBitmap = null_mut();
            if GdipCreateBitmapFromFile(wpath.as_ptr(), &mut bmp) != 0 || bmp.is_null() {
                return None;
            }
            let mut w: u32 = 0;
            let mut h: u32 = 0;
            GdipGetImageWidth(bmp as *mut GpImage, &mut w);
            GdipGetImageHeight(bmp as *mut GpImage, &mut h);
            if w == 0 || h == 0 || w > 1024 || h > 1024 {
                GdipDisposeImage(bmp as *mut GpImage);
                return None;
            }

            let rect = Rect {
                X: 0,
                Y: 0,
                Width: w as i32,
                Height: h as i32,
            };
            let mut data: BitmapData = zeroed();
            if GdipBitmapLockBits(
                bmp,
                &rect,
                ImageLockModeRead as u32,
                PIXEL_FORMAT_32BPP_PARGB,
                &mut data,
            ) != 0
                || data.Scan0.is_null()
            {
                GdipDisposeImage(bmp as *mut GpImage);
                return None;
            }

            let mut pixels = vec![0u32; (w * h) as usize];
            for y in 0..h {
                let row_ptr = (data.Scan0 as *const u8).offset((y as isize) * (data.Stride as isize))
                    as *const u32;
                copy_nonoverlapping(row_ptr, pixels.as_mut_ptr().add((y * w) as usize), w as usize);
            }

            GdipBitmapUnlockBits(bmp, &mut data);
            GdipDisposeImage(bmp as *mut GpImage);

            Some(IconImage {
                width: w,
                height: h,
                bgra_premul: pixels,
            })
            .filter(is_icon_visibly_non_empty)
        })();

        GdiplusShutdown(token);
        result
    }
}

pub fn resolve_reparse_target_path(path: &str) -> Option<String> {
    if path.is_empty() || path.contains(':') && !path.contains('\\') && !path.contains('/') {
        return None;
    }
    unsafe {
        let wpath = to_wide(path);
        let handle = OwnedHandle(CreateFileW(
            wpath.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            null_mut(),
        ));
        if handle.0.is_null() || handle.0 == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let len = GetFinalPathNameByHandleW(handle.0, buf.as_mut_ptr(), buf.len() as u32, 0);
        if len == 0 || len as usize >= buf.len() {
            return None;
        }
        let resolved = from_wide_slice(&buf[..len as usize]);
        let clean = resolved.strip_prefix("\\\\?\\").unwrap_or(&resolved);
        if clean.eq_ignore_ascii_case(path) {
            None
        } else {
            Some(clean.to_string())
        }
    }
}

fn extract_icon_at_index(path: &str, index: i32, size: i32) -> Option<IconImage> {
    if path.is_empty()
        || path.starts_with("ms-")
        || path.to_ascii_lowercase().starts_with("shell:")
        || path.to_ascii_lowercase().ends_with(".lnk")
    {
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
        if count > 0 && count != u32::MAX && !hicon.is_null() {
            let _guard = OwnedHicon(hicon);
            return hicon_to_icon_image(hicon);
        }
    }
    None
}

fn extract_icon_from_file(path: &str) -> Option<IconImage> {
    let trimmed = path.trim().trim_matches('"');
    if trimmed.is_empty() || trimmed.starts_with("ms-") {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();

    // Direct image override (.png / .ico / .bmp)
    if let Some(img) = extract_image_via_gdiplus(trimmed) {
        return Some(img);
    }

    // For .lnk shortcuts or 0-byte WindowsApps execution aliases, IShellItemImageFactory
    // resolves advertised MSI icons, Store package icons, and custom shortcut icons at 64x64.
    let is_lnk_or_alias = lower.ends_with(".lnk") || lower.contains("\\microsoft\\windowsapps\\");
    if is_lnk_or_alias {
        if let Some(img) = extract_shell_item_image(trimmed, 64) {
            return Some(img);
        }
    }

    // High-res 64x64 PE RT_GROUP_ICON resource extraction
    if let Some(img) = extract_icon_at_index(trimmed, 0, 64) {
        return Some(img);
    }

    // Modern Shell item image factory fallback (handles shell: paths, MSIX binaries, etc.)
    if !is_lnk_or_alias {
        if let Some(img) = extract_shell_item_image(trimmed, 64) {
            return Some(img);
        }
    }

    // Classic Shell SHGetFileInfoW fallback
    unsafe {
        let wpath = to_wide(trimmed);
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

fn extract_hwnd_icon_direct(hwnd: HWND) -> Option<IconImage> {
    if hwnd.is_null() {
        return None;
    }
    unsafe {
        for msg_param in [ICON_BIG as usize, ICON_SMALL2 as usize, ICON_SMALL as usize] {
            let mut result: usize = 0;
            let ok = SendMessageTimeoutW(
                hwnd,
                WM_GETICON,
                msg_param,
                0,
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                80,
                &mut result,
            );
            if ok != 0 && result != 0 {
                // WM_GETICON does NOT transfer ownership; do not DestroyIcon.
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

unsafe extern "system" fn child_icon_enum_proc(child: HWND, lparam: LPARAM) -> BOOL {
    let out = &mut *(lparam as *mut Option<IconImage>);
    if let Some(img) = extract_hwnd_icon_direct(child) {
        *out = Some(img);
        return 0;
    }
    1
}

fn extract_hwnd_icon(hwnd: HWND, check_children: bool) -> Option<IconImage> {
    if let Some(img) = extract_hwnd_icon_direct(hwnd) {
        return Some(img);
    }
    if check_children && !hwnd.is_null() {
        let mut child_img: Option<IconImage> = None;
        unsafe {
            EnumChildWindows(
                hwnd,
                Some(child_icon_enum_proc),
                &mut child_img as *mut _ as LPARAM,
            );
        }
        if child_img.is_some() {
            return child_img;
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
            return rasterize_hicon_via_draw_icon_ex(hicon, 64, 64);
        }
        let _mask_guard = OwnedHbitmap(info.hbmMask);
        let _color_guard = OwnedHbitmap(info.hbmColor);

        let mut target_w = 64u32;
        let mut target_h = 64u32;

        if !info.hbmColor.is_null() {
            let mut bm: BITMAP = zeroed();
            if GetObjectW(
                info.hbmColor as _,
                size_of::<BITMAP>() as i32,
                &mut bm as *mut _ as *mut _,
            ) != 0
            {
                let w = bm.bmWidth.max(0) as u32;
                let h = bm.bmHeight.unsigned_abs();
                if w > 0 && h > 0 && w <= 512 && h <= 512 {
                    target_w = w;
                    target_h = h;

                    // Fast path for true 32bpp alpha icons
                    let screen_dc = OwnedScreenDc(GetDC(null_mut()));
                    let mem_dc = OwnedHdc(CreateCompatibleDC(screen_dc.0));
                    if !mem_dc.0.is_null() {
                        let mut bmi: BITMAPINFO = zeroed();
                        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                        bmi.bmiHeader.biWidth = w as i32;
                        bmi.bmiHeader.biHeight = -(h as i32);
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
                        if lines > 0 && raw_pixels.iter().any(|&px| ((px >> 24) & 0xFF) != 0) {
                            normalize_bgra_pixels_to_premul(&mut raw_pixels);
                            let candidate = IconImage {
                                width: w,
                                height: h,
                                bgra_premul: raw_pixels,
                            };
                            if is_icon_visibly_non_empty(&candidate) {
                                return Some(candidate);
                            }
                        }
                    }
                }
            }
        }

        // Universal fallback for monochrome, 4/8/16/24-bit palette, DDB, or AND-masked HICONs
        rasterize_hicon_via_draw_icon_ex(hicon, target_w.clamp(16, 256), target_h.clamp(16, 256))
    }
}

unsafe fn rasterize_hicon_via_draw_icon_ex(hicon: HICON, w: u32, h: u32) -> Option<IconImage> {
    let screen_dc = OwnedScreenDc(GetDC(null_mut()));
    let mem_dc = OwnedHdc(CreateCompatibleDC(screen_dc.0));
    if mem_dc.0.is_null() {
        return None;
    }

    let mut bmi: BITMAPINFO = zeroed();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = w as i32;
    bmi.bmiHeader.biHeight = -(h as i32);
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;

    let mut color_bits: *mut c_void = null_mut();
    let color_bmp = OwnedHbitmap(CreateDIBSection(
        screen_dc.0,
        &bmi,
        DIB_RGB_COLORS,
        &mut color_bits,
        null_mut(),
        0,
    ));
    if color_bmp.0.is_null() || color_bits.is_null() {
        return None;
    }

    let count = (w * h) as usize;
    let color_slice = std::slice::from_raw_parts_mut(color_bits as *mut u32, count);
    color_slice.fill(0);

    let old_color = SelectObject(mem_dc.0, color_bmp.0 as _);
    let ok = DrawIconEx(
        mem_dc.0,
        0,
        0,
        hicon,
        w as i32,
        h as i32,
        0,
        null_mut(),
        DI_NORMAL,
    );
    SelectObject(mem_dc.0, old_color);
    if ok == 0 {
        return None;
    }

    let mut pixels = color_slice.to_vec();
    if pixels.iter().any(|&px| ((px >> 24) & 0xFF) != 0) {
        normalize_bgra_pixels_to_premul(&mut pixels);
        return Some(IconImage {
            width: w,
            height: h,
            bgra_premul: pixels,
        })
        .filter(is_icon_visibly_non_empty);
    }

    // GDI masked icon without alpha channel: render DI_MASK (0 = opaque shape, 0xFFFFFF = transparent)
    let mut mask_bits: *mut c_void = null_mut();
    let mask_bmp = OwnedHbitmap(CreateDIBSection(
        screen_dc.0,
        &bmi,
        DIB_RGB_COLORS,
        &mut mask_bits,
        null_mut(),
        0,
    ));
    if mask_bmp.0.is_null() || mask_bits.is_null() {
        return None;
    }
    let mask_slice = std::slice::from_raw_parts_mut(mask_bits as *mut u32, count);
    mask_slice.fill(0x00FF_FFFF);

    let old_mask = SelectObject(mem_dc.0, mask_bmp.0 as _);
    let _ = DrawIconEx(
        mem_dc.0,
        0,
        0,
        hicon,
        w as i32,
        h as i32,
        0,
        null_mut(),
        DI_MASK,
    );
    SelectObject(mem_dc.0, old_mask);

    for (px, &m) in pixels.iter_mut().zip(mask_slice.iter()) {
        let mask_opaque = (m & 0x00FF_FFFF) == 0;
        let r = ((*px >> 16) & 0xFF) as u8;
        let g = ((*px >> 8) & 0xFF) as u8;
        let b = (*px & 0xFF) as u8;
        *px = if mask_opaque || r != 0 || g != 0 || b != 0 {
            premul_bgra(r, g, b, 255)
        } else {
            0
        };
    }

    Some(IconImage {
        width: w,
        height: h,
        bgra_premul: pixels,
    })
    .filter(is_icon_visibly_non_empty)
}
