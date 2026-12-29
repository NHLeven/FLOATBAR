use crate::layout::RectF as DockRectF;
use crate::win32::to_wide;
use std::ptr::null_mut;
use windows_sys::Win32::Graphics::GdiPlus::{
    CombineModeIntersect, CombineModeReplace, FontStyleBold, FontStyleRegular,
    GdipCreateBitmapFromScan0, GdipCreateFont, GdipCreateFontFamilyFromName, GdipCreateSolidFill,
    GdipCreateStringFormat, GdipDeleteBrush, GdipDeleteFont, GdipDeleteFontFamily,
    GdipDeleteGraphics, GdipDeleteStringFormat, GdipDisposeImage, GdipDrawString,
    GdipGetImageGraphicsContext, GdipMeasureString, GdipResetClip, GdipSetClipRect,
    GdipSetStringFormatAlign, GdipSetStringFormatLineAlign, GdipSetStringFormatTrimming,
    GdipSetTextRenderingHint, GdiplusShutdown, GdiplusStartup, GdiplusStartupInput, GpBitmap,
    GpBrush, GpFont, GpFontFamily, GpGraphics, GpImage, GpSolidFill, GpStringFormat,
    PixelFormatAlpha, PixelFormatGDI, PixelFormatPAlpha, RectF, StringAlignmentCenter,
    StringAlignmentFar, StringAlignmentNear, StringFormatFlagsNoWrap,
    StringTrimmingEllipsisCharacter, TextRenderingHintAntiAliasGridFit, UnitPixel,
};

const PIXEL_FORMAT_32BPP_PARGB: i32 =
    (11 | (32 << 8) | PixelFormatAlpha | PixelFormatPAlpha | PixelFormatGDI) as i32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

pub struct GdiPlusText {
    font_family: *mut GpFontFamily,
    string_format: *mut GpStringFormat,
    left_format: *mut GpStringFormat,
    right_format: *mut GpStringFormat,
    wrap_center_format: *mut GpStringFormat,
    measure_bmp: *mut GpBitmap,
    measure_gfx: *mut GpGraphics,
    _measure_buf: [u32; 4],
    token: usize,
}

impl GdiPlusText {
    pub fn new() -> Self {
        unsafe {
            let input = GdiplusStartupInput {
                GdiplusVersion: 1,
                DebugEventCallback: 0,
                SuppressBackgroundThread: 0,
                SuppressExternalCodecs: 0,
            };
            let mut token: usize = 0;
            if GdiplusStartup(&mut token, &input, null_mut()) != 0 {
                return Self {
                    font_family: null_mut(),
                    string_format: null_mut(),
                    left_format: null_mut(),
                    right_format: null_mut(),
                    wrap_center_format: null_mut(),
                    measure_bmp: null_mut(),
                    measure_gfx: null_mut(),
                    _measure_buf: [0; 4],
                    token: 0,
                };
            }

            let mut font_family: *mut GpFontFamily = null_mut();
            let segoe = to_wide("Segoe UI");
            if GdipCreateFontFamilyFromName(segoe.as_ptr(), null_mut(), &mut font_family) != 0 {
                let arial = to_wide("Arial");
                GdipCreateFontFamilyFromName(arial.as_ptr(), null_mut(), &mut font_family);
            }

            let mut string_format: *mut GpStringFormat = null_mut();
            if GdipCreateStringFormat(StringFormatFlagsNoWrap, 0, &mut string_format) == 0
                && !string_format.is_null()
            {
                GdipSetStringFormatAlign(string_format, StringAlignmentCenter);
                GdipSetStringFormatLineAlign(string_format, StringAlignmentCenter);
                GdipSetStringFormatTrimming(string_format, StringTrimmingEllipsisCharacter);
            }

            let mut left_format: *mut GpStringFormat = null_mut();
            if GdipCreateStringFormat(StringFormatFlagsNoWrap, 0, &mut left_format) == 0
                && !left_format.is_null()
            {
                GdipSetStringFormatAlign(left_format, StringAlignmentNear);
                GdipSetStringFormatLineAlign(left_format, StringAlignmentCenter);
                GdipSetStringFormatTrimming(left_format, StringTrimmingEllipsisCharacter);
            }

            let mut right_format: *mut GpStringFormat = null_mut();
            if GdipCreateStringFormat(StringFormatFlagsNoWrap, 0, &mut right_format) == 0
                && !right_format.is_null()
            {
                GdipSetStringFormatAlign(right_format, StringAlignmentFar);
                GdipSetStringFormatLineAlign(right_format, StringAlignmentCenter);
                GdipSetStringFormatTrimming(right_format, StringTrimmingEllipsisCharacter);
            }

            let mut wrap_center_format: *mut GpStringFormat = null_mut();
            if GdipCreateStringFormat(0, 0, &mut wrap_center_format) == 0
                && !wrap_center_format.is_null()
            {
                GdipSetStringFormatAlign(wrap_center_format, StringAlignmentCenter);
                GdipSetStringFormatLineAlign(wrap_center_format, StringAlignmentCenter);
                GdipSetStringFormatTrimming(wrap_center_format, StringTrimmingEllipsisCharacter);
            }

            let mut measure_buf = [0u32; 4];
            let mut measure_bmp: *mut GpBitmap = null_mut();
            let mut measure_gfx: *mut GpGraphics = null_mut();
            if GdipCreateBitmapFromScan0(
                2,
                2,
                8,
                PIXEL_FORMAT_32BPP_PARGB,
                measure_buf.as_mut_ptr() as *const u8,
                &mut measure_bmp,
            ) == 0
                && !measure_bmp.is_null()
            {
                GdipGetImageGraphicsContext(measure_bmp as *mut GpImage, &mut measure_gfx);
                if !measure_gfx.is_null() {
                    GdipSetTextRenderingHint(measure_gfx, TextRenderingHintAntiAliasGridFit);
                }
            }

            Self {
                font_family,
                string_format,
                left_format,
                right_format,
                wrap_center_format,
                measure_bmp,
                measure_gfx,
                _measure_buf: measure_buf,
                token,
            }
        }
    }

    pub fn measure_tooltip_text(&self, text: &str, font_size_px: f32) -> (f32, f32) {
        let fallback_w = (text.chars().count().max(1) as f32) * font_size_px * 0.56;
        let fallback_h = font_size_px * 1.25;
        if self.token == 0
            || self.font_family.is_null()
            || self.measure_gfx.is_null()
            || text.is_empty()
        {
            return (fallback_w, fallback_h);
        }

        unsafe {
            let mut font: *mut GpFont = null_mut();
            if GdipCreateFont(
                self.font_family,
                font_size_px,
                FontStyleRegular,
                UnitPixel,
                &mut font,
            ) != 0
                || font.is_null()
            {
                return (fallback_w, fallback_h);
            }

            let wtext = to_wide(text);
            let layout_rect = RectF {
                X: 0.0,
                Y: 0.0,
                Width: 420.0,
                Height: font_size_px * 2.0,
            };
            let mut bbox = RectF {
                X: 0.0,
                Y: 0.0,
                Width: 0.0,
                Height: 0.0,
            };
            let status = GdipMeasureString(
                self.measure_gfx,
                wtext.as_ptr(),
                (wtext.len().saturating_sub(1)) as i32,
                font,
                &layout_rect,
                self.string_format,
                &mut bbox,
                null_mut(),
                null_mut(),
            );
            GdipDeleteFont(font);

            if status == 0 && bbox.Width > 0.5 {
                (bbox.Width + 2.0, bbox.Height.max(fallback_h))
            } else {
                (fallback_w, fallback_h)
            }
        }
    }

    pub fn draw_tooltip_text(
        &self,
        pixels: &mut [u32],
        width: u32,
        height: u32,
        text: &str,
        rect: DockRectF,
        font_size_px: f32,
        color_argb: u32,
        alpha_mul: f32,
    ) {
        let base_a = ((color_argb >> 24) & 0xFF) as f32;
        let final_a = (base_a * alpha_mul.clamp(0.0, 1.0)).round().clamp(0.0, 255.0) as u32;
        if final_a == 0 {
            return;
        }
        let argb = (final_a << 24) | (color_argb & 0x00FF_FFFF);
        let text_rect = DockRectF::new(rect.x + 4.0, rect.y, (rect.w - 8.0).max(8.0), rect.h);
        self.draw_widget_text(pixels, width, height, text, text_rect, font_size_px, false, argb, 0);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_left_text(
        &self,
        pixels: &mut [u32],
        width: u32,
        height: u32,
        text: &str,
        rect: DockRectF,
        font_size_px: f32,
        bold: bool,
        color_argb: u32,
    ) {
        let fmt = if !self.left_format.is_null() {
            self.left_format
        } else {
            self.string_format
        };
        self.draw_formatted_text(
            pixels,
            width,
            height,
            text,
            rect,
            font_size_px,
            bold,
            color_argb,
            0,
            fmt,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_widget_text(
        &self,
        pixels: &mut [u32],
        width: u32,
        height: u32,
        text: &str,
        rect: DockRectF,
        font_size_px: f32,
        bold: bool,
        color_argb: u32,
        drop_shadow_alpha: u8,
    ) {
        self.draw_formatted_text(
            pixels,
            width,
            height,
            text,
            rect,
            font_size_px,
            bold,
            color_argb,
            drop_shadow_alpha,
            self.string_format,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_formatted_text(
        &self,
        pixels: &mut [u32],
        width: u32,
        height: u32,
        text: &str,
        rect: DockRectF,
        font_size_px: f32,
        bold: bool,
        color_argb: u32,
        drop_shadow_alpha: u8,
        format: *mut GpStringFormat,
    ) {
        if self.token == 0
            || self.font_family.is_null()
            || text.is_empty()
            || pixels.len() < (width as usize) * (height as usize)
            || rect.w < 4.0
            || rect.h < 4.0
        {
            return;
        }

        let style = if bold { FontStyleBold } else { FontStyleRegular };

        unsafe {
            let mut bmp: *mut GpBitmap = null_mut();
            if GdipCreateBitmapFromScan0(
                width as i32,
                height as i32,
                (width * 4) as i32,
                PIXEL_FORMAT_32BPP_PARGB,
                pixels.as_ptr() as *const u8,
                &mut bmp,
            ) != 0
                || bmp.is_null()
            {
                return;
            }

            let mut gfx: *mut GpGraphics = null_mut();
            if GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut gfx) == 0 && !gfx.is_null() {
                GdipSetTextRenderingHint(gfx, TextRenderingHintAntiAliasGridFit);

                let mut font: *mut GpFont = null_mut();
                if GdipCreateFont(self.font_family, font_size_px, style, UnitPixel, &mut font) == 0
                    && !font.is_null()
                {
                    let wtext = to_wide(text);
                    let len = (wtext.len().saturating_sub(1)) as i32;

                    if drop_shadow_alpha > 0 {
                        let mut sh_brush: *mut GpSolidFill = null_mut();
                        let sh_argb = (drop_shadow_alpha as u32) << 24;
                        if GdipCreateSolidFill(sh_argb, &mut sh_brush) == 0 && !sh_brush.is_null()
                        {
                            let sh_rect = RectF {
                                X: rect.x,
                                Y: rect.y + 1.0,
                                Width: rect.w,
                                Height: rect.h,
                            };
                            GdipDrawString(
                                gfx,
                                wtext.as_ptr(),
                                len,
                                font,
                                &sh_rect,
                                format,
                                sh_brush as *const GpBrush,
                            );
                            GdipDeleteBrush(sh_brush as *mut GpBrush);
                        }
                    }

                    let mut brush: *mut GpSolidFill = null_mut();
                    if GdipCreateSolidFill(color_argb, &mut brush) == 0 && !brush.is_null() {
                        let layout_rect = RectF {
                            X: rect.x,
                            Y: rect.y,
                            Width: rect.w,
                            Height: rect.h,
                        };
                        GdipDrawString(
                            gfx,
                            wtext.as_ptr(),
                            len,
                            font,
                            &layout_rect,
                            format,
                            brush as *const GpBrush,
                        );
                        GdipDeleteBrush(brush as *mut GpBrush);
                    }
                    GdipDeleteFont(font);
                }
                GdipDeleteGraphics(gfx);
            }
            GdipDisposeImage(bmp as *mut GpImage);
        }
    }

    pub fn measure_text_line(
        &self,
        text: &str,
        font_size_px: f32,
        bold: bool,
        max_width: f32,
    ) -> (f32, f32) {
        let fallback_w = ((text.chars().count().max(1) as f32) * font_size_px * 0.56)
            .min(max_width.max(16.0));
        let fallback_h = font_size_px * 1.3;
        if self.token == 0
            || self.font_family.is_null()
            || self.measure_gfx.is_null()
            || text.is_empty()
        {
            return (fallback_w, fallback_h);
        }
        let style = if bold { FontStyleBold } else { FontStyleRegular };
        unsafe {
            let mut font: *mut GpFont = null_mut();
            if GdipCreateFont(self.font_family, font_size_px, style, UnitPixel, &mut font) != 0
                || font.is_null()
            {
                return (fallback_w, fallback_h);
            }
            let wtext = to_wide(text);
            let layout_rect = RectF {
                X: 0.0,
                Y: 0.0,
                Width: max_width.max(16.0),
                Height: font_size_px * 4.0,
            };
            let mut bbox = RectF {
                X: 0.0,
                Y: 0.0,
                Width: 0.0,
                Height: 0.0,
            };
            let fmt = if !self.string_format.is_null() {
                self.string_format
            } else {
                self.left_format
            };
            let status = GdipMeasureString(
                self.measure_gfx,
                wtext.as_ptr(),
                (wtext.len().saturating_sub(1)) as i32,
                font,
                &layout_rect,
                fmt,
                &mut bbox,
                null_mut(),
                null_mut(),
            );
            GdipDeleteFont(font);
            if status == 0 && bbox.Width > 0.5 {
                (bbox.Width.min(max_width.max(16.0)), bbox.Height.max(fallback_h))
            } else {
                (fallback_w, fallback_h)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_clipped_text(
        &self,
        pixels: &mut [u32],
        width: u32,
        height: u32,
        text: &str,
        rect: DockRectF,
        clip_rect: DockRectF,
        font_size_px: f32,
        bold: bool,
        align: TextAlign,
        wrap: bool,
        color_argb: u32,
        drop_shadow_alpha: u8,
    ) {
        if self.token == 0
            || self.font_family.is_null()
            || text.is_empty()
            || pixels.len() < (width as usize) * (height as usize)
            || rect.w < 4.0
            || rect.h < 4.0
            || clip_rect.w < 2.0
            || clip_rect.h < 2.0
            || (color_argb >> 24) == 0
        {
            return;
        }

        let fmt = if wrap && align == TextAlign::Center && !self.wrap_center_format.is_null() {
            self.wrap_center_format
        } else {
            match align {
                TextAlign::Left if !self.left_format.is_null() => self.left_format,
                TextAlign::Right if !self.right_format.is_null() => self.right_format,
                _ => self.string_format,
            }
        };
        let style = if bold { FontStyleBold } else { FontStyleRegular };

        unsafe {
            let mut bmp: *mut GpBitmap = null_mut();
            if GdipCreateBitmapFromScan0(
                width as i32,
                height as i32,
                (width * 4) as i32,
                PIXEL_FORMAT_32BPP_PARGB,
                pixels.as_ptr() as *const u8,
                &mut bmp,
            ) != 0
                || bmp.is_null()
            {
                return;
            }

            let mut gfx: *mut GpGraphics = null_mut();
            if GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut gfx) == 0 && !gfx.is_null() {
                GdipSetTextRenderingHint(gfx, TextRenderingHintAntiAliasGridFit);
                GdipSetClipRect(
                    gfx,
                    clip_rect.x,
                    clip_rect.y,
                    clip_rect.w,
                    clip_rect.h,
                    CombineModeReplace,
                );

                let mut font: *mut GpFont = null_mut();
                if GdipCreateFont(self.font_family, font_size_px, style, UnitPixel, &mut font) == 0
                    && !font.is_null()
                {
                    let wtext = to_wide(text);
                    let len = (wtext.len().saturating_sub(1)) as i32;

                    if drop_shadow_alpha > 0 {
                        let mut sh_brush: *mut GpSolidFill = null_mut();
                        let sh_argb = (drop_shadow_alpha as u32) << 24;
                        if GdipCreateSolidFill(sh_argb, &mut sh_brush) == 0 && !sh_brush.is_null()
                        {
                            let sh_rect = RectF {
                                X: rect.x,
                                Y: rect.y + 1.0,
                                Width: rect.w,
                                Height: rect.h,
                            };
                            GdipDrawString(
                                gfx,
                                wtext.as_ptr(),
                                len,
                                font,
                                &sh_rect,
                                fmt,
                                sh_brush as *const GpBrush,
                            );
                            GdipDeleteBrush(sh_brush as *mut GpBrush);
                        }
                    }

                    let mut brush: *mut GpSolidFill = null_mut();
                    if GdipCreateSolidFill(color_argb, &mut brush) == 0 && !brush.is_null() {
                        let layout_rect = RectF {
                            X: rect.x,
                            Y: rect.y,
                            Width: rect.w,
                            Height: rect.h,
                        };
                        GdipDrawString(
                            gfx,
                            wtext.as_ptr(),
                            len,
                            font,
                            &layout_rect,
                            fmt,
                            brush as *const GpBrush,
                        );
                        GdipDeleteBrush(brush as *mut GpBrush);
                    }
                    GdipDeleteFont(font);
                }

                GdipResetClip(gfx);
                GdipDeleteGraphics(gfx);
            }
            GdipDisposeImage(bmp as *mut GpImage);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_karaoke_swept_text(
        &self,
        pixels: &mut [u32],
        width: u32,
        height: u32,
        text: &str,
        rect: DockRectF,
        viewport_clip: DockRectF,
        font_size_px: f32,
        bold: bool,
        dim_color_argb: u32,
        bright_color_argb: u32,
        progress: f32,
        drop_shadow_alpha: u8,
    ) {
        if self.token == 0
            || self.font_family.is_null()
            || text.is_empty()
            || pixels.len() < (width as usize) * (height as usize)
            || rect.w < 4.0
            || rect.h < 4.0
            || viewport_clip.w < 2.0
            || viewport_clip.h < 2.0
        {
            return;
        }

        let prog = progress.clamp(0.0, 1.0);
        let style = if bold { FontStyleBold } else { FontStyleRegular };
        let fmt = self.string_format;
        let (measured_w, _) = self.measure_text_line(text, font_size_px, bold, rect.w);
        let sweep_left = rect.x + ((rect.w - measured_w) * 0.5).max(0.0);
        let sweep_w = (measured_w * prog).max(0.0);

        unsafe {
            let mut bmp: *mut GpBitmap = null_mut();
            if GdipCreateBitmapFromScan0(
                width as i32,
                height as i32,
                (width * 4) as i32,
                PIXEL_FORMAT_32BPP_PARGB,
                pixels.as_ptr() as *const u8,
                &mut bmp,
            ) != 0
                || bmp.is_null()
            {
                return;
            }

            let mut gfx: *mut GpGraphics = null_mut();
            if GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut gfx) == 0 && !gfx.is_null() {
                GdipSetTextRenderingHint(gfx, TextRenderingHintAntiAliasGridFit);

                let mut font: *mut GpFont = null_mut();
                if GdipCreateFont(self.font_family, font_size_px, style, UnitPixel, &mut font) == 0
                    && !font.is_null()
                {
                    let wtext = to_wide(text);
                    let len = (wtext.len().saturating_sub(1)) as i32;
                    let layout_rect = RectF {
                        X: rect.x,
                        Y: rect.y,
                        Width: rect.w,
                        Height: rect.h,
                    };

                    // Pass 1: dim base line clipped to viewport
                    GdipSetClipRect(
                        gfx,
                        viewport_clip.x,
                        viewport_clip.y,
                        viewport_clip.w,
                        viewport_clip.h,
                        CombineModeReplace,
                    );

                    if drop_shadow_alpha > 0 {
                        let mut sh_brush: *mut GpSolidFill = null_mut();
                        let sh_argb = (drop_shadow_alpha as u32) << 24;
                        if GdipCreateSolidFill(sh_argb, &mut sh_brush) == 0 && !sh_brush.is_null()
                        {
                            let sh_rect = RectF {
                                X: rect.x,
                                Y: rect.y + 1.0,
                                Width: rect.w,
                                Height: rect.h,
                            };
                            GdipDrawString(
                                gfx,
                                wtext.as_ptr(),
                                len,
                                font,
                                &sh_rect,
                                fmt,
                                sh_brush as *const GpBrush,
                            );
                            GdipDeleteBrush(sh_brush as *mut GpBrush);
                        }
                    }

                    if (dim_color_argb >> 24) > 0 {
                        let mut dim_brush: *mut GpSolidFill = null_mut();
                        if GdipCreateSolidFill(dim_color_argb, &mut dim_brush) == 0
                            && !dim_brush.is_null()
                        {
                            GdipDrawString(
                                gfx,
                                wtext.as_ptr(),
                                len,
                                font,
                                &layout_rect,
                                fmt,
                                dim_brush as *const GpBrush,
                            );
                            GdipDeleteBrush(dim_brush as *mut GpBrush);
                        }
                    }

                    // Pass 2: bright karaoke-swept region intersected with viewport clip
                    if sweep_w > 0.5 && (bright_color_argb >> 24) > 0 {
                        GdipSetClipRect(
                            gfx,
                            sweep_left,
                            viewport_clip.y,
                            sweep_w,
                            viewport_clip.h,
                            CombineModeIntersect,
                        );
                        let mut bright_brush: *mut GpSolidFill = null_mut();
                        if GdipCreateSolidFill(bright_color_argb, &mut bright_brush) == 0
                            && !bright_brush.is_null()
                        {
                            GdipDrawString(
                                gfx,
                                wtext.as_ptr(),
                                len,
                                font,
                                &layout_rect,
                                fmt,
                                bright_brush as *const GpBrush,
                            );
                            GdipDeleteBrush(bright_brush as *mut GpBrush);
                        }
                    }

                    GdipResetClip(gfx);
                    GdipDeleteFont(font);
                }
                GdipDeleteGraphics(gfx);
            }
            GdipDisposeImage(bmp as *mut GpImage);
        }
    }
}

impl Drop for GdiPlusText {
    fn drop(&mut self) {
        unsafe {
            if !self.measure_gfx.is_null() {
                GdipDeleteGraphics(self.measure_gfx);
            }
            if !self.measure_bmp.is_null() {
                GdipDisposeImage(self.measure_bmp as *mut GpImage);
            }
            if !self.wrap_center_format.is_null() {
                GdipDeleteStringFormat(self.wrap_center_format);
            }
            if !self.right_format.is_null() {
                GdipDeleteStringFormat(self.right_format);
            }
            if !self.left_format.is_null() {
                GdipDeleteStringFormat(self.left_format);
            }
            if !self.string_format.is_null() {
                GdipDeleteStringFormat(self.string_format);
            }
            if !self.font_family.is_null() {
                GdipDeleteFontFamily(self.font_family);
            }
            if self.token != 0 {
                GdiplusShutdown(self.token);
            }
        }
    }
}
