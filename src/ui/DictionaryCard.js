import bannerClean from '../../assets/ui/oz-banner-clean.png?inline';
import bannerTop from '../../assets/ui/oz-banner-top.png?inline';
import bannerMid from '../../assets/ui/oz-banner-mid.png?inline';
import bannerBot from '../../assets/ui/oz-banner-bot.png?inline';
import bannerMedallion from '../../assets/ui/oz-banner-medallion.png?inline';
import bannerFeather from '../../assets/ui/oz-banner-feather.png?inline';

const MARGIN_PX = 10;
const TAIL_OFFSET_X = 16;
const TAIL_OFFSET_Y = 18;
const SCROLL_GAP_PX = -28;
const SCROLL_PAD_X = 8;
const SCROLL_PAD_TOP = 8;
const SCROLL_PAD_BOTTOM = 8;
const SCROLL_ANCHOR_Y = 0.55;
const SCROLL_UNFURL_THRESHOLD_PX = 154;

function loadSprite(src, onReady) {
  if (typeof Image === 'undefined') return null;
  const img = new Image();
  img.onload = onReady;
  img.src = src;
  return img;
}

/**
 * Floating speech bubble (or ornate parchment scroll for Oz/raven) anchored near the pet's head.
 * Shows "reading..." while fetching, then a concise primary definition without repeating the word
 * or pronunciation helpers, with an in-card "More »" toggle for additional senses.
 */
export class DictionaryCard {
  constructor({ parent = document.body, onClose = null } = {}) {
    this.onClose = onClose;
    this.theme = 'bubble';
    this.sideAnchor = null;
    this.isOpen = false;
    this.isHovered = false;
    this.expanded = false;
    this.entry = null;

    this.el = document.createElement('div');
    this.el.className = 'oz-bubble';
    this.el.innerHTML = `
      <div class="oz-scroll__frame" aria-hidden="true">
        <img class="oz-scroll__img oz-scroll__img--full" src="${bannerClean}" alt="" draggable="false" />
        <div class="oz-scroll__slices">
          <canvas class="oz-scroll__canvas"></canvas>
        </div>
      </div>
      <button type="button" class="oz-bubble__close" aria-label="Close">×</button>
      <p class="oz-bubble__text"></p>
      <div class="oz-bubble__extra"></div>
      <div class="oz-bubble__footer"></div>
      <svg class="oz-bubble__tail" viewBox="0 0 18 12" aria-hidden="true">
        <path d="M2,0 L16,12 L10,0 Z" fill="#ffffff"/>
      </svg>
    `;

    this.scrollCanvas = this.el.querySelector('.oz-scroll__canvas');
    const redraw = () => {
      if (this.el.classList.contains('oz-bubble--unfurled')) this.#drawScrollCanvas();
    };
    this.scrollSprites = {
      top: loadSprite(bannerTop, redraw),
      mid: loadSprite(bannerMid, redraw),
      bot: loadSprite(bannerBot, redraw),
      medallion: loadSprite(bannerMedallion, redraw),
      feather: loadSprite(bannerFeather, redraw),
    };
    if (typeof ResizeObserver !== 'undefined') {
      new ResizeObserver(redraw).observe(this.el);
    }

    this.closeBtn = this.el.querySelector('.oz-bubble__close');
    this.textEl = this.el.querySelector('.oz-bubble__text');
    this.extraEl = this.el.querySelector('.oz-bubble__extra');
    this.footerEl = this.el.querySelector('.oz-bubble__footer');

    this.closeBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      this.close();
    });
    this.el.addEventListener('pointerenter', (e) => {
      if (e.pointerType !== 'touch') this.isHovered = true;
    });
    this.el.addEventListener('pointerleave', () => {
      this.isHovered = false;
    });
    window.addEventListener('keydown', (e) => {
      if (e.key === 'Escape' && this.isOpen) this.close();
    });

    parent.appendChild(this.el);
  }

  contains(node) {
    return this.el.contains(node);
  }

  /** True when the pointer is over an interactive card control rather than decorative backdrop. */
  isInteractiveTarget(node) {
    return (
      this.closeBtn.contains(node) ||
      this.footerEl.contains(node) ||
      (this.expanded && this.extraEl.contains(node))
    );
  }

  /** Switches card theme between the ornate Oz scroll and white speech bubble. */
  setTheme(themeOrMob) {
    const next = themeOrMob === 'scroll' || themeOrMob === 'raven' ? 'scroll' : 'bubble';
    if (this.theme === next) return;
    this.theme = next;
    if (next !== 'scroll') this.sideAnchor = null;
    this.el.classList.toggle('oz-bubble--scroll', next === 'scroll');
    this.#syncScrollMode();
  }

  /** Sets the selected-text band `{ side: 'above' | 'below', top, bottom }` so the scroll never covers it. */
  setSideAnchor(anchor) {
    this.sideAnchor = anchor ?? null;
  }

  showLoading() {
    this.entry = null;
    this.expanded = false;
    this.el.classList.remove('oz-bubble--unfurled');
    this.el.classList.add('open', 'loading');
    this.extraEl.classList.remove('open');
    this.extraEl.replaceChildren();
    this.footerEl.replaceChildren();
    this.textEl.textContent = 'reading...';
    this.isOpen = true;
    this.#syncScrollMode();
  }

  showResult(entry) {
    this.entry = entry;
    this.expanded = false;
    this.el.classList.remove('loading', 'oz-bubble--unfurled');
    this.el.classList.add('open');
    this.extraEl.classList.remove('open');
    this.extraEl.replaceChildren();
    this.footerEl.replaceChildren();
    this.isOpen = true;

    if (!entry?.ok) {
      this.textEl.textContent =
        entry?.reason === 'offline'
          ? 'My lexicon cannot be reached right now.'
          : 'I found no entry for that word in my lexicon.';
      this.#syncScrollMode();
      return;
    }

    this.textEl.textContent = entry.primary.definition;
    if (entry.totalDefinitions > 1) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'oz-bubble__more';
      btn.textContent = 'More »';
      btn.addEventListener('click', (e) => {
        e.stopPropagation();
        this.#toggleMore(btn);
      });
      this.footerEl.appendChild(btn);
    }
    this.#syncScrollMode();
  }

  #toggleMore(btn) {
    this.expanded = !this.expanded;
    if (this.expanded && this.extraEl.childElementCount === 0 && this.entry?.meanings) {
      this.#renderExtra(this.entry.meanings);
    }
    this.extraEl.classList.toggle('open', this.expanded);
    btn.textContent = this.expanded ? '« Less' : 'More »';
    this.#syncScrollMode();
  }

  #syncScrollMode() {
    if (this.theme !== 'scroll') {
      this.el.classList.remove('oz-bubble--unfurled');
      return;
    }
    const check = () => {
      this.el.classList.remove('oz-bubble--unfurled');
      const unfurled = this.expanded || this.el.scrollHeight > SCROLL_UNFURL_THRESHOLD_PX;
      this.el.classList.toggle('oz-bubble--unfurled', unfurled);
      if (unfurled) this.#drawScrollCanvas();
    };
    check();
    if (typeof requestAnimationFrame === 'function') requestAnimationFrame(check);
  }

  #drawScrollCanvas() {
    if (!this.scrollCanvas || this.theme !== 'scroll') return;
    if (!this.el.classList.contains('oz-bubble--unfurled')) return;
    const { top, mid, bot, medallion, feather } = this.scrollSprites;
    if (!top?.complete || !mid?.complete || !bot?.complete || !medallion?.complete || !feather?.complete) return;

    const w = this.el.offsetWidth || 560;
    const h = this.el.offsetHeight || 148;
    const dpr = window.devicePixelRatio || 1;
    const cw = Math.max(1, Math.round(w * dpr));
    const ch = Math.max(1, Math.round(h * dpr));
    if (this.scrollCanvas.width !== cw || this.scrollCanvas.height !== ch) {
      this.scrollCanvas.width = cw;
      this.scrollCanvas.height = ch;
    }

    const ctx = this.scrollCanvas.getContext('2d');
    if (!ctx) return;
    ctx.clearRect(0, 0, cw, ch);
    ctx.imageSmoothingEnabled = true;

    const scale = w / 1024;
    const topPx = Math.round(134 * scale * dpr);
    const botPx = Math.round(69 * scale * dpr);
    const midPx = Math.max(0, ch - topPx - botPx);

    // Draw top/mid/bot onto exact adjacent integer device-pixel rectangles so semi-transparent fades never double-blend or gap.
    ctx.drawImage(top, 0, 0, top.width, top.height - 1, 0, 0, cw, topPx);
    if (midPx > 0) {
      ctx.drawImage(mid, 0, 4, mid.width, Math.max(1, mid.height - 8), 0, topPx, cw, midPx);
    }
    ctx.drawImage(bot, 0, 1, bot.width, bot.height - 1, 0, topPx + midPx, cw, ch - (topPx + midPx));

    const pxScale = scale * dpr;
    ctx.drawImage(
      medallion,
      700 * pxScale,
      ch - (270 - 116) * pxScale,
      medallion.width * pxScale,
      medallion.height * pxScale,
    );
    ctx.drawImage(
      feather,
      856 * pxScale,
      ch - (270 - 117) * pxScale,
      feather.width * pxScale,
      feather.height * pxScale,
    );
  }

  #renderExtra(meanings) {
    const frag = document.createDocumentFragment();
    for (const m of meanings) {
      if (m.partOfSpeech) {
        const pos = document.createElement('div');
        pos.className = 'oz-bubble__pos';
        pos.textContent = m.partOfSpeech;
        frag.appendChild(pos);
      }
      const ol = document.createElement('ol');
      ol.className = 'oz-bubble__list';
      for (const d of m.definitions) {
        const li = document.createElement('li');
        li.textContent = d.definition;
        if (d.example) {
          const ex = document.createElement('span');
          ex.className = 'oz-bubble__example';
          ex.textContent = `"${d.example}"`;
          li.appendChild(ex);
        }
        ol.appendChild(li);
      }
      frag.appendChild(ol);
    }
    this.extraEl.replaceChildren(frag);
  }

  /** Anchors the bubble above-left/right (or beside Oz in scroll mode) in CSS pixels. */
  anchorTo(ozX, ozY) {
    if (!this.isOpen) return;
    const w = this.el.offsetWidth;
    const h = this.el.offsetHeight;
    const vw = window.innerWidth;
    const vh = window.innerHeight;

    let placeRight;
    let rawX;
    let rawY;
    let minX;
    let maxX;

    if (this.theme === 'scroll') {
      placeRight = ozX - w - SCROLL_GAP_PX < SCROLL_PAD_X;
      rawX = placeRight ? ozX + SCROLL_GAP_PX : ozX - w - SCROLL_GAP_PX;
      rawY = ozY - h * SCROLL_ANCHOR_Y;
      minX = SCROLL_PAD_X;
      maxX = vw - w - SCROLL_PAD_X;
    } else {
      placeRight = ozX - w - TAIL_OFFSET_X < MARGIN_PX;
      rawX = placeRight ? ozX + TAIL_OFFSET_X : ozX - w - TAIL_OFFSET_X;
      rawY = ozY - h - TAIL_OFFSET_Y;
      minX = MARGIN_PX;
      maxX = vw - w - MARGIN_PX;
    }

    let minY = this.theme === 'scroll' ? SCROLL_PAD_TOP : MARGIN_PX;
    let maxY = vh - h - (this.theme === 'scroll' ? SCROLL_PAD_BOTTOM : MARGIN_PX);
    if (this.theme === 'scroll' && this.sideAnchor) {
      if (this.sideAnchor.side === 'below' && ozY >= this.sideAnchor.bottom) {
        minY = Math.max(minY, Math.min(maxY, this.sideAnchor.bottom + 10));
      } else if (this.sideAnchor.side === 'above' && ozY <= this.sideAnchor.top) {
        maxY = Math.min(maxY, Math.max(minY, this.sideAnchor.top - h - 10));
      }
    }
    this.el.classList.toggle('oz-bubble--right', placeRight);
    const x = Math.max(minX, Math.min(rawX, maxX));
    const y = Math.max(minY, Math.min(rawY, maxY));
    this.el.style.left = `${Math.round(x)}px`;
    this.el.style.top = `${Math.round(y)}px`;
  }

  close() {
    if (!this.isOpen) return;
    this.isOpen = false;
    this.isHovered = false;
    this.expanded = false;
    this.sideAnchor = null;
    this.el.classList.remove('open', 'loading', 'oz-bubble--right', 'oz-bubble--unfurled');
    this.extraEl.classList.remove('open');
    this.onClose?.();
  }
}
