/**
 * Hosts editor model: parsing, grouping, filtering, edits and the change
 * summary. Run with `npm run test:ui`.
 */
import assert from "node:assert/strict";
import { test } from "node:test";

import {
  BLOCKLIST_MIN_ENTRIES,
  buildGroups,
  flatten,
  insertEntry,
  parseAll,
  parseLine,
  removeGroup,
  removeLines,
  setEnabled,
  stats,
  summarize,
} from "./model.ts";

function blocklist(name: string, size: number): string[] {
  return [`# Title: ${name}`, "# ====", ...Array.from({ length: size }, (_, i) => `0.0.0.0 ad${i}.${name}.test`)];
}

const CUSTOM = ["# My machines", "192.168.1.10 nas.lan nas", "# 10.0.0.5 old.lan", ""];
const FILE = [...CUSTOM, ...blocklist("ads", 30), ""];

test("lines are classified like the backend does", () => {
  assert.deepEqual(parseLine("   "), { kind: "blank" });
  assert.deepEqual(parseLine("# just words"), { kind: "comment", text: "just words" });
  assert.deepEqual(parseLine("127.0.0.1 a.test b.test # dev"), {
    kind: "entry",
    on: true,
    ip: "127.0.0.1",
    names: ["a.test", "b.test"],
    note: "dev",
  });
  assert.deepEqual(parseLine("## ::1 localhost"), { kind: "entry", on: false, ip: "::1", names: ["localhost"], note: null });
  assert.equal(parseLine("fe80::1%4 link.test").kind, "entry");
  assert.equal(parseLine("999.1.1.1 x.test").kind, "invalid");
  assert.equal(parseLine("10.0.0.1").kind, "invalid");
  assert.equal(parseLine("# 999.1.1.1 x.test").kind, "comment");
});

test("comment runs start groups; big ones are blocklists", () => {
  const rows = parseAll(FILE);
  const groups = buildGroups(rows);
  assert.equal(groups.length, 2);
  assert.equal(groups[0].title, "My machines");
  assert.deepEqual(groups[0].items, [1, 2]);
  assert.equal(groups[0].blocklist, false);
  assert.equal(groups[1].title, "Title: ads");
  assert.equal(groups[1].items.length, 30);
  assert.equal(groups[1].blocklist, true);
  assert.equal(groups[1].start, 4);
  assert.equal(groups[1].end, FILE.length);
  assert.deepEqual(stats(rows, groups), {
    entries: 32,
    custom: 2,
    blocklist: 30,
    disabled: 1,
    blocked: 30,
    invalid: 0,
  });
});

test("entries before any header form an untitled group; empty groups vanish", () => {
  const groups = buildGroups(parseAll(["1.1.1.1 one.test", "# trailing comment only", ""]));
  assert.equal(groups.length, 1);
  assert.equal(groups[0].title, null);
});

test("group ids stay put when lines above change", () => {
  const before = buildGroups(parseAll(FILE)).map((g) => g.id);
  const after = buildGroups(parseAll(removeLines(FILE, [1]))).map((g) => g.id);
  assert.deepEqual(after, before);
});

test("blocklists start collapsed, small groups open, toggles flip", () => {
  const rows = parseAll(FILE);
  const groups = buildGroups(rows);
  const view = flatten(rows, groups, "all", "", new Set());
  assert.equal(view.length, 1 + 2 + 1);
  const opened = flatten(rows, groups, "all", "", new Set([groups[1].id]));
  assert.equal(opened.length, 1 + 2 + 1 + 30);
});

test("filters and search narrow and open matching groups", () => {
  const rows = parseAll(FILE);
  const groups = buildGroups(rows);
  const lines = (filter: Parameters<typeof flatten>[2], query: string): number =>
    flatten(rows, groups, filter, query, new Set()).filter((item) => item.type === "line").length;
  assert.equal(lines("custom", ""), 2);
  assert.equal(lines("blocked", ""), 30);
  assert.equal(lines("disabled", ""), 1);
  assert.equal(lines("all", "AD1"), 11);
  assert.equal(lines("all", "192.168"), 1);
  assert.equal(lines("all", "no-such-host"), 0);
  assert.equal(lines("custom", "ad1"), 0);
});

test("toggling, removing and inserting edit only what they should", () => {
  const off = setEnabled(FILE, [1, 0], false);
  assert.equal(off[1], "# 192.168.1.10 nas.lan nas");
  assert.equal(off[0], FILE[0], "a plain comment is not an entry");
  const on = setEnabled(off, [1, 2], true);
  assert.equal(on[1], FILE[1]);
  assert.equal(on[2], "10.0.0.5 old.lan");

  const groups = buildGroups(parseAll(FILE));
  assert.equal(removeGroup(FILE, groups[1]).length, CUSTOM.length);
  const inserted = insertEntry(FILE, groups, "1.2.3.4 new.test");
  assert.equal(inserted[groups[1].start], "1.2.3.4 new.test", "goes before the first blocklist");
  const small = ["1.1.1.1 a.test", ""];
  assert.deepEqual(insertEntry(small, buildGroups(parseAll(small)), "2.2.2.2 b.test"), [
    "1.1.1.1 a.test",
    "2.2.2.2 b.test",
    "",
  ]);
});

test("the change summary counts entries, not lines", () => {
  const groups = buildGroups(parseAll(FILE));
  let draft = setEnabled(FILE, groups[1].items.slice(0, 3), false);
  draft = insertEntry(draft, groups, "1.2.3.4 new.test");
  draft = insertEntry(draft, groups, "1.2.3.5 new2.test");
  draft = setEnabled(draft, [2], true);
  assert.deepEqual(summarize(FILE, draft), { added: 2, removed: 0, enabled: 1, disabled: 3 });
  assert.deepEqual(summarize(FILE, removeGroup(FILE, groups[1])), {
    added: 0,
    removed: 30,
    enabled: 0,
    disabled: 0,
  });
  assert.deepEqual(summarize(FILE, FILE), { added: 0, removed: 0, enabled: 0, disabled: 0 });
});

test("50k lines parse, group and flatten quickly", () => {
  const big = [...CUSTOM, ...blocklist("big", 50_000 - CUSTOM.length - 2)];
  const started = performance.now();
  const rows = parseAll(big);
  const groups = buildGroups(rows);
  flatten(rows, groups, "all", "ad123", new Set());
  const ms = performance.now() - started;
  assert.ok(groups[1].items.length >= BLOCKLIST_MIN_ENTRIES);
  assert.ok(ms < 1000, `took ${ms.toFixed(0)} ms`);
});
