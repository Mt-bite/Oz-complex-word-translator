//! DictionaryCard (`Oz Scroll` + `Speech Bubble`) layout, hit-testing, and premultiplied BGRA renderer.

use std::sync::OnceLock;

use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STYLE_ITALIC, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
};

use crate::dictionary::{DictEntry, LookupError, Meaning};
use crate::render3d::{blend_premul_pixel_slice as blend_premul_pixel, Texture};
use crate::text_dwrite::{measure_text_layout, PremulCanvas, TextHAlign, TextStyle, TextVAlign};

const BANNER_CLEAN_PNG: &[u8] = include_bytes!("../../assets/ui/oz-banner-clean.png");
const BANNER_TOP_PNG: &[u8] = include_bytes!("../../assets/ui/oz-banner-top.png");
const BANNER_MID_PNG: &[u8] = include_bytes!("../../assets/ui/oz-banner-mid.png");
const BANNER_BOT_PNG: &[u8] = include_bytes!("../../assets/ui/oz-banner-bot.png");
const BANNER_MEDALLION_PNG: &[u8] = include_bytes!("../../assets/ui/oz-banner-medallion.png");
const BANNER_FEATHER_PNG: &[u8] = include_bytes!("../../assets/ui/oz-banner-feather.png");

const MARGIN_DIP: f32 = 10.0;
const TAIL_OFFSET_X_DIP: f32 = 16.0;
const TAIL_OFFSET_Y_DIP: f32 = 18.0;
const TAIL_PROTRUDE_DIP: f32 = 9.0;

const SCROLL_WIDTH_DIP: f32 = 560.0;
const SCROLL_COMPACT_HEIGHT_DIP: f32 = 148.0;
const SCROLL_UNFURL_THRESHOLD_DIP: f32 = 154.0;
const SCROLL_GAP_DIP: f32 = -28.0;
const SCROLL_PAD_X_DIP: f32 = 8.0;
const SCROLL_PAD_TOP_DIP: f32 = 8.0;
const SCROLL_PAD_BOTTOM_DIP: f32 = 8.0;
const SCROLL_ANCHOR_Y: f32 = 0.55;

const SCROLL_TEXT_PAD_TOP_DIP: f32 = 72.0;
const SCROLL_TEXT_PAD_RIGHT_DIP: f32 = 118.0;
const SCROLL_TEXT_PAD_BOTTOM_DIP: f32 = 34.0;
const SCROLL_TEXT_PAD_LEFT_DIP: f32 = 122.0;
const SCROLL_EXTRA_MAX_H_DIP: f32 = 220.0;
const SCROLL_CLOSE_TOP_DIP: f32 = 64.0;
const SCROLL_CLOSE_RIGHT_DIP: f32 = 92.0;

const BUBBLE_MIN_W_DIP: f32 = 110.0;
const BUBBLE_MAX_W_DIP: f32 = 290.0;
const BUBBLE_PAD_TOP_DIP: f32 = 11.0;
const BUBBLE_PAD_RIGHT_DIP: f32 = 28.0;
const BUBBLE_PAD_BOTTOM_DIP: f32 = 10.0;
const BUBBLE_PAD_LEFT_DIP: f32 = 14.0;
const BUBBLE_LOAD_PAD_Y_DIP: f32 = 9.0;
const BUBBLE_LOAD_PAD_X_DIP: f32 = 15.0;
const BUBBLE_EXTRA_MAX_H_DIP: f32 = 210.0;
const BUBBLE_RADIUS_DIP: f32 = 16.0;
const BUBBLE_CLOSE_TOP_DIP: f32 = 6.0;
const BUBBLE_CLOSE_RIGHT_DIP: f32 = 7.0;

const CLOSE_SIZE_DIP: f32 = 20.0;

const COPY_LOADING: &str = "reading...";
const COPY_OFFLINE: &str = "My lexicon cannot be reached right now.";
const COPY_NOT_FOUND: &str = "I found no entry for that word in my lexicon.";
const COPY_MORE: &str = "More »";
const COPY_LESS: &str = "« Less";
const COPY_CLOSE: &str = "×";

struct ScrollSprites {
    clean: Texture,
    top: Texture,
    mid: Texture,
    bot: Texture,
    medallion: Texture,
    feather: Texture,
}

fn scroll_sprites() -> &'static ScrollSprites {
    static SPRITES: OnceLock<ScrollSprites> = OnceLock::new();
    SPRITES.get_or_init(|| ScrollSprites {
        clean: Texture::from_png_bytes(BANNER_CLEAN_PNG),
        top: Texture::from_png_bytes(BANNER_TOP_PNG),
        mid: Texture::from_png_bytes(BANNER_MID_PNG),
        bot: Texture::from_png_bytes(BANNER_BOT_PNG),
        medallion: Texture::from_png_bytes(BANNER_MEDALLION_PNG),
        feather: Texture::from_png_bytes(BANNER_FEATHER_PNG),
    })
}

/// Bilinearly samples a straight-RGBA texture in premultiplied space so transparent edges never halo.
fn sample_premul_bilinear(tex: &Texture, u: f32, v: f32) -> [f32; 4] {
    if tex.width == 0 || tex.height == 0 || tex.rgba.len() < 4 {
        return [0.0; 4];
    }
    let u = u.clamp(0.0, (tex.width - 1) as f32);
    let v = v.clamp(0.0, (tex.height - 1) as f32);
    let x0 = u.floor() as u32;
    let y0 = v.floor() as u32;
    let x1 = (x0 + 1).min(tex.width - 1);
    let y1 = (y0 + 1).min(tex.height - 1);
    let fx = u - x0 as f32;
    let fy = v - y0 as f32;

    let fetch = |x: u32, y: u32| -> [f32; 4] {
        let idx = ((y as usize) * (tex.width as usize) + (x as usize)) * 4;
        let r = tex.rgba[idx] as f32;
        let g = tex.rgba[idx + 1] as f32;
        let b = tex.rgba[idx + 2] as f32;
        let a = tex.rgba[idx + 3] as f32;
        let af = a / 255.0;
        [b * af, g * af, r * af, a]
    };

    let c00 = fetch(x0, y0);
    let c10 = fetch(x1, y0);
    let c01 = fetch(x0, y1);
    let c11 = fetch(x1, y1);

    let w00 = (1.0 - fx) * (1.0 - fy);
    let w10 = fx * (1.0 - fy);
    let w01 = (1.0 - fx) * fy;
    let w11 = fx * fy;

    [
        c00[0] * w00 + c10[0] * w10 + c01[0] * w01 + c11[0] * w11,
        c00[1] * w00 + c10[1] * w10 + c01[1] * w01 + c11[1] * w11,
        c00[2] * w00 + c10[2] * w10 + c01[2] * w01 + c11[2] * w11,
        c00[3] * w00 + c10[3] * w10 + c01[3] * w01 + c11[3] * w11,
    ]
}

#[allow(clippy::too_many_arguments)]
fn blit_texture_rect_premul(
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    tex: &Texture,
    sx: f32,
    sy: f32,
    sw: f32,
    sh: f32,
    dx: f32,
    dy: f32,
    dw: f32,
    dh: f32,
) {
    if dw <= 0.0 || dh <= 0.0 || sw <= 0.0 || sh <= 0.0 {
        return;
    }
    let x_start = dx.floor().max(0.0) as i32;
    let y_start = dy.floor().max(0.0) as i32;
    let x_end = (dx + dw).ceil().min(dst_w as f32) as i32;
    let y_end = (dy + dh).ceil().min(dst_h as f32) as i32;
    if x_start >= x_end || y_start >= y_end {
        return;
    }
    for py in y_start..y_end {
        let vy = ((py as f32 + 0.5) - dy) / dh;
        let v = sy + vy * sh - 0.5;
        for px in x_start..x_end {
            let ux = ((px as f32 + 0.5) - dx) / dw;
            let u = sx + ux * sw - 0.5;
            let [bf, gf, rf, af] = sample_premul_bilinear(tex, u, v);
            let a = af.round().clamp(0.0, 255.0) as u8;
            if a == 0 {
                continue;
            }
            let b = (bf.round().clamp(0.0, 255.0) as u8).min(a);
            let g = (gf.round().clamp(0.0, 255.0) as u8).min(a);
            let r = (rf.round().clamp(0.0, 255.0) as u8).min(a);
            blend_premul_pixel(dst, dst_w, dst_h, px, py, b, g, r, a);
        }
    }
}

fn draw_scroll_background(dst: &mut [u8], w: u32, h: u32, unfurled: bool) {
    let sp = scroll_sprites();
    if !unfurled {
        blit_texture_rect_premul(
            dst,
            w,
            h,
            &sp.clean,
            0.0,
            0.0,
            sp.clean.width as f32,
            sp.clean.height as f32,
            0.0,
            0.0,
            w as f32,
            h as f32,
        );
        return;
    }

    // Exact integer-pixel adjacent 9-slice rectangles matching src/ui/DictionaryCard.js.
    let cw = w as i32;
    let ch = h as i32;
    let px_scale = (w as f32) / 1024.0;
    let top_px = (134.0 * px_scale).round() as i32;
    let bot_px = (69.0 * px_scale).round() as i32;
    let mid_px = (ch - top_px - bot_px).max(0);
    let actual_bot_px = (ch - (top_px + mid_px)).max(0);

    blit_texture_rect_premul(
        dst,
        w,
        h,
        &sp.top,
        0.0,
        0.0,
        sp.top.width as f32,
        (sp.top.height.saturating_sub(1)).max(1) as f32,
        0.0,
        0.0,
        cw as f32,
        top_px as f32,
    );
    if mid_px > 0 {
        blit_texture_rect_premul(
            dst,
            w,
            h,
            &sp.mid,
            0.0,
            4.0,
            sp.mid.width as f32,
            (sp.mid.height.saturating_sub(8)).max(1) as f32,
            0.0,
            top_px as f32,
            cw as f32,
            mid_px as f32,
        );
    }
    if actual_bot_px > 0 {
        blit_texture_rect_premul(
            dst,
            w,
            h,
            &sp.bot,
            0.0,
            1.0,
            sp.bot.width as f32,
            (sp.bot.height.saturating_sub(1)).max(1) as f32,
            0.0,
            (top_px + mid_px) as f32,
            cw as f32,
            actual_bot_px as f32,
        );
    }

    // Unstretched medallion (x=700, y=bottom-154) and feather (x=856, y=bottom-153).
    blit_texture_rect_premul(
        dst,
        w,
        h,
        &sp.medallion,
        0.0,
        0.0,
        sp.medallion.width as f32,
        sp.medallion.height as f32,
        700.0 * px_scale,
        (h as f32) - (270.0 - 116.0) * px_scale,
        (sp.medallion.width as f32) * px_scale,
        (sp.medallion.height as f32) * px_scale,
    );
    blit_texture_rect_premul(
        dst,
        w,
        h,
        &sp.feather,
        0.0,
        0.0,
        sp.feather.width as f32,
        sp.feather.height as f32,
        856.0 * px_scale,
        (h as f32) - (270.0 - 117.0) * px_scale,
        (sp.feather.width as f32) * px_scale,
        (sp.feather.height as f32) * px_scale,
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CardTheme {
    Scroll,
    #[default]
    Bubble,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SideAnchor {
    pub below: bool,
    pub top: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardAction {
    None,
    Close,
    ToggleMore,
}

enum ExtraItem {
    Pos { text: String, h_px: f32, top_gap: f32 },
    Sense {
        index_label: String,
        definition: String,
        example: Option<String>,
        def_h_px: f32,
        ex_h_px: f32,
    },
}

struct ExtraLayout {
    items: Vec<ExtraItem>,
    total_content_h: f32,
    visible_h: f32,
    max_scroll: f32,
}

pub struct CardState {
    open: bool,
    theme: CardTheme,
    place_right: bool,
    side_anchor: Option<SideAnchor>,
    loading: bool,
    result: Option<Result<DictEntry, LookupError>>,
    expanded: bool,
    scroll_offset: f32,
    max_scroll: f32,
    dirty: bool,
    last_dpi: f32,
    width: u32,
    height: u32,
    body_height: u32,
    buffer: Vec<u8>,
    close_rect: Option<Rect>,
    more_rect: Option<Rect>,
}

impl CardState {
    pub fn new() -> Self {
        Self {
            open: false,
            theme: CardTheme::Bubble,
            place_right: false,
            side_anchor: None,
            loading: false,
            result: None,
            expanded: false,
            scroll_offset: 0.0,
            max_scroll: 0.0,
            dirty: true,
            last_dpi: 1.0,
            width: 0,
            height: 0,
            body_height: 0,
            buffer: Vec::new(),
            close_rect: None,
            more_rect: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn set_theme(&mut self, theme: CardTheme) {
        if self.theme == theme {
            return;
        }
        self.theme = theme;
        if theme != CardTheme::Scroll {
            self.side_anchor = None;
        }
        self.width = 0;
        self.height = 0;
        self.body_height = 0;
        self.close_rect = None;
        self.more_rect = None;
        self.dirty = true;
    }

    pub fn set_place_right(&mut self, right: bool) {
        if self.place_right == right {
            return;
        }
        self.place_right = right;
        if self.theme == CardTheme::Bubble {
            self.dirty = true;
        }
    }

    pub fn set_side_anchor(&mut self, anchor: Option<SideAnchor>) {
        self.side_anchor = anchor;
    }

    pub fn show_loading(&mut self) {
        self.open = true;
        self.loading = true;
        self.result = None;
        self.expanded = false;
        self.scroll_offset = 0.0;
        self.max_scroll = 0.0;
        self.close_rect = None;
        self.more_rect = None;
        self.dirty = true;
    }

    pub fn show_result(&mut self, res: Result<DictEntry, LookupError>) {
        self.open = true;
        self.loading = false;
        self.result = Some(res);
        self.expanded = false;
        self.scroll_offset = 0.0;
        self.max_scroll = 0.0;
        self.dirty = true;
    }

    pub fn close(&mut self) {
        if !self.open {
            return;
        }
        self.open = false;
        self.loading = false;
        self.expanded = false;
        self.scroll_offset = 0.0;
        self.max_scroll = 0.0;
        self.side_anchor = None;
        self.close_rect = None;
        self.more_rect = None;
        self.dirty = true;
    }

    pub fn scroll(&mut self, delta_y: f32) {
        if !self.expanded || self.max_scroll <= 0.0 || !delta_y.is_finite() {
            return;
        }
        let next = (self.scroll_offset + delta_y).clamp(0.0, self.max_scroll);
        if (next - self.scroll_offset).abs() > 0.25 {
            self.scroll_offset = next;
            self.dirty = true;
        }
    }

    pub fn toggle_more(&mut self) {
        if !self.has_more_button() {
            return;
        }
        self.expanded = !self.expanded;
        self.scroll_offset = 0.0;
        self.dirty = true;
    }

    pub fn hit_test(&self, px: i32, py: i32) -> CardAction {
        if !self.open {
            return CardAction::None;
        }
        if let Some(r) = self.close_rect {
            if r.contains(px, py) {
                return CardAction::Close;
            }
        }
        if let Some(r) = self.more_rect {
            if r.contains(px, py) {
                return CardAction::ToggleMore;
            }
        }
        CardAction::None
    }

    pub fn anchor_position(
        &self,
        oz_x: i32,
        oz_y: i32,
        vw: i32,
        vh: i32,
        dpi_scale: f32,
    ) -> (i32, i32) {
        let s = dpi_scale.max(0.5);
        let (w, h) = if !self.dirty
            && self.width > 0
            && self.body_height > 0
            && (self.last_dpi - s).abs() < 0.01
        {
            (self.width as i32, self.body_height as i32)
        } else if self.theme == CardTheme::Scroll {
            (
                (SCROLL_WIDTH_DIP * s).round() as i32,
                (SCROLL_COMPACT_HEIGHT_DIP * s).round() as i32,
            )
        } else {
            ((220.0 * s).round() as i32, (56.0 * s).round() as i32)
        };

        let (raw_x, raw_y, min_x, max_x, mut min_y, mut max_y) = match self.theme {
            CardTheme::Scroll => {
                let gap = (SCROLL_GAP_DIP * s).round() as i32;
                let pad_x = (SCROLL_PAD_X_DIP * s).round() as i32;
                let pad_top = (SCROLL_PAD_TOP_DIP * s).round() as i32;
                let pad_bot = (SCROLL_PAD_BOTTOM_DIP * s).round() as i32;
                let place_right = oz_x - w - gap < pad_x;
                let rx = if place_right { oz_x + gap } else { oz_x - w - gap };
                let ry = (oz_y as f32 - (h as f32) * SCROLL_ANCHOR_Y).round() as i32;
                (rx, ry, pad_x, vw - w - pad_x, pad_top, vh - h - pad_bot)
            }
            CardTheme::Bubble => {
                let margin = (MARGIN_DIP * s).round() as i32;
                let tail_x = (TAIL_OFFSET_X_DIP * s).round() as i32;
                let tail_y = (TAIL_OFFSET_Y_DIP * s).round() as i32;
                let place_right = oz_x - w - tail_x < margin;
                let rx = if place_right {
                    oz_x + tail_x
                } else {
                    oz_x - w - tail_x
                };
                let ry = oz_y - h - tail_y;
                (rx, ry, margin, vw - w - margin, margin, vh - h - margin)
            }
        };

        if self.theme == CardTheme::Scroll {
            if let Some(anchor) = self.side_anchor {
                let band_gap = (10.0 * s).round() as i32;
                if anchor.below && oz_y >= anchor.bottom {
                    min_y = min_y.max((anchor.bottom + band_gap).min(max_y));
                } else if !anchor.below && oz_y <= anchor.top {
                    max_y = max_y.min((anchor.top - h - band_gap).max(min_y));
                }
            }
        }

        let x = raw_x.clamp(min_x.min(max_x), max_x.max(min_x));
        let y = raw_y.clamp(min_y.min(max_y), max_y.max(min_y));
        (x, y)
    }

    pub fn render(&mut self, dpi_scale: f32) -> Option<(u32, u32, &[u8])> {
        if !self.open {
            return None;
        }
        let s = dpi_scale.max(0.5);
        if !self.dirty && (self.last_dpi - s).abs() < 1e-4 && !self.buffer.is_empty() {
            return None;
        }

        match self.theme {
            CardTheme::Scroll => self.render_scroll(s),
            CardTheme::Bubble => self.render_bubble(s),
        }

        self.dirty = false;
        self.last_dpi = s;
        Some((self.width, self.height, &self.buffer))
    }

    fn primary_text(&self) -> &str {
        if self.loading {
            return COPY_LOADING;
        }
        match &self.result {
            Some(Ok(entry)) => entry.primary.definition.as_str(),
            Some(Err(LookupError::Offline)) => COPY_OFFLINE,
            Some(Err(LookupError::NotFound | LookupError::Invalid)) | None => COPY_NOT_FOUND,
        }
    }

    fn has_more_button(&self) -> bool {
        !self.loading
            && matches!(
                &self.result,
                Some(Ok(entry)) if entry.total_definitions > 1
            )
    }

    fn meanings(&self) -> Option<&[Meaning]> {
        if self.loading {
            return None;
        }
        match &self.result {
            Some(Ok(entry)) => Some(&entry.meanings),
            _ => None,
        }
    }

    fn measure_extra(
        &self,
        meanings: &[Meaning],
        content_w: f32,
        max_h: f32,
        pos_style: &TextStyle<'_>,
        def_style: &TextStyle<'_>,
        ex_style: &TextStyle<'_>,
        s: f32,
    ) -> ExtraLayout {
        let indent = 22.0 * s;
        let def_w = (content_w - indent).max(16.0);
        let mut items = Vec::new();
        let mut total_h = 0.0f32;

        for (mi, m) in meanings.iter().enumerate() {
            if !m.part_of_speech.is_empty() {
                let top_gap = if mi == 0 { 0.0 } else { 6.0 * s };
                let (_, ph) = measure_text_layout(&m.part_of_speech, pos_style, content_w, 400.0 * s);
                let h_px = ph.max(pos_style.font_size_px * 1.25);
                total_h += top_gap + h_px + 3.0 * s;
                items.push(ExtraItem::Pos {
                    text: m.part_of_speech.clone(),
                    h_px,
                    top_gap,
                });
            }
            for (di, d) in m.definitions.iter().enumerate() {
                let index_label = format!("{}.", di + 1);
                let (_, dh) = measure_text_layout(&d.definition, def_style, def_w, 1200.0 * s);
                let def_h_px = dh.max(def_style.line_height_px.unwrap_or(def_style.font_size_px * 1.4));
                let ex_quoted = d.example.as_ref().map(|e| format!("\"{e}\""));
                let ex_h_px = if let Some(ref eq) = ex_quoted {
                    let (_, eh) = measure_text_layout(eq, ex_style, def_w, 600.0 * s);
                    eh.max(ex_style.line_height_px.unwrap_or(ex_style.font_size_px * 1.35)) + 2.0 * s
                } else {
                    0.0
                };
                total_h += def_h_px + ex_h_px + 4.0 * s;
                items.push(ExtraItem::Sense {
                    index_label,
                    definition: d.definition.clone(),
                    example: ex_quoted,
                    def_h_px,
                    ex_h_px,
                });
            }
        }

        let visible_h = total_h.min(max_h);
        let max_scroll = (total_h - visible_h).max(0.0);
        ExtraLayout {
            items,
            total_content_h: total_h,
            visible_h,
            max_scroll,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_extra(
        &self,
        canvas: &PremulCanvas,
        extra: &ExtraLayout,
        x: f32,
        y: f32,
        content_w: f32,
        pos_style: &TextStyle<'_>,
        def_style: &TextStyle<'_>,
        ex_style: &TextStyle<'_>,
        s: f32,
    ) {
        let indent = 22.0 * s;
        let def_w = (content_w - indent).max(16.0);
        canvas.push_clip(x, y, content_w, extra.visible_h);
        let mut cursor_y = y - self.scroll_offset;
        for item in &extra.items {
            match item {
                ExtraItem::Pos {
                    text,
                    h_px,
                    top_gap,
                } => {
                    cursor_y += *top_gap;
                    canvas.draw_text(text, x, cursor_y, content_w, *h_px + 2.0 * s, pos_style);
                    cursor_y += *h_px + 3.0 * s;
                }
                ExtraItem::Sense {
                    index_label,
                    definition,
                    example,
                    def_h_px,
                    ex_h_px,
                } => {
                    canvas.draw_text(index_label, x, cursor_y, indent - 2.0 * s, *def_h_px + 2.0 * s, def_style);
                    canvas.draw_text(definition, x + indent, cursor_y, def_w, *def_h_px + 2.0 * s, def_style);
                    cursor_y += *def_h_px;
                    if let Some(ref ex) = example {
                        cursor_y += 2.0 * s;
                        canvas.draw_text(ex, x + indent, cursor_y, def_w, *ex_h_px + 2.0 * s, ex_style);
                        cursor_y += (*ex_h_px - 2.0 * s).max(0.0);
                    }
                    cursor_y += 4.0 * s;
                }
            }
        }
        canvas.pop_clip();
        let _ = extra.total_content_h;
    }

    fn render_scroll(&mut self, s: f32) {
        self.close_rect = None;
        self.more_rect = None;
        let w_px = (SCROLL_WIDTH_DIP * s).round().max(1.0) as u32;
        let pad_top = SCROLL_TEXT_PAD_TOP_DIP * s;
        let pad_right = SCROLL_TEXT_PAD_RIGHT_DIP * s;
        let pad_bot = SCROLL_TEXT_PAD_BOTTOM_DIP * s;
        let pad_left = SCROLL_TEXT_PAD_LEFT_DIP * s;
        let content_w = (w_px as f32 - pad_left - pad_right).max(16.0);

        let text_color = if self.loading {
            [0x5a, 0x43, 0x7a]
        } else {
            [0x3c, 0x26, 0x59]
        };
        let text_style = TextStyle {
            font_family: "Georgia",
            font_size_px: 13.5 * s,
            weight: DWRITE_FONT_WEIGHT_BOLD,
            style: DWRITE_FONT_STYLE_ITALIC,
            rgb: text_color,
            alpha: 1.0,
            h_align: TextHAlign::Center,
            v_align: TextVAlign::Top,
            line_height_px: Some(13.5 * 1.38 * s),
            wrap: true,
        };
        let pos_style = TextStyle {
            font_family: "Georgia",
            font_size_px: 12.0 * s,
            weight: DWRITE_FONT_WEIGHT_BOLD,
            style: DWRITE_FONT_STYLE_ITALIC,
            rgb: [0x5c, 0x42, 0x8c],
            alpha: 1.0,
            h_align: TextHAlign::Left,
            v_align: TextVAlign::Top,
            line_height_px: Some(12.0 * 1.3 * s),
            wrap: true,
        };
        let def_style = TextStyle {
            font_family: "Georgia",
            font_size_px: 12.5 * s,
            weight: DWRITE_FONT_WEIGHT_BOLD,
            style: DWRITE_FONT_STYLE_ITALIC,
            rgb: [0x3c, 0x26, 0x59],
            alpha: 1.0,
            h_align: TextHAlign::Left,
            v_align: TextVAlign::Top,
            line_height_px: Some(12.5 * 1.4 * s),
            wrap: true,
        };
        let ex_style = TextStyle {
            font_family: "Georgia",
            font_size_px: 12.0 * s,
            weight: DWRITE_FONT_WEIGHT_NORMAL,
            style: DWRITE_FONT_STYLE_ITALIC,
            rgb: [0x6b, 0x56, 0x82],
            alpha: 1.0,
            h_align: TextHAlign::Left,
            v_align: TextVAlign::Top,
            line_height_px: Some(12.0 * 1.35 * s),
            wrap: true,
        };
        let more_style = TextStyle {
            font_family: "Georgia",
            font_size_px: 12.0 * s,
            weight: DWRITE_FONT_WEIGHT_BOLD,
            style: DWRITE_FONT_STYLE_NORMAL,
            rgb: [0x5a, 0x40, 0x88],
            alpha: 1.0,
            h_align: TextHAlign::Right,
            v_align: TextVAlign::Center,
            line_height_px: Some(12.0 * 1.2 * s),
            wrap: false,
        };

        let primary = self.primary_text().to_string();
        let (_, primary_h_raw) = measure_text_layout(&primary, &text_style, content_w, 1200.0 * s);
        let primary_h = primary_h_raw.max(text_style.line_height_px.unwrap_or(18.6 * s));

        let extra_layout = if self.expanded {
            self.meanings().map(|m| {
                self.measure_extra(m, content_w, SCROLL_EXTRA_MAX_H_DIP * s, &pos_style, &def_style, &ex_style, s)
            })
        } else {
            None
        };
        self.max_scroll = extra_layout.as_ref().map(|e| e.max_scroll).unwrap_or(0.0);
        self.scroll_offset = self.scroll_offset.clamp(0.0, self.max_scroll);

        let has_more = self.has_more_button();
        let more_label = if self.expanded { COPY_LESS } else { COPY_MORE };
        let (more_w, more_h) = if has_more {
            let (mw, mh) = measure_text_layout(more_label, &more_style, content_w, 40.0 * s);
            (mw.max(44.0 * s), mh.max(16.0 * s))
        } else {
            (0.0, 0.0)
        };

        let extra_block_h = extra_layout
            .as_ref()
            .map(|e| 8.0 * s + 8.0 * s + e.visible_h)
            .unwrap_or(0.0);
        let footer_block_h = if has_more { 3.0 * s + more_h } else { 0.0 };
        let natural_h = pad_top + primary_h + extra_block_h + footer_block_h + pad_bot;
        let unfurled = self.expanded || natural_h > SCROLL_UNFURL_THRESHOLD_DIP * s;
        let h_px = natural_h.max(SCROLL_COMPACT_HEIGHT_DIP * s).ceil() as u32;

        let mut bg = vec![0u8; (w_px as usize) * (h_px as usize) * 4];
        draw_scroll_background(&mut bg, w_px, h_px, unfurled);

        if let Some(canvas) = PremulCanvas::new(w_px, h_px) {
            let mut cy = pad_top;
            if self.loading {
                let avail_h = (h_px as f32 - pad_top - pad_bot).max(primary_h);
                cy = pad_top + (avail_h - primary_h) * 0.5;
            }
            canvas.draw_text(&primary, pad_left, cy, content_w, primary_h + 2.0 * s, &text_style);
            cy += primary_h;

            if let Some(ref extra) = extra_layout {
                cy += 8.0 * s;
                canvas.fill_line(
                    pad_left,
                    cy,
                    pad_left + content_w,
                    cy,
                    1.0 * s,
                    [178, 146, 86],
                    0.45,
                );
                cy += 8.0 * s;
                self.draw_extra(&canvas, extra, pad_left, cy, content_w, &pos_style, &def_style, &ex_style, s);
                cy += extra.visible_h;
            }

            if has_more {
                cy += 3.0 * s;
                let mx = pad_left + content_w - more_w;
                canvas.draw_text(more_label, mx, cy, more_w, more_h, &more_style);
                self.more_rect = Some(Rect {
                    x: (mx - 4.0 * s).floor() as i32,
                    y: (cy - 2.0 * s).floor() as i32,
                    w: (more_w + 8.0 * s).ceil() as i32,
                    h: (more_h + 4.0 * s).ceil() as i32,
                });
            } else {
                self.more_rect = None;
            }

            if !self.loading {
                let close_x = w_px as f32 - (SCROLL_CLOSE_RIGHT_DIP + CLOSE_SIZE_DIP) * s;
                let close_y = SCROLL_CLOSE_TOP_DIP * s;
                let close_sz = CLOSE_SIZE_DIP * s;
                let close_style = TextStyle {
                    font_family: "Segoe UI",
                    font_size_px: 14.0 * s,
                    weight: DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    style: DWRITE_FONT_STYLE_NORMAL,
                    rgb: [0x7a, 0x60, 0x94],
                    alpha: 1.0,
                    h_align: TextHAlign::Center,
                    v_align: TextVAlign::Center,
                    line_height_px: Some(close_sz),
                    wrap: false,
                };
                canvas.draw_text(COPY_CLOSE, close_x, close_y, close_sz, close_sz, &close_style);
                self.close_rect = Some(Rect {
                    x: close_x.floor() as i32,
                    y: close_y.floor() as i32,
                    w: close_sz.ceil() as i32,
                    h: close_sz.ceil() as i32,
                });
            } else {
                self.close_rect = None;
            }

            canvas.finish_composite_onto(&mut bg, w_px, h_px, 0, 0);
        }

        self.width = w_px;
        self.height = h_px;
        self.body_height = h_px;
        self.buffer = bg;
    }

    fn render_bubble(&mut self, s: f32) {
        self.close_rect = None;
        self.more_rect = None;
        let pad_top = if self.loading {
            BUBBLE_LOAD_PAD_Y_DIP * s
        } else {
            BUBBLE_PAD_TOP_DIP * s
        };
        let pad_right = if self.loading {
            BUBBLE_LOAD_PAD_X_DIP * s
        } else {
            BUBBLE_PAD_RIGHT_DIP * s
        };
        let pad_bot = if self.loading {
            BUBBLE_LOAD_PAD_Y_DIP * s
        } else {
            BUBBLE_PAD_BOTTOM_DIP * s
        };
        let pad_left = if self.loading {
            BUBBLE_LOAD_PAD_X_DIP * s
        } else {
            BUBBLE_PAD_LEFT_DIP * s
        };

        let max_content_w = (BUBBLE_MAX_W_DIP * s - pad_left - pad_right).max(16.0);
        let text_color = if self.loading {
            [0x57, 0x60, 0x6a]
        } else {
            [0x1f, 0x23, 0x28]
        };
        let text_style = TextStyle {
            font_family: "Segoe UI",
            font_size_px: 13.5 * s,
            weight: DWRITE_FONT_WEIGHT_MEDIUM,
            style: DWRITE_FONT_STYLE_NORMAL,
            rgb: text_color,
            alpha: 1.0,
            h_align: TextHAlign::Left,
            v_align: TextVAlign::Top,
            line_height_px: Some(13.5 * 1.45 * s),
            wrap: true,
        };
        let pos_style = TextStyle {
            font_family: "Segoe UI",
            font_size_px: 12.0 * s,
            weight: DWRITE_FONT_WEIGHT_SEMI_BOLD,
            style: DWRITE_FONT_STYLE_ITALIC,
            rgb: [0x57, 0x60, 0x6a],
            alpha: 1.0,
            h_align: TextHAlign::Left,
            v_align: TextVAlign::Top,
            line_height_px: Some(12.0 * 1.3 * s),
            wrap: true,
        };
        let def_style = TextStyle {
            font_family: "Segoe UI",
            font_size_px: 12.5 * s,
            weight: DWRITE_FONT_WEIGHT_NORMAL,
            style: DWRITE_FONT_STYLE_NORMAL,
            rgb: [0x1f, 0x23, 0x28],
            alpha: 1.0,
            h_align: TextHAlign::Left,
            v_align: TextVAlign::Top,
            line_height_px: Some(12.5 * 1.4 * s),
            wrap: true,
        };
        let ex_style = TextStyle {
            font_family: "Segoe UI",
            font_size_px: 12.0 * s,
            weight: DWRITE_FONT_WEIGHT_NORMAL,
            style: DWRITE_FONT_STYLE_ITALIC,
            rgb: [0x6e, 0x77, 0x81],
            alpha: 1.0,
            h_align: TextHAlign::Left,
            v_align: TextVAlign::Top,
            line_height_px: Some(12.0 * 1.35 * s),
            wrap: true,
        };
        let more_style = TextStyle {
            font_family: "Segoe UI",
            font_size_px: 12.0 * s,
            weight: DWRITE_FONT_WEIGHT_SEMI_BOLD,
            style: DWRITE_FONT_STYLE_NORMAL,
            rgb: [0x3b, 0x5b, 0xdb],
            alpha: 1.0,
            h_align: TextHAlign::Right,
            v_align: TextVAlign::Center,
            line_height_px: Some(12.0 * 1.2 * s),
            wrap: false,
        };

        let primary = self.primary_text().to_string();
        let (pw_raw, ph_raw) = measure_text_layout(&primary, &text_style, max_content_w, 1200.0 * s);
        let content_w = if self.expanded {
            max_content_w
        } else {
            pw_raw
                .max(BUBBLE_MIN_W_DIP * s - pad_left - pad_right)
                .min(max_content_w)
                .ceil()
        };
        let primary_h = ph_raw.max(text_style.line_height_px.unwrap_or(19.5 * s));

        let extra_layout = if self.expanded {
            self.meanings().map(|m| {
                self.measure_extra(m, content_w, BUBBLE_EXTRA_MAX_H_DIP * s, &pos_style, &def_style, &ex_style, s)
            })
        } else {
            None
        };
        self.max_scroll = extra_layout.as_ref().map(|e| e.max_scroll).unwrap_or(0.0);
        self.scroll_offset = self.scroll_offset.clamp(0.0, self.max_scroll);

        let has_more = self.has_more_button();
        let more_label = if self.expanded { COPY_LESS } else { COPY_MORE };
        let (more_w, more_h) = if has_more {
            let (mw, mh) = measure_text_layout(more_label, &more_style, content_w, 40.0 * s);
            (mw.max(44.0 * s), mh.max(16.0 * s))
        } else {
            (0.0, 0.0)
        };

        let w_px = (content_w + pad_left + pad_right)
            .max(BUBBLE_MIN_W_DIP * s)
            .min(BUBBLE_MAX_W_DIP * s)
            .ceil() as u32;
        let extra_block_h = extra_layout
            .as_ref()
            .map(|e| 8.0 * s + 8.0 * s + e.visible_h)
            .unwrap_or(0.0);
        let footer_block_h = if has_more { 6.0 * s + more_h } else { 0.0 };
        let body_h_px = (pad_top + primary_h + extra_block_h + footer_block_h + pad_bot).ceil() as u32;
        let tail_h_px = (TAIL_PROTRUDE_DIP * s).ceil() as u32;
        let total_h_px = body_h_px + tail_h_px;

        let Some(canvas) = PremulCanvas::new(w_px, total_h_px) else {
            self.width = w_px;
            self.height = total_h_px;
            self.body_height = body_h_px;
            self.buffer = vec![0u8; (w_px as usize) * (total_h_px as usize) * 4];
            return;
        };

        // White rounded card with subtle 1px border (0 0 0 1px rgba(0,0,0,0.06)).
        canvas.fill_rounded_rect(
            0.0,
            0.0,
            w_px as f32,
            body_h_px as f32,
            BUBBLE_RADIUS_DIP * s,
            [255, 255, 255],
            1.0,
        );
        canvas.stroke_rounded_rect(
            0.5 * s,
            0.5 * s,
            (w_px as f32 - s).max(1.0),
            (body_h_px as f32 - s).max(1.0),
            (BUBBLE_RADIUS_DIP * s - 0.5 * s).max(0.0),
            1.0 * s,
            [0, 0, 0],
            0.06,
        );

        // Pointer tail matching SVG viewBox="0 0 18 12", path="M2,0 L16,12 L10,0 Z" at right: 22px, bottom: -9px
        // (mirrored to left: 22px with scaleX(-1) when place_right == true).
        let tail_y0 = body_h_px as f32 - 3.0 * s;
        if self.place_right {
            let tail_x0 = 22.0 * s;
            canvas.fill_triangle(
                (tail_x0 + 16.0 * s, tail_y0),
                (tail_x0 + 2.0 * s, tail_y0 + 12.0 * s),
                (tail_x0 + 8.0 * s, tail_y0),
                [255, 255, 255],
                1.0,
            );
        } else {
            let tail_x0 = (w_px as f32 - (22.0 + 18.0) * s).max(BUBBLE_RADIUS_DIP * s);
            canvas.fill_triangle(
                (tail_x0 + 2.0 * s, tail_y0),
                (tail_x0 + 16.0 * s, tail_y0 + 12.0 * s),
                (tail_x0 + 10.0 * s, tail_y0),
                [255, 255, 255],
                1.0,
            );
        }

        let mut cy = pad_top;
        canvas.draw_text(&primary, pad_left, cy, content_w, primary_h + 2.0 * s, &text_style);
        cy += primary_h;

        if let Some(ref extra) = extra_layout {
            cy += 8.0 * s;
            canvas.fill_line(
                pad_left,
                cy,
                pad_left + content_w,
                cy,
                1.0 * s,
                [0xea, 0xee, 0xf2],
                1.0,
            );
            cy += 8.0 * s;
            self.draw_extra(&canvas, extra, pad_left, cy, content_w, &pos_style, &def_style, &ex_style, s);
            cy += extra.visible_h;
        }

        if has_more {
            cy += 6.0 * s;
            let mx = pad_left + content_w - more_w;
            canvas.draw_text(more_label, mx, cy, more_w, more_h, &more_style);
            self.more_rect = Some(Rect {
                x: (mx - 4.0 * s).floor() as i32,
                y: (cy - 2.0 * s).floor() as i32,
                w: (more_w + 8.0 * s).ceil() as i32,
                h: (more_h + 4.0 * s).ceil() as i32,
            });
        } else {
            self.more_rect = None;
        }

        if !self.loading {
            let close_x = w_px as f32 - (BUBBLE_CLOSE_RIGHT_DIP + CLOSE_SIZE_DIP) * s;
            let close_y = BUBBLE_CLOSE_TOP_DIP * s;
            let close_sz = CLOSE_SIZE_DIP * s;
            let close_style = TextStyle {
                font_family: "Segoe UI",
                font_size_px: 14.0 * s,
                weight: DWRITE_FONT_WEIGHT_SEMI_BOLD,
                style: DWRITE_FONT_STYLE_NORMAL,
                rgb: [0x8c, 0x95, 0x9f],
                alpha: 1.0,
                h_align: TextHAlign::Center,
                v_align: TextVAlign::Center,
                line_height_px: Some(close_sz),
                wrap: false,
            };
            canvas.draw_text(COPY_CLOSE, close_x, close_y, close_sz, close_sz, &close_style);
            self.close_rect = Some(Rect {
                x: close_x.floor() as i32,
                y: close_y.floor() as i32,
                w: close_sz.ceil() as i32,
                h: close_sz.ceil() as i32,
            });
        } else {
            self.close_rect = None;
        }

        self.width = w_px;
        self.height = total_h_px;
        self.body_height = body_h_px;
        self.buffer = canvas.finish_into_vec();
    }
}

impl Default for CardState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictionary::{Meaning, Sense};

    fn sample_multi_entry() -> DictEntry {
        DictEntry {
            word: "ephemeral".to_string(),
            primary: Sense {
                definition: "Lasting for a very short time.".to_string(),
                example: Some("ephemeral pleasures".to_string()),
            },
            primary_pos: "adjective".to_string(),
            meanings: vec![
                Meaning {
                    part_of_speech: "adjective".to_string(),
                    definitions: vec![
                        Sense {
                            definition: "Lasting for a very short time.".to_string(),
                            example: Some("ephemeral pleasures".to_string()),
                        },
                        Sense {
                            definition: "Short-lived and fleeting.".to_string(),
                            example: None,
                        },
                    ],
                },
                Meaning {
                    part_of_speech: "noun".to_string(),
                    definitions: vec![Sense {
                        definition: "An ephemeral plant or organism.".to_string(),
                        example: Some("desert ephemerals bloom quickly".to_string()),
                    }],
                },
            ],
            total_definitions: 3,
        }
    }

    fn assert_premul_bgra(buf: &[u8], w: u32, h: u32, label: &str) {
        assert_eq!(buf.len(), (w as usize) * (h as usize) * 4, "{label}: length mismatch");
        for (i, px) in buf.chunks_exact(4).enumerate() {
            let (b, g, r, a) = (px[0], px[1], px[2], px[3]);
            assert!(
                b <= a && g <= a && r <= a,
                "{label}: non-premultiplied pixel #{i} BGRA=({b},{g},{r},{a})"
            );
        }
    }

    #[test]
    fn scroll_anchor_clamps_above_or_below_selected_band() {
        let mut card = CardState::new();
        card.set_theme(CardTheme::Scroll);
        card.show_result(Ok(sample_multi_entry()));
        let (_w, h, _) = card.render(1.0).expect("initial scroll render");
        let h = h as i32;

        // below == true keeps y >= bottom + 10 when oz_y >= bottom
        card.set_side_anchor(Some(SideAnchor {
            below: true,
            top: 200,
            bottom: 240,
        }));
        let (_x, y_below) = card.anchor_position(800, 260, 1400, 900, 1.0);
        assert!(
            y_below >= 240 + 10,
            "expected y_below ({y_below}) >= 250 when oz_y >= bottom"
        );

        // below == false keeps y + h <= top - 10 when oz_y <= top
        card.set_side_anchor(Some(SideAnchor {
            below: false,
            top: 300,
            bottom: 340,
        }));
        let (_x, y_above) = card.anchor_position(800, 280, 1400, 900, 1.0);
        assert!(
            y_above + h <= 300 - 10,
            "expected y_above ({y_above}) + h ({h}) <= 290 when oz_y <= top"
        );

        // Clearing side_anchor removes the Y lock
        card.set_side_anchor(None);
        let (_x, y_free) = card.anchor_position(800, 280, 1400, 900, 1.0);
        assert!(
            y_free + h > 300 - 10,
            "expected cleared side_anchor to allow y_free ({y_free}) + h ({h}) > 290"
        );
    }

    #[test]
    fn card_render_produces_premultiplied_bgra_and_caches_when_clean() {
        let mut card = CardState::new();

        for theme in [CardTheme::Scroll, CardTheme::Bubble] {
            card.set_theme(theme);

            // Loading state
            card.show_loading();
            let (w, h, buf) = card.render(1.0).expect("loading render");
            assert!(w > 0 && h > 0);
            assert_premul_bgra(buf, w, h, "loading");
            assert!(card.render(1.0).is_none(), "second clean render must return None");

            // Short definition
            card.show_result(Ok(sample_multi_entry()));
            let (w, h, buf) = card.render(1.0).expect("short def render");
            assert!(w > 0 && h > 0);
            assert_premul_bgra(buf, w, h, "short def");
            assert!(card.render(1.0).is_none(), "clean short def render must return None");

            // Unfurled More »
            card.toggle_more();
            let (w_exp, h_exp, buf_exp) = card.render(1.0).expect("expanded render");
            assert!(w_exp > 0 && h_exp > h, "expanded height {h_exp} should exceed compact {h}");
            assert_premul_bgra(buf_exp, w_exp, h_exp, "expanded");
            assert!(card.render(1.0).is_none(), "clean expanded render must return None");
        }
    }

    #[test]
    fn card_hit_test_close_and_more() {
        let mut card = CardState::new();
        card.set_theme(CardTheme::Scroll);
        card.show_result(Ok(sample_multi_entry()));
        let (_w, _h, _) = card.render(1.0).expect("scroll render for hit test");

        let close_rect = card.close_rect.expect("close_rect should exist");
        let more_rect = card.more_rect.expect("more_rect should exist");

        assert_eq!(
            card.hit_test(close_rect.x + close_rect.w / 2, close_rect.y + close_rect.h / 2),
            CardAction::Close
        );
        assert_eq!(
            card.hit_test(more_rect.x + more_rect.w / 2, more_rect.y + more_rect.h / 2),
            CardAction::ToggleMore
        );
        assert_eq!(card.hit_test(280, 90), CardAction::None);
    }

    #[test]
    fn anchor_position_ignores_stale_dimensions_after_theme_change() {
        let mut card = CardState::new();
        card.set_theme(CardTheme::Scroll);
        card.show_result(Ok(sample_multi_entry()));
        let (sw, sh, _) = card.render(1.0).expect("scroll render");
        assert_eq!((sw, sh), (560, 148));

        // Switch to Bubble without re-rendering: anchor_position must not reuse Scroll's 560x148.
        card.set_theme(CardTheme::Bubble);
        let (bx, by) = card.anchor_position(800, 400, 1400, 900, 1.0);
        assert_eq!((bx, by), (800 - 220 - 16, 400 - 56 - 18));

        // Render Bubble, then switch back to Scroll without re-rendering.
        let _ = card.render(1.0).expect("bubble render");
        card.set_theme(CardTheme::Scroll);
        let (sx, sy) = card.anchor_position(800, 400, 1400, 900, 1.0);
        assert_eq!(sx, 800 - 560 - (-28));
        assert_eq!(sy, (400.0f32 - 148.0 * 0.55).round() as i32);
    }

    #[test]
    fn bubble_tail_mirrors_for_place_right() {
        let mut card = CardState::new();
        card.set_theme(CardTheme::Bubble);
        card.show_result(Ok(sample_multi_entry()));

        let count_tail_halves = |buf: &[u8], w: u32, h: u32| -> (usize, usize) {
            let mut left = 0usize;
            let mut right = 0usize;
            for y in h.saturating_sub(6)..h {
                for x in 0..w {
                    let a = buf[((y * w + x) * 4 + 3) as usize];
                    if a > 200 {
                        if x < w / 2 {
                            left += 1;
                        } else {
                            right += 1;
                        }
                    }
                }
            }
            (left, right)
        };

        let (w, h, buf_left_card) = card.render(1.0).expect("default bubble render");
        assert_premul_bgra(buf_left_card, w, h, "bubble tail right");
        let (l0, r0) = count_tail_halves(buf_left_card, w, h);
        assert!(r0 > 0 && l0 == 0, "expected tail on bottom-right, got left={l0}, right={r0}");

        // Flip to place_right == true: marks dirty, mirrors tail to bottom-left.
        card.set_place_right(true);
        let (w2, h2, buf_right_card) = card.render(1.0).expect("mirrored bubble render");
        assert_eq!((w, h), (w2, h2));
        assert_premul_bgra(buf_right_card, w2, h2, "bubble tail left");
        let (l1, r1) = count_tail_halves(buf_right_card, w2, h2);
        assert!(l1 > 0 && r1 == 0, "expected tail on bottom-left, got left={l1}, right={r1}");

        // Clean cache and no-op set_place_right keep render returning None.
        assert!(card.render(1.0).is_none());
        card.set_place_right(true);
        assert!(card.render(1.0).is_none());
    }

    #[test]
    fn anchor_position_hidpi_1_5x_beside_oz_and_respects_side_anchor() {
        let dpi = 1.5_f32;
        let vw_px = (1920.0 * dpi) as i32; // 2880 physical px
        let vh_px = (1080.0 * dpi) as i32; // 1620 physical px

        // Bubble anchored in physical work-area coordinates stays right beside Oz.
        let mut bubble = CardState::new();
        bubble.set_theme(CardTheme::Bubble);
        bubble.show_result(Ok(sample_multi_entry()));
        let (bw, bh, _) = bubble.render(dpi).expect("render bubble at 1.5x");
        let oz_x = 1800;
        let oz_y = 900;
        let (bx, by) = bubble.anchor_position(oz_x, oz_y, vw_px, vh_px, dpi);
        let tail_x = (TAIL_OFFSET_X_DIP * dpi).round() as i32;
        let tail_y = (TAIL_OFFSET_Y_DIP * dpi).round() as i32;
        assert_eq!(bx, oz_x - bw as i32 - tail_x);
        assert_eq!(by, oz_y - bubble.body_height as i32 - tail_y);
        assert!(bh >= bubble.body_height);

        // Scroll anchored in physical pixels respects SideAnchor above/below selected text band.
        let mut scroll = CardState::new();
        scroll.set_theme(CardTheme::Scroll);
        scroll.show_result(Ok(sample_multi_entry()));
        let (_, _, _) = scroll.render(dpi).expect("render scroll at 1.5x");
        let sh = scroll.body_height as i32;
        let band_gap = (10.0 * dpi).round() as i32;

        // Above band: card bottom must stay <= anchor.top - band_gap.
        scroll.set_side_anchor(Some(SideAnchor {
            below: false,
            top: 900,
            bottom: 940,
        }));
        let (_sx_a, sy_a) = scroll.anchor_position(1600, 860, vw_px, vh_px, dpi);
        assert!(
            sy_a + sh <= 900 - band_gap,
            "expected scroll bottom {} <= {}",
            sy_a + sh,
            900 - band_gap
        );

        // Below band: card top must stay >= anchor.bottom + band_gap.
        scroll.set_side_anchor(Some(SideAnchor {
            below: true,
            top: 120,
            bottom: 160,
        }));
        let (_sx_b, sy_b) = scroll.anchor_position(1600, 260, vw_px, vh_px, dpi);
        assert!(
            sy_b >= 160 + band_gap,
            "expected scroll top {} >= {}",
            sy_b,
            160 + band_gap
        );
    }
}
