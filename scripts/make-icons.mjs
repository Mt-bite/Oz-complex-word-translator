// Generates the menu-bar template icon (a little bee) as PNGs without any image library.
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';

const out = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'assets');

const crcTable = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc32 = (buf) => {
  let c = 0xffffffff;
  for (const b of buf) c = crcTable[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};
const chunk = (type, data) => {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body));
  return Buffer.concat([len, body, crc]);
};

function encodePNG(size, pixelAt) {
  const raw = Buffer.alloc((size * 4 + 1) * size);
  for (let y = 0; y < size; y++) {
    raw[y * (size * 4 + 1)] = 0;
    for (let x = 0; x < size; x++) {
      const i = y * (size * 4 + 1) + 1 + x * 4;
      const [r, g, b, a] = pixelAt((x + 0.5) / size, (y + 0.5) / size);
      raw[i] = r;
      raw[i + 1] = g;
      raw[i + 2] = b;
      raw[i + 3] = Math.round(255 * Math.min(1, Math.max(0, a)));
    }
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', zlib.deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

// Signed distance helpers in unit square coordinates; soft edge for anti-aliasing.
const edge = (d, px) => Math.min(1, Math.max(0, 0.5 - d / px));
const roundBox = (x, y, cx, cy, hw, hh, r) => {
  const dx = Math.abs(x - cx) - hw + r;
  const dy = Math.abs(y - cy) - hh + r;
  return Math.hypot(Math.max(dx, 0), Math.max(dy, 0)) + Math.min(Math.max(dx, dy), 0) - r;
};

// Blocky bee: body with two stripe cut-outs, square eyes, antennae and flat wings.
function bee(x, y, px) {
  const body = edge(roundBox(x, y, 0.5, 0.62, 0.3, 0.24, 0.05), px);
  const stripe1 = edge(roundBox(x, y, 0.62, 0.62, 0.035, 0.24, 0.0), px);
  const stripe2 = edge(roundBox(x, y, 0.74, 0.62, 0.035, 0.24, 0.0), px);
  const eye = edge(roundBox(x, y, 0.33, 0.58, 0.045, 0.06, 0.0), px);
  const antL = edge(roundBox(x, y, 0.3, 0.3, 0.025, 0.09, 0.02), px);
  const antR = edge(roundBox(x, y, 0.42, 0.3, 0.025, 0.09, 0.02), px);
  const wing = edge(roundBox(x, y, 0.62, 0.3, 0.22, 0.045, 0.04), px);
  return Math.max(body, antL, antR, wing) - Math.max(stripe1, stripe2, eye, 0);
}

// Clean Oz raven emblem on a deep electro-purple rounded badge with gold trim for the desktop app icon.
function ozAppIcon(x, y, px) {
  const outer = edge(roundBox(x, y, 0.5, 0.5, 0.44, 0.44, 0.14), px);
  if (outer <= 0) return [0, 0, 0, 0];
  const inner = edge(roundBox(x, y, 0.5, 0.5, 0.39, 0.39, 0.11), px);
  const ravenBody = edge(roundBox(x, y, 0.48, 0.62, 0.16, 0.21, 0.03), px);
  const ravenHead = edge(roundBox(x, y, 0.46, 0.36, 0.13, 0.12, 0.03), px);
  const wingL = edge(roundBox(x, y, 0.29, 0.56, 0.07, 0.14, 0.02), px);
  const wingR = edge(roundBox(x, y, 0.66, 0.56, 0.07, 0.14, 0.02), px);
  const beak = edge(roundBox(x, y, 0.61, 0.39, 0.09, 0.045, 0.015), px);
  const eye = edge(roundBox(x, y, 0.5, 0.35, 0.032, 0.032, 0.006), px);

  const silhouette = Math.max(ravenBody, ravenHead, wingL, wingR);
  // Base background: electro purple gradient + gold border
  const grad = 0.75 + 0.25 * (1 - y);
  let r = Math.round(46 * grad);
  let g = Math.round(32 * grad);
  let b = Math.round(82 * grad);
  if (inner < 1) {
    const border = 1 - inner;
    r = Math.round(r * (1 - border) + 216 * border);
    g = Math.round(g * (1 - border) + 180 * border);
    b = Math.round(b * (1 - border) + 106 * border);
  }
  if (silhouette > 0) {
    r = Math.round(r * (1 - silhouette) + 24 * silhouette);
    g = Math.round(g * (1 - silhouette) + 34 * silhouette);
    b = Math.round(b * (1 - silhouette) + 64 * silhouette);
  }
  if (beak > 0) {
    r = Math.round(r * (1 - beak) + 114 * beak);
    g = Math.round(g * (1 - beak) + 148 * beak);
    b = Math.round(b * (1 - beak) + 196 * beak);
  }
  if (eye > 0) {
    r = Math.round(r * (1 - eye) + 228 * eye);
    g = Math.round(g * (1 - eye) + 206 * eye);
    b = Math.round(b * (1 - eye) + 255 * eye);
  }
  return [r, g, b, outer];
}

function encodeICO(entries) {
  const count = entries.length;
  const header = Buffer.alloc(6 + count * 16);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(count, 4);
  let offset = header.length;
  const parts = [header];
  entries.forEach(({ size, png }, i) => {
    const base = 6 + i * 16;
    header[base] = size >= 256 ? 0 : size;
    header[base + 1] = size >= 256 ? 0 : size;
    header[base + 2] = 0;
    header[base + 3] = 0;
    header.writeUInt16LE(1, base + 4);
    header.writeUInt16LE(32, base + 6);
    header.writeUInt32LE(png.length, base + 8);
    header.writeUInt32LE(offset, base + 12);
    offset += png.length;
    parts.push(png);
  });
  return Buffer.concat(parts);
}

fs.mkdirSync(out, { recursive: true });
for (const [name, size] of [['trayTemplate.png', 22], ['trayTemplate@2x.png', 44]]) {
  fs.writeFileSync(path.join(out, name), encodePNG(size, (x, y) => [0, 0, 0, bee(x, y, 1 / size)]));
}
fs.writeFileSync(
  path.join(out, 'trayWin.png'),
  encodePNG(32, (x, y) => {
    const a = bee(x, y, 1 / 32);
    if (a <= 0) return [0, 0, 0, 0];
    // Warm amber bee body with white wings so it reads cleanly on dark or light Windows taskbars.
    const isWing = y < 0.38 && x > 0.36;
    return isWing ? [240, 246, 255, a] : [245, 196, 66, a];
  }),
);
const icon512 = encodePNG(512, (x, y) => ozAppIcon(x, y, 1 / 512));
fs.writeFileSync(path.join(out, 'icon.png'), icon512);
const icoEntries = [16, 32, 48, 256].map((size) => ({
  size,
  png: encodePNG(size, (x, y) => ozAppIcon(x, y, 1 / size)),
}));
fs.writeFileSync(path.join(out, 'icon.ico'), encodeICO(icoEntries));
console.log('wrote tray & app icons to', out);
