/**
 * Halftone engraving relief maps. Run with `npm run test:ui`.
 */
import assert from "node:assert/strict";
import { test } from "node:test";
import { engravingSize, reliefMaps } from "./skyEngraving.ts";

test("relief maps are built once, every cluster has a body inside its padded box", () => {
  const maps = reliefMaps();
  assert.equal(maps.length, 12);
  assert.equal(reliefMaps(), maps);
  for (const m of maps) {
    assert.ok(m.w > 44 && m.h > 44, "box wider than its padding");
    const midX = m.x + m.w / 2;
    let peak = 0;
    for (let y = m.y; y < m.y + m.h; y++) peak = Math.max(peak, m.sample(midX, y));
    assert.ok(peak > 0, "the middle column crosses the cloud");
  }
  // The main cumulus is the widest and fastest layer; horizon banks drift slowest.
  const main = maps.reduce((a, b) => (b.width > a.width ? b : a));
  assert.equal(main.speed, 0.9);
  assert.ok(maps.filter((m) => m.bank).every((m) => m.speed < 0.5));
});

test("the drawing surface stays under the pixel budget and scales down", () => {
  const small = engravingSize(1100, 900);
  assert.deepEqual(small, { width: 968, height: 792 });
  const big = engravingSize(3840, 2160);
  assert.ok(big.width * big.height <= 1_250_000 + 4000);
  assert.ok(Math.abs(big.width / big.height - 3840 / 2160) < 0.01);
});
