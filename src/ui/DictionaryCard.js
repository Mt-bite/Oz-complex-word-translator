const MARGIN_PX = 10;
const TAIL_OFFSET_X = 16;
const TAIL_OFFSET_Y = 18;
const SCROLL_GAP_PX = 8;
const SCROLL_WING_PAD_PX = 28;
const SCROLL_ANCHOR_Y = 0.42;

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
      <div class="oz-bubble__wing" aria-hidden="true">
        <svg class="oz-bubble__wing-cap oz-bubble__wing-cap--top" viewBox="0 0 28 20">
          <path d="M28,6.75 C21,6.75 16,2 11,3 C7,3.8 6,8 10,9.5 C13,10.5 14.5,7.5 12,6.5" fill="none" stroke="#c9a861" stroke-width="1.5" stroke-linecap="round"/>
          <path d="M27,5.5 C21,5.5 16.5,2.5 12,3.5" fill="none" stroke="#f5e4aa" stroke-width="0.9" stroke-linecap="round"/>
          <path d="M24.25,20 C24.25,13 20,9.5 13,11.5 C9,12.6 5.5,14.5 2.5,14.5 C6,15 10.5,14.5 15,15.5 C19.5,16.5 22.5,17.5 24.25,20 Z" fill="#f5e4aa" fill-opacity="0.35" stroke="#c9a861" stroke-width="1.2" stroke-linejoin="round"/>
          <circle cx="24.25" cy="6.75" r="2" fill="#e5cb85" stroke="#a68136" stroke-width="0.9"/>
        </svg>
        <svg class="oz-bubble__wing-crest" viewBox="0 0 16 14">
          <path d="M1,7 L8.5,3 L14.25,7 L8.5,11 Z" fill="#f5e4aa" stroke="#c9a861" stroke-width="1.1" stroke-linejoin="round"/>
          <path d="M5,7 L8.5,5 L12,7 L8.5,9 Z" fill="#c9a861"/>
        </svg>
        <svg class="oz-bubble__wing-cap oz-bubble__wing-cap--bottom" viewBox="0 0 28 20">
          <path d="M28,6.75 C21,6.75 16,2 11,3 C7,3.8 6,8 10,9.5 C13,10.5 14.5,7.5 12,6.5" fill="none" stroke="#c9a861" stroke-width="1.5" stroke-linecap="round"/>
          <path d="M27,5.5 C21,5.5 16.5,2.5 12,3.5" fill="none" stroke="#f5e4aa" stroke-width="0.9" stroke-linecap="round"/>
          <path d="M24.25,20 C24.25,13 20,9.5 13,11.5 C9,12.6 5.5,14.5 2.5,14.5 C6,15 10.5,14.5 15,15.5 C19.5,16.5 22.5,17.5 24.25,20 Z" fill="#f5e4aa" fill-opacity="0.35" stroke="#c9a861" stroke-width="1.2" stroke-linejoin="round"/>
          <circle cx="24.25" cy="6.75" r="2" fill="#e5cb85" stroke="#a68136" stroke-width="0.9"/>
        </svg>
      </div>
      <svg class="oz-bubble__diamond oz-bubble__diamond--top" viewBox="0 0 12 12" aria-hidden="true"><polygon points="6,0 12,6 6,12 0,6" fill="#e5cb85" stroke="#a68136" stroke-width="1"/></svg>
      <svg class="oz-bubble__diamond oz-bubble__diamond--bottom" viewBox="0 0 12 12" aria-hidden="true"><polygon points="6,0 12,6 6,12 0,6" fill="#e5cb85" stroke="#a68136" stroke-width="1"/></svg>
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
      placeRight = ozX - w - SCROLL_GAP_PX < SCROLL_WING_PAD_PX;
      rawX = placeRight ? ozX + SCROLL_GAP_PX : ozX - w - SCROLL_GAP_PX;
      rawY = ozY - h * SCROLL_ANCHOR_Y;
      minX = placeRight ? MARGIN_PX : SCROLL_WING_PAD_PX;
      maxX = vw - w - (placeRight ? SCROLL_WING_PAD_PX : MARGIN_PX);
    } else {
      placeRight = ozX - w - TAIL_OFFSET_X < MARGIN_PX;
      rawX = placeRight ? ozX + TAIL_OFFSET_X : ozX - w - TAIL_OFFSET_X;
      rawY = ozY - h - TAIL_OFFSET_Y;
      minX = MARGIN_PX;
      maxX = vw - w - MARGIN_PX;
    }

    this.el.classList.toggle('oz-bubble--right', placeRight);
    const x = Math.max(minX, Math.min(rawX, maxX));
    const y = Math.max(MARGIN_PX, Math.min(rawY, vh - h - MARGIN_PX));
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
