//! Win32 message routing callbacks for Oz, dictionary card, and mob popup windows.

use std::cell::RefCell;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::Input::Pointer::GetPointerType;
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetCursorPos, PostQuitMessage, MA_NOACTIVATE, PT_PEN, PT_TOUCH, WM_APP,
    WM_CAPTURECHANGED, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_POINTERCAPTURECHANGED, WM_POINTERDOWN,
    WM_POINTERUP, WM_POINTERUPDATE, WM_RBUTTONUP, WM_TIMER,
};

use oz_complex_word_translator::card::CardAction;
use oz_complex_word_translator::input::DragEnd;

use crate::screen_metrics::{is_asleep, next_mob};
use crate::tray::WM_TRAYICON;
use crate::win32_window::sync_z_order;
use crate::AppState;

pub const TIMER_FRAME: usize = 1;
pub const TIMER_IDLE: usize = 2;
pub const TIMER_CURSOR: usize = 3;

pub const WM_APP_SELECTION: u32 = WM_APP + 2;
pub const WM_APP_DICT_RESULT: u32 = WM_APP + 3;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;

thread_local! {
    static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

pub fn set_app(app: AppState) {
    APP.with(|cell| {
        *cell.borrow_mut() = Some(app);
    });
}

pub fn take_app() {
    APP.with(|cell| {
        let _ = cell.borrow_mut().take();
    });
}

fn with_app<R>(f: impl FnOnce(&mut AppState) -> R) -> Option<R> {
    APP.with(|cell| {
        let mut borrow = cell.try_borrow_mut().ok()?;
        let state = borrow.as_mut()?;
        Some(f(state))
    })
}

#[inline]
fn lo_word(v: usize) -> i32 {
    (v & 0xFFFF) as u16 as i16 as i32
}

#[inline]
fn hi_word(v: usize) -> i32 {
    ((v >> 16) & 0xFFFF) as u16 as i16 as i32
}

#[inline]
fn pointer_id_from_wparam(wparam: WPARAM) -> u32 {
    (wparam.0 & 0xFFFF) as u32
}

fn is_touch_or_pen_pointer(pointer_id: u32) -> bool {
    let mut pt = Default::default();
    if unsafe { GetPointerType(pointer_id, &mut pt) }.is_ok() {
        pt == PT_TOUCH || pt == PT_PEN
    } else {
        false
    }
}

pub unsafe extern "system" fn oz_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER => {
            match wparam.0 {
                TIMER_FRAME => {
                    let _ = with_app(|s| s.tick());
                }
                TIMER_IDLE => {
                    let _ = with_app(|s| s.poll_idle_sleep());
                }
                TIMER_CURSOR => {
                    let _ = with_app(|s| s.poll_cursor());
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_APP_SELECTION => {
            let _ = with_app(|s| {
                s.close_menu();
                s.handle_selection_events();
            });
            LRESULT(0)
        }
        WM_APP_DICT_RESULT => {
            let _ = with_app(|s| s.handle_dict_results());
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            let _ = with_app(|s| {
                s.sync_metrics();
                s.render_and_present_oz();
                if s.card.is_open() {
                    s.render_and_present_card();
                }
                sync_z_order(s.oz_win, s.card_win, s.menu_win, s.card_shown, s.menu_open);
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let captured = with_app(|s| s.handle_press_down(pt.x, pt.y, None)).unwrap_or(false);
            if captured {
                SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = with_app(|s| {
                let now_ms = s.now_ms();
                s.pointer_over_ms = now_ms;
                let upd = s.input.on_mouse_move(pt.x, pt.y, now_ms);
                s.apply_drag_update(upd, pt.x, pt.y);
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let result = with_app(|s| {
                let was_dragging = s.input.is_dragging();
                let now_ms = s.now_ms();
                (s.input.on_mouse_up(now_ms), was_dragging)
            });
            let _ = ReleaseCapture();
            if let Some((end, was_dragging)) = result {
                let _ = with_app(|s| s.apply_drag_end(end, was_dragging));
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            let _ = with_app(|s| {
                let was_dragging = s.input.is_dragging();
                let end = s.input.on_mouse_capture_changed();
                s.apply_drag_end(end, was_dragging);
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = with_app(|s| {
                if !s.input.is_dragging() && s.hits_pet(pt.x, pt.y, false) {
                    s.open_menu(pt.x, pt.y);
                }
            });
            LRESULT(0)
        }
        WM_POINTERDOWN => {
            let pid = pointer_id_from_wparam(wparam);
            if is_touch_or_pen_pointer(pid) {
                let sx = lo_word(lparam.0 as usize);
                let sy = hi_word(lparam.0 as usize);
                // Touch uses implicit capture; never call SetCapture.
                let _ = with_app(|s| s.handle_press_down(sx, sy, Some(pid)));
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_POINTERUPDATE => {
            let pid = pointer_id_from_wparam(wparam);
            if is_touch_or_pen_pointer(pid) {
                let sx = lo_word(lparam.0 as usize);
                let sy = hi_word(lparam.0 as usize);
                let _ = with_app(|s| {
                    let now_ms = s.now_ms();
                    s.pointer_over_ms = now_ms;
                    let upd = s.input.on_pointer_update(pid, sx, sy, now_ms);
                    s.apply_drag_update(upd, sx, sy);
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_POINTERUP => {
            let pid = pointer_id_from_wparam(wparam);
            if is_touch_or_pen_pointer(pid) {
                let _ = with_app(|s| {
                    let was_dragging = s.input.is_dragging();
                    let now_ms = s.now_ms();
                    let end = s.input.on_pointer_up(pid, now_ms);
                    s.apply_drag_end(end, was_dragging);
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_POINTERCAPTURECHANGED => {
            let pid = pointer_id_from_wparam(wparam);
            // Never gate cleanup on GetPointerType (it can fail during capture teardown).
            let cancelled = with_app(|s| {
                let was_dragging = s.input.is_dragging();
                let end = s.input.on_pointer_capture_changed(pid);
                s.apply_drag_end(end, was_dragging);
                end == DragEnd::Cancelled
            })
            .unwrap_or(false);
            if cancelled || is_touch_or_pen_pointer(pid) {
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_TRAYICON => {
            let event = (lparam.0 & 0xFFFF) as u32;
            if event == WM_RBUTTONUP || event == WM_LBUTTONUP {
                // Take the TrayIcon out before TrackPopupMenu so re-entrant WM_TIMER ticks stay sound.
                let menu_ctx = with_app(|s| {
                    if s.in_menu_modal {
                        return None;
                    }
                    s.in_menu_modal = true;
                    let tray = s.tray.take()?;
                    let settings = s.settings.clone();
                    let asleep = is_asleep(s.character.state_name());
                    Some((tray, settings, asleep))
                })
                .flatten();
                if let Some((tray, settings, asleep)) = menu_ctx {
                    let cmd = tray.show_context_menu(&settings, asleep);
                    let _ = with_app(|s| {
                        s.tray = Some(tray);
                        s.in_menu_modal = false;
                        if let Some(cmd) = cmd {
                            s.apply_tray_command(cmd);
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub unsafe extern "system" fn card_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP => {
            let px = lo_word(lparam.0 as usize);
            let py = hi_word(lparam.0 as usize);
            let _ = with_app(|s| {
                s.close_menu();
                s.pointer_over_ms = s.now_ms();
                match s.card.hit_test(px, py) {
                    CardAction::Close => s.close_card(),
                    CardAction::ToggleMore => {
                        s.card.toggle_more();
                        s.render_and_present_card();
                    }
                    CardAction::None => {}
                }
            });
            LRESULT(0)
        }
        WM_POINTERDOWN => {
            let pid = pointer_id_from_wparam(wparam);
            if is_touch_or_pen_pointer(pid) {
                let sy = hi_word(lparam.0 as usize);
                let _ = with_app(|s| {
                    s.close_menu();
                    s.pointer_over_ms = s.now_ms();
                    s.card_touch.on_down(pid, sy);
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_POINTERUPDATE => {
            let pid = pointer_id_from_wparam(wparam);
            let is_active = with_app(|s| s.card_touch.pointer_id == Some(pid)).unwrap_or(false);
            if is_active || is_touch_or_pen_pointer(pid) {
                let sy = hi_word(lparam.0 as usize);
                let _ = with_app(|s| {
                    s.pointer_over_ms = s.now_ms();
                    if let Some(dy) = s.card_touch.on_update(pid, sy) {
                        if dy != 0 {
                            s.card.scroll(-dy as f32);
                            s.render_and_present_card();
                        }
                    }
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_POINTERUP => {
            let pid = pointer_id_from_wparam(wparam);
            let is_active = with_app(|s| s.card_touch.pointer_id == Some(pid)).unwrap_or(false);
            if is_active || is_touch_or_pen_pointer(pid) {
                let sx = lo_word(lparam.0 as usize);
                let sy = hi_word(lparam.0 as usize);
                let _ = with_app(|s| {
                    s.pointer_over_ms = s.now_ms();
                    if s.card_touch.on_up(pid) == Some(false) {
                        let (px, py) = s
                            .card_pos
                            .map(|(cx, cy)| (sx - cx, sy - cy))
                            .unwrap_or((sx, sy));
                        match s.card.hit_test(px, py) {
                            CardAction::Close => s.close_card(),
                            CardAction::ToggleMore => {
                                s.card.toggle_more();
                                s.render_and_present_card();
                            }
                            CardAction::None => {}
                        }
                    }
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_POINTERCAPTURECHANGED => {
            let pid = pointer_id_from_wparam(wparam);
            // Clear unconditionally without gating on GetPointerType so input never wedges.
            let cleared = with_app(|s| s.card_touch.on_capture_changed(pid)).unwrap_or(false);
            if cleared || is_touch_or_pen_pointer(pid) {
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let _ = with_app(|s| s.pointer_over_ms = s.now_ms());
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = hi_word(wparam.0) as f32;
            let scroll_dip = -delta / 120.0 * 48.0;
            let _ = with_app(|s| {
                s.card.scroll(scroll_dip * s.metrics.dpi);
                s.render_and_present_card();
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub unsafe extern "system" fn menu_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);
            let _ = with_app(|s| {
                s.pointer_over_ms = s.now_ms();
                s.render_menu_hover(true);
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            let _ = with_app(|s| s.render_menu_hover(false));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = with_app(|s| {
                let next = next_mob(s.settings.mob);
                s.apply_settings(|st| st.mob = next);
                s.close_menu();
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
