const MARGIN_PX = 10;
const TAIL_OFFSET_X = 16;
const TAIL_OFFSET_Y = 18;
const SCROLL_GAP_PX = 14;
const SCROLL_PAD_X = 14;
const SCROLL_PAD_TOP = 20;
const SCROLL_ANCHOR_Y = 0.45;

const CORNER_SVG = (pos) => `
  <svg class="oz-scroll__corner oz-scroll__corner--${pos}" viewBox="0 0 24 24" aria-hidden="true">
    <path d="M19,8 A11,11 0 0 1 8,19 L8,22.2 A14.2,14.2 0 0 0 22.2,8 Z" fill="#dfc484" stroke="#8f6e38" stroke-width="1" stroke-linejoin="round"/>
    <path d="M19,10.5 A8.5,8.5 0 0 1 10.5,19" fill="none" stroke="#f5e5ba" stroke-width="1"/>
    <path d="M4.5,0.5 L6.3,4.2 L10,5.5 L6.3,6.8 L4.5,10.5 L2.7,6.8 L-0.5,5.5 L2.7,4.2 Z" transform="translate(1 0.5) scale(0.9)" fill="#e8cf94" stroke="#8c6b36" stroke-width="1" stroke-linejoin="round"/>
    <circle cx="5.2" cy="5.5" r="1.1" fill="#fbf2d6"/>
  </svg>
`;

/**
 * Floating speech bubble (or ornate parchment scroll for Oz/raven) anchored near the pet's head.
 * Shows "reading..." while fetching, then a concise primary definition without repeating the word
 * or pronunciation helpers, with an in-card "More »" toggle for additional senses.
 */
export class DictionaryCard {
  constructor({ parent = document.body, onClose = null } = {}) {
    this.onClose = onClose;
    this.theme = 'bubble';
    this.isOpen = false;
    this.isHovered = false;
    this.expanded = false;
    this.entry = null;

    this.el = document.createElement('div');
    this.el.className = 'oz-bubble';
    this.el.innerHTML = `
      <div class="oz-scroll__bg" aria-hidden="true">
        <svg class="oz-scroll__watermark" viewBox="0 0 140 100" preserveAspectRatio="xMaxYMid slice">
          <path d="M98,10 Q102,42 134,50 Q102,58 98,90 Q94,58 62,50 Q94,42 98,10 Z" fill="none" stroke="#c5ab76" stroke-width="3.5"/>
          <path d="M98,25 Q100,45 120,50 Q100,55 98,75 Q96,55 76,50 Q96,45 98,25 Z" fill="#c5ab76" opacity="0.28"/>
          <path d="M22,4 C44,18 62,30 78,24 C86,21 90,12 82,8 C74,4 66,14 72,22" fill="none" stroke="#c5ab76" stroke-width="2.5"/>
          <path d="M22,96 C44,82 62,70 78,76 C86,79 90,88 82,92 C74,96 66,86 72,78" fill="none" stroke="#c5ab76" stroke-width="2.5"/>
          <circle cx="98" cy="50" r="6" fill="none" stroke="#c5ab76" stroke-width="2"/>
          <circle cx="52" cy="50" r="14" fill="none" stroke="#c5ab76" stroke-width="2" opacity="0.55"/>
        </svg>
      </div>
      <div class="oz-scroll__edges" aria-hidden="true">
        <span class="oz-scroll__gold oz-scroll__gold--top"></span>
        <span class="oz-scroll__gold oz-scroll__gold--bottom"></span>
        <span class="oz-scroll__gold oz-scroll__gold--left"></span>
        <span class="oz-scroll__gold oz-scroll__gold--right"></span>
        <span class="oz-scroll__purple oz-scroll__purple--top"></span>
        <span class="oz-scroll__purple oz-scroll__purple--bottom"></span>
        <span class="oz-scroll__purple oz-scroll__purple--left"></span>
        <span class="oz-scroll__purple oz-scroll__purple--right"></span>
      </div>
      ${CORNER_SVG('tl')}${CORNER_SVG('tr')}${CORNER_SVG('bl')}${CORNER_SVG('br')}
      <div class="oz-scroll__badge" aria-hidden="true">
        <svg class="oz-scroll__badge-svg" viewBox="0 0 118 26" preserveAspectRatio="none">
          <defs>
            <linearGradient id="ozBadgeFill" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stop-color="#765cb2" stop-opacity="0.9"/>
              <stop offset="50%" stop-color="#5a4291" stop-opacity="0.88"/>
              <stop offset="100%" stop-color="#453073" stop-opacity="0.92"/>
            </linearGradient>
          </defs>
          <polygon points="12,1 106,1 117,13 106,25 12,25 1,13" fill="url(#ozBadgeFill)" stroke="#8b6b35" stroke-width="1.5"/>
          <polygon points="13,3 105,3 113,12 5,12" fill="rgba(255,255,255,0.18)"/>
          <polygon points="13,2.8 105,2.8 114.6,13 105,23.2 13,23.2 3.4,13" fill="none" stroke="#e5ca8c" stroke-width="1.4"/>
          <polygon points="15,13 18.5,9.5 22,13 18.5,16.5" fill="none" stroke="#e5ca8c" stroke-width="1.2"/>
          <polygon points="96,13 99.5,9.5 103,13 99.5,16.5" fill="none" stroke="#e5ca8c" stroke-width="1.2"/>
        </svg>
        <span class="oz-scroll__badge-label">Oz</span>
      </div>
      <button type="button" class="oz-bubble__close" aria-label="Close">×</button>
      <p class="oz-bubble__text"></p>
      <div class="oz-bubble__extra"></div>
      <div class="oz-bubble__footer"></div>
      <svg class="oz-bubble__tail" viewBox="0 0 18 12" aria-hidden="true">
        <path d="M2,0 L16,12 L10,0 Z" fill="#ffffff"/>
      </svg>
    `;

    this.closeBtn = this.el.querySelector('.oz-bubble__close');
    this.textEl = this.el.querySelector('.oz-bubble__text');
    this.extraEl = this.el.querySelector('.oz-bubble__extra');
    this.footerEl = this.el.querySelector('.oz-bubble__footer');

    this.closeBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      this.close();
    });
    this.el.addEventListener('pointerenter', () => {
      this.isHovered = true;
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

  /** Switches card theme: ornate parchment scroll for raven (Oz), comic bubble otherwise. */
  setTheme(mobName) {
    this.theme = mobName === 'raven' ? 'scroll' : 'bubble';
    this.el.classList.toggle('oz-bubble--scroll', this.theme === 'scroll');
  }

  showLoading() {
    this.entry = null;
    this.expanded = false;
    this.el.classList.add('open', 'loading');
    this.extraEl.classList.remove('open');
    this.extraEl.replaceChildren();
    this.footerEl.replaceChildren();
    this.textEl.textContent = 'reading...';
    this.isOpen = true;
  }

  showResult(entry) {
    this.entry = entry;
    this.expanded = false;
    this.el.classList.remove('loading');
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
  }

  #toggleMore(btn) {
    this.expanded = !this.expanded;
    if (this.expanded && this.extraEl.childElementCount === 0 && this.entry?.meanings) {
      this.#renderExtra(this.entry.meanings);
    }
    this.extraEl.classList.toggle('open', this.expanded);
    btn.textContent = this.expanded ? '« Less' : 'More »';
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

    const minY = this.theme === 'scroll' ? SCROLL_PAD_TOP : MARGIN_PX;
    const maxY = vh - h - (this.theme === 'scroll' ? SCROLL_PAD_X : MARGIN_PX);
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
    this.el.classList.remove('open', 'loading', 'oz-bubble--right');
    this.extraEl.classList.remove('open');
    this.onClose?.();
  }
}
