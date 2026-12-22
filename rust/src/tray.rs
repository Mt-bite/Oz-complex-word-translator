//! System tray icon (`Shell_NotifyIconW`) and context menu matching `electron/main.js`.

use std::ffi::c_void;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    PostMessageW, SetForegroundWindow, TrackPopupMenu, HICON, HMENU, ICONINFO, MF_CHECKED,
    MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_NONOTIFY, TPM_RETURNCMD, WM_APP, WM_NULL,
};

use oz_complex_word_translator::render3d::Texture;
use oz_complex_word_translator::settings::{MobKind, Settings, TextBoxStyle, SIZES};
use crate::win32_window::to_wide_nul;

pub const WM_TRAYICON: u32 = WM_APP + 1;
const TRAY_UID: u32 = 1;
const TRAY_ICON_PNG: &[u8] = include_bytes!("../../assets/trayWin.png");

const CMD_TOGGLE_SLEEP: u32 = 1001;
const CMD_DANCE: u32 = 1002;
const CMD_WAVE: u32 = 1003;
const CMD_AUTO_WALK: u32 = 1004;
const CMD_AUTO_EXPLAIN: u32 = 1005;
const CMD_MOB_BEE: u32 = 1010;
const CMD_MOB_AXOLOTL: u32 = 1011;
const CMD_MOB_RAVEN: u32 = 1012;
const CMD_TEXT_AUTO: u32 = 1020;
const CMD_TEXT_SCROLL: u32 = 1021;
const CMD_TEXT_BUBBLE: u32 = 1022;
const CMD_SIZE_SMALL: u32 = 1030;
const CMD_SIZE_MEDIUM: u32 = 1031;
const CMD_SIZE_LARGE: u32 = 1032;
const CMD_IDLE_0: u32 = 1040;
const CMD_IDLE_2: u32 = 1041;
const CMD_IDLE_5: u32 = 1042;
const CMD_IDLE_15: u32 = 1043;
const CMD_OPEN_AT_LOGIN: u32 = 1050;
const CMD_QUIT: u32 = 1099;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    ToggleSleep,
    Dance,
    Wave,
    ToggleAutoWalk,
    ToggleAutoExplain,
    SetMob(MobKind),
    SetTextBoxStyle(TextBoxStyle),
    SetPetSize(u32),
    SetIdleSleepMin(u32),
    ToggleOpenAtLogin,
    Quit,
}

pub struct TrayIcon {
    hwnd: HWND,
    hicon: HICON,
    added: bool,
}

fn create_hicon_from_png(bytes: &[u8]) -> HICON {
    let tex = Texture::from_png_bytes(bytes);
    if tex.width == 0 || tex.height == 0 {
        return HICON::default();
    }
    let w = tex.width as i32;
    let h = tex.height as i32;
    unsafe {
        let hdc = CreateCompatibleDC(None);
        if hdc.0.is_null() {
            return HICON::default();
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(hbm_color) = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(hdc);
            return HICON::default();
        };
        if !hbm_color.0.is_null() && !bits.is_null() {
            let dst = std::slice::from_raw_parts_mut(
                bits as *mut u8,
                (tex.width as usize) * (tex.height as usize) * 4,
            );
            for (d, s) in dst.chunks_exact_mut(4).zip(tex.rgba.chunks_exact(4)) {
                let a = s[3] as u16;
                let r = ((s[0] as u16) * a + 127) / 255;
                let g = ((s[1] as u16) * a + 127) / 255;
                let b = ((s[2] as u16) * a + 127) / 255;
                d[0] = b as u8;
                d[1] = g as u8;
                d[2] = r as u8;
                d[3] = a as u8;
            }
        }
        let mask_stride = ((tex.width + 15) / 16) * 2;
        let mask_bytes = vec![0u8; (mask_stride * tex.height) as usize];
        let hbm_mask = CreateBitmap(w, h, 1, 1, Some(mask_bytes.as_ptr() as *const c_void));

        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let hicon = CreateIconIndirect(&info).unwrap_or_default();

        if !hbm_mask.0.is_null() {
            let _ = DeleteObject(hbm_mask);
        }
        if !hbm_color.0.is_null() {
            let _ = DeleteObject(hbm_color);
        }
        let _ = DeleteDC(hdc);
        hicon
    }
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Self {
        let hicon = create_hicon_from_png(TRAY_ICON_PNG);
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAYICON,
            hIcon: hicon,
            ..Default::default()
        };
        let tip = "Oz Complex Word Translator";
        for (dst, src) in nid.szTip.iter_mut().zip(tip.encode_utf16()) {
            *dst = src;
        }
        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid).as_bool() };
        Self { hwnd, hicon, added }
    }

    pub fn show_context_menu(&self, settings: &Settings, asleep: bool) -> Option<TrayCommand> {
        unsafe {
            let Ok(root) = CreatePopupMenu() else {
                return None;
            };
            let append_item = |menu: HMENU, id: u32, label: &str, checked: bool, enabled: bool| {
                let mut flags = MF_STRING;
                if checked {
                    flags |= MF_CHECKED;
                } else {
                    flags |= MF_UNCHECKED;
                }
                if !enabled {
                    flags |= MF_GRAYED;
                }
                let w = to_wide_nul(label);
                let _ = AppendMenuW(menu, flags, id as usize, PCWSTR(w.as_ptr()));
            };
            let append_sep = |menu: HMENU| {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            };
            let append_sub = |menu: HMENU, sub: HMENU, label: &str| {
                let w = to_wide_nul(label);
                let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, PCWSTR(w.as_ptr()));
            };

            append_item(
                root,
                CMD_TOGGLE_SLEEP,
                if asleep { "Wake up" } else { "Go to sleep" },
                false,
                true,
            );
            append_item(root, CMD_DANCE, "Dance", false, !asleep);
            append_item(root, CMD_WAVE, "Wave", false, !asleep);
            append_sep(root);
            append_item(root, CMD_AUTO_WALK, "Wanders around", settings.auto_walk, true);
            append_item(
                root,
                CMD_AUTO_EXPLAIN,
                "Auto-explain highlighted text",
                settings.auto_explain,
                true,
            );

            if let Ok(mob_menu) = CreatePopupMenu() {
                append_item(mob_menu, CMD_MOB_BEE, "Bee", settings.mob == MobKind::Bee, true);
                append_item(
                    mob_menu,
                    CMD_MOB_AXOLOTL,
                    "Axolotl",
                    settings.mob == MobKind::Axolotl,
                    true,
                );
                append_item(
                    mob_menu,
                    CMD_MOB_RAVEN,
                    "Raven",
                    settings.mob == MobKind::Raven,
                    true,
                );
                append_sub(root, mob_menu, "Mob");
            }

            if let Ok(text_menu) = CreatePopupMenu() {
                append_item(
                    text_menu,
                    CMD_TEXT_AUTO,
                    "Auto (Side box for Raven)",
                    settings.text_box_style == TextBoxStyle::Auto,
                    true,
                );
                if let Ok(side_menu) = CreatePopupMenu() {
                    append_item(
                        side_menu,
                        CMD_TEXT_SCROLL,
                        "Oz Scroll",
                        settings.text_box_style == TextBoxStyle::Scroll,
                        true,
                    );
                    append_sub(text_menu, side_menu, "Side text box");
                }
                append_item(
                    text_menu,
                    CMD_TEXT_BUBBLE,
                    "Speech Bubble",
                    settings.text_box_style == TextBoxStyle::Bubble,
                    true,
                );
                append_sub(root, text_menu, "Text box");
            }

            if let Ok(size_menu) = CreatePopupMenu() {
                append_item(size_menu, CMD_SIZE_SMALL, "Small", settings.pet_size == SIZES[0], true);
                append_item(
                    size_menu,
                    CMD_SIZE_MEDIUM,
                    "Medium",
                    settings.pet_size == SIZES[1],
                    true,
                );
                append_item(size_menu, CMD_SIZE_LARGE, "Large", settings.pet_size == SIZES[2], true);
                append_sub(root, size_menu, "Size");
            }

            if let Ok(idle_menu) = CreatePopupMenu() {
                append_item(idle_menu, CMD_IDLE_0, "Never", settings.idle_sleep_min == 0, true);
                append_item(
                    idle_menu,
                    CMD_IDLE_2,
                    "After 2 min",
                    settings.idle_sleep_min == 2,
                    true,
                );
                append_item(
                    idle_menu,
                    CMD_IDLE_5,
                    "After 5 min",
                    settings.idle_sleep_min == 5,
                    true,
                );
                append_item(
                    idle_menu,
                    CMD_IDLE_15,
                    "After 15 min",
                    settings.idle_sleep_min == 15,
                    true,
                );
                append_sub(root, idle_menu, "Sleep when idle");
            }

            append_item(
                root,
                CMD_OPEN_AT_LOGIN,
                "Open at login",
                settings.open_at_login,
                true,
            );
            append_sep(root);
            append_item(root, CMD_QUIT, "Quit Oz", false, true);

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let selected = TrackPopupMenu(
                root,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = PostMessageW(self.hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(root);

            match selected.0 as u32 {
                CMD_TOGGLE_SLEEP => Some(TrayCommand::ToggleSleep),
                CMD_DANCE => Some(TrayCommand::Dance),
                CMD_WAVE => Some(TrayCommand::Wave),
                CMD_AUTO_WALK => Some(TrayCommand::ToggleAutoWalk),
                CMD_AUTO_EXPLAIN => Some(TrayCommand::ToggleAutoExplain),
                CMD_MOB_BEE => Some(TrayCommand::SetMob(MobKind::Bee)),
                CMD_MOB_AXOLOTL => Some(TrayCommand::SetMob(MobKind::Axolotl)),
                CMD_MOB_RAVEN => Some(TrayCommand::SetMob(MobKind::Raven)),
                CMD_TEXT_AUTO => Some(TrayCommand::SetTextBoxStyle(TextBoxStyle::Auto)),
                CMD_TEXT_SCROLL => Some(TrayCommand::SetTextBoxStyle(TextBoxStyle::Scroll)),
                CMD_TEXT_BUBBLE => Some(TrayCommand::SetTextBoxStyle(TextBoxStyle::Bubble)),
                CMD_SIZE_SMALL => Some(TrayCommand::SetPetSize(SIZES[0])),
                CMD_SIZE_MEDIUM => Some(TrayCommand::SetPetSize(SIZES[1])),
                CMD_SIZE_LARGE => Some(TrayCommand::SetPetSize(SIZES[2])),
                CMD_IDLE_0 => Some(TrayCommand::SetIdleSleepMin(0)),
                CMD_IDLE_2 => Some(TrayCommand::SetIdleSleepMin(2)),
                CMD_IDLE_5 => Some(TrayCommand::SetIdleSleepMin(5)),
                CMD_IDLE_15 => Some(TrayCommand::SetIdleSleepMin(15)),
                CMD_OPEN_AT_LOGIN => Some(TrayCommand::ToggleOpenAtLogin),
                CMD_QUIT => Some(TrayCommand::Quit),
                _ => None,
            }
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            if self.added {
                let nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: self.hwnd,
                    uID: TRAY_UID,
                    ..Default::default()
                };
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                self.added = false;
            }
            if !self.hicon.0.is_null() {
                let _ = DestroyIcon(self.hicon);
                self.hicon = HICON::default();
            }
        }
    }
}
