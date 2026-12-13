import * as THREE from 'three';
import ravenPng from '../../assets/models/raven.png?inline';
import { RavenFace } from './RavenFace.js';

/** Overall height in world units at scale 1, matching Bee and Axolotl sizing. */
export const RAVEN_HEIGHT = 1.25;
export const HOVER = 0.28;
/** Total pixel height of the Raven (legs y=0 to top of head crest y=11.5). */
const MODEL_PIXEL_HEIGHT = 11.5;
const TEX_SIZE = 64;
const DEG = Math.PI / 180;

function pivot(name, x = 0, y = 0, z = 0) {
  const g = new THREE.Group();
  g.name = name;
  g.position.set(x, y, z);
  return g;
}

function setFaceUV(uvAttr, faceIndex, [u0, v0, u1, v1]) {
  const base = faceIndex * 4;
  for (let i = 0; i < 4; i++) {
    const su = uvAttr.getX(base + i);
    const sv = uvAttr.getY(base + i);
    uvAttr.setXY(
      base + i,
      (u0 + su * (u1 - u0)) / TEX_SIZE,
      (v1 + sv * (v0 - v1)) / TEX_SIZE,
    );
  }
}

/**
 * Builds a Three.js Mesh from an OptiFine CEM box definition (coordinates in Minecraft pixels with
 * `invertAxis: "xy"`). Supports both solid cuboids and 0-thickness feather planes.
 */
function cemPart(box, solidMat, planeMat) {
  const [x, y, z, dx, dy, dz] = box.coordinates;
  const cx = x + dx / 2;
  const cy = y + dy / 2;
  const cz = z + dz / 2;

  if (dx === 0 || dz === 0) {
    const w = dx === 0 ? dz : dx;
    const h = dy;
    const geo = new THREE.PlaneGeometry(w, h);
    let rect = null;
    if (box.textureOffset) {
      const [u, v] = box.textureOffset;
      rect = dx === 0 ? [u, v + dz, u + dz, v + dz + dy] : [u + dz, v + dz, u + dz + dx, v + dz + dy];
    } else {
      rect = box.uvWest ?? box.uvEast ?? box.uvNorth ?? box.uvSouth;
    }
    if (rect) setFaceUV(geo.attributes.uv, 0, rect);
    const mesh = new THREE.Mesh(geo, planeMat);
    mesh.position.set(cx, cy, cz);
    if (dx === 0) mesh.rotation.y = -Math.PI / 2;
    else if (box.uvNorth && !box.uvSouth) mesh.rotation.y = Math.PI;
    mesh.castShadow = true;
    mesh.receiveShadow = true;
    return mesh;
  }

  const pad = (box.sizeAdd ?? 0) * 2;
  const geo = new THREE.BoxGeometry(dx + pad, dy + pad, dz + pad);
  const uv = geo.attributes.uv;

  let faces;
  if (box.textureOffset) {
    const [u, v] = box.textureOffset;
    faces = [
      [u, v + dz, u + dz, v + dz + dy], // +X
      [u + dz + dx, v + dz, u + 2 * dz + dx, v + dz + dy], // -X
      [u + dz, v, u + dz + dx, v + dz], // +Y
      [u + dz + dx, v, u + dz + 2 * dx, v + dz], // -Y
      [u + 2 * dz + dx, v + dz, u + 2 * dz + 2 * dx, v + dz + dy], // +Z
      [u + dz, v + dz, u + dz + dx, v + dz + dy], // -Z
    ];
  } else {
    const zero = [0, 0, 0, 0];
    faces = [
      box.uvEast ?? zero,
      box.uvWest ?? zero,
      box.uvUp ?? zero,
      box.uvDown ?? zero,
      box.uvSouth ?? zero,
      box.uvNorth ?? zero,
    ];
  }
  faces.forEach((rect, i) => setFaceUV(uv, i, rect));

  const mesh = new THREE.Mesh(geo, solidMat);
  mesh.position.set(cx, cy, cz);
  mesh.castShadow = true;
  mesh.receiveShadow = true;
  return mesh;
}

function loadImage(src) {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = reject;
    img.src = src;
  });
}

/**
 * Builds the Minecraft Dungeons Raven from the Minecraft Dungeons Pets CEM geometry (`parrot.jem`)
 * and skin (`parrot7.png`).
 */
export function buildRavenRig() {
  const root = pivot('raven');
  const hips = pivot('hips', 0, HOVER, 0);
  const torso = pivot('torso');
  const head = pivot('head');
  root.add(hips);
  hips.add(torso);

  const joints = { hips, torso, head };
  const parts = {
    wings: [],
    legs: [],
    tail: null,
    crest: null,
    legLength: (2 / MODEL_PIXEL_HEIGHT) * RAVEN_HEIGHT,
    loaded: false,
    face: null,
  };

  parts.ready = loadImage(ravenPng).then((img) => {
    const tex = new THREE.Texture(img);
    tex.flipY = false;
    tex.colorSpace = THREE.SRGBColorSpace;
    tex.magFilter = THREE.NearestFilter;
    tex.minFilter = THREE.NearestFilter;
    tex.generateMipmaps = false;
    tex.needsUpdate = true;

    const solidMat = new THREE.MeshStandardMaterial({
      map: tex,
      roughness: 0.9,
      metalness: 0.05,
      alphaTest: 0.5,
      transparent: false,
    });
    const planeMat = new THREE.MeshStandardMaterial({
      map: tex,
      roughness: 0.9,
      metalness: 0.05,
      alphaTest: 0.5,
      side: THREE.DoubleSide,
    });

    const unit = RAVEN_HEIGHT / MODEL_PIXEL_HEIGHT;
    const model = pivot('model');
    model.rotation.y = Math.PI; // face the camera (+Z)
    model.scale.setScalar(unit);
    torso.add(model);

    // Body pivot at (0, 2.0, 0) so the torso pitches naturally above the legs.
    const body = pivot('body', 0, 2, 0);
    model.add(body);
    const bodyBox = cemPart({ coordinates: [-1.5, -0.5, -2.5, 3, 6, 3], textureOffset: [2, 8] }, solidMat, planeMat);
    body.add(bodyBox);

    const backFeather = pivot('back_feather', -0.5, -0.5, 0.5);
    backFeather.rotation.x = -45 * DEG;
    backFeather.add(cemPart({ coordinates: [-1, -5, 0, 3, 5, 0], uvNorth: [18, 43, 15, 48] }, solidMat, planeMat));
    body.add(backFeather);

    // Head pivot sits at (0, 7.5, -0.5) relative to model origin (0, 5.5, -0.5) inside body.
    head.position.set(0, 5.5, -0.5);
    body.add(head);
    head.add(
      cemPart({ coordinates: [-1, -1, -1, 2, 3, 2], textureOffset: [2, 34] }, solidMat, planeMat),
      cemPart({ coordinates: [-1, 2, -3, 2, 1, 4], textureOffset: [10, 32] }, solidMat, planeMat),
      cemPart({ coordinates: [-0.5, 0, -3, 1, 2, 2], textureOffset: [10, 38] }, solidMat, planeMat),
      cemPart({
        coordinates: [-0.5, 1, -4.95, 1, 1, 2],
        uvNorth: [17, 41, 18, 42],
        uvEast: [18, 40, 20, 41],
        uvSouth: [17, 41, 18, 42],
        uvWest: [18, 41, 20, 42],
        uvUp: [19, 42, 18, 40],
        uvDown: [20, 40, 19, 42],
        sizeAdd: -0.01,
      }, solidMat, planeMat),
    );

    const crest = pivot('crest', 0, 2, -2);
    crest.rotation.x = 15 * DEG;
    crest.add(cemPart({ coordinates: [0, -1, 0, 0, 3, 4], textureOffset: [2, 53] }, solidMat, planeMat));
    head.add(crest);

    // Wings hinge from shoulders at (±1.5, 5.1, -0.8) inside body (y = 7.1 in model space).
    const makeWing = (side, xSign, featherOffsetX, featherUV) => {
      const shoulder = pivot(`${side}_wing`, xSign * 1.5, 5.1, -0.8);
      const rot = pivot(`${side}_wing_rot`, 0, -2.5, 0);
      rot.rotation.y = -Math.PI;
      shoulder.add(rot);

      rot.add(cemPart({ coordinates: [-0.5, -2.5, -1.5, 1, 5, 3], textureOffset: [19, 8] }, solidMat, planeMat));
      const feathers = pivot(`${side}_feathers`, featherOffsetX, 0, 0);
      feathers.add(
        cemPart({ coordinates: [-0.5, -8.5, -1.5, 0, 6, 3], uvWest: featherUV }, solidMat, planeMat),
        cemPart({ coordinates: [-0.5, -4.5, -4.5, 0, 7, 3], uvWest: [28, 43, 31, 50] }, solidMat, planeMat),
      );
      rot.add(feathers);
      body.add(shoulder);
      return shoulder;
    };

    // Right wing (+X in model space, left on screen when facing camera), Left wing (-X in model space).
    const wingR = makeWing('right', 1, 0, [19, 48, 22, 54]);
    const wingL = makeWing('left', -1, 1, [23, 48, 26, 54]);

    // Tail hinges behind the lower body at (0, 0.9, 1.2) inside body.
    const tail = pivot('tail', 0, 0.9, 1.2);
    tail.add(
      cemPart({ coordinates: [-1.5, -3, -1, 3, 4, 1], textureOffset: [22, 1] }, solidMat, planeMat),
      cemPart({ coordinates: [-1.5, -8, 0, 3, 5, 0], uvNorth: [30, 38, 27, 43] }, solidMat, planeMat),
    );
    body.add(tail);

    // Legs hinge at the hips (y = 2 in model space) and reach y = 0.
    // parrot7.png only fills the leg strip at (16,18) and (17,19..20), so map all leg faces there.
    const legUV = [17, 19, 18, 21];
    const footUV = [16, 18, 17, 19];
    const makeLeg = (side, cx) => {
      const leg = pivot(`${side}_leg`, cx, 2, -1);
      leg.add(cemPart({
        coordinates: [-0.5, -2, -0.5, 1, 2, 1],
        uvNorth: legUV,
        uvSouth: legUV,
        uvEast: legUV,
        uvWest: legUV,
        uvUp: footUV,
        uvDown: footUV,
      }, solidMat, planeMat));
      model.add(leg);
      return leg;
    };
    const legR = makeLeg('right', -1);
    const legL = makeLeg('left', 1);

    parts.body = body;
    parts.crest = crest;
    parts.tail = tail;
    parts.wings = [wingR, wingL];
    parts.legs = [legR, legL];
    parts.face = new RavenFace(solidMat);
    // Keep planeMat synced with the live CanvasTexture (same tex reference once RavenFace replaces it).
    planeMat.map = solidMat.map;
    planeMat.needsUpdate = true;
    parts.loaded = true;
    return parts;
  });

  return { root, joints, parts };
}
