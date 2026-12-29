use crate::media::{
    base64_encode, extract_accent_rgb, normalize_translation, now_monotonic_ms,
    parse_google_translate_text, parse_spicetify_lyrics_json, parse_spicetify_state_json,
    sha1_digest, LyricsState, MediaSnapshot, PlaybackStatus, RepeatMode, SpectrumAnalyzer,
    VocalActivityDetector, DEFAULT_ACCENT_RGB, DEFAULT_SPICETIFY_PORT,
};
use crate::model::IconImage;
use crate::win32::audio::{
    media_next_track, media_play_pause, media_prev_track, query_audio_snapshot,
    set_master_volume_pct, toggle_master_mute,
};
use crate::win32::windows::launch_app_entry;
use crate::win32::{from_wide_slice, to_wide, OwnedHandle};
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::io::{BufRead, BufReader, Read, Write};
use std::mem::{size_of, zeroed};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::ptr::{copy_nonoverlapping, null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU16, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::Foundation::{
    CloseHandle, FreeLibrary, BOOL, FILETIME, HANDLE, HMODULE, HWND, INVALID_HANDLE_VALUE, LPARAM,
    WAIT_OBJECT_0, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::Graphics::GdiPlus::{
    BitmapData, GdipBitmapLockBits, GdipBitmapUnlockBits, GdipCreateBitmapFromScan0,
    GdipCreateBitmapFromStream, GdipDeleteGraphics, GdipDisposeImage, GdipDrawImageRectI,
    GdipGetImageGraphicsContext, GdipGetImageHeight, GdipGetImageWidth, GdipSetInterpolationMode,
    GdiplusShutdown, GdiplusStartup, GdiplusStartupInput, GpBitmap, GpGraphics, GpImage,
    ImageLockModeRead, InterpolationModeHighQualityBicubic, PixelFormatAlpha, PixelFormatGDI,
    PixelFormatPAlpha, Rect,
};
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts, INTERNET_DEFAULT_HTTPS_PORT, INTERNET_DEFAULT_HTTP_PORT,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows_sys::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, CreateEventW, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    SetEvent, WaitForSingleObject, INFINITE, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Shell::{SHCreateMemStream, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW, SetForegroundWindow,
    ShowWindow, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL,
};

pub const WM_APP_MEDIA_UPDATED: u32 = 0x8005;

const MAX_IMAGE_BYTES: usize = 2 * 1024 * 1024;
const MAX_WS_PAYLOAD_BYTES: usize = 2 * 1024 * 1024;
const MAX_LRCLIB_BYTES: usize = 192 * 1024;
const MAX_TRANSLATE_BYTES: usize = 192 * 1024;
const TRANSLATE_CACHE_CAP: usize = 2500;
const TRANSLATE_BATCH_SIZE: usize = 20;
const ALBUM_ART_TARGET_PX: u32 = 96;
const SPICETIFY_AUTHORITY_MS: u64 = 10_000;
const LRCLIB_SPICETIFY_DELAY_MS: u64 = 1_600;
const LYRICS_CACHE_CAP: usize = 64;
const ART_CACHE_CAP: usize = 32;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const BRIDGE_FILENAME: &str = "spoti-island-bridge.js";
const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

const PIXEL_FORMAT_32BPP_PARGB: i32 =
    (11 | (32 << 8) | PixelFormatAlpha | PixelFormatPAlpha | PixelFormatGDI) as i32;

const S_OK: HRESULT = 0;
const E_NOINTERFACE: HRESULT = 0x8000_4002u32 as i32;
const E_POINTER: HRESULT = 0x8000_4003u32 as i32;

// =========================================================================================
// Public API
// =========================================================================================

#[derive(Clone, Debug)]
pub enum MediaCommand {
    TogglePlayPause,
    Next,
    Prev,
    SeekMs(u64),
    SetVolume(f32),
    ToggleMute,
    ToggleLike,
    ToggleShuffle,
    CycleRepeat,
    FocusOrLaunchSpotify,
    UpdatePort(u16),
    SetTranslateConfig {
        enabled: bool,
        target_lang: String,
    },
    RepairSpicetifyBridge,
    Shutdown,
}

pub struct MediaSessionWatcher {
    ctx: Arc<WatcherContext>,
    cmd_tx: mpsc::Sender<MediaCommand>,
}

impl MediaSessionWatcher {
    pub fn start(
        target_hwnd: HWND,
        spicetify_port: u16,
        shared: Arc<Mutex<MediaSnapshot>>,
    ) -> Self {
        let port = if spicetify_port == 0 {
            DEFAULT_SPICETIFY_PORT
        } else {
            spicetify_port
        };

        let gsmtc_wake = Arc::new(SyncEventHandle::new(true));
        let wasapi_wake = Arc::new(SyncEventHandle::new(false));

        let (cmd_tx, cmd_rx) = mpsc::channel::<MediaCommand>();
        let (fetch_tx, fetch_rx) = mpsc::channel::<FetchJob>();

        let ctx = Arc::new(WatcherContext {
            target_hwnd: AtomicIsize::new(target_hwnd as isize),
            shutdown: AtomicBool::new(false),
            shared_snapshot: shared,
            spicetify_connected: AtomicBool::new(false),
            spicetify_conn_id: AtomicU64::new(0),
            spicetify_last_state_ms: AtomicU64::new(0),
            spicetify_has_accent_hex: AtomicBool::new(false),
            spicetify_writer: Mutex::new(None),
            desired_port: AtomicU16::new(port),
            bound_port: AtomicU16::new(0),
            port_gen: AtomicU64::new(0),
            port_signal: (Mutex::new(0u64), Condvar::new()),
            gsmtc_wake,
            wasapi_wake,
            is_playing_audible: AtomicBool::new(false),
            translate_enabled: AtomicBool::new(false),
            translate_lang: Mutex::new("vi".to_string()),
            translate_gen: AtomicU64::new(0),
            last_smtc_art: Mutex::new(None),
            last_repair_status: Mutex::new(None),
            fetch_tx: Mutex::new(Some(fetch_tx)),
        });

        // 1. Spicetify RFC 6455 Local WebSocket Server thread
        {
            let ws_ctx = ctx.clone();
            let _ = std::thread::Builder::new()
                .name("fd-spicetify-ws".to_string())
                .spawn(move || spicetify_ws_server_thread(ws_ctx));
        }

        // 2. WinRT GSMTC + Coordinator MTA thread
        {
            let gsmtc_ctx = ctx.clone();
            let _ = std::thread::Builder::new()
                .name("fd-gsmtc".to_string())
                .spawn(move || gsmtc_worker_thread(gsmtc_ctx, cmd_rx));
        }

        // 3. Non-blocking Art & LRCLIB Lyrics fetcher thread
        {
            let fetch_ctx = ctx.clone();
            let _ = std::thread::Builder::new()
                .name("fd-media-fetch".to_string())
                .spawn(move || media_fetch_worker_thread(fetch_ctx, fetch_rx));
        }

        // 4. WASAPI Loopback 16-band spectrum feeder (0% CPU when idle/paused)
        {
            let wasapi_ctx = ctx.clone();
            let _ = std::thread::Builder::new()
                .name("fd-wasapi-fft".to_string())
                .spawn(move || wasapi_loopback_thread(wasapi_ctx));
        }

        Self { ctx, cmd_tx }
    }

    pub fn send_command(&self, cmd: MediaCommand) {
        if self.ctx.shutdown.load(Ordering::Acquire) {
            return;
        }
        match cmd {
            MediaCommand::UpdatePort(new_port) => {
                let port = if new_port == 0 {
                    DEFAULT_SPICETIFY_PORT
                } else {
                    new_port
                };
                if self.ctx.desired_port.swap(port, Ordering::AcqRel) != port {
                    self.ctx.bump_ws_port_signal();
                }
            }
            MediaCommand::SetTranslateConfig {
                enabled,
                target_lang,
            } => {
                let clean_lang = if target_lang.trim().is_empty() {
                    "vi".to_string()
                } else {
                    target_lang.trim().to_string()
                };
                let prev_enabled = self.ctx.translate_enabled.swap(enabled, Ordering::AcqRel);
                let lang_changed = if let Ok(mut g) = self.ctx.translate_lang.lock() {
                    let changed = *g != clean_lang;
                    *g = clean_lang.clone();
                    changed
                } else {
                    false
                };
                if enabled && (!prev_enabled || lang_changed) {
                    self.ctx.translate_gen.fetch_add(1, Ordering::AcqRel);
                    self.ctx.maybe_enqueue_translate_current(0);
                }
            }
            MediaCommand::RepairSpicetifyBridge => {
                let repair_ctx = self.ctx.clone();
                let _ = std::thread::Builder::new()
                    .name("fd-spicetify-repair".to_string())
                    .spawn(move || {
                        let status = match install_or_repair_spicetify_bridge() {
                            Ok(msg) => msg,
                            Err(msg) => msg,
                        };
                        if let Ok(mut g) = repair_ctx.last_repair_status.lock() {
                            *g = Some(status);
                        }
                        repair_ctx.post_media_updated();
                    });
            }
            MediaCommand::Shutdown => {
                self.ctx.initiate_shutdown();
                let _ = self.cmd_tx.send(MediaCommand::Shutdown);
                self.ctx.signal_gsmtc();
            }
            other => {
                // Fast path: route directly to Spicetify WS if currently authoritative
                if !matches!(other, MediaCommand::FocusOrLaunchSpotify)
                    && self.ctx.is_spicetify_authoritative()
                    && self.ctx.try_send_spicetify_command(&other)
                {
                    return;
                }
                let _ = self.cmd_tx.send(other);
                self.ctx.signal_gsmtc();
            }
        }
    }

    pub fn take_repair_status(&self) -> Option<String> {
        self.ctx.last_repair_status.lock().ok()?.take()
    }

    pub fn request_refresh(&self) {
        if self.ctx.shutdown.load(Ordering::Acquire) {
            return;
        }
        if self.ctx.is_spicetify_authoritative() {
            let _ = self
                .ctx
                .send_spicetify_json(r#"{"type":"command","action":"request_state"}"#);
        }
        self.ctx.signal_gsmtc();
    }
}

impl Drop for MediaSessionWatcher {
    fn drop(&mut self) {
        self.ctx.initiate_shutdown();
        let _ = self.cmd_tx.send(MediaCommand::Shutdown);
        self.ctx.signal_gsmtc();
    }
}

// =========================================================================================
// Shared Coordination Context
// =========================================================================================

/// Thread-safe RAII wrapper for a Win32 auto-reset kernel Event handle.
struct SyncEventHandle(isize);

impl SyncEventHandle {
    fn new(initial_state: bool) -> Self {
        let h = unsafe { CreateEventW(null(), 0, if initial_state { 1 } else { 0 }, null()) };
        Self(h as isize)
    }

    fn signal(&self) {
        if self.0 != 0 {
            unsafe {
                SetEvent(self.0 as HANDLE);
            }
        }
    }

    fn wait(&self, timeout_ms: u32) {
        if self.0 != 0 {
            unsafe {
                WaitForSingleObject(self.0 as HANDLE, timeout_ms);
            }
        }
    }
}

impl Drop for SyncEventHandle {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                CloseHandle(self.0 as HANDLE);
            }
            self.0 = 0;
        }
    }
}

enum FetchJob {
    Art {
        track_key: String,
        art_url: String,
    },
    Lyrics {
        track_key: String,
        title: String,
        artist: String,
        album: String,
        duration_ms: u64,
        delay_ms: u64,
    },
    Translate {
        track_key: String,
        target_lang: String,
        lines: Vec<String>,
        active_hint: usize,
        generation: u64,
    },
    Shutdown,
}

struct WatcherContext {
    target_hwnd: AtomicIsize,
    shutdown: AtomicBool,
    shared_snapshot: Arc<Mutex<MediaSnapshot>>,
    spicetify_connected: AtomicBool,
    spicetify_conn_id: AtomicU64,
    spicetify_last_state_ms: AtomicU64,
    spicetify_has_accent_hex: AtomicBool,
    spicetify_writer: Mutex<Option<(u64, TcpStream)>>,
    desired_port: AtomicU16,
    bound_port: AtomicU16,
    port_gen: AtomicU64,
    port_signal: (Mutex<u64>, Condvar),
    gsmtc_wake: Arc<SyncEventHandle>,
    wasapi_wake: Arc<SyncEventHandle>,
    is_playing_audible: AtomicBool,
    translate_enabled: AtomicBool,
    translate_lang: Mutex<String>,
    translate_gen: AtomicU64,
    last_smtc_art: Mutex<Option<(String, Arc<IconImage>, (u8, u8, u8))>>,
    last_repair_status: Mutex<Option<String>>,
    fetch_tx: Mutex<Option<mpsc::Sender<FetchJob>>>,
}

impl WatcherContext {
    fn is_shutdown(&self) -> bool {
        self.shutdown.load(Ordering::Acquire)
    }

    fn post_media_updated(&self) {
        if self.is_shutdown() {
            return;
        }
        let hwnd = self.target_hwnd.load(Ordering::Acquire) as HWND;
        if !hwnd.is_null() {
            unsafe {
                PostMessageW(hwnd, WM_APP_MEDIA_UPDATED, 0 as WPARAM, 0 as LPARAM);
            }
        }
    }

    fn signal_gsmtc(&self) {
        self.gsmtc_wake.signal();
    }

    fn signal_wasapi(&self) {
        self.wasapi_wake.signal();
    }

    fn update_playing_audible(&self, playing_audible: bool) {
        let prev = self
            .is_playing_audible
            .swap(playing_audible, Ordering::AcqRel);
        if playing_audible && !prev {
            self.signal_wasapi();
        }
    }

    fn is_spicetify_authoritative(&self) -> bool {
        if !self.spicetify_connected.load(Ordering::Acquire) {
            return false;
        }
        let last = self.spicetify_last_state_ms.load(Ordering::Acquire);
        last > 0 && now_monotonic_ms().saturating_sub(last) <= SPICETIFY_AUTHORITY_MS
    }

    fn enqueue_fetch(&self, job: FetchJob) {
        if let Ok(guard) = self.fetch_tx.lock() {
            if let Some(ref tx) = *guard {
                let _ = tx.send(job);
            }
        }
    }

    fn maybe_enqueue_translate_current(&self, active_hint_override: usize) {
        if !self.translate_enabled.load(Ordering::Acquire) || self.is_shutdown() {
            return;
        }
        let target_lang = self
            .translate_lang
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "vi".to_string());
        let (track_key, lines, active_hint) = {
            let Ok(guard) = self.shared_snapshot.lock() else {
                return;
            };
            if guard.lyrics.is_empty() {
                return;
            }
            let key = guard.track_cache_key();
            if key.is_empty() {
                return;
            }
            let all_translated = guard.lyrics.lines.iter().all(|l| l.translated_text.is_some());
            if all_translated && active_hint_override == 0 {
                return;
            }
            let pos = guard.interpolated_position_ms(now_monotonic_ms());
            let hint = if active_hint_override > 0 {
                active_hint_override
            } else {
                guard.lyrics.active_index(pos).unwrap_or(0)
            };
            let texts: Vec<String> = guard.lyrics.lines.iter().map(|l| l.text.clone()).collect();
            (key, texts, hint)
        };
        let generation = self.translate_gen.load(Ordering::Acquire);
        self.enqueue_fetch(FetchJob::Translate {
            track_key,
            target_lang,
            lines,
            active_hint,
            generation,
        });
    }

    /// Atomically installs a new Spicetify WebSocket client under a monotonic `conn_id`,
    /// closing any previous client socket without letting the old client's exit path clobber us.
    fn activate_spicetify_client(&self, new_stream: TcpStream) -> u64 {
        if let Ok(mut guard) = self.spicetify_writer.lock() {
            let conn_id = self.spicetify_conn_id.fetch_add(1, Ordering::AcqRel) + 1;
            if let Some((_, old)) = guard.take() {
                let _ = old.shutdown(Shutdown::Both);
            }
            *guard = Some((conn_id, new_stream));
            self.spicetify_connected.store(true, Ordering::Release);
            conn_id
        } else {
            let _ = new_stream.shutdown(Shutdown::Both);
            0
        }
    }

    /// Clears the active Spicetify client only if `conn_id` is still the active connection.
    fn clear_spicetify_client_if_current(&self, conn_id: u64) -> bool {
        if let Ok(mut guard) = self.spicetify_writer.lock() {
            if guard.as_ref().map(|(id, _)| *id == conn_id).unwrap_or(false) {
                if let Some((_, old)) = guard.take() {
                    let _ = old.shutdown(Shutdown::Both);
                }
                self.spicetify_connected.store(false, Ordering::Release);
                return true;
            }
        }
        false
    }

    fn clear_any_spicetify_client(&self) {
        if let Ok(mut guard) = self.spicetify_writer.lock() {
            if let Some((_, old)) = guard.take() {
                let _ = old.shutdown(Shutdown::Both);
            }
            self.spicetify_connected.store(false, Ordering::Release);
        }
    }

    fn send_spicetify_frame_for_conn(&self, conn_id: u64, opcode: u8, payload: &[u8]) -> bool {
        let Ok(mut guard) = self.spicetify_writer.lock() else {
            return false;
        };
        let Some((active_id, ref mut stream)) = *guard else {
            return false;
        };
        if active_id != conn_id {
            return false;
        }
        write_ws_frame(stream, opcode, payload).is_ok()
    }

    fn send_spicetify_json(&self, json: &str) -> bool {
        let Ok(mut guard) = self.spicetify_writer.lock() else {
            return false;
        };
        let Some((_, ref mut stream)) = *guard else {
            return false;
        };
        if write_ws_frame(stream, 0x1, json.as_bytes()).is_ok() {
            true
        } else {
            if let Some((_, dead)) = guard.take() {
                let _ = dead.shutdown(Shutdown::Both);
            }
            self.spicetify_connected.store(false, Ordering::Release);
            false
        }
    }

    fn try_send_spicetify_command(&self, cmd: &MediaCommand) -> bool {
        let payload = match cmd {
            MediaCommand::TogglePlayPause => {
                r#"{"type":"command","action":"toggle_play"}"#.to_string()
            }
            MediaCommand::Next => r#"{"type":"command","action":"next"}"#.to_string(),
            MediaCommand::Prev => r#"{"type":"command","action":"prev"}"#.to_string(),
            MediaCommand::SeekMs(ms) => {
                let safe_ms = if *ms <= 1 { 0 } else { *ms };
                format!(r#"{{"type":"command","action":"seek","positionMs":{safe_ms}}}"#)
            }
            MediaCommand::SetVolume(vol) => {
                let clamped = vol.clamp(0.0, 1.0);
                format!(r#"{{"type":"command","action":"set_volume","volume":{clamped:.4}}}"#)
            }
            MediaCommand::ToggleMute => r#"{"type":"command","action":"toggle_mute"}"#.to_string(),
            MediaCommand::ToggleLike => r#"{"type":"command","action":"toggle_like"}"#.to_string(),
            MediaCommand::ToggleShuffle => {
                r#"{"type":"command","action":"toggle_shuffle"}"#.to_string()
            }
            MediaCommand::CycleRepeat => {
                r#"{"type":"command","action":"cycle_repeat"}"#.to_string()
            }
            MediaCommand::FocusOrLaunchSpotify
            | MediaCommand::UpdatePort(_)
            | MediaCommand::SetTranslateConfig { .. }
            | MediaCommand::RepairSpicetifyBridge
            | MediaCommand::Shutdown => return false,
        };
        self.send_spicetify_json(&payload)
    }

    fn bump_ws_port_signal(&self) {
        let gen = self.port_gen.fetch_add(1, Ordering::AcqRel) + 1;
        self.clear_any_spicetify_client();
        {
            let (lock, cvar) = &self.port_signal;
            if let Ok(mut g) = lock.lock() {
                *g = gen;
                cvar.notify_all();
            }
        }
        self.poke_ws_listener();
    }

    fn poke_ws_listener(&self) {
        let port = self.bound_port.load(Ordering::Acquire);
        if port != 0 {
            let addr: SocketAddr = ([127, 0, 0, 1], port).into();
            let _ = TcpStream::connect_timeout(&addr, Duration::from_millis(120));
        }
    }

    fn initiate_shutdown(&self) {
        self.target_hwnd.store(0, Ordering::SeqCst);
        if self.shutdown.swap(true, Ordering::SeqCst) {
            return;
        }
        self.is_playing_audible.store(false, Ordering::SeqCst);
        self.clear_any_spicetify_client();
        self.enqueue_fetch(FetchJob::Shutdown);
        if let Ok(mut g) = self.fetch_tx.lock() {
            *g = None;
        }
        self.signal_gsmtc();
        self.signal_wasapi();
        self.bump_ws_port_signal();
    }
}

// =========================================================================================
// 1. Spicetify Local RFC 6455 WebSocket Bridge Server
// =========================================================================================

fn is_spicetify_origin_allowed(origin: Option<&str>) -> bool {
    let Some(raw) = origin else {
        return true;
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("null") {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("spotify:") || lower.starts_with("xpui:") {
        return true;
    }

    let after_scheme = if let Some(idx) = lower.find("://") {
        &lower[idx + 3..]
    } else {
        lower.as_str()
    };
    let authority = after_scheme.split('/').next().unwrap_or("");
    let host = if authority.starts_with('[') {
        authority
            .split(']')
            .next()
            .unwrap_or("")
            .trim_start_matches('[')
    } else {
        authority.split(':').next().unwrap_or("")
    };

    matches!(
        host,
        "xpui.app.spotify.com" | "open.spotify.com" | "localhost" | "127.0.0.1" | "::1"
    )
}

fn write_ws_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
    let mut header = [0u8; 10];
    header[0] = 0x80 | (opcode & 0x0F);
    let len = payload.len();
    let hdr_len = if len <= 125 {
        header[1] = len as u8;
        2
    } else if len <= 65535 {
        header[1] = 126;
        header[2..4].copy_from_slice(&(len as u16).to_be_bytes());
        4
    } else {
        header[1] = 127;
        header[2..10].copy_from_slice(&(len as u64).to_be_bytes());
        10
    };
    stream.write_all(&header[..hdr_len])?;
    if !payload.is_empty() {
        stream.write_all(payload)?;
    }
    stream.flush()
}

struct WsFrame {
    fin: bool,
    opcode: u8,
    payload: Vec<u8>,
}

fn read_ws_frame(stream: &mut TcpStream) -> std::io::Result<WsFrame> {
    let mut hdr = [0u8; 2];
    stream.read_exact(&mut hdr)?;
    let fin = (hdr[0] & 0x80) != 0;
    let opcode = hdr[0] & 0x0F;
    let masked = (hdr[1] & 0x80) != 0;
    let len7 = (hdr[1] & 0x7F) as u64;

    let payload_len: usize = if len7 <= 125 {
        len7 as usize
    } else if len7 == 126 {
        let mut ext = [0u8; 2];
        stream.read_exact(&mut ext)?;
        u16::from_be_bytes(ext) as usize
    } else {
        let mut ext = [0u8; 8];
        stream.read_exact(&mut ext)?;
        let raw = u64::from_be_bytes(ext);
        if raw > MAX_WS_PAYLOAD_BYTES as u64 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "ws frame too large",
            ));
        }
        raw as usize
    };

    if payload_len > MAX_WS_PAYLOAD_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "ws frame too large",
        ));
    }

    let mut mask = [0u8; 4];
    if masked {
        stream.read_exact(&mut mask)?;
    }

    let mut payload = vec![0u8; payload_len];
    if payload_len > 0 {
        stream.read_exact(&mut payload)?;
        if masked {
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= mask[i & 3];
            }
        }
    }

    Ok(WsFrame {
        fin,
        opcode,
        payload,
    })
}

fn perform_ws_handshake(stream: &mut TcpStream) -> Option<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut request_line = String::new();
    let n = reader.read_line(&mut request_line).ok()?;
    if n == 0 || !request_line.to_ascii_uppercase().starts_with("GET ") {
        return None;
    }

    let mut sec_key: Option<String> = None;
    let mut origin: Option<String> = None;
    let mut is_upgrade_ws = false;
    let mut total_bytes = n;

    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).ok()?;
        total_bytes += read;
        if read == 0 || total_bytes > 16 * 1024 {
            return None;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key_lower = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match key_lower.as_str() {
                "sec-websocket-key" => sec_key = Some(val.to_string()),
                "origin" => origin = Some(val.to_string()),
                "upgrade" => {
                    if val.eq_ignore_ascii_case("websocket") {
                        is_upgrade_ws = true;
                    }
                }
                _ => {}
            }
        }
    }

    if !is_spicetify_origin_allowed(origin.as_deref()) {
        let _ = stream.write_all(b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n");
        let _ = stream.flush();
        return None;
    }

    let key = sec_key?;
    if !is_upgrade_ws || key.is_empty() {
        let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n");
        let _ = stream.flush();
        return None;
    }

    let concat = format!("{key}{WS_GUID}");
    let accept = base64_encode(&sha1_digest(concat.as_bytes()));
    let response = format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    stream.write_all(response.as_bytes()).ok()?;
    stream.flush().ok()?;
    Some(())
}

fn handle_spicetify_text_message(ctx: &WatcherContext, text: &str) {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(text) else {
        return;
    };
    let Some(msg_type) = val.get("type").and_then(|v| v.as_str()) else {
        return;
    };

    if msg_type.eq_ignore_ascii_case("hello") {
        ctx.spicetify_connected.store(true, Ordering::Release);
        let _ = ctx.send_spicetify_json(r#"{"type":"command","action":"request_state"}"#);
        return;
    }

    if msg_type.eq_ignore_ascii_case("pong") {
        return;
    }

    if msg_type.eq_ignore_ascii_case("state") {
        let mut art_job: Option<FetchJob> = None;
        let mut lyrics_job: Option<FetchJob> = None;
        let mut req_lyrics_track_id: Option<String> = None;
        let mut playing_audible = false;
        let mut changed = false;

        if let Ok(mut guard) = ctx.shared_snapshot.lock() {
            if let Some(mut next) = parse_spicetify_state_json(text, &guard) {
                let prev_key = guard.track_cache_key();
                let next_key = next.track_cache_key();
                let track_changed = !next_key.is_empty() && next_key != prev_key;
                let need_art = !next.art_url.is_empty()
                    && (next.album_art.is_none() || next.art_url != guard.art_url);

                // Borrow GSMTC album art when Spicetify lacks art_url and titles match case-insensitively.
                if next.album_art.is_none() && next.art_url.is_empty() && !next.title.trim().is_empty() {
                    if let Ok(smtc_guard) = ctx.last_smtc_art.lock() {
                        if let Some((ref smtc_title, ref img, rgb)) = *smtc_guard {
                            if smtc_title.eq_ignore_ascii_case(next.title.trim()) {
                                next.album_art = Some(img.clone());
                                if !ctx.spicetify_has_accent_hex.load(Ordering::Acquire) {
                                    next.accent_rgb = rgb;
                                }
                            }
                        }
                    }
                }

                if track_changed {
                    ctx.spicetify_has_accent_hex.store(false, Ordering::Release);
                    ctx.translate_gen.fetch_add(1, Ordering::AcqRel);
                    if !next.track_id.is_empty() {
                        req_lyrics_track_id = Some(next.track_id.clone());
                    }
                    if !next.title.is_empty() && next.lyrics.is_empty() {
                        lyrics_job = Some(FetchJob::Lyrics {
                            track_key: next_key.clone(),
                            title: next.title.clone(),
                            artist: next.artist.clone(),
                            album: next.album.clone(),
                            duration_ms: next.duration_ms,
                            delay_ms: LRCLIB_SPICETIFY_DELAY_MS,
                        });
                    }
                }

                if need_art {
                    art_job = Some(FetchJob::Art {
                        track_key: next_key,
                        art_url: next.art_url.clone(),
                    });
                }

                playing_audible = next.is_playing() && !next.is_muted;
                *guard = next;
                changed = true;
            }
        }

        if changed {
            ctx.spicetify_connected.store(true, Ordering::Release);
            ctx.spicetify_last_state_ms
                .store(now_monotonic_ms(), Ordering::Release);
            ctx.update_playing_audible(playing_audible);
            ctx.post_media_updated();

            if let Some(tid) = req_lyrics_track_id {
                let escaped = serde_json::to_string(&tid).unwrap_or_else(|_| "\"\"".to_string());
                let cmd = format!(
                    r#"{{"type":"command","action":"request_lyrics","trackId":{escaped}}}"#
                );
                let _ = ctx.send_spicetify_json(&cmd);
            }
            if let Some(job) = art_job {
                ctx.enqueue_fetch(job);
            }
            if let Some(job) = lyrics_job {
                ctx.enqueue_fetch(job);
            }
        }
        return;
    }

    if msg_type.eq_ignore_ascii_case("lyrics") {
        let Some((track_id, accent_opt, mut lyrics_state)) = parse_spicetify_lyrics_json(text)
        else {
            return;
        };
        let mut updated = false;
        let mut should_translate = false;
        if let Ok(mut guard) = ctx.shared_snapshot.lock() {
            let matches_current = track_id.is_empty()
                || guard.track_id.is_empty()
                || guard.track_id == track_id;
            if matches_current {
                if let Some(rgb) = accent_opt {
                    guard.accent_rgb = rgb;
                    ctx.spicetify_has_accent_hex.store(true, Ordering::Release);
                    updated = true;
                }
                if !lyrics_state.is_empty() {
                    lyrics_state.merge_translations_from(&guard.lyrics);
                    guard.lyrics = lyrics_state;
                    updated = true;
                    should_translate = true;
                }
            }
        }
        if updated {
            ctx.post_media_updated();
        }
        if should_translate {
            ctx.maybe_enqueue_translate_current(0);
        }
    }
}

fn handle_spicetify_client(ctx: Arc<WatcherContext>, mut stream: TcpStream) {
    if perform_ws_handshake(&mut stream).is_none() {
        let _ = stream.shutdown(Shutdown::Both);
        return;
    }

    let Ok(writer_clone) = stream.try_clone() else {
        let _ = stream.shutdown(Shutdown::Both);
        return;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = writer_clone.set_write_timeout(Some(Duration::from_secs(4)));

    let conn_id = ctx.activate_spicetify_client(writer_clone);
    if conn_id == 0 {
        let _ = stream.shutdown(Shutdown::Both);
        return;
    }
    let connected_at_ms = now_monotonic_ms();
    let _ = ctx.send_spicetify_frame_for_conn(
        conn_id,
        0x1,
        br#"{"type":"command","action":"request_state"}"#,
    );

    // 500ms nudge matching SPOTIISLAND v2.0.0: re-request state if no state arrived yet.
    {
        let nudge_ctx = ctx.clone();
        let _ = std::thread::Builder::new()
            .name("fd-spicetify-nudge".to_string())
            .spawn(move || {
                std::thread::sleep(Duration::from_millis(500));
                if !nudge_ctx.is_shutdown()
                    && nudge_ctx.spicetify_conn_id.load(Ordering::Acquire) == conn_id
                    && nudge_ctx.spicetify_last_state_ms.load(Ordering::Acquire) < connected_at_ms
                {
                    let _ = nudge_ctx.send_spicetify_frame_for_conn(
                        conn_id,
                        0x1,
                        br#"{"type":"command","action":"request_state"}"#,
                    );
                }
            });
    }

    let mut frag_buf: Vec<u8> = Vec::new();
    let mut frag_opcode: u8 = 0;
    let mut awaiting_pong = false;

    while !ctx.is_shutdown() && ctx.spicetify_conn_id.load(Ordering::Acquire) == conn_id {
        match read_ws_frame(&mut stream) {
            Ok(frame) => {
                if ctx.spicetify_conn_id.load(Ordering::Acquire) != conn_id {
                    break;
                }
                awaiting_pong = false;
                match frame.opcode {
                    0x8 => {
                        // Close
                        let _ = ctx.send_spicetify_frame_for_conn(conn_id, 0x8, &[]);
                        break;
                    }
                    0x9 => {
                        // Ping -> Pong
                        let _ = ctx.send_spicetify_frame_for_conn(conn_id, 0xA, &frame.payload);
                    }
                    0xA => {
                        // Pong
                    }
                    0x1 => {
                        if frame.fin {
                            if let Ok(text) = std::str::from_utf8(&frame.payload) {
                                handle_spicetify_text_message(&ctx, text);
                            }
                        } else {
                            frag_opcode = 0x1;
                            frag_buf.clear();
                            frag_buf.extend_from_slice(&frame.payload);
                        }
                    }
                    0x0 => {
                        if frag_opcode == 0x1 {
                            if frag_buf.len() + frame.payload.len() <= MAX_WS_PAYLOAD_BYTES {
                                frag_buf.extend_from_slice(&frame.payload);
                                if frame.fin {
                                    if let Ok(text) = std::str::from_utf8(&frag_buf) {
                                        handle_spicetify_text_message(&ctx, text);
                                    }
                                    frag_buf.clear();
                                    frag_opcode = 0;
                                }
                            } else {
                                break;
                            }
                        }
                    }
                    _ => {}
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                if awaiting_pong || ctx.spicetify_conn_id.load(Ordering::Acquire) != conn_id {
                    break;
                }
                if !ctx.send_spicetify_frame_for_conn(conn_id, 0x9, b"fd") {
                    break;
                }
                awaiting_pong = true;
            }
            Err(_) => break,
        }
    }

    let _ = stream.shutdown(Shutdown::Both);
    // Only clear connection state and wake GSMTC if we are still the active client
    if ctx.clear_spicetify_client_if_current(conn_id) {
        ctx.signal_gsmtc();
    }
}

fn spicetify_ws_server_thread(ctx: Arc<WatcherContext>) {
    while !ctx.is_shutdown() {
        let port = ctx.desired_port.load(Ordering::Acquire);
        let gen_at_start = ctx.port_gen.load(Ordering::Acquire);

        match TcpListener::bind(("127.0.0.1", port)) {
            Ok(listener) => {
                ctx.bound_port.store(port, Ordering::Release);
                loop {
                    match listener.accept() {
                        Ok((stream, _addr)) => {
                            if ctx.is_shutdown()
                                || ctx.port_gen.load(Ordering::Acquire) != gen_at_start
                            {
                                let _ = stream.shutdown(Shutdown::Both);
                                break;
                            }
                            let client_ctx = ctx.clone();
                            let _ = std::thread::Builder::new()
                                .name("fd-spicetify-client".to_string())
                                .spawn(move || handle_spicetify_client(client_ctx, stream));
                        }
                        Err(_) => {
                            if ctx.is_shutdown()
                                || ctx.port_gen.load(Ordering::Acquire) != gen_at_start
                            {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(200));
                        }
                    }
                }
                ctx.bound_port.store(0, Ordering::Release);
            }
            Err(_) => {
                // AddrInUse or bind failure: degrade gracefully with 0% CPU so GSMTC works seamlessly.
                // Park on condvar until UpdatePort or Shutdown (or slow 30s retry).
                ctx.bound_port.store(0, Ordering::Release);
                let (lock, cvar) = &ctx.port_signal;
                if let Ok(guard) = lock.lock() {
                    if !ctx.is_shutdown() && *guard == gen_at_start {
                        let _ = cvar.wait_timeout(guard, Duration::from_secs(30));
                    }
                }
            }
        }
    }
}

// =========================================================================================
// 2. WinRT GSMTC Backend (Dynamic combase.dll + Raw COM Vtables + Zero Polling)
// =========================================================================================

type HSTRING = *mut c_void;

const RO_INIT_MULTITHREADED: i32 = 1;

// Verified COM/WinRT base IIDs
const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
const IID_IAGILE_OBJECT: GUID = GUID::from_u128(0x94ea2b94_e9cc_49e0_c0ff_ee64ca8f5b90);
const IID_ICLOSABLE: GUID = GUID::from_u128(0x30d5a829_7fa4_4026_83bb_d75bae4ea99e);

// Verified Windows.Media.Control IIDs (Windows 10 1809+ SDK)
const IID_GSMTC_MANAGER_STATICS: GUID =
    GUID::from_u128(0x2050c4ee_11a0_57de_aed7_c97c70338245);

// Verified Windows.Storage.Streams & robuffer.h IIDs
const IID_IRANDOM_ACCESS_STREAM: GUID =
    GUID::from_u128(0x905a0fe1_bc53_11df_8c49_001e4fc686da);
const IID_IINPUT_STREAM: GUID = GUID::from_u128(0x905a0fe2_bc53_11df_8c49_001e4fc686da);
const IID_IBUFFER_FACTORY: GUID = GUID::from_u128(0x71af914d_c10f_484b_bc50_14bc623b3a27);
const IID_IBUFFER_BYTE_ACCESS: GUID = GUID::from_u128(0x905a0fef_bc53_11df_8c49_001e4fc686da);

// Cryptographically verified WinRT Parameterized IIDs (SHA-1 RFC 4122 v5, Microsoft windows-rs WinMD)
const IID_ASYNC_OP_COMPLETED_MGR: GUID =
    GUID::from_u128(0x10f0074e_923d_5510_8f4a_dde37754ca0e);
const IID_ASYNC_OP_COMPLETED_MEDIA_PROPS: GUID =
    GUID::from_u128(0x84593a3d_951a_55b6_8353_5205e577797b);
const IID_ASYNC_OP_COMPLETED_BOOL: GUID =
    GUID::from_u128(0xc1d3d1a2_ae17_5a5f_b5a2_bdcc8844889a);
const IID_ASYNC_OP_COMPLETED_STREAM: GUID =
    GUID::from_u128(0x3dddecf4_1d39_58e8_83b1_dbed541c7f35);
const IID_ASYNC_OP_PROG_COMPLETED_IBUFFER_U32: GUID =
    GUID::from_u128(0x06386a7a_e009_5b0b_ab68_a8e48b516647);
const IID_TYPED_HANDLER_CURRENT_SESSION: GUID =
    GUID::from_u128(0x228bd0ed_1fa2_5e9b_a6ec_42566173103b);
const IID_TYPED_HANDLER_SESSIONS_CHANGED: GUID =
    GUID::from_u128(0x2e2a8630_dc8c_530a_9746_bc984d4b029e);
const IID_TYPED_HANDLER_MEDIA_PROPS: GUID =
    GUID::from_u128(0x0f2ce2b7_afa7_5ed0_8cb6_8c40cf9b3a5f);
const IID_TYPED_HANDLER_PLAYBACK_INFO: GUID =
    GUID::from_u128(0x2bdf1426_d41f_5896_897f_efc0b0fa7392);
const IID_TYPED_HANDLER_TIMELINE: GUID =
    GUID::from_u128(0xe8bf62af_fac1_5fff_9053_0bf191ae777e);

fn guid_eq(a: &GUID, b: &GUID) -> bool {
    a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct EventRegistrationToken {
    value: i64,
}

#[repr(C)]
struct IUnknownVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct IClosableVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    close: unsafe extern "system" fn(*mut c_void) -> HRESULT,
}

#[repr(C)]
struct IAsyncOperationPtrVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    put_completed: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    get_completed: usize,
    get_results: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IAsyncOperationBoolVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    put_completed: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    get_completed: usize,
    get_results: unsafe extern "system" fn(*mut c_void, *mut u8) -> HRESULT,
}

#[repr(C)]
struct IAsyncOperationWithProgressPtrVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    put_progress: usize,
    get_progress: usize,
    put_completed: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    get_completed: usize,
    get_results: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IVectorViewPtrVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    get_at: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
    get_size: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    index_of: usize,
    get_many: usize,
}

#[repr(C)]
struct IReferenceBoolVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    get_value: unsafe extern "system" fn(*mut c_void, *mut u8) -> HRESULT,
}

#[repr(C)]
struct IReferenceI32Vtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    get_value: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
}

#[repr(C)]
struct IGsmtcSessionManagerStaticsVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    request_async: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IGsmtcSessionManagerVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    get_current_session: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_sessions: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    add_current_session_changed:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut EventRegistrationToken) -> HRESULT,
    remove_current_session_changed:
        unsafe extern "system" fn(*mut c_void, EventRegistrationToken) -> HRESULT,
    add_sessions_changed:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut EventRegistrationToken) -> HRESULT,
    remove_sessions_changed:
        unsafe extern "system" fn(*mut c_void, EventRegistrationToken) -> HRESULT,
}

#[repr(C)]
struct IGsmtcSessionVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    get_source_app_user_model_id: unsafe extern "system" fn(*mut c_void, *mut HSTRING) -> HRESULT,
    try_get_media_properties_async:
        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_timeline_properties: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_playback_info: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    try_play_async: usize,
    try_pause_async: usize,
    try_stop_async: usize,
    try_record_async: usize,
    try_fast_forward_async: usize,
    try_rewind_async: usize,
    try_skip_next_async: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    try_skip_previous_async: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    try_change_channel_up_async: usize,
    try_change_channel_down_async: usize,
    try_toggle_play_pause_async:
        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    try_change_auto_repeat_mode_async:
        unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> HRESULT,
    try_change_playback_rate_async: usize,
    try_change_shuffle_active_async:
        unsafe extern "system" fn(*mut c_void, u8, *mut *mut c_void) -> HRESULT,
    try_change_playback_position_async:
        unsafe extern "system" fn(*mut c_void, i64, *mut *mut c_void) -> HRESULT,
    add_timeline_properties_changed:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut EventRegistrationToken) -> HRESULT,
    remove_timeline_properties_changed:
        unsafe extern "system" fn(*mut c_void, EventRegistrationToken) -> HRESULT,
    add_playback_info_changed:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut EventRegistrationToken) -> HRESULT,
    remove_playback_info_changed:
        unsafe extern "system" fn(*mut c_void, EventRegistrationToken) -> HRESULT,
    add_media_properties_changed:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut EventRegistrationToken) -> HRESULT,
    remove_media_properties_changed:
        unsafe extern "system" fn(*mut c_void, EventRegistrationToken) -> HRESULT,
}

#[repr(C)]
struct IGsmtcMediaPropertiesVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    get_title: unsafe extern "system" fn(*mut c_void, *mut HSTRING) -> HRESULT,
    get_subtitle: usize,
    get_album_artist: unsafe extern "system" fn(*mut c_void, *mut HSTRING) -> HRESULT,
    get_artist: unsafe extern "system" fn(*mut c_void, *mut HSTRING) -> HRESULT,
    get_album_title: unsafe extern "system" fn(*mut c_void, *mut HSTRING) -> HRESULT,
    get_track_number: usize,
    get_genres: usize,
    get_album_track_count: usize,
    get_playback_type: usize,
    get_thumbnail: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IGsmtcPlaybackInfoVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    get_controls: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_playback_status: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    get_playback_type: usize,
    get_auto_repeat_mode: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_playback_rate: usize,
    get_is_shuffle_active: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IGsmtcPlaybackControlsVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    get_is_play_enabled: usize,
    get_is_pause_enabled: usize,
    get_is_stop_enabled: usize,
    get_is_record_enabled: usize,
    get_is_fast_forward_enabled: usize,
    get_is_rewind_enabled: usize,
    get_is_next_enabled: usize,
    get_is_previous_enabled: usize,
    get_is_channel_up_enabled: usize,
    get_is_channel_down_enabled: usize,
    get_is_play_pause_toggle_enabled: usize,
    get_is_shuffle_enabled: usize,
    get_is_repeat_enabled: usize,
    get_is_playback_rate_enabled: usize,
    get_is_playback_position_enabled: unsafe extern "system" fn(*mut c_void, *mut u8) -> HRESULT,
}

#[repr(C)]
struct IGsmtcTimelinePropertiesVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    get_start_time: unsafe extern "system" fn(*mut c_void, *mut i64) -> HRESULT,
    get_end_time: unsafe extern "system" fn(*mut c_void, *mut i64) -> HRESULT,
    get_min_seek_time: usize,
    get_max_seek_time: usize,
    get_position: unsafe extern "system" fn(*mut c_void, *mut i64) -> HRESULT,
    get_last_updated_time: unsafe extern "system" fn(*mut c_void, *mut i64) -> HRESULT,
}

#[repr(C)]
struct IRandomAccessStreamReferenceVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    open_read_async: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IRandomAccessStreamVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    get_size: unsafe extern "system" fn(*mut c_void, *mut u64) -> HRESULT,
    put_size: usize,
    get_input_stream_at: usize,
    get_output_stream_at: usize,
    get_position: usize,
    seek: usize,
    clone_stream: usize,
    get_can_read: usize,
    get_can_write: usize,
}

#[repr(C)]
struct IInputStreamVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    read_async:
        unsafe extern "system" fn(*mut c_void, *mut c_void, u32, u32, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IBufferFactoryVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    create: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IBufferVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
    get_capacity: usize,
    get_length: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    put_length: usize,
}

#[repr(C)]
struct IBufferByteAccessVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    buffer: unsafe extern "system" fn(*mut c_void, *mut *mut u8) -> HRESULT,
}

// Strict RAII COM pointer wrapper
struct ComPtr(*mut c_void);

impl ComPtr {
    fn from_raw(ptr: *mut c_void) -> Option<Self> {
        if ptr.is_null() {
            None
        } else {
            Some(Self(ptr))
        }
    }

    fn as_ptr(&self) -> *mut c_void {
        self.0
    }

    unsafe fn query_interface(&self, iid: &GUID) -> Option<ComPtr> {
        let vtbl = *(self.0 as *mut *const IUnknownVtbl);
        let mut out: *mut c_void = null_mut();
        if ((*vtbl).query_interface)(self.0, iid, &mut out) >= 0 {
            ComPtr::from_raw(out)
        } else {
            None
        }
    }
}

impl Drop for ComPtr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let vtbl = *(self.0 as *mut *const IUnknownVtbl);
                ((*vtbl).release)(self.0);
            }
            self.0 = null_mut();
        }
    }
}

// Dynamically loaded WinRT runtime functions from combase.dll
type RoInitializeFn = unsafe extern "system" fn(i32) -> HRESULT;
type RoUninitializeFn = unsafe extern "system" fn();
type RoGetActivationFactoryFn =
    unsafe extern "system" fn(HSTRING, *const GUID, *mut *mut c_void) -> HRESULT;
type WindowsCreateStringFn = unsafe extern "system" fn(*const u16, u32, *mut HSTRING) -> HRESULT;
type WindowsDeleteStringFn = unsafe extern "system" fn(HSTRING) -> HRESULT;
type WindowsGetStringRawBufferFn = unsafe extern "system" fn(HSTRING, *mut u32) -> *const u16;

struct CombaseApi {
    module: HMODULE,
    ro_initialize: RoInitializeFn,
    ro_uninitialize: RoUninitializeFn,
    ro_get_activation_factory: RoGetActivationFactoryFn,
    windows_create_string: WindowsCreateStringFn,
    windows_delete_string: WindowsDeleteStringFn,
    windows_get_string_raw_buffer: WindowsGetStringRawBufferFn,
}

impl CombaseApi {
    unsafe fn load() -> Option<Self> {
        let wide = to_wide("combase.dll");
        let module = LoadLibraryW(wide.as_ptr());
        if module.is_null() {
            return None;
        }
        let load_sym = |name: &[u8]| GetProcAddress(module, name.as_ptr());

        let (Some(p_init), Some(p_uninit), Some(p_factory), Some(p_create), Some(p_del), Some(p_buf)) = (
            load_sym(b"RoInitialize\0"),
            load_sym(b"RoUninitialize\0"),
            load_sym(b"RoGetActivationFactory\0"),
            load_sym(b"WindowsCreateString\0"),
            load_sym(b"WindowsDeleteString\0"),
            load_sym(b"WindowsGetStringRawBuffer\0"),
        ) else {
            FreeLibrary(module);
            return None;
        };

        Some(Self {
            module,
            ro_initialize: std::mem::transmute::<_, RoInitializeFn>(p_init),
            ro_uninitialize: std::mem::transmute::<_, RoUninitializeFn>(p_uninit),
            ro_get_activation_factory: std::mem::transmute::<_, RoGetActivationFactoryFn>(
                p_factory,
            ),
            windows_create_string: std::mem::transmute::<_, WindowsCreateStringFn>(p_create),
            windows_delete_string: std::mem::transmute::<_, WindowsDeleteStringFn>(p_del),
            windows_get_string_raw_buffer: std::mem::transmute::<_, WindowsGetStringRawBufferFn>(
                p_buf,
            ),
        })
    }

    unsafe fn make_hstring(&self, s: &str) -> Option<OwnedHString<'_>> {
        let wide: Vec<u16> = s.encode_utf16().collect();
        let mut hs: HSTRING = null_mut();
        let hr = (self.windows_create_string)(wide.as_ptr(), wide.len() as u32, &mut hs);
        if hr >= 0 {
            Some(OwnedHString { api: self, hs })
        } else {
            None
        }
    }

    unsafe fn hstring_to_string_and_delete(&self, hs: HSTRING) -> String {
        if hs.is_null() {
            return String::new();
        }
        let mut len: u32 = 0;
        let ptr = (self.windows_get_string_raw_buffer)(hs, &mut len);
        let out = if !ptr.is_null() && len > 0 {
            String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len as usize))
        } else {
            String::new()
        };
        let _ = (self.windows_delete_string)(hs);
        out
    }

    unsafe fn get_activation_factory(&self, class_name: &str, iid: &GUID) -> Option<ComPtr> {
        let hs = self.make_hstring(class_name)?;
        let mut factory: *mut c_void = null_mut();
        let hr = (self.ro_get_activation_factory)(hs.hs, iid, &mut factory);
        if hr >= 0 {
            ComPtr::from_raw(factory)
        } else {
            None
        }
    }
}

impl Drop for CombaseApi {
    fn drop(&mut self) {
        if !self.module.is_null() {
            unsafe {
                FreeLibrary(self.module);
            }
            self.module = null_mut();
        }
    }
}

struct OwnedHString<'a> {
    api: &'a CombaseApi,
    hs: HSTRING,
}

impl Drop for OwnedHString<'_> {
    fn drop(&mut self) {
        if !self.hs.is_null() {
            unsafe {
                let _ = (self.api.windows_delete_string)(self.hs);
            }
            self.hs = null_mut();
        }
    }
}

// --- WinRT IAsyncOperationCompletedHandler / IAsyncOperationWithProgressCompletedHandler ---

struct AsyncWaitState {
    event: OwnedHandle,
    status: AtomicI32,
}

#[repr(C)]
struct AsyncCompletedCallbackVtbl {
    query_interface: unsafe extern "system" fn(
        *mut AsyncCompletedCallback,
        *const GUID,
        *mut *mut c_void,
    ) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut AsyncCompletedCallback) -> u32,
    release: unsafe extern "system" fn(*mut AsyncCompletedCallback) -> u32,
    invoke: unsafe extern "system" fn(*mut AsyncCompletedCallback, *mut c_void, i32) -> HRESULT,
}

#[repr(C)]
struct AsyncCompletedCallback {
    vtbl: *const AsyncCompletedCallbackVtbl,
    refs: AtomicU32,
    expected_iid: GUID,
    wait_state: Arc<AsyncWaitState>,
}

static ASYNC_COMPLETED_VTBL: AsyncCompletedCallbackVtbl = AsyncCompletedCallbackVtbl {
    query_interface: async_cb_qi,
    add_ref: async_cb_add_ref,
    release: async_cb_release,
    invoke: async_cb_invoke,
};

unsafe extern "system" fn async_cb_qi(
    this: *mut AsyncCompletedCallback,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() {
        return E_POINTER;
    }
    if !riid.is_null()
        && (guid_eq(&*riid, &IID_IUNKNOWN)
            || guid_eq(&*riid, &IID_IAGILE_OBJECT)
            || guid_eq(&*riid, &(*this).expected_iid))
    {
        *ppv = this as *mut c_void;
        async_cb_add_ref(this);
        S_OK
    } else {
        *ppv = null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn async_cb_add_ref(this: *mut AsyncCompletedCallback) -> u32 {
    (*this).refs.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn async_cb_release(this: *mut AsyncCompletedCallback) -> u32 {
    let prev = (*this).refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this));
        0
    } else {
        prev - 1
    }
}

unsafe extern "system" fn async_cb_invoke(
    this: *mut AsyncCompletedCallback,
    _async_info: *mut c_void,
    async_status: i32,
) -> HRESULT {
    let cb = &*this;
    cb.wait_state.status.store(async_status, Ordering::Release);
    let ev = cb.wait_state.event.0;
    if !ev.is_null() {
        SetEvent(ev);
    }
    S_OK
}

unsafe fn await_async_op_ptr(
    op: &ComPtr,
    handler_iid: &GUID,
    timeout_ms: u32,
) -> Option<ComPtr> {
    let event = OwnedHandle(CreateEventW(null(), 0, 0, null()));
    if event.0.is_null() {
        return None;
    }
    let wait_state = Arc::new(AsyncWaitState {
        event,
        status: AtomicI32::new(0),
    });
    let cb = Box::into_raw(Box::new(AsyncCompletedCallback {
        vtbl: &ASYNC_COMPLETED_VTBL,
        refs: AtomicU32::new(1),
        expected_iid: *handler_iid,
        wait_state: wait_state.clone(),
    }));

    let vtbl = *(op.as_ptr() as *mut *const IAsyncOperationPtrVtbl);
    let hr = ((*vtbl).put_completed)(op.as_ptr(), cb as *mut c_void);
    async_cb_release(cb);
    if hr < 0 {
        return None;
    }

    let wait_res = WaitForSingleObject(wait_state.event.0, timeout_ms);
    if wait_res != WAIT_OBJECT_0 || wait_state.status.load(Ordering::Acquire) != 1 {
        return None;
    }

    let mut result: *mut c_void = null_mut();
    if ((*vtbl).get_results)(op.as_ptr(), &mut result) >= 0 {
        ComPtr::from_raw(result)
    } else {
        None
    }
}

unsafe fn await_async_op_bool(op: &ComPtr, timeout_ms: u32) -> bool {
    let event = OwnedHandle(CreateEventW(null(), 0, 0, null()));
    if event.0.is_null() {
        return false;
    }
    let wait_state = Arc::new(AsyncWaitState {
        event,
        status: AtomicI32::new(0),
    });
    let cb = Box::into_raw(Box::new(AsyncCompletedCallback {
        vtbl: &ASYNC_COMPLETED_VTBL,
        refs: AtomicU32::new(1),
        expected_iid: IID_ASYNC_OP_COMPLETED_BOOL,
        wait_state: wait_state.clone(),
    }));

    let vtbl = *(op.as_ptr() as *mut *const IAsyncOperationBoolVtbl);
    let hr = ((*vtbl).put_completed)(op.as_ptr(), cb as *mut c_void);
    async_cb_release(cb);
    if hr < 0 {
        return false;
    }

    let wait_res = WaitForSingleObject(wait_state.event.0, timeout_ms);
    if wait_res != WAIT_OBJECT_0 || wait_state.status.load(Ordering::Acquire) != 1 {
        return false;
    }

    let mut result: u8 = 0;
    ((*vtbl).get_results)(op.as_ptr(), &mut result) >= 0 && result != 0
}

unsafe fn await_async_op_with_progress_ptr(
    op: &ComPtr,
    handler_iid: &GUID,
    timeout_ms: u32,
) -> Option<ComPtr> {
    let event = OwnedHandle(CreateEventW(null(), 0, 0, null()));
    if event.0.is_null() {
        return None;
    }
    let wait_state = Arc::new(AsyncWaitState {
        event,
        status: AtomicI32::new(0),
    });
    let cb = Box::into_raw(Box::new(AsyncCompletedCallback {
        vtbl: &ASYNC_COMPLETED_VTBL,
        refs: AtomicU32::new(1),
        expected_iid: *handler_iid,
        wait_state: wait_state.clone(),
    }));

    let vtbl = *(op.as_ptr() as *mut *const IAsyncOperationWithProgressPtrVtbl);
    let hr = ((*vtbl).put_completed)(op.as_ptr(), cb as *mut c_void);
    async_cb_release(cb);
    if hr < 0 {
        return None;
    }

    let wait_res = WaitForSingleObject(wait_state.event.0, timeout_ms);
    if wait_res != WAIT_OBJECT_0 || wait_state.status.load(Ordering::Acquire) != 1 {
        return None;
    }

    let mut result: *mut c_void = null_mut();
    if ((*vtbl).get_results)(op.as_ptr(), &mut result) >= 0 {
        ComPtr::from_raw(result)
    } else {
        None
    }
}

// --- WinRT TypedEventHandler<TSender, TArgs> ---

#[repr(C)]
struct TypedEventCallbackVtbl {
    query_interface: unsafe extern "system" fn(
        *mut TypedEventCallback,
        *const GUID,
        *mut *mut c_void,
    ) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut TypedEventCallback) -> u32,
    release: unsafe extern "system" fn(*mut TypedEventCallback) -> u32,
    invoke:
        unsafe extern "system" fn(*mut TypedEventCallback, *mut c_void, *mut c_void) -> HRESULT,
}

#[repr(C)]
struct TypedEventCallback {
    vtbl: *const TypedEventCallbackVtbl,
    refs: AtomicU32,
    expected_iid: GUID,
    wake_event: Arc<SyncEventHandle>,
    flag: Arc<AtomicBool>,
}

static TYPED_EVENT_VTBL: TypedEventCallbackVtbl = TypedEventCallbackVtbl {
    query_interface: typed_cb_qi,
    add_ref: typed_cb_add_ref,
    release: typed_cb_release,
    invoke: typed_cb_invoke,
};

unsafe extern "system" fn typed_cb_qi(
    this: *mut TypedEventCallback,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() {
        return E_POINTER;
    }
    if !riid.is_null()
        && (guid_eq(&*riid, &IID_IUNKNOWN)
            || guid_eq(&*riid, &IID_IAGILE_OBJECT)
            || guid_eq(&*riid, &(*this).expected_iid))
    {
        *ppv = this as *mut c_void;
        typed_cb_add_ref(this);
        S_OK
    } else {
        *ppv = null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn typed_cb_add_ref(this: *mut TypedEventCallback) -> u32 {
    (*this).refs.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn typed_cb_release(this: *mut TypedEventCallback) -> u32 {
    let prev = (*this).refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this));
        0
    } else {
        prev - 1
    }
}

unsafe extern "system" fn typed_cb_invoke(
    this: *mut TypedEventCallback,
    _sender: *mut c_void,
    _args: *mut c_void,
) -> HRESULT {
    let cb = &*this;
    cb.flag.store(true, Ordering::Release);
    cb.wake_event.signal();
    S_OK
}

fn new_typed_event_callback(
    expected_iid: GUID,
    wake_event: Arc<SyncEventHandle>,
    flag: Arc<AtomicBool>,
) -> *mut TypedEventCallback {
    Box::into_raw(Box::new(TypedEventCallback {
        vtbl: &TYPED_EVENT_VTBL,
        refs: AtomicU32::new(1),
        expected_iid,
        wake_event,
        flag,
    }))
}

// --- GSMTC Session Subscription Guard ---

struct ActiveGsmtcSession {
    session: ComPtr,
    source_app_id: String,
    media_token: Option<EventRegistrationToken>,
    playback_token: Option<EventRegistrationToken>,
    timeline_token: Option<EventRegistrationToken>,
    last_start_ticks: i64,
}

impl ActiveGsmtcSession {
    unsafe fn subscribe(
        session: ComPtr,
        source_app_id: String,
        wake_event: &Arc<SyncEventHandle>,
        dirty_flag: &Arc<AtomicBool>,
    ) -> Self {
        let vtbl = *(session.as_ptr() as *mut *const IGsmtcSessionVtbl);

        let cb_media = new_typed_event_callback(
            IID_TYPED_HANDLER_MEDIA_PROPS,
            wake_event.clone(),
            dirty_flag.clone(),
        );
        let mut tok_media = EventRegistrationToken::default();
        let media_token = if ((*vtbl).add_media_properties_changed)(
            session.as_ptr(),
            cb_media as *mut c_void,
            &mut tok_media,
        ) >= 0
        {
            Some(tok_media)
        } else {
            None
        };
        typed_cb_release(cb_media);

        let cb_pb = new_typed_event_callback(
            IID_TYPED_HANDLER_PLAYBACK_INFO,
            wake_event.clone(),
            dirty_flag.clone(),
        );
        let mut tok_pb = EventRegistrationToken::default();
        let playback_token = if ((*vtbl).add_playback_info_changed)(
            session.as_ptr(),
            cb_pb as *mut c_void,
            &mut tok_pb,
        ) >= 0
        {
            Some(tok_pb)
        } else {
            None
        };
        typed_cb_release(cb_pb);

        let cb_tl = new_typed_event_callback(
            IID_TYPED_HANDLER_TIMELINE,
            wake_event.clone(),
            dirty_flag.clone(),
        );
        let mut tok_tl = EventRegistrationToken::default();
        let timeline_token = if ((*vtbl).add_timeline_properties_changed)(
            session.as_ptr(),
            cb_tl as *mut c_void,
            &mut tok_tl,
        ) >= 0
        {
            Some(tok_tl)
        } else {
            None
        };
        typed_cb_release(cb_tl);

        Self {
            session,
            source_app_id,
            media_token,
            playback_token,
            timeline_token,
            last_start_ticks: 0,
        }
    }
}

impl Drop for ActiveGsmtcSession {
    fn drop(&mut self) {
        unsafe {
            let vtbl = *(self.session.as_ptr() as *mut *const IGsmtcSessionVtbl);
            if let Some(tok) = self.media_token.take() {
                let _ = ((*vtbl).remove_media_properties_changed)(self.session.as_ptr(), tok);
            }
            if let Some(tok) = self.playback_token.take() {
                let _ = ((*vtbl).remove_playback_info_changed)(self.session.as_ptr(), tok);
            }
            if let Some(tok) = self.timeline_token.take() {
                let _ = ((*vtbl).remove_timeline_properties_changed)(self.session.as_ptr(), tok);
            }
        }
    }
}

struct GsmtcManagerHandle {
    manager: ComPtr,
    current_token: Option<EventRegistrationToken>,
    sessions_token: Option<EventRegistrationToken>,
}

impl Drop for GsmtcManagerHandle {
    fn drop(&mut self) {
        unsafe {
            let vtbl = *(self.manager.as_ptr() as *mut *const IGsmtcSessionManagerVtbl);
            if let Some(tok) = self.current_token.take() {
                let _ = ((*vtbl).remove_current_session_changed)(self.manager.as_ptr(), tok);
            }
            if let Some(tok) = self.sessions_token.take() {
                let _ = ((*vtbl).remove_sessions_changed)(self.manager.as_ptr(), tok);
            }
        }
    }
}

unsafe fn acquire_gsmtc_manager(
    api: &CombaseApi,
    wake_event: &Arc<SyncEventHandle>,
    sessions_dirty: &Arc<AtomicBool>,
) -> Option<GsmtcManagerHandle> {
    let factory = api.get_activation_factory(
        "Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager",
        &IID_GSMTC_MANAGER_STATICS,
    )?;
    let f_vtbl = *(factory.as_ptr() as *mut *const IGsmtcSessionManagerStaticsVtbl);
    let mut op_raw: *mut c_void = null_mut();
    if ((*f_vtbl).request_async)(factory.as_ptr(), &mut op_raw) < 0 {
        return None;
    }
    let op = ComPtr::from_raw(op_raw)?;
    let manager = await_async_op_ptr(&op, &IID_ASYNC_OP_COMPLETED_MGR, 4000)?;

    let m_vtbl = *(manager.as_ptr() as *mut *const IGsmtcSessionManagerVtbl);

    let cb_cur = new_typed_event_callback(
        IID_TYPED_HANDLER_CURRENT_SESSION,
        wake_event.clone(),
        sessions_dirty.clone(),
    );
    let mut tok_cur = EventRegistrationToken::default();
    let current_token = if ((*m_vtbl).add_current_session_changed)(
        manager.as_ptr(),
        cb_cur as *mut c_void,
        &mut tok_cur,
    ) >= 0
    {
        Some(tok_cur)
    } else {
        None
    };
    typed_cb_release(cb_cur);

    let cb_ses = new_typed_event_callback(
        IID_TYPED_HANDLER_SESSIONS_CHANGED,
        wake_event.clone(),
        sessions_dirty.clone(),
    );
    let mut tok_ses = EventRegistrationToken::default();
    let sessions_token = if ((*m_vtbl).add_sessions_changed)(
        manager.as_ptr(),
        cb_ses as *mut c_void,
        &mut tok_ses,
    ) >= 0
    {
        Some(tok_ses)
    } else {
        None
    };
    typed_cb_release(cb_ses);

    Some(GsmtcManagerHandle {
        manager,
        current_token,
        sessions_token,
    })
}

fn friendly_source_label(app_id: &str) -> String {
    let lower = app_id.to_ascii_lowercase();
    if lower.contains("spotify") {
        return "Spotify".to_string();
    }
    if lower.contains("chrome") {
        return "Chrome".to_string();
    }
    if lower.contains("msedge") || lower.contains("edge") {
        return "Edge".to_string();
    }
    if lower.contains("firefox") {
        return "Firefox".to_string();
    }
    if lower.contains("brave") {
        return "Brave".to_string();
    }
    if lower.contains("opera") {
        return "Opera".to_string();
    }
    if lower.contains("applemusic") || lower.contains("itunes") {
        return "Apple Music".to_string();
    }
    if lower.contains("vlc") {
        return "VLC".to_string();
    }
    if lower.contains("foobar") {
        return "foobar2000".to_string();
    }
    if lower.contains("tidal") {
        return "TIDAL".to_string();
    }
    if lower.contains("zune") || lower.contains("mediaplayer") {
        return "Media Player".to_string();
    }
    let clean = app_id
        .rsplit(['\\', '/', '!'])
        .next()
        .unwrap_or(app_id)
        .split('_')
        .next()
        .unwrap_or(app_id)
        .trim_end_matches(".exe")
        .trim_end_matches(".EXE")
        .trim();
    if clean.is_empty() {
        "Media".to_string()
    } else {
        clean.to_string()
    }
}

unsafe fn session_app_id(api: &CombaseApi, session: &ComPtr) -> String {
    let vtbl = *(session.as_ptr() as *mut *const IGsmtcSessionVtbl);
    let mut hs: HSTRING = null_mut();
    if ((*vtbl).get_source_app_user_model_id)(session.as_ptr(), &mut hs) >= 0 {
        api.hstring_to_string_and_delete(hs)
    } else {
        String::new()
    }
}

unsafe fn session_playback_status_raw(session: &ComPtr) -> i32 {
    let vtbl = *(session.as_ptr() as *mut *const IGsmtcSessionVtbl);
    let mut pb_raw: *mut c_void = null_mut();
    if ((*vtbl).get_playback_info)(session.as_ptr(), &mut pb_raw) < 0 {
        return 0;
    }
    let Some(pb) = ComPtr::from_raw(pb_raw) else {
        return 0;
    };
    let pb_vtbl = *(pb.as_ptr() as *mut *const IGsmtcPlaybackInfoVtbl);
    let mut status: i32 = 0;
    let _ = ((*pb_vtbl).get_playback_status)(pb.as_ptr(), &mut status);
    status
}

unsafe fn select_best_gsmtc_session(
    api: &CombaseApi,
    manager: &ComPtr,
) -> Option<(ComPtr, String)> {
    let m_vtbl = *(manager.as_ptr() as *mut *const IGsmtcSessionManagerVtbl);

    let mut cur_raw: *mut c_void = null_mut();
    let cur_session = if ((*m_vtbl).get_current_session)(manager.as_ptr(), &mut cur_raw) >= 0 {
        ComPtr::from_raw(cur_raw)
    } else {
        None
    };
    let cur_app_id = cur_session
        .as_ref()
        .map(|s| session_app_id(api, s))
        .unwrap_or_default();

    let mut vec_raw: *mut c_void = null_mut();
    if ((*m_vtbl).get_sessions)(manager.as_ptr(), &mut vec_raw) < 0 {
        return cur_session.map(|s| (s, cur_app_id));
    }
    let Some(vec_view) = ComPtr::from_raw(vec_raw) else {
        return cur_session.map(|s| (s, cur_app_id));
    };

    let v_vtbl = *(vec_view.as_ptr() as *mut *const IVectorViewPtrVtbl);
    let mut count: u32 = 0;
    if ((*v_vtbl).get_size)(vec_view.as_ptr(), &mut count) < 0 || count == 0 {
        return cur_session.map(|s| (s, cur_app_id));
    }

    let mut best: Option<(i32, ComPtr, String)> = None;
    for i in 0..count.min(32) {
        let mut item_raw: *mut c_void = null_mut();
        if ((*v_vtbl).get_at)(vec_view.as_ptr(), i, &mut item_raw) < 0 {
            continue;
        }
        let Some(item) = ComPtr::from_raw(item_raw) else {
            continue;
        };
        let app_id = session_app_id(api, &item);
        let status = session_playback_status_raw(&item);
        let is_spotify = app_id.to_ascii_lowercase().contains("spotify");
        let is_current = !cur_app_id.is_empty() && app_id.eq_ignore_ascii_case(&cur_app_id);

        // Priority: Playing Spotify > Playing any app > Paused Spotify > current session
        let score = match (status, is_spotify, is_current) {
            (4, true, _) => 400,
            (4, false, true) => 320,
            (4, false, false) => 300,
            (5, true, _) => 200,
            (_, _, true) if status != 0 => 120,
            (5, false, false) => 80,
            (_, _, true) => 60,
            _ if status != 0 => 40,
            _ => 10,
        };

        let take = best.as_ref().map(|(s, _, _)| score > *s).unwrap_or(true);
        if take {
            best = Some((score, item, app_id));
        }
    }

    best.map(|(_, s, id)| (s, id))
        .or_else(|| cur_session.map(|s| (s, cur_app_id)))
}

unsafe fn read_winrt_thumbnail_bytes(api: &CombaseApi, thumb_ref: &ComPtr) -> Option<Vec<u8>> {
    let ref_vtbl = *(thumb_ref.as_ptr() as *mut *const IRandomAccessStreamReferenceVtbl);
    let mut open_op_raw: *mut c_void = null_mut();
    if ((*ref_vtbl).open_read_async)(thumb_ref.as_ptr(), &mut open_op_raw) < 0 {
        return None;
    }
    let open_op = ComPtr::from_raw(open_op_raw)?;
    let stream_ct = await_async_op_ptr(&open_op, &IID_ASYNC_OP_COMPLETED_STREAM, 3000)?;

    // Ensure stream is closed on drop
    struct StreamCloser(Option<ComPtr>);
    impl Drop for StreamCloser {
        fn drop(&mut self) {
            if let Some(ref c) = self.0 {
                unsafe {
                    let v = *(c.as_ptr() as *mut *const IClosableVtbl);
                    let _ = ((*v).close)(c.as_ptr());
                }
            }
        }
    }
    let _closer = StreamCloser(stream_ct.query_interface(&IID_ICLOSABLE));

    let ras = stream_ct.query_interface(&IID_IRANDOM_ACCESS_STREAM)?;
    let ras_vtbl = *(ras.as_ptr() as *mut *const IRandomAccessStreamVtbl);
    let mut size: u64 = 0;
    let _ = ((*ras_vtbl).get_size)(ras.as_ptr(), &mut size);
    if size > MAX_IMAGE_BYTES as u64 {
        return None;
    }

    let input_stream = stream_ct.query_interface(&IID_IINPUT_STREAM)?;
    let in_vtbl = *(input_stream.as_ptr() as *mut *const IInputStreamVtbl);

    let buf_factory =
        api.get_activation_factory("Windows.Storage.Streams.Buffer", &IID_IBUFFER_FACTORY)?;
    let bf_vtbl = *(buf_factory.as_ptr() as *mut *const IBufferFactoryVtbl);

    let chunk_cap: u32 = if size > 0 {
        (size as u32).min(64 * 1024)
    } else {
        64 * 1024
    };
    let mut buf_raw: *mut c_void = null_mut();
    if ((*bf_vtbl).create)(buf_factory.as_ptr(), chunk_cap, &mut buf_raw) < 0 {
        return None;
    }
    let read_buf = ComPtr::from_raw(buf_raw)?;

    let mut out = Vec::with_capacity((size as usize).min(256 * 1024));
    while out.len() < MAX_IMAGE_BYTES {
        let want = chunk_cap.min((MAX_IMAGE_BYTES - out.len()) as u32);
        let mut read_op_raw: *mut c_void = null_mut();
        if ((*in_vtbl).read_async)(
            input_stream.as_ptr(),
            read_buf.as_ptr(),
            want,
            0, // InputStreamOptions::None
            &mut read_op_raw,
        ) < 0
        {
            break;
        }
        let Some(read_op) = ComPtr::from_raw(read_op_raw) else {
            break;
        };
        let Some(filled_buf) = await_async_op_with_progress_ptr(
            &read_op,
            &IID_ASYNC_OP_PROG_COMPLETED_IBUFFER_U32,
            3000,
        ) else {
            break;
        };

        let ib_vtbl = *(filled_buf.as_ptr() as *mut *const IBufferVtbl);
        let mut got_len: u32 = 0;
        if ((*ib_vtbl).get_length)(filled_buf.as_ptr(), &mut got_len) < 0 || got_len == 0 {
            break;
        }

        let Some(byte_access) = filled_buf.query_interface(&IID_IBUFFER_BYTE_ACCESS) else {
            break;
        };
        let ba_vtbl = *(byte_access.as_ptr() as *mut *const IBufferByteAccessVtbl);
        let mut data_ptr: *mut u8 = null_mut();
        if ((*ba_vtbl).buffer)(byte_access.as_ptr(), &mut data_ptr) < 0 || data_ptr.is_null() {
            break;
        }

        let take = (got_len as usize).min(MAX_IMAGE_BYTES - out.len());
        out.extend_from_slice(std::slice::from_raw_parts(data_ptr, take));
        if size > 0 && out.len() as u64 >= size {
            break;
        }
    }

    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn current_windows_filetime_ticks() -> i64 {
    unsafe {
        let mut ft: FILETIME = zeroed();
        GetSystemTimeAsFileTime(&mut ft);
        (((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)) as i64
    }
}

unsafe fn read_gsmtc_snapshot(
    api: &CombaseApi,
    active: &mut ActiveGsmtcSession,
    prev: &MediaSnapshot,
    art_cache: &mut LruMap<String, (Arc<IconImage>, (u8, u8, u8))>,
) -> Option<MediaSnapshot> {
    let s_vtbl = *(active.session.as_ptr() as *mut *const IGsmtcSessionVtbl);

    // 1. PlaybackInfo
    let mut status = PlaybackStatus::Stopped;
    let mut can_seek = false;
    let mut is_shuffle = false;
    let mut repeat_mode = RepeatMode::Off;

    let mut pb_raw: *mut c_void = null_mut();
    if ((*s_vtbl).get_playback_info)(active.session.as_ptr(), &mut pb_raw) >= 0 {
        if let Some(pb) = ComPtr::from_raw(pb_raw) {
            let pb_vtbl = *(pb.as_ptr() as *mut *const IGsmtcPlaybackInfoVtbl);
            let mut st_raw: i32 = 0;
            if ((*pb_vtbl).get_playback_status)(pb.as_ptr(), &mut st_raw) >= 0 {
                status = match st_raw {
                    4 => PlaybackStatus::Playing,
                    5 => PlaybackStatus::Paused,
                    _ => PlaybackStatus::Stopped,
                };
            }

            let mut ctrl_raw: *mut c_void = null_mut();
            if ((*pb_vtbl).get_controls)(pb.as_ptr(), &mut ctrl_raw) >= 0 {
                if let Some(ctrl) = ComPtr::from_raw(ctrl_raw) {
                    let c_vtbl = *(ctrl.as_ptr() as *mut *const IGsmtcPlaybackControlsVtbl);
                    let mut pos_en: u8 = 0;
                    if ((*c_vtbl).get_is_playback_position_enabled)(ctrl.as_ptr(), &mut pos_en) >= 0
                    {
                        can_seek = pos_en != 0;
                    }
                }
            }

            let mut shuf_raw: *mut c_void = null_mut();
            if ((*pb_vtbl).get_is_shuffle_active)(pb.as_ptr(), &mut shuf_raw) >= 0 {
                if let Some(shuf_ref) = ComPtr::from_raw(shuf_raw) {
                    let r_vtbl = *(shuf_ref.as_ptr() as *mut *const IReferenceBoolVtbl);
                    let mut val: u8 = 0;
                    if ((*r_vtbl).get_value)(shuf_ref.as_ptr(), &mut val) >= 0 {
                        is_shuffle = val != 0;
                    }
                }
            }

            let mut rep_raw: *mut c_void = null_mut();
            if ((*pb_vtbl).get_auto_repeat_mode)(pb.as_ptr(), &mut rep_raw) >= 0 {
                if let Some(rep_ref) = ComPtr::from_raw(rep_raw) {
                    let r_vtbl = *(rep_ref.as_ptr() as *mut *const IReferenceI32Vtbl);
                    let mut val: i32 = 0;
                    if ((*r_vtbl).get_value)(rep_ref.as_ptr(), &mut val) >= 0 {
                        // Windows.Media.MediaPlaybackAutoRepeatMode: 0=None, 1=Track, 2=List
                        repeat_mode = match val {
                            1 => RepeatMode::Track,
                            2 => RepeatMode::Context,
                            _ => RepeatMode::Off,
                        };
                    }
                }
            }
        }
    }

    // 2. TimelineProperties
    let mut position_ms = 0u64;
    let mut duration_ms = 0u64;
    let mut tl_raw: *mut c_void = null_mut();
    if ((*s_vtbl).get_timeline_properties)(active.session.as_ptr(), &mut tl_raw) >= 0 {
        if let Some(tl) = ComPtr::from_raw(tl_raw) {
            let tl_vtbl = *(tl.as_ptr() as *mut *const IGsmtcTimelinePropertiesVtbl);
            let mut start_t: i64 = 0;
            let mut end_t: i64 = 0;
            let mut pos_t: i64 = 0;
            let mut updated_ft: i64 = 0;
            let _ = ((*tl_vtbl).get_start_time)(tl.as_ptr(), &mut start_t);
            let _ = ((*tl_vtbl).get_end_time)(tl.as_ptr(), &mut end_t);
            let _ = ((*tl_vtbl).get_position)(tl.as_ptr(), &mut pos_t);
            let _ = ((*tl_vtbl).get_last_updated_time)(tl.as_ptr(), &mut updated_ft);

            active.last_start_ticks = start_t;
            duration_ms = ((end_t - start_t).max(0) / 10_000) as u64;
            let mut pos = ((pos_t - start_t).max(0) / 10_000) as u64;
            if status == PlaybackStatus::Playing && updated_ft > 0 {
                let now_ft = current_windows_filetime_ticks();
                let delta_ticks = now_ft.saturating_sub(updated_ft);
                if delta_ticks > 0 && delta_ticks < 6 * 3600 * 10_000_000i64 {
                    pos = pos.saturating_add((delta_ticks / 10_000) as u64);
                }
            }
            if duration_ms > 0 {
                pos = pos.min(duration_ms);
            }
            position_ms = pos;
        }
    }

    // 3. MediaProperties (async)
    let mut title = String::new();
    let mut artist = String::new();
    let mut album = String::new();
    let mut thumb_ref: Option<ComPtr> = None;

    let mut mp_op_raw: *mut c_void = null_mut();
    if ((*s_vtbl).try_get_media_properties_async)(active.session.as_ptr(), &mut mp_op_raw) >= 0 {
        if let Some(mp_op) = ComPtr::from_raw(mp_op_raw) {
            if let Some(mp) =
                await_async_op_ptr(&mp_op, &IID_ASYNC_OP_COMPLETED_MEDIA_PROPS, 2500)
            {
                let mp_vtbl = *(mp.as_ptr() as *mut *const IGsmtcMediaPropertiesVtbl);
                let mut hs: HSTRING = null_mut();
                if ((*mp_vtbl).get_title)(mp.as_ptr(), &mut hs) >= 0 {
                    title = api.hstring_to_string_and_delete(hs).trim().to_string();
                }
                hs = null_mut();
                if ((*mp_vtbl).get_artist)(mp.as_ptr(), &mut hs) >= 0 {
                    artist = api.hstring_to_string_and_delete(hs).trim().to_string();
                }
                if artist.is_empty() {
                    hs = null_mut();
                    if ((*mp_vtbl).get_album_artist)(mp.as_ptr(), &mut hs) >= 0 {
                        artist = api.hstring_to_string_and_delete(hs).trim().to_string();
                    }
                }
                hs = null_mut();
                if ((*mp_vtbl).get_album_title)(mp.as_ptr(), &mut hs) >= 0 {
                    album = api.hstring_to_string_and_delete(hs).trim().to_string();
                }
                let mut t_raw: *mut c_void = null_mut();
                if ((*mp_vtbl).get_thumbnail)(mp.as_ptr(), &mut t_raw) >= 0 {
                    thumb_ref = ComPtr::from_raw(t_raw);
                }
            }
        }
    }

    let audio = query_audio_snapshot();
    let mut snap = MediaSnapshot {
        connected: true,
        source_label: friendly_source_label(&active.source_app_id),
        sync_source_label: "SMTC".to_string(),
        source_app_id: active.source_app_id.clone(),
        track_id: String::new(),
        title,
        artist,
        album,
        art_url: String::new(),
        status,
        position_ms,
        duration_ms,
        updated_at_ms: now_monotonic_ms(),
        can_seek: can_seek && duration_ms > 0,
        volume: if audio.available {
            (audio.volume_pct as f32 / 100.0).clamp(0.0, 1.0)
        } else {
            prev.volume
        },
        is_muted: if audio.available {
            audio.muted
        } else {
            prev.is_muted
        },
        is_liked: false,
        is_shuffle,
        repeat_mode,
        supports_spotify_extras: false,
        album_art: None,
        accent_rgb: DEFAULT_ACCENT_RGB,
        lyrics: LyricsState::default(),
        spectrum: prev.spectrum,
        vocal_activity: prev.vocal_activity,
        vocal_onset: prev.vocal_onset,
        vocal_ratio: prev.vocal_ratio,
        vocal_progress: prev.vocal_progress,
        has_recent_audio: prev.has_recent_audio,
    };

    let next_key = snap.track_cache_key();
    let prev_key = prev.track_cache_key();

    if !next_key.is_empty() && next_key == prev_key {
        snap.lyrics = prev.lyrics.clone();
        if prev.album_art.is_some() {
            snap.album_art = prev.album_art.clone();
            snap.accent_rgb = prev.accent_rgb;
            return Some(snap);
        }
    }

    if !next_key.is_empty() {
        if let Some((cached_art, cached_rgb)) = art_cache.get(&next_key) {
            snap.album_art = Some(cached_art);
            snap.accent_rgb = cached_rgb;
            return Some(snap);
        }
    }

    if let Some(tref) = thumb_ref {
        if let Some(bytes) = read_winrt_thumbnail_bytes(api, &tref) {
            if let Some(img) = decode_image_bytes_to_96x96(&bytes) {
                let rgb = extract_accent_rgb(&img);
                if !next_key.is_empty() {
                    art_cache.insert(next_key, (img.clone(), rgb));
                }
                snap.album_art = Some(img);
                snap.accent_rgb = rgb;
            }
        }
    }

    Some(snap)
}

unsafe fn execute_gsmtc_command(
    ctx: &WatcherContext,
    active: Option<&ActiveGsmtcSession>,
    cmd: &MediaCommand,
) {
    match cmd {
        MediaCommand::FocusOrLaunchSpotify => {
            focus_or_launch_spotify();
        }
        MediaCommand::SetVolume(vol) => {
            let pct = (vol.clamp(0.0, 1.0) * 100.0).round() as u8;
            if let Some(audio) = set_master_volume_pct(pct) {
                let playing_audible = if let Ok(mut g) = ctx.shared_snapshot.lock() {
                    g.volume = (audio.volume_pct as f32 / 100.0).clamp(0.0, 1.0);
                    g.is_muted = audio.muted;
                    g.is_playing() && !g.is_muted
                } else {
                    false
                };
                ctx.update_playing_audible(playing_audible);
                ctx.post_media_updated();
            }
        }
        MediaCommand::ToggleMute => {
            if let Some(audio) = toggle_master_mute() {
                let playing_audible = if let Ok(mut g) = ctx.shared_snapshot.lock() {
                    g.volume = (audio.volume_pct as f32 / 100.0).clamp(0.0, 1.0);
                    g.is_muted = audio.muted;
                    g.is_playing() && !g.is_muted
                } else {
                    false
                };
                ctx.update_playing_audible(playing_audible);
                ctx.post_media_updated();
            }
        }
        MediaCommand::TogglePlayPause => {
            let mut ok = false;
            if let Some(ses) = active {
                let vtbl = *(ses.session.as_ptr() as *mut *const IGsmtcSessionVtbl);
                let mut op_raw: *mut c_void = null_mut();
                if ((*vtbl).try_toggle_play_pause_async)(ses.session.as_ptr(), &mut op_raw) >= 0 {
                    if let Some(op) = ComPtr::from_raw(op_raw) {
                        ok = await_async_op_bool(&op, 1500);
                    }
                }
            }
            if !ok {
                media_play_pause();
            }
        }
        MediaCommand::Next => {
            let mut ok = false;
            if let Some(ses) = active {
                let vtbl = *(ses.session.as_ptr() as *mut *const IGsmtcSessionVtbl);
                let mut op_raw: *mut c_void = null_mut();
                if ((*vtbl).try_skip_next_async)(ses.session.as_ptr(), &mut op_raw) >= 0 {
                    if let Some(op) = ComPtr::from_raw(op_raw) {
                        ok = await_async_op_bool(&op, 1500);
                    }
                }
            }
            if !ok {
                media_next_track();
            }
        }
        MediaCommand::Prev => {
            let mut ok = false;
            if let Some(ses) = active {
                let vtbl = *(ses.session.as_ptr() as *mut *const IGsmtcSessionVtbl);
                let mut op_raw: *mut c_void = null_mut();
                if ((*vtbl).try_skip_previous_async)(ses.session.as_ptr(), &mut op_raw) >= 0 {
                    if let Some(op) = ComPtr::from_raw(op_raw) {
                        ok = await_async_op_bool(&op, 1500);
                    }
                }
            }
            if !ok {
                media_prev_track();
            }
        }
        MediaCommand::SeekMs(ms) => {
            if let Some(ses) = active {
                let target_ticks = ses
                    .last_start_ticks
                    .saturating_add((*ms as i64).saturating_mul(10_000));
                let vtbl = *(ses.session.as_ptr() as *mut *const IGsmtcSessionVtbl);
                let mut op_raw: *mut c_void = null_mut();
                if ((*vtbl).try_change_playback_position_async)(
                    ses.session.as_ptr(),
                    target_ticks,
                    &mut op_raw,
                ) >= 0
                {
                    if let Some(op) = ComPtr::from_raw(op_raw) {
                        let _ = await_async_op_bool(&op, 1500);
                    }
                }
            }
        }
        MediaCommand::ToggleShuffle => {
            if let Some(ses) = active {
                let next_shuffle = ctx
                    .shared_snapshot
                    .lock()
                    .map(|g| !g.is_shuffle)
                    .unwrap_or(true);
                let vtbl = *(ses.session.as_ptr() as *mut *const IGsmtcSessionVtbl);
                let mut op_raw: *mut c_void = null_mut();
                if ((*vtbl).try_change_shuffle_active_async)(
                    ses.session.as_ptr(),
                    if next_shuffle { 1 } else { 0 },
                    &mut op_raw,
                ) >= 0
                {
                    if let Some(op) = ComPtr::from_raw(op_raw) {
                        let _ = await_async_op_bool(&op, 1500);
                    }
                }
            }
        }
        MediaCommand::CycleRepeat => {
            if let Some(ses) = active {
                let cur = ctx
                    .shared_snapshot
                    .lock()
                    .map(|g| g.repeat_mode)
                    .unwrap_or(RepeatMode::Off);
                // Windows.Media.MediaPlaybackAutoRepeatMode: 0=None, 1=Track, 2=List
                let next_winrt = match cur {
                    RepeatMode::Off => 2,
                    RepeatMode::Context => 1,
                    RepeatMode::Track => 0,
                };
                let vtbl = *(ses.session.as_ptr() as *mut *const IGsmtcSessionVtbl);
                let mut op_raw: *mut c_void = null_mut();
                if ((*vtbl).try_change_auto_repeat_mode_async)(
                    ses.session.as_ptr(),
                    next_winrt,
                    &mut op_raw,
                ) >= 0
                {
                    if let Some(op) = ComPtr::from_raw(op_raw) {
                        let _ = await_async_op_bool(&op, 1500);
                    }
                }
            }
        }
        MediaCommand::ToggleLike
        | MediaCommand::UpdatePort(_)
        | MediaCommand::SetTranslateConfig { .. }
        | MediaCommand::RepairSpicetifyBridge
        | MediaCommand::Shutdown => {}
    }
}

fn gsmtc_worker_thread(ctx: Arc<WatcherContext>, cmd_rx: mpsc::Receiver<MediaCommand>) {
    unsafe {
        let combase = CombaseApi::load();
        let ro_initialized = if let Some(ref api) = combase {
            (api.ro_initialize)(RO_INIT_MULTITHREADED) >= 0
        } else {
            false
        };

        let sessions_dirty = Arc::new(AtomicBool::new(true));
        let props_dirty = Arc::new(AtomicBool::new(true));

        let manager = if ro_initialized {
            combase
                .as_ref()
                .and_then(|api| acquire_gsmtc_manager(api, &ctx.gsmtc_wake, &sessions_dirty))
        } else {
            None
        };

        let mut active_session: Option<ActiveGsmtcSession> = None;
        let mut thumb_cache: LruMap<String, (Arc<IconImage>, (u8, u8, u8))> =
            LruMap::new(ART_CACHE_CAP);
        let mut last_lyrics_requested_key = String::new();

        while !ctx.is_shutdown() {
            // Drain all pending commands first
            let mut had_command = false;
            while let Ok(cmd) = cmd_rx.try_recv() {
                if matches!(cmd, MediaCommand::Shutdown) {
                    drop(active_session);
                    drop(manager);
                    if ro_initialized {
                        if let Some(ref api) = combase {
                            (api.ro_uninitialize)();
                        }
                    }
                    return;
                }
                had_command = true;
                // Re-check Spicetify authority in case it came online while queued
                if !matches!(cmd, MediaCommand::FocusOrLaunchSpotify)
                    && ctx.is_spicetify_authoritative()
                    && ctx.try_send_spicetify_command(&cmd)
                {
                    continue;
                }
                execute_gsmtc_command(&ctx, active_session.as_ref(), &cmd);
                props_dirty.store(true, Ordering::Release);
            }

            if !ctx.is_spicetify_authoritative() {
                let reselect = sessions_dirty.swap(false, Ordering::AcqRel);
                let refresh_props = props_dirty.swap(false, Ordering::AcqRel) || had_command;

                if let (Some(ref api), Some(ref mgr)) = (&combase, &manager) {
                    if reselect || active_session.is_none() {
                        if let Some((best_ptr, best_id)) =
                            select_best_gsmtc_session(api, &mgr.manager)
                        {
                            let same = active_session
                                .as_ref()
                                .map(|a| a.source_app_id == best_id)
                                .unwrap_or(false);
                            if !same {
                                active_session = Some(ActiveGsmtcSession::subscribe(
                                    best_ptr,
                                    best_id,
                                    &ctx.gsmtc_wake,
                                    &props_dirty,
                                ));
                            }
                        } else {
                            active_session = None;
                        }
                    }

                    if reselect || refresh_props {
                        let prev = ctx
                            .shared_snapshot
                            .lock()
                            .map(|g| g.clone())
                            .unwrap_or_default();

                        let next_snap = if let Some(ref mut active) = active_session {
                            read_gsmtc_snapshot(api, active, &prev, &mut thumb_cache)
                        } else {
                            None
                        };

                        if let Some(ref s) = next_snap {
                            if let Some(ref img) = s.album_art {
                                let t = s.title.trim().to_string();
                                if !t.is_empty() {
                                    if let Ok(mut g) = ctx.last_smtc_art.lock() {
                                        *g = Some((t, img.clone(), s.accent_rgb));
                                    }
                                }
                            }
                        }

                        let final_snap = match next_snap {
                            Some(s) if s.has_track() => Some(s),
                            other => {
                                // Lightweight Spotify window-title fallback when GSMTC is empty
                                spotify_window_title_fallback(&prev).or(other)
                            }
                        };

                        if !ctx.is_spicetify_authoritative() {
                            if let Some(snap) = final_snap {
                                let next_key = snap.track_cache_key();
                                let need_lyrics = snap.has_track()
                                    && snap.lyrics.is_empty()
                                    && !next_key.is_empty()
                                    && next_key != last_lyrics_requested_key;
                                let lyrics_job = if need_lyrics {
                                    last_lyrics_requested_key = next_key.clone();
                                    Some(FetchJob::Lyrics {
                                        track_key: next_key,
                                        title: snap.title.clone(),
                                        artist: snap.artist.clone(),
                                        album: snap.album.clone(),
                                        duration_ms: snap.duration_ms,
                                        delay_ms: 150,
                                    })
                                } else {
                                    None
                                };

                                let playing_audible = snap.is_playing() && !snap.is_muted;
                                if let Ok(mut guard) = ctx.shared_snapshot.lock() {
                                    *guard = snap;
                                }
                                ctx.update_playing_audible(playing_audible);
                                ctx.post_media_updated();
                                if let Some(job) = lyrics_job {
                                    ctx.enqueue_fetch(job);
                                }
                            } else {
                                let audio = query_audio_snapshot();
                                if let Ok(mut guard) = ctx.shared_snapshot.lock() {
                                    *guard = MediaSnapshot {
                                        volume: if audio.available {
                                            (audio.volume_pct as f32 / 100.0).clamp(0.0, 1.0)
                                        } else {
                                            guard.volume
                                        },
                                        is_muted: if audio.available {
                                            audio.muted
                                        } else {
                                            guard.is_muted
                                        },
                                        ..MediaSnapshot::default()
                                    };
                                }
                                ctx.update_playing_audible(false);
                                ctx.post_media_updated();
                            }
                        }
                    }
                } else if reselect || refresh_props {
                    // WinRT unavailable (older Windows): use Spotify window-title fallback
                    let prev = ctx
                        .shared_snapshot
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_default();
                    if let Some(snap) = spotify_window_title_fallback(&prev) {
                        let playing_audible = snap.is_playing() && !snap.is_muted;
                        if let Ok(mut guard) = ctx.shared_snapshot.lock() {
                            *guard = snap;
                        }
                        ctx.update_playing_audible(playing_audible);
                        ctx.post_media_updated();
                    }
                }
            }

            if ctx.is_shutdown() {
                break;
            }

            // Sleep indefinitely until a GSMTC event, command, or refresh wakes us (0.00% idle CPU)
            ctx.gsmtc_wake.wait(INFINITE);

            // Coalesce bursty GSMTC events (MediaProperties + PlaybackInfo + Timeline often fire together)
            if !ctx.is_shutdown()
                && (sessions_dirty.load(Ordering::Acquire) || props_dirty.load(Ordering::Acquire))
            {
                std::thread::sleep(Duration::from_millis(60));
            }
        }

        drop(active_session);
        drop(manager);
        if ro_initialized {
            if let Some(ref api) = combase {
                (api.ro_uninitialize)();
            }
        }
    }
}

// =========================================================================================
// Spotify Focus / Launch & Lightweight Window-Title Fallback
// =========================================================================================

struct SpotifyWindowSearch {
    found_hwnd: HWND,
    found_title: String,
}

unsafe fn query_process_exe_name(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let handle = OwnedHandle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid));
    if handle.0.is_null() {
        return None;
    }
    let mut buf = [0u16; 520];
    let mut len = buf.len() as u32;
    if QueryFullProcessImageNameW(handle.0, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) == 0
        || len == 0
    {
        return None;
    }
    let full = from_wide_slice(&buf[..len as usize]);
    let leaf = full.rsplit(['\\', '/']).next().unwrap_or(&full);
    Some(leaf.to_string())
}

unsafe fn read_window_title(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 || len > 512 {
        return String::new();
    }
    let mut buf = vec![0u16; (len + 1) as usize];
    let got = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    if got <= 0 {
        return String::new();
    }
    from_wide_slice(&buf[..got as usize]).trim().to_string()
}

unsafe extern "system" fn enum_spotify_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let state = &mut *(lparam as *mut SpotifyWindowSearch);
    let visible = IsWindowVisible(hwnd) != 0;
    let iconic = IsIconic(hwnd) != 0;
    if !visible && !iconic {
        return 1;
    }

    let mut cloaked: u32 = 0;
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED as u32,
        &mut cloaked as *mut u32 as *mut c_void,
        size_of::<u32>() as u32,
    ) >= 0
        && cloaked != 0
    {
        return 1;
    }

    let title = read_window_title(hwnd);
    if title.is_empty() {
        return 1;
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if let Some(exe) = query_process_exe_name(pid) {
        if exe.eq_ignore_ascii_case("Spotify.exe") {
            state.found_hwnd = hwnd;
            state.found_title = title;
            return 0;
        }
    }
    1
}

fn find_spotify_window() -> Option<(HWND, String)> {
    unsafe {
        let mut search = SpotifyWindowSearch {
            found_hwnd: null_mut(),
            found_title: String::new(),
        };
        EnumWindows(
            Some(enum_spotify_window_proc),
            &mut search as *mut SpotifyWindowSearch as LPARAM,
        );
        if search.found_hwnd.is_null() {
            None
        } else {
            Some((search.found_hwnd, search.found_title))
        }
    }
}

fn focus_or_launch_spotify() {
    if let Some((hwnd, _)) = find_spotify_window() {
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else {
                ShowWindow(hwnd, SW_SHOW);
            }
            let fg = GetForegroundWindow();
            let cur_tid = GetCurrentThreadId();
            let fg_tid = if !fg.is_null() {
                GetWindowThreadProcessId(fg, null_mut())
            } else {
                0
            };
            let target_tid = GetWindowThreadProcessId(hwnd, null_mut());
            let attached_fg = fg_tid != 0 && fg_tid != cur_tid
                && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
            let attached_target = target_tid != 0 && target_tid != cur_tid && target_tid != fg_tid
                && AttachThreadInput(cur_tid, target_tid, 1) != 0;

            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);

            if attached_target {
                AttachThreadInput(cur_tid, target_tid, 0);
            }
            if attached_fg {
                AttachThreadInput(cur_tid, fg_tid, 0);
            }
        }
        return;
    }

    launch_app_entry(
        "spotify:",
        None,
        Some("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"),
    );
}

fn spotify_window_title_fallback(prev: &MediaSnapshot) -> Option<MediaSnapshot> {
    let (_, title_text) = find_spotify_window()?;
    let trimmed = title_text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let audio = query_audio_snapshot();
    let vol = if audio.available {
        (audio.volume_pct as f32 / 100.0).clamp(0.0, 1.0)
    } else {
        prev.volume
    };
    let muted = if audio.available {
        audio.muted
    } else {
        prev.is_muted
    };

    if trimmed.eq_ignore_ascii_case("Spotify")
        || trimmed.eq_ignore_ascii_case("Spotify Free")
        || trimmed.eq_ignore_ascii_case("Spotify Premium")
    {
        if prev.has_track() && prev.source_label.eq_ignore_ascii_case("Spotify") {
            let mut paused = prev.clone();
            paused.connected = true;
            paused.status = PlaybackStatus::Paused;
            paused.updated_at_ms = now_monotonic_ms();
            paused.volume = vol;
            paused.is_muted = muted;
            return Some(paused);
        }
        return None;
    }

    let (artist, title) = trimmed.split_once(" - ")?;
    let artist = artist.trim();
    let title = title.trim();
    if title.is_empty() {
        return None;
    }

    let mut snap = MediaSnapshot {
        connected: true,
        source_label: "Spotify".to_string(),
        sync_source_label: "Spotify".to_string(),
        source_app_id: "Spotify.exe".to_string(),
        track_id: String::new(),
        title: title.to_string(),
        artist: artist.to_string(),
        album: String::new(),
        art_url: String::new(),
        status: PlaybackStatus::Playing,
        position_ms: 0,
        duration_ms: 0,
        updated_at_ms: now_monotonic_ms(),
        can_seek: false,
        volume: vol,
        is_muted: muted,
        is_liked: false,
        is_shuffle: false,
        repeat_mode: RepeatMode::Off,
        supports_spotify_extras: false,
        album_art: None,
        accent_rgb: DEFAULT_ACCENT_RGB,
        lyrics: LyricsState::default(),
        spectrum: prev.spectrum,
        vocal_activity: prev.vocal_activity,
        vocal_onset: prev.vocal_onset,
        vocal_ratio: prev.vocal_ratio,
        vocal_progress: prev.vocal_progress,
        has_recent_audio: prev.has_recent_audio,
    };

    if !snap.track_cache_key().is_empty() && snap.track_cache_key() == prev.track_cache_key() {
        snap.album_art = prev.album_art.clone();
        snap.accent_rgb = prev.accent_rgb;
        snap.lyrics = prev.lyrics.clone();
    }
    Some(snap)
}

// =========================================================================================
// 3. WinHTTP Downloader, GDI+ 96x96 Bitmap Decoder, and LRCLIB Synced Lyrics Fetcher
// =========================================================================================

struct OwnedHinternet(*mut c_void);

impl Drop for OwnedHinternet {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

struct GdiplusGuard {
    token: usize,
}

impl GdiplusGuard {
    fn start() -> Option<Self> {
        unsafe {
            let input = GdiplusStartupInput {
                GdiplusVersion: 1,
                DebugEventCallback: 0,
                SuppressBackgroundThread: 0,
                SuppressExternalCodecs: 0,
            };
            let mut token: usize = 0;
            if GdiplusStartup(&mut token, &input, null_mut()) == 0 {
                Some(Self { token })
            } else {
                None
            }
        }
    }
}

impl Drop for GdiplusGuard {
    fn drop(&mut self) {
        unsafe {
            GdiplusShutdown(self.token);
        }
    }
}

struct OwnedGpBitmap(*mut GpBitmap);

impl Drop for OwnedGpBitmap {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                GdipDisposeImage(self.0 as *mut GpImage);
            }
            self.0 = null_mut();
        }
    }
}

struct OwnedGpGraphics(*mut GpGraphics);

impl Drop for OwnedGpGraphics {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                GdipDeleteGraphics(self.0);
            }
            self.0 = null_mut();
        }
    }
}

fn parse_http_url(url: &str) -> Option<(bool, String, u16, String)> {
    let trimmed = url.trim();
    let (secure, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (false, r)
    } else {
        return None;
    };

    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return None;
    }

    let default_port = if secure {
        INTERNET_DEFAULT_HTTPS_PORT
    } else {
        INTERNET_DEFAULT_HTTP_PORT
    };

    let (host, port) = if authority.starts_with('[') {
        let end = authority.find(']')?;
        let h = &authority[1..end];
        let p = authority[end + 1..]
            .strip_prefix(':')
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(default_port);
        (h.to_string(), p)
    } else if let Some((h, p_str)) = authority.rsplit_once(':') {
        let p = p_str.parse::<u16>().unwrap_or(default_port);
        (h.to_string(), p)
    } else {
        (authority.to_string(), default_port)
    };

    if host.is_empty() {
        return None;
    }
    Some((secure, host, port, path.to_string()))
}

fn percent_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push('%');
            out.push_str(&format!("{b:02X}"));
        }
    }
    out
}

fn http_get_bytes(url: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let (secure, host, port, path) = parse_http_url(url)?;
    unsafe {
        let ua = to_wide("FloatDock/0.5");
        let mut session = OwnedHinternet(WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ));
        if session.0.is_null() {
            session = OwnedHinternet(WinHttpOpen(
                ua.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                null(),
                null(),
                0,
            ));
        }
        if session.0.is_null() {
            return None;
        }

        WinHttpSetTimeouts(session.0, 4000, 4000, 4000, 8000);

        let host_w = to_wide(&host);
        let conn = OwnedHinternet(WinHttpConnect(session.0, host_w.as_ptr(), port, 0));
        if conn.0.is_null() {
            return None;
        }

        let verb_w = to_wide("GET");
        let path_w = to_wide(&path);
        let flags = if secure { WINHTTP_FLAG_SECURE } else { 0 };
        let req = OwnedHinternet(WinHttpOpenRequest(
            conn.0,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            null(),
            null(),
            null(),
            flags,
        ));
        if req.0.is_null() {
            return None;
        }

        if WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0 {
            return None;
        }
        if WinHttpReceiveResponse(req.0, null_mut()) == 0 {
            return None;
        }

        let mut status_code: u32 = 0;
        let mut status_len = size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            &mut status_code as *mut u32 as *mut c_void,
            &mut status_len,
            null_mut(),
        ) != 0
            && !(200..300).contains(&status_code)
        {
            return None;
        }

        let mut body = Vec::with_capacity(4096);
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(req.0, &mut avail) == 0 || avail == 0 {
                break;
            }
            let remaining = max_bytes.saturating_sub(body.len());
            if remaining == 0 {
                break;
            }
            let chunk_len = (avail as usize).min(remaining).min(64 * 1024);
            let mut buf = vec![0u8; chunk_len];
            let mut read: u32 = 0;
            if WinHttpReadData(
                req.0,
                buf.as_mut_ptr() as *mut c_void,
                chunk_len as u32,
                &mut read,
            ) == 0
                || read == 0
            {
                break;
            }
            body.extend_from_slice(&buf[..read as usize]);
            if body.len() >= max_bytes {
                break;
            }
        }

        if body.is_empty() {
            None
        } else {
            Some(body)
        }
    }
}

fn http_post_form_bytes(url: &str, form_body: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let (secure, host, port, path) = parse_http_url(url)?;
    unsafe {
        let ua = to_wide("Mozilla/5.0 (Windows NT 10.0; Win64; x64) SpotiIsland/1.0");
        let mut session = OwnedHinternet(WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ));
        if session.0.is_null() {
            session = OwnedHinternet(WinHttpOpen(
                ua.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                null(),
                null(),
                0,
            ));
        }
        if session.0.is_null() {
            return None;
        }

        WinHttpSetTimeouts(session.0, 4000, 4000, 4000, 6000);

        let host_w = to_wide(&host);
        let conn = OwnedHinternet(WinHttpConnect(session.0, host_w.as_ptr(), port, 0));
        if conn.0.is_null() {
            return None;
        }

        let verb_w = to_wide("POST");
        let path_w = to_wide(&path);
        let flags = if secure { WINHTTP_FLAG_SECURE } else { 0 };
        let req = OwnedHinternet(WinHttpOpenRequest(
            conn.0,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            null(),
            null(),
            null(),
            flags,
        ));
        if req.0.is_null() {
            return None;
        }

        let headers = to_wide("Content-Type: application/x-www-form-urlencoded\r\n");
        let headers_len = headers.len().saturating_sub(1) as u32;
        let body_bytes = form_body.as_bytes();
        let body_len = body_bytes.len() as u32;

        if WinHttpSendRequest(
            req.0,
            headers.as_ptr(),
            headers_len,
            body_bytes.as_ptr() as *const c_void,
            body_len,
            body_len,
            0,
        ) == 0
        {
            return None;
        }
        if WinHttpReceiveResponse(req.0, null_mut()) == 0 {
            return None;
        }

        let mut status_code: u32 = 0;
        let mut status_len = size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            &mut status_code as *mut u32 as *mut c_void,
            &mut status_len,
            null_mut(),
        ) != 0
            && !(200..300).contains(&status_code)
        {
            return None;
        }

        let mut out = Vec::with_capacity(2048);
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(req.0, &mut avail) == 0 || avail == 0 {
                break;
            }
            let remaining = max_bytes.saturating_sub(out.len());
            if remaining == 0 {
                break;
            }
            let chunk_len = (avail as usize).min(remaining).min(64 * 1024);
            let mut buf = vec![0u8; chunk_len];
            let mut read: u32 = 0;
            if WinHttpReadData(
                req.0,
                buf.as_mut_ptr() as *mut c_void,
                chunk_len as u32,
                &mut read,
            ) == 0
                || read == 0
            {
                break;
            }
            out.extend_from_slice(&buf[..read as usize]);
            if out.len() >= max_bytes {
                break;
            }
        }

        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }
}

fn decode_image_bytes_to_96x96(bytes: &[u8]) -> Option<Arc<IconImage>> {
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let _gdip = GdiplusGuard::start()?;
    unsafe {
        let stream_raw = SHCreateMemStream(bytes.as_ptr(), bytes.len() as u32);
        let stream = ComPtr::from_raw(stream_raw)?;

        let mut src_raw: *mut GpBitmap = null_mut();
        if GdipCreateBitmapFromStream(stream.as_ptr(), &mut src_raw) != 0 || src_raw.is_null() {
            return None;
        }
        let src = OwnedGpBitmap(src_raw);

        let mut src_w: u32 = 0;
        let mut src_h: u32 = 0;
        GdipGetImageWidth(src.0 as *mut GpImage, &mut src_w);
        GdipGetImageHeight(src.0 as *mut GpImage, &mut src_h);
        if src_w == 0 || src_h == 0 || src_w > 4096 || src_h > 4096 {
            return None;
        }

        let target = ALBUM_ART_TARGET_PX;
        let mut dst_raw: *mut GpBitmap = null_mut();
        if GdipCreateBitmapFromScan0(
            target as i32,
            target as i32,
            0,
            PIXEL_FORMAT_32BPP_PARGB,
            null(),
            &mut dst_raw,
        ) != 0
            || dst_raw.is_null()
        {
            return None;
        }
        let dst = OwnedGpBitmap(dst_raw);

        let mut gfx_raw: *mut GpGraphics = null_mut();
        if GdipGetImageGraphicsContext(dst.0 as *mut GpImage, &mut gfx_raw) != 0 || gfx_raw.is_null()
        {
            return None;
        }
        {
            let gfx = OwnedGpGraphics(gfx_raw);
            let _ = GdipSetInterpolationMode(gfx.0, InterpolationModeHighQualityBicubic);

            // Aspect-fill (center crop) into 96x96 square so widescreen thumbnails look crisp
            let (dx, dy, dw, dh) = if src_w == src_h {
                (0i32, 0i32, target as i32, target as i32)
            } else if src_w > src_h {
                let scaled_w = ((src_w as f32 / src_h as f32) * target as f32).round() as i32;
                let ox = -((scaled_w - target as i32) / 2);
                (ox, 0, scaled_w, target as i32)
            } else {
                let scaled_h = ((src_h as f32 / src_w as f32) * target as f32).round() as i32;
                let oy = -((scaled_h - target as i32) / 2);
                (0, oy, target as i32, scaled_h)
            };

            let _ = GdipDrawImageRectI(gfx.0, src.0 as *mut GpImage, dx, dy, dw, dh);
        }

        let rect = Rect {
            X: 0,
            Y: 0,
            Width: target as i32,
            Height: target as i32,
        };
        let mut data: BitmapData = zeroed();
        if GdipBitmapLockBits(
            dst.0,
            &rect,
            ImageLockModeRead as u32,
            PIXEL_FORMAT_32BPP_PARGB,
            &mut data,
        ) != 0
            || data.Scan0.is_null()
        {
            return None;
        }

        let mut pixels = vec![0u32; (target * target) as usize];
        for y in 0..target {
            let row_ptr = (data.Scan0 as *const u8)
                .offset((y as isize) * (data.Stride as isize)) as *const u32;
            copy_nonoverlapping(
                row_ptr,
                pixels.as_mut_ptr().add((y * target) as usize),
                target as usize,
            );
        }
        GdipBitmapUnlockBits(dst.0, &mut data);

        Some(Arc::new(IconImage {
            width: target,
            height: target,
            bgra_premul: pixels,
        }))
    }
}

fn fetch_lrclib_lyrics(
    track_key: &str,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
) -> LyricsState {
    if title.trim().is_empty() {
        return LyricsState::default();
    }

    // Primary: https://lrclib.net/api/get
    let mut url = format!(
        "https://lrclib.net/api/get?track_name={}&artist_name={}",
        percent_encode_query(title.trim()),
        percent_encode_query(artist.trim())
    );
    if !album.trim().is_empty() {
        url.push_str("&album_name=");
        url.push_str(&percent_encode_query(album.trim()));
    }
    if duration_ms > 0 {
        let secs = ((duration_ms as f64) / 1000.0).round() as u64;
        if secs > 0 {
            url.push_str(&format!("&duration={secs}"));
        }
    }

    if let Some(bytes) = http_get_bytes(&url, MAX_LRCLIB_BYTES) {
        if let Ok(text) = std::str::from_utf8(&bytes) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(text) {
                if let Some(synced) = val.get("syncedLyrics").and_then(|v| v.as_str()) {
                    if !synced.trim().is_empty() {
                        let parsed = LyricsState::parse_lrc(
                            synced,
                            track_key.to_string(),
                            "LRCLIB".to_string(),
                        );
                        if !parsed.is_empty() {
                            return parsed;
                        }
                    }
                }
            }
        }
    }

    // Fallback: https://lrclib.net/api/search (pick closest duration synced match)
    let search_url = format!(
        "https://lrclib.net/api/search?track_name={}&artist_name={}",
        percent_encode_query(title.trim()),
        percent_encode_query(artist.trim())
    );
    if let Some(bytes) = http_get_bytes(&search_url, MAX_LRCLIB_BYTES) {
        if let Ok(text) = std::str::from_utf8(&bytes) {
            if let Ok(serde_json::Value::Array(items)) =
                serde_json::from_str::<serde_json::Value>(text)
            {
                let target_secs = duration_ms as f64 / 1000.0;
                let mut best: Option<(f64, &str)> = None;
                for item in &items {
                    let Some(synced) = item.get("syncedLyrics").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    if synced.trim().is_empty() {
                        continue;
                    }
                    let diff = if target_secs > 1.0 {
                        let item_dur = item
                            .get("duration")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(target_secs);
                        (item_dur - target_secs).abs()
                    } else {
                        0.0
                    };
                    if target_secs > 1.0 && diff > 20.0 {
                        continue;
                    }
                    if best.map(|(d, _)| diff < d).unwrap_or(true) {
                        best = Some((diff, synced));
                    }
                }
                if let Some((_, synced)) = best {
                    let parsed = LyricsState::parse_lrc(
                        synced,
                        track_key.to_string(),
                        "LRCLIB".to_string(),
                    );
                    if !parsed.is_empty() {
                        return parsed;
                    }
                }
            }
        }
    }

    LyricsState::default()
}

struct LruMap<K, V> {
    cap: usize,
    map: HashMap<K, V>,
    order: VecDeque<K>,
}

impl<K: Eq + std::hash::Hash + Clone, V: Clone> LruMap<K, V> {
    fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            map: HashMap::with_capacity(cap),
            order: VecDeque::with_capacity(cap),
        }
    }

    fn get(&mut self, key: &K) -> Option<V> {
        let val = self.map.get(key).cloned()?;
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
            self.order.push_back(key.clone());
        }
        Some(val)
    }

    fn insert(&mut self, key: K, val: V) {
        if self.map.contains_key(&key) {
            self.map.insert(key.clone(), val);
            if let Some(pos) = self.order.iter().position(|k| k == &key) {
                self.order.remove(pos);
            }
            self.order.push_back(key);
            return;
        }
        while self.map.len() >= self.cap {
            if let Some(oldest) = self.order.pop_front() {
                self.map.remove(&oldest);
            } else {
                break;
            }
        }
        self.order.push_back(key.clone());
        self.map.insert(key, val);
    }
}

struct PendingLyricsJob {
    deadline: Instant,
    track_key: String,
    title: String,
    artist: String,
    album: String,
    duration_ms: u64,
}

fn media_fetch_worker_thread(ctx: Arc<WatcherContext>, rx: mpsc::Receiver<FetchJob>) {
    let mut art_cache: LruMap<String, (Arc<IconImage>, (u8, u8, u8))> = LruMap::new(ART_CACHE_CAP);
    let mut lyrics_cache: LruMap<String, LyricsState> = LruMap::new(LYRICS_CACHE_CAP);
    let mut translate_cache: HashMap<String, Option<String>> = HashMap::new();
    let mut pending_lyrics: Option<PendingLyricsJob> = None;

    while !ctx.is_shutdown() {
        let recv_result = if let Some(ref pend) = pending_lyrics {
            let now = Instant::now();
            if now >= pend.deadline {
                Err(mpsc::RecvTimeoutError::Timeout)
            } else {
                rx.recv_timeout(pend.deadline.saturating_duration_since(now))
            }
        } else {
            rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
        };

        match recv_result {
            Ok(FetchJob::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(FetchJob::Art { track_key, art_url }) => {
                if art_url.is_empty() {
                    continue;
                }
                let decoded = if let Some(cached) = art_cache.get(&art_url) {
                    Some(cached)
                } else if let Some(bytes) = http_get_bytes(&art_url, MAX_IMAGE_BYTES) {
                    if let Some(img) = decode_image_bytes_to_96x96(&bytes) {
                        let rgb = extract_accent_rgb(&img);
                        art_cache.insert(art_url.clone(), (img.clone(), rgb));
                        Some((img, rgb))
                    } else {
                        None
                    }
                } else {
                    None
                };

                if let Some((img, rgb)) = decoded {
                    let mut updated = false;
                    if let Ok(mut guard) = ctx.shared_snapshot.lock() {
                        if guard.art_url == art_url
                            || (!track_key.is_empty() && guard.track_cache_key() == track_key)
                        {
                            guard.album_art = Some(img);
                            if !ctx.spicetify_has_accent_hex.load(Ordering::Acquire) {
                                guard.accent_rgb = rgb;
                            }
                            updated = true;
                        }
                    }
                    if updated {
                        ctx.post_media_updated();
                    }
                }
            }
            Ok(FetchJob::Lyrics {
                track_key,
                title,
                artist,
                album,
                duration_ms,
                delay_ms,
            }) => {
                if track_key.is_empty() || title.trim().is_empty() {
                    continue;
                }
                if delay_ms == 0 {
                    run_lrclib_job(
                        &ctx,
                        &mut lyrics_cache,
                        &track_key,
                        &title,
                        &artist,
                        &album,
                        duration_ms,
                    );
                } else {
                    pending_lyrics = Some(PendingLyricsJob {
                        deadline: Instant::now() + Duration::from_millis(delay_ms),
                        track_key,
                        title,
                        artist,
                        album,
                        duration_ms,
                    });
                }
            }
            Ok(FetchJob::Translate {
                track_key,
                target_lang,
                lines,
                active_hint,
                generation,
            }) => {
                run_translate_job(
                    &ctx,
                    &mut translate_cache,
                    &track_key,
                    &target_lang,
                    &lines,
                    active_hint,
                    generation,
                );
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Some(pend) = pending_lyrics.take() {
                    run_lrclib_job(
                        &ctx,
                        &mut lyrics_cache,
                        &pend.track_key,
                        &pend.title,
                        &pend.artist,
                        &pend.album,
                        pend.duration_ms,
                    );
                }
            }
        }
    }
}

fn translate_single_gtx(text: &str, target_lang: &str) -> Option<String> {
    if text.trim().is_empty() {
        return None;
    }
    let url = format!(
        "https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl={}&dt=t&dj=1",
        percent_encode_query(target_lang)
    );
    let body = format!("q={}", percent_encode_query(text));
    let bytes = http_post_form_bytes(&url, &body, MAX_TRANSLATE_BYTES)?;
    let json = String::from_utf8(bytes).ok()?;
    parse_google_translate_text(&json)
}

fn translate_chunk_or_fallback(
    batch_texts: &[String],
    target_lang: &str,
) -> Vec<Option<String>> {
    if batch_texts.len() == 1 {
        return vec![translate_single_gtx(&batch_texts[0], target_lang)];
    }
    let joined = batch_texts
        .iter()
        .map(|t| t.replace(['\n', '\r'], " "))
        .collect::<Vec<_>>()
        .join("\n");
    if let Some(raw) = translate_single_gtx(&joined, target_lang) {
        if !raw.trim().is_empty() {
            let normalized = raw.replace("\r\n", "\n");
            let split: Vec<Option<String>> =
                normalized.split('\n').map(|s| Some(s.to_string())).collect();
            if split.len() == batch_texts.len() {
                return split;
            }
        }
    }
    let mut per_line = Vec::with_capacity(batch_texts.len());
    for t in batch_texts {
        per_line.push(translate_single_gtx(t, target_lang));
    }
    per_line
}

fn apply_translated_chunk(
    ctx: &WatcherContext,
    track_key: &str,
    generation: u64,
    lines: &[String],
    indices: &[usize],
    results: &[Option<String>],
) {
    if ctx.is_shutdown() || ctx.translate_gen.load(Ordering::Acquire) != generation {
        return;
    }
    let mut changed = false;
    if let Ok(mut guard) = ctx.shared_snapshot.lock() {
        if guard.track_cache_key() != track_key {
            return;
        }
        for (k, &idx) in indices.iter().enumerate() {
            if let Some(Some(ref tr)) = results.get(k) {
                if let Some(line) = guard.lyrics.lines.get_mut(idx) {
                    if line.text == lines[idx] && line.translated_text.as_deref() != Some(tr.as_str())
                    {
                        line.translated_text = Some(tr.clone());
                        changed = true;
                    }
                }
            }
        }
    }
    if changed {
        ctx.post_media_updated();
    }
}

fn run_translate_job(
    ctx: &WatcherContext,
    cache: &mut HashMap<String, Option<String>>,
    track_key: &str,
    target_lang: &str,
    lines: &[String],
    active_hint: usize,
    generation: u64,
) {
    if lines.is_empty() || !ctx.translate_enabled.load(Ordering::Acquire) {
        return;
    }

    let mut uncached_all: Vec<usize> = Vec::new();
    let mut cached_hits: Vec<(usize, Option<String>)> = Vec::new();

    for (i, line) in lines.iter().enumerate() {
        let src = line.trim();
        if src.is_empty() {
            continue;
        }
        let key = format!("{target_lang}:{src}");
        if let Some(hit) = cache.get(&key) {
            cached_hits.push((i, hit.clone()));
        } else {
            uncached_all.push(i);
        }
    }

    if !cached_hits.is_empty() {
        let idxs: Vec<usize> = cached_hits.iter().map(|(i, _)| *i).collect();
        let vals: Vec<Option<String>> = cached_hits.into_iter().map(|(_, v)| v).collect();
        apply_translated_chunk(ctx, track_key, generation, lines, &idxs, &vals);
    }

    if uncached_all.is_empty() {
        return;
    }

    // Two-phase dispatch: priority window [pivot..pivot+7] first so visible lines translate immediately.
    let pivot = active_hint.saturating_sub(1);
    let prio_end = pivot.saturating_add(7);
    let mut priority: Vec<usize> = Vec::new();
    let mut remainder: Vec<usize> = Vec::new();
    for idx in uncached_all {
        if idx >= pivot && idx < prio_end {
            priority.push(idx);
        } else {
            remainder.push(idx);
        }
    }

    for group in [priority, remainder] {
        for chunk in group.chunks(TRANSLATE_BATCH_SIZE) {
            if ctx.is_shutdown()
                || !ctx.translate_enabled.load(Ordering::Acquire)
                || ctx.translate_gen.load(Ordering::Acquire) != generation
            {
                return;
            }
            let still_same_track = ctx
                .shared_snapshot
                .lock()
                .map(|g| g.track_cache_key() == track_key)
                .unwrap_or(false);
            if !still_same_track {
                return;
            }

            let batch_texts: Vec<String> = chunk
                .iter()
                .map(|&idx| lines[idx].trim().to_string())
                .collect();
            let raw_results = translate_chunk_or_fallback(&batch_texts, target_lang);
            let mut normalized_results: Vec<Option<String>> = Vec::with_capacity(chunk.len());

            for (k, &orig_idx) in chunk.iter().enumerate() {
                let orig = lines[orig_idx].trim();
                let raw_trans = raw_results.get(k).and_then(|s| s.as_deref());
                let norm = normalize_translation(orig, raw_trans);
                if raw_trans.is_some() {
                    if cache.len() >= TRANSLATE_CACHE_CAP {
                        cache.clear();
                    }
                    cache.insert(format!("{target_lang}:{orig}"), norm.clone());
                }
                normalized_results.push(norm);
            }

            apply_translated_chunk(ctx, track_key, generation, lines, chunk, &normalized_results);
        }
    }
}

fn run_lrclib_job(
    ctx: &WatcherContext,
    cache: &mut LruMap<String, LyricsState>,
    track_key: &str,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
) {
    // Skip if track already changed or Spicetify already delivered lyrics
    let still_needed = ctx
        .shared_snapshot
        .lock()
        .map(|g| g.track_cache_key() == track_key && g.lyrics.is_empty())
        .unwrap_or(false);
    if !still_needed {
        return;
    }

    let lyrics = if let Some(cached) = cache.get(&track_key.to_string()) {
        cached
    } else {
        let fetched = fetch_lrclib_lyrics(track_key, title, artist, album, duration_ms);
        cache.insert(track_key.to_string(), fetched.clone());
        fetched
    };

    if lyrics.is_empty() {
        return;
    }

    let mut updated = false;
    if let Ok(mut guard) = ctx.shared_snapshot.lock() {
        if guard.track_cache_key() == track_key && guard.lyrics.is_empty() {
            guard.lyrics = lyrics;
            updated = true;
        }
    }
    if updated {
        ctx.post_media_updated();
        ctx.maybe_enqueue_translate_current(0);
    }
}

// =========================================================================================
// 4. Live 16-Band WASAPI Loopback Spectrum Feeder (0.00% Idle CPU)
// =========================================================================================

const CLSID_MM_DEVICE_ENUMERATOR: GUID =
    GUID::from_u128(0xbcde0395_e52f_467c_8e3d_c4579291692e);
const IID_IMM_DEVICE_ENUMERATOR: GUID =
    GUID::from_u128(0xa95664d2_9614_4f35_a746_de8db63617e6);
const IID_IAUDIO_CLIENT: GUID = GUID::from_u128(0x1cb9ad4c_dbfa_4c32_b178_c2f568a703b2);
const IID_IAUDIO_CAPTURE_CLIENT: GUID =
    GUID::from_u128(0xc8adbd64_e71e_48a0_a4de_185c395cd317);

const KSDATAFORMAT_SUBTYPE_PCM: GUID =
    GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID =
    GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

const E_RENDER: u32 = 0;
const E_CONSOLE: u32 = 0;
const E_MULTIMEDIA: u32 = 1;
const AUDCLNT_SHAREMODE_SHARED: u32 = 0;
const AUDCLNT_STREAMFLAGS_LOOPBACK: u32 = 0x0002_0000;
const AUDCLNT_BUFFERFLAGS_SILENT: u32 = 0x0000_0002;
const WAVE_FORMAT_PCM: u16 = 0x0001;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 0x0003;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

// Verified byte-exact packing against MinGW mmreg.h (sizeof == 18)
#[repr(C, packed(1))]
#[derive(Clone, Copy)]
struct WaveFormatEx {
    w_format_tag: u16,
    n_channels: u16,
    n_samples_per_sec: u32,
    n_avg_bytes_per_sec: u32,
    n_block_align: u16,
    w_bits_per_sample: u16,
    cb_size: u16,
}

// Verified byte-exact packing against MinGW mmreg.h (sizeof == 40, SubFormat at offset 24)
#[repr(C, packed(1))]
#[derive(Clone, Copy)]
struct WaveFormatExtensible {
    format: WaveFormatEx,
    w_valid_bits_per_sample: u16,
    dw_channel_mask: u32,
    sub_format: GUID,
}

#[repr(C)]
struct IMMDeviceEnumeratorVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    enum_audio_endpoints: usize,
    get_default_audio_endpoint:
        unsafe extern "system" fn(*mut c_void, u32, u32, *mut *mut c_void) -> HRESULT,
    get_device: usize,
    register_endpoint_notification_callback: usize,
    unregister_endpoint_notification_callback: usize,
}

#[repr(C)]
struct IMMDeviceVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    activate: unsafe extern "system" fn(
        *mut c_void,
        *const GUID,
        u32,
        *mut c_void,
        *mut *mut c_void,
    ) -> HRESULT,
    open_property_store: usize,
    get_id: usize,
    get_state: usize,
}

// Verified against MinGW audioclient.h slots [0..14]
#[repr(C)]
struct IAudioClientVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    initialize: unsafe extern "system" fn(
        *mut c_void,
        u32,
        u32,
        i64,
        i64,
        *const WaveFormatEx,
        *const GUID,
    ) -> HRESULT,
    get_buffer_size: usize,
    get_stream_latency: usize,
    get_current_padding: usize,
    is_format_supported: usize,
    get_mix_format: unsafe extern "system" fn(*mut c_void, *mut *mut WaveFormatEx) -> HRESULT,
    get_device_period: usize,
    start: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    stop: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    reset: usize,
    set_event_handle: usize,
    get_service:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
}

// Verified against MinGW audioclient.h slots [0..5]
#[repr(C)]
struct IAudioCaptureClientVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_buffer: unsafe extern "system" fn(
        *mut c_void,
        *mut *const u8,
        *mut u32,
        *mut u32,
        *mut u64,
        *mut u64,
    ) -> HRESULT,
    release_buffer: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    get_next_packet_size: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
}

#[derive(Clone, Copy)]
enum LoopbackSampleKind {
    Float32,
    Pcm16,
}

struct WasapiLoopbackCapture {
    audio_client: ComPtr,
    capture_client: ComPtr,
    sample_rate: u32,
    channels: usize,
    kind: LoopbackSampleKind,
}

impl WasapiLoopbackCapture {
    unsafe fn open_default() -> Option<Self> {
        let mut enum_raw: *mut c_void = null_mut();
        if CoCreateInstance(
            &CLSID_MM_DEVICE_ENUMERATOR,
            null_mut(),
            CLSCTX_ALL,
            &IID_IMM_DEVICE_ENUMERATOR,
            &mut enum_raw,
        ) < 0
        {
            return None;
        }
        let enumerator = ComPtr::from_raw(enum_raw)?;
        let e_vtbl = *(enumerator.as_ptr() as *mut *const IMMDeviceEnumeratorVtbl);

        let mut dev_raw: *mut c_void = null_mut();
        let mut hr = ((*e_vtbl).get_default_audio_endpoint)(
            enumerator.as_ptr(),
            E_RENDER,
            E_MULTIMEDIA,
            &mut dev_raw,
        );
        if hr < 0 || dev_raw.is_null() {
            hr = ((*e_vtbl).get_default_audio_endpoint)(
                enumerator.as_ptr(),
                E_RENDER,
                E_CONSOLE,
                &mut dev_raw,
            );
        }
        if hr < 0 {
            return None;
        }
        let device = ComPtr::from_raw(dev_raw)?;
        let d_vtbl = *(device.as_ptr() as *mut *const IMMDeviceVtbl);

        let mut client_raw: *mut c_void = null_mut();
        if ((*d_vtbl).activate)(
            device.as_ptr(),
            &IID_IAUDIO_CLIENT,
            CLSCTX_ALL,
            null_mut(),
            &mut client_raw,
        ) < 0
        {
            return None;
        }
        let audio_client = ComPtr::from_raw(client_raw)?;
        let ac_vtbl = *(audio_client.as_ptr() as *mut *const IAudioClientVtbl);

        let mut fmt_ptr: *mut WaveFormatEx = null_mut();
        if ((*ac_vtbl).get_mix_format)(audio_client.as_ptr(), &mut fmt_ptr) < 0
            || fmt_ptr.is_null()
        {
            return None;
        }

        struct CoTaskGuard(*mut c_void);
        impl Drop for CoTaskGuard {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    unsafe {
                        CoTaskMemFree(self.0);
                    }
                }
            }
        }
        let _fmt_guard = CoTaskGuard(fmt_ptr as *mut c_void);

        let wfx = std::ptr::read_unaligned(fmt_ptr);
        let tag = wfx.w_format_tag;
        let channels = (wfx.n_channels as usize).max(1);
        let sample_rate = wfx.n_samples_per_sec.max(8000);
        let bits = wfx.w_bits_per_sample;
        let cb_size = wfx.cb_size;

        let kind = if tag == WAVE_FORMAT_IEEE_FLOAT && bits == 32 {
            LoopbackSampleKind::Float32
        } else if tag == WAVE_FORMAT_PCM && bits == 16 {
            LoopbackSampleKind::Pcm16
        } else if tag == WAVE_FORMAT_EXTENSIBLE && cb_size >= 22 {
            let wfxe = std::ptr::read_unaligned(fmt_ptr as *const WaveFormatExtensible);
            let sub = wfxe.sub_format;
            if guid_eq(&sub, &KSDATAFORMAT_SUBTYPE_IEEE_FLOAT) && bits == 32 {
                LoopbackSampleKind::Float32
            } else if guid_eq(&sub, &KSDATAFORMAT_SUBTYPE_PCM) && bits == 16 {
                LoopbackSampleKind::Pcm16
            } else {
                return None;
            }
        } else {
            return None;
        };

        // 50ms shared-mode loopback buffer (500_000 * 100ns) matching SPOTIISLAND v2.0.0
        if ((*ac_vtbl).initialize)(
            audio_client.as_ptr(),
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            500_000,
            0,
            fmt_ptr,
            null(),
        ) < 0
        {
            return None;
        }

        let mut cap_raw: *mut c_void = null_mut();
        if ((*ac_vtbl).get_service)(
            audio_client.as_ptr(),
            &IID_IAUDIO_CAPTURE_CLIENT,
            &mut cap_raw,
        ) < 0
        {
            return None;
        }
        let capture_client = ComPtr::from_raw(cap_raw)?;

        if ((*ac_vtbl).start)(audio_client.as_ptr()) < 0 {
            return None;
        }

        Some(Self {
            audio_client,
            capture_client,
            sample_rate,
            channels,
            kind,
        })
    }

    unsafe fn drain_mid_side_into(
        &self,
        out_mid: &mut Vec<f32>,
        out_side: &mut Vec<f32>,
    ) -> Result<usize, HRESULT> {
        let cc_vtbl = *(self.capture_client.as_ptr() as *mut *const IAudioCaptureClientVtbl);
        let mut total_frames = 0usize;

        loop {
            let mut packet_frames: u32 = 0;
            let hr_next =
                ((*cc_vtbl).get_next_packet_size)(self.capture_client.as_ptr(), &mut packet_frames);
            if hr_next < 0 {
                return Err(hr_next);
            }
            if packet_frames == 0 {
                break;
            }

            let mut data_ptr: *const u8 = null();
            let mut num_frames: u32 = 0;
            let mut flags: u32 = 0;
            let hr_get = ((*cc_vtbl).get_buffer)(
                self.capture_client.as_ptr(),
                &mut data_ptr,
                &mut num_frames,
                &mut flags,
                null_mut(),
                null_mut(),
            );
            if hr_get < 0 {
                return Err(hr_get);
            }

            let n = num_frames as usize;
            if n > 0 {
                if (flags & AUDCLNT_BUFFERFLAGS_SILENT) != 0 || data_ptr.is_null() {
                    out_mid.resize(out_mid.len() + n, 0.0);
                    out_side.resize(out_side.len() + n, 0.0);
                } else {
                    let ch = self.channels;
                    let inv_ch = 1.0 / (ch as f32);
                    match self.kind {
                        LoopbackSampleKind::Float32 => {
                            let bytes = std::slice::from_raw_parts(data_ptr, n * ch * 4);
                            for frame in bytes.chunks_exact(ch * 4) {
                                let mut sum = 0.0f32;
                                let mut l = 0.0f32;
                                let mut r = 0.0f32;
                                for (ci, s) in frame.chunks_exact(4).enumerate() {
                                    let val = f32::from_le_bytes([s[0], s[1], s[2], s[3]]);
                                    if ci == 0 {
                                        l = val;
                                    } else if ci == 1 {
                                        r = val;
                                    }
                                    sum += val;
                                }
                                out_mid.push(sum * inv_ch);
                                out_side.push(if ch >= 2 { (l - r) * 0.5 } else { 0.0 });
                            }
                        }
                        LoopbackSampleKind::Pcm16 => {
                            let bytes = std::slice::from_raw_parts(data_ptr, n * ch * 2);
                            for frame in bytes.chunks_exact(ch * 2) {
                                let mut sum = 0.0f32;
                                let mut l = 0.0f32;
                                let mut r = 0.0f32;
                                for (ci, s) in frame.chunks_exact(2).enumerate() {
                                    let val = i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0;
                                    if ci == 0 {
                                        l = val;
                                    } else if ci == 1 {
                                        r = val;
                                    }
                                    sum += val;
                                }
                                out_mid.push(sum * inv_ch);
                                out_side.push(if ch >= 2 { (l - r) * 0.5 } else { 0.0 });
                            }
                        }
                    }
                }
                total_frames += n;
            }

            let _ = ((*cc_vtbl).release_buffer)(self.capture_client.as_ptr(), num_frames);
            if total_frames >= 8192 {
                break;
            }
        }

        Ok(total_frames)
    }
}

impl Drop for WasapiLoopbackCapture {
    fn drop(&mut self) {
        unsafe {
            let ac_vtbl = *(self.audio_client.as_ptr() as *mut *const IAudioClientVtbl);
            let _ = ((*ac_vtbl).stop)(self.audio_client.as_ptr());
        }
    }
}

fn wasapi_loopback_thread(ctx: Arc<WatcherContext>) {
    unsafe {
        let com_ok = CoInitializeEx(null(), COINIT_MULTITHREADED as u32) >= 0;
        let mut mid_buf: Vec<f32> = Vec::with_capacity(4096);
        let mut side_buf: Vec<f32> = Vec::with_capacity(4096);

        while !ctx.is_shutdown() {
            // 0.00% idle CPU: sleep completely until playback is Playing && !muted
            if !ctx.is_playing_audible.load(Ordering::Acquire) {
                ctx.wasapi_wake.wait(INFINITE);
                continue;
            }

            let Some(capture) = WasapiLoopbackCapture::open_default() else {
                // Leave spectrum as zeros so renderer smoothly falls back to procedural_bands
                if let Ok(mut guard) = ctx.shared_snapshot.lock() {
                    guard.spectrum = [0.0; 16];
                    guard.vocal_activity = 0.0;
                    guard.vocal_onset = 0.0;
                    guard.vocal_ratio = 0.0;
                    guard.has_recent_audio = false;
                }
                // Wait for next playback state change (or retry after 2s if still playing)
                ctx.wasapi_wake.wait(2000);
                continue;
            };

            let mut analyzer = SpectrumAnalyzer::new(capture.sample_rate);
            let mut vocal = VocalActivityDetector::new(capture.sample_rate);
            let mut last_post = Instant::now();
            let mut last_audio_at = Instant::now();

            while !ctx.is_shutdown() && ctx.is_playing_audible.load(Ordering::Acquire) {
                mid_buf.clear();
                side_buf.clear();
                match capture.drain_mid_side_into(&mut mid_buf, &mut side_buf) {
                    Ok(frames) => {
                        let bands = if frames > 0 && !mid_buf.is_empty() {
                            last_audio_at = Instant::now();
                            vocal.feed_stereo_samples(&mid_buf, &side_buf, capture.sample_rate);
                            analyzer
                                .push_mono_samples(&mid_buf)
                                .unwrap_or_else(|| analyzer.bands())
                        } else if last_audio_at.elapsed() > Duration::from_millis(120) {
                            vocal.decay_toward_silence(0.70);
                            analyzer.decay_idle()
                        } else {
                            analyzer.bands()
                        };

                        let has_recent = last_audio_at.elapsed() <= Duration::from_millis(180);
                        let vm = vocal.metrics(has_recent);

                        if last_post.elapsed() >= Duration::from_millis(36) {
                            last_post = Instant::now();
                            if let Ok(mut guard) = ctx.shared_snapshot.lock() {
                                guard.spectrum = bands;
                                guard.vocal_activity = vm.vocal_activity as f32;
                                guard.vocal_onset = vm.syllable_onset as f32;
                                guard.vocal_ratio = vm.vocal_ratio as f32;
                                guard.has_recent_audio = vm.has_recent_audio;
                            }
                            ctx.post_media_updated();
                        }
                    }
                    Err(_) => {
                        // Audio endpoint invalidated/switched: release and reopen on next iteration
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(12));
            }

            // Immediately release WASAPI loopback capture when paused/stopped
            drop(capture);

            if !ctx.is_playing_audible.load(Ordering::Acquire) && !ctx.is_shutdown() {
                if let Ok(mut guard) = ctx.shared_snapshot.lock() {
                    guard.spectrum = [0.0; 16];
                    guard.vocal_activity = 0.0;
                    guard.vocal_onset = 0.0;
                    guard.vocal_ratio = 0.0;
                    guard.has_recent_audio = false;
                }
                ctx.post_media_updated();
            }
        }

        if com_ok {
            CoUninitialize();
        }
    }
}

// =========================================================================================
// 5. Spotify Process Detection & Embedded Spicetify Bridge v1.1.0 Auto-Install / Repair
// =========================================================================================

use crate::win32::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, ProcessEntry32W, TH32CS_SNAPPROCESS,
};

/// Returns `true` if `Spotify.exe` is currently running (cached for 600ms to keep idle CPU ~0%).
pub fn is_spotify_process_running() -> bool {
    static CACHE: std::sync::OnceLock<Mutex<(u64, bool)>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new((0, false)));
    let now = now_monotonic_ms();
    if let Ok(g) = cache.lock() {
        if g.0 > 0 && now.saturating_sub(g.0) < 600 {
            return g.1;
        }
    }

    let running = unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == INVALID_HANDLE_VALUE {
            false
        } else {
            let _guard = OwnedHandle(snap);
            let mut entry: ProcessEntry32W = zeroed();
            entry.dw_size = size_of::<ProcessEntry32W>() as u32;
            let mut found = false;
            if Process32FirstW(snap, &mut entry) != 0 {
                loop {
                    let end = entry
                        .sz_exe_file
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.sz_exe_file.len());
                    let name = from_wide_slice(&entry.sz_exe_file[..end]);
                    if name.eq_ignore_ascii_case("spotify.exe") {
                        found = true;
                        break;
                    }
                    if Process32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            found
        }
    };

    if let Ok(mut g) = cache.lock() {
        *g = (now, running);
    }
    running
}

static REPAIR_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

struct RepairGuard;

impl RepairGuard {
    fn try_acquire() -> Option<Self> {
        REPAIR_IN_PROGRESS
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self)
    }
}

impl Drop for RepairGuard {
    fn drop(&mut self) {
        REPAIR_IN_PROGRESS.store(false, Ordering::Release);
    }
}

pub fn is_spicetify_installed() -> bool {
    resolve_spicetify_executable().is_some()
}

fn resolve_spicetify_executable() -> Option<PathBuf> {
    const EXE_NAME: &str = "spicetify.exe";
    let mut candidates = Vec::new();
    if let Ok(local_appdata) = std::env::var("LOCALAPPDATA") {
        if !local_appdata.trim().is_empty() {
            candidates.push(PathBuf::from(&local_appdata).join("spicetify").join(EXE_NAME));
        }
    }
    if let Ok(user_profile) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        if !user_profile.trim().is_empty() {
            let base = PathBuf::from(&user_profile);
            candidates.push(base.join("spicetify-cli").join(EXE_NAME));
            candidates.push(base.join(".spicetify").join(EXE_NAME));
        }
    }
    for path in candidates {
        if path.is_file() {
            return Some(path);
        }
    }
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let candidate = dir.join(EXE_NAME);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn launch_spicetify_installer_terminal() -> bool {
    const SCRIPT: &str = concat!(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; ",
        "Write-Host '=== Cài đặt Spicetify CLI cho FloatDock Media Island ===' -ForegroundColor Cyan; ",
        "iwr -useb https://raw.githubusercontent.com/spicetify/cli/main/install.ps1 | iex; ",
        "Write-Host ''; ",
        "Write-Host 'Sau khi cài xong, hãy quay lại FloatDock -> Chuột phải Media Island -> Cài / Sửa kết nối Spicetify.' -ForegroundColor Green"
    );
    let args = format!("-NoExit -ExecutionPolicy Bypass -Command \"{SCRIPT}\"");
    let verb = to_wide("open");
    let file = to_wide("powershell.exe");
    let params = to_wide(&args);
    unsafe {
        let res = ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            null(),
            SW_SHOWNORMAL,
        );
        (res as isize) > 32
    }
}

fn run_hidden_command_timeout(
    exe: &Path,
    args: &[&str],
    timeout: Duration,
    capture_stdout: bool,
) -> Result<(i32, String), String> {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    if capture_stdout {
        cmd.stdout(std::process::Stdio::piped());
    } else {
        cmd.stdout(std::process::Stdio::null());
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Không thể chạy spicetify ({e})."))?;

    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let code = status.code().unwrap_or(-1);
                let mut stdout_text = String::new();
                if capture_stdout {
                    if let Some(mut out) = child.stdout.take() {
                        let _ = out.read_to_string(&mut stdout_text);
                    }
                }
                return Ok((code, stdout_text));
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("Quá thời gian chờ lệnh spicetify.".to_string());
                }
                std::thread::sleep(Duration::from_millis(60));
            }
            Err(e) => return Err(format!("Lỗi chờ tiến trình spicetify ({e}).")),
        }
    }
}

fn resolve_spicetify_config_dir(spicetify_exe: &Path) -> PathBuf {
    if let Ok((0, stdout)) =
        run_hidden_command_timeout(spicetify_exe, &["config-dir"], Duration::from_secs(5), true)
    {
        let trimmed = stdout.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.trim().is_empty() {
            return PathBuf::from(appdata).join("spicetify");
        }
    }
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        if !home.trim().is_empty() {
            return PathBuf::from(home).join(".config").join("spicetify");
        }
    }
    PathBuf::from(".").join("spicetify")
}

fn is_extension_listed_in_ini(config_ini_path: &Path, extension_name: &str) -> bool {
    let Ok(contents) = std::fs::read_to_string(config_ini_path) else {
        return false;
    };
    for raw_line in contents.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            if key.trim().eq_ignore_ascii_case("extensions") {
                for token in value.split('|') {
                    if token.trim().eq_ignore_ascii_case(extension_name) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Deploys the embedded `spoti-island-bridge.js` (`v1.1.0`, BOM-stripped) into Spicetify,
/// ensures it is listed in `config-xpui.ini`, and runs hidden `spicetify apply` (fallback `backup apply`).
pub fn install_or_repair_spicetify_bridge() -> Result<String, String> {
    let Some(_guard) = RepairGuard::try_acquire() else {
        return Err("Đang tiến hành sửa kết nối Spicetify...".to_string());
    };

    let Some(spicetify_exe) = resolve_spicetify_executable() else {
        return Err(
            "Chưa tìm thấy Spicetify CLI trên máy. Đang dùng chế độ đồng bộ SMTC tự động."
                .to_string(),
        );
    };

    let config_dir = resolve_spicetify_config_dir(&spicetify_exe);
    let ext_dir = config_dir.join("Extensions");
    let dest_path = ext_dir.join(BRIDGE_FILENAME);

    let embedded_bytes = EMBEDDED_BRIDGE_JS
        .strip_prefix('\u{feff}')
        .unwrap_or(EMBEDDED_BRIDGE_JS)
        .as_bytes();

    let needs_write = std::fs::read(&dest_path)
        .map(|existing| existing.as_slice() != embedded_bytes)
        .unwrap_or(true);
    if needs_write {
        std::fs::create_dir_all(&ext_dir)
            .map_err(|e| format!("Không thể tạo thư mục Extensions ({e})."))?;
        std::fs::write(&dest_path, embedded_bytes)
            .map_err(|e| format!("Không thể ghi {BRIDGE_FILENAME} ({e})."))?;
    }

    let ini_path = config_dir.join("config-xpui.ini");
    let already_listed = is_extension_listed_in_ini(&ini_path, BRIDGE_FILENAME);
    if !already_listed {
        match run_hidden_command_timeout(
            &spicetify_exe,
            &["config", "extensions", BRIDGE_FILENAME],
            Duration::from_secs(15),
            false,
        ) {
            Ok((0, _)) => {}
            Ok((code, _)) => {
                return Err(format!("Lỗi 'spicetify config' (mã {code})."));
            }
            Err(msg) => return Err(msg),
        }
    }

    if let Ok((0, _)) =
        run_hidden_command_timeout(&spicetify_exe, &["apply"], Duration::from_secs(35), false)
    {
        return Ok("Đã cài & kích hoạt lại Spicetify Bridge v1.1.0!".to_string());
    }

    match run_hidden_command_timeout(
        &spicetify_exe,
        &["backup", "apply"],
        Duration::from_secs(45),
        false,
    ) {
        Ok((0, _)) => Ok("Đã backup & kích hoạt lại Spicetify Bridge v1.1.0!".to_string()),
        Ok(_) => Err(
            "Spicetify apply thất bại. Hãy chắc chắn bạn dùng Spotify bản từ spotify.com (không phải Microsoft Store) và thử chạy 'spicetify backup apply'."
                .to_string(),
        ),
        Err(msg) => Err(msg),
    }
}

pub const EMBEDDED_BRIDGE_JS: &str = r#####"// NAME: SpotiIsland Bridge
// AUTHOR: SpotiIsland
// DESCRIPTION: Connects Spotify Desktop (via Spicetify) to the SpotiIsland Windows Dynamic Island overlay.

(function () {
    "use strict";

    const DEFAULT_PORT = 29741;
    const POLL_INTERVAL_MS = 300;
    const LYRICS_CACHE_LIMIT = 50;
    const RECONNECT_DELAYS_MS = [500, 1000, 2000, 3000];

    function clamp(value, min, max) {
        return Math.min(max, Math.max(min, value));
    }

    function toImageUrl(rawUri) {
        if (!rawUri || typeof rawUri !== "string") {
            return "";
        }
        if (rawUri.startsWith("spotify:image:")) {
            const id = rawUri.slice("spotify:image:".length);
            return id ? "https://i.scdn.co/image/" + id : "";
        }
        if (rawUri.startsWith("https://") || rawUri.startsWith("http://")) {
            return rawUri;
        }
        return "";
    }

    function extractTrackId(item) {
        const uri = item?.uri;
        if (typeof uri === "string" && uri.startsWith("spotify:track:")) {
            return uri.slice("spotify:track:".length);
        }
        if (typeof uri === "string" && uri.includes(":")) {
            const parts = uri.split(":");
            return parts[parts.length - 1] || uri;
        }
        return item?.uid || "";
    }

    function extractArtists(item) {
        if (Array.isArray(item?.artists) && item.artists.length > 0) {
            const names = item.artists.map((a) => a?.name).filter(Boolean);
            if (names.length > 0) {
                return names.join(", ");
            }
        }

        const meta = item?.metadata || {};
        const list = [];
        if (meta.artist_name) {
            list.push(meta.artist_name);
        }
        for (let i = 1; i <= 10; i++) {
            const extra = meta["artist_name:" + i];
            if (extra) {
                list.push(extra);
            } else if (i > 1) {
                break;
            }
        }
        return list.join(", ");
    }

    function extractRawAndHttpArt(item) {
        const meta = item?.metadata || {};
        const candidates = [
            meta.image_xlarge_url,
            meta.image_large_url,
            meta.image_url,
            item?.images?.[0]?.url,
            item?.album?.images?.[0]?.url,
        ].filter((v) => typeof v === "string" && v.length > 0);

        let rawUri = "";
        let httpUrl = "";
        for (const candidate of candidates) {
            if (!rawUri && candidate.startsWith("spotify:image:")) {
                rawUri = candidate;
            }
            if (!httpUrl) {
                const converted = toImageUrl(candidate);
                if (converted) {
                    httpUrl = converted;
                }
            }
        }

        if (!rawUri && candidates.length > 0) {
            rawUri = candidates[0];
        }

        return { rawUri, httpUrl };
    }

    function intColorToHex(colorInt) {
        if (typeof colorInt !== "number" || !Number.isFinite(colorInt)) {
            return null;
        }
        const rgb = (colorInt >>> 0) & 0x00ffffff;
        if (rgb === 0) {
            return null;
        }
        return "#" + rgb.toString(16).padStart(6, "0").toUpperCase();
    }

    function parseSpotifyLyricsResponse(trackId, data) {
        const lyricsObj = data?.lyrics;
        if (!lyricsObj || !Array.isArray(lyricsObj.lines) || lyricsObj.lines.length === 0) {
            return {
                type: "lyrics",
                trackId,
                syncType: "NONE",
                provider: "Spotify",
                accentHex: null,
                lines: [],
            };
        }

        const rawSync = String(lyricsObj.syncType || "").toUpperCase();
        const isSynced = rawSync === "LINE_SYNCED" || rawSync === "SYLLABLE_SYNCED" || rawSync === "WORD_SYNCED";
        const syncType = isSynced ? rawSync : "UNSYNCED";
        const accentHex = intColorToHex(data?.colors?.background);

        const rawLines = lyricsObj.lines.map((line) => {
            const rawText = typeof line?.words === "string" ? line.words : "";
            const trimmedText = rawText.trim();
            let parsedWords = null;

            if (isSynced && trimmedText && Array.isArray(line?.syllables) && line.syllables.length > 0) {
                const temp = [];
                let cursor = 0;
                for (const syl of line.syllables) {
                    const start = Number(syl?.startTimeMs);
                    const count = Number(syl?.numChars);
                    if (!Number.isFinite(start) || !Number.isFinite(count) || count <= 0 || cursor >= rawText.length) {
                        continue;
                    }
                    const text = rawText.slice(cursor, cursor + count);
                    cursor += count;
                    if (text) {
                        temp.push({
                            startTimeMs: Math.max(0, Math.round(start)),
                            endTimeMs: Number(syl?.endTimeMs) > start ? Math.round(Number(syl.endTimeMs)) : null,
                            text,
                        });
                    }
                }
                if (temp.length > 0) {
                    parsedWords = temp.map((w, idx) => ({
                        startTimeMs: w.startTimeMs,
                        endTimeMs: w.endTimeMs ?? (idx + 1 < temp.length ? Math.max(w.startTimeMs + 40, temp[idx + 1].startTimeMs) : w.startTimeMs + 450),
                        text: w.text,
                    }));
                }
            }

            return {
                startTimeMs: isSynced ? Math.max(0, Number(line?.startTimeMs) || 0) : -1,
                endTimeMs:
                    isSynced && Number(line?.endTimeMs) > 0 ? Number(line.endTimeMs) : null,
                text: trimmedText,
                words: parsedWords,
            };
        });

        if (isSynced) {
            rawLines.sort((a, b) => a.startTimeMs - b.startTimeMs);
        }

        const finalLines = [];
        for (let i = 0; i < rawLines.length; i++) {
            const entry = rawLines[i];
            if (!entry.text) {
                if (
                    isSynced &&
                    finalLines.length > 0 &&
                    finalLines[finalLines.length - 1].endTimeMs == null &&
                    entry.startTimeMs > finalLines[finalLines.length - 1].startTimeMs
                ) {
                    finalLines[finalLines.length - 1].endTimeMs = entry.startTimeMs;
                }
                continue;
            }

            let endTimeMs = entry.endTimeMs;
            if (isSynced && endTimeMs == null) {
                for (let j = i + 1; j < rawLines.length; j++) {
                    if (rawLines[j].startTimeMs > entry.startTimeMs) {
                        endTimeMs = rawLines[j].startTimeMs;
                        break;
                    }
                }
            }

            const lineOut = {
                startTimeMs: entry.startTimeMs,
                text: entry.text,
                endTimeMs,
            };
            if (entry.words && entry.words.length > 0) {
                if (endTimeMs && endTimeMs > entry.words[entry.words.length - 1].startTimeMs) {
                    const last = entry.words[entry.words.length - 1];
                    last.endTimeMs = Math.max(last.startTimeMs + 40, Math.min(endTimeMs, last.startTimeMs + 2500));
                }
                lineOut.words = entry.words;
            }
            finalLines.push(lineOut);
        }

        if (finalLines.length === 0) {
            return {
                type: "lyrics",
                trackId,
                syncType: "NONE",
                provider: "Spotify",
                accentHex: null,
                lines: [],
            };
        }

        return {
            type: "lyrics",
            trackId,
            syncType,
            provider: "Spotify",
            accentHex,
            lines: finalLines,
        };
    }

    function createBridge(deps) {
        const spicetify = deps.spicetify;
        const WebSocketCtor = deps.WebSocket;
        const fetchFn = deps.fetch;
        const storage = deps.localStorage;
        const setTimeoutFn = deps.setTimeout || globalThis.setTimeout;
        const clearTimeoutFn = deps.clearTimeout || globalThis.clearTimeout;
        const setIntervalFn = deps.setInterval || globalThis.setInterval;
        const clearIntervalFn = deps.clearInterval || globalThis.clearInterval;
        const nowFn = deps.now || (() => Date.now());

        const win = deps.window || (typeof window !== "undefined" ? window : null);

        let ws = null;
        let stopped = false;
        let reconnectTimer = null;
        let pollTimer = null;
        let reconnectAttempt = 0;
        let connectStartedAt = 0;
        let lastSnapshot = null;
        let lastSentAt = 0;
        let lastTrackId = "";
        const lyricsCache = new Map();

        function getPort() {
            try {
                const raw = storage?.getItem?.("spoti_island_port");
                const parsed = Number(raw);
                if (Number.isInteger(parsed) && parsed > 0 && parsed <= 65535) {
                    return parsed;
                }
            } catch {
                // Ignore storage restrictions.
            }
            return DEFAULT_PORT;
        }

        function cacheSet(trackId, payload) {
            if (!trackId) return;
            if (lyricsCache.has(trackId)) {
                lyricsCache.delete(trackId);
            } else if (lyricsCache.size >= LYRICS_CACHE_LIMIT) {
                const oldestKey = lyricsCache.keys().next().value;
                if (oldestKey !== undefined) {
                    lyricsCache.delete(oldestKey);
                }
            }
            lyricsCache.set(trackId, payload);
        }

        function readPlayerState() {
            const player = spicetify.Player;
            const data = player.data;
            const item = data?.item;
            const trackId = extractTrackId(item);
            const { rawUri, httpUrl } = extractRawAndHttpArt(item);

            const isPaused =
                typeof player.isPlaying === "function"
                    ? !player.isPlaying()
                    : Boolean(data?.isPaused ?? data?.is_paused ?? true);

            const durationMs =
                Number(player.getDuration?.() ?? item?.duration?.milliseconds ?? data?.duration ?? 0) || 0;
            const positionMs = Math.max(0, Number(player.getProgress?.() ?? 0) || 0);
            const volume = clamp(Number(player.getVolume?.() ?? 1) || 0, 0, 1);

            return {
                rawImageUri: rawUri,
                state: {
                    type: "state",
                    trackId,
                    title: item?.name || item?.metadata?.title || "",
                    artist: extractArtists(item),
                    album: item?.album?.name || item?.metadata?.album_title || "",
                    artUrl: httpUrl,
                    isPlaying: Boolean(item) && !isPaused,
                    positionMs,
                    durationMs,
                    volume,
                    isMuted: Boolean(player.getMute?.()),
                    isLiked: Boolean(player.getHeart?.()),
                    isShuffle: Boolean(player.getShuffle?.()),
                    repeatMode: clamp(Number(player.getRepeat?.() ?? 0) || 0, 0, 2),
                    timestampMs: nowFn(),
                },
            };
        }

        function sendJson(obj) {
            if (!ws || ws.readyState !== 1) {
                return false;
            }
            try {
                ws.send(JSON.stringify(obj));
                return true;
            } catch {
                return false;
            }
        }

        function pushState(force) {
            const { state } = readPlayerState();
            const now = nowFn();

            if (!force && lastSnapshot) {
                const elapsed = Math.max(0, now - lastSnapshot.timestampMs);
                const expectedPos = lastSnapshot.isPlaying
                    ? lastSnapshot.positionMs + elapsed
                    : lastSnapshot.positionMs;
                const posDrift = Math.abs(state.positionMs - expectedPos);

                const sameCore =
                    state.trackId === lastSnapshot.trackId &&
                    state.title === lastSnapshot.title &&
                    state.isPlaying === lastSnapshot.isPlaying &&
                    Math.abs(state.volume - lastSnapshot.volume) < 0.004 &&
                    state.isMuted === lastSnapshot.isMuted &&
                    state.isLiked === lastSnapshot.isLiked &&
                    state.isShuffle === lastSnapshot.isShuffle &&
                    state.repeatMode === lastSnapshot.repeatMode;

                const heartbeatDue = state.isPlaying && now - lastSentAt >= 1000;
                if (sameCore && posDrift <= 400 && !heartbeatDue) {
                    return;
                }
            }

            if (sendJson(state)) {
                lastSnapshot = state;
                lastSentAt = now;
            }
        }

        async function getAccessTokenFallback() {
            const directToken = spicetify.Platform?.Session?.accessToken;
            if (typeof directToken === "string" && directToken.length > 0) {
                return directToken;
            }
            try {
                const authState = await spicetify.Platform?.AuthorizationAPI?.getState?.();
                return authState?.token?.accessToken || authState?.accessToken || null;
            } catch {
                return null;
            }
        }

        async function fetchTrackLyrics(trackId, rawImageUri, forceRefresh) {
            if (!trackId) {
                return;
            }

            if (!forceRefresh && lyricsCache.has(trackId)) {
                sendJson(lyricsCache.get(trackId));
                return;
            }

            const baseEndpoint = `https://spclient.wg.spotify.com/color-lyrics/v2/track/${encodeURIComponent(trackId)}`;
            const query = "?format=json&vocalRemoval=false&market=from_token";
            let rawResponse = null;

            // Strategy 1: CosmosAsync with image URI (matches Spotify desktop client)
            if (rawImageUri) {
                try {
                    const urlWithImage = `${baseEndpoint}/image/${encodeURIComponent(rawImageUri)}${query}`;
                    rawResponse = await spicetify.CosmosAsync.get(urlWithImage);
                } catch {
                    rawResponse = null;
                }
            }

            // Strategy 2: CosmosAsync without image URI
            if (!rawResponse?.lyrics?.lines?.length) {
                try {
                    rawResponse = await spicetify.CosmosAsync.get(baseEndpoint + query);
                } catch {
                    rawResponse = null;
                }
            }

            // Strategy 3: Direct fetch with session Bearer token
            if (!rawResponse?.lyrics?.lines?.length && typeof fetchFn === "function") {
                try {
                    const token = await getAccessTokenFallback();
                    if (token) {
                        const res = await fetchFn(baseEndpoint + query, {
                            headers: {
                                "app-platform": "WebPlayer",
                                authorization: "Bearer " + token,
                            },
                        });
                        if (res && res.ok) {
                            rawResponse = await res.json();
                        }
                    }
                } catch {
                    rawResponse = null;
                }
            }

            const payload = parseSpotifyLyricsResponse(trackId, rawResponse);
            cacheSet(trackId, payload);

            // Only push if track hasn't changed while awaiting network
            const currentTrackId = readPlayerState().state.trackId;
            if (!currentTrackId || currentTrackId === trackId) {
                sendJson(payload);
            }
        }

        function handleSongChange(forceLyrics) {
            const { state, rawImageUri } = readPlayerState();
            lastTrackId = state.trackId;
            pushState(true);
            if (state.trackId) {
                void fetchTrackLyrics(state.trackId, rawImageUri, Boolean(forceLyrics));
            }
        }

        function applySeek(positionMs) {
            // Spicetify.Player.seek(pos) treats 0 < pos <= 1 as percentage!
            const targetMs = Math.max(0, Math.round(Number(positionMs) || 0));
            const safeMs = targetMs <= 1 ? 0 : targetMs;
            try {
                spicetify.Player.seek?.(safeMs);
            } catch {
                // Ignore transient Spicetify player seek errors.
            }
        }

        function applySetVolume(volume) {
            const clamped = clamp(Number(volume) || 0, 0, 1);
            if (clamped > 0 && spicetify.Player.getMute?.()) {
                spicetify.Player.setMute?.(false);
            }
            spicetify.Player.setVolume(clamped);
        }

        function handleCommand(msg) {
            const player = spicetify.Player;
            switch (msg.action) {
                case "toggle_play":
                case "play_pause":
                    player.togglePlay?.();
                    pushState(true);
                    break;
                case "play":
                    player.play?.();
                    pushState(true);
                    break;
                case "pause":
                    player.pause?.();
                    pushState(true);
                    break;
                case "next":
                    player.next?.();
                    setTimeoutFn(() => handleSongChange(false), 120);
                    break;
                case "prev":
                case "previous":
                    player.back?.();
                    setTimeoutFn(() => handleSongChange(false), 120);
                    break;
                case "seek":
                    applySeek(msg.positionMs);
                    pushState(true);
                    setTimeoutFn(() => pushState(true), 120);
                    break;
                case "set_volume":
                    applySetVolume(msg.volume);
                    pushState(true);
                    break;
                case "volume_delta": {
                    const current = clamp(Number(player.getVolume?.() ?? 1) || 0, 0, 1);
                    const delta = Number(msg.delta) || 0;
                    applySetVolume(current + delta);
                    pushState(true);
                    break;
                }
                case "toggle_mute":
                    player.toggleMute?.();
                    pushState(true);
                    break;
                case "toggle_like":
                    player.toggleHeart?.();
                    pushState(true);
                    break;
                case "toggle_shuffle":
                    player.toggleShuffle?.();
                    pushState(true);
                    break;
                case "cycle_repeat":
                    player.toggleRepeat?.();
                    pushState(true);
                    break;
                case "request_lyrics": {
                    const { state, rawImageUri } = readPlayerState();
                    const targetId = msg.trackId || state.trackId;
                    if (targetId) {
                        void fetchTrackLyrics(targetId, rawImageUri, true);
                    }
                    break;
                }
                case "request_state":
                    pushState(true);
                    break;
            }
        }

        function handleServerMessage(rawData) {
            if (typeof rawData !== "string") return;
            let msg;
            try {
                msg = JSON.parse(rawData);
            } catch {
                return;
            }
            if (!msg || typeof msg.type !== "string") return;

            if (msg.type === "ping") {
                sendJson({ type: "pong", timestampMs: msg.timestampMs || nowFn() });
            } else if (msg.type === "command") {
                handleCommand(msg);
            }
        }

        function scheduleReconnect() {
            if (stopped || reconnectTimer != null) {
                return;
            }
            const idx = Math.min(reconnectAttempt, RECONNECT_DELAYS_MS.length - 1);
            const delayMs = RECONNECT_DELAYS_MS[idx];
            reconnectAttempt++;
            reconnectTimer = setTimeoutFn(() => {
                reconnectTimer = null;
                connect();
            }, delayMs);
        }

        function connect() {
            if (stopped) return;
            if (ws && (ws.readyState === 0 || ws.readyState === 1)) {
                return;
            }
            const url = `ws://127.0.0.1:${getPort()}`;
            connectStartedAt = nowFn();
            let socket;
            try {
                socket = new WebSocketCtor(url);
            } catch {
                scheduleReconnect();
                return;
            }
            ws = socket;

            socket.onopen = () => {
                if (stopped || ws !== socket) return;
                reconnectAttempt = 0;
                lastSnapshot = null;
                lastTrackId = "";
                sendJson({ type: "hello", client: "spicetify", version: "1.1.0" });
                const { state } = readPlayerState();
                const cachedLyrics = state.trackId ? lyricsCache.get(state.trackId) : null;
                handleSongChange(cachedLyrics?.syncType === "NONE");
            };

            socket.onmessage = (event) => {
                if (stopped || ws !== socket) return;
                handleServerMessage(event?.data);
            };

            socket.onclose = () => {
                if (ws !== socket) return;
                ws = null;
                scheduleReconnect();
            };

            socket.onerror = () => {
                // onclose handles reconnect
            };
        }

        function reconnectNowIfDisconnected() {
            if (stopped) return false;
            if (!ws || ws.readyState >= 2) {
                ws = null;
                reconnectAttempt = 0;
                if (reconnectTimer != null) {
                    clearTimeoutFn(reconnectTimer);
                    reconnectTimer = null;
                }
                connect();
                return true;
            }
            return false;
        }

        const onSongChange = () => {
            reconnectNowIfDisconnected();
            handleSongChange(false);
        };
        const onPlayPause = () => {
            reconnectNowIfDisconnected();
            pushState(true);
        };
        const onProgress = () => pushState(false);
        const onWindowWake = () => {
            if (stopped) return;
            if (!reconnectNowIfDisconnected() && ws && ws.readyState === 1) {
                pushState(true);
            }
        };
        const onWindowUnload = () => {
            stop();
        };

        function start() {
            stopped = false;
            spicetify.Player.addEventListener("songchange", onSongChange);
            spicetify.Player.addEventListener("onplaypause", onPlayPause);
            spicetify.Player.addEventListener("onprogress", onProgress);
            win?.addEventListener?.("focus", onWindowWake);
            win?.addEventListener?.("online", onWindowWake);
            win?.addEventListener?.("beforeunload", onWindowUnload);
            win?.addEventListener?.("pagehide", onWindowUnload);
            win?.document?.addEventListener?.("visibilitychange", onWindowWake);

            pollTimer = setIntervalFn(() => {
                if (stopped) return;
                if (!ws && reconnectTimer == null) {
                    connect();
                } else if (ws && ws.readyState === 0 && nowFn() - connectStartedAt > 6000) {
                    const stuckSocket = ws;
                    ws = null;
                    try {
                        stuckSocket.onopen = null;
                        stuckSocket.onmessage = null;
                        stuckSocket.onerror = null;
                        stuckSocket.onclose = null;
                        stuckSocket.close();
                    } catch {
                        // ignore
                    }
                    scheduleReconnect();
                } else if (ws && ws.readyState >= 2) {
                    ws = null;
                    scheduleReconnect();
                }

                if (ws && ws.readyState === 1) {
                    const currentId = readPlayerState().state.trackId;
                    if (currentId && currentId !== lastTrackId) {
                        handleSongChange(false);
                    } else {
                        pushState(false);
                    }
                }
            }, POLL_INTERVAL_MS);

            connect();
        }

        function stop() {
            stopped = true;
            spicetify.Player.removeEventListener?.("songchange", onSongChange);
            spicetify.Player.removeEventListener?.("onplaypause", onPlayPause);
            spicetify.Player.removeEventListener?.("onprogress", onProgress);
            win?.removeEventListener?.("focus", onWindowWake);
            win?.removeEventListener?.("online", onWindowWake);
            win?.removeEventListener?.("beforeunload", onWindowUnload);
            win?.removeEventListener?.("pagehide", onWindowUnload);
            win?.document?.removeEventListener?.("visibilitychange", onWindowWake);

            if (reconnectTimer != null) {
                clearTimeoutFn(reconnectTimer);
                reconnectTimer = null;
            }
            if (pollTimer != null) {
                clearIntervalFn(pollTimer);
                pollTimer = null;
            }
            if (ws) {
                const activeSocket = ws;
                ws = null;
                try {
                    activeSocket.onopen = null;
                    activeSocket.onmessage = null;
                    activeSocket.onerror = null;
                    activeSocket.onclose = null;
                    activeSocket.close(1000, "Spotify closing");
                } catch {
                    // ignore
                }
            }
        }

        return {
            start,
            stop,
            pushState,
            fetchTrackLyrics,
            handleServerMessage,
            readPlayerState,
        };
    }

    function waitForSpicetifyAndStart() {
        if (typeof window === "undefined" || globalThis.__SPOTI_ISLAND_NO_AUTO_START__) {
            return;
        }

        function tryInit() {
            if (typeof Spicetify !== "undefined" && Spicetify?.Player) {
                const bridge = createBridge({
                    spicetify: Spicetify,
                    WebSocket: globalThis.WebSocket,
                    fetch: globalThis.fetch?.bind(globalThis),
                    localStorage: globalThis.localStorage,
                });
                bridge.start();
                globalThis.__SpotiIslandBridge = bridge;
                return;
            }
            setTimeout(tryInit, 200);
        }

        tryInit();
    }

    if (typeof module !== "undefined" && module.exports) {
        module.exports = {
            createBridge,
            toImageUrl,
            extractTrackId,
            extractArtists,
            intColorToHex,
            parseSpotifyLyricsResponse,
        };
    }

    waitForSpicetifyAndStart();
})();
"#####;
