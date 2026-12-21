/** Sidebar tool search. Run with `npm run test:ui`. */
import assert from "node:assert/strict";
import { test } from "node:test";
import { fold, searchTools } from "./toolSearch.ts";

const entries = [
  { id: "cleaner", href: "/cleaner", name: "Disk Cleaner", description: "Remove junk files" },
  { id: "treemap", href: "/treemap", name: "Disk map", description: "Explore disk usage" },
  { id: "monitor-brightness", href: "/desktop#monitor-brightness", name: "Monitor brightness", description: "Dim displays", parent: "Desktop" },
  { id: "startup", href: "/startup", name: "Başlangıç", description: "Açılışta çalışanlar" },
];

test("a blank query lists nothing", () => {
  assert.deepEqual(searchTools("  ", entries), []);
});

test("name prefix ranks before a name match, which ranks before other words", () => {
  assert.deepEqual(searchTools("disk", entries).map((e) => e.id), ["cleaner", "treemap"]);
  assert.deepEqual(searchTools("map", entries).map((e) => e.id), ["treemap"]);
  assert.deepEqual(searchTools("junk", entries).map((e) => e.id), ["cleaner"]);
});

test("synonyms find a tool by another name", () => {
  assert.deepEqual(searchTools("display", entries).map((e) => e.id), ["monitor-brightness"]);
  assert.deepEqual(searchTools("ekran", entries).map((e) => e.id), ["monitor-brightness"]);
});

test("accents and Turkish dotless i are folded", () => {
  assert.equal(fold("Parlaklık İ"), "parlaklik i");
  assert.deepEqual(searchTools("baslangic", entries).map((e) => e.id), ["startup"]);
});
