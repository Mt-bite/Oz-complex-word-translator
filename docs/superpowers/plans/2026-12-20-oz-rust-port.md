# Oz Complex Word Translator — Pure Rust Native Port Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a pure Rust native Windows desktop companion (`rust/`) on branch `rusting` with full v1.0.0 feature parity (Raven/Bee/Axolotl, Oz Scroll + Speech Bubble, auto-explain dictionary, mouse + touch, tray menu, `settings.json` compatibility) and zero UIA calls against Gecko/Firefox browsers (`zen.exe`, `firefox.exe`).

**Architecture:** Two small `WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW` Win32 windows (`oz_win` moved atomically via `UpdateLayeredWindow`'s `pptDst`, `card_win` hidden when closed) plus a compact `menu_win` popup. A tiny CPU 3D software rasterizer renders the three embedded matte voxel mobs into premultiplied BGRA buffers (0% GPU contention with Zen Browser), DirectWrite renders grayscale-AA text with symbol fallback onto premultiplied BGRA card surfaces, and a non-blocking `WH_MOUSE_LL` hook forwards events to a worker thread that bypasses UIA on Gecko browsers via safe `Ctrl+C` copy/restore.

**Tech Stack:** Rust 2021 (`rustc`/`cargo 1.100.1`, target `x86_64-pc-windows-msvc`), `windows` crate (Win32, Direct2D/DirectWrite/WIC, UIA, Registry, Shell), `serde` + `serde_json`, `gltf`, `png`, `ureq` (HTTPS to `dictionaryapi.dev`), `winres` (`build.rs` icon + `VERSIONINFO`).

**Spec:** [docs/superpowers/specs/2026-12-20-oz-rust-port-design.md](file:///c:/Users/Mono/Documents/Product/Oz/docs/superpowers/specs/2026-12-20-oz-rust-port-design.md)

## Global Constraints

- Target Windows 10/11 (`x86_64-pc-windows-msvc`), `#![windows_subsystem = "windows"]` in release.
- Work strictly on branch `rusting`; keep `main` and existing `assets/` untouched.
- Embed all assets via `include_bytes!("../../assets/...")`: `models/raven.png`, `models/bee.glb`, `models/axolotl.glb`, `ui/oz-banner-{clean,top,mid,bot,medallion,feather}.png`, `trayWin.png`, `icon.ico`.
- Persist settings at `%APPDATA%\minecraft_pet_v2\settings.json` using the exact v1.0.0 JSON keys (`mob`, `petSize`, `autoWalk`, `walkSpeed`, `idleSleepMin`, `openAtLogin`, `autoExplain`, `textBoxStyle`) and `SIZES` (`75`, `105`, `145`).
- Single-instance named mutex: `Local\OzComplexWordTranslatorMutex`.
- Never call `IUIAutomation` (`FromPoint`, `FocusedElement`, `FindAll`) on `zen`, `firefox`, `librewolf`, `waterfox`, or `floorp`; never call `FindAll(TreeScope.Descendants)` on any app.
- All `UpdateLayeredWindow` buffers must be **premultiplied BGRA** (`r <= a && g <= a && b <= a`); text rendering must use grayscale AA (never ClearType on alpha surfaces).
- Never set `WS_EX_TRANSPARENT`; handle `WM_MOUSEACTIVATE` -> `MA_NOACTIVATE`; never use UPX or binary packers; embed full Win32 `VERSIONINFO` metadata.
- Non-LLM dictionary (`https://api.dictionaryapi.dev/api/v2/entries/en`), no pronunciation helper, no repeated headword.

## Review Focus

1. **Premultiplied BGRA invariant violated (`R, G, or B > A`):** Produces dark/white halos on `UpdateLayeredWindow` edges and text -> pinned by pixel-invariant unit tests in Task 3 (`render3d`) and Task 6 (`card`).
2. **`WH_MOUSE_LL` blocking or stale drag pile-up:** Causes Windows `LowLevelHooksTimeout` silent unhook or frozen browsers -> pinned by non-blocking queue + single-flight `in_flight` + sequence cancellation tests in Task 7 (`selection`).
3. **Clipboard fallback clobbering password managers/images/files or polluting `Win+V` on restore:** Loses user secrets or duplicates history entries -> pinned by guard + restore-exclusion-flag unit tests in Task 7 (`selection`).
4. **Touch `WM_POINTER*` double-firing promoted mouse events or losing capture mid-drag:** Causes duplicate pets or stuck drags -> pinned by pure input state-machine unit tests covering `WM_POINTERDOWN`/`UPDATE`/`UP`/`CAPTURECHANGED` and `WM_CAPTURECHANGED` in Task 8 (`win32_window`).
5. **Corrupt `settings.json` or legacy Electron `petSize` values (`150/210/290/44/60/84`) crashing startup:** Prevents Oz from launching for existing v1.0.0 users -> pinned by deserialization/migration tests in Task 1 (`settings`).

---

### Task 1: Cargo Scaffold, Build Metadata, Settings, and Single-Instance Guard

**Files:**
- Create: `rust/Cargo.toml`
- Create: `rust/build.rs`
- Create: `rust/src/lib.rs`
- Create: `rust/src/settings.rs`
- Create: `rust/src/single_instance.rs`

**Interfaces:**
- Consumes: `assets/icon.ico` (embedded via `winres`), `%APPDATA%\minecraft_pet_v2\settings.json`.
- Produces:
  - `settings::MobKind` (`Bee`, `Axolotl`, `Raven`), `settings::TextBoxStyle` (`Auto`, `Scroll`, `Bubble`), `settings::Settings` (matching all 8 JSON keys with `Default`), `settings::SIZES: [u32; 3] = [75, 105, 145]`.
  - `settings::parse_settings(json: &str) -> Settings`
  - `settings::settings_path() -> PathBuf`
  - `settings::load_settings() -> Settings`
  - `settings::save_settings(s: &Settings) -> std::io::Result<()>`
  - `settings::set_open_at_login(enabled: bool, exe_path: &Path) -> std::io::Result<()>`
  - `single_instance::InstanceGuard::acquire(name: &str) -> Option<InstanceGuard>`

- [ ] **Step 1: Create `rust/Cargo.toml` and `rust/build.rs`**
  - Add dependencies: `serde` (`derive`), `serde_json`, `gltf` (`import`), `png`, `ureq` (`json`), `windows` (features covering `Win32_Foundation`, `Win32_Graphics_Direct2D`, `Win32_Graphics_DirectWrite`, `Win32_Graphics_Gdi`, `Win32_Graphics_Imaging`, `Win32_System_Com`, `Win32_System_DataExchange`, `Win32_System_LibraryLoader`, `Win32_System_Memory`, `Win32_System_Registry`, `Win32_System_SystemInformation`, `Win32_System_Threading`, `Win32_UI_Accessibility`, `Win32_UI_HiDpi`, `Win32_UI_Input_KeyboardAndMouse`, `Win32_UI_Input_Pointer`, `Win32_UI_Shell`, `Win32_UI_WindowsAndMessaging`).
  - Add build-dependency `winres` and in `rust/build.rs` set icon `../assets/icon.ico` plus `FileDescription`, `ProductName` (`"Oz Complex Word Translator"`), `CompanyName` (`"Mt-bite"`), `FileVersion`, `ProductVersion`, `LegalCopyright` (`"MIT"`).
  - Add `rust/src/lib.rs` declaring modules and a placeholder `rust/src/main.rs` (`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`).
- [ ] **Step 2: Write failing unit tests in `rust/src/settings.rs` and `rust/src/single_instance.rs`**
  - `settings_defaults_on_corrupt_json`: `parse_settings("{broken")` returns `mob == Bee`, `pet_size == 105`, `auto_explain == true`, `text_box_style == Auto`.
  - `settings_migrates_legacy_pet_sizes`: `150 -> 75`, `210 -> 105`, `290 -> 145`, `44 -> 75`, `60 -> 105`, `84 -> 145`, unknown `999 -> 105`.
  - `settings_round_trip_camel_case_json`: serializing preserves keys `petSize`, `autoWalk`, `walkSpeed`, `idleSleepMin`, `openAtLogin`, `autoExplain`, `textBoxStyle` and rejects unknown `textBoxStyle` back to `Auto`.
  - `single_instance_blocks_second_acquire`: acquiring the same unique test mutex name twice returns `Some(_)` then `None`, and succeeds again after drop.
- [ ] **Step 3: Run `cargo test --lib` to verify tests fail**
  - Run: `cargo test --manifest-path rust/Cargo.toml --lib`
  - Expected: compile error / missing functions.
- [ ] **Step 4: Implement `settings.rs` and `single_instance.rs`**
  - Use `serde` `#[serde(rename_all = "camelCase")]` + custom clamping/legacy migration helper.
  - `set_open_at_login` writes/deletes `"Oz Complex Word Translator"` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
  - `InstanceGuard::acquire` wraps `CreateMutexW`, returns `None` if `GetLastError() == ERROR_ALREADY_EXISTS`, and calls `CloseHandle` on `Drop`.
- [ ] **Step 5: Run tests to verify pass**
  - Run: `cargo test --manifest-path rust/Cargo.toml --lib settings single_instance`
  - Expected: `PASS` (4 tests).
- [ ] **Step 6: Commit**
  - `git add rust/Cargo.toml rust/Cargo.lock rust/build.rs rust/src/lib.rs rust/src/main.rs rust/src/settings.rs rust/src/single_instance.rs`
  - `git commit -m "feat(rust): scaffold crate, settings migration, and single-instance mutex"`

---

### Task 2: Dictionary Normalization, Stem Fallbacks, Cache, and HTTPS Client

**Files:**
- Create: `rust/src/dictionary.rs`
- Modify: `rust/src/lib.rs` (export `pub mod dictionary;`)

**Interfaces:**
- Consumes: `ureq`, `serde_json`.
- Produces:
  - `pub struct Sense { pub definition: String, pub example: Option<String> }`
  - `pub struct Meaning { pub part_of_speech: String, pub definitions: Vec<Sense> }`
  - `pub struct DictEntry { pub word: String, pub primary: Sense, pub primary_pos: String, pub meanings: Vec<Meaning>, pub total_definitions: usize }`
  - `pub enum LookupError { Invalid, NotFound, Offline }`
  - `pub fn normalize_word(raw: &str) -> Option<String>`
  - `pub fn build_stem_fallbacks(word: &str) -> Vec<String>`
  - `pub fn parse_entry(json: &str, fallback_word: &str) -> Option<DictEntry>`
  - `pub struct DictionaryClient` with `pub fn new() -> Self`, `pub fn lookup(&mut self, raw: &str) -> Result<DictEntry, LookupError>` (500-entry FIFO/LRU cache, 5s HTTP timeout, stem fallback on 404).

- [ ] **Step 1: Write failing unit tests in `rust/src/dictionary.rs`**
  - `normalize_word_strips_quotes_zero_width_and_trailing_newline`: `"\u{201C}ephemeral\u{201D}\u{00A0}\r\n"` -> `Some("ephemeral")`, `"two words\n"` -> `Some("two words")`, `"foo\nbar"` -> `None`, `"https://example.com"` -> `None`, `"one two three"` -> `None`.
  - `stem_fallbacks_cover_inflections`: `"running"` contains `"runn"` and `"runne"`, `"studies"` contains `"study"`, `"cats"` contains `"cat"`, `"walked"` contains `"walk"` and `"walke"`, `"two words"` -> empty.
  - `parse_entry_caps_senses_and_strips_phonetics`: verifies `MAX_SENSES_PER_POS = 3`, ignores `phonetic`/`phonetics`/`audio` fields, trims definitions/examples, sets `total_definitions` accurately.
  - `cache_evicts_oldest_over_500`: inserting 501 entries evicts the oldest entry.
- [ ] **Step 2: Run tests to verify failure**
  - Run: `cargo test --manifest-path rust/Cargo.toml --lib dictionary`
  - Expected: compile error / missing module.
- [ ] **Step 3: Implement `rust/src/dictionary.rs`**
  - Match `electron/dictionary.js` logic verbatim (`API_BASE = "https://api.dictionaryapi.dev/api/v2/entries/en"`, `CACHE_LIMIT = 500`, `MAX_SENSES_PER_POS = 3`, timeout `5s`).
  - Use `VecDeque<String>` + `HashMap<String, Result<DictEntry, LookupError>>` for bounded caching (`Offline` is not cached).
- [ ] **Step 4: Run tests to verify pass**
  - Run: `cargo test --manifest-path rust/Cargo.toml --lib dictionary`
  - Expected: `PASS` (4 tests).
- [ ] **Step 5: Commit**
  - `git add rust/src/lib.rs rust/src/dictionary.rs`
  - `git commit -m "feat(rust): add dictionary normalization, stem fallbacks, and client"`

---

### Task 3: CPU 3D Software Rasterizer & Premultiplied BGRA Framebuffer

**Files:**
- Create: `rust/src/render3d.rs`
- Modify: `rust/src/lib.rs` (export `pub mod render3d;`)

**Interfaces:**
- Consumes: `png` (for texture decoding helpers).
- Produces:
  - `pub struct Vec3 { pub x: f32, pub y: f32, pub z: f32 }`
  - `pub struct Mat4([f32; 16])` (translation, Euler XYZ/YXZ, scale, multiply, perspective projection)
  - `pub struct Texture { pub width: u32, pub height: u32, pub rgba: Vec<u8> }` (decoded via `from_png_bytes(bytes: &[u8]) -> Texture`, sampled nearest-neighbor)
  - `pub struct Mesh { pub triangles: Vec<Tri>, pub texture_id: usize, pub alpha_test: bool, pub double_sided: bool }`
  - `pub struct Surface { pub width: u32, pub height: u32, pub bgra: Vec<u8>, pub zbuf: Vec<f32> }`
    - `clear(&mut self)`
    - `draw_shadow_ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, opacity: f32)`
    - `paint_hit_pad_ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32)` (writes `alpha = 1` where `alpha == 0`, preserving premultiplied BGRA invariant)
    - `draw_mesh(&mut self, mesh: &Mesh, model: &Mat4, view_proj: &Mat4, textures: &[Texture])` (perspective-correct UV, nearest-neighbor sampling, directional key + fill + rim lighting, z-buffer)
    - `blend_premul_pixel(&mut self, x: i32, y: i32, b: u8, g: u8, r: u8, a: u8)`

- [ ] **Step 1: Write failing unit tests in `rust/src/render3d.rs`**
  - `premultiplied_bgra_invariant_after_render_and_shadow`: renders a textured quad, shadow ellipse, and hit-pad ellipse; asserts every pixel satisfies `b <= a && g <= a && r <= a`.
  - `hit_pad_writes_alpha_one_only_on_transparent_pixels`: confirms center of pad has `a == 1` (`r == g == b == 0`), already-opaque pixels remain unchanged, far corner has `a == 0`.
  - `z_buffer_occludes_far_triangle`: draws a red near triangle and blue far triangle overlapping; asserts center pixel matches near triangle color.
  - `alpha_test_discards_transparent_texels`: samples a texture with alpha=0 hole and confirms background stays `a == 0`.
- [ ] **Step 2: Run tests to verify failure**
  - Run: `cargo test --manifest-path rust/Cargo.toml --lib render3d`
  - Expected: compile error / missing module.
- [ ] **Step 3: Implement `rust/src/render3d.rs`**
  - Use barycentric screen-space rasterization with `1/w` perspective-correct UV interpolation and nearest-neighbor texel lookup.
  - Key light from `(-3.5, 6.0, 6.0)`, fill `(5.0, 2.0, 4.0)`, cyan rim `(-5.0, 3.0, -5.0)` matching `src/core/Stage.js`.
  - Output strictly premultiplied BGRA (`(c * a + 127) / 255`) so `UpdateLayeredWindow` never produces dark halos.
- [ ] **Step 4: Run tests to verify pass**
  - Run: `cargo test --manifest-path rust/Cargo.toml --lib render3d`
  - Expected: `PASS` (4 tests).
- [ ] **Step 5: Commit**
  - `git add rust/src/lib.rs rust/src/render3d.rs`
  - `git commit -m "feat(rust): add CPU 3D rasterizer with premultiplied BGRA output"`

---

### Task 4: Mob Rigs & Facial Expressions (Raven, Bee, Axolotl)

**Files:**
- Create: `rust/src/mobs/mod.rs`
- Create: `rust/src/mobs/raven.rs`
- Create: `rust/src/mobs/bee.rs`
- Create: `rust/src/mobs/axolotl.rs`
- Modify: `rust/src/lib.rs` (export `pub mod mobs;`)

**Interfaces:**
- Consumes: `render3d::{Mesh, Texture, Mat4, Vec3, Surface}`, `assets/models/{raven.png, bee.glb, axolotl.glb}` via `include_bytes!`.
- Produces:
  - `pub struct Pose { /* sit, body_y, crouch, torso_pitch/yaw/roll, head_pitch/yaw/roll, arm_raise_l/r, arm_swing_l/r, elbow_l/r, wrist_l/r, leg_swing_l/r */ }`
  - `pub enum Expression { Neutral, Happy, Uwu, Smug, Deadpan, Nervous, Pouty, Love, Asleep, Surprised, Curious }`
  - `pub trait Mob { fn height(&self) -> f32; fn half_width(&self) -> f32; fn emote_lift(&self) -> f32; fn set_expression(&mut self, e: Expression); fn apply_pose(&mut self, p: &Pose, breath: f32, walk_amount: f32, walk_phase: f32, lean: f32, climb: f32); fn animate(&mut self, dt: f32); fn head_world_pos(&self, root: &Mat4) -> Vec3; fn render(&self, surface: &mut Surface, root: &Mat4, view_proj: &Mat4); fn alias_state(&self, name: &'static str) -> &'static str { name } }`
  - `pub fn create_mob(kind: MobKind) -> Box<dyn Mob>`

- [ ] **Step 1: Write failing unit tests in `rust/src/mobs/mod.rs`**
  - `all_three_mobs_load_and_render_opaque_pixels`: constructs `Raven`, `Bee`, and `Axolotl` from embedded assets, renders each onto a `180x200` `Surface`, asserts each produces `> 500` pixels with `a == 255` and passes the premultiplied BGRA invariant (`r <= a && g <= a && b <= a`).
  - `axolotl_aliases_wave_to_happy`: asserts `create_mob(MobKind::Axolotl).alias_state("wave") == "happy"`.
  - `raven_head_world_pos_is_above_root`: asserts `head_world_pos` y-coordinate is strictly above root y.
- [ ] **Step 2: Run tests to verify failure**
  - Run: `cargo test --manifest-path rust/Cargo.toml --lib mobs`
  - Expected: compile error / missing module.
- [ ] **Step 3: Implement `raven.rs`, `bee.rs`, `axolotl.rs`, and `mod.rs`**
  - `raven.rs`: exact CEM cuboid & 0-thickness feather plane coordinates, UVs (`64x64`), pivots (`body`, `head`, `crest`, `right_wing`, `left_wing`, `tail`, `right_leg`, `left_leg`), and flight/perch flap math from `src/raven/RavenRig.js` and `src/raven/Raven.js`.
  - `bee.rs`: parse `bee.glb` via `gltf::import_slice`, rescale torso to `BODY_HEIGHT = 0.7`, attach `right_wing`/`left_wing`/`right_antenna`/`left_antenna`/`legs` hinges matching `src/bee/BeeRig.js`.
  - `axolotl.rs`: parse `axolotl.glb` via `gltf::import_slice`, rescale body to `BODY_HEIGHT = 0.34`, attach `head`/`gills`/`tail`/`legs` hinges matching `src/axolotl/AxolotlRig.js`, alias `"wave"` -> `"happy"`.
  - Facial overlay: update eye/blink pixels cleanly on each mob's face region (porting `Expression` blink/sleep/happy/surprised eye rectangles).
- [ ] **Step 4: Run tests to verify pass**
  - Run: `cargo test --manifest-path rust/Cargo.toml --lib mobs`
  - Expected: `PASS` (3 tests).
- [ ] **Step 5: Commit**
  - `git add rust/src/lib.rs rust/src/mobs/`
  - `git commit -m "feat(rust): port Raven, Bee, and Axolotl rigs with embedded assets"`

---

### Task 5: Character FSM, Locomotion, Personality, and Emotes

**Files:**
- Create: `rust/src/character/mod.rs`
- Create: `rust/src/character/fsm.rs`
- Create: `rust/src/character/states.rs`
- Create: `rust/src/character/locomotion.rs`
- Create: `rust/src/character/personality.rs`
- Create: `rust/src/character/emotes.rs`
- Modify: `rust/src/lib.rs` (export `pub mod character;`)

**Interfaces:**
- Consumes: `mobs::{Mob, Pose, Expression}`, `settings::Settings`.
- Produces:
  - `pub struct Emote { pub glyph: char, pub color: [u8; 3], pub screen_dx: f32, pub screen_dy: f32, pub scale: f32, pub opacity: f32 }`
  - `pub struct Character { pub mob: Box<dyn Mob>, pub x: f32, pub target_x: f32, pub lift: f32, pub rest_lift: f32, pub social_mode: bool, pub attention: Option<(f32, f32)>, ... }`
  - `Character::new(mob: Box<dyn Mob>, scale: f32, min_x: f32, max_x: f32, max_lift: f32) -> Self`
  - `Character::trigger(&mut self, name: &'static str, force: bool) -> bool`
  - `Character::pet(&mut self)` (tracks 3s `PET_WINDOW`; wakes if sleeping, dances at 6+ pets)
  - `Character::release_drag(&mut self, vx: f32, vy: f32)` (`speed < 3.5` triggers `settle`, else `drop`)
  - `Character::update(&mut self, dt: f32, settings: &Settings)`
  - `Character::state_name(&self) -> &'static str`
  - `Character::target_fps(&self) -> u32` (`60` active/moving, `30` idle, `15` sleep)
  - `Character::active_emotes(&self) -> Vec<Emote>`

- [ ] **Step 1: Write failing unit tests in `rust/src/character/mod.rs`**
  - `boot_transitions_to_idle_via_wave`: advancing `Character::update` transitions `boot` -> `wave` -> `idle`.
  - `six_pets_trigger_dance`: calling `pet()` 6 times within 3s triggers `"dance"`.
  - `release_drag_threshold`: `speed < 3.5 * scale` enters `"settle"`, `speed >= 3.5 * scale` enters `"drop"`.
  - `target_fps_adapts_by_state`: `"sleep"` -> `15`, stationary `"idle"` -> `30`, `"walk"` / `"carried"` / `"wave"` -> `60`.
  - `emote_spawns_and_expires`: triggering `"pet"` spawns `♥` emote which expires after `1.8s`.
- [ ] **Step 2: Run tests to verify failure**
  - Run: `cargo test --manifest-path rust/Cargo.toml --lib character`
  - Expected: compile error / missing module.
- [ ] **Step 3: Implement `fsm.rs`, `locomotion.rs`, `personality.rs`, `emotes.rs`, `states.rs`, and `mod.rs`**
  - Port all 14 states (`boot`, `idle`, `walk`, `curious`, `pet`, `dance`, `wave`, `sleepy`, `sleep`, `wake`, `surprised`, `carried`, `drop`, `settle`) preserving priority rules and bounce-free landing (no squash feature).
- [ ] **Step 4: Run tests to verify pass**
  - Run: `cargo test --manifest-path rust/Cargo.toml --lib character`
  - Expected: `PASS` (5 tests).
- [ ] **Step 5: Commit**
  - `git add rust/src/lib.rs rust/src/character/`
  - `git commit -m "feat(rust): port character FSM, locomotion, personality, and emotes"`

---

### Task 6: DictionaryCard (`Oz Scroll` + `Speech Bubble`) & `MobMenu` Bitmap Renderers

**Files:**
- Create: `rust/src/text_dwrite.rs`
- Create: `rust/src/card.rs`
- Create: `rust/src/menu.rs`
- Modify: `rust/src/lib.rs` (export `pub mod text_dwrite; pub mod card; pub mod menu;`)

**Interfaces:**
- Consumes: `dictionary::{DictEntry, LookupError}`, `settings::{MobKind, TextBoxStyle}`, `assets/ui/oz-banner-{clean,top,mid,bot,medallion,feather}.png` via `include_bytes!`.
- Produces:
  - `pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }`
  - `pub enum CardTheme { Scroll, Bubble }`
  - `pub struct SideAnchor { pub below: bool, pub top: i32, pub bottom: i32 }`
  - `pub enum CardAction { None, Close, ToggleMore }`
  - `pub struct CardState`: `show_loading()`, `show_result(res: Result<DictEntry, LookupError>)`, `close()`, `scroll(delta_y: f32)`, `hit_test(&self, px: i32, py: i32) -> CardAction`, `anchor_position(&self, oz_x: i32, oz_y: i32, vw: i32, vh: i32, dpi_scale: f32) -> (i32, i32)`, `render(&mut self, dpi_scale: f32) -> Option<(u32, u32, &[u8])>` (returns `Some` only when dirty — content/unfurl/scroll/theme changed).
  - `pub struct MenuState`: `render_switch_mob(next_label: &str, hovered: bool, dpi_scale: f32) -> (u32, u32, Vec<u8>)`.
  - `text_dwrite::draw_text_premul(...)` (DirectWrite + D2D/WIC grayscale-AA text onto premultiplied BGRA buffer with automatic symbol fallback for `♥`, `♪`, `✦`, `×`, `«`, `»`).

- [ ] **Step 1: Write failing unit tests in `rust/src/card.rs`**
  - `scroll_anchor_clamps_above_or_below_selected_band`: verifies `below == true` keeps `y >= bottom + 10` when `oz_y >= bottom`, `below == false` keeps `y + h <= top - 10` when `oz_y <= top`, and clearing `side_anchor` removes the Y lock.
  - `card_render_produces_premultiplied_bgra_and_caches_when_clean`: renders both `CardTheme::Scroll` and `CardTheme::Bubble` (loading, short definition, unfurled `More »`), verifies `b <= a && g <= a && r <= a` on every pixel, and verifies calling `render()` twice without mutation returns `None` the second time.
  - `card_hit_test_close_and_more`: confirms clicking `close_rect` returns `CardAction::Close`, `more_rect` returns `CardAction::ToggleMore`, and middle text returns `CardAction::None`.
- [ ] **Step 2: Run tests to verify failure**
  - Run: `cargo test --manifest-path rust/Cargo.toml --lib card`
  - Expected: compile error / missing module.
- [ ] **Step 3: Implement `text_dwrite.rs`, `card.rs`, and `menu.rs`**
  - `text_dwrite.rs`: Direct2D/DirectWrite render target over WIC bitmap (`GUID_WICPixelFormat32bppPBGRA`), `SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE)`. Also provide `draw_emote_glyph` for Task 8 so floating emotes (`♥`, `Z`, `!`, `?`, `♪`, `✦`) render sharply with full Unicode fallback.
  - `card.rs`: `Oz Scroll` renders `oz-banner-clean.png` when compact (`height <= 154 DIP`) and integer-pixel 9-slice `top`/`mid`/`bot` + unstretched `medallion`/`feather` when unfurled; `Georgia` italic bold `#3c2659`, no repeated headword, no pronunciation helper. `Speech Bubble` renders rounded white card with subtle border/shadow, pointer tail, and `Segoe UI` `#1f2328`.
  - `menu.rs`: dark translucent rounded `Switch mob` popup (`rgba(44,44,46,200)` premultiplied) showing the next mob name.
- [ ] **Step 4: Run tests to verify pass**
  - Run: `cargo test --manifest-path rust/Cargo.toml --lib card`
  - Expected: `PASS` (3 tests).
- [ ] **Step 5: Commit**
  - `git add rust/src/lib.rs rust/src/text_dwrite.rs rust/src/card.rs rust/src/menu.rs`
  - `git commit -m "feat(rust): add DirectWrite card and menu premultiplied BGRA renderers"`

---

### Task 7: Non-Blocking `WH_MOUSE_LL` Selection Watcher & Gecko-Safe Clipboard Fallback

**Files:**
- Create: `rust/src/selection.rs`
- Modify: `rust/src/lib.rs` (export `pub mod selection;`)

**Interfaces:**
- Consumes: `dictionary::normalize_word`.
- Produces:
  - `pub struct SelectionEvent { pub word: String, pub x: i32, pub y: i32, pub bottom: i32 }`
  - `pub fn is_gecko_browser(proc_name: &str) -> bool` (`zen`, `firefox`, `librewolf`, `waterfox`, `floorp`, case-insensitive, strips `.exe`)
  - `pub fn is_copy_blocked_proc(proc_name: &str) -> bool` (`windowsterminal`, `wt`, `cmd`, `powershell`, `pwsh`, `conhost`, `mintty`, `alacritty`, `wezterm-gui`, `kitty`, `hyper`, `putty`, `blender`, `explorer`)
  - `pub fn is_copy_blocked_class(class_name: &str) -> bool` (`Progman`, `WorkerW`, `Shell_TrayWnd`, `Shell_SecondaryTrayWnd`)
  - `pub fn should_skip_clipboard_for_formats(has_image: bool, has_file_drop: bool, has_exclude_monitor: bool) -> bool`
  - `pub struct MouseGesture { ... }` with `pub fn on_event(&mut self, is_down: bool, x: i32, y: i32, now_ms: u64, dbl_click_ms: u64) -> Option<(i32, i32, i32, i32)>` (drag `>= 6 px` or double-click `<= dbl_click_ms && dist <= 8 px`)
  - `pub fn start_selection_watcher(ignore_pid: u32, on_selection: impl Fn(SelectionEvent) + Send + 'static) -> WatcherHandle` (clean shutdown on drop).

- [ ] **Step 1: Write failing unit tests in `rust/src/selection.rs`**
  - `gecko_browser_detection_blocks_uia`: asserts `"zen.exe"`, `"Zen"`, `"firefox.exe"`, `"librewolf"`, `"waterfox"`, `"floorp"` return `true`; `"notepad.exe"`, `"chrome.exe"`, `"Code.exe"` return `false`.
  - `clipboard_guards_block_images_files_and_password_managers`: asserts `should_skip_clipboard_for_formats` returns `true` if any of `has_image`, `has_file_drop`, or `has_exclude_monitor` is `true`, and `false` only when all three are `false`.
  - `copy_blocked_procs_and_classes`: verifies `wt.exe`, `WindowsTerminal`, `blender.exe`, `explorer`, `Progman`, `Shell_TrayWnd` return `true`.
  - `mouse_gesture_detects_drag_and_double_click_only`: single click returns `None`; drag `>= 6px` returns `Some((down_x, down_y, x, y))`; double-click within `dbl_click_ms` and `8px` returns `Some`; slow second click returns `None`.
- [ ] **Step 2: Run tests to verify failure**
  - Run: `cargo test --manifest-path rust/Cargo.toml --lib selection`
  - Expected: compile error / missing module.
- [ ] **Step 3: Implement `rust/src/selection.rs`**
  - `LowLevelMouseProc` must do **zero** blocking work, locks, or Win32 window queries: only `try_send` `(is_down, x, y, now_ms)` to a bounded `std::sync::mpsc::sync_channel` and return `CallNextHookEx` immediately.
  - Worker thread checks `WindowFromPoint` against `ignore_pid`, enforces single-flight `AtomicBool` (`in_flight`), sleeps `75 ms`, checks stale `seq`, resolves foreground process name via `QueryFullProcessImageNameW`.
  - **If `is_gecko_browser(proc_name)`:** skip UIA completely and go directly to safe clipboard copy/restore.
  - **Otherwise:** single bounded UIA lookup (`FromPoint` -> max 20 ancestors -> `FocusedElement`, **zero** `FindAll(TreeScope.Descendants)`), falling back to safe clipboard copy/restore if empty.
  - Safe clipboard restore: register formats `CanIncludeInClipboardHistory`, `CanUploadToCloudClipboard`, and `ExcludeClipboardContentFromMonitorProcessing`; on restore write previous `CF_UNICODETEXT` (or clear if empty) plus `DWORD 0` for the history/cloud formats and empty `ExcludeClipboardContentFromMonitorProcessing`. Handle UIPI `SendInput` failure silently after the 120 ms sequence poll.
- [ ] **Step 4: Run tests to verify pass**
  - Run: `cargo test --manifest-path rust/Cargo.toml --lib selection`
  - Expected: `PASS` (4 tests).
- [ ] **Step 5: Commit**
  - `git add rust/src/lib.rs rust/src/selection.rs`
  - `git commit -m "feat(rust): add non-blocking WH_MOUSE_LL watcher with Gecko UIA bypass"`

---

### Task 8: Win32 Layered Windows, Touch/Mouse State Machine, Tray Menu, Main Loop, and Release Verification

**Files:**
- Create: `rust/src/input.rs` (pure mouse/touch gesture & capture state machine, unit-testable without HWND)
- Create: `rust/src/win32_window.rs`
- Create: `rust/src/tray.rs`
- Modify: `rust/src/main.rs`
- Modify: `rust/src/lib.rs` (export `pub mod input;`)

**Interfaces:**
- Consumes: `settings`, `single_instance`, `dictionary`, `render3d`, `mobs`, `character`, `card`, `menu`, `selection`, `text_dwrite`.
- Produces:
  - `input::InputState`:
    - `on_mouse_down(&mut self, x: i32, y: i32) -> bool` (returns `true` to call `SetCapture`)
    - `on_mouse_move(&mut self, x: i32, y: i32) -> DragUpdate`
    - `on_mouse_up(&mut self) -> DragEnd`
    - `on_mouse_capture_changed(&mut self) -> DragEnd`
    - `on_pointer_down(&mut self, pointer_id: u32, x: i32, y: i32)` (tracks implicit capture per `pointer_id`)
    - `on_pointer_update(&mut self, pointer_id: u32, x: i32, y: i32) -> DragUpdate`
    - `on_pointer_up(&mut self, pointer_id: u32) -> DragEnd`
    - `on_pointer_capture_changed(&mut self, pointer_id: u32) -> DragEnd`
  - Complete standalone executable at `rust/target/release/oz-complex-word-translator.exe` (or `oz.exe`).

- [ ] **Step 1: Write failing unit tests in `rust/src/input.rs`**
  - `mouse_drag_threshold_6px`: move `< 6px` -> `Pet` on up; move `>= 6px` -> `StartDrag` / `Dragging` / `Release { vx, vy }`.
  - `touch_drag_threshold_12px_ignores_secondary_pointer`: move `8px` -> `Pet` on up; secondary `pointer_id` ignored while primary active; `on_pointer_capture_changed` aborts drag cleanly without triggering `Pet`.
  - `mouse_capture_changed_aborts_without_pet`: `on_mouse_capture_changed` clears active press/drag and returns `DragEnd::Cancelled`.
- [ ] **Step 2: Run tests to verify failure**
  - Run: `cargo test --manifest-path rust/Cargo.toml --lib input`
  - Expected: compile error / missing module.
- [ ] **Step 3: Implement `input.rs`, `win32_window.rs`, `tray.rs`, and `main.rs`**
  - `win32_window.rs`:
    - `SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)`.
    - Helper `update_layered(hwnd, x, y, w, h, bgra)` calling `UpdateLayeredWindow` with `pptDst` (atomic move + bitmap update; never call `SetWindowPos` to move `oz_win`).
    - Return `MA_NOACTIVATE` from `WM_MOUSEACTIVATE`.
    - Return `0` from handled `WM_POINTERDOWN`, `WM_POINTERUPDATE`, `WM_POINTERUP`, `WM_POINTERCAPTURECHANGED` to suppress synthetic mouse promotion (preventing double events); **never** call `SetCapture` for touch.
    - Call `SetCapture` / `ReleaseCapture` only for mouse drags, and handle `WM_CAPTURECHANGED`.
    - Refresh primary monitor work area + DPI scale on `WM_DISPLAYCHANGE`.
  - `tray.rs`:
    - `Shell_NotifyIconW` with embedded `assets/trayWin.png` icon, tooltip `"Oz Complex Word Translator"`.
    - Native popup menu matching v1.0.0: `Wake up`/`Go to sleep`, `Dance`, `Wave`, separator, `Wanders around`, `Auto-explain highlighted text`, `Mob` (`Bee`, `Axolotl`, `Raven`), `Text box` (`Auto (Side box for Raven)`, `Side text box -> Oz Scroll`, `Speech Bubble`), `Size` (`Small`, `Medium`, `Large`), `Sleep when idle` (`Never`, `After 2 min`, `After 5 min`, `After 15 min`), `Open at login`, separator, `Quit Oz`.
  - `main.rs`:
    - Acquire `Local\OzComplexWordTranslatorMutex` (exit silently if already running).
    - Load `settings.json`, spawn dictionary lookup worker thread, start `selection::start_selection_watcher`.
    - Create `card_win` (hidden initially), `oz_win` (strictly above `card_win` via `SetWindowPos` Z-order only when showing card), and `menu_win` (hidden initially).
    - Drive loop with adaptive timer (`character.target_fps()`: `60`/`30`/`15`), ambient `GetCursorPos` gaze polling (~25 Hz, 5s auto-expiry), `alpha=1` touch hit-pad ellipse over Oz's body/wingspan, emote glyph overlay via `text_dwrite::draw_emote_glyph`, and `card.render()` re-uploading only when dirty.
    - Handle `WM_LBUTTONUP` / `WM_RBUTTONUP` / touch long-press (~550 ms hold without moving `>= 12 px`) opening `menu_win` (`Switch mob`); clicking outside `menu_win` closes it.
- [ ] **Step 4: Run all unit tests**
  - Run: `cargo test --manifest-path rust/Cargo.toml --lib`
  - Expected: ALL unit tests `PASS`.
- [ ] **Step 5: Build release `.exe` and verify**
  - Run: `cargo build --manifest-path rust/Cargo.toml --release`
  - Expected: exits `0`, produces single `.exe` under `rust/target/release/` with embedded icon + `VERSIONINFO` (no `powershell.exe` spawned).
  - Run live smoke test (launch release `.exe` briefly, verify via `Get-Process` RAM/CPU and `Get-CimInstance` that zero `powershell.exe` children exist, verify `WindowFromPoint` passes through transparent corners and hits Oz center, then stop test process cleanly).
- [ ] **Step 6: Commit**
  - `git add rust/src/lib.rs rust/src/input.rs rust/src/win32_window.rs rust/src/tray.rs rust/src/main.rs`
  - `git commit -m "feat(rust): wire Win32 layered windows, touch input, tray menu, and main loop"`

---

## Self-Review Check

- **Spec coverage:** Every §2 goal (3 mobs, both card styles, tray menu, `settings.json`, auto-explain, mouse + touch, Zen bypass, single-instance, embedded assets, `VERSIONINFO`, no UPX, premultiplied BGRA, grayscale AA DirectWrite, atomic `pptDst`, implicit `WM_POINTER*` capture, non-blocking `WH_MOUSE_LL`, clipboard privacy/history flags) maps to Tasks 1–8.
- **Type consistency:** `Settings`, `MobKind`, `TextBoxStyle`, `DictEntry`, `LookupError`, `Surface`, `Mesh`, `Texture`, `Mat4`, `Vec3`, `Pose`, `Expression`, `Mob`, `Character`, `Emote`, `CardState`, `CardTheme`, `CardAction`, `SideAnchor`, `MenuState`, `SelectionEvent`, `InputState` match verbatim across every `Interfaces` block.
- **Review Focus pinned:** All 5 failure modes have explicit unit tests inside Tasks 1, 3, 6, 7, and 8.
