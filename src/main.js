import * as THREE from 'three';
import { Stage } from './core/Stage.js';
import { Loop } from './core/Loop.js';
import { ScreenSpace } from './core/ScreenSpace.js';
import { connectSettings } from './core/Settings.js';
import { MOBS, createMob, disposeMob } from './mobs/index.js';
import { Character } from './character/Character.js';
import { ACTIONS } from './character/states.js';
import { PointerDirector } from './interaction/PointerDirector.js';
import { MobMenu } from './interaction/MobMenu.js';
import { DictionaryCard } from './ui/DictionaryCard.js';

const host = window.mobHost ?? null;
const { settings, save } = await connectSettings();

const stage = new Stage(document.getElementById('app'));
const screen = new ScreenSpace(stage);

function resolveCardTheme(mob, style) {
  if (style === 'scroll' || style === 'bubble') return style;
  return mob === 'raven' ? 'scroll' : 'bubble';
}

const isSideTextBox = (theme) => theme === 'scroll';

let mobName = MOBS[settings.mob] ? settings.mob : 'bee';
let cardTheme = resolveCardTheme(mobName, settings.textBoxStyle);
const character = new Character({ mob: createMob(mobName), scene: stage.scene, settings });
stage.scene.add(character.mob.root);
const menu = new MobMenu({ settings, save });
const card = new DictionaryCard({
  onClose: () => {
    character.socialMode = false;
    character.restLift = 0;
  },
});
card.setTheme(cardTheme);
const director = new PointerDirector({ character, screen, host, canvas: stage.renderer.domElement, menu, card });

/** Swap the pet's body in place; the character keeps its position, mood and state. */
function applyMob(name) {
  if (!MOBS[name] || name === mobName) return;
  const previous = character.mob;
  const next = createMob(name);
  stage.scene.remove(previous.root);
  disposeMob(previous);
  stage.scene.add(next.root);
  character.setMob(next);
  mobName = name;
  cardTheme = resolveCardTheme(name, settings.textBoxStyle);
  card.setTheme(cardTheme);
  character.trigger('idle', {}, true);
}

function updatePlacement() {
  const scale = screen.scaleForPixels(settings.petSize);
  const [minX, maxX] = screen.movementRange(scale);
  const floorY = screen.floorY(scale);
  const screenH = Math.max(window.screen.availHeight || 0, stage.height);
  const maxLift = Math.max(0, (screenH - 24) / screen.pixelsPerUnit - character.mob.height * scale);
  character.setPlacement({ scale, floorY, minX, maxX, maxLift, halfWidth: screen.halfWidth, halfHeight: screen.halfHeight });
  stage.setFocus(character.loco.x, floorY, scale);
  stage.setShadowStrength(1 - character.lift / (1.2 * scale));
}

const _headPos = new THREE.Vector3();
function headScreenPos() {
  character.mob.joints.head.getWorldPosition(_headPos);
  _headPos.project(stage.camera);
  return {
    x: (_headPos.x * 0.5 + 0.5) * stage.width,
    y: (-_headPos.y * 0.5 + 0.5) * stage.height,
  };
}

function pushClampedRect(out, left, top, right, bottom, maxW, maxH) {
  const x1 = Math.max(0, Math.min(maxW, Math.floor(left)));
  const y1 = Math.max(0, Math.min(maxH, Math.floor(top)));
  const x2 = Math.max(0, Math.min(maxW, Math.ceil(right)));
  const y2 = Math.max(0, Math.min(maxH, Math.ceil(bottom)));
  if (x2 > x1 && y2 > y1) out.push({ x: x1, y: y1, width: x2 - x1, height: y2 - y1 });
}

const SHAPE_QUANT_PX = 32;
const SHAPE_MIN_INTERVAL_MS = 100;
let lastShapeKey = '';
let lastShapeSentAt = 0;
let lastUrgentKey = '';
function syncInteractiveRects() {
  if (!host?.setInteractiveRects) return;
  const now = performance.now();
  const urgentKey = `${!!director.drag}|${!!menu.isOpen}|${!!card.isOpen}`;
  if (urgentKey === lastUrgentKey && now - lastShapeSentAt < SHAPE_MIN_INTERVAL_MS) return;

  const w = Math.ceil(stage.width);
  const h = Math.ceil(stage.height);
  const rects = [];
  if (director.drag || menu.isOpen) {
    rects.push({ x: 0, y: 0, width: w, height: h });
  } else {
    const { scale, floorY } = character.placement;
    const ppu = screen.pixelsPerUnit;
    const padX = (character.mob.halfWidth + 0.55) * scale;
    const emotePad = character.emotes.active.length > 0 ? 0.7 * scale : 0;
    const topY = floorY + character.lift + (character.mob.height + 0.55) * scale + emotePad;
    const shadowY = character.lift < 1.2 * scale ? floorY - 0.15 * scale : floorY + character.lift - 0.3 * scale;
    const botY = Math.min(floorY + character.lift - 0.25 * scale, shadowY);
    const px1 = Math.floor((stage.width * 0.5 + (character.loco.x - padX) * ppu) / SHAPE_QUANT_PX) * SHAPE_QUANT_PX;
    const px2 = Math.ceil((stage.width * 0.5 + (character.loco.x + padX) * ppu) / SHAPE_QUANT_PX) * SHAPE_QUANT_PX;
    const py1 = Math.floor((stage.height * 0.5 - topY * ppu) / SHAPE_QUANT_PX) * SHAPE_QUANT_PX;
    const py2 = Math.ceil((stage.height * 0.5 - botY * ppu) / SHAPE_QUANT_PX) * SHAPE_QUANT_PX;
    pushClampedRect(rects, px1, py1, px2, py2, w, h);

    if (card.isOpen) {
      const r = card.el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0) {
        pushClampedRect(rects, r.left - 14, r.top - 14, r.right + 14, r.bottom + 14, w, h);
      }
    }
  }
  const key = rects.map((r) => `${r.x},${r.y},${r.width},${r.height}`).join('|');
  lastUrgentKey = urgentKey;
  if (key === lastShapeKey) return;
  lastShapeKey = key;
  lastShapeSentAt = now;
  host.setInteractiveRects(rects);
}

const loop = new Loop((dt, t) => {
  if (settings.mob !== mobName) applyMob(settings.mob);
  const nextTheme = resolveCardTheme(mobName, settings.textBoxStyle);
  if (nextTheme !== cardTheme) {
    cardTheme = nextTheme;
    card.setTheme(cardTheme);
  }
  updatePlacement();
  director.update(dt);
  character.update(dt, t);
  if (card.isOpen) {
    const pos = headScreenPos();
    card.anchorTo(pos.x, pos.y);
  }
  syncInteractiveRects();
  const active =
    !!director.drag ||
    character.loco.speed > 0.01 ||
    Math.abs(character.climb) > 0.01 ||
    (character.stateName !== 'idle' && character.stateName !== 'sleep');
  loop.setFps(active ? 60 : character.stateName === 'sleep' ? 15 : 30);
  stage.render();
});
loop.start();

host?.onCursorMove?.((pos) => pos && director.cursorMove(pos.x, pos.y));

character.fsm.listeners.add((name) => host?.reportState(name));

host?.onCommand(({ type, name, surprised }) => {
  if (type === 'trigger' && name === 'wake' && surprised) {
    character.trigger('surprised', { then: 'wake' }, true);
  } else if (type === 'trigger' && name === 'wake') {
    character.trigger('wake', {}, true);
  } else if (type === 'trigger' && ACTIONS.includes(name)) {
    character.trigger(name, { then: 'idle' }, true);
  }
});

let activeLookupId = 0;
host?.onDictionary((msg) => {
  if (!msg) return;
  if (msg.phase === 'loading') {
    activeLookupId = msg.requestId;
    const scale = screen.scaleForPixels(settings.petSize);
    const [minX, maxX] = screen.movementRange(scale);
    const screenH = Math.max(window.screen.availHeight || 0, stage.height);
    const maxLift = Math.max(0, (screenH - 24) / screen.pixelsPerUnit - character.mob.height * scale);

    const anchorX = screen.toWorldX(msg.anchor.x);
    let targetX;
    let desiredLift;
    if (isSideTextBox(cardTheme)) {
      // Side text box category: hover above the selected word so neither pet nor banner covers the text,
      // or below it when the selected text is near the top of the screen.
      const floorY = screen.floorY(scale);
      const bodyGap = Math.max(24, 96 - 0.68 * settings.petSize);
      const textTop = msg.anchor.y;
      const textBottom = Number.isFinite(msg.anchor.bottom) && msg.anchor.bottom > textTop
        ? msg.anchor.bottom
        : textTop + 20;
      const neededAbove = Math.max(200, 24 + bodyGap + 1.22 * settings.petSize);
      const placeBelow = textTop < neededAbove;
      targetX = Math.max(minX, Math.min(maxX, anchorX));
      if (placeBelow) {
        character.mob.joints.head.getWorldPosition(_headPos);
        const headOffsetPx = Math.max(0, (_headPos.y - character.mob.root.position.y) * screen.pixelsPerUnit);
        const petRootBelowY = textBottom + 12 + Math.max(85 + headOffsetPx, 1.22 * settings.petSize);
        desiredLift = screen.heightAboveFloor(petRootBelowY, floorY);
        card.setSideAnchor({ side: 'below', top: textTop, bottom: textBottom });
      } else {
        desiredLift = screen.heightAboveFloor(textTop - bodyGap, floorY);
        card.setSideAnchor({ side: 'above', top: textTop, bottom: textBottom });
      }
    } else {
      card.setSideAnchor(null);
      const offsetX = anchorX > maxX - 1.4 * scale ? -1.1 * scale : 1.1 * scale;
      targetX = Math.max(minX, Math.min(maxX, anchorX + offsetX));
      desiredLift = (screenH - msg.anchor.y - 40) / screen.pixelsPerUnit - character.mob.height * scale * 0.7;
    }
    const targetLift = Math.max(0, Math.min(maxLift, desiredLift));

    character.socialMode = true;
    character.restLift = targetLift;
    character.loco.walkTo(targetX);
    character.trigger('curious', { then: 'idle' }, true);
    card.showLoading();
    const pos = headScreenPos();
    card.anchorTo(pos.x, pos.y);
  } else if (msg.phase === 'result' && msg.requestId === activeLookupId) {
    card.showResult(msg.entry);
    const pos = headScreenPos();
    card.anchorTo(pos.x, pos.y);
  }
});

// Browser fallback (npx vite): number keys trigger moods.
if (!host) {
  window.addEventListener('keydown', (e) => {
    if (e.target instanceof HTMLInputElement) return;
    const key = e.key.toLowerCase();
    if (/^[0-9]$/.test(key) && ACTIONS[Number(key)]) character.trigger(ACTIONS[Number(key)], { then: 'idle' }, true);
  });
}

window.mob = { stage, character, director, menu, settings, screen, loop, get pet() { return character.mob; } };
