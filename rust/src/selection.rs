use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::core::{w, HRESULT, Interface, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GlobalFree, HANDLE, HGLOBAL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, SAFEARRAY,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern,
    UIA_TextPatternId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetDoubleClickTime, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_C, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetClassNameW, GetForegroundWindow, GetMessageW,
    GetWindowThreadProcessId, PeekMessageW, PostThreadMessageW, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, WindowFromPoint, HHOOK, MSG, MSLLHOOKSTRUCT,
    PM_NOREMOVE, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_QUIT, WM_USER,
};

use crate::dictionary::normalize_word;
use crate::ComGuard;

const HOOK_QUEUE_CAP: usize = 64;
const SETTLE_MS: u64 = 75;
const SETTLE_SLICE_MS: u64 = 15;
const UIA_MAX_DEPTH: usize = 20;
const UIA_MAX_TEXT_LEN: i32 = 120;
const CLIPBOARD_POLL_STEPS: usize = 12;
const CLIPBOARD_POLL_STEP_MS: u64 = 10;
const CLIPBOARD_RETRY_ATTEMPTS: usize = 3;
const CLIPBOARD_RETRY_MS: u64 = 8;
const CLIPBOARD_RESTORE_RETRY_ATTEMPTS: usize = 15;
const CLIPBOARD_RESTORE_RETRY_MS: u64 = 10;

const DRAG_MIN_PX_SQ: i64 = 6 * 6;
const DBL_CLICK_MAX_PX_SQ: i64 = 8 * 8;

const CF_BITMAP: u32 = 2;
const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const CF_DIBV5: u32 = 17;

#[link(name = "oleaut32")]
extern "system" {
    fn SafeArrayAccessData(psa: *const SAFEARRAY, ppvdata: *mut *mut c_void) -> HRESULT;
    fn SafeArrayUnaccessData(psa: *const SAFEARRAY) -> HRESULT;
    fn SafeArrayGetLBound(psa: *const SAFEARRAY, ndim: u32, pllbound: *mut i32) -> HRESULT;
    fn SafeArrayGetUBound(psa: *const SAFEARRAY, ndim: u32, plubound: *mut i32) -> HRESULT;
    fn SafeArrayDestroy(psa: *const SAFEARRAY) -> HRESULT;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectionEvent {
    pub word: String,
    pub x: i32,
    pub y: i32,
    pub bottom: i32,
}

type RawMouseEvent = (bool, i32, i32, u64);

struct SelectionJob {
    seq: u64,
    down_x: i32,
    down_y: i32,
    cursor_x: i32,
    cursor_y: i32,
}

thread_local! {
    static HOOK_TX: RefCell<Option<SyncSender<RawMouseEvent>>> = const { RefCell::new(None) };
    static HOOK_EPOCH: Cell<Option<Instant>> = const { Cell::new(None) };
}

fn normalize_proc_stem(proc_name: &str) -> String {
    let trimmed = proc_name.trim();
    let base = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed);
    let lower = base.to_ascii_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_string()
}

pub fn is_gecko_browser(proc_name: &str) -> bool {
    matches!(
        normalize_proc_stem(proc_name).as_str(),
        "zen" | "firefox" | "librewolf" | "waterfox" | "floorp"
    )
}

pub fn is_copy_blocked_proc(proc_name: &str) -> bool {
    matches!(
        normalize_proc_stem(proc_name).as_str(),
        "windowsterminal"
            | "wt"
            | "cmd"
            | "powershell"
            | "pwsh"
            | "conhost"
            | "mintty"
            | "alacritty"
            | "wezterm-gui"
            | "kitty"
            | "hyper"
            | "putty"
            | "blender"
            | "explorer"
    )
}

pub fn is_copy_blocked_class(class_name: &str) -> bool {
    let trimmed = class_name.trim();
    trimmed.eq_ignore_ascii_case("Progman")
        || trimmed.eq_ignore_ascii_case("WorkerW")
        || trimmed.eq_ignore_ascii_case("Shell_TrayWnd")
        || trimmed.eq_ignore_ascii_case("Shell_SecondaryTrayWnd")
}

pub fn should_skip_clipboard_for_formats(
    has_image: bool,
    has_file_drop: bool,
    has_exclude_monitor: bool,
) -> bool {
    has_image || has_file_drop || has_exclude_monitor
}

#[derive(Clone, Debug)]
pub struct MouseGesture {
    down_x: i32,
    down_y: i32,
    has_down: bool,
    last_up_ms: Option<u64>,
    last_up_x: i32,
    last_up_y: i32,
}

impl MouseGesture {
    pub fn new() -> Self {
        Self {
            down_x: 0,
            down_y: 0,
            has_down: false,
            last_up_ms: None,
            last_up_x: 0,
            last_up_y: 0,
        }
    }

    pub fn on_event(
        &mut self,
        is_down: bool,
        x: i32,
        y: i32,
        now_ms: u64,
        dbl_click_ms: u64,
    ) -> Option<(i32, i32, i32, i32)> {
        if is_down {
            self.down_x = x;
            self.down_y = y;
            self.has_down = true;
            return None;
        }

        let drag_dist_sq = if self.has_down {
            dist_sq(x, y, self.down_x, self.down_y)
        } else {
            0
        };
        let is_drag = self.has_down && drag_dist_sq >= DRAG_MIN_PX_SQ;
        let is_double_click = self.last_up_ms.is_some_and(|prev| {
            now_ms >= prev
                && now_ms - prev <= dbl_click_ms
                && dist_sq(x, y, self.last_up_x, self.last_up_y) <= DBL_CLICK_MAX_PX_SQ
        });

        let down_x = if self.has_down { self.down_x } else { x };
        let down_y = if self.has_down { self.down_y } else { y };
        self.has_down = false;
        self.last_up_ms = Some(now_ms);
        self.last_up_x = x;
        self.last_up_y = y;

        if is_drag || is_double_click {
            Some((down_x, down_y, x, y))
        } else {
            None
        }
    }
}

impl Default for MouseGesture {
    fn default() -> Self {
        Self::new()
    }
}

fn dist_sq(x1: i32, y1: i32, x2: i32, y2: i32) -> i64 {
    let dx = i64::from(x1) - i64::from(x2);
    let dy = i64::from(y1) - i64::from(y2);
    dx * dx + dy * dy
}

pub struct WatcherHandle {
    stop: Arc<AtomicBool>,
    hook_thread_id: Option<u32>,
    hook_thread: Option<JoinHandle<()>>,
    dispatcher_thread: Option<JoinHandle<()>>,
    worker_thread: Option<JoinHandle<()>>,
}

impl WatcherHandle {
    fn signal_and_join_hook(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(tid) = self.hook_thread_id.take() {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(handle) = self.hook_thread.take() {
            let _ = handle.join();
        }
    }

    /// Stops the mouse hook synchronously (so rapid off/on toggles never overlap hooks)
    /// and reaps the dispatcher and worker threads on a short-lived background thread
    /// so the UI thread never blocks waiting for an in-flight UIA/clipboard call.
    pub fn stop_async(mut self) {
        self.signal_and_join_hook();
        let disp = self.dispatcher_thread.take();
        let worker = self.worker_thread.take();
        if disp.is_some() || worker.is_some() {
            let _ = thread::Builder::new()
                .name("oz-watcher-reaper".into())
                .spawn(move || {
                    if let Some(h) = disp {
                        let _ = h.join();
                    }
                    if let Some(h) = worker {
                        let _ = h.join();
                    }
                });
        }
    }
}

impl Drop for WatcherHandle {
    fn drop(&mut self) {
        self.signal_and_join_hook();
        if let Some(handle) = self.dispatcher_thread.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.worker_thread.take() {
            let _ = handle.join();
        }
    }
}

/// Low-level mouse hook callback.
///
/// Must perform zero blocking work, zero locks, and zero Win32 window queries:
/// only `try_send` `(is_down, x, y, now_ms)` to a bounded `sync_channel` and
/// return `CallNextHookEx` immediately.
unsafe extern "system" fn low_level_mouse_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if n_code >= 0 {
        let msg = w_param.0 as u32;
        if (msg == WM_LBUTTONDOWN || msg == WM_LBUTTONUP) && l_param.0 != 0 {
            let info = &*(l_param.0 as *const MSLLHOOKSTRUCT);
            let is_down = msg == WM_LBUTTONDOWN;
            let now_ms = HOOK_EPOCH.with(|epoch| {
                epoch
                    .get()
                    .map(|start| start.elapsed().as_millis() as u64)
                    .unwrap_or(0)
            });
            HOOK_TX.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(tx) = guard.as_ref() {
                        let _ = tx.try_send((is_down, info.pt.x, info.pt.y, now_ms));
                    }
                }
            });
        }
    }
    CallNextHookEx(HHOOK::default(), n_code, w_param, l_param)
}

pub fn start_selection_watcher(
    ignore_pid: u32,
    on_selection: impl Fn(SelectionEvent) + Send + 'static,
) -> WatcherHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let seq = Arc::new(AtomicU64::new(0));
    let in_flight = Arc::new(AtomicBool::new(false));

    let (raw_tx, raw_rx) = mpsc::sync_channel::<RawMouseEvent>(HOOK_QUEUE_CAP);
    let (job_tx, job_rx) = mpsc::sync_channel::<SelectionJob>(1);
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Option<u32>>(1);

    let stop_worker = Arc::clone(&stop);
    let seq_worker = Arc::clone(&seq);
    let in_flight_worker = Arc::clone(&in_flight);
    let worker_thread = thread::Builder::new()
        .name("oz-selection-worker".into())
        .spawn(move || {
            run_worker_thread(
                ignore_pid,
                stop_worker,
                seq_worker,
                in_flight_worker,
                job_rx,
                on_selection,
            );
        })
        .ok();

    let stop_disp = Arc::clone(&stop);
    let seq_disp = Arc::clone(&seq);
    let in_flight_disp = Arc::clone(&in_flight);
    let dispatcher_thread = thread::Builder::new()
        .name("oz-selection-dispatch".into())
        .spawn(move || {
            let mut gesture = MouseGesture::new();
            while let Ok((is_down, x, y, now_ms)) = raw_rx.recv() {
                if stop_disp.load(Ordering::Acquire) {
                    break;
                }
                let dbl_click_ms = unsafe { GetDoubleClickTime() } as u64;
                if let Some((down_x, down_y, cursor_x, cursor_y)) =
                    gesture.on_event(is_down, x, y, now_ms, dbl_click_ms)
                {
                    let my_seq = seq_disp.fetch_add(1, Ordering::AcqRel) + 1;
                    if in_flight_disp
                        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                        .is_ok()
                    {
                        let job = SelectionJob {
                            seq: my_seq,
                            down_x,
                            down_y,
                            cursor_x,
                            cursor_y,
                        };
                        if job_tx.send(job).is_err() {
                            in_flight_disp.store(false, Ordering::Release);
                            break;
                        }
                    }
                }
            }
        })
        .ok();

    let stop_hook = Arc::clone(&stop);
    let hook_thread = thread::Builder::new()
        .name("oz-mouse-hook".into())
        .spawn(move || {
            run_hook_thread(raw_tx, stop_hook, ready_tx);
        })
        .ok();

    let hook_thread_id = ready_rx.recv().ok().flatten();

    WatcherHandle {
        stop,
        hook_thread_id,
        hook_thread,
        dispatcher_thread,
        worker_thread,
    }
}

fn run_hook_thread(
    raw_tx: SyncSender<RawMouseEvent>,
    stop: Arc<AtomicBool>,
    ready_tx: SyncSender<Option<u32>>,
) {
    unsafe {
        // Force creation of this thread's Win32 message queue before signaling ready.
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);

        let tid = GetCurrentThreadId();
        HOOK_EPOCH.with(|epoch| epoch.set(Some(Instant::now())));
        HOOK_TX.with(|cell| {
            *cell.borrow_mut() = Some(raw_tx);
        });

        let hmod = GetModuleHandleW(None)
            .map(|h| HINSTANCE(h.0))
            .unwrap_or_default();
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), hmod, 0);

        if let Ok(hhk) = hook {
            let _ = ready_tx.send(Some(tid));
            if !stop.load(Ordering::Acquire) {
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            let _ = UnhookWindowsHookEx(hhk);
        } else {
            let _ = ready_tx.send(None);
        }

        HOOK_TX.with(|cell| {
            *cell.borrow_mut() = None;
        });
        HOOK_EPOCH.with(|epoch| epoch.set(None));
    }
}

struct InFlightGuard<'a>(&'a AtomicBool);

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

struct ClipboardGuard;

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

struct SafeArrayGuard(*mut SAFEARRAY);

impl Drop for SafeArrayGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = SafeArrayDestroy(self.0);
            }
        }
    }
}

struct ClipboardFormats {
    exclude: u32,
    history: u32,
    cloud: u32,
}

impl ClipboardFormats {
    fn register() -> Self {
        unsafe {
            Self {
                exclude: RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
                history: RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
                cloud: RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")),
            }
        }
    }
}

fn is_stale(seq: &AtomicU64, job_seq: u64, stop: &AtomicBool) -> bool {
    stop.load(Ordering::Acquire) || seq.load(Ordering::Acquire) != job_seq
}

fn sleep_settle(seq: &AtomicU64, job_seq: u64, stop: &AtomicBool) -> bool {
    let mut remaining = SETTLE_MS;
    while remaining > 0 {
        let slice = remaining.min(SETTLE_SLICE_MS);
        thread::sleep(Duration::from_millis(slice));
        if is_stale(seq, job_seq, stop) {
            return false;
        }
        remaining -= slice;
    }
    true
}

fn run_worker_thread(
    ignore_pid: u32,
    stop: Arc<AtomicBool>,
    seq: Arc<AtomicU64>,
    in_flight: Arc<AtomicBool>,
    job_rx: mpsc::Receiver<SelectionJob>,
    on_selection: impl Fn(SelectionEvent) + Send + 'static,
) {
    let com_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let _com = ComGuard(com_hr.is_ok());

    let mut uia: Option<IUIAutomation> = None;
    let formats = ClipboardFormats::register();
    let mut last_restore_seq: Option<u32> = None;

    while let Ok(job) = job_rx.recv() {
        let _guard = InFlightGuard(&in_flight);
        if is_stale(&seq, job.seq, &stop) {
            continue;
        }

        // WindowFromPoint MUST run on the worker thread, never inside LowLevelMouseProc.
        let down_hwnd = unsafe {
            WindowFromPoint(POINT {
                x: job.down_x,
                y: job.down_y,
            })
        };
        let cursor_hwnd = unsafe {
            WindowFromPoint(POINT {
                x: job.cursor_x,
                y: job.cursor_y,
            })
        };
        if is_ignored_hwnd(down_hwnd, ignore_pid) || is_ignored_hwnd(cursor_hwnd, ignore_pid) {
            continue;
        }

        if !sleep_settle(&seq, job.seq, &stop) {
            continue;
        }

        // Re-query WindowFromPoint post-settle so a Gecko or ignored window that moved
        // under the cursor during the 75 ms settle can never receive UIA calls.
        let down_hwnd = unsafe {
            WindowFromPoint(POINT {
                x: job.down_x,
                y: job.down_y,
            })
        };
        let cursor_hwnd = unsafe {
            WindowFromPoint(POINT {
                x: job.cursor_x,
                y: job.cursor_y,
            })
        };
        let fg = unsafe { GetForegroundWindow() };
        let fg_pid = window_pid(fg);
        let down_pid = window_pid(down_hwnd);
        let cursor_pid = window_pid(cursor_hwnd);

        let action = resolve_target_action(
            fg_pid,
            is_ignored_hwnd(down_hwnd, ignore_pid),
            is_ignored_hwnd(cursor_hwnd, ignore_pid),
            ignore_pid > 0 && fg_pid == ignore_pid,
            pid_is_gecko(down_pid),
            pid_is_gecko(cursor_pid),
            pid_is_gecko(fg_pid),
        );
        if action == TargetAction::Ignore {
            continue;
        }

        // NEVER call any IUIAutomation method on Gecko browsers.
        let skip_uia = action == TargetAction::ClipboardOnly;

        let mut out_x = job.cursor_x;
        let mut out_y = job.cursor_y;
        let mut out_bottom = job.cursor_y;
        let mut raw_text: Option<String> = None;

        if !skip_uia {
            if uia.is_none() {
                uia = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok() };
            }
            if let Some(automation) = uia.as_ref() {
                raw_text = try_read_uia_selection(
                    automation,
                    ignore_pid,
                    &seq,
                    job.seq,
                    &stop,
                    job.cursor_x,
                    job.cursor_y,
                    job.down_x,
                    job.down_y,
                    &mut out_x,
                    &mut out_y,
                    &mut out_bottom,
                );
            }
        }

        if raw_text.is_none() && !is_stale(&seq, job.seq, &stop) {
            if let Some(clip) = try_read_via_clipboard_copy(
                ignore_pid,
                &seq,
                job.seq,
                &stop,
                fg,
                fg_pid,
                &formats,
                &mut last_restore_seq,
            ) {
                if !clip.trim().is_empty() {
                    out_x = (job.down_x + job.cursor_x) / 2;
                    let min_y = job.down_y.min(job.cursor_y);
                    let max_y = job.down_y.max(job.cursor_y);
                    out_y = min_y - 12;
                    out_bottom = max_y + 12;
                    raw_text = Some(clip);
                }
            }
        }

        if let Some(selected) = raw_text {
            if is_stale(&seq, job.seq, &stop) {
                continue;
            }
            if let Some(word) = normalize_word(&selected) {
                on_selection(SelectionEvent {
                    word,
                    x: out_x,
                    y: out_y,
                    bottom: out_bottom,
                });
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TargetAction {
    Ignore,
    UiaAndClipboard,
    ClipboardOnly,
}

fn resolve_target_action(
    fg_pid: u32,
    down_ignored: bool,
    cursor_ignored: bool,
    fg_ignored: bool,
    down_gecko: bool,
    cursor_gecko: bool,
    fg_gecko: bool,
) -> TargetAction {
    if fg_pid == 0 || down_ignored || cursor_ignored || fg_ignored {
        TargetAction::Ignore
    } else if down_gecko || cursor_gecko || fg_gecko {
        TargetAction::ClipboardOnly
    } else {
        TargetAction::UiaAndClipboard
    }
}

fn clipboard_seq_matches(checked_seq: u32, seq_before_send: u32) -> bool {
    checked_seq == seq_before_send
}

fn finish_injected_copy(
    seq_before: u32,
    mut get_seq: impl FnMut() -> u32,
    mut sleep_step: impl FnMut(),
    mut is_stale_now: impl FnMut() -> bool,
    mut read_text: impl FnMut() -> Option<String>,
    mut restore: impl FnMut(),
) -> Option<String> {
    let mut changed = false;
    for _ in 0..CLIPBOARD_POLL_STEPS {
        sleep_step();
        if get_seq() != seq_before {
            changed = true;
            break;
        }
    }
    if !changed {
        // UIPI or empty selection silently leaves clipboard unchanged after 120 ms.
        return None;
    }

    // Even if this job became stale while polling, always restore the user's clipboard.
    let stale = is_stale_now();
    let copied = if stale { None } else { read_text() };
    restore();
    if stale {
        None
    } else {
        copied
    }
}

fn window_pid(hwnd: HWND) -> u32 {
    if hwnd.0.is_null() {
        return 0;
    }
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid
}

fn is_ignored_hwnd(hwnd: HWND, ignore_pid: u32) -> bool {
    ignore_pid > 0 && window_pid(hwnd) == ignore_pid
}

fn query_process_name(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || size == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        let base = full.rsplit(['\\', '/']).next().unwrap_or(&full);
        Some(base.to_string())
    }
}

fn is_uia_blocked_identity(pid: u32, proc_name: Option<&str>) -> bool {
    if pid == 0 {
        return true;
    }
    match proc_name {
        Some(name) => is_gecko_browser(name),
        None => true,
    }
}

fn pid_is_gecko(pid: u32) -> bool {
    if pid == 0 {
        return true;
    }
    let name = query_process_name(pid);
    is_uia_blocked_identity(pid, name.as_deref())
}

fn window_class_name(hwnd: HWND) -> Option<String> {
    if hwnd.0.is_null() {
        return None;
    }
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

#[allow(clippy::too_many_arguments)]
fn try_read_uia_selection(
    uia: &IUIAutomation,
    ignore_pid: u32,
    seq: &AtomicU64,
    job_seq: u64,
    stop: &AtomicBool,
    cursor_x: i32,
    cursor_y: i32,
    down_x: i32,
    down_y: i32,
    out_x: &mut i32,
    out_y: &mut i32,
    out_bottom: &mut i32,
) -> Option<String> {
    if is_stale(seq, job_seq, stop) {
        return None;
    }

    let mut pt_el = unsafe {
        uia.ElementFromPoint(POINT {
            x: cursor_x,
            y: cursor_y,
        })
        .ok()
    };
    if pt_el.is_none() && (down_x != cursor_x || down_y != cursor_y) {
        pt_el = unsafe {
            uia.ElementFromPoint(POINT {
                x: down_x,
                y: down_y,
            })
            .ok()
        };
    }

    if let Some(ref start) = pt_el {
        if let Some(text) = read_from_element_or_ancestors(
            uia, start, ignore_pid, seq, job_seq, stop, out_x, out_y, out_bottom,
        ) {
            return Some(text);
        }
    }

    if is_stale(seq, job_seq, stop) {
        return None;
    }

    let focused = unsafe { uia.GetFocusedElement().ok() };
    if let Some(ref el) = focused {
        let same_as_pt = pt_el
            .as_ref()
            .is_some_and(|p| unsafe { uia.CompareElements(el, p).unwrap_or_default().as_bool() });
        if !same_as_pt {
            return read_from_element_or_ancestors(
                uia, el, ignore_pid, seq, job_seq, stop, out_x, out_y, out_bottom,
            );
        }
    }

    None
}

#[allow(clippy::too_many_arguments)]
fn read_from_element_or_ancestors(
    uia: &IUIAutomation,
    start: &IUIAutomationElement,
    ignore_pid: u32,
    seq: &AtomicU64,
    job_seq: u64,
    stop: &AtomicBool,
    out_x: &mut i32,
    out_y: &mut i32,
    out_bottom: &mut i32,
) -> Option<String> {
    let root = unsafe { uia.GetRootElement().ok() };
    let walker = unsafe { uia.RawViewWalker().ok() }?;
    let mut cur = start.clone();

    for _ in 0..UIA_MAX_DEPTH {
        if is_stale(seq, job_seq, stop) {
            return None;
        }
        if let Some(ref root_el) = root {
            if unsafe {
                uia.CompareElements(&cur, root_el)
                    .unwrap_or_default()
                    .as_bool()
            } {
                break;
            }
        }
        let pid = unsafe { cur.CurrentProcessId().unwrap_or(0) } as u32;
        if ignore_pid > 0 && pid == ignore_pid {
            return None;
        }
        if pid_is_gecko(pid) {
            return None;
        }

        if let Some(text) = read_from_element(&cur, ignore_pid, out_x, out_y, out_bottom) {
            return Some(text);
        }

        match unsafe { walker.GetParentElement(&cur) } {
            Ok(parent) => cur = parent,
            Err(_) => break,
        }
    }
    None
}

fn read_from_element(
    el: &IUIAutomationElement,
    ignore_pid: u32,
    out_x: &mut i32,
    out_y: &mut i32,
    out_bottom: &mut i32,
) -> Option<String> {
    let pid = unsafe { el.CurrentProcessId().unwrap_or(0) } as u32;
    if ignore_pid > 0 && pid == ignore_pid {
        return None;
    }

    let pattern_unk = unsafe { el.GetCurrentPattern(UIA_TextPatternId).ok()? };
    let tp: IUIAutomationTextPattern = pattern_unk.cast().ok()?;
    let ranges = unsafe { tp.GetSelection().ok()? };
    let count = unsafe { ranges.Length().ok()? };
    if count <= 0 {
        return None;
    }

    for i in 0..count {
        let range = match unsafe { ranges.GetElement(i) } {
            Ok(r) => r,
            Err(_) => continue,
        };
        let bstr = match unsafe { range.GetText(UIA_MAX_TEXT_LEN) } {
            Ok(s) => s,
            Err(_) => continue,
        };
        let candidate = bstr.to_string();
        if candidate.trim().is_empty() {
            continue;
        }

        if let Ok(psa) = unsafe { range.GetBoundingRectangles() } {
            let guard = SafeArrayGuard(psa);
            if let Some((x, y, bottom)) = extract_selection_bounds(guard.0) {
                *out_x = x;
                *out_y = y;
                *out_bottom = bottom;
            }
        }
        return Some(candidate);
    }

    None
}

fn filter_bounding_rects(values: &[f64]) -> Option<(i32, i32, i32)> {
    let mut has_rect = false;
    let mut center_x = 0.0f64;
    let mut min_top = f64::MAX;
    let mut max_bottom = f64::MIN;

    for chunk in values.chunks_exact(4) {
        let [left, top, width, height] = [chunk[0], chunk[1], chunk[2], chunk[3]];
        if !left.is_finite() || !top.is_finite() || !width.is_finite() || !height.is_finite() {
            continue;
        }
        if width <= 1.0 || height <= 1.0 {
            continue;
        }
        if !(-8000.0..=16000.0).contains(&left) || !(-8000.0..=16000.0).contains(&top) {
            continue;
        }
        if !has_rect {
            center_x = left + width / 2.0;
            has_rect = true;
        }
        min_top = min_top.min(top);
        max_bottom = max_bottom.max(top + height);
    }

    if has_rect {
        Some((
            center_x.round() as i32,
            min_top.round() as i32,
            max_bottom.round() as i32,
        ))
    } else {
        None
    }
}

fn extract_selection_bounds(psa: *mut SAFEARRAY) -> Option<(i32, i32, i32)> {
    if psa.is_null() {
        return None;
    }
    unsafe {
        if (*psa).cDims != 1 || (*psa).cbElements as usize != std::mem::size_of::<f64>() {
            return None;
        }
        let mut lbound = 0i32;
        let mut ubound = 0i32;
        if SafeArrayGetLBound(psa, 1, &mut lbound).is_err()
            || SafeArrayGetUBound(psa, 1, &mut ubound).is_err()
            || ubound < lbound
        {
            return None;
        }
        let count = i64::from(ubound) - i64::from(lbound) + 1;
        if !(4..=4096).contains(&count) {
            return None;
        }
        let len = count as usize;
        let mut data: *mut c_void = std::ptr::null_mut();
        if SafeArrayAccessData(psa, &mut data).is_err() || data.is_null() {
            return None;
        }
        let slice = std::slice::from_raw_parts(data as *const f64, len);
        let bounds = filter_bounding_rects(slice);
        let _ = SafeArrayUnaccessData(psa);
        bounds
    }
}

fn is_modifier_held() -> bool {
    const MODS: [VIRTUAL_KEY; 5] = [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN];
    MODS.iter()
        .any(|vk| unsafe { (GetAsyncKeyState(i32::from(vk.0)) as u16) & 0x8000 != 0 })
}

fn can_use_copy_fallback(fg: HWND, fg_pid: u32, ignore_pid: u32) -> bool {
    if fg.0.is_null() || fg_pid == 0 {
        return false;
    }
    if ignore_pid > 0 && fg_pid == ignore_pid {
        return false;
    }
    if is_modifier_held() {
        return false;
    }
    if let Some(cls) = window_class_name(fg) {
        if is_copy_blocked_class(&cls) {
            return false;
        }
    }
    match query_process_name(fg_pid) {
        Some(proc_name) => !is_copy_blocked_proc(&proc_name),
        None => false,
    }
}

fn open_clipboard_with_retry_budget(attempts: usize, delay_ms: u64) -> Option<ClipboardGuard> {
    for attempt in 0..attempts {
        if unsafe { OpenClipboard(HWND::default()) }.is_ok() {
            return Some(ClipboardGuard);
        }
        if attempt + 1 < attempts {
            thread::sleep(Duration::from_millis(delay_ms));
        }
    }
    None
}

fn open_clipboard_with_retry() -> Option<ClipboardGuard> {
    open_clipboard_with_retry_budget(CLIPBOARD_RETRY_ATTEMPTS, CLIPBOARD_RETRY_MS)
}

fn read_clipboard_unicode_text() -> Option<(String, Vec<u8>)> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() {
            return None;
        }
        let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
        let hmem = HGLOBAL(handle.0);
        let size = GlobalSize(hmem);
        if size < 2 {
            return None;
        }
        let ptr = GlobalLock(hmem) as *const u16;
        if ptr.is_null() {
            return None;
        }
        let max_units = size / 2;
        let units = std::slice::from_raw_parts(ptr, max_units);
        let nul_pos = units.iter().position(|&c| c == 0).unwrap_or(max_units);
        let text = String::from_utf16_lossy(&units[..nul_pos]);

        let mut backup = Vec::with_capacity((nul_pos + 1) * 2);
        for &u in &units[..nul_pos] {
            backup.extend_from_slice(&u.to_ne_bytes());
        }
        backup.extend_from_slice(&0u16.to_ne_bytes());

        let _ = GlobalUnlock(hmem);
        Some((text, backup))
    }
}

fn set_clipboard_bytes(format: u32, bytes: &[u8]) -> bool {
    if format == 0 || bytes.is_empty() {
        return false;
    }
    unsafe {
        let hmem = match GlobalAlloc(GMEM_MOVEABLE, bytes.len()) {
            Ok(h) => h,
            Err(_) => return false,
        };
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
        let _ = GlobalUnlock(hmem);
        match SetClipboardData(format, HANDLE(hmem.0)) {
            Ok(_) => true,
            Err(_) => {
                let _ = GlobalFree(hmem);
                false
            }
        }
    }
}

fn restore_clipboard_safely(
    prev_utf16_bytes: Option<&[u8]>,
    formats: &ClipboardFormats,
) -> Option<u32> {
    let guard =
        open_clipboard_with_retry_budget(CLIPBOARD_RESTORE_RETRY_ATTEMPTS, CLIPBOARD_RESTORE_RETRY_MS)?;
    unsafe {
        let _ = EmptyClipboard();
    }
    if let Some(bytes) = prev_utf16_bytes {
        let _ = set_clipboard_bytes(CF_UNICODETEXT, bytes);
    }
    let zero = 0u32.to_ne_bytes();
    let _ = set_clipboard_bytes(formats.history, &zero);
    let _ = set_clipboard_bytes(formats.cloud, &zero);
    let _ = set_clipboard_bytes(formats.exclude, &zero);
    drop(guard);
    Some(unsafe { GetClipboardSequenceNumber() })
}

fn make_key_input(vk: VIRTUAL_KEY, key_up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if key_up { KEYEVENTF_KEYUP } else { Default::default() },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn release_inputs_for_partial_send(sent: u32) -> Vec<INPUT> {
    match sent {
        1 | 3 => vec![make_key_input(VK_CONTROL, true)],
        2 => vec![make_key_input(VK_C, true), make_key_input(VK_CONTROL, true)],
        _ => Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn try_read_via_clipboard_copy(
    ignore_pid: u32,
    seq: &AtomicU64,
    job_seq: u64,
    stop: &AtomicBool,
    fg: HWND,
    fg_pid: u32,
    formats: &ClipboardFormats,
    last_restore_seq: &mut Option<u32>,
) -> Option<String> {
    if !can_use_copy_fallback(fg, fg_pid, ignore_pid) {
        return None;
    }
    if is_stale(seq, job_seq, stop) {
        return None;
    }

    let (cur_seq, had_text, prev_bytes) = {
        let _guard = open_clipboard_with_retry()?;
        let cur_seq = unsafe { GetClipboardSequenceNumber() };
        let has_image = unsafe {
            IsClipboardFormatAvailable(CF_BITMAP).is_ok()
                || IsClipboardFormatAvailable(CF_DIB).is_ok()
                || IsClipboardFormatAvailable(CF_DIBV5).is_ok()
        };
        let has_file_drop = unsafe { IsClipboardFormatAvailable(CF_HDROP).is_ok() };
        let raw_exclude = formats.exclude != 0
            && unsafe { IsClipboardFormatAvailable(formats.exclude).is_ok() };
        let is_own_restore = raw_exclude && *last_restore_seq == Some(cur_seq);
        let has_exclude_monitor = raw_exclude && !is_own_restore;

        if should_skip_clipboard_for_formats(has_image, has_file_drop, has_exclude_monitor) {
            return None;
        }

        let has_unicode = unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT).is_ok() };
        if has_unicode {
            let (_, bytes) = read_clipboard_unicode_text()?;
            (cur_seq, true, Some(bytes))
        } else {
            (cur_seq, false, None)
        }
    };

    if is_stale(seq, job_seq, stop) {
        return None;
    }

    let seq_before = unsafe { GetClipboardSequenceNumber() };
    if !clipboard_seq_matches(cur_seq, seq_before) {
        return None;
    }

    let inputs = [
        make_key_input(VK_CONTROL, false),
        make_key_input(VK_C, false),
        make_key_input(VK_C, true),
        make_key_input(VK_CONTROL, true),
    ];

    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent != inputs.len() as u32 {
        let release = release_inputs_for_partial_send(sent);
        if !release.is_empty() {
            unsafe {
                let _ = SendInput(&release, std::mem::size_of::<INPUT>() as i32);
            }
        }
        return None;
    }

    let restore_payload = if had_text {
        prev_bytes.as_deref()
    } else {
        None
    };

    finish_injected_copy(
        seq_before,
        || unsafe { GetClipboardSequenceNumber() },
        || thread::sleep(Duration::from_millis(CLIPBOARD_POLL_STEP_MS)),
        || is_stale(seq, job_seq, stop),
        || {
            open_clipboard_with_retry()
                .and_then(|_guard| read_clipboard_unicode_text().map(|(text, _)| text))
        },
        || {
            *last_restore_seq = restore_clipboard_safely(restore_payload, formats);
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gecko_browser_detection_blocks_uia() {
        for name in [
            "zen.exe",
            "Zen",
            "firefox.exe",
            "librewolf",
            "waterfox",
            "floorp",
        ] {
            assert!(is_gecko_browser(name), "expected gecko browser for {name}");
        }
        for name in ["notepad.exe", "chrome.exe", "Code.exe"] {
            assert!(
                !is_gecko_browser(name),
                "expected non-gecko browser for {name}"
            );
        }
    }

    #[test]
    fn clipboard_guards_block_images_files_and_password_managers() {
        assert!(!should_skip_clipboard_for_formats(false, false, false));
        assert!(should_skip_clipboard_for_formats(true, false, false));
        assert!(should_skip_clipboard_for_formats(false, true, false));
        assert!(should_skip_clipboard_for_formats(false, false, true));
        assert!(should_skip_clipboard_for_formats(true, true, false));
        assert!(should_skip_clipboard_for_formats(true, false, true));
        assert!(should_skip_clipboard_for_formats(false, true, true));
        assert!(should_skip_clipboard_for_formats(true, true, true));
    }

    #[test]
    fn copy_blocked_procs_and_classes() {
        for proc_name in [
            "wt.exe",
            "WindowsTerminal",
            "cmd.exe",
            "powershell",
            "pwsh.exe",
            "conhost",
            "mintty",
            "alacritty",
            "wezterm-gui",
            "kitty",
            "hyper",
            "putty",
            "blender.exe",
            "explorer",
        ] {
            assert!(
                is_copy_blocked_proc(proc_name),
                "expected blocked proc for {proc_name}"
            );
        }
        assert!(!is_copy_blocked_proc("notepad.exe"));
        assert!(!is_copy_blocked_proc("Code.exe"));

        for class_name in ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
            assert!(
                is_copy_blocked_class(class_name),
                "expected blocked class for {class_name}"
            );
        }
        assert!(!is_copy_blocked_class("Notepad"));
        assert!(!is_copy_blocked_class("Chrome_WidgetWin_1"));
    }

    #[test]
    fn mouse_gesture_detects_drag_and_double_click_only() {
        let mut g = MouseGesture::new();

        // Single click returns None
        assert_eq!(g.on_event(true, 100, 100, 1000, 500), None);
        assert_eq!(g.on_event(false, 102, 101, 1050, 500), None);

        // Drag >= 6px returns Some((down_x, down_y, x, y))
        assert_eq!(g.on_event(true, 200, 200, 2000, 500), None);
        assert_eq!(
            g.on_event(false, 206, 200, 2100, 500),
            Some((200, 200, 206, 200))
        );

        // Double-click within dbl_click_ms and <= 8px returns Some
        let mut g2 = MouseGesture::new();
        assert_eq!(g2.on_event(true, 300, 300, 1000, 500), None);
        assert_eq!(g2.on_event(false, 300, 300, 1050, 500), None);
        assert_eq!(g2.on_event(true, 304, 303, 1300, 500), None);
        assert_eq!(
            g2.on_event(false, 304, 303, 1350, 500),
            Some((304, 303, 304, 303))
        );

        // Slow second click (> dbl_click_ms) returns None
        let mut g3 = MouseGesture::new();
        assert_eq!(g3.on_event(true, 400, 400, 1000, 500), None);
        assert_eq!(g3.on_event(false, 400, 400, 1050, 500), None);
        assert_eq!(g3.on_event(true, 401, 401, 1600, 500), None);
        assert_eq!(g3.on_event(false, 401, 401, 1650, 500), None);

        // Fast second click > 8px away returns None
        let mut g4 = MouseGesture::new();
        assert_eq!(g4.on_event(true, 500, 500, 1000, 500), None);
        assert_eq!(g4.on_event(false, 500, 500, 1050, 500), None);
        assert_eq!(g4.on_event(true, 509, 500, 1200, 500), None);
        assert_eq!(g4.on_event(false, 509, 500, 1250, 500), None);
    }

    #[test]
    fn stale_injected_copy_still_polls_and_restores_clipboard() {
        let poll_count = Cell::new(0usize);
        let mut read_called = false;
        let mut restore_called = false;

        let result = finish_injected_copy(
            10,
            || if poll_count.get() >= 4 { 11 } else { 10 },
            || poll_count.set(poll_count.get() + 1),
            || true,
            || {
                read_called = true;
                Some("leaked".to_string())
            },
            || restore_called = true,
        );

        assert_eq!(poll_count.get(), 4);
        assert!(!read_called);
        assert!(restore_called);
        assert_eq!(result, None);
    }

    #[test]
    fn injected_copy_returns_text_and_restores_when_fresh_and_skips_when_unchanged() {
        let poll_count = Cell::new(0usize);
        let mut restored = false;
        let copied = finish_injected_copy(
            20,
            || if poll_count.get() >= 2 { 21 } else { 20 },
            || poll_count.set(poll_count.get() + 1),
            || false,
            || Some("ephemeral".to_string()),
            || restored = true,
        );
        assert_eq!(poll_count.get(), 2);
        assert!(restored);
        assert_eq!(copied.as_deref(), Some("ephemeral"));

        let mut unchanged_polls = 0usize;
        let mut unchanged_restored = false;
        let unchanged = finish_injected_copy(
            30,
            || 30,
            || unchanged_polls += 1,
            || false,
            || Some("never".to_string()),
            || unchanged_restored = true,
        );
        assert_eq!(unchanged_polls, CLIPBOARD_POLL_STEPS);
        assert!(!unchanged_restored);
        assert_eq!(unchanged, None);
    }

    #[test]
    fn clipboard_toctou_and_post_settle_target_guards() {
        assert!(clipboard_seq_matches(42, 42));
        assert!(!clipboard_seq_matches(42, 43));

        assert_eq!(
            resolve_target_action(0, false, false, false, false, false, false),
            TargetAction::Ignore
        );
        assert_eq!(
            resolve_target_action(100, false, false, false, false, false, false),
            TargetAction::UiaAndClipboard
        );
        assert_eq!(
            resolve_target_action(100, false, false, false, false, true, false),
            TargetAction::ClipboardOnly
        );
        assert_eq!(
            resolve_target_action(100, false, false, false, true, false, false),
            TargetAction::ClipboardOnly
        );
        assert_eq!(
            resolve_target_action(100, false, false, false, false, false, true),
            TargetAction::ClipboardOnly
        );
        assert_eq!(
            resolve_target_action(100, false, true, false, false, false, false),
            TargetAction::Ignore
        );
        assert_eq!(
            resolve_target_action(100, true, false, false, false, true, false),
            TargetAction::Ignore
        );
        assert_eq!(
            resolve_target_action(100, false, false, true, false, false, false),
            TargetAction::Ignore
        );
    }

    #[test]
    fn pid_is_gecko_fails_closed_for_zero_and_unknown_identity() {
        assert!(pid_is_gecko(0));
        assert!(is_uia_blocked_identity(0, Some("notepad.exe")));
        assert!(is_uia_blocked_identity(1234, None));
        assert!(is_uia_blocked_identity(1234, Some("firefox.exe")));
        assert!(!is_uia_blocked_identity(1234, Some("notepad.exe")));
    }

    #[test]
    fn watcher_stop_async_does_not_block_on_slow_worker() {
        let stop = Arc::new(AtomicBool::new(false));
        let worker = thread::spawn(|| {
            thread::sleep(Duration::from_millis(350));
        });
        let handle = WatcherHandle {
            stop,
            hook_thread_id: None,
            hook_thread: None,
            dispatcher_thread: None,
            worker_thread: Some(worker),
        };
        let start = Instant::now();
        handle.stop_async();
        assert!(
            start.elapsed() < Duration::from_millis(150),
            "stop_async should not block waiting for slow worker"
        );
    }

    #[test]
    fn partial_send_input_releases_held_keys() {
        let vk_flags = |inputs: Vec<INPUT>| -> Vec<(VIRTUAL_KEY, bool)> {
            inputs
                .into_iter()
                .map(|i| unsafe { (i.Anonymous.ki.wVk, i.Anonymous.ki.dwFlags == KEYEVENTF_KEYUP) })
                .collect()
        };

        assert!(release_inputs_for_partial_send(0).is_empty());
        assert_eq!(vk_flags(release_inputs_for_partial_send(1)), vec![(VK_CONTROL, true)]);
        assert_eq!(
            vk_flags(release_inputs_for_partial_send(2)),
            vec![(VK_C, true), (VK_CONTROL, true)]
        );
        assert_eq!(vk_flags(release_inputs_for_partial_send(3)), vec![(VK_CONTROL, true)]);
        assert!(release_inputs_for_partial_send(4).is_empty());
    }

    #[repr(C)]
    struct SafeArrayBound {
        c_elements: u32,
        l_lbound: i32,
    }

    #[link(name = "oleaut32")]
    extern "system" {
        fn SafeArrayCreateVector(vt: u16, l_lbound: i32, c_elements: u32) -> *mut SAFEARRAY;
        fn SafeArrayCreate(
            vt: u16,
            c_dims: u32,
            rgsabound: *const SafeArrayBound,
        ) -> *mut SAFEARRAY;
    }

    const VT_R8: u16 = 5;

    #[test]
    fn extract_selection_bounds_handles_real_1d_and_rejects_2d_safearrays() {
        unsafe {
            // 1D 0-based SAFEARRAY
            let psa = SafeArrayCreateVector(VT_R8, 0, 4);
            assert!(!psa.is_null());
            let _guard = SafeArrayGuard(psa);
            let mut data: *mut c_void = std::ptr::null_mut();
            assert!(SafeArrayAccessData(psa, &mut data).is_ok());
            let vals = std::slice::from_raw_parts_mut(data as *mut f64, 4);
            vals.copy_from_slice(&[100.0, 200.0, 80.0, 20.0]);
            let _ = SafeArrayUnaccessData(psa);
            assert_eq!(extract_selection_bounds(psa), Some((140, 200, 220)));

            // 1D negative lbound SAFEARRAY
            let psa_neg = SafeArrayCreateVector(VT_R8, -2, 4);
            assert!(!psa_neg.is_null());
            let _guard_neg = SafeArrayGuard(psa_neg);
            let mut data_neg: *mut c_void = std::ptr::null_mut();
            assert!(SafeArrayAccessData(psa_neg, &mut data_neg).is_ok());
            let vals_neg = std::slice::from_raw_parts_mut(data_neg as *mut f64, 4);
            vals_neg.copy_from_slice(&[300.0, 50.0, 40.0, 16.0]);
            let _ = SafeArrayUnaccessData(psa_neg);
            assert_eq!(extract_selection_bounds(psa_neg), Some((320, 50, 66)));

            // 2D SAFEARRAY must be rejected
            let bounds = [
                SafeArrayBound {
                    c_elements: 2,
                    l_lbound: 0,
                },
                SafeArrayBound {
                    c_elements: 4,
                    l_lbound: 0,
                },
            ];
            let psa_2d = SafeArrayCreate(VT_R8, 2, bounds.as_ptr());
            assert!(!psa_2d.is_null());
            let _guard_2d = SafeArrayGuard(psa_2d);
            assert_eq!(extract_selection_bounds(psa_2d), None);
        }
    }
}
