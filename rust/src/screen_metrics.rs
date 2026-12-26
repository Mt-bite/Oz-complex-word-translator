//! Screen/DPI projection math, card placement helpers, touch-pan tracking, and queue draining.

use std::sync::mpsc::Receiver;

use oz_complex_word_translator::card::CardTheme;
use oz_complex_word_translator::character::PIXELS_PER_UNIT;
use oz_complex_word_translator::settings::{MobKind, TextBoxStyle};

use crate::win32_window::WorkArea;

pub const CAMERA_FOV_DEG: f32 = 28.0;
pub const PET_HEIGHT_UNITS: f32 = 1.25;
pub const PET_HALF_WIDTH_UNITS: f32 = 1.1;
pub const PET_HALF_DEPTH_UNITS: f32 = 0.75;
pub const FLOOR_MARGIN_DIP: f32 = 8.0;

pub const BUBBLE_MARGIN_DIP: f32 = 10.0;
pub const BUBBLE_TAIL_OFFSET_X_DIP: f32 = 16.0;
pub const CARD_PAN_THRESHOLD_PX: i32 = 8;

pub fn should_dismiss_menu_outside(
    down: bool,
    prev_down: bool,
    pressed_since_last: bool,
    inside_menu: bool,
) -> bool {
    !inside_menu && ((down && !prev_down) || (!prev_down && pressed_since_last))
}

pub fn drain_latest<T>(first: T, rx: &Receiver<T>) -> T {
    let mut latest = first;
    while let Ok(newer) = rx.try_recv() {
        latest = newer;
    }
    latest
}

#[derive(Default)]
pub struct CardTouchState {
    pub pointer_id: Option<u32>,
    start_y: i32,
    last_y: i32,
    panned: bool,
}

impl CardTouchState {
    pub fn on_down(&mut self, pid: u32, y: i32) {
        if self.pointer_id.is_some() {
            return;
        }
        self.pointer_id = Some(pid);
        self.start_y = y;
        self.last_y = y;
        self.panned = false;
    }

    pub fn on_update(&mut self, pid: u32, y: i32) -> Option<i32> {
        if self.pointer_id != Some(pid) {
            return None;
        }
        let dy = y - self.last_y;
        self.last_y = y;
        if (y - self.start_y).abs() >= CARD_PAN_THRESHOLD_PX {
            self.panned = true;
        }
        Some(dy)
    }

    pub fn on_up(&mut self, pid: u32) -> Option<bool> {
        if self.pointer_id != Some(pid) {
            return None;
        }
        let panned = self.panned;
        self.clear();
        Some(panned)
    }

    pub fn on_capture_changed(&mut self, pid: u32) -> bool {
        if self.pointer_id == Some(pid) {
            self.clear();
            true
        } else {
            false
        }
    }

    pub fn clear(&mut self) {
        self.pointer_id = None;
        self.start_y = 0;
        self.last_y = 0;
        self.panned = false;
    }
}

pub fn mob_label(kind: MobKind) -> &'static str {
    match kind {
        MobKind::Bee => "Bee",
        MobKind::Axolotl => "Axolotl",
        MobKind::Raven => "Raven",
    }
}

pub fn next_mob(kind: MobKind) -> MobKind {
    match kind {
        MobKind::Bee => MobKind::Axolotl,
        MobKind::Axolotl => MobKind::Raven,
        MobKind::Raven => MobKind::Bee,
    }
}

pub fn resolve_card_theme(mob: MobKind, style: TextBoxStyle) -> CardTheme {
    match style {
        TextBoxStyle::Scroll => CardTheme::Scroll,
        TextBoxStyle::Bubble => CardTheme::Bubble,
        TextBoxStyle::Auto => {
            if mob == MobKind::Raven {
                CardTheme::Scroll
            } else {
                CardTheme::Bubble
            }
        }
    }
}

pub fn is_asleep(state: &str) -> bool {
    matches!(state, "sleep" | "sleepy")
}

#[derive(Clone, Copy)]
pub struct ScreenMetrics {
    pub wa: WorkArea,
    pub dpi: f32,
}

impl ScreenMetrics {
    pub fn vw(&self) -> f32 {
        (self.wa.width as f32 / self.dpi).max(1.0)
    }

    pub fn vh(&self) -> f32 {
        (self.wa.height as f32 / self.dpi).max(1.0)
    }

    pub fn ppu(&self) -> f32 {
        PIXELS_PER_UNIT * self.dpi
    }

    pub fn half_width(&self) -> f32 {
        self.vw() / (2.0 * PIXELS_PER_UNIT)
    }

    pub fn half_height(&self) -> f32 {
        self.vh() / (2.0 * PIXELS_PER_UNIT)
    }

    pub fn scale_for_pet_size(&self, pet_size: u32) -> f32 {
        pet_size as f32 / (PET_HEIGHT_UNITS * PIXELS_PER_UNIT)
    }

    pub fn cam_z(&self) -> f32 {
        self.half_height() / (CAMERA_FOV_DEG.to_radians() * 0.5).tan()
    }

    pub fn floor_y(&self, scale: f32) -> f32 {
        let d = self.cam_z();
        let near = PET_HALF_DEPTH_UNITS * scale;
        (-self.half_height() + FLOOR_MARGIN_DIP / PIXELS_PER_UNIT) * ((d - near) / d)
    }

    pub fn movement_range(&self, scale: f32) -> (f32, f32) {
        let pad = PET_HALF_WIDTH_UNITS * scale;
        let hw = self.half_width();
        let min_x = -hw + pad;
        let max_x = hw - pad;
        if min_x > max_x {
            (0.0, 0.0)
        } else {
            (min_x, max_x)
        }
    }

    pub fn max_lift(&self, mob_height: f32, scale: f32) -> f32 {
        ((self.vh() - 24.0) / PIXELS_PER_UNIT - mob_height * scale).max(0.0)
    }

    pub fn screen_px_to_world_x(&self, sx: i32) -> f32 {
        let dip_x = (sx - self.wa.x) as f32 / self.dpi;
        (dip_x / self.vw() - 0.5) * 2.0 * self.half_width()
    }

    pub fn screen_px_to_dip_y(&self, sy: i32) -> f32 {
        (sy - self.wa.y) as f32 / self.dpi
    }

    pub fn dip_y_to_world_y(&self, dip_y: f32) -> f32 {
        (0.5 - dip_y / self.vh()) * 2.0 * self.half_height()
    }

    pub fn height_above_floor_dip(&self, dip_y: f32, floor_y: f32) -> f32 {
        self.dip_y_to_world_y(dip_y) - floor_y
    }

    pub fn world_to_screen_px(&self, wx: f32, wy: f32) -> (i32, i32) {
        let dip_x = (wx + self.half_width()) * PIXELS_PER_UNIT;
        let dip_y = (self.half_height() - wy) * PIXELS_PER_UNIT;
        (
            self.wa.x + (dip_x * self.dpi).round() as i32,
            self.wa.y + (dip_y * self.dpi).round() as i32,
        )
    }
}

pub fn bubble_place_right(head_rel_x: i32, width_px: i32, dpi: f32) -> bool {
    let s = dpi.max(0.5);
    let margin = (BUBBLE_MARGIN_DIP * s).round() as i32;
    let tail_x = (BUBBLE_TAIL_OFFSET_X_DIP * s).round() as i32;
    head_rel_x - width_px - tail_x < margin
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn menu_outside_dismiss_uses_rising_edge_and_latched_click() {
        // Rising edge outside closes the menu.
        assert!(should_dismiss_menu_outside(true, false, false, false));
        // Fast click completed between polls (down=false, pressed_since_last=true) closes it.
        assert!(should_dismiss_menu_outside(false, false, true, false));
        // Button held down (e.g. long-press that opened menu) does not close it.
        assert!(!should_dismiss_menu_outside(true, true, true, false));
        // Press inside menu does not close it via outside dismiss.
        assert!(!should_dismiss_menu_outside(true, false, true, true));
        // Release or idle never closes it.
        assert!(!should_dismiss_menu_outside(false, true, false, false));
        assert!(!should_dismiss_menu_outside(false, false, false, false));
    }

    #[test]
    fn card_touch_pan_scrolls_suppresses_tap_and_clears_on_capture_loss() {
        let mut t = CardTouchState::default();

        // Small tap under threshold reports panned=false.
        t.on_down(7, 100);
        assert_eq!(t.on_update(7, 104), Some(4));
        assert_eq!(t.on_up(7), Some(false));

        // Pan >= 8px tracks delta and suppresses tap on release.
        t.on_down(9, 200);
        assert_eq!(t.on_update(9, 195), Some(-5));
        assert_eq!(t.on_update(9, 190), Some(-5));
        assert_eq!(t.on_up(9), Some(true));

        // Unrelated pointer id is ignored.
        t.on_down(3, 50);
        assert_eq!(t.on_update(4, 99), None);
        assert_eq!(t.on_up(4), None);

        // Capture loss clears active pointer cleanly.
        assert!(t.on_capture_changed(3));
        assert_eq!(t.pointer_id, None);
        assert!(!t.on_capture_changed(3));
    }

    #[test]
    fn drain_latest_discards_stale_items() {
        let (tx, rx) = mpsc::channel();
        tx.send((1u64, "old1")).unwrap();
        tx.send((2u64, "old2")).unwrap();
        tx.send((3u64, "fresh")).unwrap();
        let first = rx.recv().unwrap();
        assert_eq!(drain_latest(first, &rx), (3, "fresh"));
    }
}
