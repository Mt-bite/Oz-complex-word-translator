//! Right-click MobMenu popup bitmap renderer targeting premultiplied BGRA.

use windows::Win32::Graphics::DirectWrite::{DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD};

use crate::text_dwrite::{measure_text_layout, PremulCanvas, TextHAlign, TextStyle, TextVAlign};

const MIN_WIDTH_DIP: f32 = 230.0;
const PAD_DIP: f32 = 6.0;
const BORDER_RADIUS_DIP: f32 = 14.0;
const ROW_PAD_X_DIP: f32 = 12.0;
const ROW_PAD_Y_DIP: f32 = 9.0;
const ROW_RADIUS_DIP: f32 = 9.0;
const ROW_GAP_DIP: f32 = 28.0;
const FONT_SIZE_DIP: f32 = 15.0;
const LINE_HEIGHT_DIP: f32 = 18.0;

pub struct MenuState;

impl MenuState {
    /// Renders the right-click "Switch mob" popup as a premultiplied BGRA bitmap.
    pub fn render_switch_mob(next_label: &str, hovered: bool, dpi_scale: f32) -> (u32, u32, Vec<u8>) {
        let s = dpi_scale.max(0.5);
        let font_px = FONT_SIZE_DIP * s;
        let line_h_px = LINE_HEIGHT_DIP * s;
        let pad_px = PAD_DIP * s;
        let row_pad_x = ROW_PAD_X_DIP * s;
        let row_pad_y = ROW_PAD_Y_DIP * s;
        let gap_px = ROW_GAP_DIP * s;

        let label_style = TextStyle {
            font_family: "Segoe UI",
            font_size_px: font_px,
            weight: DWRITE_FONT_WEIGHT_SEMI_BOLD,
            style: DWRITE_FONT_STYLE_NORMAL,
            rgb: [255, 255, 255],
            alpha: 1.0,
            h_align: TextHAlign::Left,
            v_align: TextVAlign::Center,
            line_height_px: Some(line_h_px),
            wrap: false,
        };
        let value_style = TextStyle {
            alpha: 0.85,
            h_align: TextHAlign::Right,
            ..label_style
        };

        let (left_w, left_h) = measure_text_layout("Switch mob", &label_style, 400.0 * s, line_h_px * 2.0);
        let (right_w, right_h) = measure_text_layout(next_label, &value_style, 400.0 * s, line_h_px * 2.0);

        let content_w = (left_w + gap_px + right_w + row_pad_x * 2.0).max(MIN_WIDTH_DIP * s - pad_px * 2.0);
        let content_h = left_h.max(right_h).max(line_h_px) + row_pad_y * 2.0;

        let w = (content_w + pad_px * 2.0).ceil().max(1.0) as u32;
        let h = (content_h + pad_px * 2.0).ceil().max(1.0) as u32;

        let Some(canvas) = PremulCanvas::new(w, h) else {
            return (w, h, vec![0u8; (w as usize) * (h as usize) * 4]);
        };

        // Background panel: rgba(44, 44, 46, 0.78) with 1px subtle inner border rgba(255,255,255,0.12)
        canvas.fill_rounded_rect(
            0.0,
            0.0,
            w as f32,
            h as f32,
            BORDER_RADIUS_DIP * s,
            [44, 44, 46],
            0.78,
        );
        canvas.stroke_rounded_rect(
            0.5 * s,
            0.5 * s,
            (w as f32 - s).max(1.0),
            (h as f32 - s).max(1.0),
            (BORDER_RADIUS_DIP * s - 0.5 * s).max(0.0),
            1.0 * s,
            [255, 255, 255],
            0.12,
        );

        if hovered {
            canvas.fill_rounded_rect(
                pad_px,
                pad_px,
                content_w,
                content_h,
                ROW_RADIUS_DIP * s,
                [255, 255, 255],
                0.10,
            );
        }

        let text_x = pad_px + row_pad_x;
        let text_y = pad_px + row_pad_y;
        let text_w = (content_w - row_pad_x * 2.0).max(1.0);
        let text_h = (content_h - row_pad_y * 2.0).max(1.0);
        canvas.draw_text("Switch mob", text_x, text_y, text_w, text_h, &label_style);
        canvas.draw_text(next_label, text_x, text_y, text_w, text_h, &value_style);

        let buf = canvas.finish_into_vec();
        (w, h, buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_render_produces_premultiplied_bgra_and_hover_state() {
        let (w1, h1, normal) = MenuState::render_switch_mob("Axolotl", false, 1.0);
        let (w2, h2, hover) = MenuState::render_switch_mob("Axolotl", true, 1.0);
        assert_eq!((w1, h1), (w2, h2));
        assert!(w1 >= 230 && h1 > 0);
        assert_eq!(normal.len(), (w1 * h1 * 4) as usize);
        for px in normal.chunks_exact(4).chain(hover.chunks_exact(4)) {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
        }
        assert_ne!(normal, hover, "hovered menu should differ from unhovered");
    }
}
