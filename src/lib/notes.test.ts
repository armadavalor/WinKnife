import assert from "node:assert/strict";
import { test } from "node:test";

import { calculate, colorsOf, enter, mapMarks, markOver, progress, readLines, setMark, sumOf, toggleLine, typedBox, type Mark, type TextEdit } from "./notes.ts";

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
  assert.equal(apply("\nmilk", toggleLine("\nmilk", 0)), "☐ \nmilk", "the empty first line, not the second");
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

/** Replaces `from`..`to` by `insert`, and moves positions as CodeMirror does. */
const edit = (marks: readonly Mark[], text: string, from: number, to: number, insert: string) => {
  const mapPos = (at: number, side: number) => {
    if (at < from || (at === from && (to > from || side < 0))) return at;
    if (at >= to) return at + insert.length - (to - from);
    return side < 0 ? from : from + insert.length;
  };
  const next = text.slice(0, from) + insert + text.slice(to);
  return { text: next, marks: mapMarks(marks, { mapPos }, next) };
};
const looks = (marks: readonly Mark[]) => marks.map((mark) => `${mark.kind}:${mark.value} ${mark.from}-${mark.to}`);

test("formatting replaces its own kind only, and equal neighbours join", () => {
  let marks = setMark([], 0, 10, "ink", "red");
  marks = setMark(marks, 0, 4, "bold", "on");
  marks = setMark(marks, 4, 6, "ink", "blue");
  assert.deepEqual(looks(marks), ["bold:on 0-4", "ink:red 0-4", "ink:blue 4-6", "ink:red 6-10"]);
  assert.deepEqual(looks(setMark(marks, 4, 6, "ink", "red")), ["bold:on 0-4", "ink:red 0-10"]);
  assert.deepEqual(looks(setMark(marks, 0, 10, "ink", null)), ["bold:on 0-4"]);
  assert.deepEqual(setMark([], 3, 3, "bold", "on"), []);
});

test("a look counts for a selection only when all its words have it", () => {
  const text = "one two\nthree";
  const marks = setMark(setMark([], 0, 3, "bold", "on"), 4, 7, "bold", "on");
  assert.equal(markOver(text, marks, 0, 8, "bold"), "on");
  assert.equal(markOver(text, marks, 0, 9, "bold"), null);
  assert.equal(markOver(text, setMark(marks, 4, 7, "ink", "red"), 0, 7, "ink"), null);
  assert.equal(markOver(text, [], 0, 3, "bold"), null);
});

test("formatting follows the words through edits", () => {
  const bold = setMark([], 4, 7, "bold", "on");
  assert.deepEqual(looks(edit(bold, "one two", 0, 0, "x ").marks), ["bold:on 6-9"]);
  assert.deepEqual(looks(edit(bold, "one two", 4, 4, "x").marks), ["bold:on 5-8"], "typed in front");
  assert.deepEqual(looks(edit(bold, "one two", 7, 7, "s").marks), ["bold:on 4-8"], "the word goes on");
  assert.deepEqual(looks(edit(bold, "one two", 7, 7, " and").marks), ["bold:on 4-7"], "a new word");
  assert.deepEqual(looks(edit(bold, "one two", 4, 7, "2").marks), ["bold:on 4-5"], "replaced");
  assert.deepEqual(looks(edit(bold, "one two", 2, 7, "").marks), []);
});

test("a heading stays on its lines", () => {
  const heading = setMark([], 0, 5, "heading", "on");
  const below = edit(heading, "Title", 5, 5, "\n");
  assert.deepEqual(looks(edit(below.marks, below.text, 6, 6, "text").marks), ["heading:on 0-5"], "not the line below");
  assert.deepEqual(looks(edit(heading, "Title", 0, 0, "\n").marks), ["heading:on 1-6"]);
  assert.deepEqual(looks(edit(heading, "Title", 0, 0, "A ").marks), ["heading:on 0-7"], "typed in front");
  assert.deepEqual(looks(edit(heading, "Title\ntext", 5, 6, " ").marks), ["heading:on 0-10"], "lines joined");
  const two = setMark(setMark([], 0, 1, "spacing", "wide"), 2, 3, "spacing", "tight");
  assert.deepEqual(looks(edit(two, "a\nb", 1, 2, "").marks), ["spacing:wide 0-2"]);
});

test("a line format taken from one line stays away after the next edit", () => {
  const text = "one\ntwo\nend";
  const all = setMark([], 0, 11, "heading", "on");
  const after = (marks: Mark[]) => looks(edit(marks, text, 11, 11, "!").marks);
  assert.deepEqual(after(setMark(all, 0, 3, "heading", null)), ["heading:on 4-12"]);
  assert.deepEqual(after(setMark(all, 4, 7, "heading", null)), ["heading:on 0-3", "heading:on 8-12"]);
  assert.deepEqual(after(setMark(all, 8, 11, "heading", null)), ["heading:on 0-7"]);
  const wide = setMark([], 0, 7, "spacing", "wide");
  assert.deepEqual(after(setMark(wide, 4, 7, "spacing", "tight")), ["spacing:wide 0-3", "spacing:tight 4-7"]);
});
