use crate::ram_cleaner::{
    can_block_exe, can_block_group, classify_process_group, is_protected_process_name,
    known_bloat_reason, normalize_exe_name, BlockedAppEntry, ProcessVerdict, RamCleanerPhase,
    RamCleanerSnapshot, RamOptimizeReport, RamProcessGroup, StartupApprovalRecord,
};
use crate::win32::{
    from_wide_slice, to_wide, CreateToolhelp32Snapshot, OwnedHandle, Process32FirstW,
    Process32NextW, ProcessEntry32W, TH32CS_SNAPPROCESS,
};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{
    BOOL, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS,
    ERROR_SUCCESS, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, WPARAM,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteValueW, RegEnumValueW, RegOpenKeyExW,
    RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE,
    KEY_READ, KEY_SET_VALUE, REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    TerminateProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
    SW_SHOWNORMAL,
};

pub const WM_APP_RAM_CLEANER_UPDATED: u32 = 0x8007;

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const STARTUP_APPROVED_RUN_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const IFEO_BASE_SUBKEY: &str =
    r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options";
const IFEO_MANAGED_VALUE: &str = "WinCleanRSManaged";
const IFEO_DEBUGGER_VALUE: &str = "Debugger";
const IFEO_DEBUGGER_STUB: &str = "systray.exe";
const STARTUP_DISABLED_BYTES: [u8; 12] = [0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const STARTUP_ENABLED_BYTES: [u8; 12] = [0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const WINCLEAN_GITHUB_URL: &str = "https://github.com/NHLeven/winclean-rs";
const RESULT_BANNER_MS: u64 = 6000;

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
struct ProcessMemoryCounters {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
}

#[link(name = "kernel32")]
extern "system" {
    fn GlobalMemoryStatusEx(lp_buffer: *mut RawMemoryStatusEx) -> BOOL;
    fn GetTickCount64() -> u64;
    fn K32GetProcessMemoryInfo(
        process: HANDLE,
        ppsmem_counters: *mut ProcessMemoryCounters,
        cb: u32,
    ) -> BOOL;
    fn K32EmptyWorkingSet(process: HANDLE) -> BOOL;
}

#[derive(Clone, Debug)]
pub enum RamCleanerCommand {
    ScanOnly,
    QuickOptimize,
    DeepOptimizeKillRecommended,
    KillProcessGroup(String),
    ToggleBlockProcessGroup {
        exe_name_lower: String,
        display_name: String,
    },
    EnforceWatchdogTick,
    LaunchWinCleanApp,
    Shutdown,
}

pub struct RamCleanerWorker {
    tx: Option<Sender<RamCleanerCommand>>,
    handle: Option<JoinHandle<()>>,
}

impl RamCleanerWorker {
    pub fn start(target_hwnd: HWND, shared: Arc<Mutex<RamCleanerSnapshot>>) -> Self {
        let (tx, rx) = mpsc::channel::<RamCleanerCommand>();
        let hwnd_val = target_hwnd as isize;
        let handle = thread::Builder::new()
            .name("floatdock-ram-cleaner".to_string())
            .spawn(move || {
                // Perform an initial telemetry scan on startup so the badge & tooltip are live.
                handle_scan_only(hwnd_val, &shared);

                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        RamCleanerCommand::ScanOnly => {
                            handle_scan_only(hwnd_val, &shared);
                        }
                        RamCleanerCommand::QuickOptimize => {
                            handle_quick_optimize(hwnd_val, &shared);
                        }
                        RamCleanerCommand::DeepOptimizeKillRecommended => {
                            handle_deep_optimize(hwnd_val, &shared);
                        }
                        RamCleanerCommand::KillProcessGroup(exe_name) => {
                            handle_kill_group(hwnd_val, &shared, &exe_name);
                        }
                        RamCleanerCommand::ToggleBlockProcessGroup {
                            exe_name_lower,
                            display_name,
                        } => {
                            handle_toggle_block(hwnd_val, &shared, &exe_name_lower, &display_name);
                        }
                        RamCleanerCommand::EnforceWatchdogTick => {
                            handle_watchdog_tick(hwnd_val, &shared);
                        }
                        RamCleanerCommand::LaunchWinCleanApp => {
                            launch_winclean_app();
                        }
                        RamCleanerCommand::Shutdown => {
                            break;
                        }
                    }
                }
            })
            .ok();

        Self {
            tx: Some(tx),
            handle,
        }
    }

    pub fn send(&self, cmd: RamCleanerCommand) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(cmd);
        }
    }
}

impl Drop for RamCleanerWorker {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(RamCleanerCommand::Shutdown);
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn now_monotonic_ms() -> u64 {
    unsafe { GetTickCount64() }
}

fn current_unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn post_updated(hwnd_val: isize) {
    let target = hwnd_val as HWND;
    if !target.is_null() {
        unsafe {
            PostMessageW(target, WM_APP_RAM_CLEANER_UPDATED, 0 as WPARAM, 0 as LPARAM);
        }
    }
}

fn blocked_apps_path() -> PathBuf {
    let dir = if let Some(base) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        PathBuf::from(base).join("WinCleanRS")
    } else if let Some(base) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        PathBuf::from(base).join("WinCleanRS")
    } else {
        PathBuf::from(".").join("WinCleanRS")
    };
    dir.join("blocked_apps.json")
}

fn load_blocked_entries() -> Vec<BlockedAppEntry> {
    let path = blocked_apps_path();
    fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<BlockedAppEntry>>(&raw).ok())
        .unwrap_or_default()
}

fn save_blocked_entries(entries: &[BlockedAppEntry]) -> Result<(), String> {
    let path = blocked_apps_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Không thể tạo thư mục cấu hình WinCleanRS: {e}"))?;
    }
    let json = serde_json::to_string_pretty(entries)
        .map_err(|e| format!("Không thể tuần tự hóa danh sách chặn: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Không thể lưu blocked_apps.json: {e}"))
}

fn query_memory_status() -> (u64, u64, u64, u8) {
    unsafe {
        let mut mem: RawMemoryStatusEx = zeroed();
        mem.dw_length = size_of::<RawMemoryStatusEx>() as u32;
        if GlobalMemoryStatusEx(&mut mem) != 0 && mem.ull_total_phys > 0 {
            let total = mem.ull_total_phys;
            let avail = mem.ull_avail_phys.min(total);
            let used = total.saturating_sub(avail);
            let pct = mem.dw_memory_load.min(100) as u8;
            (total, used, avail, pct)
        } else {
            (0, 0, 0, 0)
        }
    }
}

unsafe extern "system" fn enum_visible_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if IsWindowVisible(hwnd) != 0 && GetWindowTextLengthW(hwnd) > 0 {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != 0 {
            let set = &mut *(lparam as *mut HashSet<u32>);
            set.insert(pid);
        }
    }
    1
}

fn get_pids_with_visible_windows() -> HashSet<u32> {
    let mut pids = HashSet::new();
    unsafe {
        EnumWindows(
            Some(enum_visible_windows_proc),
            (&mut pids as *mut HashSet<u32>) as isize,
        );
    }
    pids
}

fn query_process_details(pid: u32) -> (u64, Option<String>) {
    if pid <= 4 {
        return (0, None);
    }
    unsafe {
        let mut handle = OwnedHandle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid));
        if handle.0.is_null() {
            handle = OwnedHandle(OpenProcess(PROCESS_QUERY_INFORMATION, 0, pid));
        }
        if handle.0.is_null() {
            return (0, None);
        }

        let mut counters: ProcessMemoryCounters = zeroed();
        counters.cb = size_of::<ProcessMemoryCounters>() as u32;
        let ram_bytes = if K32GetProcessMemoryInfo(handle.0, &mut counters, counters.cb) != 0 {
            counters.working_set_size as u64
        } else {
            0
        };

        let mut path_buf = [0u16; 520];
        let mut len = path_buf.len() as u32;
        let exe_path = if QueryFullProcessImageNameW(
            handle.0,
            PROCESS_NAME_WIN32,
            path_buf.as_mut_ptr(),
            &mut len,
        ) != 0
            && len > 0
        {
            Some(from_wide_slice(&path_buf[..len as usize]))
        } else {
            None
        };

        (ram_bytes, exe_path)
    }
}

struct RawProcessItem {
    pid: u32,
    exe_name: String,
    ram_bytes: u64,
    exe_path: Option<String>,
    has_visible_window: bool,
}

fn enumerate_processes() -> Vec<RawProcessItem> {
    let visible_pids = get_pids_with_visible_windows();
    let mut out = Vec::new();
    unsafe {
        let snap = OwnedHandle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0));
        if snap.0.is_null() || snap.0 == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut entry: ProcessEntry32W = zeroed();
        entry.dw_size = size_of::<ProcessEntry32W>() as u32;
        if Process32FirstW(snap.0, &mut entry) == 0 {
            return out;
        }
        loop {
            let pid = entry.th32_process_id;
            let exe_name = from_wide_slice(&entry.sz_exe_file);
            if !exe_name.is_empty() {
                let (ram_bytes, exe_path) = query_process_details(pid);
                out.push(RawProcessItem {
                    pid,
                    exe_name,
                    ram_bytes,
                    exe_path,
                    has_visible_window: visible_pids.contains(&pid),
                });
            }
            entry.sz_exe_file[0] = 0;
            if Process32NextW(snap.0, &mut entry) == 0 {
                break;
            }
        }
    }
    out
}

fn scan_snapshot(blocked_entries: &[BlockedAppEntry]) -> (u64, u64, u64, u8, Vec<RamProcessGroup>) {
    let (total_bytes, used_bytes, available_bytes, usage_pct) = query_memory_status();
    let procs = enumerate_processes();
    let self_pid = std::process::id();

    let blocked_set: HashSet<String> = blocked_entries
        .iter()
        .map(|e| normalize_exe_name(&e.exe_name_lower))
        .collect();

    struct Acc {
        display_name: String,
        exe_path: Option<String>,
        pids: Vec<u32>,
        ram_bytes: u64,
        has_visible_window: bool,
    }

    let mut grouped: HashMap<String, Acc> = HashMap::new();
    for item in procs {
        let key = normalize_exe_name(&item.exe_name);
        let acc = grouped.entry(key).or_insert_with(|| Acc {
            display_name: item.exe_name,
            exe_path: item.exe_path.clone(),
            pids: Vec::new(),
            ram_bytes: 0,
            has_visible_window: false,
        });
        if acc.exe_path.is_none() && item.exe_path.is_some() {
            acc.exe_path = item.exe_path;
        }
        acc.pids.push(item.pid);
        acc.ram_bytes = acc.ram_bytes.saturating_add(item.ram_bytes);
        acc.has_visible_window |= item.has_visible_window;
    }

    let steam_active = grouped
        .get("steam.exe")
        .map(|g| g.has_visible_window)
        .unwrap_or(false);
    let epic_active = grouped
        .get("epicgameslauncher.exe")
        .map(|g| g.has_visible_window)
        .unwrap_or(false);

    let mut groups: Vec<RamProcessGroup> = grouped
        .into_iter()
        .map(|(key, acc)| {
            let parent_active = match key.as_str() {
                "steamwebhelper.exe" => steam_active,
                "epicwebhelper.exe" => epic_active,
                _ => false,
            };
            let verdict = if acc.pids.iter().any(|&p| p <= 4 || p == self_pid) {
                ProcessVerdict::SystemProtected
            } else {
                classify_process_group(
                    &key,
                    acc.exe_path.as_deref(),
                    acc.ram_bytes,
                    0.0,
                    acc.has_visible_window,
                    parent_active,
                )
            };
            let is_blocked = blocked_set.contains(&key);
            RamProcessGroup {
                exe_name_lower: key,
                display_name: acc.display_name,
                exe_path: acc.exe_path,
                pids: acc.pids,
                ram_bytes: acc.ram_bytes,
                has_visible_window: acc.has_visible_window,
                verdict,
                is_blocked,
            }
        })
        .collect();

    groups.sort_by(|a, b| {
        a.verdict
            .cmp(&b.verdict)
            .then_with(|| b.ram_bytes.cmp(&a.ram_bytes))
    });

    (total_bytes, used_bytes, available_bytes, usage_pct, groups)
}

fn trim_all_working_sets() -> (u32, u32) {
    let self_pid = std::process::id();
    let mut trimmed: u32 = 0;
    let mut skipped: u32 = 0;

    let mut pids = Vec::new();
    unsafe {
        let snap = OwnedHandle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0));
        if snap.0.is_null() || snap.0 == INVALID_HANDLE_VALUE {
            return (0, 0);
        }
        let mut entry: ProcessEntry32W = zeroed();
        entry.dw_size = size_of::<ProcessEntry32W>() as u32;
        if Process32FirstW(snap.0, &mut entry) == 0 {
            return (0, 0);
        }
        loop {
            let pid = entry.th32_process_id;
            if pid > 4 && pid != self_pid {
                pids.push(pid);
            }
            if Process32NextW(snap.0, &mut entry) == 0 {
                break;
            }
        }
    }

    for pid in pids {
        unsafe {
            let mut handle =
                OwnedHandle(OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA, 0, pid));
            if handle.0.is_null() {
                handle = OwnedHandle(OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA,
                    0,
                    pid,
                ));
            }
            if handle.0.is_null() {
                skipped = skipped.saturating_add(1);
                continue;
            }
            if K32EmptyWorkingSet(handle.0) != 0 {
                trimmed = trimmed.saturating_add(1);
            } else {
                skipped = skipped.saturating_add(1);
            }
        }
    }

    (trimmed, skipped)
}

fn terminate_pid_safe(pid: u32) -> bool {
    let self_pid = std::process::id();
    if pid <= 4 || pid == self_pid {
        return false;
    }
    unsafe {
        let handle = OwnedHandle(OpenProcess(PROCESS_TERMINATE, 0, pid));
        if handle.0.is_null() {
            return false;
        }
        TerminateProcess(handle.0, 1) != 0
    }
}

fn terminate_group_safe(group: &RamProcessGroup) -> u32 {
    if group.verdict == ProcessVerdict::SystemProtected
        || is_protected_process_name(&group.exe_name_lower)
    {
        return 0;
    }
    let mut killed = 0u32;
    for &pid in &group.pids {
        if terminate_pid_safe(pid) {
            killed = killed.saturating_add(1);
        }
    }
    killed
}

fn enforce_watchdog_against_groups(
    entries: &mut [BlockedAppEntry],
    groups: &[RamProcessGroup],
) -> u32 {
    if entries.is_empty() {
        return 0;
    }
    let mut total_killed = 0u32;
    let mut changed = false;

    for group in groups {
        if group.verdict == ProcessVerdict::SystemProtected
            || is_protected_process_name(&group.exe_name_lower)
        {
            continue;
        }
        if let Some(entry) = entries
            .iter_mut()
            .find(|e| normalize_exe_name(&e.exe_name_lower) == group.exe_name_lower)
        {
            let killed = terminate_group_safe(group);
            if killed > 0 {
                entry.auto_terminated_count =
                    entry.auto_terminated_count.saturating_add(killed as u64);
                total_killed = total_killed.saturating_add(killed);
                changed = true;
            }
        }
    }

    if changed {
        let _ = save_blocked_entries(entries);
    }
    total_killed
}

fn set_phase(shared: &Arc<Mutex<RamCleanerSnapshot>>, phase: RamCleanerPhase) {
    if let Ok(mut guard) = shared.lock() {
        guard.phase = phase;
    }
}

fn apply_scan_to_shared(
    shared: &Arc<Mutex<RamCleanerSnapshot>>,
    total_bytes: u64,
    used_bytes: u64,
    available_bytes: u64,
    usage_pct: u8,
    groups: Vec<RamProcessGroup>,
    blocked_count: usize,
) {
    let now = now_monotonic_ms();
    if let Ok(mut guard) = shared.lock() {
        guard.total_bytes = total_bytes;
        guard.used_bytes = used_bytes;
        guard.available_bytes = available_bytes;
        guard.usage_pct = usage_pct;
        guard.groups = groups;
        guard.blocked_apps_count = blocked_count;
        guard.phase = if now < guard.result_until_ms {
            RamCleanerPhase::ShowingResult
        } else {
            RamCleanerPhase::Idle
        };
    }
}

fn handle_scan_only(hwnd_val: isize, shared: &Arc<Mutex<RamCleanerSnapshot>>) {
    let entries = load_blocked_entries();
    let (total, used, avail, pct, groups) = scan_snapshot(&entries);
    apply_scan_to_shared(shared, total, used, avail, pct, groups, entries.len());
    post_updated(hwnd_val);
}

fn handle_quick_optimize(hwnd_val: isize, shared: &Arc<Mutex<RamCleanerSnapshot>>) {
    set_phase(shared, RamCleanerPhase::Optimizing);
    if let Ok(mut guard) = shared.lock() {
        guard.last_error = None;
    }
    post_updated(hwnd_val);

    let (_, before_used, _, before_pct) = query_memory_status();
    let (trimmed, skipped) = trim_all_working_sets();

    let mut entries = load_blocked_entries();
    let mut killed = 0u32;
    if !entries.is_empty() {
        let (_, _, _, _, current_groups) = scan_snapshot(&entries);
        killed = enforce_watchdog_against_groups(&mut entries, &current_groups);
    }

    thread::sleep(Duration::from_millis(250));

    let (total, after_used, avail, after_pct, groups) = scan_snapshot(&entries);
    let freed_bytes = before_used.saturating_sub(after_used);
    let until = now_monotonic_ms().saturating_add(RESULT_BANNER_MS);

    if let Ok(mut guard) = shared.lock() {
        guard.total_bytes = total;
        guard.used_bytes = after_used;
        guard.available_bytes = avail;
        guard.usage_pct = after_pct;
        guard.groups = groups;
        guard.blocked_apps_count = entries.len();
        guard.last_report = Some(RamOptimizeReport {
            trimmed_processes: trimmed,
            skipped_processes: skipped,
            killed_processes: killed,
            before_used_bytes: before_used,
            after_used_bytes: after_used,
            freed_bytes,
            before_pct,
            after_pct,
        });
        guard.result_until_ms = until;
        guard.phase = RamCleanerPhase::ShowingResult;
    }
    post_updated(hwnd_val);
}

fn handle_deep_optimize(hwnd_val: isize, shared: &Arc<Mutex<RamCleanerSnapshot>>) {
    set_phase(shared, RamCleanerPhase::Optimizing);
    if let Ok(mut guard) = shared.lock() {
        guard.last_error = None;
    }
    post_updated(hwnd_val);

    let (_, before_used, _, before_pct) = query_memory_status();
    let mut entries = load_blocked_entries();
    let (_, _, _, _, initial_groups) = scan_snapshot(&entries);

    let mut killed: u32 = 0;
    for group in &initial_groups {
        if group.verdict == ProcessVerdict::RecommendedKill
            && !is_protected_process_name(&group.exe_name_lower)
        {
            killed = killed.saturating_add(terminate_group_safe(group));
        }
    }
    killed = killed.saturating_add(enforce_watchdog_against_groups(&mut entries, &initial_groups));

    let (trimmed, skipped) = trim_all_working_sets();
    thread::sleep(Duration::from_millis(250));

    let (total, after_used, avail, after_pct, groups) = scan_snapshot(&entries);
    let freed_bytes = before_used.saturating_sub(after_used);
    let until = now_monotonic_ms().saturating_add(RESULT_BANNER_MS);

    if let Ok(mut guard) = shared.lock() {
        guard.total_bytes = total;
        guard.used_bytes = after_used;
        guard.available_bytes = avail;
        guard.usage_pct = after_pct;
        guard.groups = groups;
        guard.blocked_apps_count = entries.len();
        guard.last_report = Some(RamOptimizeReport {
            trimmed_processes: trimmed,
            skipped_processes: skipped,
            killed_processes: killed,
            before_used_bytes: before_used,
            after_used_bytes: after_used,
            freed_bytes,
            before_pct,
            after_pct,
        });
        guard.result_until_ms = until;
        guard.phase = RamCleanerPhase::ShowingResult;
    }
    post_updated(hwnd_val);
}

fn handle_kill_group(hwnd_val: isize, shared: &Arc<Mutex<RamCleanerSnapshot>>, exe_name: &str) {
    let key = normalize_exe_name(exe_name);
    if is_protected_process_name(&key) {
        if let Ok(mut guard) = shared.lock() {
            guard.last_error = Some(format!("Đã chặn tắt tiến trình được bảo vệ: {exe_name}"));
        }
        post_updated(hwnd_val);
        return;
    }

    let (_, before_used, _, before_pct) = query_memory_status();
    let entries = load_blocked_entries();
    let (_, _, _, _, initial_groups) = scan_snapshot(&entries);

    let mut killed = 0u32;
    let mut blocked_msg: Option<String> = None;
    if let Some(group) = initial_groups.iter().find(|g| g.exe_name_lower == key) {
        if group.verdict == ProcessVerdict::SystemProtected {
            blocked_msg = Some(format!(
                "Không thể tắt tiến trình hệ thống: {}",
                group.display_name
            ));
        } else {
            killed = terminate_group_safe(group);
            if killed == 0 && !group.pids.is_empty() {
                blocked_msg = Some(format!(
                    "Không có quyền tắt {} (thử chạy Administrator).",
                    group.display_name
                ));
            }
        }
    }

    thread::sleep(Duration::from_millis(180));
    let (total, after_used, avail, after_pct, groups) = scan_snapshot(&entries);
    let freed_bytes = before_used.saturating_sub(after_used);

    if let Ok(mut guard) = shared.lock() {
        guard.total_bytes = total;
        guard.used_bytes = after_used;
        guard.available_bytes = avail;
        guard.usage_pct = after_pct;
        guard.groups = groups;
        guard.blocked_apps_count = entries.len();
        guard.last_error = blocked_msg;
        if killed > 0 {
            guard.last_report = Some(RamOptimizeReport {
                trimmed_processes: 0,
                skipped_processes: 0,
                killed_processes: killed,
                before_used_bytes: before_used,
                after_used_bytes: after_used,
                freed_bytes,
                before_pct,
                after_pct,
            });
            guard.result_until_ms = now_monotonic_ms().saturating_add(4500);
            guard.phase = RamCleanerPhase::ShowingResult;
        }
    }
    post_updated(hwnd_val);
}

fn handle_toggle_block(
    hwnd_val: isize,
    shared: &Arc<Mutex<RamCleanerSnapshot>>,
    exe_name_lower: &str,
    display_name: &str,
) {
    let key = normalize_exe_name(exe_name_lower);
    let mut entries = load_blocked_entries();
    let mut err_msg: Option<String> = None;

    if let Some(pos) = entries
        .iter()
        .position(|e| normalize_exe_name(&e.exe_name_lower) == key)
    {
        let entry = &entries[pos];
        if let Err(e) = remove_ifeo_block(&entry.exe_name_lower) {
            err_msg = Some(e);
        } else {
            if let Err(e) = restore_startup_for_exe(&entry.startup_records) {
                err_msg = Some(e);
            }
            entries.remove(pos);
            if let Err(e) = save_blocked_entries(&entries) {
                if err_msg.is_none() {
                    err_msg = Some(e);
                }
            }
        }
    } else {
        let (_, _, _, _, current_groups) = scan_snapshot(&entries);
        let target_group = current_groups.iter().find(|g| g.exe_name_lower == key);

        let allowed = match target_group {
            Some(group) => can_block_group(group),
            None => can_block_exe(&key, None),
        };

        if !allowed {
            err_msg = Some(format!(
                "Không thể chặn tiến trình được bảo vệ hoặc đang mở cửa sổ: {display_name}"
            ));
        } else {
            // Layer 1: kill currently running instances & persist blocklist entry.
            if let Some(group) = target_group {
                let _ = terminate_group_safe(group);
            }

            // Layer 2: disable HKCU (and HKLM if elevated) StartupApproved\Run entries.
            let startup_records = match disable_startup_for_exe(&key) {
                Ok(records) => records,
                Err(e) => {
                    err_msg = Some(e);
                    Vec::new()
                }
            };

            // Layer 3: opportunistic HKLM IFEO hard lock (only when already elevated, never UAC).
            let ifeo_active = match apply_ifeo_block_if_elevated(&key) {
                Ok(applied) => applied,
                Err(e) => {
                    if err_msg.is_none() {
                        err_msg = Some(e);
                    }
                    false
                }
            };

            let reason = known_bloat_reason(&key)
                .unwrap_or("Chặn bởi người dùng qua FloatDock")
                .to_string();

            entries.push(BlockedAppEntry {
                exe_name_lower: key,
                display_name: if display_name.trim().is_empty() {
                    exe_name_lower.to_string()
                } else {
                    display_name.to_string()
                },
                reason,
                blocked_at_unix: current_unix_seconds(),
                ifeo_active,
                startup_records,
                auto_terminated_count: 0,
            });

            if let Err(e) = save_blocked_entries(&entries) {
                if err_msg.is_none() {
                    err_msg = Some(e);
                }
            }
        }
    }

    let (total, used, avail, pct, groups) = scan_snapshot(&entries);
    if let Ok(mut guard) = shared.lock() {
        guard.total_bytes = total;
        guard.used_bytes = used;
        guard.available_bytes = avail;
        guard.usage_pct = pct;
        guard.groups = groups;
        guard.blocked_apps_count = entries.len();
        guard.last_error = err_msg;
    }
    post_updated(hwnd_val);
}

fn handle_watchdog_tick(hwnd_val: isize, shared: &Arc<Mutex<RamCleanerSnapshot>>) {
    let mut entries = load_blocked_entries();
    if entries.is_empty() {
        if let Ok(mut guard) = shared.lock() {
            guard.blocked_apps_count = 0;
        }
        return;
    }
    let (_, _, _, _, groups) = scan_snapshot(&entries);
    let killed = enforce_watchdog_against_groups(&mut entries, &groups);
    if killed > 0 {
        let (total, used, avail, pct, after_groups) = scan_snapshot(&entries);
        apply_scan_to_shared(shared, total, used, avail, pct, after_groups, entries.len());
        post_updated(hwnd_val);
    } else if let Ok(mut guard) = shared.lock() {
        guard.blocked_apps_count = entries.len();
    }
}

fn is_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let token = OwnedHandle(token);
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret_len: u32 = 0;
        let ok = GetTokenInformation(
            token.0,
            TokenElevation,
            &mut elevation as *mut TOKEN_ELEVATION as *mut core::ffi::c_void,
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

fn decode_utf16le_bytes(bytes: &[u8]) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.chunks_exact(2) {
        let unit = u16::from_le_bytes([chunk[0], chunk[1]]);
        if unit == 0 {
            break;
        }
        units.push(unit);
    }
    String::from_utf16_lossy(&units)
}

unsafe fn query_reg_value(hkey: HKEY, value_name: &str) -> Result<Option<(u32, Vec<u8>)>, u32> {
    let name_w = to_wide(value_name);
    let mut val_type: u32 = 0;
    let mut data_len: u32 = 0;
    let status = RegQueryValueExW(
        hkey,
        name_w.as_ptr(),
        null(),
        &mut val_type,
        null_mut(),
        &mut data_len,
    );
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(status);
    }
    let mut buf = vec![0u8; data_len as usize];
    let mut buf_len = data_len;
    let status = RegQueryValueExW(
        hkey,
        name_w.as_ptr(),
        null(),
        &mut val_type,
        buf.as_mut_ptr(),
        &mut buf_len,
    );
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(status);
    }
    buf.truncate(buf_len as usize);
    Ok(Some((val_type, buf)))
}

unsafe fn query_managed_flag(hkey: HKEY) -> u32 {
    match query_reg_value(hkey, IFEO_MANAGED_VALUE) {
        Ok(Some((REG_DWORD, bytes))) if bytes.len() >= 4 => {
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        }
        _ => 0,
    }
}

fn disable_startup_for_exe(exe_name_lower: &str) -> Result<Vec<StartupApprovalRecord>, String> {
    let needle = normalize_exe_name(exe_name_lower);
    if needle.is_empty() {
        return Ok(Vec::new());
    }

    let mut hives: Vec<(&str, HKEY)> = vec![("HKCU", HKEY_CURRENT_USER)];
    if is_elevated() {
        hives.push(("HKLM", HKEY_LOCAL_MACHINE));
    }

    let run_subkey_w = to_wide(RUN_SUBKEY);
    let approved_subkey_w = to_wide(STARTUP_APPROVED_RUN_SUBKEY);
    let mut records = Vec::new();
    let mut first_err: Option<String> = None;

    for (hive_name, root_hkey) in hives {
        let mut matches: Vec<String> = Vec::new();
        unsafe {
            let mut run_key: HKEY = null_mut();
            let status = RegOpenKeyExW(
                root_hkey,
                run_subkey_w.as_ptr(),
                0,
                KEY_READ,
                &mut run_key,
            );
            if status != ERROR_SUCCESS {
                continue;
            }

            let mut index: u32 = 0;
            let mut name_buf: Vec<u16> = vec![0u16; 1024];
            let mut data_buf: Vec<u8> = vec![0u8; 4096];
            loop {
                let mut name_len = name_buf.len() as u32;
                let mut data_len = data_buf.len() as u32;
                let mut val_type: u32 = 0;
                let enum_status = RegEnumValueW(
                    run_key,
                    index,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    null(),
                    &mut val_type,
                    data_buf.as_mut_ptr(),
                    &mut data_len,
                );
                if enum_status == ERROR_NO_MORE_ITEMS {
                    break;
                }
                if enum_status == ERROR_MORE_DATA {
                    if data_buf.len() >= 1024 * 1024 {
                        index += 1;
                        continue;
                    }
                    let new_len = (data_len as usize).max(data_buf.len() * 2);
                    data_buf.resize(new_len, 0);
                    continue;
                }
                if enum_status != ERROR_SUCCESS {
                    break;
                }
                index += 1;

                if val_type == REG_SZ || val_type == REG_EXPAND_SZ {
                    let value_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                    let command = decode_utf16le_bytes(&data_buf[..data_len as usize]);
                    if command.to_lowercase().contains(&needle) {
                        matches.push(value_name);
                    }
                }
            }
            RegCloseKey(run_key);
        }

        if matches.is_empty() {
            continue;
        }

        unsafe {
            let mut approved_key: HKEY = null_mut();
            let status = RegCreateKeyExW(
                root_hkey,
                approved_subkey_w.as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                null(),
                &mut approved_key,
                null_mut(),
            );
            if status != ERROR_SUCCESS {
                if first_err.is_none() {
                    first_err = Some(format!(
                        "Không thể mở {hive_name}\\...\\StartupApproved\\Run (mã lỗi: {status})."
                    ));
                }
                continue;
            }

            for value_name in matches {
                let had_prior_approved_bytes = match query_reg_value(approved_key, &value_name) {
                    Ok(Some((REG_BINARY, bytes))) if !bytes.is_empty() => Some(bytes),
                    _ => None,
                };
                let val_name_w = to_wide(&value_name);
                let set_status = RegSetValueExW(
                    approved_key,
                    val_name_w.as_ptr(),
                    0,
                    REG_BINARY,
                    STARTUP_DISABLED_BYTES.as_ptr(),
                    STARTUP_DISABLED_BYTES.len() as u32,
                );
                if set_status == ERROR_SUCCESS {
                    records.push(StartupApprovalRecord {
                        hive: hive_name.to_string(),
                        name: value_name,
                        had_prior_approved_bytes,
                    });
                } else if first_err.is_none() {
                    first_err = Some(format!(
                        "Không thể vô hiệu hóa mục khởi động {value_name} ({hive_name}, mã lỗi: {set_status})."
                    ));
                }
            }
            RegCloseKey(approved_key);
        }
    }

    if records.is_empty() {
        if let Some(err) = first_err {
            return Err(err);
        }
    }
    Ok(records)
}

fn restore_startup_for_exe(records: &[StartupApprovalRecord]) -> Result<(), String> {
    if records.is_empty() {
        return Ok(());
    }
    let approved_subkey_w = to_wide(STARTUP_APPROVED_RUN_SUBKEY);
    let mut first_err: Option<String> = None;

    for record in records {
        let root_hkey = match record.hive.as_str() {
            "HKCU" => HKEY_CURRENT_USER,
            "HKLM" => HKEY_LOCAL_MACHINE,
            _ => continue,
        };
        let bytes: &[u8] = match record.had_prior_approved_bytes.as_deref() {
            Some(prev) if !prev.is_empty() && prev[0] % 2 == 0 => prev,
            _ => &STARTUP_ENABLED_BYTES,
        };

        unsafe {
            let mut approved_key: HKEY = null_mut();
            let status = RegOpenKeyExW(
                root_hkey,
                approved_subkey_w.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut approved_key,
            );
            if status == ERROR_FILE_NOT_FOUND {
                continue;
            }
            if status != ERROR_SUCCESS {
                if first_err.is_none() {
                    first_err = Some(format!(
                        "Không thể mở {}\\...\\StartupApproved\\Run để khôi phục {} (mã lỗi: {status}).",
                        record.hive, record.name
                    ));
                }
                continue;
            }

            let val_name_w = to_wide(&record.name);
            let set_status = RegSetValueExW(
                approved_key,
                val_name_w.as_ptr(),
                0,
                REG_BINARY,
                bytes.as_ptr(),
                bytes.len() as u32,
            );
            RegCloseKey(approved_key);
            if set_status != ERROR_SUCCESS && first_err.is_none() {
                first_err = Some(format!(
                    "Không thể khôi phục mục khởi động {} (mã lỗi: {set_status}).",
                    record.name
                ));
            }
        }
    }

    match first_err {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

fn apply_ifeo_block_if_elevated(exe_name_lower: &str) -> Result<bool, String> {
    if !can_block_exe(exe_name_lower, None) {
        return Ok(false);
    }
    if !is_elevated() {
        return Ok(false);
    }

    let exe_lower = normalize_exe_name(exe_name_lower);
    let subkey = format!(r"{IFEO_BASE_SUBKEY}\{exe_lower}");
    let subkey_w = to_wide(&subkey);

    unsafe {
        let mut hkey: HKEY = null_mut();
        let status = RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            subkey_w.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            null(),
            &mut hkey,
            null_mut(),
        );
        if status == ERROR_ACCESS_DENIED {
            return Ok(false);
        }
        if status != ERROR_SUCCESS {
            return Err(format!(
                "Không thể mở khóa IFEO cho {exe_lower} (mã lỗi: {status})."
            ));
        }

        let debugger_exists = match query_reg_value(hkey, IFEO_DEBUGGER_VALUE) {
            Ok(Some(_)) => true,
            Ok(None) => false,
            Err(code) => {
                RegCloseKey(hkey);
                return Err(format!(
                    "Không thể kiểm tra khóa IFEO Debugger của {exe_lower} (mã lỗi: {code})."
                ));
            }
        };
        let managed = query_managed_flag(hkey);
        if debugger_exists && managed != 1 {
            RegCloseKey(hkey);
            return Ok(false);
        }

        let managed_name_w = to_wide(IFEO_MANAGED_VALUE);
        let managed_bytes = 1u32.to_le_bytes();
        let s1 = RegSetValueExW(
            hkey,
            managed_name_w.as_ptr(),
            0,
            REG_DWORD,
            managed_bytes.as_ptr(),
            managed_bytes.len() as u32,
        );

        let debugger_name_w = to_wide(IFEO_DEBUGGER_VALUE);
        let stub_w = to_wide(IFEO_DEBUGGER_STUB);
        let stub_byte_len = (stub_w.len() * size_of::<u16>()) as u32;
        let s2 = RegSetValueExW(
            hkey,
            debugger_name_w.as_ptr(),
            0,
            REG_SZ,
            stub_w.as_ptr() as *const u8,
            stub_byte_len,
        );
        RegCloseKey(hkey);

        if s1 != ERROR_SUCCESS {
            return Err(format!(
                "Không thể ghi cờ WinCleanRSManaged cho {exe_lower} (mã lỗi: {s1})."
            ));
        }
        if s2 != ERROR_SUCCESS {
            return Err(format!(
                "Không thể ghi IFEO Debugger cho {exe_lower} (mã lỗi: {s2})."
            ));
        }
        Ok(true)
    }
}

fn remove_ifeo_block(exe_name_lower: &str) -> Result<(), String> {
    let exe_lower = normalize_exe_name(exe_name_lower);
    if exe_lower.is_empty()
        || !exe_lower.ends_with(".exe")
        || exe_lower.contains('/')
        || exe_lower.contains('\\')
        || exe_lower.contains('\0')
    {
        return Ok(());
    }

    let subkey = format!(r"{IFEO_BASE_SUBKEY}\{exe_lower}");
    let subkey_w = to_wide(&subkey);

    unsafe {
        let mut hkey: HKEY = null_mut();
        let status = RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            subkey_w.as_ptr(),
            0,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            &mut hkey,
        );
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        if status == ERROR_ACCESS_DENIED {
            let mut ro_key: HKEY = null_mut();
            let ro_status = RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                subkey_w.as_ptr(),
                0,
                KEY_QUERY_VALUE,
                &mut ro_key,
            );
            if ro_status == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            if ro_status == ERROR_SUCCESS {
                let managed = query_managed_flag(ro_key);
                RegCloseKey(ro_key);
                if managed != 1 {
                    return Ok(());
                }
            }
            return Err("Cần quyền Administrator để gỡ khóa IFEO trong HKLM.".to_string());
        }
        if status != ERROR_SUCCESS {
            return Err(format!(
                "Không thể mở khóa IFEO của {exe_lower} để gỡ chặn (mã lỗi: {status})."
            ));
        }

        let managed = query_managed_flag(hkey);
        if managed == 1 {
            let debugger_name_w = to_wide(IFEO_DEBUGGER_VALUE);
            let managed_name_w = to_wide(IFEO_MANAGED_VALUE);
            let _ = RegDeleteValueW(hkey, debugger_name_w.as_ptr());
            let _ = RegDeleteValueW(hkey, managed_name_w.as_ptr());
            RegCloseKey(hkey);
            let _ = RegDeleteKeyW(HKEY_LOCAL_MACHINE, subkey_w.as_ptr());
        } else {
            RegCloseKey(hkey);
        }
        Ok(())
    }
}

fn find_winclean_exe() -> Option<PathBuf> {
    const NAMES: &[&str] = &["WinCleanRS.exe", "winclean-rs.exe"];
    let mut dirs = Vec::new();

    if let Ok(cur_exe) = std::env::current_exe() {
        if let Some(parent) = cur_exe.parent() {
            dirs.push(parent.to_path_buf());
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        let base = PathBuf::from(local);
        dirs.push(base.join("WinCleanRS"));
        dirs.push(base.join("FloatDock"));
    }
    if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
        let base = PathBuf::from(profile);
        dirs.push(base.join("Desktop"));
        dirs.push(base.join("Downloads"));
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path_var));
    }

    for dir in dirs {
        for name in NAMES {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn launch_winclean_app() {
    let verb_w = to_wide("open");
    if let Some(exe_path) = find_winclean_exe() {
        let path_w = to_wide(&exe_path.to_string_lossy());
        let dir_w = exe_path
            .parent()
            .map(|p| to_wide(&p.to_string_lossy()));
        unsafe {
            let _ = ShellExecuteW(
                null_mut(),
                verb_w.as_ptr(),
                path_w.as_ptr(),
                null(),
                dir_w.as_ref().map_or(null(), |v| v.as_ptr()),
                SW_SHOWNORMAL,
            );
        }
    } else {
        let url_w = to_wide(WINCLEAN_GITHUB_URL);
        unsafe {
            let _ = ShellExecuteW(
                null_mut(),
                verb_w.as_ptr(),
                url_w.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
        }
    }
}
