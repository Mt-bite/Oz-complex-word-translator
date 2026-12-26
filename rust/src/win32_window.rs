//! Win32 layered window helpers, PerMonitorV2 DPI awareness, and cached DIBSection uploader.

use std::ffi::c_void;

pub use oz_complex_word_translator::to_wide_nul;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP,
    HDC, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, LoadCursorW, RegisterClassExW, SetWindowPos, ShowWindow,
    SystemParametersInfoW, UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, HICON, HWND_TOPMOST,
    IDC_ARROW, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOREDRAW, SWP_NOSIZE, SW_HIDE,
    SW_SHOWNOACTIVATE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ULW_ALPHA, UPDATE_LAYERED_WINDOW_FLAGS,
    WNDCLASSEXW, WNDPROC, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkArea {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Enable Per-Monitor V2 DPI awareness before creating any windows.
pub fn enable_per_monitor_v2_dpi() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Returns the primary monitor work area in physical pixels.
pub fn work_area() -> WorkArea {
    let mut rc = RECT::default();
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rc as *mut RECT as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if ok.is_ok() && rc.right > rc.left && rc.bottom > rc.top {
        WorkArea {
            x: rc.left,
            y: rc.top,
            width: rc.right - rc.left,
            height: rc.bottom - rc.top,
        }
    } else {
        WorkArea {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        }
    }
}

/// Returns the DPI scale factor for a window (1.0 == 96 DPI).
pub fn dpi_scale_for_window(hwnd: HWND) -> f32 {
    let dpi = unsafe {
        if !hwnd.0.is_null() {
            let d = GetDpiForWindow(hwnd);
            if d > 0 {
                d
            } else {
                GetDpiForSystem()
            }
        } else {
            GetDpiForSystem()
        }
    };
    if dpi == 0 {
        1.0
    } else {
        (dpi as f32 / 96.0).max(0.5)
    }
}

pub fn register_layered_class(class_name: &str, wndproc: WNDPROC) -> Result<(), windows::core::Error> {
    let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None)? }.into();
    let class_w = to_wide_nul(class_name);
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW)? };
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: wndproc,
        hInstance: hinstance,
        hIcon: HICON::default(),
        hCursor: cursor,
        lpszClassName: PCWSTR(class_w.as_ptr()),
        ..Default::default()
    };
    let atom = unsafe { RegisterClassExW(&wc) };
    if atom == 0 {
        let err = windows::core::Error::from_win32();
        // Class already registered (ERROR_CLASS_ALREADY_EXISTS = 1410) is acceptable.
        if err.code().0 as u32 != 0x8007_0582 {
            return Err(err);
        }
    }
    Ok(())
}

/// Creates a popup layered window without `WS_EX_TRANSPARENT` so alpha >= 1 pixels receive input.
pub fn create_layered_window(
    class_name: &str,
    title: &str,
    user_data: isize,
) -> Result<HWND, windows::core::Error> {
    let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None)? }.into();
    let class_w = to_wide_nul(class_name);
    let title_w = to_wide_nul(title);
    let ex_style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
    unsafe {
        CreateWindowExW(
            ex_style,
            PCWSTR(class_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            hinstance,
            Some(user_data as *const c_void),
        )
    }
}

/// Cached compatible DC + 32bpp top-down DIBSection for zero-allocation steady-state `UpdateLayeredWindow`.
pub struct LayeredSurface {
    hdc: HDC,
    hbmp: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u8,
    width: u32,
    height: u32,
}

impl Default for LayeredSurface {
    fn default() -> Self {
        Self::new()
    }
}

impl LayeredSurface {
    pub fn new() -> Self {
        Self {
            hdc: HDC::default(),
            hbmp: HBITMAP::default(),
            old_obj: HGDIOBJ::default(),
            bits: std::ptr::null_mut(),
            width: 0,
            height: 0,
        }
    }

    fn release(&mut self) {
        unsafe {
            if !self.hdc.0.is_null() {
                if !self.old_obj.0.is_null() {
                    let _ = SelectObject(self.hdc, self.old_obj);
                    self.old_obj = HGDIOBJ::default();
                }
                if !self.hbmp.0.is_null() {
                    let _ = DeleteObject(self.hbmp);
                    self.hbmp = HBITMAP::default();
                }
                let _ = DeleteDC(self.hdc);
                self.hdc = HDC::default();
            } else if !self.hbmp.0.is_null() {
                let _ = DeleteObject(self.hbmp);
                self.hbmp = HBITMAP::default();
            }
        }
        self.bits = std::ptr::null_mut();
        self.width = 0;
        self.height = 0;
    }

    fn ensure_size(&mut self, w: u32, h: u32) -> bool {
        if w == 0 || h == 0 {
            return false;
        }
        if self.width == w && self.height == h && !self.hdc.0.is_null() && !self.bits.is_null() {
            return true;
        }
        self.release();
        unsafe {
            let hdc = CreateCompatibleDC(None);
            if hdc.0.is_null() {
                return false;
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32), // top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let Ok(hbmp) = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(hdc);
                return false;
            };
            if hbmp.0.is_null() || bits.is_null() {
                if !hbmp.0.is_null() {
                    let _ = DeleteObject(hbmp);
                }
                let _ = DeleteDC(hdc);
                return false;
            }
            let old_obj = SelectObject(hdc, hbmp);
            self.hdc = hdc;
            self.hbmp = hbmp;
            self.old_obj = old_obj;
            self.bits = bits as *mut u8;
            self.width = w;
            self.height = h;
        }
        true
    }

    /// Uploads a premultiplied BGRA buffer atomically via `UpdateLayeredWindow` (`pptDst` moves the window).
    pub fn update_layered(&mut self, hwnd: HWND, x: i32, y: i32, w: u32, h: u32, bgra: &[u8]) {
        if hwnd.0.is_null() || w == 0 || h == 0 {
            return;
        }
        let expected = (w as usize) * (h as usize) * 4;
        if bgra.len() < expected {
            return;
        }
        if !self.ensure_size(w, h) {
            return;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bgra.as_ptr(), self.bits, expected);
            let pt_dst = POINT { x, y };
            let pt_src = POINT { x: 0, y: 0 };
            let size = SIZE {
                cx: w as i32,
                cy: h as i32,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&pt_dst),
                Some(&size),
                self.hdc,
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    /// Repositions a layered window without copying or re-uploading its pixel buffer.
    pub fn move_layered(&self, hwnd: HWND, x: i32, y: i32) {
        if hwnd.0.is_null() {
            return;
        }
        let pt_dst = POINT { x, y };
        unsafe {
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&pt_dst),
                None,
                HDC::default(),
                None,
                COLORREF(0),
                None,
                UPDATE_LAYERED_WINDOW_FLAGS(0),
            );
        }
    }
}

impl Drop for LayeredSurface {
    fn drop(&mut self) {
        self.release();
    }
}

/// Strictly for Z-order under `HWND_TOPMOST` (never moves or resizes the window).
pub fn set_z_order_topmost_above(hwnd: HWND, insert_after: Option<HWND>) {
    if hwnd.0.is_null() {
        return;
    }
    let after = insert_after.unwrap_or(HWND_TOPMOST);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW,
        );
    }
}

/// Keeps `oz_win` strictly above `card_win` and `menu_win` strictly above `oz_win` under `HWND_TOPMOST`.
pub fn sync_z_order(oz_win: HWND, card_win: HWND, menu_win: HWND, card_open: bool, menu_open: bool) {
    if menu_open {
        set_z_order_topmost_above(menu_win, Some(HWND_TOPMOST));
        set_z_order_topmost_above(oz_win, Some(menu_win));
    } else {
        set_z_order_topmost_above(oz_win, Some(HWND_TOPMOST));
    }
    if card_open {
        set_z_order_topmost_above(card_win, Some(oz_win));
    }
}

pub fn show_window_noactivate(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

pub fn hide_window(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}
