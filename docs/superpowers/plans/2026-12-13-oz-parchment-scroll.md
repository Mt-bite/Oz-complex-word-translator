# Oz Genshin-Style Parchment Scroll Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Redesign Oz's dictionary popup on branch `text-box` into an ornate Genshin-style parchment scroll banner for the Raven (`oz-bubble--scroll`), keeping Bee and Axolotl on the white comic speech bubble.

**Architecture:** Add `.oz-bubble--scroll` CSS styling and inline SVG ornaments (outer filigree wing + top/bottom centered gold diamond pins) inside `index.html` and `src/ui/DictionaryCard.js`. Add `setTheme(mobName)` and scroll-mode horizontal anchoring in `DictionaryCard.js`, wired from `src/main.js` on startup and mob switches.

**Tech Stack:** Vanilla ES Modules, HTML/CSS, Inline SVG, Vite, Electron.

**Spec:** `docs/superpowers/specs/2026-12-13-oz-parchment-scroll-design.md`

## Global Constraints

- Apply the ornate parchment scroll exclusively when the active mob is `raven`; Bee and Axolotl retain the existing `.oz-bubble` white comic speech bubble.
- No repeated headword header and no pronunciation/speaker helper.
- Clicking **`More »`** unfurls the parchment scroll downward while preserving the top and bottom gold borders and centered diamond ornaments (`« Less` collapses back).
- No changes to `electron/selection-helper.ps1`, `electron/selectionWatcher.js`, or `electron/dictionary.js`.
- Keep all styling razor-sharp across Windows DPI scales using CSS + inline SVG (no raster 9-slice PNGs).

## Review Focus

- **Left-edge screen flip (`oz-bubble--right`):** When Oz is near the left edge of the screen, the banner must flip to Oz's right and mirror the outer filigree wing onto the right side so it never overlaps Oz or clips off-screen.
- **Vertical unfurling near screen bottom:** When `More »` expands the parchment taller downward near the bottom of the screen, clamping to `window.innerHeight - MARGIN_PX` must keep the bottom gold border, diamond accent, and `« Less` button visible and clickable.
- **Mob switching while closed or open:** Switching between `bee` / `axolotl` and `raven` via tray or right-click menu must immediately update `card.setTheme(mobName)` without leaving stale `.oz-bubble--scroll` or `.oz-bubble--right` geometry.
- **Loading state width & symmetry:** In `.loading` (`"reading..."`), the scroll must stay compact without collapsing its gold top/bottom rules or misaligning the `×` button.
- **Strict text safety & pointer pass-through:** All dictionary strings must continue using `textContent` (never `innerHTML`), and hovering the filigree/scroll area must keep `card.isHovered === true` so `More »` and `×` stay clickable.

---

### Task 1: Ornate Parchment Scroll Styles & Inline SVG Frame

**Files:**
- Modify: `index.html:78-204`
- Modify: `src/ui/DictionaryCard.js:1-50`

**Interfaces:**
- Consumes: Existing `.oz-bubble`, `.oz-bubble__close`, `.oz-bubble__text`, `.oz-bubble__extra`, `.oz-bubble__footer`, `.oz-bubble__more`, `.oz-bubble__tail` structure in `index.html` and `DictionaryCard.js`.
- Produces: `.oz-bubble--scroll` styling (warm parchment gradient fading softly toward Oz's side, gold `#c9a861` top/bottom trim, centered `.oz-bubble__diamond--top` / `.oz-bubble__diamond--bottom` accents, `.oz-bubble__wing` SVG filigree on the outer edge, italicized serif `.oz-bubble__text`, scrollable unfurled `.oz-bubble__extra`, and flipped `.oz-bubble--scroll.oz-bubble--right` layout).

- [ ] **Step 1: Add `.oz-bubble--scroll` CSS rules in `index.html`**

Add scoped rules after line 203 of `index.html` for:
- `.oz-bubble--scroll`: `min-width: 240px; max-width: 390px; padding: 14px 30px 12px 24px; border-radius: 4px; background: linear-gradient(90deg, rgba(251, 244, 216, 0.96) 0%, rgba(246, 236, 198, 0.96) 68%, rgba(243, 229, 179, 0.88) 92%, rgba(243, 229, 179, 0) 100%); box-shadow: none; color: #2c241b;` (and mirrored gradient `270deg` when `.oz-bubble--scroll.oz-bubble--right` is active so the soft fade always faces Oz).
- Gold top/bottom borders via `::before` / `::after` (`height: 1.5px; background: linear-gradient(90deg, #b89446 0%, #e5cb85 65%, transparent 100%);` and `270deg` when `.oz-bubble--right`) so they stretch cleanly across any unfurled height.
- `.oz-bubble--scroll .oz-bubble__tail`: `display: none;` (only white bubble uses speech tail).
- `.oz-bubble--scroll .oz-bubble__text`: `font: italic 600 14.5px/1.48 Georgia, 'Times New Roman', serif; text-align: center;` (with left-aligned `.oz-bubble__list` inside `.oz-bubble__extra` when unfurled).
- `.oz-bubble--scroll .oz-bubble__extra`: `border-top: 1px solid rgba(180, 142, 72, 0.35); max-height: 220px; overflow-y: auto; scrollbar-width: thin;` so clicking `More »` smoothly unfurls the parchment taller downward inside the gold top/bottom rules.
- `.oz-bubble--scroll .oz-bubble__more`: `color: #8c6423; font-family: Georgia, 'Times New Roman', serif;`
- `.oz-bubble--scroll .oz-bubble__close`: `color: #8d7448; right: 16px;` (moving left when `.oz-bubble--right` so it stays inside the readable parchment area away from the faded edge).
- `.oz-bubble__wing`, `.oz-bubble__diamond--top`, `.oz-bubble__diamond--bottom`: `display: none;` by default; `display: block;` inside `.oz-bubble--scroll`, positioned on the outer edge (left by default, mirrored `scaleX(-1)` on the right when `.oz-bubble--right`).

- [ ] **Step 2: Add inline SVG filigree wing and diamond elements to `DictionaryCard` DOM template**

In `src/ui/DictionaryCard.js:18-29`, add inside `this.el.innerHTML`:
- `<svg class="oz-bubble__wing" viewBox="0 0 42 74" preserveAspectRatio="none" aria-hidden="true">...</svg>` with crisp gold curved filigree flourishes matching the outer left wing in `media_1797177706503_4d227e93.jpg`.
- `<svg class="oz-bubble__diamond oz-bubble__diamond--top" ...>` and `<svg class="oz-bubble__diamond oz-bubble__diamond--bottom" ...>` centered at `left: 50%` on the top and bottom borders.

- [ ] **Step 3: Verify Vite build**

Run: `npm run build`
Expected: Exit code `0`, `dist/` built cleanly with zero syntax/CSS errors.

---

### Task 2: Scroll Theme Switching & Horizontal Oz Anchoring

**Files:**
- Modify: `src/ui/DictionaryCard.js:1-164`
- Modify: `src/main.js:24-120`

**Interfaces:**
- Consumes: `DictionaryCard` DOM and `.oz-bubble--scroll` CSS from Task 1; `character.mob.joints.head` / `character.mob.halfWidth` and `settings.mob` in `src/main.js`.
- Produces: `card.setTheme(mobName)` and `card.anchorTo(ozX, ozY)` supporting both comic-bubble anchoring (`bee` / `axolotl`) and side-by-side scroll anchoring (`raven`).

- [ ] **Step 1: Add `setTheme(mobName)` and scroll anchoring to `DictionaryCard` in `src/ui/DictionaryCard.js`**

- Store `this.theme = 'bee';` in constructor.
- Add `setTheme(mobName)`: sets `this.theme = mobName === 'raven' ? 'scroll' : 'bubble';` and toggles `this.el.classList.toggle('oz-bubble--scroll', this.theme === 'scroll')`.
- In `anchorTo(ozX, ozY)`:
  - If `this.theme === 'scroll'`:
    - `const gap = 8;` (slight overlap/flush perch beside Oz so Oz sits right against the faded scroll edge).
    - `const placeRight = ozX - w - gap < MARGIN_PX;`
    - Toggle `.oz-bubble--right` on `this.el`.
    - `const rawX = placeRight ? ozX + gap : ozX - w - gap;`
    - `const rawY = ozY - h * 0.42;` (vertically centered near Oz's chest/head when compact, shifting up smoothly via `Math.min(rawY, vh - h - MARGIN_PX)` when `More »` unfurls downward!).
    - Clamp `x` and `y` within `[MARGIN_PX, vw - w - MARGIN_PX]` and `[MARGIN_PX, vh - h - MARGIN_PX]`.
  - Else: keep existing comic-bubble above-left / above-right anchoring (`TAIL_OFFSET_X = 16`, `TAIL_OFFSET_Y = 18`).

- [ ] **Step 2: Wire `card.setTheme(...)` and Oz body/head anchor in `src/main.js`**

- Call `card.setTheme(mobName);` right after `card` is created in `src/main.js` and inside `applyMob(name)`.
- Keep projecting `headScreenPos()` in `loop` and `onDictionary` so `anchorTo(pos.x, pos.y)` tracks Oz smoothly as Oz flies to the word or unfurls `More »`.

- [ ] **Step 3: Build and smoke-test in Electron + DOM verification**

Run:
1. `npm run build` -> Expected: `✓ 39 modules transformed`, exit code `0`.
2. Automated DOM + Electron smoke test (`node scripts/launch.mjs` for 3s with `BypassSandbox: true`) -> Expected: `alive=True`, zero stderr errors, and verify `DictionaryCard` toggles `.oz-bubble--scroll` for `'raven'` vs removes it for `'bee'`.

- [ ] **Step 4: Commit changes on `text-box`**

```bash
git add docs/superpowers/specs/2026-12-13-oz-parchment-scroll-design.md docs/superpowers/plans/2026-12-13-oz-parchment-scroll.md index.html src/ui/DictionaryCard.js src/main.js
git commit -m "feat: style Oz Raven dictionary popup as Genshin parchment scroll"
```
