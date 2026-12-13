import { HOVER, RAVEN_HEIGHT, buildRavenRig } from './RavenRig.js';
import { FaceDisplay } from '../bee/face/FaceDisplay.js';

const FLAP_SPEED = 13;
const clamp = (x, a, b) => Math.min(b, Math.max(a, x));

export class Raven {
  constructor() {
    const { root, joints, parts } = buildRavenRig();
    this.root = root;
    this.joints = joints;
    this.parts = parts;
    this.face = new FaceDisplay();

    this.height = RAVEN_HEIGHT;
    this.halfWidth = 0.7;
    this.emoteLift = 0.72;

    this.time = Math.random() * 10;
    this.flapPhase = 0;
    this.bobPhase = Math.random() * 10;
    /** 0 = flying, 1 = perched/walking on the floor. */
    this.grounded = 0;
    this.lean = 0;
    this.climb = 0;
    this.walkAmount = 0;
    this.walkPhase = 0;
    this.pose = null;
  }

  applyPose(p, breath = 0) {
    const j = this.joints;
    const sit = clamp(p.sit, 0, 1);
    this.grounded = sit;
    this.pose = p;

    const bob = Math.sin(this.flapPhase + Math.PI * 0.5) * 0.03 * (1 - sit);
    j.hips.position.y = HOVER * (1 - sit) + Math.max(0, p.bodyY) + bob;

    j.torso.scale.set(1 + breath * 0.004, 1 + breath * 0.01, 1);

    j.torso.rotation.set(
      (p.torsoPitch * 0.25) * (1 - 0.5 * sit) + this.lean * 0.45 - this.climb * 0.12,
      p.torsoYaw,
      p.torsoRoll,
    );
  }

  animate(dt) {
    this.time += dt;
    this.bobPhase += dt * 3.0;
    const p = this.pose;
    if (!p) return;

    // Body stays tall when perched (~8 deg) and leans lightly into flight (~18 deg).
    const flying = 1 - this.grounded;
    const bodyTilt = -0.14 * this.grounded - 0.32 * flying;
    const k = 1 - Math.exp(-10 * dt);
    const h = this.joints.head.rotation;
    h.x += (-p.headPitch * 0.75 - bodyTilt - h.x) * k;
    h.y += (p.headYaw * 0.75 - h.y) * k;
    h.z += (-p.headRoll * 0.75 - h.z) * k;

    if (!this.parts.loaded) return;
    const move = this.walkAmount;
    const flapRate = FLAP_SPEED * (0.15 + 0.85 * flying) + move * 2.5;
    this.flapPhase += dt * flapRate;

    this.parts.body.rotation.x = bodyTilt;

    // Wings: tucked neatly along the back when perched; extended horizontally and flapping symmetrically in flight.
    const [wR, wL] = this.parts.wings;
    const flap = Math.sin(this.flapPhase) * (0.02 * this.grounded + 0.58 * flying);
    const foldBack = 0.68 * this.grounded + 0.06 * flying;
    const spreadBase = 1.28 * flying + 0.05 * this.grounded;
    const spreadR = clamp(spreadBase + flap + p.armRaiseR * 0.35 + p.armSwingR * 0.2, 0.02, 1.92);
    const spreadL = clamp(spreadBase + flap + p.armRaiseL * 0.35 + p.armSwingL * 0.2, 0.02, 1.92);

    wR.rotation.set(-(foldBack - clamp(p.armRaiseR, 0, 1) * 0.35), 0, spreadR);
    wL.rotation.set(-(foldBack - clamp(p.armRaiseL, 0, 1) * 0.35), 0, -spreadL);

    // Tail sweeps back behind the body (+Z) and bobs gently with breath/flight.
    this.parts.tail.rotation.x = -(0.95 * this.grounded + 0.75 * flying) + Math.sin(this.time * 2.4) * 0.06;

    // Crest feather perks up on head movement or excitement.
    this.parts.crest.rotation.x = 0.26 + Math.sin(this.time * 3.1) * 0.04 - p.headPitch * 0.15;

    // Legs step alternately when walking on the floor and tuck back while flying.
    const [legR, legL] = this.parts.legs;
    const step = Math.sin(this.walkPhase) * 0.55 * move * this.grounded;
    legR.rotation.x = -0.65 * flying + step - p.legSwingR * 0.7;
    legL.rotation.x = -0.65 * flying - step - p.legSwingL * 0.7;

    this.parts.face.apply(this.face);
  }
}
