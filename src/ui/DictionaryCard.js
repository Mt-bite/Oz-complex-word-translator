const MARGIN_PX = 10;
const TAIL_OFFSET_X = 16;
const TAIL_OFFSET_Y = 18;

/**
 * Floating white comic speech bubble anchored near Oz's head.
 * Shows "reading..." while fetching, then a concise primary definition without repeating the word
 * or pronunciation helpers, with an in-card "More »" toggle for additional senses.
 */
export class DictionaryCard {
  constructor({ parent = document.body, onClose = null } = {}) {
    this.onClose = onClose;
    this.isOpen = false;
    this.isHovered = false;
    this.expanded = false;
    this.entry = null;

    this.el = document.createElement('div');
    this.el.className = 'oz-bubble';
    this.el.innerHTML = `
      <svg class="oz-bubble__wing" viewBox="0 0 36 80" preserveAspectRatio="none" aria-hidden="true">
        <path d="M36,7 C24,7 18,14 14,24 C10,33 5,37 2,40 C5,43 10,47 14,56 C18,66 24,73 36,73" fill="none" stroke="#c9a861" stroke-width="2" vector-effect="non-scaling-stroke"/>
        <path d="M35,10 C25,11 20,17 17,26 C14,34 10,38 6,40 C10,42 14,46 17,54 C20,63 25,69 35,70" fill="none" stroke="#f5e4aa" stroke-width="1.2" vector-effect="non-scaling-stroke"/>
        <path d="M31,7 L31,73" fill="none" stroke="#c9a861" stroke-width="1.4" stroke-opacity="0.75" vector-effect="non-scaling-stroke"/>
        <path d="M36,7 C30,3 22,2 18,6 C15,9 18,14 23,12 C26,11 25,7 22,7" fill="none" stroke="#c9a861" stroke-width="1.5" stroke-linecap="round" vector-effect="non-scaling-stroke"/>
        <path d="M34,6 C29,3.5 23,3.5 20,6" fill="none" stroke="#f5e4aa" stroke-width="0.9" stroke-linecap="round" vector-effect="non-scaling-stroke"/>
        <path d="M36,73 C30,77 22,78 18,74 C15,71 18,66 23,68 C26,69 25,73 22,73" fill="none" stroke="#c9a861" stroke-width="1.5" stroke-linecap="round" vector-effect="non-scaling-stroke"/>
        <path d="M34,74 C29,76.5 23,76.5 20,74" fill="none" stroke="#f5e4aa" stroke-width="0.9" stroke-linecap="round" vector-effect="non-scaling-stroke"/>
        <path d="M12,40 L18,35 L24,40 L18,45 Z" fill="#f5e4aa" stroke="#c9a861" stroke-width="1.1" vector-effect="non-scaling-stroke"/>
        <path d="M24,40 L31,40" fill="none" stroke="#f5e4aa" stroke-width="1" vector-effect="non-scaling-stroke"/>
      </svg>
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

  /** Anchors the bubble above-left (or above-right near the left edge) of Oz's head in CSS pixels. */
  anchorTo(ozX, ozY) {
    if (!this.isOpen) return;
    const w = this.el.offsetWidth;
    const h = this.el.offsetHeight;
    const vw = window.innerWidth;
    const vh = window.innerHeight;

    const placeRight = ozX - w - TAIL_OFFSET_X < MARGIN_PX;
    this.el.classList.toggle('oz-bubble--right', placeRight);

    const rawX = placeRight ? ozX + TAIL_OFFSET_X : ozX - w - TAIL_OFFSET_X;
    const rawY = ozY - h - TAIL_OFFSET_Y;

    const x = Math.max(MARGIN_PX, Math.min(rawX, vw - w - MARGIN_PX));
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
