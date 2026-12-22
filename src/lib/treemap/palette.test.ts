/**
 * Disk map colour mapping. Run with `npm run test:ui`.
 */
import assert from "node:assert/strict";
import { test } from "node:test";

import {
  FILE_CATEGORIES,
  PALETTE_DARK,
  PALETTE_LIGHT,
  legendRows,
  tintOf,
} from "./palette.ts";

test("a file is tinted by its own category", () => {
  assert.equal(tintOf({ isDir: false, category: "video", dominant: null }), "video");
  assert.equal(tintOf({ isDir: false, category: "system", dominant: null }), "system");
});

test("a folder is tinted by the category holding most of its bytes", () => {
  assert.equal(tintOf({ isDir: true, category: "directory", dominant: "image" }), "image");
});

test("a folder with no breakdown stays neutral rather than guessing", () => {
  assert.equal(tintOf({ isDir: true, category: "directory", dominant: null }), null);
  assert.equal(tintOf({ isDir: false, category: "directory", dominant: null }), null);
});

test("both palettes colour every category, each differently", () => {
  for (const palette of [PALETTE_DARK, PALETTE_LIGHT]) {
    const colours = FILE_CATEGORIES.map((category) => palette[category]);
    assert.ok(colours.every((colour) => /^#[0-9a-f]{6}$/.test(colour)));
    assert.equal(new Set(colours).size, FILE_CATEGORIES.length);
  }
});

test("legend rows drop empty categories, sort largest first and share the total", () => {
  const rows = legendRows([
    { category: "code", bytes: 100 },
    { category: "video", bytes: 300 },
    { category: "audio", bytes: 0 },
  ]);
  assert.deepEqual(
    rows.map((row) => row.category),
    ["video", "code"],
  );
  assert.equal(rows[0].share, 0.75);
  assert.equal(rows[1].share, 0.25);
});

test("an empty breakdown gives an empty legend", () => {
  assert.deepEqual(legendRows([]), []);
});
