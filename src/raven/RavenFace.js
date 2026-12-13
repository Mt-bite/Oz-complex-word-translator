import * as THREE from 'three';

// Raven eye & face pixels in parrot7.png (64x64):
// Right eye sits at (3, 36) on the +X face; left eye sits at (6, 36) on the -X face.
// Columns 2-7, rows 35-38 cover both eyes, brows above (row 35), and cheeks/tears below (row 37-38).
const FX = 2;
const FY = 35;
const FW = 6;
const FH = 4;

const EYE_R = 3;
const EYE_L = 6;
const EYE_Y = 36;

const PINK = '#ef6f8c';
const PINK_LIGHT = '#ffd0db';
const TEAR = '#6fd0ff';
const RED = '#e63b4b';
const RED_LIGHT = '#ff98a4';
const HAPPY_GLINT = '#d8e3ff';
const DARK = '#1d2235';
const LID = '#151928';

const q = (v, steps = 2) => Math.round(v * steps) / steps;

/**
 * Paints expressions onto a copy of the Raven's 64x64 texture atlas, updating only the head eye/brow
 * pixels when the quantised expression changes.
 */
export class RavenFace {
  constructor(material) {
    const src = material.map;
    const img = src.image;
    this.canvas = document.createElement('canvas');
    this.canvas.width = img.width;
    this.canvas.height = img.height;
    this.ctx = this.canvas.getContext('2d', { willReadFrequently: true });
    this.ctx.drawImage(img, 0, 0);
    this.base = this.ctx.getImageData(FX, FY, FW, FH);

    const tex = new THREE.CanvasTexture(this.canvas);
    tex.flipY = src.flipY;
    tex.colorSpace = src.colorSpace;
    tex.magFilter = THREE.NearestFilter;
    tex.minFilter = THREE.NearestFilter;
    tex.generateMipmaps = false;
    tex.wrapS = src.wrapS;
    tex.wrapT = src.wrapT;
    material.map = tex;
    material.needsUpdate = true;
    this.tex = tex;
    this.key = '';
  }

  #px(x, y, color, w = 1, h = 1) {
    this.ctx.fillStyle = color;
    this.ctx.fillRect(x, y, w, h);
  }

  apply(face) {
    const c = face.current;
    const blink = face.blinkFactor;
    const state = {
      openL: q(Math.min(1, c.eyeOpen[0] * blink)),
      openR: q(Math.min(1, c.eyeOpen[1] * blink)),
      happy: c.happy > 0.5 || c.squeeze > 0.5,
      heart: c.heart > 0.5,
      brow: c.brow > 0.4 ? 1 : c.brow < -0.4 ? -1 : 0,
      tears: c.tears > 0.4,
      sweat: c.sweat > 0.4,
      angry: c.brow > 0.6 && c.mouthCurve < 0,
    };
    const key = JSON.stringify(state);
    if (key === this.key) return;
    this.key = key;
    this.#draw(state);
  }

  #eye(x, open, s) {
    if (s.heart) {
      this.#px(x, EYE_Y, PINK);
      this.#px(x === EYE_R ? 2 : 7, EYE_Y, PINK_LIGHT);
      return;
    }
    if (s.happy) {
      this.#px(x, EYE_Y, HAPPY_GLINT);
      return;
    }
    if (open <= 0.25) {
      this.#px(x, EYE_Y, LID);
      return;
    }
    if (s.angry) {
      this.#px(x, EYE_Y, RED);
      this.#px(x === EYE_R ? 2 : 7, EYE_Y, RED_LIGHT);
    }
  }

  #draw(s) {
    this.ctx.putImageData(this.base, FX, FY);
    this.#eye(EYE_R, s.openR, s);
    this.#eye(EYE_L, s.openL, s);

    if (s.brow > 0) {
      this.#px(EYE_R, EYE_Y - 1, DARK);
      this.#px(EYE_L, EYE_Y - 1, DARK);
    } else if (s.brow < 0) {
      this.#px(2, EYE_Y - 1, DARK);
      this.#px(7, EYE_Y - 1, DARK);
    }
    if (s.tears) {
      this.#px(EYE_R, EYE_Y + 1, TEAR);
      this.#px(EYE_L, EYE_Y + 1, TEAR);
    }
    if (s.sweat) this.#px(7, EYE_Y - 1, TEAR);

    this.tex.needsUpdate = true;
  }
}
