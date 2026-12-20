import * as THREE from 'three';

const SLEEPING = new Set(['sleep', 'sleepy']);
const DRAG_THRESHOLD_PX = 6;
const TOUCH_DRAG_THRESHOLD_PX = 12;
const PET_WINDOW = 3;
const GAZE_DEPTH = 4;
const VELOCITY_WINDOW_MS = 80;
const AMBIENT_GAZE_MS = 5000;
const MAX_THROW = 14;
/** Release speed (world units/s, scale-relative) below which the pet just stays where you left it. */
const THROW_SPEED = 3.5;
const clamp = (x, a, b) => Math.min(b, Math.max(a, x));

export class PointerDirector {
  constructor({ character, screen, host, canvas, menu = null, card = null }) {
    this.character = character;
    this.screen = screen;
    this.host = host;
    this.menu = menu;
    this.card = card;
    this.pointer = null;
    this.pointerTarget = null;
    this.ambientCursor = null;
    this.over = false;
    this.press = null;
    this.drag = null;
    this.pets = [];
    this.attention = new THREE.Vector3();

    const target = canvas.ownerDocument;
    this.captureEl = target.body;
    target.addEventListener('pointermove', (e) => this.#move(e));
    target.addEventListener('pointerdown', (e) => this.#down(e));
    target.addEventListener('pointerup', (e) => this.#up(e));
    target.addEventListener('pointercancel', (e) => this.#up(e, true));
    target.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      if (this.menu?.isOpen || this.drag) return;
      const pointerType = e.pointerType || this.press?.pointerType;
      if (pointerType && pointerType !== 'mouse' && this.#hits(this.#world(e.clientX, e.clientY), true)) {
        this.press = null;
        this.menu?.open(e.clientX, e.clientY);
      }
    });
    target.addEventListener('mouseleave', () => (this.pointer = null));
    target.addEventListener('mouseout', (e) => {
      if (!e.relatedTarget && !this.drag) this.pointer = null;
    });
    window.addEventListener('blur', () => this.#up());
  }

  /** Tracks cursor movement forwarded from main when mouse is outside the window shape. */
  cursorMove(x, y) {
    this.ambientCursor = { x, y, t: performance.now() };
  }

  #syncOver(over) {
    if (over === this.over) return;
    this.over = over;
    this.host?.setPointerOver(over);
  }

  /** Pointer in world x and height above the floor; both stay valid when the window grows upward during a drag. */
  #world(px, py) {
    return { x: this.screen.toWorldX(px), h: this.screen.heightAboveFloor(py, this.character.placement.floorY) };
  }

  #hits(w, touch = false) {
    const c = this.character;
    const { scale } = c.placement;
    const { halfWidth, height } = c.mob;
    const padX = touch ? 0.45 : 0.25;
    const padBottom = touch ? 0.2 : 0.1;
    const padTop = touch ? 0.45 : 0.3;
    return (
      Math.abs(w.x - c.loco.x) < (halfWidth + padX) * scale &&
      w.h > c.lift - padBottom * scale &&
      w.h < c.lift + (height + padTop) * scale
    );
  }

  #move(e) {
    if (e.isPrimary === false) return;
    const activeId = this.drag?.pointerId ?? this.press?.pointerId;
    if (activeId !== undefined && e.pointerId !== activeId) return;

    this.pointer = { x: e.clientX, y: e.clientY, t: performance.now(), type: e.pointerType };
    this.pointerTarget = e.target;
    const w = this.#world(e.clientX, e.clientY);
    const threshold = this.press?.pointerType === 'touch' ? TOUCH_DRAG_THRESHOLD_PX : DRAG_THRESHOLD_PX;
    if (this.press && !this.drag && Math.hypot(e.clientX - this.press.px, e.clientY - this.press.py) > threshold) {
      this.#startDrag(w, this.press.pointerId);
    }
    if (this.drag) {
      const d = this.drag;
      const now = performance.now();
      d.x = w.x - d.offsetX;
      d.h = w.h - d.offsetH;
      d.t = now;
      d.history.push({ x: d.x, h: d.h, t: now });
      while (d.history.length > 2 && now - d.history[0].t > VELOCITY_WINDOW_MS) d.history.shift();
    }
  }

  /** Release velocity from the recent pointer trail, so a flick throws and a pause drops. */
  #releaseVelocity(d) {
    const now = performance.now();
    const recent = d.history.filter((p) => now - p.t <= VELOCITY_WINDOW_MS);
    const first = recent[0];
    const last = recent[recent.length - 1];
    if (!first || !last || last.t - first.t < 16 || now - last.t > 90) return { vx: 0, vy: 0 };
    const dt = (last.t - first.t) / 1000;
    const scale = this.character.placement.scale;
    const cap = MAX_THROW * scale;
    return {
      vx: THREE.MathUtils.clamp((last.x - first.x) / dt, -cap, cap),
      vy: THREE.MathUtils.clamp((last.h - first.h) / dt, -cap, cap),
    };
  }

  #down(e) {
    if (e.isPrimary === false) return;
    const touch = e.pointerType === 'touch';
    this.pointer = { x: e.clientX, y: e.clientY, t: performance.now(), type: e.pointerType };
    this.pointerTarget = e.target;

    const menu = this.menu;
    if (menu?.isOpen) {
      if (!menu.contains(e.target)) menu.close();
      return;
    }
    if (this.card?.isOpen && this.card.isInteractiveTarget(e.target)) {
      this.#syncOver(true);
      return;
    }
    const hitsPet = this.#hits(this.#world(e.clientX, e.clientY), touch);
    if (this.card?.isOpen && this.card.contains(e.target) && !hitsPet) {
      this.#syncOver(true);
      return;
    }
    if (e.button === 2) {
      if (hitsPet && !this.drag) this.menu?.open(e.clientX, e.clientY);
      return;
    }
    if (e.button !== 0 || !hitsPet) return;
    this.press = { px: e.clientX, py: e.clientY, pointerId: e.pointerId, pointerType: e.pointerType };
    try {
      this.captureEl?.setPointerCapture?.(e.pointerId);
    } catch {}
    this.#syncOver(true);
  }

  #startDrag(w, pointerId) {
    const c = this.character;
    this.card?.setSideAnchor(null);
    this.drag = { offsetX: w.x - c.loco.x, offsetH: w.h - c.lift, x: c.loco.x, h: c.lift, t: performance.now(), pointerId, history: [] };
    c.carry = { vx: 0 };
    c.trigger('carried', {}, true);
  }

  #up(e, cancelled = false) {
    if (e && e.isPrimary === false) return;
    const activeId = this.drag?.pointerId ?? this.press?.pointerId;
    if (e && activeId !== undefined && e.pointerId !== activeId) return;

    if (e?.pointerId !== undefined) {
      try {
        this.captureEl?.releasePointerCapture?.(e.pointerId);
      } catch {}
    }

    const c = this.character;
    if (this.drag) {
      const { vx, vy } = this.#releaseVelocity(this.drag);
      const speed = Math.hypot(vx, vy) / c.placement.scale;
      if (speed < THROW_SPEED) {
        c.trigger('settle', { then: 'idle' }, true);
      } else {
        c.trigger('drop', { vx, vy, then: 'idle' }, true);
      }
      c.carry = null;
      this.drag = null;
    } else if (this.press && !cancelled) {
      this.#pet();
    }
    this.press = null;
    if (!e || e.pointerType === 'touch') {
      this.pointer = null;
      this.pointerTarget = null;
      if (this.card) this.card.isHovered = false;
      this.#syncOver(!!this.menu?.isOpen);
    }
  }

  #pet() {
    const c = this.character;
    const now = performance.now() / 1000;
    this.pets = this.pets.filter((t) => now - t < PET_WINDOW);
    this.pets.push(now);
    const count = this.pets.length;
    if (SLEEPING.has(c.stateName)) c.trigger('surprised', { then: 'wake' }, true);
    else if (count >= 6 && c.stateName !== 'dance') c.trigger('dance', { then: 'idle' }, true);
    else c.trigger('pet', { count, then: 'idle' }, true);
  }

  update(dt) {
    const c = this.character;
    const w = this.pointer ? this.#world(this.pointer.x, this.pointer.y) : null;
    const touch = this.pointer?.type === 'touch';

    const overInteractiveCard = !!(this.card?.isOpen && this.pointerTarget && this.card.isInteractiveTarget(this.pointerTarget));
    const hitsPet = !overInteractiveCard && !!w && this.#hits(w, touch);
    const over = !!this.drag || !!this.press || !!this.menu?.isOpen || !!this.card?.isHovered || hitsPet;
    this.#syncOver(over);
    document.body.classList.toggle('grab', !!this.drag || (!this.menu?.isOpen && hitsPet));

    if (this.drag) {
      const d = this.drag;
      const { minX, maxX } = c.placement;
      c.loco.x = c.loco.targetX = clamp(d.x, minX, maxX);
      c.loco.speed = 0;
      c.lift = Math.max(0, d.h);
      const trail = d.history;
      const a = trail[0];
      const b = trail[trail.length - 1];
      const vx = a && b && b.t > a.t ? ((b.x - a.x) / (b.t - a.t)) * 1000 : 0;
      c.carry.vx += (vx - c.carry.vx) * (1 - Math.exp(-8 * dt));
      c.attention = null;
      return;
    }

    const gazeSource =
      this.pointer ??
      (this.ambientCursor && performance.now() - this.ambientCursor.t < AMBIENT_GAZE_MS ? this.ambientCursor : null);
    const gw = gazeSource ? this.#world(gazeSource.x, gazeSource.y) : null;
    if (gw && c.stateName !== 'drop') {
      this.attention.set(gw.x, c.placement.floorY + gw.h, GAZE_DEPTH);
      c.attention = this.attention;
    } else c.attention = null;
  }
}
