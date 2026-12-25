use crate::layout::{compute_preview_popup_layout, fit_aspect_rect, PreviewPopupLayout, RectF};
use crate::model::IconImage;
use crate::renderer::{render_preview_popup_surface, ThemePalette};
use crate::win32::dpi::MonitorInfo;
use crate::win32::text::GdiPlusText;
use crate::win32::windows::{
    active_foreground_hwnd, close_single_window, focus_specific_window, is_window_cloaked,
    WM_APP_REFRESH_WINDOWS,
};
use crate::win32::{to_wide, OwnedHbitmap, OwnedHdc, OwnedScreenDc};
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Once};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmSetWindowAttribute,
    DwmUnregisterThumbnail, DwmUpdateThumbnailProperties, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateRoundRectRgn, EndPaint, GetDC,
    InvalidateRect, SelectObject, SetWindowRgn, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, PAINTSTRUCT, SRCCOPY,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, IsIconic, IsWindow,
    LoadCursorW, PostMessageW, RegisterClassExW, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    CREATESTRUCTW, CS_DROPSHADOW, GWLP_USERDATA, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SW_HIDE, WM_ERASEBKGND, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE, WM_NCCREATE,
    WM_PAINT, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

static REGISTER_PREVIEW_CLASS: Once = Once::new();

fn lo_i16(lparam: isize) -> i32 {
    (lparam & 0xFFFF) as i16 as i32
}

fn hi_i16(lparam: isize) -> i32 {
    ((lparam >> 16) & 0xFFFF) as i16 as i32
}

struct PreviewBackbuffer {
    mem_dc: OwnedHdc,
    _bmp: OwnedHbitmap,
    old_obj: *mut c_void,
    bits: *mut u32,
    width: u32,
    height: u32,
}

impl PreviewBackbuffer {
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
            bmi.bmiHeader.biHeight = -(h as i32); // top-down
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
}

impl Drop for PreviewBackbuffer {
    fn drop(&mut self) {
        if !self.mem_dc.0.is_null() && !self.old_obj.is_null() {
            unsafe {
                SelectObject(self.mem_dc.0, self.old_obj);
            }
        }
    }
}

struct PreviewState {
    hwnd: HWND,
    dock_hwnd: HWND,
    visible: bool,
    app_key: String,
    windows: Vec<(isize, String)>,
    app_icon: Option<Arc<IconImage>>,
    palette: ThemePalette,
    dpi_scale: f32,
    anchor_screen_x: f32,
    anchor_screen_top_y: f32,
    mon_left: i32,
    mon_top: i32,
    mon_right: i32,
    layout: Option<PreviewPopupLayout>,
    hovered_card: Option<usize>,
    hovered_close: Option<usize>,
    tracking_mouse: bool,
    thumbnails: Vec<isize>,
    backbuffer: Option<PreviewBackbuffer>,
    text: GdiPlusText,
}

impl PreviewState {
    fn clear_thumbnails(&mut self) {
        for th in self.thumbnails.drain(..) {
            if th != 0 {
                unsafe {
                    let _ = DwmUnregisterThumbnail(th);
                }
            }
        }
    }

    fn hide(&mut self) {
        self.clear_thumbnails();
        self.visible = false;
        self.app_key.clear();
        self.windows.clear();
        self.hovered_card = None;
        self.hovered_close = None;
        self.tracking_mouse = false;
        self.layout = None;
        if !self.hwnd.is_null() {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    fn apply_window_shape(&self, width: u32, height: u32, corner_radius: f32) {
        if self.hwnd.is_null() {
            return;
        }
        unsafe {
            let pref: i32 = DWMWCP_ROUND;
            let hr = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &pref as *const _ as *const c_void,
                size_of::<i32>() as u32,
            );
            if hr < 0 {
                // Windows 10 fallback rounded window region
                let diam = (corner_radius * 2.0).round().max(8.0) as i32;
                let rgn = CreateRoundRectRgn(0, 0, width as i32 + 1, height as i32 + 1, diam, diam);
                if !rgn.is_null() {
                    let _ = SetWindowRgn(self.hwnd, rgn, 1);
                }
            }
        }
    }

    fn sync_dwm_thumbnails(&mut self) {
        self.clear_thumbnails();
        if self.hwnd.is_null() {
            return;
        }
        let Some(layout) = &self.layout else {
            return;
        };

        for card in &layout.cards {
            let src_hwnd = card.hwnd as HWND;
            if src_hwnd.is_null() || unsafe { IsWindow(src_hwnd) } == 0 {
                continue;
            }
            let is_min = unsafe { IsIconic(src_hwnd) } != 0;
            if is_min && is_window_cloaked(src_hwnd) {
                continue;
            }
            let mut thumb_id: isize = 0;
            let hr = unsafe { DwmRegisterThumbnail(self.hwnd, src_hwnd, &mut thumb_id) };
            if hr < 0 || thumb_id == 0 {
                continue;
            }

            let mut src_size = SIZE { cx: 0, cy: 0 };
            let _ = unsafe { DwmQueryThumbnailSourceSize(thumb_id, &mut src_size) };
            if is_min && (src_size.cx <= 0 || src_size.cy <= 0 || (src_size.cx <= 180 && src_size.cy <= 48)) {
                unsafe {
                    let _ = DwmUnregisterThumbnail(thumb_id);
                }
                continue;
            }

            let inset = (2.0 * self.dpi_scale).round();
            let inner_vp = RectF::new(
                card.thumb_rect.x + inset,
                card.thumb_rect.y + inset,
                (card.thumb_rect.w - inset * 2.0).max(16.0),
                (card.thumb_rect.h - inset * 2.0).max(16.0),
            );
            let (l, t, r, b) = fit_aspect_rect(inner_vp, src_size.cx, src_size.cy);
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION
                    | DWM_TNP_VISIBLE
                    | DWM_TNP_OPACITY
                    | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: RECT {
                    left: l,
                    top: t,
                    right: r,
                    bottom: b,
                },
                rcSource: RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
                opacity: 255,
                fVisible: 1,
                fSourceClientAreaOnly: 0,
            };
            unsafe {
                let _ = DwmUpdateThumbnailProperties(thumb_id, &props);
            }
            self.thumbnails.push(thumb_id);
        }
    }

    fn repaint_backbuffer(&mut self) {
        let Some(layout) = &self.layout else {
            return;
        };
        let need_new = self
            .backbuffer
            .as_ref()
            .map(|b| b.width != layout.width || b.height != layout.height)
            .unwrap_or(true);
        if need_new {
            self.backbuffer = PreviewBackbuffer::new(layout.width, layout.height);
        }
        let Some(bb) = self.backbuffer.as_mut() else {
            return;
        };
        let w = bb.width;
        let h = bb.height;
        let pixels = bb.pixels_mut();

        render_preview_popup_surface(
            pixels,
            layout,
            self.app_icon.as_deref(),
            self.hovered_card,
            self.hovered_close,
            &self.palette,
            self.dpi_scale,
        );

        let title_px = (12.0 * self.dpi_scale).clamp(10.0, 22.0);
        let caption_px = (10.5 * self.dpi_scale).clamp(9.0, 18.0);
        let title_col = if self.palette.is_dark {
            0xFFF3_F6FC
        } else {
            0xFF16_1C28
        };
        let muted_col = if self.palette.is_dark {
            0xFFA6_B4CC
        } else {
            0xFF5A_6882
        };

        for card in &layout.cards {
            let label = if card.index + 1 == layout.cards.len() && layout.overflow_count > 0 {
                format!("{} (+{})", card.title, layout.overflow_count)
            } else {
                card.title.clone()
            };
            self.text.draw_left_text(
                pixels,
                w,
                h,
                &label,
                card.title_rect,
                title_px,
                card.is_active || self.hovered_card == Some(card.index),
                title_col,
            );

            let hwnd_ptr = card.hwnd as HWND;
            if !hwnd_ptr.is_null() && unsafe { IsIconic(hwnd_ptr) } != 0 {
                let state_rect = RectF::new(
                    card.thumb_rect.x + 6.0,
                    card.thumb_rect.bottom() - (22.0 * self.dpi_scale),
                    (card.thumb_rect.w - 12.0).max(20.0),
                    18.0 * self.dpi_scale,
                );
                self.text.draw_widget_text(
                    pixels,
                    w,
                    h,
                    "Đang thu nhỏ",
                    state_rect,
                    caption_px,
                    false,
                    muted_col,
                    0,
                );
            }
        }
    }

    fn rebuild_and_present(&mut self) {
        if self.hwnd.is_null() {
            return;
        }
        let fg = active_foreground_hwnd();
        let Some(next_layout) = compute_preview_popup_layout(
            &self.windows,
            fg,
            self.anchor_screen_x,
            self.anchor_screen_top_y,
            self.mon_left,
            self.mon_top,
            self.mon_right,
            self.dpi_scale,
        ) else {
            self.hide();
            return;
        };

        let size_changed = self
            .layout
            .as_ref()
            .map(|old| old.width != next_layout.width || old.height != next_layout.height)
            .unwrap_or(true);

        let sx = next_layout.screen_x;
        let sy = next_layout.screen_y;
        let sw = next_layout.width;
        let sh = next_layout.height;
        let radius = next_layout.corner_radius;

        self.layout = Some(next_layout);
        self.repaint_backbuffer();

        if size_changed {
            self.apply_window_shape(sw, sh, radius);
        }

        unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                sx,
                sy,
                sw as i32,
                sh as i32,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(self.hwnd, null(), 0);
        }
        self.visible = true;
        self.sync_dwm_thumbnails();
    }

    fn close_card_at(&mut self, card_idx: usize) {
        let Some(target_hwnd) = self
            .layout
            .as_ref()
            .and_then(|l| l.cards.get(card_idx))
            .map(|c| c.hwnd)
        else {
            return;
        };
        close_single_window(target_hwnd);
        if !self.dock_hwnd.is_null() {
            unsafe {
                PostMessageW(self.dock_hwnd, WM_APP_REFRESH_WINDOWS, 0, 0);
            }
        }
        self.windows.retain(|(h, _)| *h != target_hwnd);
        self.hovered_card = None;
        self.hovered_close = None;
        if self.windows.is_empty() {
            self.hide();
        } else {
            self.rebuild_and_present();
        }
    }
}

unsafe extern "system" fn preview_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        let state_ptr = cs.lpCreateParams as *mut PreviewState;
        if !state_ptr.is_null() {
            (*state_ptr).hwnd = hwnd;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PreviewState;
    if state_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *state_ptr;

    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.is_null() {
                if let Some(bb) = &state.backbuffer {
                    BitBlt(
                        hdc,
                        0,
                        0,
                        bb.width as i32,
                        bb.height as i32,
                        bb.mem_dc.0,
                        0,
                        0,
                        SRCCOPY,
                    );
                }
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_MOUSEMOVE => {
            if !state.tracking_mouse {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tme);
                state.tracking_mouse = true;
            }
            let lx = lo_i16(lparam) as f32;
            let ly = hi_i16(lparam) as f32;
            let (next_card, next_close) = if let Some(layout) = &state.layout {
                (layout.hit_test_card(lx, ly), layout.hit_test_close(lx, ly))
            } else {
                (None, None)
            };
            if next_card != state.hovered_card || next_close != state.hovered_close {
                state.hovered_card = next_card;
                state.hovered_close = next_close;
                state.repaint_backbuffer();
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_MOUSELEAVE => {
            state.tracking_mouse = false;
            if state.hovered_card.is_some() || state.hovered_close.is_some() {
                state.hovered_card = None;
                state.hovered_close = None;
                state.repaint_backbuffer();
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_LBUTTONUP => {
            let lx = lo_i16(lparam) as f32;
            let ly = hi_i16(lparam) as f32;
            let close_hit = state.layout.as_ref().and_then(|l| l.hit_test_close(lx, ly));
            if let Some(idx) = close_hit {
                state.close_card_at(idx);
                return 0;
            }
            let card_hwnd = state
                .layout
                .as_ref()
                .and_then(|l| l.hit_test_card(lx, ly))
                .and_then(|idx| state.layout.as_ref()?.cards.get(idx))
                .map(|c| c.hwnd);
            if let Some(target_hwnd) = card_hwnd {
                state.hide();
                focus_specific_window(target_hwnd);
            }
            0
        }
        WM_MBUTTONUP => {
            let lx = lo_i16(lparam) as f32;
            let ly = hi_i16(lparam) as f32;
            let card_hit = state.layout.as_ref().and_then(|l| l.hit_test_card(lx, ly));
            if let Some(idx) = card_hit {
                state.close_card_at(idx);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub struct PreviewPopup {
    state: Box<PreviewState>,
}

impl PreviewPopup {
    pub fn new(dock_hwnd: HWND) -> Self {
        unsafe {
            let hinstance = GetModuleHandleW(null());
            REGISTER_PREVIEW_CLASS.call_once(|| {
                let cls_name = to_wide("FloatDockPreviewWindowClass");
                let wc = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    style: CS_DROPSHADOW,
                    lpfnWndProc: Some(preview_wnd_proc),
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

            let mut state = Box::new(PreviewState {
                hwnd: null_mut(),
                dock_hwnd,
                visible: false,
                app_key: String::new(),
                windows: Vec::new(),
                app_icon: None,
                palette: ThemePalette::dark(),
                dpi_scale: 1.0,
                anchor_screen_x: 0.0,
                anchor_screen_top_y: 0.0,
                mon_left: 0,
                mon_top: 0,
                mon_right: 1920,
                layout: None,
                hovered_card: None,
                hovered_close: None,
                tracking_mouse: false,
                thumbnails: Vec::new(),
                backbuffer: None,
                text: GdiPlusText::new(),
            });

            let cls_name = to_wide("FloatDockPreviewWindowClass");
            let title = to_wide("FloatDockPreview");
            let raw_ptr: *mut PreviewState = &mut *state;
            let _ = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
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

            Self { state }
        }
    }

    pub fn is_visible(&self) -> bool {
        self.state.visible
    }

    pub fn current_app_key(&self) -> Option<&str> {
        if self.state.visible && !self.state.app_key.is_empty() {
            Some(self.state.app_key.as_str())
        } else {
            None
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        app_key: &str,
        windows: &[(isize, String)],
        app_icon: Option<Arc<IconImage>>,
        anchor_screen_x: f32,
        anchor_screen_top_y: f32,
        monitor: &MonitorInfo,
        palette: ThemePalette,
    ) {
        let valid_windows: Vec<(isize, String)> = windows
            .iter()
            .filter(|(h, _)| {
                let ptr = *h as HWND;
                !ptr.is_null() && unsafe { IsWindow(ptr) } != 0
            })
            .cloned()
            .collect();
        if valid_windows.is_empty() {
            self.hide();
            return;
        }

        if self.state.app_key != app_key {
            self.state.hovered_card = None;
            self.state.hovered_close = None;
        }
        self.state.app_key = app_key.to_string();
        self.state.windows = valid_windows;
        self.state.app_icon = app_icon;
        self.state.palette = palette;
        self.state.dpi_scale = monitor.dpi_scale;
        self.state.anchor_screen_x = anchor_screen_x;
        self.state.anchor_screen_top_y = anchor_screen_top_y;
        self.state.mon_left = monitor.monitor_rect.left;
        self.state.mon_top = monitor.monitor_rect.top;
        self.state.mon_right = monitor.monitor_rect.right;

        self.state.rebuild_and_present();
    }

    pub fn hide(&mut self) {
        if self.state.visible {
            self.state.hide();
        }
    }

    /// Returns true if `cursor` is inside the preview popup OR inside the bridge
    /// corridor between the hovered dock icon and the preview popup so moving the
    /// mouse upward from the dock into the preview cards never dismisses it.
    pub fn contains_or_bridges_cursor(&self, cursor: POINT) -> bool {
        if !self.state.visible {
            return false;
        }
        let Some(layout) = &self.state.layout else {
            return false;
        };
        let pad = (12.0 * self.state.dpi_scale).round() as i32;
        let left = layout.screen_x - pad;
        let right = layout.screen_x + layout.width as i32 + pad;
        let top = layout.screen_y - pad;
        let bottom = layout.screen_y + layout.height as i32;

        if cursor.x >= left && cursor.x <= right && cursor.y >= top && cursor.y <= bottom + pad {
            return true;
        }

        // Bridge corridor from dock icon anchor up to bottom of preview popup
        let bridge_bottom = (self.state.anchor_screen_top_y.round() as i32) + pad * 2;
        let bridge_left = left.min(self.state.anchor_screen_x.round() as i32 - pad * 3);
        let bridge_right = right.max(self.state.anchor_screen_x.round() as i32 + pad * 3);
        cursor.x >= bridge_left
            && cursor.x <= bridge_right
            && cursor.y >= bottom
            && cursor.y <= bridge_bottom
    }
}

impl Drop for PreviewPopup {
    fn drop(&mut self) {
        self.state.clear_thumbnails();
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
