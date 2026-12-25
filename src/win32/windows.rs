use crate::config::PinnedApp;
use crate::model::{
    canonical_app_key, is_program_files_windows_apps_path, normalize_app_key, RunningAppGroup,
};
use crate::win32::dpi::MonitorInfo;
use crate::win32::icons::{
    infer_aumid_with_disk_manifest, known_uri_or_alias_aumid, resolve_reparse_target_path,
    IconCache,
};
use crate::win32::{from_wide_slice, to_wide, OwnedHandle, OwnedWinEventHook};
use std::collections::HashMap;
use std::env;
use std::ffi::c_void;
use std::fs;
use std::mem::{size_of, zeroed};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::Foundation::{BOOL, HANDLE, HWND, LPARAM, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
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
    BringWindowToTop, EnumChildWindows, EnumWindows, GetClassNameW, GetForegroundWindow,
    GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, PostMessageW,
    SetForegroundWindow, ShowWindow, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_CREATE,
    EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_SHOW,
    EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, GWL_EXSTYLE, GW_OWNER, SW_MINIMIZE, SW_RESTORE, SW_SHOWNORMAL,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_CLOSE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

#[link(name = "shell32")]
extern "system" {
    fn SHGetPropertyStoreForWindow(
        hwnd: HWND,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> HRESULT;
}

#[link(name = "ole32")]
extern "system" {
    fn PropVariantClear(pvar: *mut RawPropVariant) -> HRESULT;
}

const IID_IPROPERTY_STORE: GUID = GUID::from_u128(0x886d8eeb_8cf2_4446_8d02_cdba1dbdcf99);

#[repr(C)]
struct PropertyKey {
    fmtid: GUID,
    pid: u32,
}

const PKEY_APP_USER_MODEL_ID: PropertyKey = PropertyKey {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};

#[repr(C)]
struct RawPropVariant {
    vt: u16,
    w_reserved1: u16,
    w_reserved2: u16,
    w_reserved3: u16,
    ptr_val: *mut u16,
    extra_pad: u64,
}

#[repr(C)]
struct IPropertyStoreVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_count: usize,
    get_at: usize,
    get_value:
        unsafe extern "system" fn(*mut c_void, *const PropertyKey, *mut RawPropVariant) -> HRESULT,
}

/// Queries `PKEY_AppUserModel_ID` directly from the window's `IPropertyStore`.
/// Crucial for minimized & PLM-suspended UWP `ApplicationFrameHostWindow`s (such as Xbox, Store,
/// Settings, Photos) where Windows unparents the child `CoreWindow` on minimize while retaining
/// the true AUMID on the top-level frame window property store.
fn get_window_property_aumid(hwnd: HWND) -> Option<String> {
    if hwnd.is_null() {
        return None;
    }
    unsafe {
        let mut store_ptr: *mut c_void = null_mut();
        let hr = SHGetPropertyStoreForWindow(hwnd, &IID_IPROPERTY_STORE, &mut store_ptr);
        if hr < 0 || store_ptr.is_null() {
            return None;
        }
        let vtbl = &**(store_ptr as *mut *const IPropertyStoreVtbl);
        let mut pv: RawPropVariant = zeroed();
        let val_hr = (vtbl.get_value)(store_ptr, &PKEY_APP_USER_MODEL_ID, &mut pv);
        let mut result: Option<String> = None;
        if val_hr >= 0 {
            // VT_LPWSTR (31) or VT_BSTR (8)
            if (pv.vt == 31 || pv.vt == 8) && !pv.ptr_val.is_null() {
                let mut len = 0usize;
                while len < 512 && *pv.ptr_val.add(len) != 0 {
                    len += 1;
                }
                if len > 0 {
                    let slice = std::slice::from_raw_parts(pv.ptr_val, len);
                    let s = String::from_utf16_lossy(slice).trim().to_string();
                    if !s.is_empty() {
                        result = Some(s);
                    }
                }
            }
            let _ = PropVariantClear(&mut pv);
        }
        (vtbl.release)(store_ptr);
        result
    }
}

type GetApplicationUserModelIdFn =
    unsafe extern "system" fn(HANDLE, *mut u32, *mut u16) -> i32;

fn resolve_get_aumid_fn() -> Option<GetApplicationUserModelIdFn> {
    static FN_CACHE: OnceLock<Option<GetApplicationUserModelIdFn>> = OnceLock::new();
    *FN_CACHE.get_or_init(|| unsafe {
        let kernel32 = GetModuleHandleW(to_wide("kernel32.dll").as_ptr());
        if kernel32.is_null() {
            return None;
        }
        let proc = GetProcAddress(kernel32, b"GetApplicationUserModelId\0".as_ptr());
        proc.map(|f| std::mem::transmute::<_, GetApplicationUserModelIdFn>(f))
    })
}

fn get_process_aumid_by_pid(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let get_aumid = resolve_get_aumid_fn()?;
    unsafe {
        let proc_handle = OwnedHandle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid));
        if proc_handle.0.is_null() {
            return None;
        }
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let status = get_aumid(proc_handle.0, &mut len, buf.as_mut_ptr());
        if status == 0 && len > 1 {
            let s = from_wide_slice(&buf[..len as usize]);
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

struct ChildAumidQuery {
    host_pid: u32,
    found_aumid: Option<String>,
}

unsafe extern "system" fn enum_child_aumid_proc(child: HWND, lparam: LPARAM) -> BOOL {
    let query = &mut *(lparam as *mut ChildAumidQuery);
    let mut child_pid: u32 = 0;
    GetWindowThreadProcessId(child, &mut child_pid);
    if child_pid != 0 && child_pid != query.host_pid {
        if let Some(aumid) = get_process_aumid_by_pid(child_pid) {
            query.found_aumid = Some(aumid);
            return 0;
        }
    }
    1
}

fn get_window_aumid(hwnd: HWND, exe_path: &str, is_uwp: bool) -> Option<String> {
    let prop_aumid = get_window_property_aumid(hwnd);
    if let Some(ref id) = prop_aumid {
        if id.contains('!') {
            return Some(id.clone());
        }
    }

    unsafe {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if let Some(aumid) = get_process_aumid_by_pid(pid) {
            if !is_uwp || !aumid.to_ascii_lowercase().contains("applicationframehost") {
                return Some(aumid);
            }
        }
        if is_uwp {
            let mut query = ChildAumidQuery {
                host_pid: pid,
                found_aumid: None,
            };
            EnumChildWindows(
                hwnd,
                Some(enum_child_aumid_proc),
                &mut query as *mut _ as LPARAM,
            );
            if query.found_aumid.is_some() {
                return query.found_aumid;
            }
            if prop_aumid.is_some() {
                return prop_aumid;
            }
        }
    }
    infer_aumid_with_disk_manifest(exe_path)
        .or_else(|| known_uri_or_alias_aumid(exe_path).map(|s| s.to_string()))
}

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

pub fn is_window_cloaked(hwnd: HWND) -> bool {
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
            | "Windows.UI.Input.InputSite.WindowClass"
            | "FloatDockWindowClass"
            | "FloatDockPreviewWindowClass"
    )
}

fn is_ignored_background_shell_exe(base_key: &str) -> bool {
    matches!(
        base_key,
        "textinputhost"
            | "searchhost"
            | "searchapp"
            | "startmenuexperiencehost"
            | "shellexperiencehost"
            | "lockapp"
            | "widgets"
            | "gamebarftserver"
            | "xboxgamebarwidgets"
    )
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam as *mut EnumContext);
    if hwnd == ctx.own_hwnd || IsWindowVisible(hwnd) == 0 {
        return 1;
    }

    // Windows DWM sets DWMWA_CLOAKED on minimized UWP / WinUI / Xbox windows to suspend
    // swapchain composition while minimized on the taskbar. Only skip cloaked windows
    // when they are NOT minimized (`IsIconic(hwnd) == 0`), so minimized Xbox & Store apps
    // remain visible and restorable on FloatDock.
    let is_minimized = IsIconic(hwnd) != 0;
    if !is_minimized && is_window_cloaked(hwnd) {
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
    if is_ignored_background_shell_exe(&base_key) {
        return 1;
    }

    let is_uwp = base_key == "applicationframehost";
    let aumid = get_window_aumid(hwnd, &exe_path, is_uwp);

    let raw_key = if let Some(ref id) = aumid {
        if id.contains('!') {
            id.clone()
        } else if is_uwp {
            format!("uwp:{}", title.trim().to_ascii_lowercase())
        } else {
            base_key
        }
    } else if is_uwp {
        format!("uwp:{}", title.trim().to_ascii_lowercase())
    } else {
        base_key
    };
    let key = canonical_app_key(&raw_key);

    let is_active = hwnd == ctx.fg_hwnd && !is_minimized;
    let hwnd_val = hwnd as isize;

    if let Some(&idx) = ctx.index_by_key.get(&key) {
        let g = &mut ctx.groups[idx];
        g.hwnds.push(hwnd_val);
        g.window_titles.push((hwnd_val, title.clone()));
        if is_active {
            g.is_active = true;
            g.title = title;
        }
        if g.aumid.is_none() && aumid.is_some() {
            g.aumid = aumid;
        }
        if g.icon.is_none() {
            g.icon = ctx.icon_cache.get_or_extract_hwnd(
                &key,
                hwnd,
                &exe_path,
                g.aumid.as_deref(),
                is_uwp,
            );
        }
    } else {
        let icon = ctx
            .icon_cache
            .get_or_extract_hwnd(&key, hwnd, &exe_path, aumid.as_deref(), is_uwp);
        let idx = ctx.groups.len();
        ctx.index_by_key.insert(key.clone(), idx);
        ctx.groups.push(RunningAppGroup {
            key,
            title: title.clone(),
            exe_path,
            aumid,
            hwnds: vec![hwnd_val],
            window_titles: vec![(hwnd_val, title)],
            is_active,
            icon,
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

/// Auto-repairs legacy or restricted pinned app entries in `config.json`:
/// - Repairs broken `Microsoft.GamingApp_8wekyb3d8bbwe!App` AUMIDs to `Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App`.
/// - Converts direct `C:\Program Files\WindowsApps\<Package>\...` and `C:\XboxGames\...` MSIXVC
///   binaries into durable `shell:AppsFolder\<AUMID>` targets.
/// - Updates stale Squirrel `app-<old_version>\<Exe>.exe` paths to the latest installed version.
pub fn heal_pinned_app_target(p: &mut PinnedApp) -> bool {
    let mut changed = false;
    let trimmed = p.path.trim().trim_matches('"').to_string();
    let lower_path = trimmed.to_ascii_lowercase();

    // 1. Repair invalid `!App` Xbox AUMID from older heuristic
    if let Some(ref cur_aumid) = p.aumid {
        if cur_aumid.eq_ignore_ascii_case("Microsoft.GamingApp_8wekyb3d8bbwe!App") {
            p.aumid = Some("Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App".to_string());
            changed = true;
        }
    }
    if lower_path.eq_ignore_ascii_case("shell:appsfolder\\microsoft.gamingapp_8wekyb3d8bbwe!app") {
        let fixed_aumid = "Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App".to_string();
        p.path = format!("shell:AppsFolder\\{fixed_aumid}");
        p.aumid = Some(fixed_aumid);
        return true;
    }

    // 2. Convert restricted WindowsApps or MSIXVC XboxGames paths to durable shell:AppsFolder\<AUMID>
    let is_xbox_games_pkg = lower_path.contains("\\xboxgames\\")
        && (lower_path.ends_with("\\xboxpcapp.exe") || p.aumid.is_some());
    if is_program_files_windows_apps_path(&trimmed) || is_xbox_games_pkg {
        let resolved_aumid = p
            .aumid
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| infer_aumid_with_disk_manifest(&trimmed))
            .or_else(|| known_uri_or_alias_aumid(&trimmed).map(|s| s.to_string()));
        if let Some(aumid) = resolved_aumid {
            let shell_target = format!("shell:AppsFolder\\{aumid}");
            if p.path != shell_target || p.aumid.as_deref() != Some(aumid.as_str()) {
                p.path = shell_target;
                p.aumid = Some(aumid);
                changed = true;
            }
            return changed;
        }
    }

    // 3. Populate AUMID metadata for known aliases (XboxPcApp.exe, wt.exe) & WindowsApps reparse points
    if p.aumid.is_none() {
        if let Some(known_id) = known_uri_or_alias_aumid(&trimmed) {
            p.aumid = Some(known_id.to_string());
            changed = true;
        } else if lower_path.contains("\\microsoft\\windowsapps\\") {
            if let Some(real_target) = resolve_reparse_target_path(&trimmed) {
                if let Some(aumid) = infer_aumid_with_disk_manifest(&real_target) {
                    p.aumid = Some(aumid);
                    changed = true;
                }
            }
        }
    }

    // 4. Auto-heal stale Squirrel versioned paths (`...\<App>\app-1.0.x\<Exe>.exe`)
    if (trimmed.contains('\\') || trimmed.contains('/'))
        && !lower_path.starts_with("shell:")
        && !Path::new(&trimmed).exists()
    {
        if let Some(updated) = find_updated_squirrel_exe(&trimmed) {
            p.path = updated;
            changed = true;
        }
    }

    changed
}

fn find_updated_squirrel_exe(stale_path: &str) -> Option<String> {
    let path = Path::new(stale_path);
    let exe_name = path.file_name()?.to_string_lossy().into_owned();
    let ver_dir = path.parent()?;
    let ver_name = ver_dir.file_name()?.to_string_lossy();
    if !ver_name.to_ascii_lowercase().starts_with("app-") {
        return None;
    }
    let app_root = ver_dir.parent()?;
    let entries = fs::read_dir(app_root).ok()?;
    let mut candidates: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|d| {
            d.is_dir()
                && d.file_name()
                    .map(|n| n.to_string_lossy().to_ascii_lowercase().starts_with("app-"))
                    .unwrap_or(false)
        })
        .map(|d| d.join(&exe_name))
        .filter(|exe| exe.is_file())
        .collect();
    candidates.sort();
    candidates.pop().map(|p| p.to_string_lossy().into_owned())
}

fn working_dir_for_target(path: &str) -> Option<String> {
    let trimmed = path.trim().trim_matches('"');
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("shell:")
        || lower.starts_with("ms-")
        || (!trimmed.contains('\\') && !trimmed.contains('/'))
    {
        return None;
    }
    let p = Path::new(trimmed);
    let parent = p.parent()?;
    if parent.is_dir() {
        Some(parent.to_string_lossy().into_owned())
    } else {
        None
    }
}

fn shell_execute_open(file: &str, args: Option<&str>, working_dir: Option<&str>) -> bool {
    unsafe {
        let op = to_wide("open");
        let wfile = to_wide(file);
        let wargs = args.filter(|s| !s.is_empty()).map(to_wide);
        let wdir = working_dir.filter(|s| !s.is_empty()).map(to_wide);
        let args_ptr = wargs.as_ref().map(|v| v.as_ptr()).unwrap_or(null());
        let dir_ptr = wdir.as_ref().map(|v| v.as_ptr()).unwrap_or(null());

        let ret = ShellExecuteW(
            null_mut(),
            op.as_ptr(),
            wfile.as_ptr(),
            args_ptr,
            dir_ptr,
            SW_SHOWNORMAL,
        );
        (ret as isize) > 32
    }
}

fn launch_aumid(aumid: &str, args: Option<&str>) -> bool {
    let clean = aumid.trim().trim_matches('"');
    if clean.is_empty() {
        return false;
    }
    let normalized = if clean.eq_ignore_ascii_case("Microsoft.GamingApp_8wekyb3d8bbwe!App")
        || clean.eq_ignore_ascii_case("shell:AppsFolder\\Microsoft.GamingApp_8wekyb3d8bbwe!App")
    {
        "Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App"
    } else {
        clean
    };
    let shell_uri = if normalized.to_ascii_lowercase().starts_with("shell:appsfolder\\") {
        normalized.to_string()
    } else {
        format!("shell:AppsFolder\\{normalized}")
    };
    if shell_execute_open(&shell_uri, args, None) {
        return true;
    }
    shell_execute_open("explorer.exe", Some(&shell_uri), None)
}

fn launch_windows_apps_execution_alias(exe_leaf: &str, args: Option<&str>) -> bool {
    if exe_leaf.is_empty() {
        return false;
    }
    let Ok(local_appdata) = env::var("LOCALAPPDATA") else {
        return false;
    };
    let alias_path = format!("{local_appdata}\\Microsoft\\WindowsApps\\{exe_leaf}");
    if Path::new(&alias_path).exists() {
        return shell_execute_open(&alias_path, args, None);
    }
    false
}

fn try_spotify_fallbacks(args: Option<&str>) -> bool {
    if let Ok(appdata) = env::var("APPDATA") {
        let desktop_spotify = format!("{appdata}\\Spotify\\Spotify.exe");
        if Path::new(&desktop_spotify).is_file() {
            let dir = format!("{appdata}\\Spotify");
            if shell_execute_open(&desktop_spotify, args, Some(&dir)) {
                return true;
            }
        }
    }
    if launch_windows_apps_execution_alias("Spotify.exe", args) {
        return true;
    }
    if launch_aumid("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", args) {
        return true;
    }
    shell_execute_open("spotify:", None, None)
}

fn try_xbox_fallbacks(args: Option<&str>) -> bool {
    if launch_aumid("Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App", args) {
        return true;
    }
    if launch_windows_apps_execution_alias("XboxPcApp.exe", args) {
        return true;
    }
    shell_execute_open("xbox:", None, None)
}

pub fn launch_app_entry(path: &str, args: Option<&str>, aumid: Option<&str>) {
    let trimmed = path.trim().trim_matches('"');
    let lower = trimmed.to_ascii_lowercase();

    // 1. Explicit shell:AppsFolder target
    if lower.starts_with("shell:appsfolder\\") {
        if launch_aumid(trimmed, args) {
            return;
        }
    }

    // 2. Restricted WindowsApps or MSIXVC XboxGames binary:
    // Activate via AUMID first so package identity and hidden-to-tray single-instance wakeup work.
    if is_program_files_windows_apps_path(trimmed) || lower.contains("\\xboxgames\\") {
        if let Some(id) = aumid.filter(|s| !s.trim().is_empty()) {
            if launch_aumid(id, args) {
                return;
            }
        }
        if let Some(inferred) = infer_aumid_with_disk_manifest(trimmed) {
            if launch_aumid(&inferred, args) {
                return;
            }
        }
        let leaf = trimmed.rsplit(['\\', '/']).next().unwrap_or("");
        if launch_windows_apps_execution_alias(leaf, args) {
            return;
        }
    }

    // 3. Stale Squirrel versioned executable (`...\<App>\app-<old_ver>\<Exe>.exe`)
    if (trimmed.contains('\\') || trimmed.contains('/'))
        && !lower.starts_with("shell:")
        && !lower.starts_with("ms-")
        && !Path::new(trimmed).exists()
    {
        if let Some(updated_exe) = find_updated_squirrel_exe(trimmed) {
            let dir = working_dir_for_target(&updated_exe);
            if shell_execute_open(&updated_exe, args, dir.as_deref()) {
                return;
            }
        }
        if let Some(p) = Path::new(trimmed).parent().and_then(|v| v.parent()) {
            let update_exe = p.join("Update.exe");
            if let Some(leaf) = Path::new(trimmed).file_name().map(|s| s.to_string_lossy()) {
                if update_exe.is_file() {
                    let param = format!("--processStart \"{leaf}\"");
                    let root_dir = p.to_string_lossy().into_owned();
                    if shell_execute_open(
                        &update_exe.to_string_lossy(),
                        Some(&param),
                        Some(&root_dir),
                    ) {
                        return;
                    }
                }
            }
        }
    }

    // 4. Standard Win32 / .lnk / URI / AppExecutionAlias launch WITH parent working directory
    let wdir = working_dir_for_target(trimmed);
    if !trimmed.is_empty() && shell_execute_open(trimmed, args, wdir.as_deref()) {
        return;
    }

    // 5. Fallback to AUMID package activation if file path failed
    if let Some(id) = aumid.filter(|s| !s.trim().is_empty()) {
        if launch_aumid(id, args) {
            return;
        }
    }

    // 6. Dedicated resilient fallbacks for Spotify & Xbox
    let ckey = canonical_app_key(trimmed);
    let akey = aumid.map(canonical_app_key).unwrap_or_default();
    if ckey == "spotify" || akey == "spotify" {
        let _ = try_spotify_fallbacks(args);
    } else if ckey == "xbox" || akey == "xbox" {
        let _ = try_xbox_fallbacks(args);
    }
}

pub fn launch_app(path: &str, args: Option<&str>) {
    launch_app_entry(path, args, None);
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
    if !shell_execute_open("ms-availablenetworks:", None, None) {
        open_wifi_settings();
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
                (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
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
