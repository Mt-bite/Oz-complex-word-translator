# Oz Complex Word Translator — Pure Rust Native Port Design

**Date:** 2026-12-20
**Branch:** `rusting` (branched from `main`, keeping the Electron v1.0.0 app intact on `main`)
**Target Platform:** Windows 10/11 (`x86_64-pc-windows-msvc`)

## 1. Intent and Why

The current Electron + Three.js + PowerShell implementation consumes ~450–500 MB RAM across four processes, runs a full-screen `1920x1200` WebGL compositor on top of the desktop (competing with Zen Browser on integrated Intel Iris Xe graphics), and queries Windows UI Automation (UIA) on `zen.exe`, which wakes Gecko's accessibility engine and causes Zen Browser to freeze and crash.

Porting Oz to a **pure Rust native Windows binary** removes Electron, Chromium, WebView2, and `powershell.exe` completely. The result is a single self-contained native `.exe` (~3–6 MB) with ~10–25 MB RAM usage, 0% GPU contention with browsers, instant startup (<150 ms), native per-pixel alpha hit-testing for mouse and touch, and zero UIA calls against Zen/Firefox.

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- **Feature parity with Electron v1.0.0:**
  - All 3 mobs: **Raven (Oz)** (`assets/models/raven.png` + CEM cuboids/planes), **Bee** (`assets/models/bee.glb`), and **Axolotl** (`assets/models/axolotl.glb`), with walking/flying/hovering/sleeping/petting/dancing/waving/curious/carried/drop/settle animations, facial expressions, gaze tracking, and floating emotes (`♥`, `Z`, `!`, `?`, `♪`, `✦`).
  - Both text box styles: **Oz Scroll** (ornate Genshin parchment banner reusing `assets/ui/oz-banner-*.png`, unfurling taller downward with `More »` / `« Less` and `×`, hovering above or below the selected word so the word stays readable) and **Speech Bubble** (white rounded bubble with pointer tail), selectable via `Auto (Side box for Raven)`, `Side text box -> Oz Scroll`, and `Speech Bubble`.
  - Automatic highlight-to-explain (no manual shortcut), non-LLM English dictionary lookup (`https://api.dictionaryapi.dev/api/v2/entries/en`), no pronunciation helper, no repeated headword.
  - Mouse and touchscreen grab, drag, throw, pet, and right-click / touch long-press `Switch mob` popup menu.
  - System tray menu (`Wake up`/`Go to sleep`, `Dance`, `Wave`, `Wanders around`, `Auto-explain highlighted text`, `Mob`, `Text box`, `Size`, `Sleep when idle`, `Open at login`, `Quit Oz`) and persisted `settings.json`.
- **Zero Zen Browser crashes/freezes:** Never invoke Windows UIA on Gecko/Firefox browsers (`zen.exe`, `firefox.exe`).
- **Downloadable single `.exe` + optional NSIS setup:** All model, texture, and banner PNG/GLB assets embedded directly inside the Rust binary via `include_bytes!`.

### Non-Goals
- macOS or Linux native ports in this phase (Windows 10/11 only; `main` keeps Electron/macOS CI).
- LLM-based definitions or translation into non-English languages.
- Companion browser extension (explicitly declined in favor of zero-setup Option 1).
- Custom 3D model editor or user-supplied `.glb` loading at runtime.

### Anti-Goals
- Calling `IUIAutomation` (`FromPoint`, `FocusedElement`, `FindAll`) on `zen.exe` or `firefox.exe`.
- Full-screen transparent swapchains or frequent `SetWindowRgn` (`setShape`) calls.
- Shipping external runtime scripts (`powershell.exe`, `csc.exe`, Node.js) or requiring users to install dependencies.

## 3. Constraints

- **Assets:** Must reuse existing repo assets verbatim: `assets/models/raven.png`, `assets/models/bee.glb`, `assets/models/axolotl.glb`, `assets/ui/oz-banner-{clean,top,mid,bot,medallion,feather}.png`, and `assets/trayWin.png` / `assets/icon.ico`.
- **Settings compatibility:** Read/write `%APPDATA%\minecraft_pet_v2\settings.json` with the same JSON schema (`mob`, `petSize`, `autoWalk`, `walkSpeed`, `idleSleepMin`, `openAtLogin`, `autoExplain`, `textBoxStyle`) so existing user settings carry over seamlessly.
- **No data loss on clipboard fallback:** Safe `Ctrl+C` fallback must never clobber clipboard images or file drop lists, must skip when modifier keys are held, must skip terminals/Explorer/Blender/desktop classes, and must restore previous Unicode text (or clear if previously empty).
- **Single-instance guard:** Prevent duplicate Oz overlays via a named Win32 mutex (`Local\OzComplexWordTranslatorMutex`).
- **Branch isolation:** All Rust port work lives on branch `rusting` (in a dedicated `rust/` Cargo crate alongside untouched `assets/`).

## 4. Approaches Considered

1. **Pure Win32 `UpdateLayeredWindow` + tiny Rust CPU 3D rasterizer + two small windows (Picked)**
   - *How:* Two lightweight `WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW` Win32 windows: a compact pet window (~220×240 px, moved with `SetWindowPos`) and a card window (hidden when closed, sized to `Oz Scroll` or `Speech Bubble` when open), plus a tiny popup window for `MobMenu`. All 3 mobs (~130–400 triangles each, pixel-art `NearestFilter` textures) render in <0.5–1 ms on CPU into an ARGB premultiplied buffer pushed via `UpdateLayeredWindow`.
   - *Why picked:* 0% GPU usage (eliminates Intel Iris Xe GPU/DWM contention with Zen Browser), ~10–25 MB RAM, ~3–6 MB single `.exe`, native per-pixel alpha hit-testing for mouse and touch (`alpha == 0` passes through to apps behind; `alpha > 0` captures first-contact `WM_POINTERDOWN` with zero `SetWindowRgn`), and fast compile times with minimal crates.
   - *Tradeoffs:* Simple directional + ambient + rim shading and soft contact shadow instead of PBR `RoomEnvironment` reflections (visually close because all 3 Minecraft mobs use matte `roughness: 0.9–1.0` pixel textures).
2. **Two small windows + `wgpu` GPU 3D renderer (Not picked)**
   - *Tradeoffs:* Adds ~150+ crates, ~15–25 MB binary, ~50–80 MB RAM, slower builds, and still creates GPU swapchains on Intel Iris Xe. Overkill for <500-triangle pixel-art mobs.
3. **Tauri v2 (Rust backend + WebView2 frontend) (Not picked)**
   - *Tradeoffs:* User explicitly chose pure Rust native over WebView2 to minimize RAM/CPU and eliminate browser-engine overhead.

## 5. Architecture and Design Decisions

### 5.1 Repository Layout (Designer Call)
- Keep existing `assets/` at repo root so both `main` and `rusting` share one source of truth.
- Place the Rust crate in `rust/` (`rust/Cargo.toml`, `rust/src/...`) with `include_bytes!("../../assets/...")` embedding all models, textures, banner slices, and icons.
- Core modules under `rust/src/`:
  - `main.rs` — single-instance mutex, Win32 message loop, tray icon & menu, timer/tick scheduling, wiring between subsystems.
  - `settings.rs` — JSON load/save compatible with `%APPDATA%\minecraft_pet_v2\settings.json`, Windows Registry `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` for `openAtLogin`.
  - `win32_window.rs` — `UpdateLayeredWindow` helper, DPI awareness (`PerMonitorV2`), `workArea` bounds, `WM_POINTER*` + mouse input handling, `SetCapture` dragging.
  - `render3d.rs` — lightweight software 3D rasterizer (perspective camera, matrix hierarchy, back-face culling, z-buffer, affine/perspective-correct nearest-neighbor textured triangles, directional + rim + ambient lighting, alpha-tested plane meshes, soft elliptical contact shadow, 2D sprite overlay for emotes).
  - `mobs/` — `raven.rs` (exact CEM geometry from `src/raven/RavenRig.js` + `RavenFace` expressions), `bee.rs` (GLB loader + hinges from `src/bee/BeeRig.js` + `PixelFace`), `axolotl.rs` (GLB loader + hinges from `src/axolotl/AxolotlRig.js` + `AxolotlFace`).
  - `character/` — `fsm.rs`, `states.rs`, `locomotion.rs`, `personality.rs`, `emotes.rs` porting the existing state machine (`boot`, `idle`, `walk`, `curious`, `pet`, `dance`, `wave`, `sleepy`, `sleep`, `wake`, `surprised`, `carried`, `drop`, `settle`).
  - `card.rs` — `Oz Scroll` (9-slice `oz-banner-{clean,top,mid,bot,medallion,feather}.png` compositing + serif italic text) and `Speech Bubble` (rounded white card + tail + sans-serif text), hit rects for `×`, `More »`/`« Less`, and wheel/touch scrolling of expanded definitions.
  - `menu.rs` — small translucent `Switch mob` popup window triggered by right-click or touch long-press on the pet.
  - `selection.rs` — native Rust `WH_MOUSE_LL` hook thread + single-flight selection reader.
  - `dictionary.rs` — `normalize_word`, stem fallbacks, LRU/bounded cache (500 entries), `dictionaryapi.dev` HTTPS fetch on a worker thread.

### 5.2 Windowing, Hit-Testing, and Touch Input
- **Pet window (`oz_win`):**
  - Sized dynamically to `petSize` (e.g. `~2.4 * petSize` wide × `~2.8 * petSize` tall to fit full wingspan, contact shadow, and floating emotes above head without clipping).
  - Moved **atomically** via `UpdateLayeredWindow`'s `pptDst` parameter during frame updates (never mix `SetWindowPos` movement with `UpdateLayeredWindow`, which causes flicker/tearing). Reserve `SetWindowPos` only for Z-order maintenance (keeping `oz_win` above `card_win` under `HWND_TOPMOST`) and show/hide transitions.
  - Uses `PerMonitorV2` DPI awareness, staying on the **primary monitor's work area** (matching Electron v1.0.0's `screen.getPrimaryDisplay().workArea`) and scaling `petSize` (`75/105/145`), `Oz Scroll` (`560`), and layout offsets by the primary monitor's DPI scale factor (DIPs). Handle `WM_DISPLAYCHANGE` to refresh bounds.
  - Because `oz_win`, `card_win`, and `menu_win` use `WS_EX_NOACTIVATE`, do **not** install a global keyboard hook or `RegisterHotKey(VK_ESCAPE)` (matching Electron v1.0.0's `focusable: false` behavior); dismiss via `×` or clicking/tapping outside `menu_win`. Also handle `WM_MOUSEACTIVATE` by returning `MA_NOACTIVATE`, and never set `WS_EX_TRANSPARENT`.
  - Uses `UpdateLayeredWindow` (`ULW_ALPHA`): transparent pixels (`alpha == 0`) pass mouse and touch natively to apps underneath; opaque pet pixels (`alpha >= 1`) receive `WM_LBUTTONDOWN`, `WM_RBUTTONDOWN`, and `WM_POINTERDOWN` directly.
  - All `UpdateLayeredWindow` buffers **must** use **premultiplied BGRA** (`R,G,B <= A`); straight alpha produces dark halos around text and edges.
  - For easy touch grabbing on small mobs (`petSize = 75`), paint an invisible `alpha = 1` hit-pad ellipse over Oz's body/wingspan so touches never slip between wing feathers or legs.
  - **Separate mouse vs. touch capture:**
    - Mouse drags (threshold `6 px`) use `SetCapture` / `ReleaseCapture` and handle `WM_CAPTURECHANGED` to abort cleanly if capture is stolen.
    - Touch drags (threshold `12 px`) rely on `WM_POINTERDOWN`'s **implicit per-pointer capture** (never call `SetCapture` for touch): track the active `pointerId` across `WM_POINTERDOWN`, `WM_POINTERUPDATE`, `WM_POINTERUP`, and `WM_POINTERCAPTURECHANGED`, and **return `0`** on handled `WM_POINTER*` messages to suppress synthetic mouse promotion (preventing double events).
    - Release triggers `settle` or `drop` (flick throw velocity).
  - Ambient cursor gaze: poll `GetCursorPos` at ~25 Hz when awake and not dragging, auto-expiring after 5 seconds of no cursor movement.
- **Card window (`card_win`):**
  - Hidden (`SW_HIDE`) whenever closed (zero CPU/memory overhead).
  - When open, positioned relative to Oz's head/body using the exact `Oz Scroll` side-text-box rules (hover above selected text band, or below when selected text is near the top of the screen; clear `sideAnchor` when Oz is dragged) or `Speech Bubble` rules.
  - Rendered to a premultiplied BGRA bitmap (`UpdateLayeredWindow`) using `oz-banner-*` PNG slices + **Win32 DirectWrite** (0 KB binary overhead, native Georgia Italic + Segoe UI + automatic symbol fallback for `♥`, `♪`, `✦` and dictionary punctuation). **Must use grayscale AA** (`D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE` / grayscale rendering mode), never ClearType on transparent targets.
  - Handles clicks/taps on `×` (close), `More »` / `« Less` (unfurl/collapse extra definitions), and mouse-wheel / touch-pan scrolling inside the expanded definitions list.
  - Keep Oz's window strictly above `card_win` in Z-order (`HWND_TOPMOST` ordering) so Oz sits cleanly in front of the scroll edge and remains easy to grab.

### 5.3 Selection Watcher & Zen Browser Safety (User Choice: Option 1)
- Runs a native Rust `WH_MOUSE_LL` hook on a dedicated thread (no `powershell.exe`, no `csc.exe`, zero startup compile delay).
- **Non-blocking hook callback (`LowLevelHooksTimeout` safety):** `LowLevelMouseProc` performs **zero** blocking work, locks, or Win32 window queries — it only pushes `(msg, x, y, time)` onto a non-blocking channel and returns `CallNextHookEx` immediately so Windows never silently removes the hook.
- Worker thread processes `WM_LBUTTONUP` after drag (`>= 6 px`) or double-click (`<= GetDoubleClickTime()`, `<= 8 px`):
  1. **Ignore Oz itself:** Check `WindowFromPoint(down)` and `WindowFromPoint(up)` on the **worker thread** via `GetWindowThreadProcessId` against Oz's own PID (0 UIA calls).
  2. **Single-flight & settle:** Atomic `in_flight` guard + `75 ms` settle + stale sequence check so rapid drags never pile up.
  3. **Browser / Gecko bypass (Zero UIA on Zen/Firefox):** Inspect foreground window process name (`GetForegroundWindow` -> `QueryFullProcessImageNameW`).
     - If foreground process is in the **UIA-blocked browser list** (`zen`, `firefox`, `librewolf`, `waterfox`, `floorp`), **skip UIA completely** and go straight to safe clipboard copy/restore.
     - For other apps (Notepad, Word, Edge/Chrome, VS Code, etc.), run a single bounded UIA lookup (`FromPoint` -> up to 20 ancestors -> `FocusedElement`, never `FindAll(TreeScope.Descendants)`), falling back to safe clipboard copy/restore if empty (e.g., canvas apps like Google Docs).
  4. **Safe `Ctrl+C` copy/restore:** Skip if any modifier (`Shift`, `Ctrl`, `Alt`, `Win`) is held, if foreground process is in `_copyBlockedProcs` (`windowsterminal`, `wt`, `cmd`, `powershell`, `pwsh`, `conhost`, `mintty`, `alacritty`, `wezterm-gui`, `kitty`, `hyper`, `putty`, `blender`, `explorer`) or desktop shell classes (`Progman`, `WorkerW`, `Shell_TrayWnd`, `Shell_SecondaryTrayWnd`), or if clipboard currently contains images, file drop lists, or `ExcludeClipboardContentFromMonitorProcessing` (protects password-manager secrets). Save prior `CF_UNICODETEXT` (rich HTML/RTF formats are not snapshotted in this phase, matching Electron v1.0.0), record `GetClipboardSequenceNumber()`, send `Ctrl+C` via `SendInput`, poll up to 120 ms for sequence change, read copied text, and restore prior text (or empty clipboard if previously empty) while attaching `CanIncludeInClipboardHistory = 0`, `CanUploadToCloudClipboard = 0`, and `ExcludeClipboardContentFromMonitorProcessing` so restoring does not create duplicate `Win+V` entries.
     - *Known limitations:* Because Firefox/Zen itself executes the synthetic `Ctrl+C`, copied words can still appear in `Win+V` Clipboard History unless optionally pruned via WinRT `Clipboard::DeleteItemFromHistory` (deferred). Under UIPI, medium-integrity Oz cannot `SendInput` into elevated/Administrator windows; the 120 ms poll fails quietly without error spam.
  5. **Anchor coordinates:** When read via UIA `GetBoundingRectangles()`, use exact selection `(centerX, top, bottom)`. When read via clipboard fallback (including Zen Browser), derive `(midX, minY - 12, maxY + 12)` from the mouse down/up points.

### 5.4 Adaptive Frame Rate & Idle Efficiency
- Adaptive tick rate matching current behavior:
  - `60 FPS` while dragging, throwing, walking, or playing active animations (`wave`, `dance`, `pet`, `curious`, `surprised`, `wake`).
  - `30 FPS` while idling/hovering stationary.
  - `15 FPS` while sleeping (`sleep`).
- Skip re-uploading `card_win` bitmap unless card content, scroll offset, or unfurled size changed (repositioning only calls `SetWindowPos`).

### 5.5 Packaging & Distribution
- Release build (`cargo build --release`) produces a single native Windows GUI executable (`#![windows_subsystem = "windows"]`) with embedded app icon and full Win32 `VERSIONINFO` metadata (`FileDescription`, `ProductName`, `CompanyName`, `FileVersion`, `ProductVersion`, `LegalCopyright`) via `winres`. Never use UPX or binary packers (increases AV false positives).
- Because unsigned binaries calling `WH_MOUSE_LL` + `SendInput` can trigger Windows Defender `!ml` heuristics and always trigger SmartScreen warnings on download, submit public release binaries to the Microsoft Security Intelligence false-positive portal and document the local `target/` exclusion if needed during development. Full removal of SmartScreen prompts requires code signing (e.g., Azure Trusted Signing).
- **Phase scope (Designer Call):** Ship the standalone single `.exe` directly on `rusting` (no 95 MB extraction delay because it is already a ~3–6 MB native binary). Keep Electron v1.0.0 untouched on `main`; do not auto-uninstall or mutate Electron's `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` entry during development. When cutting a Rust release later, wrap the single `.exe` in a lightweight NSIS installer that replaces the Electron install directory and cleans up the old Electron `Run` entry if present.

## 6. What Is Left to the Builder

- Choice of Rust Win32 bindings (`windows` crate recommended for DirectWrite + UIA + Win32) and HTTP client (`ureq` vs WinHTTP) to keep binary size and compile time small.
- Exact internal struct layout for the CPU 3D rasterizer, GLB mesh parser (`gltf` crate), and PNG decoder (`png` crate).
- DirectWrite surface integration details (must stay premultiplied BGRA with grayscale AA and fallback for `♥`, `♪`, `✦` and dictionary punctuation).
- Verification harness (unit tests for `normalize_word`, stem fallbacks, premultiplied BGRA invariants, rasterizer triangle/UV coverage, and live Windows overlay smoke test verifying `UpdateLayeredWindow`, zero UIA on `zen.exe`, and RAM/CPU footprint).
