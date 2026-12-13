# Oz Dictionary Companion — Design Spec

**Date:** 2026-12-13  
**Project:** `c:\Users\Mono\Documents\Product\Oz` (Windows Electron + Three.js desktop pet)

---

## 1. Intent & Why

Turn the **Minecraft Dungeons Raven ("Oz")** into a passive reading companion on Windows. Whenever the user highlights a complex word anywhere on screen, Oz detects the selection automatically, flies near the word, and displays a concise dictionary card — modeled after the Google Dictionary popup, without pronunciation/audio helpers, and with in-card expansion for extra definitions.

## 2. Goals, Non-Goals, and Anti-Goals

* **Goals:**
  * Trigger automatically on mouse highlight (drag-select or double-click) with **zero keyboard shortcuts**.
  * Look up definitions from a **real dictionary API** (`dictionaryapi.dev`) with local caching — **no LLM**.
  * Display a clean, compact definition card anchored near the highlighted word / cursor, with an in-card **`More »`** toggle to reveal additional parts of speech / senses and a close button (`×` / `Esc` / click away).
  * Have the Raven (`Oz`) react visually (fly near the target area, curious/attentive pose, return cleanly when closed).
* **Non-Goals:**
  * No pronunciation audio button, IPA phonetics, or text-to-speech.
  * No full-sentence/paragraph translation or AI explanations.
  * No macOS/Linux selection daemon work in this iteration.
* **Anti-Goals:**
  * Never simulate `Ctrl+C` (which breaks terminals with `SIGINT` and overwrites clipboard history).
  * Never steal window focus from the app the user is reading in (`focusable: false`, `showInactive()`).
  * Never pop up on empty/long selections (e.g., whole paragraphs, code blocks, or drags inside Oz's own window).

## 3. Constraints

* **Windows UI Automation:** Passive selection reading depends on the active app exposing `TextPattern.GetSelection()` via Windows UI Automation (`UIAutomationClient`). Edge, Word, Notepad, and standard Windows controls support this; some Electron/custom-rendered windows may not expose `TextPattern` unless accessibility is active.
* **CSP & Network:** `index.html` keeps strict CSP (`connect-src 'self' ...`), so dictionary HTTP requests happen in Electron's main process (`electron/main.js`) and return structured entries over IPC.
* **Click-through Overlay:** `PointerDirector` toggles `setIgnoreMouseEvents` and `window:expand`, so the overlay must stay click-through everywhere except over the pet and the open dictionary card.

## 4. Approaches Considered

1. **Passive Windows UI Automation (`TextPattern.GetSelection()`) on mouse-up *(Chosen)***
   * A persistent lightweight helper (PowerShell + `UIAutomationClient` + low-level mouse hook `WH_MOUSE_LL`) fires on mouse-up after a drag or double-click, reads `AutomationElement.FocusedElement` (or element under cursor) `TextPattern.GetSelection()`, and emits `{ text, x, y, rect }` if valid.
   * *Trade-off:* Zero shortcuts, zero clipboard interference, zero terminal `SIGINT` risk; limited to apps that expose UIA `TextPattern`.
2. **UI Automation + Silent `Ctrl+C` Clipboard Fallback**
   * *Rejected:* Synthetic `Ctrl+C` on mouse release risks sending `SIGINT` in terminals and mutating clipboard history.
3. **Browser Extension + UI Automation**
   * *Rejected for now:* Adds extension installation overhead, though it remains a clean future add-on if Chrome needs extra coverage.

## 5. Architecture & Behavior

### A. Selection Watcher (`electron/selectionWatcher.js` + `electron/selection-helper.ps1`)
* Spawns a single long-lived PowerShell/C# helper (`WH_MOUSE_LL` hook on a message loop) that detects `WM_LBUTTONUP` when either:
  * Cursor moved beyond drag threshold (`>= 6px`) between `LBUTTONDOWN` and `LBUTTONUP`, or
  * A double-click occurred (`<= GetDoubleClickTime()`).
* Ignores clicks inside Oz's own `processId` or when paused/disabled in the tray menu.
* Reads `TextPattern.GetSelection()` from `FocusedElement` (falling back to `ElementFromPoint` if needed), plus the selection's bounding rectangle (`GetBoundingRectangles()`) or cursor coordinates.
* Filters candidate text before sending to main:
  * Trims punctuation (`.,;:!?"'()[]{}—`).
  * Accepts 1–2 word lookups (`<= 40` chars, letters/hyphens/apostrophes only, no URLs/paths/newlines).
  * Deduplicates identical back-to-back triggers within a short cooldown.

### B. Dictionary Lookup (`electron/dictionary.js`)
* Queries `https://api.dictionaryapi.dev/api/v2/entries/en/<word>` in Electron's main process (strips `phonetic`/`phonetics`/`audio`).
* Normalizes response into:
  * `word`: display headword
  * `primary`: `{ partOfSpeech, definition, example? }` (first clean definition)
  * `meanings`: array of `{ partOfSpeech, definitions: [{ definition, example? }] }` (capped sensibly, e.g., up to 3 senses per part of speech)
* Caches results in memory (plus optional small JSON cache in `userData`) so repeat lookups are instant; returns `{ ok: false, word }` cleanly when not found or offline.

### C. Oz Flight & Speech Bubble (`src/ui/DictionaryCard.js`, `src/interaction/PointerDirector.js`, `src/main.js`)
* **Trigger flow:** Main expands the transparent window (`expanded = true`), sends `dictionary:loading` / `dictionary:show` with `{ word, entry, anchor: { x, y, rect } }` to renderer.
* **Oz reaction:** `character.trigger('curious')` and `character.restLift` + `loco.walkTo(...)` fly Oz near the highlighted area so Oz hovers beside it and speaks.
* **Speech Bubble UI (matching the `gnani.dev` bee reel style):**
  * Clean rounded white speech bubble (`#fff`, soft shadow, crisp dark sans-serif text) with a pointed tail directed toward Oz's head.
  * Shows `"reading..."` briefly while fetching, then smoothly displays the definition.
  * **No repeated headword header** (the user already has the word highlighted on screen) and **no pronunciation/speaker helper**.
  * Subtle `×` close control in the top-right corner of the bubble.
  * **Footer:** `More »` link on the right; clicking it expands additional parts of speech & definitions inside the same scrollable bubble (`« Less` to collapse), keeping the bubble inside screen bounds and anchored to Oz.
  * **Dismissal:** `×` button, `Esc`, or clicking outside/opening a new selection closes the bubble and lets Oz glide back down (`restLift = 0`).
* **Tray toggle:** Add an `"Auto-explain highlighted text"` checkbox in the system tray menu (enabled by default).

## 6. Verification Plan
* Verify the PowerShell UIA helper compiles and captures selected text + bounding rect on Windows without touching the clipboard.
* Verify `dictionaryapi.dev` normalization omits all pronunciation/audio data and handles 404/offline gracefully.
* Verify `PointerDirector` keeps the card interactive (`setIgnoreMouseEvents(false)`) while clicking `More »` / `×`, and returns to click-through when dismissed.
