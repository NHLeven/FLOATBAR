use crate::island_layout::{ComputedIslandLayout, IslandAnimator, IslandDockAnchor, IslandHitZone};
use crate::island_renderer::{
    draw_lyric_progress_bar_clipped, draw_lyric_row_pill_clipped, render_island_frame_v2,
};
use crate::layout::RectF;
use crate::media::{
    compute_lyric_rows, compute_words_line_progress, estimate_syllable_count, format_mmss,
    now_monotonic_ms, LyricsScrollLayout, MediaIslandConfig, MediaIslandPlacement, MediaIslandSide,
    MediaSnapshot, VocalFrameMetrics, VocalKaraokeTracker, LYRIC_DRAG_THRESHOLD_DIP,
    LYRIC_MANUAL_SCROLL_RESUME_MS, LYRIC_WHEEL_STEP_DIP,
};
use crate::renderer::ThemePalette;
use crate::win32::media::is_spotify_process_running;
use crate::win32::text::{GdiPlusText, TextAlign};
use crate::win32::{from_wide_slice, to_wide, OwnedHandle, OwnedHbitmap, OwnedHdc, OwnedScreenDc};
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::Once;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, GetDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClassNameW, GetCursorPos,
    GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic,
    IsWindow, KillTimer, LoadCursorW, PostMessageW, RegisterClassExW, SetTimer, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, UpdateLayeredWindow, CREATESTRUCTW, CS_DBLCLKS, GWLP_USERDATA,
    HTCLIENT, HTTRANSPARENT, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SW_HIDE, ULW_ALPHA, WM_CAPTURECHANGED, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCREATE, WM_NCHITTEST, WM_RBUTTONUP, WM_TIMER,
    WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const WM_APP_ISLAND_COMMAND: u32 = 0x8006;

pub const ISLAND_CMD_TOGGLE_PLACEMENT: usize = 1;
pub const ISLAND_CMD_SET_TOP: usize = 2;
pub const ISLAND_CMD_SET_DOCK_RIGHT: usize = 3;
pub const ISLAND_CMD_SET_DOCK_LEFT: usize = 4;
pub const ISLAND_CMD_TOGGLE_LYRICS: usize = 5;
pub const ISLAND_CMD_HIDE_ISLAND: usize = 6;
pub const ISLAND_CMD_MEDIA_PLAY_PAUSE: usize = 10;
pub const ISLAND_CMD_MEDIA_NEXT: usize = 11;
pub const ISLAND_CMD_MEDIA_PREV: usize = 12;
pub const ISLAND_CMD_MEDIA_LIKE: usize = 13;
pub const ISLAND_CMD_MEDIA_SHUFFLE: usize = 14;
pub const ISLAND_CMD_MEDIA_REPEAT: usize = 15;
pub const ISLAND_CMD_MEDIA_MUTE: usize = 16;
pub const ISLAND_CMD_MEDIA_SEEK_PERMILLE: usize = 17;
pub const ISLAND_CMD_MEDIA_SET_VOL_PCT: usize = 18;
pub const ISLAND_CMD_MEDIA_VOL_DELTA: usize = 19;
pub const ISLAND_CMD_FOCUS_SPOTIFY: usize = 20;
pub const ISLAND_CMD_OPEN_CONTEXT_MENU: usize = 21;
pub const ISLAND_CMD_TOGGLE_TRANSLATE: usize = 22;
pub const ISLAND_CMD_REPAIR_SPICETIFY: usize = 23;

const TIMER_ISLAND_ANIM: usize = 1;
const TIMER_ISLAND_PLAY_TICK: usize = 2;
const TIMER_ISLAND_SINGLE_CLICK: usize = 3;
const TIMER_ISLAND_PEEK: usize = 4;
const TIMER_ISLAND_VOL_REPEAT: usize = 5;
const TIMER_ISLAND_AUTO_SHOW: usize = 6;

const AUTO_SHOW_GRACE_MS: u64 = 5_000;

static REGISTER_ISLAND_CLASS: Once = Once::new();

fn lo_i16(lparam: isize) -> i32 {
    (lparam & 0xFFFF) as i16 as i32
}

fn hi_i16(lparam: isize) -> i32 {
    ((lparam >> 16) & 0xFFFF) as i16 as i32
}

fn scale_argb_alpha(argb: u32, mul: f32) -> u32 {
    let base_a = ((argb >> 24) & 0xFF) as f32;
    let out_a = (base_a * mul.clamp(0.0, 1.0)).round().clamp(0.0, 255.0) as u32;
    (out_a << 24) | (argb & 0x00FF_FFFF)
}

struct IslandSurface {
    mem_dc: OwnedHdc,
    _bmp: OwnedHbitmap,
    old_obj: *mut c_void,
    bits: *mut u32,
    width: u32,
    height: u32,
}

impl IslandSurface {
    fn new(width: u32, height: u32) -> Option<Self> {
        let w = width.max(1);
        let h = height.max(1);
        unsafe {
            let screen_dc = OwnedScreenDc(GetDC(null_mut()));
            let mem_dc = OwnedHdc(CreateCompatibleDC(screen_dc.0));
            if mem_dc.0.is_null() {
                return None;
            }
            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w as i32;
            bmi.bmiHeader.biHeight = -(h as i32); // top-down DIB
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;

            let mut bits_ptr: *mut c_void = null_mut();
            let bmp = OwnedHbitmap(CreateDIBSection(
                screen_dc.0,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits_ptr,
                null_mut(),
                0,
            ));
            if bmp.0.is_null() || bits_ptr.is_null() {
                return None;
            }
            let old_obj = SelectObject(mem_dc.0, bmp.0 as _);
            Some(Self {
                mem_dc,
                _bmp: bmp,
                old_obj,
                bits: bits_ptr as *mut u32,
                width: w,
                height: h,
            })
        }
    }

    fn pixels_mut(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.width * self.height) as usize) }
    }

    fn present(&self, hwnd: HWND, win_x: i32, win_y: i32) {
        unsafe {
            let screen_dc = OwnedScreenDc(GetDC(null_mut()));
            let pt_dst = POINT { x: win_x, y: win_y };
            let size = SIZE {
                cx: self.width as i32,
                cy: self.height as i32,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                hwnd,
                screen_dc.0,
                &pt_dst,
                &size,
                self.mem_dc.0,
                &pt_src,
                0,
                &blend,
                ULW_ALPHA,
            );
        }
    }
}

impl Drop for IslandSurface {
    fn drop(&mut self) {
        if !self.mem_dc.0.is_null() && !self.old_obj.is_null() {
            unsafe {
                SelectObject(self.mem_dc.0, self.old_obj);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum PointerInteraction {
    None,
    PendingClickOrDrag {
        press_x: i32,
        press_y: i32,
        start_win_x: f32,
        start_win_y: f32,
    },
    DraggingWindow {
        press_x: i32,
        press_y: i32,
        start_win_x: f32,
        start_win_y: f32,
    },
    PendingLyricPress {
        press_x: i32,
        press_y: i32,
        start_scroll_y: f32,
        clicked_idx: Option<usize>,
    },
    DraggingLyrics {
        press_y: i32,
        start_scroll_y: f32,
    },
    PressedButton(IslandHitZone),
    HoldingVolumeButton(i32),
    ScrubbingSeek,
    DraggingVolume,
}

fn foreground_window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 96];
    let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 0 {
        String::new()
    } else {
        from_wide_slice(&buf[..len as usize])
    }
}

fn is_desktop_shell_class(cls: &str) -> bool {
    matches!(
        cls,
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    )
}

fn is_foreground_fullscreen_on_monitor(
    self_hwnd: HWND,
    dock_hwnd: HWND,
    anchor: &IslandDockAnchor,
) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() || fg == self_hwnd || fg == dock_hwnd || IsIconic(fg) != 0 {
            return false;
        }
        let cls = foreground_window_class(fg);
        if is_desktop_shell_class(&cls) {
            return false;
        }
        let mut rc: RECT = zeroed();
        if GetWindowRect(fg, &mut rc) == 0 {
            return false;
        }
        let tol = 2;
        rc.left <= anchor.mon_left + tol
            && rc.top <= anchor.mon_top + tol
            && rc.right >= anchor.mon_right - tol
            && rc.bottom >= anchor.mon_bottom - tol
    }
}

fn is_foreground_spotify(self_hwnd: HWND, dock_hwnd: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() || fg == self_hwnd || fg == dock_hwnd || IsIconic(fg) != 0 {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, &mut pid);
        if pid == 0 {
            return false;
        }
        let proc_h = OwnedHandle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid));
        if proc_h.0.is_null() {
            return false;
        }
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(proc_h.0, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) == 0
            || len == 0
        {
            return false;
        }
        let path = from_wide_slice(&buf[..len as usize]);
        let leaf = path.rsplit(['\\', '/']).next().unwrap_or("");
        leaf.eq_ignore_ascii_case("spotify.exe")
    }
}

fn format_header_badge(media: &MediaSnapshot) -> String {
    let sync = media.sync_source_label.trim();
    let prov = media.lyrics.provider.trim();
    match (sync.is_empty(), prov.is_empty()) {
        (false, false) if !sync.eq_ignore_ascii_case(prov) => format!("{sync} · {prov}"),
        (false, _) => sync.to_string(),
        (true, false) => prov.to_string(),
        (true, true) => {
            if !media.source_label.trim().is_empty() {
                media.source_label.clone()
            } else {
                "Spotify".to_string()
            }
        }
    }
}

struct IslandState {
    hwnd: HWND,
    dock_hwnd: HWND,
    anchor: IslandDockAnchor,
    cfg: MediaIslandConfig,
    palette: ThemePalette,
    media: MediaSnapshot,
    animator: IslandAnimator,
    last_layout: Option<ComputedIslandLayout>,
    surface: Option<IslandSurface>,
    text: GdiPlusText,
    last_frame: Instant,
    window_shown: bool,
    tracking_mouse: bool,
    anim_timer_active: bool,
    play_timer_active: bool,
    peek_timer_active: bool,
    vol_repeat_timer_active: bool,
    vol_repeat_dir: i32,
    vol_repeat_ticks: u32,
    auto_show_timer_active: bool,
    last_spotify_seen: Option<Instant>,
    single_click_pending: bool,
    ignore_next_lbuttonup: bool,
    fullscreen_tucked: bool,
    fullscreen_peek_until: Option<Instant>,
    interaction: PointerInteraction,
    drag_override_pos: Option<(f32, f32)>,
    last_sent_seek_permille: Option<i32>,
    last_sent_vol_pct: Option<i32>,
    optimistic_seek: Option<(f32, Instant)>,
    karaoke_tracker: VocalKaraokeTracker,
    karaoke_track_key: String,
    karaoke_line_idx: Option<usize>,
    lyric_scroll_y: f32,
    lyric_scroll_target_y: f32,
    lyric_manual_scroll_until: Option<Instant>,
    last_lyrics_scroll: LyricsScrollLayout,
    hovered_lyric_idx: Option<usize>,
    presented_x: i32,
    presented_y: i32,
}

impl IslandState {
    fn post_cmd(&self, cmd: usize, lparam: isize) {
        if !self.dock_hwnd.is_null() {
            unsafe {
                PostMessageW(
                    self.dock_hwnd,
                    WM_APP_ISLAND_COMMAND,
                    cmd as WPARAM,
                    lparam as LPARAM,
                );
            }
        }
    }

    fn cancel_single_click_timer(&mut self) {
        if self.single_click_pending && !self.hwnd.is_null() {
            unsafe {
                KillTimer(self.hwnd, TIMER_ISLAND_SINGLE_CLICK);
            }
        }
        self.single_click_pending = false;
    }

    fn stop_vol_repeat_timer(&mut self) {
        if self.vol_repeat_timer_active && !self.hwnd.is_null() {
            unsafe {
                KillTimer(self.hwnd, TIMER_ISLAND_VOL_REPEAT);
            }
        }
        self.vol_repeat_timer_active = false;
        self.vol_repeat_dir = 0;
        self.vol_repeat_ticks = 0;
    }

    fn start_vol_repeat_timer(&mut self, dir: i32) {
        self.vol_repeat_dir = dir;
        self.vol_repeat_ticks = 0;
        if !self.vol_repeat_timer_active && !self.hwnd.is_null() {
            unsafe {
                SetTimer(self.hwnd, TIMER_ISLAND_VOL_REPEAT, 130, None);
            }
            self.vol_repeat_timer_active = true;
        }
    }

    fn kill_all_timers(&mut self) {
        if self.hwnd.is_null() {
            return;
        }
        unsafe {
            if self.anim_timer_active {
                KillTimer(self.hwnd, TIMER_ISLAND_ANIM);
                self.anim_timer_active = false;
            }
            if self.play_timer_active {
                KillTimer(self.hwnd, TIMER_ISLAND_PLAY_TICK);
                self.play_timer_active = false;
            }
            if self.peek_timer_active {
                KillTimer(self.hwnd, TIMER_ISLAND_PEEK);
                self.peek_timer_active = false;
            }
            if self.vol_repeat_timer_active {
                KillTimer(self.hwnd, TIMER_ISLAND_VOL_REPEAT);
                self.vol_repeat_timer_active = false;
            }
            if self.auto_show_timer_active {
                KillTimer(self.hwnd, TIMER_ISLAND_AUTO_SHOW);
                self.auto_show_timer_active = false;
            }
            if self.single_click_pending {
                KillTimer(self.hwnd, TIMER_ISLAND_SINGLE_CLICK);
                self.single_click_pending = false;
            }
        }
        self.vol_repeat_dir = 0;
        self.vol_repeat_ticks = 0;
    }

    fn hide_window(&mut self) {
        self.cancel_single_click_timer();
        self.stop_vol_repeat_timer();
        if self.window_shown && !self.hwnd.is_null() {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
            self.window_shown = false;
        }
    }

    fn is_manual_scroll_active(&mut self) -> bool {
        if let Some(until) = self.lyric_manual_scroll_until {
            if Instant::now() < until {
                return true;
            }
            self.lyric_manual_scroll_until = None;
        }
        false
    }

    fn notify_manual_scroll(&mut self) {
        self.lyric_manual_scroll_until =
            Some(Instant::now() + Duration::from_millis(LYRIC_MANUAL_SCROLL_RESUME_MS));
        self.animator.set_resume_scroll_visible(true);
    }

    fn resume_auto_scroll(&mut self) {
        self.lyric_manual_scroll_until = None;
        self.animator.set_resume_scroll_visible(false);
        self.lyric_scroll_target_y = self.last_lyrics_scroll.active_target_scroll_y;
    }

    fn hit_test_lyric_row_index(&self, lx: f32, ly: f32) -> Option<usize> {
        let layout = self.last_layout.as_ref()?;
        if !layout.is_over_lyrics(lx, ly) {
            return None;
        }
        let rel_y = (ly - layout.lyrics_box_rect.y) + self.lyric_scroll_y;
        for row in &self.last_lyrics_scroll.rows {
            if rel_y >= row.y && rel_y <= row.y + row.height {
                return Some(row.index);
            }
        }
        None
    }

    fn evaluate_smart_visibility(&mut self) {
        if !self.cfg.enabled {
            self.fullscreen_tucked = false;
            self.fullscreen_peek_until = None;
            self.animator.set_visibility_target(false);
            return;
        }

        if self.cfg.auto_show_with_spotify {
            let spotify_active = is_spotify_process_running()
                || self.media.is_playing()
                || (self.media.connected && self.media.has_track());
            if spotify_active {
                self.last_spotify_seen = Some(Instant::now());
            } else {
                let expired = self
                    .last_spotify_seen
                    .map(|t| t.elapsed().as_millis() as u64 >= AUTO_SHOW_GRACE_MS)
                    .unwrap_or(true);
                if expired {
                    self.fullscreen_tucked = false;
                    self.fullscreen_peek_until = None;
                    self.animator.set_visibility_target(false);
                    return;
                }
            }
        } else {
            self.last_spotify_seen = Some(Instant::now());
        }

        if self.cfg.hide_when_spotify_visible && is_foreground_spotify(self.hwnd, self.dock_hwnd) {
            self.fullscreen_tucked = false;
            self.animator.set_visibility_target(false);
            return;
        }

        if self.cfg.hide_in_fullscreen
            && is_foreground_fullscreen_on_monitor(self.hwnd, self.dock_hwnd, &self.anchor)
        {
            if self.cfg.placement == MediaIslandPlacement::TopCenter {
                let mut cursor = POINT { x: 0, y: 0 };
                unsafe {
                    GetCursorPos(&mut cursor);
                }
                let dpi = self.anchor.dpi_scale.max(0.75);
                let mon_cx = (self.anchor.mon_left + self.anchor.mon_right) / 2;
                let top_edge_hit = cursor.y >= self.anchor.mon_top
                    && cursor.y <= self.anchor.mon_top + (6.0 * dpi).round() as i32
                    && (cursor.x - mon_cx).abs() <= (135.0 * dpi).round() as i32;
                let hovering_island = self.window_shown && self.contains_screen_point(cursor);

                if top_edge_hit || hovering_island || self.animator.is_expanded() {
                    self.fullscreen_peek_until =
                        Some(Instant::now() + Duration::from_millis(650));
                    self.fullscreen_tucked = true;
                    self.animator.set_visibility_target(true);
                } else if self
                    .fullscreen_peek_until
                    .map(|t| Instant::now() < t)
                    .unwrap_or(false)
                {
                    self.fullscreen_tucked = true;
                    self.animator.set_visibility_target(true);
                } else {
                    self.fullscreen_tucked = true;
                    self.fullscreen_peek_until = None;
                    self.animator.set_visibility_target(false);
                }
            } else {
                // DockAdjacent: hide cleanly over fullscreen apps (including AutoHideMode::Never
                // and expanded cards) without running the top-edge peek timer.
                self.fullscreen_tucked = false;
                self.fullscreen_peek_until = None;
                self.animator.set_visibility_target(false);
            }
            return;
        }

        self.fullscreen_tucked = false;
        self.fullscreen_peek_until = None;
        self.animator.set_visibility_target(true);
    }

    fn effective_position_ms(&mut self) -> u64 {
        let now_ms = now_monotonic_ms();
        if let Some((ratio, ts)) = self.optimistic_seek {
            if ts.elapsed().as_millis() < 700 && self.media.duration_ms > 0 {
                return ((ratio.clamp(0.0, 1.0) as f64) * (self.media.duration_ms as f64)).round()
                    as u64;
            } else {
                self.optimistic_seek = None;
            }
        }
        self.media.interpolated_position_ms(now_ms)
    }

    fn sync_timers(&mut self) {
        if self.hwnd.is_null() {
            return;
        }
        let is_dragging = matches!(self.interaction, PointerInteraction::DraggingWindow { .. });
        let scroll_settling = (self.lyric_scroll_target_y - self.lyric_scroll_y).abs() >= 0.6;
        let need_anim = self.animator.is_animating() || is_dragging || scroll_settling;
        let need_play = self.cfg.enabled && self.window_shown && self.media.is_playing();
        let need_peek = self.cfg.enabled && self.fullscreen_tucked;
        let need_auto_show = self.cfg.enabled && self.cfg.auto_show_with_spotify;

        unsafe {
            if need_anim && !self.anim_timer_active {
                SetTimer(self.hwnd, TIMER_ISLAND_ANIM, 16, None);
                self.anim_timer_active = true;
            } else if !need_anim && self.anim_timer_active {
                KillTimer(self.hwnd, TIMER_ISLAND_ANIM);
                self.anim_timer_active = false;
            }

            if need_play && !self.play_timer_active {
                SetTimer(self.hwnd, TIMER_ISLAND_PLAY_TICK, 36, None);
                self.play_timer_active = true;
            } else if !need_play && self.play_timer_active {
                KillTimer(self.hwnd, TIMER_ISLAND_PLAY_TICK);
                self.play_timer_active = false;
            }

            if need_peek && !self.peek_timer_active {
                SetTimer(self.hwnd, TIMER_ISLAND_PEEK, 220, None);
                self.peek_timer_active = true;
            } else if !need_peek && self.peek_timer_active {
                KillTimer(self.hwnd, TIMER_ISLAND_PEEK);
                self.peek_timer_active = false;
            }

            if need_auto_show && !self.auto_show_timer_active {
                SetTimer(self.hwnd, TIMER_ISLAND_AUTO_SHOW, 1500, None);
                self.auto_show_timer_active = true;
            } else if !need_auto_show && self.auto_show_timer_active {
                KillTimer(self.hwnd, TIMER_ISLAND_AUTO_SHOW);
                self.auto_show_timer_active = false;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_overlays(
        text: &GdiPlusText,
        media: &MediaSnapshot,
        cfg: &MediaIslandConfig,
        palette: &ThemePalette,
        dpi_scale: f32,
        pixels: &mut [u32],
        w: u32,
        h: u32,
        layout: &ComputedIslandLayout,
        pos_ms: u64,
        active_lyric_idx: Option<usize>,
        active_lyric_progress: f32,
        scroll_layout: &LyricsScrollLayout,
        scroll_y: f32,
        hovered_lyric_idx: Option<usize>,
        show_resume_pill: bool,
    ) {
        let dpi = dpi_scale.max(0.75);
        let vis = layout.visibility_alpha.clamp(0.0, 1.0);
        if vis <= 0.02 {
            return;
        }

        // Compact pill disconnected status text ("Chờ Spotify...")
        if layout.expand_t < 0.35 && !media.connected && !media.has_track() {
            let compact_alpha = ((1.0 - layout.expand_t / 0.35).clamp(0.0, 1.0)) * vis;
            if compact_alpha > 0.04 && layout.eq_rect.w > 24.0 * dpi {
                let text_rect = RectF::new(
                    layout.eq_rect.x + 12.0 * dpi,
                    layout.eq_rect.y,
                    (layout.eq_rect.w - 14.0 * dpi).max(16.0),
                    layout.eq_rect.h.max(14.0 * dpi),
                );
                let col = if palette.is_dark {
                    scale_argb_alpha(0xB8FF_FFFF, compact_alpha)
                } else {
                    scale_argb_alpha(0xC818_202C, compact_alpha)
                };
                text.draw_left_text(
                    pixels,
                    w,
                    h,
                    "Chờ Spotify...",
                    text_rect,
                    (11.0 * dpi).clamp(9.0, 18.0),
                    false,
                    col,
                );
            }
        }

        // Expanded card text overlays
        if layout.expand_t <= 0.25 {
            return;
        }
        let content_alpha = ((layout.expand_t - 0.25) / 0.75).clamp(0.0, 1.0) * vis;
        if content_alpha <= 0.03 {
            return;
        }

        let (primary_col, secondary_col, muted_col, badge_col, shadow_a) = if palette.is_dark {
            (
                scale_argb_alpha(0xFFF7_F8FA, content_alpha),
                scale_argb_alpha(0xFFA6_B0C2, content_alpha),
                scale_argb_alpha(0xFF7B_8598, content_alpha),
                scale_argb_alpha(0xE8EE_F3FB, content_alpha),
                (95.0 * content_alpha).round() as u8,
            )
        } else {
            (
                scale_argb_alpha(0xFF14_1924, content_alpha),
                scale_argb_alpha(0xFF4C_586E, content_alpha),
                scale_argb_alpha(0xFF6A_768C, content_alpha),
                scale_argb_alpha(0xE818_2232, content_alpha),
                0u8,
            )
        };

        // 1. Track Title & Artist
        let title_str = if !media.title.trim().is_empty() {
            media.title.as_str()
        } else if media.connected {
            "Chưa phát nhạc"
        } else {
            "Chờ Spotify..."
        };
        if layout.title_rect.w >= 16.0 && layout.title_rect.h >= 8.0 {
            text.draw_left_text(
                pixels,
                w,
                h,
                title_str,
                layout.title_rect,
                (13.5 * dpi).clamp(10.5, 22.0),
                true,
                primary_col,
            );
        }

        let artist_str = if !media.artist.trim().is_empty() {
            media.artist.as_str()
        } else if !media.source_label.trim().is_empty() {
            media.source_label.as_str()
        } else {
            "Nhấp đúp để mở Spotify"
        };
        if layout.artist_rect.w >= 16.0 && layout.artist_rect.h >= 8.0 {
            text.draw_left_text(
                pixels,
                w,
                h,
                artist_str,
                layout.artist_rect,
                (11.5 * dpi).clamp(9.5, 19.0),
                false,
                secondary_col,
            );
        }

        // 2. Source / Lyrics provider pill badge ("{sync_source} · {lyrics_provider}")
        if layout.badge_rect.w >= 20.0 * dpi && layout.badge_rect.h >= 10.0 * dpi {
            let badge_txt = format_header_badge(media);
            text.draw_widget_text(
                pixels,
                w,
                h,
                &badge_txt,
                layout.badge_rect,
                (9.2 * dpi).clamp(7.8, 15.0),
                true,
                badge_col,
                0,
            );
        }

        // 3. Scrollable Karaoke Lyrics Viewport + Translations + Edge Fade Mask + Resume Pill
        if cfg.show_lyrics && layout.lyrics_box_rect.h >= 24.0 * dpi {
            let lbox = layout.lyrics_box_rect;
            let clip_rect = RectF::new(
                lbox.x + 2.0 * dpi,
                lbox.y + 2.0 * dpi,
                (lbox.w - 4.0 * dpi).max(8.0),
                (lbox.h - 4.0 * dpi).max(8.0),
            );
            let active_px = (14.5 * dpi).clamp(11.0, 22.0);
            let side_px = (13.0 * dpi).clamp(9.5, 19.0);
            let tr_active_px = (12.0 * dpi).clamp(9.5, 18.0);
            let tr_side_px = (11.0 * dpi).clamp(8.5, 17.0);
            let ts_px = (9.5 * dpi).clamp(8.0, 14.0);

            if !media.lyrics.is_empty() && !scroll_layout.rows.is_empty() {
                let is_synced = media.lyrics.is_synced();
                for row in &scroll_layout.rows {
                    let row_top = lbox.y + row.y - scroll_y;
                    let row_bot = row_top + row.height;
                    if row_bot < lbox.y - 4.0 * dpi || row_top > lbox.bottom() + 4.0 * dpi {
                        continue;
                    }
                    let Some(line) = media.lyrics.lines.get(row.index) else {
                        continue;
                    };
                    let is_active = active_lyric_idx == Some(row.index);
                    let is_hovered = hovered_lyric_idx == Some(row.index);
                    let is_past = active_lyric_idx.map(|a| row.index < a).unwrap_or(false);

                    // Vertical edge fade mask inside viewport (top 0..22%, bottom 78..100%)
                    let row_cy = row_top + row.height * 0.5;
                    let rel = ((row_cy - lbox.y) / lbox.h.max(1.0)).clamp(0.0, 1.0);
                    let fade = if rel < 0.22 {
                        (rel / 0.22).clamp(0.08, 1.0)
                    } else if rel > 0.78 {
                        ((1.0 - rel) / 0.22).clamp(0.08, 1.0)
                    } else {
                        1.0
                    };
                    let row_alpha = content_alpha * fade;

                    let row_rect = RectF::new(
                        lbox.x + 6.0 * dpi,
                        row_top,
                        (lbox.w - 12.0 * dpi).max(20.0),
                        row.height,
                    );

                    // Highlight pill for active / hovered row
                    if is_active || is_hovered {
                        let pill_rgb = if palette.is_dark {
                            (255u8, 255u8, 255u8)
                        } else {
                            (20u8, 28u8, 44u8)
                        };
                        let pill_a = if is_active {
                            if palette.is_dark { 0.12 } else { 0.09 }
                        } else if palette.is_dark {
                            0.09
                        } else {
                            0.06
                        } * row_alpha;
                        draw_lyric_row_pill_clipped(
                            pixels,
                            w,
                            h,
                            row_rect,
                            clip_rect,
                            10.0 * dpi,
                            pill_rgb,
                            pill_a,
                        );
                        if is_active && is_synced {
                            draw_lyric_progress_bar_clipped(
                                pixels,
                                w,
                                h,
                                row_rect,
                                clip_rect,
                                active_lyric_progress,
                                media.accent_rgb,
                                row_alpha,
                                dpi,
                            );
                        }
                    }

                    // Right-aligned subtle m:ss timestamp slot on active or hovered synced line
                    let show_ts = is_synced && (is_active || is_hovered);
                    let main_rect = RectF::new(
                        lbox.x + 14.0 * dpi,
                        row_top + 4.0 * dpi,
                        (lbox.w - 28.0 * dpi).max(20.0),
                        row.main_height,
                    );

                    if is_active {
                        let (dim_col, bright_col) = if palette.is_dark {
                            (
                                scale_argb_alpha(0x5AFF_FFFF, row_alpha),
                                scale_argb_alpha(0xFFFF_FFFF, row_alpha),
                            )
                        } else {
                            (
                                scale_argb_alpha(0x5C14_1E2E, row_alpha),
                                scale_argb_alpha(0xFF0E_1420, row_alpha),
                            )
                        };
                        let sh = if palette.is_dark {
                            (shadow_a as f32 * fade).round() as u8
                        } else {
                            0
                        };
                        text.draw_karaoke_swept_text(
                            pixels,
                            w,
                            h,
                            &line.text,
                            main_rect,
                            clip_rect,
                            active_px,
                            true,
                            dim_col,
                            bright_col,
                            active_lyric_progress,
                            sh,
                        );
                    } else {
                        let col = if palette.is_dark {
                            if is_past {
                                scale_argb_alpha(0x56FF_FFFF, row_alpha)
                            } else {
                                scale_argb_alpha(0x8EFF_FFFF, row_alpha)
                            }
                        } else if is_past {
                            scale_argb_alpha(0x5E20_2C40, row_alpha)
                        } else {
                            scale_argb_alpha(0x9C24_3046, row_alpha)
                        };
                        text.draw_clipped_text(
                            pixels,
                            w,
                            h,
                            &line.text,
                            main_rect,
                            clip_rect,
                            side_px,
                            false,
                            TextAlign::Center,
                            row.main_lines > 1,
                            col,
                            0,
                        );
                    }

                    // Translated line (mint #C6F7D8 / #B8EECC in dark mode)
                    if cfg.translate_lyrics && row.trans_height > 2.0 {
                        if let Some(ref tr) = line.translated_text {
                            let tr_rect = RectF::new(
                                lbox.x + 14.0 * dpi,
                                main_rect.bottom() + 2.5 * dpi,
                                (lbox.w - 28.0 * dpi).max(20.0),
                                (row.trans_height - 2.5 * dpi).max(10.0 * dpi),
                            );
                            if is_active {
                                let (tr_dim, tr_bright) = if palette.is_dark {
                                    (
                                        scale_argb_alpha(0x4CB8_EECC, row_alpha),
                                        scale_argb_alpha(0xF2C6_F7D8, row_alpha),
                                    )
                                } else {
                                    (
                                        scale_argb_alpha(0x5814_6C3D, row_alpha),
                                        scale_argb_alpha(0xF20D_5C30, row_alpha),
                                    )
                                };
                                text.draw_karaoke_swept_text(
                                    pixels,
                                    w,
                                    h,
                                    tr,
                                    tr_rect,
                                    clip_rect,
                                    tr_active_px,
                                    false,
                                    tr_dim,
                                    tr_bright,
                                    active_lyric_progress,
                                    0,
                                );
                            } else {
                                let tr_col = if palette.is_dark {
                                    if is_past {
                                        scale_argb_alpha(0x44B8_EECC, row_alpha)
                                    } else {
                                        scale_argb_alpha(0x74B8_EECC, row_alpha)
                                    }
                                } else if is_past {
                                    scale_argb_alpha(0x4814_6C3D, row_alpha)
                                } else {
                                    scale_argb_alpha(0x8414_6C3D, row_alpha)
                                };
                                text.draw_clipped_text(
                                    pixels,
                                    w,
                                    h,
                                    tr,
                                    tr_rect,
                                    clip_rect,
                                    tr_side_px,
                                    false,
                                    TextAlign::Center,
                                    row.trans_lines > 1,
                                    tr_col,
                                    0,
                                );
                            }
                        }
                    }

                    if show_ts {
                        let ts_txt = format_mmss(line.start_time_ms);
                        let ts_w = 34.0 * dpi;
                        let ts_rect = RectF::new(
                            lbox.right() - 42.0 * dpi,
                            row_top + 4.0 * dpi,
                            ts_w,
                            16.0 * dpi,
                        );
                        let ts_a = if is_hovered { 0.92 } else { 0.52 } * row_alpha;
                        let ts_col = if palette.is_dark {
                            scale_argb_alpha(0xFFFF_FFFF, ts_a)
                        } else {
                            scale_argb_alpha(0xFF1E_2838, ts_a)
                        };
                        text.draw_clipped_text(
                            pixels,
                            w,
                            h,
                            &ts_txt,
                            ts_rect,
                            clip_rect,
                            ts_px,
                            false,
                            TextAlign::Right,
                            false,
                            ts_col,
                            0,
                        );
                    }
                }
            } else {
                let placeholder = if !media.album.trim().is_empty() {
                    media.album.as_str()
                } else if media.has_track() {
                    "Chưa có lời bài hát"
                } else {
                    "Phát nhạc trên Spotify để đồng bộ lời bài hát"
                };
                text.draw_widget_text(
                    pixels,
                    w,
                    h,
                    placeholder,
                    layout.lyric_row_rects[1],
                    side_px,
                    false,
                    muted_col,
                    0,
                );
            }

            // "↓ Về câu đang phát" pill label
            if show_resume_pill && layout.resume_scroll_rect.w > 16.0 * dpi {
                let pill_fg = if palette.is_dark {
                    scale_argb_alpha(0xF0FF_FFFF, content_alpha)
                } else {
                    scale_argb_alpha(0xF014_1E2E, content_alpha)
                };
                text.draw_widget_text(
                    pixels,
                    w,
                    h,
                    "↓ Về câu đang phát",
                    layout.resume_scroll_rect,
                    (10.5 * dpi).clamp(8.5, 15.0),
                    true,
                    pill_fg,
                    0,
                );
            }
        }

        // 4. Seek Bar Elapsed & Duration Timestamps
        let time_px = (10.5 * dpi).clamp(8.5, 16.0);
        if layout.elapsed_rect.w >= 16.0 && layout.elapsed_rect.h >= 8.0 {
            let elapsed_txt = format_mmss(pos_ms);
            text.draw_left_text(
                pixels,
                w,
                h,
                &elapsed_txt,
                layout.elapsed_rect,
                time_px,
                false,
                muted_col,
            );
        }
        if layout.duration_rect.w >= 16.0 && layout.duration_rect.h >= 8.0 {
            let dur_txt = format_mmss(media.duration_ms);
            let (tw, _) = text.measure_tooltip_text(&dur_txt, time_px);
            let rx = (layout.duration_rect.right() - tw).max(layout.duration_rect.x);
            let right_aligned = RectF::new(
                rx,
                layout.duration_rect.y,
                (layout.duration_rect.right() - rx).max(12.0),
                layout.duration_rect.h,
            );
            text.draw_left_text(
                pixels,
                w,
                h,
                &dur_txt,
                right_aligned,
                time_px,
                false,
                muted_col,
            );
        }

        // 5. Row 3 A/文 translate button glyph
        if layout.translate_rect.w >= 16.0 * dpi && layout.translate_rect.h >= 16.0 * dpi {
            let tr_col = if cfg.translate_lyrics {
                scale_argb_alpha(0xFF1D_B954, content_alpha)
            } else if palette.is_dark {
                scale_argb_alpha(0xBBFF_FFFF, content_alpha)
            } else {
                scale_argb_alpha(0xC81C_2638, content_alpha)
            };
            text.draw_widget_text(
                pixels,
                w,
                h,
                "A/文",
                layout.translate_rect,
                (11.2 * dpi).clamp(8.5, 16.0),
                true,
                tr_col,
                0,
            );
        }
    }

    fn compute_karaoke_progress(&mut self, pos_ms: u64, active_lyric_idx: Option<usize>) -> f32 {
        let track_key = self.media.track_cache_key();
        if track_key != self.karaoke_track_key {
            self.karaoke_track_key = track_key;
            self.karaoke_line_idx = None;
            self.karaoke_tracker.clear();
            self.lyric_scroll_y = 0.0;
            self.lyric_scroll_target_y = 0.0;
            self.lyric_manual_scroll_until = None;
            self.animator.set_resume_scroll_visible(false);
        }

        let Some(idx) = active_lyric_idx else {
            self.karaoke_line_idx = None;
            self.karaoke_tracker.clear();
            return 0.0;
        };
        let Some(line) = self.media.lyrics.lines.get(idx) else {
            return 0.0;
        };

        // Explicit word-level timings (from Spicetify syllable/word sync or enhanced LRC) take priority.
        if !line.words.is_empty() {
            return compute_words_line_progress(&line.words, pos_ms);
        }

        if self.karaoke_line_idx != Some(idx) {
            self.karaoke_line_idx = Some(idx);
            let word_count = line.text.split_whitespace().count().max(1);
            let syllables = estimate_syllable_count(&line.text).max(1);
            let end_opt = if line.end_time_ms > line.start_time_ms {
                Some(line.end_time_ms as i64)
            } else {
                None
            };
            self.karaoke_tracker.reset(
                line.start_time_ms as i64,
                end_opt,
                word_count,
                syllables,
                pos_ms as i64,
            );
        }

        let vm = VocalFrameMetrics::new(
            self.media.vocal_activity as f64,
            self.media.vocal_onset as f64,
            self.media.vocal_ratio as f64,
            self.media.has_recent_audio,
        );
        self.karaoke_tracker
            .update(pos_ms as i64, self.media.is_playing(), vm)
            .clamp(0.0, 1.0) as f32
    }

    fn render_and_present(&mut self) {
        if self.hwnd.is_null() {
            return;
        }

        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.001, 0.05);
        self.last_frame = now;

        // Keep header badge wide enough for "{sync_source} · {lyrics_provider}"
        let badge_txt = format_header_badge(&self.media);
        let badge_w_dip = ((badge_txt.chars().count() as f32) * 5.6 + 14.0).clamp(44.0, 118.0);
        self.animator.set_badge_width_dip(badge_w_dip);

        let manual_active = self.is_manual_scroll_active();
        self.animator.set_resume_scroll_visible(manual_active);

        let has_lyrics = self.cfg.show_lyrics && !self.media.lyrics.is_empty();
        let is_playing = self.media.is_playing();
        let layout = self
            .animator
            .step(dt, &self.anchor, &self.cfg, has_lyrics, is_playing);

        if !self.cfg.enabled || (layout.visibility_alpha <= 0.01 && !self.animator.is_animating()) {
            self.last_layout = Some(layout);
            self.hide_window();
            self.sync_timers();
            return;
        }

        let need_new_surface = self
            .surface
            .as_ref()
            .map(|s| s.width != layout.canvas_w || s.height != layout.canvas_h)
            .unwrap_or(true);
        if need_new_surface {
            self.surface = IslandSurface::new(layout.canvas_w, layout.canvas_h);
        }

        let pos_ms = self.effective_position_ms();
        let active_lyric_idx = self.media.lyrics.active_index(pos_ms);
        let active_lyric_progress = self.compute_karaoke_progress(pos_ms, active_lyric_idx);

        // Compute dynamic scrollable lyrics layout & smooth lerp when auto-following.
        let scroll_layout = if has_lyrics && layout.lyrics_box_rect.h > 8.0 {
            compute_lyric_rows(
                &self.media.lyrics.lines,
                active_lyric_idx,
                layout.lyrics_box_rect.w,
                layout.lyrics_box_rect.h,
                self.cfg.translate_lyrics,
                self.anchor.dpi_scale,
            )
        } else {
            LyricsScrollLayout::default()
        };

        if !manual_active {
            self.lyric_scroll_target_y = scroll_layout.active_target_scroll_y;
            let diff = self.lyric_scroll_target_y - self.lyric_scroll_y;
            if diff.abs() < 0.6 {
                self.lyric_scroll_y = self.lyric_scroll_target_y;
            } else {
                let k = 1.0 - (1.0 - 0.16_f32).powf(dt / 0.016);
                self.lyric_scroll_y += diff * k.clamp(0.05, 0.85);
            }
        } else {
            self.lyric_scroll_y = self.lyric_scroll_y.clamp(0.0, scroll_layout.max_scroll);
            self.lyric_scroll_target_y = self.lyric_scroll_y;
        }
        self.lyric_scroll_y = self.lyric_scroll_y.clamp(0.0, scroll_layout.max_scroll);

        // Reflect optimistic seek position during scrub so slider tracks thumb smoothly
        let mut render_media = self.media.clone();
        if self.optimistic_seek.is_some() {
            render_media.position_ms = pos_ms;
            render_media.updated_at_ms = now_monotonic_ms();
        }
        render_media.vocal_progress = active_lyric_progress;

        let (win_x, win_y) = if let Some((dx, dy)) = self.drag_override_pos {
            (dx.round() as i32, dy.round() as i32)
        } else {
            (
                layout.screen_x.round() as i32,
                layout.screen_y.round() as i32,
            )
        };

        let show_resume_pill = manual_active && has_lyrics && layout.lyrics_box_rect.h > 24.0;
        let use_dynamic_pills = has_lyrics && !scroll_layout.rows.is_empty();

        if let Some(surface) = self.surface.as_mut() {
            let w = surface.width;
            let h = surface.height;
            let pixels = surface.pixels_mut();
            render_island_frame_v2(
                pixels,
                w,
                h,
                &layout,
                &render_media,
                &self.palette,
                self.anchor.dpi_scale,
                self.animator.eq_phase(),
                active_lyric_idx,
                active_lyric_progress,
                self.cfg.translate_lyrics,
                false, // draw resume pill AFTER scrolled lyrics text so it floats cleanly on top!
                !use_dynamic_pills,
            );
            Self::draw_text_overlays(
                &self.text,
                &render_media,
                &self.cfg,
                &self.palette,
                self.anchor.dpi_scale,
                pixels,
                w,
                h,
                &layout,
                pos_ms,
                active_lyric_idx,
                active_lyric_progress,
                &scroll_layout,
                self.lyric_scroll_y,
                self.hovered_lyric_idx,
                false,
            );
            if show_resume_pill {
                let vis = layout.visibility_alpha.clamp(0.0, 1.0);
                let content_alpha = ((layout.expand_t - 0.25) / 0.75).clamp(0.0, 1.0) * vis;
                if content_alpha > 0.03 {
                    crate::island_renderer::draw_resume_scroll_pill(
                        pixels,
                        w,
                        h,
                        layout.resume_scroll_rect,
                        layout.hovered_zone == IslandHitZone::ResumeAutoScroll,
                        self.palette.is_dark,
                        content_alpha,
                        self.anchor.dpi_scale.max(0.75),
                    );
                    let pill_fg = if self.palette.is_dark {
                        scale_argb_alpha(0xF0FF_FFFF, content_alpha)
                    } else {
                        scale_argb_alpha(0xF014_1E2E, content_alpha)
                    };
                    self.text.draw_widget_text(
                        pixels,
                        w,
                        h,
                        "↓ Về câu đang phát",
                        layout.resume_scroll_rect,
                        (10.5 * self.anchor.dpi_scale.max(0.75)).clamp(8.5, 15.0),
                        true,
                        pill_fg,
                        0,
                    );
                }
            }
            surface.present(self.hwnd, win_x, win_y);
            self.presented_x = win_x;
            self.presented_y = win_y;
        }

        if !self.window_shown {
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
            self.window_shown = true;
        }

        self.last_lyrics_scroll = scroll_layout;
        self.last_layout = Some(layout);
        self.sync_timers();
    }

    fn contains_screen_point(&self, screen_pt: POINT) -> bool {
        if !self.window_shown || !self.cfg.enabled {
            return false;
        }
        let Some(layout) = &self.last_layout else {
            return false;
        };
        let dpi = self.anchor.dpi_scale.max(0.75);
        let pad = 10.0 * dpi;
        let lx = (screen_pt.x - self.presented_x) as f32;
        let ly = (screen_pt.y - self.presented_y) as f32;
        let padded = RectF::new(
            layout.shell_rect.x - pad,
            layout.shell_rect.y - pad,
            layout.shell_rect.w + pad * 2.0,
            layout.shell_rect.h + pad * 2.0,
        );
        padded.contains(lx, ly)
    }

    fn apply_seek_at_local_x(&mut self, lx: f32, force_send: bool) {
        let Some(ratio) = self.last_layout.as_ref().map(|l| l.seek_ratio_at(lx)) else {
            return;
        };
        let permille = (ratio.clamp(0.0, 1.0) * 1000.0).round() as i32;
        self.optimistic_seek = Some((ratio.clamp(0.0, 1.0), Instant::now()));
        let should_send = force_send
            || self
                .last_sent_seek_permille
                .map(|p| (p - permille).abs() >= 4)
                .unwrap_or(true);
        if should_send {
            self.last_sent_seek_permille = Some(permille);
            self.post_cmd(ISLAND_CMD_MEDIA_SEEK_PERMILLE, permille as isize);
        }
        self.render_and_present();
    }

    fn apply_volume_at_local_x(&mut self, lx: f32, force_send: bool) {
        let Some(ratio) = self.last_layout.as_ref().map(|l| l.volume_ratio_at(lx)) else {
            return;
        };
        let pct = (ratio.clamp(0.0, 1.0) * 100.0).round() as i32;
        self.media.volume = (pct as f32 / 100.0).clamp(0.0, 1.0);
        if pct > 0 {
            self.media.is_muted = false;
        }
        let should_send = force_send
            || self
                .last_sent_vol_pct
                .map(|p| (p - pct).abs() >= 1)
                .unwrap_or(true);
        if should_send {
            self.last_sent_vol_pct = Some(pct);
            self.post_cmd(ISLAND_CMD_MEDIA_SET_VOL_PCT, pct as isize);
        }
        self.render_and_present();
    }

    fn dispatch_lyric_index_seek(&mut self, target_idx: usize) {
        if self.media.lyrics.is_empty() || !self.media.lyrics.is_synced() || self.media.duration_ms == 0
        {
            return;
        }
        let Some(line) = self.media.lyrics.lines.get(target_idx) else {
            return;
        };
        let ratio = (line.start_time_ms as f64 / self.media.duration_ms.max(1) as f64)
            .clamp(0.0, 1.0) as f32;
        let permille = (ratio * 1000.0).round().clamp(0.0, 1000.0) as isize;
        self.optimistic_seek = Some((ratio, Instant::now()));
        self.resume_auto_scroll();
        self.post_cmd(ISLAND_CMD_MEDIA_SEEK_PERMILLE, permille);
        self.render_and_present();
    }

    fn dispatch_button_zone(&mut self, zone: IslandHitZone) {
        match zone {
            IslandHitZone::TogglePlacement => {
                self.cfg.placement = match self.cfg.placement {
                    MediaIslandPlacement::TopCenter => MediaIslandPlacement::DockAdjacent,
                    MediaIslandPlacement::DockAdjacent => MediaIslandPlacement::TopCenter,
                };
                self.post_cmd(ISLAND_CMD_TOGGLE_PLACEMENT, 0);
                self.evaluate_smart_visibility();
                self.render_and_present();
            }
            IslandHitZone::ToggleExpand => {
                let next = !self.animator.is_expanded();
                self.animator.set_expanded(next);
                self.render_and_present();
            }
            IslandHitZone::Like => {
                self.media.is_liked = !self.media.is_liked;
                self.post_cmd(ISLAND_CMD_MEDIA_LIKE, 0);
                self.render_and_present();
            }
            IslandHitZone::TranslateToggle => {
                self.cfg.translate_lyrics = !self.cfg.translate_lyrics;
                self.post_cmd(ISLAND_CMD_TOGGLE_TRANSLATE, 0);
                self.render_and_present();
            }
            IslandHitZone::ResumeAutoScroll => {
                self.resume_auto_scroll();
                self.render_and_present();
            }
            IslandHitZone::Shuffle => {
                self.media.is_shuffle = !self.media.is_shuffle;
                self.post_cmd(ISLAND_CMD_MEDIA_SHUFFLE, 0);
                self.render_and_present();
            }
            IslandHitZone::Prev => {
                self.post_cmd(ISLAND_CMD_MEDIA_PREV, 0);
            }
            IslandHitZone::PlayPause => {
                self.post_cmd(ISLAND_CMD_MEDIA_PLAY_PAUSE, 0);
            }
            IslandHitZone::Next => {
                self.post_cmd(ISLAND_CMD_MEDIA_NEXT, 0);
            }
            IslandHitZone::Repeat => {
                self.post_cmd(ISLAND_CMD_MEDIA_REPEAT, 0);
            }
            IslandHitZone::VolumeDown => {
                self.post_cmd(ISLAND_CMD_MEDIA_VOL_DELTA, -8);
            }
            IslandHitZone::VolumeUp => {
                self.post_cmd(ISLAND_CMD_MEDIA_VOL_DELTA, 8);
            }
            IslandHitZone::VolumeMute => {
                self.media.is_muted = !self.media.is_muted;
                self.post_cmd(ISLAND_CMD_MEDIA_MUTE, 0);
                self.render_and_present();
            }
            _ => {}
        }
    }

    fn handle_lbutton_down(&mut self, lx: f32, ly: f32) -> bool {
        let Some(zone) = self.last_layout.as_ref().map(|l| l.hit_test(lx, ly)) else {
            return false;
        };
        match zone {
            IslandHitZone::None => false,
            IslandHitZone::SeekBar => {
                self.cancel_single_click_timer();
                self.interaction = PointerInteraction::ScrubbingSeek;
                self.last_sent_seek_permille = None;
                self.apply_seek_at_local_x(lx, true);
                true
            }
            IslandHitZone::VolumeTrack => {
                self.cancel_single_click_timer();
                self.interaction = PointerInteraction::DraggingVolume;
                self.last_sent_vol_pct = None;
                self.apply_volume_at_local_x(lx, true);
                true
            }
            IslandHitZone::VolumeDown => {
                self.cancel_single_click_timer();
                self.interaction = PointerInteraction::HoldingVolumeButton(-1);
                self.post_cmd(ISLAND_CMD_MEDIA_VOL_DELTA, -8);
                self.start_vol_repeat_timer(-1);
                true
            }
            IslandHitZone::VolumeUp => {
                self.cancel_single_click_timer();
                self.interaction = PointerInteraction::HoldingVolumeButton(1);
                self.post_cmd(ISLAND_CMD_MEDIA_VOL_DELTA, 8);
                self.start_vol_repeat_timer(1);
                true
            }
            IslandHitZone::LyricsViewport | IslandHitZone::LyricLine(_) => {
                self.cancel_single_click_timer();
                let mut pt = POINT { x: 0, y: 0 };
                unsafe {
                    GetCursorPos(&mut pt);
                }
                let clicked_idx = self.hit_test_lyric_row_index(lx, ly);
                self.interaction = PointerInteraction::PendingLyricPress {
                    press_x: pt.x,
                    press_y: pt.y,
                    start_scroll_y: self.lyric_scroll_y,
                    clicked_idx,
                };
                true
            }
            IslandHitZone::ShellBody | IslandHitZone::AlbumArt => {
                let mut pt = POINT { x: 0, y: 0 };
                unsafe {
                    GetCursorPos(&mut pt);
                }
                self.interaction = PointerInteraction::PendingClickOrDrag {
                    press_x: pt.x,
                    press_y: pt.y,
                    start_win_x: self.presented_x as f32,
                    start_win_y: self.presented_y as f32,
                };
                true
            }
            other_btn => {
                self.cancel_single_click_timer();
                self.interaction = PointerInteraction::PressedButton(other_btn);
                true
            }
        }
    }

    /// Returns `(need_release_capture, need_set_capture)` so `island_wnd_proc` invokes
    /// `ReleaseCapture` / `SetCapture` strictly outside any live `&mut IslandState` borrow.
    fn handle_lbutton_dblclk(&mut self, lx: f32, ly: f32) -> (bool, bool) {
        let Some(zone) = self.last_layout.as_ref().map(|l| l.hit_test(lx, ly)) else {
            return (false, false);
        };
        if matches!(zone, IslandHitZone::ShellBody | IslandHitZone::AlbumArt) {
            self.cancel_single_click_timer();
            self.stop_vol_repeat_timer();
            let had_capture = self.interaction != PointerInteraction::None;
            self.interaction = PointerInteraction::None;
            self.drag_override_pos = None;
            self.ignore_next_lbuttonup = true;
            self.post_cmd(ISLAND_CMD_FOCUS_SPOTIFY, 0);
            (had_capture, false)
        } else {
            // Treat rapid clicks on Next/Prev/Volume/Seek/etc. as normal presses
            let need_capture = self.handle_lbutton_down(lx, ly);
            (false, need_capture)
        }
    }

    fn handle_mouse_move(&mut self, lx: f32, ly: f32) {
        if !self.tracking_mouse && !self.hwnd.is_null() {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                TrackMouseEvent(&mut tme);
            }
            self.tracking_mouse = true;
        }

        match self.interaction {
            PointerInteraction::ScrubbingSeek => {
                self.apply_seek_at_local_x(lx, false);
                return;
            }
            PointerInteraction::DraggingVolume => {
                self.apply_volume_at_local_x(lx, false);
                return;
            }
            PointerInteraction::HoldingVolumeButton(_) => {
                return;
            }
            PointerInteraction::PendingLyricPress {
                press_x,
                press_y,
                start_scroll_y,
                ..
            } => {
                let mut cur = POINT { x: 0, y: 0 };
                unsafe {
                    GetCursorPos(&mut cur);
                }
                let dx = (cur.x - press_x) as f32;
                let dy = (cur.y - press_y) as f32;
                let threshold = LYRIC_DRAG_THRESHOLD_DIP * self.anchor.dpi_scale.max(0.75);
                if dx.abs() > threshold || dy.abs() > threshold {
                    self.interaction = PointerInteraction::DraggingLyrics {
                        press_y,
                        start_scroll_y,
                    };
                    self.notify_manual_scroll();
                    self.lyric_scroll_y = (start_scroll_y - dy)
                        .clamp(0.0, self.last_lyrics_scroll.max_scroll);
                    self.lyric_scroll_target_y = self.lyric_scroll_y;
                    self.render_and_present();
                }
                return;
            }
            PointerInteraction::DraggingLyrics {
                press_y,
                start_scroll_y,
            } => {
                let mut cur = POINT { x: 0, y: 0 };
                unsafe {
                    GetCursorPos(&mut cur);
                }
                let dy = (cur.y - press_y) as f32;
                self.notify_manual_scroll();
                self.lyric_scroll_y = (start_scroll_y - dy)
                    .clamp(0.0, self.last_lyrics_scroll.max_scroll);
                self.lyric_scroll_target_y = self.lyric_scroll_y;
                self.render_and_present();
                return;
            }
            PointerInteraction::PendingClickOrDrag {
                press_x,
                press_y,
                start_win_x,
                start_win_y,
            } => {
                let mut cur = POINT { x: 0, y: 0 };
                unsafe {
                    GetCursorPos(&mut cur);
                }
                let dx = (cur.x - press_x) as f32;
                let dy = (cur.y - press_y) as f32;
                let threshold = 8.0 * self.anchor.dpi_scale.max(0.75);
                if dx.hypot(dy) >= threshold {
                    self.cancel_single_click_timer();
                    self.interaction = PointerInteraction::DraggingWindow {
                        press_x,
                        press_y,
                        start_win_x,
                        start_win_y,
                    };
                    self.update_drag_position(start_win_x + dx, start_win_y + dy);
                }
                return;
            }
            PointerInteraction::DraggingWindow {
                press_x,
                press_y,
                start_win_x,
                start_win_y,
            } => {
                let mut cur = POINT { x: 0, y: 0 };
                unsafe {
                    GetCursorPos(&mut cur);
                }
                let dx = (cur.x - press_x) as f32;
                let dy = (cur.y - press_y) as f32;
                self.update_drag_position(start_win_x + dx, start_win_y + dy);
                return;
            }
            PointerInteraction::PressedButton(_) | PointerInteraction::None => {}
        }

        let next_zone = self
            .last_layout
            .as_ref()
            .map(|l| l.hit_test(lx, ly))
            .unwrap_or(IslandHitZone::None);
        let prev_zone = self
            .last_layout
            .as_ref()
            .map(|l| l.hovered_zone)
            .unwrap_or(IslandHitZone::None);

        let next_lyric_hover = if matches!(
            next_zone,
            IslandHitZone::LyricsViewport | IslandHitZone::LyricLine(_)
        ) {
            self.hit_test_lyric_row_index(lx, ly)
        } else {
            None
        };
        let prev_lyric_hover = self.hovered_lyric_idx;
        self.hovered_lyric_idx = next_lyric_hover;

        self.animator.set_hovered(next_zone != IslandHitZone::None);
        self.animator.set_hovered_zone(next_zone);

        if next_zone != prev_zone || next_lyric_hover != prev_lyric_hover {
            self.render_and_present();
        }
    }

    fn update_drag_position(&mut self, raw_x: f32, raw_y: f32) {
        let (cw, ch) = self
            .last_layout
            .as_ref()
            .map(|l| (l.canvas_w as f32, l.canvas_h as f32))
            .unwrap_or((220.0, 64.0));
        let min_x = self.anchor.mon_left as f32;
        let max_x = (self.anchor.mon_right as f32 - cw).max(min_x);
        let min_y = self.anchor.mon_top as f32;
        let max_y = (self.anchor.mon_bottom as f32 - ch).max(min_y);
        self.drag_override_pos = Some((raw_x.clamp(min_x, max_x), raw_y.clamp(min_y, max_y)));
        self.render_and_present();
    }

    /// Extracts drag/capture state BEFORE calling `ReleaseCapture()` (which synchronously
    /// dispatches `WM_CAPTURECHANGED`). Returns `(ignored, prev_interaction, drag_pos)`.
    fn begin_lbutton_up(&mut self) -> (bool, PointerInteraction, Option<(f32, f32)>) {
        self.stop_vol_repeat_timer();
        if self.ignore_next_lbuttonup {
            self.ignore_next_lbuttonup = false;
            self.interaction = PointerInteraction::None;
            self.drag_override_pos = None;
            return (true, PointerInteraction::None, None);
        }
        let prev = std::mem::replace(&mut self.interaction, PointerInteraction::None);
        let drag_pos = self.drag_override_pos.take();
        (false, prev, drag_pos)
    }

    fn finish_lbutton_up(
        &mut self,
        prev: PointerInteraction,
        drag_pos: Option<(f32, f32)>,
        lx: f32,
        ly: f32,
    ) {
        match prev {
            PointerInteraction::None
            | PointerInteraction::HoldingVolumeButton(_)
            | PointerInteraction::DraggingLyrics { .. } => {}
            PointerInteraction::PendingLyricPress { clicked_idx, .. } => {
                if let Some(idx) = clicked_idx {
                    self.dispatch_lyric_index_seek(idx);
                }
            }
            PointerInteraction::ScrubbingSeek => {
                self.apply_seek_at_local_x(lx, true);
                self.last_sent_seek_permille = None;
            }
            PointerInteraction::DraggingVolume => {
                self.apply_volume_at_local_x(lx, true);
                self.last_sent_vol_pct = None;
            }
            PointerInteraction::DraggingWindow { .. } => {
                let (cur_x, cur_y) =
                    drag_pos.unwrap_or((self.presented_x as f32, self.presented_y as f32));
                let (shell_x, shell_y, drop_cx, drop_cy) = if let Some(layout) = &self.last_layout {
                    (
                        cur_x + layout.shell_rect.x,
                        cur_y + layout.shell_rect.y,
                        cur_x + layout.shell_rect.center_x(),
                        cur_y + layout.shell_rect.center_y(),
                    )
                } else {
                    (cur_x, cur_y, cur_x + 100.0, cur_y + 24.0)
                };
                // Seed animator shell origin at drop point so glide animates smoothly to snapped target.
                self.animator.set_shell_origin(shell_x, shell_y);
                let (new_place, new_side) =
                    self.animator
                        .snap_from_drag(drop_cx, drop_cy, &self.anchor);
                self.cfg.placement = new_place;
                self.cfg.dock_side = new_side;
                let cmd = match (new_place, new_side) {
                    (MediaIslandPlacement::TopCenter, _) => ISLAND_CMD_SET_TOP,
                    (MediaIslandPlacement::DockAdjacent, MediaIslandSide::Right) => {
                        ISLAND_CMD_SET_DOCK_RIGHT
                    }
                    (MediaIslandPlacement::DockAdjacent, MediaIslandSide::Left) => {
                        ISLAND_CMD_SET_DOCK_LEFT
                    }
                };
                self.post_cmd(cmd, 0);
                self.evaluate_smart_visibility();
                self.render_and_present();
            }
            PointerInteraction::PendingClickOrDrag { .. } => {
                self.cancel_single_click_timer();
                self.single_click_pending = true;
                if !self.hwnd.is_null() {
                    unsafe {
                        SetTimer(self.hwnd, TIMER_ISLAND_SINGLE_CLICK, 220, None);
                    }
                }
            }
            PointerInteraction::PressedButton(pressed_zone) => {
                let cur_zone = self
                    .last_layout
                    .as_ref()
                    .map(|l| l.hit_test(lx, ly))
                    .unwrap_or(IslandHitZone::None);
                if cur_zone == pressed_zone {
                    self.dispatch_button_zone(pressed_zone);
                }
            }
        }
    }

    fn handle_mouse_leave(&mut self) {
        self.tracking_mouse = false;
        if !matches!(
            self.interaction,
            PointerInteraction::DraggingWindow { .. }
                | PointerInteraction::ScrubbingSeek
                | PointerInteraction::DraggingVolume
                | PointerInteraction::DraggingLyrics { .. }
                | PointerInteraction::HoldingVolumeButton(_)
        ) {
            self.hovered_lyric_idx = None;
            self.animator.set_hovered(false);
            self.animator.set_hovered_zone(IslandHitZone::None);
            self.render_and_present();
        }
    }

    fn handle_mouse_wheel(&mut self, wheel_delta: i16, screen_x: i32, screen_y: i32) {
        if wheel_delta == 0 {
            return;
        }
        let lx = (screen_x - self.presented_x) as f32;
        let ly = (screen_y - self.presented_y) as f32;
        let over_lyrics = self
            .last_layout
            .as_ref()
            .map(|l| l.is_over_lyrics(lx, ly))
            .unwrap_or(false)
            && !self.media.lyrics.is_empty();

        if over_lyrics {
            let dpi = self.anchor.dpi_scale.max(0.75);
            let step = LYRIC_WHEEL_STEP_DIP * dpi;
            let delta = if wheel_delta > 0 { -step } else { step };
            self.notify_manual_scroll();
            self.lyric_scroll_y = (self.lyric_scroll_y + delta)
                .clamp(0.0, self.last_lyrics_scroll.max_scroll);
            self.lyric_scroll_target_y = self.lyric_scroll_y;
            self.render_and_present();
            return;
        }

        let steps = (wheel_delta as i32) / 120;
        let delta_pct = if steps != 0 {
            steps * 5
        } else if wheel_delta > 0 {
            5
        } else {
            -5
        };
        self.post_cmd(ISLAND_CMD_MEDIA_VOL_DELTA, delta_pct as isize);
    }
}

unsafe extern "system" fn island_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        let state_ptr = cs.lpCreateParams as *mut IslandState;
        if !state_ptr.is_null() {
            (*state_ptr).hwnd = hwnd;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut IslandState;
    if state_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    match msg {
        WM_NCHITTEST => {
            let state = &*state_ptr;
            let sx = lo_i16(lparam);
            let sy = hi_i16(lparam);
            let lx = (sx - state.presented_x) as f32;
            let ly = (sy - state.presented_y) as f32;
            if let Some(layout) = &state.last_layout {
                if layout.hit_test(lx, ly) != IslandHitZone::None {
                    return HTCLIENT as LRESULT;
                }
            }
            HTTRANSPARENT as LRESULT
        }
        WM_MOUSEMOVE => {
            let lx = lo_i16(lparam) as f32;
            let ly = hi_i16(lparam) as f32;
            (&mut *state_ptr).handle_mouse_move(lx, ly);
            0
        }
        WM_MOUSELEAVE => {
            (&mut *state_ptr).handle_mouse_leave();
            0
        }
        WM_LBUTTONDOWN => {
            let lx = lo_i16(lparam) as f32;
            let ly = hi_i16(lparam) as f32;
            let need_capture = (&mut *state_ptr).handle_lbutton_down(lx, ly);
            if need_capture {
                SetCapture(hwnd);
            }
            0
        }
        WM_LBUTTONDBLCLK => {
            let lx = lo_i16(lparam) as f32;
            let ly = hi_i16(lparam) as f32;
            let (need_release, need_capture) = (&mut *state_ptr).handle_lbutton_dblclk(lx, ly);
            if need_release {
                ReleaseCapture();
            } else if need_capture {
                SetCapture(hwnd);
            }
            0
        }
        WM_LBUTTONUP => {
            let lx = lo_i16(lparam) as f32;
            let ly = hi_i16(lparam) as f32;
            let (ignored, prev, drag_pos) = (&mut *state_ptr).begin_lbutton_up();
            if !ignored && prev != PointerInteraction::None {
                // ReleaseCapture synchronously dispatches WM_CAPTURECHANGED; no &mut IslandState is live here.
                ReleaseCapture();
            }
            if !ignored {
                let current_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut IslandState;
                if !current_ptr.is_null() {
                    (&mut *current_ptr).finish_lbutton_up(prev, drag_pos, lx, ly);
                }
            }
            0
        }
        WM_CAPTURECHANGED => {
            let state = &mut *state_ptr;
            state.stop_vol_repeat_timer();
            state.interaction = PointerInteraction::None;
            if state.drag_override_pos.take().is_some() {
                state.render_and_present();
            }
            0
        }
        WM_RBUTTONUP => {
            let state = &mut *state_ptr;
            state.cancel_single_click_timer();
            state.stop_vol_repeat_timer();
            state.post_cmd(ISLAND_CMD_OPEN_CONTEXT_MENU, 0);
            0
        }
        WM_MOUSEWHEEL => {
            let wheel_delta = ((wparam >> 16) & 0xFFFF) as i16;
            let sx = lo_i16(lparam);
            let sy = hi_i16(lparam);
            (&mut *state_ptr).handle_mouse_wheel(wheel_delta, sx, sy);
            0
        }
        WM_TIMER => {
            let state = &mut *state_ptr;
            match wparam {
                TIMER_ISLAND_ANIM | TIMER_ISLAND_PLAY_TICK => {
                    state.evaluate_smart_visibility();
                    state.render_and_present();
                }
                TIMER_ISLAND_SINGLE_CLICK => {
                    state.cancel_single_click_timer();
                    let next = !state.animator.is_expanded();
                    state.animator.set_expanded(next);
                    state.render_and_present();
                }
                TIMER_ISLAND_PEEK | TIMER_ISLAND_AUTO_SHOW => {
                    state.evaluate_smart_visibility();
                    state.render_and_present();
                }
                TIMER_ISLAND_VOL_REPEAT => {
                    if state.vol_repeat_dir != 0 {
                        state.vol_repeat_ticks = state.vol_repeat_ticks.saturating_add(1);
                        // Skip tick 1 (~260ms initial delay), then ±5% per 130ms
                        if state.vol_repeat_ticks >= 2 {
                            state.post_cmd(
                                ISLAND_CMD_MEDIA_VOL_DELTA,
                                (state.vol_repeat_dir * 5) as isize,
                            );
                        }
                    } else {
                        state.stop_vol_repeat_timer();
                    }
                }
                _ => {}
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub struct MediaIslandWindow {
    state: Box<IslandState>,
}

impl MediaIslandWindow {
    pub fn new(
        dock_hwnd: HWND,
        anchor: IslandDockAnchor,
        cfg: MediaIslandConfig,
        palette: ThemePalette,
    ) -> Self {
        unsafe {
            let hinstance = GetModuleHandleW(null());
            REGISTER_ISLAND_CLASS.call_once(|| {
                let cls_name = to_wide("FloatDockMediaIslandClass");
                let wc = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    style: CS_DBLCLKS,
                    lpfnWndProc: Some(island_wnd_proc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: hinstance,
                    hIcon: null_mut(),
                    hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                    hbrBackground: null_mut(),
                    lpszMenuName: null(),
                    lpszClassName: cls_name.as_ptr(),
                    hIconSm: null_mut(),
                };
                let _ = RegisterClassExW(&wc);
            });

            let mut state = Box::new(IslandState {
                hwnd: null_mut(),
                dock_hwnd,
                anchor,
                cfg,
                palette,
                media: MediaSnapshot::default(),
                animator: IslandAnimator::new(),
                last_layout: None,
                surface: None,
                text: GdiPlusText::new(),
                last_frame: Instant::now(),
                window_shown: false,
                tracking_mouse: false,
                anim_timer_active: false,
                play_timer_active: false,
                peek_timer_active: false,
                vol_repeat_timer_active: false,
                vol_repeat_dir: 0,
                vol_repeat_ticks: 0,
                auto_show_timer_active: false,
                last_spotify_seen: Some(Instant::now()),
                single_click_pending: false,
                ignore_next_lbuttonup: false,
                fullscreen_tucked: false,
                fullscreen_peek_until: None,
                interaction: PointerInteraction::None,
                drag_override_pos: None,
                last_sent_seek_permille: None,
                last_sent_vol_pct: None,
                optimistic_seek: None,
                karaoke_tracker: VocalKaraokeTracker::new(),
                karaoke_track_key: String::new(),
                karaoke_line_idx: None,
                lyric_scroll_y: 0.0,
                lyric_scroll_target_y: 0.0,
                lyric_manual_scroll_until: None,
                last_lyrics_scroll: LyricsScrollLayout::default(),
                hovered_lyric_idx: None,
                presented_x: 0,
                presented_y: 0,
            });

            let cls_name = to_wide("FloatDockMediaIslandClass");
            let title = to_wide("FloatDockMediaIsland");
            let raw_ptr: *mut IslandState = &mut *state;
            let _ = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                cls_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                hinstance,
                raw_ptr as *const c_void,
            );

            state.evaluate_smart_visibility();
            state.render_and_present();

            Self { state }
        }
    }

    pub fn sync_anchor(&mut self, anchor: IslandDockAnchor) {
        let prev = self.state.anchor;
        let changed = prev.mon_left != anchor.mon_left
            || prev.mon_top != anchor.mon_top
            || prev.mon_right != anchor.mon_right
            || prev.mon_bottom != anchor.mon_bottom
            || prev.work_top != anchor.work_top
            || prev.work_bottom != anchor.work_bottom
            || (prev.dpi_scale - anchor.dpi_scale).abs() > 0.005
            || (prev.dock_pill_screen_x - anchor.dock_pill_screen_x).abs() > 0.25
            || (prev.dock_pill_screen_y - anchor.dock_pill_screen_y).abs() > 0.25
            || (prev.dock_pill_w - anchor.dock_pill_w).abs() > 0.25
            || (prev.dock_pill_h - anchor.dock_pill_h).abs() > 0.25
            || (prev.dock_hide_offset_y - anchor.dock_hide_offset_y).abs() > 0.25
            || (prev.dock_corner_radius - anchor.dock_corner_radius).abs() > 0.25;
        let prev_tucked = self.state.fullscreen_tucked;
        let prev_shown = self.state.window_shown;
        self.state.anchor = anchor;
        self.state.evaluate_smart_visibility();
        if changed
            || prev_tucked != self.state.fullscreen_tucked
            || (self.state.cfg.enabled && !prev_shown)
            || self.state.animator.is_animating()
        {
            self.state.render_and_present();
        }
    }

    pub fn sync_config(&mut self, cfg: MediaIslandConfig) {
        self.state.cfg = cfg;
        self.state.evaluate_smart_visibility();
        self.state.render_and_present();
    }

    pub fn sync_palette(&mut self, palette: ThemePalette) {
        self.state.palette = palette;
        self.state.render_and_present();
    }

    pub fn sync_media(&mut self, media: MediaSnapshot) {
        self.state.media = media;
        self.state.evaluate_smart_visibility();
        self.state.render_and_present();
    }

    pub fn contains_cursor(&self, screen_pt: POINT) -> bool {
        self.state.contains_screen_point(screen_pt)
    }

    pub fn destroy(&mut self) {
        self.state.kill_all_timers();
        self.state.hide_window();
        let hwnd = self.state.hwnd;
        if !hwnd.is_null() {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                if IsWindow(hwnd) != 0 {
                    DestroyWindow(hwnd);
                }
            }
            self.state.hwnd = null_mut();
        }
    }
}

impl Drop for MediaIslandWindow {
    fn drop(&mut self) {
        self.destroy();
    }
}
