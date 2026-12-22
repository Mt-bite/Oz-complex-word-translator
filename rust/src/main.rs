#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod tray;
mod win32_window;

use std::cell::RefCell;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Instant;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, ReleaseCapture, SetCapture, TrackMouseEvent, LASTINPUTINFO,
    TME_LEAVE, TRACKMOUSEEVENT, VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::Input::Pointer::GetPointerType;
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, KillTimer, PostMessageW,
    PostQuitMessage, SetTimer, TranslateMessage, MA_NOACTIVATE, MSG, PT_PEN, PT_TOUCH, WM_APP,
    WM_CAPTURECHANGED, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_POINTERCAPTURECHANGED,
    WM_POINTERDOWN, WM_POINTERUP, WM_POINTERUPDATE, WM_RBUTTONUP, WM_TIMER,
};

use oz_complex_word_translator::card::{CardAction, CardState, CardTheme, SideAnchor};
use oz_complex_word_translator::character::{Character, PIXELS_PER_UNIT};
use oz_complex_word_translator::dictionary::{DictEntry, DictionaryClient, LookupError};
use oz_complex_word_translator::input::{DragEnd, DragUpdate, InputState};
use oz_complex_word_translator::menu::MenuState;
use oz_complex_word_translator::mobs::create_mob;
use oz_complex_word_translator::render3d::{Mat4, Surface, Vec3};
use oz_complex_word_translator::selection::{start_selection_watcher, SelectionEvent, WatcherHandle};
use oz_complex_word_translator::settings::{
    load_settings, save_settings, set_open_at_login, MobKind, Settings, TextBoxStyle,
};
use oz_complex_word_translator::single_instance::InstanceGuard;
use oz_complex_word_translator::text_dwrite::draw_emote_glyph;

use tray::{TrayCommand, TrayIcon, WM_TRAYICON};
use win32_window::{
    create_layered_window, dpi_scale_for_window, enable_per_monitor_v2_dpi, hide_window,
    register_layered_class, show_window_noactivate, sync_z_order, work_area, LayeredSurface,
    WorkArea,
};

const CLASS_OZ: &str = "OzComplexWordTranslator_Oz";
const CLASS_CARD: &str = "OzComplexWordTranslator_Card";
const CLASS_MENU: &str = "OzComplexWordTranslator_Menu";

const TIMER_FRAME: usize = 1;
const TIMER_IDLE: usize = 2;
const TIMER_CURSOR: usize = 3;

const IDLE_POLL_MS: u32 = 15_000;
const CURSOR_POLL_MS: u32 = 40;
const AMBIENT_GAZE_MS: u64 = 5_000;
const POINTER_GRACE_MS: u64 = 180;

const WM_APP_SELECTION: u32 = WM_APP + 2;
const WM_APP_DICT_RESULT: u32 = WM_APP + 3;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;

const CAMERA_FOV_DEG: f32 = 28.0;
const PET_HEIGHT_UNITS: f32 = 1.25;
const PET_HALF_WIDTH_UNITS: f32 = 1.1;
const PET_HALF_DEPTH_UNITS: f32 = 0.75;
const FLOOR_MARGIN_DIP: f32 = 8.0;
const MAX_THROW_UNITS: f32 = 14.0;

const MENU_MARGIN_DIP: f32 = 8.0;
const MENU_OFFSET_DIP: f32 = 14.0;
const BUBBLE_MARGIN_DIP: f32 = 10.0;
const BUBBLE_TAIL_OFFSET_X_DIP: f32 = 16.0;
const BUBBLE_EST_W_DIP: f32 = 220.0;
const TOUCH_PAD_BOTTOM_UNITS: f32 = 0.2;
const CARD_PAN_THRESHOLD_PX: i32 = 8;

fn mouse_buttons_down() -> bool {
    unsafe {
        ((GetAsyncKeyState(i32::from(VK_LBUTTON.0)) as u16) & 0x8000 != 0)
            || ((GetAsyncKeyState(i32::from(VK_RBUTTON.0)) as u16) & 0x8000 != 0)
    }
}

fn should_dismiss_menu_outside(down: bool, prev_down: bool, inside_menu: bool) -> bool {
    down && !prev_down && !inside_menu
}

#[derive(Default)]
struct CardTouchState {
    pointer_id: Option<u32>,
    start_y: i32,
    last_y: i32,
    panned: bool,
}

impl CardTouchState {
    fn on_down(&mut self, pid: u32, y: i32) {
        if self.pointer_id.is_some() {
            return;
        }
        self.pointer_id = Some(pid);
        self.start_y = y;
        self.last_y = y;
        self.panned = false;
    }

    fn on_update(&mut self, pid: u32, y: i32) -> Option<i32> {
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

    fn on_up(&mut self, pid: u32) -> Option<bool> {
        if self.pointer_id != Some(pid) {
            return None;
        }
        let panned = self.panned;
        self.clear();
        Some(panned)
    }

    fn on_capture_changed(&mut self, pid: u32) -> bool {
        if self.pointer_id == Some(pid) {
            self.clear();
            true
        } else {
            false
        }
    }

    fn clear(&mut self) {
        self.pointer_id = None;
        self.start_y = 0;
        self.last_y = 0;
        self.panned = false;
    }
}

fn mob_label(kind: MobKind) -> &'static str {
    match kind {
        MobKind::Bee => "Bee",
        MobKind::Axolotl => "Axolotl",
        MobKind::Raven => "Raven",
    }
}

fn next_mob(kind: MobKind) -> MobKind {
    match kind {
        MobKind::Bee => MobKind::Axolotl,
        MobKind::Axolotl => MobKind::Raven,
        MobKind::Raven => MobKind::Bee,
    }
}

fn resolve_card_theme(mob: MobKind, style: TextBoxStyle) -> CardTheme {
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

fn is_asleep(state: &str) -> bool {
    matches!(state, "sleep" | "sleepy")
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

fn system_idle_seconds() -> f64 {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        let now = unsafe { GetTickCount() };
        let elapsed_ms = now.wrapping_sub(info.dwTime);
        elapsed_ms as f64 / 1000.0
    } else {
        0.0
    }
}

#[derive(Clone, Copy)]
struct ScreenMetrics {
    wa: WorkArea,
    dpi: f32,
}

impl ScreenMetrics {
    fn vw(&self) -> f32 {
        (self.wa.width as f32 / self.dpi).max(1.0)
    }

    fn vh(&self) -> f32 {
        (self.wa.height as f32 / self.dpi).max(1.0)
    }

    fn ppu(&self) -> f32 {
        PIXELS_PER_UNIT * self.dpi
    }

    fn half_width(&self) -> f32 {
        self.vw() / (2.0 * PIXELS_PER_UNIT)
    }

    fn half_height(&self) -> f32 {
        self.vh() / (2.0 * PIXELS_PER_UNIT)
    }

    fn scale_for_pet_size(&self, pet_size: u32) -> f32 {
        pet_size as f32 / (PET_HEIGHT_UNITS * PIXELS_PER_UNIT)
    }

    fn cam_z(&self) -> f32 {
        self.half_height() / (CAMERA_FOV_DEG.to_radians() * 0.5).tan()
    }

    fn floor_y(&self, scale: f32) -> f32 {
        let d = self.cam_z();
        let near = PET_HALF_DEPTH_UNITS * scale;
        (-self.half_height() + FLOOR_MARGIN_DIP / PIXELS_PER_UNIT) * ((d - near) / d)
    }

    fn movement_range(&self, scale: f32) -> (f32, f32) {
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

    fn max_lift(&self, mob_height: f32, scale: f32) -> f32 {
        ((self.vh() - 24.0) / PIXELS_PER_UNIT - mob_height * scale).max(0.0)
    }

    fn screen_px_to_world_x(&self, sx: i32) -> f32 {
        let dip_x = (sx - self.wa.x) as f32 / self.dpi;
        (dip_x / self.vw() - 0.5) * 2.0 * self.half_width()
    }

    fn screen_px_to_dip_y(&self, sy: i32) -> f32 {
        (sy - self.wa.y) as f32 / self.dpi
    }

    fn dip_y_to_world_y(&self, dip_y: f32) -> f32 {
        (0.5 - dip_y / self.vh()) * 2.0 * self.half_height()
    }

    fn height_above_floor_dip(&self, dip_y: f32, floor_y: f32) -> f32 {
        self.dip_y_to_world_y(dip_y) - floor_y
    }

    fn world_to_screen_px(&self, wx: f32, wy: f32) -> (i32, i32) {
        let dip_x = (wx + self.half_width()) * PIXELS_PER_UNIT;
        let dip_y = (self.half_height() - wy) * PIXELS_PER_UNIT;
        (
            self.wa.x + (dip_x * self.dpi).round() as i32,
            self.wa.y + (dip_y * self.dpi).round() as i32,
        )
    }
}

fn bubble_place_right(head_rel_x: i32, width_px: i32, dpi: f32) -> bool {
    let s = dpi.max(0.5);
    let margin = (BUBBLE_MARGIN_DIP * s).round() as i32;
    let tail_x = (BUBBLE_TAIL_OFFSET_X_DIP * s).round() as i32;
    head_rel_x - width_px - tail_x < margin
}

fn spawn_selection_watcher(oz_win: HWND, sel_tx: Sender<SelectionEvent>) -> WatcherHandle {
    let oz_win_raw = oz_win.0 as isize;
    start_selection_watcher(std::process::id(), move |ev| {
        if sel_tx.send(ev).is_ok() {
            unsafe {
                let _ = PostMessageW(
                    HWND(oz_win_raw as *mut core::ffi::c_void),
                    WM_APP_SELECTION,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    })
}

struct AppState {
    oz_win: HWND,
    card_win: HWND,
    menu_win: HWND,
    tray: Option<TrayIcon>,
    watcher: Option<WatcherHandle>,

    settings: Settings,
    metrics: ScreenMetrics,
    character: Character,
    card: CardState,
    card_theme: CardTheme,
    input: InputState,

    drag_grab_offset_x: f32,
    drag_grab_offset_h: f32,
    drag_last_x: f32,
    drag_last_t: Instant,
    drag_vx_smooth: f32,

    oz_surface: Surface,
    oz_layer: LayeredSurface,
    card_layer: LayeredSurface,
    menu_layer: LayeredSurface,

    oz_win_x: i32,
    oz_win_y: i32,
    oz_win_w: u32,
    oz_win_h: u32,
    oz_local_root_y: f32,
    oz_view_proj: Mat4,

    card_pos: Option<(i32, i32)>,
    card_size: (u32, u32),
    card_buf_cache: Vec<u8>,
    card_shown: bool,
    card_touch: CardTouchState,

    menu_open: bool,
    menu_hovered: bool,
    menu_pos: (i32, i32),
    menu_size: (u32, u32),
    menu_prev_btn_down: bool,

    epoch: Instant,
    last_frame: Instant,
    current_fps: u32,
    idle_sleeping: bool,
    pointer_over_ms: u64,
    last_cursor_screen: Option<(i32, i32)>,
    ambient_cursor: Option<(i32, i32, u64)>,

    lookup_seq: u64,
    active_lookup_id: u64,
    dict_tx: Sender<(u64, String)>,
    dict_rx: Receiver<(u64, Result<DictEntry, LookupError>)>,
    sel_tx: Sender<SelectionEvent>,
    sel_rx: Receiver<SelectionEvent>,

    in_menu_modal: bool,
}

impl AppState {
    fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    fn sync_metrics(&mut self) {
        self.metrics = ScreenMetrics {
            wa: work_area(),
            dpi: dpi_scale_for_window(self.oz_win),
        };
        let scale = self.metrics.scale_for_pet_size(self.settings.pet_size);
        let (min_x, max_x) = self.metrics.movement_range(scale);
        let max_lift = self.metrics.max_lift(self.character.mob.height(), scale);
        self.character.set_bounds(scale, min_x, max_x, max_lift);
        self.rebuild_oz_surface_layout();
    }

    fn rebuild_oz_surface_layout(&mut self) {
        let scale = self.metrics.scale_for_pet_size(self.settings.pet_size);
        let ppu = self.metrics.ppu();
        let mob_hw = self.character.mob.half_width();
        let mob_h = self.character.mob.height();

        // Enough headroom for wings, floating emotes, and touch hit-pad.
        let half_w_units = (mob_hw + 1.15) * scale;
        let top_units = (mob_h + 1.35) * scale;
        let bottom_units = 1.25 * scale;

        let win_w = ((half_w_units * 2.0 * ppu).ceil() as u32).max(64);
        let win_h = (((top_units + bottom_units) * ppu).ceil() as u32).max(64);

        self.oz_win_w = win_w;
        self.oz_win_h = win_h;
        if self.oz_surface.width != win_w || self.oz_surface.height != win_h {
            self.oz_surface = Surface::new(win_w, win_h);
        }

        let local_half_h = win_h as f32 / (2.0 * ppu);
        self.oz_local_root_y = -local_half_h + bottom_units;

        let cam_z = self.metrics.cam_z().max(4.0);
        let aspect = win_w as f32 / win_h as f32;
        let local_fov_y = 2.0 * (local_half_h / cam_z).atan();
        let view = Mat4::look_at(
            Vec3::new(0.0, 0.0, cam_z),
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        );
        let proj = Mat4::perspective(local_fov_y, aspect, 0.1, 200.0);
        self.oz_view_proj = proj.mul(&view);
    }

    fn set_timer_fps(&mut self, fps: u32) {
        let clamped = fps.clamp(10, 60);
        if clamped == self.current_fps {
            return;
        }
        self.current_fps = clamped;
        let interval_ms = (1000.0 / clamped as f32).round().max(16.0) as u32;
        unsafe {
            let _ = SetTimer(self.oz_win, TIMER_FRAME, interval_ms, None);
        }
    }

    fn sync_watcher(&mut self) {
        if self.settings.auto_explain {
            if self.watcher.is_none() {
                self.watcher = Some(spawn_selection_watcher(self.oz_win, self.sel_tx.clone()));
            }
        } else if let Some(watcher) = self.watcher.take() {
            watcher.stop_async();
        }
    }

    fn apply_settings(&mut self, update: impl FnOnce(&mut Settings)) {
        let prev_mob = self.settings.mob;
        let prev_size = self.settings.pet_size;
        let prev_login = self.settings.open_at_login;
        let prev_auto_explain = self.settings.auto_explain;

        update(&mut self.settings);
        let _ = save_settings(&self.settings);

        if self.settings.open_at_login != prev_login {
            if let Ok(exe) = std::env::current_exe() {
                let _ = set_open_at_login(self.settings.open_at_login, &exe);
            }
        }

        if self.settings.auto_explain != prev_auto_explain {
            self.sync_watcher();
        }

        if self.settings.mob != prev_mob {
            let next = create_mob(self.settings.mob);
            self.character.set_mob(next);
            self.character.trigger("idle", true);
            self.rebuild_oz_surface_layout();
        }

        if self.settings.pet_size != prev_size {
            self.sync_metrics();
        }

        let next_theme = resolve_card_theme(self.settings.mob, self.settings.text_box_style);
        if next_theme != self.card_theme {
            self.card_theme = next_theme;
            self.card.set_theme(next_theme);
            self.card_buf_cache.clear();
        }
    }

    fn apply_tray_command(&mut self, cmd: TrayCommand) {
        match cmd {
            TrayCommand::ToggleSleep => {
                if is_asleep(self.character.state_name()) {
                    self.idle_sleeping = false;
                    self.character.trigger("wake", true);
                } else {
                    self.character.trigger("sleepy", true);
                }
            }
            TrayCommand::Dance => {
                if !is_asleep(self.character.state_name()) {
                    self.character.trigger("dance", true);
                }
            }
            TrayCommand::Wave => {
                if !is_asleep(self.character.state_name()) {
                    self.character.trigger("wave", true);
                }
            }
            TrayCommand::ToggleAutoWalk => {
                self.apply_settings(|s| s.auto_walk = !s.auto_walk);
            }
            TrayCommand::ToggleAutoExplain => {
                self.apply_settings(|s| s.auto_explain = !s.auto_explain);
                if !self.settings.auto_explain {
                    self.close_card();
                }
            }
            TrayCommand::SetMob(kind) => self.apply_settings(|s| s.mob = kind),
            TrayCommand::SetTextBoxStyle(style) => {
                self.apply_settings(|s| s.text_box_style = style);
            }
            TrayCommand::SetPetSize(sz) => self.apply_settings(|s| s.pet_size = sz),
            TrayCommand::SetIdleSleepMin(min) => {
                self.apply_settings(|s| s.idle_sleep_min = min);
            }
            TrayCommand::ToggleOpenAtLogin => {
                self.apply_settings(|s| s.open_at_login = !s.open_at_login);
            }
            TrayCommand::Quit => unsafe {
                PostQuitMessage(0);
            },
        }
    }

    fn close_card(&mut self) {
        self.card.close();
        self.card_touch.clear();
        self.character.social_mode = false;
        self.character.rest_lift = 0.0;
        self.card_pos = None;
        self.card_buf_cache.clear();
        if self.card_shown {
            hide_window(self.card_win);
            self.card_shown = false;
        }
        sync_z_order(
            self.oz_win,
            self.card_win,
            self.menu_win,
            false,
            self.menu_open,
        );
    }

    fn open_menu(&mut self, screen_x: i32, screen_y: i32) {
        self.menu_open = true;
        self.menu_hovered = false;
        let next_lbl = mob_label(next_mob(self.settings.mob));
        let (mw, mh, buf) = MenuState::render_switch_mob(next_lbl, false, self.metrics.dpi);

        let margin = (MENU_MARGIN_DIP * self.metrics.dpi).round() as i32;
        let offset = (MENU_OFFSET_DIP * self.metrics.dpi).round() as i32;
        let min_x = self.metrics.wa.x + margin;
        let max_x = (self.metrics.wa.x + self.metrics.wa.width - mw as i32 - margin).max(min_x);
        let min_y = self.metrics.wa.y + margin;
        let max_y = (self.metrics.wa.y + self.metrics.wa.height - mh as i32 - margin).max(min_y);
        let mx = (screen_x + offset).clamp(min_x, max_x);
        let my = (screen_y - mh as i32 / 2).clamp(min_y, max_y);
        self.menu_pos = (mx, my);
        self.menu_size = (mw, mh);
        self.menu_prev_btn_down = mouse_buttons_down();

        self.menu_layer
            .update_layered(self.menu_win, mx, my, mw, mh, &buf);
        show_window_noactivate(self.menu_win);
        sync_z_order(
            self.oz_win,
            self.card_win,
            self.menu_win,
            self.card_shown,
            true,
        );
    }

    fn render_menu_hover(&mut self, hovered: bool) {
        if !self.menu_open || self.menu_hovered == hovered {
            return;
        }
        self.menu_hovered = hovered;
        let next_lbl = mob_label(next_mob(self.settings.mob));
        let (mw, mh, buf) = MenuState::render_switch_mob(next_lbl, hovered, self.metrics.dpi);
        let (mx, my) = self.menu_pos;
        self.menu_layer
            .update_layered(self.menu_win, mx, my, mw, mh, &buf);
    }

    fn close_menu(&mut self) {
        if !self.menu_open {
            return;
        }
        self.menu_open = false;
        self.menu_hovered = false;
        self.menu_size = (0, 0);
        self.menu_prev_btn_down = false;
        hide_window(self.menu_win);
        sync_z_order(
            self.oz_win,
            self.card_win,
            self.menu_win,
            self.card_shown,
            false,
        );
    }

    fn hits_pet(&self, sx: i32, sy: i32, touch: bool) -> bool {
        let scale = self.metrics.scale_for_pet_size(self.settings.pet_size);
        let floor_y = self.metrics.floor_y(scale);
        let wx = self.metrics.screen_px_to_world_x(sx);
        let wh = self
            .metrics
            .height_above_floor_dip(self.metrics.screen_px_to_dip_y(sy), floor_y);
        let pad_x = if touch { 0.45 } else { 0.25 };
        let pad_bottom = if touch { TOUCH_PAD_BOTTOM_UNITS } else { 0.1 };
        let pad_top = if touch { 0.45 } else { 0.3 };
        let hw = self.character.mob.half_width();
        let h = self.character.mob.height();
        (wx - self.character.x).abs() < (hw + pad_x) * scale
            && wh > self.character.lift - pad_bottom * scale
            && wh < self.character.lift + (h + pad_top) * scale
    }

    fn begin_drag(&mut self, sx: i32, sy: i32) {
        let scale = self.metrics.scale_for_pet_size(self.settings.pet_size);
        let floor_y = self.metrics.floor_y(scale);
        let wx = self.metrics.screen_px_to_world_x(sx);
        let wh = self
            .metrics
            .height_above_floor_dip(self.metrics.screen_px_to_dip_y(sy), floor_y);
        self.drag_grab_offset_x = wx - self.character.x;
        self.drag_grab_offset_h = wh - self.character.lift;
        self.drag_last_x = self.character.x;
        self.drag_last_t = Instant::now();
        self.drag_vx_smooth = 0.0;
        self.card.set_side_anchor(None);
        self.character.start_carry();
    }

    fn update_drag(&mut self, sx: i32, sy: i32) {
        let scale = self.metrics.scale_for_pet_size(self.settings.pet_size);
        let floor_y = self.metrics.floor_y(scale);
        let wx = self.metrics.screen_px_to_world_x(sx);
        let wh = self
            .metrics
            .height_above_floor_dip(self.metrics.screen_px_to_dip_y(sy), floor_y);
        let target_x = wx - self.drag_grab_offset_x;
        let target_h = (wh - self.drag_grab_offset_h).max(0.0);

        let now = Instant::now();
        let dt = now.duration_since(self.drag_last_t).as_secs_f32().max(1e-3);
        let inst_vx = (target_x - self.drag_last_x) / dt;
        self.drag_vx_smooth += (inst_vx - self.drag_vx_smooth) * (1.0 - (-8.0 * dt).exp());
        self.drag_last_x = target_x;
        self.drag_last_t = now;

        self.character.drag_to(target_x, target_h, self.drag_vx_smooth);
    }

    fn finish_drag(&mut self, vx_px_s: f32, vy_px_s: f32) {
        let scale = self.metrics.scale_for_pet_size(self.settings.pet_size);
        let ppu = self.metrics.ppu();
        let cap = MAX_THROW_UNITS * scale;
        let vx = (vx_px_s / ppu).clamp(-cap, cap);
        // Screen +Y is down, world lift +Y is up.
        let vy = (-vy_px_s / ppu).clamp(-cap, cap);
        self.character.release_drag(vx, vy);
    }

    fn handle_press_down(&mut self, sx: i32, sy: i32, pointer_id: Option<u32>) -> bool {
        let now_ms = self.now_ms();
        self.pointer_over_ms = now_ms;
        if self.menu_open {
            self.close_menu();
            return false;
        }
        let touch = pointer_id.is_some();
        if !self.hits_pet(sx, sy, touch) {
            return false;
        }
        let accepted = match pointer_id {
            Some(id) => self.input.on_pointer_down(id, sx, sy, now_ms),
            None => self.input.on_mouse_down(sx, sy, now_ms),
        };
        if accepted {
            let scale = self.metrics.scale_for_pet_size(self.settings.pet_size);
            let floor_y = self.metrics.floor_y(scale);
            let wx = self.metrics.screen_px_to_world_x(sx);
            let wh = self
                .metrics
                .height_above_floor_dip(self.metrics.screen_px_to_dip_y(sy), floor_y);
            self.drag_grab_offset_x = wx - self.character.x;
            self.drag_grab_offset_h = wh - self.character.lift;
        }
        accepted
    }

    fn apply_drag_update(&mut self, update: DragUpdate, sx: i32, sy: i32) {
        match update {
            DragUpdate::None => {}
            DragUpdate::StartDrag { .. } => {
                self.begin_drag(sx, sy);
                self.update_drag(sx, sy);
            }
            DragUpdate::Dragging { x, y } => self.update_drag(x, y),
            DragUpdate::LongPress { x, y } => self.open_menu(x, y),
        }
    }

    fn apply_drag_end(&mut self, end: DragEnd, was_dragging: bool) {
        match end {
            DragEnd::None => {}
            DragEnd::Pet => self.character.pet(),
            DragEnd::Release { vx, vy } => self.finish_drag(vx, vy),
            DragEnd::Cancelled => {
                // Only unwind carry when an active drag was interrupted; never wake/interrupt idle/sleep taps.
                if was_dragging {
                    self.character.release_drag(0.0, 0.0);
                }
            }
        }
    }

    fn handle_selection_events(&mut self) {
        while let Ok(ev) = self.sel_rx.try_recv() {
            if !self.settings.auto_explain {
                continue;
            }
            let now_ms = self.now_ms();
            if self.input.is_dragging() || now_ms.saturating_sub(self.pointer_over_ms) < POINTER_GRACE_MS {
                continue;
            }

            let scale = self.metrics.scale_for_pet_size(self.settings.pet_size);
            let (min_x, max_x) = self.metrics.movement_range(scale);
            let max_lift = self.metrics.max_lift(self.character.mob.height(), scale);
            let floor_y = self.metrics.floor_y(scale);

            let text_top_dip = self.metrics.screen_px_to_dip_y(ev.y);
            let raw_bottom_dip = self.metrics.screen_px_to_dip_y(ev.bottom);
            let text_bottom_dip = if raw_bottom_dip > text_top_dip {
                raw_bottom_dip
            } else {
                text_top_dip + 20.0
            };
            let text_top_px = ev.y - self.metrics.wa.y;
            let text_bottom_px = if ev.bottom > ev.y {
                ev.bottom - self.metrics.wa.y
            } else {
                text_top_px + (20.0 * self.metrics.dpi).round() as i32
            };
            let anchor_x = self.metrics.screen_px_to_world_x(ev.x);

            let (target_x, desired_lift) = if self.card_theme == CardTheme::Scroll {
                let body_gap = (96.0 - 0.68 * self.settings.pet_size as f32).max(24.0);
                let needed_above =
                    (24.0 + body_gap + 1.22 * self.settings.pet_size as f32).max(200.0);
                let place_below = text_top_dip < needed_above;
                let tx = anchor_x.clamp(min_x, max_x);
                if place_below {
                    let root = Mat4::translation(0.0, 0.0, 0.0)
                        .mul(&Mat4::rotation_y(self.character.facing()))
                        .mul(&Mat4::scale(scale, scale, scale));
                    let head_offset_px =
                        (self.character.mob.head_world_pos(&root).y * PIXELS_PER_UNIT).max(0.0);
                    let pet_root_below_y = text_bottom_dip
                        + 12.0
                        + (85.0 + head_offset_px).max(1.22 * self.settings.pet_size as f32);
                    let lift = self
                        .metrics
                        .height_above_floor_dip(pet_root_below_y, floor_y);
                    self.card.set_side_anchor(Some(SideAnchor {
                        below: true,
                        top: text_top_px,
                        bottom: text_bottom_px,
                    }));
                    (tx, lift)
                } else {
                    let lift = self
                        .metrics
                        .height_above_floor_dip(text_top_dip - body_gap, floor_y);
                    self.card.set_side_anchor(Some(SideAnchor {
                        below: false,
                        top: text_top_px,
                        bottom: text_bottom_px,
                    }));
                    (tx, lift)
                }
            } else {
                self.card.set_side_anchor(None);
                let offset_x = if anchor_x > max_x - 1.4 * scale {
                    -1.1 * scale
                } else {
                    1.1 * scale
                };
                let tx = (anchor_x + offset_x).clamp(min_x, max_x);
                let vh = self.metrics.vh();
                let lift = (vh - text_top_dip - 40.0) / PIXELS_PER_UNIT
                    - self.character.mob.height() * scale * 0.7;
                (tx, lift)
            };

            let target_lift = desired_lift.clamp(0.0, max_lift);
            self.character.social_mode = true;
            self.character.rest_lift = target_lift;
            self.character.target_x = target_x;
            self.character.trigger("curious", true);

            self.lookup_seq = self.lookup_seq.wrapping_add(1);
            self.active_lookup_id = self.lookup_seq;
            self.card.show_loading();
            let _ = self.dict_tx.send((self.active_lookup_id, ev.word));
            self.render_and_present_card();
        }
    }

    fn handle_dict_results(&mut self) {
        while let Ok((id, res)) = self.dict_rx.try_recv() {
            if id != self.active_lookup_id || !self.card.is_open() {
                continue;
            }
            self.card.show_result(res);
            self.render_and_present_card();
        }
    }

    fn poll_cursor(&mut self) {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return;
        }
        if self.menu_open {
            let down = mouse_buttons_down();
            let (mx, my) = self.menu_pos;
            let (mw, mh) = self.menu_size;
            let inside = pt.x >= mx
                && pt.x < mx + mw as i32
                && pt.y >= my
                && pt.y < my + mh as i32;
            if should_dismiss_menu_outside(down, self.menu_prev_btn_down, inside) {
                self.close_menu();
            } else {
                self.menu_prev_btn_down = down;
            }
        }
        let pos = (pt.x, pt.y);
        if self.last_cursor_screen != Some(pos) {
            self.last_cursor_screen = Some(pos);
            self.ambient_cursor = Some((pt.x, pt.y, self.now_ms()));
        }
    }

    fn poll_idle_sleep(&mut self) {
        let idle_s = system_idle_seconds();
        let limit_s = (self.settings.idle_sleep_min as f64) * 60.0;
        if limit_s > 0.0 && !self.idle_sleeping && idle_s >= limit_s {
            self.idle_sleeping = true;
            if !is_asleep(self.character.state_name()) {
                self.character.trigger("sleepy", true);
            }
        } else if self.idle_sleeping && idle_s < (IDLE_POLL_MS as f64 / 1000.0) {
            self.idle_sleeping = false;
            if is_asleep(self.character.state_name()) {
                self.character.trigger("wake", true);
            }
        }
    }

    fn head_screen_px(&self) -> (i32, i32) {
        let scale = self.metrics.scale_for_pet_size(self.settings.pet_size);
        let floor_y = self.metrics.floor_y(scale);
        let root_world = Mat4::translation(self.character.x, floor_y + self.character.lift, 0.0)
            .mul(&Mat4::rotation_y(self.character.facing()))
            .mul(&Mat4::scale(scale, scale, scale));
        let head = self.character.mob.head_world_pos(&root_world);
        self.metrics.world_to_screen_px(head.x, head.y)
    }

    fn render_and_present_card(&mut self) {
        if !self.card.is_open() {
            if self.card_shown {
                hide_window(self.card_win);
                self.card_shown = false;
                sync_z_order(
                    self.oz_win,
                    self.card_win,
                    self.menu_win,
                    false,
                    self.menu_open,
                );
            }
            return;
        }

        let dpi = self.metrics.dpi;
        let (head_sx, head_sy) = self.head_screen_px();
        let head_rel_x = head_sx - self.metrics.wa.x;
        let head_rel_y = head_sy - self.metrics.wa.y;
        let vw_px = self.metrics.wa.width;
        let vh_px = self.metrics.wa.height;

        // Compute Speech Bubble tail side in physical work-area pixels (matching anchor_position).
        if self.card_theme == CardTheme::Bubble {
            let est_w_px = if self.card_size.0 > 0 {
                self.card_size.0 as i32
            } else {
                (BUBBLE_EST_W_DIP * dpi).round() as i32
            };
            self.card
                .set_place_right(bubble_place_right(head_rel_x, est_w_px, dpi));
        }

        let rendered_dirty = if let Some((w, h, buf)) = self.card.render(dpi) {
            self.card_size = (w, h);
            self.card_buf_cache.clear();
            self.card_buf_cache.extend_from_slice(buf);
            true
        } else {
            false
        };

        if self.card_buf_cache.is_empty() || self.card_size.0 == 0 || self.card_size.1 == 0 {
            return;
        }

        // Re-check tail direction once real bubble width is known after first render.
        if self.card_theme == CardTheme::Bubble && rendered_dirty {
            let real_w_px = self.card_size.0 as i32;
            self.card
                .set_place_right(bubble_place_right(head_rel_x, real_w_px, dpi));
            if let Some((w, h, buf)) = self.card.render(dpi) {
                self.card_size = (w, h);
                self.card_buf_cache.clear();
                self.card_buf_cache.extend_from_slice(buf);
            }
        }

        let (card_rel_x, card_rel_y) =
            self.card
                .anchor_position(head_rel_x, head_rel_y, vw_px, vh_px, dpi);
        let card_px_x = self.metrics.wa.x + card_rel_x;
        let card_px_y = self.metrics.wa.y + card_rel_y;
        let new_pos = (card_px_x, card_px_y);

        if rendered_dirty || self.card_pos != Some(new_pos) {
            self.card_layer.update_layered(
                self.card_win,
                card_px_x,
                card_px_y,
                self.card_size.0,
                self.card_size.1,
                &self.card_buf_cache,
            );
            self.card_pos = Some(new_pos);
        }

        if !self.card_shown {
            show_window_noactivate(self.card_win);
            self.card_shown = true;
            sync_z_order(
                self.oz_win,
                self.card_win,
                self.menu_win,
                true,
                self.menu_open,
            );
        }
    }

    fn render_and_present_oz(&mut self) {
        let scale = self.metrics.scale_for_pet_size(self.settings.pet_size);
        let ppu = self.metrics.ppu();
        let floor_y = self.metrics.floor_y(scale);

        let w = self.oz_win_w;
        let h = self.oz_win_h;
        let wf = w as f32;
        let hf = h as f32;

        self.oz_surface.clear();

        // Contact shadow ellipse on the floor (fades as pet lifts away from floor).
        let shadow_strength = (1.0 - self.character.lift / (1.2 * scale)).clamp(0.0, 1.0);
        if shadow_strength > 0.01 {
            let local_root_py = hf * 0.5 - self.oz_local_root_y * ppu;
            let shadow_py = local_root_py + self.character.lift * ppu;
            let shadow_rx = (self.character.mob.half_width() * 0.85 * scale * ppu).max(6.0);
            let shadow_ry = (shadow_rx * 0.28).max(3.0);
            if shadow_py + shadow_ry >= 0.0 && shadow_py - shadow_ry <= hf {
                self.oz_surface.draw_shadow_ellipse(
                    wf * 0.5,
                    shadow_py,
                    shadow_rx,
                    shadow_ry,
                    0.28 * shadow_strength,
                );
            }
        }

        // Render 3D mob into local surface.
        let root_local = Mat4::translation(0.0, self.oz_local_root_y, 0.0)
            .mul(&Mat4::rotation_y(self.character.facing()))
            .mul(&Mat4::scale(scale, scale, scale));
        self.character
            .mob
            .render(&mut self.oz_surface, &root_local, &self.oz_view_proj);

        // Compute target screen position before painting hit-pad so we can clamp to work area.
        let (root_sx, root_sy) = self
            .metrics
            .world_to_screen_px(self.character.x, floor_y + self.character.lift);
        let local_root_py = (hf * 0.5 - self.oz_local_root_y * ppu).round() as i32;
        self.oz_win_x = root_sx - (w / 2) as i32;
        self.oz_win_y = root_sy - local_root_py;

        // Paint alpha=1 touch hit-pad ellipse over torso/head center, capped to hits_pet's
        // lower bound and clamped to the work-area bottom so it never swallows taskbar clicks.
        let head_local = self.character.mob.head_world_pos(&root_local);
        let mob_h = self.character.mob.height();
        let body_cx = wf * 0.5;
        let body_cy = local_root_py as f32 - mob_h * 0.5 * scale * ppu;
        let pad_rx = ((self.character.mob.half_width() + 0.35) * scale * ppu).min(wf * 0.44);
        let pad_ry = ((mob_h * 0.5 + 0.25) * scale * ppu).min(hf * 0.42);
        let hits_bottom_row =
            (local_root_py as f32 + TOUCH_PAD_BOTTOM_UNITS * scale * ppu).floor() as i32 - 1;
        let wa_bottom_row = (self.metrics.wa.y + self.metrics.wa.height) - self.oz_win_y - 1;
        let max_hit_row = hits_bottom_row.min(wa_bottom_row);
        self.oz_surface
            .paint_hit_pad_ellipse_clamped(body_cx, body_cy, pad_rx, pad_ry, max_hit_row);

        // Draw floating emote glyphs relative to the pet's head.
        let head_px_x = wf * 0.5 + head_local.x * ppu;
        let head_px_y = hf * 0.5 - head_local.y * ppu;
        for emote in self.character.active_emotes() {
            let ex = head_px_x + emote.screen_dx * self.metrics.dpi;
            let ey = head_px_y + emote.screen_dy * self.metrics.dpi;
            let size_px = (emote.scale * ppu).max(1.0);
            draw_emote_glyph(
                &mut self.oz_surface.bgra,
                w,
                h,
                emote.glyph,
                ex,
                ey,
                size_px,
                emote.color,
                emote.opacity,
            );
        }

        // Move oz_win atomically via UpdateLayeredWindow pptDst.
        self.oz_layer.update_layered(
            self.oz_win,
            self.oz_win_x,
            self.oz_win_y,
            w,
            h,
            &self.oz_surface.bgra,
        );
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().clamp(0.0, 0.05);
        self.last_frame = now;

        // Touch long-press check (550ms hold without moving >= 12px).
        let now_ms = self.now_ms();
        if let Some((lx, ly)) = self.input.check_touch_long_press(now_ms) {
            self.open_menu(lx, ly);
        }

        // Update ambient gaze attention (height above floor!).
        if !self.input.is_dragging() {
            let scale = self.metrics.scale_for_pet_size(self.settings.pet_size);
            let floor_y = self.metrics.floor_y(scale);
            let gaze = self
                .ambient_cursor
                .filter(|&(_, _, t)| now_ms.saturating_sub(t) < AMBIENT_GAZE_MS);
            if let Some((gx, gy, _)) = gaze {
                if self.character.state_name() != "drop" {
                    let wx = self.metrics.screen_px_to_world_x(gx);
                    let h_above_floor = self
                        .metrics
                        .height_above_floor_dip(self.metrics.screen_px_to_dip_y(gy), floor_y);
                    self.character.attention = Some((wx, h_above_floor));
                } else {
                    self.character.attention = None;
                }
            } else {
                self.character.attention = None;
            }
        }

        self.character.update(dt, &self.settings);
        self.render_and_present_oz();
        if self.card.is_open() {
            self.render_and_present_card();
        }
        self.set_timer_fps(self.character.target_fps());
    }
}

thread_local! {
    static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut AppState) -> R) -> Option<R> {
    APP.with(|cell| {
        let mut borrow = cell.try_borrow_mut().ok()?;
        let state = borrow.as_mut()?;
        Some(f(state))
    })
}

unsafe extern "system" fn oz_wndproc(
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
        WM_KEYDOWN => {
            if wparam.0 == 0x1B {
                let _ = with_app(|s| s.close_menu());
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

unsafe extern "system" fn card_wndproc(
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

unsafe extern "system" fn menu_wndproc(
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
        WM_KEYDOWN => {
            if wparam.0 == 0x1B {
                let _ = with_app(|s| s.close_menu());
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn main() {
    let Some(_guard) = InstanceGuard::acquire("Local\\OzComplexWordTranslatorMutex") else {
        return;
    };

    enable_per_monitor_v2_dpi();

    if register_layered_class(CLASS_OZ, Some(oz_wndproc)).is_err()
        || register_layered_class(CLASS_CARD, Some(card_wndproc)).is_err()
        || register_layered_class(CLASS_MENU, Some(menu_wndproc)).is_err()
    {
        return;
    }

    let Ok(oz_win) = create_layered_window(CLASS_OZ, "Oz Complex Word Translator", 0) else {
        return;
    };
    let Ok(card_win) = create_layered_window(CLASS_CARD, "Oz Dictionary Card", 0) else {
        return;
    };
    let Ok(menu_win) = create_layered_window(CLASS_MENU, "Oz Mob Menu", 0) else {
        return;
    };

    let settings = load_settings();
    let dpi = dpi_scale_for_window(oz_win);
    let metrics = ScreenMetrics {
        wa: work_area(),
        dpi,
    };
    let scale = metrics.scale_for_pet_size(settings.pet_size);
    let (min_x, max_x) = metrics.movement_range(scale);
    let mob = create_mob(settings.mob);
    let max_lift = metrics.max_lift(mob.height(), scale);
    let mut character = Character::new(mob, scale, min_x, max_x, max_lift);
    // Start slightly left of center near the right side of the primary work area or center.
    character.x = 0.0;
    character.target_x = 0.0;

    let card_theme = resolve_card_theme(settings.mob, settings.text_box_style);
    let mut card = CardState::new();
    card.set_theme(card_theme);

    let (dict_req_tx, dict_req_rx) = mpsc::channel::<(u64, String)>();
    let (dict_res_tx, dict_res_rx) = mpsc::channel::<(u64, Result<DictEntry, LookupError>)>();
    let oz_win_raw = oz_win.0 as isize;
    thread::Builder::new()
        .name("oz-dictionary".to_string())
        .spawn(move || {
            let mut client = DictionaryClient::new();
            while let Ok((id, word)) = dict_req_rx.recv() {
                let res = client.lookup(&word);
                if dict_res_tx.send((id, res)).is_err() {
                    break;
                }
                unsafe {
                    let _ = PostMessageW(
                        HWND(oz_win_raw as *mut core::ffi::c_void),
                        WM_APP_DICT_RESULT,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        })
        .ok();

    let (sel_tx, sel_rx) = mpsc::channel::<SelectionEvent>();
    let watcher = if settings.auto_explain {
        Some(spawn_selection_watcher(oz_win, sel_tx.clone()))
    } else {
        None
    };

    let tray = TrayIcon::new(oz_win);
    let now = Instant::now();
    let mut app = AppState {
        oz_win,
        card_win,
        menu_win,
        tray: Some(tray),
        watcher,
        settings,
        metrics,
        character,
        card,
        card_theme,
        input: InputState::new(),
        drag_grab_offset_x: 0.0,
        drag_grab_offset_h: 0.0,
        drag_last_x: 0.0,
        drag_last_t: now,
        drag_vx_smooth: 0.0,
        oz_surface: Surface::new(1, 1),
        oz_layer: LayeredSurface::new(),
        card_layer: LayeredSurface::new(),
        menu_layer: LayeredSurface::new(),
        oz_win_x: 0,
        oz_win_y: 0,
        oz_win_w: 1,
        oz_win_h: 1,
        oz_local_root_y: 0.0,
        oz_view_proj: Mat4::identity(),
        card_pos: None,
        card_size: (0, 0),
        card_buf_cache: Vec::new(),
        card_shown: false,
        card_touch: CardTouchState::default(),
        menu_open: false,
        menu_hovered: false,
        menu_pos: (0, 0),
        menu_size: (0, 0),
        menu_prev_btn_down: false,
        epoch: now,
        last_frame: now,
        current_fps: 0,
        idle_sleeping: false,
        pointer_over_ms: 0,
        last_cursor_screen: None,
        ambient_cursor: None,
        lookup_seq: 0,
        active_lookup_id: 0,
        dict_tx: dict_req_tx,
        dict_rx: dict_res_rx,
        sel_tx,
        sel_rx,
        in_menu_modal: false,
    };

    app.rebuild_oz_surface_layout();
    app.render_and_present_oz();
    show_window_noactivate(oz_win);
    sync_z_order(oz_win, card_win, menu_win, false, false);
    app.set_timer_fps(app.character.target_fps());

    unsafe {
        let _ = SetTimer(oz_win, TIMER_IDLE, IDLE_POLL_MS, None);
        let _ = SetTimer(oz_win, TIMER_CURSOR, CURSOR_POLL_MS, None);
    }

    APP.with(|cell| {
        *cell.borrow_mut() = Some(app);
    });

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = KillTimer(oz_win, TIMER_FRAME);
        let _ = KillTimer(oz_win, TIMER_IDLE);
        let _ = KillTimer(oz_win, TIMER_CURSOR);
    }

    // Drop watcher and tray icon cleanly before exit.
    APP.with(|cell| {
        let _ = cell.borrow_mut().take();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_outside_dismiss_uses_rising_edge_only() {
        // Rising edge outside closes the menu.
        assert!(should_dismiss_menu_outside(true, false, false));
        // Button held down (e.g. long-press that opened menu) does not close it.
        assert!(!should_dismiss_menu_outside(true, true, false));
        // Press inside menu does not close it via outside dismiss.
        assert!(!should_dismiss_menu_outside(true, false, true));
        // Release or idle never closes it.
        assert!(!should_dismiss_menu_outside(false, true, false));
        assert!(!should_dismiss_menu_outside(false, false, false));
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
}
