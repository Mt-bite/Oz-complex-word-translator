//! DirectWrite + Direct2D/WIC grayscale-AA text rendering onto premultiplied BGRA buffers.

use std::cell::RefCell;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1RenderTarget, D2D1_DRAW_TEXT_OPTIONS_NONE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextLayout, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_LINE_SPACING_METHOD_UNIFORM, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_FAR, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_TEXT_RANGE, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmap, IWICImagingFactory,
    WICBitmapCacheOnLoad, WICBitmapLockRead, WICRect,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextHAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextVAlign {
    Top,
    Center,
    Bottom,
}

#[derive(Debug, Clone, Copy)]
pub struct TextStyle<'a> {
    pub font_family: &'a str,
    pub font_size_px: f32,
    pub weight: DWRITE_FONT_WEIGHT,
    pub style: DWRITE_FONT_STYLE,
    pub rgb: [u8; 3],
    pub alpha: f32,
    pub h_align: TextHAlign,
    pub v_align: TextVAlign,
    pub line_height_px: Option<f32>,
    pub wrap: bool,
}

impl<'a> TextStyle<'a> {
    pub fn new(font_family: &'a str, font_size_px: f32, rgb: [u8; 3]) -> Self {
        Self {
            font_family,
            font_size_px,
            weight: DWRITE_FONT_WEIGHT_NORMAL,
            style: DWRITE_FONT_STYLE_NORMAL,
            rgb,
            alpha: 1.0,
            h_align: TextHAlign::Left,
            v_align: TextVAlign::Top,
            line_height_px: None,
            wrap: true,
        }
    }
}

struct ComGuard(bool);

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

struct DWriteContext {
    wic: IWICImagingFactory,
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    // Declared last so COM factories release before CoUninitialize().
    _com: ComGuard,
}

impl DWriteContext {
    fn new() -> Option<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let com_initialized = if hr == S_OK || hr == S_FALSE {
            true
        } else if hr == RPC_E_CHANGED_MODE {
            false
        } else {
            return None;
        };
        let _com = ComGuard(com_initialized);

        let init = (|| -> windows::core::Result<(IWICImagingFactory, ID2D1Factory, IDWriteFactory)> {
            let wic: IWICImagingFactory =
                unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };
            let d2d: ID2D1Factory =
                unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
            let dwrite: IDWriteFactory =
                unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
            Ok((wic, d2d, dwrite))
        })();

        match init {
            Ok((wic, d2d, dwrite)) => Some(Self {
                wic,
                d2d,
                dwrite,
                _com,
            }),
            Err(_) => None,
        }
    }

    fn create_layout(
        &self,
        text: &str,
        style: &TextStyle<'_>,
        max_width: f32,
        max_height: f32,
    ) -> Option<IDWriteTextLayout> {
        let family_w = to_wide_nul(style.font_family);
        let text_w: Vec<u16> = text.encode_utf16().collect();
        let font_size = style.font_size_px.max(1.0);
        let w = max_width.max(1.0);
        let h = max_height.max(1.0);

        unsafe {
            let format = self
                .dwrite
                .CreateTextFormat(
                    PCWSTR(family_w.as_ptr()),
                    None,
                    style.weight,
                    style.style,
                    DWRITE_FONT_STRETCH_NORMAL,
                    font_size,
                    w!("en-US"),
                )
                .ok()?;

            let h_align = match style.h_align {
                TextHAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                TextHAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                TextHAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            };
            let v_align = match style.v_align {
                TextVAlign::Top => DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                TextVAlign::Center => DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                TextVAlign::Bottom => DWRITE_PARAGRAPH_ALIGNMENT_FAR,
            };
            let _ = format.SetTextAlignment(h_align);
            let _ = format.SetParagraphAlignment(v_align);
            let _ = format.SetWordWrapping(if style.wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });

            if let Some(lh) = style.line_height_px {
                if lh.is_finite() && lh > 0.0 {
                    let baseline = lh * 0.80;
                    let _ = format.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, lh, baseline);
                }
            }

            let layout = self
                .dwrite
                .CreateTextLayout(&text_w, &format, w, h)
                .ok()?;

            apply_symbol_fallback(&self.dwrite, &layout, text, style);
            Some(layout)
        }
    }

    fn create_wic_target(&self, w: u32, h: u32) -> Option<(IWICBitmap, ID2D1RenderTarget)> {
        if w == 0 || h == 0 {
            return None;
        }
        unsafe {
            let bitmap = self
                .wic
                .CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)
                .ok()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = self.d2d.CreateWicBitmapRenderTarget(&bitmap, &props).ok()?;
            // Never use ClearType on alpha-channel layered window targets.
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Some((bitmap, rt))
        }
    }
}

thread_local! {
    static CTX: RefCell<Option<DWriteContext>> = const { RefCell::new(None) };
}

fn with_ctx<R, F: FnOnce(&DWriteContext) -> R>(f: F) -> Option<R> {
    CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        if guard.is_none() {
            *guard = DWriteContext::new();
        }
        guard.as_ref().map(f)
    })
}

fn to_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn font_has_char(dwrite: &IDWriteFactory, family: &str, ch: char, style: &TextStyle<'_>) -> bool {
    let mut collection = None;
    if unsafe { dwrite.GetSystemFontCollection(&mut collection, false) }.is_err() {
        return false;
    }
    let Some(collection) = collection else {
        return false;
    };
    let family_w = to_wide_nul(family);
    let mut index = 0u32;
    let mut exists = false.into();
    if unsafe { collection.FindFamilyName(PCWSTR(family_w.as_ptr()), &mut index, &mut exists) }
        .is_err()
        || !exists.as_bool()
    {
        return false;
    }
    let Ok(font_family) = (unsafe { collection.GetFontFamily(index) }) else {
        return false;
    };
    let Ok(font) = (unsafe {
        font_family.GetFirstMatchingFont(style.weight, DWRITE_FONT_STRETCH_NORMAL, style.style)
    }) else {
        return false;
    };
    unsafe { font.HasCharacter(ch as u32) }.unwrap_or(false.into()).as_bool()
}

fn apply_symbol_fallback(
    dwrite: &IDWriteFactory,
    layout: &IDWriteTextLayout,
    text: &str,
    style: &TextStyle<'_>,
) {
    let mut utf16_pos = 0u32;
    for ch in text.chars() {
        let u16_len = ch.len_utf16() as u32;
        let is_emote = matches!(ch, '♥' | '♪' | '✦');
        let is_ui_sym = matches!(ch, '×' | '«' | '»');
        if is_emote || (is_ui_sym && !font_has_char(dwrite, style.font_family, ch, style)) {
            let fallback_family = if is_emote {
                w!("Segoe UI Symbol")
            } else if font_has_char(dwrite, "Segoe UI", ch, style) {
                w!("Segoe UI")
            } else {
                w!("Segoe UI Symbol")
            };
            let range = DWRITE_TEXT_RANGE {
                startPosition: utf16_pos,
                length: u16_len,
            };
            unsafe {
                let _ = layout.SetFontFamilyName(fallback_family, range);
            }
        }
        utf16_pos += u16_len;
    }
}

#[inline]
fn color_f(rgb: [u8; 3], alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (rgb[0] as f32) / 255.0,
        g: (rgb[1] as f32) / 255.0,
        b: (rgb[2] as f32) / 255.0,
        a: alpha.clamp(0.0, 1.0),
    }
}

#[inline]
pub(crate) fn blend_premul_pixel(
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    x: i32,
    y: i32,
    b: u8,
    g: u8,
    r: u8,
    a: u8,
) {
    if a == 0 || x < 0 || y < 0 || (x as u32) >= dst_w || (y as u32) >= dst_h {
        return;
    }
    let idx = ((y as usize) * (dst_w as usize) + (x as usize)) * 4;
    if idx + 3 >= dst.len() {
        return;
    }
    let sa = a as u32;
    let sb = b.min(a) as u32;
    let sg = g.min(a) as u32;
    let sr = r.min(a) as u32;
    let inv_a = 255 - sa;

    let db = dst[idx] as u32;
    let dg = dst[idx + 1] as u32;
    let dr = dst[idx + 2] as u32;
    let da = dst[idx + 3] as u32;

    let oa = (sa + (da * inv_a + 127) / 255).min(255);
    let ob = (sb + (db * inv_a + 127) / 255).min(oa);
    let og = (sg + (dg * inv_a + 127) / 255).min(oa);
    let or = (sr + (dr * inv_a + 127) / 255).min(oa);

    dst[idx] = ob as u8;
    dst[idx + 1] = og as u8;
    dst[idx + 2] = or as u8;
    dst[idx + 3] = oa as u8;
}

fn composite_wic_bitmap(
    bitmap: &IWICBitmap,
    src_w: u32,
    src_h: u32,
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    dst_x: i32,
    dst_y: i32,
) {
    let lock_rect = WICRect {
        X: 0,
        Y: 0,
        Width: src_w as i32,
        Height: src_h as i32,
    };
    let Ok(lock) = (unsafe { bitmap.Lock(&lock_rect, WICBitmapLockRead.0 as u32) }) else {
        return;
    };
    let Ok(stride) = (unsafe { lock.GetStride() }) else {
        return;
    };
    let mut buf_size = 0u32;
    let mut ptr: *mut u8 = std::ptr::null_mut();
    if unsafe { lock.GetDataPointer(&mut buf_size, &mut ptr) }.is_err() || ptr.is_null() {
        return;
    }
    let slice = unsafe { std::slice::from_raw_parts(ptr, buf_size as usize) };
    let stride = stride as usize;
    for sy in 0..src_h {
        let ty = dst_y + sy as i32;
        if ty < 0 || ty >= dst_h as i32 {
            continue;
        }
        let row_off = (sy as usize) * stride;
        for sx in 0..src_w {
            let tx = dst_x + sx as i32;
            if tx < 0 || tx >= dst_w as i32 {
                continue;
            }
            let off = row_off + (sx as usize) * 4;
            if off + 3 >= slice.len() {
                continue;
            }
            let b = slice[off];
            let g = slice[off + 1];
            let r = slice[off + 2];
            let a = slice[off + 3];
            if a != 0 {
                blend_premul_pixel(dst, dst_w, dst_h, tx, ty, b, g, r, a);
            }
        }
    }
}

/// Immediate-mode Direct2D drawing surface backed by a premultiplied BGRA WIC bitmap
/// with grayscale text antialiasing enabled.
pub(crate) struct PremulCanvas {
    width: u32,
    height: u32,
    rt: ID2D1RenderTarget,
    bitmap: IWICBitmap,
}

impl PremulCanvas {
    pub(crate) fn new(width: u32, height: u32) -> Option<Self> {
        let (bitmap, rt) = with_ctx(|ctx| ctx.create_wic_target(width, height))??;
        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
        }
        Some(Self {
            width,
            height,
            bitmap,
            rt,
        })
    }

    pub(crate) fn fill_rounded_rect(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        rgb: [u8; 3],
        alpha: f32,
    ) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: radius,
            radiusY: radius,
        };
        let col = color_f(rgb, alpha);
        unsafe {
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&col, None) {
                self.rt.FillRoundedRectangle(&rr, &brush);
            }
        }
    }

    pub(crate) fn stroke_rounded_rect(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        stroke_width: f32,
        rgb: [u8; 3],
        alpha: f32,
    ) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: radius,
            radiusY: radius,
        };
        let col = color_f(rgb, alpha);
        unsafe {
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&col, None) {
                self.rt
                    .DrawRoundedRectangle(&rr, &brush, stroke_width, None);
            }
        }
    }

    pub(crate) fn fill_line(
        &self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        stroke_width: f32,
        rgb: [u8; 3],
        alpha: f32,
    ) {
        let col = color_f(rgb, alpha);
        unsafe {
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&col, None) {
                self.rt.DrawLine(
                    D2D_POINT_2F { x: x0, y: y0 },
                    D2D_POINT_2F { x: x1, y: y1 },
                    &brush,
                    stroke_width,
                    None,
                );
            }
        }
    }

    pub(crate) fn fill_triangle(
        &self,
        p0: (f32, f32),
        p1: (f32, f32),
        p2: (f32, f32),
        rgb: [u8; 3],
        alpha: f32,
    ) {
        let col = color_f(rgb, alpha);
        let geom = with_ctx(|ctx| unsafe { ctx.d2d.CreatePathGeometry().ok() }).flatten();
        let Some(geom) = geom else {
            return;
        };
        unsafe {
            if let Ok(sink) = geom.Open() {
                sink.BeginFigure(
                    D2D_POINT_2F { x: p0.0, y: p0.1 },
                    windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED,
                );
                let pts = [
                    D2D_POINT_2F { x: p1.0, y: p1.1 },
                    D2D_POINT_2F { x: p2.0, y: p2.1 },
                ];
                sink.AddLines(&pts);
                sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED);
                if sink.Close().is_ok() {
                    if let Ok(brush) = self.rt.CreateSolidColorBrush(&col, None) {
                        self.rt.FillGeometry(&geom, &brush, None);
                    }
                }
            }
        }
    }

    pub(crate) fn push_clip(&self, x: f32, y: f32, w: f32, h: f32) {
        unsafe {
            self.rt.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }
    }

    pub(crate) fn pop_clip(&self) {
        unsafe {
            self.rt.PopAxisAlignedClip();
        }
    }

    pub(crate) fn draw_text(
        &self,
        text: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        style: &TextStyle<'_>,
    ) {
        if text.is_empty() || w <= 0.0 || h <= 0.0 || style.alpha <= 0.0 {
            return;
        }
        let layout = with_ctx(|ctx| ctx.create_layout(text, style, w, h)).flatten();
        let Some(layout) = layout else {
            return;
        };
        let col = color_f(style.rgb, style.alpha);
        unsafe {
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&col, None) {
                self.rt.DrawTextLayout(
                    D2D_POINT_2F { x, y },
                    &layout,
                    &brush,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
            }
        }
    }

    pub(crate) fn finish_into_vec(self) -> Vec<u8> {
        let (w, h) = (self.width, self.height);
        let mut out = vec![0u8; (w as usize) * (h as usize) * 4];
        self.finish_composite_onto(&mut out, w, h, 0, 0);
        out
    }

    pub(crate) fn finish_composite_onto(
        self,
        dst: &mut [u8],
        dst_w: u32,
        dst_h: u32,
        dst_x: i32,
        dst_y: i32,
    ) {
        unsafe {
            if self.rt.EndDraw(None, None).is_err() {
                return;
            }
        }
        composite_wic_bitmap(
            &self.bitmap,
            self.width,
            self.height,
            dst,
            dst_w,
            dst_h,
            dst_x,
            dst_y,
        );
    }
}

/// Measures the laid-out `(width, height)` in pixels of `text` using DirectWrite.
pub fn measure_text_layout(
    text: &str,
    style: &TextStyle<'_>,
    max_width: f32,
    max_height: f32,
) -> (f32, f32) {
    if text.is_empty() {
        return (0.0, 0.0);
    }
    let measured = with_ctx(|ctx| {
        let layout = ctx.create_layout(text, style, max_width, max_height)?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        if unsafe { layout.GetMetrics(&mut metrics) }.is_err() {
            return None;
        }
        Some((
            metrics.widthIncludingTrailingWhitespace.max(metrics.width),
            metrics.height,
        ))
    })
    .flatten();
    if let Some(size) = measured {
        size
    } else {
        (
            (text.chars().count() as f32 * style.font_size_px * 0.55).min(max_width),
            style.line_height_px.unwrap_or(style.font_size_px * 1.4),
        )
    }
}

/// Draws DirectWrite grayscale-AA text onto an existing premultiplied BGRA buffer.
#[allow(clippy::too_many_arguments)]
pub fn draw_text_premul(
    dst_bgra: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    text: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    style: &TextStyle<'_>,
) {
    if text.is_empty() || dst_w == 0 || dst_h == 0 || w <= 0.0 || h <= 0.0 || style.alpha <= 0.0 {
        return;
    }
    let rx = x.floor() as i32;
    let ry = y.floor() as i32;
    let rw = (x + w).ceil() as i32 - rx;
    let rh = (y + h).ceil() as i32 - ry;
    if rw <= 0 || rh <= 0 {
        return;
    }
    let Some(canvas) = PremulCanvas::new(rw as u32, rh as u32) else {
        return;
    };
    canvas.draw_text(text, x - rx as f32, y - ry as f32, w, h, style);
    canvas.finish_composite_onto(dst_bgra, dst_w, dst_h, rx, ry);
}

/// Draws a single centered emote glyph (`♥`, `♪`, `✦`, etc.) onto a premultiplied BGRA buffer.
#[allow(clippy::too_many_arguments)]
pub fn draw_emote_glyph(
    dst_bgra: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    glyph: char,
    cx: f32,
    cy: f32,
    size_px: f32,
    rgb: [u8; 3],
    opacity: f32,
) {
    let alpha = opacity.clamp(0.0, 1.0);
    if alpha <= 0.0 || !size_px.is_finite() || size_px <= 0.0 || dst_w == 0 || dst_h == 0 {
        return;
    }
    let box_px = (size_px * 1.8).ceil().max(4.0);
    let mut s = [0u8; 4];
    let text = glyph.encode_utf8(&mut s);
    let mut style = TextStyle::new("Segoe UI Symbol", size_px, rgb);
    style.alpha = alpha;
    style.h_align = TextHAlign::Center;
    style.v_align = TextVAlign::Center;
    style.wrap = false;
    draw_text_premul(
        dst_bgra,
        dst_w,
        dst_h,
        text,
        cx - box_px * 0.5,
        cy - box_px * 0.5,
        box_px,
        box_px,
        &style,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draw_emote_glyph_is_premultiplied_and_visible() {
        let w = 64u32;
        let h = 64u32;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        draw_emote_glyph(&mut buf, w, h, '♥', 32.0, 32.0, 28.0, [255, 80, 120], 0.9);
        let mut opaque_pixels = 0usize;
        for px in buf.chunks_exact(4) {
            let (b, g, r, a) = (px[0], px[1], px[2], px[3]);
            assert!(b <= a && g <= a && r <= a, "non-premul pixel ({b},{g},{r},{a})");
            if a > 20 {
                opaque_pixels += 1;
            }
        }
        assert!(opaque_pixels > 20, "expected heart glyph to paint pixels, got {opaque_pixels}");
    }

    #[test]
    fn draw_text_premul_handles_symbols_with_fallback() {
        let w = 200u32;
        let h = 48u32;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut style = TextStyle::new("Georgia", 16.0, [0x3c, 0x26, 0x59]);
        style.weight = windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT_BOLD;
        style.style = windows::Win32::Graphics::DirectWrite::DWRITE_FONT_STYLE_ITALIC;
        draw_text_premul(&mut buf, w, h, "More » « Less × ♥ ♪ ✦", 4.0, 8.0, 192.0, 32.0, &style);
        let painted = buf.chunks_exact(4).filter(|p| p[3] > 20).count();
        for px in buf.chunks_exact(4) {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
        }
        assert!(painted > 40, "expected text with symbols to paint pixels, got {painted}");
    }
}
