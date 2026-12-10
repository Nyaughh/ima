// Draws the app icons: the same ring with a dot as the desktop tray icon, flat,
// in the "cute" palette. Run `node dev/icons.mjs` from apps/mobile to redo them.

import { deflateSync } from "node:zlib";
import { writeFileSync } from "node:fs";

const SIZE = 1024;
const BG = [0xff, 0xf8, 0xfa];
const MARK = [0xf0, 0x78, 0xa6];

const table = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
function crc(bytes) {
  let c = 0xffffffff;
  for (const b of bytes) c = table[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function chunk(type, data) {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(data.length, 0);
  head.write(type, 4, "ascii");
  const tail = Buffer.alloc(4);
  tail.writeUInt32BE(crc(Buffer.concat([head.subarray(4), data])), 0);
  return Buffer.concat([head, data, tail]);
}
function png(pixels) {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(SIZE, 0);
  header.writeUInt32BE(SIZE, 4);
  header.set([8, 6, 0, 0, 0], 8); // 8 bits, RGBA
  const rows = Buffer.alloc((SIZE * 4 + 1) * SIZE);
  for (let y = 0; y < SIZE; y++) pixels.copy(rows, y * (SIZE * 4 + 1) + 1, y * SIZE * 4, (y + 1) * SIZE * 4);
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk("IHDR", header), chunk("IDAT", deflateSync(rows, { level: 9 })), chunk("IEND", Buffer.alloc(0))]);
}

/** How much of a pixel the mark covers, sampled 4x4 for smooth edges. */
function coverage(x, y, scale) {
  const centre = SIZE / 2;
  const outer = SIZE * 0.44 * scale;
  const inner = outer - SIZE * 0.1 * scale;
  const dot = SIZE * 0.17 * scale;
  let hits = 0;
  for (let sy = 0; sy < 4; sy++) {
    for (let sx = 0; sx < 4; sx++) {
      const d = Math.hypot(x + (sx + 0.5) / 4 - centre, y + (sy + 0.5) / 4 - centre);
      if ((d <= outer && d >= inner) || d <= dot) hits++;
    }
  }
  return hits / 16;
}

/** `bg` null leaves the background transparent. */
function draw(scale, mark, bg) {
  const pixels = Buffer.alloc(SIZE * SIZE * 4);
  for (let y = 0; y < SIZE; y++) {
    for (let x = 0; x < SIZE; x++) {
      const a = coverage(x, y, scale);
      const at = (y * SIZE + x) * 4;
      if (bg) {
        for (let i = 0; i < 3; i++) pixels[at + i] = Math.round(mark[i] * a + bg[i] * (1 - a));
        pixels[at + 3] = 255;
      } else {
        pixels.set(mark, at);
        pixels[at + 3] = Math.round(a * 255);
      }
    }
  }
  return png(pixels);
}

const out = new URL("../assets/", import.meta.url);
writeFileSync(new URL("icon.png", out), draw(0.6, MARK, BG));
// Android crops an adaptive icon to its middle two thirds, so the mark is smaller there.
writeFileSync(new URL("android-icon-foreground.png", out), draw(0.42, MARK, null));
writeFileSync(new URL("android-icon-monochrome.png", out), draw(0.42, [255, 255, 255], null));
