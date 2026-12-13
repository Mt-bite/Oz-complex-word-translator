# Oz Genshin-Style Parchment Scroll Text Box — Design Spec

**Date:** 2026-12-13  
**Branch:** `text-box`  
**Files:** `index.html`, `src/ui/DictionaryCard.js`, `src/main.js`

---

## 1. Intent & Why

Style the **Raven ("Oz")** dictionary popup to match the ornate Genshin-style dialogue banner from the user's reference: a warm ivory-gold parchment ribbon with delicate gold filigree flourishes and center diamond accents, italicized serif dialogue text, and Oz perched beside the open edge. Bee and Axolotl keep the existing white comic speech bubble.

## 2. Goals & Non-Goals

* **Goals:**
  * Render an ornate parchment banner exclusively when the active mob is `raven` (`oz-bubble--scroll`), keeping Bee/Axolotl on the white comic bubble.
  * Match the reference visual language: warm cream-to-gold gradient fading softly on the Oz side, crisp metallic-gold top/bottom trim with centered diamond ornaments, ornate SVG filigree flourish on the outer wing, and italicized serif primary text.
  * Position the banner horizontally beside Oz's body/head (defaulting to Oz's left so Oz overlaps/perches on the right edge, flipping to Oz's right near the left screen edge).
  * When **`More »`** is clicked, **unfurl the parchment scroll taller downward** inside the same ornate gold top/bottom frame (`« Less` collapses it back).
* **Non-Goals:**
  * No change to Windows UIA selection detection (`electron/selection-helper.ps1`) or dictionary lookup (`electron/dictionary.js`).
  * No repeated headword header and no pronunciation/speaker icon.

## 3. Approach

* **Chosen: Inline SVG Filigree + CSS Parchment Gradient**
  * Vector SVG ornaments (outer filigree wing, top/bottom diamond pins) paired with CSS gradients and borders stay razor-sharp across Windows DPI scales and let the scroll unfurl smoothly to any height without distorting graphics.
* **Rejected: 9-slice Raster PNG Frame**
  * Distorts centered top/bottom diamond accents when width/height change dynamically and adds unnecessary binary asset maintenance.

## 4. Layout & Behavior

1. **Compact State (`"reading..."` / Primary Definition):**
   * Wide horizontal parchment ribbon (`min-width: 240px`, `max-width: 390px`) extending to the left of Oz (with subtle soft edge fade on the Oz side so the 3D Raven sits right against the banner).
   * Centered or comfortably padded italicized serif definition (`Georgia, 'Times New Roman', serif`, dark warm charcoal `#2c241b`), subtle `×` close button in the upper-right, and `More »` link in the lower-right when extra senses exist.
2. **Unfurled State (`More »` clicked):**
   * The parchment scroll expands downward smoothly (`max-height` scrollable extra senses area) while preserving the top and bottom gold rules, centered diamond ornaments, and outer filigree wing.
3. **Anchoring (`DictionaryCard.anchorTo`):**
   * Passes `{ x, y, mobName }` (or `card.setTheme(mobName)` on mob switch).
   * For `raven`: anchors vertically centered around Oz's chest/head level and horizontally beside Oz (with a small overlap/gap that keeps Oz visible and unobscured), flipping to the right of Oz if too close to the left screen edge, and always clamped within `window.innerWidth x window.innerHeight`.
