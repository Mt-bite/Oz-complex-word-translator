//! Mouse and touch (WM_POINTER) gesture state machine.
//!
//! Strictly separates mouse capture from touch implicit capture: callers use
//! `SetCapture`/`ReleaseCapture` only for mouse events and never for touch.

use std::collections::VecDeque;

pub const MOUSE_DRAG_THRESHOLD_PX: f32 = 6.0;
pub const TOUCH_DRAG_THRESHOLD_PX: f32 = 12.0;
pub const TOUCH_LONG_PRESS_MS: u64 = 550;
pub const VELOCITY_WINDOW_MS: u64 = 80;
const VELOCITY_MIN_DT_MS: u64 = 16;
const VELOCITY_STALE_MS: u64 = 90;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DragUpdate {
    None,
    StartDrag { offset_x: f32, offset_y: f32 },
    Dragging { x: i32, y: i32 },
    LongPress { x: i32, y: i32 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DragEnd {
    None,
    Pet,
    Release { vx: f32, vy: f32 },
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveKind {
    Mouse,
    Touch(u32),
}

#[derive(Debug, Clone, Copy)]
struct Sample {
    x: i32,
    y: i32,
    t_ms: u64,
}

struct ActivePress {
    kind: ActiveKind,
    start_x: i32,
    start_y: i32,
    start_ms: u64,
    dragging: bool,
    long_press_fired: bool,
    history: VecDeque<Sample>,
}

impl ActivePress {
    fn new(kind: ActiveKind, x: i32, y: i32, now_ms: u64) -> Self {
        Self {
            kind,
            start_x: x,
            start_y: y,
            start_ms: now_ms,
            dragging: false,
            long_press_fired: false,
            history: VecDeque::new(),
        }
    }

    fn record_sample(&mut self, x: i32, y: i32, now_ms: u64) {
        self.history.push_back(Sample { x, y, t_ms: now_ms });
        while self.history.len() > 2 {
            let oldest = self.history.front().copied().unwrap();
            if now_ms.saturating_sub(oldest.t_ms) > VELOCITY_WINDOW_MS {
                self.history.pop_front();
            } else {
                break;
            }
        }
    }

    fn release_velocity(&self, now_ms: u64) -> (f32, f32) {
        let mut first: Option<Sample> = None;
        let mut last: Option<Sample> = None;
        for &s in &self.history {
            if now_ms.saturating_sub(s.t_ms) <= VELOCITY_WINDOW_MS {
                if first.is_none() {
                    first = Some(s);
                }
                last = Some(s);
            }
        }
        let (Some(first), Some(last)) = (first, last) else {
            return (0.0, 0.0);
        };
        let dt_ms = last.t_ms.saturating_sub(first.t_ms);
        if dt_ms < VELOCITY_MIN_DT_MS || now_ms.saturating_sub(last.t_ms) > VELOCITY_STALE_MS {
            return (0.0, 0.0);
        }
        let dt_s = dt_ms as f32 / 1000.0;
        (
            (last.x - first.x) as f32 / dt_s,
            (last.y - first.y) as f32 / dt_s,
        )
    }
}

pub struct InputState {
    active: Option<ActivePress>,
}

impl Default for InputState {
    fn default() -> Self {
        Self::new()
    }
}

impl InputState {
    pub fn new() -> Self {
        Self { active: None }
    }

    pub fn on_mouse_down(&mut self, x: i32, y: i32, now_ms: u64) -> bool {
        if self.active.is_some() {
            return false;
        }
        self.active = Some(ActivePress::new(ActiveKind::Mouse, x, y, now_ms));
        true
    }

    pub fn on_mouse_move(&mut self, x: i32, y: i32, now_ms: u64) -> DragUpdate {
        let Some(press) = self.active.as_mut() else {
            return DragUpdate::None;
        };
        if press.kind != ActiveKind::Mouse {
            return DragUpdate::None;
        }
        if !press.dragging {
            let dx = (x - press.start_x) as f32;
            let dy = (y - press.start_y) as f32;
            if dx.hypot(dy) >= MOUSE_DRAG_THRESHOLD_PX {
                press.dragging = true;
                press.record_sample(x, y, now_ms);
                return DragUpdate::StartDrag {
                    offset_x: dx,
                    offset_y: dy,
                };
            }
            return DragUpdate::None;
        }
        press.record_sample(x, y, now_ms);
        DragUpdate::Dragging { x, y }
    }

    pub fn on_mouse_up(&mut self, now_ms: u64) -> DragEnd {
        let Some(press) = self.active.as_ref() else {
            return DragEnd::None;
        };
        if press.kind != ActiveKind::Mouse {
            return DragEnd::None;
        }
        let press = self.active.take().unwrap();
        if press.dragging {
            let (vx, vy) = press.release_velocity(now_ms);
            DragEnd::Release { vx, vy }
        } else {
            DragEnd::Pet
        }
    }

    pub fn on_mouse_capture_changed(&mut self) -> DragEnd {
        if matches!(self.active.as_ref().map(|p| p.kind), Some(ActiveKind::Mouse)) {
            self.active = None;
            DragEnd::Cancelled
        } else {
            DragEnd::None
        }
    }

    pub fn on_pointer_down(&mut self, pointer_id: u32, x: i32, y: i32, now_ms: u64) -> bool {
        if self.active.is_some() {
            return false;
        }
        self.active = Some(ActivePress::new(ActiveKind::Touch(pointer_id), x, y, now_ms));
        true
    }

    pub fn on_pointer_update(
        &mut self,
        pointer_id: u32,
        x: i32,
        y: i32,
        now_ms: u64,
    ) -> DragUpdate {
        let Some(press) = self.active.as_mut() else {
            return DragUpdate::None;
        };
        if press.kind != ActiveKind::Touch(pointer_id) || press.long_press_fired {
            return DragUpdate::None;
        }
        if !press.dragging {
            let dx = (x - press.start_x) as f32;
            let dy = (y - press.start_y) as f32;
            if dx.hypot(dy) >= TOUCH_DRAG_THRESHOLD_PX {
                press.dragging = true;
                press.record_sample(x, y, now_ms);
                return DragUpdate::StartDrag {
                    offset_x: dx,
                    offset_y: dy,
                };
            }
            return DragUpdate::None;
        }
        press.record_sample(x, y, now_ms);
        DragUpdate::Dragging { x, y }
    }

    pub fn on_pointer_up(&mut self, pointer_id: u32, now_ms: u64) -> DragEnd {
        let Some(press) = self.active.as_ref() else {
            return DragEnd::None;
        };
        if press.kind != ActiveKind::Touch(pointer_id) {
            return DragEnd::None;
        }
        let press = self.active.take().unwrap();
        if press.dragging {
            let (vx, vy) = press.release_velocity(now_ms);
            DragEnd::Release { vx, vy }
        } else if press.long_press_fired {
            DragEnd::None
        } else {
            DragEnd::Pet
        }
    }

    pub fn on_pointer_capture_changed(&mut self, pointer_id: u32) -> DragEnd {
        if matches!(
            self.active.as_ref().map(|p| p.kind),
            Some(ActiveKind::Touch(id)) if id == pointer_id
        ) {
            self.active = None;
            DragEnd::Cancelled
        } else {
            DragEnd::None
        }
    }

    pub fn check_touch_long_press(&mut self, now_ms: u64) -> Option<(i32, i32)> {
        let press = self.active.as_mut()?;
        if !matches!(press.kind, ActiveKind::Touch(_)) {
            return None;
        }
        if press.dragging || press.long_press_fired {
            return None;
        }
        if now_ms.saturating_sub(press.start_ms) >= TOUCH_LONG_PRESS_MS {
            press.long_press_fired = true;
            return Some((press.start_x, press.start_y));
        }
        None
    }

    pub fn is_dragging(&self) -> bool {
        self.active.as_ref().is_some_and(|p| p.dragging)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_drag_threshold_6px() {
        let mut s = InputState::new();
        assert!(s.on_mouse_down(100, 100, 0));
        // Move 5px (< 6px): stays in press, not dragging -> Pet on up.
        assert_eq!(s.on_mouse_move(105, 100, 20), DragUpdate::None);
        assert!(!s.is_dragging());
        assert_eq!(s.on_mouse_up(40), DragEnd::Pet);

        // Move >= 6px: starts drag, emits Dragging, computes release velocity.
        assert!(s.on_mouse_down(100, 100, 100));
        assert_eq!(
            s.on_mouse_move(106, 100, 120),
            DragUpdate::StartDrag {
                offset_x: 6.0,
                offset_y: 0.0,
            }
        );
        assert!(s.is_dragging());
        assert_eq!(
            s.on_mouse_move(146, 120, 160),
            DragUpdate::Dragging { x: 146, y: 120 }
        );
        match s.on_mouse_up(170) {
            DragEnd::Release { vx, vy } => {
                assert!(vx > 500.0, "expected positive throw vx, got {vx}");
                assert!(vy > 200.0, "expected positive throw vy, got {vy}");
            }
            other => panic!("expected Release, got {other:?}"),
        }
        assert!(!s.is_dragging());
    }

    #[test]
    fn touch_drag_threshold_12px_ignores_secondary_pointer() {
        let mut s = InputState::new();
        assert!(s.on_pointer_down(1, 200, 200, 0));
        // Secondary pointer must be completely ignored while primary pointer is active.
        assert!(!s.on_pointer_down(2, 300, 300, 10));
        assert_eq!(s.on_pointer_update(2, 360, 360, 20), DragUpdate::None);
        assert_eq!(s.on_pointer_up(2, 30), DragEnd::None);
        assert_eq!(s.on_pointer_capture_changed(2), DragEnd::None);

        // Primary moves 8px (< 12px touch threshold) -> still not dragging -> Pet on up.
        assert_eq!(s.on_pointer_update(1, 208, 200, 40), DragUpdate::None);
        assert!(!s.is_dragging());
        assert_eq!(s.on_pointer_up(1, 60), DragEnd::Pet);

        // Primary drags >= 12px, then capture is lost -> Cancelled without petting.
        assert!(s.on_pointer_down(3, 200, 200, 100));
        assert_eq!(
            s.on_pointer_update(3, 212, 200, 120),
            DragUpdate::StartDrag {
                offset_x: 12.0,
                offset_y: 0.0,
            }
        );
        assert!(s.is_dragging());
        assert_eq!(s.on_pointer_capture_changed(3), DragEnd::Cancelled);
        assert!(!s.is_dragging());
        assert_eq!(s.on_pointer_up(3, 140), DragEnd::None);
    }

    #[test]
    fn mouse_capture_changed_aborts_without_pet() {
        let mut s = InputState::new();
        assert!(s.on_mouse_down(50, 50, 0));
        assert_eq!(s.on_mouse_capture_changed(), DragEnd::Cancelled);
        assert!(!s.is_dragging());
        assert_eq!(s.on_mouse_up(20), DragEnd::None);

        // Also aborts an active drag.
        assert!(s.on_mouse_down(50, 50, 100));
        assert_eq!(
            s.on_mouse_move(60, 50, 120),
            DragUpdate::StartDrag {
                offset_x: 10.0,
                offset_y: 0.0,
            }
        );
        assert!(s.is_dragging());
        assert_eq!(s.on_mouse_capture_changed(), DragEnd::Cancelled);
        assert!(!s.is_dragging());
        assert_eq!(s.on_mouse_up(140), DragEnd::None);
    }

    #[test]
    fn touch_long_press_opens_menu_once_without_pet() {
        let mut s = InputState::new();
        assert!(s.on_pointer_down(7, 150, 220, 1000));
        // Before 550ms -> None
        assert_eq!(s.check_touch_long_press(1549), None);
        // At 550ms -> fires once with start position
        assert_eq!(s.check_touch_long_press(1550), Some((150, 220)));
        // Repeated checks do not re-fire
        assert_eq!(s.check_touch_long_press(1600), None);
        // Release after long press must NOT trigger Pet
        assert_eq!(s.on_pointer_up(7, 1620), DragEnd::None);

        // Moving >= 12px before 550ms starts drag and cancels long press
        assert!(s.on_pointer_down(8, 150, 220, 2000));
        assert_eq!(
            s.on_pointer_update(8, 162, 220, 2100),
            DragUpdate::StartDrag {
                offset_x: 12.0,
                offset_y: 0.0,
            }
        );
        assert_eq!(s.check_touch_long_press(2600), None);
        assert_eq!(s.on_pointer_up(8, 2650), DragEnd::Release { vx: 0.0, vy: 0.0 });
    }
}
