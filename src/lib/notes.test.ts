import assert from "node:assert/strict";
import { test } from "node:test";

import { boxAt, calculate, colorsOf, enter, progress, readLines, sumOf, toggleLine, typedBox, type TextEdit } from "./notes.ts";

const apply = (text: string, edit: TextEdit | null) => {
  assert.ok(edit);
  return text.slice(0, edit.start) + edit.insert + text.slice(edit.end);
};

test("sums follow precedence, brackets and calculator percentages", () => {
  const cases: [string, number | null][] = [
    ["2 + 3 * 4", 14],
    ["(2 + 3) × 4", 20],
    ["-2^2", -4],
    ["2^3^2", 512],
    ["10 ÷ 4 − 1", 1.5],
    ["200 + 10%", 220],
    ["1000 - 20% - 10%", 720],
    ["200 * 15%", 30],
    ["0.1 + 0.2", 0.3],
    ["1 / 0", null],
    ["2 +", null],
    ["(2 + 3", null],
    ["2 3 + 1", null],
    ["1.2.3 + 1", null],
    ["42", null],
  ];
  for (const [source, expected] of cases) assert.equal(calculate(source, "en"), expected, source);
});

test("numbers are read and written the way the language does", () => {
  assert.equal(calculate("1.250,50 * 2", "tr"), 2501);
  assert.equal(calculate("1,250.50 * 2", "en"), 2501);
  assert.equal(calculate("1.5 + 1", "tr"), 2.5);
  assert.equal(sumOf("Kira 1250*12 =", "tr"), "15.000");
  assert.equal(sumOf("Rent - 1250*12=", "en"), "15,000");
  assert.equal(sumOf("diff -5*3 =", "en"), "-15");
  assert.equal(sumOf("x + 5 =", "en"), null);
  assert.equal(sumOf("x2+5=", "en"), null);
  assert.equal(sumOf("due 2026-12-24", "en"), null);
  assert.equal(sumOf("a = b", "en"), null);
});

test("a click or shortcut ticks, unticks and creates tasks", () => {
  assert.equal(apply("☐ milk\n☐ bread", toggleLine("☐ milk\n☐ bread", 9)), "☐ milk\n☑ bread");
  assert.equal(apply("☑ milk", toggleLine("☑ milk", 0)), "☐ milk");
  assert.equal(apply("a\n  milk", toggleLine("a\n  milk", 5)), "a\n  ☐ milk");
  assert.ok(boxAt("x\n☐ milk", 2) && boxAt("x\n☐ milk", 3));
  assert.ok(!boxAt("x\n☐ milk", 4) && !boxAt("milk", 0));
});

test("enter continues a list and leaves it on an empty task", () => {
  assert.equal(apply("☑ milk", enter("☑ milk", 6)), "☑ milk\n☐ ");
  assert.equal(apply("☐ milk\n☐ ", enter("☐ milk\n☐ ", 9)), "☐ milk\n");
  assert.equal(enter("milk", 4), null);
  assert.equal(enter("☐ milk", 0), null);
});

test("typed brackets become a box", () => {
  assert.equal(apply("[] ", typedBox("[] ", 3)), "☐ ");
  assert.equal(apply("a\n- [x] ", typedBox("a\n- [x] ", 8)), "a\n☑ ");
  assert.equal(typedBox("see [] ", 7), null);
});

test("progress counts only tasks", () => {
  assert.deepEqual(progress(readLines("list\n☑ a\n☐ b\n  ☑ c", "en")), { done: 2, total: 3 });
  assert.equal(progress(readLines("no tasks", "en")), null);
});

test("text stays readable on any background unless a colour was chosen for it", () => {
  const colors = (color: string | null, ink: string | null = null) => colorsOf({ paper: "ink", style: { color, ink } });
  assert.deepEqual(colors(null), { paper: "#2c313a", ink: "#ece7dc", dark: true });
  assert.deepEqual(colors("#ffeb3b"), { paper: "#ffeb3b", ink: "#1b1a17", dark: false });
  assert.deepEqual(colors("#0000ff"), { paper: "#0000ff", ink: "#f7f5f0", dark: true });
  assert.equal(colors("#ffeb3b", "#c00000").ink, "#c00000");
});
