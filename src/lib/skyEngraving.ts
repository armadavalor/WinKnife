/**
 * Halftone engraving backdrop: indigo sky, one large cumulus, two mid clusters,
 * loose fragments and faint horizon banks over an olive halftone hill, with paper grain.
 * Ported from the approved prototype (docs/ui-ref/sky/sky-proto.html, notes in NOTLAR.md).
 *
 * Everything expensive happens once in `bakeEngraving`: textures are cached on
 * offscreen canvases, and `drawEngraving` only blits them at a drift offset.
 * A fixed-seed generator makes every launch compose the same scene.
 */

/** Grid units the relief maps are drawn in. */
const RELIEF_W = 400;
const RELIEF_H = 260;
/** Relief margin (both sides) that leaves room for the edge warp. */
const RELIEF_PAD = 44;
/** The main surface stays under ~1.25 Mpx; larger windows are drawn smaller and stretched. */
const MAX_PIXELS = 1_250_000;
const MAX_SCALE = 0.88;
/** Drift wraps after this many window widths; every layer is back at its start then. */
export const DRIFT_CYCLE = 10;
/** RNG draws the original relief generation consumed (lobe trees), skipped so grain matches the prototype. */
const RELIEF_DRAWS = 24 * 1598;

let seed = 725;
function rand(): number {
  seed = (Math.imul(1664525, seed) + 1013904223) >>> 0;
  return seed / 4294967296;
}
/** Jump ahead in the generator without drawing (LCG power by squaring). */
function skipRandom(n: number): void {
  let a = 1664525;
  let b = 1013904223;
  while (n > 0) {
    if (n % 2) seed = (Math.imul(a, seed) + b) >>> 0;
    b = Math.imul(a + 1, b);
    a = Math.imul(a, a);
    n = Math.floor(n / 2);
  }
}

const lut = Float32Array.from({ length: 65536 }, () => rand() * 2 - 1);
const sat = (x: number): number => Math.max(0, Math.min(1, x));
const mix = (a: number, b: number, t: number): number => a + (b - a) * t;
const smooth = (t: number): number => t * t * (3 - 2 * t);

function noise(x: number, y: number): number {
  const i = Math.floor(x);
  const j = Math.floor(y);
  const u = smooth(x - i);
  const v = smooth(y - j);
  const a = (j & 255) << 8;
  const b = ((j + 1) & 255) << 8;
  const l = i & 255;
  const r = (i + 1) & 255;
  return mix(mix(lut[a + l], lut[a + r], u), mix(lut[b + l], lut[b + r], u), v);
}
const warp = (x: number, y: number): number =>
  noise(x / 34, y / 34) * 12 + noise(x / 13, y / 13) * 5 + noise(x / 5, y / 5) * 2.5 + noise(x / 2, y / 2) * 1.3;

/** [x, y, radius, depth?] in relief grid units. */
type Lobe = readonly [number, number, number, number?];
/** Center x/y (fraction of the window), visible width, height cap, wind, opacity, lobes. */
type Shape = readonly [number, number, number, number, number, number, readonly Lobe[]];

// Order matters: fragments (5, 7, 9-11) follow their parent cluster (4, 6, 8); 0-3 are horizon banks.
const SHAPES: readonly Shape[] = [
  [0.119, 0.572, 0.19, 0.021, 0.2, 0.24, [[79, 141, 27], [150, 128, 44], [218, 135, 39], [281, 125, 30], [317, 139, 18]]],
  [0.6, 0.619, 0.27, 0.026, 0.3, 0.29, [[63, 147, 21], [132, 147, 42], [194, 124, 58], [263, 140, 39], [330, 153, 19]]],
  [0.78, 0.642, 0.118, 0.012, 0.3, 0.21, [[97, 123, 45], [191, 130, 54], [275, 140, 37]]],
  [0.9, 0.703, 0.176, 0.016, 0.2, 0.18, [[82, 143, 25], [156, 120, 42], [239, 132, 52], [305, 143, 23]]],
  [0.185, 0.357, 0.206, 0.124, 0.9, 0.82, [[65, 182, 24], [114, 162, 41], [156, 128, 56], [221, 146, 43], [277, 171, 30], [331, 181, 16]]],
  [0.321, 0.401, 0.042, 0.019, 0.9, 0.52, [[105, 157, 32], [184, 152, 50], [271, 165, 34]]],
  [0.902, 0.497, 0.153, 0.09, 0.6, 0.64, [[66, 182, 17], [134, 168, 37], [203, 154, 47], [266, 117, 58], [318, 157, 33]]],
  [0.793, 0.523, 0.031, 0.017, 0.6, 0.44, [[145, 151, 42], [222, 131, 58]]],
  [0.676, 0.232, 0.33, 0.247, 0.9, 1, [[52, 193, 19], [91, 169, 40], [117, 130, 46, 9], [166, 158, 50, 24], [211, 90, 64], [238, 157, 55, 13], [298, 133, 44, 6], [331, 178, 33], [365, 191, 14]]],
  [0.464, 0.282, 0.058, 0.035, 0.9, 0.73, [[101, 164, 35], [164, 120, 48], [220, 142, 41], [297, 169, 26]]],
  [0.423, 0.303, 0.016, 0.009, 0.9, 0.48, [[182, 124, 53]]],
  [0.887, 0.326, 0.045, 0.018, 0.9, 0.53, [[117, 151, 45], [203, 160, 35], [259, 137, 40]]],
];
const FRAGMENTS: readonly (readonly [number, number])[] = [[5, 4], [7, 6], [9, 8], [10, 8], [11, 8]];

export interface Relief {
  cx: number;
  cy: number;
  width: number;
  cap: number;
  speed: number;
  opacity: number;
  bank: boolean;
  phase: number;
  sample: (x: number, y: number) => number;
  /** Bounding box in grid units, padded for the warp. */
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Height map of overlapping, progressively smaller ellipsoid lobes. */
export function relief([cx, cy, width, cap, speed, opacity, lobes]: Shape, index: number): Relief {
  const w = RELIEF_W;
  const h = RELIEF_H;
  const z = new Float32Array(w * h);
  function puff(x: number, y: number, r: number, d: number, level: number): void {
    const a = r * (1.05 + rand() * 0.35);
    const b = r * (0.72 + rand() * 0.33);
    for (let j = Math.max(0, Math.floor(y - b)); j <= y + b && j < h; j++) {
      const m = 1 - ((j - y) / b) ** 2;
      for (let i = Math.max(0, Math.floor(x - a)); i <= x + a && i < w; i++) {
        const q = m - ((i - x) / a) ** 2;
        if (q > 0) {
          const k = j * w + i;
          z[k] = Math.max(z[k], d + r * Math.sqrt(q));
        }
      }
    }
    if (level) {
      for (let n = 0; n < 7; n++) {
        const t = (n + rand()) * 0.898;
        puff(x + a * 0.82 * Math.cos(t), y + b * 0.82 * Math.sin(t), r * (0.22 + 0.22 * rand()), d + r * 0.42, level - 1);
      }
    }
  }
  const bank = speed < 0.5;
  const main = width > 0.3;
  for (const [x, y, r, depth = 0] of lobes) puff(x, y, r, depth, main ? 3 : 2);
  // Flatten the lower billows against a shared condensation level.
  if (!bank && width > 0.1) {
    for (let i = 0; i < w; i++) {
      const base = 204 + noise(i / 58, index) * 5 + noise(i / 17, index) * 2;
      for (let j = 190; j < h; j++) z[j * w + i] *= smooth(sat((base - j) / 14));
    }
  }
  let left = w;
  let right = 0;
  let top = h;
  let bottom = 0;
  for (let k = 0; k < z.length; k++) {
    if (!z[k]) continue;
    const x = k % w;
    const y = Math.floor(k / w);
    left = Math.min(left, x);
    right = Math.max(right, x);
    top = Math.min(top, y);
    bottom = Math.max(bottom, y);
  }
  const sample = (x: number, y: number): number => {
    x = Math.round(x);
    y = Math.round(y);
    return x < 0 || x >= w || y < 0 || y >= h ? 0 : z[y * w + x];
  };
  const pad = RELIEF_PAD / 2;
  return { cx, cy, width, cap, speed, opacity, bank, phase: 53 * index, sample, x: left - pad, y: top - pad, w: right - left + RELIEF_PAD + 1, h: bottom - top + RELIEF_PAD + 1 };
}

let reliefs: Relief[] | null = null;
/** Relief maps do not depend on the window size: built once per session. */
export function reliefMaps(): Relief[] {
  if (!reliefs) {
    seed = 997;
    reliefs = SHAPES.map(relief);
  }
  return reliefs;
}

interface Cloud extends Relief {
  c: HTMLCanvasElement;
}
export interface EngravingScene {
  width: number;
  height: number;
  sky: HTMLCanvasElement;
  hill: HTMLCanvasElement;
  clouds: Cloud[];
  shade: CanvasGradient;
}

function surface(w: number, h: number): HTMLCanvasElement {
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  return c;
}

// Plain constants: Node's type stripping (test:ui) has no enums.
const Kind = { Sky: 0, Cloud: 1, Hill: 2 } as const;
type Kind = (typeof Kind)[keyof typeof Kind];

/** The drawing size for a window of `cssWidth` x `cssHeight` CSS pixels. */
export function engravingSize(cssWidth: number, cssHeight: number): { width: number; height: number } {
  const scale = Math.min(MAX_SCALE, Math.sqrt(MAX_PIXELS / Math.max(1, cssWidth * cssHeight)));
  return { width: Math.max(1, Math.round(cssWidth * scale)), height: Math.max(1, Math.round(cssHeight * scale)) };
}

/** Bake every texture for a W x H drawing surface. The slow part (~once per resize). */
export function bakeEngraving(ctx: CanvasRenderingContext2D, W: number, H: number): EngravingScene {
  const maps = reliefMaps();
  const ratio = Math.max(0.76, Math.min(1.55, W / H / (11 / 9)));
  const unit = (H / 900) * Math.sqrt(ratio);
  const start = Math.floor(0.59 * H);
  const sky = surface(W, H);
  const hill = surface(W, H - start);

  function paint(c: HTMLCanvasElement, kind: Kind, map?: Relief): void {
    const g = c.getContext("2d");
    if (!g) return;
    const im = g.createImageData(c.width, c.height);
    const data = im.data;
    for (let j = 0, k = 0; j < c.height; j++) {
      for (let i = 0; i < c.width; i++, k += 4) {
        const x = map ? map.x + (i * map.w) / c.width : i / unit;
        const y = map ? map.y + (j * map.h) / c.height : ((j + (kind === Kind.Hill ? start : 0)) * 900) / H;
        const grain = (rand() + rand() - 1) * 13;
        const screen = 0.5 + 0.25 * (Math.cos(1.78 * i + 0.91 * j) + Math.cos(1.78 * j - 0.91 * i));
        let a = 1;
        let r: number;
        let gc: number;
        let b: number;
        if (kind === Kind.Sky) {
          const v = sat(y / 735 + 0.045 * noise(x / 155, y / 130));
          const ink = grain * 0.72 + 9 * (screen - 0.5);
          r = 15 + 31 * v + ink;
          gc = 29 + 48 * v + ink;
          b = 58 + 48 * v + ink;
        } else if (kind === Kind.Cloud && map) {
          const z = map.sample;
          const X = x + map.phase;
          const Y = y + map.phase;
          const u = x + 0.8 * warp(X, Y);
          const v = y + (0.34 + 0.46 * sat((200 - y) / 46)) * warp(Y + 400, X);
          const h = z(u, v);
          if (!h) continue;
          const slope = (z(u + 3, v + 2) - z(u - 3, v - 2)) / 8;
          const broad = (z(u + 17, v + 13) - z(u - 17, v - 13)) / 42;
          // Light from the upper left, read off the relief at two distances.
          const sun = sat(
            0.42 + 0.28 * Math.tanh(slope) + 0.42 * Math.tanh(broad) + 0.12 * sat((162 - y) / 100) -
              0.26 * smooth(sat((y - 148) / 59)) + 0.1 * noise(x / 16, y / 16) + 0.05 * noise(x / 4, y / 4),
          );
          const tone = sat(0.16 + 0.92 * sun);
          const dot = sat((tone - screen + grain * 0.014) * 4 + 0.5);
          const t = map.bank ? 0.38 + 0.3 * tone : 0.55 * tone + 0.45 * dot;
          a = map.opacity * (map.bank ? smooth(sat(h / 65)) : sat(h / 12)) * (0.62 + 0.38 * t);
          r = 19 + 223 * t + grain;
          gc = 39 + 191 * t + grain;
          b = 67 + 130 * t + grain;
        } else {
          const f = i / W;
          const line = 692 - 103 * Math.cos((f - 0.285) * 4.65) + 10 * Math.sin(f * 10);
          const d = y - line - noise(x / 2, y / 3) * 1.2;
          if (d < 0) continue;
          const t = sat(0.79 - d / 360 - 0.21 * f + 0.06 * noise(x / 102, y / 53) + 0.03 * noise(x / 12, y / 9));
          const ink = grain + 35 * (sat((t - screen) * 5 + 0.5) - 0.5);
          r = 15 + 78 * t + ink;
          gc = 38 + 86 * t + ink;
          b = 40 + 21 * t + ink * 0.7;
        }
        data[k] = r;
        data[k + 1] = gc;
        data[k + 2] = b;
        data[k + 3] = 255 * a;
      }
    }
    g.putImageData(im, 0, 0);
  }

  seed = 997;
  skipRandom(RELIEF_DRAWS);
  paint(sky, Kind.Sky);
  const afterSky = seed;
  const clouds: Cloud[] = maps.map((map) => {
    const w = (W * map.width * map.w) / (map.w - RELIEF_PAD);
    const h = Math.min((H * map.cap * map.h) / (map.h - RELIEF_PAD), (w * map.h) / map.w);
    const c = surface(Math.max(1, Math.round(w)), Math.max(1, Math.round(h)));
    paint(c, Kind.Cloud, map);
    return { ...map, c };
  });
  // Keep wisps close to their parent even on tall screens.
  for (const [child, parent] of FRAGMENTS) {
    const p = clouds[parent];
    const q = clouds[child];
    const span = (p.c.height * (p.h - RELIEF_PAD)) / p.h;
    q.cy = p.cy + (q.cy - p.cy) * Math.min(1, span / (H * p.cap));
  }
  seed = afterSky;
  skipRandom(2 * Math.max(1, Math.round(1320 * unit)) * Math.ceil(H * 0.72));
  paint(hill, Kind.Hill);

  // Darker left strip so the sidebar stays readable.
  const shade = ctx.createLinearGradient(0, 0, W, 0);
  shade.addColorStop(0, "#060e21a0");
  shade.addColorStop(0.17, "#060e2166");
  shade.addColorStop(0.37, "#060e211c");
  shade.addColorStop(1, "#060e211c");
  return { width: W, height: H, sky, hill, clouds, shade };
}

/** Blit the baked scene. `offset` is the drift in window widths, in [0, DRIFT_CYCLE). */
export function drawEngraving(ctx: CanvasRenderingContext2D, scene: EngravingScene, offset: number): void {
  const { width: W, height: H } = scene;
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.globalAlpha = 1;
  ctx.drawImage(scene.sky, 0, 0);
  for (const { c, cx, cy, speed } of scene.clouds) {
    const x = ((cx + offset * speed) % 1) * W - c.width / 2;
    const y = cy * H - c.height / 2;
    ctx.drawImage(c, x, y);
    // Whatever leaves on the right comes back on the left.
    if (x < 0) ctx.drawImage(c, x + W, y);
    if (x + c.width > W) ctx.drawImage(c, x - W, y);
  }
  ctx.drawImage(scene.hill, 0, H - scene.hill.height);
  ctx.fillStyle = scene.shade;
  ctx.fillRect(0, 0, W, H);
}
